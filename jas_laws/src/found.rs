//! What the laws have found, and how often each was asked.

use crate::compare::{Difference, same_drawing};
use crate::drawing::{any, any_in, each_in, is_locked, targets};
use jas_dioxus::document::artboard::Artboard;
use jas_dioxus::document::document::Document;
use jas_dioxus::geometry::element::{Element, PathCommand, Visibility};
use jas_dioxus::geometry::live::LiveVariant;
use std::collections::{BTreeMap, HashSet};

/// One break of a law.
#[derive(Clone)]
pub struct Break {
    /// The law's name, one of `laws::NAMES`.
    pub law: &'static str,
    /// What was done and what is wrong, without places and numbers: the same
    /// fault has the same words in every drawing.
    pub what: String,
    /// The place and the two values.
    pub detail: String,
    /// What was special about the drawing, of [`CIRCUMSTANCES`].
    pub circumstances: Vec<&'static str>,
}

/// A list of breaks, and the counts of the questions.
#[derive(Default)]
pub struct Found {
    pub breaks: Vec<Break>,
    pub asked: BTreeMap<String, u64>,
}

impl Found {
    /// A question was asked. `what` is a law, or a law and a part of it.
    pub fn asked(&mut self, what: impl Into<String>) {
        *self.asked.entry(what.into()).or_default() += 1;
    }

    pub fn add(&mut self, law: &'static str, what: impl Into<String>, detail: impl std::fmt::Display) {
        const LONGEST: usize = 400;
        let detail = detail.to_string().chars().take(LONGEST).collect();
        self.breaks.push(Break { law, what: what.into(), detail, circumstances: vec![] });
    }

    pub fn add_all(&mut self, law: &'static str, deed: &str, differences: Vec<Difference>) {
        for d in differences {
            self.add(law, format!("{deed}: {}", d.name), d.detail);
        }
    }

    /// Notes for the breaks from number `first` on what was special when they came.
    pub fn note_circumstances(&mut self, first: usize, before: &Document, after: &Document) {
        if self.breaks.len() > first {
            let special: Vec<&str> =
                CIRCUMSTANCES.iter().filter(|(_, holds)| holds(before, after)).map(|(name, _)| *name).collect();
            for b in &mut self.breaks[first..] {
                b.circumstances = special.clone();
            }
        }
    }
}

type Holds = fn(&Document, &Document) -> bool;

/// What an entry of `KNOWN.tsv` may ask for besides the words of the break, so
/// that it covers its bug and nothing else.
pub const CIRCUMSTANCES: &[(&str, Holds)] = &[
    ("an id stands twice in masks", |_, after| {
        let mut seen = HashSet::new();
        let mut twice = HashSet::new();
        each_in(after, &mut |e| {
            if let Some(mask) = &e.common().mask {
                crate::drawing::each(&mask.subtree, &mut |x| {
                    twice.extend(x.common().id.clone().filter(|id| !seen.insert(id.clone())));
                });
            }
        });
        !twice.is_empty()
    }),
    ("an instance of a group among the layers that holds a layer", |_, after| {
        let wanted = targets(after);
        after.layers.iter().any(|e| {
            let holds_layer = any(e, &|x| matches!(x, Element::Layer(_)));
            matches!(e, Element::Group(_))
                && holds_layer
                && e.common().id.as_ref().is_some_and(|id| wanted.contains(id))
        })
    }),
    ("a scaled element stands bare among the layers", |before, _| {
        before.layers.iter().any(|e| matches!(e, Element::Live(LiveVariant::Transformed(_))))
    }),
    ("an instance of what stands in a hidden scaled element", |_, after| {
        let wanted = targets(after);
        any_in(after, &|e| match e {
            Element::Live(LiveVariant::Transformed(t)) => {
                e.common().visibility == Visibility::Invisible
                    && any(&t.child, &|x| x.common().id.as_ref().is_some_and(|id| wanted.contains(id)))
            }
            _ => false,
        })
    }),
    ("an instance stands in its own original", |_, after| {
        any_in(after, &|e| match &e.common().id {
            Some(id) => any(e, &|x| matches!(x, Element::Live(LiveVariant::Reference(r)) if r.target.0 == *id)),
            None => false,
        })
    }),
    ("an arc in a path", |_, after| {
        any_in(after, &|e| match e {
            Element::Path(p) => p.d.iter().any(|c| matches!(c, PathCommand::ArcTo { .. })),
            _ => false,
        })
    }),
    ("a locked element was selected", |before, _| {
        before.selection.iter().any(|s| {
            let holds_locked = |e: &Element| any(e, &|x| x.common().locked);
            is_locked(before, &s.path) || before.get_element(&s.path).is_some_and(holds_locked)
        })
    }),
    ("only pages differ, by less than a millionth", |before, after| {
        let mut other = after.clone();
        other.artboards = before.artboards.clone();
        let near = |a: &Artboard, b: &Artboard| {
            [(a.x, b.x), (a.y, b.y), (a.width, b.width), (a.height, b.height)].iter().all(|(p, q)| (p - q).abs() < 1e-6)
        };
        before.artboards != after.artboards
            && before.artboards.len() == after.artboards.len()
            && before.artboards.iter().zip(&after.artboards).all(|(a, b)| near(a, b))
            && same_drawing(before, &other)
    }),
];
