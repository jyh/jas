//! The box with handles: which squares it shows, what a press on it takes, and
//! what pulling a square does (`specification/BOX.md`). The reference is
//! `workspace_interpreter/box_handles.py`; the corpus the three read is
//! `test_fixtures/box_tool/handles.json`.
//!
//! Points are the page's. A pull is always asked with the box AS IT WAS AT THE
//! PRESS, so it has no memory: a pointer that comes back finds what was there.

use crate::geometry::element::{Bounds, Transform};

type Point = (f64, f64);

/// Pixels to a square, within which a press takes it.
const REACH: f64 = 8.0;
/// Pixels to a corner, outside the box, within which a press turns.
const TURN_REACH: f64 = 24.0;
/// A side of fewer pixels has no square at its middle.
const LEAST_FOR_MIDDLE: f64 = 24.0;
/// A box whose two sides have fewer pixels has no square at all.
const LEAST_FOR_ANY: f64 = 12.0;
/// A side shorter than this, on the page, is none.
const NO_SIDE: f64 = 1e-9;
/// What a pull leaves of a side, on the page.
const SHORTEST: f64 = 0.01;
/// And of a text's frame, in its own coordinates.
const SHORTEST_FRAME: f64 = 1.0;

/// Each square's name and place on the box, in the order that settles a tie.
const PLACES: [(&str, Point); 8] = [
    ("nw", (0.0, 0.0)), ("ne", (1.0, 0.0)), ("se", (1.0, 1.0)), ("sw", (0.0, 1.0)),
    ("n", (0.5, 0.0)), ("e", (1.0, 0.5)), ("s", (0.5, 1.0)), ("w", (0.0, 0.5)),
];

fn place(name: &str) -> Option<Point> {
    PLACES.iter().find(|(n, _)| *n == name).map(|(_, p)| *p)
}

/// A rectangle in its own coordinates, and what carries them to the page: a
/// transform that keeps right angles and has an inverse.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HandleBox {
    pub to_page: Transform,
    pub rect: Bounds,
}

/// What a pull does: the factor along each side, about the point `still` in the
/// box's own coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pull {
    pub sx: f64,
    pub sy: f64,
    pub still: Point,
}

impl HandleBox {
    /// The lengths of the two sides on the page.
    fn sides(&self) -> Point {
        let (m, (_, _, w, h)) = (&self.to_page, self.rect);
        (w * m.a.hypot(m.b), h * m.c.hypot(m.d))
    }

    /// Where a place on the box, from (0, 0) to (1, 1), stands on the page.
    pub fn at(&self, (fx, fy): Point) -> Point {
        let (x, y, w, h) = self.rect;
        self.to_page.apply_point(x + w * fx, y + h * fy)
    }

