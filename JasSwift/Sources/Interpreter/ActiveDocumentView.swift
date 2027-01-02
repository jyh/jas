import Foundation

/// Build the `active_document` context namespace from a Model.
///
/// Centralises the construction used by:
/// - Panel body rendering (DockPanelView.buildPanelCtx) — drives
///   `bind.disabled` / `bind.visible` expressions that read
///   `active_document.*`.
/// - Layers-panel action dispatch (LayersPanel.dispatchYamlAction) —
///   evaluated against the same surface so action predicates and
///   render-time predicates see the same values.
///
/// `layersPanelSelection` carries the layers-panel tree-selection so
/// computed fields like `new_layer_insert_index` and
/// `layers_panel_selection_count` see live panel state. Pass `[]`
/// from callers that don't have layers-panel context.
/// The Layers tree's display label for an element (the panel's tree and
/// `element_tree` share it). A round ellipse reads `Circle`.
func treeTypeLabel(_ elem: Element) -> String {
    switch elem {
    case .line: return "Line"
    case .rect: return "Rectangle"
    case .ellipse(let e): return e.rx == e.ry ? "Circle" : "Ellipse"
    case .polyline: return "Polyline"
    case .polygon: return "Polygon"
    case .path: return "Path"
    case .text: return "Text"
    case .textPath: return "Text Path"
    case .group: return "Group"
    case .layer: return "Layer"
    case .live(let v):
        switch v {
        case .compoundShape: return "Compound Shape"
        case .reference: return "Reference"
        case .recorded: return "Recorded"
        case .generated: return "Generated"
        case .transformed: return "Transformed"
        }
    }
}

/// An element's test-JSON `type`, which the row template compares.
private func treeTypeName(_ elem: Element) -> String {
    switch elem {
    case .line: return "line"
    case .rect: return "rect"
    case .ellipse: return "ellipse"
    case .polyline: return "polyline"
    case .polygon: return "polygon"
    case .path: return "path"
    case .text: return "text"
    case .textPath: return "text_path"
    case .group: return "group"
    case .layer: return "layer"
    case .live: return "live"
    }
}

/// One element as `element_at` reads it below a top-level layer (STATUS-jas
/// row 75): `kind`, `name`, `common` {visibility, locked}, and a container's
/// `children`, recursively. The reference's view carries the document's own
/// subtree; without `children` here a sublayer's Layer Options read null.
/// The shared fixture is `element_tree.json`'s `element_at_cases`.
func elementNodeView(_ elem: Element) -> [String: Any] {
    let vis: String
    switch elem.visibility {
    case .invisible: vis = "invisible"
    case .outline: vis = "outline"
    case .preview: vis = "preview"
    }
    var view: [String: Any] = [
        "kind": treeTypeLabel(elem),
        "name": elem.name as Any? ?? NSNull(),
        "common": ["visibility": vis, "locked": elem.isLocked],
    ]
    if case .group(let g) = elem { view["children"] = g.children.map(elementNodeView) }
    if case .layer(let l) = elem {
        view["children"] = l.children.map(elementNodeView)
        // What Layer Options reads of a layer, at any depth.
        view["color"] = l.color as Any? ?? NSNull()
        view["print"] = l.prints
    }
    return view
}

/// `active_document.element_tree` (STATUS-jas item 38): the document's rows
/// for the Layers panel's `tree_view`, topmost first (REVERSE z) and depth
/// first. A row is selected when its path is at or under a selected path.
/// Collapse, panel selection, renaming, filters and isolation are the widget's
/// own binds. Mirrors Rust `document_views::element_tree`; the shared fixture
/// is `test_fixtures/layers/element_tree.json`.
public func elementTree(_ doc: Document) -> [[String: Any]] {
    var rows: [[String: Any]] = []
    let selected = doc.selectedPaths
    // `layerColor`: the nearest LAYER's colour at or above the row (row
    // 53(b)), a layer row's own; "" when that layer has none, never invented.
    func walk(_ children: [Element], _ prefix: [Int], _ depth: Int, _ layerColor: String) {
        for i in children.indices.reversed() {
            let elem = children[i]
            let path = prefix + [i]
            var color = layerColor
            if case .layer(let l) = elem { color = l.color ?? "" }
            let vis: String = {
                switch elem.visibility {
                case .invisible: return "invisible"
                case .outline: return "outline"
                case .preview: return "preview"
                }
            }()
            var kids: [Element]? = nil
            if case .group(let g) = elem { kids = g.children }
            if case .layer(let l) = elem { kids = l.children }
            let name = elem.name ?? ""
            let typeLabel = treeTypeLabel(elem)
            rows.append([
                "path": path, "depth": depth, "id": elem.id as Any? ?? NSNull(),
                "name": name, "type": treeTypeName(elem), "type_label": typeLabel,
                // Row 309c: the name a label is read from, so a row template's
                // summary resolves on every row (the visible text marks an
                // unnamed element with <type_label>; this carries no brackets).
                "name_or_type": name.isEmpty ? typeLabel : name,
                "visibility": vis, "locked": elem.isLocked, "is_container": kids != nil,
                "element_selected": pathIsSelectedOrUnder(selected, path),
                "ancestor_layer_color": color,
            ])
            if let kids { walk(kids, path, depth + 1, color) }
        }
    }
    walk(doc.layers.map { Element.layer($0) }, [], 0, "")
    return rows
}

