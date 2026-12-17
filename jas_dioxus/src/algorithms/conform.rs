//! Conforming: make rings that already sit on one grid meet only at
//! shared vertices.
//!
//! # Why
//!
//! Snap-rounding moves every vertex to a grid point, which bends every
//! edge that is not level or upright by up to half a cell. Two edges
//! drawn on one slanted line therefore stop being collinear, and they
//! cross, or nearly touch, at angles and gaps finer than any fixed
//! tolerance can sort out. Until 2026-12-16 the boolean sweep tried to:
//! it split such pairs as it met them, and three strips on one turned
//! base line sent it into splits that made more splits without end.
//!
//! # What
//!
//! [`conform`] is the second half of snap rounding. Every vertex and
//! every crossing owns the grid cell it rounds to, and an edge that
//! passes through an owned cell is routed through that cell's centre.
//! Afterwards two edges either share no interior point or are the SAME
//! edge, so what follows compares vertices for equality and needs no
//! tolerance. No edge moves by more than a cell's half-diagonal.
//!
//! # Why that is exact, and why it holds
//!
//! Cells are integers: an index is below 2^30 because the grid is at
//! least 1e-9 of the diagonal, so a cross product stays below 2^62. Cells
//! are half-open, lower and left sides in, so every point of the plane is
//! in exactly one. A crossing is therefore in one cell; that cell becomes
//! owned; both edges pass through it, so both are routed to its centre
//! and share that vertex. When a round changes nothing, no two edges
//! cross. (With open cells an edge can run exactly through a cell's
//! corner and still cross there; with closed ones two diagonals through
//! one corner route each other without end.)
//! The Swift mirror is
//! `JasSwift/Sources/Algorithms/Conform.swift`; the reference is
//! `jas/algorithms/conform.py`. Shared vectors: the `turned` entries in
//! `test_fixtures/algorithms/boolean.json`.

use std::collections::HashSet;

use crate::algorithms::boolean::{PolygonSet, Ring};

/// A grid cell, by its integer index from the set's lower-left corner.
type Cell = (i64, i64);

/// The largest index a point can have: `1 / SNAP_RATIO`, rounded up to
/// a power of two. A point further out (or not a number) is clamped, so
/// no input can overflow the predicates.
const MAX_INDEX: f64 = (1u64 << 30) as f64;

/// Routing can bend an edge into a new crossing, which owns a cell, and
/// so on. Each round only adds cells. Plain shapes settle in two to four,
/// and the worst tangle tried, 18 points within two cells of one slanted
/// line, took nine. The bound is here so that this loop, too, is seen to
/// end.
const MAX_ROUNDS: usize = 16;

/// Conform `sets` to each other. Every vertex must already be a multiple
/// of `spacing` (see `snap_round`). Rings that collapse to fewer than
/// three vertices are dropped; order and starting vertex are kept.
pub fn conform(sets: &[&PolygonSet], spacing: f64) -> Vec<PolygonSet> {
    let mut low = (f64::INFINITY, f64::INFINITY);
    for &(x, y) in sets.iter().flat_map(|s| s.iter().flatten()) {
        if x < low.0 {
            low.0 = x;
        }
        if y < low.1 {
            low.1 = y;
        }
    }
    let index = |v: f64, from: f64| ((v - from) / spacing).round().clamp(0.0, MAX_INDEX) as i64;
    let mut cells: Vec<Vec<Vec<Cell>>> = sets
        .iter()
        .map(|s| {
            s.iter()
                .map(|r| r.iter().map(|&(x, y)| (index(x, low.0), index(y, low.1))).collect())
                .collect()
        })
        .collect();

    let mut owned: Vec<Cell> = cells.iter().flatten().flatten().copied().collect();
    owned.sort_unstable();
    owned.dedup();
    for _ in 0..MAX_ROUNDS {
        let routed: Vec<Vec<Vec<Cell>>> = cells
            .iter()
            .map(|s| s.iter().map(|r| route(r, &owned)).filter(|r| r.len() >= 3).collect())
            .collect();
        let found = crossings(&routed, &owned);
        let settled = found.is_empty() && routed == cells;
        cells = routed;
        if settled {
            break;
        }
        owned.extend(found);
        owned.sort_unstable();
    }

    cells
        .iter()
        .map(|s| {
            s.iter()
                .map(|r| -> Ring {
                    r.iter()
                        .map(|&(i, j)| (low.0 + i as f64 * spacing, low.1 + j as f64 * spacing))
                        .collect()
                })
                .collect()
        })
        .collect()
}

