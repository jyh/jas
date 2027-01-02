//! *box*: what the box with handles does to a shape (BOX.md).
//!
//! Asked of a drawing by itself, with pulls and a turn of our own. A shape is
//! told by its numbers as it was drawn and by the matrix under which it is seen,
//! worked out here and not by jas.

use crate::compare::{Tolerance, documents};
use crate::deed;
use crate::drawing::{
    all_transforms_are_tame, any, as_json, is_locked, is_reference, without_idle_transforms, without_selection,
};
use crate::found::Found;
use crate::make_drawing::body_mut;
use crate::on_page::compose;
use jas_dioxus::document::document::{Document, SelectionKind};
use jas_dioxus::geometry::element::{Element, Transform};
use jas_dioxus::geometry::live::LiveVariant;
use serde_json::{Value, json};
use std::collections::BTreeMap;

const LAW: &str = "box";

/// A drawn shape: its numbers, and where they are seen.
struct Shape {
    drawn: Value,
    matrix: Transform,
    /// Of a rect, the radii of its corners along its own two axes, as they are seen.
    radii: (f64, f64),
    /// A transformed element round it scales its stroke too.
    thickened: bool,
}

/// By the place in the tree, in which a transformed element is no step.
type Shapes = BTreeMap<Vec<usize>, Shape>;

fn shapes(doc: &Document) -> Shapes {
    fn look(e: &Element, place: &[usize], above: Transform, thickened: bool, all: &mut Shapes) {
        let here = e.common().transform.map_or(above, |t| compose(above, t));
        match e {
            Element::Live(LiveVariant::Transformed(t)) => {
                look(&t.child, place, compose(here, t.matrix), thickened || t.scale_strokes, all);
            }
            Element::Group(_) | Element::Layer(_) => {
                for (i, child) in e.children().unwrap().iter().enumerate() {
                    look(child, &[place, &[i]].concat(), here, thickened, all);
                }
            }
            _ => {
                let mut drawn = as_json(e);
                let fields = body_mut(&mut drawn).as_object_mut().unwrap();
                // The id goes to what stands round it; the radii are asked below.
                for field in ["common", "id", "rx", "ry", "transform"] {
                    if field.len() > 2 || matches!(e, Element::Rect(_)) || field == "id" {
                        fields.remove(field);
                    }
                }
                let radii = match e {
                    Element::Rect(r) => (r.rx * here.a.hypot(here.b), r.ry * here.c.hypot(here.d)),
                    _ => (0.0, 0.0),
                };
                all.insert(place.to_vec(), Shape { drawn, matrix: here, radii, thickened });
            }
        }
    }
    let mut all = BTreeMap::new();
    for (i, layer) in doc.layers.iter().enumerate() {
        look(layer, &[i], Transform::IDENTITY, false, &mut all);
    }
    all
}

/// The matrix `m` with the point `x`, `y` held.
fn about(m: [f64; 4], x: f64, y: f64) -> Transform {
    let [a, b, c, d] = m;
    Transform { a, b, c, d, e: x - a * x - c * y, f: y - b * x - d * y }
}
fn op(t: &Transform) -> Value {
    json!({"op": "transform_box", "matrix": [t.a, t.b, t.c, t.d, t.e, t.f]})
}

/// Two matrices put a shape of this size in the same place.
fn same_place(x: &Transform, y: &Transform) -> bool {
    let linear = [x.a - y.a, x.b - y.b, x.c - y.c, x.d - y.d];
    let size = [x.a, x.b, x.c, x.d].iter().fold(1e-3, |m: f64, v| m.max(v.abs()));
    let far = [x.e, x.f].iter().fold(size.max(1.0) * 1e3, |m, v| m.max(v.abs()));
    linear.iter().all(|d| d.abs() <= 1e-6 * size) && (x.e - y.e).abs().max((x.f - y.f).abs()) <= 1e-6 * far
}

/// Every shape is the drawn one and is seen where `wanted` says.
fn compare(
    name: &str,
    was: &Shapes,
    is: &Shapes,
    wanted: impl Fn(&[usize], &Transform) -> Transform,
    found: &mut Found,
) {
    found.asked(format!("{LAW}: {name}"));
    for (place, shape) in was {
        let kind = shape.drawn.as_object().and_then(|o| o.keys().next().cloned()).unwrap_or_default();
        let Some(now) = is.get(place) else {
            return found.add(LAW, format!("{name}: {kind} is gone"), format!("{place:?}"));
        };
        let (want, detail) =
            (wanted(place, &shape.matrix), format!("{place:?} {:?} -> {:?}", shape.matrix, now.matrix));
        if now.drawn != shape.drawn {
            return found.add(
                LAW,
                format!("{name}: the numbers of {kind} are changed"),
                format!("{} -> {}", shape.drawn, now.drawn),
            );
        }
        if now.thickened != shape.thickened {
            return found.add(LAW, format!("{name}: the stroke of {kind} is scaled"), detail);
        }
        if !same_place(&want, &now.matrix) {
            return found.add(LAW, format!("{name}: {kind} lies elsewhere"), format!("{detail}, wanted {want:?}"));
        }
    }
    if is.len() > was.len() {
        found.add(LAW, format!("{name}: there is more than before"), "");
    }
}

