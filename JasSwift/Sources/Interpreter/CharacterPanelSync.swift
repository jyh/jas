/// Selection → Character panel mirror.
///
/// When a Text / TextPath element is selected, the Character panel's
/// controls should reflect *that element's* attributes rather than
/// stale panel-local state. This file exposes the inverse of
/// `applyCharacterPanelToSelection`: pull the selection's character
/// attributes into the `character_panel` scope dict so the YAML
/// widgets bound to `panel.font_family` / `panel.all_caps` / etc
/// display the current element.
///
/// Mirrors the `build_live_panel_overrides` block in the Rust dock
/// panel. Called from `DockPanelView.buildPanelCtx`.

import Foundation

// MARK: - The field-scoped apply law

/// Which of the CASE group's two toggles the user committed.
public enum CaseField { case allCaps, smallCaps }

/// Which of the DECORATION group's two toggles the user committed.
public enum DecorationField { case underline, strikethrough }

/// Which of the BASELINE_SHIFT group's three fields the user committed.
/// `.number` is the numeric Baseline Shift input.
public enum BaselineField { case number, superscript, subscript_ }

/// The group identity without the committed field — the spelling used where
/// only "which group is this" matters (the attribute-key table, the
/// tspan-representability test).
public enum CharacterGroupKind {
    case fontFamily, style, fontSize, leading, kerning, tracking
    case verticalScale, horizontalScale, baselineShift, rotation
    case textCase, decoration, language, aaMode, noBreak
}

/// The character attributes ONE Character-panel field owns.
///
/// A panel edit must write only the group it touched and preserve every
/// other attribute from the element (see `applyCharacterPanelToSelection`).
/// Fields that move together stay in one group, and only where that is
/// forced:
///
/// - `.style` is one dropdown naming a `font_weight` + `font_style` PAIR;
///   there is no control that moves the weight without the style.
/// - `.textCase` is the All Caps / Small Caps pair, whose mutual exclusion
///   can only be expressed by writing `text_transform` and `font_variant`
///   together — turning All Caps ON must clear a small-caps variant.
/// - `.decoration` is the Underline / Strikethrough pair feeding ONE CSS
///   token list, which cannot be written a token at a time.
///
/// The three groups fed by MORE THAN ONE panel field carry which field the
/// user committed, because that is what decides where the OTHER fields of
/// the group are read from: the committed one comes from panel state, its
/// siblings from THE ELEMENT (see `characterWithGroup`). The remaining
/// twelve groups have one field each, so there is nothing to tag.
///
/// The two glyph scales are deliberately SEPARATE groups (as the Stroke
/// law's two arrowhead scales are), and `.fontSize` owns only the size —
/// never the leading, because Auto leading is an ABSENT `line-height` and
/// preserving it keeps Auto alive across a size change.
///
/// Mirrors the reference `CHARACTER_EDIT_GROUPS` + `MULTI_FIELD_GROUPS`
/// (`workspace_interpreter/character_law.py`), which states the table, and
/// the Rust `CharacterEditGroup`.
public enum CharacterEditGroup: Equatable {
    case fontFamily
    case style
    case fontSize
    case leading
    case kerning
    case tracking
    case verticalScale
    case horizontalScale
    case baselineShift(BaselineField)
    case rotation
    case textCase(CaseField)
    case decoration(DecorationField)
    case language
    case aaMode
    /// No Break. A text has no such attribute: only its pieces hold it.
    case noBreak

    /// Map a Character-panel field key to the group it owns. `nil` means the
    /// key owns no element attribute, so editing it writes nothing to the
    /// selection.
    ///
    /// Unlike the Stroke panel there is no flat-global spelling to
    /// normalize: every Character control binds `panel.<field>` only
    /// (`workspace/panels/character.yaml`).
    public static func fromField(_ key: String) -> CharacterEditGroup? {
        switch key {
        case "font_family": return .fontFamily
        case "style_name": return .style
        case "font_size": return .fontSize
        case "leading": return .leading
        case "kerning": return .kerning
        case "tracking": return .tracking
        case "vertical_scale": return .verticalScale
        case "horizontal_scale": return .horizontalScale
        // Three fields, one attribute: the two the user did NOT commit are
        // read from the element, and the committed one wins any conflict.
        case "baseline_shift": return .baselineShift(.number)
        case "superscript": return .baselineShift(.superscript)
        case "subscript": return .baselineShift(.subscript_)
        case "character_rotation": return .rotation
        case "all_caps": return .textCase(.allCaps)
        case "small_caps": return .textCase(.smallCaps)
        case "underline": return .decoration(.underline)
        case "strikethrough": return .decoration(.strikethrough)
        case "language": return .language
        case "anti_aliasing": return .aaMode
        case "no_break": return .noBreak
        // The seven snap_* flags and the section-visibility flags are
        // UI-only state: toggling one must not push an undo step that
        // changes nothing.
        default: return nil
        }
    }

    /// This group without its committed field.
    public var kind: CharacterGroupKind {
        switch self {
        case .fontFamily: return .fontFamily
        case .style: return .style
        case .fontSize: return .fontSize
        case .leading: return .leading
        case .kerning: return .kerning
        case .tracking: return .tracking
        case .verticalScale: return .verticalScale
        case .horizontalScale: return .horizontalScale
        case .baselineShift: return .baselineShift
        case .rotation: return .rotation
        case .textCase: return .textCase
        case .decoration: return .decoration
        case .language: return .language
        case .aaMode: return .aaMode
        case .noBreak: return .noBreak
        }
    }
}