/// The Layers tree's ROWS TO DRAW (STATUS-jas item 38 step 1b, flask §591):
/// `element_tree`'s rows resolved against the `tree_view` widget's binds, in
/// the core, so a materializer draws them verbatim. A row under a collapsed
/// CONTAINER is hidden; the container keeps its row. Each row gains
/// `collapsed` (true only on a container), `panel_selected` and `renaming`
/// (exact path matches). The binds are PATHS, as both ports key them; a leaf
/// or a path no row has in `collapsed` is inert. Mirrors the reference's
/// `tree_visible_rows`; the shared fixture is `element_tree.json`'s
/// `visible_cases`.
public func treeVisibleRows(
    _ rows: [[String: Any]],
    collapsed: [[Int]],
    panelSelection: [[Int]],
    renaming: [Int]?
) -> [[String: Any]] {
    // Sets, and the path's own ancestors looked up in them: Select All in a
    // drawing of 4,000 shapes is 4,000 rows and as many selected paths.
    let collapsed = Set(collapsed), panelSelection = Set(panelSelection)
    var hiddenUnder = Set<[Int]>()
    var out: [[String: Any]] = []
    for row in rows {
        let path = row["path"] as? [Int] ?? []
        if !hiddenUnder.isEmpty, (0...path.count).contains(where: { hiddenUnder.contains(Array(path.prefix($0))) }) { continue }
        let folded = (row["is_container"] as? Bool ?? false) && collapsed.contains(path)
        var r = row
        r["collapsed"] = folded
        r["panel_selected"] = panelSelection.contains(path)
        r["renaming"] = renaming == path
        if folded { hiddenUnder.insert(path) }
        out.append(r)
    }
    return out
}

/// `active_document.artboards`: one map for each artboard, in the list's order
/// (ARTBOARDS.md §Artboard data model).
func artboardsFacts(_ document: Document) -> [[String: Any]] {
    document.artboards.enumerated().map { (i, ab) in
        [
            "id": ab.id,
            "name": ab.name,
            "number": i + 1,
            "x": ab.x,
            "y": ab.y,
            "width": ab.width,
            "height": ab.height,
            "fill": ab.fill.asCanonical,
            "show_center_mark": ab.showCenterMark,
            "show_cross_hairs": ab.showCrossHairs,
            "show_video_safe_areas": ab.showVideoSafeAreas,
            "video_ruler_pixel_aspect_ratio": ab.videoRulerPixelAspectRatio,
        ]
    }
}

