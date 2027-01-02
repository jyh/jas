//! *blob*: a stroke of the Blob Brush covers where its tip went and what it
//! joins, the eraser takes away just that, and the outline keeps its curves and
//! the anchors that the stroke did not touch (specification/TOOLS_DRAWING.md,
//! *Blob brush*).
//!
//! The law does not work out an outline. It takes points on the page and
//! measures how near the line of the stroke comes to them: nearer than the tip
//! reaches is painted, or erased. The line is worked out as the page says. Of
//! the blobs it asks only whether a point lies in one of them. Points nearer
//! than [`CLEAR`] to an outline are not asked.

use crate::drawing::{Path, is_hidden, is_locked};
use crate::found::Found;
use crate::on_page::compose;
use crate::random::Random;
use jas_dioxus::algorithms::fit_curve::fit_curve_steady;
use jas_dioxus::algorithms::outline::{Outline, Side, dist, dot, inside, lerp, sub, winding};
use jas_dioxus::document::document::Document;
use jas_dioxus::geometry::element::{Element, PathElem, Transform};
use serde_json::{Map, Value, json};

const LAW: &str = "blob";
/// The outline of a stroke lies within 0.03 of the true one, and nearer than
/// 0.01 is touching. This is well outside of both.
const CLEAR: f64 = 0.08;
/// Two edges that should be one can leave a slit between them that nobody sees.
const UNSEEN: f64 = 0.03;
/// Farther out the numbers themselves are coarse.
const FAR: f64 = 20_000.0;
/// How many points are asked beside the line, and in the box of each blob.
const POINTS: usize = 40;

type Point = (f64, f64);

/// The options and the colour that the brush works with. They come from the
/// step and the drawing, so that a case needs no more than its events.
pub fn state(events: &Value, before: &Document) -> Map<String, Value> {
    let n = events.as_array().map_or(0, Vec::len);
    let colour = blobs(before).iter().find_map(|b| b.path.fill.map(|f| f.color.to_hex()));
    let state = json!({
        "fill_color": format!("#{}", colour.as_deref().unwrap_or("ff0000").trim_start_matches('#')),
        "blob_brush_size": ([10.0, 24.0, 7.0][n % 3]),
        "blob_brush_angle": ([0.0, 30.0][n / 3 % 2]),
        "blob_brush_roundness": ([100.0, 40.0][n / 3 % 2]),
        "blob_brush_fidelity": 1 + n % 5,
        "blob_brush_merge_only_with_selection": false,
        "blob_brush_keep_selected": false,
    });
    state.as_object().unwrap().clone()
}

struct Blob<'a> {
    path: &'a PathElem,
    seen: Outline,
}

impl Blob<'_> {
    fn holds(&self, p: Point) -> bool {
        // A ray to the right and one downward must both say so.
        [false, true].iter().all(|down| inside(self.seen.rule, winding(&self.seen.rings, p, *down)))
    }
}

/// The blobs of a drawing that nothing locks, as they are seen on the page.
fn blobs(doc: &Document) -> Vec<Blob<'_>> {
    fn look<'a>(doc: &Document, e: &'a Element, at: &mut Path, above: Transform, out: &mut Vec<Blob<'a>>) {
        let here = e.common().transform.map_or(above, |t| compose(above, t));
        match e {
            Element::Group(_) | Element::Layer(_) => {
                for (i, child) in e.children().into_iter().flatten().enumerate() {
                    at.push(i);
                    look(doc, child, at, here, out);
                    at.pop();
                }
            }
            Element::Path(path) if path.common.tool_origin.as_deref() == Some("blob_brush") => {
                if !is_locked(doc, at) && here.inverse().is_some() {
                    out.push(Blob { path, seen: Outline::from_path(&path.d, path.fill_rule.into()).mapped(&here) });
                }
            }
            _ => {}
        }
    }
    let mut out = vec![];
    for (i, layer) in doc.layers.iter().enumerate() {
        look(doc, layer, &mut vec![i], Transform::IDENTITY, &mut out);
    }
    out
}

/// The line of a stroke and the tip on it.
struct Stroke {
    /// The line where the tip is a circle of radius 1, in straight pieces.
    line: Vec<(Point, Point)>,
    /// The line on the page.
    sides: Vec<Side>,
    rx: f64,
    ry: f64,
    turned: f64,
}

