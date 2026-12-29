/// Selection → Stroke panel weight mirror (decision-5a).
///
/// The Stroke panel's Weight field must reflect the selection's stroke
/// width — its baked / effective width after the scale counter-scale
/// work — not the YAML default. Mirrors `colorPanelLiveOverrides` and
/// the Rust dock `build_live_panel_overrides` stroke block: resolves
/// what the selected strokes share, blank where they differ, falling back to
/// the model default (then 1.0).
///
/// Display-only — the override is merged into the panel's render scope
/// (DockPanelView.buildPanelCtx), never written to the selection, so it
/// cannot clobber other stroke props. An edit of the dashes starts from the
/// dash family as shown (``StrokePanelDashes``), and an action of the panel
/// reads any field as shown (`swap_arrowheads` the two ends, with nothing
/// selected). Always returns a `weight`, so a deselect shows the default
/// rather than a stale selection value.

import Foundation

private func capName(_ c: LineCap) -> String {
    switch c { case .butt: return "butt"; case .round: return "round"; case .square: return "square" }
}

private func alignName(_ a: StrokeAlign) -> String {
    switch a { case .center: return "center"; case .inside: return "inside"; case .outside: return "outside" }
}

private func joinName(_ j: LineJoin) -> String {
    switch j { case .miter: return "miter"; case .round: return "round"; case .bevel: return "bevel" }
}

/// Live `state.stroke_*` values the Stroke panel's paired toggles read in
/// their `set: { stroke_X: "not state.stroke_X" }` effects — the Link-scales
/// button and the Flip-profile button, and the Dashed-Line checkbox until row
/// 766 gave its two writes one answer. The dock's
/// panel eval-context (DockPanelView.buildPanelCtx) otherwise seeds `state`
/// from the STATIC workspace defaults, which then shadow the live store globals
/// inside StateStore.evalContext. Without this overlay `not state.stroke_dashed`
/// reads a stale `false` on every click and the checkbox latches checked
/// (uncheckable) — the DASHFIX bug. Reads the live PANEL scope (the checkbox's
/// own `checked: panel.dashed` source of truth) so `state.stroke_dashed`
/// tracks `panel.dashed` and the two effects toggle in lockstep. Mirrors the
/// Rust dock `build_live_state_map` stroke block.
///
/// EVERY stroke field, not only the three toggles (2026-10-11): the panel's
/// `init` reads `state.stroke_*`, and align / profile / arrow align stayed at
/// the workspace defaults after a verb had moved them. The panel-key → state-key
/// pairs are DERIVED from the Stroke panel's own `init` block (`align_stroke:
/// "state.stroke_align"`), never listed here. `stroke_width` is skipped: both
/// ports take it from the stroke itself. Mirrors Rust `stroke_state_entries`.
public func strokePanelStateOverrides(store: StateStore) -> [String: Any] {
    let ps = store.getPanelState("stroke_panel_content")
    var out: [String: Any] = [:]
    for (panelKey, stateKey) in strokePanelStateKeys() where stateKey != "stroke_width" {
        if let v = ps[panelKey] { out[stateKey] = v }
    }
    return out
}

/// `(panel key, state key)` for each `init` entry of the Stroke panel that
/// reads a bare `state.<key>`.
private func strokePanelStateKeys() -> [(String, String)] {
    guard let panels = WorkspaceData.load()?.data["panels"] as? [String: Any],
          let stroke = panels["stroke_panel_content"] as? [String: Any],
          let initMap = stroke["init"] as? [String: Any]
    else { return [] }
    return initMap.compactMap { panelKey, expr in
        guard let e = expr as? String, e.hasPrefix("state.") else { return nil }
        return (panelKey, String(e.dropFirst("state.".count)))
    }
}

