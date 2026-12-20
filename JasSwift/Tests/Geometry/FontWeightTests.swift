import AppKit
import Testing
@testable import JasLib

/// A weight in a document is a word or a number, and each is a face of its family
/// where the family has one (CHARACTER.md, Weights).
@Suite struct FontWeightTests {
    private func face(_ family: String, _ weight: String, italic: Bool = false) -> NSFont {
        resolveFont(family: family, weight: weight, italic: italic, size: 20)
    }

    @Test func aWeightIsAFaceOfItsFamily() {
        for (family, weight, italic, name) in [
            ("Helvetica Neue", "normal", false, "HelveticaNeue"), ("Helvetica Neue", "400", false, "HelveticaNeue"),
            ("Helvetica Neue", "300", false, "HelveticaNeue-Light"), ("Helvetica Neue", "500", false, "HelveticaNeue-Medium"),
            ("Helvetica Neue", "bold", false, "HelveticaNeue-Bold"), ("Helvetica Neue", "700", false, "HelveticaNeue-Bold"),
            // It has no 600, and a heavy letter looks heavier first; nor a 900, which is then its bold.
            ("Helvetica Neue", "600", false, "HelveticaNeue-Bold"), ("Helvetica Neue", "900", false, "HelveticaNeue-Bold"),
            ("Helvetica Neue", "300", true, "HelveticaNeue-LightItalic"), ("Helvetica Neue", "700", true, "HelveticaNeue-BoldItalic"),
            // Its W4 is 400 by its own word, and its W3 is the system's plain one.
            ("Hiragino Sans", "normal", false, "HiraginoSans-W4"), ("Hiragino Sans", "bold", false, "HiraginoSans-W7"),
            // It has no slanted face: the weight is kept.
            ("Hiragino Sans", "300", true, "HiraginoSans-W3"),
            // Black is 800 in this family, and Heavy 900.
            ("Avenir", "bold", false, "Avenir-Black"), ("Avenir", "900", true, "Avenir-HeavyOblique"),
            // One face by its own name is that face.
            ("HelveticaNeue-Light", "normal", false, "HelveticaNeue-Light"),
            ("serif", "600", false, "TimesNewRomanPS-BoldMT"), ("monospace", "bold", true, "Menlo-BoldItalic"),
            // Its slanted face is no bold: the slant is its own, and the bold is made.
            ("Futura", "bold", true, "Futura-MediumItalic"),
            // A family with no bold at all.
            ("Papyrus", "bold", false, "Papyrus"),
            ("Courier New", "600", false, "CourierNewPS-BoldMT"), ("Courier New", "500", false, "CourierNewPSMT"),
        ] {
            #expect(face(family, weight, italic: italic).fontName == name, "\(family) \(weight)\(italic ? " italic" : "")")
        }
    }

    /// A bold or a slant that a family has not is made of the face it has, as a browser
    /// makes it: each line a thirty-second of the size thicker, each letter leaning a
    /// quarter. The letters are as far apart as before.
    @Test func aBoldAndASlantThatAFamilyHasNotAreMade() {
        for (family, weight, italic, thicker, leans) in [
            ("Papyrus", "bold", false, true, 0.0), ("Papyrus", "600", true, true, 0.25), ("Papyrus", "normal", true, false, 0.25), ("Papyrus", "500", false, false, 0),
            ("Futura", "bold", true, true, 0), ("Georgia", "bold", true, false, 0), ("Hiragino Sans", "bold", true, false, 0.25),
            // It says it is plain, and the system counts it as bold.
            ("Impact", "bold", false, false, 0), ("Impact", "normal", true, false, 0.25),
            ("sans-serif", "900", true, false, 0),
        ] {
            let face = resolveFace(family: family, weight: weight, italic: italic, size: 20)
            let name = "\(family) \(weight)\(italic ? " italic" : "")"
            #expect(face.thicker == thicker, "\(name)")
            #expect(Double(CTFontGetMatrix(face.font as CTFont).c) == -leans, "\(name)")
        }
        let wide = { (weight: String, style: String) in makeMeasurer(family: "Papyrus", weight: weight, style: style, size: 20)("Hamburgefons") }
        #expect(abs(wide("bold", "italic") - wide("normal", "normal")) < 0.5)
    }

