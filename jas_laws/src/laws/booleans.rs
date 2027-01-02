//! *boolean*: what the nine boolean operations, Make Compound Shape and Expand
//! must leave (specification/BOOLEAN.md, LIVE.md).
//!
//! The law does not work out an outline. It takes points in the common parent
//! and asks at each which elements lie there, from below, and in what colour:
//! as the pages say from the drawing before, and as it is in the drawing after.
//! So it sees a wrong area, a wrong order, and a gradient that has moved. Then
//! it asks that every new side lies on an old one, and that the anchors on it
//! have stayed. Points nearer than [`CLEAR`] to an outline are not asked.

use crate::colours::{Colour, fill_at};
use crate::drawing::{any, is_locked};
use crate::found::Found;
use crate::on_page::compose;
use crate::random::Random;
use jas_dioxus::algorithms::boolean::PolyFillRule;
use jas_dioxus::algorithms::outline::{Outline, Side, dist, inside, winding};
use jas_dioxus::document::document::Document;
use jas_dioxus::geometry::element::{Element, FillRule, PathCommand, Transform};
use jas_dioxus::geometry::live::{LiveVariant, NullResolver, resolved_outline};

const LAW: &str = "boolean";
/// Nearer than 0.01 is touching (BOOLEAN.md, *How near is touching*). This is
/// well outside of it.
const CLEAR: f64 = 0.05;
/// How far a new side may lie from the old ones: one touch, and rounding.
const ON_THE_LINE: f64 = 0.0125;
/// How many points are asked in the box of each operand.
const POINTS: usize = 24;

type Point = (f64, f64);

/// One shape without members, as it lies in the common parent.
struct Leaf<'a> {
    element: &'a Element,
    matrix: Transform,
    outline: Outline,
    opacity: f64,
}

impl Leaf<'_> {
    fn holds(&self, p: Point) -> bool {
        lies_in(&self.outline, p)
    }

    fn colour(&self, p: Point) -> Colour {
        let Some(back) = self.matrix.inverse() else { return Colour::Unknown };
        let at = |x: f64, y: f64| {
            let (u, v) = back.apply_point(x, y);
            fill_at(self.element, (u, v))
        };
        // Beside a hard edge between two stops nothing can be said.
        let here = at(p.0, p.1);
        let around = [(-CLEAR, 0.0), (CLEAR, 0.0), (0.0, -CLEAR), (0.0, CLEAR)];
        if around.iter().any(|d| !at(p.0 + d.0, p.1 + d.1).is_near(&here)) {
            return Colour::Unknown;
        }
        match here {
            Colour::Is([r, g, b, a]) => Colour::Is([r, g, b, a * self.opacity]),
            other => other,
        }
    }
}

/// A ray to the right and one downward must both say so.
fn lies_in(outline: &Outline, p: Point) -> bool {
    let by = |down: bool| inside(outline.rule, winding(&outline.rings, p, down));
    by(false) && by(true)
}

/// A child of the common parent.
struct Child<'a> {
    leaves: Vec<Leaf<'a>>,
    /// It is selected and takes part.
    operand: bool,
}

impl Child<'_> {
    fn holds(&self, p: Point) -> bool {
        self.leaves.iter().any(|l| l.holds(p))
    }
    /// The colours that this child, or what comes out of it alone, may have
    /// there: that of its topmost leaf, and that of its first shape, which a
    /// changed group wears.
    fn colours(&self, p: Point) -> Vec<Colour> {
        let topmost = self.leaves.iter().rev().find(|l| l.holds(p));
        topmost.into_iter().chain(self.leaves.first()).map(|l| l.colour(p)).collect()
    }
}

