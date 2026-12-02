import AppKit

/// The two window requests the HOST carries out (STATUS-jas row 374): the
/// effects `app.close_window` (the `close_window` action: Quit with nothing
/// edited, Save Changes' Don't Save) and `app.save_all_then_close` (Save
/// Changes' Save All). The interpreter owns no window and saves no file, so
/// each is a REQUEST: the reference records it on its store
/// (`pending_close_window`, `pending_save_all_then_close`) and Rust's engine
/// names it in its reply (`close_window`, `save_all_then_close`). The second
/// is never the first: a host that closed on it before saving would lose the
/// edits.
///
/// On the Mac both hand over to `NSApplication.terminate`. The app asks about
/// unsaved documents there, natively (`JasAppDelegate.applicationShouldTerminate`:
/// Save, Don't Save, Cancel, Save All, the Save Changes window's four answers),
/// so the Mac's menu Quit never shows the YAML window, and a request that
/// reaches this seam with edits still unsaved is asked about again rather than
/// closing over them. Neither default can lose an edit.
///
/// A SEAM, as `PdfExport.save` is: `swift test` has no application to
/// terminate, so a test replaces both to record the request, and restores
/// them.
public enum HostWindow {
    nonisolated(unsafe) public static var closeWindow: () -> Void = terminateTheApplication
    nonisolated(unsafe) public static var saveAllThenClose: () -> Void = terminateTheApplication

    /// The production request: quit through the app's own terminate path.
    public static func terminateTheApplication() {
        NSApplication.shared.terminate(nil)
    }
}
