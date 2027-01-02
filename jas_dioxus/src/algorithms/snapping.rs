//! Smart Snapping, the geometry: of the lines and points around, which one what
//! moves catches on, and what is drawn to show it (`specification/SNAPPING.md`).
//! Twin of JasSwift `Snapping.swift`; the corpus both read is
//! `test_fixtures/snapping/catch.json`. All is in points of the page.

pub type Point = (f64, f64);

/// Nearer than this two distances are the same.
const SAME: f64 = 1e-9;
/// Nearer than this something lies on a line, or on a way.
const ON: f64 = 1e-6;

/// An upright or a level line that a thing gives: where it stands, from where to
/// where the thing reaches along it, and whether it goes through its middle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Line {
    pub at: f64,
    pub from: f64,
    pub to: f64,
    pub middle: bool,
}

/// What can be caught on: upright lines, level ones, and points, the undermost
/// first.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Around {
    pub upright: Vec<Line>,
    pub level: Vec<Line>,
    pub points: Vec<Point>,
}

impl Around {
    /// The six lines of the thing with this box: left, top, right, bottom.
    pub fn add(&mut self, (l, t, r, b): (f64, f64, f64, f64)) {
        for (at, middle) in [(l, false), (mid(l, r), true), (r, false)] {
            self.upright.push(Line { at, from: t, to: b, middle });
        }
        for (at, middle) in [(t, false), (mid(t, b), true), (b, false)] {
            self.level.push(Line { at, from: l, to: r, middle });
        }
    }
}

/// The middle; of an edge with itself that edge, exactly.
fn mid(a: f64, b: f64) -> f64 {
    a + (b - a) / 2.0
}

/// What moves, where it would be without catching.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Moved {
    Point(Point),
    /// Left, top, right, bottom.
    Box(f64, f64, f64, f64),
}

impl Moved {
    fn across(&self) -> Vec<(f64, bool)> {
        match *self {
            Moved::Point((x, _)) => vec![(x, false)],
            Moved::Box(l, _, r, _) => vec![(l, false), (mid(l, r), true), (r, false)],
        }
    }

    fn down(&self) -> Vec<(f64, bool)> {
        match *self {
            Moved::Point((_, y)) => vec![(y, false)],
            Moved::Box(_, t, _, b) => vec![(t, false), (mid(t, b), true), (b, false)],
        }
    }
}

/// The only way that what moves can go: on the line through where it is now, in
/// this direction. `along` leads from the fixed point to there, and what moves
/// never goes back to the fixed point or past it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Way {
    pub along: Point,
}

/// How far what moves has to go on to lie on what it caught; none when nothing
/// was within `reach`. `to` is the place itself for a point, whose numbers are
/// then exactly those of the line or of the other point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Caught {
    pub by: Point,
    pub to: Option<Point>,
}

/// One that is nearer, or as near with fewer middles, or as near and before it.
fn better(a: (f64, u8, f64), b: (f64, u8, f64)) -> bool {
    if (a.0 - b.0).abs() > SAME {
        return a.0 < b.0;
    }
    if a.1 != b.1 { a.1 < b.1 } else { a.2 < b.2 }
}

/// Of all pairs of one of `places` and a line, the nearest: how far, and the line.
/// `stretch`: a step across the lines is so much of the way.
fn nearest(places: &[(f64, bool)], lines: &[Line], stretch: f64, reach: f64, may: impl Fn(f64) -> bool) -> Option<(f64, f64, f64)> {
    let mut best: Option<((f64, u8, f64), f64)> = None;
    for &(at, middle) in places {
        for line in lines {
            let by = line.at - at;
            let key = (by.abs() * stretch, middle as u8 + line.middle as u8, line.at);
            if key.0 <= reach + SAME && may(by) && best.is_none_or(|(k, _)| better(key, k)) {
                best = Some((key, by));
            }
        }
    }
    best.map(|(key, by)| (key.0, by, key.2))
}

