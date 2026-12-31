//! What the laws have found, and how often each was asked.

use crate::compare::Difference;
use crate::drawing::{any, any_in, is_locked, targets};
use jas_dioxus::document::document::Document;
use jas_dioxus::geometry::element::{Element, PathCommand, Visibility};
use jas_dioxus::geometry::live::LiveVariant;
use jas_dioxus::geometry::tspan::Tspan;
use std::collections::BTreeMap;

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
            let special = circumstances(before, after);
            for b in &mut self.breaks[first..] {
                b.circumstances = special.clone();
            }
        }
    }
}

pub fn circumstances(before: &Document, after: &Document) -> Vec<&'static str> {
    CIRCUMSTANCES.iter().filter(|(_, holds)| holds(before, after)).map(|(name, _)| *name).collect()
}

type Holds = fn(&Document, &Document) -> bool;

/// What an entry of `KNOWN.tsv` may ask for besides the words of the break, so
/// that it covers its bug and nothing else.
pub const CIRCUMSTANCES: &[(&str, Holds)] = &[
    ("an instance of a group among the layers", |_, after| {
        let wanted = targets(after);
        after
            .layers
            .iter()
            .any(|e| matches!(e, Element::Group(_)) && e.common().id.as_ref().is_some_and(|id| wanted.contains(id)))
    }),
    ("a scaled element stands bare among the layers", |before, _| {
        before.layers.iter().any(|e| matches!(e, Element::Live(LiveVariant::Transformed(_))))
    }),
    ("an arc in a path", |_, after| {
        let has_arc = |d: &[PathCommand]| d.iter().any(|c| matches!(c, PathCommand::ArcTo { .. }));
        any_in(after, &|e| match e {
            Element::Path(p) => has_arc(&p.d),
            Element::TextPath(p) => has_arc(&p.d),
            _ => false,
        })
    }),
    ("a locked element was selected", |before, _| {
        before.selection.iter().any(|s| {
            let holds_locked = |e: &Element| any(e, &|x| x.common().locked);
            is_locked(before, &s.path) || before.get_element(&s.path).is_some_and(holds_locked)
        })
    }),
    ("a piece of a text without letters has a stroke", |before, _| {
        any_in(before, &|e| match e {
            Element::Text(t) => t.tspans.iter().any(|t| t.content.is_empty() && t.stroke.is_some()),
            _ => false,
        })
    }),
    ("a generated element is made from what it stands in", |before, _| {
        any_in(before, &|e| match &e.common().id {
            Some(id) => any(e, &|x| match x {
                Element::Live(LiveVariant::Recorded(r)) => r.inputs.iter().any(|input| input.0 == *id),
                _ => false,
            }),
            None => false,
        })
    }),
];