pub fn check(doc: &Document, choice: u64, found: &mut Found) {
    let whole = doc.selection.iter().all(|s| matches!(s.kind, SelectionKind::All));
    let chosen: Vec<_> = doc.selection.iter().map(|s| s.path.clone()).collect();
    let covered = chosen.iter().any(|p| chosen.iter().any(|q| q != p && p.starts_with(q)));
    // An instance of what is pulled shows the pull too; that is a matter of LIVE.md.
    let simple = !doc.layers.iter().any(|l| any(l, &is_reference)) && all_transforms_are_tame(doc);
    let inside_live = chosen
        .iter()
        .any(|p| (1..p.len()).any(|n| matches!(doc.get_element(&p[..n].to_vec()), Some(Element::Live(_)))));
    if chosen.is_empty() || !whole || covered || !simple || inside_live {
        return;
    }
    let first = found.breaks.len();
    let was = shapes(doc);
    // What stands directly among the layers is not pulled itself, but each of its children. What is
    // locked stays, but what is locked inside a group goes along with the group.
    let goes = |p: &[usize]| {
        chosen.iter().filter(|q| p.starts_with(q)).any(|q| {
            let pulled = q.len().max(2);
            // What stands among the layers and is none has no children to pull.
            let in_a_layer = doc.layers[p[0]].children().is_some();
            in_a_layer && p.len() >= pulled && !(1..=pulled).any(|n| is_locked(doc, &p[..n]))
        })
    };
    let (x, y) = (40.0, 30.0);
    let pull =
        about([[1.5, 0.0, 0.0, 0.8], [-2.0, 0.0, 0.0, 1.0], [0.96, 0.28, 0.72, 1.46]][choice as usize % 3], x, y);
    let back = pull.inverse().unwrap();

    let pulled = deed::after(doc, &[op(&pull)]);
    let to = |by: Transform| move |p: &[usize], t: &Transform| if goes(p) { compose(by, *t) } else { *t };
    let is = shapes(&pulled);
    compare("a pull", &was, &is, to(pull), found);
    for (place, shape) in &was {
        // In a group the radii go by the axes of the group. How much longer an axis got is counted
        // where the element stands, which in a leaning container is not quite as on the page.
        let leans = (1..place.len())
            .any(|n| doc.get_element(&place[..n].to_vec()).is_some_and(|e| e.common().transform.is_some()));
        let by_itself = chosen.contains(place) || place.len() == 2 && chosen.contains(&place[..1].to_vec());
        let Some(now) = is.get(place).filter(|_| by_itself && !leans) else { continue };
        let near = |x: f64, y: f64| (x - y).abs() <= 1e-6 * x.abs().max(1.0);
        if !near(shape.radii.0, now.radii.0) || !near(shape.radii.1, now.radii.1) {
            found.add(
                LAW,
                "a pull: the corners of a rect are rounder or less round",
                format!("{place:?} {:?} -> {:?}", shape.radii, now.radii),
            );
        }
    }
    let returned = deed::after(&pulled, &[op(&back)]);
    compare("pull and pull back", &was, &shapes(&returned), |_, t| *t, found);

    // The Rotate tool turns what is locked too (the ruling of 2026-07-28, KNOWN.tsv), and what
    // stands bare among the layers.
    let all_go = was.keys().filter(|p| chosen.iter().any(|q| p.starts_with(q))).all(|p| goes(p));
    let degrees = [30.0, 90.0, -135.0][choice as usize / 3 % 3];
    let (sin, cos) = f64::to_radians(degrees).sin_cos();
    let turn = about([cos, sin, -sin, cos], x, y);
    let turned = deed::after(&pulled, &[op(&turn)]);
    // Its angle goes against the clock.
    let by_the_tool = json!({"op": "rotate_transform", "angle": -degrees, "rx": x, "ry": y});
    if all_go {
        let rotated = shapes(&deed::after(&pulled, &[by_the_tool]));
        compare("a turn by the box and one by the Rotate tool", &rotated, &shapes(&turned), |_, t| *t, found);
    }

    // Where nothing stood round a shape before, the command gives the very drawing back.
    let plain = !doc.layers.iter().any(|l| any(l, &|e| matches!(e, Element::Live(LiveVariant::Transformed(_)))));
    if plain {
        found.asked(format!("{LAW}: pull, pull back and Restore Drawn Shape"));
        let restored = deed::after(&returned, &[json!({"op": "restore_drawn_shape"})]);
        let bare = |d: &Document| without_idle_transforms(&without_selection(d));
        found.add_all(
            LAW,
            "pull, pull back and Restore Drawn Shape",
            documents(&bare(doc), &bare(&restored), Tolerance::Move),
        );
    }
    found.note_circumstances(first, doc, doc);
}
