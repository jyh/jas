import Foundation

// Row 302 (ruling 1054's Swift twin): how a foreach widget's id template
// resolves per row, and which resolved ids a collision withholds. Each function
// ports one in jas_dioxus/src/interpreter/foreach.rs or workspace.rs, and its
// arms (RowIdTests.swift, CanvasTabIdsTests.swift) port the Rust arms row for
// row. The engine's plan is the reference; the Mac's native canvas tab strip
// is the first caller.

/// The scope key naming a row's OWN loop variable, innermost wins.
/// Twin of `interpreter::foreach::ROW_AS`.
let rowAsKey = "_row_as"

/// Twin of `interpreter::foreach::row_id`: `template` resolved in a row scope
/// when EVERY `{{...}}` in it is a plain path from the row's own loop variable
/// (`ctx[rowAsKey]`) to a non-empty string or a number; nil for anything else
/// (state, an outer loop's variable, a missing key, a boolean, an object, an
/// expression, an unclosed brace), and the id stays withheld.
func rowId(_ template: String, _ ctx: [String: Any]) -> String? {
    guard let v = ctx[rowAsKey] as? String, let row = ctx[v] else { return nil }
    var out = ""
    var rest = Substring(template)
    while let open = rest.range(of: "{{") {
        out += rest[rest.startIndex..<open.lowerBound]
        // Searched from the opening brace, as the Rust searches `rest[i..]`.
        guard let close = rest[open.lowerBound...].range(of: "}}") else { return nil }
        let expr = rest[open.upperBound..<close.lowerBound].trimmingCharacters(in: .whitespacesAndNewlines)
        var parts = expr.split(separator: ".", omittingEmptySubsequences: false).map(String.init)
        guard !parts.isEmpty, parts.removeFirst() == v, !parts.isEmpty else { return nil }
        var cur: Any = row
        for p in parts {
            guard !p.isEmpty, p.allSatisfy({ $0.isASCII && ($0.isLetter || $0.isNumber || $0 == "_") }),
                  let d = cur as? [String: Any], let next = d[p] else { return nil }
            cur = next
        }
        guard let text = rowIdText(cur) else { return nil }
        out += text
        rest = rest[close.upperBound...]
    }
    out += rest
    return out
}

/// A resolved value's text, as serde_json prints it in the Rust: a non-empty
/// string as it is, an integer in decimal, a float with its `.0` when integral.
/// ⚠️ Foundation bridges `true` and `1` both ways, so a boolean is told by its
/// CFBoolean type, never by `as? Bool`. Pinned for integers, 1.5 and 2.0;
/// exponent forms (very large or very small floats) are NOT verified to print
/// as serde prints them, and no shipped template reads a float.
private func rowIdText(_ v: Any) -> String? {
    if let s = v as? String { return s.isEmpty ? nil : s }
    guard let n = v as? NSNumber, CFGetTypeID(n) != CFBooleanGetTypeID() else { return nil }
    switch String(cString: n.objCType) {
    case "d", "f": return "\(n.doubleValue)"
    default: return n.stringValue
    }
}

/// Twin of the web's `dom_id` (renderer.rs, row 302 slice 2): the
/// accessibility identifier (and FIFO target) `YamlElementView` gives an
/// element. A templated id resolves only from the row's own variable, any
/// other is withheld (""), and a static id is carried as is. ⚠️ Condition 3 is
/// not applied in the generic renderer; `no_panel_or_dialog_id_template_resolves_yet`
/// (workspace.rs) reds the day a shipped panel or dialog template resolves.
func yamlAxIdentifier(_ element: [String: Any], _ context: [String: Any]) -> String {
    let raw = element["id"] as? String ?? ""
    guard raw.contains("{{") else { return raw }
    return rowId(raw, context) ?? ""
}

/// Row 316 (309d): twin of Rust `foreach::ax_label`: the accessible label a
/// shell gives an element, from its `summary`. A literal is itself; a template
/// resolves by `rowId` (the plan's rule) or is withheld; an absent, empty or
/// non-string summary is none. Never a raw template.
func yamlAxLabel(_ element: [String: Any], _ context: [String: Any]) -> String? {
    guard let summary = element["summary"] as? String, !summary.isEmpty else { return nil }
    guard summary.contains("{{") else { return summary }
    return rowId(summary, context)
}

