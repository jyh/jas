//! The conformance corpus's fixed-width text measurer.
//!
//! `test_fixtures/algorithms/{text_layout,text_layout_paragraph,
//! path_text_layout}.json` each carry a `char_width` field, and every
//! roundtrip binary is expected to inject "this many units per character"
//! as its `measure` closure. Before this module existed the closure was
//! written inline three times per port, and the two active ports had
//! drifted apart on what "per character" MEANS: Rust counted Unicode
//! scalars while Swift counted grapheme clusters. For ASCII those
//! coincide, so the drift went unseen.
//!
//! The unit is fixed by the reference implementation, not by either port:
//! `jas/tools/algorithm_roundtrip.py` injects `len(s) * char_width`, and
//! `len` on a Python `str` counts **Unicode scalar values** (code points).
//! Measured on the reference at this commit, with `char_width = 10`:
//! `"ae\u{301}b"` (4 scalars, 3 grapheme clusters) measures 40, and the
//! ZWJ family emoji `U+1F468 U+200D U+1F469 U+200D U+1F467` (5 scalars,
//! 1 grapheme cluster) measures 50.
//!
//! So: **scalars**. Every roundtrip binary routes its `measure` through
//! the helper below so a future edit cannot re-open the drift at one of
//! three call sites without the guard in
//! `scripts/cross_language_algorithms.py` naming the line.

/// The corpus `measure` closure: `char_width` units per Unicode scalar, and for each
/// pair of neighbours that a vector's `pairs` names, the units it says more: a face
/// sets some letters closer, and some as one sign.
// Consumed only by the `algorithm_roundtrip` binary and this module's tests, so
// the library build (and the wasm target in particular) sees it as dead. Allowed
// per item rather than module-wide: everything else here IS reachable, and this
// helper exists precisely so the three roundtrip call sites cannot drift apart.
#[allow(dead_code)]
pub fn fixed_char_width_measure(char_width: f64, pairs: Vec<(String, f64)>) -> impl Fn(&str) -> f64 {
    move |s: &str| {
        let chars: Vec<char> = s.chars().collect();
        let of = |pair: &[char]| pairs.iter().filter(|(p, _)| p.chars().eq(pair.iter().copied())).map(|(_, more)| more).sum::<f64>();
        chars.len() as f64 * char_width + chars.windows(2).map(of).sum::<f64>()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // The three vectors below are the ones where scalars and grapheme
    // clusters disagree; every expected value is the reference's
    // `len(s) * char_width`, quoted in the module doc above.

    #[test]
    fn ascii_measures_one_unit_per_letter() {
        let m = fixed_char_width_measure(10.0, vec![]);
        assert_eq!(m("hello"), 50.0);
    }

    #[test]
    fn combining_mark_counts_as_its_own_unit() {
        let m = fixed_char_width_measure(10.0, vec![]);
        // 'a', 'e', U+0301 COMBINING ACUTE, 'b' = 4 scalars / 3 clusters.
        assert_eq!(m("ae\u{301}b"), 40.0);
    }

    #[test]
    fn zwj_sequence_counts_every_scalar() {
        let m = fixed_char_width_measure(10.0, vec![]);
        // MAN ZWJ WOMAN ZWJ GIRL = 5 scalars / 1 cluster.
        assert_eq!(m("\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}"), 50.0);
    }

    #[test]
    fn char_width_scales_linearly() {
        // Guards the multiply as well as the count: a helper that ignored
        // char_width would still pass the three cases above at width 10.
        let m = fixed_char_width_measure(2.5, vec![]);
        assert_eq!(m("ae\u{301}b"), 10.0);
    }

    #[test]
    fn a_named_pair_is_closer_each_time_it_stands() {
        let m = fixed_char_width_measure(10.0, vec![("AV".into(), -4.0)]);
        assert_eq!((m("AV"), m("VA"), m("AVAV"), m("A")), (16.0, 20.0, 32.0, 10.0));
    }
}
