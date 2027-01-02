import AppKit
import SwiftUI

/// A row of a panel's list that can be dragged to another place in it
/// (artboards.yaml's rows; ARTBOARDS.md, Reordering): its box in the panel, its
/// node and its scope. The YAML's `drag_start` and `drag_end` select and move;
/// here is where the pointer is and where the line stands. Twin of Rust's
/// `row_drag.rs`.
struct DragRow {
    let y: Int
    let h: Int
    let node: [String: Any]
    let ctx: [String: Any]

    /// The rows of a plan that say what the end of a drag does, top first.
    static func rows(_ chrome: [PanelLayout.RenderLeaf]) -> [DragRow] {
        chrome.filter { leaf in
            (leaf.node["behavior"] as? [[String: Any]] ?? []).contains {
                $0["event"] as? String == "drag_end" && $0["action"] is String
            }
        }.map { DragRow(y: $0.y, h: $0.h, node: $0.node, ctx: $0.ctx) }
    }
}

/// A drag under way: from the press on a row until the button is let go.
struct RowDrag: Equatable {
    /// The pressed row, counted from the top.
    let from: Int
    /// Whether the pointer has left the pressed row: before, it is no drag.
    var moving = false
    /// How many rows stand above the place where a drop would land. Nil before
    /// the drag begins, and while the pointer is outside the panel.
    var place: Int?

    /// The place at the height `y` of the panel: above a row in its upper half,
    /// below it in its lower one, and the end below them all.
    static func place(_ rows: [DragRow], at y: CGFloat) -> Int {
        rows.filter { y >= CGFloat($0.y) + CGFloat($0.h) / 2 }.count
    }

    /// The top of the line, 2 points high, that marks a place: on the edge
    /// between two rows, and inside the list at its ends.
    static func lineTop(_ rows: [DragRow], _ place: Int) -> Int? {
        guard let first = rows.first, let last = rows.last else { return nil }
        if place <= 0 { return first.y }
        return place < rows.count ? rows[place].y - 1 : last.y + last.h - 2
    }

    /// A press at the height `y`: on a row it is the start of a drag, unless a
    /// name is being edited.
    static func press(_ rows: [DragRow], at y: CGFloat) -> RowDrag? {
        guard let from = rows.firstIndex(where: { y >= CGFloat($0.y) && y < CGFloat($0.y + $0.h) }) else { return nil }
        let editing = (rows[from].ctx["panel"] as? [String: Any])?["renaming_artboard"]
        return editing == nil || editing is NSNull ? RowDrag(from: from) : nil
    }

    /// The pointer at the height `y`, nil outside the panel. The row that was
    /// pressed is selected when the drag leaves it.
    mutating func over(_ rows: [DragRow], at y: CGFloat?, panel: String, model: Model) {
        guard let y, rows.indices.contains(from) else { place = nil; return }
        let row = rows[from]
        if !moving {
            guard y < CGFloat(row.y) || y >= CGFloat(row.y + row.h) else { return }
            moving = true
            Self.run(row, "drag_start", at: from, panel: panel, model: model)
        }
        place = Self.place(rows, at: y)
    }

    /// The button is let go: the rows move to the marked place.
    func release(_ rows: [DragRow], panel: String, model: Model) {
        guard let place, rows.indices.contains(from) else { return }
        Self.run(rows[from], "drag_end", at: place, panel: panel, model: model)
    }

    private static func run(_ row: DragRow, _ event: String, at place: Int, panel: String, model: Model) {
        var ctx = row.ctx
        ctx["event"] = ["value": place]
        model.stateStore.setActivePanel(panel)
        let actions = WorkspaceData.load()?.data["actions"] as? [String: Any]
        for entry in row.node["behavior"] as? [[String: Any]] ?? [] where entry["event"] as? String == event {
            guard behaviorConditionHolds(entry, context: ctx), let action = entry["action"] as? String else { continue }
            dispatchPanelAction(action, params: LayersPanel.menuRowParams(entry["params"] as? [String: Any] ?? [:], ctx),
                                actions: actions, ctx: ctx, store: model.stateStore, model: model, onDialogOpened: nil)
        }
        model.panelStateVersion &+= 1
    }
}

/// Lets the rows of a panel's body be dragged, and draws the line.
struct RowsDragged: ViewModifier {
    let panel: String
    let rows: [DragRow]
    let size: CGSize
    let model: Model

    @State private var drag: RowDrag?
    /// The drag that the button still holds is over: Escape ended it.
    @State private var ended = false
    @State private var escape: Any?

    func body(content: Content) -> some View {
        content
            .contentShape(Rectangle())
            .simultaneousGesture(
                DragGesture(minimumDistance: 3, coordinateSpace: .local)
                    .onChanged { g in
                        if ended { return }
                        if drag == nil {
                            drag = RowDrag.press(rows, at: g.startLocation.y)
                            ended = drag == nil
                            listenForEscape()
                        }
                        drag?.over(rows, at: CGRect(origin: .zero, size: size).contains(g.location) ? g.location.y : nil,
                                   panel: panel, model: model)
                    }
                    .onEnded { _ in
                        drag?.release(rows, panel: panel, model: model)
                        drag = nil
                        ended = false
                        stopListening()
                    })
            .overlay(alignment: .topLeading) {
                if let place = drag?.place, let top = RowDrag.lineTop(rows, place) {
                    Rectangle().fill(SwiftUI.Color.blue).frame(width: size.width, height: 2)
                        .offset(y: CGFloat(top)).allowsHitTesting(false)
                        .accessibilityIdentifier("ap_drop_line")
                }
            }
            .onDisappear { stopListening() }
    }

    private func listenForEscape() {
        guard escape == nil, drag != nil else { return }
        escape = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { evt in
            guard evt.keyCode == 53, drag?.moving == true else { return evt }
            drag = nil
            ended = true
            return nil
        }
    }

    private func stopListening() {
        if let escape { NSEvent.removeMonitor(escape) }
        escape = nil
    }
}