public func buildActiveDocumentView(
    model: Model?,
    layersPanelSelection: [[Int]] = [],
    artboardsPanelSelection: [String] = []
) -> [String: Any] {
    guard let m = model else {
        return [
            "top_level_layers": [] as [Any],
            "element_tree": [] as [Any],
            "top_level_layer_paths": [] as [Any],
            "next_layer_name": "Layer 1",
            "new_layer_insert_index": 0,
            "layers_panel_selection_count": 0,
            "layers_panel_selection_showing": [Any](),
            "layers_panel_selection_in_order": [Any](),
            "layers_panel_selection_outermost": [Any](),
            "layers_panel_selection_is_container": false,
            "layers_panel_selection_has_group": false,
            "layers_panel_selection_groupable": false,
            // The Layers menu's toggle-all facts: no layers, all false.
            "any_layer_visible": false,
            "any_layer_preview": false,
            "any_layer_unlocked": false,
            "selection_is_only_text": false,
            "selection_has_brushed_stroke": false,
            "selection_drawn_by_brushes": false,
            "selection_is_single_brushed_stroke": false,
            "selection_brush_library": NSNull(),
            "selection_brush_slug": NSNull(),
            // Nothing is selected, so a delete strands nothing.
            "selection_orphan_count": 0,
            // No document: a Layers delete strands nothing either (row 327).
            "layers_panel_selection_orphan_count": 0,
            "hidden_layers": [] as [Any],
            "hidden_layers_orphan_count": 0,
            // No document: no masters to count.
            "symbol_usage": [String: Any](),
            "redefinable_symbols": [String](),
            "selected_instances": 0,
            "selection_has_stroke_to_outline": false,
            "has_selection": false,
            "selection_count": 0,
            "element_selection": [] as [Any],
            // No document: no recent colours (`active_document.recent_colors`).
            "recent_colors": [String](),
            "artboards": [] as [Any],
            "artboard_options": [
                "fade_region_outside_artboard": true,
                "update_while_dragging": true,
            ] as [String: Any],
            // No document: nothing to save (`runtime_contexts.yaml` defaults).
            "is_modified": false,
            "any_modified": false,
            "has_filename": false,
            "filename": "",
            "document_setup": documentSetupView(.default),
            // No document: every paragraph field at its declared default, as
            // the spec and the reference (row 424); both paragraph dialogs'
            // `init:` read it, and the panel menu opens them without a guard.
            "paragraph_wrappers": paragraphJustificationValues(model: nil),
            "print_preferences": printPreferencesView(.default),
            "artboards_count": 0,
            "next_artboard_name": "Artboard 1",
            "current_artboard_id": NSNull(),
            "current_artboard": [:] as [String: Any],
            "artboards_panel_selection_ids": artboardsPanelSelection,
            "symbols": [] as [Any],
            "selected_concept": NSNull(),
            // Empty, not absent: a `foreach` over a MISSING key and one over an
            // empty list are different failures, and only one of them is quiet.
            "deletable_empty_artboard_ids": [] as [Any],
        ]
    }
    // The panel's commands, and every fact about its selection, are about the
    // selected rows that are showing (runtime_contexts.yaml).
    let layersPanelSelection = layersShowing(m, layersPanelSelection)
    var topLevelLayers: [[String: Any]] = []
    var topLevelLayerPaths: [[String: Any]] = []
    var layerNames: Set<String> = []
    for (i, layer) in m.document.layers.enumerated() {
        let vis: String
        switch layer.visibility {
        case .invisible: vis = "invisible"
        case .outline: vis = "outline"
        case .preview: vis = "preview"
        }
        let pathJson: [String: Any] = ["__path__": [i]]
        topLevelLayers.append([
            "kind": "Layer",
            "name": layer.name ?? "",
            "common": [
                "visibility": vis,
                "locked": layer.locked,
            ],
            "path": pathJson,
            // The layer's own colour (row 53(b)), null when it has none;
            // Layer Options' edit mode reads it through element_at.
            "color": layer.color as Any? ?? NSNull(),
            "print": layer.prints,
            "children": layer.children.map(elementNodeView),
        ])
        topLevelLayerPaths.append(pathJson)
        if let n = layer.name { layerNames.insert(n) }
    }
    var n = 1
    while layerNames.contains("Layer \(n)") { n += 1 }
    let nextLayerName = "Layer \(n)"
    // runtime_contexts.yaml's two layers-panel rollups — "the sole selected
    // layer item is a container (group or layer)" and "at least one selected
    // layer item is a group". Declared there, read by layers.yaml's Enter
    // Isolation Mode / Flatten Artwork rows (and those actions' own
    // `enabled_when`), and built by NO port until the panel-menu
    // `enabled_when` went live and the read census found both unpublished.
    // `tryGetElement`, not `getElement`: a stale path must read false, not
    // trap. Mirrors the Rust `build_active_document_view`.
    let layersPanelSelectionIsContainer: Bool = {
        guard layersPanelSelection.count == 1,
              let e = m.document.tryGetElement(layersPanelSelection[0]) else { return false }
        switch e {
        // Row 854: a Transformed wrapper stays false (grey Enter Isolation
        // Mode) until isolating one has a design of its own; matches
        // `layersStackEffects`, Rust `active_document_view`, and the reference.
        case .group, .layer: return true
        default: return false
        }
    }()
    let layersPanelSelectionHasGroup: Bool = layersPanelSelection.contains { path in
        if case .group = m.document.tryGetElement(path) { return true }
        return false
    }
    // `new_group`'s rollup (row 402, runtime_contexts.yaml): the selection is
    // non-empty, no path in it has length 1 (top level holds layers only, so
    // no Group can go there), and every path has the same parent, the path
    // without its last index: the action's description, "must share the same
    // immediate parent container". Read by layers.yaml's New Group row and
    // the action's own `enabled_when`. It reads the paths' shape only, as the
    // reference and Rust do.
    let layersPanelSelectionGroupable: Bool = {
        guard let parent = layersPanelSelection.first?.dropLast() else { return false }
        // `> 1`, not `!= 1`: a length-0 path is not below top level either
        // (the reference and Rust test length > 1; STATUS-jas row 432).
        return layersPanelSelection.allSatisfy { $0.count > 1 && $0.dropLast() == parent }
    }()
    let topLevelSelected = layersPanelSelection
        .filter { $0.count == 1 }
        .map { $0[0] }
    let newLayerInsertIndex = topLevelSelected.max().map { $0 + 1 }
        ?? m.document.layers.count
    let sortedSelection = m.document.selection.sorted { a, b in
        for (x, y) in zip(a.path, b.path) {
            if x != y { return x < y }
        }
        return a.path.count < b.path.count
    }
    let elementSelection: [[String: Any]] = sortedSelection.map {
        ["__path__": $0.path]
    }
    let artboardsView = artboardsFacts(m.document)
    // THE shared rule (Document/Artboard.swift `currentArtboard`), not a
    // second copy of it — this used to be the only place the rule was
    // written, so every other site that wanted "the current artboard"
    // reached for `artboards.first`.
    let current = currentArtboard(m.document.artboards,
                                  selection: artboardsPanelSelection)
    let currentArtboardJson: [String: Any]
    let currentArtboardId: Any
    if let a = current {
        currentArtboardJson = [
            "id": a.id,
            "name": a.name,
            "x": a.x,
            "y": a.y,
            "width": a.width,
            "height": a.height,
        ]
        currentArtboardId = a.id
    } else {
        currentArtboardJson = [:]
        currentArtboardId = NSNull()
    }
    let nextArtboardName_ = nextArtboardName(m.document.artboards)
    // Symbols view (SYMBOLS.md §8). One row per master in the off-canvas
    // store. `name` is the master's common.name, falling back to a
    // positional "Symbol N" label so every row shows something readable.
    // `usage_count` is the number of live instances of the master — the
    // length of its reverse-dependency list (rdeps) in the dependency
    // index, the same signal that gates the reference-aware delete.
    let depIndex = DependencyIndex.build(m.document)
    let symbolsView: [[String: Any]] = m.document.symbols.enumerated().map { (i, master) in
        let id = master.id ?? ""
        let name = SymbolsPanel.label(i, master)
        let usageCount = depIndex.rdeps[id]?.count ?? 0
        return [
            "id": id,
            "name": name,
            "usage_count": usageCount,
        ]
    }
    let brushedCount = m.document.selection.filter {
        if case .path(let p) = m.document.tryGetElement($0.path),
           let brush = p.strokeBrush, !brush.isEmpty { return true }
        return false
    }.count
    // Brush Options for Selection's seed: the one selected brushed stroke's
    // brush id split at its FIRST `/` into library and slug (the expression
    // language has no split), both null unless exactly one brushed stroke is
    // selected, or for an id with no `/`. Mirrors the reference and Rust.
    var brushLibrary: Any = NSNull(), brushSlug: Any = NSNull()
    if m.document.selection.count == 1, brushedCount == 1, let sel = m.document.selection.first,
       case .path(let p) = m.document.tryGetElement(sel.path),
       let id = p.strokeBrush, let cut = id.firstIndex(of: "/") {
        brushLibrary = String(id[..<cut])
        brushSlug = String(id[id.index(after: cut)...])
    }
    let hidden = hiddenLayers(m.document)
    return [
        "top_level_layers": topLevelLayers,
        "element_tree": elementTree(m.document),
        "top_level_layer_paths": topLevelLayerPaths,
        "next_layer_name": nextLayerName,
        "new_layer_insert_index": newLayerInsertIndex,
        "layers_panel_selection_count": layersPanelSelection.count,
        "layers_panel_selection_showing": layersPanelSelection.map { ["__path__": $0] },
        "layers_panel_selection_in_order": layersPanelSelection
            .sorted { $0.lexicographicallyPrecedes($1) }.map { ["__path__": $0] },
        "layers_panel_selection_outermost": outermostRows(layersPanelSelection).map { ["__path__": $0] },
        "layers_panel_selection_is_container": layersPanelSelectionIsContainer,
        "layers_panel_selection_has_group": layersPanelSelectionHasGroup,
        "layers_panel_selection_groupable": layersPanelSelectionGroupable,
        // The Layers menu's toggle-all labels read these (`layers.yaml`).
        "any_layer_visible": layerFacts(m.document.layers).visible,
        "any_layer_preview": layerFacts(m.document.layers).preview,
        "any_layer_unlocked": layerFacts(m.document.layers).unlocked,
        "has_selection": !m.document.selection.isEmpty,
        "selection_count": m.document.selection.count,
        // How many live references deleting the selection would strand
        // (`runtime_contexts.yaml`); `delete_selection` asks before one.
        "selection_orphan_count": m.document.selection.isEmpty ? 0
            : DependencyIndex.orphanedReferences(m.document, m.document.selection.map(\.path)).count,
        // The same question over the Layers panel's selection (row 327):
        // `delete_layer_selection` asks in its YAML before a delete that
        // strands a live reference, on every route that runs it.
        "layers_panel_selection_orphan_count": layersPanelSelection.isEmpty ? 0
            : DependencyIndex.orphanedReferences(m.document, layersPanelSelection).count,
        "hidden_layers": hidden.map { ["__path__": $0] },
        "hidden_layers_orphan_count": hidden.isEmpty ? 0
            : DependencyIndex.orphanedReferences(m.document, hidden).count,
        // Every master's live instance count (`runtime_contexts.yaml`);
        // `delete_symbol_action` asks before it empties an instance.
        "symbol_usage": symbolUsage(m.document),
        "redefinable_symbols": SymbolsPanel.redefinableSymbols(m.document),
        "selected_instances": SymbolsPanel.selectedInstances(m.document).count,
        "selection_has_stroke_to_outline": Controller.hasStrokeToOutline(m.document),
        "element_selection": elementSelection,
        // The per-document recent colours, the one writable document list
        // (`runtime_contexts.yaml`), which Color and Swatches both read.
        "recent_colors": m.recentColors,
        // Drives the Boolean panel's Expand button: enabled only when at
        // least one selected element is a COMPOUND SHAPE. Not any `.live`:
        // a reference, a recorded and a generated element are live too, and
        // Expand expands none of them (W2b-13b, fork F-I).
        "selection_has_compound_shape": m.document.selection.contains {
            // Use the bounds-checked lookup: a selection may carry a
            // stale path into a since-mutated document. Mirrors Rust's
            // `boolean_host::selection_has_compound_shape`, which is false
            // for a missing element rather than a crash.
            if case .live(.compoundShape) = m.document.tryGetElement($0.path) { return true }
            return false
        },
        // Release and Expand Compound Shape of the menu: they reach through groups.
        "selection_holds_compound_shape": !Controller.selectedCompounds(m.document).isEmpty,
        // The Brushes panel's two gates (W2b-18; BRUSHES.md § Bottom toolbar):
        // a selected element is a brushed stroke when it is a path carrying a
        // non-empty stroke_brush. Only the selected elements are read. Mirrors
        // Rust's `document_views::brushed_stroke_facts`.
        "selection_is_only_text": selectionIsOnlyText(m.document),
        "selection_has_brushed_stroke": brushedCount > 0,
        "selection_drawn_by_brushes": selectionDrawnByBrushes(
            m.document, m.stateStore.getDataPath("brush_libraries") as? [String: Any]
                ?? WorkspaceData.load()?.brushLibraries() ?? [:]),
        "selection_is_single_brushed_stroke": m.document.selection.count == 1 && brushedCount == 1,
        "selection_brush_library": brushLibrary,
        "selection_brush_slug": brushSlug,
        "artboards": artboardsView,
        "artboard_options": [
            "fade_region_outside_artboard": m.document.artboardOptions.fadeRegionOutsideArtboard,
            "update_while_dragging": m.document.artboardOptions.updateWhileDragging,
        ] as [String: Any],
        // The document's save state (`runtime_contexts.yaml`), as the menu
        // context has it (`buildMenuContext`). Until 2026-10-14 only menus saw
        // it, so `close_tab`'s `if active_document.is_modified` was always
        // false and an edited tab closed without the Save Changes prompt.
        // `filename` is the name the tab shows (`Untitled-N` until a save).
        // Mirrors Rust `build_active_document_view`.
        "is_modified": m.isModified,
        // Whether ANY open document has unsaved changes, which `quit` asks
        // (actions.yaml). This view sees one model, so it answers for that one,
        // as Rust's shared `active_document_view` does. Until 2026-10-15 no port
        // built it, so the YAML `quit` never offered to save.
        "any_modified": m.isModified,
        // The selected paragraphs' justification values, which the
        // Justification dialog's `init:` reads (`paragraphJustificationValues`).
        "paragraph_wrappers": paragraphJustificationValues(model: m),
        "has_filename": m.hasFilename,
        "filename": m.filename,
        "document_setup": documentSetupView(m.document.documentSetup),
        "print_preferences": printPreferencesView(m.document.printPreferences),
        "artboards_count": m.document.artboards.count,
        "next_artboard_name": nextArtboardName_,
        "current_artboard_id": currentArtboardId,
        "current_artboard": currentArtboardJson,
        "artboards_panel_selection_ids": artboardsPanelSelection,
        "symbols": symbolsView,
        // Concepts panel Slice 2: the single selected Generated instance's
        // concept (param schema merged with its current values), or null.
        "selected_concept": selectedConceptView(m.document),
        // The ids `delete_empty_artboards` may remove — already filtered by the
        // preserve-position-1 rule, so the action's `foreach` stays a plain
        // mirror of `delete_artboards`. See `deletableEmptyArtboardIds`.
        "deletable_empty_artboard_ids": deletableEmptyArtboardIds(m.document),
    ]
}

