import AppKit
import CoreText
import Foundation
import PDFKit
import Testing
@testable import JasLib

/// Row 681 (Item 39): Core Text defaults to natural UBA paragraph direction,
/// reversing a line that begins with Hebrew or Arabic (`שלום 😀 emoji` drawn as
/// `emoji 😀 שלום`) and dropping trailing space width after RTL letters in
/// `NSAttributedString.size()`. Setting `NSParagraphStyle.baseWritingDirection =
/// .leftToRight` aligns canvas, caret, and PDF export with SVG/Chrome `direction: ltr`.
@Suite("Row 681: Mac LTR writing direction for RTL-leading lines")
struct BidiWritingDirectionTests {

    private func renderCanvas(_ doc: Document, width: Int = 320, height: Int = 80) throws -> [UInt8] {
        let srgb = try #require(CGColorSpace(name: CGColorSpace.sRGB))
        let cg = try #require(CGContext(
            data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: width * 4,
            space: srgb, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
        ))
        cg.setFillColor(CGColor(srgbRed: 1, green: 1, blue: 1, alpha: 1))
        cg.fill(CGRect(x: 0, y: 0, width: width, height: height))
        cg.translateBy(x: 0, y: CGFloat(height))
        cg.scaleBy(x: 1, y: -1)
        withCanvasRefResolver(DocResolver(doc)) {
            for layer in doc.layers { drawElement(cg, .layer(layer)) }
        }
        let ptr = try #require(cg.data).bindMemory(to: UInt8.self, capacity: width * height * 4)
        return Array(UnsafeBufferPointer(start: ptr, count: width * height * 4))
    }

    private func renderPdf(_ pdfData: Data, width: Int = 320, height: Int = 80) throws -> [UInt8] {
        let srgb = try #require(CGColorSpace(name: CGColorSpace.sRGB))
        let cg = try #require(CGContext(
            data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: width * 4,
            space: srgb, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
        ))
        cg.setFillColor(CGColor(srgbRed: 1, green: 1, blue: 1, alpha: 1))
        cg.fill(CGRect(x: 0, y: 0, width: width, height: height))
        let provider = try #require(CGDataProvider(data: pdfData as CFData))
        let page = try #require(CGPDFDocument(provider)?.page(at: 1))
        cg.translateBy(x: 0, y: CGFloat(height) - page.getBoxRect(.mediaBox).height)
        cg.drawPDFPage(page)
        let ptr = try #require(cg.data).bindMemory(to: UInt8.self, capacity: width * height * 4)
        return Array(UnsafeBufferPointer(start: ptr, count: width * height * 4))
    }

    private func meanX(_ px: [UInt8], width: Int, height: Int, match: (UInt8, UInt8, UInt8) -> Bool) -> (count: Int, meanX: Double) {
        var sum = 0.0
        var count = 0
        for y in 0..<height {
            for x in 0..<width {
                let i = (y * width + x) * 4
                if match(px[i], px[i + 1], px[i + 2]) {
                    sum += Double(x)
                    count += 1
                }
            }
        }
        return (count, count > 0 ? sum / Double(count) : .nan)
    }

    private func runPdftotext(_ pdfData: Data) -> String? {
        let candidates = ["/opt/homebrew/bin/pdftotext", "/usr/local/bin/pdftotext", "/usr/bin/pdftotext"]
        guard let bin = candidates.first(where: { FileManager.default.isExecutableFile(atPath: $0) }) else {
            return nil
        }
        let tmp = FileManager.default.temporaryDirectory.appendingPathComponent("jas-bidi-\(UUID().uuidString).pdf")
        defer { try? FileManager.default.removeItem(at: tmp) }
        guard (try? pdfData.write(to: tmp)) != nil else { return nil }
        let proc = Process()
        proc.executableURL = URL(fileURLWithPath: bin)
        proc.arguments = [tmp.path, "-"]
        let out = Pipe()
        proc.standardOutput = out
        proc.standardError = FileHandle.nullDevice
        guard (try? proc.run()) != nil else { return nil }
        let data = out.fileHandleForReading.readDataToEndOfFile()
        proc.waitUntilExit()
        guard proc.terminationStatus == 0 else { return nil }
        return String(data: data, encoding: .utf8)
    }

    private func expectedLtrLineWidth(_ text: String, size: Double = 18.0) -> Double {
        let font = resolveFont(family: "Arial", weight: "normal", italic: false, size: size)
        let style = NSMutableParagraphStyle()
        style.baseWritingDirection = .leftToRight
        let attr = NSAttributedString(string: text, attributes: [.font: font, .paragraphStyle: style])
        return Double(CTLineGetTypographicBounds(CTLineCreateWithAttributedString(attr), nil, nil, nil))
    }

    @MainActor @Test func hebrewLeadingLineStandsLeftToRightOnCanvasCaretAndPdf() throws {
        // 1. Two-colour tspans: red Hebrew on the left, blue Latin on the right.
        let coloredSvg = """
        <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 320 80" width="320" height="80">
          <text x="12" y="42" font-family="Arial" font-size="24"><tspan fill="rgb(220,0,0)">שלום </tspan><tspan fill="rgb(0,0,220)">world</tspan></text>
        </svg>
        """
        let coloredDoc = svgToDocument(coloredSvg)
        let canvasPx = try renderCanvas(coloredDoc)
        let pdfData = documentToPdf(coloredDoc)
        let pdfPx = try renderPdf(pdfData)

        let isRed: (UInt8, UInt8, UInt8) -> Bool = { r, g, b in r > 150 && g < 100 && b < 100 }
        let isBlue: (UInt8, UInt8, UInt8) -> Bool = { r, g, b in b > 150 && r < 100 && g < 100 }

        let cRed = meanX(canvasPx, width: 320, height: 80, match: isRed)
        let cBlue = meanX(canvasPx, width: 320, height: 80, match: isBlue)
        #expect(cRed.count > 20 && cBlue.count > 20, "expected both red Hebrew and blue Latin pixels on canvas")
        #expect(cRed.meanX < cBlue.meanX - 20.0,
                "canvas: Hebrew must stand left of Latin (red=\(cRed.meanX), blue=\(cBlue.meanX))")

        let pRed = meanX(pdfPx, width: 320, height: 80, match: isRed)
        let pBlue = meanX(pdfPx, width: 320, height: 80, match: isBlue)
        #expect(pRed.count > 20 && pBlue.count > 20, "expected both red Hebrew and blue Latin pixels on PDF")
        #expect(pRed.meanX < pBlue.meanX - 20.0,
                "PDF: Hebrew must stand left of Latin (red=\(pRed.meanX), blue=\(pBlue.meanX))")

        // 2. Single-tspan Hebrew + emoji + Latin: emoji must sit inside [caret(5), caret(6)]
        // on both canvas and PDF, and caret end width must match CTLine width (no lost space).
        let emojiSvg = """
        <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 320 80" width="320" height="80">
          <text x="12" y="42" font-family="Arial" font-size="24" fill="rgb(0,0,0)">שלום 😀 longword</text>
        </svg>
        """
        let emojiDoc = svgToDocument(emojiSvg)
        guard case .text(let textElem) = emojiDoc.layers[0].children[0] else {
            Issue.record("expected Text element"); return
        }
        let drawn = textAsDrawn(textElem)
        let endCaretX = caretLine(textElem, drawn.layout, textElem.content.unicodeScalars.count).top.0 - textElem.x
        let wantW = expectedLtrLineWidth(textElem.content, size: textElem.fontSize)
        #expect(abs(endCaretX - wantW) < 0.2,
                "caret end width \(endCaretX) must match LTR CTLine width \(wantW)")

        let beforeEmojiX = caretLine(textElem, drawn.layout, 5).top.0
        let afterEmojiX = caretLine(textElem, drawn.layout, 6).top.0
        let isYellowEmoji: (UInt8, UInt8, UInt8) -> Bool = { r, g, b in r > 180 && g > 130 && b < 110 }

        let emojiCanvas = try renderCanvas(emojiDoc)
        let cEmoji = meanX(emojiCanvas, width: 320, height: 80, match: isYellowEmoji)
        #expect(cEmoji.count > 20, "expected yellow emoji pixels on canvas")
        #expect(cEmoji.meanX >= beforeEmojiX - 2.0 && cEmoji.meanX <= afterEmojiX + 2.0,
                "canvas emoji centroid \(cEmoji.meanX) must sit between carets [\(beforeEmojiX), \(afterEmojiX)]")

        let emojiPdfData = documentToPdf(emojiDoc)
        let emojiPdfPx = try renderPdf(emojiPdfData)
        let pEmoji = meanX(emojiPdfPx, width: 320, height: 80, match: isYellowEmoji)
        #expect(pEmoji.count > 20, "expected yellow emoji pixels on PDF")
        #expect(pEmoji.meanX >= beforeEmojiX - 2.0 && pEmoji.meanX <= afterEmojiX + 2.0,
                "PDF emoji centroid \(pEmoji.meanX) must sit between carets [\(beforeEmojiX), \(afterEmojiX)]")

        // 3. Phrase found in LTR order on the exported PDF via pdftotext.
        if let extracted = runPdftotext(pdfData) {
            let hebRange = extracted.range(of: "שלום")
            let latRange = extracted.range(of: "world")
            #expect(hebRange != nil && latRange != nil, "pdftotext missing words in: \(extracted)")
            if let h = hebRange, let l = latRange {
                #expect(h.lowerBound < l.lowerBound,
                        "pdftotext must find Hebrew before Latin, got: \(extracted)")
            }
        }
        if let extractedEmoji = runPdftotext(emojiPdfData) {
            let hebRange = extractedEmoji.range(of: "שלום")
            let latRange = extractedEmoji.range(of: "longword")
            #expect(hebRange != nil && latRange != nil, "pdftotext missing words in: \(extractedEmoji)")
            if let h = hebRange, let l = latRange {
                #expect(h.lowerBound < l.lowerBound,
                        "pdftotext must find Hebrew before longword, got: \(extractedEmoji)")
            }
        }
    }

    @MainActor @Test func arabicLeadingLineStandsLeftToRightOnCanvasCaretAndPdf() throws {
        let svg = """
        <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 320 80" width="320" height="80">
          <text x="12" y="42" font-family="Arial" font-size="24"><tspan fill="rgb(220,0,0)">مرحبا </tspan><tspan fill="rgb(0,0,220)">world</tspan></text>
        </svg>
        """
        let doc = svgToDocument(svg)
        guard case .text(let textElem) = doc.layers[0].children[0] else {
            Issue.record("expected Text element"); return
        }
        let drawn = textAsDrawn(textElem)
        let endCaretX = caretLine(textElem, drawn.layout, textElem.content.unicodeScalars.count).top.0 - textElem.x
        let wantW = expectedLtrLineWidth(textElem.content, size: textElem.fontSize)
        #expect(abs(endCaretX - wantW) < 0.2,
                "Arabic caret end width \(endCaretX) must match LTR CTLine width \(wantW)")

        let isRed: (UInt8, UInt8, UInt8) -> Bool = { r, g, b in r > 150 && g < 100 && b < 100 }
        let isBlue: (UInt8, UInt8, UInt8) -> Bool = { r, g, b in b > 150 && r < 100 && g < 100 }

        let canvasPx = try renderCanvas(doc)
        let cRed = meanX(canvasPx, width: 320, height: 80, match: isRed)
        let cBlue = meanX(canvasPx, width: 320, height: 80, match: isBlue)
        #expect(cRed.count > 20 && cBlue.count > 20)
        #expect(cRed.meanX < cBlue.meanX - 20.0,
                "canvas: Arabic must stand left of Latin (red=\(cRed.meanX), blue=\(cBlue.meanX))")

        let pdfData = documentToPdf(doc)
        let pdfPx = try renderPdf(pdfData)
        let pRed = meanX(pdfPx, width: 320, height: 80, match: isRed)
        let pBlue = meanX(pdfPx, width: 320, height: 80, match: isBlue)
        #expect(pRed.count > 20 && pBlue.count > 20)
        #expect(pRed.meanX < pBlue.meanX - 20.0,
                "PDF: Arabic must stand left of Latin (red=\(pRed.meanX), blue=\(pBlue.meanX))")

        if let extracted = runPdftotext(pdfData) {
            let latRange = extracted.range(of: "world")
            let arabicIdx = extracted.unicodeScalars.firstIndex { (0x0600...0x06FF).contains($0.value) || (0xFB50...0xFEFF).contains($0.value) }
            #expect(latRange != nil && arabicIdx != nil, "pdftotext missing Arabic or Latin in: \(extracted)")
            if let l = latRange, let a = arabicIdx {
                #expect(a < l.lowerBound, "pdftotext must find Arabic before Latin, got: \(extracted)")
            }
        }
    }

    @MainActor @Test func controlsPlainLatinAndMiddleHebrewDoNotMove() throws {
        // Control 1: plain Latin line.
        let latinSvg = """
        <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 320 80" width="320" height="80">
          <text x="12" y="42" font-family="Arial" font-size="24" fill="rgb(0,0,0)">Hello world</text>
        </svg>
        """
        let latinDoc = svgToDocument(latinSvg)
        guard case .text(let latinElem) = latinDoc.layers[0].children[0] else {
            Issue.record("expected Text"); return
        }
        let latinDrawn = textAsDrawn(latinElem)
        let latinEndX = caretLine(latinElem, latinDrawn.layout, latinElem.content.unicodeScalars.count).top.0 - latinElem.x
        let latinWantW = expectedLtrLineWidth("Hello world", size: latinElem.fontSize)
        #expect(abs(latinEndX - latinWantW) < 0.2)
        let latinPdf = documentToPdf(latinDoc)
        let pdfDoc = try #require(PDFDocument(data: latinPdf))
        #expect(!pdfDoc.findString("Hello world", withOptions: []).isEmpty)

        // Control 2: Hebrew in the middle of a Latin line keeps Hi < שלום < there.
        let midSvg = """
        <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 320 80" width="320" height="80">
          <text x="12" y="42" font-family="Arial" font-size="24"><tspan fill="rgb(220,0,0)">Hi </tspan><tspan fill="rgb(0,160,0)">שלום</tspan><tspan fill="rgb(0,0,220)"> there</tspan></text>
        </svg>
        """
        let midDoc = svgToDocument(midSvg)
        guard case .text(let midElem) = midDoc.layers[0].children[0] else {
            Issue.record("expected Text"); return
        }
        let midDrawn = textAsDrawn(midElem)
        let midEndX = caretLine(midElem, midDrawn.layout, midElem.content.unicodeScalars.count).top.0 - midElem.x
        let midWantW = expectedLtrLineWidth("Hi שלום there", size: midElem.fontSize)
        #expect(abs(midEndX - midWantW) < 0.2,
                "middle-Hebrew caret end width \(midEndX) must match CTLine width \(midWantW)")

        let isRed: (UInt8, UInt8, UInt8) -> Bool = { r, g, b in r > 150 && g < 100 && b < 100 }
        let isGreen: (UInt8, UInt8, UInt8) -> Bool = { r, g, b in g > 110 && r < 100 && b < 100 }
        let isBlue: (UInt8, UInt8, UInt8) -> Bool = { r, g, b in b > 150 && r < 100 && g < 100 }

        for (label, px) in [("canvas", try renderCanvas(midDoc)), ("PDF", try renderPdf(documentToPdf(midDoc)))] {
            let r = meanX(px, width: 320, height: 80, match: isRed)
            let g = meanX(px, width: 320, height: 80, match: isGreen)
            let b = meanX(px, width: 320, height: 80, match: isBlue)
            #expect(r.count > 10 && g.count > 20 && b.count > 20, "\(label): expected all 3 colored runs")
            #expect(r.meanX < g.meanX - 10.0 && g.meanX < b.meanX - 10.0,
                    "\(label): expected Hi < שלום < there, got red=\(r.meanX), green=\(g.meanX), blue=\(b.meanX)")
        }

        let midPdfDoc = try #require(PDFDocument(data: documentToPdf(midDoc)))
        #expect(!midPdfDoc.findString("Hi שלום there", withOptions: []).isEmpty)

        // Pixel-exact control: plain Latin and middle-Hebrew lines render identically
        // with and without explicit LTR baseWritingDirection (0 pixels move).
        for sample in ["Hello world", "Hi שלום there"] {
            let font = resolveFont(family: "Arial", weight: "normal", italic: false, size: 18)
            func drawRaw(_ extra: [NSAttributedString.Key: Any]) throws -> [UInt8] {
                let srgb = try #require(CGColorSpace(name: CGColorSpace.sRGB))
                let cg = try #require(CGContext(
                    data: nil, width: 220, height: 48, bitsPerComponent: 8, bytesPerRow: 220 * 4,
                    space: srgb, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
                ))
                cg.setFillColor(CGColor(srgbRed: 1, green: 1, blue: 1, alpha: 1))
                cg.fill(CGRect(x: 0, y: 0, width: 220, height: 48))
                cg.translateBy(x: 0, y: 48); cg.scaleBy(x: 1, y: -1)
                cg.textMatrix = CGAffineTransform(a: 1, b: 0, c: 0, d: -1, tx: 0, ty: 0)
                var attrs: [NSAttributedString.Key: Any] = [.font: font, .foregroundColor: NSColor.black]
                for (k, v) in extra { attrs[k] = v }
                cg.textPosition = CGPoint(x: 8, y: 30)
                CTLineDraw(CTLineCreateWithAttributedString(NSAttributedString(string: sample, attributes: attrs)), cg)
                let ptr = try #require(cg.data).bindMemory(to: UInt8.self, capacity: 220 * 48 * 4)
                return Array(UnsafeBufferPointer(start: ptr, count: 220 * 48 * 4))
            }
            let basePx = try drawRaw([:])
            let ltrPx = try drawRaw([.paragraphStyle: ltrParagraphStyle])
            #expect(basePx == ltrPx, "control '\(sample)' must not move by a single pixel")
        }
    }
}
