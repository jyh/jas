import Foundation
import Testing
@testable import JasLib

/// A saved session gives every element back as it was: both apps keep their
/// open documents in the binary format, so a field with no place in it is a
/// setting that a relaunch takes away (tracking, caps, kerning and nine more
/// settings of a text, until 2026-12-23).
///
/// The fields are the structs' own, read by `Mirror`: one that is added is
/// asked for here by itself, first for a value that is not its default, then
/// for its place. Mirrors `every_field_of_every_element_comes_back` in
/// jas_dioxus and `BinaryKeepsEveryFieldTest` in jas/geometry/binary_test.py.

private let kid = Element.rect(Rect(x: 1, y: 2, width: 3, height: 4, id: "kid"))
private let maskKid = Element.rect(Rect(x: 1, y: 2, width: 3, height: 4, id: "mask-kid"))
private let turn = Transform(a: 2, b: 0.5, c: 0.25, d: 3, e: 5, f: 7)
private let commands: [PathCommand] = [.moveTo(0, 0), .lineTo(10, 10), .closePath]

/// One element of every kind, each field at a value of its own.
private func wornElements() -> [Element] {
    let mask = Mask(subtreeElement: maskKid, clip: false, invert: true, disabled: true, linked: false,
                    unlinkTransform: turn)
    let fill = Fill(color: .hsb(h: 120, s: 0.5, b: 0.75, a: 0.5), opacity: 0.5)
    let stroke = Stroke(color: .cmyk(c: 0.5, m: 0.25, y: 0.125, k: 0.75, a: 0.5), width: 4.5,
                        linecap: .round, linejoin: .bevel, miterLimit: 7.5, align: .inside,
                        dashPattern: [3, 1.5], dashOffset: 2.5, dashAlignAnchors: true,
                        startArrow: .closedArrow, endArrow: .circle, startArrowScale: 150,
                        endArrowScale: 75, arrowAlign: .centerAtEnd, opacity: 0.75)
    let ramp = Gradient(type: .radial, angle: 45, aspectRatio: 200, method: .smooth, dither: true,
                        strokeSubMode: .along,
                        stops: [GradientStop(color: "#ff0000", opacity: 50, location: 0, midpointToNext: 25),
                                GradientStop(color: "#0000ff", opacity: 75, location: 100, midpointToNext: 30)],
                        nodes: [GradientNode(x: 1, y: 2, color: "#00ff00", opacity: 50, spread: 10)],
                        radius: 50, centerX: 0.25, centerY: 0.75, focusX: 0.125, focusY: 0.375,
                        spreadMethod: .reflect)
    let widths = [StrokeWidthPoint(t: 0, widthLeft: 1, widthRight: 2),
                  StrokeWidthPoint(t: 1, widthLeft: 3, widthRight: 4)]
    let points: [(Double, Double)] = [(0, 0), (1, 1), (2, 0)]
    return [
        .layer(Layer(name: "a name", children: [kid], opacity: 0.5, transform: turn, locked: true,
                     visibility: .outline, blendMode: .multiply, isolatedBlending: true,
                     knockoutGroup: true, mask: mask, id: "an id", color: "#4a90d9", prints: false)),
        .group(Group(children: [kid], opacity: 0.5, transform: turn, locked: true, visibility: .outline,
                     blendMode: .multiply, isolatedBlending: true, knockoutGroup: true, mask: mask,
                     name: "a name", id: "an id")),
        .line(Line(x1: 1, y1: 2, x2: 3, y2: 4, stroke: stroke, widthPoints: widths, opacity: 0.5,
                   transform: turn, locked: true, visibility: .outline, blendMode: .multiply, mask: mask,
                   strokeGradient: ramp, name: "a name", id: "an id")),
        .rect(Rect(x: 1, y: 2, width: 30, height: 40, rx: 5, ry: 6, fill: fill, stroke: stroke,
                   opacity: 0.5, transform: turn, locked: true, visibility: .outline,
                   blendMode: .multiply, mask: mask, fillGradient: ramp, strokeGradient: ramp,
                   name: "a name", id: "an id")),
        .ellipse(Ellipse(cx: 7, cy: 8, rx: 5, ry: 6, fill: fill, stroke: stroke, opacity: 0.5,
                         transform: turn, locked: true, visibility: .outline, blendMode: .multiply,
                         mask: mask, fillGradient: ramp, strokeGradient: ramp, name: "a name", id: "an id")),
        .polyline(Polyline(points: points, fill: fill, stroke: stroke, opacity: 0.5, transform: turn,
                           locked: true, visibility: .outline, blendMode: .multiply, mask: mask,
                           fillGradient: ramp, strokeGradient: ramp, name: "a name", id: "an id")),
        .polygon(Polygon(points: points, fill: fill, stroke: stroke, opacity: 0.5, transform: turn,
                         locked: true, visibility: .outline, blendMode: .multiply, mask: mask,
                         fillGradient: ramp, strokeGradient: ramp, name: "a name", id: "an id")),
        .path(Path(d: commands, fill: fill, stroke: stroke, widthPoints: widths, opacity: 0.5,
                   transform: turn, locked: true, visibility: .outline, blendMode: .multiply, mask: mask,
                   fillGradient: ramp, strokeGradient: ramp, strokeBrush: "basic/calligraphic_5",
                   strokeBrushOverrides: "{\"angle\":30}", toolOrigin: "blob_brush",
                   name: "a name", id: "an id", fillRule: .evenodd)),
        .text(Text(x: 1, y: 2, tspans: [saturatedTspan()], fontFamily: "Arial", fontSize: 12,
                   fontWeight: "bold", fontStyle: "italic", textDecoration: "underline",
                   textTransform: "uppercase", fontVariant: "small-caps", baselineShift: "super",
                   lineHeight: "14.4pt", letterSpacing: "0.2em", xmlLang: "fr", aaMode: "Sharp",
                   rotate: "15", horizontalScale: "150", verticalScale: "80", kerning: "0.025em",
                   textAnchor: "middle", width: 30, height: 40, fill: fill, stroke: stroke,
                   opacity: 0.5, transform: turn, locked: true, visibility: .outline,
                   blendMode: .multiply, mask: mask, name: "a name", id: "an id")),
        .textPath(TextPath(d: commands, tspans: [saturatedTspan()], startOffset: 9, fontFamily: "Arial",
                           fontSize: 12, fontWeight: "bold", fontStyle: "italic",
                           textDecoration: "underline", textTransform: "uppercase",
                           fontVariant: "small-caps", baselineShift: "super", lineHeight: "14.4pt",
                           letterSpacing: "0.2em", xmlLang: "fr", aaMode: "Sharp", rotate: "15",
                           horizontalScale: "150", verticalScale: "80", kerning: "0.025em",
                           textAnchor: "middle", fill: fill, stroke: stroke, opacity: 0.5, transform: turn, locked: true,
                           visibility: .outline, blendMode: .multiply, mask: mask, name: "a name",
                           id: "an id")),
        .live(.compoundShape(CompoundShape(
            operation: .exclude, operands: [kid], name: "a name", id: "an id", fill: fill, stroke: stroke,
            opacity: 0.5, transform: turn, locked: true, visibility: .outline, blendMode: .multiply,
            mask: mask))),
        .live(.reference(ReferenceElem(
            target: ElementRef("kid"), name: "a name", id: "an id", transform: turn,
            instanceTransform: turn, fill: fill, stroke: stroke, opacity: 0.5, locked: true,
            visibility: .outline, blendMode: .multiply, mask: mask))),
        .live(.recorded(RecordedElem(
            ops: [PrimitiveOp(op: "copy", params: ["dx": 1], targets: ["kid"])], inputs: [ElementRef("kid")],
            name: "a name", fill: fill, stroke: stroke, id: "an id", transform: turn, opacity: 0.5,
            locked: true, visibility: .outline, blendMode: .multiply, mask: mask))),
        .live(.generated(GeneratedElem(
            conceptId: "spiral", params: ["turns": 3], name: "a name", fill: fill,
            stroke: stroke, id: "an id", transform: turn, opacity: 0.5, locked: true, visibility: .outline,
            blendMode: .multiply, mask: mask))),
        .live(.transformed(TransformedElem(
            child: kid, matrix: turn, scaleStrokes: true, name: "a name", id: "an id", transform: turn,
            opacity: 0.5, locked: true, visibility: .outline, blendMode: .multiply, mask: mask))),
    ]
}

