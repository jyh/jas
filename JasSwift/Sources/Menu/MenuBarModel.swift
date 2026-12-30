/// Top menu-bar model — projected from the compiled workspace `menubar`.
///
/// The menu bar is rendered (in `JasCommands.swift`) from ``menuBarModel()``,
/// which projects the single source of truth — the compiled `menubar`
/// (menubar.yaml) — into a render model. This replaced a hand-maintained
/// static Commands tree that could drift from the spec; projecting from the
/// bundle means the Swift menu bar can no longer diverge from menubar.yaml.
///
/// The dynamic Workspace / Appearance submenus stay runtime-populated by
/// bespoke code in `JasCommands.swift`; the model only carries their trigger
/// label and identity. Mirrors the Rust reference `workspace/menu.rs`.

import Foundation
import SwiftUI

/// Which runtime-populated submenu a ``MenuEntry/dynamicSubmenu(label:kind:)``
/// drives.
public enum SubmenuKind: Equatable {
    case workspace
    case appearance
}

/// One resolved menu entry. `enabledWhen` / `checkedWhen` are the bundle
/// predicates the renderer evaluates (through the shared expression evaluator)
/// to set the item's enabled / checked state — see `JasCommands.actionButton`
/// and the cross-app `MenuState` gate.
public enum MenuEntry {
    case separator
    case dynamicSubmenu(label: String, kind: SubmenuKind)
    case action(label: String, action: String,
                params: [String: Any], shortcut: String,
                enabledWhen: String?, checkedWhen: String?)
}

/// One top-level menu (e.g. "&File") and its entries.
public struct MenuModel {
    public let label: String
    public let entries: [MenuEntry]
}

/// Project the compiled `menubar` (menubar.yaml) into the render model.
/// Returns an empty array if the bundle is missing/corrupt (never throws).
/// Mirrors the Rust reference `menu_bar_model`.
public func menuBarModel() -> [MenuModel] {
    guard let ws = WorkspaceData.load() else { return [] }
    let menus = ws.menubar()
    return menus.compactMap { entry in
        guard let menu = entry as? [String: Any] else { return nil }
        return projectMenu(menu)
    }
}

private func projectMenu(_ menu: [String: Any]) -> MenuModel {
    let label = (menu["label"] as? String) ?? ""
    let items = (menu["items"] as? [Any]) ?? []
    let entries = items.map(projectEntry)
    return MenuModel(label: label, entries: entries)
}

private func projectEntry(_ item: Any) -> MenuEntry {
    // A bare "separator" string.
    if let s = item as? String, s == "separator" {
        return .separator
    }
    guard let obj = item as? [String: Any] else {
        return .separator
    }
    // A submenu carries nested "items"; the only ones today are the dynamic
    // Workspace / Appearance submenus, rendered natively (runtime-populated).
    if obj["items"] != nil {
        let label = (obj["label"] as? String) ?? ""
        let id = (obj["id"] as? String) ?? ""
        let kind: SubmenuKind = (id.contains("appearance") || label.contains("Appearance"))
            ? .appearance : .workspace
        return .dynamicSubmenu(label: label, kind: kind)
    }
    let params = (obj["params"] as? [String: Any]) ?? [:]
    return .action(
        label: (obj["label"] as? String) ?? "",
        action: (obj["action"] as? String) ?? "",
        params: params,
        shortcut: (obj["shortcut"] as? String) ?? "",
        enabledWhen: obj["enabled_when"] as? String,
        checkedWhen: obj["checked_when"] as? String)
}

/// Strip Windows/GTK-style `&` mnemonic markers from a label for display.
/// The bundle labels (e.g. `&File`, `Zoom &In`) mark the accelerator key for
/// frameworks that support mnemonics; macOS menus do not, so the marker is
/// removed for display. `&&` is an escaped literal ampersand → `&`. Mirrors
/// the Rust reference `menu_bar::strip_mnemonic` verbatim.
public func stripMnemonic(_ label: String) -> String {
    var out = ""
    out.reserveCapacity(label.count)
    var iter = Array(label)
    var i = 0
    while i < iter.count {
        let c = iter[i]
        if c == "&" {
            if i + 1 < iter.count && iter[i + 1] == "&" {
                out.append("&")
                i += 2
                continue
            }
            // otherwise drop the mnemonic marker
            i += 1
            continue
        }
        out.append(c)
        i += 1
    }
    return out
}

