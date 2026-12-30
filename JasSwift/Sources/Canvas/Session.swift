/// Session persistence — save the open canvases on quit and reload
/// them on launch so dev iteration doesn't have to redraw test
/// content every restart.
///
/// Session lives in `~/Library/Application Support/Jas/session/`:
///   - `index.json`     — tab order, filenames, active-tab pointer.
///   - `tabN.jasbin`    — each tab's document, in JAS binary format
///                        (jas_dioxus / jas / jas_flask cross-port
///                        compatible — see `Geometry/Binary.swift`).
///
/// The session is rewritten in full on every save (no incremental
/// updates) — the data volume is tiny and the codec is fast enough
/// that this stays under a few hundred ms even with several tabs.

import Foundation

struct SessionTab: Codable {
    let filename: String
    let binFile: String
    /// The drawing had changes that no file holds. `nil` in an index from
    /// before 2026-12-30.
    var modified: Bool? = nil
}

private struct SessionIndex: Codable {
    let schemaVersion: Int
    let tabs: [SessionTab]
    let activeIndex: Int?
}

public extension WorkspaceState {
    /// Disk path where the session lives. Created on demand.
    static var sessionDirectory: URL {
        let support = FileManager.default
            .urls(for: .applicationSupportDirectory, in: .userDomainMask)
            .first
            ?? URL(fileURLWithPath: NSHomeDirectory()).appendingPathComponent("Library/Application Support")
        return support.appendingPathComponent("Jas/session")
    }

    /// Persist the current open canvases — tab order, filenames,
    /// active tab — and each canvas's document as a JAS-binary blob.
    /// Idempotent and best-effort: any I/O error is logged and
    /// swallowed (a failed session save shouldn't block app quit).
    func persistSession() {
        // A `--test-fifo` launch is a harness, never the developer's session.
        if TestHarness.isolatesSession() { return }
        let dir = Self.sessionDirectory
        do {
            try FileManager.default.createDirectory(
                at: dir, withIntermediateDirectories: true)
        } catch {
            NSLog("[session] mkdir failed: \(error)")
            return
        }
        // Wipe stale tab blobs from the previous session so a
        // closed-tab file doesn't reappear if the new session has
        // fewer tabs.
        if let existing = try? FileManager.default.contentsOfDirectory(
            at: dir, includingPropertiesForKeys: nil)
        {
            for url in existing where url.lastPathComponent.hasSuffix(".jasbin") {
                try? FileManager.default.removeItem(at: url)
            }
        }
        var tabs: [SessionTab] = []
        for (i, entry) in canvases.enumerated() {
            let bin = "tab\(i).jasbin"
            let data = documentToBinary(entry.model.document, compress: true)
            let url = dir.appendingPathComponent(bin)
            do {
                try data.write(to: url, options: .atomic)
            } catch {
                NSLog("[session] write \(bin) failed: \(error)")
                continue
            }
            tabs.append(SessionTab(
                filename: entry.model.filename,
                binFile: bin,
                modified: entry.model.isModified
            ))
        }
        let activeIdx: Int? = {
            guard let id = selectedTab else { return canvases.isEmpty ? nil : 0 }
            return canvases.firstIndex { $0.id == id }
        }()
        let index = SessionIndex(
            schemaVersion: 1, tabs: tabs, activeIndex: activeIdx)
        do {
            let data = try JSONEncoder().encode(index)
            try data.write(
                to: dir.appendingPathComponent("index.json"),
                options: .atomic)
        } catch {
            NSLog("[session] index write failed: \(error)")
        }
    }

