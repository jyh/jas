import AppKit
import SwiftUI
import Testing
@testable import JasLib

/// WIDGET_EVENTS.md, `checkbox`: a null is what the box tells of differing, and
/// the system draws a dash for it. The Gradient panel in a window of its own.
@MainActor
@Test func aBoxWhoseThingsDifferShowsADashAndAPressSetsAllOfThem() throws {
    struct Live: View {
        @ObservedObject var model: Model
        let ws: WorkspaceData, content: [String: Any]
        var body: some View {
            YamlPanelBodyView(contentSpec: content,
                              context: buildPanelBodyContext(ws: ws, model: model, contentId: "gradient_panel_content",
                                                             opacityPanel: OpacityPanelState()),
                              model: model, panelId: "gradient_panel_content", theme: resolveAppearance("dark_gray"))
                .frame(width: 240)
        }
    }
    let rects = [true, false].map { dither in
        Element.rect(Rect(x: 0, y: 0, width: 10, height: 10, fillGradient: Gradient(
            type: .linear, dither: dither,
            stops: [GradientStop(color: "#ff0000", location: 0), GradientStop(color: "#0000ff", location: 100)])))
    }
    let model = Model(document: Document(layers: [Layer(name: "L", children: rects)],
                                         selection: [ElementSelection.all([0, 0]), ElementSelection.all([0, 1])]))
    let ws = try #require(WorkspaceData.load())
    let content = try #require(ws.panel("gradient_panel_content")?["content"] as? [String: Any])
    model.stateStore.initPanel("gradient_panel_content", defaults: ws.panelStateDefaults("gradient_panel_content"))
    let host = NSHostingView(rootView: Live(model: model, ws: ws, content: content))
    host.frame = NSRect(x: 0, y: 0, width: 240, height: 500)
    let shell = NSWindow(contentRect: host.frame, styleMask: [.borderless], backing: .buffered, defer: false)
    shell.isReleasedWhenClosed = false
    shell.contentView = host
    shell.orderFrontRegardless()
    defer { shell.orderOut(nil); shell.contentView = nil }
    func wait() { RunLoop.main.run(until: Date().addingTimeInterval(0.1)) }
    // The one checkbox of this panel: the other buttons are drawn by SwiftUI.
    func box(in view: NSView) -> NSButton? {
        if let b = view as? NSButton, b.allowsMixedState || b.image == nil && b.frame.height < 24 && b.state != .off { return b }
        return view.subviews.lazy.compactMap { box(in: $0) }.first
    }
    wait()
    #expect(try #require(box(in: host)).state == .mixed)
    try #require(box(in: host)).performClick(nil)
    wait()
    #expect(model.document.layers[0].children.map { $0.fillGradient?.dither } == [true, true])
    #expect(try #require(box(in: host)).state == .on)
    model.undo()
    #expect(!model.canUndo, "one step")
}
