//! What is seen, and where: the leaves of a drawing with their matrix on the
//! page. An instance is followed to its original. This is no painting; it is
//! enough to see that something jumped, was lost, or changed its opacity.

use crate::drawing::{all_transforms_are_tame, any, as_json, is_reference};
use crate::make_drawing::body_mut;
use crate::saved_form::findable;
use jas_dioxus::document::document::Document;
use jas_dioxus::geometry::element::{BlendMode, Element, Transform, Visibility};
use jas_dioxus::geometry::live::LiveVariant;
use serde_json::{Value, json};
use std::collections::HashMap;

pub struct Leaf {
    /// The leaf itself with its paint, without its transform, name and id.
    what: String,
    matrix: Transform,
    opacity: f64,
}

/// `outer` after `inner`.
pub fn compose(outer: Transform, inner: Transform) -> Transform {
    Transform {
        a: outer.a * inner.a + outer.c * inner.b,
        b: outer.b * inner.a + outer.d * inner.b,
        c: outer.a * inner.c + outer.c * inner.d,
        d: outer.b * inner.c + outer.d * inner.d,
        e: outer.a * inner.e + outer.c * inner.f + outer.e,
        f: outer.b * inner.e + outer.d * inner.f + outer.f,
    }
}
fn then(outer: Transform, inner: &Option<Transform>) -> Transform {
    inner.map_or(outer, |t| compose(outer, t))
}

/// What the elements above a leaf hand down to it.
#[derive(Clone)]
struct Above {
    matrix: Transform,
    opacity: f64,
    shown: bool,
    fill: Option<Value>,
    stroke: Option<Value>,
    depth: usize,
}

struct Eye<'a> {
    originals: HashMap<String, &'a Element>,
    /// A container goes away: its opacity and visibility must not matter.
    dissolves: bool,
    leaves: Vec<Leaf>,
}

/// The leaves in the order of the drawing. With `dissolves` a drawing whose
/// containers, or transformed elements, have a look of their own is left out, for what becomes of that
/// look when they go is told by other rules (EDITING.md, *Ungrouping*).
///
/// `None` when the drawing holds something that this eye does not see right: a
/// transform without inverse, a mask on a container, instances in a ring.
pub fn leaves(doc: &Document, dissolves: bool) -> Option<Vec<Leaf>> {
    if !all_transforms_are_tame(doc) || !doc.layers.iter().all(|l| matches!(l, Element::Layer(_) | Element::Group(_))) {
        return None;
    }
    let mut eye = Eye { originals: findable(doc), dissolves, leaves: vec![] };
    let page = Above { matrix: Transform::IDENTITY, opacity: 1.0, shown: true, fill: None, stroke: None, depth: 0 };
    for layer in &doc.layers {
        eye.look(layer, page.clone())?;
    }
    Some(eye.leaves)
}

