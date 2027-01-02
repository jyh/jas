//! *keys*: what Shift and Alt do in a drag (TOOLS.md, *Shift and Alt in a drag*).
//!
//! Only what is seen on the page is asked: the direction of a line, the way of
//! what was moved, the middle of a new shape, and that a copy leaves the
//! original alone. Which step is the nearest one is a matter for the tests.

use crate::compare::{Tolerance, documents, same_drawing};
use crate::drawing::{Path, all_transforms_are_tame, as_json, paths, without_selection};
use crate::found::Found;
use crate::make_drawing::body;
use jas_dioxus::document::document::Document;
use jas_dioxus::geometry::element::Element;
use jas_dioxus::geometry::live::LiveVariant;
use serde_json::{Value, json};

const LAW: &str = "keys";

type Point = (f64, f64);

/// After a drag with a tool. `events` are those of the step, press first.
pub fn check(tool: &str, events: &Value, before: &Document, after: &Document, found: &mut Found) {
    let Some(events) = events.as_array().filter(|e| e.len() > 2) else { return };
    // With numbers that a transform has eaten nothing can be measured.
    if !all_transforms_are_tame(before) {
        return;
    }
    let (press, release) = (&events[0], &events[events.len() - 1]);
    let holds = |event: &Value, key: &str| event[key] == json!(true);
    let from = (press["x"].as_f64().unwrap_or(0.0), press["y"].as_f64().unwrap_or(0.0));
    match tool {
        "line" | "rect" | "rounded_rect" | "ellipse" | "polygon" | "star" => {
            let Some(points) = the_new_one(before, after) else { return };
            if tool == "line" && holds(release, "shift") {
                found.asked(LAW);
                on_a_step(tool, "the line", points[0], points[1], found);
            }
            if holds(release, "alt") {
                found.asked(LAW);
                let middle = mean(&points);
                if distance(middle, from) > allowed(&[middle, from]) {
                    found.add(
                        LAW,
                        format!("tool {tool} with Alt: the press is not the middle"),
                        format!("{from:?} {middle:?}"),
                    );
                }
            }
        }
        // Escape and a click are told elsewhere; Alt at the press counts for a click.
        "scale" | "rotate" | "shear" if holds(release, "alt") => {
            if !same_drawing(before, after) {
                the_originals_stay(tool, before, after, found);
            }
        }
        "selection" | "interior_selection" => {
            // A transformed element round what was pulled is no copy.
            let drawn = |doc: &Document| {
                let is_wrapper =
                    |p: &&Path| matches!(doc.get_element(p), Some(Element::Live(LiveVariant::Transformed(_))));
                let all = paths(doc);
                all.len() - all.iter().filter(is_wrapper).count()
            };
            let more = drawn(after) > drawn(before);
            if more {
                the_originals_stay(tool, before, after, found);
            } else if holds(release, "shift") && events[1..].iter().all(|e| holds(e, "shift")) {
                the_way_is_on_a_step(tool, before, after, found);
            }
        }
        _ => {}
    }
}

/// The points on the page of the element that a drawing tool has just made:
/// the ends of a line, the corners of a shape, the middle of an ellipse. `None`
/// when it made none, or when it went into a mask.
pub fn the_new_one(before: &Document, after: &Document) -> Option<Vec<Point>> {
    let [entry] = after.selection.as_slice() else { return None };
    if paths(after).len() != paths(before).len() + 1 {
        return None;
    }
    points_of(after, &entry.path)
}

/// Points of the element at `path` whose mean is its middle, on the page.
fn points_of(doc: &Document, path: &Path) -> Option<Vec<Point>> {
    let value = as_json(doc.get_element(path)?);
    let (kind, fields) = body(&value);
    let f = |name: &str| fields[name].as_f64().unwrap_or(0.0);
    let mut points: Vec<Point> = match kind.as_str() {
        "Line" => vec![(f("x1"), f("y1")), (f("x2"), f("y2"))],
        "Rect" => vec![(f("x"), f("y")), (f("x") + f("width"), f("y") + f("height"))],
        "Ellipse" => vec![(f("cx"), f("cy"))],
        "Polygon" => {
            let number = |p: &Value, i: usize| p[i].as_f64().unwrap_or(0.0);
            fields["points"].as_array()?.iter().map(|p| (number(p, 0), number(p, 1))).collect()
        }
        _ => return None,
    };
    for n in (1..=path.len()).rev() {
        let holder = doc.get_element(&path[..n].to_vec())?;
        // Such a one has a matrix of its own beside its transform.
        if matches!(holder, Element::Live(_)) {
            return None;
        }
        if let Some(t) = holder.common().transform {
            points.iter_mut().for_each(|p| *p = t.apply_point(p.0, p.1));
        }
    }
    (!points.is_empty() && points.iter().all(|p| p.0.is_finite() && p.1.is_finite())).then_some(points)
}

fn mean(points: &[Point]) -> Point {
    let n = points.len() as f64;
    let sum = points.iter().fold((0.0, 0.0), |s, p| (s.0 + p.0, s.1 + p.1));
    (sum.0 / n, sum.1 / n)
}
fn distance(a: Point, b: Point) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}
/// How far rounding may carry a point that went into a layer and back.
fn allowed(points: &[Point]) -> f64 {
    points.iter().fold(1.0, |most: f64, p| most.max(p.0.abs()).max(p.1.abs())) * 1e-6
}

/// The way from `a` to `b` is level, upright, or slants by 45 degrees.
fn on_a_step(tool: &str, what: &str, a: Point, b: Point, found: &mut Found) {
    let (dx, dy) = ((b.0 - a.0).abs(), (b.1 - a.1).abs());
    if dx.min(dy).min((dx - dy).abs()) > allowed(&[a, b]) {
        found.add(
            LAW,
            format!("tool {tool} with Shift: {what} is not on a step of 45 degrees"),
            format!("{a:?} {b:?}"),
        );
    }
}

/// Every selected element that is still in its place in the tree went a way on
/// a step.
fn the_way_is_on_a_step(tool: &str, before: &Document, after: &Document, found: &mut Found) {
    for entry in &after.selection {
        if let (Some(was), Some(is)) = (points_of(before, &entry.path), points_of(after, &entry.path))
            && was.len() == is.len()
            && was != is
        {
            found.asked(LAW);
            on_a_step(tool, "the way", was[0], is[0], found);
        }
    }
}

/// Without the copies, which are what is selected, the drawing is the old one.
fn the_originals_stay(tool: &str, before: &Document, after: &Document, found: &mut Found) {
    found.asked(LAW);
    let mut rest = after.clone();
    let mut copies: Vec<Path> = after.selection.iter().map(|s| s.path.clone()).collect();
    copies.sort();
    for path in copies.iter().rev() {
        rest = rest.delete_element(path);
    }
    let changed = documents(&without_selection(before), &without_selection(&rest), Tolerance::Exact);
    found.add_all(LAW, &format!("tool {tool} with Alt, the originals"), changed);
}
