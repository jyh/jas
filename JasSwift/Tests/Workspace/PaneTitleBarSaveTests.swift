import Foundation
import Testing
@testable import JasLib

// Row 396: the pane title bar's layout acts save the layout at once, as the
// Window menu, the dock and the pane drags already do. Four pane-view sites
// (bring to front, the dock collapse, close, and the canvas double-click's
// maximize) applied their op and saved nothing, and nothing saves the layout
// at quit, so a maximize from the title bar was kept only if a later layout
// change happened to save it.
//
// `WorkspaceLayout.save()` writes `UserDefaults.standard`, which under
// `swift test` is the test runner's domain. The test restores the one key it
// can write, so a run leaves no trace.

private func withRestoredLayoutKey(_ body: () throws -> Void) rethrows {
    let key = WorkspaceLayout.storageKeyFor(workspaceLayoutName)
    let prior = UserDefaults.standard.object(forKey: key)
    defer {
        if let prior { UserDefaults.standard.set(prior, forKey: key) }
        else { UserDefaults.standard.removeObject(forKey: key) }
    }
    try body()
}

@Test func theTitleBarsMaximizeRunsTheActionsYaml() {
    // The canvas double-click runs `toggle_canvas_maximize`'s YAML, whose one
    // effect is the shared layout op; the op reaches the caller's `apply`.
    var ops: [[String: Any]] = []
    PaneTitleBarRoute.toggleMaximize(apply: { ops.append($0) })
    #expect(ops.count == 1, "the YAML's one layout effect, applied once: \(ops)")
    #expect(ops.first?["op"] as? String == opToggleCanvasMaximized()["op"] as? String)
}

@Test func theTitleBarsLayoutActsSaveTheLayoutAtOnce() throws {
    try withRestoredLayoutKey {
        let ws = WorkspaceState()
        ws.workspaceLayout.ensurePaneLayout(viewportW: 1200, viewportH: 800)
        let was = try #require(ws.workspaceLayout.paneLayout?.canvasMaximized,
                               "CONTROL: the layout has panes, so the toggle can change something")
        ws.workspaceLayout.saveIfNeeded()
        try #require(!ws.workspaceLayout.needsSave(), "CONTROL: the layout starts saved")

        PaneTitleBarRoute.toggleMaximize(apply: WindowLayoutRoute.applyAndSave(ws))
        #expect(ws.workspaceLayout.paneLayout?.canvasMaximized == !was, "the maximize toggled")
        #expect(!ws.workspaceLayout.needsSave(), "the title bar's maximize left the layout unsaved")
    }
}
