//! The Boolean panel's 14 effect keys, web-free (W2b-13).
//!
//! Before this module the web handled these keys in `renderer.rs`, through
//! three `AppState` functions, so the engine refused every Boolean button
//! with `UnknownEffect`. The functions read nothing but the model and the
//! option fields, which the engine store already holds as `state.boolean_*`.
//! So they are EXTRACTED here. The web's `AppState` functions call [`run`]
//! with the options of its own panel mirror, and the engine's `EngineHost`
//! calls it with [`options_from_store`].
//!
//! ⛔ S7: [`run`] NEVER BRACKETS. Its `Controller` callees self-bracket when
//! no transaction is open and JOIN one that is, so on the engine path the
//! batch's `snapshot` owns the step.
//!
//! Not here: the panel MENU's four keys (make, release, repeat, reset) and
//! `open_boolean_options`, which no button reaches (census 2b-iii §3a). The
//! panel-menu door does reach them: `EngineHost` hosts make, release and
//! repeat itself (row 205), reset is a `set:` the runner applies, and the
//! dialog opens through the runner's `open_dialog` arm.

use serde_json::Value;

use crate::document::controller::{BooleanOptions, Controller};
pub use crate::document::boolean_ops::Told;
use crate::document::model::Model;
use crate::geometry::live::CompoundOperation;

use super::state_store::StateStore;

/// The keys [`run`] hosts: 9 destructive, 4 compound-creating, and expand.
pub const KEYS: [&str; 14] = [
    "boolean_union", "boolean_subtract_front", "boolean_intersection", "boolean_exclude",
    "boolean_divide", "boolean_trim", "boolean_merge", "boolean_crop", "boolean_subtract_back",
    "boolean_union_compound", "boolean_subtract_front_compound",
    "boolean_intersection_compound", "boolean_exclude_compound",
    "expand_compound_shape",
];

const DESTRUCTIVE: [&str; 9] = ["union", "subtract_front", "intersection", "exclude",
                                "divide", "trim", "merge", "crop", "subtract_back"];

/// What one key does.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BooleanKey {
    /// `boolean_<op>`: the op name `Controller::apply_destructive_boolean` takes.
    Destructive(&'static str),
    /// `boolean_<op>_compound`: a live compound shape (Alt+click on a shape mode).
    Compound(CompoundOperation),
    /// `expand_compound_shape`.
    Expand,
}

impl BooleanKey {
    pub fn from_key(key: &str) -> Option<Self> {
        if key == "expand_compound_shape" {
            return Some(Self::Expand);
        }
        let op = key.strip_prefix("boolean_")?;
        if let Some(base) = op.strip_suffix("_compound") {
            return Some(Self::Compound(match base {
                "union" => CompoundOperation::Union,
                "subtract_front" => CompoundOperation::SubtractFront,
                "intersection" => CompoundOperation::Intersection,
                "exclude" => CompoundOperation::Exclude,
                _ => return None,
            }));
        }
        DESTRUCTIVE.iter().find(|d| **d == op).map(|d| Self::Destructive(d))
    }
}

/// The two Boolean Options, as the engine store holds them (`state.boolean_*`,
/// seeded from the bundle). An absent or mistyped key takes the default, which
/// is the bundle's default.
pub fn options_from_store(store: &StateStore) -> BooleanOptions {
    let flag = |k: &str| matches!(store.get(k), Value::Bool(true));
    BooleanOptions {
        remove_redundant_points: flag("boolean_remove_redundant_points"),
        divide_remove_unpainted: flag("boolean_divide_remove_unpainted"),
    }
}

/// Run `key` on the model's selection. Returns false for a key this module
/// does not host. Never opens or closes a transaction (S7).
pub fn run(model: &mut Model, key: &str, options: &BooleanOptions) -> bool {
    run_and_tell(model, key, options).0
}

/// [`run`], and what the artist is told about it (DIALOGS.md, *Notices*).
pub fn run_and_tell(model: &mut Model, key: &str, options: &BooleanOptions) -> (bool, Option<Told>) {
    let told = match BooleanKey::from_key(key) {
        Some(BooleanKey::Destructive(op)) => Controller::apply_destructive_boolean(model, op, options),
        Some(BooleanKey::Compound(op)) => Controller::make_compound_shape_with_op(model, op),
        Some(BooleanKey::Expand) => {
            Controller::expand_compound_shape(model);
            None
        }
        None => return (false, None),
    };
    (true, told)
}

