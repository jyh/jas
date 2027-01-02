import AppKit
import SwiftUI

// The keys of an open dialog (SCHEMA.md, "Keys While a Dialog Is Open"): the
// law, which the reference and Rust hold too, and the Mac's reader of it.

/// What a key does while a dialog is open. In all three the key reaches nothing
/// behind the dialog.
enum DialogKey: Equatable {
    /// Close the topmost dialog, as its Cancel does.
    case dismiss
    /// Press the button with this id: the dialog's default.
    case press(String)
    /// The app does nothing with it: the key is the focused control's.
    case nothing
}

/// Whether `chord` asks for a dialog's default button: Enter alone, not repeated
/// because it is held, and not one that the focused control has a use of its own
/// for. The host enters the word being typed when this is so, and THEN asks
/// ``dialogKey(_:_:isRepeat:theControls:context:)``, whose answer goes by what
/// the word changed.
func asksForTheDefault(_ chord: KeyChord, isRepeat: Bool, theControls: Bool) -> Bool {
    chord == KeyChord(key: "Enter", ctrl: false, shift: false, alt: false) && !isRepeat && !theControls
}

/// The `variant: primary` button under `node`, at any depth. A modal dialog
/// declares exactly one (`test_dialog_keys.py`).
func dialogPrimaryButton(_ node: Any?) -> [String: Any]? {
    if let list = node as? [Any] { return list.lazy.compactMap(dialogPrimaryButton).first }
    guard let dict = node as? [String: Any] else { return nil }
    if dict["type"] as? String == "button", dict["variant"] as? String == "primary" { return dict }
    return dict.values.lazy.compactMap(dialogPrimaryButton).first
}

/// The answer to a key with `dialog` (its compiled spec) open; `context` is the
/// scope its body is drawn with.
func dialogKey(_ dialog: [String: Any], _ chord: KeyChord, isRepeat: Bool, theControls: Bool,
               context: [String: Any]) -> DialogKey {
    if chord == KeyChord(key: "Escape", ctrl: false, shift: false, alt: false), !isRepeat { return .dismiss }
    guard jsonBool(dialog["modal"]) ?? true,
          asksForTheDefault(chord, isRepeat: isRepeat, theControls: theControls),
          let button = dialogPrimaryButton(dialog["content"]), let id = button["id"] as? String else { return .nothing }
    if let disabled = (button["bind"] as? [String: Any])?["disabled"] as? String,
       evaluate(disabled, context: context).toBool() { return .nothing }
    return .press(id)
}

/// What the Mac does with one key press in the window of an open dialog.
enum DialogKeyStep: Equatable {
    /// The key goes on to the control that has the keys.
    case pass
    /// Nobody is told of it.
    case stop
    case dismiss
    /// The word being typed is entered, and then the default button is pressed
    /// if it is enabled.
    case enterAndPress
}

/// The step for a key press, `focus` being the view that has the keys. A text
/// box keeps every key of its own; another control of a dialog uses only Tab,
/// Space and the caret keys, and no other key goes to a view that is not a text
/// box, so none can reach the drawing or a panel through a focus left behind.
@MainActor
func dialogKeyStep(_ event: NSEvent, focus: NSResponder?) -> DialogKeyStep {
    let box = focus as? NSTextView
    // An input method's key composes a letter; it is no key press yet.
    if let box, box.hasMarkedText() { return .pass }
    let mods = event.modifierFlags
    let name = canonicalKeyName(event)
    if mods.contains(.command) {
        // An Edit chord is the box's (row 694). A chord that the app binds, and
        // Command with Enter or Escape (the proposal bar's), is nobody's; one
        // that it does not bind is the system's (Hide, Minimize).
        if TextBoxCommands.takes(event) { return .stop }
        guard name.count == 1 else { return box != nil && name != "Enter" && name != "Escape" ? .pass : .stop }
        let chord = KeyChord(key: event.characters ?? name, ctrl: true, shift: mods.contains(.shift),
                             alt: mods.contains(.option))
        return resolveKeyChord(chord) == nil ? .pass : .stop
    }
    let chord = KeyChord(key: name, ctrl: mods.contains(.control), shift: mods.contains(.shift),
                         alt: mods.contains(.option))
    let manyLines = box.map { !$0.isFieldEditor } ?? false
    if asksForTheDefault(chord, isRepeat: event.isARepeat, theControls: manyLines) { return .enterAndPress }
    if name == "Escape" {
        return dialogKey([:], chord, isRepeat: event.isARepeat, theControls: false, context: [:]) == .dismiss ? .dismiss : .stop
    }
    if name == "Enter" { return manyLines ? .pass : .stop }
    if box != nil { return .pass }
    let controls: Set = ["Tab", " ", "ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", "Home", "End"]
    return controls.contains(name) && !(focus is CanvasNSView) ? .pass : .stop
}

extension View {
    /// The open dialog's hold on the keys: a view with no picture behind the
    /// dialog's box and of its size, and a mark after its last control.
    func holdsTheKeys(_ acts: DialogKeys.Acts) -> some View {
        background(DialogKeys(acts: acts))
            .overlay(alignment: .bottomTrailing) { DialogKeysEnd().frame(width: 0, height: 0) }
    }
}

/// Where Tab comes to past the last control of a dialog: before anything behind it.
struct DialogKeysEnd: NSViewRepresentable {
    func makeNSView(context: Context) -> DialogKeysEndView { DialogKeysEndView() }
    func updateNSView(_ view: DialogKeysEndView, context: Context) {}
}

@MainActor
final class DialogKeysEndView: NSView {
    override var acceptsFirstResponder: Bool { true }
}

