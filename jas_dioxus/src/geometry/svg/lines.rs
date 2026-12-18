//! The lines of a text in the file: each at its own place, as every program
//! draws them, and one text again when this app opens it.
//!
//! SVG has no line end. A program that reads one in a text draws a space, and
//! none but this app wraps an area text, so a text of several lines written as
//! its words alone is one long line everywhere else. It is written with
//! `jas:lines="placed"` instead, and then, inside the `<text>` and each of its
//! tspans:
//!
//! * letters that begin a line are in a tspan that says `x` and `y` and no
//!   more;
//! * a line end is in a tspan that says `display="none"` and no more, so it is
//!   in the file and no program draws it. A line that only wrapped has none.
//!
//! The words, read in order, are the model's own, so taking those tspans away
//! ([`take_away`]) gives back exactly the text that was saved, whatever font
//! measured the wraps. A program that edits the file and drops the mark leaves
//! lines in places, which are read as any other program's
//! ([`super::foreign`]). A text of one line at its own `x` is written as it
//! always was. Mirrored in JasSwift's `SvgLines.swift`; the shared vector is
//! `test_fixtures/svg/text_lines_placed.svg`, and TSPAN.md has the rule.

use super::foreign::TEXT;
use super::{escape_xml, fmt, px, strip_ns, XmlNode};
use crate::algorithms::text_runs::{layout_as_drawn, RunFace};
use crate::geometry::element::TextElem;

/// The mark on a text whose lines are placed.
pub(super) const MARK: &str = "jas:lines";

/// Where the letters from `start` up to `end` are drawn. What stands between
/// one line's `end` and the next one's `start` is a line end.
struct Line {
    start: usize,
    end: usize,
    x: f64,
    y: f64,
}

/// A text's letters, counted as the writer goes through its tspans.
pub(super) struct Placed {
    lines: Vec<Line>,
    at: usize,
}

/// The measurer a face is laid out by: the platform's, or the canvas's.
fn measurer(f: &RunFace) -> Box<dyn Fn(&str) -> f64> {
    crate::text_measure::try_make_measurer(&format!("{} {} {}", f.style, f.weight, f.family), f.size)
        .unwrap_or_else(|| crate::text_measure::make_measurer(&crate::text_measure::font_string(f.style, f.weight, f.size, f.family), f.size))
}

/// The lines of `e` in places, the first on the baseline `y` the file gives
/// the text; `None` for one line where the text itself is.
pub(super) fn place(e: &TextElem, y: f64) -> Option<Placed> {
    let paragraphs = e.tspans.iter().any(|t| t.jas_role.as_deref() == Some("paragraph"));
    if !e.is_area_text() && !paragraphs && !e.tspans.iter().any(|t| t.content.contains('\n')) {
        return None;
    }
    let layout = layout_as_drawn(e, &measurer);
    let top = layout.lines.first()?.baseline_y;
    let lines: Vec<Line> = layout.lines.iter().map(|l| Line {
        start: l.start,
        end: l.end,
        x: e.x + layout.glyphs[l.glyph_start..l.glyph_end].first().map_or(0.0, |g| g.x),
        y: y + l.baseline_y - top,
    }).collect();
    (lines.len() > 1 || lines[0].x != e.x).then_some(Placed { lines, at: 0 })
}

impl Placed {
    /// The next tspan's `content` in its lines' places.
    pub(super) fn write(&mut self, content: &str) -> String {
        let mut out = String::new();
        let mut left = content;
        while !left.is_empty() {
            // The line the next letter is on, and how far that line goes; past
            // it, what no line draws, up to the next line with letters.
            let on = self.lines.iter().find(|l| l.start <= self.at && self.at < l.end);
            let until = on.map_or_else(
                || self.lines.iter().find(|l| l.start > self.at && l.end > l.start).map_or(usize::MAX, |l| l.start),
                |l| l.end);
            let bytes = left.char_indices().nth(until - self.at).map_or(left.len(), |(i, _)| i);
            let (piece, rest) = left.split_at(bytes);
            let words = escape_xml(piece).replace('\n', "&#10;");
            out.push_str(&match on {
                None => format!("<tspan display=\"none\">{words}</tspan>"),
                Some(l) if l.start == self.at => format!("<tspan x=\"{}\" y=\"{}\">{words}</tspan>", fmt(px(l.x)), fmt(px(l.y))),
                Some(_) => words,
            });
            self.at += piece.chars().count();
            left = rest;
        }
        out
    }
}

