import CoreGraphics
import Foundation
import Testing
@testable import JasLib

// Row 410: a stroke's per-instance brush overrides (`stroke_brush_overrides`,
// written by Brush Options in instance_edit mode) are "a partial dict layered
// over the master library brush at render time" (workspace/state.yaml), and no
// canvas layered them: the Mac's `drawBrushedPath` and the web's
// `draw_brushed_path` both drew the master. The law is ONE function,
// `effectiveBrush`, pinned by the shared corpus
// test_fixtures/brush_overrides/effective_brush.json, which Rust reads too
// (cross_language_test.rs); the pixel arm below proves the canvas calls it.

/// `test_fixtures/<rel>`, parsed. The corpus-completeness gate reads a
/// `readFixture("<family>/<file>")` call as this runner's claim on the file.
private func readFixture(_ rel: String) throws -> [String: Any] {
    let testsDir = (#filePath as NSString).deletingLastPathComponent
    let jasSwiftDir = ((testsDir as NSString).deletingLastPathComponent as NSString).deletingLastPathComponent
    let root = ((jasSwiftDir as NSString).appendingPathComponent("..") as NSString).standardizingPath
    let path = "\(root)/test_fixtures/\(rel)"
    let data = try #require(FileManager.default.contents(atPath: path), "read \(path)")
    return try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
}

/// Every case of the shared corpus. Dictionaries compare as NSDictionary, so
/// numbers compare BY VALUE (30 == 30.0), as the fixture's `_doc` requires.
/// The corpus is LOADED: at least one case's expected differs from its
/// master, or a function that ignores its overrides would pass every case.
@Test func effectiveBrushCorpus() throws {
    let fx = try readFixture("brush_overrides/effective_brush.json")
    let cases = try #require(fx["cases"] as? [[String: Any]])
    let count = try #require(fx["count"] as? Int)
    #expect(cases.count == count, "the corpus holds \(cases.count) cases, its count says \(count)")
    var loaded = 0
    for c in cases {
        let name = try #require(c["name"] as? String)
        let master = try #require(c["master"] as? [String: Any], "\(name): master")
        let expected = try #require(c["expected"] as? [String: Any], "\(name): expected")
        let overrides = c["overrides"] as? String
        if !NSDictionary(dictionary: master).isEqual(to: expected) { loaded += 1 }
        let got = effectiveBrush(master: master, overrides: overrides)
        #expect(NSDictionary(dictionary: got).isEqual(to: expected),
                "\(name): overrides \(overrides.debugDescription) gave \(got), expected \(expected)")
    }
    #expect(loaded > 0, "no case's expected differs from its master: the corpus cannot tell a function that ignores its overrides")
}

// MARK: - The canvas calls it (a pixel arm)

private let canvasSize = 100

/// Paint `path` through `drawElement` and count the FULLY painted rows
/// (alpha 255) in column 50, the middle of the horizontal stroke.
private func inkRowsAtColumn50(_ path: Path) -> Int {
    let bytes = canvasSize * canvasSize * 4
    let buf = UnsafeMutablePointer<UInt8>.allocate(capacity: bytes)
    defer { buf.deallocate() }
    buf.initialize(repeating: 0, count: bytes)
    let ctx = CGContext(
        data: buf, width: canvasSize, height: canvasSize,
        bitsPerComponent: 8, bytesPerRow: canvasSize * 4,
        space: CGColorSpaceCreateDeviceRGB(),
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    drawElement(ctx, .path(path))
    return (0..<canvasSize).filter { buf[($0 * canvasSize + 50) * 4 + 3] == 255 }.count
}

private func roundBrushedLine(overrides: String?) -> Path {
    Path(d: [.moveTo(10, 50), .lineTo(90, 50)],
         stroke: Stroke(color: Color(r: 0, g: 0, b: 0), width: 1.0),
         strokeBrush: "t/round", strokeBrushOverrides: overrides, fillRule: .nonzero)
}

/// A round calligraphic nib (roundness 100) has an outline at y +- size/2
/// across a horizontal line (`calligraphicOutline` gives y 48 and 52 for the
/// master, size 4). MEASURED on macOS 27 before the cure: rows 48-51 at alpha
/// 255 and rows 47 and 52 at 127, so the count is of FULLY painted rows: 4
/// for the master, and 20 (rows 40-59) for an instance edit to size 20.
/// MARGIN: each assertion allows one row either way (3...5, 19...21) for a
/// renderer that antialiases the edges differently; the two counts are 16
/// apart, so the master cannot read as the override. Before the cure the
/// instance edit painted the master's band (4), the defect.
/// A malformed overrides string must paint exactly the master's band: the
/// fallback reaches the canvas too.
@Test func anInstanceEditsSizeReadsOnTheMacCanvas() {
    // Row 303: set, install and paint inside one registry transaction.
    withCanvasBrushRegistry {
        setCanvasBrushLibraries([
            "t": ["brushes": [
                ["slug": "round", "type": "calligraphic",
                 "angle": 90, "roundness": 100, "size": 4],
            ]],
        ])
        defer { setCanvasBrushLibraries([:]) }
        let master = inkRowsAtColumn50(roundBrushedLine(overrides: nil))
        let edited = inkRowsAtColumn50(roundBrushedLine(overrides: "{\"size\":20}"))
        let malformed = inkRowsAtColumn50(roundBrushedLine(overrides: "{\"size\":"))
        #expect((3...5).contains(master), "the master band: \(master) rows")
        #expect((19...21).contains(edited), "an instance edit to size 20 painted \(edited) rows (the master paints \(master))")
        #expect(malformed == master, "malformed overrides painted \(malformed) rows, the master \(master)")
    }
}