/// The character attributes a Character-panel edit can reach, lifted out of
/// a Text / TextPath element as a flat record. The two element types carry
/// the same sixteen fields; this is the shared shape the field-scoped law
/// operates on, so `characterWithGroup` can be a pure function the
/// conformance corpus drives directly. Names are the element's own (SVG /
/// CSS) names, not panel field names.
public struct CharacterAttrs: Equatable {
    public var fontFamily: String
    public var fontSize: Double
    public var fontWeight: String
    public var fontStyle: String
    public var textDecoration: String
    public var textTransform: String
    public var fontVariant: String
    public var baselineShift: String
    public var lineHeight: String
    public var letterSpacing: String
    public var xmlLang: String
    public var aaMode: String
    public var rotate: String
    public var horizontalScale: String
    public var verticalScale: String
    public var kerning: String
    /// Whether every piece with letters has No Break; the element itself has
    /// no such attribute.
    public var noBreak: Bool

    public init(fontFamily: String, fontSize: Double, fontWeight: String,
                fontStyle: String, textDecoration: String,
                textTransform: String, fontVariant: String,
                baselineShift: String, lineHeight: String,
                letterSpacing: String, xmlLang: String, aaMode: String,
                rotate: String, horizontalScale: String,
                verticalScale: String, kerning: String, noBreak: Bool = false) {
        self.fontFamily = fontFamily; self.fontSize = fontSize
        self.fontWeight = fontWeight; self.fontStyle = fontStyle
        self.textDecoration = textDecoration
        self.textTransform = textTransform; self.fontVariant = fontVariant
        self.baselineShift = baselineShift; self.lineHeight = lineHeight
        self.letterSpacing = letterSpacing; self.xmlLang = xmlLang
        self.aaMode = aaMode; self.rotate = rotate
        self.horizontalScale = horizontalScale
        self.verticalScale = verticalScale; self.kerning = kerning
        self.noBreak = noBreak
    }

    /// The attributes of a text about which the panel says nothing.
    static let plain = CharacterAttrs(
        fontFamily: "sans-serif", fontSize: 12, fontWeight: "normal", fontStyle: "normal",
        textDecoration: "", textTransform: "", fontVariant: "", baselineShift: "", lineHeight: "",
        letterSpacing: "", xmlLang: "", aaMode: "", rotate: "", horizontalScale: "",
        verticalScale: "", kerning: "")

    /// The character attributes of a Text / TextPath element, or `nil` for
    /// any other element kind.
    public init?(element: Element) {
        switch element {
        case .text(let t):
            self.init(fontFamily: t.fontFamily, fontSize: t.fontSize,
                      fontWeight: t.fontWeight, fontStyle: t.fontStyle,
                      textDecoration: t.textDecoration,
                      textTransform: t.textTransform,
                      fontVariant: t.fontVariant,
                      baselineShift: t.baselineShift, lineHeight: t.lineHeight,
                      letterSpacing: t.letterSpacing, xmlLang: t.xmlLang,
                      aaMode: t.aaMode, rotate: t.rotate,
                      horizontalScale: t.horizontalScale,
                      verticalScale: t.verticalScale, kerning: t.kerning,
                      noBreak: everyLetterHeld(t.tspans))
        case .textPath(let tp):
            self.init(fontFamily: tp.fontFamily, fontSize: tp.fontSize,
                      fontWeight: tp.fontWeight, fontStyle: tp.fontStyle,
                      textDecoration: tp.textDecoration,
                      textTransform: tp.textTransform,
                      fontVariant: tp.fontVariant,
                      baselineShift: tp.baselineShift,
                      lineHeight: tp.lineHeight,
                      letterSpacing: tp.letterSpacing, xmlLang: tp.xmlLang,
                      aaMode: tp.aaMode, rotate: tp.rotate,
                      horizontalScale: tp.horizontalScale,
                      verticalScale: tp.verticalScale, kerning: tp.kerning,
                      noBreak: everyLetterHeld(tp.tspans))
        default:
            return nil
        }
    }

    /// The attribute dict `Controller.setSelectionTextAttributes` consumes.
    /// Every attribute of an element is present (No Break is none), so the caller decides scope by choosing WHICH
    /// attributes to hand over — see `characterAttrsForGroup`.
    public var asAttrDict: [String: Any] {
        [
            "font_family": fontFamily,
            "font_size": NSNumber(value: fontSize),
            "font_weight": fontWeight,
            "font_style": fontStyle,
            "text_decoration": textDecoration,
            "text_transform": textTransform,
            "font_variant": fontVariant,
            "baseline_shift": baselineShift,
            "line_height": lineHeight,
            "letter_spacing": letterSpacing,
            "xml_lang": xmlLang,
            "aa_mode": aaMode,
            "rotate": rotate,
            "horizontal_scale": horizontalScale,
            "vertical_scale": verticalScale,
            "kerning": kerning,
        ]
    }
}

/// Whether all letters have No Break: what a whole text shows of it.
func everyLetterHeld(_ pieces: [Tspan]) -> Bool {
    let letters = pieces.filter { !$0.content.isEmpty }
    return !letters.isEmpty && letters.allSatisfy { $0.jasNoBreak == true }
}