/// Whether a tspan is only a place, or a line end nobody draws.
fn is_place(n: &XmlNode) -> bool {
    strip_ns(&n.tag) == "tspan" && !n.attrs.is_empty() && n.attrs.keys().all(|k| matches!(k.as_str(), "x" | "y" | "display"))
}

/// Whether any letters under `node` are given a place. (`dx` says none: this
/// app writes a tspan's own.)
pub(super) fn has_places(node: &XmlNode) -> bool {
    node.children.iter().any(|c| strip_ns(&c.tag) == "tspan" && (["x", "y", "dy"].iter().any(|p| c.attrs.contains_key(*p)) || has_places(c)))
}

/// Take the places out of a text this app placed: its words again, in the
/// tspans they were in.
pub(super) fn take_away(node: &mut XmlNode) {
    fn words(n: &mut XmlNode, out: &mut String) {
        for c in &mut n.children {
            if c.tag == TEXT { out.push_str(&c.text) } else { words(c, out) }
        }
    }
    let mut kept: Vec<XmlNode> = Vec::new();
    let mut put = |kept: &mut Vec<XmlNode>, text: String| match kept.last_mut() {
        Some(last) if last.tag == TEXT => last.text.push_str(&text),
        _ => kept.push(XmlNode { tag: TEXT.into(), attrs: Default::default(), children: Vec::new(), text }),
    };
    for mut c in std::mem::take(&mut node.children) {
        if is_place(&c) {
            let mut text = String::new();
            words(&mut c, &mut text);
            put(&mut kept, text);
        } else if c.tag == TEXT {
            put(&mut kept, c.text);
        } else {
            if strip_ns(&c.tag) == "tspan" { take_away(&mut c); }
            kept.push(c);
        }
    }
    node.children = kept;
}

#[cfg(test)]
mod tests {
    use crate::document::document::Document;
    use crate::geometry::element::Element;
    use crate::geometry::svg::{document_to_svg, svg_to_document};

    const FOUR: &str = r#"font-family="Arial" font-size="20" fill="rgb(0,0,0)" stroke="none""#;