/// `None` when the element holds something of which this law does not know the
/// outline.
fn leaves_of<'a>(element: &'a Element, above: Transform, opacity: f64, found: &mut Vec<Leaf<'a>>) -> Option<()> {
    let common = element.common();
    let matrix = common.transform.map_or(above, |t| compose(above, t));
    let opacity = opacity * common.opacity;
    let outline = match element {
        Element::Group(g) => {
            return g.children.iter().try_for_each(|c| leaves_of(c, matrix, opacity, found));
        }
        Element::Rect(r) => rect_outline([r.x, r.y, r.width, r.height], r.rx, r.ry),
        Element::Ellipse(e) => ellipse_outline(e.cx, e.cy, e.rx, e.ry),
        Element::Polygon(e) => Outline::from_points(&e.points, PolyFillRule::NonZero),
        Element::Polyline(e) if e.fill.is_some() || e.fill_gradient.is_some() || comes_back(&e.points) => {
            Outline::from_points(&e.points, PolyFillRule::NonZero)
        }
        // Such a path is nowhere drawn alike.
        Element::Path(e) if !matches!(e.d.first(), None | Some(PathCommand::MoveTo { .. })) => return None,
        Element::Path(e) if e.fill.is_some() || e.fill_gradient.is_some() || is_closed(&e.d) => {
            let rule = if e.fill_rule == FillRule::EvenOdd { PolyFillRule::EvenOdd } else { PolyFillRule::NonZero };
            Outline::from_path(&e.d, rule)
        }
        // A line, a text: no area.
        Element::Polyline(_) | Element::Path(_) | Element::Line(_) | Element::Text(_) | Element::TextPath(_) => {
            return Some(());
        }
        Element::Live(_) | Element::Layer(_) => return None,
    };
    if !outline.is_empty() {
        found.push(Leaf { element, matrix, outline: outline.mapped(&matrix), opacity });
    }
    Some(())
}

/// A path or a polyline that has no area by itself.
fn is_a_line(element: &Element) -> bool {
    let mut leaves = vec![];
    let is_open = matches!(element, Element::Path(_) | Element::Polyline(_));
    is_open && leaves_of(element, Transform::IDENTITY, 1.0, &mut leaves).is_some() && leaves.is_empty()
}

/// The last point lies on the first.
fn comes_back(points: &[Point]) -> bool {
    points.len() > 1 && dist(points[0], points[points.len() - 1]) < 0.01
}

/// Every piece ends with a `Z`. A `MoveTo` that nothing follows is none.
fn is_closed(d: &[PathCommand]) -> bool {
    let is_move = |c: &PathCommand| matches!(c, PathCommand::MoveTo { .. });
    let mut pieces = d.split(is_move).filter(|piece| !piece.is_empty()).peekable();
    pieces.peek().is_some() && pieces.all(|piece| matches!(piece.last(), Some(PathCommand::ClosePath)))
}

/// The part of a radius that a handle has in a quarter of an ellipse.
const HANDLE: f64 = 0.5522847498307933;

fn rect_outline([x, y, w, h]: [f64; 4], rx: f64, ry: f64) -> Outline {
    let (right, bottom) = (x + w, y + h);
    if !(w > 0.0 && h > 0.0) {
        return Outline::default();
    }
    if !(rx > 0.0 && ry > 0.0) {
        return Outline::from_points(&[(x, y), (right, y), (right, bottom), (x, bottom)], PolyFillRule::NonZero);
    }
    let (rx, ry) = (rx.min(w / 2.0), ry.min(h / 2.0));
    let (kx, ky) = (rx * (1.0 - HANDLE), ry * (1.0 - HANDLE));
    let sides = vec![
        Side::line((x + rx, y), (right - rx, y)),
        Side::curve((right - rx, y), (right - kx, y), (right, y + ky), (right, y + ry)),
        Side::line((right, y + ry), (right, bottom - ry)),
        Side::curve((right, bottom - ry), (right, bottom - ky), (right - kx, bottom), (right - rx, bottom)),
        Side::line((right - rx, bottom), (x + rx, bottom)),
        Side::curve((x + rx, bottom), (x + kx, bottom), (x, bottom - ky), (x, bottom - ry)),
        Side::line((x, bottom - ry), (x, y + ry)),
        Side::curve((x, y + ry), (x, y + ky), (x + kx, y), (x + rx, y)),
    ];
    Outline::non_zero(vec![sides.into_iter().filter(|s| dist(s.a, s.b) > 0.0).collect()])
}

