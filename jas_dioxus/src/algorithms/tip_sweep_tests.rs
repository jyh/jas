use super::*;
use crate::algorithms::fit_curve::fit_curve_steady;

/// Small numbers that look random, the same every time.
struct Dice(u64);
impl Dice {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        (z ^ (z >> 31)) as f64 / u64::MAX as f64
    }
    fn of(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.next()
    }
    fn is(&mut self, chance: f64) -> bool {
        self.next() < chance
    }
}

/// A way of the pointer: wandering, or jumping about, or there and back.
fn walk(d: &mut Dice) -> Vec<Pt> {
    let n = 2 + (d.next() * d.next() * 60.0) as usize;
    let (mut p, mut way) = ((d.of(0.0, 300.0), d.of(0.0, 300.0)), d.of(0.0, 6.3));
    let (wild, stride) = (d.of(0.0, 1.5) * d.next(), d.of(1.0, 25.0));
    let mut out = vec![p];
    for _ in 1..n {
        way += d.of(-wild, wild);
        if d.is(0.03) { way += std::f64::consts::PI }
        let l = stride * d.of(0.3, 1.5);
        p = add(p, (l * way.cos(), l * way.sin()));
        if d.is(0.05) { p = (p.0.round(), p.1.round()) }
        out.push(p);
    }
    if d.is(0.1) { let back: Vec<Pt> = out.iter().rev().copied().collect(); out.extend(back) }
    if d.is(0.1) { out.push(out[0]) }
    out.dedup();
    out
}
/// Back and forth over one place, so that every way across crosses many others.
fn scribble(d: &mut Dice) -> Vec<Pt> {
    let (ways, on) = (20 + (d.next() * 60.0) as usize, 1 + (d.next() * 5.0) as usize);
    let (wide, high, shake) = (d.of(20.0, 200.0), d.of(5.0, 150.0), d.of(0.0, 12.0));
    let mut out = Vec::new();
    for i in 0..ways {
        for k in 0..on {
            let t = (k as f64 + d.of(0.0, 0.4)) / on as f64;
            let x = if i % 2 == 0 { t } else { 1.0 - t };
            out.push((wide * x, high * (i as f64 + t) / ways as f64 + d.of(-shake, shake)));
        }
    }
    out.dedup();
    out
}
fn straight(points: &[Pt]) -> Vec<Side> {
    if points.len() == 1 { return vec![Side::line(points[0], points[0])] }
    points.windows(2).map(|w| Side::line(w[0], w[1])).collect()
}
fn smoothed(points: &[Pt], e: f64) -> Vec<Side> {
    if points.len() < 3 { return straight(points) }
    fit_curve_steady(points, e).iter().map(|c| Side::curve((c.0, c.1), (c.2, c.3), (c.4, c.5), (c.6, c.7))).collect()
}
fn random_tip(d: &mut Dice) -> Tip {
    let rx = if d.is(0.4) { 5.0 } else { d.of(0.25, 40.0) };
    let ry = if d.is(0.5) { rx } else { (rx * d.of(0.05, 1.0)).max(0.1) };
    Tip { rx, ry, turned: if d.is(0.4) { 0.0 } else { d.of(-3.2, 3.2) } }
}

/// How near a point of the page comes to the line, in radii of the tip.
fn nearness(line: &[Side], tip: &Tip) -> impl Fn(Pt) -> f64 {
    let (s, c) = tip.turned.sin_cos();
    let (rx, ry) = (tip.rx, tip.ry);
    let round = move |p: Pt| ((p.0 * c + p.1 * s) / rx, (p.1 * c - p.0 * s) / ry);
    let mut flat = Vec::new();
    for side in line {
        let mut points = Vec::new();
        side.corners(0.002 * ry.min(1.0), &mut points);
        points.push(side.b);
        flat.extend(points.windows(2).map(|w| (round(w[0]), round(w[1]))));
    }
    move |p| {
        let p = round(p);
        flat.iter().map(|&(a, b)| {
            let d = sub(b, a);
            let t = if dot(d, d) > 0.0 { (dot(sub(p, a), d) / dot(d, d)).clamp(0.0, 1.0) } else { 0.0 };
            dist(p, lerp(a, b, t))
        }).fold(f64::INFINITY, f64::min)
    }
}

/// The worst that random strokes show: points covered though the tip never
/// came there, or not covered though it did.
fn wrong(seed: u64, count: usize, way: fn(&mut Dice) -> Vec<Pt>) -> Vec<String> {
    let mut bad = Vec::new();
    for n in 0..count {
        let d = &mut Dice(seed.wrapping_mul(1_000_003).wrapping_add(n as u64));
        let (points, tip) = (way(d), random_tip(d));
        let line = if d.is(0.6) { let e = [0.5, 2.5, 5.0, 10.0][(d.next() * 4.0) as usize % 4]; smoothed(&points, e) } else { straight(&points) };
        let area = swept(&line, &tip);
        let near = nearness(&line, &tip);
        if area.is_empty() { bad.push(format!("{n}: nothing")); continue }
        // Near the outline, where faults are, and anywhere.
        let edge = 0.04 / tip.ry.min(4.0);
        let mut miss = 0;
        let mut first = None;
        for k in 0..400 {
            let s = &line[(d.next() * line.len() as f64) as usize % line.len()];
            let c = s.at(d.next());
            let (w, l) = (d.of(0.0, 6.3), if k % 2 == 0 { d.of(0.0, 1.5) } else { d.of(0.9, 1.1) });
            let v = (tip.rx * w.cos() * l, tip.ry * w.sin() * l);
            let p = add(c, turned(v, tip.turned));
            let far = near(p);
            if (far - 1.0).abs() < edge { continue }
            // Two edges that should be one can leave a slit that nobody sees.
            if inside(area.rule, winding(&area.rings, p, false)) != (far < 1.0) && !area.sides().any(|s| s.is_near(p, 0.03)) { miss += 1; first = first.or(Some((p, far))); }
        }
        if miss > 0 { bad.push(format!("{n}: {miss} of 400 wrong, first {first:?}, tip {tip:?}, {} sides", line.len())) }
    }
    bad
}

