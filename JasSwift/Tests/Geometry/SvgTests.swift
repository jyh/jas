import CoreGraphics
import Foundation
import Testing
@testable import JasLib

@Test func svgEmptyDocument() {
    let doc = Document(layers: [Layer(children: [])])
    let svg = documentToSvg(doc)
    #expect(svg.contains("<?xml version=\"1.0\""))
    #expect(svg.contains("<svg xmlns="))
    #expect(svg.contains("</svg>"))
}

@Test func svgLineCoordinatesConverted() {
    let doc = Document(layers: [Layer(children: [
        .line(Line(x1: 0, y1: 0, x2: 72, y2: 36,
                      stroke: Stroke(color: Color(r: 0, g: 0, b: 0))))
    ])])
    let svg = documentToSvg(doc)
    // 72pt -> 96px, 36pt -> 48px
    #expect(svg.contains("x2=\"96\""))
    #expect(svg.contains("y2=\"48\""))
}

@Test func svgRectFillStroke() {
    let doc = Document(layers: [Layer(children: [
        .rect(Rect(x: 0, y: 0, width: 72, height: 72,
                      fill: Fill(color: Color(r: 1, g: 0, b: 0)),
                      stroke: Stroke(color: Color(r: 0, g: 0, b: 0))))
    ])])
    let svg = documentToSvg(doc)
    #expect(svg.contains("<rect"))
    #expect(svg.contains("fill=\"rgb(255,0,0)\""))
    #expect(svg.contains("stroke=\"rgb(0,0,0)\""))
    #expect(svg.contains("width=\"96\""))
}

/// Unique-id invariant on import (REFERENCE_GRAPH.md §2.5): two rects both
/// carry id="dup" in the source SVG. After dedupe the first (pre-order)
/// rect keeps the id and the second has its id cleared to nil.
@Test func svgDedupeImportIds() {
    let svg = """
    <?xml version="1.0" encoding="UTF-8"?>
    <svg xmlns="http://www.w3.org/2000/svg" \
    xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" \
    viewBox="0 0 192 96" width="192" height="96">
      <g inkscape:groupmode="layer" inkscape:label="Layer 1">
        <rect x="0" y="0" width="96" height="96" fill="rgb(255,0,0)" stroke="none" id="dup"/>
        <rect x="96" y="0" width="96" height="96" fill="rgb(0,0,255)" stroke="none" id="dup"/>
      </g>
    </svg>
    """
    let doc = svgToDocument(svg)
    let children = doc.layers[0].children
    #expect(children.count == 2)
    #expect(children[0].id == "dup")
    #expect(children[1].id == nil)
}

@Test func svgRectRounded() {
    let doc = Document(layers: [Layer(children: [
        .rect(Rect(x: 0, y: 0, width: 72, height: 72, rx: 6, ry: 6))
    ])])
    let svg = documentToSvg(doc)
    #expect(svg.contains("rx=\"8\""))
    #expect(svg.contains("ry=\"8\""))
}

@Test func svgCircle() {
    let doc = Document(layers: [Layer(children: [
        .ellipse(Ellipse(cx: 36, cy: 36, rx: 18, ry: 18,
                          fill: Fill(color: Color(r: 0, g: 0, b: 1))))
    ])])
    let svg = documentToSvg(doc)
    #expect(svg.contains("cx=\"48\""))
    #expect(svg.contains("r=\"24\""))
    #expect(svg.contains("fill=\"rgb(0,0,255)\""))
}

@Test func svgEllipse() {
    let doc = Document(layers: [Layer(children: [
        .ellipse(Ellipse(cx: 36, cy: 36, rx: 24, ry: 12))
    ])])
    let svg = documentToSvg(doc)
    #expect(svg.contains("<ellipse"))
    #expect(svg.contains("rx=\"32\""))
    #expect(svg.contains("ry=\"16\""))
}

@Test func svgPolygon() {
    let doc = Document(layers: [Layer(children: [
        .polygon(Polygon(points: [(0, 0), (72, 0), (36, 72)],
                            stroke: Stroke(color: Color(r: 0, g: 0, b: 0))))
    ])])
    let svg = documentToSvg(doc)
    #expect(svg.contains("<polygon"))
    #expect(svg.contains("0,0 96,0 48,96"))
}

@Test func svgPolyline() {
    let doc = Document(layers: [Layer(children: [
        .polyline(Polyline(points: [(0, 0), (36, 72)],
                              stroke: Stroke(color: Color(r: 0, g: 0, b: 0))))
    ])])
    let svg = documentToSvg(doc)
    #expect(svg.contains("<polyline"))
    #expect(svg.contains("0,0 48,96"))
}

@Test func svgPath() {
    let doc = Document(layers: [Layer(children: [
        .path(Path(d: [.moveTo(0, 0), .lineTo(72, 72), .closePath],
                      stroke: Stroke(color: Color(r: 0, g: 0, b: 0)), fillRule: .nonzero))
    ])])
    let svg = documentToSvg(doc)
    #expect(svg.contains("<path"))
    #expect(svg.contains("M0,0"))
    #expect(svg.contains("L96,96"))
    #expect(svg.contains("Z"))
}

@Test func svgPathCurveCommands() {
    let doc = Document(layers: [Layer(children: [
        .path(Path(d: [
            .moveTo(0, 0),
            .curveTo(x1: 0, y1: 36, x2: 36, y2: 72, x: 72, y: 72),
            .smoothCurveTo(x2: 108, y2: 72, x: 144, y: 0),
            .quadTo(x1: 36, y1: 36, x: 72, y: 0),
            .smoothQuadTo(144, 0),
            .arcTo(rx: 36, ry: 36, rotation: 0, largeArc: true, sweep: false, x: 72, y: 72),
        ], stroke: Stroke(color: Color(r: 0, g: 0, b: 0)), fillRule: .nonzero))
    ])])
    let svg = documentToSvg(doc)
    #expect(svg.contains("C0,48 48,96 96,96"))
    #expect(svg.contains("S144,96 192,0"))
    #expect(svg.contains("Q48,48 96,0"))
    #expect(svg.contains("T192,0"))
    #expect(svg.contains("A48,48 0 1,0 96,96"))
}

@Test func svgText() {
    let doc = Document(layers: [Layer(children: [
        .text(Text(x: 10, y: 20, content: "Hello", fontFamily: "Arial",
                      fontSize: 12, fill: Fill(color: Color(r: 0, g: 0, b: 0))))
    ])])
    let svg = documentToSvg(doc)
    #expect(svg.contains("<text"))
    #expect(svg.contains("font-family=\"Arial\""))
    #expect(svg.contains(">Hello</text>"))
}

@Test func svgTextEscaping() {
    let doc = Document(layers: [Layer(children: [
        .text(Text(x: 0, y: 0, content: "<b>&</b>"))
    ])])
    let svg = documentToSvg(doc)
    #expect(svg.contains("&lt;b&gt;&amp;&lt;/b&gt;"))
}

@Test func svgNoFill() {
    let doc = Document(layers: [Layer(children: [
        .rect(Rect(x: 0, y: 0, width: 72, height: 72,
                      stroke: Stroke(color: Color(r: 0, g: 0, b: 0))))
    ])])
    let svg = documentToSvg(doc)
    #expect(svg.contains("fill=\"none\""))
}

@Test func svgNoStroke() {
    let doc = Document(layers: [Layer(children: [
        .rect(Rect(x: 0, y: 0, width: 72, height: 72,
                      fill: Fill(color: Color(r: 1, g: 1, b: 1))))
    ])])
    let svg = documentToSvg(doc)
    #expect(svg.contains("stroke=\"none\""))
}

@Test func svgOpacity() {
    let doc = Document(layers: [Layer(children: [
        .rect(Rect(x: 0, y: 0, width: 72, height: 72, opacity: 0.5))
    ])])
    let svg = documentToSvg(doc)
    #expect(svg.contains("opacity=\"0.5\""))
}

@Test func svgFullOpacityOmitted() {
    let doc = Document(layers: [Layer(children: [
        .rect(Rect(x: 0, y: 0, width: 72, height: 72, opacity: 1.0))
    ])])
    let svg = documentToSvg(doc)
    #expect(!svg.contains("opacity="))
}

@Test func svgTransform() {
    let doc = Document(layers: [Layer(children: [
        .rect(Rect(x: 0, y: 0, width: 72, height: 72,
                      transform: Transform(e: 36, f: 18)))
    ])])
    let svg = documentToSvg(doc)
    // translate(36pt, 18pt) -> e=48px, f=24px. The four MULTIPLIERS ride the
    // matrix-entry spelling rule (R2) and so always carry a decimal point;
    // e/f are POSITIONS and stay on the 4dp `fmt`. See `fmtMatrixEntry`.
    #expect(svg.contains("transform=\"matrix(1.0,0.0,0.0,1.0,48,24)\""))
}

@Test func svgStrokeLinecapLinejoin() {
    let doc = Document(layers: [Layer(children: [
        .line(Line(x1: 0, y1: 0, x2: 72, y2: 72,
                      stroke: Stroke(color: Color(r: 0, g: 0, b: 0),
                                        linecap: .round, linejoin: .bevel)))
    ])])
    let svg = documentToSvg(doc)
    #expect(svg.contains("stroke-linecap=\"round\""))
    #expect(svg.contains("stroke-linejoin=\"bevel\""))
}

@Test func svgColorAlpha() {
    let doc = Document(layers: [Layer(children: [
        .rect(Rect(x: 0, y: 0, width: 72, height: 72,
                      fill: Fill(color: Color(r: 1, g: 0, b: 0, a: 0.5))))
    ])])
    let svg = documentToSvg(doc)
    #expect(svg.contains("rgba(255,0,0,0.5)"))
}

@Test func svgLayerName() {
    let doc = Document(layers: [
        Layer(name: "Background", children: [
            .rect(Rect(x: 0, y: 0, width: 72, height: 72))
        ])
    ])
    let svg = documentToSvg(doc)
    #expect(svg.contains("inkscape:label=\"Background\""))
}

@Test func svgMultipleLayers() {
    let doc = Document(layers: [
        Layer(name: "L1", children: [
            .line(Line(x1: 0, y1: 0, x2: 72, y2: 72,
                          stroke: Stroke(color: Color(r: 0, g: 0, b: 0))))
        ]),
        Layer(name: "L2", children: [
            .ellipse(Ellipse(cx: 36, cy: 36, rx: 18, ry: 18))
        ]),
    ])
    let svg = documentToSvg(doc)
    #expect(svg.contains("inkscape:label=\"L1\""))
    #expect(svg.contains("inkscape:label=\"L2\""))
}

@Test func svgViewBox() {
    let doc = Document(layers: [Layer(children: [
        .rect(Rect(x: 10, y: 20, width: 72, height: 36))
    ])])
    let svg = documentToSvg(doc)
    // bounds (10,20,72,36) in pt -> px
    #expect(svg.contains("viewBox=\"13.3333 26.6667 96 48\""))
}

// MARK: - SVG Import Tests

private func roundtrip(_ doc: Document) -> Document {
    let svg = documentToSvg(doc)
    return svgToDocument(svg)
}

@Test func svgImportEmpty() {
    let doc = Document(layers: [Layer(children: [])])
    let doc2 = roundtrip(doc)
    #expect(doc2.layers.count == 1)
}

@Test func svgImportLine() {
    let doc = Document(layers: [Layer(children: [
        .line(Line(x1: 0, y1: 0, x2: 72, y2: 36,
                      stroke: Stroke(color: Color(r: 0, g: 0, b: 0))))
    ])])
    let doc2 = roundtrip(doc)
    if case .line(let v) = doc2.layers[0].children[0] {
        #expect(abs(v.x2 - 72) < 0.1)
        #expect(abs(v.y2 - 36) < 0.1)
    } else {
        Issue.record("Expected line")
    }
}

@Test func svgImportRect() {
    let doc = Document(layers: [Layer(children: [
        .rect(Rect(x: 10, y: 20, width: 72, height: 36,
                      fill: Fill(color: Color(r: 1, g: 0, b: 0)),
                      stroke: Stroke(color: Color(r: 0, g: 0, b: 0))))
    ])])
    let doc2 = roundtrip(doc)
    if case .rect(let v) = doc2.layers[0].children[0] {
        #expect(abs(v.width - 72) < 0.1)
        #expect(v.fill != nil)
        #expect(abs(v.fill!.color.toRgba().0 - 1.0) < 0.1)
    } else {
        Issue.record("Expected rect")
    }
}

@Test func svgImportCircle() {
    let doc = Document(layers: [Layer(children: [
        .ellipse(Ellipse(cx: 36, cy: 36, rx: 18, ry: 18,
                          fill: Fill(color: Color(r: 0, g: 0, b: 1))))
    ])])
    let doc2 = roundtrip(doc)
    if case .ellipse(let v) = doc2.layers[0].children[0] {
        #expect(abs(v.rx - 18) < 0.1)
    } else {
        Issue.record("Expected a round ellipse")
    }
}

@Test func svgImportPolygon() {
    let doc = Document(layers: [Layer(children: [
        .polygon(Polygon(points: [(0, 0), (72, 0), (36, 72)],
                            stroke: Stroke(color: Color(r: 0, g: 0, b: 0))))
    ])])
    let doc2 = roundtrip(doc)
    if case .polygon(let v) = doc2.layers[0].children[0] {
        #expect(v.points.count == 3)
        #expect(abs(v.points[1].0 - 72) < 0.1)
    } else {
        Issue.record("Expected polygon")
    }
}

@Test func svgImportPath() {
    let doc = Document(layers: [Layer(children: [
        .path(Path(d: [.moveTo(0, 0), .lineTo(72, 72), .closePath],
                      stroke: Stroke(color: Color(r: 0, g: 0, b: 0)), fillRule: .nonzero))
    ])])
    let doc2 = roundtrip(doc)
    if case .path(let v) = doc2.layers[0].children[0] {
        #expect(v.d.count == 3)
        if case .lineTo(let x, let y) = v.d[1] {
            #expect(abs(x - 72) < 0.1)
            #expect(abs(y - 72) < 0.1)
        } else {
            Issue.record("Expected lineTo")
        }
    } else {
        Issue.record("Expected path")
    }
}

@Test func svgImportText() {
    let doc = Document(layers: [Layer(children: [
        .text(Text(x: 10, y: 20, content: "Hello", fontFamily: "Arial",
                      fontSize: 12, fill: Fill(color: Color(r: 0, g: 0, b: 0))))
    ])])
    let doc2 = roundtrip(doc)
    if case .text(let v) = doc2.layers[0].children[0] {
        #expect(v.content == "Hello")
        #expect(v.fontFamily == "Arial")
    } else {
        Issue.record("Expected text")
    }
}

@Test func svgFlatTextHasNoTspanWrapper() {
    // A Text with a single no-override tspan should round-trip as
    // flat SVG — no <tspan> wrapper, no xml:space="preserve".
    let doc = Document(layers: [Layer(children: [
        .text(Text(x: 0, y: 0, content: "Hello"))
    ])])
    let svg = documentToSvg(doc)
    #expect(!svg.contains("<tspan"))
    #expect(!svg.contains("xml:space"))
    #expect(svg.contains(">Hello</text>"))
}

@Test func svgMultiTspanTextEmitsTspanChildren() {
    // Two tspans with distinct overrides round-trip as <tspan>
    // children + xml:space="preserve" on the parent <text>.
    let tspans = [
        Tspan(id: 0, content: "Hello "),
        Tspan(id: 1, content: "world", fontWeight: "bold"),
    ]
    let doc = Document(layers: [Layer(children: [
        .text(Text(x: 0, y: 0, tspans: tspans))
    ])])
    let svg = documentToSvg(doc)
    #expect(svg.contains("xml:space=\"preserve\""))
    #expect(svg.contains("<tspan>Hello </tspan>"))
    #expect(svg.contains("<tspan font-weight=\"bold\">world</tspan>"))
}

@Test func svgJasRoleEmittedOnTspan() {
    // A wrapper Tspan with jasRole="paragraph" emits jas:role="paragraph"
    // on the <tspan> element, under the declared xmlns:jas (2026-10-15; it
    // was `urn:jas:1:role`, which XMLDocument refuses). The full round trip
    // is `svgParagraphWrapperRoundTripsThroughTheReader`.
    let tspans = [
        Tspan(id: 0, content: "", jasRole: "paragraph"),
        Tspan(id: 1, content: "hello"),
    ]
    let doc = Document(layers: [Layer(children: [
        .text(Text(x: 0, y: 0, tspans: tspans))
    ])])
    let svg = documentToSvg(doc)
    #expect(svg.contains(" jas:role=\"paragraph\""),
            "expected jas:role in serialised SVG, got: \(svg)")
    #expect(svg.contains("xmlns:jas=\"urn:jas:1\""), "the prefix is declared")
    #expect(svg.contains(">hello</tspan>"))
}

/// A paragraph wrapper's `jas:` attributes survive a FULL round trip through
/// the reader. Until 2026-10-15 the writer emitted `urn:jas:1:role`, an
/// undeclared prefix, XMLDocument refused the whole file, and the reader
/// returned an EMPTY document: a saved file with a paragraph opened blank.
@Test func svgParagraphWrapperRoundTripsThroughTheReader() {
    let tspans = [
        Tspan(id: 0, content: "", jasRole: "paragraph", jasWordSpacingMin: 70, jasAutoLeading: 110),
        Tspan(id: 1, content: "hello"),
    ]
    let doc2 = roundtrip(Document(layers: [Layer(children: [
        .text(Text(x: 0, y: 0, tspans: tspans))
    ])]))
    guard let first = doc2.layers.first?.children.first, case .text(let t) = first else {
        Issue.record("the round trip lost the text element"); return
    }
    #expect(t.tspans.count == 2)
    #expect(t.tspans[0].jasRole == "paragraph")
    #expect(t.tspans[0].jasWordSpacingMin == 70)
    #expect(t.tspans[0].jasAutoLeading == 110)
    #expect(t.tspans[1].content == "hello")
}

/// A file written before 2026-10-15 spells the attributes `urn:jas:1:<name>`.
/// It must still open, with its values: old files are the user's documents.
@Test func svgReaderAcceptsTheOldUrnSpelling() {
    let svg = """
    <?xml version="1.0" encoding="UTF-8"?>
    <svg xmlns="http://www.w3.org/2000/svg" xmlns:jas="urn:jas:1" width="100" height="100">
      <g><text x="0" y="20" font-size="16"><tspan urn:jas:1:role="paragraph" urn:jas:1:word-spacing-min="70"></tspan><tspan>hello</tspan></text></g>
    </svg>
    """
    let doc = svgToDocument(svg)
    guard let first = doc.layers.first?.children.first, case .text(let t) = first else {
        Issue.record("an old-spelling file opened empty"); return
    }
    #expect(t.tspans[0].jasRole == "paragraph")
    #expect(t.tspans[0].jasWordSpacingMin == 70)
}

@Test func svgTspanRoundTripPreservesOverrides() {
    // Round-trip a two-tspan text through SVG and back: content,
    // override attributes, and tspan count are preserved.
    let tspans = [
        Tspan(id: 0, content: "A"),
        Tspan(id: 1, content: "B", fontFamily: "Courier", fontWeight: "bold",
              textDecoration: ["line-through", "underline"]),
    ]
    let doc = Document(layers: [Layer(children: [
        .text(Text(x: 0, y: 0, tspans: tspans))
    ])])
    let doc2 = roundtrip(doc)
    guard case .text(let t) = doc2.layers[0].children[0] else {
        Issue.record("expected text"); return
    }
    #expect(t.tspans.count == 2)
    #expect(t.tspans[0].content == "A")
    #expect(t.tspans[0].hasNoOverrides)
    #expect(t.tspans[1].content == "B")
    #expect(t.tspans[1].fontFamily == "Courier")
    #expect(t.tspans[1].fontWeight == "bold")
    #expect(t.tspans[1].textDecoration == ["line-through", "underline"])
}

@Test func svgTextPathTspanRoundTrip() {
    let tspans = [
        Tspan(id: 0, content: "foo "),
        Tspan(id: 1, content: "bar", fontStyle: "italic"),
    ]
    let doc = Document(layers: [Layer(children: [
        .textPath(TextPath(d: [.moveTo(0, 0), .lineTo(100, 0)],
                               tspans: tspans))
    ])])
    let svg = documentToSvg(doc)
    #expect(svg.contains("<tspan>foo </tspan>"))
    #expect(svg.contains("<tspan font-style=\"italic\">bar</tspan>"))
    let doc2 = roundtrip(doc)
    guard case .textPath(let tp) = doc2.layers[0].children[0] else {
        Issue.record("expected text path"); return
    }
    #expect(tp.tspans.count == 2)
    #expect(tp.tspans[1].fontStyle == "italic")
}

@Test func svgRoundTripTextYPreservesTop() {
    // Internally `Text.y` is the top of the layout box. Round-tripping
    // through SVG (where `y` is the baseline) must put us back at the
    // same top-of-box position.
    let doc = Document(layers: [Layer(children: [
        .text(Text(x: 10, y: 20, content: "Hi", fontFamily: "Arial",
                      fontSize: 16, fill: Fill(color: Color(r: 0, g: 0, b: 0))))
    ])])
    let doc2 = roundtrip(doc)
    if case .text(let v) = doc2.layers[0].children[0] {
        #expect(abs(v.y - 20.0) < 1e-3)
        #expect(abs(v.x - 10.0) < 1e-3)
    } else {
        Issue.record("Expected text")
    }
}

@Test func svgImportOpacity() {
    let doc = Document(layers: [Layer(children: [
        .rect(Rect(x: 0, y: 0, width: 72, height: 72, opacity: 0.5))
    ])])
    let doc2 = roundtrip(doc)
    if case .rect(let v) = doc2.layers[0].children[0] {
        #expect(abs(v.opacity - 0.5) < 0.1)
    } else {
        Issue.record("Expected rect")
    }
}

@Test func svgImportTransform() {
    let doc = Document(layers: [Layer(children: [
        .rect(Rect(x: 0, y: 0, width: 72, height: 72,
                      transform: Transform(e: 36, f: 18)))
    ])])
    let doc2 = roundtrip(doc)
    if case .rect(let v) = doc2.layers[0].children[0] {
        #expect(v.transform != nil)
        #expect(abs(v.transform!.e - 36) < 0.1)
        #expect(abs(v.transform!.f - 18) < 0.1)
    } else {
        Issue.record("Expected rect")
    }
}

@Test func svgImportLayerName() {
    let doc = Document(layers: [
        Layer(name: "Background", children: [
            .rect(Rect(x: 0, y: 0, width: 72, height: 72))
        ])
    ])
    let doc2 = roundtrip(doc)
    #expect(doc2.layers[0].name == "Background")
}

@Test func svgImportMultipleLayers() {
    let doc = Document(layers: [
        Layer(name: "L1", children: [
            .line(Line(x1: 0, y1: 0, x2: 72, y2: 72,
                          stroke: Stroke(color: Color(r: 0, g: 0, b: 0))))
        ]),
        Layer(name: "L2", children: [
            .ellipse(Ellipse(cx: 36, cy: 36, rx: 18, ry: 18))
        ]),
    ])
    let doc2 = roundtrip(doc)
    #expect(doc2.layers.count == 2)
    #expect(doc2.layers[0].name == "L1")
    #expect(doc2.layers[1].name == "L2")
}

// MARK: - Stable element id SVG round-trip (increment 2b)

@Test func svgElementIdWritten() {
    // A leaf element with an id emits a standard SVG `id` attribute,
    // mirroring how the name emits inkscape:label.
    let doc = Document(layers: [Layer(children: [
        .rect(Rect(x: 0, y: 0, width: 72, height: 72, id: "shape-7"))
    ])])
    let svg = documentToSvg(doc)
    #expect(svg.contains("id=\"shape-7\""))
}

@Test func svgElementIdRoundTrip() {
    // An element's id survives a full document -> SVG -> document
    // round-trip, mirroring the existing name round-trip test.
    let doc = Document(layers: [Layer(children: [
        .rect(Rect(x: 0, y: 0, width: 72, height: 72, id: "rect-id-1")),
        .ellipse(Ellipse(cx: 36, cy: 36, rx: 18, ry: 18, id: "circ-id-2")),
    ])])
    let doc2 = roundtrip(doc)
    #expect(doc2.layers[0].children[0].id == "rect-id-1")
    #expect(doc2.layers[0].children[1].id == "circ-id-2")
}

@Test func svgGroupAndLayerIdRoundTrip() {
    // Container ids (Layer + nested Group) survive the round-trip too.
    let doc = Document(layers: [
        Layer(name: "L1", children: [
            .group(Group(children: [
                .rect(Rect(x: 0, y: 0, width: 10, height: 10))
            ], name: "G1", id: "group-id-9"))
        ], id: "layer-id-3")
    ])
    let doc2 = roundtrip(doc)
    #expect(doc2.layers[0].id == "layer-id-3")
    if case .group(let g) = doc2.layers[0].children[0] {
        #expect(g.id == "group-id-9")
    } else {
        Issue.record("Expected nested group")
    }
}

@Test func svgTextFamilyIdRoundTrip() {
    // The text family (Text/TextPath) hand-inlines its SVG attributes, so
    // its id needs the same round-trip guard as the shapes and containers.
    // This is precisely the element kind whose id the reference writer once
    // dropped, so every app pins it.
    let doc = Document(layers: [Layer(children: [
        .text(Text(x: 10, y: 20, content: "Hi", id: "text-id-1")),
        .textPath(TextPath(d: [.moveTo(0, 0), .lineTo(50, 0)],
                           content: "Hi", id: "textpath-id-1")),
    ])])
    let doc2 = roundtrip(doc)
    #expect(doc2.layers[0].children[0].id == "text-id-1")
    #expect(doc2.layers[0].children[1].id == "textpath-id-1")
}

@Test func svgIdlessOutputUnchanged() {
    // An element with no id must NOT emit any `id="..."` attribute on
    // its own tag, so id-less output stays byte-identical to before
    // this feature. The surviving inkscape:label name attribute proves
    // the writer ran. (We scope the check to the <rect> line so the
    // header's sodipodi:namedview id, if present, doesn't interfere.)
    let doc = Document(layers: [Layer(children: [
        .rect(Rect(x: 0, y: 0, width: 72, height: 72, name: "Box"))
    ])])
    let svg = documentToSvg(doc)
    let rectLine = svg.split(separator: "\n").first { $0.contains("<rect") }
    #expect(rectLine != nil)
    #expect(!(rectLine?.contains(" id=\"") ?? true))
    #expect(rectLine?.contains("inkscape:label=\"Box\"") ?? false)
    // Round-trip: an id-less element loads back with no id.
    let doc2 = roundtrip(doc)
    #expect(doc2.layers[0].children[0].id == nil)
}

@Test func svgImportColorAlpha() {
    let doc = Document(layers: [Layer(children: [
        .rect(Rect(x: 0, y: 0, width: 72, height: 72,
                      fill: Fill(color: Color(r: 1, g: 0, b: 0, a: 0.5))))
    ])])
    let doc2 = roundtrip(doc)
    if case .rect(let v) = doc2.layers[0].children[0] {
        #expect(v.fill != nil)
        // After roundtrip + normalization, alpha moves to fill.opacity
        #expect(abs(v.fill!.color.alpha - 1.0) < 0.01)
        #expect(abs(v.fill!.opacity - 0.5) < 0.1)
    } else {
        Issue.record("Expected rect")
    }
}

@Test func svgImportHexColor6() {
    let svg = """
    <svg xmlns="http://www.w3.org/2000/svg">\
    <g><rect x="0" y="0" width="96" height="96" fill="#ff8000"/></g></svg>
    """
    let doc = svgToDocument(svg)
    if case .rect(let v) = doc.layers[0].children[0] {
        #expect(v.fill != nil)
        #expect(abs(v.fill!.color.toRgba().0 - 1.0) < 0.01)
        #expect(abs(v.fill!.color.toRgba().1 - 128.0 / 255.0) < 0.01)
        #expect(abs(v.fill!.color.toRgba().2 - 0.0) < 0.01)
    } else {
        Issue.record("Expected rect")
    }
}

@Test func svgImportHexColor3() {
    let svg = """
    <svg xmlns="http://www.w3.org/2000/svg">\
    <g><rect x="0" y="0" width="96" height="96" fill="#f00"/></g></svg>
    """
    let doc = svgToDocument(svg)
    if case .rect(let v) = doc.layers[0].children[0] {
        #expect(v.fill != nil)
        #expect(abs(v.fill!.color.toRgba().0 - 1.0) < 0.01)
        #expect(abs(v.fill!.color.toRgba().1 - 0.0) < 0.01)
    } else {
        Issue.record("Expected rect")
    }
}

@Test func svgImportHexStroke() {
    let svg = """
    <svg xmlns="http://www.w3.org/2000/svg">\
    <g><line x1="0" y1="0" x2="96" y2="96" stroke="#0000ff" stroke-width="2"/></g></svg>
    """
    let doc = svgToDocument(svg)
    if case .line(let v) = doc.layers[0].children[0] {
        #expect(v.stroke != nil)
        #expect(abs(v.stroke!.color.toRgba().2 - 1.0) < 0.01)
    } else {
        Issue.record("Expected line")
    }
}

private func pt(_ px: Double) -> Double { px * 72.0 / 96.0 }

@Test func svgImportRelativePathCommands() {
    // m 10,20 l 30,0 l 0,40 z => absolute M(10,20) L(40,20) L(40,60) Z
    let svg = """
    <svg xmlns="http://www.w3.org/2000/svg">\
    <g><path d="m 10,20 l 30,0 l 0,40 z" stroke="rgb(0,0,0)" stroke-width="1"/></g></svg>
    """
    let doc = svgToDocument(svg)
    if case .path(let v) = doc.layers[0].children[0] {
        #expect(v.d.count == 4)
        if case .moveTo(let x, let y) = v.d[0] {
            #expect(abs(x - pt(10)) < 0.1)
            #expect(abs(y - pt(20)) < 0.1)
        } else { Issue.record("Expected moveTo") }
        if case .lineTo(let x, let y) = v.d[1] {
            #expect(abs(x - pt(40)) < 0.1)
            #expect(abs(y - pt(20)) < 0.1)
        } else { Issue.record("Expected lineTo") }
        if case .lineTo(let x, let y) = v.d[2] {
            #expect(abs(x - pt(40)) < 0.1)
            #expect(abs(y - pt(60)) < 0.1)
        } else { Issue.record("Expected lineTo") }
        if case .closePath = v.d[3] {} else { Issue.record("Expected closePath") }
    } else {
        Issue.record("Expected path")
    }
}

@Test func svgImportRelativeCurve() {
    let svg = """
    <svg xmlns="http://www.w3.org/2000/svg">\
    <g><path d="M 0,0 c 10,20 30,40 50,60" stroke="rgb(0,0,0)" stroke-width="1"/></g></svg>
    """
    let doc = svgToDocument(svg)
    if case .path(let v) = doc.layers[0].children[0] {
        if case .curveTo(let x1, let y1, _, _, let x, let y) = v.d[1] {
            #expect(abs(x1 - pt(10)) < 0.1)
            #expect(abs(y1 - pt(20)) < 0.1)
            #expect(abs(x - pt(50)) < 0.1)
            #expect(abs(y - pt(60)) < 0.1)
        } else { Issue.record("Expected curveTo") }
    } else {
        Issue.record("Expected path")
    }
}

@Test func svgImportHVCommands() {
    let svg = """
    <svg xmlns="http://www.w3.org/2000/svg">\
    <g><path d="M 10,10 H 50 V 80 h -20 v -30" stroke="rgb(0,0,0)" stroke-width="1"/></g></svg>
    """
    let doc = svgToDocument(svg)
    if case .path(let v) = doc.layers[0].children[0] {
        #expect(v.d.count == 5)
        // H 50 => LineTo(pt(50), pt(10))
        if case .lineTo(let x, let y) = v.d[1] {
            #expect(abs(x - pt(50)) < 0.1)
            #expect(abs(y - pt(10)) < 0.1)
        } else { Issue.record("Expected lineTo") }
        // V 80 => LineTo(pt(50), pt(80))
        if case .lineTo(let x, let y) = v.d[2] {
            #expect(abs(x - pt(50)) < 0.1)
            #expect(abs(y - pt(80)) < 0.1)
        } else { Issue.record("Expected lineTo") }
        // h -20 => LineTo(pt(30), pt(80))
        if case .lineTo(let x, let y) = v.d[3] {
            #expect(abs(x - pt(30)) < 0.1)
            #expect(abs(y - pt(80)) < 0.1)
        } else { Issue.record("Expected lineTo") }
        // v -30 => LineTo(pt(30), pt(50))
        if case .lineTo(let x, let y) = v.d[4] {
            #expect(abs(x - pt(30)) < 0.1)
            #expect(abs(y - pt(50)) < 0.1)
        } else { Issue.record("Expected lineTo") }
    } else {
        Issue.record("Expected path")
    }
}

// MARK: - An arc of the model comes back as the curves it is

@Test func svgRoundtripArcLargeSweep() {
    let layer = Layer(children: [
        .path(Path(d: [.moveTo(0, 0), .arcTo(rx: 36, ry: 36, rotation: 0, largeArc: true, sweep: true, x: 72, y: 0)],
                   stroke: Stroke(color: Color(r: 0, g: 0, b: 0)), fillRule: .nonzero))
    ])
    let doc = Document(layers: [layer])
    let svg = documentToSvg(doc)
    let doc2 = svgToDocument(svg)
    if case .path(let v) = doc2.layers[0].children[0] {
        // A half circle over the line between its ends, in two curves.
        guard v.d.count == 3 else { Issue.record("\(v.d)"); return }
        if case .curveTo(_, _, _, _, let x, let y) = v.d[1] {
            #expect(abs(x - 36) < 0.001)
            #expect(abs(y + 36) < 0.001)
        } else { Issue.record("Expected curveTo") }
        #expect(abs(v.d[2].endpoint!.0 - 72) < 0.001)
    } else { Issue.record("Expected path") }
}