/// The element attribute keys each group writes. Used to narrow a full
/// attribute dict down to the edited group, and stated here (not inferred)
/// so it can be checked against the reference's `CHARACTER_GROUP_ATTRS`.
public func characterGroupAttrKeys(_ group: CharacterEditGroup) -> [String] {
    switch group.kind {
    case .fontFamily: return ["font_family"]
    case .style: return ["font_weight", "font_style"]
    case .fontSize: return ["font_size"]
    case .leading: return ["line_height"]
    case .kerning: return ["kerning"]
    case .tracking: return ["letter_spacing"]
    case .verticalScale: return ["vertical_scale"]
    case .horizontalScale: return ["horizontal_scale"]
    case .baselineShift: return ["baseline_shift"]
    case .rotation: return ["rotate"]
    case .textCase: return ["text_transform", "font_variant"]
    case .decoration: return ["text_decoration"]
    case .language: return ["xml_lang"]
    case .aaMode: return ["aa_mode"]
    case .noBreak: return ["no_break"]
    }
}

/// One Character-panel field, PANEL scope only — every Character control
/// binds `panel.<field>`, so there is no global fallback to resolve.
/// Returns `nil` when the field is absent, which sends the law to the panel
/// default the workspace declares.
func characterPanelField(_ store: StateStore, _ field: String) -> Any? {
    guard let v = store.getPanel("character_panel_content", field),
          !(v is NSNull) else { return nil }
    return v
}

/// The panel defaults `workspace/panels/character.yaml` declares — the value
/// the law reads when a field is absent from panel state. Stated here rather
/// than as scattered `?? 12.0` literals so the fallbacks can be checked
/// against the workspace bundle and against the reference's
/// `CHARACTER_PANEL_FIELDS`.
public let characterPanelDefaults: [String: Any] = [
    "font_family": "sans-serif", "style_name": "Regular",
    "font_size": 12.0, "kerning": "Auto", "tracking": 0.0,
    "vertical_scale": 100.0, "horizontal_scale": 100.0,
    "baseline_shift": 0.0, "character_rotation": 0.0,
    "all_caps": false, "small_caps": false,
    "superscript": false, "subscript": false,
    "underline": false, "strikethrough": false,
    "language": "en", "anti_aliasing": "Sharp", "no_break": false,
    // `leading` is deliberately absent: no committed leading means the
    // LEADING group takes the element's own Auto value.
]

private func charStr(_ store: StateStore, _ field: String) -> String {
    if let s = characterPanelField(store, field) as? String { return s }
    return (characterPanelDefaults[field] as? String) ?? ""
}

/// The Kerning entry as text. The control is a number_input and commits a
/// NUMBER; the reference stringifies the field before reading it
/// (`character_law.py`, `kerning_attr(str(...))`), so 50 and "50" are one
/// entry. `charStr` alone dropped every number to the "Auto" default.
private func charKerning(_ store: StateStore) -> String {
    let raw = characterPanelField(store, "kerning")
    if let i = jsonInt(raw) { return String(i) }
    if let d = jsonNumber(raw) { return String(d) }
    return charStr(store, "kerning")
}

private func charNum(_ store: StateStore, _ field: String) -> Double {
    if let d = jsonNumber(characterPanelField(store, field)) { return d }
    return jsonNumber(characterPanelDefaults[field]) ?? 0.0
}

private func charFlag(_ store: StateStore, _ field: String) -> Bool {
    if let b = jsonBool(characterPanelField(store, field)) { return b }
    return jsonBool(characterPanelDefaults[field]) ?? false
}

/// The element's `kerning` attribute for a Kerning combo entry. Named modes
/// pass through verbatim; a numeric entry is 1/1000 em and serialises to
/// `"{N}em"`. Empty / `"0"` / `"Auto"` all round-trip to an empty attribute,
/// since Auto is the element default. Mirrors the Rust `kerning_attr`.
public func kerningAttr(_ raw: String) -> String {
    let val = raw.trimmingCharacters(in: .whitespaces)
    switch val {
    case "", "0", "Auto": return ""
    case "Optical", "Metrics": return val
    default:
        guard let n = Double(val) else { return "" }
        if n == 0.0 { return "" }
        let em = fmtNum(n / 1000.0)
        return em == "0" ? "" : em + "em"
    }
}

/// `(all_caps, small_caps)` implied by an element's `text-transform` /
/// `font-variant`. The element side of the CASE group's sibling rule; also
/// what the panel display mirror reads. Mirrors the reference `case_flags`.
public func caseFlags(textTransform: String, fontVariant: String) -> (Bool, Bool) {
    (textTransform == "uppercase", fontVariant == "small-caps")
}

/// `(superscript, subscript, numeric_pt)` implied by an element's
/// `baseline-shift`. The three are mutually exclusive on the element: a
/// `super` / `sub` keyword carries no number and a number carries neither
/// keyword. Mirrors the reference `baseline_shift_state`.
public func baselineShiftState(_ bs: String) -> (Bool, Bool, Double) {
    switch bs.trimmingCharacters(in: .whitespaces) {
    case "super": return (true, false, 0.0)
    case "sub": return (false, true, 0.0)
    case let other: return (false, false, parsePt(other) ?? 0.0)
    }
}

