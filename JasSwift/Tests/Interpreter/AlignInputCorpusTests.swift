/// THE ALIGN INPUT LAW, read by the Mac (`test_fixtures/align_input/align_input.json`).
///
/// The reference (`workspace_interpreter/tests/test_align_law.py`) and Rust
/// (`the_align_input_corpus` in `jas_dioxus/src/interpreter/align_host.rs`)
/// read the same corpus. Each case writes its `panel` values over the
/// declared defaults of `align_panel_content`, builds the input with the
/// production builder ``AlignInput/fromPanelState(_:panelId:)`` (the one
/// `applyAlignOperation` uses) and compares the four fields of `expected`.

import Foundation
import Testing
@testable import JasLib

private func repoRoot() -> String {
    // The file, then Interpreter/, Tests/ and JasSwift/.
    var p = #filePath as NSString
    for _ in 0..<4 { p = p.deletingLastPathComponent as NSString }
    return p as String
}

/// `test_fixtures/<rel>`, parsed. The corpus-completeness gate reads a
/// `readFixture("<family>/<file>")` call as this runner's claim on the file.
private func readFixture(_ rel: String) throws -> Any {
    let path = "\(repoRoot())/test_fixtures/\(rel)"
    let data = try #require(FileManager.default.contents(atPath: path), "read \(path)")
    return try JSONSerialization.jsonObject(with: data)
}

@Test func theAlignInputCorpus() throws {
    let corpus = try #require(try readFixture("align_input/align_input.json") as? [String: Any])
    let cases = try #require(corpus["cases"] as? [[String: Any]])
    #expect(!cases.isEmpty, "the align_input corpus has no cases")
    let declared = try #require(WorkspaceData.load()).panelStateDefaults(AlignInput.panelId)
    #expect(Set(AlignInput.panelKeys).isSubset(of: Set(declared.keys)),
            "the builder reads a key align.yaml does not declare")
    var failures: [String] = []
    for c in cases {
        let name = try #require(c["name"] as? String)
        let store = StateStore()
        store.initPanel(AlignInput.panelId, defaults: declared)
        for (k, v) in try #require(c["panel"] as? [String: Any]) {
            store.setPanel(AlignInput.panelId, k, v)
        }
        let built = AlignInput.fromPanelState(store, panelId: AlignInput.panelId)
        let e = try #require(c["expected"] as? [String: Any])
        let want = AlignInput(
            alignTo: try #require(e["align_to"] as? String),
            keyObjectPath: (e["key_object_path"] as? [NSNumber])?.map { $0.intValue },
            distributeSpacing: try #require((e["distribute_spacing"] as? NSNumber)?.doubleValue),
            usePreviewBounds: try #require(e["use_preview_bounds"] as? Bool))
        if built != want { failures.append("\(name): built \(built), expected \(want)") }
    }
    #expect(failures.isEmpty,
            "\(failures.count) of \(cases.count) align_input cases differ:\n\(failures.joined(separator: "\n"))")
}