@Test func svgRoundtripArcSmallNoSweep() {
    let layer = Layer(children: [
        .path(Path(d: [.moveTo(0, 0), .arcTo(rx: 36, ry: 18, rotation: 30, largeArc: false, sweep: false, x: 72, y: 36)],
                   stroke: Stroke(color: Color(r: 0, g: 0, b: 0)), fillRule: .nonzero))
    ])
    let doc = Document(layers: [layer])
    let svg = documentToSvg(doc)
    let doc2 = svgToDocument(svg)
    if case .path(let v) = doc2.layers[0].children[0] {
        // Its ends are too far apart for its size, so it is half a turn, under
        // the line between them.
        guard v.d.count == 3 else { Issue.record("\(v.d)"); return }
        if case .curveTo(_, _, _, _, _, let y) = v.d[1] { #expect(y > 18) } else { Issue.record("Expected curveTo") }
        #expect(v.d[2].endpoint! == (72, 36))
    } else { Issue.record("Expected path") }
}

// MARK: - Named color tests

@Test func svgImportNamedColorRed() {
    let svg = """
    <svg xmlns="http://www.w3.org/2000/svg"><g><rect x="0" y="0" width="96" height="96" fill="red"/></g></svg>
    """
    let doc = svgToDocument(svg)
    if case .rect(let v) = doc.layers[0].children[0] {
        #expect(abs(v.fill!.color.toRgba().0 - 1.0) < 0.01)
        #expect(abs(v.fill!.color.toRgba().1 - 0.0) < 0.01)
    } else { Issue.record("Expected rect") }
}

@Test func svgImportNamedColorSteelblue() {
    let svg = """
    <svg xmlns="http://www.w3.org/2000/svg"><g><rect x="0" y="0" width="96" height="96" fill="steelblue"/></g></svg>
    """
    let doc = svgToDocument(svg)
    if case .rect(let v) = doc.layers[0].children[0] {
        #expect(abs(v.fill!.color.toRgba().0 - 70.0/255.0) < 0.01)
        #expect(abs(v.fill!.color.toRgba().1 - 130.0/255.0) < 0.01)
        #expect(abs(v.fill!.color.toRgba().2 - 180.0/255.0) < 0.01)
    } else { Issue.record("Expected rect") }
}

// MARK: - Hex color parsing (4-digit and 8-digit)

@Test func parseColor4DigitHex() {
    let svg = """
    <svg xmlns="http://www.w3.org/2000/svg"><rect x="0" y="0" width="96" height="96" fill="#F00A"/></svg>
    """
    let doc = svgToDocument(svg)
    if case .rect(let v) = doc.layers[0].children[0] {
        let c = v.fill!.color
        let (r, g, b, _) = c.toRgba()
        #expect(abs(r - 1.0) < 0.01)
        #expect(abs(g) < 0.01)
        #expect(abs(b) < 0.01)
        // Alpha extracted to fill.opacity by normalizer
        #expect(abs(v.fill!.opacity - 0.667) < 0.01)
        #expect(abs(c.alpha - 1.0) < 1e-9)
    } else { Issue.record("Expected rect") }
}

@Test func parseColor8DigitHex() {
    let svg = """
    <svg xmlns="http://www.w3.org/2000/svg"><rect x="0" y="0" width="96" height="96" fill="#FF000080"/></svg>
    """
    let doc = svgToDocument(svg)
    if case .rect(let v) = doc.layers[0].children[0] {
        let c = v.fill!.color
        let (r, _, _, _) = c.toRgba()
        #expect(abs(r - 1.0) < 0.01)
        #expect(abs(v.fill!.opacity - 0.502) < 0.01)
        #expect(abs(c.alpha - 1.0) < 1e-9)
    } else { Issue.record("Expected rect") }
}

// MARK: - fill-opacity / stroke-opacity

@Test func importFillOpacity() {
    let svg = """
    <svg xmlns="http://www.w3.org/2000/svg"><rect x="0" y="0" width="96" height="96" fill="red" fill-opacity="0.5"/></svg>
    """
    let doc = svgToDocument(svg)
    if case .rect(let v) = doc.layers[0].children[0] {
        #expect(abs(v.fill!.opacity - 0.5) < 0.01)
    } else { Issue.record("Expected rect") }
}

@Test func importStrokeOpacity() {
    let svg = """
    <svg xmlns="http://www.w3.org/2000/svg"><rect x="0" y="0" width="96" height="96" stroke="blue" stroke-width="2" stroke-opacity="0.3"/></svg>
    """
    let doc = svgToDocument(svg)
    if case .rect(let v) = doc.layers[0].children[0] {
        #expect(abs(v.stroke!.opacity - 0.3) < 0.01)
    } else { Issue.record("Expected rect") }
}

@Test func exportFillOpacity() {
    let doc = Document(layers: [Layer(children: [
        .rect(Rect(x: 0, y: 0, width: 72, height: 72,
                    fill: Fill(color: Color(r: 1, g: 0, b: 0), opacity: 0.5)))
    ])])
    let svg = documentToSvg(doc)
    #expect(svg.contains("fill-opacity=\"0.5\""))
}

@Test func exportStrokeOpacity() {
    let doc = Document(layers: [Layer(children: [
        .rect(Rect(x: 0, y: 0, width: 72, height: 72,
                    stroke: Stroke(color: .black, opacity: 0.4)))
    ])])
    let svg = documentToSvg(doc)
    #expect(svg.contains("stroke-opacity=\"0.4\""))
}

@Test func exportOmitsOpacityWhenOne() {
    let doc = Document(layers: [Layer(children: [
        .rect(Rect(x: 0, y: 0, width: 72, height: 72, fill: Fill(color: .black)))
    ])])
    let svg = documentToSvg(doc)
    #expect(!svg.contains("fill-opacity"))
    #expect(!svg.contains("stroke-opacity"))
}

// MARK: - Normalizer

@Test func normalizeExtractsFillAlpha() {
    let doc = Document(layers: [Layer(children: [
        .rect(Rect(x: 0, y: 0, width: 72, height: 72,
                    fill: Fill(color: Color(r: 1, g: 0, b: 0, a: 0.5))))
    ])])
    let doc2 = normalizeDocument(doc)
    if case .rect(let v) = doc2.layers[0].children[0] {
        #expect(abs(v.fill!.opacity - 0.5) < 1e-9)
        #expect(abs(v.fill!.color.alpha - 1.0) < 1e-9)
    } else { Issue.record("Expected rect") }
}

@Test func normalizeMultipliesExisting() {
    let doc = Document(layers: [Layer(children: [
        .rect(Rect(x: 0, y: 0, width: 72, height: 72,
                    fill: Fill(color: Color(r: 1, g: 0, b: 0, a: 0.5), opacity: 0.8)))
    ])])
    let doc2 = normalizeDocument(doc)
    if case .rect(let v) = doc2.layers[0].children[0] {
        #expect(abs(v.fill!.opacity - 0.4) < 1e-9)
        #expect(abs(v.fill!.color.alpha - 1.0) < 1e-9)
    } else { Issue.record("Expected rect") }
}

@Test func normalizeIdempotent() {
    let doc = Document(layers: [Layer(children: [
        .rect(Rect(x: 0, y: 0, width: 72, height: 72,
                    fill: Fill(color: Color(r: 1, g: 0, b: 0, a: 0.5), opacity: 0.8)))
    ])])
    let doc2 = normalizeDocument(doc)
    let doc3 = normalizeDocument(doc2)
    if case .rect(let v2) = doc2.layers[0].children[0],
       case .rect(let v3) = doc3.layers[0].children[0] {
        #expect(abs(v2.fill!.opacity - v3.fill!.opacity) < 1e-9)
    } else { Issue.record("Expected rect") }
}

@Test func roundtripFillOpacity() {
    let doc = Document(layers: [Layer(children: [
        .rect(Rect(x: 10, y: 20, width: 72, height: 72,
                    fill: Fill(color: Color(r: 1, g: 0, b: 0), opacity: 0.5)))
    ])])
    let svg = documentToSvg(doc)
    let doc2 = svgToDocument(svg)
    if case .rect(let v) = doc2.layers[0].children[0] {
        #expect(abs(v.fill!.opacity - 0.5) < 0.01)
    } else { Issue.record("Expected rect") }
}

// MARK: - Color.withAlpha

@Test func colorWithAlphaRgb() {
    let c = Color(r: 1, g: 0, b: 0).withAlpha(0.5)
    #expect(c == Color.rgb(r: 1, g: 0, b: 0, a: 0.5))
}

@Test func colorWithAlphaHsb() {
    let c = Color.hsb(h: 180, s: 1, b: 1, a: 1).withAlpha(0.3)
    #expect(c == Color.hsb(h: 180, s: 1, b: 1, a: 0.3))
}

@Test func colorWithAlphaCmyk() {
    let c = Color.cmyk(c: 0, m: 1, y: 1, k: 0, a: 1).withAlpha(0.7)
    #expect(c == Color.cmyk(c: 0, m: 1, y: 1, k: 0, a: 0.7))
}

@Test func fillDefaultOpacity() {
    #expect(Fill(color: .black).opacity == 1.0)
}

@Test func strokeDefaultOpacity() {
    #expect(Stroke(color: .black).opacity == 1.0)
}

// MARK: - Tspan rotate roundtrip (multi-value handling)

private func svgWithTspanMarkup(_ markup: String) -> String {
    return """
<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100">
<text x="0" y="20" font-size="12">\(markup)</text>
</svg>
"""
}

/// A font size reads its unit: `16px` is 16 user units, as a bare `16` is,
/// and `12pt` is 16 px. Mirrors Rust
/// `a_font_size_with_a_unit_reads_as_the_same_length_without_one`; each
/// expectation is the unitless reading of the same length.
@Test func aFontSizeWithAUnitReadsAsTheSameLengthWithoutOne() {
    struct Sizes: Equatable { let element: Double; let tspan: Double? }
    func sizes(_ el: String, _ ts: String) -> Sizes? {
        let svg = """
<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100">
<text x="0" y="20" font-size="\(el)"><tspan font-size="\(ts)">a</tspan><tspan>b</tspan></text>
</svg>
"""
        guard case .text(let t) = svgToDocument(svg).layers[0].children[0] else { return nil }
        return Sizes(element: t.fontSize, tspan: t.tspans[0].fontSize)
    }
    let bare = sizes("16", "16")
    #expect(bare != nil)
    #expect(sizes("9", "9") != bare, "the reader must see the attribute at all")
    #expect(sizes("16px", "16px") == bare, "px is a user unit")
    #expect(sizes("12pt", "12pt") == bare, "12pt is 16px")
    #expect(sizes(" 16px ", " 16px ") == bare, "whitespace around")
    #expect(sizes("16 px", "16 px") == Sizes(element: bare!.element, tspan: nil), "space before unit is invalid")
    #expect(sizes("12px", "12px") == sizes("12", "12"), "px off the default")
    #expect(sizes("9pt", "9pt") == sizes("12", "12"), "9pt is 12px, off the default")
    // A relative size is the parent's, scaled: the text's is the default 16, the
    // tspan's is the text's.
    #expect(sizes("1.5em", "200%") == sizes("24", "48"))
    // A word that is no size leaves the default, and the tspan none.
    #expect(sizes("auto", "auto") == Sizes(element: bare!.element, tspan: nil))
}

@Test func svgSingleValueTspanRotateRoundtrip() {
    let svg = svgWithTspanMarkup(#"<tspan rotate="30">abc</tspan>"#)
    let doc = svgToDocument(svg)
    guard case .text(let t) = doc.layers[0].children[0] else {
        Issue.record("expected Text"); return
    }
    #expect(t.tspans.count == 1)
    #expect(t.tspans[0].content == "abc")
    #expect(t.tspans[0].rotate == 30.0)
}

@Test func svgMultiValueTspanRotateSplitsPerGlyph() {
    let svg = svgWithTspanMarkup(#"<tspan rotate="45 90 0">abc</tspan>"#)
    let doc = svgToDocument(svg)
    guard case .text(let t) = doc.layers[0].children[0] else {
        Issue.record("expected Text"); return
    }
    #expect(t.tspans.count == 3)
    #expect(t.tspans[0].content == "a")
    #expect(t.tspans[0].rotate == 45.0)
    #expect(t.tspans[1].content == "b")
    #expect(t.tspans[1].rotate == 90.0)
    #expect(t.tspans[2].content == "c")
    #expect(t.tspans[2].rotate == 0.0)
    #expect(t.tspans[0].id == 0)
    #expect(t.tspans[1].id == 1)
    #expect(t.tspans[2].id == 2)
}

@Test func svgMultiValueTspanRotateReusesLastAngle() {
    let svg = svgWithTspanMarkup(#"<tspan rotate="45 90">abcd</tspan>"#)
    let doc = svgToDocument(svg)
    guard case .text(let t) = doc.layers[0].children[0] else {
        Issue.record("expected Text"); return
    }
    #expect(t.tspans.count == 4)
    #expect(t.tspans[0].rotate == 45.0)
    #expect(t.tspans[1].rotate == 90.0)
    #expect(t.tspans[2].rotate == 90.0)
    #expect(t.tspans[3].rotate == 90.0)
}

/// TSPAN.md, SVG serialization: a nested tspan is flattened into the text's
/// list, and says what the one around it says unless it says otherwise. Until
/// 2026-12-18 its letters ran into the outer tspan here and were dropped in
/// Rust. The shared vector is `foreign_text.svg`.
@Test func aNestedTspanIsFlattenedIntoTheTextsList() {
    let svg = """
<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100">
<text y="20" font-size="10"><tspan font-weight="bold">a<tspan font-style="italic">b</tspan>c</tspan></text>
</svg>
"""
    guard case .text(let t) = svgToDocument(svg).layers[0].children[0] else {
        Issue.record("expected Text"); return
    }
    #expect(t.tspans.map(\.id) == [0, 1, 2])
    #expect(t.tspans.map(\.content) == ["a", "b", "c"])
    #expect(t.tspans.map(\.fontWeight) == ["bold", "bold", "bold"])
    #expect(t.tspans.map(\.fontStyle) == [nil, "italic", nil])
}

@Test func svgPerGlyphTspanRotateFullRoundtrip() {
    var doc = Document(layers: [Layer(children: [
        .text(emptyTextElem(x: 10, y: 20, width: 0, height: 0))
    ])])
    if case .text(let t0) = doc.layers[0].children[0] {
        let tspans = [
            Tspan(id: 0, content: "a", rotate: 45),
            Tspan(id: 1, content: "b", rotate: 90),
            Tspan(id: 2, content: "c", rotate: 0),
        ]
        doc = doc.replaceElement([0, 0], with: .text(t0.withTspans(tspans)))
    }
    let svg = documentToSvg(doc)
    let doc2 = svgToDocument(svg)
    guard case .text(let t) = doc2.layers[0].children[0] else {
        Issue.record("expected Text"); return
    }
    #expect(t.tspans.count == 3)
    #expect(t.tspans[0].rotate == 45.0)
    #expect(t.tspans[1].rotate == 90.0)
    #expect(t.tspans[2].rotate == 0.0)
}

// MARK: - DASH_ALIGN.md §Persistence

@Test func dashAlignAnchorsRoundtripsWhenTrue() {
    let stroke = Stroke(color: Color(r: 0, g: 0, b: 0), width: 1.0,
                        dashAlignAnchors: true)
    let doc = Document(layers: [Layer(children: [
        .rect(Rect(x: 0, y: 0, width: 100, height: 60, fill: nil, stroke: stroke))
    ])])
    let svg = documentToSvg(doc)
    #expect(svg.contains("data-jas-dash-align-anchors=\"true\""))
    let doc2 = svgToDocument(svg)
    guard case .rect(let r) = doc2.layers[0].children[0] else {
        Issue.record("expected Rect"); return
    }
    #expect(r.stroke?.dashAlignAnchors == true)
}

@Test func dashAlignAnchorsOmittedWhenFalse() {
    let stroke = Stroke(color: Color(r: 0, g: 0, b: 0), width: 1.0)
    let doc = Document(layers: [Layer(children: [
        .rect(Rect(x: 0, y: 0, width: 100, height: 60, fill: nil, stroke: stroke))
    ])])
    let svg = documentToSvg(doc)
    #expect(!svg.contains("data-jas-dash-align-anchors"))
}

@Test func dashAlignAnchorsDefaultsFalseOnImport() {
    let svg = "<?xml version=\"1.0\"?><svg xmlns=\"http://www.w3.org/2000/svg\" width=\"100\" height=\"100\"><rect x=\"0\" y=\"0\" width=\"100\" height=\"60\" stroke=\"black\" stroke-width=\"1\"/></svg>"
    let doc = svgToDocument(svg)
    guard case .rect(let r) = doc.layers[0].children[0] else {
        Issue.record("expected Rect"); return
    }
    #expect(r.stroke?.dashAlignAnchors == false)
}

@Test func dashOffsetRoundtripsThroughSvgBinaryTestJsonAndScaling() throws {
    let stroke = Stroke(color: Color(r: 0, g: 0, b: 0), width: 2.0,
                        dashPattern: [6.0, 3.0], dashOffset: -1.5)
    let rect: Element = .rect(Rect(x: 0, y: 0, width: 100, height: 60, fill: nil, stroke: stroke))
    let doc = Document(layers: [Layer(children: [rect])])

    // SVG round-trip (-1.5 pt -> -2 px).
    let svg = documentToSvg(doc)
    #expect(svg.contains("stroke-dashoffset=\"-2\""))
    let fromSvg = svgToDocument(svg)
    guard case .rect(let rSvg) = fromSvg.layers[0].children[0] else { Issue.record("expected Rect"); return }
    #expect(abs((rSvg.stroke?.dashOffset ?? 0) - (-1.5)) < 1e-9)

    // Test JSON round-trip.
    let json = documentToTestJson(doc)
    #expect(json.contains("\"dash_offset\":-1.5"))
    let fromJson = testJsonToDocument(json)
    guard case .rect(let rJson) = fromJson.layers[0].children[0] else { Issue.record("expected Rect"); return }
    #expect(abs((rJson.stroke?.dashOffset ?? 0) - (-1.5)) < 1e-9)

    // Binary round-trip.
    let bin = documentToBinary(doc, compress: false)
    let fromBin = try binaryToDocument(bin)
    guard case .rect(let rBin) = fromBin.layers[0].children[0] else { Issue.record("expected Rect"); return }
    #expect(abs((rBin.stroke?.dashOffset ?? 0) - (-1.5)) < 1e-9)

    // Identity omission when dashOffset == 0.0.
    let zeroDoc = Document(layers: [Layer(children: [
        .rect(Rect(x: 0, y: 0, width: 100, height: 60, fill: nil, stroke: Stroke(color: .black, width: 1.0)))
    ])])
    #expect(!documentToSvg(zeroDoc).contains("stroke-dashoffset"))
    #expect(!documentToTestJson(zeroDoc).contains("dash_offset"))

    // Foreign SVG inheritance and unit conversion (6pt == 8px -> 6pt).
    let foreign = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"100\" height=\"100\"><g stroke=\"#000\" stroke-dasharray=\"16\" stroke-dashoffset=\"6pt\"><line x1=\"0\" y1=\"10\" x2=\"80\" y2=\"10\"/></g></svg>"
    let fromForeign = svgToDocument(foreign)
    guard case .line(let l) = fromForeign.layers[0].children[0] else { Issue.record("expected Line"); return }
    #expect(abs((l.stroke?.dashOffset ?? 0) - 6.0) < 1e-6)

    // Transformed scaling: child's own transform scales dashOffset by sqrt(|det|);
    // wrapper Scale-Strokes-OFF transform leaves dashOffset unchanged.
    let scale2 = Transform(a: 2, b: 0, c: 0, d: 2, e: 0, f: 0)
    let scaledRect: Element = .rect(Rect(x: 0, y: 0, width: 100, height: 60, fill: nil, stroke: stroke, transform: scale2))
    let releasedOn = TransformedElem(child: scaledRect, matrix: .identity, scaleStrokes: false).released()
    guard case .rect(let rOn) = releasedOn else { Issue.record("expected Rect"); return }
    #expect(abs((rOn.stroke?.dashOffset ?? 0) - (-3.0)) < 1e-9)
    let releasedOff = TransformedElem(child: rect, matrix: scale2, scaleStrokes: false).released()
    guard case .rect(let rOff) = releasedOff else { Issue.record("expected Rect"); return }
    #expect(abs((rOff.stroke?.dashOffset ?? 0) - (-1.5)) < 1e-9)
}

// MARK: - DocumentSetup + PrintPreferences SVG persistence (PRINT.md §Phase 2)

@Test func defaultDocSetupAndPrefsEmitNoJasBlocks() {
    // Pristine doc must not produce any <jas:*> metadata or
    // sodipodi:namedview wrapper — keeps minimal SVGs minimal.
    let doc = Document(layers: [Layer(children: [])])
    let svg = documentToSvg(doc)
    #expect(!svg.contains("<jas:document-setup"))
    #expect(!svg.contains("<jas:print-preferences"))
    #expect(!svg.contains("<sodipodi:namedview"))
}

@Test func documentSetupRoundTripsThroughSvg() {
    let s = DocumentSetup(
        bleedTop: 9, bleedRight: 18, bleedBottom: 36, bleedLeft: 12,
        bleedUniform: false,
        showImagesOutline: true,
        highlightSubstitutedGlyphs: true
    )
    let doc = Document(layers: [Layer(children: [])], documentSetup: s)
    let svg = documentToSvg(doc)
    #expect(svg.contains("<jas:document-setup"))
    #expect(svg.contains("xmlns:jas="))

    let parsed = svgToDocument(svg)
    #expect(parsed.documentSetup == s)
}

@Test func advancedSubRecordRoundTripsThroughSvg() {
    let a = Advanced(printAsBitmap: true, overprintFlattenerPreset: .highResolution)
    let p = PrintPreferences(advanced: a)
    let doc = Document(layers: [Layer(children: [])], printPreferences: p)
    let svg = documentToSvg(doc)
    #expect(svg.contains("<jas:advanced"))
    #expect(svg.contains("print-as-bitmap=\"true\""))
    #expect(svg.contains("overprint-flattener-preset=\"high_resolution\""))
    let parsed = svgToDocument(svg)
    #expect(parsed.printPreferences.advanced == a)
}

@Test func documentSetupPhase6FieldsRoundTripThroughSvg() {
    let s = DocumentSetup(
        gridSize: 36,
        gridColor: "#0099ff",
        paperColor: "#fff8e7",
        simulateColoredPaper: true,
        transparencyFlattenerPreset: .highResolution,
        discardWhiteOverprint: true
    )
    let doc = Document(layers: [Layer(children: [])], documentSetup: s)
    let svg = documentToSvg(doc)
    #expect(svg.contains("grid-size=\"36\""))
    #expect(svg.contains("paper-color=\"#fff8e7\""))
    #expect(svg.contains("simulate-colored-paper=\"true\""))
    #expect(svg.contains("transparency-flattener-preset=\"high_resolution\""))
    let parsed = svgToDocument(svg)
    #expect(parsed.documentSetup == s)
}

@Test func colorManagementSubRecordRoundTripsThroughSvg() {
    let c = ColorManagement(
        documentProfile: "sRGB IEC61966-2.1",
        colorHandling: .postscriptColorManagement,
        printerProfile: "U.S. Web Coated (SWOP) v2",
        renderingIntent: .saturation,
        preserveRgbNumbers: true
    )
    let p = PrintPreferences(colorManagement: c)
    let doc = Document(layers: [Layer(children: [])], printPreferences: p)
    let svg = documentToSvg(doc)
    #expect(svg.contains("<jas:color-management"))
    #expect(svg.contains("color-handling=\"postscript_color_management\""))
    #expect(svg.contains("rendering-intent=\"saturation\""))
    #expect(svg.contains("sRGB IEC61966-2.1"))
    let parsed = svgToDocument(svg)
    #expect(parsed.printPreferences.colorManagement == c)
}

@Test func graphicsSubRecordRoundTripsThroughSvg() {
    let g = Graphics(
        flatness: 0.4,
        fontDownload: .complete,
        postscriptLevel: .level2,
        dataFormat: .ascii,
        compatibleGradientPrinting: true,
        rasterEffectsResolution: 600.0
    )
    let p = PrintPreferences(graphics: g)
    let doc = Document(layers: [Layer(children: [])], printPreferences: p)
    let svg = documentToSvg(doc)
    #expect(svg.contains("<jas:graphics"))
    #expect(svg.contains("flatness=\"0.4\""))
    #expect(svg.contains("font-download=\"complete\""))
    let parsed = svgToDocument(svg)
    #expect(parsed.printPreferences.graphics == g)
}

@Test func outputSubRecordRoundTripsThroughSvg() {
    let o = Output(
        mode: .separations,
        emulsion: .downRight,
        imagePolarity: .negative,
        printerResolution: "150 lpi / 1200 dpi",
        convertSpotToProcess: true,
        overprintBlack: true,
        inks: [
            InkOverride(name: "Process Cyan", print: false, frequency: 100, angle: 105, dotShape: .ellipse),
            InkOverride(name: "PANTONE 185 C", print: true, frequency: 85, angle: 45, dotShape: .square),
        ]
    )
    let p = PrintPreferences(output: o)
    let doc = Document(layers: [Layer(children: [])], printPreferences: p)
    let svg = documentToSvg(doc)
    #expect(svg.contains("<jas:output"))
    #expect(svg.contains("<jas:ink"))
    #expect(svg.contains("PANTONE 185 C"))
    let parsed = svgToDocument(svg)
    #expect(parsed.printPreferences.output == o)
}

@Test func printPreferencesRoundTripThroughSvg() {
    let p = PrintPreferences(
        presetName: "My Preset",
        printerName: "LaserJet 5000",
        copies: 3,
        collate: true,
        reverseOrder: true,
        artboardRangeMode: .range,
        artboardRange: "1-3,5",
        ignoreArtboards: true,
        skipBlankArtboards: true,
        mediaSize: .a4,
        mediaWidth: 595,
        mediaHeight: 842,
        orientation: .landscape,
        autoRotate: false,
        transverse: true,
        printLayers: .visible,
        placementX: 12.5,
        placementY: -3.25,
        scalingMode: .custom,
        customScale: 75,
        tileOverlapH: 1,
        tileOverlapV: 2,
        tileRange: "1-2",
        marksAndBleed: MarksAndBleed(
            allPrinterMarks: true,
            trimMarks: true,
            registrationMarks: true,
            colorBars: true,
            pageInformation: true,
            printerMarkType: .japanese,
            trimMarkWeight: 0.5,
            markOffset: 12,
            useDocumentBleed: false,
            bleedTop: 4, bleedRight: 5,
            bleedBottom: 6, bleedLeft: 7
        )
    )
    let doc = Document(layers: [Layer(children: [])], printPreferences: p)
    let svg = documentToSvg(doc)
    #expect(svg.contains("<jas:print-preferences"))
    #expect(svg.contains("<jas:marks-and-bleed"))

    let parsed = svgToDocument(svg)
    #expect(parsed.printPreferences == p)
}

@Test func liveReferenceAndCompoundRoundTripThroughSvg() {
    // REFERENCE_GRAPH.md Phase 2a SVG codec: a reference emits/parses as
    // <use href="#id"> and a compound as <g data-jas-live="compound_shape"
    // data-jas-operation=...> — both round-trip (the compound previously
    // demoted to a plain Group and lost its operation). Mirrors Rust's
    // `live_reference_and_compound_round_trip_through_svg`.
    func rectAt(_ x: Double, id: String? = nil) -> Rect {
        Rect(x: x, y: 0, width: 10, height: 10,
             fill: Fill(color: Color(r: 0, g: 0, b: 0)), id: id)
    }
    let target = rectAt(0, id: "r1")
    let reference = ReferenceElem(target: ElementRef("r1"), name: nil, id: "ref1")
    let compound = CompoundShape(
        operation: .subtractFront,
        operands: [.rect(rectAt(0)), .rect(rectAt(5))], name: nil)
    let doc = Document(layers: [Layer(children: [
        .rect(target),
        .live(.reference(reference)),
        .live(.compoundShape(compound)),
    ])], artboards: [])

    let svg = documentToSvg(doc)
    #expect(svg.contains("<use href=\"#r1\""), "reference -> <use href: \(svg)")
    #expect(svg.contains("data-jas-operation=\"subtract_front\""),
            "compound emits its operation: \(svg)")

    let parsed = svgToDocument(svg)
    let kids = parsed.layers[0].children
    guard case .live(.reference(let r)) = kids[1] else {
        Issue.record("expected a Reference, got \(kids[1])"); return
    }
    #expect(r.target.id == "r1")
    #expect(r.id == "ref1", "reference id round-trips")
    guard case .live(.compoundShape(let cs)) = kids[2] else {
        Issue.record("expected a CompoundShape, got \(kids[2])"); return
    }
    #expect(cs.operation == .subtractFront)
    #expect(cs.operands.count == 2)
}

@Test func compoundWrapperPaintRoundTripsThroughSvg() {
    // BOOLEAN.md: a compound shape "carries paint of its own on the wrapper".
    // The codec used to write no paint on the wrapper and read nothing back,
    // so a saved compound reopened unpainted. The operands are unpainted on
    // purpose, so the wrapper's paint cannot come from them; 1.5 pt is 2 px
    // exactly, so the stroke width compares without rounding. Mirrors Rust's
    // `compound_wrapper_paint_round_trips_through_svg`.
    func roundTrip(_ fill: Fill?, _ stroke: Stroke?) -> (Fill?, Stroke?)? {
        let operands: [Element] = [0.0, 5.0].map {
            .rect(Rect(x: $0, y: 0, width: 10, height: 10, fill: nil))
        }
        let cs = CompoundShape(operation: .union, operands: operands, name: nil,
                               fill: fill, stroke: stroke)
        let doc = Document(layers: [Layer(children: [.live(.compoundShape(cs))])],
                           artboards: [])
        guard case .live(.compoundShape(let back)) =
                svgToDocument(documentToSvg(doc)).layers[0].children[0] else { return nil }
        return (back.fill, back.stroke)
    }
    let blue = Color(r: 0, g: 0, b: 1), red = Color(r: 1, g: 0, b: 0)
    let painted = roundTrip(Fill(color: blue), Stroke(color: red, width: 1.5))
    #expect(painted?.0?.color == blue, "wrapper fill round-trips")
    #expect(painted?.1?.color == red && painted?.1?.width == 1.5, "wrapper stroke round-trips")
    // The control: an unpainted wrapper stays unpainted.
    let bare = roundTrip(nil, nil)
    #expect(bare != nil && bare?.0 == nil && bare?.1 == nil, "no paint stays no paint")
}

// MARK: - Arrowhead SVG persistence (ARROWFIX2 item 2)

@Test func svgArrowheadsRoundtripOnLine() {
    // All five arrow fields survive save->load on a line.
    let stroke = Stroke(color: Color(r: 0, g: 0, b: 0), width: 2,
                        startArrow: .simpleArrow, endArrow: .diamond,
                        startArrowScale: 150, endArrowScale: 200,
                        arrowAlign: .centerAtEnd)
    let doc = Document(layers: [Layer(children: [
        .line(Line(x1: 0, y1: 0, x2: 100, y2: 0, stroke: stroke))
    ])])
    let svg = documentToSvg(doc)
    #expect(svg.contains("jas:start-arrow=\"simple_arrow\""), "\(svg)")
    #expect(svg.contains("jas:end-arrow=\"diamond\""), "\(svg)")
    #expect(svg.contains("jas:start-arrow-scale=\"150\""), "\(svg)")
    #expect(svg.contains("jas:end-arrow-scale=\"200\""), "\(svg)")
    #expect(svg.contains("jas:arrow-align=\"center_at_end\""), "\(svg)")
    let doc2 = svgToDocument(svg)
    guard case .line(let l) = doc2.layers[0].children[0], let s = l.stroke else {
        Issue.record("expected a stroked Line"); return
    }
    #expect(s.startArrow == .simpleArrow)
    #expect(s.endArrow == .diamond)
    #expect(s.startArrowScale == 150)
    #expect(s.endArrowScale == 200)
    #expect(s.arrowAlign == .centerAtEnd)
}

@Test func svgArrowheadsRoundtripOnPath() {
    // A one-armed arrowed path: end arrow only, default scale + align.
    let stroke = Stroke(color: Color(r: 0, g: 0, b: 0), width: 6.6667,
                        endArrow: .stealthArrow)
    let doc = Document(layers: [Layer(children: [
        .path(Path(d: [.moveTo(0, 0), .curveTo(x1: 0, y1: 40, x2: 40, y2: 40, x: 40, y: 0)],
                   stroke: stroke, fillRule: .nonzero))
    ])])
    let svg = documentToSvg(doc)
    #expect(svg.contains("jas:end-arrow=\"stealth_arrow\""), "\(svg)")
    #expect(!svg.contains("jas:start-arrow"), "\(svg)")
    #expect(!svg.contains("jas:start-arrow-scale"), "\(svg)")
    #expect(!svg.contains("jas:end-arrow-scale"), "\(svg)")
    #expect(!svg.contains("jas:arrow-align"), "\(svg)")
    let doc2 = svgToDocument(svg)
    guard case .path(let p) = doc2.layers[0].children[0], let s = p.stroke else {
        Issue.record("expected a stroked Path"); return
    }
    #expect(s.startArrow == .none)
    #expect(s.endArrow == .stealthArrow)
    #expect(s.startArrowScale == 100)
    #expect(s.endArrowScale == 100)
    #expect(s.arrowAlign == .tipAtEnd)
}

@Test func svgPlainStrokeEmitsNoJasArrowAttrs() {
    // Byte-cleanliness: an ordinary stroke emits none of the jas:arrow attrs.
    let doc = Document(layers: [Layer(children: [
        .line(Line(x1: 0, y1: 0, x2: 50, y2: 50,
                   stroke: Stroke(color: Color(r: 0, g: 0, b: 0))))
    ])])
    let svg = documentToSvg(doc)
    #expect(!svg.contains("jas:start-arrow"), "\(svg)")
    #expect(!svg.contains("jas:end-arrow"), "\(svg)")
    #expect(!svg.contains("jas:arrow-align"), "\(svg)")
}

@Test func svgPlainImportDefaultsArrowsToNone() {
    // Cross-tool: plain SVG (no jas attrs) parses to no arrows.
    let svg = """
    <?xml version="1.0"?><svg xmlns="http://www.w3.org/2000/svg" width="100" height="100">\
    <line x1="0" y1="0" x2="100" y2="0" stroke="black" stroke-width="2"/></svg>
    """
    let doc = svgToDocument(svg)
    guard case .line(let l) = doc.layers[0].children[0], let s = l.stroke else {
        Issue.record("expected a stroked Line"); return
    }
    #expect(s.startArrow == .none)
    #expect(s.endArrow == .none)
    #expect(s.startArrowScale == 100)
    #expect(s.endArrowScale == 100)
    #expect(s.arrowAlign == .tipAtEnd)
}

// MARK: - Matrix entry precision (R2, ruled 2026-07-31)
//
// These tests measure the PROPERTY -- that a matrix which leaves the writer
// and comes back is still the SAME LINEAR MAP -- not the spelling that
// achieves it. The spelling is pinned separately, and only because it is a
// cross-port contract; if a future edit finds a better spelling, only those
// tests should have to move. Mirrors the `MATRIX ENTRY PRECISION` block in
// jas_dioxus/src/geometry/svg.rs.

/// One save-and-reopen for an element-level transform: doc -> svg -> doc.
/// Returns the matrix as the reopened document sees it. Mirrors Rust's
/// `reopen`.
private func reopenTransform(_ t: Transform) -> Transform {
    let doc = Document(layers: [Layer(children: [
        .rect(Rect(x: 0, y: 0, width: 100, height: 50,
                   fill: Fill(color: Color(r: 1, g: 0, b: 0)),
                   transform: t))
    ])])
    let reopened = svgToDocument(documentToSvg(doc))
    guard let m = reopened.layers[0].children[0].transform else {
        Issue.record("the SVG round trip dropped the transform entirely")
        return Transform.identity
    }
    return m
}

/// A rotation matrix is ORTHONORMAL: `a² + b² == 1`, to within the ulp or two
/// that `cos`/`sin` themselves cost. Quantising the multipliers destroys that
/// -- at 4dp cos30 lands on `0.866`, the reopened map shrinks by 2.2e-5 and
/// carries a shear it never had.
///
/// Fuzzed over the whole circle rather than pinned at 30°: a rule about a
/// MULTIPLIER has no lucky angles the way DYADICSIDE's round trip had lucky
/// zooms, but a single vector would still leave a future edit free to be
/// right in one place and wrong everywhere.
@Test func rotationStaysOrthonormalAcrossASaveAndReopen() {
    let tol = 4.0 * Double.ulpOfOne
    var worstDeg = 0.0
    var worstErr = 0.0
    for deg in 0..<360 {
        let angle = Double(deg)
        let m = reopenTransform(Transform.rotate(angle))
        let err = abs(m.a * m.a + m.b * m.b - 1.0)
        if err > worstErr { worstErr = err; worstDeg = angle }
    }
    #expect(worstErr <= tol,
            "a reopened rotation is no longer orthonormal: worst |a²+b²-1| = \(worstErr) at \(worstDeg)°, tolerance \(tol)")
}

/// The four MULTIPLIERS survive a save-and-reopen BIT-EXACTLY.
///
/// They can, and so they must: `a`/`b`/`c`/`d` are unitless, so unlike `e`/`f`
/// they never pass through the pt<->px conversion, and nothing but the
/// writer's own precision stands between the value that was saved and the
/// value that comes back.
@Test func matrixMultipliersSurviveASaveAndReopenBitExactly() {
    for deg in 0..<360 {
        let t = Transform.rotate(Double(deg))
        let m = reopenTransform(t)
        for (name, got, want) in [("a", m.a, t.a), ("b", m.b, t.b),
                                  ("c", m.c, t.c), ("d", m.d, t.d)] {
            #expect(got.bitPattern == want.bitPattern,
                    "rotate(\(deg)°) came back with \(name) = \(got), saved \(want)")
        }
    }
}

/// Once reopened, a matrix is a FIXPOINT: saving and reopening it again
/// changes not one bit of any of the SIX entries.
///
/// This is the property that keeps drift from COMPOUNDING across sessions,
/// and it is stated over all six deliberately. `e`/`f` are POSITIONS and stay
/// at 4dp, so they are NOT expected to survive the first save unchanged --
/// they are expected to SETTLE on it, and then never move again however many
/// times the file is opened.
@Test func aReopenedMatrixIsBitIdenticalOnEveryLaterSaveAndReopen() {
    for deg in 0..<360 {
        for (tx, ty) in [(0.0, 0.0), (12.3456789, -98.7654321), (0.00001, 5000.25)] {
            let r = Transform.rotate(Double(deg))
            let t = Transform(a: r.a, b: r.b, c: r.c, d: r.d, e: tx, f: ty)
            let m1 = reopenTransform(t)
            let m2 = reopenTransform(m1)
            for (name, got, want) in [("a", m2.a, m1.a), ("b", m2.b, m1.b),
                                      ("c", m2.c, m1.c), ("d", m2.d, m1.d),
                                      ("e", m2.e, m1.e), ("f", m2.f, m1.f)] {
                #expect(got.bitPattern == want.bitPattern,
                        "rotate(\(deg)°)+translate(\(tx),\(ty)) is not a fixpoint: \(name) moved from \(want) to \(got) on the second reopen")
            }
        }
    }
}