/// LINKSCALE gap closure. The Stroke panel's arrowhead-scale combos
/// (`stk_start_arrowhead_scale` / `stk_end_arrowhead_scale`) bind to
/// `panel.<field>` ONLY, so their native two-way write lands in the panel
/// scope alone. But `applyStrokePanelToSelection` reads the scale from the
/// GLOBAL `stroke_<field>` (via `store.getAll()`), so a committed scale
/// would never reach apply-to-selection. Rust has no such gap — its native
/// two-way write (`set_stroke_field`) mutates the unified `stroke_panel`
/// struct, where the panel field and the global are one and the same; the
/// reference interpreter's `_commit` writes both scopes explicitly. Swift
/// keeps panel and global as SEPARATE dicts, so the combo's panel-only
/// native write must mirror the committed scale into the global here.
/// No-op for non-scale keys. Runs BEFORE `notifyPanelStateChanged` so the
/// apply pass reads the fresh value.
public func mirrorStrokeScaleCommitToGlobal(
    store: StateStore, key: String, value: Any?
) {
    guard key == "start_arrowhead_scale" || key == "end_arrowhead_scale"
    else { return }
    store.set("stroke_\(key)", value)
}

/// The stroke attributes ONE Stroke-panel field owns.
///
/// A panel edit must write only the group it touched and preserve every
/// other attribute from the element (see `applyStrokePanelToSelection`).
/// Fields that move together stay in one group, and only where that is
/// forced: the dash inputs and the dashed toggle are one pattern because a
/// dash array cannot be written a slot at a time. The anchors flag is no length
/// and stands alone: in the dash group a press of it wrote one pattern to every
/// stroke selected.
///
/// The two arrowhead scales are NOT one group. They used to be, on the
/// reasoning that the link-scales button moves them together — but the
/// chain mirrors by COMMITTING the sibling field (`stroke.yaml` arrow-scale
/// on_change), which applies through that field's own group. The wide group
/// bought nothing and cost an UNLINKED scale edit stamping the panel's
/// sibling scale over the element's own.
///
/// Mirrors the Rust `StrokeEditGroup` (app_state.rs) and the reference
/// `STROKE_EDIT_GROUPS` (`workspace_interpreter/stroke_law.py`), which
/// states the table.
public enum StrokeEditGroup {
    case width
    case cap
    case join
    case miterLimit
    case align
    case dash
    case dashAnchors
    case startArrow
    case endArrow
    case startArrowScale
    case endArrowScale
    case arrowAlign
    /// Width profile only — the Stroke itself is untouched.
    case profile

    /// Map a Stroke-panel field key to the group it owns. Accepts both the
    /// PANEL key (`"cap"` — what the widget write-backs commit) and the
    /// flat GLOBAL key (`"stroke_cap"` — what YAML `set:` effects write).
    /// `nil` means the key owns no element attribute, so editing it writes
    /// nothing to the selection.
    public static func fromField(_ key: String) -> StrokeEditGroup? {
        switch strokeFieldName(key) {
        case "weight": return .width
        case "cap": return .cap
        case "join": return .join
        case "miter_limit": return .miterLimit
        case "align_stroke", "align": return .align
        case "dashed", "dash_1", "gap_1", "dash_2", "gap_2", "dash_3",
             "gap_3": return .dash
        case "dash_align_anchors": return .dashAnchors
        case "start_arrowhead": return .startArrow
        case "end_arrowhead": return .endArrow
        case "start_arrowhead_scale": return .startArrowScale
        case "end_arrowhead_scale": return .endArrowScale
        // `link_arrowhead_scale` is a UI-only flag: the chain button
        // mirrors one scale onto the other by committing the SIBLING scale
        // field, which applies through that field's own group. Toggling the
        // chain itself must not touch the document (it would push an undo
        // step that changes nothing).
        case "arrow_align": return .arrowAlign
        case "profile", "profile_flipped": return .profile
        default: return nil
        }
    }
}

/// Normalize a Stroke-panel field key to its panel-scope name by dropping
/// the `stroke_` prefix the flat global keys carry.
///
/// The weight input is the one asymmetric pair: its global key is
/// `stroke_width` while its panel field is `weight`. Without that mapping a
/// YAML `set: { stroke_width: ... }` reached the apply owning no group and
/// was a silent no-op. Mirrors the reference `stroke_field_name`
/// (`workspace_interpreter/stroke_law.py`); pinned by the
/// `weight_edit_from_global_key` corpus vector.
public func strokeFieldName(_ key: String) -> String {
    let name = key.hasPrefix("stroke_") ? String(key.dropFirst("stroke_".count)) : key
    return name == "width" ? "weight" : name
}