/// The view behind the dialog's box.
struct DialogKeys: NSViewRepresentable {
    /// What the open dialog does, as it was drawn last.
    struct Acts {
        let dialogId: String
        let dismiss: () -> Void
        let pressTheDefault: () -> Void
    }
    let acts: Acts

    func makeNSView(context: Context) -> DialogKeyView { DialogKeyView() }
    func updateNSView(_ view: DialogKeyView, context: Context) { view.open(acts) }
    static func dismantleNSView(_ view: DialogKeyView, coordinator: ()) { view.close() }
}

/// The keys come here first, by a LOCAL monitor: it sees one before the view that
/// has the focus and before the menu. ⛔ It is removed when the dialog closes, or
/// the app would have no keys for the rest of the session. The focus moves into a
/// dialog that opens, and to the canvas when the last one closes.
@MainActor
final class DialogKeyView: NSView {
    /// How many of these monitors are installed in the process, so a stacked
    /// second one, or one left behind, can be seen.
    private(set) static var liveCount = 0
    private var token: Any?
    private var acts: DialogKeys.Acts?
    private weak var home: NSWindow?

    override var acceptsFirstResponder: Bool { true }

    func open(_ now: DialogKeys.Acts) {
        let isNew = acts?.dialogId != now.dialogId
        acts = now
        if isNew { takeTheFocus() }
        guard token == nil else { return }
        Self.liveCount += 1
        token = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak self] event in
            guard let self else { return event }
            return MainActor.assumeIsolated { self.takes(event) } ? nil : event
        }
    }

    func close() {
        if let token { NSEvent.removeMonitor(token); Self.liveCount -= 1 }
        token = nil
        acts = nil
        // One turn later: the dialog's views leave the window first. A view that
        // took the focus since then keeps it.
        DispatchQueue.main.async { [weak home] in
            if let home { giveTheKeysToTheCanvas(in: home) }
        }
    }

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        guard let window else { return }
        home = window
        takeTheFocus()
    }

    /// A turn later, for SwiftUI is drawing now.
    private func takeTheFocus() {
        DispatchQueue.main.async { [weak self] in
            guard let self, self.acts != nil else { return }
            self.window?.makeFirstResponder(self)
        }
    }

    /// Whether the open dialog takes this key press. One in another window (a
    /// save panel, a popover) is that window's.
    func takes(_ event: NSEvent) -> Bool {
        guard let acts, let window, event.window === window else { return false }
        switch dialogKeyStep(event, focus: window.firstResponder) {
        case .pass:
            guard canonicalKeyName(event) == "Tab" else { return false }
            let back = event.modifierFlags.contains(.shift)
            guard holds(window.firstResponder) else {
                goRound(back)
                return true
            }
            // The step between two controls is the system's. One turn later the
            // keys are with the next control, or past the dialog's edge.
            DispatchQueue.main.async { [weak self] in
                guard let self, self.acts != nil, !self.holds(self.window?.firstResponder) else { return }
                self.goRound(back)
            }
            return false
        case .stop: return true
        case .dismiss: acts.dismiss()
        case .enterAndPress:
            // The word goes in by the box's own Enter. The button is asked for a
            // turn later, of the dialog as it is then, and never of the next one.
            (window.firstResponder as? NSTextView)?.insertNewline(nil)
            DispatchQueue.main.async { [weak self] in
                guard let now = self?.acts, now.dialogId == acts.dialogId else { return }
                now.pressTheDefault()
            }
        }
        return true
    }

    /// Tab goes round: past the dialog's last control comes its first, and with
    /// `back` before the first its last. The keys go to the mark at the other end
    /// and one step on from there; with no control to take them they are this
    /// view's, which does nothing with them.
    private func goRound(_ back: Bool) {
        guard let window, let end = firstView(DialogKeysEndView.self, in: window.contentView) else { return }
        window.makeFirstResponder(back ? end : self)
        if back { window.selectPreviousKeyView(end) } else { window.selectNextKeyView(self) }
        DispatchQueue.main.async { [weak self] in
            guard let self, self.acts != nil, !self.holds(self.window?.firstResponder) else { return }
            self.window?.makeFirstResponder(self)
        }
    }

    /// Whether a control of the dialog has the keys: this view lies behind the
    /// dialog's box and has its size, and SwiftUI puts the views of controls in
    /// no tree of its own that could be asked. A box's keys are its editor's.
    private func holds(_ focus: NSResponder?) -> Bool {
        let view = (focus as? NSTextView).flatMap { $0.isFieldEditor ? $0.delegate as? NSView : nil } ?? focus as? NSView
        guard let view, view.window === window else { return false }
        return view !== self && !(view is DialogKeysEndView) && bounds.insetBy(dx: -1, dy: -1).contains(view.convert(view.bounds, to: self))
    }

    /// With no control of the dialog focused a key is nobody's.
    override func keyDown(with event: NSEvent) {}

}

/// The canvas of `window` has the keys, if nothing else in it has them.
@MainActor
func giveTheKeysToTheCanvas(in window: NSWindow) {
    guard window.firstResponder === window, let canvas = firstView(CanvasNSView.self, in: window.contentView) else { return }
    window.makeFirstResponder(canvas)
}

/// The event being answered; a test, which has no event loop, says it itself.
@MainActor
enum AnsweredEvent {
    static var ofATest: NSEvent?
    static var now: NSEvent? { ofATest ?? NSApp.currentEvent }
    /// A text box's `onSubmit` comes for Tab as for Enter.
    static var isTab: Bool { now.map { $0.type == .keyDown && $0.keyCode == 48 } ?? false }
}

@MainActor
func firstView<T: NSView>(_ kind: T.Type, in view: NSView?) -> T? {
    if let found = view as? T { return found }
    return view?.subviews.lazy.compactMap { firstView(kind, in: $0) }.first
}
