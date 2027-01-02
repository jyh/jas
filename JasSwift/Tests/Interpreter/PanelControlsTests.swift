import AppKit
import Testing
@testable import JasLib

/// Enter in a panel's box gives the keys back to the drawing (WIDGET_EVENTS.md,
/// "Using them on the page"): with a new word, with the word as it was, and with a
/// refused one. Left in the box, the next tool's letter was typed into it.
@MainActor
@Test func enterInAPanelsBoxGivesTheKeysBack() throws {
    for (word, fill) in [("12ab34", "12ab34"), ("0000ff", "0000ff"), ("zz", "0000ff")] {
        let box = try HexBox()
        defer { box.close() }
        try box.click()
        #expect(box.field.currentEditor() != nil, "fixture: the box has the caret")
        try box.type(word)
        try box.enter()
        #expect(box.field.currentEditor() == nil, "\(word): the box has let go")
        #expect(box.fill == fill && box.field.stringValue == fill, "\(word): \(box.fill ?? "none") \(box.field.stringValue)")
    }
}

/// A slider shows the value as it is, also when nobody moved it: the knobs of the
/// Color panel stood where the first colour had put them. A panel whose colour has
/// changed looks like a new one of that colour.
@MainActor
@Test func theColourSlidersFollowTheColour() throws {
    let box = try HexBox(), new = try HexBox(fill: Color(r: 0, g: 1, b: 0))
    defer { box.close(); new.close() }
    #expect(try picture(box) != picture(new), "fixture: blue is not green")
    box.paint(0, 1, 0)
    #expect(box.field.stringValue == new.field.stringValue, "fixture: both say the same colour")
    #expect(try picture(box) == picture(new), "the knobs stand elsewhere")
}

@MainActor private func picture(_ box: HexBox) throws -> Data {
    let view = try #require(box.shell.contentView)
    let map = try #require(view.bitmapImageRepForCachingDisplay(in: view.bounds))
    view.cacheDisplay(in: view.bounds, to: map)
    return try #require(map.tiffRepresentation)
}