/// The same kinds, in the same order, saying no more than they must.
private func plainElements() -> [Element] {
    let none = Element.group(Group(children: []))
    return [
        .layer(Layer(name: nil, children: [])), .group(Group(children: [])),
        .line(Line(x1: 0, y1: 0, x2: 0, y2: 0)), .rect(Rect(x: 0, y: 0, width: 0, height: 0)),
        .ellipse(Ellipse(cx: 0, cy: 0, rx: 0, ry: 0)), .polyline(Polyline(points: [])),
        .polygon(Polygon(points: [])), .path(Path(d: [], fillRule: .nonzero)), .text(Text(x: 0, y: 0, tspans: [])),
        .textPath(TextPath(d: [], tspans: [])),
        .live(.compoundShape(CompoundShape(operation: .union, operands: [], name: nil))),
        .live(.reference(ReferenceElem(target: ElementRef(""), name: nil))),
        .live(.recorded(RecordedElem(ops: [], inputs: [], name: nil))),
        .live(.generated(GeneratedElem(conceptId: "", params: [:], name: nil))),
        .live(.transformed(TransformedElem(child: none, matrix: Transform(), scaleStrokes: false))),
    ]
}

/// The struct inside an element, its kind, and each of its fields as text.
private func fields(_ elem: Element) -> (kind: String, values: [String: String]) {
    var value: Any = elem
    while Mirror(reflecting: value).displayStyle == .enum, let inner = Mirror(reflecting: value).children.first {
        value = inner.value
    }
    let mirror = Mirror(reflecting: value)
    return ("\(mirror.subjectType)", Dictionary(uniqueKeysWithValues: mirror.children.map {
        ($0.label ?? "?", String(reflecting: $0.value))
    }))
}