/// THE ARTIST SYMPTOM, in one test: rotate a logo, save, reopen, rotate back
/// -- and land on the guides you started from.
@Test func rotateSaveReopenRotateBackReturnsToTheIdentity() {
    let tol = 4.0 * Double.ulpOfOne
    for step in 0..<720 {
        let angle = Double(step) * 0.5
        let there = reopenTransform(Transform.rotate(angle))
        let back = Transform.rotate(-angle).multiply(there)
        for (name, got, want) in [("a", back.a, 1.0), ("b", back.b, 0.0),
                                  ("c", back.c, 0.0), ("d", back.d, 1.0)] {
            #expect(abs(got - want) <= tol,
                    "rotate(\(angle)°), save, reopen, rotate(-\(angle)°) did not return to the identity: \(name) = \(got), expected \(want)")
        }
    }
}

/// And the error does not merely persist, it COMPOUNDS. Each new transform
/// composes onto the reloaded one (the Rust twin's `op_apply.rs`
/// `matrix.multiply(&current)`), so a per-save error in the multipliers is
/// re-multiplied on every subsequent edit.
///
/// SEVERAL ANGLES, AND ORTHONORMALITY CHECKED AT EVERY CYCLE, because a
/// single angle can be lucky in a way that hides the whole defect: 15° at 4dp
/// is a PERIODIC orbit -- `(0.9659, 0.2588)` and its rotations are each
/// other's quantised images, so after 24 cycles it lands back on an exact
/// `(1, 0)` and the accumulated drift cancels to nothing.
@Test func repeatedSaveAndReopenCyclesDoNotAccumulateScaleDrift() {
    // 64 ulp: 24 chained `multiply` calls cost ~12 ulp of their own even with
    // a perfect writer, and the defect this guards against is 3e-5 to 6e-4 --
    // nine orders of magnitude away.
    let tol = 64.0 * Double.ulpOfOne
    for stepDeg in [7.0, 15.0, 30.0, 41.3, 0.5, 123.456] {
        var m = Transform.identity
        for cycle in 1...24 {
            m = reopenTransform(Transform.rotate(stepDeg).multiply(m))
            let err = abs(m.a * m.a + m.b * m.b - 1.0)
            #expect(err <= tol,
                    "after \(cycle) rotate(\(stepDeg)°)/save/reopen cycles the element is scaled by \((m.a * m.a + m.b * m.b).squareRoot()): |a²+b²-1| = \(err), tolerance \(tol)")
        }
    }
}

// MARK: - The matrix-entry SPELLING rule (the cross-port contract)

/// The `matrix(...)` argument list of the first `transform=` attribute in the
/// document, as emitted.
private func emittedMatrixArgs(_ t: Transform) -> String {
    let doc = Document(layers: [Layer(children: [
        .rect(Rect(x: 0, y: 0, width: 100, height: 50, transform: t))
    ])])
    let svg = documentToSvg(doc)
    guard let open = svg.range(of: " transform=\"matrix("),
          let close = svg.range(of: ")\"", range: open.upperBound..<svg.endIndex) else {
        Issue.record("no transform=\"matrix(...)\" in:\n\(svg)")
        return ""
    }
    return String(svg[open.upperBound..<close.lowerBound])
}

/// The spelling of one multiplier, as the writer emits it.
private func spelledMultiplier(_ v: Double) -> String {
    let args = emittedMatrixArgs(Transform(a: v))
    return args.split(separator: ",", omittingEmptySubsequences: false)
        .first.map(String.init) ?? ""
}

/// The multiplier spelling, pinned value by value.
///
/// This is a BYTE-LEVEL CROSS-PORT CONTRACT and the only place in the SVG
/// writer that is one: jas_dioxus and JasSwift must spell a matrix multiplier
/// the same way or the same artwork saved by the two ports differs on disk.
/// The three languages in this project spell a float three different ways by
/// default (Rust's `Display` never uses exponent notation and never appends
/// `.0`; Swift's `.description` and Python's `repr` do both, outside
/// [1e-4, 1e16)), so neither port may use its default -- the rule is written
/// out explicitly in both. Mirrors the Rust twin's spelling tests.
@Test func matrixMultiplierSpelling() {
    // (value, expected spelling) -- fed through the `a` slot.
    let cases: [(Double, String)] = [
        (1.0, "1.0"),                                   // integral: one kept digit
        (0.0, "0.0"),
        (-0.0, "-0.0"),                                 // the sign survives
        (2.0, "2.0"),
        (-1.0, "-1.0"),
        (0.5, "0.5"),
        (-2.5, "-2.5"),
        (0.1, "0.1"),                                   // shortest, not 0.1000000000000000055
        (0.7071, "0.7071"),                             // a 4dp value is untouched
        (1.0 / 3.0, "0.3333333333333333"),
        (0.8660254037844387, "0.8660254037844387"),     // cos 30°
        (0.49999999999999994, "0.49999999999999994"),   // sin 30°
        (0.7071067811865476, "0.7071067811865476"),     // cos 45°
        (1e-5, "0.00001"),                              // NOT 1e-05
        (1e-7, "0.0000001"),
        (1e16, "10000000000000000.0"),                  // NOT 1e+16
        // SHORTEST, not EXACT. Above 2^53 the two part company: the double
        // nearest 1e23 has the exact value 99999999999999991611392, and
        // printing THAT would round-trip perfectly while disagreeing with
        // the Rust twin byte for byte. Rule 3 says shortest.
        (1e23, "100000000000000000000000.0"),
        (2.5e18, "2500000000000000000.0"),
        (-1e17, "-100000000000000000.0"),
    ]
    for (v, want) in cases {
        let got = spelledMultiplier(v)
        #expect(got == want, "matrix multiplier \(v) spelled '\(got)', expected '\(want)'")
    }
}

/// Clause 1: no exponent notation, at any magnitude. A bare Swift
/// `.description` would spell `1e-5` as `1e-05`, agreeing on the value and
/// disagreeing on the bytes.
@Test func matrixEntrySpellingNeverUsesExponentNotation() {
    for v in [1e-5, 1.5e-7, -3e-9, 1e20, 2.5e18, 1e16, -1e17,
              Double.leastNormalMagnitude, Double.greatestFiniteMagnitude, 5e-324] {
        let s = spelledMultiplier(v)
        #expect(!s.contains("e") && !s.contains("E"),
                "\(v) was spelled \(s), which is exponent notation")
    }
}

/// Clauses 2 and 3: exactly one decimal point, always present, with a
/// fraction that is never empty and never has a strippable trailing zero.
/// A bare Rust `Display` would spell `1.0` as `1`.
@Test func matrixEntrySpellingAlwaysHasExactlyOnePointAndNoPadding() {
    for v in [0.0, -0.0, 1.0, -2.0, 0.5, 100.0, 1e20, 1e-5,
              0.8660254037844387, 0.25881904510252074, -0.5] {
        let s = spelledMultiplier(v)
        #expect(s.filter { $0 == "." }.count == 1, "\(v) was spelled \(s)")
        let frac = s.split(separator: ".").count > 1
            ? String(s.split(separator: ".")[1]) : ""
        #expect(!frac.isEmpty, "\(v) was spelled \(s) with an empty fraction")
        #expect(frac == "0" || !frac.hasSuffix("0"),
                "\(v) was spelled \(s) with an unstripped trailing zero")
    }
}

/// Clause 4: negative zero keeps its sign -- a naive spelling gives `-0`, and
/// the 4dp `fmt` gives `-0`; the rule gives `-0.0`, and it must still READ
/// BACK as negative zero.
@Test func matrixEntrySpellingPreservesNegativeZero() {
    #expect(spelledMultiplier(0.0) == "0.0")
    #expect(spelledMultiplier(-0.0) == "-0.0")
    #expect(Double(spelledMultiplier(-0.0))!.sign == .minus, "a reopened -0.0 lost its sign")
    #expect(Double(spelledMultiplier(0.0))!.sign == .plus)
}

/// The reason the whole rule exists: what is printed reads back as the same
/// Double, BIT FOR BIT. Fuzzed over raw bit patterns rather than a pretty
/// range, because the hard cases are the ones nobody would think to type --
/// subnormals, values near a binade edge, 17-digit mantissas. A fixed
/// `%.17f` fails this, mis-rounding by one ulp.
///
/// Same xorshift64 and same pi seed as the Rust twin, so the two ports walk
/// the SAME 200k values: a spelling that diverges between the ports on some
/// exotic bit pattern is then a difference the two suites can be diffed on,
/// not one that waits for an artist to find it.
@Test func matrixEntrySpellingRoundTripsBitExactly() {
    var state: UInt64 = 0x243F_6A88_85A3_08D3
    let fixed: [Double] = [
        0.0, -0.0, 1.0, -1.0, 0.8660254037844387, 0.5,
        1.0 / 3.0, Double.leastNormalMagnitude, 5e-324,
        Double.greatestFiniteMagnitude, -Double.greatestFiniteMagnitude,
    ]
    var checked = 0
    for i in 0..<200_000 {
        var v: Double
        if i < fixed.count {
            v = fixed[i]
        } else {
            state ^= state << 13
            state ^= state >> 7
            state ^= state << 17
            v = Double(bitPattern: state)
        }
        guard v.isFinite else { continue }
        let s = fmtMatrixEntry(v)
        guard let back = Double(s) else {
            Issue.record("\(v) was spelled \(s), which does not parse as a Double")
            continue
        }
        if back.bitPattern != v.bitPattern {
            Issue.record("\(v) was spelled \(s), which reads back as \(back)")
            break
        }
        checked += 1
    }
    #expect(checked > 190_000, "the fuzz checked only \(checked) finite values")
}

/// Positions do NOT ride the rule: `e`/`f` are translations in px and keep
/// the writer's 4dp `fmt`, exactly as `x`, `y`, `rx` and the path data do.
/// The surface of the spelling rule is deliberately narrow -- making
/// byte-level float formatting a cross-language contract corpus-wide would
/// put it in the layer that exists to DETECT contract breaks.
@Test func matrixTranslationKeepsTheFourDecimalSpelling() {
    // 36pt -> 48px, 18pt -> 24px: integral, and written without a `.0`.
    #expect(emittedMatrixArgs(Transform(e: 36, f: 18)) == "1.0,0.0,0.0,1.0,48,24")
    // A non-representable translation is still rounded to 4dp, not spelled
    // out: (1/3)pt -> 0.4444444444444444px -> "0.4444".
    let args = emittedMatrixArgs(Transform(e: 1.0 / 3.0, f: 0))
    #expect(args == "1.0,0.0,0.0,1.0,0.4444,0", "got '\(args)'")
}

/// The instance transform (SYMBOLS.md §4 / Fork F2) rides the same rule --
/// it is the same matrix format written by a second function, and a rule
/// applied to only one of the two writers is a divergence waiting to happen.
@Test func instanceTransformRidesTheMatrixSpellingRule() {
    let doc = Document(layers: [Layer(children: [
        .rect(Rect(x: 0, y: 0, width: 36, height: 36, id: "r1")),
        .live(.reference(ReferenceElem(target: ElementRef("r1"), name: nil, id: "i1",
                                       instanceTransform: Transform.rotate(30)))),
    ])])
    let svg = documentToSvg(doc)
    #expect(svg.contains("data-jas-instance-transform=\"matrix(0.8660254037844387,0.49999999999999994,-0.49999999999999994,0.8660254037844387,0,0)\""),
            "instance transform not spelled at full multiplier precision:\n\(svg)")
}

@Test func matrixEntrySpellingCorpus() throws {
    let url = URL(fileURLWithPath: #file)
        .deletingLastPathComponent()
        .deletingLastPathComponent()
        .deletingLastPathComponent()
        .deletingLastPathComponent()
        .appendingPathComponent("test_fixtures")
        .appendingPathComponent("svg_save/matrix_entry_spelling.json")
    let raw = try Data(contentsOf: url)
    let data = try #require(try JSONSerialization.jsonObject(with: raw) as? [String: Any])
    let vectors = try #require(data["vectors"] as? [[String: Any]])
    #expect(vectors.count >= 23)
    for row in vectors {
        let input = try #require(row["input"] as? String)
        let want = try #require(row["want"] as? String)
        let v = try #require(Double(input))
        #expect(fmtMatrixEntry(v) == want, "matrix_entry_spelling vector \(input)")
    }
    let cases = try #require(data["transform_cases"] as? [[String: Any]])
    #expect(cases.count >= 2)
    for c in cases {
        let name = try #require(c["name"] as? String)
        let svg = try #require(c["svg"] as? String)
        let saved1 = documentToSvg(svgToDocument(svg))
        let saved2 = documentToSvg(svgToDocument(saved1))
        for req in try #require(c["require"] as? [String]) {
            #expect(saved1.contains(req), "\(name): missing \(req) in:\n\(saved1)")
        }
        #expect(saved1 == saved2, "\(name): save2 != save1")
    }
}

/// `svg_save/characters.json`: the one function that puts a string in the file,
/// and a text saved and opened again.
@Test func charactersAFileCanNotHold() throws {
    let url = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
        .appendingPathComponent("test_fixtures").appendingPathComponent("svg_save/characters.json")
    let data = try #require(try JSONSerialization.jsonObject(with: Data(contentsOf: url)) as? [String: Any])
    let cases = try #require(data["cases"] as? [[String: Any]])
    #expect(cases.count == 9)
    for c in cases {
        let name = try #require(c["name"] as? String)
        let said = try #require(c["in"] as? String)
        let want = try #require(c["out"] as? String)
        #expect(escapeXml(said).utf8.elementsEqual(want.utf8), "\(name)")
        let text = Element.text(Text(x: 9, y: 20, tspans: [Tspan(id: 0, content: said)]))
        let saved = documentToSvg(Document(layers: [Layer(children: [text])]))
        #expect(saved.range(of: ">\(want)<", options: .literal) != nil, "\(name):\n\(saved)")
        // Row 873(3): ask Foundation's strict XML parser too — trySvgToDocument
        // strips bad XML 1.0 chars first, so it would hide a leaked control char.
        #expect((try? XMLDocument(xmlString: saved, options: .nodeLoadExternalEntitiesNever))?.rootElement() != nil,
                "\(name): saved SVG failed strict XMLDocument parse:\n\(saved)")
        #expect(trySvgToDocument(saved) != nil, "\(name): the saved drawing does not open")
    }
    let attrCases = try #require(data["attribute_cases"] as? [[String: Any]])
    for c in attrCases {
        let name = try #require(c["name"] as? String)
        let svg = try #require(c["svg"] as? String)
        let reqs = try #require(c["require"] as? [String])
        let saved = documentToSvg(svgToDocument(svg))
        #expect((try? XMLDocument(xmlString: saved, options: .nodeLoadExternalEntitiesNever))?.rootElement() != nil,
                "\(name): saved SVG failed strict XMLDocument parse:\n\(saved)")
        for req in reqs {
            #expect(saved.range(of: req, options: .literal) != nil, "\(name): missing \(req) in:\n\(saved)")
        }
        #expect(trySvgToDocument(saved) != nil, "\(name): the saved drawing does not open")
    }
}

@Test func row873AllTwelveAttributesEscapeQuotesAmpsAndBadChars() throws {
    let poison = "a\"b&c\u{000B}d"
    let escaped = "a&quot;b&amp;cd"
    let baseDoc = svgToDocument(#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 100"><text x="10" y="30">hi</text><text><textPath path="M10,60 L180,60">hi</textPath></text></svg>"#)
    var layer = baseDoc.layers[0]
    layer.color = poison
    guard case .text(var t) = layer.children[0],
          case .textPath(var tp) = layer.children[1] else {
        Issue.record("expected Text and TextPath")
        return
    }
    t.fontWeight = poison; t.fontStyle = poison; t.textDecoration = poison
    t.textTransform = poison; t.fontVariant = poison; t.baselineShift = poison
    t.lineHeight = poison; t.letterSpacing = poison; t.rotate = poison
    t.horizontalScale = poison; t.verticalScale = poison
    var tJoin = t
    tJoin.tspans = [Tspan(id: 0, content: "ab"), Tspan(id: 1, content: "cd", textDecoration: ["underline"])]
    tp.fontWeight = poison; tp.fontStyle = poison; tp.textDecoration = poison
    tp.textTransform = poison; tp.fontVariant = poison; tp.baselineShift = poison
    tp.lineHeight = poison; tp.letterSpacing = poison; tp.rotate = poison
    tp.horizontalScale = poison; tp.verticalScale = poison
    layer.children = [.text(t), .textPath(tp), .text(tJoin)]
    let saved = documentToSvg(Document(layers: [layer]))
    #expect((try? XMLDocument(xmlString: saved, options: .nodeLoadExternalEntitiesNever))?.rootElement() != nil,
            "saved SVG failed strict XMLDocument parse:\n\(saved)")
    #expect(trySvgToDocument(saved) != nil, "saved SVG failed to reopen:\n\(saved)")
    for attr in [
        "jas:layer-color", "font-weight", "font-style", "text-decoration",
        "font-variant", "baseline-shift", "line-height",
        "letter-spacing", "rotate", "horizontal-scale", "vertical-scale",
    ] {
        #expect(saved.range(of: "\(attr)=\"\(escaped)\"", options: .literal) != nil,
                "missing escaped \(attr) in:\n\(saved)")
    }
    #expect(saved.range(of: "text-transform: \(escaped);", options: .literal) != nil,
            "missing escaped text-transform in style:\n\(saved)")
    #expect(saved.range(of: "<tspan text-decoration=\"\(escaped)\">", options: .literal) != nil,
            "missing escaped joinRanges tspan in:\n\(saved)")
}

@Test func defaultAttrsIdempotenceCorpus() throws {
    let url = URL(fileURLWithPath: #file)
        .deletingLastPathComponent()
        .deletingLastPathComponent()
        .deletingLastPathComponent()
        .deletingLastPathComponent()
        .appendingPathComponent("test_fixtures")
        .appendingPathComponent("svg_save/default_attrs_idempotence.json")
    let raw = try Data(contentsOf: url)
    let data = try #require(try JSONSerialization.jsonObject(with: raw) as? [String: Any])
    let cases = try #require(data["cases"] as? [[String: Any]])
    #expect(cases.count >= 15)
    for c in cases {
        let name = try #require(c["name"] as? String)
        let svg = try #require(c["svg"] as? String)
        let saved1 = documentToSvg(svgToDocument(svg))
        let saved2 = documentToSvg(svgToDocument(saved1))
        let saved1Bytes = Data(saved1.utf8)
        for bad in try #require(c["forbid"] as? [String]) {
            #expect(saved1Bytes.range(of: Data(bad.utf8)) == nil, "\(name): forbidden \(bad) appeared in save1:\n\(saved1)")
        }
        for req in try #require(c["require"] as? [String]) {
            #expect(saved1Bytes.range(of: Data(req.utf8)) != nil, "\(name): missing \(req) in save1:\n\(saved1)")
        }
        #expect(saved1.utf8.elementsEqual(saved2.utf8), "\(name): save2 != save1")
    }
}

@Test func newSymbolOfALayerCorpus() throws {
    let url = URL(fileURLWithPath: #file)
        .deletingLastPathComponent()
        .deletingLastPathComponent()
        .deletingLastPathComponent()
        .deletingLastPathComponent()
        .appendingPathComponent("test_fixtures")
        .appendingPathComponent("svg_save/new_symbol_of_a_layer.json")
    let data = try #require(try JSONSerialization.jsonObject(with: Data(contentsOf: url)) as? [String: Any])
    for c in try #require(data["cases"] as? [[String: Any]]) {
        let name = try #require(c["name"] as? String)
        let model = Model(document: svgToDocument(try #require(data["svg"] as? String)))
        for op in try #require(c["ops"] as? [[String: Any]]) {
            #expect(opApply(model, Controller(model: model), op) == nil, "\(name)")
        }
        let saved = documentToSvg(model.document)
        let opened = svgToDocument(saved)
        let want = try #require(c["layers"] as? [[String: Any]])
        #expect(opened.layers.map(\.name) == want.map { $0["name"] as? String }, "\(name):\n\(saved)")
        let copies = opened.layers.map { layer in
            layer.children.compactMap { child -> String? in
                if case .live(.reference(let r)) = child { return r.target.id }
                return nil
            }
        }
        #expect(copies == want.map { $0["copies_of"] as? [String] ?? [] }, "\(name):\n\(saved)")
        #expect(documentToSvg(opened) == saved, "\(name): save2 != save1")
    }
}

/// What `test_fixtures/svg_save/what_comes_back.json` says of each file: it opens
/// as that document, is saved as itself, and leaves nothing out.
@Test @MainActor func aSavedFileOpensAsWhatWasSaved() throws {
    let url = URL(fileURLWithPath: #file)
        .deletingLastPathComponent()
        .deletingLastPathComponent()
        .deletingLastPathComponent()
        .deletingLastPathComponent()
        .appendingPathComponent("test_fixtures")
        .appendingPathComponent("svg_save/what_comes_back.json")
    let data = try #require(try JSONSerialization.jsonObject(with: Data(contentsOf: url)) as? [String: Any])
    let cases = try #require(data["cases"] as? [[String: Any]])
    #expect(cases.count >= 7)
    for c in cases {
        let name = try #require(c["name"] as? String)
        let svg = try #require(c["svg"] as? String)
        let doc = svgToDocument(svg)
        // The root's line says how large the drawing is, as the font at hand measures its letters.
        let saved = documentToSvg(doc)
        func below(_ file: String) -> [Substring] { file.split(separator: "\n").filter { !$0.hasPrefix("<svg ") } }
        #expect(below(saved).count > 2 && below(saved) == below(svg), "\(name):\n\(saved)")
        #expect(saved.contains("xmlns:jas=") == svg.contains("xmlns:jas="), "\(name)")
        #expect(documentToTestJson(doc) == c["document"] as? String, "\(name)")
        #expect(svgUnreadParts(svg).isEmpty, "\(name)")
    }
}

@Test func appsSaveParityCorpus() throws {
    let url = URL(fileURLWithPath: #file)
        .deletingLastPathComponent()
        .deletingLastPathComponent()
        .deletingLastPathComponent()
        .deletingLastPathComponent()
        .appendingPathComponent("test_fixtures")
        .appendingPathComponent("svg_save/apps_save_parity.json")
    let raw = try Data(contentsOf: url)
    let data = try #require(try JSONSerialization.jsonObject(with: raw) as? [String: Any])
    let cases = try #require(data["cases"] as? [[String: Any]])
    #expect(cases.count >= 9)
    for c in cases {
        let name = try #require(c["name"] as? String)
        let svg = try #require(c["svg"] as? String)
        let saved1 = documentToSvg(svgToDocument(svg))
        let saved2 = documentToSvg(svgToDocument(saved1))
        let saved1Bytes = Data(saved1.utf8)
        for key in ["forbid", "apps_forbid"] {
            for bad in try #require(c[key] as? [String]) {
                #expect(saved1Bytes.range(of: Data(bad.utf8)) == nil, "\(name): forbidden \(bad) appeared in save1:\n\(saved1)")
            }
        }
        for key in ["require", "apps_require"] {
            for req in try #require(c[key] as? [String]) {
                #expect(saved1Bytes.range(of: Data(req.utf8)) != nil, "\(name): missing \(req) in save1:\n\(saved1)")
            }
        }
        for pair in try #require(c["apps_order"] as? [[String]]) {
            #expect(pair.count == 2)
            let r1 = saved1Bytes.range(of: Data(pair[0].utf8))
            let r2 = saved1Bytes.range(of: Data(pair[1].utf8))
            #expect(r1 != nil, "\(name): missing \(pair[0]) in save1:\n\(saved1)")
            #expect(r2 != nil, "\(name): missing \(pair[1]) in save1:\n\(saved1)")
            if let r1, let r2 {
                #expect(r1.lowerBound < r2.lowerBound, "\(name): expected \(pair[0]) before \(pair[1]) in save1:\n\(saved1)")
            }
        }
        #expect(saved1.utf8.elementsEqual(saved2.utf8), "\(name): save2 != save1")
    }
}

/// Twin of Rust's `an_empty_word_for_the_line_of_a_text_is_no_line`: the panel's
/// word for no line is empty; no SVG holds it, so no case of the corpus above can.
@Test func anEmptyWordForTheLineOfATextIsNoLine() {
    let tspans = [Tspan(id: 0, content: "AB"), Tspan(id: 1, content: "CD", textDecoration: ["underline"])]
    let texts: [Element] = [
        .text(Text(x: 10, y: 50, tspans: tspans, textDecoration: "")),
        .textPath(TextPath(d: [.moveTo(10, 50), .lineTo(200, 50)], tspans: tspans, textDecoration: "")),
    ]
    for text in texts {
        let saved = documentToSvg(Document(layers: [Layer(children: [text])]))
        #expect(saved.contains("<tspan>AB</tspan><tspan text-decoration=\"underline\">CD</tspan>"), "saved:\n\(saved)")
        #expect(saved.components(separatedBy: "text-decoration").count == 2, "saved:\n\(saved)")
    }
}

// MARK: - BRUSHSAVE: the save format must not drop the stroke profile

/// Twin of Rust's `roundtrip_path_keeps_its_stroke_brush_and_width_profile`.
/// SVG *is* the save format, so anything the writer omits is artwork the artist
/// loses on save — the same hole ARROWTRIM found for arrowheads.
@Test func roundtripPathKeepsItsStrokeBrushAndWidthProfile() {
    let path = Element.path(Path(
        d: [.moveTo(0, 0), .lineTo(30, 40)],
        stroke: Stroke(color: .black, width: 2.0),
        widthPoints: [
            StrokeWidthPoint(t: 0.25, widthLeft: 3.5, widthRight: 1.25),
            StrokeWidthPoint(t: 0.75, widthLeft: 2.0, widthRight: 2.0),
        ],
        strokeBrush: "default_brushes/flat_10",
        strokeBrushOverrides: "{\"size\":4}",
        fillRule: .nonzero))
    let doc = Document(layers: [Layer(name: "L0", children: [path])])

    let svg = documentToSvg(doc)
    let doc2 = svgToDocument(svg)
    guard case .path(let p) = doc2.layers[0].children[0] else {
        Issue.record("expected a Path back")
        return
    }
    #expect(p.strokeBrush == "default_brushes/flat_10",
            "a brushed stroke must survive save-and-reopen")
    #expect(p.strokeBrushOverrides == "{\"size\":4}",
            "and its per-instance overrides with it")
    #expect(p.widthPoints.count == 2,
            "a variable-width profile must survive save-and-reopen")
    #expect(p.widthPoints[0].t == 0.25)
    #expect(p.widthPoints[0].widthLeft == 3.5)
    #expect(p.widthPoints[0].widthRight == 1.25)
    #expect(p.widthPoints[1].widthLeft == 2.0)
}

// MARK: - PAGESAVE: artboards must survive a save in this port too

/// Swift READS `<inkscape:page>` (`parseArtboards`, "Mirrors Rust
/// `parse_artboards`") and never WROTE it — the writer's own comment said
/// "Artboards aren't yet persisted in this port's SVG (separate cross-port
/// follow-up)". So the loss is ONE-DIRECTIONAL and easy to miss: a Rust-saved
/// file keeps its artboards when opened in Swift, and a Swift-saved one loses
/// every one of them. Rust has round-tripped pages all along.
@Test func artboardsSurviveASaveInSwift() {
    let doc = Document(
        layers: [Layer(name: "L0", children: [
            .rect(Rect(x: 10, y: 10, width: 40, height: 30)),
        ])],
        artboards: [
            Artboard(id: "ab1", name: "Artboard 1", x: 0, y: 0, width: 600, height: 400),
            Artboard(id: "ab2", name: "Second Board", x: 700, y: 0, width: 300, height: 200),
        ])

    let svg = documentToSvg(doc)
    let back = svgToDocument(svg)

    #expect(back.artboards.count == 2,
            "both artboards must survive save-and-reopen; before this fix the writer emitted no page at all and every artboard was silently dropped")
    #expect(back.artboards.first?.name == "Artboard 1")
    #expect(back.artboards.first?.width == 600)
    #expect(back.artboards.last?.id == "ab2")
    // 700pt round-trips as 699.999975, NOT 700 — the ruled four-decimal floor
    // on a POSITION (2026-08-05: positions and radii stay at 4dp; only the
    // transform matrix went to full precision). Measured identical in Rust:
    // `700pt -> "933.3333" -> 699.999975`, so this is the shared, ruled floor
    // and not a divergence. Asserted as a tolerance rather than loosened to
    // `>0`, so a REAL drift still reds.
    #expect(abs((back.artboards.last?.x ?? 0) - 700) < 1e-4,
            "an artboard position must survive within the ruled 4dp floor")
}

// MARK: - OPENBOARD: opening an SVG must leave the document with an artboard

/// JYH, first thirty seconds of the first smoke in weeks: "although there is no
/// artboard" (2026-08-05).
///
/// `svgToDocument` leaves `artboards` empty BY DESIGN — both ports' parsers say
/// so, and the at-least-one-artboard repair belongs at the OPEN layer, where
/// session restore already does it. Rust's `open_file_dialog` calls
/// `ensure_artboards_invariant` immediately after its parse. **This port's
/// `openFile` never did**, so a document opened in JasSwift had no canvas to
/// zoom against and Fit-to-artboard had nothing to fit.
///
/// A parse and an OPEN are different acts, which is why this is tested at
/// `documentForOpen` and not by loosening the parser: 59 of the 70 corpus setup
/// SVGs carry a viewBox and no page, so moving this into the parser would have
/// added an artboard to 237 expected goldens for a behaviour that is not a
/// parse fact.
@Test func openingAnSvgLeavesTheDocumentWithAnArtboard() {
    let svg = """
    <?xml version="1.0" encoding="UTF-8"?>
    <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 600 400" width="600" height="400">
      <rect x="10" y="10" width="40" height="30" fill="rgb(0,0,0)"/>
    </svg>
    """
    // The PARSE still yields none — that contract is unchanged and load-bearing
    // for the corpus.
    #expect(svgToDocument(svg).artboards.isEmpty,
            "the parser must keep leaving artboards empty; 237 goldens depend on it")

    // The OPEN repairs it, as Rust's open path does.
    let opened = documentForOpen(svg)
    #expect(!opened.artboards.isEmpty,
            "opening an SVG must leave at least one artboard, or Fit-to-artboard has nothing to fit and the canvas has nothing to zoom against")
    #expect(opened.layers.first?.children.count == 1,
            "and the repair must not disturb the artwork")
}

// MARK: - Every tspan field survives a save and reopen

/// SVG is the save format (and the clipboard's): a range's baseline shift,
/// case, small caps, tracking, leading, language and the rest were written by
/// nothing and read by nothing, so they vanished on Save. Every field is given
/// a value here and the tspan must reopen equal. Twin of Rust's
/// `every_tspan_field_survives_a_save_and_reopen`; the cross-port spelling is
/// the `text_tspan_character_attrs` cell of `cross_language_commutativity.py`.
/// A tspan with EVERY field set, shared by the save arm and the clipboard arm.
private func everyFieldTspan() -> Tspan {
    Tspan(
        id: 0, content: "Word",
        baselineShift: 3.5, dx: 0.25,
        fill: .paint(Fill(color: .rgb(r: 1, g: 0, b: 0, a: 1), opacity: 0.5)),
        fontFamily: "Helvetica", fontSize: 12,
        fontStyle: "italic", fontVariant: "small-caps",
        fontWeight: "bold",
        jasAaMode: "crisp", jasFractionalWidths: false,
        jasKerningMode: "optical", jasNoBreak: true,
        jasRole: "paragraph",
        jasLeftIndent: 4, jasRightIndent: 5,
        jasHyphenate: true, jasHangingPunctuation: true,
        jasListStyle: "bullet-disc",
        textAlign: "center", textAlignLast: "left",
        textIndent: 6,
        jasSpaceBefore: 7, jasSpaceAfter: 8,
        jasWordSpacingMin: 80, jasWordSpacingDesired: 100, jasWordSpacingMax: 133,
        jasLetterSpacingMin: -5, jasLetterSpacingDesired: 0, jasLetterSpacingMax: 5,
        jasGlyphScalingMin: 98, jasGlyphScalingDesired: 100, jasGlyphScalingMax: 102,
        jasAutoLeading: 120,
        jasSingleWordJustify: "left",
        jasHyphenateMinWord: 6, jasHyphenateMinBefore: 2, jasHyphenateMinAfter: 3,
        jasHyphenateLimit: 2, jasHyphenateZone: 36, jasHyphenateBias: 1,
        jasHyphenateCapitalized: false,
        letterSpacing: 0.1, lineHeight: 1.5,
        rotate: 15, styleName: "Condensed Bold",
        textDecoration: ["line-through", "underline"], textRendering: "optimizeLegibility",
        textTransform: "uppercase", transform: Transform(a: 1.5, b: 0, c: 0, d: 0.8, e: 0, f: 0),
        xmlLang: "fr")
}

@Test func everyTspanFieldSurvivesASaveAndReopen() {
    let t = everyFieldTspan()
    let doc = Document(layers: [Layer(children: [
        .text(Text(x: 0, y: 20, tspans: [t], fontFamily: "sans-serif", fontSize: 16)),
    ])])
    let svg = documentToSvg(doc)
    let back = svgToDocument(svg)
    guard case .text(let x) = back.layers[0].children[0] else {
        Issue.record("expected Text"); return
    }
    #expect(x.tspans.count == 1)
    #expect(x.tspans.first == t, "written: \(svg)")
    // ONE field alone on a text's only tspan, which the writer could take for
    // an override-free flat text: each survives.
    for one in [Tspan(content: "W", baselineShift: -2), Tspan(content: "W", textTransform: "uppercase"),
                Tspan(content: "W", xmlLang: "de"),
                Tspan(content: "W", fill: .paint(Fill(color: .rgb(r: 1, g: 0, b: 0, a: 1), opacity: 1.0))),
                Tspan(content: "W", fill: .noFill)] {
        let d = svgToDocument(documentToSvg(Document(layers: [Layer(children: [
            .text(Text(x: 0, y: 20, tspans: [one], fontFamily: "sans-serif", fontSize: 16)),
        ])])))
        guard case .text(let y) = d.layers[0].children[0] else { Issue.record("expected Text"); return }
        #expect(y.tspans.first == one, "\(one)")
    }
}

// MARK: - The clipboard fragment is the document's tspans

/// The clipboard's `image/svg+xml` fragment carries "the same tspans
/// serialized per the SVG serialization rules" (TSPAN.md "Cut / copy"): each
/// tspan exactly as the DOCUMENT writes it, under a `<text>` root that declares
/// the `jas:` prefix its attributes use. The fragment had its own writer: a
/// font size in pt where the document writes px, lengths with no unit, no
/// `transform`, and `jas:` with no declaration, which XMLDocument refuses.
/// Twin of Rust's `the_clipboard_fragment_is_the_documents_tspans`.
@Test func theClipboardFragmentIsTheDocumentsTspans() {
    let t = everyFieldTspan()
    // id 1: the reader renumbers from 0, and the file does not carry ids.
    let plain = Tspan(id: 1, content: "<&> next")
    let frag = tspansToSvgFragment([t, plain])
    let root = #"<text xmlns="http://www.w3.org/2000/svg" xmlns:jas="urn:jas:1" xml:space="preserve">"#
    #expect(frag == root + tspanSvg(t) + tspanSvg(plain) + "</text>")
    guard let back = tspansFromSvgFragment(frag) else {
        Issue.record("the fragment does not read: \(frag)"); return
    }
    #expect(back.count == 2)
    #expect(back.map(\.id) == [0, 1])
    #expect(back.first == t, "fragment: \(frag)")
    #expect(back.last == plain, "fragment: \(frag)")
}

