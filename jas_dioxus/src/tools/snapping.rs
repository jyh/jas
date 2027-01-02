//! Smart Snapping, the part of the tools: before each event of the pointer the
//! tool's `snap` entries say what it lets catch, and the tool gets the caught
//! place as the place of the pointer (`specification/SNAPPING.md`, *For the
//! tools*). Twin of JasSwift `SnapHost.swift`.

use serde_json::Value as Json;

use crate::algorithms::snapping::{catch, held, marks, Around, Caught, Mark, Moved, Point, Way};
use crate::document::box_tool::{boxed, held as held_by_the_box};
use crate::document::document::{Document, ElementPath, SelectionKind};
use crate::document::model::Model;
use crate::document::selection_geometry::drawn_path;
use crate::document::snap::{around_artboards, artboards_box, Look, Snapping};
use crate::interpreter::effects::value_to_json;
use crate::interpreter::expr::eval;
use crate::painter::overlay_ctx::OverlayCtx;

/// So many dots from the press the hand must have been before anything catches
/// anew: a click stays a click.
const A_MOVE: f64 = 4.0;

const PINK: &str = "#d6157c";

/// What was looked up around, and for what: a drag asks the same again at every
/// move.
#[derive(Debug, Clone, PartialEq)]
struct For {
    view: [f64; 5],
    snapping: Snapping,
    entered: Option<Vec<usize>>,
    moving: Vec<ElementPath>,
    artboards: Option<Vec<String>>,
    copy: bool,
    points: bool,
    generation: Option<u64>,
}

/// From the press to the release.
struct Gesture {
    press: Point,
    /// The place that the press got.
    kept: Point,
    far: bool,
    /// The drawing after the press, which every move is measured against.
    doc: Document,
    /// What the document was at after the tool's last event; something else that
    /// writes in between (an arrow key, Undo) ends the catching of this drag.
    generation: u64,
    left: bool,
}

#[derive(Default)]
pub struct Snap {
    gesture: Option<Gesture>,
    known: Option<(For, Around)>,
    marks: Vec<Mark>,
}

/// One event of the pointer, as the tool would get it without catching.
pub struct Pointer {
    pub at: Point,
    pub press: bool,
    pub shift: bool,
}

/// The place that an entry of `snap` lets the pointer have.
struct Place {
    to: Point,
    marks: Vec<Mark>,
}

impl Snap {
    pub fn forget(&mut self) {
        *self = Self::default();
    }

    /// The press has been handled: the drag begins.
    pub fn begin(&mut self, press: Point, kept: Point, model: &Model) {
        self.gesture = Some(Gesture { press, kept, far: false, doc: model.document().clone(), generation: model.generation(), left: false });
    }

    pub fn handled(&mut self, model: &Model) {
        if let Some(g) = &mut self.gesture {
            g.generation = model.generation();
        }
    }

    /// What was around is forgotten too: until the next drag anything may change.
    pub fn end(&mut self) {
        self.gesture = None;
        self.known = None;
        self.marks.clear();
    }

    /// Where the tool gets the pointer. `entries` are its `snap`, `ctx` what its
    /// expressions see, with the event as it came.
    pub fn place(&mut self, entries: &[Json], ctx: &Json, pointer: &Pointer, model: &Model) -> Point {
        let p = pointer.at;
        let zoom = if model.zoom_level > 0.0 { model.zoom_level } else { 1.0 };
        if pointer.press {
            self.end();
        }
        if let Some(g) = &mut self.gesture {
            g.far |= (p.0 - g.press.0).hypot(p.1 - g.press.1) * zoom > A_MOVE;
            g.left |= g.generation != model.generation();
        }
        let truthy = |e: Option<&Json>| match e {
            None => false,
            Some(Json::String(s)) => eval(s, ctx).to_bool(),
            Some(v) => v.as_bool().unwrap_or(false),
        };
        let Some(entry) = entries.iter().find(|e| e.get("if").is_none_or(|_| truthy(e.get("if")))) else {
            self.marks.clear();
            return p;
        };
        let along_with_the_press = |g: &Gesture| (g.kept.0 + (p.0 - g.press.0), g.kept.1 + (p.1 - g.press.1));
        let what = entry.get("catch").and_then(|v| v.as_str()).unwrap_or("none");
        if let Some(g) = &self.gesture
            && (what == "none" || !g.far)
        {
            return along_with_the_press(g);
        }
        self.marks.clear();
        // A point that was pressed goes as the hand goes, from where it was pressed.
        let free = self.gesture.as_ref().filter(|_| entry.get("x").is_some()).map_or(p, along_with_the_press);
        let Some(snapping) = model.snapping.filter(|_| what != "none" && !self.gesture.as_ref().is_some_and(|g| g.left)) else {
            return free;
        };
        let place = self.caught(entry, what, ctx, pointer, model, snapping, zoom, truthy(entry.get("copy")));
        let Some(Place { to, marks }) = place else { return free };
        // What shows it is for the button that is held, not for the Pen's way to
        // its next point.
        if pointer.press || self.gesture.is_some() {
            self.marks = marks;
        }
        to
    }