/// `base` with `group`'s attributes overwritten from the Character panel
/// state and every other attribute left exactly as it was.
///
/// Only the COMMITTED field is read from the store. Everything else comes
/// from `base`:
///
/// - every attribute outside the group, trivially — that is field scoping;
/// - the SIBLING fields of the three multi-field groups (`.textCase`,
///   `.decoration`, `.baselineShift`), read back out of `base`'s own
///   attributes. Panel state is NOT a picture of the selection, so reading a
///   sibling from it destroys the element's attribute: with
///   `text-decoration: line-through` on the element and the panel's
///   strikethrough flag at its `false` default, an Underline click writes a
///   bare `underline`. Where the committed field conflicts with an
///   element-read sibling the COMMITTED field wins — it is what the user just
///   chose. Before CHARPANEL's repair this port made the ELEMENT win, because
///   its panel VIEW pushed a live selection mirror into panel state on every
///   commit; that push is gone and the rule is in the law;
/// - and the values a derivation needs from the element — notably the
///   `.leading` group's Auto test, which compares the panel's leading against
///   the ELEMENT's `fontSize * 1.2` rather than the panel's font size. The
///   whole-rebuild law used the panel's, which was harmless only because it
///   rewrote the size in the same breath; under the field-scoped law a
///   leading edit must not consult a font-size field the user did not touch.
///
/// Mirrors the Rust `character_with_group` and the reference
/// `character_with_field`, whose `field` parameter is this port's tagged
/// `group`.
public func characterWithGroup(
    _ base: CharacterAttrs, store: StateStore, group: CharacterEditGroup
) -> CharacterAttrs {
    var c = base
    switch group {
    case .fontFamily:
        c.fontFamily = charStr(store, "font_family")
    case .style:
        // Unknown style names leave BOTH halves of the pair alone rather
        // than guessing one.
        if let (fw, fst) = parseStyleName(charStr(store, "style_name")) {
            c.fontWeight = fw
            c.fontStyle = fst
        }
    case .fontSize:
        c.fontSize = charNum(store, "font_size")
    case .leading:
        // Auto (an ABSENT line-height) is 120% of the ELEMENT's font size.
        let auto = c.fontSize * 1.2
        if let leading = characterPanelField(store, "leading").flatMap(asDoubleValue),
           abs(leading - auto) > 1e-6 {
            c.lineHeight = fmtNum(leading) + "pt"
        } else {
            c.lineHeight = ""
        }
    case .kerning:
        c.kerning = kerningAttr(charKerning(store))
    case .tracking:
        let tracking = charNum(store, "tracking")
        if tracking == 0.0 {
            c.letterSpacing = ""
        } else {
            let em = fmtNum(tracking / 1000.0)
            c.letterSpacing = em == "0" ? "" : em + "em"
        }
    case .verticalScale:
        let v = charNum(store, "vertical_scale")
        c.verticalScale = v == 100.0 ? "" : fmtNum(v)
    case .horizontalScale:
        let h = charNum(store, "horizontal_scale")
        c.horizontalScale = h == 100.0 ? "" : fmtNum(h)
    case .baselineShift(let field):
        // THREE fields, one attribute: the two the user did not commit come
        // from the element, so a toggle turned OFF falls back to the element's
        // other keyword or its own numeric shift instead of wiping the
        // attribute with the panel's 0.
        let origBs = c.baselineShift
        let foreignBs = !isKnownBaselineShift(origBs)
        var (sup, sub, num) = baselineShiftState(origBs)
        switch field {
        case .superscript:
            sup = charFlag(store, "superscript")
            if sup { sub = false }
        case .subscript_:
            sub = charFlag(store, "subscript")
            if sub { sup = false }
        case .number:
            num = charNum(store, "baseline_shift")
            // An explicit shift replaces super / sub; a committed 0 does not,
            // because 0 is what the input displays while super / sub is set.
            if num != 0.0 { sup = false; sub = false }
        }
        if sup {
            c.baselineShift = "super"
        } else if sub {
            c.baselineShift = "sub"
        } else if num != 0.0 {
            c.baselineShift = fmtNum(num) + "pt"
        } else if foreignBs {
            c.baselineShift = origBs
        } else {
            c.baselineShift = ""
        }
    case .rotation:
        let rot = charNum(store, "character_rotation")
        c.rotate = rot == 0.0 ? "" : fmtNum(rot)
    case .textCase(let field):
        // The sibling toggle comes from the element, so turning one off cannot
        // clear the other's attribute; the committed toggle turned ON still
        // wins the exclusion.
        let origTt = c.textTransform
        let origFv = c.fontVariant
        var (allCaps, smallCaps) = caseFlags(textTransform: origTt,
                                             fontVariant: origFv)
        switch field {
        case .allCaps:
            allCaps = charFlag(store, "all_caps")
        case .smallCaps:
            smallCaps = charFlag(store, "small_caps")
            if smallCaps { allCaps = false }
        }
        if allCaps {
            c.textTransform = "uppercase"
        } else if origTt == "uppercase" {
            c.textTransform = ""
        }
        if smallCaps && !allCaps {
            c.fontVariant = "small-caps"
        } else if origFv == "small-caps" {
            c.fontVariant = ""
        }
    case .decoration(let field):
        // One token list, two fields: the token the user did not commit is
        // read off the element, and foreign tokens (e.g. overline) stay in order.
        let origTd = c.textDecoration
        var (underline, strikethrough) = decorationFlags(origTd)
        switch field {
        case .underline: underline = charFlag(store, "underline")
        case .strikethrough: strikethrough = charFlag(store, "strikethrough")
        }
        c.textDecoration = textDecorationWithFlags(
            existing: origTd, underline: underline, strikethrough: strikethrough)
    case .language:
        c.xmlLang = charStr(store, "language")
    case .aaMode:
        let aa = charStr(store, "anti_aliasing")
        c.aaMode = (aa == "Sharp" || aa.isEmpty) ? "" : aa
    case .noBreak:
        c.noBreak = charFlag(store, "no_break")
    }
    return c
}

