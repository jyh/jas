import AppKit
import SwiftUI
import Testing
@testable import JasLib

/// The Gradient panel in a window of its own, over two boxes whose gradients
/// have these Dithers. SwiftUI draws the checkbox, so it is known by its picture.
@MainActor private final class DitherBox {
    private static let panel = "gradient_panel_content"
    /// Where the Dither box stands: points from the left and the top.
    private static let place = NSRect(x: 105, y: 322, width: 18, height: 19)
    let model: Model
    private let shell: NSWindow

    private struct Live: View {
        @ObservedObject var model: Model
        let ws: WorkspaceData, content: [String: Any]
        var body: some View {
            YamlPanelBodyView(contentSpec: content,
                              context: buildPanelBodyContext(ws: ws, model: model, contentId: DitherBox.panel,
                                                             opacityPanel: OpacityPanelState()),
                              model: model, panelId: DitherBox.panel, theme: resolveAppearance("dark_gray"))
                .frame(width: 240)
        }
    }

    init(_ dithers: [Bool]) throws {
        let boxes = dithers.map { dither in
            Element.rect(Rect(x: 0, y: 0, width: 10, height: 10, fillGradient: Gradient(
                type: .linear, dither: dither,
                stops: [GradientStop(color: "#ff0000", location: 0), GradientStop(color: "#0000ff", location: 100)])))
        }
        model = Model(document: Document(layers: [Layer(name: "L", children: boxes)],
                                         selection: [ElementSelection.all([0, 0]), ElementSelection.all([0, 1])]))
        let ws = try #require(WorkspaceData.load())
        let content = try #require(ws.panel(DitherBox.panel)?["content"] as? [String: Any])
        model.stateStore.initPanel(DitherBox.panel, defaults: ws.panelStateDefaults(DitherBox.panel))
        let host = NSHostingView(rootView: Live(model: model, ws: ws, content: content))
        host.frame = NSRect(x: 0, y: 0, width: 240, height: 440)
        shell = NSWindow(contentRect: host.frame, styleMask: [.borderless], backing: .buffered, defer: false)
        shell.isReleasedWhenClosed = false
        shell.contentView = host
        shell.orderFrontRegardless()
        wait(0.1)
    }

    func close() {
        shell.orderOut(nil)
        shell.contentView = nil
    }

    private func wait(_ seconds: Double) { RunLoop.main.run(until: Date().addingTimeInterval(seconds)) }

    func press() throws {
        let high = try #require(shell.contentView).frame.height
        for type in [NSEvent.EventType.leftMouseDown, .leftMouseUp] {
            NSApplication.shared.sendEvent(try #require(NSEvent.mouseEvent(
                with: type, location: NSPoint(x: Self.place.midX, y: high - Self.place.midY), modifierFlags: [],
                timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: shell.windowNumber,
                context: nil, eventNumber: 0, clickCount: 1, pressure: 1)))
            wait(0.02)
        }
        wait(0.5)
    }

    /// The box's own pixels.
    func picture() throws -> Data {
        let host = try #require(shell.contentView)
        let rep = try #require(host.bitmapImageRepForCachingDisplay(in: host.bounds))
        host.cacheDisplay(in: host.bounds, to: rep)
        let by = CGFloat(rep.pixelsWide) / host.bounds.width, p = Self.place
        let cut = try #require(rep.cgImage?.cropping(to: CGRect(x: p.minX * by, y: p.minY * by, width: p.width * by, height: p.height * by)))
        return try #require(NSBitmapImageRep(cgImage: cut).representation(using: .png, properties: [:]))
    }

    var dithers: [Bool?] { model.document.layers[0].children.map { $0.fillGradient?.dither } }
}

/// WIDGET_EVENTS.md, `checkbox`: where the things it tells of differ, the box
/// shows the system's dash, and a press sets all of them.
@MainActor
@Test func aBoxWhoseThingsDifferShowsADashAndAPressSetsAllOfThem() throws {
    let mixed = try DitherBox([true, false]), on = try DitherBox([true, true]), off = try DitherBox([false, false])
    defer { [mixed, on, off].forEach { $0.close() } }
    let (dash, tick, empty) = (try mixed.picture(), try on.picture(), try off.picture())
    #expect(dash != empty, "a dash is not an empty box")
    #expect(dash != tick, "a dash is not a tick")
    try mixed.press()
    #expect(mixed.dithers == [true, true])
    #expect(try mixed.picture() == tick)
    mixed.model.undo()
    #expect(!mixed.model.canUndo, "one step")
    #expect(mixed.dithers == [true, false])
}
