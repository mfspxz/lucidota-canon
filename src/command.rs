//! Production composition root for canon row 72 (hash-chained
//! normative store; nim296 wire/production-E2E tranche, night lane K).
//!
//! One dispatch, two transports: `canon call --op OP --input JSON`
//! (argv) and `canon serve` (stdin JSONL) both land here. Store
//! location follows `store::canon_dir()` (`$CANON_DIR`), so the
//! command surface and the existing CLI read/write the same state
//! through the same append path — no second validation copy.
//!
//! `receipt_hash` covers op + input + outcome. For `store.append`
//! the outcome in the preimage is the stable projection
//! (kind/id/prev_hash/count): the record hash itself covers the
//! append timestamp, so including it would make two transports
//! disagree on an identical command by construction. The full hash
//! is still returned in the output.

use crate::api::Canon;
use crate::cjson;
use crate::store;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

fn receipt_hash(op: &str, input: &Value, ok: bool, body: &Value) -> String {
    let preimage = json!({"op": op, "input": input, "ok": ok, "body": body});
    let canonical = cjson::canonical(&preimage).unwrap_or_else(|_| preimage.to_string());
    Sha256::digest(canonical.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn str_field<'a>(input: &'a Value, key: &str) -> Result<&'a str, String> {
    input
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("input.{key} must be a string"))
}

/// Returns (output, receipt-body projection).
fn run_op(op: &str, input: &Value) -> Result<(Value, Value), String> {
    match op {
        // Append through the one fail-closed store path (schema-2
        // validation, duplicate-id refusal, lock, chain link, fsync).
        "store.append" => {
            let kind = str_field(input, "kind")?;
            let record = input
                .get("record")
                .and_then(Value::as_object)
                .cloned()
                .ok_or("input.record must be an object")?;
            let id = record
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            store::append(kind, record).map_err(|e| e.to_string())?;
            let entries = store::read_strict(kind).map_err(|e| e.to_string())?;
            let count = store::verify_chain(kind, &entries).map_err(|e| e.to_string())?;
            let head = entries
                .last()
                .and_then(|e| e.get("hash"))
                .cloned()
                .unwrap_or(Value::Null);
            let prev = entries
                .last()
                .and_then(|e| e.get("prev_hash"))
                .cloned()
                .unwrap_or(Value::Null);
            let output = json!({"kind": kind, "id": id, "count": count,
                                "hash": head, "prev_hash": prev});
            let stable = json!({"kind": kind, "id": id, "count": count, "prev_hash": prev});
            Ok((output, stable))
        }
        // Open + verify every hash chain; heads are the stable
        // normative-state identifier.
        "store.verify" => {
            let canon = Canon::open().map_err(|e| e.to_string())?;
            let heads: Map<String, Value> = canon
                .heads()
                .into_iter()
                .map(|(k, v)| (k, json!(v)))
                .collect();
            let mut counts = Map::new();
            for (kind, _) in store::KINDS {
                let entries = store::read_strict(kind).map_err(|e| e.to_string())?;
                counts.insert(kind.to_string(), json!(entries.len()));
            }
            let output = json!({"verified": true, "heads": Value::Object(heads),
                                "counts": Value::Object(counts)});
            Ok((output.clone(), output))
        }
        "store.get" => {
            let id = str_field(input, "id")?;
            let canon = Canon::open().map_err(|e| e.to_string())?;
            let output = match canon.by_id(id) {
                Some((kind, record)) => {
                    json!({"found": true, "kind": kind, "record": Value::Object(record.clone())})
                }
                None => json!({"found": false, "id": id}),
            };
            Ok((output.clone(), output))
        }
        other => Err(format!("unknown op {other:?}")),
    }
}

/// Dispatch one command and render the transport-neutral envelope.
pub fn dispatch(op: &str, input: &Value) -> Value {
    match run_op(op, input) {
        Ok((output, stable)) => json!({
            "ok": true,
            "op": op,
            "receipt_hash": receipt_hash(op, input, true, &stable),
            "output": output,
        }),
        Err(error) => json!({
            "ok": false,
            "op": op,
            "receipt_hash": receipt_hash(op, input, false, &json!(error)),
            "error": error,
        }),
    }
}

/// Parse one stdin-JSONL request line: `{"op":"store.verify","input":{}}`.
pub fn dispatch_line(line: &str) -> Value {
    let req: Value = match serde_json::from_str(line) {
        Ok(v) => v,
        Err(e) => {
            return json!({"ok": false, "verdict": "Rejected",
                          "error": format!("malformed JSON line: {e}")})
        }
    };
    let Some(op) = req.get("op").and_then(Value::as_str) else {
        return json!({"ok": false, "verdict": "Rejected",
                      "error": "request requires string op"});
    };
    let input = req.get("input").cloned().unwrap_or_else(|| json!({}));
    dispatch(op, &input)
}
