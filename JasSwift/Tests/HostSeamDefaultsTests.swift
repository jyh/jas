import Foundation
import Testing
@testable import JasLib

// THE HOST SEAMS FAIL CLOSED UNDER TEST (STATUS-jas row 377).
//
// A host request that reaches a seam no test stubbed is REFUSED BY NAME
// (``HostRequests/refused``), never run and never dropped. Until row 377 the
// library's defaults were the app's own acts: `NSApplication.terminate`
// returns in a test process, so `close_window` vanished and a test meaning to
// check it passed with nothing checked. The app installs the production hosts
// at launch (``HostRequests/installProduction()``, first in `JasApp.init()`).
//
// Every test here holds ``hostSeamLock``: a test that stubs a seam holds it too,
// so the library's defaults are the ones in place while these run.

private func repoRoot() -> String {
    let testsDir = (#filePath as NSString).deletingLastPathComponent
    let jasSwiftDir = (testsDir as NSString).deletingLastPathComponent
    return ((jasSwiftDir as NSString).appendingPathComponent("..") as NSString).standardizingPath
}

/// A model on `two_rects.svg` with both rects selected and then hidden: a
/// MODIFIED document, never saved (its filename is the `Untitled-` default).
private func aModifiedUntitledDocument() throws -> Model {
    let path = "\(repoRoot())/test_fixtures/svg/two_rects.svg"
    let data = try #require(FileManager.default.contents(atPath: path))
    let m = Model(document: svgToDocument(try #require(String(data: data, encoding: .utf8))))
    LayersPanel.dispatchYamlAction("select_all", model: m)
    LayersPanel.dispatchYamlAction("hide_selection", model: m)
    try #require(m.isModified, "CONTROL: the setup modified the document")
    try #require(m.filename.hasPrefix("Untitled-"), "CONTROL: the document was never saved: \(m.filename)")
    return m
}

/// The refusals `body` added, in order.
private func refusals(during body: () throws -> Void) rethrows -> [String] {
    let before = HostRequests.refused.count
    try body()
    return Array(HostRequests.refused.dropFirst(before))
}

/// Quit with nothing edited (`close_window`) and Save Changes' Save All
/// (`save_all_then_close`), dispatched as the menu and the dialog do, with no
/// stub installed: each is refused by its effect's name.
@Test func anUnstubbedWindowRequestIsRefusedByName() throws {
    try withHostSeamsLocked {
        let m = try aModifiedUntitledDocument()
        let got = refusals {
            LayersPanel.dispatchYamlAction("close_window", model: m)
            LayersPanel.dispatchYamlAction("save_all_then_close", model: m)
        }
        #expect(got == ["app.close_window", "app.save_all_then_close"],
                "an unstubbed window request is refused by name, not run and not dropped: \(got)")
    }
}

/// File > Revert on a modified document asks the host for the saved version
/// (`HostDocument.savedText`); with no stub that read is refused by name, and
/// the document reverts to nothing (it is left as it was).
@Test func anUnstubbedRevertReadIsRefusedByName() throws {
    try withHostSeamsLocked {
        let m = try aModifiedUntitledDocument()
        let before = documentToTestJson(m.document)
        let got = refusals { LayersPanel.dispatchYamlAction("revert", model: m) }
        #expect(got == ["doc.revert"], "an unstubbed revert read is refused by name: \(got)")
        #expect(documentToTestJson(m.document) == before, "a refused read reverts to nothing")
    }
}

/// Print > Print's save (`geometry.export_pdf`) with no stub installed: refused
/// by name, and no save panel is raised (one throws in a test process).
@Test func anUnstubbedPdfSaveIsRefusedByName() throws {
    try withHostSeamsLocked {
        let m = try aModifiedUntitledDocument()
        let got = refusals {
            LayersPanel.runEffectsForTest(actionName: "print_dialog_print",
                                          effects: [["geometry.export_pdf": [String: Any]()]], model: m)
        }
        #expect(got == ["geometry.export_pdf"], "an unstubbed PDF save is refused by name: \(got)")
    }
}

/// THE OTHER HALF: with the library's defaults refusing, the app acts only
/// because its launch installs the production hosts. `JasApp.init()` (the one
/// launch point; the tool targets reach no seam) calls
/// ``HostRequests/installProduction()`` before anything else. Read from the
/// source, because the app target is not linked into the tests; what it does
/// not witness is the running app, which the Mac live harness reads.
@Test func theAppInstallsTheProductionHostsFirstAtLaunch() throws {
    let path = "\(repoRoot())/JasSwift/App/JasApp.swift"
    let text = try #require(FileManager.default.contents(atPath: path).flatMap { String(data: $0, encoding: .utf8) },
                            "read \(path)")
    let app = try #require(text.range(of: "struct JasApp: App {"), "CONTROL: the App struct is in \(path)")
    let initRange = try #require(text.range(of: "init() {", range: app.upperBound..<text.endIndex),
                                 "CONTROL: JasApp has an init")
    let firstStatement = text[initRange.upperBound...]
        .split(separator: "\n", omittingEmptySubsequences: true)
        .map { $0.trimmingCharacters(in: .whitespaces) }
        .first { !$0.isEmpty && !$0.hasPrefix("//") }
    #expect(firstStatement == "HostRequests.installProduction()",
            "JasApp.init() installs the production hosts before anything else; its first statement is \(firstStatement ?? "nothing")")
}
