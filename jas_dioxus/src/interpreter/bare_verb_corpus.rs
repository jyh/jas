//! TEST ONLY: THE BARE-VERB LAW's shared corpus (STATUS-jas row 378).
//!
//! The schema closes the set of bare-string effects
//! (`schema/action.schema.json`, `$defs.effect`). In every runner a bare verb
//! `V` does exactly what its one-key form `{V: null}` does, and the one-key
//! form does something on the case's setup unless the runner declares `V` a
//! no-op for itself, with a reason. `test_fixtures/bare_verbs/bare_verbs.json`
//! holds one setup per verb; the reference, Swift and both Rust runners (the
//! engine's `run_batch`, the web's `run_yaml_effects_named`) read it.
//!
//! Row 376 is the defect this exists for: the web runner's bare branch
//! returned having done nothing for every bare verb it did not name, while
//! the one-key arms below it worked. A check that an ARM EXISTS reads green
//! under that defect; only running both forms side by side sees it.
//!
//! The verb list is DERIVED from the schema, never from the corpus.

// Its readers are the engine's arm (`panel_behavior`, behind `ffi`) and the
// web's (`renderer`, behind `web`). A test build with neither feature (the
// native-core lane's `--no-default-features --lib`) compiles this module with
// no reader; that build is the only one this allow is for.
#![cfg_attr(not(any(feature = "ffi", feature = "web")), allow(dead_code))]

use serde_json::Value;

fn root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn read_json(rel: &str) -> Value {
    let path = root().join(rel);
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("parse {}: {e}", path.display()))
}

/// `test_fixtures/<rel>`, parsed. The corpus-completeness gate reads a
/// `read_fixture("<family>/<file>")` call as this runner's claim on the file.
fn read_fixture(rel: &str) -> Value {
    read_json(&format!("test_fixtures/{rel}"))
}