/// The attribute dict a `group` edit hands to
/// `Controller.setSelectionTextAttributes`: the group's keys only, so every
/// other attribute of the element is left untouched.
public func characterAttrsForGroup(
    _ base: CharacterAttrs, store: StateStore, group: CharacterEditGroup
) -> [String: Any] {
    let full = characterWithGroup(base, store: store, group: group).asAttrDict
    var out: [String: Any] = [:]
    for key in characterGroupAttrKeys(group) {
        out[key] = full[key]
    }
    return out
}

// MARK: - The law on a part of a text: a range, and the letter typed next
//
// The reference states it (`character_law.py`): a piece is asked by the law of
// a whole text, with its own settings laid over the text's for the base. So
// each piece supplies its own siblings. Twins: Rust `attrs_over`,
// `press_on_piece`, `piece_a_letter_joins`.

/// The settings a piece is drawn with: its own, and the text's where it has
/// none.
func attrsOver(_ base: CharacterAttrs, _ t: Tspan) -> CharacterAttrs {
    var a = base
    func word(_ n: Double, _ unit: String) -> String {
        let s = fmtNum(n)
        return s == "0" ? "" : s + unit
    }
    if let v = t.fontFamily { a.fontFamily = v }
    if let v = t.fontSize { a.fontSize = v }
    if let v = t.fontWeight { a.fontWeight = v }
    if let v = t.fontStyle { a.fontStyle = v }
    if let v = t.textDecoration { a.textDecoration = v.joined(separator: " ") }
    if let v = t.textTransform { a.textTransform = v }
    if let v = t.fontVariant { a.fontVariant = v }
    switch t.jasScript {
    case let script? where script == "super" || script == "sub": a.baselineShift = script
    case "none": a.baselineShift = word(t.baselineShift ?? 0, "pt")
    default: if let v = t.baselineShift { a.baselineShift = word(v, "pt") }
    }
    func percent(_ n: Double) -> String {
        let s = fmtNum(n)
        return s == "100" ? "" : s
    }
    if let v = t.horizontalScale { a.horizontalScale = percent(v) }
    if let v = t.verticalScale { a.verticalScale = percent(v) }
    if let v = t.jasKerningMode { a.kerning = v }
    if let v = t.lineHeight { a.lineHeight = fmtNum(v) + "pt" }
    if let v = t.letterSpacing { a.letterSpacing = word(v, "em") }
    if let v = t.rotate { a.rotate = word(v, "") }
    if let v = t.xmlLang { a.xmlLang = v }
    if let v = t.jasAaMode { a.aaMode = v }
    if let v = t.jasNoBreak { a.noBreak = v }
    return a
}

/// Write on `t` what a press of `group` gives a piece drawn with `drawn`.
/// Nothing of another group is touched, and a setting equal to the text's is
/// written too: `identityOmitTspan` takes it out where the text is known.
///
/// A shift the panel can not read stays as it is. Any other says both where the
/// piece stands by itself and its number, so that what waits at a caret has the
/// last word over the piece the letter joins.
func pressOnPiece(_ t: inout Tspan, drawn: CharacterAttrs, store: StateStore,
                  group: CharacterEditGroup) {
    let a = characterWithGroup(drawn, store: store, group: group)
    switch group {
    case .fontFamily: t.fontFamily = a.fontFamily
    case .style:
        t.fontWeight = a.fontWeight
        t.fontStyle = a.fontStyle
    case .fontSize: t.fontSize = a.fontSize
    case .leading: t.lineHeight = parsePt(a.lineHeight) ?? a.fontSize * 1.2
    case .tracking: t.letterSpacing = (parseEmAsThousandths(a.letterSpacing) ?? 0) / 1000
    case .baselineShift:
        switch a.baselineShift {
        case "super", "sub": (t.jasScript, t.baselineShift) = (a.baselineShift, 0)
        case let word: if let n = word.isEmpty ? 0 : parsePt(word) { (t.jasScript, t.baselineShift) = ("none", n) }
        }
    case .rotation: t.rotate = Double(a.rotate) ?? 0
    case .textCase:
        t.textTransform = a.textTransform
        t.fontVariant = a.fontVariant
    case .decoration:
        t.textDecoration = a.textDecoration.split(whereSeparator: { $0.isWhitespace }).map(String.init)
    case .language: t.xmlLang = a.xmlLang
    case .aaMode: t.jasAaMode = a.aaMode
    case .noBreak: t.jasNoBreak = a.noBreak
    case .kerning: t.jasKerningMode = a.kerning
    case .verticalScale: t.verticalScale = Double(a.verticalScale) ?? 100
    case .horizontalScale: t.horizontalScale = Double(a.horizontalScale) ?? 100
    }
}

/// Reset Panel on a piece: every value the panel can write on it, plain. As
/// after a press, `identityOmitTspan` takes out what is the text's.
func makePlainPiece(_ t: inout Tspan) {
    t.fontFamily = "sans-serif"
    t.fontSize = 12
    t.fontWeight = "normal"
    t.fontStyle = "normal"
    t.textDecoration = []
    t.textTransform = ""
    t.fontVariant = ""
    t.baselineShift = 0
    t.lineHeight = 12 * 1.2
    t.letterSpacing = 0
    t.rotate = 0
    t.xmlLang = ""
    t.jasAaMode = ""
    t.jasNoBreak = false
    t.jasScript = "none"
    t.jasKerningMode = ""
    t.horizontalScale = 100
    t.verticalScale = 100
}