/// Build `active_document.selected_concept` (CONCEPTS.md §6.4): null unless
/// exactly one `Generated` concept instance is selected; otherwise
/// `{ concept_id, name, params: [{ name, value, min, max }, …] }` — the
/// concept's registry param schema merged with the instance's current values
/// (instance value if present, else the schema default). Drives the Concepts
/// panel's PARAMS mode. Mirrors Rust `build_selected_concept_view`.
private func selectedConceptView(_ doc: Document) -> Any {
    guard doc.selection.count == 1, let sel = doc.selection.first else { return NSNull() }
    let path = sel.path
    guard case .live(.generated(let gen)) = doc.tryGetElement(path) else { return NSNull() }
    guard let concept = WorkspaceData.load()?.concept(gen.conceptId) else { return NSNull() }
    let name = (concept["name"] as? String) ?? gen.conceptId
    var paramsOut: [[String: Any]] = []
    if let schema = concept["params"] as? [[String: Any]] {
        for p in schema {
            guard let pname = p["name"] as? String else { continue }
            let value: Any = gen.params[pname] ?? p["default"] ?? NSNull()
            var entry: [String: Any] = ["name": pname, "value": value]
            if let mn = p["min"] { entry["min"] = mn }
            if let mx = p["max"] { entry["max"] = mx }
            paramsOut.append(entry)
        }
    }
    // The concept's named operations (CONCEPTS.md §9): id + label + description,
    // so the panel can render a button per operation. Empty when the concept
    // declares no `operations:`. Mirrors Rust `build_selected_concept_view`.
    var operationsOut: [[String: Any]] = []
    if let ops = concept["operations"] as? [[String: Any]] {
        for o in ops {
            guard let oid = o["id"] as? String else { continue }
            operationsOut.append([
                "id": oid,
                "label": (o["label"] as? String) ?? oid,
                "description": (o["description"] as? String) ?? "",
            ])
        }
    }
    // The concept's VIOLATED constraints (CONCEPTS.md §11): evaluate each
    // constraint's `check` over the instance's params; collect the ones that are
    // NOT truthy (`toBool`, the same truthiness `if` uses), in declared order.
    // Advisory + read-only — the panel surfaces these as a warning. Empty when
    // the concept declares no `constraints:` or all hold. Mirrors Rust
    // `build_selected_concept_view`.
    var violationsOut: [[String: Any]] = []
    if let cons = concept["constraints"] as? [[String: Any]] {
        let ctx: [String: Any] = ["param": gen.params]
        for c in cons {
            guard let cid = c["id"] as? String,
                  let check = c["check"] as? String else { continue }
            if !evaluate(check, context: ctx).toBool() {
                violationsOut.append([
                    "id": cid,
                    "message": (c["message"] as? String) ?? "",
                ])
            }
        }
    }
    return [
        "concept_id": gen.conceptId,
        "name": name,
        "params": paramsOut,
        "operations": operationsOut,
        "violations": violationsOut,
    ] as [String: Any]
}