fn ellipse_outline(cx: f64, cy: f64, rx: f64, ry: f64) -> Outline {
    if !(rx > 0.0 && ry > 0.0) {
        return Outline::default();
    }
    rect_outline([cx - rx, cy - ry, 2.0 * rx, 2.0 * ry], rx, ry)
}

// ---- the drawing before and after ---------------------------------------------------

/// The parent that all selected elements have in common.
fn common_parent(doc: &Document) -> Option<Vec<usize>> {
    let first = &doc.selection.first()?.path;
    let parent = first[..first.len().checked_sub(1)?].to_vec();
    let all = doc.selection.iter().all(|s| s.path.len() == first.len() && s.path.starts_with(&parent));
    (all && !parent.is_empty() && doc.selection.len() >= 2 && !is_locked(doc, &parent)).then_some(parent)
}

fn children<'a>(doc: &'a Document, parent: &[usize]) -> Option<Vec<Child<'a>>> {
    let holder = doc.get_element(&parent.to_vec())?;
    let mut all = vec![];
    for (i, element) in holder.children()?.iter().enumerate() {
        let mut leaves = vec![];
        leaves_of(element, Transform::IDENTITY, 1.0, &mut leaves)?;
        let selected = doc.selection.iter().any(|s| s.path[..parent.len()] == *parent && s.path[parent.len()] == i);
        let operand = selected && !element.common().locked && !leaves.is_empty();
        // What a group keeps of its locked members is told by a page of its own.
        if operand && element.children().is_some() && any(element, &|e| e.common().locked) {
            return None;
        }
        all.push(Child { leaves, operand });
    }
    Some(all)
}

/// Points in the boxes of the operands, clear of every outline.
fn points(children: &[Child]) -> Option<Vec<Point>> {
    const FAR: f64 = 20_000.0;
    // What reaches too far takes no part, and a handle can reach far from a small curve.
    if !children.iter().flat_map(|c| &c.leaves).all(|l| l.outline.is_in_reach()) {
        return None;
    }
    let sides: Vec<&Side> = children.iter().flat_map(|c| &c.leaves).flat_map(|l| l.outline.sides()).collect();
    if !sides.iter().all(|s| s.is_finite() && [s.a, s.b].iter().all(|p| p.0.abs() < FAR && p.1.abs() < FAR)) {
        return None;
    }
    let mut random = Random::new(sides.len() as u64);
    let mut points = vec![];
    for child in children.iter().filter(|c| c.operand) {
        for leaf in &child.leaves {
            let b = leaf.outline.bounds()?;
            // One so thin that no point falls into it may count as none.
            let mut inside = false;
            for _ in 0..POINTS {
                let part = |r: &mut Random| (r.below(9973) as f64 + 0.5) / 9973.0;
                let p = (b.0 + (b.2 - b.0) * part(&mut random), b.1 + (b.3 - b.1) * part(&mut random));
                // Not level with an anchor either: a ray through one can count two sides or none.
                let level = |a: Point| (a.0 - p.0).abs() < 1e-6 || (a.1 - p.1).abs() < 1e-6;
                if !sides.iter().any(|s| s.is_near(p, CLEAR) || level(s.a) || level(s.b)) {
                    inside |= leaf.holds(p);
                    points.push(p);
                }
            }
            if !inside {
                return None;
            }
        }
    }
    Some(points)
}

/// What lies at a point, from below: for each element the colours that are right.
type Pile = Vec<Vec<Colour>>;