impl Stroke {
    fn new(events: &Value, state: &Map<String, Value>) -> Option<Self> {
        let number = |name: &str| state[name].as_f64().unwrap();
        let (size, roundness, fidelity) =
            (number("blob_brush_size"), number("blob_brush_roundness"), number("blob_brush_fidelity"));
        let turned = number("blob_brush_angle").to_radians();
        let (rx, ry) = (size / 2.0, size * roundness / 200.0);
        let least = ry.min(rx).max(0.5);
        let mut points: Vec<Point> = vec![];
        for event in events.as_array()? {
            let p = (event["x"].as_f64()?, event["y"].as_f64()?);
            let is_move = event["kind"] == json!("move");
            if !is_move || points.last().is_some_and(|q| dist(*q, p) >= least) {
                points.push(p);
            }
        }
        points.dedup();
        let erases = events[0]["alt"] == json!(true);
        let error = if fidelity == 1.0 { 0.5 } else { 2.5 * (fidelity - 1.0) };
        let sides: Vec<Side> = if points.len() == 1 {
            vec![Side::line(points[0], points[0])]
        } else if points.len() == 2 || erases {
            points.windows(2).map(|w| Side::line(w[0], w[1])).collect()
        } else {
            let curves = fit_curve_steady(&points, error);
            curves.iter().map(|c| Side::curve((c.0, c.1), (c.2, c.3), (c.4, c.5), (c.6, c.7))).collect()
        };
        let mut stroke = Stroke { line: vec![], sides, rx, ry, turned };
        let mut line = vec![];
        for side in &stroke.sides {
            let mut flat = vec![];
            side.corners(0.002, &mut flat);
            flat.push(side.b);
            line.extend(flat.windows(2).map(|w| (stroke.round(w[0]), stroke.round(w[1]))));
        }
        stroke.line = line;
        Some(stroke)
    }

    fn round(&self, p: Point) -> Point {
        let (s, c) = self.turned.sin_cos();
        ((p.0 * c + p.1 * s) / self.rx, (p.1 * c - p.0 * s) / self.ry)
    }

    /// How near the line comes to `p`: under 1, the tip has been there.
    fn nearness(&self, p: Point) -> f64 {
        let p = self.round(p);
        let to = |&(a, b): &(Point, Point)| {
            let d = sub(b, a);
            let t = if dot(d, d) > 0.0 { (dot(sub(p, a), d) / dot(d, d)).clamp(0.0, 1.0) } else { 0.0 };
            dist(p, lerp(a, b, t))
        };
        self.line.iter().map(to).fold(f64::INFINITY, f64::min)
    }

    /// Whether the tip has been at `p`; None too near to its edge to say.
    fn covers(&self, p: Point) -> Option<bool> {
        let far = self.nearness(p);
        ((far - 1.0).abs() * self.rx.min(self.ry) > CLEAR).then_some(far < 1.0)
    }

    fn points(&self, random: &mut Random) -> Vec<Point> {
        let mut part = |lo: f64, hi: f64| lo + (hi - lo) * (random.below(9973) as f64 + 0.5) / 9973.0;
        (0..POINTS)
            .map(|i| {
                let c = self.sides[i % self.sides.len()].at(part(0.0, 1.0));
                let (w, l) = (part(0.0, std::f64::consts::TAU), if i % 2 == 0 { part(0.0, 1.5) } else { part(0.8, 1.2) });
                let (x, y) = (self.rx * l * w.cos(), self.ry * l * w.sin());
                let (s, k) = self.turned.sin_cos();
                (c.0 + x * k - y * s, c.1 + x * s + y * k)
            })
            .collect()
    }
}

