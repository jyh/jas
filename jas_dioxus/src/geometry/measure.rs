//! Path measurement utilities: arc lengths, point-at-offset, closest-offset.
//! Also provides SVG/CSS unit conversion (px, pt, pc, in, cm, mm, em, rem).

use super::element::{flatten_with_turns, PartTurn, PathCommand};

/// SVG/CSS length units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Unit {
    Px, Pt, Pc, In, Cm, Mm, Em, Rem,
}

/// A numeric value paired with a unit of measurement.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Measure {
    pub value: f64,
    pub unit: Unit,
}

impl Measure {
    pub fn new(value: f64, unit: Unit) -> Self {
        Self { value, unit }
    }

    /// Convert to pixels (at 96 DPI).
    pub fn to_px(&self, font_size: f64) -> f64 {
        match self.unit {
            Unit::Px => self.value,
            Unit::Pt => self.value * 96.0 / 72.0,
            Unit::Pc => self.value * 96.0 / 72.0 * 12.0,
            Unit::In => self.value * 96.0,
            Unit::Cm => self.value * 96.0 / 2.54,
            Unit::Mm => self.value * 96.0 / 25.4,
            Unit::Em | Unit::Rem => self.value * font_size,
        }
    }
}

/// Parse a unit name string.
pub fn parse_unit(s: &str) -> Option<Unit> {
    match s {
        "px" => Some(Unit::Px),
        "pt" => Some(Unit::Pt),
        "pc" => Some(Unit::Pc),
        "in" => Some(Unit::In),
        "cm" => Some(Unit::Cm),
        "mm" => Some(Unit::Mm),
        "em" => Some(Unit::Em),
        "rem" => Some(Unit::Rem),
        _ => None,
    }
}

/// Compute cumulative arc lengths for a polyline.
pub fn arc_lengths(pts: &[(f64, f64)]) -> Vec<f64> {
    let mut lengths = vec![0.0];
    for i in 1..pts.len() {
        let dx = pts[i].0 - pts[i - 1].0;
        let dy = pts[i].1 - pts[i - 1].1;
        lengths.push(lengths[i - 1] + (dx * dx + dy * dy).sqrt());
    }
    lengths
}

/// A path as a line to walk: its flattened points, and how far along the path each one
/// stands. A move draws nothing, so the jump from one piece to the next is 0 long and no
/// part of the path (row 821; SVG 2, 9.6.1, the length of a path).
pub struct PathWalk {
    pts: Vec<(f64, f64)>,
    turns: Vec<Option<PartTurn>>,
    lengths: Vec<f64>,
}

impl PathWalk {
    pub fn new(d: &[PathCommand]) -> Self {
        let (pts, turns) = flatten_with_turns(d);
        let mut lengths = vec![0.0];
        for i in 1..pts.len() {
            let ((ax, ay), (bx, by)) = (pts[i - 1], pts[i]);
            let step = if turns[i].is_some() { ((bx - ax) * (bx - ax) + (by - ay) * (by - ay)).sqrt() } else { 0.0 };
            lengths.push(lengths[i - 1] + step);
        }
        Self { pts, turns, lengths }
    }

    /// How long the path is.
    pub fn total(&self) -> f64 {
        self.lengths[self.lengths.len() - 1]
    }

