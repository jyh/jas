//! What expressions can read of their scope, told from their text.
//!
//! A scope holds everything an expression MAY name: the app's state, each
//! tool's, the brush and swatch libraries, a row for every element of the
//! drawing. Whoever makes a scope of its own for an expression, or a scope for
//! each row of a list, makes it of what the expressions name ([`Names::part`]).
//! Until 2026-12-18 each was a whole copy, so the Layers panel of a drawing
//! took the square of its size (row 580).
//!
//! The text is read for words, not parsed: a name counts wherever it stands,
//! and a root used other than as `root.key` is kept whole. So more is kept than
//! is read, never less.

use serde_json::Value;
use std::collections::HashSet;

/// The functions that read the scope without the expression saying so, and the
/// root each one reads (`nothing_else_in_the_evaluator_reads_the_scope_unnamed`).
const UNNAMED: &[(&str, &str)] = &[("element_at", "active_document"), ("brush_type_of", "brush_libraries")];

pub struct Names<'a> {
    words: HashSet<&'a str>,
    /// The words that stand somewhere without a `.key` after them.
    whole: HashSet<&'a str>,
}

impl<'a> Names<'a> {
    pub fn of(texts: impl IntoIterator<Item = &'a str>) -> Self {
        let (mut words, mut whole) = (HashSet::new(), HashSet::new());
        let in_word = |c: char| c.is_ascii_alphanumeric() || c == '_';
        for text in texts {
            let mut rest = text;
            while let Some(start) = rest.find(in_word) {
                let end = rest[start..].find(|c: char| !in_word(c)).map_or(rest.len(), |n| start + n);
                words.insert(&rest[start..end]);
                let mut after = rest[end..].chars();
                if !(after.next() == Some('.') && after.next().is_some_and(in_word)) {
                    whole.insert(&rest[start..end]);
                }
                rest = &rest[end..];
            }
        }
        for (function, root) in UNNAMED {
            if words.contains(function) {
                words.insert(root);
                whole.insert(root);
            }
        }
        Names { words, whole }
    }

    /// Whether the scope's key `root` is named.
    pub fn root(&self, root: &str) -> bool {
        self.words.contains(root)
    }

    /// Whether `key` of `root` is named, by itself or with all of `root`.
    pub fn key(&self, root: &str, key: &str) -> bool {
        self.whole.contains(root) || self.words.contains(key)
    }

    /// A copy of `value`, the scope's `root`, with what is named of it.
    pub fn part(&self, root: &str, value: &Value) -> Value {
        match value {
            Value::Object(m) => Value::Object(m.iter().filter(|(k, _)| self.key(root, k))
                .map(|(k, v)| (k.clone(), v.clone())).collect()),
            _ => value.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_expression_is_given_what_it_names() {
        let scope = json!({"panel": {"mode": "a", "open": [1], "k": {"deep": 1}}, "flag": true, "list": [1, 2]});
        let given = |text: &str| {
            let names = Names::of([text]);
            Value::Object(scope.as_object().unwrap().iter().filter(|(k, _)| names.root(k))
                .map(|(k, v)| (k.clone(), names.part(k, v))).collect())
        };
        assert_eq!(given("1 + 2"), json!({}));
        assert_eq!(given("panel.mode == 'a'"), json!({"panel": {"mode": "a"}}));
        assert_eq!(given("if flag then panel.k.deep else list[0]"), json!({"panel": {"k": {"deep": 1}}, "flag": true, "list": [1, 2]}));
        for whole in ["panel == null", "panel['mode']", "keys(panel)", "panel .mode", "panel. mode", "{{panel}}", "panel.mode + panel"] {
            assert_eq!(given(whole)["panel"], scope["panel"], "{whole}");
        }
        assert_eq!(given("my_panel.mode"), json!({}), "another name that ends in one");
        assert_eq!(given("x.panel"), json!({"panel": scope["panel"]}), "more than is read, never less");
    }

    #[test]
    fn a_function_that_reads_the_scope_names_what_it_reads() {
        let names = Names::of(["element_at(p).name", "brush_type_of(slug)"]);
        assert!(names.key("active_document", "top_level_layers") && names.root("active_document"));
        assert!(names.key("brush_libraries", "any") && names.root("brush_libraries"));
        assert!(!Names::of(["elements_at(p)"]).root("active_document"));
    }

    /// Every key the evaluator reads out of the scope by itself, without the
    /// expression naming it, is in [`UNNAMED`].
    #[test]
    fn nothing_else_in_the_evaluator_reads_the_scope_unnamed() {
        let mut read: Vec<&str> = include_str!("expr_eval.rs").split("ctx.get(\"").skip(1)
            .map(|from| &from[..from.find('"').unwrap()]).collect();
        read.sort();
        let mut known: Vec<&str> = UNNAMED.iter().map(|(_, root)| *root).collect();
        known.sort();
        assert_eq!(read, known);
    }
}