private func reopened(_ elem: Element) throws -> Element {
    if case .layer(let l) = elem {
        return .layer(try binaryToDocument(documentToBinary(Document(layers: [l], selectedLayer: 0))).layers[0])
    }
    let doc = Document(layers: [Layer(children: [elem])], selectedLayer: 0)
    return try binaryToDocument(documentToBinary(doc)).layers[0].children[0]
}

@Test func everyFieldOfEveryElementComesBack() throws {
    var lost: [String] = []
    for worn in wornElements() {
        let (was, back) = (fields(worn), fields(try reopened(worn)))
        #expect(was.kind == back.kind)
        lost += was.values.filter { back.values[$0.key] != $0.value }.map { "\(was.kind).\($0.key)" }
    }
    #expect(lost.sorted() == [], "a saved session loses these")
}

/// The question above has no answer where a value asked with IS the default.
@Test func theValuesAskedWithAreNoDefaults() {
    let (worn, plain) = (wornElements(), plainElements())
    #expect(worn.map { fields($0).kind } == plain.map { fields($0).kind })
    #expect(Set(worn.map { fields($0).kind }).count == 15)
    for (w, p) in zip(worn, plain) {
        let (w, p) = (fields(w), fields(p))
        #expect(w.values.count > 5, "\(w.kind): \(w.values.keys)")
        for (name, value) in w.values where p.values[name] == value {
            Issue.record("\(w.kind).\(name) is asked with its default")
        }
    }
}

