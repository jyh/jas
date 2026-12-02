import Foundation
import Testing
@testable import JasLib

// SWIFT NAMES AN EFFECT IT DOES NOT RUN, IN THE REFERENCE'S WORDS (STATUS-jas
// row 381). `runOne`'s fall-through has named an effect no arm and no platform
// handler takes since row 288, as `unhandled effect`; the reference names it
// `{level: warning, key: <verb>, reason: unknown_effect}` (row 380), and so
// does the web (row 381). The reason is now the reference's.
//
// The census drives the shipped population, `test_fixtures/unknown_effect/
// shipped_verbs.json` (each one-key verb the workspace uses, with its first
// shipped argument, pinned by the reference), through the INTERPRETER with an
// empty platform table, as the reference runs with none, and requires the set
// it names unknown to equal the fixture's `swift` row, both ways. A verb the
// interpreter leaves to a host table is declared `swift_platform_table`, and
// that declaration is checked too: a production table must hold the key (read
// from the tables themselves, never run).

private let port = "swift"

private func repoRoot() -> String {
    let testsDir = (#filePath as NSString).deletingLastPathComponent
    let jasSwiftDir = ((testsDir as NSString).deletingLastPathComponent as NSString).deletingLastPathComponent
    return ((jasSwiftDir as NSString).appendingPathComponent("..") as NSString).standardizingPath
}

/// `test_fixtures/<rel>`, parsed. The corpus-completeness gate reads a
/// `readFixture("<family>/<file>")` call as this runner's claim on the file.
private func readFixture(_ rel: String) throws -> [String: Any] {
    let path = "\(repoRoot())/test_fixtures/\(rel)"
    let data = try #require(FileManager.default.contents(atPath: path), "read \(path)")
    return try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
}

/// The keys one batch names unknown, through the interpreter with no table.
/// The host seams are process globals another test may have stubbed, so the
/// batch runs holding their lock (row 378).
private func unknownKeys(_ effects: [Any]) -> [String] {
    var diags: [Diagnostic] = []
    let ws = WorkspaceData.load()
    withHostSeamsLocked {
        runEffects(effects, ctx: [:], store: StateStore(),
                   actions: ws?.data["actions"] as? [String: Any],
                   dialogs: ws?.data["dialogs"] as? [String: Any],
                   platformEffects: [:], schema: false, model: Model(), diagnostics: &diags)
    }
    return diags.filter { $0.reason == "unknown_effect" }.map(\.key)
}

@Test func anEffectSwiftDoesNotRunIsNamedInTheReferencesWords() {
    var diags: [Diagnostic] = []
    runEffects([["doc.planted_verb": NSNull()]], ctx: [:], store: StateStore(),
               platformEffects: [:], model: Model(), diagnostics: &diags)
    #expect(diags.map { "\($0.level) \($0.key) \($0.reason)" } == ["warning doc.planted_verb unknown_effect"])
}

@Test func anEffectSwiftRunsIsNotNamed() {
    // CONTROLS: an interpreter arm, and a key a table the batch is handed holds.
    #expect(unknownKeys([["set": ["a_planted_key": "1"]]]) == [])
    var diags: [Diagnostic] = []
    runEffects([["doc.planted_verb": NSNull()]], ctx: [:], store: StateStore(),
               platformEffects: ["doc.planted_verb": { _, _, _ in nil }], model: Model(), diagnostics: &diags)
    #expect(diags.isEmpty)
}

@Test func theAsBindingIsNotTheVerb() {
    #expect(unknownKeys([["doc.planted_verb": NSNull(), "as": "x"]]) == ["doc.planted_verb"])
}

@Test func everyShippedVerbSwiftDoesNotRunIsDeclaredAndNoDeclarationIsStale() throws {
    let fx = try readFixture("unknown_effect/shipped_verbs.json")
    let verbs = try #require(fx["verbs"] as? [String: Any])
    try #require(verbs.count >= 120, "CONTROL: the population is the shipped one: \(verbs.count)")
    let notRun = try #require(fx["not_run"] as? [String: Any])
    let declared = try #require(notRun[port] as? [String: String], "the fixture has a \(port) row")

    var unrun = Set<String>()
    for (verb, arg) in verbs where unknownKeys([[verb: arg]]).contains(verb) {
        unrun.insert(verb)
    }
    let silent = unrun.subtracting(declared.keys).sorted()
    let stale = Set(declared.keys).subtracting(unrun).sorted()
    #expect(silent.isEmpty, "shipped verbs Swift does not run, undeclared: \(silent)")
    #expect(stale.isEmpty, "declared not-run, but Swift runs them now: drop the rows: \(stale)")

    // A verb declared as a host table's must be a key of one: the tables the
    // Mac's YAML routes hand `runEffects` (the Layers registry overlays
    // Align's and the tool table's; the layers stack's beside it). The Layers
    // registry holds `layout` only for a route that hands it a layout sink;
    // the Window menu's does (WindowLayoutRoute, row 386, whose own test reds
    // if it stops), so the registry is read here with one.
    let model = Model()
    let tableKeys = Set(LayersPanel.layersPanelPlatformEffects(model: model, onCloseDialog: nil,
                                                               onLayoutOp: { _ in }).keys)
        .union(alignPlatformEffects(model: model).keys)
        .union(buildYamlToolEffects(model: model).keys)
        .union(layersStackEffects(model: model).keys)
    try #require(tableKeys.contains("snapshot"), "CONTROL: the tables read: \(tableKeys.count) keys")
    let tabled = declared.filter { $0.value == "swift_platform_table" }.keys
    let unheld = tabled.filter { !tableKeys.contains($0) }.sorted()
    #expect(unheld.isEmpty, "declared swift_platform_table, but no production table holds them: \(unheld)")
}