/// The SVG text of `test_fixtures/svg/<name>`.
pub(crate) fn svg(name: &str) -> String {
    let path = root().join("test_fixtures/svg").join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

/// The string enum of `$defs.effect`: the bare verbs the schema declares.
pub(crate) fn schema_bare_verbs() -> Vec<String> {
    let schema = read_json("schema/action.schema.json");
    let enums: Vec<&Vec<Value>> = schema["$defs"]["effect"]["oneOf"].as_array()
        .expect("$defs.effect.oneOf")
        .iter()
        .filter(|b| b["type"] == "string")
        .filter_map(|b| b["enum"].as_array())
        .collect();
    assert_eq!(enums.len(), 1, "one string branch in $defs.effect");
    enums[0].iter().map(|v| v.as_str().expect("a string verb").to_string()).collect()
}

/// The corpus's cases, one per schema verb IN SCHEMA ORDER, after refusing a
/// schema verb with no case, a case for a verb the schema does not declare, a
/// duplicate, a setup that is not one-key effects only (or that dispatches),
/// and a no-op declaration for an unknown port or without a reason.
pub(crate) fn checked_cases() -> Vec<Value> {
    let corpus = read_fixture("bare_verbs/bare_verbs.json");
    let verbs = schema_bare_verbs();
    assert!(verbs.len() >= 8, "CONTROL: the derivation reads the schema's verbs: {verbs:?}");
    let cases = corpus["cases"].as_array().expect("cases").clone();
    let cased: Vec<String> = cases.iter()
        .map(|c| c["verb"].as_str().expect("a case names its verb").to_string())
        .collect();
    let mut dupes: Vec<&String> = cased.iter()
        .filter(|v| cased.iter().filter(|w| w == v).count() > 1).collect();
    dupes.dedup();
    assert!(dupes.is_empty(), "duplicate cases: {dupes:?}");
    let missing: Vec<&String> = verbs.iter().filter(|v| !cased.contains(v)).collect();
    let foreign: Vec<&String> = cased.iter().filter(|v| !verbs.contains(v)).collect();
    assert!(missing.is_empty(), "schema bare verbs with no case in bare_verbs.json: {missing:?}");
    assert!(foreign.is_empty(), "cases for verbs the schema does not declare bare: {foreign:?}");
    let ports: Vec<&str> = corpus["ports"].as_array().expect("ports").iter()
        .filter_map(Value::as_str).collect();
    for c in &cases {
        let verb = c["verb"].as_str().unwrap();
        for eff in setup(c).iter().chain(then(c).iter()) {
            let one_key = eff.as_object().is_some_and(|m| m.len() == 1);
            assert!(one_key, "{verb}: a setup effect is a one-key object: {eff}");
            assert!(eff.get("dispatch").is_none(), "{verb}: a setup never dispatches: {eff}");
        }
        for (port, why) in c["no_op"].as_object().expect("no_op") {
            assert!(ports.contains(&port.as_str()), "{verb}: no_op names an unknown port {port}");
            assert!(why.as_str().is_some_and(|s| !s.trim().is_empty()), "{verb}: {port}'s no-op gives no reason");
        }
    }
    verbs.iter()
        .map(|v| cases.iter().find(|c| c["verb"] == v.as_str()).unwrap().clone())
        .collect()
}

pub(crate) fn setup(case: &Value) -> Vec<Value> {
    case["setup"].as_array().cloned().unwrap_or_default()
}

pub(crate) fn then(case: &Value) -> Vec<Value> {
    case.get("then").and_then(Value::as_array).cloned().unwrap_or_default()
}

/// The three subject batches: nothing, `{V: null}`, `V`, each followed by `then`.
pub(crate) fn subjects(case: &Value) -> [Vec<Value>; 3] {
    let verb = case["verb"].as_str().unwrap();
    let mut keyed = serde_json::Map::new();
    keyed.insert(verb.to_string(), Value::Null);
    let tail = then(case);
    let with = |head: Vec<Value>| head.into_iter().chain(tail.iter().cloned()).collect();
    [with(vec![]), with(vec![Value::Object(keyed)]), with(vec![Value::String(verb.to_string())])]
}

/// The document's test JSON, its artboard ids read positionally: an open mints
/// an id for a file that declares none, fresh per open (and a revert reopens),
/// and the id is not a bare verb's business.
pub(crate) fn document_json(doc: &crate::document::document::Document) -> Value {
    let mut v: Value = serde_json::from_str(&crate::geometry::test_json::document_to_test_json(doc))
        .expect("test JSON parses");
    if let Some(boards) = v.get_mut("artboards").and_then(Value::as_array_mut) {
        for (i, b) in boards.iter_mut().enumerate() {
            if b.get("id").is_some() {
                b["id"] = Value::String(format!("<artboard {i}>"));
            }
        }
    }
    v
}

/// The top-level keys on which two fingerprints differ, with both values.
fn differing(a: &Value, b: &Value) -> String {
    let (Some(a), Some(b)) = (a.as_object(), b.as_object()) else { return format!("{a} vs {b}") };
    let mut keys: Vec<&String> = a.keys().chain(b.keys()).collect();
    keys.sort();
    keys.dedup();
    keys.into_iter()
        .filter(|k| a.get(*k) != b.get(*k))
        .map(|k| format!("{k}: {} vs {}", a.get(k).unwrap_or(&Value::Null), b.get(k).unwrap_or(&Value::Null)))
        .collect::<Vec<_>>()
        .join("; ")
}

/// THE LAW over one case's three fingerprints, for `port`: `Err` names the
/// clause that failed and the keys that differ.
pub(crate) fn law(port: &str, case: &Value, nothing: &Value, keyed: &Value, bare: &Value) -> Result<(), String> {
    let verb = case["verb"].as_str().unwrap();
    if bare != keyed {
        return Err(format!("{port}: bare `{verb}` and `{{{verb}: null}}` leave different states: {}",
                           differing(bare, keyed)));
    }
    if case["no_op"].get(port).is_some() {
        if keyed != nothing {
            return Err(format!("{port}: `{verb}` is declared a no-op here and changed state: {}",
                               differing(keyed, nothing)));
        }
    } else if keyed == nothing {
        return Err(format!("{port}: `{{{verb}: null}}` changed nothing on its setup, so the law is \
                            vacuous for it: fix the setup, or declare a no-op with a reason"));
    }
    Ok(())
}

/// Run [`law`] over every case and fail ONCE, naming every verb that broke it
/// (a per-verb verdict, so a mutant's kill set is readable).
pub(crate) fn assert_all(port: &str, cases: &[Value], outcomes: impl Fn(&Value) -> [Value; 3]) {
    let failures: Vec<String> = cases.iter()
        .filter_map(|c| {
            let [nothing, keyed, bare] = outcomes(c);
            law(port, c, &nothing, &keyed, &bare).err()
        })
        .collect();
    assert_eq!(cases.len(), schema_bare_verbs().len(), "{port}: every schema verb ran");
    assert!(failures.is_empty(), "{} of {} bare verbs break the law:\n{}",
            failures.len(), cases.len(), failures.join("\n"));
}