private func documentSetupView(_ s: DocumentSetup) -> [String: Any] {
    return [
        "bleed_top": s.bleedTop,
        "bleed_right": s.bleedRight,
        "bleed_bottom": s.bleedBottom,
        "bleed_left": s.bleedLeft,
        "bleed_uniform": s.bleedUniform,
        "show_images_outline": s.showImagesOutline,
        "highlight_substituted_glyphs": s.highlightSubstitutedGlyphs,
        "grid_size": s.gridSize,
        "grid_color": s.gridColor,
        "paper_color": s.paperColor,
        "simulate_colored_paper": s.simulateColoredPaper,
        "transparency_flattener_preset": s.transparencyFlattenerPreset.rawValue,
        "discard_white_overprint": s.discardWhiteOverprint,
        "page_isolated_blending": s.pageIsolatedBlending,
        "page_knockout_group": s.pageKnockoutGroup,
    ]
}

private func advancedView(_ a: Advanced) -> [String: Any] {
    return [
        "print_as_bitmap": a.printAsBitmap,
        "overprint_flattener_preset": a.overprintFlattenerPreset.rawValue,
    ]
}

private func colorManagementView(_ c: ColorManagement) -> [String: Any] {
    return [
        "document_profile": c.documentProfile,
        "color_handling": c.colorHandling.rawValue,
        "printer_profile": c.printerProfile,
        "rendering_intent": c.renderingIntent.rawValue,
        "preserve_rgb_numbers": c.preserveRgbNumbers,
    ]
}

