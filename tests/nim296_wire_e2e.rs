//! nim296 rows 72-75 wire/production-E2E (night lanes K+L): the `canon`
//! binary as composition root — argv `call` and stdin-JSONL `serve`
//! over one dispatch, equal stable receipt, mutation, denial
//! (duplicate id, smuggled field), SIGKILL restart over the durable
//! hash-chained store. State lives in a temp CANON_DIR.
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

fn tmpdir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("canon-wire-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn call(dir: &PathBuf, op: &str, input: &Value) -> (bool, Value) {
    let out = Command::new(env!("CARGO_BIN_EXE_canon"))
        .args(["call", "--op", op, "--input", &input.to_string()])
        .env("CANON_DIR", dir)
        // Never execute the proof-ledger binary from this lane:
        // context receipt degrades to PL UNKNOWN by design.
        .env("PL_BIN", "/nonexistent/pl")
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|_| panic!("call stdout not JSON: {}", String::from_utf8_lossy(&out.stdout)));
    (out.status.success(), v)
}

struct Serve {
    child: Child,
    stdin: std::process::ChildStdin,
    stdout: BufReader<std::process::ChildStdout>,
}

fn serve(dir: &PathBuf) -> Serve {
    let mut child = Command::new(env!("CARGO_BIN_EXE_canon"))
        .arg("serve")
        .env("CANON_DIR", dir)
        .env("PL_BIN", "/nonexistent/pl")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let stdin = child.stdin.take().unwrap();
    let stdout = BufReader::new(child.stdout.take().unwrap());
    Serve { child, stdin, stdout }
}

impl Serve {
    fn request(&mut self, line: &str) -> Value {
        writeln!(self.stdin, "{line}").unwrap();
        self.stdin.flush().unwrap();
        let mut resp = String::new();
        self.stdout.read_line(&mut resp).unwrap();
        serde_json::from_str(&resp).unwrap_or_else(|_| panic!("serve resp not JSON: {resp}"))
    }
}

fn principle(id: &str, statement: &str) -> Value {
    json!({"kind": "constitution", "record": {
        "kind": "principle", "id": id, "statement": statement,
        "scope": "lane-k", "authority": "operator",
        "enforcement_point": "canon call", "violation_behavior": "refuse",
        "evidence_method": "wire e2e", "severity": "required", "status": "active"}})
}