// MARK: - Pure key → action resolution (TESTING_STRATEGY.md §5 rec 3)
//
// A keyboard shortcut becomes an application command in two steps:
//   1. BINDING — the framework key event (here an AppKit `NSEvent`) is
//      normalized into a framework-neutral ``KeyChord``. This is
//      platform-specific (on macOS the ⌘ key arrives as `meta`, mapped to the
//      bundle's `Ctrl` vocabulary) and stays on the MANUAL floor.
//   2. RESOLUTION — the chord is looked up against the compiled bundle
//      `shortcuts` table to yield an action verb and its params. This step is
//      PURE and framework-free, and is the refactor target of §5 rec 3: it is
//      pinned cross-language by the key corpus so all four apps resolve a chord
//      to byte-identical {action, params}.
//
// ``parseShortcut`` above produces a SwiftUI ``EventModifiers`` set with
// macOS-specific folding (`Ctrl` → `.command`, letters lowercased) for the menu
// renderer. The resolver below instead works in the framework-NEUTRAL canonical
// vocabulary (separate ctrl/shift/alt/meta booleans, letters UPPERCASE) so its
// chord comparison is byte-identical to the Rust reference `resolve_key`. The
// two intentionally differ; ``resolveKeyChord`` is the cross-language pinned one.
//
// The live keyboard path is wired to ``resolveKeyChord`` in Phase 2 of §5 rec 3;
// until then it is exercised only by the key-resolution corpus.

/// A normalized, framework-neutral key chord. `key` is the canonical token:
/// an UPPERCASE ASCII letter (`"V"`), a digit (`"0"`), a symbol (`"="`, `"-"`,
/// `"\\"`), or a named key (`"Delete"`, `"Backspace"`). `shift` is carried as a
/// SEPARATE flag and is never folded into the character. Mirrors the Rust
/// reference `KeyChord`.
public struct KeyChord: Equatable {
    public let key: String
    public let ctrl: Bool
    public let shift: Bool
    public let alt: Bool
    public let meta: Bool

    /// Build a chord, canonicalizing the key token (single ASCII letters are
    /// uppercased; everything else kept verbatim) so live callers need not
    /// pre-normalize case. Mirrors Rust `KeyChord::new`.
    public init(key: String, ctrl: Bool = false, shift: Bool = false,
                alt: Bool = false, meta: Bool = false) {
        self.key = canonKey(key)
        self.ctrl = ctrl
        self.shift = shift
        self.alt = alt
        self.meta = meta
    }
}

/// The resolved command: an action verb plus its resolved params. Mirrors the
/// Rust reference `ResolvedCommand`. `params` is `[:]` when the shortcut entry
/// carries none.
public struct ResolvedCommand: Equatable {
    public let action: String
    public let params: [String: ShortcutParam]
}

/// One shortcut param value: a string (`select_tool`'s `tool`) or a number (a
/// nudge's `dx`/`dy`). The NUMBER keeps the bundle's own `NSNumber`, so the
/// key corpus serializes `-1` as the Rust golden does, never `-1.0`.
public enum ShortcutParam: Equatable {
    case string(String)
    case number(NSNumber)
    case bool(Bool)

    public var string: String? { if case .string(let s) = self { return s } else { return nil } }
    public var number: Double? { if case .number(let n) = self { return n.doubleValue } else { return nil } }
    public var bool: Bool? { if case .bool(let b) = self { return b } else { return nil } }
    /// The value as JSON data (for the corpus serializer and an action's params).
    public var json: Any {
        switch self {
        case .string(let s): return s
        case .number(let n): return n
        case .bool(let b): return b
        }
    }
}