private func graphicsView(_ g: Graphics) -> [String: Any] {
    return [
        "flatness": g.flatness,
        "font_download": g.fontDownload.rawValue,
        "postscript_level": g.postscriptLevel.rawValue,
        "data_format": g.dataFormat.rawValue,
        "compatible_gradient_printing": g.compatibleGradientPrinting,
        "raster_effects_resolution": g.rasterEffectsResolution,
    ]
}

private func inkOverrideView(_ ink: InkOverride) -> [String: Any] {
    return [
        "name": ink.name,
        "print": ink.print,
        "frequency": ink.frequency,
        "angle": ink.angle,
        "dot_shape": ink.dotShape.rawValue,
    ]
}

private func outputView(_ o: Output) -> [String: Any] {
    return [
        "mode": o.mode.rawValue,
        "emulsion": o.emulsion.rawValue,
        "image_polarity": o.imagePolarity.rawValue,
        "printer_resolution": o.printerResolution,
        "convert_spot_to_process": o.convertSpotToProcess,
        "overprint_black": o.overprintBlack,
        "inks": o.inks.map(inkOverrideView),
    ]
}

private func marksAndBleedView(_ m: MarksAndBleed) -> [String: Any] {
    return [
        "all_printer_marks": m.allPrinterMarks,
        "trim_marks": m.trimMarks,
        "registration_marks": m.registrationMarks,
        "color_bars": m.colorBars,
        "page_information": m.pageInformation,
        "printer_mark_type": m.printerMarkType.rawValue,
        "trim_mark_weight": m.trimMarkWeight,
        "mark_offset": m.markOffset,
        "use_document_bleed": m.useDocumentBleed,
        "bleed_top": m.bleedTop,
        "bleed_right": m.bleedRight,
        "bleed_bottom": m.bleedBottom,
        "bleed_left": m.bleedLeft,
    ]
}

