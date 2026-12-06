//! M07 production-path case: signed lineage through the real store
//! files — append_signed writes, Canon::open_verified verifies, and a
//! full chain-rewrite attack on the file is refused by the signature
//! layer even though the hash layer accepts it.
use canon::api::Canon;
use canon::lineage::LineageReport;
use canon::store;
use ed25519_dalek::SigningKey;
use serde_json::{Map, Value};

fn decision(id: &str, text: &str, supersedes: Option<&str>) -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("kind".into(), Value::String("decision".into()));
    m.insert("id".into(), Value::String(id.into()));
    m.insert("question".into(), Value::String(format!("question for {id}")));
    m.insert("decision".into(), Value::String(text.into()));
    m.insert("alternatives".into(), Value::String("none recorded".into()));
    m.insert("reason".into(), Value::String("test lineage".into()));
    m.insert("evidence".into(), Value::String("this test".into()));
    m.insert("status".into(), Value::String("decided".into()));
    if let Some(s) = supersedes {
        m.insert("supersedes".into(), Value::String(s.into()));
    }
    m
}

#[test]
fn signed_lineage_round_trip_and_rewrite_attack() {
    let dir = tempfile::tempdir().unwrap();
    // SAFETY: set once, before any store access, in this test process.
    unsafe { std::env::set_var("CANON_DIR", dir.path()) };
    let key = SigningKey::from_bytes(&[7u8; 32]);
    let vk = key.verifying_key();

    store::append_signed("decisions", decision("D-1", "first", None), &key).unwrap();
    store::append_signed("decisions", decision("D-2", "second", Some("D-1")), &key).unwrap();
    store::append_signed("decisions", decision("D-3", "third", None), &key).unwrap();
    // A supersession record through the plain (unsigned) append path.
    let mut sup = Map::new();
    sup.insert("kind".into(), Value::String("supersession".into()));
    sup.insert("from".into(), Value::String("D-1".into()));
    sup.insert("to".into(), Value::String("D-2".into()));
    sup.insert("reason".into(), Value::String("test lineage".into()));
    store::append("supersessions", sup).unwrap();

    let (_canon, report) = Canon::open_verified(&vk).unwrap();
    assert_eq!(report, LineageReport { verified_signed: 3, unsigned: 1 });

    // Rewrite attack on the decisions file: forge D-2's text, recompute
    // its hash, repair D-3's prev_hash + hash. The hash chain verifies;
    // the signed lineage must not.
    let path = dir.path().join("decisions.jsonl");
    let text = std::fs::read_to_string(&path).unwrap();
    let mut entries: Vec<Map<String, Value>> = text
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str::<Value>(l).unwrap().as_object().unwrap().clone())
        .collect();
    entries[1].insert("decision".into(), Value::String("forged".into()));
    let mut prev = entries[0]["hash"].as_str().unwrap().to_string();
    for e in entries.iter_mut().skip(1) {
        e.insert("prev_hash".into(), Value::String(prev.clone()));
        let mut no_hash = e.clone();
        no_hash.remove("hash");
        no_hash.remove("sig");
        no_hash.remove("key_id");
        let h = canon::cjson::hash_record(&Value::Object(no_hash)).unwrap();
        e.insert("hash".into(), Value::String(h.clone()));
        prev = h;
    }
    let forged: String = entries
        .iter()
        .map(|e| canon::cjson::canonical(&Value::Object(e.clone())).unwrap())
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    std::fs::write(&path, forged).unwrap();

    Canon::open().expect("hash layer alone is fooled by the rewrite");
    match Canon::open_verified(&vk) {
        Ok(_) => panic!("signature layer must refuse the rewrite"),
        Err(e) => assert!(e.to_string().contains("signature does not verify"), "got {e}"),
    }
}
