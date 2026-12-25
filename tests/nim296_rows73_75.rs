//! nim296 rows 73-75 integration: public-API e2e. One sequential test:
//! CANON_DIR / PL_BIN are process-global.
//! 73 context receipt determinism (real build, twice, empty store)
//! 74 signed deployment manifest verify + tamper -> Unknown (test key only)
//! 75 canon organelle registers and serves through host with receipts
use canon::deploy::{self, Verdict};
use ed25519_dalek::SigningKey;
use organelle_host::{CallContext, Host};
use rand_core::OsRng;

#[test]
fn rows73_75_public_api_e2e() {
    let dir = std::env::temp_dir().join(format!("canon-nim296-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // SAFETY: single test in this binary; env set before any canon call.
    unsafe {
        std::env::set_var("CANON_DIR", &dir);
        std::env::set_var("PL_BIN", "/nonexistent/pl");
    }

    // Row 73: identical inputs -> byte-identical receipt body + hash.
    let a = canon::context::build("nim296").expect("receipt a");
    let b = canon::context::build("nim296").expect("receipt b");
    assert_eq!(a.body, b.body, "receipt body deterministic");
    assert_eq!(a.hash, b.hash);
    assert_eq!(a.hash.len(), 64);
    // Different project -> different receipt (hash actually covers body).
    let c = canon::context::build("other-project").expect("receipt c");
    assert_ne!(a.hash, c.hash);

    // Row 74: test-key manifest verifies Match; tamper -> Unknown, never Match.
    let key = SigningKey::generate(&mut OsRng);
    let manifest = deploy::issue_manifest("nim296-test", &key).expect("issue");
    assert!(manifest.contains("TEST-KEY"), "test-key stamp present");
    assert_eq!(deploy::verify_manifest(&manifest).verdict, Verdict::Match);
    let tampered = manifest.replacen("nim296-test", "nim296-tesu", 1);
    assert_ne!(tampered, manifest);
    assert_eq!(deploy::verify_manifest(&tampered).verdict, Verdict::Unknown);
    assert_eq!(deploy::verify_manifest("not json").verdict, Verdict::Unknown);

    // Row 75: organelle registers on real host, verify op serves, receipts chain.
    let host = Host::new();
    host.register(canon::organelle::organelle()).expect("register canon");
    let ctx = CallContext::new("nim296", vec![]);
    let v = host.call(&ctx, "ca", "verify", serde_json::json!({})).expect("verify op");
    assert_eq!(v.output["verified"], true);
    let miss = host
        .call(&ctx, "ca", "get", serde_json::json!({"id": "NOPE-296"}))
        .expect("get op");
    assert_eq!(miss.output["found"], false);
    assert!(host.verify_chain().expect("receipt chain") >= 2);

    let _ = std::fs::remove_dir_all(&dir);
}