/// What must lie at `p` after the operation, by the table *What each operation
/// makes of the shapes* and the rules on place and paint.
fn expected_pile(operation: &str, children: &[Child], p: Point) -> Pile {
    let operands: Vec<usize> = (0..children.len()).filter(|i| children[*i].operand).collect();
    let covering: Vec<usize> = operands.iter().copied().filter(|i| children[*i].holds(p)).collect();
    let (lowest, topmost) = (operands[0], operands[operands.len() - 1]);
    let covers = |i: usize| covering.contains(&i);
    let of_several = |is_there: bool| -> Vec<(usize, Vec<Colour>)> {
        // The paint of the topmost, of a group that of its first shape.
        let paint = vec![children[topmost].leaves[0].colour(p)];
        if is_there { vec![(lowest, paint)] } else { vec![] }
    };
    let alone = |kept: Vec<usize>| -> Vec<(usize, Vec<Colour>)> {
        kept.into_iter().map(|i| (i, children[i].colours(p))).collect()
    };
    let but = |cutter: usize| covering.iter().copied().filter(move |i| *i != cutter).collect::<Vec<_>>();
    let results = match operation {
        "union" => of_several(!covering.is_empty()),
        "intersection" => of_several(covering.len() == operands.len()),
        "exclude" => of_several(covering.len() % 2 == 1),
        "subtract_front" => alone(if covers(topmost) { vec![] } else { but(topmost) }),
        "subtract_back" => alone(if covers(lowest) { vec![] } else { but(lowest) }),
        "crop" => alone(if covers(topmost) { but(topmost) } else { vec![] }),
        // Divide, Trim, Merge: the topmost there is what is seen.
        _ => alone(covering.last().copied().into_iter().collect()),
    };
    let mut pile = vec![];
    for (i, child) in children.iter().enumerate() {
        if !child.operand && child.holds(p) {
            pile.push(child.colours(p));
        }
        pile.extend(results.iter().filter(|(place, _)| *place == i).map(|(_, colours)| colours.clone()));
    }
    pile
}

fn pile(children: &[Child], p: Point) -> Pile {
    children.iter().filter(|c| c.holds(p)).map(|c| c.colours(p)[..1].to_vec()).collect()
}

fn agrees(want: &Pile, have: &Pile, in_order: bool) -> bool {
    let fits = |a: &Vec<Colour>, b: &Vec<Colour>| a.iter().any(|x| x.is_near(&b[0]));
    if in_order {
        return want.len() == have.len() && want.iter().zip(have).all(|(a, b)| fits(a, b));
    }
    // Each one of them for one of the others.
    let mut left: Vec<&Vec<Colour>> = have.iter().collect();
    let mut take = |a: &Vec<Colour>| left.iter().position(|b| fits(a, b)).map(|i| left.swap_remove(i));
    want.len() == have.len() && want.iter().all(|a| take(a).is_some())
}

/// The law for one of the nine operations.
pub fn check(operation: &str, before: &Document, after: &Document, found: &mut Found) {
    // The operation of the log and the panel use the plain options here.
    if !crate::make_steps::BOOLEANS.contains(&operation) {
        return;
    }
    let Some(parent) = common_parent(before) else { return };
    let (Some(was), Some(is)) = (children(before, &parent), children(after, &parent)) else { return };
    // The cutter is told by the selection, also when it cannot cut.
    let chosen: Vec<usize> = before.selection.iter().map(|s| s.path[parent.len()]).collect();
    let cutter = match operation {
        "subtract_front" | "crop" => chosen.iter().max(),
        "subtract_back" => chosen.iter().min(),
        _ => None,
    };
    if was.iter().filter(|c| c.operand).count() < 2 || cutter.is_some_and(|i| was.get(*i).is_none_or(|c| !c.operand)) {
        return;
    }
    let Some(points) = points(&was) else { return };
    found.asked(LAW);
    found.asked(format!("{LAW}: {operation}"));
    // A united one of Merge stands at the undermost place, which is not worked out here.
    let in_order = operation != "merge";
    for p in points {
        let (mut want, mut have) = (expected_pile(operation, &was, p), pile(&is, p));
        if operation == "merge" {
            // It unites what has the same fill, whatever the opacities.
            want.iter_mut().chain(&mut have).flatten().for_each(|c| *c = c.opaque());
        }
        if !agrees(&want, &have, in_order) {
            let what = if want.len() != have.len() {
                "another area"
            } else if agrees(&want, &have, false) {
                "another order"
            } else {
                "another colour"
            };
            found.add(LAW, format!("{operation}: {what}"), format!("at {p:?}: {want:?} -> {have:?}"));
            break;
        }
    }
    check_lines(operation, &was, &is, found);
}