#[test]
fn row72_two_transports_equal_receipt_mutation_denial_sigkill() {
    let dir = tmpdir("row72");

    // Empty store verifies identically on both transports.
    let (ok, argv_resp) = call(&dir, "store.verify", &json!({}));
    assert!(ok && argv_resp["output"]["verified"] == json!(true), "{argv_resp}");
    let mut srv = serve(&dir);
    let stdin_resp = srv.request(&json!({"op": "store.verify", "input": {}}).to_string());
    assert_eq!(argv_resp["receipt_hash"], stdin_resp["receipt_hash"]);
    assert_eq!(argv_resp["output"], stdin_resp["output"]);

    // Malformed line rejected; serve keeps serving.
    assert_eq!(srv.request("not json")["verdict"], json!("Rejected"));

    // Append through serve, then SIGKILL.
    let appended = srv.request(
        &json!({"op": "store.append", "input": principle("K-72-1", "hash chain or nothing")})
            .to_string(),
    );
    assert_eq!(appended["ok"], json!(true), "{appended}");
    assert_eq!(appended["output"]["count"], json!(1));
    srv.child.kill().unwrap();
    srv.child.wait().unwrap();

    // Restarted process: chain verifies, record present, receipt moved.
    let (ok, after) = call(&dir, "store.verify", &json!({}));
    assert!(ok, "{after}");
    assert_eq!(after["output"]["counts"]["constitution"], json!(1));
    assert_ne!(after["receipt_hash"], argv_resp["receipt_hash"], "mutation moves receipt");
    let (ok, got) = call(&dir, "store.get", &json!({"id": "K-72-1"}));
    assert!(ok && got["output"]["found"] == json!(true), "{got}");

    // Denials: duplicate id and smuggled field, both receipted.
    let (ok, dup) = call(&dir, "store.append", &principle("K-72-1", "again"));
    assert!(!ok && dup["ok"] == json!(false), "{dup}");
    let mut smuggled = principle("K-72-2", "sneaky");
    smuggled["record"]["verified"] = json!(true);
    let (ok, denied) = call(&dir, "store.append", &smuggled);
    assert!(!ok && denied["ok"] == json!(false), "{denied}");

    // Chain still intact after denials (nothing half-written).
    let (ok, fin) = call(&dir, "store.verify", &json!({}));
    assert!(ok && fin["output"]["counts"]["constitution"] == json!(1), "{fin}");
    assert_eq!(fin["receipt_hash"], after["receipt_hash"]);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn rows73_75_two_transports_equal_receipt_mutation_denial_sigkill() {
    let dir = tmpdir("rows73-75");
    // Throwaway test key file (operator-supplied seam; the manifest
    // keeps its TEST-KEY stamp — production custody is Zack-gated).
    let key_file = dir.join("throwaway-test.key");
    std::fs::write(&key_file, "07".repeat(32)).unwrap();
    let key_file = key_file.to_string_lossy().into_owned();

    // Seed one record so context/deploy/organelle read real state.
    let (ok, appended) = call(&dir, "store.append", &principle("L-73-1", "context or it did not happen"));
    assert!(ok, "{appended}");

    // Row 73: context receipt identical on both transports.
    let ctx_input = json!({"project": "lane-l"});
    let (ok, argv_ctx) = call(&dir, "context.build", &ctx_input);
    assert!(ok, "{argv_ctx}");
    assert_eq!(argv_ctx["output"]["hash"].as_str().unwrap().len(), 64);
    assert!(argv_ctx["output"]["body"].as_str().unwrap().contains("L-73-1"));
    let mut srv = serve(&dir);
    let stdin_ctx = srv.request(&json!({"op": "context.build", "input": ctx_input}).to_string());
    assert_eq!(argv_ctx["receipt_hash"], stdin_ctx["receipt_hash"]);
    assert_eq!(argv_ctx["output"]["hash"], stdin_ctx["output"]["hash"]);
    // Mutation: different project, different receipt. Denial: empty.
    let (ok, mutated) = call(&dir, "context.build", &json!({"project": "other"}));
    assert!(ok);
    assert_ne!(mutated["receipt_hash"], argv_ctx["receipt_hash"]);
    let (ok, denied) = call(&dir, "context.build", &json!({"project": "  "}));
    assert!(!ok && denied["ok"] == json!(false), "{denied}");

    // Row 74: issue on argv, verify MATCH on both transports with
    // equal receipt; re-issue on serve has the same stable receipt
    // (issued_at differs inside the manifest, identity does not).
    let issue_input = json!({"operator_name": "lane-l-test", "key_file": key_file});
    let (ok, issued) = call(&dir, "deploy.issue", &issue_input);
    assert!(ok, "{issued}");
    let manifest = issued["output"]["manifest"].as_str().unwrap().to_string();
    assert!(manifest.contains("TEST-KEY"), "test-key stamp: {manifest}");
    let stdin_issued = srv.request(&json!({"op": "deploy.issue", "input": issue_input}).to_string());
    assert_eq!(issued["receipt_hash"], stdin_issued["receipt_hash"]);
    let verify_input = json!({"manifest": manifest});
    let (ok, argv_verify) = call(&dir, "deploy.verify", &verify_input);
    assert!(ok && argv_verify["output"]["verdict"] == json!("MATCH"), "{argv_verify}");
    let stdin_verify = srv.request(&json!({"op": "deploy.verify", "input": verify_input}).to_string());
    assert_eq!(argv_verify["receipt_hash"], stdin_verify["receipt_hash"]);
    // Tamper denial: verdict UNKNOWN, never MATCH.
    let tampered = manifest.replacen("lane-l-test", "lane-l-tesu", 1);
    let (ok, tamper_resp) = call(&dir, "deploy.verify", &json!({"manifest": tampered}));
    assert!(ok && tamper_resp["output"]["verdict"] == json!("UNKNOWN"), "{tamper_resp}");
    // Missing key file is a receipted dispatch denial, not a default key.
    let (ok, no_key) = call(&dir, "deploy.issue",
        &json!({"operator_name": "lane-l-test", "key_file": "/nonexistent/key"}));
    assert!(!ok && no_key["ok"] == json!(false), "{no_key}");

    // Row 75: organelle through the host pipeline on both transports.
    let org_input = json!({"op": "verify", "input": {}});
    let (ok, argv_org) = call(&dir, "organelle.call", &org_input);
    assert!(ok, "{argv_org}");
    assert_eq!(argv_org["output"]["output"]["verified"], json!(true));
    assert!(argv_org["output"]["receipt_chain"].as_u64().unwrap() >= 1);
    let stdin_org = srv.request(&json!({"op": "organelle.call", "input": org_input}).to_string());
    assert_eq!(argv_org["receipt_hash"], stdin_org["receipt_hash"]);
    let (ok, got) = call(&dir, "organelle.call", &json!({"op": "get", "input": {"id": "L-73-1"}}));
    assert!(ok && got["output"]["output"]["found"] == json!(true), "{got}");
    // Denials: gated add with no claimed caps, and unknown op.
    let (ok, add_denied) = call(&dir, "organelle.call",
        &json!({"op": "add", "input": {"kind": "constitution", "entry": {"id": "L-75-X"}}}));
    assert!(!ok && add_denied["ok"] == json!(false), "{add_denied}");
    let (ok, unknown) = call(&dir, "organelle.call", &json!({"op": "frobnicate", "input": {}}));
    assert!(!ok && unknown["ok"] == json!(false), "{unknown}");

    // SIGKILL the serve process; durable store re-derives the same
    // context hash and the manifest still verifies MATCH.
    srv.child.kill().unwrap();
    srv.child.wait().unwrap();
    let (ok, after_ctx) = call(&dir, "context.build", &ctx_input);
    assert!(ok);
    assert_eq!(after_ctx["output"]["hash"], argv_ctx["output"]["hash"]);
    let (ok, after_verify) = call(&dir, "deploy.verify", &verify_input);
    assert!(ok && after_verify["output"]["verdict"] == json!("MATCH"), "{after_verify}");

    let _ = std::fs::remove_dir_all(&dir);
}