/// Canonicalize a key token: a single ASCII letter is uppercased; every other
/// token (digit, symbol, named key) is returned verbatim. This makes the chord
/// comparison case-insensitive for letters while leaving `"Delete"`, `"="`,
/// `"\\"` untouched. Mirrors Rust `canon_key`.
private func canonKey(_ key: String) -> String {
    if key.count == 1, let c = key.first, c.isASCII, c.isLetter {
        return key.uppercased()
    }
    return key
}

/// Parse a bundle shortcut string (`"Ctrl+Shift+S"`, `"V"`, `"Shift+E"`,
/// `"Delete"`, `"\\"`) into a normalized chord. Tokens are split on `+`; all
/// but the last are modifiers (matched case-insensitively: `Ctrl`/`Control`,
/// `Shift`, `Alt`/`Option`, `Meta`/`Cmd`/`Command`/`Super`), and the last token
/// is the key. Returns nil for an empty string. (No shortcut in the table uses
/// `+` as its key, so splitting on `+` is unambiguous.) Mirrors Rust
/// `parse_shortcut` — note it does NOT do the macOS `Ctrl`→Command folding that
/// the menu-renderer ``parseShortcut`` above performs; the resolver stays in the
/// framework-neutral vocabulary for cross-language byte parity.
public func parseShortcutChord(_ s: String) -> KeyChord? {
    if s.isEmpty { return nil }
    // Split on "+" keeping empty subsequences so a trailing-key like "\\" or a
    // literal "+" key would survive; the bundle has no "+"-as-key entry.
    let tokens = s.components(separatedBy: "+")
    guard let keyTok = tokens.last else { return nil }
    let modToks = tokens.dropLast()
    var ctrl = false, shift = false, alt = false, meta = false
    for m in modToks {
        switch m.lowercased() {
        case "ctrl", "control": ctrl = true
        case "shift": shift = true
        case "alt", "option": alt = true
        case "meta", "cmd", "command", "super": meta = true
        // Unknown modifier token: ignore (keeps parsing total).
        default: break
        }
    }
    return KeyChord(key: keyTok, ctrl: ctrl, shift: shift, alt: alt, meta: meta)
}

/// Resolve a chord against the compiled bundle `shortcuts` table. Returns the
/// first entry whose parsed chord equals `chord`, or nil if unmapped / the
/// bundle is missing. Mirrors Rust `resolve_key`.
public func resolveKeyChord(_ chord: KeyChord) -> ResolvedCommand? {
    guard let ws = WorkspaceData.load(),
          let shortcuts = ws.data["shortcuts"] as? [Any] else { return nil }
    return resolveKeyIn(chord, shortcuts: shortcuts)
}

/// Resolve against an explicit `shortcuts` array (the testable core, so the
/// corpus can resolve every case against one loaded bundle). Returns the first
/// entry whose parsed chord equals `chord`, or nil if unmapped. Mirrors Rust
/// `resolve_key_in`.
public func resolveKeyIn(_ chord: KeyChord, shortcuts: [Any]) -> ResolvedCommand? {
    for entry in shortcuts {
        guard let obj = entry as? [String: Any],
              let keyStr = obj["key"] as? String,
              let parsed = parseShortcutChord(keyStr) else { continue }
        if parsed == chord {
            let action = (obj["action"] as? String) ?? ""
            var params: [String: ShortcutParam] = [:]
            if let p = obj["params"] as? [String: Any] {
                for (k, v) in p {
                    if let s = v as? String {
                        params[k] = .string(s)
                    } else if let b = jsonBool(v) {
                        params[k] = .bool(b)
                    } else if let n = v as? NSNumber, jsonNumber(n) != nil {
                        params[k] = .number(n)
                    }
                }
            }
            return ResolvedCommand(action: action, params: params)
        }
    }
    return nil
}