    #[allow(clippy::too_many_arguments)]
    fn caught(&mut self, entry: &Json, what: &str, ctx: &Json, pointer: &Pointer, model: &Model, snapping: Snapping, zoom: f64, copy: bool) -> Option<Place> {
        let p = pointer.at;
        let doc = self.gesture.as_ref().map_or_else(|| model.document(), |g| &g.doc);
        let number = |key: &str| entry.get(key).and_then(|v| v.as_str()).and_then(|e| value_to_json(&eval(e, ctx)).as_f64());
        let pair = |a: &str, b: &str| Some((number(a)?, number(b)?));
        let hold = if pointer.shift { entry.get("hold").and_then(|v| v.as_str()).unwrap_or("none") } else { "none" };
        let press = self.gesture.as_ref().map_or(p, |g| g.press);
        // The place that the tool got for the press: its own way begins there.
        let kept = self.gesture.as_ref().map_or(p, |g| g.kept);
        let way_of_the_hand = (p.0 - press.0, p.1 - press.1);
        let holds = hold != "none";
        let on = |base: Point, d: Point| (base.0 + d.0, base.1 + d.1);

        // What moves, where it is without catching; the one way that it can go;
        // and where the hand is then.
        let (mut moving, mut artboards): (Vec<ElementPath>, Option<Vec<String>>) = (Vec::new(), None);
        let mut points = false;
        let (moved, way, hand): (Moved, Option<Way>, Point) = match what {
            "point" => {
                points = true;
                // Named, but not there: what was pressed does not move.
                if entry.get("x").is_some() && pair("x", "y").is_none() {
                    return None;
                }
                moving = doc.selection.iter().filter(|es| pair("x", "y").is_some() && !matches!(&es.kind, SelectionKind::Partial(s) if s.is_empty()))
                    .map(|es| drawn_path(doc, &es.path)).collect();
                let (base, way) = match pair("x", "y") {
                    Some(at) => (at, way_of_the_hand),
                    None => {
                        let base = pair("from_x", "from_y").or(self.gesture.as_ref().map(|g| g.kept)).unwrap_or(p);
                        (base, (p.0 - base.0, p.1 - base.1))
                    }
                };
                if holds && (self.gesture.is_some() || pair("from_x", "from_y").is_some()) {
                    let d = held(hold, way);
                    (Moved::Point(on(base, d)), Some(Way { along: d }), if pair("x", "y").is_some() { on(kept, d) } else { on(base, d) })
                } else if pair("x", "y").is_some() {
                    (Moved::Point(on(base, way)), None, on(kept, way))
                } else {
                    (Moved::Point(p), None, p)
                }
            }
            "selection" | "artboards" => {
                let (l, t, r, b) = if what == "selection" {
                    moving = held_by_the_box(doc);
                    self.look(doc, &moving, copy, model, snapping, false).moved()?
                } else {
                    let ids = artboards_of(ctx, copy);
                    let all = artboards_box(doc, &ids)?;
                    artboards = Some(ids);
                    all
                };
                let d = if holds { held(hold, way_of_the_hand) } else { way_of_the_hand };
                (Moved::Box(l + d.0, t + d.1, r + d.0, b + d.1), holds.then_some(Way { along: d }), on(press, d))
            }
            "box" => {
                let hit = value_to_json(&eval(entry.get("hit")?.as_str()?, ctx));
                let b = boxed(doc)?;
                let (at, along_a_side, fixed) = b.shape.taken(hit.as_str()?, pointer_alt(ctx))?;
                moving = held_by_the_box(doc);
                let pull = b.shape.pull(hit.as_str()?, press, p, pointer.shift, pointer_alt(ctx), b.frame.is_some())?;
                let now = b.shape.pulled(&pull).apply_point(at.0, at.1);
                let way = (along_a_side || pointer.shift).then_some(Way { along: (now.0 - fixed.0, now.1 - fixed.1) });
                // The hand on the same way, so that the pull gives this place again.
                (Moved::Point(now), way, on(press, (now.0 - at.0, now.1 - at.1)))
            }
            _ => return None,
        };

        let asked = For {
            view: [model.zoom_level, model.view_offset_x, model.view_offset_y, model.viewport_w, model.viewport_h],
            snapping, entered: model.isolation_stack.last().cloned(), moving, artboards, copy, points,
            generation: self.gesture.is_none().then(|| model.generation()),
        };
        if !matches!(&self.known, Some((was, _)) if *was == asked) {
            let around = match &asked.artboards {
                Some(ids) => around_artboards(doc, ids, copy, window(model)),
                None => self.look(doc, &asked.moving, copy, model, snapping, points).around(),
            };
            self.known = Some((asked, around));
        }
        let (_, around) = self.known.as_ref()?;
        let Caught { by, to } = catch(around, &moved, way, snapping.reach / zoom)?;
        let there = match moved {
            Moved::Point(q) => Moved::Point(to.unwrap_or((q.0 + by.0, q.1 + by.1))),
            Moved::Box(l, t, r, b) => Moved::Box(l + by.0, t + by.1, r + by.0, b + by.1),
        };
        // A point under the hand itself gets exactly the numbers of the line.
        let the_hand_itself = what == "point" && pair("x", "y").is_none();
        Some(Place {
            to: if let (true, Some(to)) = (the_hand_itself, to) { to } else { on(hand, by) },
            marks: marks(around, &there, way),
        })
    }

