import Foundation
import Testing
@testable import JasLib

/// Open of a file that is open already brings its tab forward, with what was
/// drawn in it since. Rust: `a_file_that_is_open_already_comes_forward`.
@Test func aFileThatIsOpenAlreadyComesForward() {
    let workspace = WorkspaceState()
    let first = Model(document: Document.newEmptyDocument(), filename: "/a/drawing.svg")
    workspace.addCanvas(first)
    workspace.addCanvas(Model(document: Document.newEmptyDocument(), filename: "/b/drawing.svg"))
    #expect(workspace.canvases.count == 2, "a file of that name in another folder is another file")
    workspace.addCanvas(Model(document: Document.newEmptyDocument(), filename: "/a/drawing.svg"))
    #expect(workspace.canvases.count == 2)
    #expect(workspace.activeModel === first)
}
