import AppKit

/// The Edit commands while a text box of a panel or a dialog holds the caret:
/// they act on its text and never on the drawing (row 694). The menu holds the
/// chords, its items name the drawing's actions, and an item that is grey (Copy,
/// with nothing selected) takes no key at all; so a chord comes here first, by a
/// monitor, and the item asks again when it is chosen with the mouse. The web's
/// rule is `chord_edits_text` in keyboard.rs.
@MainActor
public enum TextBoxCommands {
    /// The menu's commands that ``run(_:in:)`` can run on a text box.
    static let actions: Set = ["undo", "redo", "cut", "copy", "paste", "paste_in_place", "paste_preserving_layers",
                               "select_all"]

    /// Run the Edit command `action` on the text box that `responder` is.
    /// `false`, with nothing run, when it is no text box, when the command is not
    /// one that edits text (Save, Group), and for an undo or a redo with no typing
    /// to take back: a box keeps the caret after Enter, and the step to undo then
    /// is the drawing's. What was taken back in the box is then given up, so that
    /// the redo after it is the drawing's as well.
    static func run(_ action: String, in responder: NSResponder?) -> Bool {
        guard let box = responder as? NSTextView else { return false }
        switch action {
        case "select_all": box.selectAll(nil)
        case "copy": box.copy(nil)
        case "cut": box.cut(nil)
        // Every Paste puts the clipboard's text at the caret, as in a typing
        // session on the canvas (``MenuActions/runInTextSession(_:model:)``).
        case "paste", "paste_in_place", "paste_preserving_layers": box.pasteAsPlainText(nil)
        case "undo":
            guard let typing = box.undoManager else { return false }
            guard typing.canUndo else { typing.removeAllActions(); return false }
            typing.undo()
            box.didChangeText()  // the undo tells nobody, and Enter would enter the word taken back
        case "redo":
            guard let typing = box.undoManager, typing.canRedo else { return false }
            typing.redo()
            box.didChangeText()
        default: return false
        }
        return true
    }

    /// Whether a key press is an Edit chord that the text box holding the caret
    /// has run: it then goes no further. `characters`, not the ones without
    /// modifiers: under Command a keyboard of another script answers with the
    /// Latin letter there, as the menu reads it.
    static func takes(_ event: NSEvent) -> Bool {
        let mods = event.modifierFlags
        guard event.type == .keyDown, mods.contains(.command), !mods.contains(.control),
              let box = event.window?.firstResponder as? NSTextView,
              let key = event.characters, !key.isEmpty,
              let command = resolveKeyChord(KeyChord(key: key, ctrl: true, shift: mods.contains(.shift),
                                                     alt: mods.contains(.option)))
        else { return false }
        return run(command.action, in: box)
    }

    /// The key-down monitor, installed once, at launch, for the life of the app,
    /// and the menu's look at who has the caret.
    public static func install() {
        TextBoxCaret.shared.watch()
        NSEvent.addLocalMonitorForEvents(matching: .keyDown) { event in
            MainActor.assumeIsolated { takes(event) } ? nil : event
        }
    }
}

/// Whether a text box has the caret, for the menu: its Edit commands are the box's
/// then, and are on whatever the drawing's selection is.
@MainActor
final class TextBoxCaret: ObservableObject {
    static let shared = TextBoxCaret()
    @Published private(set) var isInABox = false

    /// A window is updated after every event, and whoever has the keys then has
    /// them when the menu is opened.
    func watch() {
        NotificationCenter.default.addObserver(forName: NSWindow.didUpdateNotification, object: nil, queue: nil) { _ in
            MainActor.assumeIsolated { TextBoxCaret.shared.look(at: NSApp.keyWindow?.firstResponder) }
        }
    }

    func look(at focus: NSResponder?) {
        let now = focus is NSTextView
        if now != isInABox { isInABox = now }
    }
}

/// Whether a command of the menu bar is on, `byItsRule` being its `enabled_when`.
/// The Mac draws the menu outside the window, so an open dialog does not lie over
/// it: the menu is behind the dialog all the same, and every command of the app is
/// off (SCHEMA.md, "Keys While a Dialog Is Open"; row 735).
@MainActor
func menuItemIsOn(_ action: String, byItsRule: Bool, dialogOpen: Bool, boxHasTheCaret: Bool) -> Bool {
    if boxHasTheCaret, TextBoxCommands.actions.contains(action) { return true }
    return byItsRule && !dialogOpen
}
