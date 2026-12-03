import AppKit
import Foundation
import Testing
@testable import JasLib

// THE BARE-VERB LAW on the Mac's action route (STATUS-jas row 378).
//
// The schema closes the set of bare-string effects (`schema/action.schema.json`,
// `$defs.effect`). In every runner a bare verb V does exactly what its one-key
// form `{V: null}` does, and the one-key form does something on the case's
// setup unless the runner declares V a no-op for itself, with a reason. The
// shared corpus `test_fixtures/bare_verbs/bare_verbs.json` holds one setup per
// verb; the reference, the engine and the web runner read it too.
//
// Row 376 is the defect this exists for: the web runner's bare branch returned
// having done nothing for every bare verb it did not name, while the one-key
// arms below it worked. A check that an ARM EXISTS reads green under that
// defect; only running both forms side by side sees it.
//
// Each case runs through ``LayersPanel/runEffectsForTest(actionName:effects:model:params:)``:
// the platform-effect table and runner every Mac YAML action uses. The verb
// list is DERIVED from the schema, never from the corpus.

private let port = "swift"

private func repoRoot() -> String {
    let testsDir = (#filePath as NSString).deletingLastPathComponent
    let jasSwiftDir = (testsDir as NSString).deletingLastPathComponent
    return ((jasSwiftDir as NSString).appendingPathComponent("..") as NSString).standardizingPath
}

private func readJSON(_ rel: String) throws -> Any {
    let data = try #require(FileManager.default.contents(atPath: "\(repoRoot())/\(rel)"), "read \(rel)")
    return try JSONSerialization.jsonObject(with: data)
}

/// `test_fixtures/<rel>`, parsed. The corpus-completeness gate reads a
/// `readFixture("<family>/<file>")` call as this runner's claim on the file.
private func readFixture(_ rel: String) throws -> Any {
    try readJSON("test_fixtures/\(rel)")
}

private func svgText(_ name: String) throws -> String {
    let data = try #require(FileManager.default.contents(atPath: "\(repoRoot())/test_fixtures/svg/\(name)"))
    return try #require(String(data: data, encoding: .utf8))
}

/// The string enum of `$defs.effect`: the bare verbs the schema declares.
private func schemaBareVerbs() throws -> [String] {
    let schema = try #require(try readJSON("schema/action.schema.json") as? [String: Any])
    let effect = try #require((schema["$defs"] as? [String: Any])?["effect"] as? [String: Any])
    let branches = try #require(effect["oneOf"] as? [[String: Any]])
    let enums = branches.filter { $0["type"] as? String == "string" }.compactMap { $0["enum"] as? [String] }
    try #require(enums.count == 1, "one string branch in $defs.effect")
    return enums[0]
}

/// The corpus's cases, one per schema verb IN SCHEMA ORDER, after refusing a
/// schema verb with no case, a foreign case, a duplicate, a setup that is not
/// one-key effects only (or that dispatches), and a no-op declaration for an
/// unknown port or without a reason.
private func checkedCases() throws -> [[String: Any]] {
    let corpus = try #require(try readFixture("bare_verbs/bare_verbs.json") as? [String: Any])
    let verbs = try schemaBareVerbs()
    try #require(verbs.count >= 8, "CONTROL: the derivation reads the schema's verbs: \(verbs)")
    let cases = try #require(corpus["cases"] as? [[String: Any]])
    let cased = cases.compactMap { $0["verb"] as? String }
    #expect(cased.count == cases.count, "every case names its verb")
    let dupes = Set(cased.filter { v in cased.filter { $0 == v }.count > 1 }).sorted()
    #expect(dupes.isEmpty, "duplicate cases: \(dupes)")
    let missing = verbs.filter { !cased.contains($0) }
    let foreign = cased.filter { !verbs.contains($0) }
    #expect(missing.isEmpty, "schema bare verbs with no case in bare_verbs.json: \(missing)")
    #expect(foreign.isEmpty, "cases for verbs the schema does not declare bare: \(foreign)")
    let ports = corpus["ports"] as? [String] ?? []
    for c in cases {
        let verb = c["verb"] as? String ?? "?"
        for eff in (c["setup"] as? [Any] ?? []) + (c["then"] as? [Any] ?? []) {
            let obj = eff as? [String: Any]
            #expect(obj?.count == 1, "\(verb): a setup effect is a one-key object: \(eff)")
            #expect(obj?["dispatch"] == nil, "\(verb): a setup never dispatches: \(eff)")
        }
        for (p, why) in c["no_op"] as? [String: Any] ?? [:] {
            #expect(ports.contains(p), "\(verb): no_op names an unknown port \(p)")
            #expect(!((why as? String) ?? "").trimmingCharacters(in: .whitespaces).isEmpty,
                    "\(verb): \(p)'s no-op gives no reason")
        }
    }
    return verbs.compactMap { v in cases.first { $0["verb"] as? String == v } }
}

