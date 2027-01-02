import Testing
import PDFKit
@testable import JasLib

@Test func pdfSmokeDefaultDocIsValidPdf() {
    let doc = Document()
    let data = documentToPdf(doc)
    #expect(data.count > 0)
    let pdf = PDFDocument(data: data)
    #expect(pdf != nil)
}

@Test func pdfOneArtboardYieldsOnePage() {
    // Document() seeds one default Letter artboard via newEmptyDocument
    // path; here we use the explicit init which leaves artboards empty.
    // To get one artboard, pass it through newEmptyDocument.
    let doc = Document.newEmptyDocument(idGenerator: { "ab1" })
    let data = documentToPdf(doc)
    let pdf = PDFDocument(data: data)!
    #expect(pdf.pageCount == 1)
}

@Test func pdfNArtboardsYieldsNPages() {
    let abs = [
        Artboard(id: "a", name: "A1", x: 0, y: 0, width: 100, height: 100),
        Artboard(id: "b", name: "A2", x: 0, y: 200, width: 200, height: 200),
        Artboard(id: "c", name: "A3", x: 0, y: 500, width: 50, height: 50),
    ]
    let doc = Document(artboards: abs)
    let data = documentToPdf(doc)
    let pdf = PDFDocument(data: data)!
    #expect(pdf.pageCount == 3)
}

@Test func pdfIgnoreArtboardsCollapsesToOnePage() {
    let abs = [
        Artboard(id: "a", name: "A1", x: 0, y: 0, width: 100, height: 100),
        Artboard(id: "b", name: "A2", x: 200, y: 200, width: 200, height: 200),
    ]
    let doc = Document(
        artboards: abs,
        printPreferences: PrintPreferences(ignoreArtboards: true)
    )
    let data = documentToPdf(doc)
    let pdf = PDFDocument(data: data)!
    #expect(pdf.pageCount == 1)
    let mediaBox = pdf.page(at: 0)!.bounds(for: .mediaBox)
    // Union covers (0..400, 0..400).
    #expect(mediaBox.width == 400)
    #expect(mediaBox.height == 400)
}

/// The drawing of a case of `test_fixtures/print/sheets.json`. Rust's twin is in
/// `geometry/print_pages.rs`.
private func drawing(_ c: [String: Any]) throws -> Document {
    func number(_ v: Any) -> Double { (v as! NSNumber).doubleValue }
    let boards = (c["artboards"] as! [[Any]]).enumerated().map { i, b in
        Artboard(id: "a\(i)", name: "A\(i)", x: number(b[0]), y: number(b[1]), width: number(b[2]), height: number(b[3]))
    }
    func rects(_ key: String, _ visibility: Visibility) -> [Element] {
        (c[key] as? [[Any]] ?? []).map { r in
            Element.rect(Rect(x: number(r[0]), y: number(r[1]), width: number(r[2]), height: number(r[3]), fill: Fill(color: .black)))
                .withVisibility(visibility)
        }
    }
    var p = PrintPreferences()
    for (key, value) in try #require(c["prefs"] as? [String: Any]) {
        let val: Value = (value as? String).map { .string($0) }
            ?? (CFGetTypeID(value as CFTypeRef) == CFBooleanGetTypeID() ? .bool(value as! Bool) : .number(number(value)))
        let field = String(key.dropFirst(4))
        switch key.prefix(4) {
        case "mab_": p = try #require(applyMarksAndBleedField(p, field: field, val: val), "\(key)")
        case "out_" where field.hasPrefix("ink"):
            p = try #require(applyOutputInkField(p, index: Int(field.dropFirst(3).prefix(1))!, field: String(field.dropFirst(5)), val: val), "\(key)")
        case "out_": p = try #require(applyOutputField(p, field: field, val: val), "\(key)")
        default: p = try #require(applyPrintPrefField(p, field: key, val: val), "\(key)")
        }
    }
    let layer = Layer(children: rects("rects", .preview) + [.group(Group(children: rects("hidden", .invisible)))])
    return Document(layers: [layer], artboards: boards, printPreferences: p)
}

