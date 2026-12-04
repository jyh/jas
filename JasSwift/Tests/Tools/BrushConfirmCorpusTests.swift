import Foundation
import Testing
@testable import JasLib

// Row 417(b): the Brush Options confirm (`brush.options_confirm`) corpus,
// test_fixtures/brush_confirm/cases.json, run by Swift. Rust
// (`brush_options_confirm_corpus`, effects.rs) and the reference
// (workspace_interpreter/tests/test_brush_confirm.py) already run it; until
// this file Swift did not, so nothing could see Swift differ from them.
//
// The runner mirrors Rust's: seed `brush_libraries` (the case's own
// `libraries`, else the shared ones), open `brush_options` with the case's
// `state` and `params`, load `setup_svg` with the case's `select` children of
// layer 0 selected, run the effect, and compare `brush_libraries` and each
// layer-0 child's `type` and `stroke_brush_overrides`. The overrides STRING is
// compared byte for byte, as Rust's `assert_eq!` does: it is written verbatim
// into the saved file's `jas:stroke-brush-overrides`.
//
// LIMITS, stated: libraries compare as NSDictionary, so numbers compare by
// VALUE and the `_doc`'s representation rule (written numbers carry `.0`) is
// not visible in memory; it is visible, and pinned, in the overrides string.
// The one case with `document: false` is SKIPPED by name: Swift's effects are
// built over a Model (`buildYamlToolEffects(model:)`), so this runner has no
// model-less dispatch to drive, where Rust reports `NoModel`.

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

private let skippedNoDocument: Set<String> = ["no_document_create_is_noop"]

@Test func brushConfirmCorpus() throws {
    let corpus = try readFixture("brush_confirm/cases.json")
    let setupSvg = try #require(corpus["setup_svg"] as? String)
    let sharedLibs = try #require(corpus["libraries"] as? [String: Any])
    let cases = try #require(corpus["cases"] as? [[String: Any]])
    #expect(cases.count >= 28, "expected at least 28 cases, got \(cases.count)")

    // Precondition, as Rust's: setup_svg holds one layer with [path, line, rect].
    let setupTypes = try layer0Children(svgToDocument(setupSvg)).map { $0["type"] as? String ?? "?" }
    #expect(setupTypes == ["path", "line", "rect"], "setup children: \(setupTypes)")

    var ran = 0, skipped: [String] = []
    for tc in cases {
        let name = try #require(tc["name"] as? String)
        let hasDoc = (tc["document"] as? Bool) ?? true
        if !hasDoc {
            skipped.append(name)
            continue
        }
        let libs = (tc["libraries"] as? [String: Any]) ?? sharedLibs
        let state = try #require(tc["state"] as? [String: Any], "\(name): state")
        let params = try #require(tc["params"] as? [String: Any], "\(name): params")
        let store = StateStore()
        store.setDataPath("brush_libraries", libs)
        store.initDialog("brush_options", defaults: state, params: params)

        var doc = svgToDocument(setupSvg)
        if let select = tc["select"] as? [Int] {
            doc = doc.replacing(selection: select.map { ElementSelection.all([0, $0]) })
        }
        let model = Model(document: doc)
        let effects = buildYamlToolEffects(model: model)
        _ = effects["brush.options_confirm"]!(NSNull(), [:], store)
        ran += 1

        let expectedChildren = try #require(tc["expected_children"] as? [[String: Any]], "\(name): expected_children")
        let children = try layer0Children(model.document)
        #expect(children.count == expectedChildren.count, "\(name): \(children.count) children")
        for (i, (got, want)) in zip(children, expectedChildren).enumerated() {
            #expect(got["type"] as? String == want["type"] as? String,
                    "\(name): child \(i) type \(got["type"] ?? "nil"), expected \(want["type"] ?? "nil")")
            let gotOv = got["stroke_brush_overrides"] as? String
            let wantOv = want["stroke_brush_overrides"] as? String
            #expect(gotOv == wantOv,
                    "\(name): child \(i) overrides \(gotOv.debugDescription), expected \(wantOv.debugDescription)")
        }
        let expectedLibs = try #require(tc["expected_libraries"] as? [String: Any], "\(name): expected_libraries")
        let gotLibs = (store.getDataPath("brush_libraries") as? [String: Any]) ?? [:]
        #expect(NSDictionary(dictionary: gotLibs).isEqual(to: expectedLibs),
                "\(name): libraries \(gotLibs), expected \(expectedLibs)")
    }
    #expect(skipped.sorted() == skippedNoDocument.sorted(), "skipped \(skipped), expected exactly \(skippedNoDocument)")
    #expect(ran == cases.count - skippedNoDocument.count, "ran \(ran) of \(cases.count)")
}

/// Layer 0's children as the shared test JSON writes them.
private func layer0Children(_ doc: Document) throws -> [[String: Any]] {
    let data = try #require(documentToTestJson(doc).data(using: .utf8))
    let json = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
    let layers = try #require(json["layers"] as? [[String: Any]])
    return try #require(layers.first?["children"] as? [[String: Any]])
}
