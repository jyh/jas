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
use crate::algorithms::text_runs::{layout_as_drawn, layout_as_drawn_uncased};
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

/// The lines of `e` in places, the first on the baseline `y` the file gives
/// the text; `None` for one line where the text itself is.
pub(super) fn place(e: &TextElem, y: f64) -> Option<Placed> {
    let paragraphs = e.tspans.iter().any(|t| t.jas_role.as_deref() == Some("paragraph"));
    if !e.is_area_text() && !paragraphs && !e.tspans.iter().any(|t| t.content.contains('\n')) {
        return None;
    }
    // A case transform that changes how many characters there are (e.g. "ß" ->
    // "SS") is not laid out cased here: the places count the source characters
    // the file holds. Mirrors Swift `SvgLines.swift`.
    let mut layout = layout_as_drawn(e, &crate::text_measure::face_measurer);
    if layout.char_count != e.content().chars().count() {
        layout = layout_as_drawn_uncased(e, &crate::text_measure::face_measurer);
    }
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
    let mut stack: Vec<&XmlNode> = node.children.iter().collect();
    while let Some(c) = stack.pop() {
        match strip_ns(&c.tag) {
            "tspan" => {
                if ["x", "y", "dy"].iter().any(|p| c.attrs.contains_key(*p)) {
                    return true;
                }
                stack.extend(c.children.iter());
            }
            "a" => stack.extend(c.children.iter()),
            _ => {}
        }
    }
    false
}

