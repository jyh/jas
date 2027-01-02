//! The `preferences` namespace: the bundle's defaults
//! (`workspace/preferences.yaml`, compiled into `workspace.json`) with the
//! user's overrides applied (STATUS-jas item 37). Mirrors the reference's
//! `StateStore.preferences` / `toggle_preference_member`.
//!
//! The overrides are per thread: the app's UI thread (web and desktop) and the
//! engine each run on one, and a test thread sees only its own. The web app
//! saves them across launches through `set_persist_hook` and imports them with
//! `load_overrides_json` before anything reads state (`AppState::new`).

use std::cell::RefCell;
use std::collections::BTreeMap;

use serde_json::Value;

thread_local! {
    static OVERRIDES: RefCell<BTreeMap<String, Value>> = RefCell::new(BTreeMap::new());
    static PERSIST: RefCell<Option<fn(&str)>> = const { RefCell::new(None) };
}

/// This thread's overrides as JSON (dotted key -> value), the form an app
/// saves across launches.
pub fn overrides_json() -> String {
    OVERRIDES.with(|o| serde_json::to_string(&*o.borrow()).unwrap_or_else(|_| "{}".into()))
}

/// Replace this thread's overrides with a saved set, at launch. An unreadable
/// save loads as no overrides (the bundle), never a crash.
pub fn load_overrides_json(json: &str) {
    let loaded: BTreeMap<String, Value> = serde_json::from_str(json).unwrap_or_default();
    OVERRIDES.with(|o| *o.borrow_mut() = loaded);
}

/// The app's save, called with `overrides_json()` after every write (the web
/// app installs a localStorage write; nothing installed, nothing saved).
pub fn set_persist_hook(hook: Option<fn(&str)>) {
    PERSIST.with(|p| *p.borrow_mut() = hook);
}

fn bundled() -> Value {
    crate::interpreter::workspace::Workspace::load()
        .and_then(|ws| ws.data().get("preferences").cloned())
        .unwrap_or(Value::Null)
}

fn at<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
    key.split('.').try_fold(v, |node, p| node.get(p))
}

/// The bundle's preferences with this thread's overrides applied; Null when
/// there is no bundle.
pub fn current() -> Value {
    let mut prefs = bundled();
    if prefs.is_null() {
        return prefs;
    }
    OVERRIDES.with(|o| {
        for (key, value) in o.borrow().iter() {
            let mut node = &mut prefs;
            let parts: Vec<&str> = key.split('.').collect();
            for p in &parts[..parts.len() - 1] {
                node = &mut node[*p];
            }
            node[parts[parts.len() - 1]] = value.clone();
        }
    });
    prefs
}

/// Add `value` to the LIST preference at `key` when absent, remove it when
/// present, as an override; an override equal to the bundle's default is
/// dropped. Refuses (false) a key the bundle does not declare as a list.
pub fn toggle_member(key: &str, value: &Value) -> bool {
    let bundle = bundled();
    let Some(Value::Array(default)) = at(&bundle, key) else { return false };
    let Some(Value::Array(current)) = at(&current(), key).cloned() else { return false };
    let next: Vec<Value> = if current.contains(value) {
        current.into_iter().filter(|v| v != value).collect()
    } else {
        current.into_iter().chain(std::iter::once(value.clone())).collect()
    };
    write(key, Value::Array(next), &Value::Array(default.clone()));
    true
}

/// Give the preference at `key` a value, as an override. Refuses (false) a key
/// that the bundle does not declare, or a value of another kind than its own:
/// a yes or no, a number, or a text.
pub fn set(key: &str, value: &Value) -> bool {
    let bundle = bundled();
    let Some(default) = at(&bundle, key) else { return false };
    let same_kind = match default {
        Value::Bool(_) => value.is_boolean(),
        Value::Number(_) => value.is_number(),
        Value::String(_) => value.is_string(),
        _ => false,
    };
    if same_kind {
        write(key, value.clone(), default);
    }
    same_kind
}

fn write(key: &str, next: Value, default: &Value) {
    let plain = next == *default || next.is_number() && next.as_f64() == default.as_f64();
    OVERRIDES.with(|o| {
        let mut o = o.borrow_mut();
        if plain {
            o.remove(key);
        } else {
            o.insert(key.to_string(), next);
        }
    });
    if let Some(save) = PERSIST.with(|p| *p.borrow()) {
        save(&overrides_json());
    }
}