/// The COMMAND chord (`Ctrl+...`) the bundle binds to `action`, or nil:
/// ``resolveKeyChord(_:)`` read the other way. An unmodified key is
/// never one: a tool letter chosen from a menu must not type itself (row 532).
/// Mirrors Rust `command_chord`.
func commandChord(_ action: String) -> KeyChord? {
    guard let shortcuts = WorkspaceData.load()?.data["shortcuts"] as? [Any] else { return nil }
    for case let e as [String: Any] in shortcuts where e["action"] as? String == action {
        if let k = e["key"] as? String, let c = parseShortcutChord(k), c.ctrl { return c }
    }
    return nil
}

/// Every `keyboard:` row under `node`, at any depth, in document order: the
/// panel's own (artboards.yaml) and any element's (layers.yaml puts its rows on
/// the tree_view). Mirrors Rust `panel_keyboard_rows`.
private func panelKeyboardRows(_ node: Any) -> [Any] {
    var out: [Any] = []
    if let m = node as? [String: Any] {
        if let rows = m["keyboard"] as? [Any] { out.append(contentsOf: rows) }
        for (k, v) in m where k != "keyboard" { out.append(contentsOf: panelKeyboardRows(v)) }
    } else if let a = node as? [Any] {
        for v in a { out.append(contentsOf: panelKeyboardRows(v)) }
    }
    return out
}

/// Whether a panel has a row for this chord, enabled or not: while the panel
/// has the keys, such a chord is its own. Mirrors Rust `panel_binds`.
func panelBinds(_ panel: Any, chord: KeyChord) -> Bool {
    panelKeyboardRows(panel).contains {
        (($0 as? [String: Any])?["key"] as? String).flatMap(parseShortcutChord) == chord
    }
}

/// Resolve a chord on a focused panel (`test_fixtures/panel_keys/`, STATUS-jas
/// item 8 class L step 2). The first of the panel's `keyboard:` rows whose key
/// parses to `chord` and whose `enabled_when` (if any) holds in `context` wins;
/// its action may be a `{{...}}` template, and its string params are
/// expressions, with a `dispatch` effect's bare-identifier rule (a null is kept
/// as NSNull). nil when no row matches. Mirrors Rust `resolve_panel_key`.
public func resolvePanelKey(_ panel: Any, chord: KeyChord,
                            context: [String: Any]) -> (action: String, params: [String: Any])? {
    for entry in panelKeyboardRows(panel) {
        guard let row = entry as? [String: Any],
              let keyStr = row["key"] as? String,
              parseShortcutChord(keyStr) == chord else { continue }
        if let cond = row["enabled_when"] as? String, !cond.isEmpty,
           !evaluate(cond, context: context).toBool() { continue }
        guard let raw = row["action"] as? String, !raw.isEmpty else { continue }
        let action = raw.contains("{{") ? evaluateText(raw, context: context) : raw
        var params: [String: Any] = [:]
        for (k, v) in (row["params"] as? [String: Any]) ?? [:] {
            guard let expr = v as? String else { params[k] = v; continue }
            if let any = storedValue(evaluate(expr, context: context)) {
                params[k] = any
            } else {
                params[k] = isBareIdentifier(expr) ? expr : NSNull()
            }
        }
        return (action, params)
    }
    return nil
}

/// A parsed keyboard shortcut: the key character plus SwiftUI modifiers.
public struct ParsedShortcut: Equatable {
    public let key: Character
    public let modifiers: EventModifiers
}

