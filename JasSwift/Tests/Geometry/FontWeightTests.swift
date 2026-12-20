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
            // Its slanted face is no bold, and the bold goes before the slant.
            ("Futura", "bold", true, "Futura-Bold"),
            // A family with no bold at all.
            ("Papyrus", "bold", false, "Papyrus"),
            ("Courier New", "600", false, "CourierNewPS-BoldMT"), ("Courier New", "500", false, "CourierNewPSMT"),
        ] {
            #expect(face(family, weight, italic: italic).fontName == name, "\(family) \(weight)\(italic ? " italic" : "")")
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
