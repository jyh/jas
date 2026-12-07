import Foundation
import Testing
@testable import JasLib

// THE SET-LITERAL LAW on the Mac's action route (STATUS-jas row 442).
//
// In a `set:` effect a STRING value is an expression and is evaluated; any
// other YAML value (bool, number, null, list, map) is stored as itself, and a
// list or map is not walked for expressions (SET_EFFECT.md section 4). The
// shared corpus `test_fixtures/set_literals/set_literals.json` holds the
// cases; the reference and Rust read it too.
//
// Row 442 is the defect this exists for: the Mac's `set:` evaluated every
// value through `evalExpr`, which reads anything that is neither a string nor
// a number as the empty expression, so a list or map literal stored null.
//
// Each case runs through ``LayersPanel/runEffectsForTest(actionName:effects:model:params:)``,
// the platform-effect table and runner every Mac YAML action uses.

private func repoRoot() -> String {
    let testsDir = (#filePath as NSString).deletingLastPathComponent
    let jasSwiftDir = (testsDir as NSString).deletingLastPathComponent
    return ((jasSwiftDir as NSString).appendingPathComponent("..") as NSString).standardizingPath
}

/// `test_fixtures/<rel>`, parsed. The corpus-completeness gate reads a
/// `readFixture("<family>/<file>")` call as this runner's claim on the file.
private func readFixture(_ rel: String) throws -> Any {
    let path = "\(repoRoot())/test_fixtures/\(rel)"
    let data = try #require(FileManager.default.contents(atPath: path), "read \(rel)")
    return try JSONSerialization.jsonObject(with: data)
}

/// A value as JSON text with sorted keys; an absent value reads `null`.
private func canonicalJSON(_ v: Any?) -> String {
    let value: Any = v ?? NSNull()
    guard let data = try? JSONSerialization.data(
        withJSONObject: value, options: [.sortedKeys, .fragmentsAllowed]),
        let text = String(data: data, encoding: .utf8)
    else { return "<unserialisable \(String(describing: v))>" }
    return text
}

@Test func setStoresANonStringLiteralAsItselfOnTheMac() throws {
    let corpus = try #require(try readFixture("set_literals/set_literals.json") as? [String: Any])
    let cases = try #require(corpus["cases"] as? [[String: Any]])
    try #require(!cases.isEmpty, "the corpus has cases")
    var names = Set<String>()
    for c in cases {
        let name = try #require(c["name"] as? String)
        #expect(names.insert(name).inserted, "duplicate case \(name)")
        let setup = try #require(c["setup"] as? [String: Any], "\(name): setup")
        let setMap = try #require(c["set"] as? [String: Any], "\(name): set")
        let expected = try #require(c["expected"] as? [String: Any], "\(name): expected")
        try #require(!expected.isEmpty, "\(name): expected reads at least one key")

        let m = Model()
        for (k, v) in setup { m.stateStore.set(k, v is NSNull ? nil : v) }
        LayersPanel.runEffectsForTest(actionName: "set_literal_law", effects: [["set": setMap]], model: m)

        for (k, want) in expected.sorted(by: { $0.key < $1.key }) {
            let got = canonicalJSON(m.stateStore.get(k))
            #expect(got == canonicalJSON(want), "\(name): \(k) is \(got), the corpus pins \(canonicalJSON(want))")
        }
    }
}
