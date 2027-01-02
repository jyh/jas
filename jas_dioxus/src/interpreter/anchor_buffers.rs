//! Thread-local named buffers of Bezier anchor points.
//!
//! The point-buffer module (`point_buffers.rs`) holds plain `(x, y)`
//! tuples — enough for Lasso/Pencil. The Pen tool needs richer per-
//! entry state: each anchor has incoming and outgoing Bezier handles
//! plus a smooth/corner flag. Storing this inside the tool's YAML
//! state scope would require nested-field reads the evaluator can't
//! traverse naturally, so we keep anchor buffers parallel to point
//! buffers.
//!
//! Buffer names are free-form (conventionally the tool id:
//! `"pen"`). Each buffer is an independent `Vec<Anchor>`. Tools clear
//! their buffer at drag start and on tool-switch.
//!
//! Exposed to YAML via:
//!   - effect `anchor.push:           { buffer, x, y }`
//!   - effect `anchor.set_last_out:   { buffer, hx, hy }`  mirrors in-handle
//!   - effect `anchor.pop:            { buffer }`
//!   - effect `anchor.clear:          { buffer }`
//!   - effect `anchor.take:           { buffer, x, y, radius }`  holds what is there
//!   - effect `anchor.move_taken:     { buffer, x, y, shift }`  it follows the pointer
//!   - primitive `anchor_buffer_length("<name>") -> number`
//!   - primitive `anchor_buffer_close_hit("<name>", x, y, radius) -> bool`
//!   - primitive `anchor_buffer_hit("<name>", x, y, radius) -> bool`
//!   - effect `doc.add_path_from_anchor_buffer: { buffer, closed }`
//!   - overlay render type `pen_overlay`

use std::cell::RefCell;
use std::collections::HashMap;

/// A single Bezier anchor — position plus the incoming and outgoing
/// tangent handles. `smooth` is `true` when the anchor was placed
/// with a drag (out-handle set explicitly); `false` for plain
/// click-placed corner anchors.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Anchor {
    pub x: f64,
    pub y: f64,
    pub hx_in: f64,
    pub hy_in: f64,
    pub hx_out: f64,
    pub hy_out: f64,
    pub smooth: bool,
}

impl Anchor {
    /// Construct a corner anchor at `(x, y)` — both handles coincide
    /// with the anchor position. Drag on mouse-down converts this
    /// into a smooth anchor via [`set_last_out_handle`].
    pub fn corner(x: f64, y: f64) -> Self {
        Self {
            x,
            y,
            hx_in: x,
            hy_in: y,
            hx_out: x,
            hy_out: y,
            smooth: false,
        }
    }
}

/// What of an anchor a press can take hold of.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Part {
    Anchor,
    In,
    Out,
}

/// What a press has taken: which part of which anchor, that anchor as it was
/// then, and where the press was.
#[derive(Debug, Clone, Copy)]
struct Taken {
    index: usize,
    part: Part,
    from: Anchor,
    x: f64,
    y: f64,
}

thread_local! {
    static BUFFERS: RefCell<HashMap<String, Vec<Anchor>>> =
        RefCell::new(HashMap::new());
    static TAKEN: RefCell<HashMap<String, Taken>> =
        RefCell::new(HashMap::new());
}

pub fn push(name: &str, x: f64, y: f64) {
    BUFFERS.with(|b| {
        b.borrow_mut()
            .entry(name.to_string())
            .or_default()
            .push(Anchor::corner(x, y));
    });
}

pub fn pop(name: &str) {
    BUFFERS.with(|b| {
        if let Some(v) = b.borrow_mut().get_mut(name) {
            v.pop();
        }
    });
}

pub fn clear(name: &str) {
    BUFFERS.with(|b| {
        b.borrow_mut().remove(name);
    });
    TAKEN.with(|t| {
        t.borrow_mut().remove(name);
    });
}

pub fn length(name: &str) -> usize {
    BUFFERS.with(|b| b.borrow().get(name).map(|v| v.len()).unwrap_or(0))
}

/// Update the last anchor's outgoing handle to `(hx, hy)`, and mirror
/// the incoming handle around the anchor so the curve through this
/// point is tangent-continuous. Flips `smooth` to true. No-op if the
/// buffer is empty.
pub fn set_last_out_handle(name: &str, hx: f64, hy: f64) {
    BUFFERS.with(|b| {
        if let Some(v) = b.borrow_mut().get_mut(name) {
            if let Some(last) = v.last_mut() {
                last.hx_out = hx;
                last.hy_out = hy;
                last.hx_in = 2.0 * last.x - hx;
                last.hy_in = 2.0 * last.y - hy;
                last.smooth = true;
            }
        }
    });
}