/// Row 318: twin of Rust `foreach::LEAF_NAME_KINDS`: which leaf kinds take
/// their spec `summary` as their accessible name, the shared fixture
/// `workspace/tests/leaf_name_kinds.yaml` (row 321) as a table, pinned to it by
/// `theLeafNameTableEqualsTheSpecFixture`.
let leafNameKinds: [String: Bool] = [
    "number_input": true, "length_input": true, "text_input": true, "select": true,
    "icon_select": true, "combo_box": true, "dropdown": true, "slider": true,
    "color_swatch": true, "placeholder": true, "element_preview": false, "brush_preview": true, "page_preview": true,
    "color_bar": true, "color_hue_bar": true, "color_gradient": true, "gradient_slider": true,
    "gradient_tile": true, "text": false, "button": false, "icon_button": true,
    "toggle": true, "checkbox": true, "radio": true, "radio_group": true,
    "icon_button_group": true, "reference_point_widget": true, "icon": false,
    "separator": false, "spacer": false,
]

/// Row 332: twin of Rust `foreach::DECORATION_KINDS`: the leaf kinds drawn only
/// for the eye, the shared fixture's `decoration` column, pinned to it by
/// `theLeafNameTableEqualsTheSpecFixture`. `YamlElementView.bodyContent` hides
/// every one from VoiceOver: the control beside it carries the name.
/// Row 338: `element_preview` is drawn only as the Layers row's thumbnail,
/// beside the name text that names the row.
let decorationKinds: Set<String> = ["element_preview", "icon", "separator", "spacer"]

/// Row 318: the kinds whose visible `label`, when they have one, is their name.
let labelledLeafKinds: Set<String> = ["toggle", "checkbox", "radio"]

/// Row 318: twin of Rust `foreach::leaf_ax_label`: a leaf's accessible name is
/// its summary (`yamlAxLabel`) when its kind takes one, except a labelled kind
/// that shows a non-empty `label`; none for any other leaf or an unknown kind.
func leafAxLabel(_ element: [String: Any], _ context: [String: Any]) -> String? {
    guard let kind = element["type"] as? String, leafNameKinds[kind] == true else { return nil }
    if labelledLeafKinds.contains(kind), let label = element["label"] as? String, !label.isEmpty {
        return nil
    }
    return yamlAxLabel(element, context)
}

/// Row 318: twin of Rust `foreach::option_ax_name` and Windows `OptionName`:
/// an option's accessible name is its own label, or its group's label when that
/// is empty (a one-option group IS its control); none when both are empty.
func optionAxName(_ label: String, _ groupLabel: String?) -> String? {
    if !label.isEmpty { return label }
    guard let g = groupLabel, !g.isEmpty else { return nil }
    return g
}

/// Twin of Rust `node_with_id` (renderer.rs): the first spec node (depth
/// first) whose `id` is `want`, as written in the spec.
func specNodeWithId(_ node: Any, _ want: String) -> [String: Any]? {
    if let d = node as? [String: Any] {
        if d["id"] as? String == want { return d }
        for (_, v) in d { if let hit = specNodeWithId(v, want) { return hit } }
    } else if let a = node as? [Any] {
        for v in a { if let hit = specNodeWithId(v, want) { return hit } }
    }
    return nil
}

/// Row 316 (309d) step 3: twin of Rust `tree_row_ax` (renderer.rs): the
/// accessible labels of one row of the native Layers tree and its select
/// square. The tree draws its rows from the document, not from the spec's
/// `do`, so the words are the SPEC's templates (the tree's `do.summary`, its
/// `lp_select` node's summary), resolved against the engine's own row
/// (`elementTree`) bound as `node`, by the container rule (`yamlAxLabel`). A
/// row the engine has no entry for is unlabelled.
func treeRowAxLabels(_ treeSpec: [String: Any], row: [String: Any]?) -> (row: String?, square: String?) {
    guard let row else { return (nil, nil) }
    let scope: [String: Any] = ["node": row, rowAsKey: "node"]
    let doNode = treeSpec["do"] as? [String: Any] ?? [:]
    let select = specNodeWithId(doNode, "lp_select") ?? [:]
    return (yamlAxLabel(doNode, scope), yamlAxLabel(select, scope))
}

/// Row 338: twin of Rust `tree_preview_hidden` (renderer.rs): whether the
/// native Layers tree hides each row's thumbnail, as the SPEC says. The
/// thumbnail realises the tree's `lp_preview` node, so it is hidden exactly
/// when that node's kind is a decoration kind (`decorationKinds`). Read from
/// the spec, as `treeRowAxLabels` reads the row's words; a tree with no
/// `lp_preview` hides nothing.
func treePreviewIsDecoration(_ treeSpec: [String: Any]) -> Bool {
    guard let doNode = treeSpec["do"],
          let kind = specNodeWithId(doNode, "lp_preview")?["type"] as? String else { return false }
    return decorationKinds.contains(kind)
}

