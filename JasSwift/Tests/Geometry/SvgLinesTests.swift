import Testing
import Foundation
@testable import JasLib

// SvgLines.swift, the twin of Rust `svg/lines.rs`'s own arms. The shared vector
// is in CrossLanguageTests (`aTextOfSeveralLinesIsSavedLineByLine`).

private let four = #"font-family="Arial" font-size="20" fill="rgb(0,0,0)" stroke="none""#

private func doc(_ body: String) -> Document {
    svgToDocument(#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:jas="urn:jas:1" width="500" height="500">"# + body + "</svg>")
}

/// Each tspan's own words, and whether it is bold.
private func words(_ d: Document) -> [String] {
    guard case .text(let t)? = d.layers[0].children.first else { Issue.record("expected a text"); return [] }
    return t.tspans.map { ($0.fontWeight == nil ? "" : "bold ") + $0.content }
}

/// The `<text>` as saved, from its first letter's tspan on.
private func saved(_ d: Document) -> String {
    let svg = documentToSvg(d)
    guard let start = svg.range(of: "<text"), let open = svg.range(of: ">", range: start.upperBound..<svg.endIndex),
          let close = svg.range(of: "</text>") else { Issue.record("no text in \(svg)"); return "" }
    return String(svg[open.upperBound..<close.lowerBound])
}

private func again(_ d: Document) -> [String] { words(svgToDocument(documentToSvg(d))) }

/// One word of four fills a line of the box in any font, two never do.
private func area(_ words: String) -> Document {
    doc(#"<text x="10" y="50" style="inline-size: 80px; white-space: pre-wrap;" \#(four)>\#(words)</text>"#)
}

/// An area text's wraps are this app's alone: each line is written where it is
/// drawn, and the words reopen with no line end the person did not type.
@Test func anAreaTextIsSavedAsItWraps() {
    let d = area("wwww wwww\nw")
    #expect(saved(d) == #"<tspan x="10" y="50">wwww </tspan><tspan x="10" y="74">wwww</tspan>"#
        + #"<tspan display="none">&#10;</tspan><tspan x="10" y="98">w</tspan>"#)
    #expect(again(d) == ["wwww wwww\nw"])
}

/// A letter that is two in capitals moves no line: the places count the letters
/// the file holds, not those the canvas draws.
@Test func aLetterThatIsTwoInCapitalsMovesNoLine() {
    let d = doc(#"<text x="10" y="50" xml:space="preserve" text-transform="uppercase" \#(four)>aß&#10;bcd&#10;e</text>"#)
    #expect(saved(d) == #"<tspan x="10" y="50">aß</tspan><tspan display="none">&#10;</tspan><tspan x="10" y="74">bcd</tspan>"#
        + #"<tspan display="none">&#10;</tspan><tspan x="10" y="98">e</tspan>"#)
    #expect(again(d) == ["aß\nbcd\ne"])
}

/// A styled run that wraps is cut at the wrap and is one run again.
@Test func aRunThatWrapsIsOneRunAgain() {
    let d = area(#"<tspan>wwww </tspan><tspan font-weight="bold">wwww wwww</tspan><tspan> wwww</tspan>"#)
    #expect(saved(d) == #"<tspan><tspan x="10" y="50">wwww </tspan></tspan>"#
        + #"<tspan font-weight="bold"><tspan x="10" y="74">wwww </tspan><tspan x="10" y="98">wwww</tspan></tspan>"#
        + #"<tspan> <tspan x="10" y="122">wwww</tspan></tspan>"#)
    #expect(again(d) == ["wwww ", "bold wwww wwww", " wwww"])
}

/// Tracked letters wrap at the width they are drawn at: the same words on one
/// line without it.
@Test func trackedLettersWrapWhereTheyAreDrawn() {
    #expect(saved(area("ii ii")) == "ii ii")
    let tracked = documentToSvg(area("ii ii")).replacingOccurrences(of: #" style="inline"#, with: #" letter-spacing="1em" style="inline"#)
    #expect(saved(svgToDocument(tracked)).components(separatedBy: "<tspan x=").count == 3)
}

/// A line is written where the paragraph's alignment puts it.
@Test func anAlignedLineIsSavedAtItsOwnPlace() {
    let d = area(#"<tspan jas:role="paragraph" text-align="right"></tspan><tspan>w</tspan>"#)
    let x = saved(d).components(separatedBy: #"<tspan x=""#).dropFirst().first.flatMap { Double($0.prefix { $0 != "\"" }) } ?? 0
    #expect((55..<85).contains(x), "right of the box's middle, by its right edge at 90: \(saved(d))")
    #expect(again(d) == words(d))
}

/// Lines another program placed are lines, however much of its spelling is this
/// app's; so are this app's own once an editor dropped the mark.
@Test func linesWithoutTheMarkAreReadAsAnyPrograms() {
    func theirs(_ body: String) -> Document { doc("<text x=\"10\" y=\"50\" \(four)>\(body)</text>") }
    func all(_ d: Document) -> String {
        guard case .text(let t)? = d.layers[0].children.first else { return "" }
        return t.content
    }
    let two = #"<tspan x="10" y="50">one</tspan><tspan x="10" dy="24">two</tspan>"#
    #expect(all(theirs(two)) == "one\ntwo")
    #expect(all(theirs(#"<tspan font-weight="bold">"# + two + "</tspan>")) == "one\ntwo", "one level down")
    #expect(all(theirs(##"<a href="#x">"## + two + "</a>")) == "one\ntwo", "in a link")
    // Two columns, named by their `x` alone, are two texts.
    #expect(theirs(#"<tspan x="10">one</tspan><tspan x="60">two</tspan>"#).layers[0].children.count == 2)
    // Letters a file raises with no `x` are raised.
    for up in [#"dy="-8""#, #"y="42""#] {
        guard case .text(let t)? = theirs("<tspan>x</tspan><tspan \(up)>2</tspan>").layers[0].children.first else { Issue.record("expected a text"); continue }
        #expect(t.tspans.last?.baselineShift == 6, "\(up)")
    }
    let saved = documentToSvg(theirs("one\n\nthree")), dropped = saved.replacingOccurrences(of: #" jas:lines="placed""#, with: "")
    #expect(dropped != saved)
    #expect(all(svgToDocument(dropped)) == "one\n\nthree", "the mark dropped")
}

/// Under the mark the lines are this app's, whatever an editor made of the rest
/// of the text: its words come back, with no line end at a wrap and no leading
/// that nobody set.
@Test func underTheMarkTheWordsAreTheModels() {
    func texts(_ svg: String) -> [[String]] {
        svgToDocument(svg).layers.flatMap(\.children).map { if case .text(let t) = $0 { [t.content, t.lineHeight] } else { [] } }
    }
    func flat(_ words: String) -> Document { doc("<text x=\"10\" y=\"50\" \(four)>\(words)</text>") }
    for (d, reads) in [(area("wwww wwww"), "wwww wwww"), (flat("one\n\nthree"), "one\n\nthree"), (flat("a  b\nc"), "a  b\nc")] {
        let svg = documentToSvg(d)
        #expect(svg.contains(" jas:lines="))
        for (what, from, to) in [
            ("as saved", "", ""), ("the stroke not said", #" stroke="none""#, ""), ("a class", " jas:lines=", #" class="k" jas:lines="#),
            ("the paint another's", #" fill="rgb(0,0,0)""#, ##" fill="#000""##), ("no word of the spaces", #" xml:space="preserve""#, ""),
            ("each line styled", #"<tspan x="10""#, #"<tspan font-style="italic" x="10""#),
            ("in a link", #" jas:lines="placed""#, #" data-link="" jas:lines="placed""#),
            ("laid out", "><tspan", ">\n      <tspan"),
        ] {
            var edited = from.isEmpty ? svg : svg.replacingOccurrences(of: from, with: to)
            if what == "in a link", let at = edited.range(of: "><tspan") {
                edited = edited.replacingCharacters(in: at, with: ##"><a href="#x"><tspan"##).replacingOccurrences(of: "</text>", with: "</a></text>")
            }
            #expect(from.isEmpty == (edited == svg), "\(what)")
            #expect(texts(edited) == [[reads, ""]], "\(what): \(edited)")
            // And with none of the four.
            #expect(texts(edited.replacingOccurrences(of: #" stroke="none""#, with: "")) == [[reads, ""]], "\(what), no stroke")
        }
    }
}

/// What an editor wrote on one line of a marked text is kept.
@Test func aLineAnEditorStyledKeepsItsStyle() {
    let saved = documentToSvg(doc("<text x=\"10\" y=\"50\" \(four)>one\ntwo</text>"))
    let edited = saved.replacingOccurrences(of: #"y="74">two"#, with: #"y="74" font-weight="bold">two"#)
    #expect(edited != saved)
    #expect(words(svgToDocument(edited)) == ["one\n", "bold two"])
    // One word inside a line too, the rest of the line round it.
    let inside = saved.replacingOccurrences(of: #"y="74">two"#, with: #"y="74">t<tspan font-weight="bold">w</tspan>o"#)
    #expect(inside != saved)
    #expect(words(svgToDocument(inside)) == ["one\nt", "bold w", "o"])
}

/// One line where the text is, is written as it always was.
@Test func oneLineInItsPlaceIsOnlyItsWords() {
    #expect(saved(doc(#"<text x="10" y="50" \#(four)>one two</text>"#)) == "one two")
    #expect(saved(area("w")) == "w")
    // Its spaces are said to be kept where any would be folded.
    for (words, said) in [("a b", false), (" a", true), ("a ", true), ("a  b", true), ("a&#9;b", true)] {
        let svg = documentToSvg(doc("<text x=\"10\" y=\"50\" \(four)>\(words)</text>"))
        #expect(svg.contains(#"xml:space="preserve""#) == said, "\(words.debugDescription)")
    }
}

/// A letter of several scalars counts once in the layout and as each of them in
/// a tspan: the cut is where the line ends all the same. And a case that makes
/// one letter two moves no line end.
@Test func theCutCountsWhatATspanCounts() {
    let family = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}"
    let d = doc("<text x=\"10\" y=\"50\" \(four)>\(family)e\u{301}\none</text>")
    #expect(saved(d) == "<tspan x=\"10\" y=\"50\">\(family)e\u{301}</tspan><tspan display=\"none\">&#10;</tspan><tspan x=\"10\" y=\"74\">one</tspan>")
    let sharp = doc("<text x=\"10\" y=\"50\" \(four) text-transform=\"uppercase\">\u{DF}\none</text>")
    #expect(saved(sharp) == "<tspan x=\"10\" y=\"50\">\u{DF}</tspan><tspan display=\"none\">&#10;</tspan><tspan x=\"10\" y=\"74\">one</tspan>")
    #expect(again(sharp) == ["\u{DF}\none"])
    // Nor does it give a letter another's width: the lines are where the words
    // as they are written are.
    func lines(_ more: String) -> String {
        saved(doc("<text x=\"10\" y=\"50\" style=\"inline-size: 92px; white-space: pre-wrap;\" \(four)\(more)>\u{DF}\u{DF}\u{DF} WWW</text>"))
    }
    #expect(lines("").components(separatedBy: "<tspan x=").count == 3)
    #expect(lines(#" text-transform="uppercase""#) == lines(""))
    #expect(lines(#" font-variant="small-caps""#) == lines(""))
}

/// Another program moved what both lines say to the group round them and laid
/// the file out again: the spaces between the tags are no words.
@Test func aTextThatSaysOnlyItsPlaceIsNoLine() throws {
    let d = doc("<g font-family=\"Arial\" font-size=\"20\" fill=\"#000\" stroke=\"none\">\n  <text x=\"10\" y=\"50\" jas:lines=\"placed\">\n    <tspan x=\"10\" y=\"50\">one</tspan>\n    <tspan display=\"none\">&#10;</tspan>\n    <tspan x=\"10\" y=\"74\">two</tspan>\n  </text>\n</g>")
    var first = try #require(d.layers.first?.children.first)
    if case .group(let g) = first { first = try #require(g.children.first) }
    guard case .text(let t) = first else { Issue.record("expected a text"); return }
    #expect(t.content == "one\ntwo")
}
