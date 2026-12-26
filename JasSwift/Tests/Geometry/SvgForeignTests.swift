import Testing
import Foundation
@testable import JasLib

// SvgForeign.swift, the twin of Rust `svg/foreign.rs`'s own arms. The shared
// vectors are in CrossLanguageTests (`svgParseForeignShapes`, `...Text`).

private func one(_ body: String) -> Element {
    svgToDocument(#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 96 96">"# + body + "</svg>").layers[0].children[0]
}

private func text(_ body: String) -> Text? {
    if case .text(let t) = one(body) { return t }
    Issue.record("expected a text"); return nil
}

/// A tree as a list of nodes, each with its words; where a text's lines are
/// placed is said by tspans that are no part of it (`SvgLines.swift`).
private func nodes(_ n: XMLElement) -> [String] {
    let says = (n.attributes ?? []).filter { $0.name != svgLinesMark }.map { "\($0.name ?? "")=\($0.stringValue ?? "")" }.sorted()
    let words = (n.stringValue ?? "").replacingOccurrences(of: svgGapMark, with: "")
    return ["\(n.name ?? "") \(says) \(words.debugDescription)"]
        + (n.children ?? []).compactMap { $0 as? XMLElement }
            .filter { !($0.name == "tspan" && ($0.attribute(forName: "x") != nil || $0.attribute(forName: "display") != nil)) }
            .flatMap(nodes)
}

private let svgFixtures = URL(fileURLWithPath: #filePath)
    .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
    .appendingPathComponent("test_fixtures/svg")

/// What a program writes before the root does not hide it, and a web page that
/// holds a drawing is a page.
@Test func aDrawingIsKnownByItsFirstElement() {
    for (text, isOne) in [
        ("<svg/>", true), ("  <svg>", true), ("<svg:svg xmlns:svg='x'/>", true),
        ("<!-- made by <svg> --><svg/>", true), ("<!DOCTYPE svg [<!ENTITY a '<b>'>]>\n<svg/>", true),
        ("<!DOCTYPE html><html><svg/></html>", false), ("<!-- <svg/> -->", false), ("<svgs/>", false), ("<b>a</b><svg/>", false), ("svg", false), ("", false),
    ] { #expect(beginsAnSvg(text) == isOne, "\(text)") }
}

/// A file this app wrote passes through unchanged, node by node: every fixture,
/// as Save writes it.
@Test func aFileThisAppWroteIsNotTouched() throws {
    var seen = 0
    for f in try FileManager.default.contentsOfDirectory(at: svgFixtures, includingPropertiesForKeys: nil) where f.pathExtension == "svg" {
        let saved = documentToSvg(svgToDocument(try String(contentsOf: f, encoding: .utf8)))
        guard let tree = svgRootElement(saved) else { Issue.record("\(f.lastPathComponent) does not reopen"); continue }
        let before = nodes(tree)
        settleForeignSvg(tree, unit: 0.75)
        #expect(nodes(tree) == before, "\(f.lastPathComponent)")
        seen += before.count
    }
    #expect(seen > 500)
    // The control: a file from another program is changed.
    let foreign = try #require(svgRootElement(try String(contentsOf: svgFixtures.appendingPathComponent("foreign_text.svg"), encoding: .utf8)))
    let before = nodes(foreign)
    settleForeignSvg(foreign, unit: 0.75)
    #expect(nodes(foreign) != before)
}

@Test func aNumberEndsWhereTheNextCanOnlyBegin() {
    #expect(SvgNumbers("1-2.5.5,+3e1 4e-1").all() == [1, -2.5, 0.5, 30, 0.4])
    #expect(SvgNumbers(" 5.0 .5 ").all() == [5, 0.5])
    // A point wants a digit after it: a list with `5.` in it is no list.
    #expect(SvgNumbers(" 5. .5 ").all() == nil)
    #expect(SvgNumbers("").all() == [])
    #expect(SvgNumbers("1 2px").all() == nil)
    // A `points` list may end with one comma, and a fault drops all of it.
    #expect(SvgNumbers(" 1,2 3-4 , ").pointsList() == [1, 2, 3, -4])
    for fault in ["1 2 x 3", "1 2 3.", "1,,2", ",1 2", "1 2,,"] {
        #expect(SvgNumbers(fault).pointsList() == [], "\(fault)")
        #expect(SvgNumbers(fault).all() == nil, "\(fault)")
    }
    #expect(SvgNumbers("1 2,").all() == nil)
}

/// Numbers after a close belong to no command: the reader stops at the fault (matching Chrome).
@Test func numbersAfterACloseStopThePath() {
    guard case .path(let p) = one(#"<path d="M0 0L9 9z5 6L3 3"/>"#) else { Issue.record("expected a path"); return }
    #expect(p.d.count == 3)
    #expect(p.d[2] == .closePath)
}

/// A few lines of entities can ask for gigabytes; such a file is refused.
@Test func entitiesThatWouldFillTheMemoryAreRefused() {
    let dtd = "<!ENTITY a0 \"aaaaaaaaaaaaaaaa\">" + (1..<12).map {
        "<!ENTITY a\($0) \"\(String(repeating: "&a\($0 - 1);", count: 16))\">"
    }.joined()
    #expect(svgRootElement("<!DOCTYPE svg [\(dtd)]><svg xmlns=\"x\"><text>&a11;</text></svg>") == nil)
    let small = "<!DOCTYPE svg [<!ENTITY a0 \"ab\"><!ENTITY a1 \"&a0;&a0;\">]><svg xmlns=\"x\"><text>&a1;</text></svg>"
    #expect(svgRootElement(small)?.stringValue == "abab")
}

/// A drawing may name any file of the person's as an entity. None is read.
/// (Foundation's parser reads it unless it is kept from the DOCTYPE.)
@Test func aFileNamedByAnEntityIsNotRead() throws {
    let f = FileManager.default.temporaryDirectory.appendingPathComponent("svg-entity-\(UUID().uuidString).txt")
    try "PRIVATE".write(to: f, atomically: true, encoding: .utf8)
    defer { try? FileManager.default.removeItem(at: f) }
    let svg = "<!DOCTYPE svg [<!ENTITY x SYSTEM \"\(f.absoluteString)\">]><svg xmlns=\"http://www.w3.org/2000/svg\"><text>[&x;]</text></svg>"
    // The control: the parser alone does read it, so the arm can fail.
    #expect((try? XMLDocument(data: Data(svg.utf8), options: []))?.rootElement()?.stringValue?.contains("PRIVATE") == true)
    #expect(!documentToSvg(svgToDocument(svg)).contains("PRIVATE"))
}

/// A shape beside a group is in no group: it wears none of what the group before
/// it wears, and it stands above it.
@Test func aShapeAfterAGroupIsNotInIt() {
    let doc = svgToDocument(#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 96 96"><rect id="a" width="1" height="1"/><rect id="b" width="1" height="1"/><g transform="rotate(90)" opacity="0.5"><rect id="c" width="1" height="1"/></g><rect id="d" width="1" height="1"/><rect id="e" width="1" height="1"/></svg>"#)
    #expect(doc.layers.map { $0.transform != nil || $0.opacity != 1 } == [false, true, false])
    #expect(doc.layers.map { $0.children.compactMap(\.id) } == [["a", "b"], ["c"], ["d", "e"]])
}

/// What another program keeps in `<defs>` with no name, nothing can draw: it is
/// no master, in a file with uses or without.
@Test func aDefinitionWithNoNameIsNoMaster() {
    let doc = svgToDocument(#"<svg xmlns="x"><defs><g><symbol id="s"><path d="M0 0L9 9"/></symbol></g><rect id="m" width="1" height="1" fill="none" stroke="none"/></defs><rect width="1" height="1"/></svg>"#)
    #expect(doc.symbols.map(\.id) == ["m"])
}

/// The same file with another system's line ends is the same drawing.
@Test func lineEndsAreOneLineEnd() throws {
    let svg = try String(contentsOf: svgFixtures.appendingPathComponent("foreign_text.svg"), encoding: .utf8)
        .replacingOccurrences(of: "\r\n", with: "\n").replacingOccurrences(of: "a  b <tspan", with: "a\nb <tspan")
    let read = { (s: String) in documentToTestJson(svgToDocument(s)) }
    #expect(read(svg.replacingOccurrences(of: "\n", with: "\r\n")) == read(svg))
    #expect(read(svg.replacingOccurrences(of: "\n", with: "\r")) == read(svg))
}

/// A corner round one way and square the other is saved as it is: one radius
/// alone in a file stands for both.
@Test func oneCornerRadiusIsSavedWithTheOther() {
    let doc = Document(layers: [Layer(children: [.rect(Rect(x: 0, y: 0, width: 9, height: 9, rx: 0, ry: 3))])])
    guard case .rect(let r) = svgToDocument(documentToSvg(doc)).layers[0].children[0] else { Issue.record("expected a rect"); return }
    #expect(r.rx == 0 && r.ry == 3)
}

/// Ten uses of ten uses, ten deep, are ten thousand million shapes. The file
/// opens with those there is room for.
@Test func usesOfUsesStopAtTheRoom() throws {
    var defs = #"<rect id="u0" width="1" height="1"/>"#
    for i in 1..<11 { defs += "<g id=\"u\(i)\">" + String(repeating: "<use href=\"#u\(i - 1)\"/>", count: 10) + "</g>" }
    let root = try #require(svgRootElement("<svg xmlns=\"x\"><defs>\(defs)</defs><use href=\"#u10\"/></svg>"))
    settleForeignSvg(root, unit: 0.75)
    func count(_ e: XMLElement) -> Int { 1 + (e.children ?? []).compactMap { $0 as? XMLElement }.reduce(0) { $0 + count($1) } }
    #expect((1000..<200_000).contains(count(root)))
}

private let painted = #"<rect id="u0" width="1" height="1" fill="none" stroke="none"/>"#
private let unpainted = #"<rect id="u0" width="1" height="1"/>"#
private func file(_ defs: String, _ body: String) -> Document {
    svgToDocument(#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 96 96"><defs>"# + defs + "</defs>" + body + "</svg>")
}
private func drawn(_ doc: Document) -> [String] {
    doc.layers.flatMap(\.children).map { if case .live = $0 { "live" } else if case .rect = $0 { "rect" } else { "other" } }
}

/// Live copies of live copies are asked about once each, not once for every way
/// to them: a file of one kilobyte could take for ever to open.
@Test func usesOfPaintedUsesOpenAtOnce() {
    var defs = painted
    for i in 1..<7 { defs += "<g id=\"u\(i)\">" + String(repeating: "<use href=\"#u\(i - 1)\"/>", count: 10) + "</g>" }
    let from = Date()
    #expect(file(defs, "<use href=\"#u6\"/>").symbols.count == 7)
    #expect(Date().timeIntervalSince(from) < 3)
}

/// A use of a use of a use, as many as a file likes: the first copies of a shape
/// that is kept are live, the deeper ones are opened, and past the deepest
/// nothing is drawn. (It once ended the program.)
/// Runs `@MainActor`, on the 8 MB stack that File > Open has: the box of a live
/// copy is asked of its original, 32 originals deep, and a thread of the test
/// pool has 512 KB.
@Test @MainActor func aLongChainOfUsesEnds() {
    func chain(_ leaf: String, _ n: Int) -> Document {
        file(leaf + (1...n).map { "<use id=\"u\($0)\" href=\"#u\($0 - 1)\"/>" }.joined(), "<use href=\"#u\(n)\"/>")
    }
    #expect(chain(painted, 60).symbols.count == 33)
    #expect(drawn(chain(painted, 60)) == ["live"])
    #expect(chain(unpainted, 60).symbols.isEmpty)
    #expect(drawn(chain(unpainted, 60)) == ["rect"])
    #expect(drawn(chain(unpainted, 20_000)) == [])
    // Asked from its far end, it is as long.
    func back(_ n: Int) -> Document {
        file((1...n).reversed().map { "<use id=\"u\($0)\" href=\"#u\($0 - 1)\"/>" }.joined() + painted, "<use href=\"#u\(n)\"/>")
    }
    #expect(drawn(back(60)) == ["live"])
    #expect(drawn(back(20_000)) == [])
}

/// A name said twice is the first one's: a master that goes takes no other with
/// it.
@Test func aNameSaidTwiceIsTheFirstOnes() {
    let doc = file(painted + #"<g><rect id="u0" width="9" height="9"/></g>"#, ##"<use href="#u0"/>"##)
    #expect(doc.symbols.count == 1)
    #expect(drawn(doc) == ["live"])
}

/// Masters that each draw from inside the one before, the first of which is
/// none: none is, one after another, and the shape is drawn.
@Test func mastersThatDrawFromOneThatIsNoneAreNone() {
    for n in [2, 20, 200] {
        let defs = #"<g id="m0"><rect width="1" height="1"/><rect id="r0" width="1" height="1" fill="none" stroke="none"/></g>"#
            + (1..<n).map { "<g id=\"m\($0)\"><use href=\"#r\($0 - 1)\"/><rect id=\"r\($0)\" width=\"1\" height=\"1\" fill=\"none\" stroke=\"none\"/></g>" }.joined()
        let doc = file(defs, "<use href=\"#r\(n - 1)\"/>")
        #expect(doc.symbols.isEmpty, "\(n)")
        #expect(drawn(doc) == ["rect"], "\(n)")
    }
}

/// A drawing of nothing has one layer, named as the web app names it.
@Test func aDrawingOfNothingHasOneNamedLayer() {
    let doc = svgToDocument(#"<svg xmlns="http://www.w3.org/2000/svg"></svg>"#)
    #expect(doc.layers.map(\.name) == ["Layer"] && doc.layers[0].children.isEmpty)
}

/// The spaces of a flat text this app wrote are its own, however many.
@Test func aSavedTextsSpacesAndLinesAreKept() {
    let flat = #"<text x="1" y="2" font-family="Arial" font-size="12" fill="none" stroke="none">"#
    #expect(text(flat + " a  b\n\nc </text>")?.content == " a  b\n\nc ")
    #expect(text(flat + " </text>")?.content == " ")
    // The same words in a file that is not ours are laid out by the file.
    #expect(text("<text x=\"1\" y=\"2\"> a  b\n\nc </text>")?.content == "a b c")
}

/// A word that is only a space between two styled words is kept by Save and by
/// Copy: Foundation's parser drops a tspan's lone space.
@Test func aLoneSpaceInATspanSurvives() {
    let tspans = [Tspan(id: 0, content: "one", fontWeight: "bold"), Tspan(id: 1, content: " "), Tspan(id: 2, content: "two", fontStyle: "italic")]
    #expect(tspansFromSvgFragment(tspansToSvgFragment(tspans))?.map(\.content) == ["one", " ", "two"])
    let doc = Document(layers: [Layer(children: [.text(Text(x: 0, y: 0, tspans: tspans))])])
    guard case .text(let t) = svgToDocument(documentToSvg(doc)).layers[0].children[0] else { Issue.record("expected a text"); return }
    #expect(t.tspans.map(\.content) == ["one", " ", "two"])
    // However the file writes the space.
    for space in [" ", "&#32;", "&#x20;", "&#010;", "&#xA;"] {
        #expect(text("<text><tspan font-weight=\"bold\">one</tspan><tspan>\(space)</tspan><tspan>two</tspan></text>")?.content == "one two", "\(space)")
    }
}

@Test func aStyleMayKeepTheSpaces() {
    #expect(text(#"<text style="white-space: pre">a  b</text>"#)?.content == "a  b")
    #expect(text(#"<text style="white-space:normal">a  b</text>"#)?.content == "a b")
    guard case .group(let g) = one(#"<g><g xml:space="preserve"><text>a  b</text></g></g>"#),
          case .text(let t) = g.children[0] else { Issue.record("expected a text in a group"); return }
    #expect(t.content == "a  b")
}

@Test func aFontInOneWord() {
    let t = text(#"<text style="font: 300 italic 20px/1.5 'A B', serif" font-weight="bold">a</text>"#)
    #expect(t?.fontSize == 15)
    #expect(t?.fontFamily == "'A B', serif")
    #expect(t?.fontStyle == "italic")
    #expect(t?.fontWeight == "300")
    #expect(t?.lineHeight == "22.5pt")
    #expect(text(#"<text style="font: inherit">a</text>"#)?.fontSize == 12)
    #expect(text(#"<text style="font: bold">a</text>"#)?.fontWeight == "normal")
}

/// A size without an end is no size: it is as if the file did not say it.
@Test func aNumberWithoutAnEndIsNotSaid() throws {
    for n in ["inf", "-inf", "infinity", "nan", "1e999"] {
        let doc = svgToDocument(#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:inkscape="i" xmlns:sodipodi="s" viewBox="0 0 96 96"><sodipodi:namedview><inkscape:page id="p" x="N" y="8" width="N" height="80"/></sodipodi:namedview><rect x="N" y="8" width="16" height="N" opacity="N"/></svg>"#
            .replacingOccurrences(of: "\"N\"", with: "\"\(n)\""))
        let p = try #require(doc.artboards.first)
        #expect([p.x, p.y, p.width, p.height] == [0, 6, 0, 60], "\(n)")
        guard case .rect(let r) = try #require(doc.layers.first?.children.first) else { Issue.record("expected a rect"); return }
        #expect([r.x, r.y, r.width, r.height, r.opacity] == [0, 6, 12, 0, 1], "\(n)")
    }
}

/// A text at the top of the page is no layer: a copy of it stays live, as a
/// shape's does.
@Test func aCopyOfATextAtTheTopStaysLive() throws {
    for original in [##"<text id="t" x="5" y="20" font-family="Arial" font-size="12" fill="rgb(0,0,0)" stroke="none">one</text>"##,
                     ##"<rect id="t" width="5" height="20" fill="rgb(0,0,0)" stroke="none"/>"##] {
        let doc = svgToDocument(##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 96 96">"## + original + ##"<use href="#t" x="10" y="20"/></svg>"##)
        guard case .live(.reference) = try #require(doc.layers.first?.children.last) else { Issue.record("\(original)"); continue }
    }
}

/// A stored session whose pages do not read keeps its drawing: the pages alone
/// are lost. (A page of infinite width was written as `inf`, which no JSON
/// reader takes, and the next start dropped the whole drawing.)
@Test func pagesThatDoNotReadCostOnlyThemselves() throws {
    let doc = Document(layers: [Layer(children: [.rect(Rect(x: 1, y: 2, width: 3, height: 4))])],
                       artboards: [Artboard(id: "a", x: 0, y: 0, width: .infinity, height: 10)])
    let back = try binaryToDocument(documentToBinary(doc))
    #expect(back.layers == doc.layers && back.artboards.isEmpty)
}

private func xmlEscapeAttr(_ s: String) -> String {
    var out = ""
    out.reserveCapacity(s.count)
    for c in s {
        switch c {
        case "&": out += "&amp;"
        case "\"": out += "&quot;"
        case "<": out += "&lt;"
        case ">": out += "&gt;"
        case "\t": out += "&#9;"
        case "\n": out += "&#10;"
        case "\r": out += "&#13;"
        default: out.append(c)
        }
    }
    return out
}

private func parsePathViaSvg(_ d: String) -> [PathCommand] {
    let svg = #"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 200"><path d=""# + xmlEscapeAttr(d) + #""/></svg>"#
    let doc = svgToDocument(svg)
    guard case .path(let p) = doc.layers.first?.children.first else {
        Issue.record("expected a path")
        return []
    }
    return p.d
}

private func pathKinds(_ cmds: [PathCommand]) -> String {
    String(cmds.map { cmd -> Character in
        switch cmd {
        case .moveTo: return "M"
        case .lineTo: return "L"
        case .curveTo: return "C"
        case .quadTo: return "Q"
        case .closePath: return "Z"
        default: return "?"
        }
    })
}

private func pathCoords(_ cmd: PathCommand) -> [Double] {
    switch cmd {
    case .moveTo(let x, let y), .lineTo(let x, let y): return [x, y]
    case .curveTo(let x1, let y1, let x2, let y2, let x, let y): return [x1, y1, x2, y2, x, y]
    case .quadTo(let x1, let y1, let x, let y): return [x1, y1, x, y]
    default: return []
    }
}

private struct DamagedPathCase: Decodable {
    let name: String
    let d: String
    let expected_d: String
    let expected_count: Int
    let expected_kinds: String
}

private struct DamagedPathFixture: Decodable {
    let min_vectors: Int
    let cases: [DamagedPathCase]
}

@Test func damagedPathDataMatchesChromeFixture() throws {
    let fixtureURL = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
        .appendingPathComponent("test_fixtures")
        .appendingPathComponent("path_data/damaged_paths.json")
    let fx = try JSONDecoder().decode(DamagedPathFixture.self, from: Data(contentsOf: fixtureURL))
    #expect(fx.cases.count >= fx.min_vectors)
    for c in fx.cases {
        let got = parsePathViaSvg(c.d)
        let want = parsePathViaSvg(c.expected_d)
        #expect(got.count == c.expected_count, "\(c.name): got \(got.count) segments (\(pathKinds(got))), expected \(c.expected_count) (\(c.expected_kinds)) for d=\(c.d.debugDescription)")
        #expect(pathKinds(got) == c.expected_kinds, "\(c.name): kinds mismatch for d=\(c.d.debugDescription)")
        if got.count == want.count {
            for (idx, (a, b)) in zip(got, want).enumerated() {
                let ca = pathCoords(a), cb = pathCoords(b)
                #expect(ca.count == cb.count, "\(c.name)[\(idx)]: kind mismatch \(a) vs \(b)")
                for (va, vb) in zip(ca, cb) {
                    #expect(abs(va - vb) < 1e-3, "\(c.name)[\(idx)]: coord mismatch \(a) vs \(b) for d=\(c.d.debugDescription)")
                }
            }
        }
    }
}

@Test func damagedPathDataIsLinearOnPathologicalInputs() {
    let start = Date()
    let afterZ = "M0 0L9 9Z " + String(repeating: "30 ", count: 5000)
    #expect(pathKinds(parsePathViaSvg(afterZ)) == "MLZ")
    #expect(parsePathViaSvg(String(repeating: "M", count: 20000)).isEmpty)
    #expect(parsePathViaSvg(String(repeating: "1 ", count: 20000)).isEmpty)
    #expect(parsePathViaSvg(String(repeating: ",,", count: 20000)).isEmpty)
    let longCut = "M10 10 " + String(repeating: "L20 20 ", count: 2000) + "X " + String(repeating: "L30 30 ", count: 2000)
    #expect(parsePathViaSvg(longCut).count == 2001)
    #expect(Date().timeIntervalSince(start) < 2.0)
}