/// What `moved` catches on within `reach`. With `way`, the way from a fixed point
/// to where it is now, it stays on that way and does not go back past its start.
pub fn catch(around: &Around, moved: &Moved, way: Option<Way>, reach: f64) -> Option<Caught> {
    if let Moved::Point(p) = *moved {
        let mut best: Option<(f64, Point)> = None;
        for &q in &around.points {
            let (dx, dy) = (q.0 - p.0, q.1 - p.1);
            let far = dx.hypot(dy);
            let on_the_way = way.is_none_or(|Way { along: (ax, ay) }| {
                let long = ax.hypot(ay);
                long > SAME && (dx * ay - dy * ax).abs() / long <= ON && ((ax + dx) * ax + (ay + dy) * ay) > SAME
            });
            if far <= reach + SAME && on_the_way && best.is_none_or(|(least, _)| far <= least + SAME) {
                best = Some((far, q));
            }
        }
        if let Some((_, q)) = best {
            return Some(Caught { by: (q.0 - p.0, q.1 - p.1), to: Some(q) });
        }
    }
    let (across, down) = (moved.across(), moved.down());
    let Some(Way { along: (ax, ay) }) = way else {
        let x = nearest(&across, &around.upright, 1.0, reach, |_| true);
        let y = nearest(&down, &around.level, 1.0, reach, |_| true);
        if x.is_none() && y.is_none() {
            return None;
        }
        let to = match *moved {
            Moved::Point(p) => Some((x.map_or(p.0, |c| c.2), y.map_or(p.1, |c| c.2))),
            Moved::Box(..) => None,
        };
        return Some(Caught { by: (x.map_or(0.0, |c| c.1), y.map_or(0.0, |c| c.1)), to });
    };
    let long = ax.hypot(ay);
    if long <= SAME {
        return None;
    }
    // Not back past the start: what is left of the way stays above nothing.
    let forward = |dx: f64, dy: f64| (ax + dx) * ax + (ay + dy) * ay > SAME;
    let x = (ax.abs() > ON * long).then(|| nearest(&across, &around.upright, long / ax.abs(), reach, |by| forward(by, by * ay / ax))).flatten();
    let y = (ay.abs() > ON * long).then(|| nearest(&down, &around.level, long / ay.abs(), reach, |by| forward(by * ax / ay, by))).flatten();
    let level_first = match (x, y) {
        (None, None) => return None,
        (Some(a), Some(b)) => b.0 < a.0 - SAME,
        (None, _) => true,
        _ => false,
    };
    let here = |v: Option<Point>, by: Point| v.map(|p| (p.0 + by.0, p.1 + by.1));
    let point = if let Moved::Point(p) = *moved { Some(p) } else { None };
    Some(if level_first {
        let (_, by, at) = y?;
        let by = (by * ax / ay, by);
        Caught { by, to: here(point, by).map(|p| (p.0, at)) }
    } else {
        let (_, by, at) = x?;
        let by = (by, by * ay / ax);
        Caught { by, to: here(point, by).map(|p| (at, p.1)) }
    })
}

/// What shows that it caught, on the page.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Mark {
    Line(Point, Point),
    Cross(Point),
}

/// The marks for `moved` where it lies after catching: a line for each upright
/// and each level one that an edge or a middle of it lies on, through all that
/// give this line; and a cross where a point lies on a point. Across a way that
/// cannot change it nothing is shown.
pub fn marks(around: &Around, moved: &Moved, way: Option<Way>) -> Vec<Mark> {
    let (l, t, r, b) = match *moved {
        Moved::Point((x, y)) => (x, y, x, y),
        Moved::Box(l, t, r, b) => (l, t, r, b),
    };
    let goes = |a: f64, other: f64| a.abs() > ON * a.hypot(other);
    let (sideways, downward) = way.map_or((true, true), |Way { along: (ax, ay) }| (goes(ax, ay), goes(ay, ax)));
    let mut out: Vec<Mark> = Vec::new();
    for (may, places, lines, from, to, upright) in [
        (sideways, moved.across(), &around.upright, t, b, true),
        (downward, moved.down(), &around.level, l, r, false),
    ] {
        if !may {
            continue;
        }
        let mut done: Vec<f64> = Vec::new();
        for (at, _) in places {
            if done.iter().any(|d| (d - at).abs() <= ON) {
                continue;
            }
            let on: Vec<&Line> = lines.iter().filter(|line| (line.at - at).abs() <= ON).collect();
            let Some(first) = on.first() else { continue };
            done.push(at);
            let (lo, hi) = on.iter().fold((from, to), |(lo, hi), line| (lo.min(line.from), hi.max(line.to)));
            out.push(if upright { Mark::Line((first.at, lo), (first.at, hi)) } else { Mark::Line((lo, first.at), (hi, first.at)) });
        }
    }
    if let Moved::Point(p) = *moved
        && around.points.iter().any(|q| (q.0 - p.0).hypot(q.1 - p.1) <= ON)
    {
        out.push(Mark::Cross(p));
    }
    out
}