/// The document's test JSON, its artboard ids read positionally: an open
/// mints an id for a file that declares none, and a revert reopens.
private func documentJSON(_ doc: Document) -> String {
    let text = documentToTestJson(doc)
    guard var obj = (try? JSONSerialization.jsonObject(with: Data(text.utf8))) as? [String: Any] else { return text }
    if var boards = obj["artboards"] as? [[String: Any]] {
        for i in boards.indices where boards[i]["id"] != nil { boards[i]["id"] = "<artboard \(i)>" }
        obj["artboards"] = boards
    }
    let data = (try? JSONSerialization.data(withJSONObject: obj, options: [.sortedKeys])) ?? Data()
    return String(data: data, encoding: .utf8) ?? text
}

/// A value rendered with every dictionary's keys sorted. `String(describing:)`
/// renders a dictionary in its iteration order, which two equal dictionaries
/// need not share: the full suite read `brushes_open_libraries` as
/// `["id": …, "collapsed": …]` in one run and the reverse in the next, and the
/// law reported six verbs broken by the instrument, never the subject.
private func canonical(_ v: Any?) -> String {
    guard let v else { return "nil" }
    if let d = v as? [String: Any] {
        return "{" + d.keys.sorted().map { "\($0): \(canonical(d[$0]))" }.joined(separator: ", ") + "}"
    }
    if let a = v as? [Any] { return "[" + a.map { canonical($0) }.joined(separator: ", ") + "]" }
    return String(describing: v)
}

/// The window requests the host was asked for.
private final class Asked { var close = false; var saveAll = false }

/// Everything a bare verb can touch on the Mac: the document (its selection
/// included) and journal, the dialog and its preview snapshot, the store's
/// globals, the window requests, and the pasteboard the copy writes.
private func fingerprint(_ m: Model, asked: Asked, pasteboard: NSPasteboard) -> [String: String] {
    let store = m.stateStore
    let globals = store.getAll().map { "\($0.key)=\(canonical($0.value))" }.sorted()
    return [
        "document": documentJSON(m.document),
        "journal_head": "\(m.journalHeadValue)",
        "can_undo": "\(m.canUndo)",
        "is_modified": "\(m.isModified)",
        "in_txn": "\(m.isInTxn)",
        "dialog_id": store.getDialogId() ?? "nil",
        "dialog_snapshot": "\(store.hasDialogSnapshot())",
        "state": globals.joined(separator: "\n"),
        "close_window": "\(asked.close)",
        "save_all_then_close": "\(asked.saveAll)",
        "pasteboard": pasteboard.string(forType: .string) ?? "nil",
    ]
}

/// The keys on which two fingerprints differ, with both values (shortened).
private func differing(_ a: [String: String], _ b: [String: String]) -> String {
    Set(a.keys).union(b.keys).sorted().filter { a[$0] != b[$0] }
        .map { key -> String in
            let (x, y) = (a[key] ?? "nil", b[key] ?? "nil")
            // A multi-line value (the store's globals) differs in some of its
            // lines: name those, not a prefix that may end before them.
            if x.contains("\n") || y.contains("\n") {
                let (lx, ly) = (x.components(separatedBy: "\n"), y.components(separatedBy: "\n"))
                return "\(key): only in the first [\(lx.filter { !ly.contains($0) }.joined(separator: " | "))]"
                    + " only in the second [\(ly.filter { !lx.contains($0) }.joined(separator: " | "))]"
            }
            return "\(key): \(String(x.prefix(120))) vs \(String(y.prefix(120)))"
        }
        .joined(separator: "; ")
}