/// Every side of a result lies on one of an operand, and the anchors stay.
fn check_lines(operation: &str, was: &[Child], is: &[Child], found: &mut Found) {
    let operands: Vec<&Leaf> = was.iter().filter(|c| c.operand).flat_map(|c| &c.leaves).collect();
    let old: Vec<&Side> = operands.iter().flat_map(|l| l.outline.sides()).collect();
    let unchanged = |l: &Leaf| was.iter().flat_map(|c| &c.leaves).any(|o| o.element == l.element);
    for leaf in is.iter().flat_map(|c| &c.leaves).filter(|l| !unchanged(l)) {
        for side in leaf.outline.sides() {
            // What a file or a transform rounds is small beside the numbers.
            let near = ON_THE_LINE + 1e-6 * side.a.0.abs().max(side.a.1.abs());
            let astray = [0.0, 0.13, 0.5, 0.87].iter().map(|t| side.at(*t));
            if let Some(p) = astray.into_iter().find(|p| !old.iter().any(|s| s.is_near(*p, near))) {
                found.add(LAW, format!("{operation}: a new side lies on no old one"), format!("{side:?} at {p:?}"));
                return;
            }
        }
        for (i, operand) in operands.iter().enumerate() {
            let others = || operands.iter().enumerate().filter(|(k, _)| *k != i).flat_map(|(_, l)| l.outline.sides());
            for anchor in operand.outline.sides().map(|s| s.a) {
                // Where the outline passes over its own anchor again, either way may be the result's.
                let own = operand.outline.sides().filter(|s| s.a != anchor && s.b != anchor);
                let alone = !others().chain(own).any(|s| s.is_near(anchor, 2.0 * CLEAR));
                let on_result = leaf.outline.sides().any(|s| s.is_near(anchor, 1e-6));
                if alone && on_result && !leaf.outline.sides().any(|s| dist(s.a, anchor) <= ON_THE_LINE) {
                    found.add(LAW, format!("{operation}: an anchor on the new outline is lost"), format!("{anchor:?}"));
                    return;
                }
            }
        }
    }
}

// ---- compound shapes -----------------------------------------------------------------

/// After Expand the elements lie where the compound shapes were, in their colour.
pub fn check_expand(before: &Document, after: &Document, found: &mut Found) {
    for entry in &before.selection {
        let Some(Element::Live(LiveVariant::CompoundShape(compound))) = before.get_element(&entry.path) else {
            continue;
        };
        // Only where the path still leads to what has taken its place.
        let follows = |e: &Element| matches!(e, Element::Live(l) if !matches!(l, LiveVariant::CompoundShape(_)));
        let element = before.get_element(&entry.path).unwrap();
        if before.selection.len() != 1 || is_locked(before, &entry.path) || any(element, &follows) {
            return;
        }
        let Some(own) = resolved_outline(element, &NullResolver) else { return };
        let matrix = compound.common.transform.unwrap_or(Transform::IDENTITY);
        let (was, outline) = (own.mapped(&matrix), own.mapped(&matrix));
        let shown = Leaf { element, matrix, outline, opacity: compound.common.opacity };
        let Some(points) = points(&[Child { leaves: vec![shown], operand: true }]) else { return };
        let Some(expanded) = after.get_element(&entry.path) else {
            if points.iter().any(|p| lies_in(&was, *p)) {
                found.add(LAW, "expand: nothing is there any more", format!("{:?}", entry.path));
            }
            return;
        };
        let mut leaves = vec![];
        if leaves_of(expanded, Transform::IDENTITY, 1.0, &mut leaves).is_none() {
            return;
        }
        let Some(f) = compound.fill else { return };
        let (r, g, b, a) = f.color.to_rgba();
        let want = Colour::Is([r, g, b, a * f.opacity * compound.common.opacity]);
        found.asked(LAW);
        found.asked(format!("{LAW}: expand"));
        let is = Child { leaves, operand: false };
        for p in points {
            let there = lies_in(&was, p);
            if there != is.holds(p) {
                found.add(LAW, "expand: another area", format!("at {p:?}"));
                return;
            }
            if there && !is.colours(p)[0].is_near(&want) {
                found.add(LAW, "expand: another colour", format!("at {p:?}: {want:?} -> {:?}", is.colours(p)[0]));
                return;
            }
        }
    }
}