private func printPreferencesView(_ p: PrintPreferences) -> [String: Any] {
    return [
        "preset_name": p.presetName,
        "printer_name": p.printerName ?? NSNull(),
        "copies": p.copies,
        "collate": p.collate,
        "reverse_order": p.reverseOrder,
        "artboard_range_mode": p.artboardRangeMode.rawValue,
        "artboard_range": p.artboardRange,
        "ignore_artboards": p.ignoreArtboards,
        "skip_blank_artboards": p.skipBlankArtboards,
        "media_size": p.mediaSize.rawValue,
        "media_width": p.mediaWidth,
        "media_height": p.mediaHeight,
        "orientation": p.orientation.rawValue,
        "auto_rotate": p.autoRotate,
        "transverse": p.transverse,
        "print_layers": p.printLayers.rawValue,
        "placement_x": p.placementX,
        "placement_y": p.placementY,
        "scaling_mode": p.scalingMode.rawValue,
        "custom_scale": p.customScale,
        "tile_overlap_h": p.tileOverlapH,
        "tile_overlap_v": p.tileOverlapV,
        "tile_range": p.tileRange,
        "marks_and_bleed": marksAndBleedView(p.marksAndBleed),
        "output": outputView(p.output),
        "graphics": graphicsView(p.graphics),
        "color_management": colorManagementView(p.colorManagement),
        "advanced": advancedView(p.advanced),
    ]
}

