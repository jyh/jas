//! *snapping*: what is moved or drawn catches on what lies around (SNAPPING.md).
//!
//! Asked of a drawing by itself, with drags of our own past an edge or a middle
//! that is near. Which lines and points there are, which one is the nearest and
//! where the thing must lie then is worked out here; only the box of one element
//! on the page is taken from jas.

use crate::compare::{Tolerance, documents, same_drawing};
use crate::drawing::{Path, all_transforms_are_tame, any_in, has_followers, is_hidden, is_locked};
use crate::found::Found;
use crate::laws::keys::the_new_one;
use crate::on_page::compose;
use crate::random::Random;
use jas_dioxus::document::document::{Document, SelectionKind};
use jas_dioxus::document::evaluated_bounds::element_box_on_page;
use jas_dioxus::document::id_index::DocResolver;
use jas_dioxus::document::model::Model;
use jas_dioxus::document::snap::Snapping;
use jas_dioxus::geometry::element::{Element, Transform, control_points, resolved_bounds_with};
use jas_dioxus::geometry::live::LiveVariant;
use jas_dioxus::recorder::replay::build_gesture_tool;
use jas_dioxus::tools::tool::CanvasTool;

const LAW: &str = "snapping";
/// The dots from which something catches.
const REACH: f64 = 8.0;
/// A distance as near as this to another is left out: rounding may decide it.
const UNSURE: f64 = 1e-5;

type Point = (f64, f64);
/// Left, top, right, bottom.
type Edges = [f64; 4];

/// The canvas has this zoom, with the page's origin in its corner, and is 900 by 700.
struct View {
    zoom: f64,
}

/// The drawing after a drag through these places of the page, at 4 dots and more from each other.
fn drag(doc: &Document, tool: &str, view: &View, way: &[Point], shift: bool, snapping: Option<Snapping>) -> Document {
    let mut tool = build_gesture_tool(tool);
    tool.activate(&mut Model::new(doc.clone(), None));
    if snapping.is_some() {
        // The same tool has just made the same drag, with the artboards elsewhere. What it saw
        // then is of no use now.
        let mut before = doc.clone();
        before.artboards.iter_mut().for_each(|a| (a.x, a.y) = (a.x + 13.0, a.y + 11.0));
        go(&mut tool, before, view, way, shift, snapping);
    }
    go(&mut tool, doc.clone(), view, way, shift, snapping)
}

fn go(
    tool: &mut dyn CanvasTool,
    doc: Document,
    view: &View,
    way: &[Point],
    shift: bool,
    snapping: Option<Snapping>,
) -> Document {
    let mut model = Model::new(doc, None);
    (model.zoom_level, model.view_offset_x, model.view_offset_y) = (view.zoom, 0.0, 0.0);
    (model.viewport_w, model.viewport_h) = (900.0, 700.0);
    model.snapping = snapping;
    let on_screen = |p: &Point| (p.0 * view.zoom, p.1 * view.zoom);
    let (x, y) = on_screen(&way[0]);
    tool.on_press(&mut model, x, y, false, false);
    for p in &way[1..] {
        let (x, y) = on_screen(p);
        tool.on_move(&mut model, x, y, shift, false, true);
    }
    let (x, y) = on_screen(way.last().unwrap());
    tool.on_release(&mut model, x, y, shift, false);
    model.document().clone()
}

// ---- what lies around --------------------------------------------------------------------

/// The places of the lines, upright ones first, and the points; those of `sure` are seen in the
/// window without doubt, `all` has also those on its very edge.
#[derive(Default)]
struct Around {
    sure: [Vec<f64>; 2],
    all: [Vec<f64>; 2],
    points: Vec<Point>,
}

fn middle(a: f64, b: f64) -> f64 {
    a + (b - a) / 2.0
}
/// The two edges and the middle, across or down.
fn three(e: &Edges, axis: usize) -> [f64; 3] {
    [e[axis], middle(e[axis], e[axis + 2]), e[axis + 2]]
}
fn union(a: Option<Edges>, b: Option<Edges>) -> Option<Edges> {
    match (a, b) {
        (Some(a), Some(b)) => Some([a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]),
        (a, b) => a.or(b),
    }
}

