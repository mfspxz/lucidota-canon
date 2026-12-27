//! nim296 row 72 wire/production-E2E (night lane K): the `canon`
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