/// The handle or the anchor nearest to `(x, y)`, at most `radius` away; of
/// equally near ones a handle before an anchor, and the later placed first. A
/// handle that lies on its anchor, within 0.01, is none.
pub fn hit(name: &str, x: f64, y: f64, radius: f64) -> Option<(usize, Part)> {
    with_anchors(name, |anchors| {
        let handles = anchors.iter().enumerate().rev().flat_map(|(i, a)| {
            [(Part::Out, a.hx_out, a.hy_out), (Part::In, a.hx_in, a.hy_in)]
                .into_iter()
                .filter(|h| (h.1 - a.x).hypot(h.2 - a.y) > 0.01)
                .map(move |(part, hx, hy)| (i, part, hx, hy))
        });
        let points = anchors.iter().enumerate().rev().map(|(i, a)| (i, Part::Anchor, a.x, a.y));
        let mut best: Option<(usize, Part, f64)> = None;
        for (i, part, px, py) in handles.chain(points) {
            let d = (x - px).hypot(y - py);
            if d <= radius && best.is_none_or(|b| d < b.2) {
                best = Some((i, part, d));
            }
        }
        best.map(|(i, part, _)| (i, part))
    })
}

/// Take hold of what [`hit`] finds; nothing there, nothing held. Answers where
/// the anchor lies that is held; none for a handle.
pub fn take(name: &str, x: f64, y: f64, radius: f64) -> Option<(f64, f64)> {
    let taken = hit(name, x, y, radius).map(|(index, part)| Taken {
        index, part, from: with_anchors(name, |a| a[index]), x, y,
    });
    TAKEN.with(|t| match taken {
        Some(taken) => { t.borrow_mut().insert(name.to_string(), taken); }
        None => { t.borrow_mut().remove(name); }
    });
    taken.filter(|t| t.part == Part::Anchor).map(|t| (t.from.x, t.from.y))
}

/// Move what is held as far as the pointer, now at `(x, y)`, is from the press.
/// An anchor takes its handles along. A handle turns the one opposite, which
/// keeps its own length, as in a finished path. With `shift` an anchor's way,
/// or a handle's place about its anchor, is held to steps of 45 degrees.
/// Answers where the last anchor is now.
pub fn move_taken(name: &str, x: f64, y: f64, shift: bool) -> Option<(f64, f64)> {
    use crate::geometry::element::reflect_handle_keep_distance;
    let t = TAKEN.with(|t| t.borrow().get(name).copied())?;
    let mut a = t.from;
    // Where the held part stands about the point that Shift holds it to.
    let (ox, oy) = match t.part {
        Part::Anchor => (0.0, 0.0),
        Part::Out => (a.hx_out - a.x, a.hy_out - a.y),
        Part::In => (a.hx_in - a.x, a.hy_in - a.y),
    };
    let (mut dx, mut dy) = (x - t.x, y - t.y);
    if shift {
        let held = super::expr_eval::hold_45(ox + dx, oy + dy);
        (dx, dy) = (held.0 - ox, held.1 - oy);
    }
    match t.part {
        Part::Anchor => {
            (a.x, a.y) = (a.x + dx, a.y + dy);
            (a.hx_in, a.hy_in) = (a.hx_in + dx, a.hy_in + dy);
            (a.hx_out, a.hy_out) = (a.hx_out + dx, a.hy_out + dy);
        }
        Part::Out => {
            (a.hx_out, a.hy_out) = (a.hx_out + dx, a.hy_out + dy);
            (a.hx_in, a.hy_in) = reflect_handle_keep_distance(a.x, a.y, a.hx_out, a.hy_out, a.hx_in, a.hy_in);
        }
        Part::In => {
            (a.hx_in, a.hy_in) = (a.hx_in + dx, a.hy_in + dy);
            (a.hx_out, a.hy_out) = reflect_handle_keep_distance(a.x, a.y, a.hx_in, a.hy_in, a.hx_out, a.hy_out);
        }
    }
    BUFFERS.with(|b| {
        if let Some(slot) = b.borrow_mut().get_mut(name).and_then(|v| v.get_mut(t.index)) {
            *slot = a;
        }
    });
    with_anchors(name, |b| b.last().map(|a| (a.x, a.y)))
}

/// Return the first anchor, if any. Used by close-hit detection —
/// the user closes a Pen path by clicking near the starting anchor.
pub fn first(name: &str) -> Option<Anchor> {
    BUFFERS.with(|b| b.borrow().get(name).and_then(|v| v.first().copied()))
}