struct Eye<'a> {
    doc: &'a Document,
    view: &'a View,
    painted: bool,
    moving: &'a [Path],
}

impl Eye<'_> {
    fn edges(&self, path: &Path) -> Option<Edges> {
        let leaf = if self.painted { Element::bounds } else { Element::geometric_bounds };
        let resolver = DocResolver::new(self.doc);
        // Without it the thing shows nothing: an empty group, a recorded element without its source.
        resolved_bounds_with(self.doc.get_element(path)?, &resolver, leaf)?;
        let (x, y, w, h) = element_box_on_page(self.doc, path, &resolver, leaf)?;
        [x, y, w, h].iter().all(|v| v.abs() < 1e8).then_some([x, y, x + w, y + h])
    }

    fn of_all(&self, paths: &[Path]) -> Option<Edges> {
        paths.iter().fold(None, |all, p| union(all, self.edges(p)))
    }

    fn sees(&self, e: &Edges, margin: f64) -> bool {
        let (w, h) = (900.0 / self.view.zoom + margin, 700.0 / self.view.zoom + margin);
        e[0] <= w && e[2] >= -margin && e[1] <= h && e[3] >= -margin
    }

    fn around(&self, points: bool) -> Around {
        let mut out = Around::default();
        for a in &self.doc.artboards {
            self.add(&[a.x, a.y, a.x + a.width, a.y + a.height], &mut out);
        }
        for (i, layer) in self.doc.layers.iter().enumerate() {
            self.things(vec![i], layer, &mut out);
            if points {
                self.points(layer, Transform::IDENTITY, &mut out);
            }
        }
        out
    }

    fn add(&self, edges: &Edges, out: &mut Around) {
        for axis in [0, 1] {
            if self.sees(edges, UNSURE) {
                out.all[axis].extend(three(edges, axis));
            }
            if self.sees(edges, -UNSURE) {
                out.sure[axis].extend(three(edges, axis));
            }
        }
    }

    /// A group is one thing, unless something moves out of it; a layer never is.
    fn things(&self, path: Path, element: &Element, out: &mut Around) {
        if is_hidden(self.doc, &path) || self.moving.contains(&path) {
            return;
        }
        let something_leaves = self.moving.iter().any(|m| m.starts_with(&path));
        match element.path_children() {
            Some(children) if something_leaves || matches!(element, Element::Layer(_)) => {
                for (i, child) in children.iter().enumerate() {
                    self.things([&path[..], &[i]].concat(), child, out);
                }
            }
            _ => {
                if let Some(edges) = self.edges(&path) {
                    self.add(&edges, out);
                }
            }
        }
    }

    fn points(&self, element: &Element, above: Transform, out: &mut Around) {
        if element.visibility() == jas_dioxus::geometry::element::Visibility::Invisible {
            return;
        }
        let here = element.common().transform.map_or(above, |t| compose(above, t));
        match element {
            Element::Group(_) | Element::Layer(_) => {
                element.children().unwrap().iter().for_each(|child| self.points(child, here, out));
            }
            Element::Live(LiveVariant::Transformed(t)) => self.points(&t.child, compose(here, t.matrix), out),
            Element::Line(_)
            | Element::Rect(_)
            | Element::Ellipse(_)
            | Element::Polyline(_)
            | Element::Polygon(_)
            | Element::Path(_) => {
                let on_page = control_points(element).into_iter().map(|(x, y)| here.apply_point(x, y));
                out.points.extend(on_page.filter(|p| self.sees(&[p.0, p.1, p.0, p.1], 0.0)));
            }
            _ => {}
        }
    }
}

// ---- where the thing must lie ------------------------------------------------------------