/// Read one Stroke-panel field, PANEL scope first and the flat global
/// `stroke_<field>` as fallback.
///
/// Panel-first because that is where every in-panel widget write-back
/// lands: the arrowhead selects and the weight / dash / scale inputs bind
/// `panel.<field>` only, and the YAML `set:` effects mirror their writes
/// into both scopes (`set_panel_state` + `set`). The globals stay as the
/// fallback for out-of-panel writers. Rust has one unified `stroke_panel`
/// struct where the panel field and the global are the same slot.
public func strokePanelField(_ store: StateStore, _ field: String) -> Any? {
    if let v = store.getPanel("stroke_panel_content", field), !(v is NSNull) {
        return v
    }
    let globals = store.getAll()
    // The weight input is the asymmetric pair: its global is `stroke_width`
    // (workspace/panels/stroke.yaml `init:`, workspace/actions.yaml
    // `reset_fill_stroke`), NOT `stroke_weight` — which is what this used to
    // look up, a key nothing in workspace/ writes. So an out-of-panel weight
    // write reached the width group (`fromField` normalizes the key) and
    // then fell through to the default stroke for its VALUE. Mirrors the
    // reference `stroke_panel_state` (effects.py).
    if let v = globals[strokePanelGlobalKey(field)], !(v is NSNull) { return v }
    // `align_stroke` is spelled `stroke_align` in the global scope.
    if field == "align_stroke", let v = globals["stroke_align"], !(v is NSNull) {
        return v
    }
    return nil
}

/// The flat GLOBAL key a Stroke-panel field is written under — the inverse
/// of ``strokeFieldName``.
public func strokePanelGlobalKey(_ field: String) -> String {
    field == "weight" ? "stroke_width" : "stroke_\(field)"
}

/// `strokePanelField` as a Double (numeric values arrive as Int / Double /
/// NSNumber depending on the commit path).
public func strokePanelNumber(_ store: StateStore, _ field: String) -> Double? {
    jsonNumber(strokePanelField(store, field))
}

/// The Stroke panel's dash family as one value: the box, the anchors and the
/// six lengths in the order of the pattern, a blank one nil. A dash edit writes
/// the WHOLE pattern, so it starts from these as the panel SHOWS them beside
/// the selection (transcripts/STROKE.md, "The display side has its own rule").
/// The corpus is `test_fixtures/stroke_apply/panel_display.json`. Mirrors Rust
/// `StrokePanelState::shown` (`interpreter/stroke_host.rs`).
struct StrokePanelDashes {
    static let lengthKeys = ["dash_1", "gap_1", "dash_2", "gap_2", "dash_3", "gap_3"]

    var dashed: Bool
    var alignAnchors: Bool
    /// The first pair is never blank.
    var lengths: [Double?]

    /// The panel's own.
    init(_ store: StateStore) {
        dashed = jsonBool(strokePanelField(store, "dashed")) ?? false
        alignAnchors = jsonBool(strokePanelField(store, "dash_align_anchors")) ?? false
        lengths = Self.lengthKeys.map { strokePanelNumber(store, $0) }
        for i in 0..<2 where lengths[i] == nil { lengths[i] = 12.0 }
    }

    /// The pattern these lengths paint once the box is ticked. A blank pair
    /// ends it, as the reference's loop breaks (`stroke_law.py`,
    /// `_panel_dash`): pair 3 counts only after a whole pair 2.
    var painted: [Double] {
        var pattern: [Double] = []
        for i in stride(from: 0, to: lengths.count, by: 2) {
            guard let dash = lengths[i], let gap = lengths[i + 1] else { break }
            pattern += [dash, gap]
        }
        return pattern
    }

    /// These beside the selection of `doc`: its stroke's, with no stroke
    /// selected those of `standard`, the default one, and without that their
    /// own. Strokes that differ give what they share.
    func shown(_ doc: Document, default standard: Stroke?) -> StrokePanelDashes {
        if selectionPanelStrokes(doc).differ {
            return sharing(selectionStrokePanelSummary(doc))
        }
        return (selectionStrokeForPanel(doc) ?? standard).map(showing) ?? self
    }