    fn doc(body: &str) -> Document {
        svg_to_document(&format!(r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:jas="urn:jas:1" width="500" height="500">{body}</svg>"#))
    }

    /// Each tspan's own words, and whether it is bold.
    fn words(d: &Document) -> Vec<(String, bool)> {
        match &**d.layers[0].children().unwrap().first().unwrap() {
            Element::Text(t) => t.tspans.iter().map(|t| (t.content.clone(), t.font_weight.is_some())).collect(),
            _ => panic!("expected a text"),
        }
    }

    /// The `<text>` as saved, from its first letter's tspan on.
    fn saved(d: &Document) -> String {
        let svg = document_to_svg(d);
        let text = svg.lines().find(|l| l.trim().starts_with("<text")).unwrap();
        text[text.find('>').unwrap() + 1..text.rfind("</text>").unwrap()].to_string()
    }

    /// One word of four fills a line of the box in any font, two never do.
    fn area(words: &str) -> Document {
        doc(&format!(r#"<text x="10" y="50" style="inline-size: 80px; white-space: pre-wrap;" {FOUR}>{words}</text>"#))
    }

    /// An area text's wraps are this app's alone: each line is written where it
    /// is drawn, and the words reopen with no line end the person did not type.
    #[test]
    fn an_area_text_is_saved_as_it_wraps() {
        let d = area("wwww wwww\nw");
        assert_eq!(saved(&d), concat!(
            r#"<tspan x="10" y="50">wwww </tspan><tspan x="10" y="70">wwww</tspan>"#,
            r#"<tspan display="none">&#10;</tspan><tspan x="10" y="90">w</tspan>"#));
        assert_eq!(words(&svg_to_document(&document_to_svg(&d))), [("wwww wwww\nw".to_string(), false)]);
    }

    /// A styled run that wraps is cut at the wrap and is one run again.
    #[test]
    fn a_run_that_wraps_is_one_run_again() {
        let d = area(r#"<tspan>wwww </tspan><tspan font-weight="bold">wwww wwww</tspan><tspan> wwww</tspan>"#);
        assert_eq!(saved(&d), concat!(
            r#"<tspan><tspan x="10" y="50">wwww </tspan></tspan>"#,
            r#"<tspan font-weight="bold"><tspan x="10" y="70">wwww </tspan><tspan x="10" y="90">wwww</tspan></tspan>"#,
            r#"<tspan> <tspan x="10" y="110">wwww</tspan></tspan>"#));
        let again = words(&svg_to_document(&document_to_svg(&d)));
        assert_eq!(again, words(&d));
        assert_eq!(again.len(), 3);
    }

    /// Tracked letters wrap at the width they are drawn at: the same words on
    /// one line without it.
    #[test]
    fn tracked_letters_wrap_where_they_are_drawn() {
        let lines = |d: &Document| saved(d).matches("<tspan x=").count();
        assert_eq!(saved(&area("ii ii")), "ii ii");
        let tracked = document_to_svg(&area("ii ii")).replace(r#" style="inline"#, r#" letter-spacing="1em" style="inline"#);
        assert_eq!(lines(&svg_to_document(&tracked)), 2);
    }

    /// A line is written where the paragraph's alignment puts it.
    #[test]
    fn an_aligned_line_is_saved_at_its_own_place() {
        let d = area(r#"<tspan jas:role="paragraph" text-align="right"></tspan><tspan>w</tspan>"#);
        let s = saved(&d);
        let x: f64 = s.split("<tspan x=\"").nth(1).unwrap().split('"').next().unwrap().parse().unwrap();
        assert!((55.0..85.0).contains(&x), "right of the box's middle, by its right edge at 90: {s}");
        assert_eq!(words(&svg_to_document(&document_to_svg(&d))), words(&d));
    }

    /// Lines another program placed are lines, however much of its spelling is
    /// this app's; so are this app's own once an editor dropped the mark.
    #[test]
    fn lines_without_the_mark_are_read_as_any_programs() {
        let all = |d: &Document| words(d).into_iter().map(|(w, _)| w).collect::<String>();
        let theirs = |body: &str| doc(&format!(r#"<text x="10" y="50" {FOUR}>{body}</text>"#));
        let two = r#"<tspan x="10" y="50">one</tspan><tspan x="10" dy="24">two</tspan>"#;
        assert_eq!(all(&theirs(two)), "one\ntwo");
        assert_eq!(all(&theirs(&format!(r#"<tspan font-weight="bold">{two}</tspan>"#))), "one\ntwo", "one level down");
        // Two columns, named by their `x` alone, are two texts.
        let columns = theirs(r#"<tspan x="10">one</tspan><tspan x="60">two</tspan>"#);
        assert_eq!(columns.layers[0].children().unwrap().len(), 2);
        // Letters a file raises with no `x` are raised.
        for up in [r#"dy="-8""#, r#"y="42""#] {
            match &**theirs(&format!("<tspan>x</tspan><tspan {up}>2</tspan>")).layers[0].children().unwrap().first().unwrap() {
                Element::Text(t) => assert_eq!(t.tspans.last().unwrap().baseline_shift, Some(6.0), "{up}"),
                _ => panic!("expected a text"),
            }
        }
        let saved = |words: &str| document_to_svg(&theirs(words));
        let (dropped, marked) = (saved("one\n\nthree"), saved("one\ntwo"));
        for (name, svg, reads) in [
            ("the mark dropped", dropped.replace(r#" jas:lines="placed""#, ""), "one\n\nthree"),
            ("the mark kept, the spelling not", marked.replace(r#" stroke="none""#, "").replace(r#" xml:space="preserve""#, ""), "one\ntwo"),
        ] {
            assert!(svg != dropped && svg != marked, "{name}");
            assert_eq!(all(&svg_to_document(&svg)), reads, "{name}");
        }
    }

    /// What an editor wrote on one line of a marked text is kept.
    #[test]
    fn a_line_an_editor_styled_keeps_its_style() {
        let saved = document_to_svg(&doc(&format!("<text x=\"10\" y=\"50\" {FOUR}>one\ntwo</text>")));
        let edited = saved.replace(r#"y="70">two"#, r#"y="70" font-weight="bold">two"#);
        assert_ne!(edited, saved);
        assert_eq!(words(&svg_to_document(&edited)), [("one\n".to_string(), false), ("two".to_string(), true)]);
    }

    /// One line where the text is, is written as it always was.
    #[test]
    fn one_line_in_its_place_is_only_its_words() {
        assert_eq!(saved(&doc(&format!(r#"<text x="10" y="50" {FOUR}>one two</text>"#))), "one two");
        assert_eq!(saved(&area("w")), "w");
        // Its spaces are said to be kept where any would be folded.
        for (words, said) in [("a b", false), (" a", true), ("a ", true), ("a  b", true)] {
            let svg = document_to_svg(&doc(&format!(r#"<text x="10" y="50" {FOUR}>{words}</text>"#)));
            assert_eq!(svg.contains(r#"xml:space="preserve""#), said, "{words:?}");
        }
    }
}