/// Run `f` with a borrowed view of the named buffer; empty slice
/// when the buffer doesn't exist.
pub fn with_anchors<F, R>(name: &str, f: F) -> R
where
    F: FnOnce(&[Anchor]) -> R,
{
    BUFFERS.with(|b| {
        let borrowed = b.borrow();
        f(borrowed.get(name).map(|v| v.as_slice()).unwrap_or(&[]))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn push_creates_corner_anchor() {
        clear("test_a");
        push("test_a", 10.0, 20.0);
        let a = first("test_a").unwrap();
        assert_eq!(a.x, 10.0);
        assert_eq!(a.y, 20.0);
        assert_eq!(a.hx_in, 10.0);
        assert_eq!(a.hy_in, 20.0);
        assert_eq!(a.hx_out, 10.0);
        assert_eq!(a.hy_out, 20.0);
        assert!(!a.smooth);
        clear("test_a");
    }

    #[test]
    fn set_last_out_handle_mirrors_in_handle() {
        clear("test_b");
        push("test_b", 50.0, 50.0);
        // Drag out-handle to (60, 50) — in-handle mirrors to (40, 50).
        set_last_out_handle("test_b", 60.0, 50.0);
        let a = with_anchors("test_b", |pts| pts[0]);
        assert_eq!(a.hx_out, 60.0);
        assert_eq!(a.hy_out, 50.0);
        assert_eq!(a.hx_in, 40.0);
        assert_eq!(a.hy_in, 50.0);
        assert!(a.smooth);
        clear("test_b");
    }

    #[test]
    fn pop_removes_last() {
        clear("test_c");
        push("test_c", 1.0, 2.0);
        push("test_c", 3.0, 4.0);
        assert_eq!(length("test_c"), 2);
        pop("test_c");
        assert_eq!(length("test_c"), 1);
        let kept = first("test_c").unwrap();
        assert_eq!((kept.x, kept.y), (1.0, 2.0));
        clear("test_c");
    }

    /// A handle that is taken again turns the opposite one and leaves its
    /// length alone; an anchor takes both along. Swift:
    /// `takenHandlesAndAnchorsFollowThePointer`.
    #[test]
    fn what_is_taken_follows_the_pointer() {
        clear("test_t");
        push("test_t", 0.0, 0.0);
        set_last_out_handle("test_t", 20.0, 0.0);
        push("test_t", 100.0, 0.0);
        assert_eq!(hit("test_t", 23.0, 0.0, 8.0), Some((0, Part::Out)));
        assert_eq!(hit("test_t", 103.0, 0.0, 8.0), Some((1, Part::Anchor)), "a corner has no handles");
        assert_eq!(hit("test_t", 50.0, 0.0, 8.0), None);
        take("test_t", 23.0, 0.0, 8.0);
        move_taken("test_t", 3.0, 30.0, false);
        let a = with_anchors("test_t", |a| a[0]);
        assert_eq!((a.hx_out, a.hy_out), (0.0, 30.0), "by as much as the pointer went");
        assert!((a.hx_in, a.hy_in + 20.0).0.abs() < 1e-9 && (a.hy_in + 20.0).abs() < 1e-9, "{a:?}");
        take("test_t", 1.0, 0.0, 8.0);
        move_taken("test_t", 11.0, 5.0, false);
        let a = with_anchors("test_t", |a| a[0]);
        assert_eq!((a.x, a.y, a.hx_out, a.hy_out), (10.0, 5.0, 10.0, 35.0));
        take("test_t", 50.0, 50.0, 8.0);
        move_taken("test_t", 60.0, 60.0, false);
        assert_eq!(with_anchors("test_t", |b| b[0]), a, "nothing taken, nothing moved");
        // Shift: the anchor goes level, and a handle stands level about its anchor.
        take("test_t", 10.0, 5.0, 1.0);
        assert_eq!(move_taken("test_t", 40.0, 10.0, true), Some((100.0, 0.0)), "the last anchor stays");
        assert_eq!(with_anchors("test_t", |a| (a[0].x, a[0].y)), (40.0, 5.0));
        take("test_t", 41.0, 36.0, 3.0);
        move_taken("test_t", 81.0, 12.0, true);
        assert_eq!(with_anchors("test_t", |a| (a[0].hx_out, a[0].hy_out)), (80.0, 5.0));
        take("test_t", 100.0, 0.0, 1.0);
        assert_eq!(move_taken("test_t", 110.0, 7.0, false), Some((110.0, 7.0)));
        clear("test_t");
    }

    #[test]
    fn set_last_out_handle_on_empty_is_noop() {
        clear("test_d");
        set_last_out_handle("test_d", 10.0, 20.0);
        assert_eq!(length("test_d"), 0);
    }

    #[test]
    fn buffers_are_independent() {
        clear("test_e");
        clear("test_f");
        push("test_e", 1.0, 2.0);
        push("test_f", 10.0, 20.0);
        assert_eq!(length("test_e"), 1);
        assert_eq!(length("test_f"), 1);
        clear("test_e");
        clear("test_f");
    }
}