/// EXPORT.md, The pages. The cases are shared with Rust: the sheets as they are
/// worked out, and the PDF's own pages.
@Test func aJobPrintsOnTheseSheets() throws {
    let root = try #require(try JSONSerialization.jsonObject(with: Data(contentsOf: URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
        .appendingPathComponent("test_fixtures").appendingPathComponent("print/sheets.json"))) as? [String: Any])
    let cases = try #require(root["cases"] as? [[String: Any]])
    #expect(cases.count >= 50)
    func near(_ a: Double, _ b: Any) -> Bool { abs(a - (b as! NSNumber).doubleValue) < 1e-6 }
    for c in cases {
        let name = c["name"] as! String
        let doc = try drawing(c)
        let pages = printPages(doc), sheets = printSheets(doc, pages)
        let want = c["sheets"] as! [[String: Any]]
        #expect(sheets.count == want.count, "\(name): \(sheets)")
        guard sheets.count == want.count else { continue }
        for (i, (sheet, want)) in zip(sheets, want).enumerated() {
            let page = pages[sheet.page]
            let board = page.board == nil ? 0 : doc.artboards.firstIndex { $0.x == page.srcX }! + 1
            let size = want["size"] as! [Any], at = want["at"] as! [Any]
            #expect(board == want["artboard"] as! Int, "\(name), sheet \(i): its artboard")
            #expect(page.separationLabel == want["ink"] as? String, "\(name), sheet \(i): its ink")
            #expect(near(sheet.w, size[0]) && near(sheet.h, size[1]) && near(sheet.scale, want["scale"]!)
                && near(sheet.x, at[0]) && near(sheet.y, at[1]), "\(name), sheet \(i): \(sheet), not \(want)")
        }
        let pdf = try #require(PDFDocument(data: documentToPdf(doc)))
        #expect(pdf.pageCount == sheets.count, "\(name)")
        for (i, sheet) in sheets.enumerated() {
            let box = try #require(pdf.page(at: i)).bounds(for: .mediaBox)
            #expect(abs(box.width - sheet.w) < 1e-3 && abs(box.height - sheet.h) < 1e-3, "\(name): \(box)")
        }
    }
}