    /// These as a dash edit beside strokes that share `ps` starts from them. A
    /// blank box or anchors button starts as an unpressed one does, a blank
    /// first pair is the panel's own, and a blank other length is none.
    func sharing(_ ps: StrokePanelSummary) -> StrokePanelDashes {
        var out = with(dashed: ps.dashed == true, alignAnchors: ps.dashAlignAnchors == true, given: ps.dashPattern ?? [])
        if ps.dashPattern == nil {
            out.lengths = ps.dashLengths.enumerated().map { $1 ?? ($0 < 2 ? lengths[$0] : nil) }
        }
        return out
    }

    /// These beside the stroke `s`.
    func showing(_ s: Stroke) -> StrokePanelDashes {
        with(dashed: !s.dashPattern.isEmpty, alignAnchors: s.dashAlignAnchors, given: s.dashPattern)
    }

    /// Without a pattern the lengths stay the panel's own, which are what
    /// ticking the box gives. An odd pattern goes round twice, as it is
    /// painted, and a length behind the pattern is blank, but for what is typed
    /// and not painted yet: while the panel's own painted lengths ARE this
    /// pattern, its others stay shown.
    private func with(dashed: Bool, alignAnchors: Bool, given: [Double]) -> StrokePanelDashes {
        var out = self
        out.dashed = dashed
        out.alignAnchors = alignAnchors
        guard !given.isEmpty else { return out }
        let round = given.count % 2 == 1 ? given + given : given
        let pattern = Array(round.prefix(lengths.count))
        let typed = painted == pattern ? lengths : lengths.map { _ in nil }
        out.lengths = pattern + typed[pattern.count...]
        return out
    }

    /// The panel's fields, a blank length as null.
    var fields: [String: Any] {
        var out: [String: Any] = ["dashed": dashed, "dash_align_anchors": alignAnchors]
        for (key, length) in zip(Self.lengthKeys, lengths) { out[key] = length ?? NSNull() }
        return out
    }

    /// A dash field of the panel was edited: the fields of its group as shown
    /// are the panel's own from here on, and in their globals too, for a blank
    /// one would be filled from there (``strokePanelField(_:_:)``). `edited` is
    /// the PANEL's key; a write to the global alone leaves both as they are.
    static func becomeOwn(_ store: StateStore, edited: String) {
        let group = StrokeEditGroup.fromField(edited)
        guard edited == strokeFieldName(edited), group == .dash || group == .dashAnchors else { return }
        let keys = (lengthKeys + ["dashed", "dash_align_anchors"]).filter { StrokeEditGroup.fromField($0) == group }
        store.keepLent("stroke_panel_content", keys)
        for key in keys {
            store.set(strokePanelGlobalKey(key), store.getPanel("stroke_panel_content", key))
        }
    }
}