/// `pieces` without what the panel can write on a piece, equal ones joined.
func piecesWithoutCharacterSettings(_ pieces: [Tspan]) -> [Tspan] {
    mergeTspans(pieces.map { piece in
        var t = piece
        t.fontFamily = nil
        t.fontSize = nil
        t.fontWeight = nil
        t.fontStyle = nil
        t.textDecoration = nil
        t.textTransform = nil
        t.fontVariant = nil
        t.baselineShift = nil
        t.lineHeight = nil
        t.letterSpacing = nil
        t.rotate = nil
        t.xmlLang = nil
        t.jasAaMode = nil
        t.jasNoBreak = nil
        t.jasScript = nil
        t.jasKerningMode = nil
        t.horizontalScale = nil
        t.verticalScale = nil
        return t
    })
}

/// The piece a letter typed at `at` becomes part of, as
/// `reconcileTspanContent` decides it: between two, the one before the caret.
func pieceALetterJoins(_ pieces: [Tspan], _ at: Int) -> Tspan? {
    var at = at
    for t in pieces {
        let n = t.content.unicodeScalars.count
        if n == 0 && isParagraphMarker(t) { continue }
        if at <= n { return t }
        at -= n
    }
    return nil
}

/// `(font_weight, font_style)` for a Style dropdown entry, or `nil` for an
/// unrecognised name — which leaves BOTH attributes alone rather than
/// guessing one. Inverse of `formatStyleName`.
public func parseStyleName(_ name: String) -> (String, String)? {
    switch name.trimmingCharacters(in: .whitespaces) {
    case "Regular": return ("normal", "normal")
    case "Italic": return ("normal", "italic")
    case "Bold": return ("bold", "normal")
    case "Bold Italic", "Italic Bold": return ("bold", "italic")
    default: return nil
    }
}

/// The CSS `text-decoration` token list for the two toggles, alphabetical so
/// equality never depends on which toggle the user hit first.
public func textDecorationFromFlags(underline: Bool, strikethrough: Bool) -> String {
    var parts: [String] = []
    if strikethrough { parts.append("line-through") }
    if underline { parts.append("underline") }
    return parts.joined(separator: " ")
}

/// Update only `underline` and `line-through` in `existing`, keeping any
/// foreign tokens (e.g. `overline`) in their original order.
public func textDecorationWithFlags(
    existing: String, underline: Bool, strikethrough: Bool
) -> String {
    // A typed loop: the chain of `split`, `map` and `filter` was more than the
    // compiler's type checker takes in one expression.
    var parts: [String] = []
    for token in existing.split(whereSeparator: { $0.isWhitespace }) {
        let word = String(token)
        if word != "none" && word != "underline" && word != "line-through" { parts.append(word) }
    }
    if strikethrough { parts.append("line-through") }
    if underline { parts.append("underline") }
    return parts.joined(separator: " ")
}

/// Whether `bs` is empty or a form the Character panel can read back
/// (`baseline`, `super`, `sub`, or a pt/bare number).
public func isKnownBaselineShift(_ bs: String) -> Bool {
    let val = bs.trimmingCharacters(in: .whitespaces)
    if val.isEmpty || val == "baseline" || val == "super" || val == "sub" { return true }
    return parsePt(val) != nil
}

/// A stored panel value as a Double, whatever numeric box it arrived in.
private func asDoubleValue(_ v: Any) -> Double? {
    jsonNumber(v)
}

/// The Character panel's fields as shown (CHARACTER.md, Selection model): while
/// a text is being typed in, of the letters selected or of the letter typed
/// next; else what the selected texts share. `nil` with no text: the caller falls
/// back to the stored panel scope. An `NSNull` is a blank field. Rust
/// `shown_character_values`.
public func characterPanelLiveOverrides(model: Model) -> [String: Any]? {
    let doc = model.document
    guard let session = model.currentEditSession else {
        var out: [String: AnyHashable]?
        for es in doc.selection {
            guard let elem = doc.tryGetElement(es.path), let a = CharacterAttrs(element: elem) else { continue }
            out = out.map { sharedValues($0, shownValues(a)) } ?? shownValues(a)
        }
        return out?.mapValues(\.base)
    }
    guard pathIsValid(doc, session.path) else { return nil }
    let elem = doc.getElement(session.path)
    guard let base = CharacterAttrs(element: elem) else { return nil }
    let pieces: [Tspan]
    switch elem {
    case .text(let t): pieces = t.tspans
    case .textPath(let tp): pieces = tp.tspans
    default: return nil
    }
    let shown: [String: AnyHashable]
    if session.hasSelection {
        let (lo, hi) = session.selectionRange
        shown = shownOnLetters(base, pieces, lo, hi)
    } else {
        shown = shownAtCaret(base, pieces, session.insertion, waiting: session.pendingOverride)
    }
    return shown.mapValues(\.base)
}

/// What a new text is written in: the font, style and size that the panel shows
/// (TYPING.md, *A new text*), of a selected text or, where that is blank or none is
/// selected, the panel's own. Rust `NewTextLook`.
struct NewTextLook {
    let family: String, size: Double, weight: String, style: String

    init(_ model: Model) {
        let shown = characterPanelLiveOverrides(model: model) ?? [:], store = model.stateStore
        family = shown["font_family"] as? String ?? charStr(store, "font_family")
        size = jsonNumber(shown["font_size"]) ?? charNum(store, "font_size")
        (weight, style) = parseStyleName(shown["style_name"] as? String ?? charStr(store, "style_name")) ?? ("normal", "normal")
    }

