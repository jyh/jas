import AppKit
import SwiftUI

/// The keys of a panel whose YAML gives them to the panel as a whole
/// (artboards.yaml's `keyboard:`): after a press on one of its rows they are
/// the panel's, until a press anywhere else (``LayersTreeFocus``, the same rule
/// as the Layers tree's). Until 2026-12-30 nothing gave them to it, so Delete
/// after a click on an artboard's row deleted the drawing's selection.
enum PanelKeys {
    /// Whether the panel itself, and not a widget in it, has `keyboard:` rows.
    static func bindsAsAWhole(_ contentId: String) -> Bool {
        spec(contentId)?["keyboard"] != nil
    }

    private static func spec(_ contentId: String) -> [String: Any]? {
        (WorkspaceData.load()?.data["panels"] as? [String: Any])?[contentId] as? [String: Any]
    }

    /// An event's chord for a panel's rows: the tree's table, and the two
    /// Delete keys the tree's monitor names by their key codes.
    static func chord(characters: String, flags: NSEvent.ModifierFlags) -> KeyChord? {
        if flags.contains(.control) { return nil }  // no row can name the Mac's Control
        let name: String
        switch characters {
        case "\u{7F}": name = "Backspace"
        case "\u{F728}": name = "Delete"
        default: return layersTreeKeyChord(characters: characters, flags: flags)
        }
        return KeyChord(key: name, ctrl: flags.contains(.command),
                        shift: flags.contains(.shift), alt: flags.contains(.option))
    }

    /// A key while the panel has the keys. True when it is the panel's: a row
    /// has the chord, and then the key goes no further, also when the row is not
    /// enabled. An open dialog, a text being typed and a name being edited come
    /// first. Mirrors the web's `panel_owns_key` and `panel_key`.
    static func take(_ chord: KeyChord, contentId: String, model: Model) -> Bool {
        guard let spec = spec(contentId), chord.key != "Escape", panelBinds(spec, chord: chord),
              model.stateStore.getDialogId() == nil, model.currentEditSession == nil,
              !isSet(model.stateStore.getPanel(contentId, "renaming_artboard")) else { return false }
        LayersPanel.panelKey(chord, contentId: contentId, model: model)
        return true
    }

    private static func isSet(_ v: Any?) -> Bool { v != nil && !(v is NSNull) }

    /// Whether a point of the panel's body is on one of its rows. `rows` are the
    /// top and the height of each.
    static func onRow(_ at: CGPoint?, rows: [(y: Int, h: Int)]) -> Bool {
        guard let at else { return false }
        return rows.contains { at.y >= CGFloat($0.y) && at.y < CGFloat($0.y + $0.h) }
    }
}

/// Gives a panel body its keys (``PanelKeys``). A monitor, as the tree's: a
/// click on a row gives no SwiftUI focus.
struct PanelKeysMonitor: ViewModifier {
    let contentId: String
    let model: Model
    let rows: [(y: Int, h: Int)]

    /// What the monitor reads. It outlives the render that installed it, so it
    /// holds the model and the rows of the last one.
    private final class Live {
        var model: Model?
        var rows: [(y: Int, h: Int)] = []
        var pointer: CGPoint?
        var hasKeys = false
        var window = 0
        var token: Any?

        func stop() {
            if let token { NSEvent.removeMonitor(token) }
            token = nil
            hasKeys = false
        }
        deinit { stop() }
    }
    @State private var live = Live()

    func body(content: Content) -> some View {
        live.model = model
        live.rows = rows
        return content
            .contentShape(Rectangle())
            .onContinuousHover { phase in
                if case .active(let at) = phase { live.pointer = at } else { live.pointer = nil }
            }
            .onAppear {
                guard live.token == nil else { return }
                live.token = NSEvent.addLocalMonitorForEvents(
                    matching: [.leftMouseDown, .rightMouseDown, .keyDown]) { [weak live, contentId] evt in
                    guard let live else { return evt }
                    live.hasKeys = LayersTreeFocus.afterEvent(
                        evt.type, onRow: PanelKeys.onRow(live.pointer, rows: live.rows),
                        focused: live.hasKeys, renaming: false)
                    if evt.type != .keyDown { live.window = evt.windowNumber; return evt }
                    guard live.hasKeys, evt.windowNumber == live.window, let model = live.model,
                          !(evt.window?.firstResponder is NSText),
                          let chord = PanelKeys.chord(characters: evt.charactersIgnoringModifiers ?? "",
                                                      flags: evt.modifierFlags),
                          PanelKeys.take(chord, contentId: contentId, model: model) else { return evt }
                    return nil
                }
            }
            .onDisappear { live.stop() }
    }
}