fn none_wrong(usual: usize, way: fn(&mut Dice) -> Vec<Pt>) {
    let n = std::env::var("STROKES").ok().and_then(|n| n.parse().ok()).unwrap_or(usual);
    let seed = std::env::var("SEED").ok().and_then(|n| n.parse().ok()).unwrap_or(1);
    let bad = wrong(seed, n, way);
    assert!(bad.is_empty(), "{} of {n} strokes:\n{}", bad.len(), bad.iter().take(20).cloned().collect::<Vec<_>>().join("\n"));
}

#[test]
fn random_strokes_cover_exactly_where_the_tip_was() {
    none_wrong(150, walk);
}

#[test]
fn random_scribbles_cover_exactly_where_the_tip_was() {
    none_wrong(6, scribble);
}

#[test]
fn a_click_is_an_oval_of_four_curves() {
    let area = swept(&[Side::line((50.0, 50.0), (50.0, 50.0))], &Tip { rx: 5.0, ry: 5.0, turned: 0.0 });
    assert_eq!(area.anchors(), [[(55.0, 50.0), (50.0, 55.0), (45.0, 50.0), (50.0, 45.0)]]);
}

#[test]
fn a_line_or_a_tip_out_of_reach_covers_nothing_and_says_so_at_once() {
    let curve = |l: f64| [Side::curve((0.0, 0.0), (0.0, l), (l, l), (l, 0.0))];
    let tip = |r: f64| Tip { rx: r, ry: r, turned: 0.0 };
    // So flat that the line is out of reach where the tip is a circle.
    let flat = Tip { rx: 5e5, ry: 0.005, turned: 0.0 };
    for (line, tip) in [(curve(1e15), tip(5.0)), (curve(1e200), tip(5.0)), (curve(100.0), tip(1e15)), (curve(5e5), flat)] {
        let start = std::time::Instant::now();
        assert!(swept(&line, &tip).is_empty());
        assert!(start.elapsed().as_secs() < 2);
    }
    assert!(!swept(&curve(9e5), &tip(5.0)).is_empty());
    assert!(!swept(&curve(1e5), &Tip { rx: 5.0, ry: 0.05, turned: 0.0 }).is_empty());
}

#[test]
#[ignore]
fn look_at_one() {
    let n: u64 = std::env::var("STROKES").unwrap().parse().unwrap();
    let seed: u64 = std::env::var("SEED").unwrap().parse().unwrap();
    let d = &mut Dice(seed.wrapping_mul(1_000_003).wrapping_add(n));
    let (points, tip) = (walk(d), random_tip(d));
    let line = if d.is(0.6) { let e = [0.5, 2.5, 5.0, 10.0][(d.next() * 4.0) as usize % 4]; smoothed(&points, e) } else { straight(&points) };
    let raw = Outline::non_zero(vec![way_round(&line, &tip).unwrap()]);
    let area = swept(&line, &tip);
    let near = nearness(&line, &tip);
    println!("seed {seed} n {n}: curved {}, raw {} sides, area {:?}, longest {:.0}", line.iter().any(|s| !s.is_straight()), raw.rings[0].len(), area.rings.iter().map(Vec::len).collect::<Vec<_>>(), line.iter().map(|s| s.hull().size()).fold(0.0, f64::max));
    let edge = 0.04 / tip.ry.min(4.0);
    if std::env::var("LINE").is_ok() { println!("  ({tip:?}"); for s in &line { println!("  ({s:?}") } }
    for k in 0..400 {
        let s = &line[(d.next() * line.len() as f64) as usize % line.len()];
        let c = s.at(d.next());
        let (w, l) = (d.of(0.0, 6.3), if k % 2 == 0 { d.of(0.0, 1.5) } else { d.of(0.9, 1.1) });
        let p = add(c, turned((tip.rx * w.cos() * l, tip.ry * w.sin() * l), tip.turned));
        let far = near(p);
        if (far - 1.0).abs() < edge { continue }
        let ask = |p: Pt| (winding(&area.rings, p, false), winding(&area.rings, p, true), winding(&raw.rings, p, false), winding(&raw.rings, p, true));
        if inside(area.rule, winding(&area.rings, p, false)) != (far < 1.0) {
            println!("  {p:?} far {far:.4}: area right/down, raw right/down {:?}; a hair beside {:?} {:?}", ask(p), ask(add(p, (1e-6, 1.3e-6))), ask(add(p, (-1e-3, 1.1e-3))));
            for (name, o) in [("raw", &raw), ("area", &area)] {
                for (r, ring) in o.rings.iter().enumerate() {
                    for (i, s) in ring.iter().enumerate() {
                        let (t, l) = s.nearest_of_all(p);
                        if l < 0.3 { println!("  (  {name} {r}.{i} t {t:.3} dist {l:.4} {s:.3?}") }
                    }
                }
            }
        }
    }
}