    private var black: Fill { Fill(color: Color(r: 0, g: 0, b: 0)) }

    func text(x: Double, y: Double, width: Double, height: Double) -> Text {
        Text(x: x, y: y, content: "", fontFamily: family, fontSize: size, fontWeight: weight, fontStyle: style,
             width: width, height: height, fill: black)
    }

    func textPath(d: [PathCommand], startOffset: Double = 0) -> TextPath {
        TextPath(d: d, content: "", startOffset: startOffset, fontFamily: family, fontSize: size,
                 fontWeight: weight, fontStyle: style, fill: black)
    }
}

/// What the panel shows of the letters `lo..<hi`: a field what all of them
/// share, else `NSNull`; a button on only if every letter has it. Pieces are
/// compared as SHOWN, so a weight of 700 and a `bold` agree.
func shownOnLetters(_ base: CharacterAttrs, _ pieces: [Tspan], _ lo: Int, _ hi: Int) -> [String: AnyHashable] {
    var out: [String: AnyHashable]?
    var end = 0
    for t in pieces {
        let start = end
        end += t.content.unicodeScalars.count
        if max(lo, start) >= min(hi, end) { continue }
        let own = shownValues(attrsOver(base, t))
        out = out.map { sharedValues($0, own) } ?? own
    }
    return out ?? shownValues(base)
}

/// What two of them share: a field that differs is `NSNull`, and a button is off.
private func sharedValues(_ all: [String: AnyHashable], _ own: [String: AnyHashable]) -> [String: AnyHashable] {
    all.merging(own) { a, b in
        if a == b { return a }
        return b.base is Bool ? AnyHashable(false) : AnyHashable(NSNull())
    }
}

/// What the panel shows at a caret: what a letter typed there gets.
func shownAtCaret(_ base: CharacterAttrs, _ pieces: [Tspan], _ at: Int, waiting: Tspan?) -> [String: AnyHashable] {
    let lands = pieceALetterJoins(pieces, at).map { attrsOver(base, $0) } ?? base
    return shownValues(waiting.map { attrsOver(lands, $0) } ?? lands)
}

/// What the panel shows of letters drawn with `a`, in the panel's units: every
/// field that owns an attribute. The reference's `shown_values`.
func shownValues(_ a: CharacterAttrs) -> [String: AnyHashable] {
    let (underline, strikethrough) = decorationFlags(a.textDecoration)
    // Numeric baseline-shift: only expose when super/sub isn't set.
    let bshiftPt: Double = (a.baselineShift == "super" || a.baselineShift == "sub")
        ? 0.0
        : (parsePt(a.baselineShift) ?? 0.0)
    // Leading: empty = Auto (120% of font_size).
    let leadingPt = a.lineHeight.isEmpty
        ? a.fontSize * 1.2
        : (parsePt(a.lineHeight) ?? a.fontSize * 1.2)
    // Tracking: parse "Nem" → N*1000 (panel stores 1/1000 em).
    let tracking = a.letterSpacing.isEmpty
        ? 0.0
        : (parseEmAsThousandths(a.letterSpacing) ?? 0.0)
    // Kerning combo_box display: named modes pass through verbatim;
    // numeric "Nem" converts to a plain "{N*1000}" decimal string.
    // Empty element attribute → "Auto" (spec default).
    let kerningDisplay: String
    switch a.kerning {
    case "": kerningDisplay = "Auto"
    case "Auto", "Optical", "Metrics": kerningDisplay = a.kerning
    default:
        if let n = parseEmAsThousandths(a.kerning) {
            kerningDisplay = fmtNum(n)
        } else {
            kerningDisplay = a.kerning
        }
    }
    let styleName = formatStyleName(weight: a.fontWeight, style: a.fontStyle)
    // Anti-aliasing: empty element field → panel default "Sharp".
    let aaDisplay = a.aaMode.isEmpty ? "Sharp" : a.aaMode
    let rotation = Double(a.rotate) ?? 0.0
    let hScale = Double(a.horizontalScale) ?? 100.0
    let vScale = Double(a.verticalScale) ?? 100.0

    return [
        "font_family": a.fontFamily,
        "font_size": a.fontSize,
        "style_name": styleName,
        "underline": underline,
        "strikethrough": strikethrough,
        "all_caps": a.textTransform == "uppercase",
        "small_caps": a.fontVariant == "small-caps",
        "superscript": a.baselineShift == "super",
        "subscript": a.baselineShift == "sub",
        "baseline_shift": bshiftPt,
        "leading": leadingPt,
        "tracking": tracking,
        "character_rotation": rotation,
        "horizontal_scale": hScale,
        "vertical_scale": vScale,
        "kerning": kerningDisplay,
        "language": a.xmlLang,
        "anti_aliasing": aaDisplay,
        "no_break": a.noBreak,
    ]
}

/// Whether the first selected Text / TextPath element has an empty
/// line_height attribute (i.e. leading is in Auto mode = 120% of font
/// size). Returns false when no text is selected. Read by
/// `characterPanelPostWrite` below, which is what keeps the panel's Leading
/// field tracking a committed font size while Auto remains in effect.
public func characterElementHasAutoLeading(model: Model) -> Bool {
    guard let first = model.document.selection.first else { return false }
    switch model.document.getElement(first.path) {
    case .text(let t): return t.lineHeight.isEmpty
    case .textPath(let tp): return tp.lineHeight.isEmpty
    default: return false
    }
}