/// Where Shift holds the way (dx, dy), by the name of the rule.
pub fn held(hold: &str, (dx, dy): Point) -> Point {
    match hold {
        "direction" => crate::interpreter::expr_eval::hold_45(dx, dy),
        "square" => {
            let side = dx.abs().max(dy.abs());
            let to = |v: f64| if v >= 0.0 { side } else { -side };
            (to(dx), to(dy))
        }
        "axis" => if dx.abs() > dy.abs() { (dx, 0.0) } else { (0.0, dy) },
        _ => (dx, dy),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn corpus() -> Value {
        let p = concat!(env!("CARGO_MANIFEST_DIR"), "/../test_fixtures/", "snapping/catch.json");
        serde_json::from_str(&std::fs::read_to_string(p).expect("the snapping corpus")).expect("JSON")
    }

    fn numbers(v: &Value) -> Vec<f64> {
        v.as_array().map(|a| a.iter().filter_map(|n| n.as_f64()).collect()).unwrap_or_default()
    }

    fn pair(v: &Value) -> Point {
        let n = numbers(v);
        (n[0], n[1])
    }

    fn near(got: &[f64], want: &[f64]) -> bool {
        got.len() == want.len() && got.iter().zip(want).all(|(a, b)| (a - b).abs() <= 1e-9)
    }

    #[test]
    fn catching_does_what_the_corpus_says() {
        let all = corpus();
        let cases = all["cases"].as_array().unwrap();
        assert!(cases.len() >= 24, "the corpus is whole");
        for c in cases {
            let name = &c["name"];
            let mut around = Around::default();
            for thing in c["things"].as_array().unwrap() {
                let b = numbers(thing);
                around.add((b[0], b[1], b[2], b[3]));
            }
            around.points = c["points"].as_array().unwrap().iter().map(pair).collect();
            let moved = match c["moved"].get("box").map(numbers) {
                Some(b) => Moved::Box(b[0], b[1], b[2], b[3]),
                None => Moved::Point(pair(&c["moved"]["point"])),
            };
            let way = (!c["way"].is_null()).then(|| Way { along: pair(&c["way"]) });
            let want = &c["expected"];
            let Some(got) = catch(&around, &moved, way, c["reach"].as_f64().unwrap()) else {
                assert!(want.is_null(), "{name}: nothing was caught");
                continue;
            };
            assert!(!want.is_null(), "{name}: caught {got:?}");
            assert!(near(&[got.by.0, got.by.1], &numbers(&want["by"])), "{name}: {got:?}");
            // Of a point the numbers are those of what caught it, to the last bit.
            assert_eq!(got.to, (!want["to"].is_null()).then(|| pair(&want["to"])), "{name}");
            let there = match moved {
                Moved::Point(_) => Moved::Point(got.to.unwrap()),
                Moved::Box(l, t, r, b) => Moved::Box(l + got.by.0, t + got.by.1, r + got.by.0, b + got.by.1),
            };
            let shown = marks(&around, &there, way);
            let wanted = want["marks"].as_array().unwrap();
            assert_eq!(shown.len(), wanted.len(), "{name}: {shown:?}");
            for (mark, w) in shown.iter().zip(wanted) {
                let (kind, n) = match *mark {
                    Mark::Line(a, b) => ("line", vec![a.0, a.1, b.0, b.1]),
                    Mark::Cross(p) => ("cross", vec![p.0, p.1]),
                };
                assert!(w[0] == kind && near(&n, &numbers(w)), "{name}: {mark:?}");
            }
        }
    }

    #[test]
    fn shift_holds_the_way_as_the_corpus_says() {
        let all = corpus();
        for c in all["held"].as_array().unwrap() {
            let got = held(c["hold"].as_str().unwrap(), pair(&c["way"]));
            assert!(near(&[got.0, got.1], &numbers(&c["expected"])), "{c}: {got:?}");
        }
    }
}