/// Take the places out of a text this app placed: its words again, in the
/// tspans they were in. A word, or a whole line, that another program styled
/// keeps the tspan that says so, and not its place. Outside a place a line end
/// is an editor's indentation: the model's own are each in one.
pub(super) fn take_away(node: &mut XmlNode) {
    struct Frame {
        elem: Option<XmlNode>,
        placed: bool,
        remaining: std::vec::IntoIter<XmlNode>,
        kept: Vec<XmlNode>,
        unwrap: bool,
    }
    let put = |kept: &mut Vec<XmlNode>, text: String| match kept.last_mut() {
        Some(last) if last.tag == TEXT => last.text.push_str(&text),
        _ => kept.push(XmlNode { tag: TEXT.into(), attrs: Default::default(), children: Vec::new(), text }),
    };
    let root_placed = is_place(node);
    let root_kids = std::mem::take(&mut node.children);
    let mut stack = vec![Frame {
        elem: None,
        placed: root_placed,
        remaining: root_kids.into_iter(),
        kept: Vec::new(),
        unwrap: false,
    }];
    while let Some(top) = stack.last_mut() {
        if let Some(mut c) = top.remaining.next() {
            if is_place(&c) {
                let kids = std::mem::take(&mut c.children);
                stack.push(Frame {
                    elem: Some(c),
                    placed: true,
                    remaining: kids.into_iter(),
                    kept: Vec::new(),
                    unwrap: true,
                });
            } else if c.tag == TEXT {
                if top.placed || !(c.text.contains('\n') && super::trim_svg_ws(&c.text).is_empty()) {
                    put(&mut top.kept, std::mem::take(&mut c.text));
                }
            } else if matches!(strip_ns(&c.tag), "tspan" | "a") {
                for p in ["x", "y"] { c.attrs.remove(p); }
                let kids = std::mem::take(&mut c.children);
                stack.push(Frame {
                    elem: Some(c),
                    placed: false,
                    remaining: kids.into_iter(),
                    kept: Vec::new(),
                    unwrap: false,
                });
            } else {
                top.kept.push(c);
            }
        } else {
            let done = stack.pop().unwrap();
            if let Some(parent) = stack.last_mut() {
                if done.unwrap {
                    for mut inside in done.kept {
                        if inside.tag == TEXT {
                            put(&mut parent.kept, std::mem::take(&mut inside.text));
                        } else {
                            parent.kept.push(inside);
                        }
                    }
                } else if let Some(mut el) = done.elem {
                    el.children = done.kept;
                    parent.kept.push(el);
                }
            } else {
                node.children = done.kept;
            }
        }
    }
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

    /// Another program moved what both lines say to the group round them and
    /// laid the file out again: the spaces between the tags are no words.
    #[test]
    fn a_text_that_says_only_its_place_is_no_line() {
        let d = doc("<g font-family=\"Arial\" font-size=\"20\" fill=\"#000\" stroke=\"none\">\n  <text x=\"10\" y=\"50\" jas:lines=\"placed\">\n    <tspan x=\"10\" y=\"50\">one</tspan>\n    <tspan display=\"none\">&#10;</tspan>\n    <tspan x=\"10\" y=\"74\">two</tspan>\n  </text>\n</g>");
        let t = match &**d.layers[0].children().unwrap().first().unwrap() {
            Element::Text(t) => t.content(),
            Element::Group(g) => match &*g.children[0] { Element::Text(t) => t.content(), e => panic!("{e:?}") },
            e => panic!("{e:?}"),
        };
        assert_eq!(t, "one\ntwo");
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
            r#"<tspan x="10" y="50">wwww </tspan><tspan x="10" y="74">wwww</tspan>"#,
            r#"<tspan display="none">&#10;</tspan><tspan x="10" y="98">w</tspan>"#));
        assert_eq!(words(&svg_to_document(&document_to_svg(&d))), [("wwww wwww\nw".to_string(), false)]);
    }

    /// A letter that is two in capitals moves no line: the places count the letters
    /// the file holds, not those the canvas draws.
    #[test]
    fn a_letter_that_is_two_in_capitals_moves_no_line() {
        let d = doc(&format!(r#"<text x="10" y="50" xml:space="preserve" text-transform="uppercase" {FOUR}>aß&#10;bcd&#10;e</text>"#));
        assert_eq!(saved(&d), concat!(
            r#"<tspan x="10" y="50">aß</tspan><tspan display="none">&#10;</tspan><tspan x="10" y="74">bcd</tspan>"#,
            r#"<tspan display="none">&#10;</tspan><tspan x="10" y="98">e</tspan>"#));
        assert_eq!(words(&svg_to_document(&document_to_svg(&d))), [("aß\nbcd\ne".to_string(), false)]);
    }

    /// A styled run that wraps is cut at the wrap and is one run again.
    #[test]
    fn a_run_that_wraps_is_one_run_again() {
        let d = area(r#"<tspan>wwww </tspan><tspan font-weight="bold">wwww wwww</tspan><tspan> wwww</tspan>"#);
        assert_eq!(saved(&d), concat!(
            r#"<tspan><tspan x="10" y="50">wwww </tspan></tspan>"#,
            r#"<tspan font-weight="bold"><tspan x="10" y="74">wwww </tspan><tspan x="10" y="98">wwww</tspan></tspan>"#,
            r#"<tspan> <tspan x="10" y="122">wwww</tspan></tspan>"#));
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
        // A kerning that is a word has no width and takes none away.
        for word in ["auto", "optical"] {
            let kerned = tracked.replace(r#" style="inline"#, &format!(r#" jas:kerning-mode="{word}" style="inline"#));
            assert_ne!(kerned, tracked);
            assert_eq!(lines(&svg_to_document(&kerned)), 2, "{word}");
        }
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
        assert_eq!(all(&theirs(&format!(r##"<a href="#x">{two}</a>"##))), "one\ntwo", "in a link");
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
        assert_eq!(all(&svg_to_document(&saved("one\n\nthree").replace(r#" jas:lines="placed""#, ""))), "one\n\nthree", "the mark dropped");
    }

    /// Under the mark the lines are this app's, whatever an editor made of the
    /// rest of the text: its words come back, with no line end at a wrap and no
    /// leading that nobody set.
    #[test]
    fn under_the_mark_the_words_are_the_models() {
        let texts = |svg: &str| svg_to_document(svg).layers.iter().flat_map(|l| l.children().unwrap().to_vec()).map(|e| match &*e {
            Element::Text(t) => (t.tspans.iter().map(|t| t.content.clone()).collect::<String>(), t.line_height.clone()),
            _ => panic!("expected a text"),
        }).collect::<Vec<_>>();
        let flat = |words: &str| doc(&format!(r#"<text x="10" y="50" {FOUR}>{words}</text>"#));
        for (d, reads) in [(area("wwww wwww"), "wwww wwww"), (flat("one\n\nthree"), "one\n\nthree"), (flat("a  b\nc"), "a  b\nc")] {
            let svg = document_to_svg(&d);
            assert!(svg.contains(" jas:lines="), "{svg}");
            for (what, from, to) in [
                ("as saved", "", ""), ("the stroke not said", r#" stroke="none""#, ""), ("a class", " jas:lines=", r#" class="k" jas:lines="#),
                ("the paint another's", r#" fill="rgb(0,0,0)""#, r##" fill="#000""##), ("no word of the spaces", r#" xml:space="preserve""#, ""),
                ("each line styled", r#"<tspan x="10""#, r#"<tspan font-style="italic" x="10""#),
                ("in a link", r#" jas:lines="placed""#, r#" data-link="" jas:lines="placed""#),
                ("laid out", "><tspan", ">\n      <tspan"),
            ] {
                let mut edited = svg.replace(from, to);
                if what == "in a link" { edited = edited.replacen("><tspan", r##"><a href="#x"><tspan"##, 1).replace("</text>", "</a></text>"); }
                assert_eq!(from.is_empty(), edited == svg, "{what}");
                assert_eq!(texts(&edited), [(reads.to_string(), String::new())], "{what}: {edited}");
                // And with none of the four.
                let bare = edited.replace(r#" stroke="none""#, "");
                assert_eq!(texts(&bare), [(reads.to_string(), String::new())], "{what}, no stroke: {bare}");
            }
        }
    }

    /// What an editor wrote on one line of a marked text is kept.
    #[test]
    fn a_line_an_editor_styled_keeps_its_style() {
        let saved = document_to_svg(&doc(&format!("<text x=\"10\" y=\"50\" {FOUR}>one\ntwo</text>")));
        let edited = saved.replace(r#"y="74">two"#, r#"y="74" font-weight="bold">two"#);
        assert_ne!(edited, saved);
        assert_eq!(words(&svg_to_document(&edited)), [("one\n".to_string(), false), ("two".to_string(), true)]);
        // One word inside a line too, the rest of the line round it.
        let edited = saved.replace(r#"y="74">two"#, r#"y="74">t<tspan font-weight="bold">w</tspan>o"#);
        assert_ne!(edited, saved);
        assert_eq!(words(&svg_to_document(&edited)),
            [("one\nt".to_string(), false), ("w".to_string(), true), ("o".to_string(), false)]);
    }

    /// One line where the text is, is written as it always was.
    #[test]
    fn one_line_in_its_place_is_only_its_words() {
        assert_eq!(saved(&doc(&format!(r#"<text x="10" y="50" {FOUR}>one two</text>"#))), "one two");
        assert_eq!(saved(&area("w")), "w");
        // Its spaces are said to be kept where any would be folded.
        for (words, said) in [("a b", false), (" a", true), ("a ", true), ("a  b", true), ("a&#9;b", true)] {
            let svg = document_to_svg(&doc(&format!(r#"<text x="10" y="50" {FOUR}>{words}</text>"#)));
            assert_eq!(svg.contains(r#"xml:space="preserve""#), said, "{words:?}");
        }
    }
}
