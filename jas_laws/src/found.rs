//! What the laws have found, and how often each was asked.

use crate::compare::{Difference, same_drawing};
use crate::drawing::{any, any_in, each, each_but_masks, has_a_curve_there_and_back, is_far_out, is_locked, targets};
use jas_dioxus::document::artboard::Artboard;
use jas_dioxus::document::document::Document;
use jas_dioxus::geometry::element::{Element, PathCommand, Visibility};
use jas_dioxus::geometry::live::LiveVariant;
use jas_dioxus::geometry::tspan::Tspan;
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

/// With these a boolean operation or a compound shape does not end. A hunt that
/// waits for them finds nothing else, so `Run::step` passes them over, except in
/// a case that says `"waits": true`: that of the line in `KNOWN.tsv`.
pub const ENDLESS_BOOLEANS: &[(&str, Holds)] = &[
    ("a curve runs back along itself", |before, _| has_a_curve_there_and_back(before)),
    ("something is stretched ten million times", |before, _| is_far_out(before)),
];

type Holds = fn(&Document, &Document) -> bool;

/// What an entry of `KNOWN.tsv` may ask for besides the words of the break, so
/// that it covers its bug and nothing else.
pub const CIRCUMSTANCES: &[(&str, Holds)] = &[
    ("an id stands twice in masks", |_, after| {
        let mut in_masks: Vec<&str> = vec![];
        for element in after.layers.iter().chain(&after.symbols) {
            each_but_masks(element, &mut |e| {
                if let Some(mask) = &e.common().mask {
                    each(&mask.subtree, &mut |x| in_masks.extend(x.common().id.as_deref()));
                }
            });
        }
        let different: HashSet<&str> = in_masks.iter().copied().collect();
        different.len() < in_masks.len()
    }),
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
    ENDLESS_BOOLEANS[0],
    ENDLESS_BOOLEANS[1],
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
    ("every piece of an underlined text says its own line", |before, after| {
        let says_own = |line: &str, pieces: &[Tspan]| {
            line != "none"
                && !line.is_empty()
                && pieces.iter().all(|t| t.text_decoration.is_some() || t.content.is_empty())
        };
        let holds = |e: &Element| match e {
            Element::Text(t) => says_own(&t.text_decoration, &t.tspans),
            Element::TextPath(t) => says_own(&t.text_decoration, &t.tspans),
            _ => false,
        };
        any_in(before, &holds) || any_in(after, &holds)
    }),
    ("a piece of a text is moved along its line", |_, after| {
        let is_moved = |pieces: &[Tspan]| pieces.iter().any(|t| t.dx.is_some_and(|dx| dx != 0.0));
        any_in(after, &|e| match e {
            Element::Text(t) => is_moved(&t.tspans),
            Element::TextPath(t) => is_moved(&t.tspans),
            _ => false,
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
    ("an instance of a hidden shape in a compound shape", |_, after| {
        let wanted = targets(after);
        let is_hidden = |x: &Element| {
            x.common().visibility == Visibility::Invisible
                && x.common().id.as_ref().is_some_and(|id| wanted.contains(id))
        };
        any_in(after, &|e| matches!(e, Element::Live(LiveVariant::CompoundShape(_))) && any(e, &is_hidden))
    }),
    ("what stands in a scaled element was selected", |before, _| {
        before.selection.iter().any(|s| {
            (1..s.path.len()).any(|n| {
                matches!(before.get_element(&s.path[..n].to_vec()), Some(Element::Live(LiveVariant::Transformed(_))))
            })
        })
    }),
    ("only pages differ, by less than a millionth", |before, after| {
        let mut other = after.clone();
        other.artboards = before.artboards.clone();
        let near = |a: &Artboard, b: &Artboard| {
            let in_place = Artboard { x: a.x, y: a.y, width: a.width, height: a.height, ..b.clone() };
            let sides = [(a.x, b.x), (a.y, b.y), (a.width, b.width), (a.height, b.height)];
            in_place == *a && sides.iter().all(|(p, q)| (p - q).abs() < 1e-6)
        };
        before.artboards != after.artboards
            && before.artboards.len() == after.artboards.len()
            && before.artboards.iter().zip(&after.artboards).all(|(a, b)| near(a, b))
            && same_drawing(before, &other)
    }),
];