/// `state.brushes_open_libraries` at startup (state.yaml; STATUS-jas item
/// 37): one open, expanded section per slug of
/// `preferences.brushes.persistent_libraries`, in order, or the declared
/// fallback when the list is empty. Mirrors the reference's
/// `open_libraries_at_launch`; shared fixture
/// `test_fixtures/preferences/open_libraries_at_launch.json`.
pub fn open_libraries_at_launch(slugs: &Value) -> Value {
    let mut slugs: Vec<&str> = slugs.as_array()
        .map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
    if slugs.is_empty() {
        slugs.push("default_brushes");
    }
    Value::Array(slugs.into_iter()
        .map(|s| serde_json::json!({"id": s, "collapsed": false})).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(v: &Value) -> Vec<Value> {
        at(v, "brushes.persistent_libraries").and_then(Value::as_array).cloned().unwrap_or_default()
    }

    #[test]
    fn the_persistent_toggle_runs_its_yaml_and_the_menu_check_follows() {
        let ws = crate::interpreter::workspace::Workspace::load().expect("the bundle");
        let effects = ws.actions()["toggle_brush_library_persistent"]["effects"]
            .as_array().cloned().expect("the action's effects");
        let bundled = list(&bundled());
        assert!(!bundled.is_empty(), "the control: the bundle names a persistent library");
        let lib = Value::String("a_library_not_in_the_bundle".into());
        let mut store = crate::interpreter::state_store::StateStore::new();
        let ctx = serde_json::json!({"panel": {"selected_library": lib}});
        crate::interpreter::effects::run_effects(&effects, &ctx, &mut store, None, None, None, None);
        let mut with = bundled.clone();
        with.push(lib.clone());
        assert_eq!(list(&current()), with, "toggled on");
        crate::interpreter::effects::run_effects(&effects, &ctx, &mut store, None, None, None, None);
        assert_eq!(list(&current()), bundled, "toggled off: the override is dropped");
        assert_eq!(list(&super::bundled()), bundled, "the bundle is never written");
    }

    /// STATUS-jas item 7: the shared corpus case for the toggle
    /// (`test_fixtures/preference_actions/`), each case from no overrides.
    /// `bundle[N]` and the `expected` forms are derived from the bundle.
    #[test]
    fn the_preference_action_corpus_holds() {
        let ws = crate::interpreter::workspace::Workspace::load().expect("the bundle");
        let raw = include_str!(concat!("../../../test_fixtures/",
                                       "preference_actions/toggle_brush_library_persistent.json"));
        let fx: Value = serde_json::from_str(raw).unwrap();
        let cases = fx["cases"].as_array().unwrap();
        assert!(cases.len() >= 4, "the fixture is not vacuous");
        let bundled = list(&bundled());
        for case in cases {
            let name = &case["name"];
            let sel = match case["selected_library"].as_str().unwrap() {
                s if s.starts_with("bundle[") => {
                    let n: usize = s["bundle[".len()..s.len() - 1].parse().unwrap();
                    bundled.get(n).cloned().unwrap_or_else(|| panic!("{name}: the bundle has no {s}"))
                }
                s => Value::String(s.into()),
            };
            load_overrides_json("{}");
            let mut store = crate::interpreter::state_store::StateStore::new();
            let ctx = serde_json::json!({"panel": {"selected_library": sel}});
            for a in case["actions"].as_array().unwrap() {
                let effects = ws.actions()[a["action"].as_str().unwrap()]["effects"]
                    .as_array().cloned().expect("the action's effects");
                crate::interpreter::effects::run_effects(&effects, &ctx, &mut store, None, None, None, None);
            }
            let want: Vec<Value> = match case["expected"].as_str().unwrap() {
                "bundle" => bundled.clone(),
                "bundle + selected" => bundled.iter().cloned().chain([sel.clone()]).collect(),
                "bundle - selected" => bundled.iter().filter(|v| **v != sel).cloned().collect(),
                other => panic!("{name}: unknown expected form {other}"),
            };
            assert_eq!(list(&current()), want, "{name}");
        }
        load_overrides_json("{}");
    }

    /// The launch half (state.yaml: `brushes_open_libraries` is initialised
    /// at startup from the preference), against the shared fixture.
    #[test]
    fn open_libraries_at_launch_matches_the_shared_fixture() {
        let raw = include_str!(concat!("../../../test_fixtures/", "preferences/open_libraries_at_launch.json"));
        let fx: Value = serde_json::from_str(raw).unwrap();
        let cases = fx["cases"].as_array().unwrap();
        assert!(cases.len() >= 4, "the fixture is not vacuous");
        for case in cases {
            assert_eq!(open_libraries_at_launch(&case["persistent_libraries"]), case["expected"], "{}", case["name"]);
        }
    }

    #[test]
    fn the_state_defaults_open_the_current_preferences_libraries() {
        let ws = crate::interpreter::workspace::Workspace::load().expect("the bundle");
        let open = |ws: &crate::interpreter::workspace::Workspace| ws.state_defaults()["brushes_open_libraries"].clone();
        assert_eq!(open(&ws), serde_json::json!([{"id": "default_brushes", "collapsed": false}]), "the bundle");
        let lib = serde_json::json!("a_library_not_in_the_bundle");
        assert!(toggle_member("brushes.persistent_libraries", &lib));
        let got = open(&ws);
        assert!(toggle_member("brushes.persistent_libraries", &lib), "restore");
        assert_eq!(got, serde_json::json!([
            {"id": "default_brushes", "collapsed": false},
            {"id": "a_library_not_in_the_bundle", "collapsed": false}]), "the override is read");
    }

    thread_local! {
        static SAVED: RefCell<Vec<String>> = RefCell::new(Vec::new());
    }
    fn save_hook(json: &str) {
        SAVED.with(|s| s.borrow_mut().push(json.to_string()));
    }

    /// Persistence across launches: every write hands the overrides to the
    /// app's hook, and a launch imports what was saved.
    #[test]
    fn the_overrides_round_trip_through_the_apps_storage() {
        set_persist_hook(Some(save_hook));
        let lib = serde_json::json!("a_library_saved_across_launches");
        assert!(toggle_member("brushes.persistent_libraries", &lib));
        let saved = SAVED.with(|s| s.borrow().last().cloned()).expect("the toggle saved");
        set_persist_hook(None);
        load_overrides_json("{}");
        assert!(!list(&current()).contains(&lib), "the control: a fresh launch without the save");
        load_overrides_json(&saved);
        assert!(list(&current()).contains(&lib), "the save restores the override");
        load_overrides_json("garbage{{{");
        assert_eq!(list(&current()), list(&bundled()), "an unreadable save is the bundle, not a crash");
        assert_eq!(overrides_json(), "{}");
    }

    /// View > Smart Snapping and the OK of Snapping Distance, by their YAML: what
    /// the shell says to the tools follows them.
    #[test]
    fn smart_snapping_and_its_distance_are_followed() {
        use crate::document::snap::Snapping;
        let ws = crate::interpreter::workspace::Workspace::load().unwrap();
        let run = |action: &str, params: Value| {
            let effects = ws.data()["actions"][action]["effects"].as_array().unwrap().clone();
            let ctx = serde_json::json!({ "preferences": current(), "param": params });
            crate::interpreter::effects::run_effects(&effects, &ctx, &mut crate::interpreter::state_store::StateStore::new(), None, None, None, None);
        };
        load_overrides_json("{}");
        let reach = || Snapping::now(false, false).map(|s| s.reach);
        assert_eq!(reach(), Some(8.0));
        assert_eq!(Snapping::now(true, false), None, "its key is held");
        for (typed, kept) in [(20.0, 20.0), (0.0, 1.0), (400.0, 50.0), (8.0, 8.0)] {
            run("snapping_distance_confirm", serde_json::json!({ "distance": typed }));
            assert_eq!(reach(), Some(kept), "{typed}");
        }
        run("toggle_smart_snapping", serde_json::json!({}));
        assert_eq!(reach(), None);
        run("toggle_smart_snapping", serde_json::json!({}));
        assert_eq!(reach(), Some(8.0));
        load_overrides_json("{}");
    }

    /// `preferences.set`, against the shared cases: each from no overrides.
    #[test]
    fn a_preference_takes_a_value_of_its_own_kind() {
        let raw = include_str!(concat!("../../../test_fixtures/", "preferences/set.json"));
        let fx: Value = serde_json::from_str(raw).unwrap();
        let cases = fx["cases"].as_array().unwrap();
        assert!(cases.len() >= 8, "the fixture is not vacuous");
        for case in cases {
            load_overrides_json("{}");
            let mut store = crate::interpreter::state_store::StateStore::new();
            for effect in case["effects"].as_array().unwrap() {
                // The preferences stand in the scope that the host builds.
                let ctx = serde_json::json!({ "preferences": current() });
                crate::interpreter::effects::run_effects(std::slice::from_ref(effect), &ctx, &mut store, None, None, None, None);
            }
            let got: Value = serde_json::from_str(&overrides_json()).unwrap();
            assert_eq!(got, case["overrides"], "{}", case["name"]);
        }
        load_overrides_json("{}");
    }

    #[test]
    fn the_toggle_refuses_a_key_that_is_not_a_bundled_list() {
        let before = current();
        assert!(!toggle_member("viewport.zoom_step", &serde_json::json!(2)));
        assert!(!toggle_member("brushes.no_such_list", &serde_json::json!("x")));
        assert_eq!(current(), before);
    }
}