/// (nothing, one-key, bare) for one case: three fresh models on ONE decode of
/// the setup file, the host holding its saved version (if any), the setup run
/// as its own batch, then the subject batch. The copy writes a private named
/// pasteboard (the handler's `param.pasteboard`), never the system one.
private func outcomes(_ c: [String: Any]) throws -> [[String: String]] {
    let verb = try #require(c["verb"] as? String)
    let doc = svgToDocument(try svgText(try #require(c["setup_svg"] as? String)))
    let hostSaved = try (c["host_saved_svg"] as? String).map { try svgText($0) }
    let setup = c["setup"] as? [Any] ?? []
    let then = c["then"] as? [Any] ?? []
    let subjects: [[Any]] = [[], [[verb: NSNull()]], [verb]]
    return subjects.map { subject in
        let asked = Asked()
        HostWindow.closeWindow = { asked.close = true }
        HostWindow.saveAllThenClose = { asked.saveAll = true }
        HostDocument.savedText = { _ in hostSaved }
        let pbName = "jas.bare-verb-law.\(UUID().uuidString)"
        // Never `releaseGlobally()`: no other test in the suite releases its private
        // pasteboard, and from #1252 (which released all 24 of these) main's Swift lane
        // HUNG in 3 of 5 CI runs, against 10 of 10 passing before it. The release was
        // the one pasteboard call #1252 added that no prior test made; it is the
        // differential suspect, NOT a proven cause (the hang never reproduced locally).
        let pasteboard = NSPasteboard(name: NSPasteboard.Name(rawValue: pbName))
        let m = Model(document: doc)
        if !setup.isEmpty {
            LayersPanel.runEffectsForTest(actionName: "bare_verb_setup", effects: setup, model: m,
                                          params: ["pasteboard": pbName])
        }
        LayersPanel.runEffectsForTest(actionName: "bare_verb_subject", effects: subject + then, model: m,
                                      params: ["pasteboard": pbName])
        return fingerprint(m, asked: asked, pasteboard: pasteboard)
    }
}

@Test func aBareVerbDoesWhatItsOneKeyFormDoesOnTheMac() throws {
    try withHostSeamsLocked {
        let (savedClose, savedSaveAll) = (HostWindow.closeWindow, HostWindow.saveAllThenClose)
        let savedRead = HostDocument.savedText
        defer {
            HostWindow.closeWindow = savedClose
            HostWindow.saveAllThenClose = savedSaveAll
            HostDocument.savedText = savedRead
        }
        let cases = try checkedCases()
        #expect(cases.count == (try schemaBareVerbs()).count, "every schema verb runs")
        var failures: [String] = []
        for c in cases {
            let verb = c["verb"] as? String ?? "?"
            let o = try outcomes(c)
            let (nothing, keyed, bare) = (o[0], o[1], o[2])
            if bare != keyed {
                failures.append("\(port): bare `\(verb)` and `{\(verb): null}` leave different states: \(differing(bare, keyed))")
            } else if (c["no_op"] as? [String: Any])?[port] != nil {
                if keyed != nothing {
                    failures.append("\(port): `\(verb)` is declared a no-op here and changed state: \(differing(keyed, nothing))")
                }
            } else if keyed == nothing {
                failures.append("\(port): `{\(verb): null}` changed nothing on its setup, so the law is vacuous for it: fix the setup, or declare a no-op with a reason")
            }
        }
        #expect(failures.isEmpty, "\(failures.count) of \(cases.count) bare verbs break the law:\n\(failures.joined(separator: "\n"))")
    }
}