/// A fragment another application writes is read as the document reader reads
/// a file: a bare length is in user units (px), so 16 is a 12 pt size and a
/// 4 px raise is 3 pt; a tracking in em is read. Twin of Rust's
/// `a_foreign_clipboard_fragment_reads_its_lengths_as_a_file_does`.
@Test func aForeignClipboardFragmentReadsItsLengthsAsAFileDoes() {
    let frag = #"<svg xmlns="http://www.w3.org/2000/svg"><text><tspan font-size="16" baseline-shift="4" letter-spacing="0.1em">A</tspan></text></svg>"#
    guard let back = tspansFromSvgFragment(frag) else {
        Issue.record("the fragment does not read"); return
    }
    #expect(back.count == 1)
    #expect(back.first?.content == "A")
    #expect(back.first?.fontSize == 12)
    #expect(back.first?.baselineShift == 3)
    #expect(back.first?.letterSpacing == 0.1)
    #expect(tspansFromSvgFragment("<span>hi</span>") == nil)
    #expect(tspansFromSvgFragment(#"<text xmlns="http://www.w3.org/2000/svg">hi</text>"#) == nil)
}

/// Opening an SVG with N bare top-level shapes must append to the wrapper layer
/// in O(N), not rebuild `children + [elem]` on every shape (O(N²): `root.svg`'s
/// 12,615 bare paths took ~7 s on the Mac vs ~32 ms in Rust). Counted by
/// `Layer.withChildren` calls and copied elements, not wall-clock seconds.
@Test func openingBareTopLevelShapesIsLinear() {
    func openAndCount(_ n: Int) -> (doc: Document, calls: Int, elements: Int) {
        let paths = (0..<n).map { i in
            #"<path d="M\#(i) 0 L\#(i + 1) 10" stroke="black" fill="none"/>"#
        }.joined()
        let svg = #"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">\#(paths)</svg>"#
        let counter = Layer.ChildrenWriteCounter()
        let doc = Layer.$childrenWriteCounter.withValue(counter) {
            svgToDocument(svg)
        }
        return (doc, counter.calls, counter.elements)
    }
    let small = openAndCount(200)
    let large = openAndCount(400)
    #expect(small.doc.layers.count == 1)
    #expect(small.doc.layers[0].children.count == 200)
    #expect(large.doc.layers.count == 1)
    #expect(large.doc.layers[0].children.count == 400)
    // `normalizeDocument` + `dedupeElementIds` each walk the layer once;
    // `svgRootToDocument` itself must not rebuild the wrapper layer per shape.
    #expect(small.calls <= 4, "expected O(1) Layer.withChildren calls, got \(small.calls)")
    #expect(large.calls == small.calls, "Layer.withChildren calls grew from \(small.calls) to \(large.calls)")
    #expect(large.elements <= 4 * 400, "expected O(N) copied children, got \(large.elements) for 400 shapes")

    // Interleaving a top-level `<g>` still starts a fresh wrapper layer after it.
    let mixed = """
    <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">
      <path d="M0 0 L1 1"/>
      <path d="M1 1 L2 2"/>
      <g><rect x="0" y="0" width="10" height="10"/></g>
      <path d="M2 2 L3 3"/>
      <path d="M3 3 L4 4"/>
    </svg>
    """
    let mixedDoc = svgToDocument(mixed)
    #expect(mixedDoc.layers.count == 3)
    #expect(mixedDoc.layers[0].children.count == 2)
    #expect(mixedDoc.layers[1].children.count == 1)
    #expect(mixedDoc.layers[2].children.count == 2)
}

@Test func svgMiterLimitCorpus() throws {
    let fixtureUrl = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent()
        .deletingLastPathComponent()
        .deletingLastPathComponent()
        .deletingLastPathComponent()
        .appendingPathComponent("test_fixtures")
        .appendingPathComponent("svg_miter/miter_limit.json")
    let data = try Data(contentsOf: fixtureUrl)
    let root = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
    let cases = try #require(root["cases"] as? [[String: Any]])
    #expect(cases.count >= 10)
    for c in cases {
        let name = try #require(c["name"] as? String)
        let svg = try #require(c["svg"] as? String)
        let expected = try #require(c["expected_miter_limit"] as? Double)
        let expectedAttr = try #require(c["expected_written_attr"] as? String)

        let doc = svgToDocument(svg)
        let elem = try #require(doc.layers.first?.children.first, "\(name): missing element")
        let stroke = try #require(elem.stroke, "\(name): missing stroke")
        #expect(stroke.miterLimit == expected,
                "\(name): imported miterLimit=\(stroke.miterLimit), expected \(expected)")

        let out = documentToSvg(doc)
        #expect(out.contains(expectedAttr),
                "\(name): writer did not emit \(expectedAttr):\n\(out)")

        let reopened = try #require(svgToDocument(out).layers.first?.children.first?.stroke,
                                    "\(name): missing stroke after round-trip")
        #expect(reopened.miterLimit == expected,
                "\(name): round-trip miterLimit=\(reopened.miterLimit), expected \(expected)")
    }
}

/// Row 588: `paint/named_colors.json` — all 148 CSS Color 4 named colors and
/// unknown-name/keyword paint inheritance, pinned against Chrome.
@Test func cssNamedColorsAndUnknownPaintFixture() throws {
    let root = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    let data = try Data(contentsOf: root.appendingPathComponent("test_fixtures").appendingPathComponent("paint/named_colors.json"))
    let fixture = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
    let colors = try #require(fixture["colors"] as? [[String: Any]])
    #expect(colors.count == 148)

    func rgbBytes(_ c: Color) -> [Int] {
        let (r, g, b, _) = c.toRgba()
        return [Int((r * 255).rounded()), Int((g * 255).rounded()), Int((b * 255).rounded())]
    }

    var rects = ""
    for (idx, entry) in colors.enumerated() {
        let name = try #require(entry["name"] as? String)
        let x = (idx % 16) * 16
        let y = (idx / 16) * 16
        rects += "<rect id=\"\(name)\" x=\"\(x)\" y=\"\(y)\" width=\"16\" height=\"16\" fill=\"\(name)\" stroke=\"\(name)\"/>"
    }
    let gridDoc = svgToDocument("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 256 160\">\(rects)</svg>")
    let gridElems = gridDoc.layers[0].children
    #expect(gridElems.count == 148)
    for (elem, entry) in zip(gridElems, colors) {
        let name = try #require(entry["name"] as? String)
        let want = try #require(entry["rgb"] as? [Int])
        guard case .rect(let r) = elem else { Issue.record("expected rect for \(name)"); continue }
        if let fill = r.fill {
            #expect(rgbBytes(fill.color) == want, "fill rgb mismatch for '\(name)'")
        } else {
            Issue.record("fill vanished for named color '\(name)'")
        }
        if let stroke = r.stroke {
            #expect(rgbBytes(stroke.color) == want, "stroke rgb mismatch for '\(name)'")
        } else {
            Issue.record("stroke vanished for named color '\(name)'")
        }
        if let named = svgNamedColor(name) {
            #expect(rgbBytes(named) == want, "svgNamedColor mismatch for '\(name)'")
        } else {
            Issue.record("svgNamedColor returned nil for '\(name)'")
        }
    }

    // Gradient stop-color uses the same table.
    let gradDoc = svgToDocument(
        "<svg xmlns=\"http://www.w3.org/2000/svg\"><defs><linearGradient id=\"g\"><stop offset=\"0\" stop-color=\"cornflowerblue\"/><stop offset=\"1\" stop-color=\"rebeccapurple\"/></linearGradient></defs><rect x=\"0\" y=\"0\" width=\"16\" height=\"16\" fill=\"url(#g)\"/></svg>"
    )
    if case .rect(let gr) = gradDoc.layers[0].children[0], let g = gr.fillGradient {
        #expect(g.stops.count >= 2)
        #expect(g.stops.first?.color == "#6495ed")
        #expect(g.stops.last?.color == "#663399")
    } else {
        Issue.record("expected rect with gradient")
    }

    func findById(_ elems: [Element], _ target: String) -> Element? {
        for e in elems {
            if e.id == target { return e }
            switch e {
            case .layer(let l):
                if let found = findById(l.children, target) { return found }
            case .group(let g):
                if let found = findById(g.children, target) { return found }
            default: break
            }
        }
        return nil
    }

    let cases = try #require(fixture["cases"] as? [[String: Any]])
    #expect(!cases.isEmpty)
    for c in cases {
        let cname = try #require(c["name"] as? String)
        let svg = try #require(c["svg"] as? String)
        let doc = svgToDocument(svg)
        guard let elem = findById(doc.layers.map { .layer($0) }, "t"),
              case .rect(let r) = elem else {
            Issue.record("missing target rect in '\(cname)'"); continue
        }
        if let want = c["fill"] as? [Int] {
            if let fill = r.fill {
                #expect(rgbBytes(fill.color) == want, "\(cname): fill rgb")
            } else {
                Issue.record("\(cname): fill vanished, expected \(want)")
            }
        } else {
            #expect(r.fill == nil, "\(cname): expected no fill, got \(String(describing: r.fill))")
        }
        if let want = c["stroke"] as? [Int] {
            if let stroke = r.stroke {
                #expect(rgbBytes(stroke.color) == want, "\(cname): stroke rgb")
            } else {
                Issue.record("\(cname): stroke vanished, expected \(want)")
            }
        } else {
            #expect(r.stroke == nil, "\(cname): expected no stroke, got \(String(describing: r.stroke))")
        }
    }

    let stopCases = try #require(fixture["gradient_stops"] as? [[String: Any]])
    #expect(!stopCases.isEmpty)
    for sc in stopCases {
        let sname = try #require(sc["name"] as? String)
        let svg = try #require(sc["svg"] as? String)
        let doc = svgToDocument(svg)
        guard let elem = findById(doc.layers.map { .layer($0) }, "t"),
              case .rect(let gr) = elem,
              let g = gr.fillGradient else {
            Issue.record("\(sname): missing target rect or gradient"); continue
        }
        let wantStops = try #require(sc["stops"] as? [[String: Any]])
        #expect(wantStops.count == 2, "\(sname): fixture expects 2 endpoint stops")
        #expect(g.stops.count >= 2, "\(sname): expected at least 2 stops, got \(g.stops.count)")
        guard let firstStop = g.stops.first, let lastStop = g.stops.last else { continue }
        for (idx, (got, want)) in zip([firstStop, lastStop], wantStops).enumerated() {
            let wantRgb = try #require(want["rgb"] as? [Int])
            let wantOp = try #require(want["opacity"] as? Double)
            let gotColor = Color.fromHex(got.color) ?? .black
            #expect(rgbBytes(gotColor) == wantRgb, "\(sname)[\(idx)]: stop rgb")
            #expect(abs(got.opacity - wantOp) < 1e-6, "\(sname)[\(idx)]: stop opacity \(got.opacity), expected \(wantOp)")
        }
    }

    // CSS stylesheet rule with an unknown color name is ignored, and an invalid
    // url() fallback leaves the inherited paint in force.
    for (label, body) in [
        ("stylesheet unknown", #"<style>.bad { fill: notacolor; }</style><g fill="red"><rect id="t" x="0" y="0" width="16" height="16" class="bad"/></g>"#),
        ("url with invalid fallback", #"<defs><linearGradient id="g"><stop offset="0" stop-color="blue"/></linearGradient></defs><g fill="red"><rect id="t" x="0" y="0" width="16" height="16" fill="url(#g) notacolor"/></g>"#),
    ] {
        let doc = svgToDocument("<svg xmlns=\"http://www.w3.org/2000/svg\">\(body)</svg>")
        guard let elem = findById(doc.layers.map { .layer($0) }, "t"),
              case .rect(let r) = elem else {
            Issue.record("missing rect in \(label)"); continue
        }
        if let fill = r.fill {
            #expect(rgbBytes(fill.color) == [255, 0, 0], "\(label)")
        } else {
            Issue.record("\(label): fill vanished")
        }
    }
}

/// Row 606: `svg_gradients/linear_gradients.json` — linear `gradientTransform`,
/// `userSpaceOnUse` % coords and omitted defaults, and OBB diagonal on non-square shapes.
@Test func svgLinearGradientsCorpus() throws {
    let root = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    let data = try Data(contentsOf: root.appendingPathComponent("test_fixtures").appendingPathComponent("svg_gradients/linear_gradients.json"))
    let fixture = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
    let cases = try #require(fixture["cases"] as? [[String: Any]])
    #expect(cases.count >= 14)

    func angleDiff(_ a: Double, _ b: Double) -> Double {
        var d = (a - b).truncatingRemainder(dividingBy: 360.0)
        if d > 180.0 { d -= 360.0 }
        if d < -180.0 { d += 360.0 }
        return abs(d)
    }

    for c in cases {
        let name = try #require(c["name"] as? String)
        let svg = try #require(c["svg"] as? String)
        let doc = svgToDocument(svg)
        guard case .rect(let r) = doc.layers[0].children[0] else {
            Issue.record("\(name): expected rect"); continue
        }
        let g = try #require(r.fillGradient, "\(name): fillGradient missing")
        let expectedType = try #require(c["expected_type"] as? String)
        if expectedType == "linear" {
            #expect(g.type == .linear, "\(name): expected linear")
            let wantAngle = try #require(c["expected_angle"] as? Double)
            #expect(angleDiff(g.angle, wantAngle) < 1e-2,
                    "\(name): angle=\(g.angle), expected \(wantAngle)")
            let wantStops = try #require(c["expected_stops"] as? [[String: Any]])
            #expect(g.stops.count == wantStops.count, "\(name): stop count")
            for (idx, (got, want)) in zip(g.stops, wantStops).enumerated() {
                let wloc = try #require(want["location"] as? Double)
                #expect(abs(got.location - wloc) < 1e-2,
                        "\(name)[\(idx)]: location=\(got.location), expected \(wloc)")
                let col = Color.fromHex(got.color) ?? .black
                let (cr, cg, cb, _) = col.toRgba()
                let gotRgb = [Int((cr * 255).rounded()), Int((cg * 255).rounded()), Int((cb * 255).rounded())]
                let wrgb = try #require(want["rgb"] as? [Int])
                for ch in 0..<3 {
                    #expect(abs(gotRgb[ch] - wrgb[ch]) <= 1,
                            "\(name)[\(idx)]: rgb=\(gotRgb), expected \(wrgb)")
                }
            }
        } else {
            #expect(g.type == .radial, "\(name): expected radial")
            let want = try #require(c["expected_radius"] as? Double)
            #expect(abs(g.radius - want) < 1e-1, "\(name): radius=\(g.radius), expected \(want)")
            #expect(g.aspectRatio == 100, "\(name): a circle")
        }
    }
}