    /// The parts that are drawn, each by the number of the point it ends at.
    fn parts(&self) -> impl Iterator<Item = usize> + '_ {
        (1..self.pts.len()).filter(|&i| self.lengths[i] > self.lengths[i - 1])
    }

    /// Every line that is drawn, one of no length too (a dot), and no jump.
    pub fn segments(&self) -> Vec<(f64, f64, f64, f64)> {
        (1..self.pts.len())
            .filter(|&i| self.turns[i].is_some())
            .map(|i| (self.pts[i - 1].0, self.pts[i - 1].1, self.pts[i].0, self.pts[i].1))
            .collect()
    }

    /// The point `arc` along the path, held to its two ends, and how the path is turned
    /// there: on a curve as the curve is, not as the short line that stands for it. The
    /// end of a piece is on that piece, not on the next one.
    pub fn at(&self, arc: f64) -> (f64, f64, f64) {
        let mut part = None;
        for i in self.parts() {
            part = Some(i);
            if self.lengths[i] >= arc { break; }
        }
        let Some(i) = part else {
            let (x, y) = self.pts.first().copied().unwrap_or((0.0, 0.0));
            return (x, y, 0.0);
        };
        let ((ax, ay), (bx, by)) = (self.pts[i - 1], self.pts[i]);
        let begins = self.lengths[i - 1];
        let t = ((arc - begins) / (self.lengths[i] - begins)).max(0.0).min(1.0);
        let [came, goes] = self.turns[i].unwrap_or_default();
        let (mut dx, mut dy) = (came.0 + t * (goes.0 - came.0), came.1 + t * (goes.1 - came.1));
        if dx == 0.0 && dy == 0.0 {
            // A curve that stands still there: a handle on its own point.
            (dx, dy) = (bx - ax, by - ay);
        }
        (ax + t * (bx - ax), ay + t * (by - ay), dy.atan2(dx))
    }

    /// The point of the path that is nearest to (px, py): how far along the path it is,
    /// and how far away. None on a path that draws nothing.
    fn nearest(&self, px: f64, py: f64) -> Option<(f64, f64)> {
        let mut best: Option<(f64, f64)> = None;
        for i in self.parts() {
            let ((ax, ay), (bx, by)) = (self.pts[i - 1], self.pts[i]);
            let (dx, dy) = (bx - ax, by - ay);
            let t = (((px - ax) * dx + (py - ay) * dy) / (dx * dx + dy * dy)).max(0.0).min(1.0);
            let dist = ((px - (ax + t * dx)).powi(2) + (py - (ay + t * dy)).powi(2)).sqrt();
            if best.is_none_or(|(_, d)| dist < d) {
                best = Some((self.lengths[i - 1] + t * (self.lengths[i] - self.lengths[i - 1]), dist));
            }
        }
        best
    }
}

/// How long a path is, along its flattened line.
pub fn path_length(d: &[PathCommand]) -> f64 {
    PathWalk::new(d).total()
}

/// Return the (x, y) point at fraction t (0..1) along the path.
pub fn path_point_at_offset(d: &[PathCommand], t: f64) -> (f64, f64) {
    let walk = PathWalk::new(d);
    let (x, y, _) = walk.at(t * walk.total());
    (x, y)
}

/// Return the offset (0..1) of the closest point on the path to (px, py).
pub fn path_closest_offset(d: &[PathCommand], px: f64, py: f64) -> f64 {
    let walk = PathWalk::new(d);
    walk.nearest(px, py).map_or(0.0, |(arc, _)| arc / walk.total())
}

