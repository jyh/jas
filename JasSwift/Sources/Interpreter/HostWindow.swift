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
/// A SEAM, as `PdfExport.save` is. The LIBRARY's default REFUSES: it records
/// the request by name (``HostRequests/refused``) and does nothing else; the
/// app installs ``terminateTheApplication`` at launch
/// (``HostRequests/installProduction()``). Until row 377 the default WAS the
/// terminate, and in a test process that returns and then ends the whole run
/// with exit 0 and no summary, so a test that forgot its stub skipped every
/// test after it and read green. A test that wants the request replaces both
/// to record it, holding `hostSeamLock`, and restores them.
public enum HostWindow {
    nonisolated(unsafe) public static var closeWindow: () -> Void = { HostRequests.refuse("app.close_window") }
    nonisolated(unsafe) public static var saveAllThenClose: () -> Void = { HostRequests.refuse("app.save_all_then_close") }

    /// The production request: quit through the app's own terminate path.
    public static func terminateTheApplication() {
        NSApplication.shared.terminate(nil)
    }
}