/// Post-write hook for Character-panel field commits. When the user commits
/// `font_size` and the selected element's `line-height` is empty (Auto), bump
/// the STORED `leading` to `font_size × 1.2`.
///
/// It is a DISPLAY concern, not part of the apply: the field-scoped law gives
/// `font_size` the size and nothing else, so the element's absent
/// `line-height` survives a size edit on its own and Auto re-derives against
/// the new size. What the hook protects is the panel's own stored state once
/// the SELECTION CLEARS — with nothing selected there is no element to pull
/// from, and a stored `(font_size 24, leading 14.4)` pair reads as an
/// EXPLICIT 14.4pt leading under the LEADING group's Auto test: an override
/// the user never chose, which the next text object would inherit.
///
/// The reference needs no hook because it holds the panel's leading as an
/// OPTIONAL — absence IS Auto and tracks any size for free, which is why
/// `CHARACTER_PANEL_FIELDS["leading"]` is `None` and `characterPanelDefaults`
/// omits the key. Rust's plain `f64` and this port's workspace-declared
/// `14.4` cannot be absent, so both must MATERIALISE the value. The hook is
/// that materialisation, not an extra rule; it mirrors
/// `AppState::character_panel_post_write` one for one, including its position
/// in the sequence (field write → hook → apply, see
/// `notifyPanelStateChanged`).
public func characterPanelPostWrite(
    store: StateStore, model: Model, key: String
) {
    guard key == "font_size", characterElementHasAutoLeading(model: model)
    else { return }
    // Read the committed size through the same accessor the law uses, so the
    // hook and the law can never disagree about what the panel holds.
    store.setPanel("character_panel_content", "leading",
                   charNum(store, "font_size") * 1.2)
}

/// `(underline, strikethrough)` implied by a whitespace-split
/// `text-decoration` token list. Order-insensitive, so "underline
/// line-through" and "line-through underline" both round-trip cleanly.
///
/// The element side of the DECORATION group's sibling rule — read by the
/// law AND by the panel display mirror, which is the point: one derivation.
/// Mirrors the reference `decoration_flags`.
public func decorationFlags(_ td: String) -> (Bool, Bool) {
    var u = false, s = false
    // Split on ANY whitespace, like Rust's `split_whitespace()` and the
    // reference's bare `str.split()`. A tab, a newline or a doubled space
    // between tokens is legal CSS, and this one derivation now feeds BOTH
    // the sibling rule and the panel's display mirror — a token it failed to
    // see would be a token the law silently dropped from the element.
    for tok in td.split(whereSeparator: { $0.isWhitespace }) {
        if tok == "underline" { u = true }
        if tok == "line-through" { s = true }
    }
    return (u, s)
}

/// "Nem" → N * 1000 (panel stores tracking / kerning in 1/1000 em).
private func parseEmAsThousandths(_ s: String) -> Double? {
    let t = s.trimmingCharacters(in: .whitespaces)
    let rest = t.hasSuffix("em") ? String(t.dropLast(2)) : t
    return Double(rest).map { $0 * 1000.0 }
}

/// The text a `number_input` shows for `value` (WIDGET_EVENTS.md §Showing a
/// number, row 183): at most four decimals, trailing zeros removed. One rule
/// with the web's `number_input_text` and the panel plan's `display`; the
/// stored value is not rounded. No number, a blank field.
func numberInputText(_ value: Double?) -> String { value.map(fmtNum) ?? "" }

/// The number a `number_input` shows. A null is a blank field: letters that
/// differ have no one size.
func numberInputValue(_ bound: String?, least: Double, context: [String: Any]) -> Double? {
    switch bound.map({ evaluate($0, context: context) }) {
    case .number(let n)?: return n
    case .null?: return nil
    default: return least
    }
}

/// Trim trailing zeros from a decimal render — integers have no
/// decimal point. Mirrors Rust's `fmt_num`.
/// Internal rather than private so `R9GuardedCastTests` can hold it to that
/// mirror.
func fmtNum(_ n: Double) -> String {
    // saturatingInt mirrors Rust's `n as i64`. The `n == n.rounded(.towardZero)`
    // predicate is TRUE for +/-infinity and for every integral value at or
    // above 2^63, so it admitted exactly what a plain `Int(n)` cannot take
    // (risk R9); Rust prints the saturated i64 there.
    if n == n.rounded(.towardZero) { return String(saturatingInt(n)) }
    var s = String(format: "%.4f", n)
    while s.hasSuffix("0") { s.removeLast() }
    if s.hasSuffix(".") { s.removeLast() }
    return s == "-0" ? "0" : s
}

/// "Npt" / "N" → N. nil when unparseable (caller chooses a default).
private func parsePt(_ s: String) -> Double? {
    let t = s.trimmingCharacters(in: .whitespaces)
    let rest = t.hasSuffix("pt") ? String(t.dropLast(2)) : t
    return Double(rest)
}

/// Display the Style picker's current name from font_weight /
/// font_style. Matches the Rust `format_style_name` fallback
/// (unrecognised combos → "Regular") so the dropdown always shows
/// a concrete value.
private func formatStyleName(weight: String, style: String) -> String {
    let bold = weight == "bold" || (Int(weight).map { $0 >= 600 } ?? false)
    let italic = style == "italic" || style == "oblique"
    switch (bold, italic) {
    case (true, true): return "Bold Italic"
    case (true, false): return "Bold"
    case (false, true): return "Italic"
    case (false, false): return "Regular"
    }
}
