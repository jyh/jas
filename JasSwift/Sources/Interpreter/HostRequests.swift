import Foundation

/// THE HOST SEAMS' REFUSAL RECORD (STATUS-jas row 377).
///
/// Four requests leave the interpreter for the HOST: the two window requests
/// (``HostWindow``), what File > Revert returns to (``HostDocument``) and where
/// Print > Print's PDF goes (`PdfExport.save`). Each is a seam a test replaces.
/// Until row 377 each seam DEFAULTED to the app's own act, so a test that ran
/// one without a stub ran the production host: `NSApplication.terminate`
/// RETURNS in a test process (measured 12-01: no application is running), so
/// the request VANISHED and the test passed with nothing checked. A save panel
/// or an alert is worse: it can throw or wait for a click nobody makes.
///
/// So the LIBRARY's defaults refuse: each records the effect that reached it,
/// by name, here, and does nothing else. The APP installs the production hosts
/// once, at launch (``installProduction()``, called first in `JasApp.init()`,
/// the one launch point; no tool target reaches a seam). A test reads
/// ``refused`` to see a request that no stub caught.
public enum HostRequests {
    private static let lock = NSLock()
    nonisolated(unsafe) private static var log: [String] = []

    /// Record that `effect` reached a seam whose production host is not
    /// installed.
    public static func refuse(_ effect: String) {
        lock.lock()
        log.append(effect)
        lock.unlock()
    }

    /// Every refusal so far in this process, oldest first.
    public static var refused: [String] {
        lock.lock()
        defer { lock.unlock() }
        return log
    }

    /// Install the production hosts: quit through the app's terminate path,
    /// read the saved file from disk, ask for a PDF destination with a save
    /// panel. The app's launch calls this, before any action can run.
    public static func installProduction() {
        HostWindow.closeWindow = HostWindow.terminateTheApplication
        HostWindow.saveAllThenClose = HostWindow.terminateTheApplication
        HostDocument.savedText = HostDocument.readTheSavedFile
        PdfExport.save = PdfExport.presentSavePanel
    }
}