/// Parse a bundle shortcut string (e.g. `"Ctrl+Shift+S"`, `"Ctrl+="`,
/// `"Ctrl+0"`) into a SwiftUI key + modifier set. Returns nil for an empty
/// or unparseable shortcut (the renderer then emits no `.keyboardShortcut`).
///
/// Modifier spellings match the bundle's: `Ctrl` → `.command` (macOS maps the
/// platform-neutral "Ctrl" accelerator to Command), `Alt` → `.option`,
/// `Shift` → `.shift`. The final token is the key: a single letter, a digit,
/// `=`, `-`, or the literal `Delete`.
public func parseShortcut(_ shortcut: String) -> ParsedShortcut? {
    let trimmed = shortcut.trimmingCharacters(in: .whitespaces)
    guard !trimmed.isEmpty else { return nil }
    let parts = trimmed.split(separator: "+").map { String($0) }
    guard let last = parts.last else { return nil }
    var modifiers: EventModifiers = []
    for token in parts.dropLast() {
        switch token {
        case "Ctrl", "Cmd", "Command": modifiers.insert(.command)
        case "Alt", "Option": modifiers.insert(.option)
        case "Shift": modifiers.insert(.shift)
        default: break
        }
    }
    let key: Character
    switch last {
    case "Delete": key = KeyEquivalent.delete.character
    default:
        guard let first = last.first, last.count == 1 else { return nil }
        // Letter keys use their lowercase form; digits / `=` / `-` pass
        // through unchanged.
        key = Character(first.lowercased())
    }
    return ParsedShortcut(key: key, modifiers: modifiers)
}

/// What one key press does, decided in ONE place: the engine's key order
/// (Rust `workspace::resolve_key::route_key`, which `jas_key_event` runs) and
/// the level-1 input-script runner's (docs/TESTING.md section 6). Callers carry
/// out the decision on their own model.
public enum KeyRoute: Equatable {
    /// The action `delete_selection` (an unclaimed Delete or Backspace).
    case deleteSelection
    /// A caret key no tool takes that `shortcuts.yaml` binds: this ACTION (the
    /// arrows' `nudge_selection`).
    case action(ResolvedCommand)
    /// The active tool's `onKeyEvent`, with this named key.
    case toolKey(String)
    case undo
    case redo
    /// Switch to this tool id (a `select_tool` shortcut, unmodified).
    case selectTool(String)
    /// Nothing handles it.
    case unhandled
    /// Not a key token the engine takes: a named key or one character.
    case badKey
}

/// Mirrors Rust `route_key`. `name` is `Escape`, `Enter`, `Delete`,
/// `Backspace` or one character; `toolTakes(key)` says whether the active tool
/// captures the keyboard or claims that key. `mods.ctrl` is the command chord.
public func routeKey(_ name: String, _ mods: KeyMods, toolTakes: (String) -> Bool) -> KeyRoute {
    switch name {
    case "Delete", "Backspace":
        // An unclaimed Delete or Backspace is `delete_selection`, unless the
        // tool is editing text or claims the key (the Artboard tool's Delete).
        return toolTakes(name) ? .toolKey(name) : .deleteSelection
    case "Escape", "Enter":
        return .toolKey(name)
    // The caret keys: a tool editing text takes them (the Type tool moves its
    // caret); otherwise a key shortcuts.yaml binds runs its action (an arrow,
    // or Shift with one, is `nudge_selection`) and the rest are unhandled.
    case "ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", "Home", "End", "Tab":
        if toolTakes(name) { return .toolKey(name) }
        let chord = KeyChord(key: name, ctrl: mods.ctrl, shift: mods.shift, alt: mods.alt, meta: false)
        guard let cmd = resolveKeyChord(chord) else { return .unhandled }
        return .action(cmd)
    default:
        break
    }
    guard name.count == 1 else { return .badKey }
    // While a tool captures the keyboard (text being typed) every character and
    // command chord goes to it first, except Ctrl+V: the clipboard route brings
    // that one its text. Rust `route_key`.
    if !(mods.ctrl && name.lowercased() == "v"), toolTakes(name) { return .toolKey(name) }
    let chord = KeyChord(key: name, ctrl: mods.ctrl, shift: mods.shift, alt: mods.alt, meta: false)
    guard let cmd = resolveKeyChord(chord) else { return .unhandled }
    // A COMMAND chord acts only where the core can do the action itself.
    if mods.ctrl {
        switch cmd.action {
        case "undo": return .undo
        case "redo": return .redo
        default: return .unhandled
        }
    }
    guard cmd.action == "select_tool", let tool = cmd.params["tool"]?.string else { return .unhandled }
    return .selectTool(tool)
}
