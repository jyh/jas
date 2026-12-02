import AppKit

/// What File > Revert returns to (the effect `doc.revert`, STATUS-jas row 374):
/// the text of the file the document was last opened from or saved as. The
/// interpreter reads no file, so the version is the HOST's: the reference is
/// told what it opens to (`StateStore.hold_saved_document`), Rust's engine
/// holds the bytes (`saved_svg`), the web its tab's (`TabState::saved_svg`).
/// On the Mac the file on disk IS that version, so the production default
/// reads `model.filename`.
///
/// Read only after the law has found the document modified
/// (``MenuActions/revertDocument(_:saved:)``), so an unmodified revert never
/// touches the disk.
///
/// A SEAM, as ``HostWindow`` and `PdfExport.save` are. The LIBRARY's default
/// REFUSES: it records `doc.revert` by name (``HostRequests/refused``) and
/// returns no version, so the document reverts to nothing; the app installs
/// ``readTheSavedFile`` at launch (``HostRequests/installProduction()``, row
/// 377), whose error path raises an alert no test can answer. A corpus case
/// replaces it with its `host_saved_svg`, holding `hostSeamLock`, and restores
/// it.
public enum HostDocument {
    nonisolated(unsafe) public static var savedText: (Model) -> String? = { _ in
        HostRequests.refuse("doc.revert")
        return nil
    }

    /// The production read: `model.filename` from disk. A document never saved
    /// (`Untitled-`) has no file and reverts to nothing. A file over 100 MB, or
    /// one that cannot be read, is reported in an alert and reverts to
    /// nothing; both were the menu's own checks before row 374.
    public static func readTheSavedFile(_ model: Model) -> String? {
        if model.filename.hasPrefix("Untitled-") { return nil }
        do {
            let attrs = try FileManager.default.attributesOfItem(atPath: model.filename)
            if let size = attrs[.size] as? Int, size > 100 * 1024 * 1024 {
                let alert = NSAlert()
                alert.messageText = "File too large (over 100 MB)."
                alert.alertStyle = .critical
                alert.runModal()
                return nil
            }
            return try String(contentsOfFile: model.filename, encoding: .utf8)
        } catch {
            NSAlert(error: error).runModal()
            return nil
        }
    }
}