/// Overwrite `base`'s `group` attributes from the Stroke panel state,
/// leaving every other attribute of `base` untouched. `committedWidth` is
/// the weight input's committed value and is read only for `.width`.
/// Mirrors the Rust `stroke_with_group`.
public func strokeWithGroup(
    _ base: Stroke, store: StateStore, group: StrokeEditGroup,
    committedWidth: Double
) -> Stroke {
    var width = base.width
    var linecap = base.linecap
    var linejoin = base.linejoin
    var miterLimit = base.miterLimit
    var align = base.align
    var dashPattern = base.dashPattern
    var dashAlignAnchors = base.dashAlignAnchors
    var startArrow = base.startArrow
    var endArrow = base.endArrow
    var startArrowScale = base.startArrowScale
    var endArrowScale = base.endArrowScale
    var arrowAlign = base.arrowAlign
    switch group {
    case .width:
        width = committedWidth
    case .cap:
        switch strokePanelField(store, "cap") as? String {
        case "round": linecap = .round
        case "square": linecap = .square
        default: linecap = .butt
        }
    case .join:
        switch strokePanelField(store, "join") as? String {
        case "round": linejoin = .round
        case "bevel": linejoin = .bevel
        default: linejoin = .miter
        }
    case .miterLimit:
        miterLimit = strokePanelNumber(store, "miter_limit") ?? 10.0
    case .align:
        switch strokePanelField(store, "align_stroke") as? String {
        case "inside": align = .inside
        case "outside": align = .outside
        default: align = .center
        }
    case .dash:
        let dashes = StrokePanelDashes(store)
        dashPattern = dashes.dashed ? dashes.painted : []
    case .dashAnchors:
        dashAlignAnchors = StrokePanelDashes(store).alignAnchors
    case .startArrow:
        startArrow = Arrowhead(
            fromString: strokePanelField(store, "start_arrowhead") as? String ?? "none")
    case .endArrow:
        endArrow = Arrowhead(
            fromString: strokePanelField(store, "end_arrowhead") as? String ?? "none")
    // Each scale is its own group: an unlinked edit of one must not stamp
    // the panel's sibling scale onto the element.
    case .startArrowScale:
        startArrowScale = strokePanelNumber(store, "start_arrowhead_scale") ?? 100.0
    case .endArrowScale:
        endArrowScale = strokePanelNumber(store, "end_arrowhead_scale") ?? 100.0
    case .arrowAlign:
        arrowAlign = (strokePanelField(store, "arrow_align") as? String)
            == "center_at_end" ? .centerAtEnd : .tipAtEnd
    case .profile:
        // The profile lives in the element's width points, not the Stroke.
        break
    }
    return Stroke(color: base.color, width: width, linecap: linecap,
                  linejoin: linejoin, miterLimit: miterLimit, align: align,
                  dashPattern: dashPattern, dashOffset: base.dashOffset, dashAlignAnchors: dashAlignAnchors,
                  startArrow: startArrow, endArrow: endArrow,
                  startArrowScale: startArrowScale, endArrowScale: endArrowScale,
                  arrowAlign: arrowAlign, opacity: base.opacity)
}

public func strokePanelLiveOverrides(model: Model) -> [String: Any] {
    let doc = model.document
    if selectionPanelStrokes(doc).differ {
        let ps = selectionStrokePanelSummary(doc)
        var out: [String: Any] = [
            "weight": ps.width ?? NSNull(),
            "cap": ps.linecap.map(capName) ?? "",
            "join": ps.linejoin.map(joinName) ?? "",
            "miter_limit": ps.miterLimit ?? NSNull(),
            "align_stroke": ps.align.map(alignName) ?? "",
            "start_arrowhead": ps.startArrow?.name ?? "",
            "end_arrowhead": ps.endArrow?.name ?? "",
            "start_arrowhead_scale": ps.startArrowScale ?? NSNull(),
            "end_arrowhead_scale": ps.endArrowScale ?? NSNull(),
            "arrow_align": ps.arrowAlign.map { $0 == .centerAtEnd ? "center_at_end" : "tip_at_end" } ?? "",
        ]
        out.merge(StrokePanelDashes(model.stateStore).sharing(ps).fields) { $1 }
        if ps.dashPattern == nil {
            for (key, length) in zip(StrokePanelDashes.lengthKeys, ps.dashLengths) { out[key] = length ?? NSNull() }
        }
        out["dashed"] = ps.dashed ?? NSNull()
        out["dash_align_anchors"] = ps.dashAlignAnchors ?? NSNull()
        return out
    }
    // With no stroke to show, the default one, which the next line takes, in
    // every field (STROKE.md). Without that the panel's own values stand.
    guard let s = selectionStrokeForPanel(doc) ?? model.defaultStroke else {
        return ["weight": strokePanelNumber(model.stateStore, "weight") ?? 1.0]
    }
    // Shape, scale and align of the arrowheads are rendered geometry read off
    // the canvas, exactly like the weight (ARROWSCALE; JYH 2026-07-25): a Scale
    // field that showed its own default beside another scale made committing
    // the shown value jump the head.
    var out: [String: Any] = [
        "weight": s.width,
        "cap": capName(s.linecap),
        "join": joinName(s.linejoin),
        "miter_limit": s.miterLimit,
        "align_stroke": alignName(s.align),
        "start_arrowhead": s.startArrow.name,
        "end_arrowhead": s.endArrow.name,
        "start_arrowhead_scale": s.startArrowScale,
        "end_arrowhead_scale": s.endArrowScale,
        "arrow_align": s.arrowAlign == .centerAtEnd ? "center_at_end" : "tip_at_end",
    ]
    out.merge(StrokePanelDashes(model.stateStore).showing(s).fields) { $1 }
    return out
}