/// The two kinds that have the settings slot.
private func texts(tracking: String, kerning: String) -> [Element] {
    [.text(Text(x: 1, y: 2, content: "hi", letterSpacing: tracking, kerning: kerning)),
     .textPath(TextPath(d: commands, content: "hi", letterSpacing: tracking, kerning: kerning))]
}

@Test func textSettingsHaveASlotOnlyWhenOneSaysSomething() {
    #expect(texts(tracking: "", kerning: "").map(packedElementSlotCount) == [25, 23])
    #expect(texts(tracking: "", kerning: "0.1em").map(packedElementSlotCount) == [26, 24])
}

/// MessagePack's short string and short array, as the writer writes them.
private func packed(_ word: String) -> [UInt8] { [0xa0 | UInt8(word.utf8.count)] + Array(word.utf8) }
private func packed(_ words: [[UInt8]]) -> [UInt8] { [0x90 | UInt8(words.count)] + words.joined() }

@Test func textSettingsThatAreNoWordsReadAsNone() throws {
    let said = ["", "", "", "", "0.2em", "", "", "", "", "", "0.1em", ""].map(packed)
    for (n, spaced) in texts(tracking: "0.2em", kerning: "0.1em").enumerated() {
        let doc = Document(layers: [Layer(children: [spaced])], selectedLayer: 0)
        let blob = Data(documentToBinary(doc, compress: false))
        // Both Text and TextPath carry all twelve settings (ending with textAnchor).
        let slot = Data(packed(said))
        let found = try #require(blob.range(of: slot), "the settings are not in the bytes")
        #expect(blob.range(of: slot, in: found.upperBound..<blob.endIndex) == nil)
        func read(_ bytes: [UInt8], in blob: Data = blob) throws -> Element {
            var b = blob
            b.replaceSubrange(found, with: bytes)
            return try binaryToDocument(b).layers[0].children[0]
        }
        func with(_ tracking: String, _ kerning: String) -> Element { texts(tracking: tracking, kerning: kerning)[n] }
        #expect(try read(Array(slot)) == spaced)
        // A session saved before the slot, one slot shorter, opens as it did.
        let count = n == 0 ? 26 : 24
        let header = try #require(blob.range(of: Data([0xdc, 0, UInt8(count)])), "the text's own array")
        var older = blob
        older[header.upperBound - 1] = UInt8(count - 1)
        #expect(try read([], in: older) == with("", ""))
        // nil, 5, a word, no words, twelve nils, twelve numbers.
        for bad in [[0xc0], [5], packed("0.2em"), [0x90], [0x9c] + Array(repeating: 0xc0, count: 12),
                    [0x9c] + Array(repeating: 1, count: 12)] as [[UInt8]] {
            #expect(try read(bad) == with("", ""), "\(bad)")
        }
        // Each is read by itself: a short array, or one bad word in it.
        #expect(try read(packed(Array(said[..<5]))) == with("0.2em", ""))
        var oneBad = said
        oneBad[4] = [7]
        #expect(try read(packed(oneBad)) == with("", "0.1em"))
        // A longer one, from a later release, gives what this one knows.
        #expect(try read(packed(said + [packed("more"), packed("x")])) == spaced)
    }
}

/// A reload keeps the order in which elements were chosen. Rust
/// `binary_keeps_the_order_of_the_selection`.
@Test func binaryKeepsTheOrderOfTheSelection() throws {
    let rect = Element.rect(Rect(x: 0, y: 0, width: 9, height: 9))
    let doc = Document(
        layers: [Layer(children: [rect, rect, rect])], selectedLayer: 0,
        selection: [.all([0, 2]), .partial([0, 0], [3, 1]), .all([0, 1])])
    let back = try binaryToDocument(documentToBinary(doc))
    #expect(back.selection == doc.selection)
    #expect(back.selection.map(\.path) == [[0, 2], [0, 0], [0, 1]])
}
