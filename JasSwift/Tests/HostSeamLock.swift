import Foundation

/// The host seams (`HostWindow.closeWindow` / `saveAllThenClose`,
/// `HostDocument.savedText`, `PdfExport.save`) are PROCESS GLOBALS, and Swift
/// Testing runs tests in parallel. A test that installs recording stubs holds
/// this lock for as long as they are installed, so two such tests cannot
/// overwrite each other's stubs mid-run (row 378, when a second test began
/// stubbing them beside `dialogActionCorpusRunsOnTheStoreRoute`).
let hostSeamLock = NSLock()

/// Run `body` holding ``hostSeamLock``.
func withHostSeamsLocked<T>(_ body: () throws -> T) rethrows -> T {
    hostSeamLock.lock()
    defer { hostSeamLock.unlock() }
    return try body()
}
