import AppKit
import Testing
@testable import JasLib

// Row 735: the Mac draws the menu bar outside the window, so an open dialog does
// not lie over it as it does on the web and on Windows, and Edit > Delete behind a
// dialog changed the drawing. Every command is grey while a dialog is open; the
// Edit commands are a text box's while it has the caret (row 694).

private func menuActions() -> Set<String> {
    var actions: Set<String> = []
    for menu in menuBarModel() {
        for case .action(_, let action, _, _, _, _) in menu.entries { actions.insert(action) }
    }
    return actions
}

@MainActor
@Test func noCommandOfTheMenuActsBehindAnOpenDialog() {
    let actions = menuActions()
    #expect(actions.isSuperset(of: ["delete_selection", "save", "quit", "open_print_dialog", "undo"]) && actions.count > 25)
    for action in actions.sorted() {
        for rule in [true, false] {
            #expect(!menuItemIsOn(action, byItsRule: rule, dialogOpen: true, boxHasTheCaret: false), "\(action): a dialog is open")
            #expect(menuItemIsOn(action, byItsRule: rule, dialogOpen: false, boxHasTheCaret: false) == rule, "\(action): its own rule")
        }
    }
}

/// Those of the table that edit text, in a dialog's box or a panel's, whatever is
/// selected in the drawing; the box has no use for the others.
@MainActor
@Test func theEditCommandsAreOnWhileATextBoxHasTheCaret() {
    let edits: Set = ["undo", "redo", "cut", "copy", "paste", "paste_in_place", "paste_preserving_layers", "select_all"]
    let actions = menuActions()
    #expect(actions.isSuperset(of: edits))
    for action in actions.sorted() {
        for rule in [true, false] {
            let its = edits.contains(action)
            #expect(menuItemIsOn(action, byItsRule: rule, dialogOpen: true, boxHasTheCaret: true) == its, "\(action): a dialog's box")
            #expect(menuItemIsOn(action, byItsRule: rule, dialogOpen: false, boxHasTheCaret: true) == (its || rule), "\(action): a panel's box")
        }
    }
}

/// The caret is looked for after each event, in the window that has the keys, and
/// nobody is told when nothing changed.
@MainActor
@Test func theMenuHearsOfTheCaretWhenItComesAndGoes() {
    let caret = TextBoxCaret()
    var told = 0
    let hears = caret.objectWillChange.sink { told += 1 }
    defer { hears.cancel() }
    let box = NSTextView(frame: NSRect(x: 0, y: 0, width: 80, height: 20))
    for (focus, has, times) in [(nil, false, 0), (box, true, 1), (box, true, 1), (NSView(), false, 2), (box, true, 3), (nil, false, 4)]
        as [(NSResponder?, Bool, Int)] {
        caret.look(at: focus)
        #expect(caret.isInABox == has && told == times, "\(String(describing: focus)): \(told)")
    }
}