/// Does the edge `a`-`b` pass through the unit cell centred on `c`, its
/// lower and left sides included? Between the ends on both axes, and
/// either closer to the line than the cell's reach across it, or exactly
/// at that reach with the line through the lower-left corner.
fn passes_through(a: Cell, b: Cell, c: Cell) -> bool {
    if c.0 < a.0.min(b.0) || c.0 > a.0.max(b.0) || c.1 < a.1.min(b.1) || c.1 > a.1.max(b.1) {
        return false;
    }
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let off = 2 * (dx * (c.1 - a.1) - dy * (c.0 - a.0));
    let reach = dx.abs() + dy.abs();
    off.abs() < reach || (off.abs() == reach && off == dx - dy)
}

/// `ring` with every edge routed through the owned cells it passes.
/// `owned` is sorted. Consecutive repeats are dropped, the wrap included.
fn route(ring: &[Cell], owned: &[Cell]) -> Vec<Cell> {
    let mut out: Vec<Cell> = Vec::with_capacity(ring.len());
    for (i, &a) in ring.iter().enumerate() {
        let b = ring[(i + 1) % ring.len()];
        let from = owned.partition_point(|c| c.0 < a.0.min(b.0));
        let to = owned.partition_point(|c| c.0 <= a.0.max(b.0));
        let mut on: Vec<Cell> = owned[from..to]
            .iter()
            .copied()
            .filter(|&c| c != a && c != b && passes_through(a, b, c))
            .collect();
        on.sort_unstable_by_key(|c| ((c.0 - a.0) * (b.0 - a.0) + (c.1 - a.1) * (b.1 - a.1), *c));
        for c in std::iter::once(a).chain(on) {
            if out.last() != Some(&c) {
                out.push(c);
            }
        }
    }
    while out.len() > 1 && out.first() == out.last() {
        out.pop();
    }
    out
}

/// The cells, not yet owned, where two edges cross.
fn crossings(sets: &[Vec<Vec<Cell>>], owned: &[Cell]) -> Vec<Cell> {
    let mut edges: Vec<(Cell, Cell)> = sets
        .iter()
        .flatten()
        .flat_map(|r| (0..r.len()).map(|i| (r[i], r[(i + 1) % r.len()])))
        .map(|(p, q)| (p.min(q), p.max(q)))
        .collect();
    edges.sort_unstable();
    edges.dedup();
    let mut found: HashSet<Cell> = HashSet::new();
    for (i, &(a, b)) in edges.iter().enumerate() {
        for &(c, d) in &edges[i + 1..] {
            if c.0 > b.0 {
                break; // sorted by left end: no later edge reaches back
            }
            if c.1.min(d.1) > a.1.max(b.1) || c.1.max(d.1) < a.1.min(b.1) {
                continue;
            }
            if let Some(p) = crossing(a, b, c, d) {
                if owned.binary_search(&p).is_err() {
                    found.insert(p);
                }
            }
        }
    }
    let mut found: Vec<Cell> = found.into_iter().collect();
    found.sort_unstable();
    found
}

