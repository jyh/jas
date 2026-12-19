//! The scope a widget's expressions are evaluated in, shared by every widget
//! and every handler that keeps it.
//!
//! It is the JSON the expression language reads (`state`, `panel`,
//! `active_document`, `data`, …). Reading is as reading a `Value`. A clone is
//! the same scope, not a copy of it; changing one (a `foreach` binding its row)
//! makes a copy first, so nothing else sees the change.
//!
//! It was a plain `Value` until 2026-12-18, copied whole for each widget and
//! each handler on each repaint. The scope of a drawing of 1,000 shapes is
//! 300 KB, so one repaint in the browser took 1.6 s and 250 MB (row 566).

use serde_json::Value;
use std::ops::{Deref, DerefMut};
use std::rc::Rc;

#[derive(Clone, Debug, Default)]
pub struct Scope(Rc<Value>);

impl Deref for Scope {
    type Target = Value;
    fn deref(&self) -> &Value { &self.0 }
}

impl DerefMut for Scope {
    fn deref_mut(&mut self) -> &mut Value { Rc::make_mut(&mut self.0) }
}

impl From<Value> for Scope {
    fn from(v: Value) -> Self { Scope(Rc::new(v)) }
}

impl PartialEq for Scope {
    fn eq(&self, other: &Self) -> bool { Rc::ptr_eq(&self.0, &other.0) || self.0 == other.0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Every widget of a panel reads the one scope the panel was given, and the
    /// widgets of one row of a list the one that binds the row.
    #[test]
    fn a_layout_shares_the_scope_between_its_widgets() {
        let panel = json!({"content": {"type": "container", "children": [
            {"type": "text", "content": "a"}, {"type": "container", "children": [{"type": "text", "content": "b"}]},
            {"type": "container", "foreach": {"source": "rows", "as": "row"}, "do": {"type": "container", "children": [
                {"type": "text", "content": "{{row}}"}, {"type": "text", "content": "c"}]}}]}});
        let plan = super::super::panel_layout::render_plan(&panel, 200, 0, &json!({"rows": ["x", "y"]}));
        let mut scopes: Vec<*const Value> = plan.leaves.iter().map(|l| Rc::as_ptr(&l.ctx.0)).collect();
        assert_eq!(scopes.len(), 6, "two widgets, and two in each of two rows");
        scopes.sort();
        scopes.dedup();
        assert_eq!(scopes.len(), 3, "the panel's scope and one for each row");
    }

    #[test]
    fn a_clone_is_the_same_scope_until_one_is_changed() {
        let a = Scope::from(json!({"panel": {"weight": 1}}));
        let mut b = a.clone();
        assert!(Rc::ptr_eq(&a.0, &b.0), "nothing is copied");
        b["panel"]["weight"] = json!(2);
        assert_eq!((&a["panel"]["weight"], &b["panel"]["weight"]), (&json!(1), &json!(2)));
        assert!(a != b && a == Scope::from(json!({"panel": {"weight": 1}})));
    }
}