/// Return the minimum distance from point (px, py) to the path curve.
pub fn path_distance_to_point(d: &[PathCommand], px: f64, py: f64) -> f64 {
    let walk = PathWalk::new(d);
    match (walk.nearest(px, py), walk.pts.as_slice()) {
        (Some((_, dist)), _) => dist,
        (None, [(x, y)]) => ((px - x).powi(2) + (py - y).powi(2)).sqrt(),
        (None, _) => f64::INFINITY,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::element::PathCommand;

    fn straight_path() -> Vec<PathCommand> {
        vec![
            PathCommand::MoveTo { x: 0.0, y: 0.0 },
            PathCommand::LineTo { x: 100.0, y: 0.0 },
        ]
    }

    #[test]
    fn arc_lengths_straight() {
        let pts = vec![(0.0, 0.0), (10.0, 0.0), (20.0, 0.0)];
        let lens = arc_lengths(&pts);
        assert_eq!(lens, vec![0.0, 10.0, 20.0]);
    }

    #[test]
    fn point_at_offset_start() {
        let (x, y) = path_point_at_offset(&straight_path(), 0.0);
        assert!((x - 0.0).abs() < 0.01);
        assert!((y - 0.0).abs() < 0.01);
    }

    #[test]
    fn point_at_offset_end() {
        let (x, y) = path_point_at_offset(&straight_path(), 1.0);
        assert!((x - 100.0).abs() < 0.01);
        assert!((y - 0.0).abs() < 0.01);
    }

    #[test]
    fn point_at_offset_midpoint() {
        let (x, y) = path_point_at_offset(&straight_path(), 0.5);
        assert!((x - 50.0).abs() < 0.01);
        assert!((y - 0.0).abs() < 0.01);
    }

    #[test]
    fn closest_offset_on_path() {
        let t = path_closest_offset(&straight_path(), 50.0, 0.0);
        assert!((t - 0.5).abs() < 0.01);
    }

    #[test]
    fn closest_offset_off_path() {
        let t = path_closest_offset(&straight_path(), 50.0, 30.0);
        assert!((t - 0.5).abs() < 0.01); // closest point is still at x=50
    }

    #[test]
    fn distance_to_point_on_path() {
        let d = path_distance_to_point(&straight_path(), 50.0, 0.0);
        assert!(d < 0.01);
    }

    #[test]
    fn distance_to_point_off_path() {
        let d = path_distance_to_point(&straight_path(), 50.0, 30.0);
        assert!((d - 30.0).abs() < 0.01);
    }

    #[test]
    fn distance_to_point_past_endpoint() {
        let d = path_distance_to_point(&straight_path(), 100.0, 10.0);
        assert!((d - 10.0).abs() < 0.01);
    }

    /// Row 821: a move draws nothing, so the jump between two pieces is 0 long and no
    /// part of the path.
    fn two_pieces() -> Vec<PathCommand> {
        vec![
            PathCommand::MoveTo { x: 15.0, y: 30.0 }, PathCommand::LineTo { x: 60.0, y: 30.0 },
            PathCommand::MoveTo { x: 15.0, y: 80.0 }, PathCommand::LineTo { x: 60.0, y: 80.0 },
        ]
    }

    /// The same with a move before the first piece and one after the last.
    fn two_pieces_and_two_moves() -> Vec<PathCommand> {
        let mut d = two_pieces();
        d.insert(0, PathCommand::MoveTo { x: 200.0, y: 5.0 });
        d.push(PathCommand::MoveTo { x: 0.0, y: 0.0 });
        d
    }

    #[test]
    fn a_path_in_pieces_is_as_long_as_its_pieces() {
        assert_eq!(path_length(&two_pieces()), 90.0);
        assert_eq!(path_length(&two_pieces_and_two_moves()), 90.0);
        assert_eq!(path_length(&[PathCommand::MoveTo { x: 1.0, y: 1.0 }, PathCommand::MoveTo { x: 9.0, y: 9.0 }]), 0.0);
        assert_eq!(path_length(&[]), 0.0);
        // A close goes back to where its own piece begins, not to the first point of all.
        let closed = [PathCommand::MoveTo { x: 200.0, y: 5.0 }, PathCommand::LineTo { x: 210.0, y: 5.0 }, PathCommand::MoveTo { x: 0.0, y: 0.0 },
                      PathCommand::LineTo { x: 30.0, y: 0.0 }, PathCommand::LineTo { x: 30.0, y: 40.0 }, PathCommand::ClosePath];
        assert_eq!(path_length(&closed), 130.0);
        // An arc and the two smooth curves are each taken as a line; a path may begin with one.
        let short = [PathCommand::MoveTo { x: 0.0, y: 0.0 }, PathCommand::ArcTo { rx: 9.0, ry: 9.0, x_rotation: 0.0, large_arc: false, sweep: false, x: 30.0, y: 0.0 },
                     PathCommand::SmoothCurveTo { x2: 9.0, y2: 9.0, x: 30.0, y: 40.0 }, PathCommand::SmoothQuadTo { x: 0.0, y: 40.0 }];
        assert_eq!(path_length(&short), 100.0);
        assert_eq!(path_length(&short[2..]), 30.0);
        // Row 828: a curve right after a close begins where the closed piece began, as it is drawn.
        let on = [PathCommand::MoveTo { x: 0.0, y: 0.0 }, PathCommand::LineTo { x: 30.0, y: 0.0 }, PathCommand::LineTo { x: 30.0, y: 40.0 }, PathCommand::ClosePath,
                  PathCommand::QuadTo { x1: 0.0, y1: -20.0, x: 0.0, y: -40.0 }, PathCommand::ClosePath,
                  PathCommand::CurveTo { x1: 10.0, y1: 0.0, x2: 20.0, y2: 0.0, x: 30.0, y: 0.0 }];
        assert!((path_length(&on) - 230.0).abs() < 1e-9);
    }

    #[test]
    fn a_share_of_a_path_in_pieces_is_a_point_of_a_piece() {
        for d in [two_pieces(), two_pieces_and_two_moves()] {
            for (t, want) in [(-1.0, (15.0, 30.0)), (0.0, (15.0, 30.0)), (0.25, (37.5, 30.0)), (0.5, (60.0, 30.0)),
                              (0.75, (37.5, 80.0)), (1.0, (60.0, 80.0)), (2.0, (60.0, 80.0))] {
                assert_eq!(path_point_at_offset(&d, t), want, "{t}");
            }
        }
        // A path that draws nothing is its first point, and turns nothing.
        let at = |x: f64, y: f64| PathCommand::MoveTo { x, y };
        for (d, want) in [(vec![], (0.0, 0.0, 0.0)), (vec![at(3.0, 4.0)], (3.0, 4.0, 0.0)), (vec![at(3.0, 4.0), at(9.0, 9.0)], (3.0, 4.0, 0.0))] {
            assert_eq!(PathWalk::new(&d).at(0.5), want);
        }
    }

    /// Row 826: a curve is turned as it goes, not as the short line that stands for it. The
    /// handles stand at equal steps across, so how far across a place is says where on the
    /// curve it is, and how the curve goes there.
    #[test]
    fn a_curve_is_turned_by_its_own_direction() {
        let turn = |d: &[PathCommand], share: f64| {
            let walk = PathWalk::new(d);
            walk.at(share * walk.total())
        };
        let quad = [PathCommand::MoveTo { x: 0.0, y: 50.0 }, PathCommand::QuadTo { x1: 40.0, y1: 0.0, x: 80.0, y: 50.0 }];
        let cubic = [PathCommand::MoveTo { x: 0.0, y: 80.0 }, PathCommand::CurveTo { x1: 40.0, y1: 10.0, x2: 80.0, y2: 40.0, x: 120.0, y: 20.0 }];
        for i in -5..=105 {
            let share = i as f64 / 100.0;
            let (x, _, angle) = turn(&quad, share);
            let t = x / 80.0;
            assert!((angle - f64::atan2(-50.0 * (1.0 - t) + 50.0 * t, 40.0)).abs() < 1e-9, "{share}: {angle}");
            let (x, _, angle) = turn(&cubic, share);
            let (t, mt) = (x / 120.0, 1.0 - x / 120.0);
            assert!((angle - f64::atan2(-70.0 * mt * mt + 60.0 * mt * t - 20.0 * t * t, 40.0)).abs() < 3e-3, "{share}: {angle}");
        }
        // The same two curves with across and down exchanged.
        let quad = [PathCommand::MoveTo { x: 50.0, y: 0.0 }, PathCommand::QuadTo { x1: 0.0, y1: 40.0, x: 50.0, y: 80.0 }];
        let cubic = [PathCommand::MoveTo { x: 80.0, y: 0.0 }, PathCommand::CurveTo { x1: 10.0, y1: 40.0, x2: 40.0, y2: 80.0, x: 20.0, y: 120.0 }];
        for i in -5..=105 {
            let share = i as f64 / 100.0;
            let (_, y, angle) = turn(&quad, share);
            let t = y / 80.0;
            assert!((angle - f64::atan2(40.0, -50.0 * (1.0 - t) + 50.0 * t)).abs() < 1e-9, "{share}: {angle}");
            let (_, y, angle) = turn(&cubic, share);
            let (t, mt) = (y / 120.0, 1.0 - y / 120.0);
            assert!((angle - f64::atan2(40.0, -70.0 * mt * mt + 60.0 * mt * t - 20.0 * t * t)).abs() < 3e-3, "{share}: {angle}");
        }
        // A curve whose handles are on its own points stands still there, and goes on to the other.
        let still = [PathCommand::MoveTo { x: 10.0, y: 20.0 }, PathCommand::CurveTo { x1: 10.0, y1: 20.0, x2: 40.0, y2: 60.0, x: 40.0, y: 60.0 }];
        for share in [0.0, 0.3, 1.0] { assert!((turn(&still, share).2 - f64::atan2(40.0, 30.0)).abs() < 1e-9, "{share}"); }
    }

    #[test]
    fn no_point_of_the_jump_is_near() {
        let d = two_pieces();
        assert!((path_closest_offset(&d, 38.0, 52.0) - 23.0 / 90.0).abs() < 1e-9);
        assert!((path_closest_offset(&d, 38.0, 58.0) - 68.0 / 90.0).abs() < 1e-9);
        assert!((path_distance_to_point(&d, 37.5, 55.0) - 25.0).abs() < 1e-9);
        assert!((path_closest_offset(&d, 37.5, 55.0) - 0.25).abs() < 1e-9, "as near to both: the first");
        // Off the two ends of the path the end itself is the nearest.
        assert_eq!((path_closest_offset(&d, 0.0, 30.0), path_distance_to_point(&d, 0.0, 30.0)), (0.0, 15.0));
        assert_eq!((path_closest_offset(&d, 70.0, 80.0), path_distance_to_point(&d, 70.0, 80.0)), (1.0, 10.0));
        let at = |x: f64, y: f64| PathCommand::MoveTo { x, y };
        assert_eq!((path_distance_to_point(&[at(3.0, 4.0)], 0.0, 0.0), path_closest_offset(&[at(3.0, 4.0)], 0.0, 0.0)), (5.0, 0.0));
        assert_eq!((path_distance_to_point(&[], 0.0, 0.0), path_distance_to_point(&[at(3.0, 4.0), at(0.0, 1.0)], 0.0, 0.0)), (f64::INFINITY, f64::INFINITY));
    }
}