    /// The four corners on the page, going round.
    pub fn corners(&self) -> [Point; 4] {
        [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)].map(|p| self.at(p))
    }

    /// The two ways along the box on the page, each of length 1.
    pub fn directions(&self) -> (Point, Point) {
        let one = |x: f64, y: f64| { let l = x.hypot(y); if l > 0.0 { (x / l, y / l) } else { (0.0, 0.0) } };
        (one(self.to_page.a, self.to_page.b), one(self.to_page.c, self.to_page.d))
    }

    /// The squares that the box has at this zoom, corners first, by name and
    /// place on the page.
    pub fn squares(&self, zoom: f64) -> Vec<(&'static str, Point)> {
        let (w, h) = self.sides();
        let has = |name: &str| match name {
            _ if w.max(h) * zoom < LEAST_FOR_ANY => false,
            "e" | "w" if h < NO_SIDE => true,
            "n" | "s" if w < NO_SIDE => true,
            _ if h < NO_SIDE || w < NO_SIDE => false,
            "n" | "s" => w * zoom >= LEAST_FOR_MIDDLE,
            "e" | "w" => h * zoom >= LEAST_FOR_MIDDLE,
            _ => true,
        };
        PLACES.iter().filter(|(n, _)| has(n)).map(|(n, p)| (*n, self.at(*p))).collect()
    }

    /// The square under the page point `p`, or `turn`; none when the press goes
    /// past the box.
    pub fn press(&self, p: Point, zoom: f64, shift: bool) -> Option<&'static str> {
        let far = |q: Point| (q.0 - p.0).hypot(q.1 - p.1) * zoom;
        let squares = self.squares(zoom);
        let own = self.to_page.inverse()?.apply_point(p.0, p.1);
        let (x, y, w, h) = self.rect;
        let inside = x <= own.0 && own.0 <= x + w && y <= own.1 && own.1 <= y + h;
        // Inside, a square reaches no further than a quarter of a side that it
        // pulls: a thin shape is still moved by its middle.
        let in_the_middle = |name: &str| place(name).is_some_and(|(fx, fy)| {
            fx != 0.5 && (own.0 - (x + w * fx)).abs() > w / 4.0 || fy != 0.5 && (own.1 - (y + h * fy)).abs() > h / 4.0
        });
        let mut best: Option<(f64, &'static str)> = None;
        for (name, q) in &squares {
            let d = far(*q);
            if d < REACH && best.is_none_or(|(least, _)| d < least) && !(inside && in_the_middle(name)) {
                best = Some((d, name));
            }
        }
        if let Some((_, name)) = best {
            return Some(name);
        }
        let near = self.corners().into_iter().any(|q| far(q) < TURN_REACH);
        (!squares.is_empty() && !shift && !inside && near).then_some("turn")
    }

    /// For a square that is pulled: its place on the page, whether it is the
    /// middle of a side, and the place that stays.
    pub fn taken(&self, name: &str, alt: bool) -> Option<(Point, bool, Point)> {
        let (fx, fy) = place(name)?;
        let still = if alt { (0.5, 0.5) } else { (1.0 - fx, 1.0 - fy) };
        Some((self.at((fx, fy)), fx == 0.5 || fy == 0.5, self.at(still)))
    }

    /// What pulling the square `name` from `start` to `p` does. `frame`: the box
    /// is a text's frame, which is never mirrored.
    pub fn pull(&self, name: &str, start: Point, p: Point, shift: bool, alt: bool, frame: bool) -> Option<Pull> {
        let ((fx, fy), back) = (place(name)?, self.to_page.inverse()?);
        let ((x, y, w, h), long) = (self.rect, self.sides());
        // A place in the middle of a side does not pull along that side.
        let pulls = [fx != 0.5, fy != 0.5];
        let fixed = if alt { [0.5, 0.5] } else { [1.0 - fx, 1.0 - fy] };
        let (at, to) = (back.apply_point(start.0, start.1), back.apply_point(p.0, p.1));
        let way = [to.0 - at.0, to.1 - at.1];
        let (mut factor, mut least) = ([1.0f64; 2], [0.0f64; 2]);
        for (i, (side, page)) in [(w, long.0), (h, long.1)].into_iter().enumerate() {
            if page < NO_SIDE {
                continue;
            }
            least[i] = (if frame { SHORTEST_FRAME / side } else { SHORTEST / page }).min(1.0);
            if pulls[i] {
                factor[i] = 1.0 + way[i] / (([fx, fy][i] - fixed[i]) * side);
                if frame {
                    factor[i] = factor[i].max(least[i]);
                }
            }
        }
        if shift {
            let size = match pulls {
                [true, true] => (factor[0] * factor[1]).abs().sqrt(),
                [true, false] => factor[0].abs(),
                _ => factor[1].abs(),
            };
            let floor = least[0].max(least[1]);
            for i in 0..2 {
                let mirrored = pulls[i] && factor[i] < 0.0 && size >= floor;
                factor[i] = if mirrored { -size } else { size.max(floor) };
            }
        } else {
            for i in 0..2 {
                if factor[i].abs() < least[i] {
                    factor[i] = least[i];
                }
            }
        }
        Some(Pull { sx: factor[0], sy: factor[1], still: (x + w * fixed[0], y + h * fixed[1]) })
    }

    /// `pull` as a transform of the page.
    pub fn pulled(&self, pull: &Pull) -> Transform {
        let (m, Pull { sx, sy, still }) = (&self.to_page, *pull);
        let (cx, cy) = m.apply_point(still.0, still.1);
        let (a, b, c, d) = if m.b == 0.0 && m.c == 0.0 {
            // An upright box: exactly the two factors, with nothing lost on the
            // way through the box's own coordinates.
            (sx, 0.0, 0.0, sy)
        } else {
            let det = m.a * m.d - m.b * m.c;
            ((m.a * sx * m.d - m.c * sy * m.b) / det, (m.b * sx * m.d - m.d * sy * m.b) / det,
             (m.c * sy * m.a - m.a * sx * m.c) / det, (m.d * sy * m.a - m.b * sx * m.c) / det)
        };
        Transform { a, b, c, d, e: cx - a * cx - c * cy, f: cy - b * cx - d * cy }
    }

    /// The pointer over a square: the double arrow nearest to the way it pulls.
    pub fn cursor(&self, name: &str) -> Option<&'static str> {
        if name == "turn" {
            return Some("rotate");
        }
        let ((fx, fy), m) = (place(name)?, &self.to_page);
        let one = |v: f64| if v == 0.0 { 1.0 } else { v };
        // The unit way outward: along one side, or half way between the two.
        let (kx, ky) = ((fx * 2.0 - 1.0) / one(m.a.hypot(m.b)), (fy * 2.0 - 1.0) / one(m.c.hypot(m.d)));
        let angle = (m.b * kx + m.d * ky).atan2(m.a * kx + m.c * ky).to_degrees();
        let step = (angle / 45.0 + 0.5).floor().rem_euclid(4.0) as usize;
        Some(["ew-resize", "nwse-resize", "ns-resize", "nesw-resize"][step.min(3)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn corpus() -> Value {
        let p = concat!(env!("CARGO_MANIFEST_DIR"), "/../test_fixtures/", "box_tool/handles.json");
        serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
    }

    fn cases(c: &Value, section: &str, least: usize) -> Vec<Value> {
        let all = c[section].as_array().unwrap().clone();
        assert!(all.len() >= least, "{section}: {} cases", all.len());
        all
    }

    fn numbers(v: &Value) -> Vec<f64> {
        v.as_array().unwrap().iter().map(|n| n.as_f64().unwrap()).collect()
    }

    fn point(v: &Value) -> Point {
        (v[0].as_f64().unwrap(), v[1].as_f64().unwrap())
    }

    fn boxed(c: &Value, case: &Value) -> HandleBox {
        let b = &c["boxes"][case["box"].as_str().unwrap()];
        let (m, r) = (numbers(&b[0]), numbers(&b[1]));
        HandleBox {
            to_page: Transform { a: m[0], b: m[1], c: m[2], d: m[3], e: m[4], f: m[5] },
            rect: (r[0], r[1], r[2], r[3]),
        }
    }

    fn near(got: &[f64], want: &[f64], what: &Value) {
        assert!(got.len() == want.len() && got.iter().zip(want).all(|(a, b)| (a - b).abs() <= 1e-6), "{what}: {got:?}, not {want:?}");
    }

    #[test]
    fn the_squares_stand_where_the_corpus_says() {
        let c = corpus();
        for case in cases(&c, "shown", 16) {
            let b = boxed(&c, &case);
            let got = b.squares(case["zoom"].as_f64().unwrap());
            assert_eq!(got.len(), case["expected"].as_object().unwrap().len(), "{case}");
            for (name, at) in got {
                near(&[at.0, at.1], &numbers(&case["expected"][name]), &case);
                assert_eq!(b.cursor(name), case["cursors"][name].as_str(), "{name}: {case}");
            }
            assert_eq!(b.cursor("turn"), Some("rotate"));
        }
    }

    #[test]
    fn a_press_takes_what_the_corpus_says() {
        let c = corpus();
        for case in cases(&c, "presses", 25) {
            let got = boxed(&c, &case).press(point(&case["pointer"]), case["zoom"].as_f64().unwrap(), case["shift"].as_bool().unwrap());
            assert_eq!(got, case["expected"].as_str(), "{case}");
        }
    }

    #[test]
    fn a_pull_does_what_the_corpus_says() {
        let c = corpus();
        for case in cases(&c, "pulls", 36) {
            let (b, is) = (boxed(&c, &case), |k: &str| case[k].as_bool().unwrap());
            let got = b.pull(case["handle"].as_str().unwrap(), point(&case["start"]), point(&case["pointer"]),
                             is("shift"), is("alt"), is("frame")).unwrap();
            let (want, m) = (&case["expected"], b.pulled(&got));
            let still = point(&want["still"]);
            near(&[got.sx, got.sy, got.still.0, got.still.1], &[want["sx"].as_f64().unwrap(), want["sy"].as_f64().unwrap(), still.0, still.1], &case);
            near(&[m.a, m.b, m.c, m.d, m.e, m.f], &numbers(&want["matrix"]), &case);
        }
    }
}