/// From `places` to the nearest of `lines`, with its sign. `None` when it is further than the reach.
fn to_the_nearest(places: &[f64], lines: &[f64], reach: f64) -> Option<f64> {
    let ways = places.iter().flat_map(|p| lines.iter().map(move |l| l - p));
    ways.min_by(|a, b| a.abs().total_cmp(&b.abs())).filter(|d| d.abs() <= reach)
}

/// How far from the hand each way must go to the nearest line, by its length. `None` when rounding
/// may decide it.
fn wanted(places: &[f64], around: &Around, axis: usize, reach: f64) -> Option<f64> {
    let far = |lines: &[f64]| to_the_nearest(places, lines, reach * 2.0).map_or(f64::MAX, f64::abs);
    let (sure, all) = (far(&around.sure[axis]), far(&around.all[axis]));
    let doubtful = (sure - all).abs() > UNSURE || (sure - reach).abs() < UNSURE;
    (!doubtful).then_some(if sure < reach { sure } else { 0.0 })
}

/// One of `places` has the number of a line. A number of a million has fewer digits behind the point.
fn lies_on_one(places: &[f64], lines: &[f64], exact: f64) -> bool {
    let size = places.iter().fold(1e3, |m: f64, p| m.max(p.abs())) / 1e3;
    places.iter().any(|p| lines.iter().any(|l| (p - l).abs() <= exact * size))
}

/// A place near a line or a point that is around, some dots beside it.
fn beside(at: f64, random: &mut Random, view: &View) -> f64 {
    at + (random.below(220) as f64 - 110.0) / 10.0 / view.zoom
}

pub fn check(doc: &Document, choice: u64, found: &mut Found) {
    // An instance and a recorded element change their box when their original moves.
    if !all_transforms_are_tame(doc) || has_followers(doc) {
        return;
    }
    // The box of an arc is searched for and not worked out: it is good to some 10⁻⁵ pt only.
    // A path without points has a box at 0, 0 that no move takes along.
    let is_odd = |e: &Element| {
        let words = format!("{e:?}");
        ["ArcTo", " d: []", " points: []"].iter().any(|w| words.contains(w))
    };
    if doc.layers.iter().any(is_odd) {
        return;
    }
    // The box of a group leaves out what is hidden in it. That is told by the tests.
    let holds_hidden = |e: &Element| {
        e.is_group_or_layer()
            && !matches!(e, Element::Layer(_))
            && crate::drawing::any(e, &|inner| {
                inner.visibility() == jas_dioxus::geometry::element::Visibility::Invisible
            })
    };
    if any_in(doc, &holds_hidden) {
        return;
    }
    let first = found.breaks.len();
    let mut random = Random::new(choice ^ 0x536E6170);
    let view = View { zoom: *random.of(&[1.0, 1.0, 2.0, 0.5, 1.37]) };
    let snapping = Snapping { reach: REACH, painted: random.chance(20) };
    // What went through a transform and back keeps fewer digits.
    let plain = !any_in(doc, &|e| e.common().transform.is_some() || matches!(e, Element::Live(_)));
    let exact = if plain { 1e-9 } else { 1e-6 };
    a_move(doc, &view, snapping, exact, &mut random, found);
    a_drawing(doc, &view, snapping, exact, &mut random, found);
    found.note_circumstances(first, doc, doc);
}