pub fn check(events: &Value, state: &Map<String, Value>, before: &Document, after: &Document, found: &mut Found) {
    // A stroke goes from a press to the release.
    let is = |e: Option<&Value>, kind: &str| e.is_some_and(|e| e["kind"] == json!(kind));
    let Some(all) = events.as_array().filter(|e| is(e.first(), "press") && is(e.last(), "release")) else { return };
    if all.iter().filter(|e| e["kind"] != json!("move")).count() != 2 {
        return;
    }
    let erases = events[0]["alt"] == json!(true);
    let layer = vec![before.selected_layer.min(before.layers.len().saturating_sub(1))];
    // Nothing is painted into an instance, which can stand where a layer stood,
    // and in a layer pressed flat nothing can be seen. The eraser does not ask.
    let takes_paint = matches!(before.layers.get(layer[0]), Some(l @ Element::Layer(_))
        if l.common().transform.is_none_or(|t| t.inverse().is_some()));
    if before.layers.is_empty() || !erases && (!takes_paint || is_locked(before, &layer) || is_hidden(before, &layer)) {
        return;
    }
    let Some(stroke) = Stroke::new(events, state) else { return };
    // The eraser takes from blobs of any colour. The brush joins its own.
    let wears = |b: &Blob| {
        b.path.fill.is_some_and(|f| {
            format!("#{}", f.color.to_hex().trim_start_matches('#')) == state["fill_color"].as_str().unwrap()
                && (f.opacity - 1.0).abs() < 1e-9
        })
    };
    let asked = |doc| -> Vec<Blob> { blobs(doc).into_iter().filter(|b| erases || wears(b)).collect() };
    let (was, is) = (asked(before), asked(after));
    let is_near = |s: &Side| s.is_finite() && s.hull().from((0.0, 0.0)) < FAR && s.hull().size() < FAR;
    if !stroke.sides.iter().all(is_near) || !was.iter().flat_map(|b| b.seen.sides()).all(is_near) {
        return;
    }
    found.asked(LAW);
    let deed = if erases { "erasing" } else { "painting" };
    found.asked(format!("{LAW}: {deed}"));
    let holds = |blobs: &[Blob], p: Point| blobs.iter().any(|b| b.holds(p));
    if was.iter().any(|b| stroke.sides.iter().any(|s| b.holds(s.a))) {
        found.asked(format!("{LAW}: {deed} on a blob"));
    }

    let mut random = Random::new(stroke.sides.len() as u64);
    let mut points = stroke.points(&mut random);
    for b in was.iter().filter_map(|b| b.seen.bounds()) {
        let mut part = || (random.below(9973) as f64 + 0.5) / 9973.0;
        points.extend((0..POINTS).map(|_| (b.0 + (b.2 - b.0) * part(), b.1 + (b.3 - b.1) * part())));
    }
    for p in points {
        // Not level with an anchor either: a ray through one can count two sides or none.
        let level = |a: Point| (a.0 - p.0).abs() < 1e-6 || (a.1 - p.1).abs() < 1e-6;
        let Some(went) = stroke.covers(p) else { continue };
        if was.iter().flat_map(|b| b.seen.sides()).any(|s| s.is_near(p, CLEAR) || level(s.a) || level(s.b))
            || is.iter().flat_map(|b| b.seen.sides()).any(|s| s.is_near(p, UNSEEN) || level(s.a) || level(s.b))
        {
            continue;
        }
        let old = holds(&was, p);
        let want = if erases { old && !went } else { old || went };
        if holds(&is, p) != want {
            let what = match (want, went) {
                (true, true) => "the tip was there and it is not painted",
                (true, false) => "what the stroke did not touch is gone",
                (false, true) => "the eraser was there and it is not gone",
                (false, false) => "painted where the tip was not",
            };
            found.add(LAW, format!("{deed}: {what}"), format!("at {p:?}, {} from the line", stroke.nearness(p)));
            break;
        }
    }
    check_anchors(deed, &stroke, &was, &is, found);
}

/// What the stroke did not touch keeps its anchors, and it brings few new ones.
fn check_anchors(deed: &str, stroke: &Stroke, was: &[Blob], is: &[Blob], found: &mut Found) {
    let now: Vec<Point> = is.iter().flat_map(|b| b.seen.anchors()).flatten().collect();
    for (i, blob) in was.iter().enumerate() {
        for (r, ring) in blob.seen.rings.iter().enumerate() {
            for (k, side) in ring.iter().enumerate() {
                let p = side.a;
                let beside = [k, (k + ring.len() - 1) % ring.len()];
                // Clear of the stroke, of every other blob and of the rest of its own outline.
                let clear = stroke.covers(p) == Some(false)
                    && !was.iter().enumerate().any(|(j, other)| {
                        j != i && (other.holds(p) || other.seen.sides().any(|s| s.is_near(p, CLEAR)))
                    })
                    && !blob.seen.rings.iter().enumerate().any(|(q, ring)| {
                        ring.iter().enumerate().any(|(l, s)| (q != r || !beside.contains(&l)) && s.is_near(p, CLEAR))
                    });
                // On the outline: some of what lies around is in the blob, and some is not.
                let around: Vec<bool> = (0..16)
                    .map(|n| f64::from(n) * 0.3927 + 0.11)
                    .map(|w| blob.holds((p.0 + 0.03 * w.cos(), p.1 + 0.03 * w.sin())))
                    .collect();
                if !clear || !around.contains(&true) || !around.contains(&false) {
                    continue;
                }
                found.asked(format!("{LAW}: an anchor beside the stroke"));
                if !now.iter().any(|q| dist(p, *q) < 1e-5) {
                    return found.add(LAW, format!("{deed}: an anchor that it did not touch is gone"), format!("{p:?}"));
                }
            }
        }
    }
    let old: usize = was.iter().map(|b| b.seen.sides().count()).sum();
    let most = 40 + 5 * old + 40 * stroke.sides.len();
    if now.len() > most {
        let detail = format!("{} anchors after {old}, by a line of {} sides", now.len(), stroke.sides.len());
        found.add(LAW, format!("{deed}: more anchors than curves need"), detail);
    }
}
