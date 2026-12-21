import Foundation

// The lines of a text in the file: each at its own place, as every program
// draws them, and one text again when this app opens it.
//
// SVG has no line end. A program that reads one in a text draws a space, and
// none but this app wraps an area text, so a text of several lines written as
// its words alone is one long line everywhere else. It is written with
// `jas:lines="placed"` instead, and then, inside the `<text>` and each of its
// tspans:
//
// * letters that begin a line are in a tspan that says `x` and `y` and no more;
// * a line end is in a tspan that says `display="none"` and no more, so it is
//   in the file and no program draws it. A line that only wrapped has none.
//
// The words, read in order, are the model's own, so taking those tspans away
// (`takePlacesAway`) gives back exactly the text that was saved, whatever font
// measured the wraps. A program that edits the file and drops the mark leaves
// lines in places, which are read as any other program's (`SvgForeign.swift`).
// A text of one line at its own `x` is written as it always was. Mirrors Rust
// `svg/lines.rs`; the shared vector is `test_fixtures/svg/text_lines_placed.svg`,
// and TSPAN.md has the rule.

/// The mark on a text whose lines are placed.
let svgLinesMark = "jas:lines"

/// A text's lines in places, and how far the writer has come through its
/// letters, which it is given tspan by tspan.
struct SvgPlacedLines {
    /// Where the letters from `start` up to `end` are drawn. What stands between
    /// one line's `end` and the next one's `start` is a line end.
    private struct Line {
        var start: Int
        var end: Int
        var x: Double
        var y: Double
    }

    private var lines: [Line]
    private var at = 0

    /// The lines of `v`, the first on the baseline `y` the file gives the text;
    /// `nil` for one line where the text itself is.
    init?(_ v: Text, baseline y: Double) {
        guard v.isAreaText || v.tspans.contains(where: { $0.jasRole == "paragraph" || $0.content.contains("\n") }) else { return nil }
        let letters = Array(v.content)
        // A case that changes how many letters there are is not laid out here:
        // the places count the letters the file has.
        var layout = textAsDrawn(v).layout
        if layout.charCount != letters.count { layout = textAsDrawn(v, cased: false).layout }
        // The layout counts what a reader sees as one letter; a tspan may end
        // inside one, so the places count scalars.
        var scalars = [0]
        for c in letters { scalars.append(scalars[scalars.count - 1] + c.unicodeScalars.count) }
        let top = layout.lines[0].baselineY
        lines = layout.lines.map { l in
            Line(start: scalars[l.start], end: scalars[l.end],
                 x: v.x + (l.glyphStart < l.glyphEnd ? layout.glyphs[l.glyphStart].x : 0),
                 y: y + l.baselineY - top)
        }
        if lines.count == 1, lines[0].x == v.x { return nil }
    }

    /// The next tspan's `content` in its lines' places.
    mutating func write(_ content: String) -> String {
        var out = ""
        var left = Array(content.unicodeScalars)[...]
        while !left.isEmpty {
            // The line the next letter is on, and how far that line goes; past
            // it, what no line draws, up to the next line with letters.
            let on = lines.first { $0.start <= at && at < $0.end }
            let until = on?.end ?? lines.first { $0.start > at && $0.end > $0.start }?.start ?? Int.max
            let piece = left.prefix(until - at)
            let words = escapeXml(String(String.UnicodeScalarView(piece))).replacingOccurrences(of: "\n", with: "&#10;")
            if let on {
                out += on.start == at ? "<tspan x=\"\(svgFmt(svgPx(on.x)))\" y=\"\(svgFmt(svgPx(on.y)))\">\(words)</tspan>" : words
            } else {
                out += "<tspan display=\"none\">\(words)</tspan>"
            }
            at += piece.count
            left = left.dropFirst(piece.count)
        }
        return out
    }
}

/// Whether a tspan is only a place, or a line end nobody draws.
private func isPlace(_ e: XMLElement) -> Bool {
    let says = (e.attributes ?? []).compactMap(\.name)
    return e.tag == "tspan" && !says.isEmpty && says.allSatisfy { ["x", "y", "display"].contains($0) }
}

/// The tspans and links in `e`.
private func inside(_ e: XMLElement) -> [XMLElement] {
    (e.children ?? []).compactMap { $0 as? XMLElement }.filter { $0.tag == "tspan" || $0.tag == "a" }
}

/// Whether any letters under `node` are given a place. (`dx` says none: this app
/// writes a tspan's own.)
func hasPlaces(_ node: XMLElement) -> Bool {
    var stack = inside(node)
    while let t = stack.popLast() {
        if t.tag == "tspan", ["x", "y", "dy"].contains(where: { t.said($0) != nil }) {
            return true
        }
        stack.append(contentsOf: inside(t))
    }
    return false
}

/// Take the places out of a text this app placed: its words again, in the
/// tspans they were in. A word, or a whole line, that another program styled
/// keeps the tspan that says so, and not its place. Outside a place a line end is
/// an editor's indentation: the model's own are each in one.
func takePlacesAway(_ node: XMLElement) {
    struct Frame {
        let elem: XMLElement
        var children: [XMLElement]
        var idx: Int
    }
    func stripIndent(_ e: XMLElement) {
        guard !isPlace(e) else { return }
        for c in e.children ?? [] where c.kind == .text {
            let words = (c.stringValue ?? "").replacingOccurrences(of: svgGapMark, with: "")
            if words.contains("\n"), words.allSatisfy(\.isWhitespace) { c.detach() }
        }
    }
    stripIndent(node)
    var stack = [Frame(elem: node, children: inside(node), idx: 0)]
    while !stack.isEmpty {
        let topIdx = stack.count - 1
        if stack[topIdx].idx < stack[topIdx].children.count {
            let t = stack[topIdx].children[stack[topIdx].idx]
            stack[topIdx].idx += 1
            stripIndent(t)
            stack.append(Frame(elem: t, children: inside(t), idx: 0))
        } else {
            let done = stack.removeLast()
            guard let parent = stack.last?.elem else { break }
            let t = done.elem
            guard t.tag == "tspan", isPlace(t) else {
                for p in ["x", "y"] { t.say(p, nil) }
                continue
            }
            let at = t.index, words = t.children ?? []
            t.detach()
            for (i, c) in words.enumerated() {
                c.detach()
                parent.insertChild(c, at: at + i)
            }
        }
    }
}