/// A drag with the Selection tool, past an edge or a middle of something.
fn a_move(doc: &Document, view: &View, snapping: Snapping, exact: f64, random: &mut Random, found: &mut Found) {
    let reach = REACH / view.zoom;
    let paths = crate::drawing::paths(doc);
    if paths.is_empty() {
        return;
    }
    let free = |way: &[Point], shift: bool| drag(doc, "selection", view, way, shift, None);

    // Press in the middle of something, and see what goes along.
    let all_still = Eye { doc, view, painted: snapping.painted, moving: &[] };
    let Some(pressed) = all_still.edges(random.of(&paths)) else { return };
    let press = (middle(pressed[0], pressed[2]), middle(pressed[1], pressed[3]));
    let tried = free(&[press, (press.0 + 50.0, press.1 + 50.0)], false);
    let whole = tried.selection.iter().all(|s| matches!(s.kind, SelectionKind::All));
    let chosen: Vec<Path> = tried.selection.iter().map(|s| s.path.clone()).collect();
    let moving: Vec<Path> = chosen.iter().filter(|p| !is_locked(doc, p)).cloned().collect();
    let simple = whole
        && !moving.is_empty()
        && moving.iter().all(|p| p.len() == 2 && !matches!(doc.get_element(p), Some(Element::Layer(_))));
    if !simple {
        return;
    }
    let lies = |doc: &Document| Eye { doc, view, painted: snapping.painted, moving: &[] }.of_all(&moving);
    let went = |is: &Edges, was: &Edges| [is[0] - was[0], is[1] - was[1]];
    let Some(was) = lies(doc) else { return };
    let moved = lies(&tried).is_some_and(|is| (0..4).all(|i| (is[i] - was[i] - 50.0).abs() < 1e-6));
    // A square of the box was taken, a marquee was drawn, or it is a text whose box jas measures.
    if !moved {
        return;
    }

    let eye = Eye { doc, view, painted: snapping.painted, moving: &moving };
    let around = eye.around(false);
    let axis = random.below(2);
    if around.sure[axis].is_empty() {
        return;
    }
    let mut by = [0.0, 0.0];
    by[axis] = beside(*random.of(&around.sure[axis]), random, view) - *random.of(&three(&was, axis));
    by[1 - axis] = random.below(120) as f64 - 60.25;
    let shift = random.chance(25);
    if by[0].hypot(by[1]) * view.zoom < 5.0 || by[0].hypot(by[1]) > 1e5 {
        return;
    }
    let hand = (press.0 + by[0], press.1 + by[1]);
    let after = drag(doc, "selection", view, &[press, hand], shift, Some(snapping));
    let Some(is) = lies(&after) else { return };
    let it_went = went(&is, &was);
    // A boolean shape with numbers of a million can come out otherwise in another place.
    if [0, 1].iter().any(|&a| (is[a + 2] - is[a] - was[a + 2] + was[a]).abs() > 1e-6) {
        return;
    }
    let detail = format!("pressed at {press:?}, zoom {}, by {by:?} -> {it_went:?}", view.zoom);

    if shift {
        found.asked(format!("{LAW}: a move with Shift"));
        let Some(held) = lies(&free(&[press, hand], true)).map(|e| went(&e, &was)) else { return };
        let way = held[0].hypot(held[1]);
        let beside_it = if way > 0.0 { (it_went[0] * held[1] - it_went[1] * held[0]).abs() / way } else { 0.0 };
        if beside_it > 1e-6 {
            found.add(LAW, "a move with Shift: it leaves its way", detail.clone());
        }
        let more = (it_went[0] - held[0]).hypot(it_went[1] - held[1]);
        if more > reach + UNSURE {
            found.add(LAW, "a move with Shift: caught from too far", detail.clone());
        }
        let on_one = [0, 1].iter().any(|&a| lies_on_one(&three(&is, a), &around.all[a], exact));
        if more > UNSURE && !on_one {
            found.add(LAW, "a move with Shift: it lies on no line", detail.clone());
        }
    } else {
        found.asked(format!("{LAW}: a move"));
        for a in [0, 1] {
            let at_the_hand = three(&was, a).map(|v| v + by[a]);
            let Some(far) = wanted(&at_the_hand, &around, a, reach) else { continue };
            if ((it_went[a] - by[a]).abs() - far).abs() > UNSURE {
                let what = if far == 0.0 { "caught where nothing is near" } else { "not on the nearest line" };
                found.add(LAW, format!("a move: {what}"), format!("{detail}, wanted {far}"));
            } else if far > UNSURE {
                found.asked(format!("{LAW}: a move, caught"));
                if !lies_on_one(&three(&is, a), &around.all[a], exact) {
                    found.add(LAW, "a move: it has not the number of the line", detail.clone());
                }
            }
        }
    }
    // As if the hand had been there.
    let there = (press.0 + it_went[0], press.1 + it_went[1]);
    if (there.0 - press.0).hypot(there.1 - press.1) * view.zoom > 5.0 {
        let by_hand = free(&[press, there], false);
        found.add_all(LAW, "a move, and one by hand to the same place", documents(&by_hand, &after, Tolerance::Move));
    }
}

