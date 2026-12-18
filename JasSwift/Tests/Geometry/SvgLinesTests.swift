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
    #expect(saved(d) == #"<tspan x="10" y="50">wwww </tspan><tspan x="10" y="70">wwww</tspan>"#
        + #"<tspan display="none">&#10;</tspan><tspan x="10" y="90">w</tspan>"#)
    #expect(again(d) == ["wwww wwww\nw"])
}

/// A styled run that wraps is cut at the wrap and is one run again.
@Test func aRunThatWrapsIsOneRunAgain() {
    let d = area(#"<tspan>wwww </tspan><tspan font-weight="bold">wwww wwww</tspan><tspan> wwww</tspan>"#)
    #expect(saved(d) == #"<tspan><tspan x="10" y="50">wwww </tspan></tspan>"#
        + #"<tspan font-weight="bold"><tspan x="10" y="70">wwww </tspan><tspan x="10" y="90">wwww</tspan></tspan>"#
        + #"<tspan> <tspan x="10" y="110">wwww</tspan></tspan>"#)
    #expect(again(d) == ["wwww ", "bold wwww wwww", " wwww"])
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
    let theirs = doc(#"<text x="10" y="50" \#(four)><tspan x="10" y="50">one</tspan><tspan x="10" dy="24">two</tspan></text>"#)
    #expect(words(theirs).joined() == "one\ntwo")
    let saved = documentToSvg(doc("<text x=\"10\" y=\"50\" \(four)>one\n\nthree</text>"))
    let dropped = saved.replacingOccurrences(of: #" jas:lines="placed""#, with: "")
    #expect(dropped != saved)
    #expect(words(svgToDocument(dropped)).joined() == "one\n\nthree")
}

/// One line where the text is, is written as it always was.
@Test func oneLineInItsPlaceIsOnlyItsWords() {
    #expect(saved(doc(#"<text x="10" y="50" \#(four)>one two</text>"#)) == "one two")
    #expect(saved(area("w")) == "w")
}

/// A letter of several scalars counts once in the layout and as each of them in
/// a tspan: the cut is where the line ends all the same. And a case that makes
/// one letter two moves no line end.
@Test func theCutCountsWhatATspanCounts() {
    let family = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}"
    let d = doc("<text x=\"10\" y=\"50\" \(four)>\(family)e\u{301}\none</text>")
    #expect(saved(d) == "<tspan x=\"10\" y=\"50\">\(family)e\u{301}</tspan><tspan display=\"none\">&#10;</tspan><tspan x=\"10\" y=\"70\">one</tspan>")
    let sharp = doc("<text x=\"10\" y=\"50\" \(four) text-transform=\"uppercase\">\u{DF}\none</text>")
    #expect(saved(sharp) == "<tspan x=\"10\" y=\"50\">\u{DF}</tspan><tspan display=\"none\">&#10;</tspan><tspan x=\"10\" y=\"70\">one</tspan>")
    #expect(again(sharp) == ["\u{DF}\none"])
}