/// Shared standard SVG gradient stop-offset and cut-stop color quantization corpus
/// (`svg_gradients/stop_offsets_and_cut_color.json`).
@Test func svgStopOffsetsAndCutColorCorpus() throws {
    let root = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    let data = try Data(contentsOf: root.appendingPathComponent("test_fixtures").appendingPathComponent("svg_gradients/stop_offsets_and_cut_color.json"))
    let json = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
    let cases = try #require(json["cases"] as? [[String: Any]])
    #expect(cases.count >= 18)
    for c in cases {
        let name = try #require(c["name"] as? String)
        let got = documentToTestJson(svgToDocument(try #require(c["svg"] as? String)))
        let want = documentToTestJson(svgToDocument(try #require(c["twin"] as? String)))
        #expect(got == want, "\(name): differs from twin")
    }
}

/// Row 677 (Item 38): `<text>`, `<tspan>`, and `<textPath>` filled with a standard
/// gradient `url(#g)` take the gradient's first stop colour (`svg_gradients/text_gradient_fill.json`).
@Test func svgTextGradientFillCorpus() throws {
    let root = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    let data = try Data(contentsOf: root.appendingPathComponent("test_fixtures").appendingPathComponent("svg_gradients/text_gradient_fill.json"))
    let json = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
    let cases = try #require(json["cases"] as? [[String: Any]])
    #expect(cases.count >= 16)
    for c in cases {
        let name = try #require(c["name"] as? String)
        let got = documentToTestJson(svgToDocument(try #require(c["svg"] as? String)))
        let want = documentToTestJson(svgToDocument(try #require(c["twin"] as? String)))
        #expect(got == want, "\(name): differs from twin")
    }
    let rectDoc = svgToDocument(try #require(json["rect_control_svg"] as? String))
    guard case .rect(let rect) = rectDoc.layers[0].children[0] else {
        Issue.record("rect control did not parse as Rect")
        return
    }
    #expect(rect.fill == nil, "rect control must keep fill == nil")
    #expect((rect.fillGradient?.stops.count ?? 0) >= 2, "rect control must keep fillGradient")
}

/// Row 606: bare `url(#id)` on fill or stroke has an empty fallback and must not
/// print an "unrecognized SVG color value" warning to stdout.
@Test func svgUrlPaintEmitsNoStdoutWarning() throws {
    let svg = """
    <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100" width="100" height="100">
      <defs>
        <linearGradient id="g">
          <stop offset="0%" stop-color="#ff0000"/>
          <stop offset="100%" stop-color="#0000ff"/>
        </linearGradient>
      </defs>
      <rect x="0" y="0" width="100" height="100" fill="url(#g)" stroke="url(#g)" stroke-width="2"/>
    </svg>
    """
    let pipe = Pipe()
    fflush(stdout)
    let savedStdout = dup(STDOUT_FILENO)
    dup2(pipe.fileHandleForWriting.fileDescriptor, STDOUT_FILENO)
    let doc = svgToDocument(svg)
    fflush(stdout)
    dup2(savedStdout, STDOUT_FILENO)
    close(savedStdout)
    try pipe.fileHandleForWriting.close()
    let data = pipe.fileHandleForReading.readDataToEndOfFile()
    let captured = String(data: data, encoding: .utf8) ?? ""
    #expect(!doc.layers.isEmpty)
    #expect(!captured.contains("unrecognized SVG color"),
            "unexpected stdout warning: \(captured)")
}

/// Row 552: `svg_open_notice/unread_parts.json` — unread SVG feature detection
/// and YAML-driven open-unread-notice dialog rendering (words + overwrite line).
@Test @MainActor func svgOpenUnreadNoticeCorpus() throws {
    let root = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    let data = try Data(contentsOf: root.appendingPathComponent("test_fixtures").appendingPathComponent("svg_open_notice/unread_parts.json"))
    let fixture = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
    let cases = try #require(fixture["cases"] as? [[String: Any]])
    #expect(cases.count >= 32)

    let ws = try #require(WorkspaceData.load())
    let dlgSpec = try #require(ws.dialog("open_unread_notice"))
    #expect(dlgSpec["summary"] as? String == "Some Parts Were Left Out")
    let content = try #require(dlgSpec["content"] as? [String: Any])
    let children = try #require(content["children"] as? [[String: Any]])
    let textNodes = children.filter { ($0["type"] as? String) == "text" }
    #expect(textNodes.count == 2)

    for c in cases {
        let name = try #require(c["name"] as? String)
        let svg = try #require(c["svg"] as? String)
        let canOverwrite = try #require(c["can_overwrite"] as? Bool)
        let expectedKinds = try #require(c["expected_kinds"] as? [String])

        let got = svgUnreadParts(svg)
        #expect(got == expectedKinds, "\(name): unread kinds mismatch")

        let params = svgUnreadNoticeParams(svg, canOverwrite: canOverwrite)
        if expectedKinds.isEmpty {
            #expect(params == nil, "\(name): expected no dialog params")
            continue
        }
        let nonNilParams = try #require(params, "\(name): expected dialog params")
        let ds = try #require(
            openYamlDialog(dialogId: "open_unread_notice", params: nonNilParams, liveState: [:]),
            "\(name): dialog failed to open"
        )
        let ctx: [String: Any] = [
            "state": [:] as [String: Any],
            "dialog": ds.state,
            "param": ds.params,
        ]
        let line1Template = try #require(textNodes[0]["content"] as? String)
        let line1 = evaluateText(line1Template, context: ctx)
        let wantSentence = try #require(c["expected_sentence"] as? String)
        #expect(line1 == wantSentence, "\(name): rendered sentence mismatch")

        let bind = try #require(textNodes[1]["bind"] as? [String: Any])
        let visExpr = try #require(bind["visible"] as? String)
        let vis2 = evaluate(visExpr, context: ctx).toBool()
        let wantVis = try #require(c["expected_overwrite_visible"] as? Bool)
        #expect(vis2 == wantVis, "\(name): overwrite visibility mismatch")

        let line2Template = try #require(textNodes[1]["content"] as? String)
        let line2 = evaluateText(line2Template, context: ctx)
        #expect(line2 == "If you save over it, they will be gone.")
    }
}

/// Shared empty-SVG layer-name corpus (`svg_open_notice/empty_svg_layer.json`).
@Test func svgEmptySvgLayerNameCorpus() throws {
    let root = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    let data = try Data(contentsOf: root.appendingPathComponent("test_fixtures").appendingPathComponent("svg_open_notice/empty_svg_layer.json"))
    let fixture = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
    let cases = try #require(fixture["cases"] as? [[String: Any]])
    #expect(cases.count >= 3)
    for c in cases {
        let name = try #require(c["name"] as? String)
        let doc = svgToDocument(try #require(c["svg"] as? String))
        #expect(doc.layers.count == 1, "\(name): expected 1 layer")
        #expect(doc.layers[0].children.isEmpty, "\(name): expected empty layer")
        #expect(doc.layers[0].name == (c["expected_layer_name"] as? String), "\(name): layer name mismatch")
    }
}

/// Shared broken-XML corpus (`svg_open_notice/broken_xml.json`, row 825).
@Test @MainActor func svgBrokenXmlCorpus() throws {
    let root = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    let data = try Data(contentsOf: root.appendingPathComponent("test_fixtures").appendingPathComponent("svg_open_notice/broken_xml.json"))
    let fixture = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
    let cases = try #require(fixture["cases"] as? [[String: Any]])
    #expect(cases.count == 153)
    let notice = try #require(fixture["refused_notice"] as? [String: Any])
    let pasteNotice = try #require(fixture["paste_refused_notice"] as? [String: Any])
    let filename = try #require(notice["filename"] as? String)
    let lines = try #require(notice["lines"] as? [String])
    let pasteLines = try #require(pasteNotice["lines"] as? [String])
    // What the person is told, in the words of open_refused_notice.yaml.
    let ws = try #require(WorkspaceData.load())
    let spec = try #require(ws.dialog("open_refused_notice"))
    #expect(spec["summary"] as? String == notice["summary"] as? String)
    #expect(spec["summary"] as? String == pasteNotice["summary"] as? String)
    let children = try #require((spec["content"] as? [String: Any])?["children"] as? [[String: Any]])
    let templates = children.filter { $0["type"] as? String == "text" }.compactMap { $0["content"] as? String }
    func said(_ params: [String: Any]) -> [String] {
        guard let ds = openYamlDialog(dialogId: "open_refused_notice", params: params, liveState: [:]) else { return [] }
        return templates.map { evaluateText($0, context: ["state": [:] as [String: Any], "dialog": ds.state, "param": ds.params]) }
    }
    // A file's name is a value, never an expression: "not finished.svg" is not `true`.
    let names = try #require(notice["names"] as? [String])
    #expect(names.count == 8)
    for name in names {
        guard case .refused(let params) = openSvgOrRefuse("<svg", filename: name) else { Issue.record("\(name): opened"); continue }
        #expect(said(params) == lines.map { $0.replacingOccurrences(of: filename, with: name) }, "the name \(name)")
    }
    for c in cases {
        let name = try #require(c["name"] as? String)
        let svg = try #require(c["svg"] as? String)
        let wellFormed = try #require(c["well_formed"] as? Bool)
        let got = trySvgToDocument(svg)
        if !wellFormed {
            #expect(got == nil, "\(name): expected nil from trySvgToDocument")
            if case .refused(let params) = openSvgOrRefuse(svg, filename: filename) {
                #expect(said(params) == lines, "\(name)")
            } else {
                Issue.record("\(name): opened")
            }
            let pasteAsSvg = (c["paste_as_svg"] as? Bool) ?? true
            if pasteAsSvg {
                if let pasteParams = pasteRefusedNoticeParams(svg) {
                    #expect(said(pasteParams) == pasteLines, "\(name): paste refused notice")
                } else {
                    Issue.record("\(name): expected paste refused notice")
                }
            } else {
                #expect(pasteRefusedNoticeParams(svg) == nil, "\(name): expected no paste refused notice")
            }
            let fallback = svgToDocument(svg)
            #expect(fallback.layers.count == 1, "\(name): expected 1 layer")
            #expect(fallback.layers[0].children.isEmpty, "\(name): expected empty layer")
            #expect(fallback.layers[0].name == "Layer", "\(name): expected Layer fallback")
        } else {
            let doc = try #require(got, "\(name): expected Document from trySvgToDocument")
            let count = doc.layers.reduce(0) { $0 + $1.children.count }
            let want = try #require(c["expected_elements"] as? Int)
            #expect(count == want, "\(name): expected \(want) elements, got \(count)")
            let opens = (c["opens"] as? Bool) ?? true
            switch openSvgOrRefuse(svg, filename: filename) {
            case .document: #expect(opens, "\(name): opened")
            case .refused(let params): #expect(!opens && said(params) == lines, "\(name): refused")
            }
            #expect(pasteRefusedNoticeParams(svg) == nil, "\(name): well-formed SVG must not show paste refused notice")
        }
    }
    for (key, svg) in [("begins_as_svg", true), ("begins_as_text", false)] {
        for text in try #require(pasteNotice[key] as? [String]) {
            #expect(clipboardTextIsSvg(text) == svg, "\(key): \(text.debugDescription)")
        }
    }
    let marks = try #require(pasteNotice["after_byte_order_marks"] as? [[Any]])
    #expect(marks.count >= 3)
    for row in marks {
        let count = try #require(row[0] as? Int), rest = try #require(row[1] as? String), svg = try #require(row[2] as? Bool)
        let text = String(repeating: "\u{FEFF}", count: count) + rest
        #expect(clipboardTextIsSvg(text) == svg, "\(count) marks before \(rest.debugDescription)")
    }
    for silent in [nil, "", "hello", "<b>not svg</b>", "   "] as [String?] {
        #expect(pasteRefusedNoticeParams(silent) == nil, "silent payload \(String(describing: silent))")
    }
}

/// Row 893: direct Document assertions for leading BOM vs BOM after DOCTYPE,
/// and skipped undeclared entities under an external DTD.
@Test func alignmentBaselineSettlesToTspanBaselineShift() throws {
    let svg = """
    <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 240 160">
      <text x="20" y="90" font-family="Helvetica" font-size="40">A<tspan alignment-baseline="middle">B<tspan>C</tspan><tspan alignment-baseline="inherit">D</tspan></tspan></text>
      <text x="20" y="90" font-family="Helvetica" font-size="40" dominant-baseline="middle">E<tspan alignment-baseline="alphabetic">F</tspan></text>
    </svg>
    """
    let doc = try svgToDocument(svg)
    guard case .text(let t1) = doc.layers[0].children[0],
          case .text(let t2) = doc.layers[0].children[1] else {
        Issue.record("expected two Text elements")
        return
    }
    #expect(t1.tspans.map(\.content) == ["A", "B", "C", "D"])
    #expect(t1.tspans[0].baselineShift == nil)
    #expect(abs((t1.tspans[1].baselineShift ?? 0) - (-8.1)) < 1e-6)
    #expect(t1.tspans[2].baselineShift == nil)
    #expect(abs((t1.tspans[3].baselineShift ?? 0) - (-8.1)) < 1e-6)
    #expect(t2.tspans.map(\.content) == ["E", "F"])
    #expect(t2.tspans[0].baselineShift == nil)
    #expect(abs((t2.tspans[1].baselineShift ?? 0) - 8.1) < 1e-6)
    #expect(!documentToSvg(doc).contains("alignment-baseline"))

    let svg2 = """
    <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 240 160">
      <defs>
        <text id="u1" x="10" y="40" font-family="Helvetica" font-size="40">U</text>
        <text id="u2" x="10" y="40" font-family="Helvetica" font-size="40" alignment-baseline="inherit">V</text>
        <path id="p" d="M10 100 L210 100"/>
      </defs>
      <use href="#u1" alignment-baseline="middle"/>
      <use href="#u2" alignment-baseline="middle"/>
      <text x="10" y="100" font-family="Helvetica" font-size="40"><a href="#x" baseline-shift="10px" alignment-baseline="middle">A<textPath href="#p">B</textPath></a></text>
    </svg>
    """
    let doc2 = try svgToDocument(svg2)
    guard case .text(let u1) = doc2.layers[0].children[0],
          case .text(let u2) = doc2.layers[0].children[1],
          case .text(let sib) = doc2.layers[1].children[0],
          case .textPath(let tp) = doc2.layers[1].children[1] else {
        Issue.record("expected u1, u2, sib text, and textPath")
        return
    }
    #expect(u1.tspans[0].baselineShift == nil)
    #expect(abs((u2.tspans[0].baselineShift ?? 0) - (-8.1)) < 1e-6)
    #expect(abs((sib.tspans[0].baselineShift ?? 0) - (-0.6)) < 1e-6)
    #expect(tp.baselineShift == "7.5pt")
    #expect(tp.tspans[0].baselineShift == nil)
}

@Test func svgExternalDtdSkippedEntitiesAndLeadingBom() throws {
    let okBom = "\u{FEFF}<!DOCTYPE svg><svg xmlns=\"http://www.w3.org/2000/svg\"><rect id=\"b1\" width=\"10\" height=\"10\"/></svg>"
    let docBom = try #require(trySvgToDocument(okBom))
    #expect(docBom.layers[0].children[0].id == "b1")
    let badBom = "<!DOCTYPE svg>\u{FEFF}<svg xmlns=\"http://www.w3.org/2000/svg\"><rect width=\"10\" height=\"10\"/></svg>"
    #expect(trySvgToDocument(badBom) == nil)

    let attrSvg = ##"<!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "x.dtd"><svg xmlns="&g;http://www.w3.org/2000/svg"><rect id="&g;r1" width="10" height="10"/></svg>"##
    let docAttr = try #require(trySvgToDocument(attrSvg))
    #expect(docAttr.layers[0].children[0].id == "r1")

    let textSvg = ##"<!DOCTYPE svg SYSTEM "x.dtd"><svg xmlns="http://www.w3.org/2000/svg"><text x="10" y="20">a&g;b&amp;g;</text></svg>"##
    let docText = try #require(trySvgToDocument(textSvg))
    guard case .text(let t) = docText.layers[0].children[0] else {
        Issue.record("expected Text"); return
    }
    #expect(t.content == "ab&g;")

    let cdataSvg = ##"<!DOCTYPE svg SYSTEM "x.dtd"><svg xmlns="http://www.w3.org/2000/svg"><text x="10" y="20"><![CDATA[a&g;b]]></text></svg>"##
    let docCdata = try #require(trySvgToDocument(cdataSvg))
    guard case .text(let tc) = docCdata.layers[0].children[0] else {
        Issue.record("expected Text"); return
    }
    #expect(tc.content == "a&g;b")

    let refSvg = ##"<!DOCTYPE svg SYSTEM "x.dtd" [<!ENTITY a "X&b;Y">]><svg xmlns="http://www.w3.org/2000/svg"><rect id="&a;" width="10" height="10"/></svg>"##
    let docRef = try #require(trySvgToDocument(refSvg))
    #expect(docRef.layers[0].children[0].id == "XY")
}

/// Row 860: undeclared `xlink:href` resolves its target and feeds unread-parts.
@Test func svgUndeclaredXlinkResolvesTargetAndUnread() throws {
    let svg = ##"<svg xmlns="http://www.w3.org/2000/svg"><defs><rect id="r" width="10" height="10"/></defs><use xlink:href="#r"/></svg>"##
    let doc = try #require(trySvgToDocument(svg))
    #expect(doc.layers.count == 1)
    #expect(doc.layers[0].children.count == 1)
    if case .rect = doc.layers[0].children[0] {
        // resolved <use> to Rect
    } else {
        Issue.record("expected resolved Rect, got \(doc.layers[0].children[0])")
    }

    let unreadSvg = ##"<svg xmlns="http://www.w3.org/2000/svg"><defs><image id="im" width="10" height="10" href="x.png"/></defs><use xlink:href="#im"/></svg>"##
    #expect(svgUnreadParts(unreadSvg) == ["image"])

    // Row 860 review (line 306): synthetic xmlns:inkscape must not flip isOldJasSvg to miter 10.
    let undeclLayer = ##"<svg xmlns="http://www.w3.org/2000/svg"><g inkscape:groupmode="layer" inkscape:label="Bg"><path d="M0 0 L10 0 L10 10" fill="none" stroke="black"/></g></svg>"##
    let layerDoc = try #require(trySvgToDocument(undeclLayer))
    #expect(layerDoc.layers.count == 1)
    #expect(layerDoc.layers[0].name == "Bg")
    if case .path(let p) = layerDoc.layers[0].children.first {
        #expect(p.stroke?.miterLimit == 4.0)
    } else {
        Issue.record("expected Path inside undeclared inkscape layer")
    }
}

/// Rows 869 & 882 MED-3: XLink `href` is resolved by namespace URI, not literal prefix.
@Test @MainActor func svgXlinkHrefResolvedByNamespaceUri() throws {
    let svgNs1 = ##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:ns1="http://www.w3.org/1999/xlink" width="200" height="120"><defs><rect id="r" x="10" y="10" width="30" height="30" fill="#cc2222" stroke="none"/><linearGradient id="base"><stop offset="0" stop-color="red"/><stop offset="1" stop-color="blue"/></linearGradient><linearGradient id="g" ns1:href="#base" x1="0" y1="0" x2="100" y2="0" gradientUnits="userSpaceOnUse"/><path id="p" d="M10 90 L110 90"/></defs><use ns1:href="#r"/><rect x="10" y="50" width="80" height="20" fill="url(#g)"/><text font-size="14"><textPath ns1:href="#p">Hi</textPath></text></svg>"##
    let doc = try #require(trySvgToDocument(svgNs1))
    let kids = doc.layers[0].children
    #expect(kids.count == 3)
    if case .live(.reference(let ref)) = kids[0] {
        #expect(ref.target.id == "r")
    } else {
        Issue.record("expected live ReferenceElem for ns1:href, got \(kids[0])")
    }
    if case .rect(let r) = kids[1] {
        #expect((r.fillGradient?.stops.count ?? 0) >= 2)
    } else {
        Issue.record("expected Rect with gradient for ns1:href, got \(kids[1])")
    }
    if case .textPath(let tp) = kids[2] {
        #expect(tp.d.count >= 2)
    } else {
        Issue.record("expected TextPath with path for ns1:href, got \(kids[2])")
    }

    for badUri in ["http://x", "http://www.w3.org/1999/xlink/", "https://www.w3.org/1999/xlink", "h tp://x"] {
        let svgBad = ##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink=""## + badUri + ##"" width="200" height="120"><defs><rect id="r" x="10" y="10" width="30" height="30" fill="#cc2222" stroke="none"/><linearGradient id="base"><stop offset="0" stop-color="red"/><stop offset="1" stop-color="blue"/></linearGradient><linearGradient id="g" xlink:href="#base" x1="0" y1="0" x2="100" y2="0" gradientUnits="userSpaceOnUse"/><path id="p" d="M10 90 L110 90"/><image id="im" width="10" height="10" href="x.png"/></defs><use xlink:href="#r"/><rect x="10" y="50" width="80" height="20" fill="url(#g)"/><text font-size="14"><textPath xlink:href="#p">Hi</textPath></text><use xlink:href="#im"/></svg>"##
        let badDoc = try #require(trySvgToDocument(svgBad))
        let bkids = badDoc.layers[0].children
        if case .live(.reference(let ref)) = bkids[0] {
            #expect(ref.target.id.isEmpty, "badUri=\(badUri)")
        } else {
            Issue.record("\(badUri): expected empty ReferenceElem, got \(bkids[0])")
        }
        if case .rect(let r) = bkids[1] {
            #expect(r.fillGradient == nil, "badUri=\(badUri)")
        } else {
            Issue.record("\(badUri): expected Rect without gradient, got \(bkids[1])")
        }
        if case .textPath(let tp) = bkids[2] {
            #expect(tp.d.isEmpty, "badUri=\(badUri)")
        } else {
            Issue.record("\(badUri): expected empty TextPath, got \(bkids[2])")
        }
        #expect(svgUnreadParts(svgBad).isEmpty, "badUri=\(badUri)")
    }

    // Internal marker attribute in raw SVG cannot be spoofed.
    let spoof = ##"<svg xmlns="http://www.w3.org/2000/svg"><defs><rect id="r" width="10" height="10" fill="red" stroke="none"/></defs><use _jas_xlink_href="#r"/></svg>"##
    let spoofDoc = try #require(trySvgToDocument(spoof))
    if case .live(.reference(let ref)) = spoofDoc.layers[0].children[0] {
        #expect(ref.target.id.isEmpty)
    } else {
        Issue.record("expected empty ReferenceElem for spoofed attr, got \(spoofDoc.layers[0].children[0])")
    }

    // Deep-group flattening preserves ns1:href target after outer <g>/<a> collapse.
    let deep = ##"<svg xmlns="http://www.w3.org/2000/svg"><defs><rect id="r" width="10" height="10" fill="red" stroke="none"/></defs><g xmlns:ns1="http://www.w3.org/1999/xlink">"##
        + String(repeating: ##"<a ns1:href="https://example.com">"##, count: 66)
        + ##"<use ns1:href="#r"/>"##
        + String(repeating: "</a>", count: 66)
        + "</g></svg>"
    let deepDoc = try #require(trySvgToDocument(deep))
    var stack: [Element] = deepDoc.layers.map { .layer($0) }
    var foundTarget: String? = nil
    while let el = stack.popLast() {
        switch el {
        case .live(.reference(let ref)):
            foundTarget = ref.target.id
            stack.removeAll()
        case .layer(let l):
            stack.append(contentsOf: l.children)
        case .group(let g):
            stack.append(contentsOf: g.children)
        default:
            break
        }
    }
    #expect(foundTarget == "r")
}

/// Row 552 (#1411 review): a 20,000-use chain must not overflow the stack,
/// and 2-node / self-use cycles must terminate with bounded visits.
@Test func svgUnreadPartsDeepUseChainAndCycles() {
    let n = 20_000
    var parts: [String] = [
        #"<svg xmlns="http://www.w3.org/2000/svg"><defs><image id="u0" width="10" height="10" href="x.png"/>"#,
    ]
    parts.reserveCapacity(n + 2)
    for i in 1...n {
        parts.append("<use id=\"u\(i)\" href=\"#u\(i - 1)\"/>")
    }
    parts.append("</defs><use href=\"#u\(n)\"/></svg>")
    let chainSvg = parts.joined()
    let r1 = svgUnreadPartsCounted(chainSvg)
    #expect(r1.parts == ["image"])
    #expect(r1.visits <= r1.totalNodes * 10)

    let twoCycle = ##"<svg xmlns="http://www.w3.org/2000/svg"><defs><use id="a" href="#b"/><use id="b" href="#a"/></defs><use href="#a"/></svg>"##
    let r2 = svgUnreadPartsCounted(twoCycle)
    #expect(r2.parts == ["use_cycle"])
    #expect(r2.visits <= r2.totalNodes * 10)

    let selfCycle = ##"<svg xmlns="http://www.w3.org/2000/svg"><defs><use id="s" href="#s"/></defs><use href="#s"/></svg>"##
    let r3 = svgUnreadPartsCounted(selfCycle)
    #expect(r3.parts == ["use_cycle"])
    #expect(r3.visits <= r3.totalNodes * 10)
}

private func maxContainerDepth(_ doc: Document) -> Int {
    var best = 0
    var stack: [(Element, Int)] = doc.layers.map { (.layer($0), 1) }
    while let (elem, depth) = stack.popLast() {
        switch elem {
        case .layer(let l):
            if depth > best { best = depth }
            for c in l.children { stack.append((c, depth + 1)) }
        case .group(let g):
            if depth > best { best = depth }
            for c in g.children { stack.append((c, depth + 1)) }
        default:
            break
        }
    }
    return best
}

private func mulTransform(_ p: Transform, _ q: Transform) -> Transform {
    Transform(
        a: p.a * q.a + p.c * q.b,
        b: p.b * q.a + p.d * q.b,
        c: p.a * q.c + p.c * q.d,
        d: p.b * q.c + p.d * q.d,
        e: p.a * q.e + p.c * q.f + p.e,
        f: p.b * q.e + p.d * q.f + p.f
    )
}

private func walkDocWithCtm(_ doc: Document) -> [(Element, Transform)] {
    var out: [(Element, Transform)] = []
    var stack: [(Element, Transform)] = doc.layers.reversed().map { (.layer($0), .identity) }
    while let (elem, parentCtm) = stack.popLast() {
        let own = elem.transform
        let ctm = own.map { mulTransform(parentCtm, $0) } ?? parentCtm
        out.append((elem, ctm))
        switch elem {
        case .layer(let l):
            for c in l.children.reversed() { stack.append((c, ctm)) }
        case .group(let g):
            for c in g.children.reversed() { stack.append((c, ctm)) }
        default:
            break
        }
    }
    return out
}

private func rectWorldBbox(_ r: Rect, _ ctm: Transform) -> (Double, Double, Double, Double) {
    let pts = [
        (r.x, r.y),
        (r.x + r.width, r.y),
        (r.x, r.y + r.height),
        (r.x + r.width, r.y + r.height),
    ]
    var minX = Double.infinity, minY = Double.infinity
    var maxX = -Double.infinity, maxY = -Double.infinity
    for (x, y) in pts {
        let wx = ctm.a * x + ctm.c * y + ctm.e
        let wy = ctm.b * x + ctm.d * y + ctm.f
        minX = min(minX, wx); minY = min(minY, wy)
        maxX = max(maxX, wx); maxY = max(maxY, wy)
    }
    return (minX, minY, maxX - minX, maxY - minY)
}

private func colorToHex(_ c: Color) -> String {
    let (r, g, b, _) = c.toRgba()
    return String(
        format: "#%02x%02x%02x",
        Int((r * 255.0).rounded()),
        Int((g * 255.0).rounded()),
        Int((b * 255.0).rounded())
    )
}

private func visName(_ v: Visibility) -> String {
    switch v {
    case .invisible: return "invisible"
    case .outline: return "outline"
    case .preview: return "preview"
    }
}

/// Row 615: `svg_deep_groups/deep_groups.json` — 64-level depth cap, Tier-1
/// priority, transform composition, inherited paint/font/visibility, opacity
/// multiplication, `<use>` id preservation, and Row 552 notice.
/// Runs `@MainActor` (8 MB main-thread stack, matching File > Open in the Mac
/// app; Swift Testing's cooperative worker threads have a 512 KB stack that
/// unoptimized debug `Element` recursion at depth 64 exceeds).
@Test @MainActor func svgDeepGroupsCorpus() throws {
    let root = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    let data = try Data(contentsOf: root.appendingPathComponent("test_fixtures").appendingPathComponent("svg_deep_groups/deep_groups.json"))
    let fixture = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
    let cases = try #require(fixture["cases"] as? [[String: Any]])
    #expect(cases.count >= 19)

    for c in cases {
        let name = try #require(c["name"] as? String)
        let svg = try #require(c["svg"] as? String)
        let doc = svgToDocument(svg)

        let wantDepth = try #require(c["expected_max_depth"] as? Int)
        let gotDepth = maxContainerDepth(doc)
        #expect(gotDepth <= wantDepth, "\(name): container depth \(gotDepth) > \(wantDepth)")
        #expect(gotDepth == wantDepth, "\(name): container depth \(gotDepth) != \(wantDepth)")

        let wantNotice = try #require(c["expected_notice_deep_groups"] as? Bool)
        let gotParts = svgUnreadParts(svg)
        let gotNotice = gotParts.contains("deep_groups")
        #expect(gotNotice == wantNotice, "\(name): deep_groups notice mismatch")
        if let wantKinds = c["expected_notice_kinds"] as? [String] {
            #expect(gotParts == wantKinds, "\(name): notice kinds \(gotParts) != \(wantKinds)")
        }

        let walked = walkDocWithCtm(doc)
        let rects: [(Rect, Transform)] = walked.compactMap { elem, ctm in
            if case .rect(let r) = elem { return (r, ctm) }
            return nil
        }
        let texts: [Text] = walked.compactMap { elem, _ in
            if case .text(let t) = elem { return t }
            return nil
        }

        if let expRects = c["expected_rects"] as? [[String: Any]] {
            #expect(rects.count == expRects.count, "\(name): rect count mismatch")
            for (idx, ((r, ctm), exp)) in zip(rects, expRects).enumerated() {
                if let f = exp["fill"] as? String {
                    let got = r.fill.map { colorToHex($0.color) }
                    #expect(got == f, "\(name)[\(idx)]: fill mismatch")
                }
                if let s = exp["stroke"] as? String {
                    let got = r.stroke.map { colorToHex($0.color) }
                    #expect(got == s, "\(name)[\(idx)]: stroke mismatch")
                }
                if let sw = exp["stroke_width_pt"] as? Double {
                    let got = try #require(r.stroke?.width, "\(name)[\(idx)]: missing stroke")
                    #expect(abs(got - sw) < 1e-3, "\(name)[\(idx)]: stroke_width=\(got), want \(sw)")
                }
                if let op = exp["opacity"] as? Double {
                    #expect(abs(r.opacity - op) < 1e-4, "\(name)[\(idx)]: opacity=\(r.opacity), want \(op)")
                }
                if let v = exp["visibility"] as? String {
                    #expect(visName(r.visibility) == v, "\(name)[\(idx)]: visibility mismatch")
                }
                if let hm = exp["has_mask"] as? Bool {
                    #expect((r.mask != nil) == hm, "\(name)[\(idx)]: has_mask mismatch")
                }
                if let wxWant = exp["world_x"] as? Double {
                    let (wx, wy, ww, wh) = rectWorldBbox(r, ctm)
                    let wyWant = try #require(exp["world_y"] as? Double)
                    let wwWant = try #require(exp["world_w"] as? Double)
                    let whWant = try #require(exp["world_h"] as? Double)
                    #expect(abs(wx - wxWant) < 1e-2, "\(name)[\(idx)]: world_x=\(wx), want \(wxWant)")
                    #expect(abs(wy - wyWant) < 1e-2, "\(name)[\(idx)]: world_y=\(wy), want \(wyWant)")
                    #expect(abs(ww - wwWant) < 1e-2, "\(name)[\(idx)]: world_w=\(ww), want \(wwWant)")
                    #expect(abs(wh - whWant) < 1e-2, "\(name)[\(idx)]: world_h=\(wh), want \(whWant)")
                }
            }
        }

        if let expTexts = c["expected_texts"] as? [[String: Any]] {
            #expect(texts.count == expTexts.count, "\(name): text count mismatch")
            for (idx, (t, exp)) in zip(texts, expTexts).enumerated() {
                #expect(t.content == (exp["content"] as? String), "\(name)[\(idx)]: content")
                #expect(t.fontFamily == (exp["font_family"] as? String), "\(name)[\(idx)]: fontFamily")
                let fsWant = try #require(exp["font_size_pt"] as? Double)
                #expect(abs(t.fontSize - fsWant) < 1e-2, "\(name)[\(idx)]: fontSize=\(t.fontSize)")
                #expect(t.fontWeight == (exp["font_weight"] as? String), "\(name)[\(idx)]: fontWeight")
                #expect(t.fontStyle == (exp["font_style"] as? String), "\(name)[\(idx)]: fontStyle")
            }
        }

        if let ekg = c["expected_kept_group"] as? [String: Any] {
            let wantId = try #require(ekg["id"] as? String)
            let wantOp = try #require(ekg["opacity"] as? Double)
            let found: [Group] = walked.compactMap { elem, _ in
                if case .group(let g) = elem, g.id == wantId { return g }
                return nil
            }
            #expect(found.count == 1, "\(name): expected kept group id=\(wantId)")
            if let g = found.first {
                #expect(abs(g.opacity - wantOp) < 1e-4, "\(name): kept group opacity")
                if let hm = ekg["has_mask"] as? Bool {
                    #expect((g.mask != nil) == hm, "\(name): kept group has_mask mismatch")
                }
            }
        }

        if let tid = c["expected_use_target_id"] as? String {
            let hasRef = walked.contains { elem, _ in
                if case .live(.reference(let r)) = elem { return r.target.id == tid }
                return false
            }
            let hasSym = doc.symbols.contains { $0.id == tid }
            #expect(hasRef, "\(name): missing ReferenceElem targeting \(tid)")
            #expect(hasSym, "\(name): target id \(tid) not found in doc.symbols")
        }
    }
}

/// Row 615: 10,000 nested `<g>` must open, draw, save, print (PDF), and reopen cleanly.
@Test @MainActor func svgDeepGroups10000OpenSaveReopen() throws {
    let n = 10_000
    let svg = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 200 200\">"
        + String(repeating: "<g transform=\"translate(0.01, 0)\">", count: n)
        + "<rect x=\"0\" y=\"0\" width=\"20\" height=\"20\" fill=\"#ff0000\"/>"
        + String(repeating: "</g>", count: n)
        + "</svg>"

    #expect(svgUnreadParts(svg).contains("deep_groups"))
    let doc = svgToDocument(svg)
    #expect(maxContainerDepth(doc) <= 64)

    let rects: [(Rect, Transform)] = walkDocWithCtm(doc).compactMap { elem, ctm in
        if case .rect(let r) = elem { return (r, ctm) }
        return nil
    }
    #expect(rects.count == 1)
    if let (r, ctm) = rects.first {
        let (wx, _, ww, _) = rectWorldBbox(r, ctm)
        #expect(abs(wx - 75.0) < 0.2, "10k world_x=\(wx)")
        #expect(abs(ww - 15.0) < 0.1, "10k world_w=\(ww)")
    }

    let saved = documentToSvg(doc)
    #expect(!svgUnreadParts(saved).contains("deep_groups"))
    let pdf = documentToPdf(doc)
    #expect(pdf.starts(with: Data("%PDF-".utf8)), "10k PDF export failed")
    let reopened = svgToDocument(saved)
    #expect(maxContainerDepth(reopened) <= 64)
    let rRects: [(Rect, Transform)] = walkDocWithCtm(reopened).compactMap { elem, ctm in
        if case .rect(let r) = elem { return (r, ctm) }
        return nil
    }
    #expect(rRects.count == 1)
    if let (r, ctm) = rRects.first {
        let (rwx, _, rww, _) = rectWorldBbox(r, ctm)
        #expect(abs(rwx - 75.0) < 0.2, "reopened world_x=\(rwx)")
        #expect(abs(rww - 15.0) < 0.1, "reopened world_w=\(rww)")
    }

    // Tier-2 at scale: 10,000 non-Tier-1 groups carrying opacity & fill
    let opSvg = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 200 200\">"
        + String(repeating: "<g opacity=\"0.9999\" fill=\"#ff0000\">", count: n)
        + "<rect x=\"0\" y=\"0\" width=\"20\" height=\"20\"/>"
        + String(repeating: "</g>", count: n)
        + "</svg>"
    let opDoc = svgToDocument(opSvg)
    #expect(maxContainerDepth(opDoc) <= 64)

    // Deep <g> inside <defs> must also flatten safely
    let defsSvg = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 200 200\"><defs>"
        + String(repeating: "<g>", count: 1_000)
        + "<rect id=\"m\" x=\"0\" y=\"0\" width=\"10\" height=\"10\" fill=\"#ff0000\"/>"
        + String(repeating: "</g>", count: 1_000)
        + "</defs><use href=\"#m\"/></svg>"
    let defsDoc = svgToDocument(defsSvg)
    #expect(maxContainerDepth(defsDoc) <= 64)

    // Row 617: 10,000 nested <a>, <switch>, and <svg> must open, export PDF, save, and reopen cleanly.
    for tag in ["a", "switch", "svg"] {
        let cSvg = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 200 200\">"
            + String(repeating: "<\(tag)>", count: n)
            + "<rect x=\"1\" y=\"1\" width=\"5\" height=\"5\" fill=\"#ff0000\"/>"
            + String(repeating: "</\(tag)>", count: n)
            + "</svg>"
        #expect(svgUnreadParts(cSvg).contains("deep_groups"), "10k <\(tag)> missing deep_groups notice")
        let cDoc = svgToDocument(cSvg)
        #expect(maxContainerDepth(cDoc) <= 64, "10k <\(tag)> depth > 64")
        let cRects = walkDocWithCtm(cDoc).filter { if case .rect = $0.0 { return true }; return false }
        #expect(cRects.count == 1, "10k <\(tag)> rect count")
        let cPdf = documentToPdf(cDoc)
        #expect(cPdf.starts(with: Data("%PDF-".utf8)), "10k <\(tag)> PDF export failed")
        let cSaved = documentToSvg(cDoc)
        #expect(!svgUnreadParts(cSaved).contains("deep_groups"), "10k <\(tag)> saved still deep")
        let cReopened = svgToDocument(cSaved)
        #expect(maxContainerDepth(cReopened) <= 64)
        let rRects = walkDocWithCtm(cReopened).filter { if case .rect = $0.0 { return true }; return false }
        #expect(rRects.count == 1, "10k <\(tag)> reopened rect count")
    }
}

/// Row 574: shipped-app open, paint (`CGContext` bitmap), click (`docHitTest` +
/// `docHitTestDeep`), PDF, and save/reopen on 10,000 nested `<g>`, 64 kept real
/// `<g>` (transform, opacity/drawApart, clipPath), `<use>` expansion chains
/// (expanded & live), and 10,000 nested non-container tags.
@Test @MainActor func svgRow574OpenPaintClickSaveDeepGroupsAndUseChains() throws {
    let h = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"64pt\" height=\"64pt\" viewBox=\"0 0 64 64\">"
    let leaf = "<rect x=\"10\" y=\"10\" width=\"20\" height=\"20\" fill=\"rgb(255,0,0)\" stroke=\"none\"/>"
    let sib = "<rect x=\"50\" y=\"50\" width=\"1\" height=\"1\" fill=\"rgb(0,0,255)\" stroke=\"none\"/>"

    func check(_ label: String, _ svg: String, expectHit: Bool) throws {
        let doc = svgToDocument(svg)
        #expect(maxContainerDepth(doc) <= 64, "\(label): depth > 64")
        let w = 64, hh = 64
        var buf = [UInt8](repeating: 0, count: w * hh * 4)
        let ctx = try #require(CGContext(
            data: &buf, width: w, height: hh, bitsPerComponent: 8, bytesPerRow: w * 4,
            space: CGColorSpaceCreateDeviceRGB(),
            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
        ))
        // Flip y to match canvas coordinates (origin top-left).
        ctx.translateBy(x: 0, y: CGFloat(hh))
        ctx.scaleBy(x: 1, y: -1)
        withCanvasRefResolver(DocResolver(doc)) {
            for layer in doc.layers {
                drawElement(ctx, .layer(layer))
            }
        }
        if expectHit {
            let alpha = buf[(15 * w + 15) * 4 + 3]
            #expect(alpha > 0, "\(label): painted rect at (15,15) had alpha 0")
            let reg = registerDocument(doc)
            defer { _ = reg }
            let h1 = docHitTest(15, 15)
            let h2 = docHitTestDeep(15, 15)
            if case .path = h1 {} else { Issue.record("\(label): docHitTest missed: \(h1)") }
            if case .path = h2 {} else { Issue.record("\(label): docHitTestDeep missed: \(h2)") }
        }
        let pdf = documentToPdf(doc)
        #expect(pdf.starts(with: Data("%PDF-".utf8)), "\(label): PDF export failed")
        let saved = documentToSvg(doc)
        #expect(!saved.isEmpty, "\(label): save empty")
    }

    // 1. 10,000 nested <g>
    try check("10k_g", h + String(repeating: "<g>", count: 10_000) + leaf + String(repeating: "</g>", count: 10_000) + "</svg>", expectHit: true)

    // 2. 64 kept real <g> with transform, opacity (drawApart), and clip-path
    try check("64_tf_g",
              h + String(repeating: "<g transform=\"translate(0,0)\">", count: 64) + leaf
                + String(repeating: sib + "</g>", count: 64) + "</svg>",
              expectHit: true)
    try check("64_opacity_g",
              h + String(repeating: "<g opacity=\"0.995\">", count: 64) + leaf
                + String(repeating: sib + "</g>", count: 64) + "</svg>",
              expectHit: true)
    try check("64_clip_g",
              h + "<defs><clipPath id=\"c\"><rect x=\"0\" y=\"0\" width=\"64\" height=\"64\"/></clipPath></defs>"
                + String(repeating: "<g clip-path=\"url(#c)\">", count: 64) + leaf
                + String(repeating: sib + "</g>", count: 64) + "</svg>",
              expectHit: true)

    // 3. Expanded <use> chain (50 x 45 = 2,250 groups after settle)
    var defsExp = "<g id=\"v0\" opacity=\"0.999\">" + String(repeating: "<g opacity=\"0.999\">", count: 45)
        + "<rect x=\"10\" y=\"10\" width=\"20\" height=\"20\"/>" + sib + String(repeating: "</g>", count: 45) + "</g>"
    for i in 1..<50 {
        defsExp += "<g id=\"v\(i)\" opacity=\"0.999\">" + String(repeating: "<g opacity=\"0.999\">", count: 45)
            + "<use href=\"#v\(i - 1)\"/>" + sib + String(repeating: "</g>", count: 45) + "</g>"
    }
    try check("use_expand_opacity", h + "<defs>" + defsExp + "</defs><use href=\"#v49\"/></svg>", expectHit: true)

    // 4. Live self-painted <use> chain (30 x 58 = 1,740 effective depth)
    var defsLive = "<g id=\"s0\" opacity=\"0.999\">" + String(repeating: "<g opacity=\"0.999\">", count: 58)
        + leaf + sib + String(repeating: "</g>", count: 58) + "</g>"
    for i in 1..<31 {
        defsLive += "<g id=\"s\(i)\" opacity=\"0.999\">" + String(repeating: "<g opacity=\"0.999\">", count: 58)
            + "<use href=\"#s\(i - 1)\"/>" + sib + String(repeating: "</g>", count: 58) + "</g>"
    }
    try check("live_use_1800", h + "<defs>" + defsLive + "</defs><use href=\"#s30\"/></svg>", expectHit: true)

    // 5. 10,000 nested non-container tags (<defs>, <foo>, <symbol>, <tspan>)
    for tag in ["defs", "foo", "symbol"] {
        try check("10k_\(tag)",
                  h + String(repeating: "<\(tag)>", count: 10_000) + leaf + String(repeating: "</\(tag)>", count: 10_000) + "</svg>",
                  expectHit: false)
    }
    try check("10k_tspan",
              h + "<text>" + String(repeating: "<tspan>", count: 10_000) + "hi" + String(repeating: "</tspan>", count: 10_000) + "</text></svg>",
              expectHit: false)
}

/// Row 607 PR A: `svg_clips/clip_paths.json` — `<clipPath>` on opening and saved `<mask>` round-trip.
/// Runs `@MainActor` like `svgDeepGroupsCorpus`: a kept copy's box is read from what its
/// `<g>` holds, so the 60-deep nest here takes the stack that a plain nest takes (4.6 MB in
/// a debug build), and a cooperative test thread has 512 KB.
@Test @MainActor func svgClipPathsCorpus() throws {
    let root = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    let data = try Data(contentsOf: root.appendingPathComponent("test_fixtures").appendingPathComponent("svg_clips/clip_paths.json"))
    let fixture = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
    let cases = try #require(fixture["clip_cases"] as? [[String: Any]])
    #expect(cases.count >= 12)

    func elemKind(_ e: Element) -> String {
        switch e {
        case .rect: return "rect"
        case .ellipse: return "ellipse"
        case .path: return "path"
        case .text: return "text"
        case .group: return "group"
        case .layer: return "layer"
        case .live(.reference): return "reference"
        default: return "other"
        }
    }

    func findWithParent(_ nodes: [Element], _ id: String, parent: Element? = nil) -> (Element, Element?)? {
        for n in nodes {
            if n.id == id { return (n, parent) }
            let kids: [Element]
            switch n {
            case .layer(let l): kids = l.children
            case .group(let g): kids = g.children
            default: kids = []
            }
            if let found = findWithParent(kids, id, parent: n) { return found }
        }
        return nil
    }

    func assertWhiteOpaqueFillOnly(_ e: Element, _ label: String) {
        #expect(e.id == nil, "\(label): clip subtree element must have id=nil, got \(String(describing: e.id))")
        if case .group(let g) = e {
            for c in g.children { assertWhiteOpaqueFillOnly(c, label) }
            return
        }
        let fill: Fill?
        let stroke: Stroke?
        switch e {
        case .rect(let v): fill = v.fill; stroke = v.stroke
        case .ellipse(let v): fill = v.fill; stroke = v.stroke
        case .path(let v): fill = v.fill; stroke = v.stroke
        case .polygon(let v): fill = v.fill; stroke = v.stroke
        case .polyline(let v): fill = v.fill; stroke = v.stroke
        case .text(let v): fill = v.fill; stroke = v.stroke
        case .live(.reference(let v)): fill = v.fill; stroke = v.stroke
        default: fill = nil; stroke = nil
        }
        guard let f = fill else { Issue.record("\(label): clip leaf missing fill"); return }
        let (r, g, b, _) = f.color.toRgba()
        let gotRgb: [Int] = [Int((r * 255).rounded()), Int((g * 255).rounded()), Int((b * 255).rounded())]
        #expect(gotRgb == [255, 255, 255], "\(label): clip leaf fill not white")
        #expect(abs(f.opacity - 1.0) < 1e-6, "\(label): clip leaf fill opacity != 1")
        #expect(stroke == nil, "\(label): clip leaf must have stroke=nil")
        #expect(abs(e.opacity - 1.0) < 1e-6, "\(label): clip leaf opacity != 1")
    }

    for c in cases {
        let name = try #require(c["name"] as? String)
        let svg = try #require(c["svg"] as? String)
        let targetId = try #require(c["target_id"] as? String)
        let doc = svgToDocument(svg)
        guard let (elem, parent) = findWithParent(doc.layers.map { .layer($0) }, targetId) else {
            Issue.record("\(name): target id=\(targetId) not found"); continue
        }
        // No kind: nothing clips it.
        if c["expect_subtree_kind"] is NSNull {
            #expect(elem.mask == nil, "\(name): clipped")
            continue
        }
        let mask = try #require(elem.mask, "\(name): element mask missing")
        #expect(mask.clip && !mask.invert && !mask.disabled && mask.linked, "\(name): unexpected mask flags")
        let sub = mask.subtreeElement
        #expect(elemKind(sub) == (c["expect_subtree_kind"] as? String), "\(name): subtree kind")
        assertWhiteOpaqueFillOnly(sub, name)

        if let wantTf = c["expect_subtree_transform"] as? [Double] {
            let tf = try #require(sub.transform, "\(name): subtree transform missing")
            let gotTf = [tf.a, tf.b, tf.c, tf.d, tf.e, tf.f]
            for (i, (gv, wv)) in zip(gotTf, wantTf).enumerated() {
                #expect(abs(gv - wv) < 1e-3, "\(name): tf[\(i)]=\(gv), expected \(wv)")
            }
        }
        if (c["expect_subtree_no_transform"] as? Bool) == true {
            #expect(sub.transform == nil, "\(name): expected subtree transform nil")
        }
        if (c["expect_inner_child_has_mask"] as? Bool) == true {
            guard case .group(let g) = sub, let first = g.children.first else {
                Issue.record("\(name): expected non-empty Group for inner child"); continue
            }
            #expect(first.mask != nil, "\(name): inner child mask missing")
        }
        if let wantItf = c["expect_inner_child_transform"] as? [Double] {
            guard case .group(let g) = sub, let first = g.children.first else {
                Issue.record("\(name): expected non-empty Group for inner child"); continue
            }
            let itf = try #require(first.transform, "\(name): inner child transform missing")
            let gotItf = [itf.a, itf.b, itf.c, itf.d, itf.e, itf.f]
            for (i, (gv, wv)) in zip(gotItf, wantItf).enumerated() {
                #expect(abs(gv - wv) < 1e-3, "\(name): inner_tf[\(i)]=\(gv), expected \(wv)")
            }
        }
        if let fr = c["expect_fill_rule"] as? String {
            let targetLeaf: Element
            if case .group(let g) = sub, g.children.count == 1 {
                targetLeaf = g.children[0]
            } else {
                targetLeaf = sub
            }
            guard case .path(let p) = targetLeaf else { Issue.record("\(name): expected path for fill_rule"); continue }
            let want: FillRule = fr == "evenodd" ? .evenodd : .nonzero
            #expect(p.fillRule == want, "\(name): fill_rule")
        }
        if case .group(let g) = sub {
            #expect(g.children.count == (c["expect_child_count"] as? Int), "\(name): group child count")
        }
        if (c["expect_nested_mask"] as? Bool) == true {
            #expect(sub.mask != nil, "\(name): nested clipPath mask missing on subtree")
        }
        if (c["expect_wrapped_in_group_without_id"] as? Bool) == true {
            let p = try #require(parent, "\(name): expected outer Group wrapper")
            #expect(elemKind(p) == "group", "\(name): expected outer group")
            #expect(p.id == nil, "\(name): outer Group must have id=nil")
            let pm = try #require(p.mask, "\(name): outer Group missing mask")
            let psub = pm.subtreeElement
            #expect(elemKind(psub) == (c["expect_outer_mask_kind"] as? String), "\(name): outer mask kind")
        }
    }
}

@Test func svgSavedMasksRoundtrip() throws {
    let enabledMask = Mask(
        subtreeElement: .rect(Rect(x: 15, y: 15, width: 45, height: 45, fill: Fill(color: .white))),
        clip: true, invert: false, disabled: false, linked: true, unlinkTransform: nil
    )
    let disabledMask = Mask(
        subtreeElement: .ellipse(Ellipse(cx: 45, cy: 45, rx: 20, ry: 20, fill: Fill(color: Color(r: 0.5, g: 0.5, b: 0.5)))),
        clip: false, invert: true, disabled: true, linked: false,
        unlinkTransform: Transform(a: 1, b: 0, c: 0, d: 1, e: 7.5, f: 15.0)
    )
    let doc = Document(layers: [Layer(children: [
        .rect(Rect(x: 0, y: 0, width: 90, height: 90, fill: Fill(color: Color(r: 1, g: 0, b: 0)), mask: enabledMask, id: "r1")),
        .rect(Rect(x: 0, y: 0, width: 90, height: 90, fill: Fill(color: Color(r: 0, g: 0, b: 1)), mask: disabledMask, id: "r2")),
    ])])
    let svg = documentToSvg(doc)
    #expect(svg.contains("<mask id=\"jas-m1\""), "missing <mask> def")
    #expect(svg.contains("mask=\"url(#jas-m1)\""), "missing standard mask= on enabled element")
    #expect(svg.contains("jas:mask=\"url(#jas-m2)\""), "missing jas:mask= on disabled element")
    #expect(!svg.replacingOccurrences(of: "jas:mask=\"url(#jas-m2)\"", with: "").contains("mask=\"url(#jas-m2)\""),
            "disabled mask must not emit standard mask=")
    let reopened = svgToDocument(svg)
    let r1 = try #require(reopened.layers.first?.children.first(where: { $0.id == "r1" }))
    let r2 = try #require(reopened.layers.first?.children.first(where: { $0.id == "r2" }))
    let m1 = try #require(r1.mask)
    #expect(m1.clip && !m1.invert && !m1.disabled && m1.linked)
    if case .rect = m1.subtreeElement {} else { Issue.record("r1 mask subtree not rect") }
    let m2 = try #require(r2.mask)
    #expect(!m2.clip && m2.invert && m2.disabled && !m2.linked)
    let tf = try #require(m2.unlinkTransform)
    #expect(abs(tf.e - 7.5) < 1e-3 && abs(tf.f - 15.0) < 1e-3)
    if case .ellipse = m2.subtreeElement {} else { Issue.record("r2 mask subtree not ellipse") }

    // Old jas files without masks open unchanged and re-save with no <mask>.
    let legacy = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:inkscape=\"http://www.inkscape.org/namespaces/inkscape\" viewBox=\"0 0 100 100\" width=\"100\" height=\"100\">\n  <g inkscape:groupmode=\"layer\" inkscape:label=\"Layer 1\">\n    <rect x=\"10\" y=\"10\" width=\"40\" height=\"40\" fill=\"rgb(255,0,0)\" stroke=\"none\" id=\"old_r\"/>\n  </g>\n</svg>"
    let legacyDoc = svgToDocument(legacy)
    let oldR = try #require(legacyDoc.layers.first?.children.first(where: { $0.id == "old_r" }))
    #expect(oldR.mask == nil)
    let legacyOut = documentToSvg(legacyDoc)
    #expect(!legacyOut.contains("<mask") && !legacyOut.contains("mask="))
}

@Test func nestedSvgAndBoxedSymbolViewportClip() throws {
    func findId(_ nodes: [Element], _ id: String) -> Element? {
        for n in nodes {
            if n.id == id { return n }
            let kids: [Element]
            switch n {
            case .layer(let l): kids = l.children
            case .group(let g): kids = g.children
            default: kids = []
            }
            if let found = findId(kids, id) { return found }
        }
        return nil
    }

    let vis = svgToDocument(##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 200" width="200" height="200"><svg id="t" x="40" y="40" width="80" height="80" overflow="visible"><rect x="-20" y="-20" width="160" height="160" fill="#e00"/></svg></svg>"##)
    let vt = try #require(findId(vis.layers.map { .layer($0) }, "t"))
    #expect(vt.mask == nil, "overflow=visible must not clip")

    let meet = svgToDocument(##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 200" width="200" height="200"><svg id="t" x="20" y="40" width="160" height="80" viewBox="0 0 40 40"><rect x="-30" y="0" width="100" height="40" fill="#e00"/></svg></svg>"##)
    let mt = try #require(findId(meet.layers.map { .layer($0) }, "t"))
    let mm = try #require(mt.mask)
    if case .rect(let r) = mm.subtreeElement {
        #expect(abs(r.x - (-15.0)) < 1e-3 && abs(r.y) < 1e-3 && abs(r.width - 60.0) < 1e-3 && abs(r.height - 30.0) < 1e-3)
    } else {
        Issue.record("expected rect clip subtree")
    }

    let sym = svgToDocument(##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 200" width="200" height="200"><defs><symbol id="s" viewBox="0 0 40 40"><rect x="-10" y="-10" width="80" height="80" fill="#e00"/></symbol></defs><use id="t" href="#s" x="40" y="40" width="80" height="80"/></svg>"##)
    let st = try #require(findId(sym.layers.map { .layer($0) }, "t"))
    let sm = try #require(st.mask)
    if case .rect(let r) = sm.subtreeElement {
        #expect(abs(r.width - 30.0) < 1e-3 && abs(r.height - 30.0) < 1e-3)
    } else {
        Issue.record("expected rect clip subtree on boxed symbol")
    }

    let symVis = svgToDocument(##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 200" width="200" height="200"><defs><symbol id="s" viewBox="0 0 40 40" overflow="visible"><rect x="-10" y="-10" width="80" height="80" fill="#e00"/></symbol></defs><use id="t" href="#s" x="40" y="40" width="80" height="80"/></svg>"##)
    let svt = try #require(findId(symVis.layers.map { .layer($0) }, "t"))
    #expect(svt.mask == nil, "symbol overflow=visible must not clip")

    let symWh = svgToDocument(##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 200" width="200" height="200"><defs><symbol id="s"><rect x="-20" y="-20" width="160" height="160" fill="#e00"/></symbol></defs><use id="t" href="#s" x="40" y="40" width="80" height="80"/></svg>"##)
    let swh = try #require(findId(symWh.layers.map { .layer($0) }, "t"))
    let swhm = try #require(swh.mask)
    if case .rect(let r) = swhm.subtreeElement {
        #expect(abs(r.width - 60.0) < 1e-3 && abs(r.height - 60.0) < 1e-3)
    } else {
        Issue.record("expected rect clip subtree on sized symbol")
    }

    let zero = svgToDocument(##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 200" width="200" height="200"><svg id="t" x="40" y="40" width="0" height="80"><rect width="80" height="80" fill="#e00"/></svg></svg>"##)
    let zt = try #require(findId(zero.layers.map { .layer($0) }, "t"))
    let zm = try #require(zt.mask)
    if case .group(let g) = zm.subtreeElement {
        #expect(g.children.isEmpty)
    } else {
        Issue.record("expected empty group clip subtree for zero-width nested svg")
    }
}

/// Row 627: an unsized no-viewBox `<symbol>` clips to `[0, 0, 100%, 100%]` when
/// its drawing crosses the edge (unless `overflow` is `visible` or `auto`), and
/// leaves in-bounds symbols folded with no added group or mask.
@Test func row627UnsizedSymbolClipsOnlyWhenCrossingViewport() throws {
    func findId(_ nodes: [Element], _ id: String) -> Element? {
        for n in nodes {
            if n.id == id { return n }
            let kids: [Element]
            switch n {
            case .layer(let l): kids = l.children
            case .group(let g): kids = g.children
            default: kids = []
            }
            if let hit = findId(kids, id) { return hit }
        }
        return nil
    }
    let neg = svgToDocument(##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100" width="100" height="100"><defs><symbol id="s"><rect x="-10" y="-10" width="60" height="60" fill="#000"/></symbol></defs><use id="t" href="#s" x="30" y="30"/></svg>"##)
    let nt = try #require(findId(neg.layers.map { .layer($0) }, "t"))
    let nm = try #require(nt.mask, "unsized symbol crossing origin must clip")
    if case .rect(let r) = nm.subtreeElement {
        #expect(abs(r.x) < 1e-3 && abs(r.y) < 1e-3 && abs(r.width - 75.0) < 1e-3 && abs(r.height - 75.0) < 1e-3)
    } else {
        Issue.record("expected [0,0,75,75] pt rect clip subtree")
    }

    let far = svgToDocument(##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100" width="100" height="100"><defs><symbol id="s"><rect x="50" y="10" width="80" height="20" fill="#000"/></symbol></defs><use id="t" href="#s" transform="scale(0.5)"/></svg>"##)
    let ft = try #require(findId(far.layers.map { .layer($0) }, "t"))
    let fm = try #require(ft.mask, "unsized symbol crossing far edge must clip")
    if case .rect(let r) = fm.subtreeElement {
        #expect(abs(r.width - 75.0) < 1e-3 && abs(r.height - 75.0) < 1e-3)
    } else {
        Issue.record("expected rect clip subtree on far-edge symbol")
    }

    for ov in ["visible", "auto"] {
        let raw = ##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100" width="100" height="100"><defs><symbol id="s" overflow="OV"><rect x="-10" y="-10" width="60" height="60" fill="#000"/></symbol></defs><use id="t" href="#s" x="30" y="30"/></svg>"##
            .replacingOccurrences(of: "OV", with: ov)
        let doc = svgToDocument(raw)
        let el = try #require(findId(doc.layers.map { .layer($0) }, "t"))
        #expect(el.mask == nil, "overflow=\(ov) must not clip")
    }

    let fit = svgToDocument(##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100" width="100" height="100"><defs><symbol id="s"><path d="M 10 10 L 30 10 L 30 30 Z" fill="#000"/></symbol></defs><use id="t" href="#s" x="20" y="20"/></svg>"##)
    let fitEl = try #require(findId(fit.layers.map { .layer($0) }, "t"))
    #expect(fitEl.mask == nil, "in-bounds unsized symbol must not gain a mask")
    if case .path = fitEl {
        // expected bare Path
    } else {
        Issue.record("in-bounds single-child unsized symbol must fold to bare Path, got \(fitEl)")
    }

    let roundJoin = svgToDocument(##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100" width="100" height="100"><defs><symbol id="s"><rect x="15" y="15" width="70" height="70" fill="none" stroke="#000" stroke-width="10" stroke-linejoin="round" stroke-miterlimit="10"/></symbol></defs><use id="t" href="#s"/></svg>"##)
    let rjEl = try #require(findId(roundJoin.layers.map { .layer($0) }, "t"))
    #expect(rjEl.mask == nil, "round-join stroke well inside edge must not clip")
}

/// Rows 638 and 642: `svg_css/spellings.json`, two spellings of one drawing.
/// Runs `@MainActor`, on the 8 MB stack that File > Open has: some drawings
/// nest 64 groups, and a thread of the test pool has 512 KB.
@Test @MainActor func svgSpellingsCorpus() throws {
    let root = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    let data = try Data(contentsOf: root.appendingPathComponent("test_fixtures").appendingPathComponent("svg_css/spellings.json"))
    let json = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
    let cases = try #require(json["cases"] as? [[String: Any]])
    #expect(cases.count >= 540)
    for c in cases {
        let name = try #require(c["name"] as? String)
        let got = documentToTestJson(svgToDocument(try #require(c["svg"] as? String)))
        let want = documentToTestJson(svgToDocument(try #require(c["twin"] as? String)))
        #expect(got == want, "\(name)")
    }
}

/// Row 900: a pattern is not read, and its line stays, in black; a link to nothing has none.
@Test func aStrokeWithAPatternKeepsItsLine() {
    func said(_ src: String) -> [String] {
        svgToDocument(src).layers[0].children.compactMap { e in
            guard case .rect(let r) = e else { return nil }
            return r.stroke.map { "\($0.color == .black) \($0.width)" } ?? "none"
        }
    }
    #expect(said(##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:s="http://www.w3.org/2000/svg"><defs><g><pattern id="p 1" width="4" height="4"/></g><s:pattern id="q"/></defs><rect width="40" height="40" stroke-width="12" stroke="url(#p%201)"/><rect width="40" height="40" stroke-width="12" stroke="url(#q)"/><rect width="40" height="40" stroke-width="12" stroke="url(#no)"/></svg>"##) == ["true 9.0", "true 9.0", "none"])
    // The next file does not see the patterns of this one.
    #expect(said(##"<svg xmlns="http://www.w3.org/2000/svg"><rect width="40" height="40" stroke-width="12" stroke="url(#q)"/></svg>"##) == ["none"])
}

/// Row 763: translucent fill/stroke on a text or textPath range folds color alpha into opacity.
@Test func textRangeTranslucentColorFoldsAlphaIntoOpacity() throws {
    let src = #"<svg xmlns="http://www.w3.org/2000/svg" width="160" height="100"><text x="10" y="25" font-size="20" fill="rgba(0,0,200,.5)" stroke="rgba(0,0,200,.5)">A<tspan stroke-width="6" fill="rgba(9,9,9,.5)">B</tspan></text><text font-size="20" fill="rgba(0,0,200,.5)" stroke="rgba(0,0,200,.5)"><textPath path="M10 75 L150 75">C<tspan stroke-width="4" fill="rgba(9,9,9,.5)" stroke="rgba(200,0,0,.5)">D</tspan></textPath></text></svg>"#
    let doc = svgToDocument(src)
    let children = doc.layers[0].children
    guard case .text(let t) = children[0] else { Issue.record("expected Text"); return }
    let tf = try #require(t.fill)
    #expect(abs(tf.color.alpha - 1.0) < 1e-9 && abs(tf.opacity - 0.5) < 1e-9)
    let tsParent = try #require(t.stroke)
    #expect(abs(tsParent.color.alpha - 1.0) < 1e-9 && abs(tsParent.opacity - 0.5) < 1e-9)
    guard case .paint(let rf) = t.tspans[1].fill else { Issue.record("expected range fill"); return }
    #expect(abs(rf.color.alpha - 1.0) < 1e-9 && abs(rf.opacity - 0.5) < 1e-9)
    guard case .paint(let rs) = t.tspans[1].stroke else { Issue.record("expected range stroke"); return }
    #expect(abs(rs.color.alpha - 1.0) < 1e-9 && abs(rs.opacity - 0.5) < 1e-9)

    guard case .textPath(let tp) = children[1] else { Issue.record("expected TextPath"); return }
    guard case .paint(let tpf) = tp.tspans[1].fill else { Issue.record("expected textPath range fill"); return }
    #expect(abs(tpf.color.alpha - 1.0) < 1e-9 && abs(tpf.opacity - 0.5) < 1e-9)
    guard case .paint(let tps) = tp.tspans[1].stroke else { Issue.record("expected textPath range stroke"); return }
    #expect(abs(tps.color.alpha - 1.0) < 1e-9 && abs(tps.opacity - 0.5) < 1e-9)

    let saved1 = documentToSvg(doc)
    let saved2 = documentToSvg(svgToDocument(saved1))
    #expect(saved1 == saved2)
}

/// Row 798: `path="" href="#p"` stays empty (SVG 2), and `href="" xlink:href="#r"` does not report pattern unread.
@Test func textPathEmptyPathStaysEmptyAndEmptyHrefUnread() {
    let emptyPathSvg = ##"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100"><defs><path id="p" d="M10 60 H110"/></defs><text font-size="14"><textPath path="" href="#p">HI</textPath></text></svg>"##
    let doc = svgToDocument(emptyPathSvg)
    guard case .textPath(let tp) = doc.layers[0].children[0] else { Issue.record("expected TextPath"); return }
    #expect(tp.d.isEmpty)

    let unreadSvg = ##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="200" height="100"><defs><pattern id="pat" width="10" height="10"><rect width="10" height="10"/></pattern><rect id="r" width="20" height="20" fill="url(#pat)"/></defs><use href="" xlink:href="#r"/></svg>"##
    #expect(svgUnreadParts(unreadSvg).isEmpty)
}

/// Row 818: negative startOffset round-trips and spoofed `_jas_tp_offset_px` is ignored.
@Test func textPathNegativeStartOffsetAndSpoofGuard() throws {
    let negSvg = #"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100"><text x="-10" font-size="14"><textPath path="M15 40 L115 40">HIL</textPath></text></svg>"#
    let doc = svgToDocument(negSvg)
    guard case .textPath(let tp) = doc.layers[0].children[0] else { Issue.record("expected TextPath"); return }
    #expect(abs(tp.startOffset - (-0.1)) < 1e-9)
    let saved = documentToSvg(doc)
    #expect(saved.contains(#"startOffset="-10%""#))
    let doc2 = svgToDocument(saved)
    guard case .textPath(let tp2) = doc2.layers[0].children[0] else { Issue.record("expected TextPath"); return }
    #expect(abs(tp2.startOffset - (-0.1)) < 1e-9)

    let spoofSvg = #"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100"><text font-size="14"><textPath path="M15 40 L115 40" _jas_tp_offset_px="50">HIL</textPath></text></svg>"#
    let spoofDoc = svgToDocument(spoofSvg)
    guard case .textPath(let stp) = spoofDoc.layers[0].children[0] else { Issue.record("expected TextPath"); return }
    #expect(abs(stp.startOffset) < 1e-9)
}

/// Row 769: `startOffset` length scaling by `<path pathLength>` boundary cases.
@Test func textPathPathLengthBoundaryCases() throws {
    func firstTextPathOffset(_ elements: [Element]) -> Double? {
        for el in elements {
            switch el {
            case .textPath(let tp): return tp.startOffset
            case .group(let g): if let v = firstTextPathOffset(g.children) { return v }
            case .layer(let l): if let v = firstTextPathOffset(l.children) { return v }
            default: break
            }
        }
        return nil
    }

    let vbSvg = ##"<svg xmlns="http://www.w3.org/2000/svg" width="400" height="200" viewBox="0 0 200 100"><defs><path id="p" d="M15 30L105 30" pathLength="100"/></defs><text font-size="14"><textPath href="#p" startOffset="50">Hi</textPath></text></svg>"##
    let vbOff = try #require(firstTextPathOffset(svgToDocument(vbSvg).layers[0].children))
    #expect(abs(vbOff - 0.5) < 1e-9)

    let useSvg = ##"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100"><defs><path id="p" d="M15 30L105 30" pathLength="100"/><g id="g"><text font-size="14"><textPath href="#p" startOffset="25">Hi</textPath></text></g></defs><use href="#g"/></svg>"##
    let useOff = try #require(firstTextPathOffset(svgToDocument(useSvg).layers[0].children))
    #expect(abs(useOff - 0.25) < 1e-9)

    let dropSvg = ##"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100"><defs><path id="z" d="M15 30L105 30" pathLength="0"/><path id="tiny" d="M15 60L105 60" pathLength="1e-320"/></defs><text font-size="14" text-anchor="end"><textPath href="#z" startOffset="50">A</textPath></text><text font-size="14"><textPath href="#tiny" startOffset="50">B</textPath></text></svg>"##
    #expect(svgToDocument(dropSvg).layers[0].children.isEmpty)

    let spoofSvg = ##"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100"><text font-size="14"><textPath path="M15 30L105 30" _jas_path_len="100" startOffset="45">Hi</textPath></text></svg>"##
    let spoofOff = try #require(firstTextPathOffset(svgToDocument(spoofSvg).layers[0].children))
    #expect(abs(spoofOff - 0.5) < 1e-9)
}

/// Row 768: shared URL fragment decoding edge cases + unread-parts traversal.
@Test func linkFragmentIdEdgeCases() {
    #expect(linkFragmentId("") == nil)
    #expect(linkFragmentId("#") == nil)
    #expect(linkFragmentId("g") == nil)
    #expect(linkFragmentId("#g") == "g")
    #expect(linkFragmentId("  #g  ") == "g")
    #expect(linkFragmentId("##h") == "#h")
    #expect(linkFragmentId("#a%20b") == "a b")
    #expect(linkFragmentId("#a%2520b") == "a%20b")
    #expect(linkFragmentId("#%67") == "g")
    #expect(linkFragmentId("#%C3%A9") == "é")
    #expect(linkFragmentId("#%c3%a9") == "é")
    #expect(linkFragmentId("#é%20a") == "é a")
    #expect(linkFragmentId("#a%b") == "a%b")
    #expect(linkFragmentId("#a%") == "a%")
    #expect(linkFragmentId("#a%2") == "a%2")
    #expect(linkFragmentId("#a%2z") == "a%2z")
    #expect(linkFragmentId("#a+b") == "a+b")
    #expect(linkFragmentId("#g\nh") == "gh")
    #expect(linkFragmentId("#g\th") == "gh")
    #expect(linkFragmentId("#g\rh") == "gh")
    #expect(linkFragmentId("#a%\t20b") == "a b")
    #expect(linkFragmentId("#g%09h") == "g\th")
    #expect(linkFragmentId("# g") == " g")
    #expect(linkFragmentId("#g ") == "g")
    #expect(linkFragmentId("#g%20") == "g ")
    #expect(linkFragmentId("#%FF") == "\u{00ff}")
    #expect(linkFragmentId("#%C3%20") == "\u{00c3} ")
    // An id that ends in a tab is read back from its own attribute with a space there;
    // a carriage return is escaped as `&#13;` in `id="..."` so `linkTo` percent-encodes it as `%0D`.
    #expect(linkTo("a\t") == "#a%20" && linkTo("a\tb") == "#a\tb")
    #expect(linkTo("a\r") == "#a%0D" && linkTo("a\rb") == "#a%0Db" && linkTo("a%0Db") == "#a%250Db")
    #expect(linkFragmentId(linkTo("a\r")) == "a\r")
    #expect(linkFragmentId(linkTo("a\rb")) == "a\rb")
    #expect(linkFragmentId(linkTo("a%0Db")) == "a%0Db")
    #expect(linkFragmentId("#%EF%BB%BFa").map { Array($0.unicodeScalars) } == Array("\u{feff}a".unicodeScalars))
    let svg = ##"<svg xmlns="http://www.w3.org/2000/svg"><defs><pattern id="p 1" width="4" height="4"/><g id="u 1"><rect width="10" height="10" fill="url(#p%201)"/></g></defs><use href="#u%201"/></svg>"##
    #expect(svgUnreadParts(svg).contains("pattern"))
}

/// Row 707, `svg_css/family_names.json`: a name CSS cannot take bare is saved in
/// quotes, and read without them, in a text, a range of a text and a type on a path.
@Test func svgFamilyNamesCorpus() throws {
    let root = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    let data = try Data(contentsOf: root.appendingPathComponent("test_fixtures").appendingPathComponent("svg_css/family_names.json"))
    let json = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
    let saved = try #require(json["saved"] as? [[String: Any]]), read = try #require(json["read"] as? [[String: Any]])
    #expect(saved.count >= 23 && read.count >= 10)
    func inFamily(_ attribute: String) -> String {
        let f = attribute.replacingOccurrences(of: "&", with: "&amp;").replacingOccurrences(of: "\"", with: "&quot;")
        return ##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><text x="1" y="20" font-size="12" font-family="FAM">Hi</text><text x="1" y="40" font-size="12" font-family="Courier">a<tspan font-family="FAM">b</tspan></text><text font-size="12" font-family="FAM"><textPath path="M0,60 L90,60">Hi</textPath></text></svg>"##
            .replacingOccurrences(of: "FAM", with: f)
    }
    let plain = documentToTestJson(svgToDocument(inFamily("Zzz")))
    #expect(plain.components(separatedBy: "\"Zzz\"").count == 4)
    func wearing(_ family: String) throws -> String {
        let said = try JSONSerialization.data(withJSONObject: family, options: .fragmentsAllowed)
        return plain.replacingOccurrences(of: "\"Zzz\"", with: String(decoding: said, as: UTF8.self))
    }
    func parsed(_ s: String) throws -> NSDictionary {
        try #require(try JSONSerialization.jsonObject(with: Data(s.utf8)) as? NSDictionary)
    }
    for c in read {
        let attribute = try #require(c["attribute"] as? String), family = try #require(c["family"] as? String)
        #expect(try parsed(documentToTestJson(svgToDocument(inFamily(attribute)))) == parsed(wearing(family)), "read \(attribute)")
    }
    for c in saved {
        let attribute = try #require(c["attribute"] as? String), family = try #require(c["family"] as? String)
        let svg = documentToSvg(testJsonToDocument(try wearing(family)))
        let said = svg.components(separatedBy: " font-family=\"").dropFirst().map {
            String($0.prefix { $0 != "\"" }).replacingOccurrences(of: "&quot;", with: "\"")
                .replacingOccurrences(of: "&apos;", with: "'").replacingOccurrences(of: "&amp;", with: "&")
        }.filter { $0 != "Courier" }
        #expect(said == [attribute, attribute, attribute], "saved \(family)")
        #expect(try parsed(documentToTestJson(svgToDocument(svg))) == parsed(wearing(family)), "saved and opened \(family)")
    }
}

/// Row 796: `svg_symbols/live_uses.json`, a `<use>` that stays live only where its
/// source looks there as in its own place.
@Test @MainActor func svgLiveUsesCorpus() throws {
    let root = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    let data = try Data(contentsOf: root.appendingPathComponent("test_fixtures").appendingPathComponent("svg_symbols/live_uses.json"))
    let json = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
    let cases = try #require(json["cases"] as? [[String: Any]])
    #expect(cases.count >= 113)
    for c in cases {
        let name = try #require(c["name"] as? String)
        let got = documentToTestJson(svgToDocument(try #require(c["svg"] as? String)))
        let want = documentToTestJson(svgToDocument(try #require(c["twin"] as? String)))
        #expect(got == want, "\(name): differs from its twin")
        // Two sides that both lost their copy are alike: the name says where one lives.
        let read = try #require(try JSONSerialization.jsonObject(with: Data(got.utf8)) as? [String: Any])
        let layers = String(decoding: try JSONSerialization.data(withJSONObject: try #require(read["layers"])), as: UTF8.self)
        let named = name.contains("stays_live") || name.contains("stay_live") || name.hasSuffix("where_it_lands")
        #expect(layers.contains("\"type\":\"live\"") == named, "\(name)")
    }
}

/// Rows 627 and 641: `svg_symbols/unsized_symbols.json`, a symbol and what its `<use>` wears.
@Test func svgUnsizedSymbolsCorpus() throws {
    let root = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    let data = try Data(contentsOf: root.appendingPathComponent("test_fixtures").appendingPathComponent("svg_symbols/unsized_symbols.json"))
    let json = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
    let cases = try #require(json["cases"] as? [[String: Any]])
    #expect(cases.count >= 19)
    for c in cases {
        let name = try #require(c["name"] as? String)
        let got = documentToTestJson(svgToDocument(try #require(c["svg"] as? String)))
        let want = documentToTestJson(svgToDocument(try #require(c["twin"] as? String)))
        #expect(got == want, "\(name): differs from its twin")
    }
}

/// Item 37: `svg_css/css_transform.json` — CSS `transform`, `transform-origin`, `transform-box`.
@Test func svgCssTransformCorpus() throws {
    let root = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    let data = try Data(contentsOf: root.appendingPathComponent("test_fixtures").appendingPathComponent("svg_css/css_transform.json"))
    let json = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
    let cases = try #require(json["cases"] as? [[String: Any]])
    #expect(cases.count >= 143)
    for c in cases {
        let name = try #require(c["name"] as? String)
        let got = documentToTestJson(svgToDocument(try #require(c["svg"] as? String)))
        let want = documentToTestJson(svgToDocument(try #require(c["twin"] as? String)))
        #expect(got == want, "\(name): differs from its twin")
    }
}

/// Row 711: `svg_css/stroke_box.json` — `transform-box: stroke-box` stroke outline bounds.
@Test func svgCssStrokeBoxCorpus() throws {
    let root = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    let data = try Data(contentsOf: root.appendingPathComponent("test_fixtures").appendingPathComponent("svg_css/stroke_box.json"))
    let json = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
    let cases = try #require(json["cases"] as? [[String: Any]])
    #expect(cases.count >= 83)
    for c in cases {
        let name = try #require(c["name"] as? String)
        let got = documentToTestJson(svgToDocument(try #require(c["svg"] as? String)))
        let want = documentToTestJson(svgToDocument(try #require(c["twin"] as? String)))
        #expect(got == want, "\(name): differs from its twin")
    }
}

/// Row 619: `svg_css/css_cascade.json` — `<style>` cascade parity across ports.
@Test @MainActor func svgCssCascadeCorpus() throws {
    let root = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    let data = try Data(contentsOf: root.appendingPathComponent("test_fixtures").appendingPathComponent("svg_css/css_cascade.json"))
    let json = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
    let cases = try #require(json["cases"] as? [[String: Any]])
    #expect(cases.count >= 305)
    for c in cases {
        let name = try #require(c["name"] as? String)
        let got = documentToTestJson(svgToDocument(try #require(c["svg"] as? String)))
        let want = documentToTestJson(svgToDocument(try #require(c["twin"] as? String)))
        #expect(got == want, "\(name): parsed stylesheet differs from attribute-only twin")
    }
}

/// Row 779: wide and deeply nested `data:text/css` `@import` chains stay bounded.
@Test func cssImportDataCostBounded() {
    var wide = ""
    for i in 1...80 {
        let hex = String(format: "%02x", i)
        wide += "@import url(\"data:text/css,rect{fill:%23\(hex)0000}\");"
    }
    let svgWide = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"60\" height=\"40\"><style>\(wide)</style><rect x=\"2\" y=\"2\" width=\"16\" height=\"16\"/></svg>"
    let docWide = svgToDocument(svgWide)
    #expect(docWide.layers[0].children.count == 1)
    var inner = "rect{fill:#0000ff}"
    for _ in 0..<20 {
        let enc = inner.replacingOccurrences(of: "%", with: "%25").replacingOccurrences(of: "\"", with: "%22")
        inner = "@import url(\"data:text/css,\(enc)\");"
    }
    let svgDeep = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"60\" height=\"40\"><style>\(inner)rect{fill:#00aa00}</style><rect x=\"2\" y=\"2\" width=\"16\" height=\"16\"/></svg>"
    let docDeep = svgToDocument(svgDeep)
    #expect(docDeep.layers[0].children.count == 1)
}

/// Row 799: the 65,536-byte var() expansion budget counts UTF-8 bytes consistently across all three ports.
@Test func cssVarBudgetCountsUtf8Bytes() {
    let base = "," + String(repeating: "\u{00e9}", count: 15) + ","
    let decls = "--a:\(base);--b:var(--a)var(--a)var(--a)var(--a);--c:var(--b)var(--b)var(--b)var(--b);"
        + "--d:var(--c)var(--c)var(--c)var(--c);--e:var(--d)var(--d)var(--d)var(--d);"
        + "--f:var(--e)var(--e)var(--e)var(--e);--h:var(--f)var(--f);--g:var(--f)var(--f)var(--f);"
    let svg = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"60\" height=\"40\">"
        + "<rect x=\"4\" y=\"4\" width=\"16\" height=\"16\" fill=\"#c00\" style=\"\(decls)fill:var(--g,#0a0)\"/>"
        + "<rect x=\"28\" y=\"4\" width=\"16\" height=\"16\" fill=\"#c00\" style=\"\(decls)fill:var(--h,#0a0)\"/>"
        + "</svg>"
    let twin = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"60\" height=\"40\">"
        + "<rect x=\"4\" y=\"4\" width=\"16\" height=\"16\" fill=\"#0a0\"/>"
        + "<rect x=\"28\" y=\"4\" width=\"16\" height=\"16\" fill=\"#000\"/>"
        + "</svg>"
    #expect(documentToTestJson(svgToDocument(svg)) == documentToTestJson(svgToDocument(twin)))
}

/// Row 742 v2: deep CSS nesting (`g{` x25, `& &{` x25, `&,&{` x18) and
/// 2,000 cascade layers over 300 rects must stay bounded without exponential blowup.
/// Runs `@MainActor`: nests 100 `<g>` groups.
@Test @MainActor func cssNestingAndLayersCostBounded() {
    let t0 = Date()
    let deepG = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"60\" height=\"40\"><style>"
        + String(repeating: "g{", count: 25) + "rect{fill:#ff0000}" + String(repeating: "}", count: 25)
        + "</style>" + String(repeating: "<g>", count: 100) + "<rect width=\"1\" height=\"1\"/>" + String(repeating: "</g>", count: 100)
        + "</svg>"
    #expect(documentToTestJson(svgToDocument(deepG)).contains("\"r\":1.0"))

    let ampDesc = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"60\" height=\"40\"><style><![CDATA[g{"
        + String(repeating: "& &{", count: 25) + "rect{fill:#ff0000}" + String(repeating: "}", count: 26)
        + "]]></style>" + String(repeating: "<g>", count: 40) + "<rect width=\"1\" height=\"1\"/>" + String(repeating: "</g>", count: 40)
        + "</svg>"
    #expect(documentToTestJson(svgToDocument(ampDesc)).contains("\"r\":1.0"))

    let ampList = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"60\" height=\"40\"><style><![CDATA[g{"
        + String(repeating: "&,&{", count: 18) + "rect{fill:#ff0000}" + String(repeating: "}", count: 19)
        + "]]></style>" + String(repeating: "<g>", count: 3) + "<rect width=\"1\" height=\"1\"/>" + String(repeating: "</g>", count: 3)
        + "</svg>"
    #expect(documentToTestJson(svgToDocument(ampList)).contains("\"r\":1.0"))

    // The selector around a rule stands in it once for each `&`: 3^18 readings, if each is read again.
    for nest in ["&,&,&{", "&&&{"] {
        let shared = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"60\" height=\"40\"><style><![CDATA[rect{"
            + String(repeating: nest, count: 18) + "fill:#ff0000" + String(repeating: "}", count: 19)
            + "]]></style><rect width=\"1\" height=\"1\"/></svg>"
        #expect(documentToTestJson(svgToDocument(shared)).contains("\"r\":1.0"), "\(nest)")
    }

    let layersCss = (0..<2000).map { "@layer a\($0){rect{fill:#ff0000}}" }.joined()
    let manyLayers = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"60\" height=\"40\"><style>\(layersCss)</style>"
        + String(repeating: "<rect width=\"1\" height=\"1\"/>", count: 300) + "</svg>"
    #expect(documentToTestJson(svgToDocument(manyLayers)).contains("\"r\":1.0"))

    let elapsed = Date().timeIntervalSince(t0)
    #expect(elapsed < 10.0, "CSS nesting/layers stress took \(elapsed)s (limit 10.0s)")
}

/// Row 741: long combinator chains and repeated `~` / descendant selectors
/// must stay O(N) per step without blowing the call stack.
/// Runs `@MainActor`: one drawing nests 100 groups (see `svgSpellingsCorpus`).
@Test @MainActor func cssSelectorCombinatorCostAndDepthBounded() {
    let t0 = Date()
    let chainSel = Array(repeating: "rect", count: 2000).joined(separator: "+")
    let rects2000 = String(repeating: "<rect width=\"1\" height=\"1\"/>", count: 2000)
    let deepChain = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"60\" height=\"40\"><style>\(chainSel){fill:#ff0000}</style>\(rects2000)</svg>"
    _ = svgToDocument(deepChain)

    let rects300 = String(repeating: "<rect width=\"1\" height=\"1\"/>", count: 300)
    let sibStress = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"60\" height=\"40\"><style>.no~rect~rect~rect~rect{fill:#ff0000}</style>\(rects300)</svg>"
    _ = svgToDocument(sibStress)

    let descStress = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"60\" height=\"40\"><style>.no g g g g rect{fill:#ff0000}</style>"
        + String(repeating: "<g>", count: 100)
        + "<rect width=\"1\" height=\"1\"/>"
        + String(repeating: "</g>", count: 100)
        + "</svg>"
    _ = svgToDocument(descStress)

    let elapsed = Date().timeIntervalSince(t0)
    #expect(elapsed < 60.0, "CSS combinator stress took \(elapsed)s (limit 60.0s)")
}

/// Item 31: `svg_css/css_geometry.json` — CSS geometry properties (`x`, `y`,
/// `width`, `height`, `cx`, `cy`, `r`, `rx`, `ry`, `d`) across all three ports.
/// Runs `@MainActor`: one drawing nests 72 deep (see `svgSpellingsCorpus`).
@Test @MainActor func svgCssGeometryCorpus() throws {
    let root = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    let data = try Data(contentsOf: root.appendingPathComponent("test_fixtures").appendingPathComponent("svg_css/css_geometry.json"))
    let json = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
    let cases = try #require(json["cases"] as? [[String: Any]])
    #expect(cases.count >= 140)
    for c in cases {
        let name = try #require(c["name"] as? String)
        let got = documentToTestJson(svgToDocument(try #require(c["svg"] as? String)))
        let want = documentToTestJson(svgToDocument(try #require(c["twin"] as? String)))
        #expect(got == want, "\(name): parsed CSS geometry differs from attribute-only twin")
    }
}

@Test func styleOpenFuncNotSplitInFlattenMap() {
    let m = flattenParseStyleMap("width:calc(10px; height:5px")
    #expect(m["width"] == "calc(10px; height:5px")
    #expect(m["height"] == nil)
    let m2 = flattenParseStyleMap("width:calc(10px; height:5px); fill:#0a0")
    #expect(m2["width"] == "calc(10px; height:5px)")
    #expect(m2["fill"] == "#0a0")
}

/// Row 591(b): `svg_radii/one_radius.json` — one-radius `<rect>`/`<ellipse>` and `currentColor`.
@Test func svgOneRadiusCorpus() throws {
    let root = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    let data = try Data(contentsOf: root.appendingPathComponent("test_fixtures").appendingPathComponent("svg_radii/one_radius.json"))
    let json = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
    let cases = try #require(json["cases"] as? [[String: Any]])
    #expect(cases.count >= 21)
    for c in cases {
        let name = try #require(c["name"] as? String)
        let got = documentToTestJson(svgToDocument(try #require(c["svg"] as? String)))
        let want = documentToTestJson(svgToDocument(try #require(c["twin"] as? String)))
        #expect(got == want, "\(name): parsed SVG differs from twin")
    }
}

/// Shared save-idempotence corpus (`svg_radii/save_idempotence.json`):
/// `-0` prints as `0`, sub-4dp corner radii are omitted, and equal-printing ellipse radii write `<circle>`.
@Test func svgSaveIdempotenceCorpus() throws {
    let root = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    let data = try Data(contentsOf: root.appendingPathComponent("test_fixtures").appendingPathComponent("svg_radii/save_idempotence.json"))
    let json = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
    let cases = try #require(json["cases"] as? [[String: Any]])
    #expect(cases.count >= 9)
    for c in cases {
        let name = try #require(c["name"] as? String)
        let save1 = documentToSvg(svgToDocument(try #require(c["svg"] as? String)))
        for needle in try #require(c["must_contain"] as? [String]) {
            #expect(save1.contains(needle), "\(name): missing \(needle) in:\n\(save1)")
        }
        for needle in try #require(c["must_not_contain"] as? [String]) {
            #expect(!save1.contains(needle), "\(name): unexpected \(needle) in:\n\(save1)")
        }
        let save2 = documentToSvg(svgToDocument(save1))
        #expect(save2 == save1, "\(name): save2 != save1")
    }
}

@Test func namedviewWritesRealSodipodiNamespaceAndReadsBoth() {
    let doc = Document(
        layers: [Layer(children: [])],
        artboards: [
            Artboard(id: "page1", name: "Artboard 1", x: 0, y: 0, width: 100, height: 80),
            Artboard(id: "page2", name: "Artboard 2", x: 120, y: 0, width: 100, height: 80),
        ]
    )
    let svg = documentToSvg(doc)
    #expect(svg.contains("xmlns:sodipodi=\"http://sodipodi.sourceforge.net/DTD/sodipodi-0.dtd\""),
            "expected real Inkscape sodipodi-0.dtd namespace")
    #expect(!svg.contains("sodipodi-0.0.dtd"), "legacy sodipodi-0.0.dtd must not be emitted")

    let reopenedNew = svgToDocument(svg)
    #expect(reopenedNew.artboards.count == 2)
    #expect(reopenedNew.artboards[0].name == "Artboard 1")
    #expect(reopenedNew.artboards[1].name == "Artboard 2")
    #expect(abs(reopenedNew.artboards[1].x - 120) < 1e-6)

    let legacySvg = svg.replacingOccurrences(of: "sodipodi-0.dtd", with: "sodipodi-0.0.dtd")
    let reopenedLegacy = svgToDocument(legacySvg)
    #expect(reopenedLegacy.artboards.count == 2)
    #expect(reopenedLegacy.artboards[0].name == "Artboard 1")
    #expect(reopenedLegacy.artboards[1].name == "Artboard 2")
    #expect(abs(reopenedLegacy.artboards[1].x - 120) < 1e-6)
}

/// Row 607 PR B: `svg_masks/masks_open.json` — external SVG `<mask>` import.
@Test func svgMasksOpenCorpus() throws {
    let root = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    let data = try Data(contentsOf: root.appendingPathComponent("test_fixtures").appendingPathComponent("svg_masks/masks_open.json"))
    let fixture = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
    let cases = try #require(fixture["mask_cases"] as? [[String: Any]])
    #expect(cases.count >= 12)

    func elemKind(_ e: Element) -> String {
        switch e {
        case .rect: return "rect"
        case .ellipse: return "ellipse"
        case .path: return "path"
        case .text: return "text"
        case .group: return "group"
        case .layer: return "layer"
        default: return "other"
        }
    }

    func leafFill(_ e: Element) -> Fill? {
        switch e {
        case .rect(let v): return v.fill
        case .ellipse(let v): return v.fill
        case .path(let v): return v.fill
        case .polygon(let v): return v.fill
        case .polyline(let v): return v.fill
        default: return nil
        }
    }

    func findWithParent(_ nodes: [Element], _ id: String, parent: Element? = nil) -> (Element, Element?)? {
        for n in nodes {
            if n.id == id { return (n, parent) }
            let kids: [Element]
            switch n {
            case .layer(let l): kids = l.children
            case .group(let g): kids = g.children
            default: kids = []
            }
            if let found = findWithParent(kids, id, parent: n) { return found }
        }
        return nil
    }

    for c in cases {
        let name = try #require(c["name"] as? String)
        let svg = try #require(c["svg"] as? String)
        let targetId = try #require(c["target_id"] as? String)
        let doc = svgToDocument(svg)
        guard let (elem, parent) = findWithParent(doc.layers.map { .layer($0) }, targetId) else {
            Issue.record("\(name): target id=\(targetId) not found"); continue
        }
        let mask = try #require(elem.mask, "\(name): element mask missing")
        #expect(mask.clip && !mask.invert && !mask.disabled && mask.linked, "\(name): unexpected mask flags")
        let sub = mask.subtreeElement
        #expect(elemKind(sub) == (c["expect_subtree_kind"] as? String), "\(name): subtree kind")

        if let wantRgb = c["expect_leaf_fill_rgb"] as? [Int] {
            let f = try #require(leafFill(sub), "\(name): mask leaf missing fill")
            let (r, g, b, _) = f.color.toRgba()
            let got = [Int((r * 255).rounded()), Int((g * 255).rounded()), Int((b * 255).rounded())]
            #expect(got == wantRgb, "\(name): leaf fill rgb=\(got), expected \(wantRgb)")
        }
        if let wantA = c["expect_leaf_alpha"] as? Double {
            let f = try #require(leafFill(sub), "\(name): mask leaf missing fill")
            #expect(abs(f.opacity * sub.opacity - wantA) < 1e-3, "\(name): leaf alpha")
        }
        if let wantN = c["expect_child_count"] as? Int {
            guard case .group(let g) = sub else { Issue.record("\(name): expected Group"); continue }
            #expect(g.children.count == wantN, "\(name): child count")
        }
        if let wantTf = c["expect_subtree_transform"] as? [Double] {
            let tf = try #require(sub.transform, "\(name): subtree transform missing")
            let gotTf = [tf.a, tf.b, tf.c, tf.d, tf.e, tf.f]
            for (i, (gv, wv)) in zip(gotTf, wantTf).enumerated() {
                #expect(abs(gv - wv) < 1e-3, "\(name): tf[\(i)]=\(gv), expected \(wv)")
            }
        }
        if (c["expect_subtree_no_transform"] as? Bool) == true {
            #expect(sub.transform == nil, "\(name): expected subtree transform nil")
        }
        if (c["expect_inner_child_has_mask"] as? Bool) == true {
            guard case .group(let g) = sub, let first = g.children.first else {
                Issue.record("\(name): expected non-empty Group for inner child"); continue
            }
            #expect(first.mask != nil, "\(name): inner child mask missing")
        }
        if let wantItf = c["expect_inner_child_transform"] as? [Double] {
            guard case .group(let g) = sub, let first = g.children.first else {
                Issue.record("\(name): expected non-empty Group for inner child"); continue
            }
            let itf = try #require(first.transform, "\(name): inner child transform missing")
            let gotItf = [itf.a, itf.b, itf.c, itf.d, itf.e, itf.f]
            for (i, (gv, wv)) in zip(gotItf, wantItf).enumerated() {
                #expect(abs(gv - wv) < 1e-3, "\(name): inner_tf[\(i)]=\(gv), expected \(wv)")
            }
        }
        if let wantCrop = c["expect_crop_rect"] as? [Double] {
            let crop = try #require(sub.mask, "\(name): crop mask missing on subtree")
            guard case .rect(let r) = crop.subtreeElement else {
                Issue.record("\(name): crop subtree expected Rect"); continue
            }
            let got = [r.x, r.y, r.width, r.height]
            for (i, (gv, wv)) in zip(got, wantCrop).enumerated() {
                #expect(abs(gv - wv) < 1e-3, "\(name): crop[\(i)]=\(gv), expected \(wv)")
            }
        }
        if (c["expect_wrapped_in_group_without_id"] as? Bool) == true {
            let p = try #require(parent, "\(name): expected outer Group wrapper")
            #expect(elemKind(p) == "group", "\(name): expected outer Group")
            #expect(p.id == nil, "\(name): outer Group must have id=nil")
            let pm = try #require(p.mask, "\(name): outer Group missing mask")
            let psub = pm.subtreeElement
            #expect(elemKind(psub) == (c["expect_outer_mask_kind"] as? String), "\(name): outer mask kind")
            if let wantRgb = c["expect_outer_leaf_fill_rgb"] as? [Int] {
                let pf = try #require(leafFill(psub), "\(name): outer mask missing fill")
                let (r, g, b, _) = pf.color.toRgba()
                let got = [Int((r * 255).rounded()), Int((g * 255).rounded()), Int((b * 255).rounded())]
                #expect(got == wantRgb, "\(name): outer fill rgb")
            }
        }
    }
}

/// Item 273 / 197: `svg_masks/mask_type_alpha.json` — alpha mask gradients, blend mode, CSS cascade, mask-mode, and unread notices.
@Test func maskTypeAlphaCorpus() throws {
    let root = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    let data = try Data(contentsOf: root.appendingPathComponent("test_fixtures").appendingPathComponent("svg_masks/mask_type_alpha.json"))
    let fixture = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
    let cases = try #require(fixture["mask_alpha_cases"] as? [[String: Any]])
    #expect(cases.count >= 24)

    func leafFill(_ e: Element) -> Fill? {
        switch e {
        case .rect(let v): return v.fill
        case .ellipse(let v): return v.fill
        case .path(let v): return v.fill
        case .polygon(let v): return v.fill
        case .polyline(let v): return v.fill
        default: return nil
        }
    }

    func allBlendNormal(_ e: Element) -> Bool {
        if e.blendMode != .normal { return false }
        switch e {
        case .group(let g): return g.children.allSatisfy(allBlendNormal)
        case .layer(let l): return l.children.allSatisfy(allBlendNormal)
        default: return true
        }
    }

    func findWithParent(_ nodes: [Element], _ id: String, parent: Element? = nil) -> (Element, Element?)? {
        for n in nodes {
            if n.id == id { return (n, parent) }
            let kids: [Element]
            switch n {
            case .layer(let l): kids = l.children
            case .group(let g): kids = g.children
            default: kids = []
            }
            if let found = findWithParent(kids, id, parent: n) { return found }
        }
        return nil
    }

    for c in cases {
        let name = try #require(c["name"] as? String)
        let svg = try #require(c["svg"] as? String)
        let wantUnread = try #require(c["expect_unread"] as? [String])
        #expect(svgUnreadParts(svg) == wantUnread, "\(name): unread parts")
        guard let targetId = c["target_id"] as? String else { continue }
        let doc = svgToDocument(svg)
        guard let (elem, _) = findWithParent(doc.layers.map { .layer($0) }, targetId) else {
            Issue.record("\(name): target id=\(targetId) not found"); continue
        }
        let mask = try #require(elem.mask, "\(name): element mask missing")
        let sub = mask.subtreeElement
        if (c["expect_fill_gradient_white"] as? Bool) == true {
            let fg = try #require(sub.fillGradient, "\(name): fillGradient missing")
            #expect(fg.stops.count >= 2, "\(name): fillGradient stops")
            for st in fg.stops {
                #expect(st.color.lowercased() == "#ffffff", "\(name): non-white stop \(st.color)")
            }
            if let wantOps = c["expect_fill_stop_opacity_endpoints"] as? [Double], wantOps.count == 2 {
                let g0 = fg.stops.first!.opacity
                let g1 = fg.stops.last!.opacity
                #expect(abs(g0 - wantOps[0]) < 1e-3 && abs(g1 - wantOps[1]) < 1e-3, "\(name): fill stop endpoint opacities=(\(g0), \(g1)), expected \(wantOps)")
            }
        }
        if (c["expect_stroke_gradient_white"] as? Bool) == true {
            let sg = try #require(sub.strokeGradient, "\(name): strokeGradient missing")
            #expect(sg.stops.count >= 2, "\(name): strokeGradient stops")
            for st in sg.stops {
                #expect(st.color.lowercased() == "#ffffff", "\(name): non-white stop \(st.color)")
            }
            if let wantOps = c["expect_stroke_stop_opacity_endpoints"] as? [Double], wantOps.count == 2 {
                let g0 = sg.stops.first!.opacity
                let g1 = sg.stops.last!.opacity
                #expect(abs(g0 - wantOps[0]) < 1e-3 && abs(g1 - wantOps[1]) < 1e-3, "\(name): stroke stop endpoint opacities=(\(g0), \(g1)), expected \(wantOps)")
            }
        }
        if let wantRgb = c["expect_leaf_fill_rgb"] as? [Int] {
            let f = try #require(leafFill(sub), "\(name): mask leaf missing fill")
            let (r, g, b, _) = f.color.toRgba()
            let got = [Int((r * 255).rounded()), Int((g * 255).rounded()), Int((b * 255).rounded())]
            #expect(got == wantRgb, "\(name): leaf fill rgb=\(got), expected \(wantRgb)")
        }
        if let wantA = c["expect_leaf_alpha"] as? Double {
            let f = try #require(leafFill(sub), "\(name): mask leaf missing fill")
            #expect(abs(f.opacity * sub.opacity - wantA) < 1e-3, "\(name): leaf alpha")
        }
        if (c["expect_all_blend_normal"] as? Bool) == true {
            #expect(allBlendNormal(sub), "\(name): non-normal blendMode inside alpha mask")
        }
    }
}

@Test func liveCopyWithInstanceTransformSavesAsDrawnGroup() throws {
    // Row 579: a live copy carrying `data-jas-instance-transform` (even with
    // no own fill/stroke) cannot be drawn accurately by foreign viewers as a
    // plain `<use>`, so it must serialize in the SYMBOLS.md §5 group form
    // with the transformed drawn child inside, and round-trip cleanly.
    let url = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
        .appendingPathComponent("test_fixtures/svg/originals_and_copies.svg")
    let src = try String(contentsOf: url, encoding: .utf8)
    let doc = svgToDocument(src)
    let saved = documentToSvg(doc)

    #expect(saved.contains("<g data-jas-live=\"reference\" data-jas-target=\"bar\" data-jas-instance-transform=\"matrix(3.0,0.0,0.0,3.0,0,0)\""),
            "expected group form for instance-transformed live copy")
    #expect(!saved.contains("<use href=\"#bar\" transform=\"matrix(0.0,1.0,-1.0,0.0,300,0)\" id=\"instance\""),
            "plain <use> drops data-jas-instance-transform in foreign viewers")
    #expect(saved.contains("<rect x=\"0\" y=\"0\" width=\"20\" height=\"12\" fill=\"rgb(255,0,0)\" stroke=\"none\" transform=\"matrix(3.0,0.0,0.0,3.0,0,0)\"/>"),
            "expected drawn child carrying instance transform inside group")

    let reopened = svgToDocument(saved)
    guard let last = reopened.layers[0].children.last,
          case .live(.reference(let r)) = last else {
        Issue.record("expected live ReferenceElem on reopen"); return
    }
    #expect(r.target.id == "bar")
    #expect(r.id == "instance")
    #expect(r.fill == nil && r.stroke == nil)
    let it = try #require(r.instanceTransform)
    #expect(abs(it.a - 3.0) < 1e-9 && abs(it.d - 3.0) < 1e-9)
    let ct = try #require(r.transform)
    #expect(abs(ct.b - 1.0) < 1e-9 && abs(ct.c - (-1.0)) < 1e-9 && abs(ct.e - 225.0) < 1e-6)
}

@Test func tspanFillPreservedAcrossMergeCopyIdentityOmitAndImport() throws {
    let red = TspanFill.paint(Fill(color: .rgb(r: 1, g: 0, b: 0, a: 1), opacity: 0.5))
    let blue = TspanFill.paint(Fill(color: .rgb(r: 0, g: 0, b: 1, a: 1), opacity: 1.0))
    let a = Tspan(id: 0, content: "a", fill: nil)
    let b = Tspan(id: 1, content: "b", fill: .noFill)
    let c = Tspan(id: 2, content: "cd", fill: red)
    let d = Tspan(id: 3, content: "e", fill: blue)
    let e = Tspan(id: 4, content: "f", fill: blue)
    // mergeTspans keeps differing fill states separate and merges equal fills.
    let merged = mergeTspans([a, b, c, d, e])
    #expect(merged.count == 4)
    #expect(merged[0].fill == nil)
    #expect(merged[1].fill == .noFill)
    #expect(merged[2].fill == red)
    #expect(merged[3].content == "ef" && merged[3].fill == blue)
    // withContent (via copyTspanRange / reconcileTspanContent) preserves fill.
    let copied = copyTspanRange([a, b, c], charStart: 1, charEnd: 3)
    #expect(copied.count == 2)
    #expect(copied[0].fill == .noFill && copied[1].fill == red)
    // mergeTspanOverrides copies fill.
    #expect(mergeTspanOverrides(a, c).fill == red)
    // identityOmitTspan preserves fill.
    let elem = Element.text(Text(x: 0, y: 0, tspans: [c], fontFamily: "sans-serif", fontSize: 12))
    #expect(identityOmitTspan(c, elem).fill == red)
    // Clipboard JSON round-trips all three states cleanly.
    let clip = tspansToJsonClipboard([a, b, c])
    let back = try #require(tspansFromJsonClipboard(clip))
    #expect(back.count == 3)
    #expect(back[0].fill == nil)
    #expect(back[1].fill == .noFill)
    #expect(back[2].fill == red)
    // Foreign SVG import keeps differing range fills and fill="none".
    let foreignSvg = """
    <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 60">
      <text x="10" y="30" fill="#00f">blue <tspan fill="#f00">red</tspan><tspan fill="none">gap</tspan></text>
    </svg>
    """
    let doc = svgToDocument(foreignSvg)
    guard case .text(let txt) = doc.layers[0].children[0] else {
        Issue.record("expected Text"); return
    }
    #expect(txt.tspans.count == 3)
    #expect(txt.tspans[0].fill == nil)
    #expect(txt.tspans[1].fill == .paint(Fill(color: .rgb(r: 1, g: 0, b: 0, a: 1), opacity: 1.0)))
    #expect(txt.tspans[2].fill == .noFill)
}

/// Row 564 PR B: `svg_masks/masks_save_chrome.json` — saved opacity mask lowering
/// (white ground, black/white filter, unlink transform undo, disabled, master)
/// and lossless round-trip.
@Test func svgMasksSaveChromeCorpus() throws {
    let root = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    let data = try Data(contentsOf: root.appendingPathComponent("test_fixtures").appendingPathComponent("svg_masks/masks_save_chrome.json"))
    let fixture = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
    let cases = try #require(fixture["cases"] as? [[String: Any]])
    #expect(cases.count >= 8)

    func findById(_ nodes: [Element], _ id: String) -> Element? {
        for n in nodes {
            if n.id == id { return n }
            switch n {
            case .layer(let l): if let f = findById(l.children, id) { return f }
            case .group(let g): if let f = findById(g.children, id) { return f }
            default: break
            }
        }
        return nil
    }
    func elemKind(_ e: Element) -> String {
        switch e {
        case .rect: return "rect"
        case .path: return "path"
        case .group: return "group"
        default: return "other"
        }
    }

    for c in cases {
        let name = try #require(c["name"] as? String)
        let src = try #require(c["svg"] as? String)
        let targetId = try #require(c["target_id"] as? String)
        let inSymbols = (c["in_symbols"] as? Bool) ?? false

        let doc = svgToDocument(src)
        let saved = documentToSvg(doc)
        #expect(svgUnreadParts(saved).isEmpty, "\(name): saved SVG produced unread parts: \(svgUnreadParts(saved))")

        for needle in (c["expect_must_contain"] as? [String] ?? []) {
            #expect(saved.contains(needle), "\(name): saved SVG missing `\(needle)`:\n\(saved)")
        }
        for needle in (c["expect_must_not_contain"] as? [String] ?? []) {
            #expect(!saved.contains(needle), "\(name): saved SVG unexpectedly contains `\(needle)`:\n\(saved)")
        }

        let reopened = svgToDocument(saved)
        let elemOpt: Element? = inSymbols
            ? reopened.symbols.first { $0.id == targetId }
            : findById(reopened.layers.map { .layer($0) }, targetId)
        let elem = try #require(elemOpt, "\(name): target id=\(targetId) not found after round-trip")
        let mask = try #require(elem.mask, "\(name): mask missing after round-trip")
        #expect(mask.clip == (c["expect_clip"] as? Bool), "\(name): clip")
        #expect(mask.invert == (c["expect_invert"] as? Bool), "\(name): invert")
        #expect(mask.disabled == (c["expect_disabled"] as? Bool), "\(name): disabled")
        #expect(mask.linked == (c["expect_linked"] as? Bool), "\(name): linked")
        if let wantUt = c["expect_unlink_transform"] as? [Double] {
            let ut = try #require(mask.unlinkTransform, "\(name): unlinkTransform missing")
            let got = [ut.a, ut.b, ut.c, ut.d, ut.e, ut.f]
            for (i, (gv, wv)) in zip(got, wantUt).enumerated() {
                #expect(abs(gv - wv) < 1e-3, "\(name): unlinkTransform[\(i)]=\(gv), expected \(wv)")
            }
        } else {
            #expect(mask.unlinkTransform == nil, "\(name): expected nil unlinkTransform")
        }
        let sub = mask.subtreeElement
        #expect(elemKind(sub) == (c["expect_subtree_kind"] as? String), "\(name): subtree kind")
        if let wantR = c["expect_subtree_rect"] as? [Double] {
            guard case .rect(let r) = sub else { Issue.record("\(name): expected Rect subtree"); continue }
            let gotR = [r.x, r.y, r.width, r.height]
            for (i, (gv, wv)) in zip(gotR, wantR).enumerated() {
                #expect(abs(gv - wv) < 1e-3, "\(name): rect[\(i)]=\(gv), expected \(wv)")
            }
        }
        if (c["expect_subtree_has_no_transform"] as? Bool) == true {
            #expect(sub.transform == nil, "\(name): subtree must not absorb undo transform")
        }
    }
}

@Test func tspanTextDecorationNonePreservedOnSave() {
    let svg = """
    <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><g><text x="1" y="9" font-family="sans-serif" font-size="16" text-decoration="underline" fill="rgb(0,0,0)" stroke="none" xml:space="preserve"><tspan text-decoration="none">plain</tspan><tspan>under</tspan><tspan text-decoration="line-through">strike</tspan></text></g></svg>
    """
    let doc = svgToDocument(svg)
    guard case .text(let t) = doc.layers[0].children[0] else {
        Issue.record("expected Text"); return
    }
    #expect(t.tspans[0].textDecoration == [])
    #expect(t.tspans[1].textDecoration == nil)
    #expect(t.tspans[2].textDecoration == ["line-through"])

    let saved = documentToSvg(doc)
    #expect(saved.contains(#"<tspan text-decoration="none">plain</tspan>"#))
    #expect(saved.contains("<tspan>under</tspan>"))
    #expect(saved.contains(#"<tspan text-decoration="line-through">strike</tspan>"#))

    let reopened = svgToDocument(saved)
    guard case .text(let rt) = reopened.layers[0].children[0] else {
        Issue.record("expected Text after reopen"); return
    }
    #expect(rt.tspans[0].textDecoration == [])
    #expect(rt.tspans[1].textDecoration == nil)
    #expect(rt.tspans[2].textDecoration == ["line-through"])
    #expect(documentToTestJson(reopened) == documentToTestJson(doc))
}

@Test func multilinePlacedTranslucentTextEmitsOpaqueTspanFillOpacity() {
    let text = Text(
        x: 10,
        y: 20,
        tspans: [
            Tspan(id: 0, content: "one\n"),
            Tspan(id: 1, content: "two", fill: .paint(Fill(color: Color(r: 0, g: 0.8, b: 0), opacity: 1.0))),
        ],
        fill: Fill(color: Color(r: 1, g: 0, b: 0), opacity: 0.5)
    )
    let doc = Document(layers: [Layer(children: [.text(text)])])
    let saved1 = documentToSvg(doc)
    let saved2 = documentToSvg(svgToDocument(saved1))
    #expect(saved1.contains("jas:lines=\"placed\""))
    #expect(saved1.contains("fill=\"rgb(255,0,0)\" fill-opacity=\"0.5\""))
    #expect(saved1.contains("<tspan fill=\"rgb(0,204,0)\" fill-opacity=\"1\">"))
    #expect(saved1 == saved2)
}

@Test func tspanStrokeThreeStateRoundTripAndMerge() throws {
    let red = Stroke(color: Color(r: 1, g: 0, b: 0, a: 1), width: 6.0,
                     linecap: .round, linejoin: .bevel, miterLimit: 6.0,
                     dashPattern: [6.0, 3.0], dashOffset: 3.0, opacity: 0.5)
    let blue = Stroke(color: Color(r: 0, g: 0, b: 1, a: 1), width: 3.0)
    let parent = Stroke(color: Color(r: 0, g: 0, b: 0, a: 1), width: 3.0)
    let a = Tspan(id: 0, content: "a", stroke: nil)
    let b = Tspan(id: 1, content: "b", stroke: .noStroke)
    let c = Tspan(id: 2, content: "c", stroke: .paint(red))
    let d = Tspan(id: 3, content: "d", stroke: .paint(blue))
    let e = Tspan(id: 4, content: "e", stroke: .paint(blue))
    #expect(a.effectiveStroke(parent) == parent)
    #expect(b.effectiveStroke(parent) == nil)
    #expect(c.effectiveStroke(parent) == red)
    #expect(!b.hasNoOverrides)
    #expect(!c.hasNoOverrides)
    let merged = mergeTspans([a, b, c, d, e])
    #expect(merged.count == 4)
    #expect(merged[1].stroke == .noStroke)
    #expect(merged[3].content == "de" && merged[3].stroke == .paint(blue))

    let clip = tspansToJsonClipboard([a, b, c])
    let clipBack = tspansFromJsonClipboard(clip)
    #expect(clipBack?.map(\.stroke) == [nil, .noStroke, .paint(red)])

    let txt = Text(x: 10, y: 20, tspans: [a, b, c],
                   fill: Fill(color: .black), stroke: parent)
    let doc = Document(layers: [Layer(children: [.text(txt)])])
    let svgBack = svgToDocument(documentToSvg(doc))
    guard case .text(let st) = svgBack.layers[0].children[0] else {
        Issue.record("expected Text after SVG round-trip"); return
    }
    #expect(st.tspans.map(\.stroke) == [nil, .noStroke, .paint(red)])

    let jsonBack = testJsonToDocument(documentToTestJson(doc))
    guard case .text(let jt) = jsonBack.layers[0].children[0] else {
        Issue.record("expected Text after JSON round-trip"); return
    }
    #expect(jt.tspans.map(\.stroke) == [nil, .noStroke, .paint(red)])

    let binBack = try binaryToDocument(documentToBinary(doc))
    guard case .text(let bt) = binBack.layers[0].children[0] else {
        Issue.record("expected Text after binary round-trip"); return
    }
    #expect(bt.tspans.map(\.stroke) == [nil, .noStroke, .paint(red)])
}

/// Row 876 / Row 882 MED-4: non-ASCII XML element prefixes (accented, CJK, emoji)
/// are aliased to collision-free ASCII prefixes before Foundation's `XMLDocument`
/// parses them, and `mendSvgNamespaces` runs in O(N) on 20,000-deep nesting.
@Test @MainActor func svgNonAsciiElementPrefixesAndLinearMend() throws {
    // Emoji prefix (Expat refuses emoji so it stays out of shared broken_xml.json):
    // Foundation's `localName` stops the app on `<b🎨:c/>` without pre-parse aliasing.
    let emojiForeign = #"<svg xmlns="http://www.w3.org/2000/svg" xmlns:b🎨="u"><b🎨:c/><rect width="10" height="10"/></svg>"#
    let d1 = try #require(trySvgToDocument(emojiForeign))
    #expect(d1.layers.reduce(0) { $0 + $1.children.count } == 1)

    let emojiSvgNs = #"<svg xmlns="http://www.w3.org/2000/svg" xmlns:b🎨="http://www.w3.org/2000/svg"><b🎨:rect width="10" height="10"/></svg>"#
    let d2 = try #require(trySvgToDocument(emojiSvgNs))
    #expect(d2.layers.reduce(0) { $0 + $1.children.count } == 1)

    // Collision avoidance when `j0_` is already used in the file.
    let collide = #"<svg xmlns="http://www.w3.org/2000/svg" xmlns:j0_="urn:other" xmlns:é="http://www.w3.org/2000/svg"><é:rect j0_:k="1" width="10" height="10"/></svg>"#
    let d3 = try #require(trySvgToDocument(collide))
    #expect(d3.layers.reduce(0) { $0 + $1.children.count } == 1)

    // Undeclared non-ASCII element prefix opens cleanly and gets `urn:undeclared:%C3%A9`.
    let undecl = #"<svg xmlns="http://www.w3.org/2000/svg"><é:g/><rect width="10" height="10"/></svg>"#
    let d4 = try #require(trySvgToDocument(undecl))
    #expect(d4.layers.reduce(0) { $0 + $1.children.count } == 1)
    let mUndecl = try #require(mendSvgNamespaces(undecl))
    #expect(mUndecl.text.contains("urn:undeclared:%C3%A9"))

    // Mismatched non-ASCII end tag stays refused.
    let mismatch = #"<svg xmlns="http://www.w3.org/2000/svg" xmlns:é="u" xmlns:日本="v"><é:g></日本:g></svg>"#
    #expect(trySvgToDocument(mismatch) == nil)

    // CSS `@namespace` matches a non-ASCII-prefixed SVG element by URI.
    let cssNs = #"<svg xmlns="http://www.w3.org/2000/svg" xmlns:é="http://www.w3.org/2000/svg"><style>@namespace p "http://www.w3.org/2000/svg"; p|rect { fill: #ff0000 }</style><é:rect width="10" height="10"/></svg>"#
    let d5 = try #require(trySvgToDocument(cssNs))
    guard case .rect(let r5) = try #require(d5.layers.first?.children.first) else {
        Issue.record("expected Rect from CSS @namespace on <é:rect>"); return
    }
    #expect(r5.fill?.color == Color(r: 1, g: 0, b: 0))

    // Scoped prefix ref-counting: nested re-declaration keeps prefix in scope after
    // inner close, and leaves scope after outer close.
    let nestedOk = #"<svg xmlns="http://www.w3.org/2000/svg"><g xmlns:a="urn:a"><g xmlns:a="urn:b"></g><g a:k="1"/></g></svg>"#
    let mNested = try #require(mendSvgNamespaces(nestedOk))
    #expect(mNested.added.isEmpty)
    let siblingUndecl = #"<svg xmlns="http://www.w3.org/2000/svg"><g xmlns:a="urn:a"><g a:k="1"/></g><g a:k="2"/></svg>"#
    let mSibling = try #require(mendSvgNamespaces(siblingUndecl))
    #expect(mSibling.added.contains(Array("a".utf8)))

    // 20,000-deep nesting must mend in linear time (< 2.0 s).
    let depth = 20_000
    let deepSvg = #"<svg xmlns="http://www.w3.org/2000/svg">"#
        + String(repeating: #"<g a:k="1">"#, count: depth)
        + String(repeating: "</g>", count: depth)
        + "</svg>"
    let t0 = Date()
    let mDeep = try #require(mendSvgNamespaces(deepSvg))
    let elapsed = Date().timeIntervalSince(t0)
    #expect(mDeep.added.contains(Array("a".utf8)))
    #expect(elapsed < 2.0, "mendSvgNamespaces took \(elapsed)s for depth \(depth)")
}

@Test func fontShorthandCascadeAndAttrIgnored() throws {
    func firstText(_ body: String) throws -> Text {
        let doc = svgToDocument(#"<svg xmlns="http://www.w3.org/2000/svg" width="240" height="160">\#(body)</svg>"#)
        guard case .text(let t) = try #require(doc.layers.first?.children.first) else {
            throw NSError(domain: "SvgTests", code: 1, userInfo: [NSLocalizedDescriptionKey: "expected Text"])
        }
        return t
    }
    let t1 = try firstText(#"<style>.t{font:18px serif}</style><text class="t" font-size="40" x="10" y="60">H</text>"#)
    #expect(abs(t1.fontSize - 13.5) < 1e-6 && t1.fontFamily == "serif")
    let t2 = try firstText(#"<style>.t{font-size:40px;font:18px serif}</style><text class="t" x="10" y="60">H</text>"#)
    #expect(abs(t2.fontSize - 13.5) < 1e-6)
    let t3 = try firstText(#"<style>.t{font:18px serif;font-size:40px}</style><text class="t" x="10" y="60">H</text>"#)
    #expect(abs(t3.fontSize - 30.0) < 1e-6 && t3.fontFamily == "serif")
    let tAttr = try firstText(#"<text font="18px serif" x="10" y="60">H</text>"#)
    #expect(abs(tAttr.fontSize - 12.0) < 1e-6)
    let tCalc = try firstText(#"<text style="font:bold calc(10px + 14px) / 1.5 serif" x="10" y="60">H</text>"#)
    #expect(abs(tCalc.fontSize - 18.0) < 1e-6 && tCalc.fontWeight == "bold" && tCalc.fontFamily == "serif" && tCalc.lineHeight == "27pt")
    let tVarOk = try firstText(#"<text style="font-size:40px;--f:italic 24px serif;font:var(--f)" x="10" y="60">H</text>"#)
    #expect(abs(tVarOk.fontSize - 18.0) < 1e-6 && tVarOk.fontStyle == "italic" && tVarOk.fontFamily == "serif")
    let tVarBad = try firstText(#"<text style="font-size:40px;--f:bogus;font:var(--f)" x="10" y="60">H</text>"#)
    #expect(abs(tVarBad.fontSize - 12.0) < 1e-6)
    let tRl = try firstText(#"<style>@layer a{text{font-size:36px;font-weight:bold}}@layer b{text{font:18px serif;font:revert-layer}}</style><text x="10" y="60">H</text>"#)
    #expect(abs(tRl.fontSize - 27.0) < 1e-6 && tRl.fontWeight == "bold")
    let tRlVar = try firstText(#"<style>@layer a{text{font-size:36px}}@layer b{text{font:18px serif;font:var(--undef, revert-layer)}}</style><text x="10" y="60">H</text>"#)
    #expect(abs(tRlVar.fontSize - 27.0) < 1e-6)
    let tFull = try firstText(#"<text style="font:normal small-caps condensed 300 20px/1.5 serif" x="10" y="60">H</text>"#)
    #expect(abs(tFull.fontSize - 15.0) < 1e-6 && tFull.fontVariant == "small-caps" && tFull.fontWeight == "300" && tFull.lineHeight == "22.5pt")
    let tObl = try firstText(#"<text style="font:oblique 15deg large/24px serif" x="10" y="60">H</text>"#)
    #expect(abs(tObl.fontSize - 13.5) < 1e-6 && tObl.fontStyle == "oblique 15deg" && tObl.lineHeight == "18pt")
    let tObl2 = try firstText(#"<text line-height="2" style="font:oblique 18px/normal serif" x="10" y="60">H</text>"#)
    #expect(abs(tObl2.fontSize - 13.5) < 1e-6 && tObl2.fontStyle == "oblique" && tObl2.lineHeight.isEmpty)
    let tZero = try firstText(#"<text font-size="40" style="font:0/0 serif" x="10" y="60">H</text>"#)
    #expect(abs(tZero.fontSize - 0.0) < 1e-6 && tZero.fontFamily == "serif")
    for bad in [
        "20 serif", "20px/bogus serif", "italic oblique 20px serif", "bold 700 20px serif",
        "small-caps small-caps 20px serif", "condensed expanded 20px serif",
        "normal normal normal normal normal 20px serif", "bold", "18px",
        "18px/ serif", "18px/-1 serif", "-10px serif", "calc(10 + 10) serif", "18px inherit",
        "var(not-custom)",
    ] {
        let tb = try firstText(#"<text font-size="40" style="font:\#(bad)" x="10" y="60">H</text>"#)
        #expect(abs(tb.fontSize - 30.0) < 1e-6, "\(bad): got \(tb.fontSize)")
    }
    let tRst = try firstText(#"<text font-weight="bold" font-style="italic" font-variant="small-caps" style="font:20px serif" x="10" y="60">H</text>"#)
    #expect(abs(tRst.fontSize - 15.0) < 1e-6 && tRst.fontWeight == "normal" && tRst.fontStyle == "normal" && tRst.fontVariant.isEmpty)

    // Row 875 v2: calc() numeric line-height, bogus/-1 line-height, no-space quote/paren,
    // generic+word family rejection, oblique 0 rejection, and tspan CSS-wide keyword cleanup.
    let tLhSh = try firstText(#"<text style="font:18px/calc(1 + 1) serif" x="10" y="60">H</text>"#)
    #expect(abs(tLhSh.fontSize - 13.5) < 1e-6 && tLhSh.fontFamily == "serif" && tLhSh.lineHeight == "27pt")
    let tLhLn = try firstText(#"<text style="font-size:18px;line-height:calc(1 + 1)" x="10" y="60">H</text>"#)
    #expect(abs(tLhLn.fontSize - 13.5) < 1e-6 && tLhLn.lineHeight == "27pt")
    let tLhBad = try firstText(#"<text style="font-size:18px;line-height:2;line-height:bogus;line-height:-1;line-height:calc(1 + 1px)" x="10" y="60">H</text>"#)
    #expect(tLhBad.lineHeight == "27pt")
    let tLhNeg = try firstText(#"<text style="font-size:18px;line-height:calc(-1)" x="10" y="60">H</text>"#)
    #expect(tLhNeg.lineHeight == "0pt")

    let tQ1 = try firstText(#"<text style="font:18px'Courier New'" x="10" y="60">H</text>"#)
    #expect(abs(tQ1.fontSize - 13.5) < 1e-6 && tQ1.fontFamily == "'Courier New'")
    let tQ2 = try firstText(#"<text style="font:18px/1.5'Courier New'" x="10" y="60">H</text>"#)
    #expect(abs(tQ2.fontSize - 13.5) < 1e-6 && tQ2.lineHeight == "20.25pt" && tQ2.fontFamily == "'Courier New'")
    let tQ3 = try firstText(#"<text style="font:calc(18px)serif" x="10" y="60">H</text>"#)
    #expect(abs(tQ3.fontSize - 13.5) < 1e-6 && tQ3.fontFamily == "serif")

    for badFam in ["serif serif", "serif sans", "math x", "system-ui x", "fantasy one", "-webkit-body x"] {
        let tfSh = try firstText(#"<text font-size="40" font-family="Georgia" style="font:18px \#(badFam)" x="10" y="60">H</text>"#)
        #expect(abs(tfSh.fontSize - 30.0) < 1e-6 && tfSh.fontFamily == "Georgia", "shorthand \(badFam)")
        let tfLn = try firstText(#"<text style="font-family:Georgia;font-family:\#(badFam)" x="10" y="60">H</text>"#)
        #expect(tfLn.fontFamily == "Georgia", "longhand \(badFam)")
    }
    let tfOk1 = try firstText(#"<text style="font:18px Arial serif" x="10" y="60">H</text>"#)
    #expect(abs(tfOk1.fontSize - 13.5) < 1e-6 && tfOk1.fontFamily == "Arial serif")
    let tfOk2 = try firstText(#"<text style="font:18px ui-serif x" x="10" y="60">H</text>"#)
    #expect(abs(tfOk2.fontSize - 13.5) < 1e-6 && tfOk2.fontFamily == "ui-serif x")

    let tOb0 = try firstText(#"<text font-size="40" style="font-style:italic;font-style:oblique 0;font:oblique 0 18px serif" x="10" y="60">H</text>"#)
    #expect(abs(tOb0.fontSize - 30.0) < 1e-6 && tOb0.fontStyle == "italic")
    let tOb0d = try firstText(#"<text style="font:oblique 0deg 18px serif" x="10" y="60">H</text>"#)
    #expect(abs(tOb0d.fontSize - 13.5) < 1e-6 && tOb0d.fontStyle == "normal")

    let tSp = try firstText(
        #"<text font-family="Georgia" font-size="24" font-weight="bold" font-style="italic">"#
        + #"A<tspan style="font:inherit">B</tspan><tspan style="font:unset">C</tspan>"#
        + #"<tspan style="font:revert">D</tspan><tspan style="font:var(--missing)">E</tspan>"#
        + #"<tspan style="font:initial">F</tspan></text>"#
    )
    for sp in tSp.tspans[1..<5] {
        #expect(sp.fontFamily == nil && sp.fontWeight == nil && sp.fontStyle == nil && sp.fontVariant == nil)
    }
    let spInit = tSp.tspans[5]
    #expect(spInit.fontFamily == "sans-serif")
    #expect(abs((spInit.fontSize ?? 0) - 12.0) < 1e-6)
    #expect(spInit.fontWeight == "normal" && spInit.fontStyle == "normal" && spInit.fontVariant == "normal")
}

@Test func cssOnlyAttrsCorpus() throws {
    let root = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    let data = try Data(contentsOf: root
        .appendingPathComponent("test_fixtures")
        .appendingPathComponent("svg_save/css_only_attrs.json"))
    let fixture = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
    let cases = try #require(fixture["cases"] as? [[String: Any]])
    #expect(cases.count >= 20)

    for c in cases {
        let name = try #require(c["name"] as? String)
        let svg = try #require(c["svg"] as? String)
        let doc = svgToDocument(svg)
        let saved = documentToSvg(doc)
        if let reqs = c["require_saved"] as? [String] {
            for r in reqs {
                #expect(saved.contains(r), "\(name): saved missing \(r):\n\(saved)")
            }
        }
        if let forbs = c["forbid_saved"] as? [String] {
            for f in forbs {
                #expect(!saved.contains(f), "\(name): saved contains forbidden \(f):\n\(saved)")
            }
        }
        if (c["check_idempotent"] as? Bool) == true {
            let saved2 = documentToSvg(svgToDocument(saved))
            #expect(saved == saved2, "\(name): round-trip not idempotent")
        }
        if let wantMode = c["expect_blend_mode"] as? String {
            let first = try #require(doc.layers.first?.children.first, "\(name): missing first element")
            #expect(first.blendMode.rawValue == wantMode, "\(name): blendMode mismatch")
        }
        if let wantRgb = c["expect_mask_leaf_rgb"] as? [Int], let tid = c["target_id"] as? String {
            let elem = try #require(findElementById(doc, tid), "\(name): target \(tid) missing")
            let mask = try #require(elem.mask, "\(name): mask missing")
            let fill = try #require(mask.subtreeElement.fill, "\(name): mask leaf fill missing")
            let (r, g, b, _) = fill.color.toRgba()
            let got = [Int((r * 255.0).rounded()), Int((g * 255.0).rounded()), Int((b * 255.0).rounded())]
            #expect(got == wantRgb, "\(name): mask leaf rgb mismatch")
        }
        if (c["expect_no_mask"] as? Bool) == true, let tid = c["target_id"] as? String {
            let elem = try #require(findElementById(doc, tid), "\(name): target \(tid) missing")
            #expect(elem.mask == nil, "\(name): expected no mask")
        }
    }
}

@Test func keptCarriageReturnEscapedAndRoundTripped() throws {
    #expect(escapeXml("a\r\nb").utf8.elementsEqual("a&#13;\nb".utf8))
    #expect(escapeXml("a\rb").utf8.elementsEqual("a&#13;b".utf8))
    #expect(escapeXml("&\r\"").utf8.elementsEqual("&amp;&#13;&quot;".utf8))

    func contentOf(_ d: Document) throws -> String {
        switch try #require(d.layers.first?.children.first) {
        case .text(let t): return t.content
        case .textPath(let tp): return tp.content
        default: throw NSError(domain: "SvgTests", code: 1)
        }
    }

    let cases: [(String, String)] = [
        (#"<text x="10" y="50" font-family="sans-serif" font-size="16" xml:space="preserve">a&#13;&#10;b</text>"#, "a\r\nb"),
        (#"<text x="10" y="50" font-family="sans-serif" font-size="16" xml:space="preserve">a&#13;b</text>"#, "a\rb"),
        (#"<text x="10" y="50" font-family="sans-serif" font-size="16" xml:space="preserve">a&#13;&#10;b&#10;c</text>"#, "a\r\nb\nc"),
        (#"<text font-family="sans-serif" font-size="16" xml:space="preserve"><textPath path="M10,50 L180,50">a&#13;&#10;b</textPath></text>"#, "a\r\nb"),
        (#"<text x="10" y="50" font-family="sans-serif" font-size="16" xml:space="preserve"><tspan>a&#13;&#10;b</tspan><tspan fill="rgb(255,0,0)">c</tspan></text>"#, "a\r\nbc"),
    ]
    for (body, want) in cases {
        let svg = #"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 100">"# + body + "</svg>"
        let d1 = svgToDocument(svg)
        #expect(try contentOf(d1).utf8.elementsEqual(want.utf8), "initial read for \(body)")
        let s1 = documentToSvg(d1)
        let s1Bytes = Data(s1.utf8)
        #expect(!s1.utf8.contains(0x0D), "raw CR leaked in:\n\(s1)")
        #expect(s1Bytes.range(of: Data("&#13;".utf8)) != nil, "missing &#13; in:\n\(s1)")
        #expect((try? XMLDocument(xmlString: s1, options: .nodeLoadExternalEntitiesNever))?.rootElement() != nil,
                "strict XML check failed:\n\(s1)")
        let d2 = svgToDocument(s1)
        #expect(try contentOf(d2).utf8.elementsEqual(want.utf8), "round-trip read for \(body)")
        #expect(documentToSvg(d2).utf8.elementsEqual(s1.utf8), "save2 != save1 for \(body)")
    }

    let attrSvg = #"<svg xmlns="http://www.w3.org/2000/svg" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" viewBox="0 0 100 100"><g inkscape:groupmode="layer" inkscape:label="a&#13;b"><rect width="10" height="10"/></g></svg>"#
    let ad1 = svgToDocument(attrSvg)
    #expect(try #require(ad1.layers[0].name).utf8.elementsEqual("a\rb".utf8))
    let as1 = documentToSvg(ad1)
    #expect(!as1.utf8.contains(0x0D), "raw CR leaked in attr:\n\(as1)")
    #expect(Data(as1.utf8).range(of: Data(#"inkscape:label="a&#13;b""#.utf8)) != nil, "missing escaped attr:\n\(as1)")
    #expect((try? XMLDocument(xmlString: as1, options: .nodeLoadExternalEntitiesNever))?.rootElement() != nil)
    let ad2 = svgToDocument(as1)
    #expect(try #require(ad2.layers[0].name).utf8.elementsEqual("a\rb".utf8))
    #expect(documentToSvg(ad2).utf8.elementsEqual(as1.utf8))
}

@Test func fillNoneIgnoresFillOpacityWhenComparingRanges() throws {
    func firstText(_ body: String) throws -> Text {
        let doc = svgToDocument(#"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="70">"# + body + "</svg>")
        guard case .text(let t) = try #require(doc.layers.first?.children.first) else {
            throw NSError(domain: "SvgTests", code: 1)
        }
        return t
    }

    for body in [
        ##"<text x="10" y="50" fill="#fc0"><tspan fill="none" fill-opacity=".5" stroke="#00c">A</tspan><tspan fill="none" stroke="#090">N</tspan></text>"##,
        ##"<text x="10" y="50" fill="#fc0"><tspan fill="none" stroke="#00c">A</tspan><tspan fill="none" fill-opacity=".5" stroke="#090">N</tspan></text>"##,
        ##"<text x="10" y="50" fill="#fc0"><tspan fill=" NONE " fill-opacity=".5" stroke="#00c">A</tspan><tspan fill="none" stroke="#090">N</tspan></text>"##,
    ] {
        let t = try firstText(body)
        #expect(t.fill == nil, "text fill should be lifted none: \(body)")
        #expect(t.tspans[0].fill == nil, "span 0 should inherit fill=none: \(body)")
        #expect(t.tspans[1].fill == nil, "span 1 should inherit fill=none: \(body)")
    }

    let tMixed = try firstText(
        ##"<text x="10" y="50" fill="none" fill-opacity=".5"><tspan fill="none" fill-opacity=".2" stroke="#00c">A</tspan><tspan fill="#c00" stroke="#090">N</tspan></text>"##
    )
    #expect(tMixed.fill == nil)
    #expect(tMixed.tspans[0].fill == nil)
    if case .paint(let f) = tMixed.tspans[1].fill {
        #expect(abs(f.opacity - 0.5) < 1e-6)
    } else {
        Issue.record("expected solid fill with inherited opacity 0.5, got \(String(describing: tMixed.tspans[1].fill))")
    }

    let tSolid = try firstText(
        ##"<text x="10" y="50" fill="#fc0"><tspan fill="#00c" fill-opacity=".5" stroke="#00c">A</tspan><tspan fill="#00c" stroke="#090">N</tspan></text>"##
    )
    #expect(tSolid.fill != nil)
    if case .paint(let f0) = tSolid.tspans[0].fill, case .paint(let f1) = tSolid.tspans[1].fill {
        #expect(abs(f0.opacity - 0.5) < 1e-6)
        #expect(abs(f1.opacity - 1.0) < 1e-6)
    } else {
        Issue.record("expected distinct solid fills")
    }

    let tOne = try firstText(
        ##"<text x="10" y="50" fill="#fc0"><tspan>A</tspan><tspan fill="none" fill-opacity=".5" stroke="#090">N</tspan></text>"##
    )
    #expect(tOne.fill != nil)
    #expect(tOne.tspans[0].fill == nil)
    #expect(tOne.tspans[1].fill == .noFill)
}

/// Row 759: unnamed and empty-id `<defs>` children are never kept as masters,
/// and a `<use>` pointing inside an empty-id `<defs>` wrapper opens cleanly.
@Test func unnamedDefsChildrenAreNotMasters() throws {
    let unnamed = svgToDocument(
        #"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><defs><g><rect width="10" height="10"/></g><rect id="" width="10" height="10"/></defs></svg>"#
    )
    #expect(unnamed.symbols.isEmpty)

    let named = svgToDocument(
        ##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><defs><g id="m"><rect width="10" height="10" fill="#f00"/></g></defs></svg>"##
    )
    #expect(named.symbols.map(\.id) == ["m"])

    let emptyWrap = svgToDocument(
        ##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><defs><g id=""><rect id="inner" width="20" height="20" fill="#f00" stroke="none"/></g></defs><use href="#inner"/></svg>"##
    )
    #expect(emptyWrap.symbols.isEmpty)
    let kids = emptyWrap.layers[0].children
    #expect(kids.count == 1)
    guard case .rect = kids[0] else {
        Issue.record("expected Rect, got \(kids[0])")
        return
    }
}

@Test func polygonAndPolylineFillRuleEvenOdd() {
    let pgSvg = ##"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="120"><polygon points="60,10 100,105 15,45 105,45 20,105" fill="#d33" fill-rule="evenodd"/></svg>"##
    #expect(svgUnreadParts(pgSvg).isEmpty)
    let pgDoc = svgToDocument(pgSvg)
    guard case .path(let pg) = pgDoc.layers[0].children[0] else {
        Issue.record("expected Path for evenodd polygon, got \(pgDoc.layers[0].children[0])")
        return
    }
    #expect(pg.fillRule == .evenodd)
    #expect(pg.d.count == 6)
    if case .moveTo = pg.d[0] {} else { Issue.record("expected moveTo") }
    if case .closePath = pg.d[5] {} else { Issue.record("expected closePath") }
    let pgSaved = documentToSvg(pgDoc)
    #expect(pgSaved.contains(#"fill-rule="evenodd""#))
    let pgRt = svgToDocument(pgSaved)
    guard case .path(let pg2) = pgRt.layers[0].children[0] else {
        Issue.record("expected Path after round-trip")
        return
    }
    #expect(pg2.fillRule == .evenodd)
    if case .closePath = pg2.d.last {} else { Issue.record("expected closePath after round-trip") }

    let plSvg = ##"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="120"><polyline points="60,10 100,105 15,45 105,45 20,105" fill="#d33" stroke="#115" stroke-width="4" fill-rule="evenodd"/></svg>"##
    #expect(svgUnreadParts(plSvg).isEmpty)
    let plDoc = svgToDocument(plSvg)
    guard case .path(let pl) = plDoc.layers[0].children[0] else {
        Issue.record("expected Path for evenodd polyline, got \(plDoc.layers[0].children[0])")
        return
    }
    #expect(pl.fillRule == .evenodd)
    #expect(pl.d.count == 5)
    if case .moveTo = pl.d[0] {} else { Issue.record("expected moveTo") }
    if case .lineTo = pl.d[4] {} else { Issue.record("expected lineTo") }
    let plSaved = documentToSvg(plDoc)
    #expect(plSaved.contains(#"fill-rule="evenodd""#))
    #expect(!plSaved.contains("Z"))
    let plRt = svgToDocument(plSaved)
    guard case .path(let pl2) = plRt.layers[0].children[0] else {
        Issue.record("expected Path after polyline round-trip")
        return
    }
    #expect(pl2.fillRule == .evenodd)
    #expect(!pl2.d.contains { if case .closePath = $0 { return true }; return false })

    // Nonzero / omitted fill-rule stays Polygon / Polyline.
    let keepSvg = ##"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="120"><polygon points="0,0 10,0 10,10" fill="#d33" fill-rule="nonzero"/><polyline points="0,0 10,0 10,10" fill="#d33"/></svg>"##
    let keepDoc = svgToDocument(keepSvg)
    if case .polygon = keepDoc.layers[0].children[0] {} else { Issue.record("expected Polygon") }
    if case .polyline = keepDoc.layers[0].children[1] {} else { Issue.record("expected Polyline") }

    // Empty and single-point evenodd polygon/polyline do not crash.
    let edgeSvg = ##"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="120"><polygon points="" fill-rule="evenodd"/><polyline points="" fill-rule="evenodd"/><polygon points="10,20" fill-rule="evenodd"/><polyline points="10,20" fill-rule="evenodd"/></svg>"##
    let edgeDoc = svgToDocument(edgeSvg)
    let wantLens = [0, 0, 2, 1]
    for (i, wantLen) in wantLens.enumerated() {
        guard case .path(let p) = edgeDoc.layers[0].children[i] else {
            Issue.record("edge \(i): expected Path")
            return
        }
        #expect(p.fillRule == .evenodd)
        #expect(p.d.count == wantLen)
    }

    // Inside <clipPath>, clip-rule (default nonzero) still overrides fill-rule="evenodd".
    let clipSvg = ##"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="120"><defs><clipPath id="c"><polygon points="60,10 100,105 15,45 105,45 20,105" fill-rule="evenodd"/></clipPath></defs><rect width="120" height="120" fill="#d33" clip-path="url(#c)"/></svg>"##
    let clipDoc = svgToDocument(clipSvg)
    guard case .rect(let r) = clipDoc.layers[0].children[0], let mask = r.mask else {
        Issue.record("expected clipped Rect")
        return
    }
    guard case .path(let cp) = mask.subtree.first else {
        Issue.record("expected Path in clip mask")
        return
    }
    #expect(cp.fillRule == .nonzero)

    // Live <defs> polygon master with fill-rule="evenodd" keeps evenodd on the symbol master.
    let symSvg = ##"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="120"><defs><polygon id="star" points="60,10 100,105 15,45 105,45 20,105" fill="#d33" stroke="none" fill-rule="evenodd"/></defs><use href="#star"/></svg>"##
    let symDoc = svgToDocument(symSvg)
    #expect(symDoc.symbols.count == 1)
    guard case .path(let sp) = symDoc.symbols[0] else {
        Issue.record("expected Path symbol master")
        return
    }
    #expect(sp.fillRule == .evenodd)
}

@Test func missingStrokeGradientUrlPaintsNoneOrFallback() throws {
    func firstRect(_ body: String) throws -> Rect {
        let svg = #"<svg xmlns="http://www.w3.org/2000/svg" xmlns:jas="urn:jas:1" width="60" height="60">"# + body + "</svg>"
        let doc = svgToDocument(svg)
        guard case .rect(let r) = doc.layers.first?.children.first else {
            throw NSError(domain: "SvgTests", code: 1, userInfo: [NSLocalizedDescriptionKey: "expected rect"])
        }
        return r
    }
    for strokeVal in ["url(#no)", "url(#no) none", "url(#no) transparent"] {
        let r = try firstRect(#"<rect x="5" y="5" width="40" height="40" fill="none" stroke="\#(strokeVal)" stroke-width="6"/>"#)
        #expect(r.stroke == nil, "\(strokeVal) must not paint a black stroke")
        #expect(r.strokeGradient == nil)
    }
    let rFb = try firstRect(#"<rect x="5" y="5" width="40" height="40" fill="none" stroke="url(#no) red" stroke-width="6"/>"#)
    let fbColor = try #require(rFb.stroke?.color)
    let (cr, cg, cb, ca) = fbColor.toRgba()
    #expect(abs(cr - 1.0) < 1e-6 && abs(cg) < 1e-6 && abs(cb) < 1e-6 && abs(ca - 1.0) < 1e-6)
    #expect(rFb.strokeGradient == nil)

    let rReal = try firstRect(
        #"<defs><linearGradient id="g"><stop offset="0" stop-color="red"/><stop offset="1" stop-color="blue"/></linearGradient></defs><rect x="5" y="5" width="40" height="40" fill="none" stroke="url(#g)" stroke-width="6"/>"#
    )
    let realCol = try #require(rReal.stroke?.color)
    let (rr, rg, rb, ra) = realCol.toRgba()
    #expect(abs(rr) < 1e-6 && abs(rg) < 1e-6 && abs(rb) < 1e-6 && abs(ra - 1.0) < 1e-6 && rReal.strokeGradient != nil)

    let jasGrad = #"{&quot;angle&quot;:0.0,&quot;aspect_ratio&quot;:100.0,&quot;dither&quot;:false,&quot;method&quot;:&quot;classic&quot;,&quot;nodes&quot;:[],&quot;stops&quot;:[{&quot;color&quot;:{&quot;a&quot;:1.0,&quot;b&quot;:0.0,&quot;g&quot;:0.0,&quot;r&quot;:1.0,&quot;space&quot;:&quot;rgb&quot;},&quot;location&quot;:0.0,&quot;midpoint_to_next&quot;:50.0,&quot;opacity&quot;:100.0},{&quot;color&quot;:{&quot;a&quot;:1.0,&quot;b&quot;:1.0,&quot;g&quot;:0.0,&quot;r&quot;:0.0,&quot;space&quot;:&quot;rgb&quot;},&quot;location&quot;:100.0,&quot;midpoint_to_next&quot;:50.0,&quot;opacity&quot;:100.0}],&quot;stroke_sub_mode&quot;:&quot;within&quot;,&quot;type&quot;:&quot;linear&quot;}"#
    let rJas = try firstRect(#"<rect jas:stroke-gradient="\#(jasGrad)" x="5" y="5" width="40" height="40" fill="none" stroke="url(#no)" stroke-width="6"/>"#)
    #expect(rJas.stroke != nil && rJas.strokeGradient != nil)
}

@Test func doctypeNamesMatchChromeAndKeepQnameControls() throws {
    let ns = #"xmlns="http://www.w3.org/2000/svg""#
    for ok in [
        #"<!DOCTYPE a:b><svg \#(ns)><rect width="10" height="10"/></svg>"#,
        #"<!DOCTYPE a:b:c><svg \#(ns)><rect width="10" height="10"/></svg>"#,
        #"<!DOCTYPE svg [<!ELEMENT a:b:c ANY>]><svg \#(ns)><rect width="10" height="10"/></svg>"#,
        #"<!DOCTYPE svg [<!ATTLIST svg>]><svg \#(ns)><rect width="10" height="10"/></svg>"#,
        #"<!DOCTYPE svg[]><svg \#(ns)><rect width="10" height="10"/></svg>"#,
        #"<!DOCTYPE svg [<!ENTITY % p "">%p;]><svg \#(ns)><rect width="10" height="10"/></svg>"#,
    ] {
        let doc = try #require(trySvgToDocument(ok), "must open: \(ok)")
        #expect(doc.layers.first?.children.count == 1, "expected 1 rect: \(ok)")
    }
    for bad in [
        #"<!DOCTYPE 1a><svg \#(ns)><rect width="10" height="10"/></svg>"#,
        #"<!DOCTYPE ><svg \#(ns)><rect width="10" height="10"/></svg>"#,
        #"<!DOCTYPE []><svg \#(ns)><rect width="10" height="10"/></svg>"#,
        #"<!DOCTYPE svg [<!ENTITY a:b "x">]><svg \#(ns)><rect width="10" height="10"/></svg>"#,
        #"<!DOCTYPE svg [<!ENTITY 1a "x">]><svg \#(ns)><rect width="10" height="10"/></svg>"#,
        #"<!DOCTYPE svg [<!ENTITY % :a "x">]><svg \#(ns)><rect width="10" height="10"/></svg>"#,
        #"<!DOCTYPE svg [<!ENTITY %a "x">]><svg \#(ns)><rect width="10" height="10"/></svg>"#,
        #"<!DOCTYPE svg [<!NOTATION a: SYSTEM "x">]><svg \#(ns)><rect width="10" height="10"/></svg>"#,
        #"<!DOCTYPE svg [<!ELEMENT 1a ANY>]><svg \#(ns)><rect width="10" height="10"/></svg>"#,
        #"<!DOCTYPE svg [<!ATTLIST svg 1a CDATA #IMPLIED>]><svg \#(ns)><rect width="10" height="10"/></svg>"#,
        #"<!DOCTYPE svg [<!ATTLIST svg ok (x|y) "x" 1a CDATA #IMPLIED>]><svg \#(ns)><rect width="10" height="10"/></svg>"#,
        #"<!DOCTYPE svg [<?a:b x?>]><svg \#(ns)><rect width="10" height="10"/></svg>"#,
        #"<!DOCTYPE svg [<?xml x?>]><svg \#(ns)><rect width="10" height="10"/></svg>"#,
        #"<!DOCTYPE svg [<!FOO bar>]><svg \#(ns)><rect width="10" height="10"/></svg>"#,
    ] {
        #expect(trySvgToDocument(bad) == nil, "must refuse: \(bad)")
    }
}

/// Row 905: `svgUnreadParts` stays linear on kept blanks with long dx/y lists.
@Test func svgUnreadPartsLinearOnKeptBlanks() {
    func makeDx(_ n: Int, extra: String = "", dxVal: String = "0") -> String {
        let dxs = Array(repeating: dxVal, count: n).joined(separator: " ")
        let spaces = String(repeating: " ", count: n)
        return #"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 9 9"><text xml:space="preserve"\#(extra) x="1" y="5" dx="\#(dxs)">a\#(spaces)</text></svg>"#
    }
    func makeY(_ n: Int, extra: String = "") -> String {
        let ys = Array(repeating: "5", count: n).joined(separator: " ")
        let spaces = String(repeating: " ", count: n)
        return #"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 9 9"><text xml:space="preserve"\#(extra) x="1" y="\#(ys)">a\#(spaces)</text></svg>"#
    }

    // Small guard first so a cubic regression fails quickly, then n = 10,000.
    let cases: [(String, String)] = [
        ("dx-600", makeDx(600)),
        ("y-600", makeY(600)),
        ("dx-10000", makeDx(10_000)),
        ("y-10000", makeY(10_000)),
    ]
    for (label, svg) in cases {
        let t0 = Date()
        let got = svgUnreadParts(svg)
        let dt = Date().timeIntervalSince(t0)
        #expect(got.isEmpty, "\(label): unexpected \(got)")
        #expect(dt < 10.0, "\(label) took \(dt)s (expected < 10.0s)")
    }

    #expect(svgUnreadParts(makeDx(200, extra: #" text-anchor="middle""#, dxVal: "2")) == ["text_places"])
    #expect(svgUnreadParts(makeY(200, extra: #" text-anchor="end""#)) == ["text_places"])
    #expect(svgUnreadParts(makeDx(200, extra: #" direction="rtl""#, dxVal: "2")) == ["text_places"])

    // Two chunks: chunk 0 is middle-anchored, chunk 1 resets starts_x with
    // text-anchor="start" and a trailing kept space carrying dx="0 2".
    let twoChunk = #"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><text xml:space="preserve" x="10" y="20"><tspan text-anchor="middle">a</tspan><tspan x="50" text-anchor="start" dx="0 2">b </tspan></text></svg>"#
    #expect(svgUnreadParts(twoChunk).isEmpty)
}

@Test func maskNormalizeAndIdsCorpus() throws {
    let url = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
        .appendingPathComponent("test_fixtures")
        .appendingPathComponent("algorithms/mask_normalize_and_ids.json")
    let data = try Data(contentsOf: url)
    let fixture = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])

    func collectIds(_ e: Element) -> [String] {
        var out: [String] = []
        e.forEachPartIncludingMasks { part in
            if let id = part.id { out.append(id) }
        }
        return out
    }

    // 1. normalizeDocument normalizes rgba inside Mask.subtree
    let doc = svgToDocument(try #require(fixture["normalize_mask_svg"] as? String))
    let host = doc.layers[0].children[0]
    let mask = try #require(host.mask)
    var foundRect = false
    mask.subtreeElement.forEachPartIncludingMasks { part in
        if case .rect(let r) = part {
            foundRect = true
            if let f = r.fill {
                #expect(abs(f.color.alpha - 1.0) < 1e-6)
                #expect(abs(f.opacity - 0.5) < 1e-6)
            } else {
                Issue.record("mask rect missing fill")
            }
            if let s = r.stroke {
                #expect(abs(s.color.alpha - 1.0) < 1e-6)
                #expect(abs(s.opacity - 0.25) < 1e-6)
            } else {
                Issue.record("mask rect missing stroke")
            }
        }
    }
    #expect(foundRect)

    // Also TransformedElem.child and CompoundShape.operands in normalizeDocument
    let rawRect = Element.rect(Rect(
        x: 0, y: 0, width: 10, height: 10,
        fill: Fill(color: Color(r: 1, g: 0, b: 0, a: 0.5), opacity: 1.0)
    ))
    let wrapped = Element.live(.transformed(TransformedElem(
        child: rawRect, matrix: .scale(2, 2), scaleStrokes: false
    )))
    let comp = Element.live(.compoundShape(CompoundShape(
        operation: .union, operands: [rawRect], name: nil, fill: nil, stroke: nil
    )))
    let normDoc = normalizeDocument(Document(layers: [Layer(name: "L", children: [wrapped, comp])]))
    if case .live(.transformed(let t)) = normDoc.layers[0].children[0],
       case .rect(let r) = t.child, let f = r.fill {
        #expect(abs(f.color.alpha - 1.0) < 1e-6 && abs(f.opacity - 0.5) < 1e-6)
    } else {
        Issue.record("expected normalized transformed rect")
    }
    if case .live(.compoundShape(let cs)) = normDoc.layers[0].children[1],
       case .rect(let r) = cs.operands[0], let f = r.fill {
        #expect(abs(f.color.alpha - 1.0) < 1e-6 && abs(f.opacity - 0.5) < 1e-6)
    } else {
        Issue.record("expected normalized compound rect")
    }

    // 2a. canvas element first, mask duplicate cleared
    let d2a = svgToDocument(try #require(fixture["dedupe_canvas_then_mask_svg"] as? String))
    #expect(d2a.layers[0].children[0].id == "dup")
    let mids2a = collectIds(try #require(d2a.layers[0].children[1].mask).subtreeElement)
    #expect(!mids2a.contains("dup"))
    #expect(mids2a.contains("mg"))

    // 2b. mask first, later canvas duplicate cleared
    let d2b = svgToDocument(try #require(fixture["dedupe_mask_then_canvas_svg"] as? String))
    let mids2b = collectIds(try #require(d2b.layers[0].children[0].mask).subtreeElement)
    #expect(mids2b.contains("dup"))
    #expect(d2b.layers[0].children[1].id == nil)

    // 2c. host and its own mask share id -> host keeps it, mask cleared
    let d2c = svgToDocument(try #require(fixture["dedupe_host_and_own_mask_svg"] as? String))
    #expect(d2c.layers[0].children[0].id == "same")
    let mids2c = collectIds(try #require(d2c.layers[0].children[0].mask).subtreeElement)
    #expect(!mids2c.contains("same"))

    // 3. clearingIds & copySelection clear ids inside mask subtree
    let d3 = svgToDocument(try #require(fixture["copy_and_paste_masked_svg"] as? String))
    #expect(d3.elementIds.contains("mhost") && d3.elementIds.contains("mg1") && d3.elementIds.contains("mr1"))
    let cleared = d3.layers[0].children[0].clearingIds()
    #expect(collectIds(cleared).isEmpty)

    let m3 = Model(document: d3.replacing(selection: [ElementSelection.all([0, 0])]))
    Controller(model: m3).copySelection(dx: 10, dy: 0)
    #expect(collectIds(m3.document.layers[0].children[1]).isEmpty)

    // 4. paste renames mask ids so no duplicates exist
    let m4 = Model(document: d3)
    let svgPayload = documentToSvg(d3)
    #expect(applyPaste(m4, svg: svgPayload, offset: 20.0, preserveLayers: false))
    var pastedIds: [String] = []
    for l in m4.document.layers {
        pastedIds.append(contentsOf: collectIds(.layer(l)))
    }
    #expect(pastedIds.count == Set(pastedIds).count, "duplicate ids after paste: \(pastedIds)")
    for want in ["mhost", "mg1", "mr1", "mhost-2", "mg1-2", "mr1-2"] {
        #expect(pastedIds.contains(want), "missing \(want) in \(pastedIds)")
    }

    // 5. Order 345(g): DependencyIndex walks Mask.subtree for edges only
    // (mask-internal ids stay out of targetable, matching rebuildIdIndex),
    // while live copies inside a mask targeting a canvas element register rdeps
    // and trigger orphanedReferences when the canvas target is deleted.
    let d5MaskTarget = svgToDocument(try #require(fixture["mask_live_copy_svg"] as? String))
    #expect(rebuildIdIndex(d5MaskTarget)["a"] == nil)
    let idx5Mask = DependencyIndex.build(d5MaskTarget)
    #expect(idx5Mask.deps["c"] == ["a"])
    #expect(idx5Mask.rdeps.isEmpty)
    #expect(idx5Mask.dangling == ["c"])

    let d5CanvasRef = svgToDocument(try #require(fixture["canvas_ref_to_mask_id_svg"] as? String))
    #expect(rebuildIdIndex(d5CanvasRef)["a"] == nil)
    let idx5Canvas = DependencyIndex.build(d5CanvasRef)
    #expect(idx5Canvas.rdeps.isEmpty)
    #expect(idx5Canvas.dangling == ["u"])

    let d5 = svgToDocument(try #require(fixture["mask_live_copy_of_canvas_svg"] as? String))
    let idx5 = DependencyIndex.build(d5)
    #expect(idx5.dangling.isEmpty)
    #expect(idx5.rdeps["a"] == ["c"])
    #expect(DependencyIndex.orphanedReferences(d5, [[0, 0]]) == ["c"])
    #expect(DependencyIndex.orphanedReferences(d5, [[0, 0], [0, 1]]) == [])
    let m5 = Model(document: d5.replacing(selection: [ElementSelection.all([0, 1])]))
    Controller(model: m5).copySelection(dx: 0, dy: 50)
    #expect(DependencyIndex.orphanedReferences(m5.document, [[0, 0]]) == ["/0/2/mask/1", "c"])
    #expect(DependencyIndex.orphanedReferences(m5.document, [[0, 0], [0, 1]]) == ["/0/2/mask/1"])
    #expect(DependencyIndex.orphanedReferences(m5.document, [[0, 0], [0, 1], [0, 2]]) == [])

    // 6. Order 345(a): pasting a shape (or group member) whose mask holds a
    // live copy brings its symbol master into an empty target, and renames both
    // master and mask live copy when the target already holds another symbol of that id.
    func collectRefTargets(_ e: Element) -> [String] {
        var out: [String] = []
        e.forEachPartIncludingMasks { part in
            if case .live(.reference(let r)) = part { out.append(r.target.id) }
        }
        return out
    }
    let conflictTargetSvg = try #require(fixture["paste_mask_ref_conflict_target_svg"] as? String)
    for key in ["paste_mask_ref_shape_svg", "paste_mask_ref_group_member_svg"] {
        let payload = try #require(fixture[key] as? String)
        // (i) empty target
        let mEmpty = Model(document: Document(layers: [Layer(name: "L", children: [])]))
        #expect(applyPaste(mEmpty, svg: payload, offset: 24.0, preserveLayers: false), "\(key) empty paste")
        #expect(mEmpty.document.symbols.map(\.id) == ["msym"], "\(key) empty symbols")
        let pastedElem = try #require(mEmpty.document.layers[0].children.last)
        #expect(collectRefTargets(pastedElem) == ["msym"], "\(key) empty refs")

        // (ii) target holding another symbol with id="msym"
        let mConf = Model(document: svgToDocument(conflictTargetSvg))
        #expect(applyPaste(mConf, svg: payload, offset: 24.0, preserveLayers: false), "\(key) conflict paste")
        #expect(mConf.document.symbols.map(\.id) == ["msym", "msym-2"], "\(key) conflict symbols")
        let pastedElemC = try #require(mConf.document.layers[0].children.last)
        #expect(collectRefTargets(pastedElemC) == ["msym-2"], "\(key) conflict refs")
    }

    // Control: plain shape with unused symbol brings no symbol.
    let mPlain = Model(document: Document(layers: [Layer(name: "L", children: [])]))
    let plainPayload = try #require(fixture["paste_plain_shape_with_unused_sym_svg"] as? String)
    #expect(applyPaste(mPlain, svg: plainPayload, offset: 24.0, preserveLayers: false), "plain paste")
    #expect(mPlain.document.symbols.isEmpty)

    // 7. Order 345(c): Scale Strokes OFF live copy whose original wears a mask
    // with an id clears mask ids on the drawn stand-in so saved SVG holds it once.
    let d7 = svgToDocument(try #require(fixture["scale_strokes_off_ref_masked_svg"] as? String))
    if case .live(.transformed(let t7)) = d7.layers[0].children[1] {
        #expect(abs(t7.matrix.a - 2.0) < 1e-6 && abs(t7.matrix.d - 2.0) < 1e-6)
    } else {
        Issue.record("expected TransformedElem at [0, 1]")
    }
    let saved7 = documentToSvg(d7)
    let midCount = saved7.components(separatedBy: #"id="mid""#).count - 1
    #expect(midCount == 1, "expected id=\"mid\" once in saved SVG:\n\(saved7)")

    // 8. Order 345(h) & (j): settleNames brings a symbol whose mask holds the
    // referenced id into both an empty target and a target holding a DIFFERENT
    // element of that id inside a mask (isTheDocuments walks masks).
    let refSymMaskSvg = try #require(fixture["paste_ref_to_symbol_mask_id_svg"] as? String)
    let refSymConfSvg = try #require(fixture["paste_ref_to_symbol_mask_id_conflict_target_svg"] as? String)
    let mSymEmpty = Model(document: Document(layers: [Layer(name: "L", children: [])]))
    #expect(applyPaste(mSymEmpty, svg: refSymMaskSvg, offset: 10.0, preserveLayers: false))
    #expect(mSymEmpty.document.symbols.map(\.id) == ["sym_host"])

    let mSymConf = Model(document: svgToDocument(refSymConfSvg))
    #expect(applyPaste(mSymConf, svg: refSymMaskSvg, offset: 10.0, preserveLayers: false))
    #expect(mSymConf.document.symbols.map(\.id) == ["sym_host"])
    let symMask = try #require(mSymConf.document.symbols[0].mask)
    #expect(collectIds(symMask.subtreeElement) == ["inner_mid-2"])
    let pastedU = try #require(mSymConf.document.layers[0].children.last)
    #expect(collectRefTargets(pastedU) == ["inner_mid-2"])

    // 9. Order 345(j): settleNames `held` walks masks on drawing.layers, and
    // copy-side originalsNeeded walks masks on selected elements.
    let mheldRect: Element = .rect(Rect(x: 0, y: 0, width: 10, height: 10, id: "mheld"))
    let holderRect: Element = .rect(Rect(
        x: 0, y: 0, width: 20, height: 20,
        mask: Mask(subtreeElement: mheldRect),
        id: "holder"
    ))
    let uHeld: Element = .live(.reference(ReferenceElem(target: ElementRef("mheld"), name: nil, id: "u_held")))
    let heldDrawing = Document(
        layers: [Layer(name: "L", children: [holderRect, uHeld])],
        symbols: [mheldRect]
    )
    let (_, broughtHeld) = settleNames(Document(layers: [Layer(name: "L", children: [])]), heldDrawing)
    #expect(broughtHeld.isEmpty)

    let dCopy = svgToDocument(try #require(fixture["paste_mask_ref_shape_svg"] as? String))
    let needed = originalsNeeded(dCopy, [dCopy.layers[0].children[0]])
    #expect(needed.map(\.id) == ["msym"])

    // 10. Order 345(j): pasting a Layer whose id is named from inside a mask
    // with preserveLayers=false wraps the layer as a Group keeping that id.
    let lyrMaskSvg = try #require(fixture["paste_layer_named_from_mask_svg"] as? String)
    let mLyr = Model(document: Document(layers: [Layer(name: "L", children: [])]))
    #expect(applyPaste(mLyr, svg: lyrMaskSvg, offset: 10.0, preserveLayers: false))
    let hasLyrGroup = mLyr.document.layers[0].children.contains { elem in
        if case .group(let g) = elem { return g.id == "lyr_target" }
        return false
    }
    #expect(hasLyrGroup, "expected Group id='lyr_target'")

    // 11. Order 350: pasting a symbol that holds a dangling live copy
    // (directly or inside its mask) into another page holding the same symbol
    // reuses it instead of doubling it to msym-2.
    for key in [
        "paste_symbol_with_dangling_ref_svg",
        "paste_symbol_whose_mask_has_dangling_ref_svg",
    ] {
        let payload = try #require(fixture[key] as? String)
        let mDang = Model(document: svgToDocument(payload))
        #expect(applyPaste(mDang, svg: payload, offset: 24.0, preserveLayers: false), "\(key) paste")
        #expect(mDang.document.symbols.map(\.id) == ["msym"], "\(key) doubled symbol")
        let pastedD = try #require(mDang.document.layers[0].children.last)
        #expect(collectRefTargets(pastedD) == ["msym"], "\(key) target")
    }
}