/// A line or a rect drawn from beside one thing to beside another.
fn a_drawing(doc: &Document, view: &View, snapping: Snapping, exact: f64, random: &mut Random, found: &mut Found) {
    let reach = REACH / view.zoom;
    let around = Eye { doc, view, painted: snapping.painted, moving: &[] }.around(true);
    let mut somewhere = || -> Option<Point> {
        if !around.points.is_empty() && random.chance(40) {
            let p = *random.of(&around.points);
            return Some((beside(p.0, random, view), beside(p.1, random, view)));
        }
        if around.sure.iter().any(|lines| lines.is_empty()) {
            return None;
        }
        let (x, y) = (*random.of(&around.sure[0]), *random.of(&around.sure[1]));
        Some((beside(x, random, view), beside(y, random, view)))
    };
    let (Some(a), Some(b)) = (somewhere(), somewhere()) else { return };
    let tool = *random.of(&["line", "rect"]);
    // Nearer, the two ends could change places.
    if (a.0 - b.0).abs().min((a.1 - b.1).abs()) < 20.0 / view.zoom {
        return;
    }
    let by_hand = drag(doc, tool, view, &[a, b], false, None);
    let after = drag(doc, tool, view, &[a, b], false, Some(snapping));
    let (Some(hand), Some(is)) = (the_new_one(doc, &by_hand), the_new_one(doc, &after)) else {
        if same_drawing(&by_hand, doc) != same_drawing(&after, doc) {
            found.add(LAW, format!("tool {tool}: it draws with snapping alone or without it alone"), "");
        }
        return;
    };
    found.asked(format!("{LAW}: a drawing"));
    for (hand, is) in hand.iter().zip(&is) {
        let detail = format!("zoom {}, {a:?} to {b:?}: {hand:?} -> {is:?}", view.zoom);
        let more = (is.0 - hand.0, is.1 - hand.1);
        // The corners of a rect are corners of the hand's two places, and not always those.
        let of_the_hand = tool == "line" || [a, b].iter().any(|p| (p.0 - hand.0).hypot(p.1 - hand.1) < 1e-6);
        let near = around.points.iter().map(|p| (p.0 - hand.0).hypot(p.1 - hand.1));
        let to_a_point = near.fold(f64::MAX, f64::min);
        if of_the_hand && (to_a_point - reach).abs() > UNSURE && to_a_point < reach {
            found.asked(format!("{LAW}: a drawing, on a point"));
            if (more.0.hypot(more.1) - to_a_point).abs() > UNSURE {
                found.add(LAW, format!("tool {tool}: not on the nearest point"), format!("{detail}, {to_a_point}"));
            } else if !around.points.iter().any(|p| (p.0 - is.0).abs().max((p.1 - is.1).abs()) <= exact) {
                found.add(LAW, format!("tool {tool}: it has not the numbers of the point"), detail);
            }
            continue;
        }
        if !of_the_hand || (to_a_point - reach).abs() <= UNSURE {
            continue;
        }
        for (axis, hand, is) in [(0, hand.0, is.0), (1, hand.1, is.1)] {
            let Some(far) = wanted(&[hand], &around, axis, reach) else { continue };
            if ((is - hand).abs() - far).abs() > UNSURE {
                found.add(LAW, format!("tool {tool}: not on the nearest line"), format!("{detail}, wanted {far}"));
            } else if far > UNSURE && !lies_on_one(&[is], &around.all[axis], exact) {
                found.add(LAW, format!("tool {tool}: it has not the number of the line"), detail.clone());
            }
        }
    }
}