/// Build the selection-level predicates referenced by yaml
/// expressions (``selection_has_mask``, ``selection_mask_clip``,
/// ``selection_mask_invert``, ``selection_mask_linked``) per
/// OPACITY.md § States / § Document model. Mixed selections count
/// as "no mask"; the mask fields are read from the first selected
/// element's mask, driving "first-wins" bindings on
/// CLIP_CHECKBOX / INVERT_MASK_CHECKBOX / LINK_INDICATOR. Mirrors
/// ``build_selection_predicates`` in ``jas_dioxus``.
public func buildSelectionPredicates(model: Model?) -> [String: Any] {
    guard let m = model else {
        return [
            "selection_has_mask": false,
            "selection_mask_clip": false,
            "selection_mask_invert": false,
            // Default `linked` to true so the LINK_INDICATOR shows
            // the linked glyph when no mask exists — matches the
            // "New masks are linked" spec default.
            "selection_mask_linked": true,
            "editing_target_is_mask": false,
        ]
    }
    let doc = m.document
    let hasMask = selectionHasMask(doc)
    let first = firstMask(doc)
    // OPACITY.md §Preview interactions: `editing_target_is_mask`
    // reflects whether mask-editing mode is active, so
    // OPACITY_PREVIEW / MASK_PREVIEW can show a persistent
    // highlight on the current editing target.
    let editingMask: Bool = {
        if case .mask = m.editingTarget { return true }
        return false
    }()
    return [
        "selection_has_mask": hasMask,
        "selection_mask_clip": first?.clip ?? false,
        "selection_mask_invert": first?.invert ?? false,
        "selection_mask_linked": first?.linked ?? true,
        "editing_target_is_mask": editingMask,
    ]
}

/// The Layers menu's three toggle-all facts over the top-level layers
/// (`runtime_contexts.yaml`): any layer not invisible, any layer in preview,
/// any layer unlocked; all false with no layers. Rust
/// `document_views::layer_facts`, the reference's `_layer_facts`.
func layerFacts(_ layers: [Layer]) -> (visible: Bool, preview: Bool, unlocked: Bool) {
    (layers.contains { $0.visibility != .invisible },
     layers.contains { $0.visibility == .preview },
     layers.contains { !$0.locked })
}

/// `active_document.symbol_usage` (`runtime_contexts.yaml`): every master's id
/// mapped to how many live references target it, 0 for an unused one, so
/// `symbol_usage[id] > 0` reads a number for any master. Empty with no
/// masters. Rust `document_views::symbol_usage`.
func symbolUsage(_ doc: Document) -> [String: Any] {
    if doc.symbols.isEmpty { return [:] }
    let rdeps = DependencyIndex.build(doc).rdeps
    var out: [String: Any] = [:]
    for master in doc.symbols {
        guard let id = master.id else { continue }
        out[id] = rdeps[id]?.count ?? 0
    }
    return out
}

/// `active_document.selection_is_only_text` (runtime_contexts.yaml): something
/// is selected and every leaf of it, at any depth, is a text or a text on a
/// path, which take no gradient. An empty group has no leaf, and a stale
/// selection path counts as nothing. Twin of Rust `selection_is_only_text`.
func selectionIsOnlyText(_ document: Document) -> Bool {
    var texts = 0, others = 0
    for es in document.selection {
        document.tryGetElement(es.path)?.forEachPaintable { leaf in
            switch leaf {
            case .text, .textPath: texts += 1
            default: others += 1
            }
        }
    }
    return texts > 0 && others == 0
}

/// The rows in document order, without those inside another of them. Sorted, a
/// container stands right before all it holds.
private func outermostRows(_ rows: [[Int]]) -> [[Int]] {
    var out: [[Int]] = []
    for row in rows.sorted(by: { $0.lexicographicallyPrecedes($1) }) where !(out.last.map(row.starts(with:)) ?? false) {
        out.append(row)
    }
    return out
}

/// `active_document.hidden_layers` (runtime_contexts.yaml): the layers whose own
/// eye is closed, in document order, without what stands in another of them.
/// Delete Hidden Layers deletes these. The twin of Rust's `hidden_layers`.
func hiddenLayers(_ doc: Document) -> [ElementPath] {
    func walk(_ kids: [Element], _ at: ElementPath) -> [ElementPath] {
        kids.enumerated().flatMap { i, e -> [ElementPath] in
            switch e {
            case .layer(let l): return l.visibility == .invisible ? [at + [i]] : walk(l.children, at + [i])
            case .group(let g): return walk(g.children, at + [i])
            default: return []
            }
        }
    }
    return walk(doc.layers.map { .layer($0) }, [])
}

/// What Shift and a click on the square of the row `clicked` select (LAYERS.md,
/// Clicks on a row): the rows shown from the one last selected to it, that one
/// last, so that the next Shift click begins there too. None of the selected
/// has a row: the clicked one alone. The twin of Rust's `square_range`.
func layersSquareRange(_ rows: [ElementPath], selected: [ElementPath], clicked: ElementPath) -> [ElementPath] {
    guard let to = rows.firstIndex(of: clicked),
          let from = selected.reversed().lazy.compactMap({ rows.firstIndex(of: $0) }).first
    else { return [clicked] }
    return to <= from ? Array(rows[to...from]) : rows[from...to].reversed()
}