impl Eye<'_> {
    fn look(&mut self, element: &Element, above: Above) -> Option<()> {
        const DEEPEST: usize = 12;
        if above.depth > DEEPEST {
            return None;
        }
        let common = element.common();
        let opacity = above.opacity * common.opacity;
        let mut here = Above { matrix: then(above.matrix, &common.transform), depth: above.depth + 1, ..above };
        // What only moves in the tree takes the visibility of its new place.
        here.shown = !self.dissolves || here.shown && common.visibility == Visibility::Preview;
        let is_live = matches!(element, Element::Live(_));
        // A linked mask goes with its element. Others are left out.
        if let Some(mask) = &common.mask
            && (!mask.linked
                || is_live
                || element.children().is_some()
                || any(&mask.subtree, &|x| matches!(x, Element::Live(_))))
        {
            return None;
        }
        // The mode of these two goes over to what they show.
        if matches!(element, Element::Live(LiveVariant::Transformed(_) | LiveVariant::Reference(_)))
            && common.mode != BlendMode::Normal
        {
            return None;
        }
        match element {
            Element::Group(_) | Element::Layer(_) => {
                let blends = match element {
                    Element::Group(g) => g.isolated_blending || g.knockout_group,
                    Element::Layer(l) => l.isolated_blending || l.knockout_group,
                    _ => false,
                };
                let plain = common.opacity == 1.0
                    && common.mode == BlendMode::Normal
                    && common.visibility == Visibility::Preview
                    && !blends;
                if self.dissolves && !plain {
                    return None;
                }
                here.opacity = opacity;
                for child in element.children().unwrap() {
                    self.look(child, here.clone())?;
                }
                Some(())
            }
            Element::Live(LiveVariant::Transformed(t)) if t.scale_strokes => {
                if self.dissolves && (common.opacity != 1.0 || common.visibility != Visibility::Preview) {
                    return None;
                }
                here.opacity = opacity;
                here.matrix = compose(here.matrix, t.matrix);
                self.look(&t.child, here)
            }
            Element::Live(LiveVariant::Reference(r)) => {
                let Some(original) = self.originals.get(&r.target.0).copied() else { return Some(()) };
                if original.common().visibility != Visibility::Preview {
                    return None;
                }
                here.opacity = opacity;
                here.matrix = then(here.matrix, &r.transform);
                here.fill = here.fill.or(r.fill.as_ref().map(|f| json!(f)));
                here.stroke = here.stroke.or(r.stroke.as_ref().map(|s| json!(s)));
                self.look(original, here)
            }
            _ => self.leaf(element, here, opacity),
        }
    }

    fn leaf(&mut self, element: &Element, here: Above, opacity: f64) -> Option<()> {
        if let Element::Live(live) = element {
            let follows = |x: &Element| {
                is_reference(x) || matches!(x, Element::Live(LiveVariant::Recorded(_) | LiveVariant::Transformed(_)))
            };
            if any(element, &follows) {
                return None;
            }
            // Operands with ids get new ones or lose them; they cannot be compared.
            if let LiveVariant::CompoundShape(c) = live
                && c.operands.iter().any(|o| any(o, &|x| x.common().id.is_some()))
            {
                return None;
            }
        }
        let repainted = here.fill.is_some() || here.stroke.is_some();
        if repainted && !matches!(element, Element::Rect(_) | Element::Ellipse(_) | Element::Polygon(_)) {
            return None;
        }
        let mut what = as_json(element);
        let fields = body_mut(&mut what);
        let mut mask = json!(element.common().mask);
        clear_ids(&mut mask);
        fields["common"] = json!({"mode": element.common().mode, "mask": mask});
        for (paint, gradient, value) in
            [("fill", "fill_gradient", here.fill), ("stroke", "stroke_gradient", here.stroke)]
        {
            if let Some(value) = value {
                fields[paint] = value;
                fields.as_object_mut().unwrap().remove(gradient);
            }
        }
        self.leaves.push(Leaf { what: format!("{what} {}", here.shown), matrix: here.matrix, opacity });
        Some(())
    }
}

/// A copy gets new ids or none.
fn clear_ids(value: &mut Value) {
    match value {
        Value::Object(fields) => {
            fields.remove("id");
            fields.values_mut().for_each(clear_ids);
        }
        Value::Array(list) => list.iter_mut().for_each(clear_ids),
        _ => {}
    }
}

/// The first leaf that is not seen as it was: what happened to it, and which it is.
pub fn first_change(before: &[Leaf], after: &[Leaf], opacity_counts: bool) -> Option<(String, String)> {
    let kind = |leaf: &Leaf| leaf.what.trim_start_matches("{\"").split('"').next().unwrap_or("").to_string();
    let numbers = |t: &Transform| [t.a, t.b, t.c, t.d, t.e, t.f];
    let as_opaque = |x: &Leaf, y: &Leaf| !opacity_counts || (x.opacity - y.opacity).abs() < 1e-9;
    let same_place = |x: &Leaf, y: &Leaf| {
        numbers(&x.matrix).iter().zip(numbers(&y.matrix)).all(|(p, q)| (p - q).abs() <= 1e-4 * p.abs().max(1.0))
    };
    let mut left: Vec<&Leaf> = after.iter().collect();
    for x in before {
        if let Some(i) = left.iter().position(|y| y.what == x.what && same_place(x, y) && as_opaque(x, y)) {
            left.remove(i);
            continue;
        }
        let Some(y) = left.iter().find(|y| y.what == x.what) else {
            return Some((format!("{} is not seen as it was", kind(x)), x.what.clone()));
        };
        let how = if as_opaque(x, y) { "lies elsewhere" } else { "has another opacity" };
        let detail = format!(
            "{:?} -> {:?}, opacity {} -> {}: {}",
            numbers(&x.matrix),
            numbers(&y.matrix),
            x.opacity,
            y.opacity,
            x.what
        );
        return Some((format!("{} {how}", kind(x)), detail));
    }
    left.first().map(|y| (format!("{} is seen that was not", kind(y)), y.what.clone()))
}