/// A new compound shape holds at each point what its operation says of the operands.
pub fn check_make(operation: &str, before: &Document, after: &Document, found: &mut Found) {
    let Some(parent) = common_parent(before) else { return };
    let Some(was) = children(before, &parent) else { return };
    let Some(place) = was.iter().position(|c| c.operand) else { return };
    if was.iter().filter(|c| c.operand).count() < 2 {
        return;
    }
    // Inside a compound shape an open path is closed, and a text gives its path (LIVE.md).
    let has_open = |e: &Element| any(e, &|x| matches!(x, Element::TextPath(_)) || is_a_line(x));
    let members = before.get_element(&parent).and_then(|e| e.children()).unwrap_or_default();
    if was.iter().zip(members).any(|(c, e)| c.operand && has_open(e)) {
        return;
    }
    let mut path = parent;
    path.push(place);
    let Some(compound @ Element::Live(LiveVariant::CompoundShape(_))) = after.get_element(&path) else { return };
    let (Some(points), Some(shown)) = (points(&was), resolved_outline(compound, &NullResolver)) else { return };
    found.asked(LAW);
    found.asked(format!("{LAW}: compound {operation}"));
    let operands: Vec<Child> = was.into_iter().filter(|c| c.operand).collect();
    for p in points {
        let want = !expected_pile(operation, &operands, p).is_empty();
        if want != lies_in(&shown, p) {
            found.add(LAW, format!("compound {operation}: another area"), format!("at {p:?}"));
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drawing::build;
    use serde_json::json;

    /// What the law says when Intersection leaves a rect and a curve as they
    /// are. The curve has a handle a million points down, and is moved by `down`.
    fn breaks(down: f64) -> usize {
        let common = json!({"locked": false, "opacity": 1.0, "visibility": "Preview"});
        let mut moved = common.clone();
        moved["transform"] = json!({"a": 0.5, "b": 0.0, "c": 0.0, "d": 1.0, "e": 0.0, "f": down});
        let black = json!({"color": {"Rgb": {"r": 0.0, "g": 0.0, "b": 0.0, "a": 1.0}}, "opacity": 1.0});
        let curve = json!({"Path": {"common": moved, "fill": black, "width_points": [], "d": [
            {"MoveTo": {"x": 0.0, "y": 0.0}},
            {"CurveTo": {"x1": 0.0, "y1": 1e6, "x2": 0.0, "y2": 0.0, "x": 1.0, "y": 0.0}}]}});
        let rect =
            json!({"Rect": {"common": common, "x": 0.0, "y": 0.0, "width": 1.0, "height": 2.0, "rx": 0.0, "ry": 0.0}});
        let case = json!({"artboards": [null], "layers": [{"Layer": {"children": [curve, rect], "common": common}}],
            "selected_layer": 0, "selection": [], "settings": [], "symbols": []});
        let mut before = build(&case).unwrap();
        let all = |i| jas_dioxus::document::document::ElementSelection::all(vec![0, i]);
        before.selection = vec![all(0), all(1)];
        let mut found = Found::default();
        check("intersection", &before, &before, &mut found);
        found.breaks.len()
    }

    /// Farther than a million points takes no part, and one shape alone stays.
    #[test]
    fn a_handle_that_reaches_too_far_is_not_asked() {
        assert_eq!(breaks(1.0), 0);
        assert!(breaks(-1.0) > 0, "within reach nothing may not happen");
    }
}