/// Row 343: twin of Rust `tree_row_buttons_ax` (renderer.rs): the accessible
/// names `[eye, lock, twirl]` of one row of the native Layers tree, from the
/// SPEC's nodes (`lp_eye`, `lp_lock`, `lp_twirl`, each an `icon_button`) by
/// the leaf rule (`leafAxLabel`), resolved against the engine's own row bound
/// as `node`. A missing node, or no engine row, names nothing.
func treeRowButtonLabels(_ treeSpec: [String: Any], row: [String: Any]?) -> [String?] {
    guard let row, let doNode = treeSpec["do"] else { return [nil, nil, nil] }
    let scope: [String: Any] = ["node": row, rowAsKey: "node"]
    return ["lp_eye", "lp_lock", "lp_twirl"].map { id in
        specNodeWithId(doNode, id).flatMap { leafAxLabel($0, scope) }
    }
}

/// One foreach row's bindings in the Mac's own expansion: `varName` bound to
/// `item` plus `_index`, and the row's own variable recorded (`rowAsKey`),
/// as the engine's `row_scopes` records it. Twin of the web's
/// `repeat_row_ctx` (row 302 slice 2).
func repeatItemBindings(_ varName: String, item: [String: Any], index: Int) -> [String: Any] {
    var data = item
    data["_index"] = index
    return [varName: data, rowAsKey: varName]
}

/// Twin of `interpreter::foreach::duplicate_resolved_ids` (ruling 1054
/// condition 3): the ids to withhold from EVERY carrier, each non-empty id
/// carried more than once when at least one carrier RESOLVED it. Two static
/// carriers of one id are not this rule's subject.
func duplicateResolvedIds(_ carried: [(String, Bool)]) -> Set<String> {
    var count: [String: Int] = [:]
    var resolved = Set<String>()
    for (id, wasResolved) in carried where !id.isEmpty {
        count[id, default: 0] += 1
        if wasResolved { resolved.insert(id) }
    }
    return resolved.filter { count[$0, default: 0] > 1 }
}

/// Twin of `interpreter::workspace::canvas_strip_ids`: a native canvas tab
/// strip's `(tab, close)` ids, one pair per open document in tab order. The
/// rows expand as the engine expands them: the bar's `foreach.source` is
/// evaluated over a `workspace.open_documents` shaped as the engine holds it
/// (`index`, `is_modified`, `name`), each item gains `_index`, and the row
/// records its own variable. Each id then follows the plan's three rules.
/// ⚠️ SCOPE: the collision census is the STRIP; the engine's plan counts the
/// whole canvas pane.
func canvasStripIds(bar: [String: Any], docs: [(name: String, isModified: Bool)]) -> [(tab: String, close: String)] {
    guard let spec = bar["foreach"] as? [String: Any], let tab = bar["do"] as? [String: Any] else { return [] }
    let source = spec["source"] as? String ?? ""
    let v = spec["as"] as? String ?? "item"
    let open: [[String: Any]] = docs.enumerated().map { i, d in
        ["index": i, "is_modified": d.isModified, "name": d.name]
    }
    let ctx: [String: Any] = ["workspace": ["open_documents": open] as [String: Any]]
    guard case .list(let items) = evaluate(source, context: ctx) else { return [] }
    let close = (tab["children"] as? [[String: Any]])?.first {
        $0["type"] as? String == "icon_button" && $0["icon"] as? String == "close"
    }
    let tabRaw = tab["id"] as? String ?? ""
    let closeRaw = close?["id"] as? String ?? ""
    func one(_ raw: String, _ row: [String: Any]) -> (String, Bool) {
        if !raw.contains("{{") { return (raw, false) }
        if let s = rowId(raw, row) { return (s, true) }
        return ("", false)
    }
    let pairs: [((String, Bool), (String, Bool))] = items.enumerated().map { i, item in
        var data = item.value as? [String: Any] ?? ["_value": item.value]
        data["_index"] = i
        var row = ctx
        row[v] = data
        row[rowAsKey] = v
        return (one(tabRaw, row), one(closeRaw, row))
    }
    let dup = duplicateResolvedIds(pairs.flatMap { [$0.0, $0.1] })
    func keep(_ id: String) -> String { dup.contains(id) ? "" : id }
    return pairs.map { (tab: keep($0.0.0), close: keep($0.1.0)) }
}

/// Twin of `interpreter::workspace::canvas_tab_ids`: the ids the Mac's native
/// canvas tab strip carries, from the compiled layout's `canvas_tab_bar`
/// (`canvas_tab_<i>`, `canvas_tab_close_<i>` today). Empty if it has none.
func canvasTabIds(docs: [(name: String, isModified: Bool)]) -> [(tab: String, close: String)] {
    guard let bar = WorkspaceData.load()?.canvasTabBar() else { return [] }
    return canvasStripIds(bar: bar, docs: docs)
}
