import Testing
import AppKit
@testable import JasLib

// STATUS-jas row 553: a `font-family` is a LIST, as another program writes one.
// The twin of Rust `a_family_list_is_the_first_the_machine_has_else_the_default`
// (the Windows painter's). The width says which face was found, at both places
// that find one: `renderedTextWidth` (bounds) and `resolveFont` (drawing).

@Test func aFamilyListIsTheFirstTheMachineHasElseTheDefault() {
    func widths(_ family: String) -> [Double] {
        let font = resolveFont(family: family, weight: "normal", italic: false, size: 100)
        return [renderedTextWidth("Hamburgefons", family: family, weight: "normal", style: "normal", size: 100),
                withFontLookup { Double(NSAttributedString(string: "Hamburgefons", attributes: [.font: font]).size().width) }]
    }
    let (times, menlo, fallback) = (widths("Times New Roman"), widths("Menlo"), widths("sans-serif"))
    #expect(times != menlo && times != fallback && menlo != fallback, "the faces must differ for this to tell")
    for (family, want) in [
        ("NoSuchFamily-jas, 'Times New Roman', Menlo", times),
        ("\"NoSuchFamily-jas\", monospace", menlo),
        ("Menlo,serif", menlo),
        ("serif", times),
        ("NoSuchFamily-jas, sans-serif, Menlo", fallback),
        ("NoSuchFamily-jas", fallback),
        ("", fallback),
    ] { #expect(widths(family) == want, "\(family)") }
}