    /// Decode ONE session tab's blob into a canvas-ready `Document`, or `nil`
    /// if it cannot be read. This is the fail-soft step: a corrupt tab costs
    /// that tab, never the launch.
    ///
    /// It is a named function rather than an inline `try` inside
    /// `restoreSession` so that the recovery is testable without touching the
    /// real session directory — a test that wrote to
    /// `~/Library/Application Support/Jas/session` would destroy the
    /// developer's open tabs. Gate:
    /// Tests/Canvas/SessionRestoreRecoveryTests.swift.
    ///
    /// Mirrors Rust's `load_session` (jas_dioxus/src/workspace/session.rs),
    /// which logs a warning and `continue`s past a tab whose
    /// `binary_to_document` returns `Err`. That equivalence only became real
    /// when the Swift decoder stopped trapping: `fatalError` is not catchable,
    /// so the `do`/`catch` this replaces was recovery that did not exist, and
    /// one bad byte aborted the app on every cold launch.
    static func sessionDocument(fromBlob blob: Data) -> Document? {
        do {
            var doc = try binaryToDocument(blob)
            // A session stored before 2026-12-18 holds no artboard
            // and decodes into a doc with `artboards: []`. The
            // canvas relies on the at-least-one-artboard
            // invariant; without this, the restored doc shows
            // no artboard frame. Mirrors the Rust load_session
            // path which calls ensure_artboards_invariant.
            let (repaired, _) = ensureArtboardsInvariant(doc.artboards)
            if repaired.count != doc.artboards.count {
                // Clone-then-mutate: `replacing` touches ONLY `artboards`, so
                // the repair cannot eat anything else. The rebuild this
                // replaced named 7 of the 8 parameters and the one it forgot
                // was `symbols` — so restoring a pre-artboards tab DELETED
                // every Symbol master and orphaned every instance pointing at
                // one (the Swift copy-site omission class). Gated by
                // `CopySiteOmissionTests.sessionRestoreKeepsSymbolMasters`.
                doc = doc.replacing(artboards: repaired)
            }
            return doc
        } catch {
            NSLog("[session] decode failed: \(error)")
            return nil
        }
    }

    /// The model of a restored tab: one that was unsaved when the session was
    /// stored still is. An index that does not say so is an old one, and its
    /// tabs count as unsaved, because one question too many costs less than a
    /// drawing. Mirrors Rust's `read_manifest`.
    internal static func sessionModel(_ doc: Document, _ tab: SessionTab) -> Model {
        let model = Model(document: doc, filename: tab.filename)
        if tab.modified ?? true { model.markUnsaved() }
        return model
    }

    /// Reload the session saved by `persistSession`. Returns the
    /// number of tabs restored. Best-effort: any individual tab that
    /// fails to load is skipped (logged, and named in
    /// ``sessionRestoreSkipped``) so a single corrupt blob doesn't lose the
    /// rest of the session — and, since `binaryToDocument` throws rather than
    /// trapping, doesn't abort the launch either.
    @discardableResult
    func restoreSession() -> Int {
        sessionRestoreSkipped = []
        // A `--test-fifo` launch is a harness, never the developer's session.
        if TestHarness.isolatesSession() { return 0 }
        let dir = Self.sessionDirectory
        let indexURL = dir.appendingPathComponent("index.json")
        guard let data = try? Data(contentsOf: indexURL),
              let index = try? JSONDecoder().decode(SessionIndex.self, from: data)
        else { return 0 }
        guard index.schemaVersion == 1 else {
            NSLog("[session] unsupported schemaVersion \(index.schemaVersion)")
            return 0
        }
        var loaded: [CanvasEntry] = []
        var skipped: [String] = []
        for tab in index.tabs {
            let url = dir.appendingPathComponent(tab.binFile)
            guard let blob = try? Data(contentsOf: url) else {
                NSLog("[session] missing tab blob \(tab.binFile)")
                skipped.append(tab.filename)
                continue
            }
            guard let doc = Self.sessionDocument(fromBlob: blob) else {
                NSLog("[session] decode \(tab.binFile) failed; skipping that tab")
                skipped.append(tab.filename)
                continue
            }
            let model = Self.sessionModel(doc, tab)
            // Center on the active artboard at restore time (default
            // viewport); Model.init leaves the identity view per the
            // cross-app convention, so the app layer centers here (mirrors
            // WorkspaceState.addCanvas + Rust TabState). The canvas first
            // draw re-centers with the real viewport.
            model.centerViewOnCurrentArtboard(
                artboardsPanelSelection: artboardsPanelSelectionIds(model))
            loaded.append(CanvasEntry(model: model))
        }
        sessionRestoreSkipped = skipped
        guard !loaded.isEmpty else { return 0 }
        // Advance the Untitled-N counter past any restored slot so a later
        // File > New gets a unique name — a restored Untitled-1 plus File > New
        // would otherwise produce a duplicate Untitled-1. Mirrors OCaml /
        // Python / Rust which advance on restore.
        advanceNextUntitledPast(loaded.map { $0.model.filename })
        canvases = loaded
        if let idx = index.activeIndex, idx >= 0, idx < loaded.count {
            selectedTab = loaded[idx].id
        } else {
            selectedTab = loaded.first?.id
        }
        return loaded.count
    }
}