/// The cell holding the point where `a`-`b` meets `c`-`d`, ends included.
/// Parallel edges have none: where they overlap, each other's ends are
/// owned cells already. The rounding is half up and in integers, so that
/// it names the cell the point is in, never its neighbour.
fn crossing(a: Cell, b: Cell, c: Cell, d: Cell) -> Option<Cell> {
    let (ux, uy) = (b.0 - a.0, b.1 - a.1);
    let (vx, vy) = (d.0 - c.0, d.1 - c.1);
    let (wx, wy) = (c.0 - a.0, c.1 - a.1);
    let sign = (ux * vy - uy * vx).signum();
    let den = (ux * vy - uy * vx) * sign;
    let s = (wx * vy - wy * vx) * sign;
    let t = (wx * uy - wy * ux) * sign;
    if den == 0 || s < 0 || s > den || t < 0 || t > den {
        return None;
    }
    let part = |u: i64| {
        let (s, den, u) = (s as i128, den as i128, u as i128);
        (2 * s * u + den).div_euclid(2 * den) as i64
    };
    Some((a.0 + part(ux), a.1 + part(uy)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(ring: Ring) -> PolygonSet {
        vec![ring]
    }

    /// Every pair of edges shares no interior point, or is one edge.
    fn assert_conforms(sets: &[PolygonSet]) {
        let as_cells: Vec<Vec<Vec<Cell>>> = sets
            .iter()
            .map(|s| s.iter().map(|r| r.iter().map(|p| (p.0 as i64, p.1 as i64)).collect()).collect())
            .collect();
        let mut owned: Vec<Cell> = as_cells.iter().flatten().flatten().copied().collect();
        owned.sort_unstable();
        owned.dedup();
        assert_eq!(crossings(&as_cells, &owned), vec![], "an unowned crossing is left");
        for r in as_cells.iter().flatten() {
            assert_eq!(&route(r, &owned), r, "an edge still passes through an owned cell");
        }
    }

    #[test]
    fn an_edge_is_routed_through_a_vertex_half_a_cell_off_it() {
        // (500, 1) is 0.5 above the edge (0,0)-(1000,1) at x = 500, and the
        // cell's reach across that edge is (1000 + 1) / 2 / 1000 = 0.5005.
        let a = one(vec![(0.0, 0.0), (1000.0, 1.0), (1000.0, 900.0)]);
        let b = one(vec![(500.0, 1.0), (400.0, -300.0), (600.0, -300.0)]);
        let out = conform(&[&a, &b], 1.0);
        assert_eq!(out[0][0], vec![(0.0, 0.0), (500.0, 1.0), (1000.0, 1.0), (1000.0, 900.0)]);
        assert_eq!(out[1], b);
        assert_conforms(&out);
    }

    #[test]
    fn a_vertex_a_whole_cell_off_an_edge_is_left_alone() {
        // The edge is at y = 2 over x = 500; the vertex under it is at 1.
        let a = one(vec![(0.0, 0.0), (1000.0, 4.0), (1000.0, 900.0)]);
        let b = one(vec![(500.0, 1.0), (400.0, -300.0), (600.0, -300.0)]);
        let out = conform(&[&a, &b], 1.0);
        assert_eq!(out, vec![a, b]);
    }

    #[test]
    fn a_corner_where_four_cells_meet_belongs_to_the_upper_right_one() {
        // The edge (0,3)-(3,0) runs through the corner (1.5, 1.5) of the
        // cells of both (1,1) and (2,2), and through nothing else of them.
        let a = one(vec![(0.0, 3.0), (3.0, 0.0), (40.0, 40.0)]);
        let b = one(vec![(1.0, 1.0), (-5.0, -4.0), (-4.0, -5.0)]);
        let c = one(vec![(2.0, 2.0), (8.0, 9.0), (9.0, 8.0)]);
        let out = conform(&[&a, &b, &c], 1.0);
        assert_eq!(out[0][0], vec![(0.0, 3.0), (2.0, 2.0), (3.0, 0.0), (40.0, 40.0)]);
        assert_eq!(out[1..], [b, c]);
        assert_conforms(&out);
    }

    #[test]
    fn two_diagonals_through_one_corner_settle() {
        // All four cells round the corner (0.5, 0.5) are owned, and an edge
        // runs through that corner each way.
        let a = one(vec![(0.0, 0.0), (1.0, 1.0), (20.0, 30.0), (-30.0, -20.0)]);
        let b = one(vec![(0.0, 1.0), (1.0, 0.0), (20.0, -30.0), (-30.0, 20.0)]);
        let out = conform(&[&a, &b], 1.0);
        assert_eq!(out[0][0][..2], [(0.0, 0.0), (1.0, 1.0)]);
        assert_eq!(out[1][0][..3], [(0.0, 1.0), (1.0, 1.0), (1.0, 0.0)]);
        assert_conforms(&out);
    }

    #[test]
    fn a_crossing_puts_one_vertex_on_both_rings() {
        let a = one(vec![(0.0, 0.0), (9.0, 0.0), (9.0, 9.0), (0.0, 9.0)]);
        let b = one(vec![(4.0, 4.0), (20.0, 4.0), (20.0, 6.0), (4.0, 6.0)]);
        let out = conform(&[&a, &b], 1.0);
        assert_eq!(
            out[0][0],
            vec![(0.0, 0.0), (9.0, 0.0), (9.0, 4.0), (9.0, 6.0), (9.0, 9.0), (0.0, 9.0)]
        );
        assert_eq!(
            out[1][0],
            vec![(4.0, 4.0), (9.0, 4.0), (20.0, 4.0), (20.0, 6.0), (9.0, 6.0), (4.0, 6.0)]
        );
    }

    #[test]
    fn overlapping_edges_become_the_same_edge() {
        // The two long edges lie on one line through the origin before
        // rounding, slope 1/3; (100,33) and (200,67) are its grid points.
        let a = one(vec![(0.0, 0.0), (300.0, 100.0), (0.0, 400.0)]);
        let b = one(vec![(100.0, 33.0), (200.0, 67.0), (200.0, -90.0)]);
        let out = conform(&[&a, &b], 1.0);
        assert_eq!(out[0][0][..4], [(0.0, 0.0), (100.0, 33.0), (200.0, 67.0), (300.0, 100.0)]);
        assert_eq!(out[1], b);
        assert_conforms(&out);
    }

    #[test]
    fn a_sliver_closes_and_its_ring_goes() {
        let a = one(vec![(0.0, 0.0), (1000.0, 0.0), (1000.0, 800.0)]);
        let sliver = one(vec![(0.0, 0.0), (1000.0, 0.0), (1000.0, 0.0)]);
        let out = conform(&[&a, &sliver], 1.0);
        assert_eq!(out, vec![a, vec![]]);
    }

    #[test]
    fn random_tangles_conform() {
        // Two eight-cornered rings on a 13 by 13 grid: crossings land on
        // owned cells, on corners, and on each other.
        let mut seed: u64 = 13;
        let mut next = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((seed >> 33) % 13) as f64
        };
        for _ in 0..300 {
            let tangle: PolygonSet = (0..2).map(|_| (0..8).map(|_| (next(), next())).collect()).collect();
            assert_conforms(&conform(&[&tangle], 1.0));
        }
    }

    #[test]
    fn the_origin_does_not_matter() {
        // 2^40 cells from zero, where an index from zero would overflow.
        let far = (1u64 << 40) as f64;
        let a = one(vec![(far, -far), (far + 90.0, -far), (far, 90.0 - far)]);
        let b = one(vec![(far + 30.0, -far), (far + 60.0, -far), (far + 45.0, -9.0 - far)]);
        let out = conform(&[&a, &b], 1.0);
        assert_eq!(out[0][0].len(), 5);
        assert_eq!(out[0][0][1], (far + 30.0, -far));
    }

    #[test]
    fn a_point_that_is_not_a_number_does_not_panic() {
        let a = one(vec![(0.0, 0.0), (f64::NAN, 5.0), (f64::INFINITY, f64::NEG_INFINITY), (9.0, 9.0)]);
        conform(&[&a], 1.0);
    }
}