    /// A letter drawn by the canvas, 300 by 300.
    @MainActor private func pixels(_ family: String, _ letter: String, _ attrs: String) throws -> [UInt8] {
        let doc = svgToDocument("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 400 400\"><g><text x=\"20\" y=\"260\" font-family=\"\(family)\" font-size=\"200\" fill=\"rgb(0,0,0)\" stroke=\"none\" \(attrs)>\(letter)</text></g></svg>")
        return try overWhite { cg in
            cg.translateBy(x: 0, y: 300); cg.scaleBy(x: 1, y: -1)
            for l in doc.layers { drawElement(cg, .layer(l)) }
        }
    }

    /// And it is drawn so: the letter leans to the right, a quarter of its height.
    @MainActor @Test func aSlantThatIsMadeLeansToTheRight() throws {
        func left(_ p: [UInt8], _ y: Int) -> Int { (0..<300).first { p[(y * 300 + $0) * 4] < 128 } ?? -1 }
        for (attrs, want) in [("", 0.0), ("font-style=\"italic\"", 0.25), ("font-style=\"oblique\" font-weight=\"bold\"", 0.25)] {
            let p = try pixels("Geneva", "I", attrs)
            #expect(abs(Double(left(p, 100) - left(p, 180)) / 80 - want) < 0.02, "\(attrs): \(left(p, 100)) \(left(p, 180))")
        }
    }

    /// Each letter's inside and edge are one thing: faded once.
    @MainActor @Test func aBoldThatIsMadeIsDrawnThickerAndFadedOnce() throws {
        func pixels(_ attrs: String) throws -> [UInt8] { try self.pixels("Papyrus", "H", attrs) }
        func ink(_ p: [UInt8]) -> Int { stride(from: 0, to: p.count, by: 4).reduce(0) { $0 + 255 - Int(p[$1]) } }
        let plain = try pixels(""), bold = try pixels("font-weight=\"bold\"")
        #expect(Double(ink(bold)) > 1.2 * Double(ink(plain)), "\(ink(plain)) \(ink(bold))")
        // By its fill, by itself, and by both.
        for (faded, want) in [("fill-opacity=\"0.5\"", 127), ("opacity=\"0.5\"", 127), ("fill-opacity=\"0.5\" opacity=\"0.5\"", 191)] {
            let seen = try pixels("font-weight=\"bold\" \(faded)")
            let darkest = Int(stride(from: 0, to: seen.count, by: 4).map { seen[$0] }.min() ?? 0)
            #expect(abs(darkest - want) < 3, "\(faded): \(darkest)")
        }
    }

    /// The system's face, which has every weight, keeps it when it is slanted.
    @Test func theSystemsFaceHasEveryWeightSlantedToo() {
        func wide(_ weight: String, _ italic: Bool) -> Double {
            NSAttributedString(string: "Hamburgefons", attributes: [.font: face("sans-serif", weight, italic: italic)]).size().width
        }
        for italic in [false, true] {
            let widths = ["300", "400", "500", "600", "800"].map { wide($0, italic) }
            #expect(zip(widths, widths.dropFirst()).allSatisfy { $0 < $1 }, "\(widths)")
        }
    }

    /// The order in which CSS takes a family's weights; `the_nearest_face_is_the_one_a_browser_takes`
    /// (Rust, `local_fonts`) holds the web to it.
    @Test func theNearestWeightIsTheOneCssTakes() {
        func order(_ asked: Int) -> [Int] {
            [100, 300, 400, 500, 700, 900].sorted { weightDistance(asked, $0) < weightDistance(asked, $1) }
        }
        #expect(order(400) == [400, 500, 300, 100, 700, 900])
        #expect(order(500) == [500, 400, 300, 100, 700, 900])
        #expect(order(300) == [300, 100, 400, 500, 700, 900])
        #expect(order(600) == [700, 900, 500, 400, 300, 100])
        #expect(["normal", "bold", "bolder", "lighter", "650", "what"].map(cssWeight) == [400, 700, 700, 100, 650, 400])
    }

    /// A text is measured in the weight it is drawn in: as wide as its bold where it says 700.
    @Test func aTextIsAsWideAsItsWeight() {
        func wide(_ weight: String) -> Double {
            Element.text(Text(x: 0, y: 0, content: "Hamburgefons", fontFamily: "Helvetica Neue", fontSize: 20, fontWeight: weight)).bounds.width
        }
        #expect(wide("700") == wide("bold") && wide("300") != wide("normal") && wide("700") != wide("normal"))
    }
}