/// The dialog that tells it: `workspace/dialogs/boolean_left_out_notice.yaml`,
/// where the words are.
pub const NOTICE: &str = "boolean_left_out_notice";

/// Open the notice in the engine's store.
pub fn tell(store: &mut StateStore, model: &mut Model, told: Option<Told>) {
    let Some(told) = told else { return };
    let Some(ws) = super::workspace::Workspace::load() else { return };
    if let Some(dialog) = ws.dialog(NOTICE) {
        let params = told.params().into_iter().collect();
        super::effects::open_dialog_in(NOTICE, dialog, Some(params), None, &Value::Null, store, Some(model));
    }
}

/// Expand's predicate, `active_document.selection_has_compound_shape`: is any
/// selected element a COMPOUND SHAPE? It is the ONE definition. The web view
/// (`build_active_document_view`) and the engine's scope
/// (`panel_scope::document_facts`) both call it.
///
/// ⛔ Not "any `Element::Live`". A symbol reference, a recorded element and a
/// generated element are `Live` too, and `expand_compound_shape` expands none of
/// them (W2b-13b, fork F-I; the spec, `transcripts/BOOLEAN.md:497`, says "a
/// compound shape"). A stale selection path is `false`, never a panic.
pub fn selection_has_compound_shape(doc: &crate::document::document::Document) -> bool {
    use crate::geometry::element::Element;
    use crate::geometry::live::LiveVariant;
    doc.selection.iter().any(|es| {
        matches!(doc.get_element(&es.path), Some(Element::Live(LiveVariant::CompoundShape(_))))
    })
}