/// A poster's second sheet shows what lies there, twice as large and where it
/// belongs, and of the marks those that reach it.
@Test func aSheetOfAPosterShowsItsPart() throws {
    let black = Element.rect(Rect(x: 60, y: 10, width: 20, height: 20, fill: Fill(color: .black)))
    let p = PrintPreferences(mediaSize: .custom, mediaWidth: 100, mediaHeight: 100, scalingMode: .tile, customScale: 200)
    let doc = Document(layers: [Layer(children: [black])], artboards: [Artboard(id: "a", name: "A", x: 0, y: 0, width: 100, height: 50)],
                       printPreferences: p)
    let page = try #require(PDFDocument(data: documentToPdf(doc))?.page(at: 1))
    let cg = CGContext(data: nil, width: 100, height: 100, bitsPerComponent: 8, bytesPerRow: 400,
                       space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    page.draw(with: .mediaBox, to: cg)
    let px = cg.data!.assumingMemoryBound(to: UInt8.self)
    func inked(_ x: Int, _ y: Int) -> Bool { px[(y * 100 + x) * 4 + 3] > 127 }
    #expect(inked(22, 22) && inked(58, 58))
    #expect(!inked(18, 22) && !inked(22, 18) && !inked(62, 58) && !inked(58, 62))
}

@Test func pdfEmptyDocPicksFallbackPageSize() {
    // Direct init() leaves artboards empty; collectPages then falls
    // through to a single 612x792 page.
    let doc = Document()
    let data = documentToPdf(doc)
    let pdf = PDFDocument(data: data)!
    #expect(pdf.pageCount == 1)
    let mediaBox = pdf.page(at: 0)!.bounds(for: .mediaBox)
    #expect(mediaBox.width == 612)
    #expect(mediaBox.height == 792)
}

@Test func pdfSeparationsEmitsOnePagePerEnabledInk() {
    let abs = [Artboard(id: "a", name: "A1", x: 0, y: 0, width: 100, height: 100)]
    let prefs = PrintPreferences(output: Output(mode: .separations))
    let doc = Document(artboards: abs, printPreferences: prefs)
    let data = documentToPdf(doc)
    let pdf = PDFDocument(data: data)!
    // Default 4 process inks all enabled → 4 pages.
    #expect(pdf.pageCount == 4)
}

@Test func pdfSeparationsSkipsUnprintedInks() {
    let abs = [Artboard(id: "a", name: "A1", x: 0, y: 0, width: 100, height: 100)]
    var inks = InkOverride.processCmykDefaults
    inks[0] = InkOverride(name: inks[0].name, print: false, frequency: inks[0].frequency,
                          angle: inks[0].angle, dotShape: inks[0].dotShape)
    inks[1] = InkOverride(name: inks[1].name, print: false, frequency: inks[1].frequency,
                          angle: inks[1].angle, dotShape: inks[1].dotShape)
    let prefs = PrintPreferences(output: Output(mode: .separations, inks: inks))
    let doc = Document(artboards: abs, printPreferences: prefs)
    let data = documentToPdf(doc)
    let pdf = PDFDocument(data: data)!
    // Only Yellow + Black left enabled → 2 pages.
    #expect(pdf.pageCount == 2)
}

@Test func pdfSeparationsWithZeroEnabledInksFallsBackToComposite() {
    let abs = [Artboard(id: "a", name: "A1", x: 0, y: 0, width: 100, height: 100)]
    let inks = InkOverride.processCmykDefaults.map { ink in
        InkOverride(name: ink.name, print: false, frequency: ink.frequency,
                    angle: ink.angle, dotShape: ink.dotShape)
    }
    let prefs = PrintPreferences(output: Output(mode: .separations, inks: inks))
    let doc = Document(artboards: abs, printPreferences: prefs)
    let data = documentToPdf(doc)
    let pdf = PDFDocument(data: data)!
    // Empty ink list shouldn't yield an empty PDF — fall through to
    // the single composite page.
    #expect(pdf.pageCount == 1)
}

@Test func pdfCompositeModeUnchangedByPhase3Changes() {
    // Composite is the default; ensure adding the Output sub-record
    // didn't perturb the page count for a default-options document.
    let doc = Document()
    let data = documentToPdf(doc)
    let pdf = PDFDocument(data: data)!
    #expect(pdf.pageCount == 1)
}

@Test func pdfNonDefaultPhase6ValuesDontBreakOutput() {
    // Phase 6 v1 stores Advanced + Phase 6 DocumentSetup fields
    // but defers the rendering effects (rasterize-as-bitmap, the
    // flattener pipelines, simulated paper, white-overprint
    // discard). Smoke-test that having non-default values
    // doesn't crash the emitter.
    let advanced = Advanced(printAsBitmap: true,
                            overprintFlattenerPreset: .highResolution)
    let setup = DocumentSetup(
        paperColor: "#fff8e7",
        simulateColoredPaper: true,
        transparencyFlattenerPreset: .highResolution,
        discardWhiteOverprint: true)
    let prefs = PrintPreferences(advanced: advanced)
    let doc = Document(documentSetup: setup, printPreferences: prefs)
    let data = documentToPdf(doc)
    let pdf = PDFDocument(data: data)
    #expect(pdf != nil)
    #expect(pdf?.pageCount == 1)
}

@Test func pdfNonDefaultRenderingIntentProducesValidPdf() {
    // Smoke: ColorManagement.renderingIntent ≠ .relativeColorimetric
    // propagates through the emitter (CGContext.setRenderingIntent)
    // without breaking the output envelope.
    let cm = ColorManagement(renderingIntent: .perceptual)
    let prefs = PrintPreferences(colorManagement: cm)
    let doc = Document(printPreferences: prefs)
    let data = documentToPdf(doc)
    #expect(PDFDocument(data: data) != nil)
}

@Test func pdfNonDefaultFlatnessProducesValidPdf() {
    // Smoke: Graphics.flatness ≠ 1 propagates through the emitter
    // (CGContext.setFlatness) without breaking the output envelope.
    // Can't easily inspect the path-flattening tolerance in the
    // generated PDF stream from outside CG, so settle for a valid
    // PDF + page-count assertion.
    let prefs = PrintPreferences(graphics: Graphics(flatness: 5.0))
    let doc = Document(printPreferences: prefs)
    let data = documentToPdf(doc)
    #expect(PDFDocument(data: data) != nil)
}