    fn look<'a>(&self, doc: &'a Document, moving: &'a [ElementPath], copy: bool, model: &'a Model, snapping: Snapping, points: bool) -> Look<'a> {
        Look { doc, moving, copy, entered: model.isolation_stack.last().map(|p| p.as_slice()), window: window(model), snapping, points }
    }

    /// The pink lines, over the tool's own overlay.
    pub fn draw(&self, model: &Model, ctx: &mut OverlayCtx) {
        if self.marks.is_empty() {
            return;
        }
        let z = model.zoom_level;
        // The middle of the dot it falls in: between two dots the line would be pale.
        let dot = |(x, y): Point| {
            (
                (x * z + model.view_offset_x).floor() + 0.5,
                (y * z + model.view_offset_y).floor() + 0.5,
            )
        };
        ctx.set_stroke_style_str(PINK);
        ctx.set_line_width(1.0);
        ctx.set_line_dash(&[]);
        let mut line = |(x1, y1): Point, (x2, y2): Point| {
            ctx.begin_path();
            ctx.move_to(x1, y1);
            ctx.line_to(x2, y2);
            ctx.stroke();
        };
        for mark in &self.marks {
            match *mark {
                Mark::Line(a, b) => line(dot(a), dot(b)),
                Mark::Cross(at) => {
                    let (x, y) = dot(at);
                    line((x - 6.5, y), (x + 6.5, y));
                    line((x, y - 6.5), (x, y + 6.5));
                }
            }
        }
    }

    #[cfg(test)]
    pub fn shown(&self) -> &[Mark] {
        &self.marks
    }
}

/// Left, top, right, bottom of the window, on the page.
fn window(model: &Model) -> (f64, f64, f64, f64) {
    let z = if model.zoom_level > 0.0 { model.zoom_level } else { 1.0 };
    let (l, t) = (-model.view_offset_x / z, -model.view_offset_y / z);
    (l, t, l + model.viewport_w / z, t + model.viewport_h / z)
}

fn pointer_alt(ctx: &Json) -> bool {
    ctx.pointer("/event/modifiers/alt").and_then(|v| v.as_bool()).unwrap_or(false)
}

/// The artboards that a drag of the Artboard tool moves: the selected ones, else
/// the pressed one; a copy is of the pressed one alone.
fn artboards_of(ctx: &Json, copy: bool) -> Vec<String> {
    let ids: Vec<String> = ctx.pointer("/active_document/artboards_panel_selection_ids").and_then(|v| v.as_array())
        .map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default();
    if !copy && !ids.is_empty() {
        return ids;
    }
    // Once the copy is made, the pressed one is its source.
    ["/tool/artboard/duplicate_source_id", "/tool/artboard/hit_artboard_id"].iter()
        .filter_map(|at| ctx.pointer(at).and_then(|v| v.as_str()).map(String::from)).take(1).collect()
}