/// The predicate of Release and Expand Compound Shape in the menu,
/// `active_document.selection_holds_compound_shape`: is there one they would take
/// apart? They reach through groups and pass over what is locked.
pub fn selection_holds_compound_shape(doc: &crate::document::document::Document) -> bool {
    !crate::document::controller::Controller::selected_compounds(doc).is_empty()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::document::controller::{BooleanOptions, Controller};
    use crate::document::model::Model;
    use crate::geometry::element::Element;
    use crate::interpreter::state_store::StateStore;
    use crate::document::test_fixture::{model_with, rect};

    /// Two OVERLAPPING squares, both selected, so every operation has
    /// something to do.
    fn overlapping() -> Model {
        model_with(vec![rect(0.0, 0.0, 10.0, 10.0), rect(5.0, 5.0, 10.0, 10.0)], &[0, 1])
    }

    fn top_level(m: &Model) -> Vec<Element> {
        match &m.document().layers[0] {
            Element::Layer(l) => l.children.iter().map(|c| (**c).clone()).collect(),
            other => panic!("not a layer: {other:?}"),
        }
    }

    /// The document's test-JSON with every minted id blanked: the engine and
    /// the oracle mint from entropy, so ids differ by construction (S6).
    fn shape(m: &Model) -> String {
        let j = crate::geometry::test_json::document_to_test_json(m.document());
        let mut out = String::new();
        let mut rest = j.as_str();
        while let Some(i) = rest.find("\"id\":\"") {
            out.push_str(&rest[..i + 6]);
            rest = &rest[i + 6..];
            let end = rest.find('"').expect("a closed id string");
            rest = &rest[end..];
        }
        out.push_str(rest);
        out
    }

    #[test]
    fn the_fourteen_keys_are_classified_and_nothing_else_is() {
        let destructive = ["union", "subtract_front", "intersection", "exclude",
                           "divide", "trim", "merge", "crop", "subtract_back"];
        let compound = ["union", "subtract_front", "intersection", "exclude"];
        for op in destructive {
            assert_eq!(BooleanKey::from_key(&format!("boolean_{op}")),
                       Some(BooleanKey::Destructive(op)), "{op}");
        }
        for op in compound {
            assert!(matches!(BooleanKey::from_key(&format!("boolean_{op}_compound")),
                             Some(BooleanKey::Compound(_))), "{op}");
        }
        assert_eq!(BooleanKey::from_key("expand_compound_shape"), Some(BooleanKey::Expand));
        assert_eq!(KEYS.len(), 14);
        assert!(KEYS.iter().all(|k| BooleanKey::from_key(k).is_some()));
        for no in ["boolean_divide_compound", "boolean_", "make_compound_shape",
                   "repeat_boolean_operation", "boolean_union_x"] {
            assert_eq!(BooleanKey::from_key(no), None, "{no}");
        }
    }

    #[test]
    fn options_come_from_the_stores_two_keys_and_fall_back_to_the_defaults() {
        assert_eq!(options_from_store(&StateStore::new()), BooleanOptions::default());
        let mut s = StateStore::new();
        s.set("boolean_remove_redundant_points", json!(false));
        s.set("boolean_divide_remove_unpainted", json!(true));
        assert_eq!(options_from_store(&s),
                   BooleanOptions { remove_redundant_points: false, divide_remove_unpainted: true });
    }

    /// The three keys that went change nothing, whatever an old store holds.
    #[test]
    fn the_keys_that_went_are_not_read() {
        let mut s = StateStore::new();
        s.set("boolean_precision", json!(5.0));
        s.set("boolean_apply_simplify_after_op", json!(true));
        s.set("boolean_simplify_precision", json!(5.0));
        assert_eq!(options_from_store(&s), BooleanOptions::default());
    }

    /// THE ORACLE: the web's own path, `Controller::apply_destructive_boolean`
    /// on a clone. Ids blanked.
    #[test]
    fn a_destructive_key_equals_the_controller_path() {
        let opts = BooleanOptions::default();
        for op in ["union", "intersection", "divide"] {
            let mut m = overlapping();
            let mut oracle = overlapping();
            assert!(run(&mut m, &format!("boolean_{op}"), &opts));
            oracle.with_txn(|o| {
                Controller::apply_destructive_boolean(o, op, &opts);
            });
            assert_eq!(shape(&m), shape(&oracle), "{op}");
            assert_ne!(shape(&m), shape(&overlapping()), "{op}: nothing happened");
        }
    }

    #[test]
    fn a_compound_key_makes_a_live_shape_and_expand_removes_it() {
        let mut m = overlapping();
        assert!(run(&mut m, "boolean_union_compound", &BooleanOptions::default()));
        assert!(top_level(&m).iter().any(|e| matches!(e, Element::Live(_))), "no compound made");
        assert!(run(&mut m, "expand_compound_shape", &BooleanOptions::default()));
        assert!(!top_level(&m).iter().any(|e| matches!(e, Element::Live(_))), "not expanded");
    }

    /// S7: a host function never brackets. Inside a caller's open
    /// transaction it JOINS it, so the caller still owns the step.
    #[test]
    fn a_host_run_inside_an_open_transaction_leaves_it_open() {
        for key in ["boolean_union", "boolean_union_compound"] {
            let mut m = overlapping();
            m.begin_txn();
            assert!(run(&mut m, key, &BooleanOptions::default()));
            assert!(m.in_txn(), "{key} closed its caller's transaction");
            m.commit_txn();
        }
    }

    /// W2b-13b, fork F-I. Expand is enabled for a COMPOUND SHAPE and for no
    /// other kind of `Live` element. The spec says "a compound shape"
    /// (`transcripts/BOOLEAN.md:497`), and `expand_compound_shape` expands only
    /// that variant. A symbol reference, a recorded element and a generated
    /// element are `Element::Live` too, and the old predicate enabled Expand
    /// for every one of them.
    #[test]
    fn the_expand_predicate_holds_for_a_compound_shape_and_no_other_live_kind() {
        use crate::geometry::element::CommonProps;
        use crate::geometry::live::{ElementRef, GeneratedElem, LiveVariant, RecordedElem,
                                    ReferenceElem};
        let mut m = overlapping();
        assert!(!selection_has_compound_shape(m.document()), "two plain rects");
        assert!(run(&mut m, "boolean_union_compound", &BooleanOptions::default()));
        assert!(selection_has_compound_shape(m.document()), "the compound shape just made");
        let others = [
            ("reference", LiveVariant::Reference(
                ReferenceElem::new(ElementRef("r1".into()), CommonProps::default()))),
            ("recorded", LiveVariant::Recorded(
                RecordedElem::new(vec![], vec![], CommonProps::default()))),
            ("generated", LiveVariant::Generated(
                GeneratedElem::new("c1".into(), json!({}), CommonProps::default()))),
        ];
        for (name, live) in others {
            let m = model_with(vec![Element::Live(live)], &[0]);
            assert_eq!(m.document().selection.len(), 1, "{name}: the fixture selected nothing");
            assert!(!selection_has_compound_shape(m.document()), "{name} is not a compound shape");
        }
        // A stale path is false, never a panic (Swift's comment names this case).
        let stale = model_with(vec![rect(0.0, 0.0, 1.0, 1.0)], &[7]);
        assert!(!selection_has_compound_shape(stale.document()), "a stale selection path");
    }

    /// The menu's Release and Expand reach through groups and pass over what is
    /// locked: they can be chosen exactly when they would do something. Swift twin:
    /// `theMenusCompoundRowsGoByWhatTheyWouldTakeApart`.
    #[test]
    fn the_menus_compound_rows_go_by_what_they_would_take_apart() {
        let compound = || { let mut m = overlapping(); assert!(run(&mut m, "boolean_union_compound", &BooleanOptions::default())); top_level(&m).remove(0) };
        let group = |e: Element| Element::Group(crate::geometry::element::GroupElem { children: vec![std::rc::Rc::new(e)], ..Default::default() });
        let lock = |mut e: Element| { e.common_mut().locked = true; e };
        for (name, element, holds) in [
            ("a rect", rect(0.0, 0.0, 1.0, 1.0), false),
            ("a compound shape", compound(), true),
            ("one in a group", group(compound()), true),
            ("one in a group in a group", group(group(compound())), true),
            ("a locked one", lock(compound()), false),
            ("a locked one in a group", group(lock(compound())), false),
            ("one in a locked group", lock(group(compound())), false),
        ] {
            let mut m = model_with(vec![element], &[0]);
            assert_eq!(selection_holds_compound_shape(m.document()), holds, "{name}");
            let before = m.document().layers.clone();
            run(&mut m, "expand_compound_shape", &BooleanOptions::default());
            assert_eq!(m.document().layers != before, holds, "{name}: Expand does something exactly then");
        }
    }

    #[test]
    fn an_unknown_key_is_declined_and_changes_nothing() {
        let mut m = overlapping();
        let before = shape(&m);
        assert!(!run(&mut m, "boolean_nope", &BooleanOptions::default()));
        assert_eq!(shape(&m), before);
    }

    /// Every sentence of DIALOGS.md, *Notices*, as the YAML makes it of what
    /// the operation tells.
    #[test]
    fn the_notice_says_what_the_page_says() {
        for (told, sentence) in [
            (Told::CannotCut("text"), "Nothing was changed: a text cannot cut."),
            (Told::CannotCut("line"), "Nothing was changed: a line cannot cut."),
            (Told::CannotCut("locked"), "Nothing was changed: a locked element cannot be used up."),
            (Told::CannotCut("nothing"), "Nothing was changed: an element that shows nothing cannot cut."),
            (Told::Texts(1), "A text cannot be joined or cut. It was left as it was."),
            (Told::Texts(3), "Texts cannot be joined or cut. They were left as they were."),
            (Told::CannotCut("far"), "Nothing was changed: an element that reaches farther than a million points cannot cut."),
            (Told::Far(1), "What reaches farther than a million points cannot be joined or cut. One element was left as it was."),
            (Told::Far(2), "What reaches farther than a million points cannot be joined or cut. Several elements were left as they were."),
            (Told::Lines(1), "A line cannot be part of a compound shape. It was left as it was."),
            (Told::Lines(2), "Lines cannot be part of a compound shape. They were left as they were."),
        ] {
            let (mut store, mut m) = (StateStore::new(), overlapping());
            tell(&mut store, &mut m, Some(told));
            assert_eq!(store.dialog_id(), Some(NOTICE));
            assert_eq!(store.get_dialog("detail"), &json!(sentence));
            assert!(!m.can_undo(), "the notice is no undo step");
        }
        let (mut store, mut m) = (StateStore::new(), overlapping());
        tell(&mut store, &mut m, None);
        assert_eq!(store.dialog_id(), None);
    }
}
