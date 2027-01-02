import Foundation

/// The single op dispatcher — `opApply` (OP_LOG.md §4 / §9, Increment 3b-B).
///
/// STAGED-ASTERISK: this is the promoted, production-shared form of what was the
/// `#if DEBUG` `applyFixtureOp` dispatcher in the cross-language harness. It is
/// the §4 single-path end-state built in the increment that needs it. In 3b-B it
/// is adopted from production for **exactly three replay-safe verbs** —
/// `select_rect`, `copy_selection`, and `move_selection` — which are the ones
/// `captureRecipe` consumes. Those three populate `targets:[common.id]` (Fork 4);
/// EVERY OTHER verb here keeps `targets: []` and is reachable only from the
/// harness (which shims through this module so harness + production share ONE
/// dispatcher and ONE `recordOp` site). The other ~30 `doc.*` production verbs,
/// the AppState-level Layers-panel handlers (Duplicate / Duplicate Artboard),
/// the per-frame drag coalescing, and the full verb unification are explicitly
/// deferred per OP_LOG.md §9.
///
/// Production input must never crash, so every param read is hardened: numbers
/// resolve with a 0.0 default; a missing REQUIRED field (a path, an id, a
/// transform) returns/skips rather than force-unwrapping. The harness fixtures
/// (which always carry well-formed params) replay byte-identically.
///
/// CRITICAL (Swift): `Model.document` is the mutation chokepoint, but it does
/// NOT self-bracket a transaction the way Rust's `edit_document` does. The lazy
/// `beginTxn` here (excluding `select_rect`) is therefore the ONLY safeguard
/// against the subsequent-drag-frame journaling hole — a bare drag frame (no
/// preceding `doc.snapshot`) still opens and records into a transaction, which
/// the batch owner (`runEffects`) names and commits. So ALL THREE journaled-verb
/// paths MUST flow through `opApply`, never a direct `Controller` call.
///
/// Mirrors `jas_dioxus`'s `document/op_apply.rs`.

/// Parse a JSON array of indices into an `ElementPath`. Returns nil if the field
/// is absent or not an array of whole numbers from 0 up (a malformed one skips
/// the op rather than crashing).
private func parsePath(_ v: Any?) -> ElementPath? {
    guard let arr = v as? [Any] else { return nil }
    let path = arr.compactMap { jsonInt($0) }.filter { $0 >= 0 }
    return path.count == arr.count ? path : nil
}

/// Read a string field, or nil if absent / not a string.
private func strField(_ op: [String: Any], _ key: String) -> String? {
    op[key] as? String
}

/// Read an f64 field, defaulting to 0.0 (the non-crashing number form).
private func numField(_ op: [String: Any], _ key: String) -> Double {
    jsonNumber(op[key]) ?? 0.0
}

/// Read a list-of-strings field (the `ids` payload for the artboard move
/// verbs). Non-string entries are dropped; a missing/non-array field yields [].
private func strListField(_ op: [String: Any], _ key: String) -> [String] {
    (op[key] as? [Any])?.compactMap { $0 as? String } ?? []
}

/// Read a usize field (an index), defaulting to 0 (the non-crashing form).
private func uintField(_ op: [String: Any], _ key: String) -> Int {
    max(0, jsonInt(op[key]) ?? 0)
}

/// Parse a `transform` field — a 6-element matrix `[a,b,c,d,e,f]` — into a
/// `Transform`, defaulting to identity when absent or malformed (CONCEPTS.md §10
/// `promote`). Hardened: a wrong-length / non-numeric array is identity, never a
/// crash. Mirrors Rust `parse_transform`.
private func parseTransform(_ v: Any?) -> Transform {
    guard let arr = v as? [Any], arr.count == 6 else { return .identity }
    let m = arr.map { jsonNumber($0) ?? 0.0 }
    return Transform(a: m[0], b: m[1], c: m[2], d: m[3], e: m[4], f: m[5])
}

// MARK: - id-primary op family (OP_LOG.md §5 Fork 4 / RECORDED_ELEMENTS.md)
//
// The id-primary verbs `select_by_ids` / `move_by_ids` / `copy_by_ids` promote
// the recorded-recipe vocabulary (input-addressed, side-effect-free) to a
// first-class op family `opApply` can execute, so a captured recipe IS a
// replayable journal segment (RECORDED_ELEMENTS.md §7) and `captureRecipe`
// collapses to a pass-through. They are ADDITIVE: the selection-relative verbs
// (`select_rect` / `move_selection` / `copy_selection`) keep their params
// VERBATIM (OP_LOG.md §7 — selection is serialized Document state, so the
// byte-gate reproduces it); this is a NEW family, not a params rewrite. The
// decisive property (OP_LOG.md §7 determinism rule): the operand ids come from
// the OP'S OWN PARAMS, never inferred from doc.selection, so snapshot and
// replay apply identical operands and a recorded recipe survives source edits
// with NO selection dependency.
//
// THE BYTE-GATE RECONCILIATION (OP_LOG.md §6, the gate compares
// documentToTestJson INCLUDING selection): the family is committed as the
// canonical PAIR `[select_by_ids, <op>_by_ids]`, AND each `<op>_by_ids` ALSO
// re-establishes the working selection from its OWN ids before mutating. So the
// replayed selection is byte-identical to `[select_rect, move_selection]` for
// the same elements: `select_by_ids` resolves ids to paths and writes
// `ElementSelection.all(path)` in DOCUMENT ORDER (the same order `selectFlat`/
// `select_rect` produces — and the selection serializer sorts by path, so the
// emitted bytes match regardless), then the mutator routes through the SAME
// shared `Controller` body (no divergent second mutation path). Hardened reads:
// an unknown id / a non-array params is SKIPPED, never a crash.

/// Walk the element tree (Group/Layer children only — the SAME descent
/// discipline as the IdIndex builder `collectRefIds`) collecting `(id, path)`
/// for every id-bearing element, in DOCUMENT ORDER. The id-primary selection
/// builder uses this so a `select_by_ids` produces the SAME ordered selection a
/// `select_rect` over the same elements would. Top-level layer ids are NOT
/// resolution targets (mirroring the IdIndex), so the walk starts at each
/// layer's children, exactly like `rebuildIdIndex`. Mirrors Rust
/// `id_paths_in_document_order`.
private func idPathsInDocumentOrder(_ doc: Document) -> [(String, ElementPath)] {
    var out: [(String, ElementPath)] = []
    func walk(_ elem: Element, _ path: ElementPath) {
        if let id = elem.id { out.append((id, path)) }
        switch elem {
        case .group(let g):
            for (i, child) in g.children.enumerated() { walk(child, path + [i]) }
        case .layer(let l):
            for (i, child) in l.children.enumerated() { walk(child, path + [i]) }
        default:
            break
        }
    }
    for (li, layer) in doc.layers.enumerated() {
        for (ci, child) in layer.children.enumerated() {
            walk(child, [li, ci])
        }
    }
    return out
}

/// The SELECTION-ONLY verbs: they change `doc.selection` and nothing else, so
/// they are non-undoable and must stay journal-neutral (no transaction is
/// opened for them). Named ONCE so a new selection verb has one place to
/// register. Mirrors Rust `is_selection_only_verb`.
private func isSelectionOnlyVerb(_ name: String) -> Bool {
    switch name {
    case "select_rect", "select_by_ids", "select_element", "select_path", "select_all",
         "add_to_selection", "set_target_layer":
        return true
    default:
        return false
    }
}

/// Build the selection (in DOCUMENT ORDER) for the elements whose `id` is in
/// `ids`, as `ElementSelection.all(path)` entries. Document order — NOT the
/// order of `ids` — so the result is byte-identical to what `select_rect` would
/// produce for the same set (the byte-gate reconciliation). The canonical-JSON
/// selection serializer no longer normalizes order (LAYER_STRUCTURE.md §10 D6),
/// so this walk being document-ordered is now load-bearing rather than belt-and-
/// braces. An id that resolves to no element is silently dropped (hardened: a
/// stale/unknown id is a skip), and so is one that is locked, or stands in what
/// is locked: an id selects no more than a click does. Mirrors Rust `selection_for_ids`.
private func selectionForIds(_ doc: Document, _ ids: [String]) -> Selection {
    let wanted = Set(ids)
    var sel: Selection = []
    for (id, path) in idPathsInDocumentOrder(doc)
    where wanted.contains(id) && !doc.effectiveLocked(path) {
        sel.append(ElementSelection.all(path))
    }
    return sel
}

/// Resolve `ids` to their selection and write it BY PATH (selection-only,
/// non-undoable — like `select_rect`, this goes through the unbracketed
/// selection write via `Controller.setSelection`). The id-primary
/// `select_by_ids` body, SHARED by the standalone `select_by_ids` op and by
/// `move_by_ids`/`copy_by_ids` (which re-establish the working selection from
/// their own ids before the mutation). Returns the resolved selection ids (in
/// document order) for `targets`. Mirrors Rust `apply_select_by_ids`.
@discardableResult
func applySelectByIds(_ model: Model, _ controller: Controller, _ ids: [String]) -> [String] {
    let selection = selectionForIds(model.document, ids)
    controller.setSelection(selection)
    return selectionToIds(model.document)
}

/// Read a bool field, defaulting to `def`. Distinguishes a JSON bool from a
/// JSON number (JSONSerialization maps both to NSNumber) via `isBool`: a
/// number is NOT a bool and reads as `def`, as the reference's `bool_field`
/// and Rust's `as_bool()` read it. (An `as? Bool` fallback here read a JSON
/// `1` as `true`; row 233.)
private func boolField(_ op: [String: Any], _ key: String, _ def: Bool) -> Bool {
    if let n = op[key] as? NSNumber, n.isBool { return n.boolValue }
    return def
}

/// A REQUIRED bool field, or nil when it is absent or not a JSON bool.
private func requiredBool(_ op: [String: Any], _ key: String) -> Bool? {
    guard let n = op[key] as? NSNumber, n.isBool else { return nil }
    return n.boolValue
}

/// Convert a RESOLVED JSON value (the `value` op param, from
/// JSONSerialization: NSNumber / String / NSNull) into the interpreter `Value`
/// enum. Mirrors serde_json type discrimination: a JSON bool → `.bool`, a JSON
/// number → `.number`, a JSON string → `.string`. A non-matching type yields
/// nil, which the per-field arms treat as "skip" exactly like Rust's
/// `as_bool()`/`as_f64()`/`as_str()` returning None. Used by the print-config
/// and artboard setters so the field-coerce + type-mismatch-skip is
/// byte-identical to the production handler (which builds the same `Value`).
private func jsonToValue(_ v: Any?) -> Value? {
    if let n = v as? NSNumber {
        return n.isBool ? .bool(n.boolValue) : .number(n.doubleValue)
    }
    if let b = v as? Bool { return .bool(b) }
    if let s = v as? String { return .string(s) }
    return nil
}

// MARK: - Print-config field setters (OP_LOG.md §9 Phase P1)
//
// The eight print-config doc.* setters journal real ops through `opApply`. Each
// op carries a RESOLVED `field`/`value` (and `index` for ink) — the value is a
// literal, NOT a YAML expr (replay has no eval context). The mutation routes
// through the SAME `applyPrintPrefField` / `applyMarksAndBleedField` / ...
// helpers (PDF.swift) the production print-dialog handlers (LayersPanel.swift)
// use, so the field-match + type-coerce + write are byte-identical on both
// paths (the checkpoint_equivalence gate, OP_LOG.md §6). A type mismatch (a
// string where a bool is wanted, etc.) SKIPS rather than mutating. Returns
// `true` iff the field matched AND the value coerced — the caller records the op
// only on `true`, so a type-mismatch skip journals nothing.

let PRINT_CONFIG_VERBS: Set<String> = [
    "set_color_management_field",
    "set_document_setup_field",
    "set_graphics_field",
    "set_marks_and_bleed_field",
    "set_output_field",
    "set_output_ink_field",
    "set_print_preferences_field",
    "set_advanced_field",
]

/// Apply one print-config field setter to `model`. `verb` selects which struct;
/// `field` names the field; `val` is the RESOLVED literal; `index` is the ink
/// index (only `set_output_ink_field` reads it). Returns `true` iff the field
/// matched and the value coerced. Mirrors Rust `apply_print_config_field`.
func applyPrintConfigField(
    _ model: Model, verb: String, field: String, val: Value, index: Int
) -> Bool {
    let doc = model.document
    switch verb {
    case "set_print_preferences_field":
        guard let np = applyPrintPrefField(doc.printPreferences, field: field, val: val)
        else { return false }
        model.setDocument(withPrintPreferences(doc, np))
        return true
    case "set_marks_and_bleed_field":
        guard let np = applyMarksAndBleedField(doc.printPreferences, field: field, val: val)
        else { return false }
        model.setDocument(withPrintPreferences(doc, np))
        return true
    case "set_output_field":
        guard let np = applyOutputField(doc.printPreferences, field: field, val: val)
        else { return false }
        model.setDocument(withPrintPreferences(doc, np))
        return true
    case "set_output_ink_field":
        guard let np = applyOutputInkField(doc.printPreferences, index: index, field: field, val: val)
        else { return false }
        model.setDocument(withPrintPreferences(doc, np))
        return true
    case "set_graphics_field":
        guard let np = applyGraphicsField(doc.printPreferences, field: field, val: val)
        else { return false }
        model.setDocument(withPrintPreferences(doc, np))
        return true
    case "set_color_management_field":
        guard let np = applyColorManagementField(doc.printPreferences, field: field, val: val)
        else { return false }
        model.setDocument(withPrintPreferences(doc, np))
        return true
    case "set_advanced_field":
        guard let np = applyAdvancedField(doc.printPreferences, field: field, val: val)
        else { return false }
        model.setDocument(withPrintPreferences(doc, np))
        return true
    case "set_document_setup_field":
        guard let ns = applyDocumentSetupField(doc.documentSetup, field: field, val: val)
        else { return false }
        model.setDocument(withDocumentSetup(doc, ns))
        return true
    default:
        return false
    }
}

/// Apply one document-setup field. Mirrors the `docSetDocumentSetupFieldHandler`
/// switch (LayersPanel.swift) exactly, but at the document layer over a `Value`.
/// Returns the new DocumentSetup, or nil on a type mismatch / unknown field.
private func applyDocumentSetupField(
    _ s: DocumentSetup, field: String, val: Value
) -> DocumentSetup? {
    func num() -> Double? { if case .number(let n) = val { return n }; return nil }
    func bool() -> Bool? { if case .bool(let b) = val { return b }; return nil }
    func str() -> String? { if case .string(let s) = val { return s }; return nil }
    switch field {
    case "bleed_top": guard let n = num() else { return nil }; return _withDocSetup(s, bleedTop: n)
    case "bleed_right": guard let n = num() else { return nil }; return _withDocSetup(s, bleedRight: n)
    case "bleed_bottom": guard let n = num() else { return nil }; return _withDocSetup(s, bleedBottom: n)
    case "bleed_left": guard let n = num() else { return nil }; return _withDocSetup(s, bleedLeft: n)
    case "bleed_uniform": guard let b = bool() else { return nil }; return _withDocSetup(s, bleedUniform: b)
    case "show_images_outline": guard let b = bool() else { return nil }; return _withDocSetup(s, showImagesOutline: b)
    case "highlight_substituted_glyphs": guard let b = bool() else { return nil }; return _withDocSetup(s, highlightSubstitutedGlyphs: b)
    case "simulate_colored_paper": guard let b = bool() else { return nil }; return _withDocSetup(s, simulateColoredPaper: b)
    case "discard_white_overprint": guard let b = bool() else { return nil }; return _withDocSetup(s, discardWhiteOverprint: b)
    case "page_isolated_blending": guard let b = bool() else { return nil }; return _withDocSetup(s, pageIsolatedBlending: b)
    case "page_knockout_group": guard let b = bool() else { return nil }; return _withDocSetup(s, pageKnockoutGroup: b)
    case "grid_size": guard let n = num() else { return nil }; return _withDocSetup(s, gridSize: n)
    case "grid_color": guard let g = str() else { return nil }; return _withDocSetup(s, gridColor: g)
    case "paper_color": guard let g = str() else { return nil }; return _withDocSetup(s, paperColor: g)
    case "transparency_flattener_preset":
        guard let g = str(), let p = FlattenerPreset(rawValue: g) else { return nil }
        return _withDocSetup(s, transparencyFlattenerPreset: p)
    default: return nil
    }
}

/// Rebuild `doc` with a new printPreferences (Document is immutable-by-convention).
private func withPrintPreferences(_ doc: Document, _ pp: PrintPreferences) -> Document {
    Document(layers: doc.layers, symbols: doc.symbols, selectedLayer: doc.selectedLayer,
             selection: doc.selection, artboards: doc.artboards,
             artboardOptions: doc.artboardOptions, documentSetup: doc.documentSetup,
             printPreferences: pp)
}

/// Rebuild `doc` with a new documentSetup.
private func withDocumentSetup(_ doc: Document, _ ds: DocumentSetup) -> Document {
    Document(layers: doc.layers, symbols: doc.symbols, selectedLayer: doc.selectedLayer,
             selection: doc.selection, artboards: doc.artboards,
             artboardOptions: doc.artboardOptions, documentSetup: ds,
             printPreferences: doc.printPreferences)
}

/// Rebuild `doc` with new artboards.
private func withArtboards(_ doc: Document, _ abs: [Artboard]) -> Document {
    Document(layers: doc.layers, symbols: doc.symbols, selectedLayer: doc.selectedLayer,
             selection: doc.selection, artboards: abs,
             artboardOptions: doc.artboardOptions, documentSetup: doc.documentSetup,
             printPreferences: doc.printPreferences)
}

/// Rebuild `doc` with new artboardOptions.
private func withArtboardOptions(_ doc: Document, _ opts: ArtboardOptions) -> Document {
    Document(layers: doc.layers, symbols: doc.symbols, selectedLayer: doc.selectedLayer,
             selection: doc.selection, artboards: doc.artboards,
             artboardOptions: opts, documentSetup: doc.documentSetup,
             printPreferences: doc.printPreferences)
}

/// Rebuild `doc` with new top-level layers (Layer array).
private func withLayers(_ doc: Document, _ layers: [Layer]) -> Document {
    Document(layers: layers, symbols: doc.symbols, selectedLayer: doc.selectedLayer,
             selection: doc.selection, artboards: doc.artboards,
             artboardOptions: doc.artboardOptions, documentSetup: doc.documentSetup,
             printPreferences: doc.printPreferences)
}

// MARK: - Artboard doc.* setters (OP_LOG.md §9 Phase P2/P3)

/// Apply one field of one artboard (by id). `val` is a RESOLVED literal. Returns
/// `true` iff the artboard exists AND the field matched AND the value coerced.
/// Mirrors Rust `apply_set_artboard_field`.
func applySetArtboardField(_ model: Model, id: String, field: String, val: Value) -> Bool {
    var abs = model.document.artboards
    guard let i = abs.firstIndex(where: { $0.id == id }) else { return false }
    guard let updated = applyArtboardFieldValue(abs[i], field: field, val: val) else { return false }
    abs[i] = updated
    model.setDocument(withArtboards(model.document, abs))
    return true
}

/// Apply one RESOLVED field literal to an Artboard, returning the updated
/// artboard (nil on a type mismatch / unknown field). Mirrors the field set +
/// type coercion of Rust `apply_set_artboard_field` / `apply_artboard_field_in_place`.
private func applyArtboardFieldValue(_ ab: Artboard, field: String, val: Value) -> Artboard? {
    func num() -> Double? { if case .number(let n) = val { return n }; return nil }
    func bool() -> Bool? { if case .bool(let b) = val { return b }; return nil }
    func str() -> String? { if case .string(let s) = val { return s }; return nil }
    switch field {
    case "name": guard let s = str() else { return nil }; return ab.with(name: s)
    case "x": guard let n = num() else { return nil }; return ab.with(x: n)
    case "y": guard let n = num() else { return nil }; return ab.with(y: n)
    case "width": guard let n = num() else { return nil }; return ab.with(width: n)
    case "height": guard let n = num() else { return nil }; return ab.with(height: n)
    case "fill": guard let s = str() else { return nil }; return ab.with(fill: ArtboardFill.fromCanonical(s))
    case "show_center_mark": guard let b = bool() else { return nil }; return ab.with(showCenterMark: b)
    case "show_cross_hairs": guard let b = bool() else { return nil }; return ab.with(showCrossHairs: b)
    case "show_video_safe_areas": guard let b = bool() else { return nil }; return ab.with(showVideoSafeAreas: b)
    case "video_ruler_pixel_aspect_ratio": guard let n = num() else { return nil }; return ab.with(videoRulerPixelAspectRatio: n)
    default: return nil
    }
}

/// Apply one document-global artboard-options field (bool only). Returns `true`
/// iff the field matched and the value coerced to a bool. Mirrors Rust
/// `apply_set_artboard_options_field`.
func applySetArtboardOptionsField(_ model: Model, field: String, val: Value) -> Bool {
    guard case .bool(let flag) = val else { return false }
    let o = model.document.artboardOptions
    let newOpts: ArtboardOptions
    switch field {
    case "fade_region_outside_artboard":
        newOpts = ArtboardOptions(fadeRegionOutsideArtboard: flag,
                                  updateWhileDragging: o.updateWhileDragging)
    case "update_while_dragging":
        newOpts = ArtboardOptions(fadeRegionOutsideArtboard: o.fadeRegionOutsideArtboard,
                                  updateWhileDragging: flag)
    default:
        return false
    }
    model.setDocument(withArtboardOptions(model.document, newOpts))
    return true
}

/// Delete the artboard whose id == `id`. Returns `true` iff one was removed (a
/// missing id is a no-op that journals nothing). Mirrors Rust
/// `apply_delete_artboard_by_id`.
func applyDeleteArtboardById(_ model: Model, id: String) -> Bool {
    var abs = model.document.artboards
    let before = abs.count
    abs.removeAll { $0.id == id }
    guard abs.count < before else { return false }
    model.setDocument(withArtboards(model.document, abs))
    return true
}

/// Swap-with-neighbor-skipping-selected for Move Up, in place. Returns `true`
/// iff any swap occurred. Mirrors Rust `move_artboards_up_in_place`.
func moveArtboardsUpInPlace(_ abs: inout [Artboard], _ selectedIds: [String]) -> Bool {
    let selected = Set(selectedIds)
    var changed = false
    var i = 0
    while i < abs.count {
        defer { i += 1 }
        if !selected.contains(abs[i].id) { continue }
        if i == 0 { continue }
        if selected.contains(abs[i - 1].id) { continue }
        abs.swapAt(i - 1, i)
        changed = true
    }
    return changed
}

/// Symmetric Move Down. Returns `true` iff any swap occurred. Mirrors Rust
/// `move_artboards_down_in_place`.
func moveArtboardsDownInPlace(_ abs: inout [Artboard], _ selectedIds: [String]) -> Bool {
    let selected = Set(selectedIds)
    var changed = false
    let n = abs.count
    var i = n - 1
    while i >= 0 {
        defer { i -= 1 }
        if !selected.contains(abs[i].id) { continue }
        if i + 1 >= n { continue }
        if selected.contains(abs[i + 1].id) { continue }
        abs.swapAt(i, i + 1)
        changed = true
    }
    return changed
}

/// The list with the artboards `ids` moved, in the order they stand in, to the
/// place before the artboard at `index` of the list as it is; `index` is the
/// list's length for the end (ARTBOARDS.md, Reordering). An id that names none
/// is passed over. Nil when `index` is no place. Mirrors Rust
/// `move_artboards_to`.
func moveArtboardsTo(_ abs: [Artboard], _ ids: [String], _ index: Int) -> [Artboard]? {
    guard (0...abs.count).contains(index) else { return nil }
    let moving = Set(ids)
    return abs[..<index].filter { !moving.contains($0.id) }
        + abs.filter { moving.contains($0.id) }
        + abs[index...].filter { !moving.contains($0.id) }
}

/// Apply Move Up. Returns `true` iff any swap occurred.
func applyMoveArtboardsUp(_ model: Model, _ ids: [String]) -> Bool {
    var abs = model.document.artboards
    guard moveArtboardsUpInPlace(&abs, ids) else { return false }
    model.setDocument(withArtboards(model.document, abs))
    return true
}

/// Apply Move Down. Returns `true` iff any swap occurred.
func applyMoveArtboardsDown(_ model: Model, _ ids: [String]) -> Bool {
    var abs = model.document.artboards
    guard moveArtboardsDownInPlace(&abs, ids) else { return false }
    model.setDocument(withArtboards(model.document, abs))
    return true
}

/// Append a new artboard with the GIVEN (already-minted) `id`, applying the
/// RESOLVED `fields` overrides on top of the canonical default. `id` is taken
/// VERBATIM — no minting. A type mismatch on a field SKIPS that field. Always an
/// effective change (an artboard is appended). Mirrors Rust `apply_create_artboard`.
func applyCreateArtboard(_ model: Model, id: String, fields: [String: Any]?) {
    var ab = Artboard.defaultWithId(id)
    if let map = fields {
        // Apply fields in a STABLE order (the field set is independent across
        // fields, so the result is order-insensitive; sorting only keeps the
        // application deterministic). Each field coerces via the same path as
        // set_artboard_field; a type mismatch keeps the default.
        for key in map.keys.sorted() {
            if let val = jsonToValue(map[key]), let updated = applyArtboardFieldValue(ab, field: key, val: val) {
                ab = updated
            }
        }
    }
    var abs = model.document.artboards
    abs.append(ab)
    model.setDocument(withArtboards(model.document, abs))
}

/// Clone the artboard whose id == `sourceId`, assign the GIVEN (already-minted)
/// `newId` and `name` VERBATIM, and offset its position by `(ox, oy)`. Returns
/// `true` iff the source existed (a missing source is a no-op). `artwork` names
/// the elements that are copied with it, moved by the same offset
/// (`artworkOnArtboard`); an op without the field copies none, as they were
/// written until 2026-12-29. Mirrors Rust `apply_duplicate_artboard`.
func applyDuplicateArtboard(
    _ model: Model, sourceId: String, newId: String, name: String, ox: Double, oy: Double,
    artwork: Set<[Int]>
) -> Bool {
    var abs = model.document.artboards
    guard let src = abs.first(where: { $0.id == sourceId }) else { return false }
    let dup = Artboard(
        id: newId, name: name, x: src.x + ox, y: src.y + oy,
        width: src.width, height: src.height, fill: src.fill,
        showCenterMark: src.showCenterMark, showCrossHairs: src.showCrossHairs,
        showVideoSafeAreas: src.showVideoSafeAreas,
        videoRulerPixelAspectRatio: src.videoRulerPixelAspectRatio)
    abs.append(dup)
    let doc = model.document
    model.setDocument(doc.replacing(layers: layersWithCopies(doc, artwork, dx: ox, dy: oy), artboards: abs))
    return true
}

// MARK: - Structural tree-mutation verbs (OP_LOG.md §9 Phase P4)
//
// The two INSERTING verbs use the VALUE-IN-OP strategy at full strength
// (OP_LOG.md §7): the op carries the ENTIRE element to insert as LITERAL serde
// JSON in the params. On replay `parseSerdeElement` deserializes the element
// from that serde-externally-tagged JSON ({"Rect": {...}} / {"Layer": {...}})
// and inserts it BYTE-IDENTICALLY; the element keeps whatever id it had. A
// malformed/absent element or path SKIPS rather than crashing.

/// Deserialize the `element` op param (Rust serde externally-tagged JSON) into
/// an `Element`. Returns nil if the field is absent or is not a recognized
/// variant (a malformed payload skips the op rather than crashing). Mirrors
/// Rust `parse_element` (which uses `serde_json::from_value::<Element>`).
///
/// Swift has no derived Codable for the externally-tagged `Element`, so this
/// converts the serde shape to the canonical test_json flat shape `parseElement`
/// already consumes, then delegates. Only the variants the fixtures carry (Rect,
/// Layer) are mapped; an unknown tag returns nil.
///
/// VALUE-IN-OP — production fast path (OP_LOG.md §9): the cross-language fixtures
/// carry `element` as a serde-externally-tagged `[String: Any]` dict (the
/// portable, disk-shareable form Rust emits via `serde_json::to_value`); the
/// SWIFT production handlers (`doc.insert_after` / `doc.insert_at`) already hold
/// an in-memory `Element` (Swift lacks a serde ENCODER, only the decoder below),
/// so they pass that `Element` VERBATIM under the SAME `element` key. This fast
/// path returns it directly — additive and fixture-neutral (a fixture never
/// stores a Swift `Element` value), so the byte-gated dispatch arms are
/// unchanged. The in-process journal replays the same `[String: Any]` op dict
/// (which holds the `Element`), so checkpoint_equivalence holds in-process.
func parseSerdeElement(_ op: [String: Any]) -> Element? {
    if let e = op["element"] as? Element { return e }
    guard let el = op["element"] as? [String: Any] else { return nil }
    guard let dict = serdeElementToTestJson(el) else { return nil }
    return parseElement(dict)
}

/// Convert a Rust serde externally-tagged element JSON (`{"Rect": {...}}`,
/// `{"Layer": {...}}`, `{"Group": {...}}`) into the canonical test_json flat
/// dict that `parseElement` consumes. Returns nil for an unrecognized variant
/// tag (a malformed payload skips the op). Only the variants the shared
/// structural fixtures carry are mapped (Rect, Layer, Group + nested children).
private func serdeElementToTestJson(_ el: [String: Any]) -> [String: Any]? {
    guard let (tag, body) = el.first, let fields = body as? [String: Any] else { return nil }
    switch tag {
    case "Rect":
        var d = serdeCommonToTestJson(fields["common"] as? [String: Any])
        d["type"] = "rect"
        d["x"] = fields["x"]; d["y"] = fields["y"]
        d["width"] = fields["width"]; d["height"] = fields["height"]
        d["rx"] = fields["rx"]; d["ry"] = fields["ry"]
        if let fill = serdeFillToTestJson(fields["fill"]) { d["fill"] = fill }
        if let stroke = serdeStrokeToTestJson(fields["stroke"]) { d["stroke"] = stroke }
        return d
    case "Layer":
        var d = serdeCommonToTestJson(fields["common"] as? [String: Any])
        d["type"] = "layer"
        d["children"] = serdeChildrenToTestJson(fields["children"])
        return d
    case "Group":
        var d = serdeCommonToTestJson(fields["common"] as? [String: Any])
        d["type"] = "group"
        d["children"] = serdeChildrenToTestJson(fields["children"])
        return d
    default:
        return nil
    }
}

/// Convert a serde `common` block to the test_json flat common fields.
private func serdeCommonToTestJson(_ common: [String: Any]?) -> [String: Any] {
    var d: [String: Any] = [:]
    guard let c = common else { return d }
    d["opacity"] = c["opacity"]
    d["locked"] = c["locked"]
    // serde Visibility is PascalCase ("Preview"); test_json wants lowercase.
    if let v = c["visibility"] as? String { d["visibility"] = v.lowercased() }
    if let t = c["transform"] { d["transform"] = t }   // null or {a..f} (same shape)
    if let name = c["name"] { d["name"] = name }
    if let id = c["id"] { d["id"] = id }
    return d
}

/// Convert a serde Fill (`{"color": {"Rgb": {r,g,b,a}}, "opacity": ...}`) to the
/// test_json shape (`{"color": {r,g,b,a,space:"rgb"}, "opacity": ...}`).
private func serdeFillToTestJson(_ v: Any?) -> [String: Any]? {
    guard let f = v as? [String: Any] else { return nil }
    var out: [String: Any] = [:]
    if let color = serdeColorToTestJson(f["color"]) { out["color"] = color }
    out["opacity"] = f["opacity"]
    return out
}

/// Convert a serde Stroke to the test_json stroke shape.
private func serdeStrokeToTestJson(_ v: Any?) -> [String: Any]? {
    guard let s = v as? [String: Any] else { return nil }
    var out: [String: Any] = [:]
    if let color = serdeColorToTestJson(s["color"]) { out["color"] = color }
    out["width"] = s["width"]
    if let lc = s["linecap"] as? String { out["linecap"] = lc }
    if let lj = s["linejoin"] as? String { out["linejoin"] = lj }
    out["opacity"] = s["opacity"]
    return out
}

/// Convert a serde Color (`{"Rgb": {r,g,b,a}}` / `{"Hsb": {...}}` /
/// `{"Cmyk": {...}}`) to the test_json shape (flat with a `space` key).
private func serdeColorToTestJson(_ v: Any?) -> [String: Any]? {
    guard let c = v as? [String: Any], let (tag, body) = c.first,
          var fields = body as? [String: Any] else { return nil }
    switch tag {
    case "Rgb": fields["space"] = "rgb"
    case "Hsb": fields["space"] = "hsb"
    case "Cmyk": fields["space"] = "cmyk"
    default: return nil
    }
    return fields
}

/// Convert a serde children array (of externally-tagged elements) to a test_json
/// children array (flat dicts). A child that fails to convert is dropped.
private func serdeChildrenToTestJson(_ v: Any?) -> [[String: Any]] {
    guard let arr = v as? [[String: Any]] else { return [] }
    return arr.compactMap { serdeElementToTestJson($0) }
}

/// The element's common.id, or nil. For `targets` (Fork 4 merge metadata).
private func elementId(_ el: Element) -> String? { el.id }

private func remapPathAfterDelete(_ path: ElementPath, _ delPath: ElementPath) -> ElementPath? {
    if path.starts(with: delPath) { return nil }
    guard let d = delPath.last else { return path }
    let parent = Array(delPath.dropLast())
    let k = parent.count
    if path.count > k && path.starts(with: parent) && path[k] > d {
        var out = path
        out[k] -= 1
        return out
    }
    return path
}

private func remapPathAfterInsert(_ path: ElementPath, _ parent: ElementPath, _ index: Int) -> ElementPath {
    let k = parent.count
    if path.count > k && path.starts(with: parent) && path[k] >= index {
        var out = path
        out[k] += 1
        return out
    }
    return path
}

/// Map from old document paths to new document paths after a structural edit,
/// with an exact ``inverse()`` for undo. Mirrors Rust `op_apply::PathRemap`.
public enum PathRemap: Sendable {
    case delete(delPath: ElementPath)
    case insert(parent: ElementPath, index: Int)
    case unpackGroup(path: ElementPath, childCount: Int)
    case rewrapGroup(path: ElementPath, childCount: Int)
    case unpackWrappedGroup(path: ElementPath, target: ElementPath, childCount: Int)
    case rewrapWrappedGroup(path: ElementPath, target: ElementPath, childCount: Int)
    case wrapInGroup(removed: [ElementPath], deletedRev: [ElementPath], insertParent: ElementPath, insertIndex: Int)
    case unwrapGroup(removed: [ElementPath], deletedRev: [ElementPath], insertParent: ElementPath, insertIndex: Int)
    case wrapInLayer(removed: [ElementPath], deletedRev: [ElementPath], newLayerIndex: Int)
    case unwrapLayer(removed: [ElementPath], deletedRev: [ElementPath], newLayerIndex: Int)
    case moveElements(roots: [ElementPath], at: ElementPath, index: Int)
    case unmoveElements(roots: [ElementPath], at: ElementPath, index: Int)
    case deleteMany(deletedPaths: [ElementPath])
    case undeleteMany(deletedPaths: [ElementPath])
    case insertMany(insertedPaths: [ElementPath])
    case uninsertMany(insertedPaths: [ElementPath])
    case sequence([PathRemap])
    case clearAll
    case clearSubtree(path: ElementPath)

    /// Exact inverse map for undo.
    public func inverse() -> PathRemap {
        switch self {
        case .delete(let delPath):
            guard let d = delPath.last else { return self }
            return .insert(parent: Array(delPath.dropLast()), index: d)
        case .insert(let parent, let index):
            return .delete(delPath: parent + [index])
        case .unpackGroup(let path, let childCount):
            return .rewrapGroup(path: path, childCount: childCount)
        case .rewrapGroup(let path, let childCount):
            return .unpackGroup(path: path, childCount: childCount)
        case .unpackWrappedGroup(let path, let target, let childCount):
            return .rewrapWrappedGroup(path: path, target: target, childCount: childCount)
        case .rewrapWrappedGroup(let path, let target, let childCount):
            return .unpackWrappedGroup(path: path, target: target, childCount: childCount)
        case .wrapInGroup(let removed, let deletedRev, let insertParent, let insertIndex):
            return .unwrapGroup(removed: removed, deletedRev: deletedRev, insertParent: insertParent, insertIndex: insertIndex)
        case .unwrapGroup(let removed, let deletedRev, let insertParent, let insertIndex):
            return .wrapInGroup(removed: removed, deletedRev: deletedRev, insertParent: insertParent, insertIndex: insertIndex)
        case .wrapInLayer(let removed, let deletedRev, let newLayerIndex):
            return .unwrapLayer(removed: removed, deletedRev: deletedRev, newLayerIndex: newLayerIndex)
        case .unwrapLayer(let removed, let deletedRev, let newLayerIndex):
            return .wrapInLayer(removed: removed, deletedRev: deletedRev, newLayerIndex: newLayerIndex)
        case .moveElements(let roots, let at, let index):
            return .unmoveElements(roots: roots, at: at, index: index)
        case .unmoveElements(let roots, let at, let index):
            return .moveElements(roots: roots, at: at, index: index)
        case .deleteMany(let deletedPaths):
            return .undeleteMany(deletedPaths: deletedPaths)
        case .undeleteMany(let deletedPaths):
            return .deleteMany(deletedPaths: deletedPaths)
        case .insertMany(let insertedPaths):
            return .uninsertMany(insertedPaths: insertedPaths)
        case .uninsertMany(let insertedPaths):
            return .insertMany(insertedPaths: insertedPaths)
        case .sequence(let steps):
            return .sequence(steps.reversed().map { $0.inverse() })
        case .clearAll:
            return .clearAll
        case .clearSubtree(let path):
            return .clearSubtree(path: path)
        }
    }

    /// Map an old document path to its new path, or `nil` if deleted.
    public func mapPath(_ path: ElementPath) -> ElementPath? {
        switch self {
        case .delete(let delPath):
            return remapPathAfterDelete(path, delPath)
        case .insert(let parent, let index):
            return remapPathAfterInsert(path, parent, index)
        case .unpackGroup(let gpath, let childCount):
            guard let g = gpath.last else { return path }
            if path == gpath { return nil }
            let parent = Array(gpath.dropLast())
            let k = parent.count
            if path.count > gpath.count && path.starts(with: gpath) {
                return parent + [g + path[k + 1]] + path.dropFirst(k + 2)
            }
            if path.count > k && path.starts(with: parent) && path[k] > g {
                var out = path
                out[k] = out[k] - 1 + childCount
                return out
            }
            return path
        case .rewrapGroup(let gpath, let childCount):
            guard let g = gpath.last else { return path }
            let parent = Array(gpath.dropLast())
            let k = parent.count
            if path.count > k && path.starts(with: parent) {
                if path[k] >= g && path[k] < g + childCount {
                    return gpath + [path[k] - g] + path.dropFirst(k + 1)
                }
                if path[k] >= g + childCount {
                    var out = path
                    out[k] = out[k] + 1 - childCount
                    return out
                }
            }
            return path
        case .unpackWrappedGroup(let gpath, let target, let childCount):
            guard let g = target.last else { return path }
            let parent = Array(target.dropLast())
            let k = parent.count
            if path.count > gpath.count && path.starts(with: gpath) {
                return parent + [g + path[gpath.count]] + path.dropFirst(gpath.count + 1)
            }
            if path.count >= target.count && path.starts(with: target) {
                return nil
            }
            if path.count > k && path.starts(with: parent) && path[k] > g {
                var out = path
                out[k] = out[k] - 1 + childCount
                return out
            }
            return path
        case .rewrapWrappedGroup(let gpath, let target, let childCount):
            guard let g = target.last else { return path }
            let parent = Array(target.dropLast())
            let k = parent.count
            if path.count > k && path.starts(with: parent) {
                if path[k] >= g && path[k] < g + childCount {
                    return gpath + [path[k] - g] + path.dropFirst(k + 1)
                }
                if path[k] >= g + childCount {
                    var out = path
                    out[k] = out[k] + 1 - childCount
                    return out
                }
            }
            return path
        case .wrapInGroup(let removed, let deletedRev, let insertParent, let insertIndex):
            let groupPath = insertParent + [insertIndex]
            for (j, r) in removed.enumerated() {
                if path.starts(with: r) {
                    return groupPath + [j] + path.dropFirst(r.count)
                }
            }
            var q = path
            for d in deletedRev {
                guard let next = remapPathAfterDelete(q, d) else { return nil }
                q = next
            }
            return remapPathAfterInsert(q, insertParent, insertIndex)
        case .unwrapGroup(let removed, let deletedRev, let insertParent, let insertIndex):
            let groupPath = insertParent + [insertIndex]
            if path == groupPath { return nil }
            if path.count > groupPath.count && path.starts(with: groupPath) {
                let j = path[groupPath.count]
                guard j >= 0 && j < removed.count else { return nil }
                return removed[j] + path.dropFirst(groupPath.count + 1)
            }
            guard var q = remapPathAfterDelete(path, groupPath) else { return nil }
            for d in deletedRev.reversed() {
                if let idx = d.last {
                    q = remapPathAfterInsert(q, Array(d.dropLast()), idx)
                }
            }
            return q
        case .wrapInLayer(let removed, let deletedRev, let newLayerIndex):
            for (j, r) in removed.enumerated() {
                if path.starts(with: r) {
                    return [newLayerIndex, j] + path.dropFirst(r.count)
                }
            }
            var q = path
            for d in deletedRev {
                guard let next = remapPathAfterDelete(q, d) else { return nil }
                q = next
            }
            return q
        case .unwrapLayer(let removed, let deletedRev, let newLayerIndex):
            let layerPath = [newLayerIndex]
            if path == layerPath { return nil }
            if path.count >= 2 && path[0] == newLayerIndex {
                let j = path[1]
                guard j >= 0 && j < removed.count else { return nil }
                return removed[j] + path.dropFirst(2)
            }
            guard var q = remapPathAfterDelete(path, layerPath) else { return nil }
            for d in deletedRev.reversed() {
                if let idx = d.last {
                    q = remapPathAfterInsert(q, Array(d.dropLast()), idx)
                }
            }
            return q
        case .moveElements(let roots, let at, let index):
            let k = at.count
            for (j, r) in roots.enumerated() {
                if path.starts(with: r) {
                    return at + [index + j] + path.dropFirst(r.count)
                }
            }
            var q = path
            for r in roots.reversed() {
                guard let next = remapPathAfterDelete(q, r) else { return nil }
                q = next
            }
            if q.count > k && q.starts(with: at) && q[k] >= index {
                q[k] += roots.count
            }
            return q
        case .unmoveElements(let roots, let at, let index):
            let landed = (0..<roots.count).map { at + [index + $0] }
            for (j, lp) in landed.enumerated() {
                if path.starts(with: lp) {
                    return roots[j] + path.dropFirst(lp.count)
                }
            }
            var q = path
            for lp in landed.reversed() {
                guard let next = remapPathAfterDelete(q, lp) else { return nil }
                q = next
            }
            for r in roots {
                if let idx = r.last {
                    q = remapPathAfterInsert(q, Array(r.dropLast()), idx)
                }
            }
            return q
        case .deleteMany(let deletedPaths):
            var q = path
            for d in deletedPaths {
                guard let next = remapPathAfterDelete(q, d) else { return nil }
                q = next
            }
            return q
        case .undeleteMany(let deletedPaths):
            var q = path
            for d in deletedPaths.reversed() {
                if let idx = d.last {
                    q = remapPathAfterInsert(q, Array(d.dropLast()), idx)
                }
            }
            return q
        case .insertMany(let insertedPaths):
            var q = path
            for ip in insertedPaths {
                if let idx = ip.last {
                    q = remapPathAfterInsert(q, Array(ip.dropLast()), idx)
                }
            }
            return q
        case .uninsertMany(let insertedPaths):
            var q = path
            for ip in insertedPaths.reversed() where !ip.isEmpty {
                guard let next = remapPathAfterDelete(q, ip) else { return nil }
                q = next
            }
            return q
        case .sequence(let steps):
            var q = path
            for step in steps {
                guard let next = step.mapPath(q) else { return nil }
                q = next
            }
            return q
        case .clearAll:
            return nil
        case .clearSubtree(let prefix):
            return path.starts(with: prefix) ? nil : path
        }
    }
}

private func moveElementsRemap(
    _ doc: Document, _ paths: [ElementPath], _ parent: ElementPath, _ index: Int
) -> PathRemap {
    func panelRow(_ p: ElementPath) -> ElementPath {
        if p.count > 1 {
            for n in 1..<p.count {
                let pref = Array(p.prefix(n))
                if case .live(.transformed)? = doc.tryGetElement(pref) { return pref }
            }
        }
        return p
    }
    var named = paths.map(panelRow).sorted { $0.lexicographicallyPrecedes($1) }
    var unique: [ElementPath] = []
    for p in named {
        if unique.last != p { unique.append(p) }
    }
    named = unique
    var roots: [ElementPath] = []
    for p in named {
        if !roots.contains(where: { p.starts(with: $0) }) {
            roots.append(p)
        }
    }
    let parentRow = parent.isEmpty ? [] : panelRow(parent)
    let at: ElementPath = parentRow.enumerated().map { (k, i) in
        let before = roots.filter { $0.count == k + 1 && Array($0.prefix(k)) == Array(parentRow.prefix(k)) && $0[k] < i }.count
        return i - before
    }
    return .moveElements(roots: roots, at: at, index: index)
}

/// Carry `oldDoc.selection` and `oldDoc.selectedLayer` onto `newDoc` via
/// `remap`: surviving selected elements keep their new paths, deleted ones
/// leave the selection, and `selectedLayer` tracks its top-level layer
/// (clamped if that layer was deleted). What has come into a selected container
/// is selected with it and loses its own entry. Returns `(updatedDoc, remap)`.
/// Mirrors Rust `remap_selection_and_layer`.
func remapSelectionAndLayer(
    _ oldDoc: Document,
    _ newDoc: Document,
    _ remap: PathRemap
) -> (Document, PathRemap) {
    let newSel = oldDoc.selection.compactMap { es -> ElementSelection? in
        guard let mapped = remap.mapPath(es.path) else { return nil }
        return ElementSelection(path: mapped, kind: es.kind)
    }
    let newLayer: Int
    if newDoc.layers.isEmpty {
        newLayer = 0
    } else {
        let maxLayer = newDoc.layers.count - 1
        if let mapped = remap.mapPath([oldDoc.selectedLayer]), let top = mapped.first {
            newLayer = min(top, maxLayer)
        } else {
            newLayer = min(oldDoc.selectedLayer, maxLayer)
        }
    }
    return (newDoc.replacing(selectedLayer: newLayer, selection: outermost(newSel)), remap)
}

/// Delete the element at `path`. Returns (changed, targets): `changed` is false
/// (no-op) when the path resolves to nothing. Mirrors Rust
/// `apply_delete_element_at`.
func applyDeleteElementAt(_ model: Model, _ path: ElementPath) -> (Bool, [String]) {
    let doc = model.document
    guard let existing = doc.tryGetElement(path) else { return (false, []) }
    let targets = elementId(existing).map { [$0] } ?? []
    let actualDel = doc.deletionTarget(path)
    let (newDoc, remap) = remapSelectionAndLayer(
        doc, doc.deleteElement(path), .delete(delPath: actualDel)
    )
    model.editDocument(newDoc, remap: remap)
    return (true, targets)
}

/// Delete every currently-selected element. Returns the pre-deletion selection
/// ids and `true` iff the selection was non-empty. Mirrors Rust
/// `apply_delete_selection`.
func applyDeleteSelection(_ model: Model) -> (Bool, [String]) {
    let doc = model.document
    if doc.selection.isEmpty { return (false, []) }
    let targets = selectionToIds(doc)
    let sortedPaths = Set(
        doc.selection.filter { doc.tryGetElement($0.path) != nil }.map { doc.deletionTarget($0.path) }
    )
        .sorted { $0.lexicographicallyPrecedes($1) }.reversed()
    var sim = doc
    var deleted: [ElementPath] = []
    for path in sortedPaths where sim.tryGetElement(path) != nil {
        let actual = sim.deletionTarget(path)
        sim = sim.deleteElement(path)
        deleted.append(actual)
    }
    model.editDocument(doc.deleteSelection(), remap: .deleteMany(deletedPaths: deleted))
    return (true, targets)
}

/// Insert `element` immediately after the element at `path` (value-in-op). Returns
/// the inserted element's id (if any) for targets. Mirrors Rust
/// `apply_insert_element_after`.
func applyInsertElementAfter(_ model: Model, _ path: ElementPath, _ element: Element) -> [String] {
    let targets = elementId(element).map { [$0] } ?? []
    let doc = model.document
    let newDoc = doc.insertElementAfter(path, element: element)
    if let last = path.last {
        let parent = Array(path.dropLast())
        let parentLen: Int? = parent.isEmpty
            ? doc.layers.count
            : doc.tryGetElement(parent)?.members?.count
        if let len = parentLen {
            let insIdx = min(max(0, last + 1), len)
            let (remapped, remap) = remapSelectionAndLayer(
                doc, newDoc, .insert(parent: parent, index: insIdx)
            )
            model.editDocument(remapped, remap: remap)
        } else {
            model.editDocument(newDoc)
        }
    } else {
        model.editDocument(newDoc)
    }
    return targets
}

/// Insert `element` at `index` under `parentPath` (an empty parentPath inserts
/// into the top-level layers array). Mirrors Rust `apply_insert_element_at`.
func applyInsertElementAt(
    _ model: Model, _ parentPath: ElementPath, _ index: Int, _ element: Element
) -> [String] {
    let targets = elementId(element).map { [$0] } ?? []
    let doc = model.document
    if parentPath.isEmpty {
        // Top-level layers insert. The element must be a Layer; if it is not,
        // this mirrors Rust's `layers.insert` over an Element vec — but Swift's
        // top level is [Layer], so a non-layer top-level insert is a no-op (the
        // fixtures always carry a Layer for an empty parent_path).
        guard case .layer(let l) = element else { return targets }
        var layers = doc.layers
        let idx = min(max(0, index), layers.count)
        layers.insert(l, at: idx)
        let (newDoc, remap) = remapSelectionAndLayer(
            doc, withLayers(doc, layers), .insert(parent: [], index: idx)
        )
        model.editDocument(newDoc, remap: remap)
    } else {
        let parentLen = doc.tryGetElement(parentPath)?.members?.count
        let newDoc = insertElementAtPath(doc, parentPath, index, element)
        if let len = parentLen {
            let actualIdx = min(max(0, index), len)
            let (remapped, remap) = remapSelectionAndLayer(
                doc, newDoc, .insert(parent: parentPath, index: actualIdx)
            )
            model.editDocument(remapped, remap: remap)
        } else {
            model.editDocument(newDoc)
        }
    }
    return targets
}

/// Insert `element` at `parentPath + [index]`. Builds the target insertion path
/// (parent path plus the final index) and delegates to the document's
/// path-addressed insert. Mirrors Rust's
/// `new_doc.insert_element_at(&insert_path, element)` for the non-empty parent.
/// Depth-aware insert: place `element` at `index` within the container at
/// `parentPath`, at any nesting depth. Internal rather than private because
/// `Controller.groupSelection` needs it: it previously inserted straight into
/// `layers[path[0]].children`, discarding every path component past the
/// second, so grouping a selection inside a Group placed the new group one
/// level too high and stranded the emptied container. Rust's counterpart is
/// `insert_at_in_children`, which recurses on `&path[1..]`.
func insertElementAtPath(
    _ doc: Document, _ parentPath: ElementPath, _ index: Int, _ element: Element
) -> Document {
    // Resolve the parent container's child count to clamp the index, then insert
    // by inserting-after the element currently at (index-1), or prepending when
    // index == 0. The Document exposes insertElementAfter (path-addressed); we
    // synthesize an insert-at by reusing it on the sibling, falling back to a
    // rebuild of the parent's children when index == 0.
    let children = childrenOfPath(doc, parentPath)
    let clamped = min(max(0, index), children.count)
    if clamped == 0 {
        // Prepend: insert before the current first child. With no children, the
        // parent is empty — insert as the parent's sole child.
        if children.isEmpty {
            return setChildrenOfPath(doc, parentPath, [element])
        }
        var newChildren = children
        newChildren.insert(element, at: 0)
        return setChildrenOfPath(doc, parentPath, newChildren)
    }
    var newChildren = children
    newChildren.insert(element, at: clamped)
    return setChildrenOfPath(doc, parentPath, newChildren)
}

/// The children of an element if it is a container (Group / Layer / live
/// compound), else []. Local mirror of Document's private `childrenOf`.
private func containerChildren(_ elem: Element) -> [Element] {
    switch elem {
    case .group(let g): return g.children
    case .layer(let l): return l.children
    case .live(.compoundShape(let c)): return c.operands
    default: return []
    }
}

/// The children of the container at `path` (a Layer or Group). An empty path
/// addresses the top-level layers (returned as `.layer` elements).
func childrenOfPath(_ doc: Document, _ path: ElementPath) -> [Element] {
    if path.isEmpty { return doc.layers.map { .layer($0) } }
    return containerChildren(doc.getElement(path))
}

/// Rebuild a container element with `newChildren` (Group / Layer). Other element
/// types are returned unchanged.
private func withContainerChildren(_ elem: Element, _ newChildren: [Element]) -> Element {
    switch elem {
    case .group(let g): return .group(g.withChildren(newChildren))
    case .layer(let l): return .layer(l.withChildren(newChildren))
    default: return elem
    }
}

/// Rebuild the document with the container at `path` carrying `newChildren`.
func setChildrenOfPath(_ doc: Document, _ path: ElementPath, _ newChildren: [Element]) -> Document {
    if path.isEmpty {
        let layers: [Layer] = newChildren.compactMap { if case .layer(let l) = $0 { return l }; return nil }
        return withLayers(doc, layers)
    }
    let container = doc.getElement(path)
    let rebuilt = withContainerChildren(container, newChildren)
    return doc.replaceElement(path, with: rebuilt)
}

// MARK: - Group/layer wrapping verbs (OP_LOG.md §9 Phase P5)
//
// Each is a MULTI-STEP mutation (collect elements at paths, reverse-delete them,
// build a container, insert it) that replays as ONE deterministic op. The op
// carries the RESOLVED plain index-array `paths` and (wrap_in_layer) the
// RESOLVED `name` LITERAL plus an optional value-in-op `id`.

/// Parse the `paths` op param (a JSON array of index arrays) into `[ElementPath]`.
/// Returns nil if absent or not an array-of-int-arrays (a malformed payload skips
/// the op). An empty top-level array yields `[]` (the caller treats as no-op).
/// Mirrors Rust `parse_path_list`.
private func parsePathList(_ v: Any?) -> [ElementPath]? {
    guard let arr = v as? [Any] else { return nil }
    let out = arr.compactMap { parsePath($0) }
    return out.count == arr.count ? out : nil
}

/// Collect (in sorted document order) clones of the elements at `paths`, plus
/// their ids. Returns (children, childIds, sortedPaths). A path that resolves to
/// nothing is silently dropped. Mirrors Rust `collect_children_for_wrap`.
private func collectChildrenForWrap(
    _ doc: Document, _ paths: [ElementPath]
) -> ([Element], [String], [ElementPath]) {
    let sorted = paths
        .filter { doc.tryGetElement($0) != nil }
        .map { doc.deletionTarget($0) }
        .sorted { $0.lexicographicallyPrecedes($1) }
    var children: [Element] = []
    var ids: [String] = []
    var resolved: [ElementPath] = []
    for p in sorted {
        if resolved.contains(where: { p.starts(with: $0) }) { continue }
        if let elem = doc.tryGetElement(p) {
            if let id = elementId(elem) { ids.append(id) }
            children.append(elem)
            resolved.append(p)
        }
    }
    return (children, ids, resolved)
}

/// Where the topmost of `sorted` (paths in document order, none inside another)
/// stands once all of them are deleted: the place of the group that takes them.
/// A deleted path shifts component `k` of the topmost's own path exactly when it
/// is a direct child of the same container with a smaller index. Mirrors Rust
/// `place_of_the_topmost`.
func placeOfTheTopmost(_ doc: Document, _ sorted: [ElementPath]) -> ElementPath {
    let deleted = Set(sorted.map { doc.deletionTarget($0) })
    guard let front = deleted.max(by: { $0.lexicographicallyPrecedes($1) }) else { return [] }
    var place = front
    for k in front.indices {
        place[k] -= deleted.filter { d in
            d != front && d.count == k + 1 && d.prefix(k) == front.prefix(k) && d[k] < front[k]
        }.count
    }
    return place
}

/// Wrap the elements at `paths` in a new Group, inserting it at the TOPMOST
/// source's place, in that one's container. Optional value-in-op `id`. Returns (changed, targets). Mirrors
/// Rust `apply_wrap_in_group`.
func applyWrapInGroup(_ model: Model, _ paths: [ElementPath], _ id: String?) -> (Bool, [String]) {
    let doc = model.document
    let (children, childIds, sorted) = collectChildrenForWrap(doc, paths)
    if children.isEmpty { return (false, []) }
    // Where the topmost stood: below what lay above it, above what lay between.
    let place = placeOfTheTopmost(doc, sorted)
    guard let insertIndex = place.last else { return (false, []) }
    let insertParent = Array(place.dropLast())
    // Reverse-delete the sources (descending paths keep indices valid).
    var newDoc = doc
    var deletedRev: [ElementPath] = []
    for p in sorted.reversed() {
        if newDoc.tryGetElement(p) != nil {
            let actual = newDoc.deletionTarget(p)
            newDoc = newDoc.deleteElement(p)
            deletedRev.append(actual)
        }
    }
    let group = Element.group(Group(
        children: children, opacity: 1.0, transform: nil,
        locked: false, visibility: .preview, name: nil, id: id))
    var targets = childIds
    if let gid = id { targets.append(gid) }
    if insertParent.isEmpty {
        var layers = newDoc.layers
        // Top-level insert: the group is wrapped in synthetic position via the
        // children machinery (top level holds Layers, but a Group at top level
        // is not representable). Mirrors Rust inserting an Element::Group into
        // layers; Swift's top level is [Layer], so the fixtures wrap nested
        // siblings (non-empty parent). Guard: if parent empty + group, no-op.
        // The shared fixtures only wrap nested siblings, so this branch is not
        // exercised; keep a faithful best-effort that drops a non-layer group.
        _ = layers
        return (false, [])
    } else {
        let actualIdx = min(max(0, insertIndex), newDoc.tryGetElement(insertParent)?.members?.count ?? insertIndex)
        newDoc = insertElementAtPath(newDoc, insertParent, insertIndex, group)
        let groupPath = insertParent + [actualIdx]
        let moves: [(ElementPath, ElementPath)] = sorted.enumerated().map { j, oldP in
            (oldP, groupPath + [j])
        }
        newDoc = KeepPlace.keepPlaceFromMoves(doc, newDoc, moves)
        let (remapped, remap) = remapSelectionAndLayer(
            doc,
            newDoc,
            .wrapInGroup(removed: sorted, deletedRev: deletedRev, insertParent: insertParent, insertIndex: actualIdx)
        )
        model.editDocument(remapped, remap: remap)
        return (true, targets)
    }
}

/// The Layers panel's drop: the elements at `paths` under `parent`, by
/// `LayersPanel.moved`. A move that the drawing's rules refuse changes nothing;
/// nil when a path or a place does not exist. Returns (changed, targets): the
/// moved elements' ids. Mirrors Rust `apply_move_elements`.
func applyMoveElements(
    _ model: Model, _ paths: [ElementPath], _ parent: ElementPath, _ index: Int
) -> (Bool, [String])? {
    switch LayersPanel.moved(model.document, paths, under: parent, at: index) {
    case .notThere: return nil
    case .refused: return (false, [])
    case .moved(let doc, let landed):
        let remap = moveElementsRemap(model.document, paths, parent, index)
        model.editDocument(doc, remap: remap)
        return (true, landed.compactMap { doc.tryGetElement($0).flatMap(elementId) })
    }
}

/// Wrap the elements at `paths` in a new top-level Layer with the RESOLVED
/// `name` LITERAL; always APPENDS the new Layer. Optional value-in-op `id`.
/// Returns (changed, targets). Mirrors Rust `apply_wrap_in_layer`.
func applyWrapInLayer(_ model: Model, _ paths: [ElementPath], _ name: String, _ id: String?) -> (Bool, [String]) {
    let doc = model.document
    let (children, childIds, sorted) = collectChildrenForWrap(doc, paths)
    if children.isEmpty { return (false, []) }
    var newDoc = doc
    var deletedRev: [ElementPath] = []
    for p in sorted.reversed() {
        if newDoc.tryGetElement(p) != nil {
            let actual = newDoc.deletionTarget(p)
            newDoc = newDoc.deleteElement(p)
            deletedRev.append(actual)
        }
    }
    let newLayer = Layer(
        name: name, children: children, opacity: 1.0, transform: nil,
        locked: false, visibility: .preview, id: id)
    var targets = childIds
    if let lid = id { targets.append(lid) }
    var layers = newDoc.layers
    let newLayerIdx = layers.count
    layers.append(newLayer)
    let moves: [(ElementPath, ElementPath)] = sorted.enumerated().map { j, oldP in
        (oldP, [newLayerIdx, j])
    }
    let wrapped = KeepPlace.keepPlaceFromMoves(doc, withLayers(newDoc, layers), moves)
    let (remapped, remap) = remapSelectionAndLayer(
        doc,
        wrapped,
        .wrapInLayer(removed: sorted, deletedRev: deletedRev, newLayerIndex: newLayerIdx)
    )
    model.editDocument(remapped, remap: remap)
    return (true, targets)
}

// ── PASTE — R2 and R3 (LAYER_STRUCTURE.md, ratified 2026-07-28) ─────────────
//
// ONE paste body, shared by production (`EditClipboard.pasteClipboard` /
// `pasteClipboardPreservingLayers`) and the `paste` op verb, so the corpus
// drives the same code the user does. Twin of Rust
// `op_apply::paste_fragment_into`.

/// One entry of a paste fragment, normalized: an optional LAYER NAME plus the
/// elements that layer held. A fragment entry that is not a layer has no name.
///
/// Swift only ever feeds this from `svgToDocument(...).layers` — it has NO
/// internal clipboard (LAYER_STRUCTURE.md §8.1 corrected the brief on that
/// point; `TabState.clipboard` is Rust-only). The bare-element arm exists so
/// the two ports' bodies stay line-for-line comparable and so a future Swift
/// element clipboard cannot silently take a different path.
///
/// **What a layer WEARS comes with what it held:** its transform, opacity, blend
/// and mask are how its elements look, so they arrive in one group that wears
/// them. Its lock is not worn. Mirrors Rust, which says why.
private func splitFragmentEntry(_ entry: Element, drawn: [String]) -> (String?, [Element]) {
    if case .layer(let l) = entry {
        let name = (l.name?.isEmpty == false) ? l.name : nil
        let wears = (l.transform.map { $0 != .identity } ?? false) || l.opacity != 1 || l.blendMode != .normal
            || l.mask != nil || l.isolatedBlending || l.knockoutGroup || l.id.map(drawn.contains) ?? false
        if wears, !l.children.isEmpty {
            return (name, [.group(Group(children: l.children, opacity: l.opacity, transform: l.transform, locked: false,
                                        visibility: l.visibility, blendMode: l.blendMode,
                                        isolatedBlending: l.isolatedBlending, knockoutGroup: l.knockoutGroup,
                                        mask: l.mask, name: l.name, id: l.id))])
        }
        return (name, l.children)
    }
    return (nil, [entry])
}

/// The layer index a paste that targets the ACTIVE layer would land in, or
/// `nil` when it must refuse.
///
/// **THE ONE PLACE THE R2 LOCK REFUSAL LIVES IN THIS PORT.** Both bodies that
/// paste into the active layer call it — `pasteFragmentInto` (artwork) and
/// `pasteTextElementInto` (a plain-text clipboard payload) — so a guard on one
/// of them could not leave the other open. ``pasteClipboardTextInto(_:text:offset:preserveLayers:)``
/// dispatches between exactly those two, and production reaches both.
///
/// Two distinct reasons to refuse, deliberately collapsed into one `nil`
/// because both mean "this paste lands nothing": a document with no layers at
/// all, and — RULED by JYH 2026-07-28, LAYER_STRUCTURE.md §15 — an active layer
/// that is effectively locked. The clamp for an out-of-range `selectedLayer` is
/// inside ``Document/activeLayerLocked``.
///
/// Mirrors Rust `op_apply::active_paste_target`.
func activePasteTarget(_ doc: Document) -> Int? {
    if doc.layers.isEmpty || doc.activeLayerLocked { return nil }
    return min(max(doc.selectedLayer, 0), doc.layers.count - 1)
}

/// R3's target layer for a fragment layer named `name`, CREATING it in `layers`
/// when it has to. Never refuses: the fragment chose this target, not the
/// artist, so a locked one is diverted around rather than declined (§15.2).
///
/// The walk, in one sentence: take the first of `name`, `name 2`, `name 3`, …
/// that either does not exist (create it, verbatim) or exists and is not locked
/// (append into it).
///
/// **WHY A WALK AND NOT A MINT.** JYH ruled the suffix — "Sky" locked ⇒
/// "Sky 2" — and the precedent named for the shape is `advanceNextUntitledPast`,
/// which likewise finds a free N rather than always adding one. Stopping at an
/// EXISTING open "Sky 2" instead of minting "Sky 3" is what keeps a repeated
/// paste from manufacturing a layer per repetition; that is the same
/// proliferation argument the VERBATIM naming rule above rests on, applied one
/// step along.
///
/// It terminates by pigeonhole: every iteration either returns or increments
/// `n`, and a document with `k` layers can block at most `k` candidate names.
///
/// The lock read is the layer's OWN flag, which for a TOP-LEVEL layer is
/// exactly its effective lock — ``Document/effectiveLocked(_:)`` folds an OR
/// down a path, and this path has length one. The Rust twin spells it
/// `effective_locked(&vec![i])` and computes the same bit; it reads a Document
/// where this reads the working layer array.
///
/// Mirrors Rust `op_apply::preserving_layer_target`.
func preservingLayerTarget(_ layers: inout [Layer], name: String) -> Int {
    var candidate = name
    var n = 1
    while true {
        // Match against the WORKING layer list, so two fragment layers of one
        // name collapse into one target.
        if let found = layers.firstIndex(where: { $0.name == candidate }) {
            // HIDDEN IS NOT LOCKED: only the lock diverts.
            if !layers[found].locked { return found }
            n += 1
            candidate = "\(name) \(n)"
        } else {
            layers.append(Layer(name: candidate, children: []))
            return layers.count - 1
        }
    }
}

/// Apply a paste to `doc`, returning the new document, or `nil` when nothing
/// was pasted (an empty fragment, or a document with no layers to paste into).
/// PURE — no `Model`, no transaction, no pasteboard.
///
/// `fragment` is the pasted content's top level. `offset` is applied to every
/// pasted element in both axes (`paste_in_place` passes 0). The pasted elements
/// become the returned document's selection.
///
/// # `preserveLayers == false` — R2, plain Paste
///
/// Every pasted element lands in the ACTIVE layer, regardless of what layer it
/// came from and regardless of whether the fragment names a layer this document
/// also has. **This is where Swift's name-matching used to live, and R2 deletes
/// it from here**: where artwork lands must not depend on an invisible property
/// of where it came from, and renaming a layer must not change where paste
/// lands. The behaviour is not lost — it moved to `preserveLayers == true`,
/// which is the right feature on the right trigger.
///
/// # `preserveLayers == true` — R3, "Paste, preserving layers"
///
/// A fragment layer with a name **appends into the document layer of the same
/// name**, and **creates that layer when no such layer exists**. Reached only
/// from the explicit command — deliberately not a persistent preference, since
/// a hidden mode that changes what Cmd+V does is the same defect R2 rejects.
///
/// Three sub-decisions, each conservative and each BANKED rather than ruled
/// (LAYER_STRUCTURE.md §6 open questions 1 and 2):
///
/// 1. **A created layer takes the fragment's name VERBATIM** — no
///    disambiguation suffix. Verbatim is what "preserving" means, and a
///    disambiguated name would make the second paste of the same fragment
///    create a THIRD layer rather than append. Open question 1 is unresolved.
/// 2. **A created layer is appended at the END of `layers`** (top of the
///    z-order), matching `applyWrapInLayer`. Nothing has ruled on placement.
/// 3. **An UNNAMED fragment layer, and any bare element, falls back to the
///    ACTIVE layer** — there is no name to preserve or create, so preserve mode
///    degenerates to R2 for it. This is the case that matters most in practice:
///    `EditClipboard.copySelection` emits ONE UNNAMED layer, so "Paste,
///    preserving layers" over an in-app copy behaves exactly like plain Paste.
///    R3 bites on FOREIGN fragments, which is what the brief's §2 says it is
///    for.
///
/// Matching is against the WORKING layer list, so two fragment layers sharing
/// one name collapse into a single created layer (the first creates, the second
/// matches) rather than creating two layers with the same name.
///
/// # A LOCKED TARGET — §15, RULED by JYH 2026-07-28
///
/// **Refuse when the ARTIST chose the target, divert when the FRAGMENT chose
/// it.** The two arms above differ in exactly that, so the lock answer differs
/// with them:
///
/// * **R2's target is the ACTIVE layer, which the artist picked.** A locked one
///   REFUSES — this returns `nil`, so nothing lands, nothing is journalled and
///   the paste run does not advance. Landing the artwork somewhere else would
///   silently override an explicit choice, which is worse than declining. The
///   read is ``Document/activeLayerLocked``, the SAME property the greyed-out
///   menu item reads.
/// * **R3's target was named by the incoming fragment.** A locked one DIVERTS
///   to a numerically suffixed sibling — see `preservingLayerTarget`.
/// * **HIDDEN IS NOT LOCKED**, on either arm. Hidden is a visibility state, not
///   a protection, so a hidden target is appended into normally and the artist
///   unhides. Diverting there would manufacture layers to avoid a condition
///   that protects nothing; the asymmetry is deliberate and is JYH's.
///
/// **THE REFUSAL IS WHOLESALE.** A preserving paste whose fragment carries both
/// a divertible named layer and a loose element bound for the locked active
/// layer lands NOTHING, rather than landing the half it can. Everything below
/// builds a local `layers` array, so any early `return nil` discards the whole
/// paste atomically. DECIDED, not ruled; banked in §15 for JYH.
///
/// Reaching any of this required a real fix first: the old paste rebuilt the
/// target as `Layer(name:children:opacity:transform:)`, which SILENTLY DROPPED
/// `locked`, `visibility`, `blendMode`, `mask`, `isolatedBlending`,
/// `knockoutGroup` and `id` — the Swift copy-site omission class, landing at a
/// paste. The append below mutates the layer VALUE in place, so there is no
/// field list to fall behind.
///
/// **IDS ARE TAKEN AS THEY ARE** here. A drawing comes through
/// `pasteDrawingInto`, which has made every one of them free in `doc`.
public func pasteFragmentInto(
    _ doc: Document, fragment: [Element], offset: Double, preserveLayers: Bool
) -> Document? {
    if doc.layers.isEmpty { return nil }
    let active = activePasteTarget(doc)
    var layers = doc.layers
    var newSelection: Selection = []
    let drawn = originalsNamed(fragment)
    let entries = fragment.map { splitFragmentEntry($0, drawn: drawn) }
    // A live copy pasted with its original stays as far from it.
    let moves = Moves(entries.flatMap(\.1).map { ($0, (offset, offset)) })

    for (name, children) in entries {
        if children.isEmpty { continue }
        let idx: Int
        if preserveLayers, let n = name {
            idx = preservingLayerTarget(&layers, name: n)
        } else {
            // R2's target is the artist's own ACTIVE layer, so a locked one
            // REFUSES (§15). `layers` is a local copy, so this discards the
            // whole paste — including any sibling an earlier entry created.
            guard let a = active else { return nil }
            idx = a
        }
        // FIELD-PRESERVING append: mutate the layer value, never rebuild it
        // from a hand-written field list (see the doc comment).
        var target = layers[idx]
        for child in children {
            let translated = moves.settle(EditClipboard.translateElement(child, dx: offset, dy: offset))
            newSelection.append(ElementSelection.all([idx, target.children.count]))
            target.children.append(translated)
        }
        layers[idx] = target
    }

    if newSelection.isEmpty { return nil }
    // `replacing(...)` so artboards / artboardOptions / documentSetup /
    // printPreferences survive — the designated initializer's empty defaults
    // silently drop unset fields.
    // A payload stands on the page: what the layer it lands in wears is taken out.
    var moved: [ElementPath: [Transform]] = [:]
    for es in newSelection { moved[es.path] = [] }
    let kept = KeepPlace.keepPlace(doc.replacing(layers: layers, selection: newSelection), moved: moved)
    layers = kept.layers
    for path in moved.keys {
        let it = layers[path[0]].children[path[1]]
        if let t = it.transform, isARestOfRounding(t, worn: layers[path[0]].transform) {
            // A live copy whose original stays behind always gets one.
            var isCopy = false
            if case .live(.reference) = it { isCopy = true }
            layers[path[0]].children[path[1]] = it.withTransformOpt(isCopy ? .identity : nil)
        }
    }
    return kept.replacing(layers: layers)
}

/// Whether `t` is only what is left when a place that the clipboard wrote with
/// four decimals is taken out of the layer's exact one, `worn`: too little to
/// see on the page, and what was cut had no transform. Mirrors Rust
/// `is_a_rest_of_rounding`.
private func isARestOfRounding(_ t: Transform, worn: Transform?) -> Bool {
    let id = Transform.identity, on = worn ?? id
    func near(_ x: Double, _ y: Double, _ by: Double) -> Bool { abs(x - y) <= by }
    return t != id && near(t.a, id.a, 1e-9) && near(t.b, id.b, 1e-9) && near(t.c, id.c, 1e-9) && near(t.d, id.d, 1e-9)
        && near(on.a * t.e + on.c * t.f, 0, 1e-4) && near(on.b * t.e + on.d * t.f, 0, 1e-4)
}

// ── A LIVE COPY COMES WITH ITS ORIGINAL, AND NO TWO THINGS SHARE AN ID ──────
// SYMBOLS.md §7, Copy and paste. The family is operations/paste_live_copies.json.

/// The ids the live copies in `elems` name, in order (including inside masks).
/// A recording names its sources too, but no file holds its recipe, so none is ever pasted.
private func originalsNamed(_ elems: [Element]) -> [String] {
    var out: [String] = []
    for top in elems {
        top.forEachPartIncludingMasks { if case .live(.reference(let r)) = $0 { out.append(r.target.id) } }
    }
    return out
}

private func idsIn(_ elems: [Element]) -> Set<String> {
    var out: Set<String> = []
    for top in elems { top.forEachPartIncludingMasks { if let id = $0.id { out.insert(id) } } }
    return out
}

/// The originals the live copies in `elems` need that are not among them, each
/// with those it draws in turn: what a payload has to carry beside `elems` to
/// draw what they draw. Mirrors Rust `originals_needed`.
func originalsNeeded(_ doc: Document, _ elems: [Element]) -> [Element] {
    var held = idsIn(elems)
    var waiting = originalsNamed(elems)
    var out: [Element] = []
    while let id = waiting.popLast() {
        if held.contains(id) { continue }
        guard let original = findElementById(doc, id) else { continue }
        waiting += originalsNamed([original])
        let its = idsIn([original])
        // One found before inside this one comes with this one.
        out.removeAll { $0.id.map(its.contains) ?? false }
        held.formUnion(its)
        out.append(original)
    }
    return out
}

/// A pasted `drawing` fitted to `doc`: its layers, and the originals the
/// document has to be given with them, every id in both free in the document.
/// Mirrors Rust `settle_names`, which says why each choice is what it is.
func settleNames(_ doc: Document, _ drawing: Document) -> (layers: [Element], originals: [Element]) {
    let here = doc.elementIds
    let ours = !Set(drawing.artboards.map(\.id)).isDisjoint(with: doc.artboards.map(\.id))
    func findWithMasks(_ d: Document, _ target: String) -> Element? {
        let targetBytes = Array(target.utf8)
        let sortedMasters = d.symbols.sorted { ($0.id ?? "") < ($1.id ?? "") }
        var found: Element? = nil
        for top in sortedMasters + d.layers.map(Element.layer) {
            top.forEachPartIncludingMasks { e in
                if found == nil, let eid = e.id, Array(eid.utf8) == targetBytes {
                    found = e
                }
            }
            if found != nil { break }
        }
        return found
    }
    /// Whether `id` draws the same here as in the drawing, down to every
    /// original it draws in turn.
    func isTheDocuments(_ id: String) -> Bool {
        var seen: Set<String> = [], waiting = [id]
        while let id = waiting.popLast() {
            guard seen.insert(id).inserted else { continue }
            let theirs = findWithMasks(drawing, id)
            if theirs != findWithMasks(doc, id) { return false }
            if let theirs { waiting += originalsNamed([theirs]) }
        }
        return true
    }
    let layers = drawing.layers.map(Element.layer)
    var seen = idsIn(layers)
    var brought: Set<Int> = []
    var waiting = originalsNamed(layers)
    while let id = waiting.popLast() {
        guard seen.insert(id).inserted, !(here.contains(id) && (ours || isTheDocuments(id))) else { continue }
        for (i, original) in drawing.symbols.enumerated() where !brought.contains(i) && idsIn([original]).contains(id) {
            brought.insert(i)
            waiting += originalsNamed([original])
        }
    }
    let originals = brought.sorted().map { drawing.symbols[$0] }

    let taken = here.union(drawing.elementIds)
    var names: [String: String] = [:]
    var last: [String: Int] = [:]
    for top in layers + originals {
        top.forEachPartIncludingMasks { e in
            guard let old = e.id, here.contains(old), names[old] == nil else { return }
            var (base, n) = (old, 1)
            if let dash = old.lastIndex(of: "-"), dash != old.startIndex {
                let digits = old[old.index(after: dash)...]
                if (1...6).contains(digits.utf8.count), digits.utf8.allSatisfy({ (48...57).contains($0) }) {
                    (base, n) = (String(old[..<dash]), Int(digits) ?? 1)
                }
            }
            n = max(n, last[base] ?? 1) + 1
            while taken.contains("\(base)-\(n)") { n += 1 }
            last[base] = n
            names[old] = "\(base)-\(n)"
        }
    }
    guard !names.isEmpty else { return (layers, originals) }
    func renamed(_ top: Element) -> Element {
        top.mapPartsIncludingMasks { e in
            var e = e
            if let new = e.id.flatMap({ names[$0] }) { e = e.withId(new) }
            if case .live(.reference(var r)) = e, let new = names[r.target.id] {
                r.target = ElementRef(new)
                e = .live(.reference(r))
            }
            return e
        }
    }
    return (layers.map(renamed), originals.map(renamed))
}

/// The pasted document for a drawing's markup, or nil when nothing lands:
/// refuses ill-formed XML via `trySvgToDocument` rather than allocating a
/// fallback empty layer, then `settleNames` and
/// ``pasteFragmentInto(_:fragment:offset:preserveLayers:)``.
/// Mirrors Rust `paste_drawing_into`.
private func pasteDrawingInto(_ doc: Document, svg: String, offset: Double, preserveLayers: Bool) -> Document? {
    guard let drawing = trySvgToDocument(svg) else { return nil }
    let (layers, originals) = settleNames(doc, drawing)
    guard let pasted = pasteFragmentInto(doc, fragment: layers, offset: offset, preserveLayers: preserveLayers) else { return nil }
    return originals.isEmpty ? pasted : pasted.replacing(symbols: pasted.symbols + originals)
}

// ── THE PASTE RUN — "Repeated pastes stack with cumulative offsets" ─────────
//
// `workspace/actions.yaml` paste has required that sentence since it was
// written, and NEITHER active port implemented it: the second paste landed
// exactly on the first. Both ports were wrong together, so the written
// requirement governs (JYH, 2026-07-28: "follow the spec").
//
// `pasteRunApply` below is THE ONLY PLACE the run moves, in this port. Both
// model-level paste entry points route through it, so the corpus-only `svg`
// param and the production `text` param cannot drift apart — a run implemented
// in one of them would have gone green in half the corpus while production kept
// pasting on one spot.

/// Apply a paste under the run, and advance the run if it landed.
///
/// `payload` is the RAW CLIPBOARD STRING the run is keyed to — see ``PasteRun``
/// for why that, and not a copy hook, is what makes the reset rule hold. `base`
/// is the BASE STEP (24pt), not the distance travelled: the Nth consecutive
/// paste of one payload lands at `N * base` from the source, so three pastes sit
/// at 24, 48, 72 and never on top of each other. `body` receives the EFFECTIVE
/// offset and answers with the pasted document, or `nil` when there was nothing
/// to paste.
///
/// Four decisions, each stated because the spec sentence says only "repeated
/// pastes stack" and something had to be chosen (the artist-facing prose is in
/// `actions.yaml` paste; the corpus family is
/// `test_fixtures/operations/paste_stacking.json`):
///
/// 1. **RESET IS KEYED TO WHAT IS PASTED.** A payload that differs from the one
///    the run is counting starts a new run. A copy of DIFFERENT artwork
///    therefore resets it — including an EXTERNAL copy from another
///    application, which no in-app copy hook could see. A copy of the SAME
///    artwork does not, because the slot at `+base` already holds the previous
///    paste. A selection change does NOT reset: paste itself SETS the selection,
///    so a selection-keyed reset would fire after every paste and the
///    requirement would be unimplementable — it could never reach step two.
/// 2. **`paste_in_place` DOES NOT PARTICIPATE.** It passes `base == 0.0` and is
///    ruled to apply no offset; its copy lands on the source, which is not a run
///    slot. So it neither advances the run nor restarts it: 24, 0, 48.
/// 3. **"Paste, Preserving Layers" SHARES THE ONE RUN.** R2 and R3 differ in
///    WHICH LAYER artwork lands in, never in the offset — `actions.yaml` says
///    preserving-layers offsets "exactly as plain Paste does". One `base`, one
///    run, nothing to diverge.
/// 4. **A PASTE THAT LANDS NOTHING DOES NOT ADVANCE THE RUN.** The early return
///    below is before any run write, so an empty clipboard leaves it where it
///    was.
///
/// UNDO restores the run (see ``Model/undo()``): the `beginTxn` inside
/// `editDocument` captures the PRE-paste run and the advance below happens after
/// the write, so undoing a paste puts the next one exactly where the undone one
/// was rather than skipping a slot. Mirrors Rust `paste_run_apply`.
private func pasteRunApply(
    _ model: Model, payload: String, base: Double,
    body: (Document, Double) -> Document?
) -> Bool {
    let effective = model.pasteRunOffset(for: payload, base: base)
    guard let newDoc = body(model.document, effective) else { return false }
    model.editDocument(newDoc)
    model.advancePasteRun(payload, base: base)
    return true
}

/// `pasteFragmentInto` against a `Model`, self-bracketing through `editDocument`
/// and participating in the paste run. Returns `false` (a no-op that journals
/// nothing) when nothing was pasted. Mirrors Rust `apply_paste`.
///
/// Takes the fragment MARKUP rather than a parsed fragment, for two reasons: the
/// markup is what the run is keyed to (see `pasteRunApply`), and moving the
/// parse in here means the two ports' call sites are identical where they used
/// to differ in shape. Reached only from the `svg` op param, which presupposes
/// the SVG branch was already chosen; the production payload dispatch is
/// ``applyPasteClipboardText(_:text:offset:preserveLayers:)``.
@discardableResult
public func applyPaste(
    _ model: Model, svg: String, offset: Double, preserveLayers: Bool
) -> Bool {
    pasteRunApply(model, payload: svg, base: offset) { doc, effective in
        pasteDrawingInto(doc, svg: svg, offset: effective, preserveLayers: preserveLayers)
    }
}

// ── WHAT THE CLIPBOARD HOLDS DECIDES WHAT PASTE DOES ────────────────────────
// D4 and D5, ratified 2026-07-28: SWIFT IS CANON, Rust drops its
// internal-clipboard fallback (LAYER_STRUCTURE.md §8.3 / §8.6 item 1).
//
// `pasteFragmentInto` above answers "where does this fragment land". The
// functions below answer the question BEFORE it: given the raw clipboard
// payload, is there a fragment at all? Swift already answered it correctly —
// text becomes text, an empty pasteboard is a no-op — but the answer lived
// INSIDE `EditClipboard.pasteClipboard`, where no fixture could reach it. It is
// lifted here so the shared corpus family `paste_clipboard_text.json` drives it
// in both ports through the `paste` verb's `text` param. Mirrors Rust
// `op_apply::paste_clipboard_text_into`.

/// Does this clipboard payload announce itself as SVG?
///
/// Deliberately a test of how the payload BEGINS (its first element, past the
/// comments and the DOCTYPE other programs write first) rather than a parse
/// attempt: markup copied from a browser (`<b>…</b>`, an HTML fragment) is text
/// the artist wants as text, and handing it to `svgToDocument` would silently
/// yield an empty fragment — a paste that looks like it did nothing. The mirror
/// is Rust `clipboard_text_is_svg`; the corpus pins BOTH accepted prefixes and a
/// rejected-markup case so neither arm can be dropped unseen.
public func clipboardTextIsSvg(_ text: String) -> Bool {
    text.trimmingCharacters(in: .whitespacesAndNewlines).hasPrefix("<?xml") || beginsAnSvg(text)
}

/// Paste a non-SVG clipboard payload as a Text element in the ACTIVE layer.
///
/// The first baseline is one 16pt line below the paste origin; `y` is the top,
/// 0.8 of the size above it, so `(offset, offset + 3.2)`, and `paste_in_place`
/// puts it at `(0, 3.2)`. The fill is black, as a text without a fill is not
/// painted (until 2026-12-30 it had none, and nothing was seen); every other
/// parameter is the default. Mirrors Rust `paste_text_element_into`.
///
/// **FIELD-PRESERVING, and that is a REPAIR.** This body used to rebuild the
/// target as `Layer(name:children:opacity:transform:)` — a hand-written
/// four-field list against a twelve-field struct — so pasting text into a LOCKED
/// layer UNLOCKED it, into a HIDDEN layer REVEALED it, and into an IDENTIFIED
/// layer DESTROYED its identity. That is the Swift copy-site omission class
/// (EDIT_SEMANTICS_FREEZE.md §3.1), the same defect §9.5 repaired on the SVG
/// path and left standing here; it shipped on main and is measured red by
/// `ClipboardTextPasteTests.pasteOfPlainTextPreservesTheTargetLayersOwnFields`.
/// Mutating the layer VALUE in place is the shape that cannot drift again.
private func pasteTextElementInto(_ doc: Document, text: String, offset: Double) -> Document? {
    // A LOCKED ACTIVE LAYER REFUSES (§15), through the same `activePasteTarget`
    // the artwork path reads. Text carries no layer structure to preserve, so
    // `preserveLayers` never diverts it and R2's answer is the only one here.
    guard let active = activePasteTarget(doc) else { return nil }
    var layers = doc.layers
    var target = layers[active]
    let at = target.children.count
    target.children.append(.text(Text(x: offset, y: offset + 3.2, content: normalizeTextLineBreaks(text),
                                      fill: Fill(color: .black))))
    layers[active] = target
    // `replacing(...)` so artboards / artboardOptions / documentSetup /
    // printPreferences survive — the designated initializer's empty defaults
    // silently drop unset fields.
    // A pasted text element stands on the page: what the layer it lands in wears is taken out.
    let pasted = doc.replacing(layers: layers, selection: [ElementSelection.all([active, at])])
    return KeepPlace.keepPlace(pasted, moved: [[active, at]: []])
}

/// Row 862: when clipboard text announces itself as SVG yet is not well-formed
/// XML, return the parameters of `workspace/dialogs/open_refused_notice.yaml`;
/// otherwise nil. Well-formed SVG (including an empty `<svg/>`), plain text,
/// empty and unreadable clipboards stay silent. Mirrors Rust
/// `paste_refused_notice_params` and Python `paste_refused_notice_params`.
public func pasteRefusedNoticeParams(_ text: String?) -> [String: Any]? {
    guard let text, !text.isEmpty, clipboardTextIsSvg(text) else { return nil }
    return trySvgToDocument(text) == nil ? ["from_clipboard": true] : nil
}

/// THE DISPATCH. Given the raw clipboard payload, produce the pasted document —
/// or `nil` when there is nothing to paste. PURE: no `Model`, no transaction, no
/// `NSPasteboard`.
///
/// `text` is `nil` when the clipboard READ ITSELF FAILED
/// (`NSPasteboard.string(forType:)` returned nil; Rust's JS promise rejected)
/// and `""` when the clipboard was readable but empty. **D5 rules both the same
/// way: nothing to paste.** They are kept as distinct inputs rather than
/// collapsed at the call site so the corpus can pin each — an empty clipboard
/// and a broken clipboard are different states, and a future ruling that wants
/// them to differ has a seam to move.
///
/// **D4**: a payload that is not SVG becomes a TEXT ELEMENT holding it. Rust
/// used to fall back to an internal buffer here and paste stale artwork; that
/// buffer no longer exists in either port.
public func pasteClipboardTextInto(
    _ doc: Document, text: String?, offset: Double, preserveLayers: Bool
) -> Document? {
    // D5 — unreadable, and readable-but-empty.
    guard let text, !text.isEmpty else { return nil }
    if clipboardTextIsSvg(text) {
        // The same body the `svg` op param reaches. The corpus pins that by
        // file identity: the `text` case and the `svg` case share one golden.
        return pasteDrawingInto(doc, svg: text, offset: offset, preserveLayers: preserveLayers)
    }
    // D4. `preserveLayers` has nothing to bite on — there is no fragment layer,
    // therefore no name to preserve — so it degenerates to plain Paste, exactly
    // as an unnamed fragment layer does.
    return pasteTextElementInto(doc, text: text, offset: offset)
}

/// `pasteClipboardTextInto` against a `Model`, self-bracketing through
/// `editDocument` and participating in the paste run. Returns `false` (a no-op
/// that journals nothing) when there was nothing on the clipboard to paste.
/// Mirrors Rust `apply_paste_clipboard_text`.
///
/// **THE PRODUCTION ENTRY POINT.** ``EditClipboard/pasteClipboard(_:offset:pasteboard:preserveLayers:)``
/// and Rust's `clipboard_read_and_paste` both land here, so this is where the
/// paste run has to reach the artist. The run is keyed to the RAW PAYLOAD — the
/// same string the port read off the system pasteboard — which is exactly the
/// identity "the same clipboard content" the spec sentence is about.
///
/// An UNREADABLE pasteboard (`nil`) returns before the run is consulted at all:
/// there is no payload to key on, and nothing to paste.
@discardableResult
public func applyPasteClipboardText(
    _ model: Model, text: String?, offset: Double, preserveLayers: Bool
) -> Bool {
    guard let payload = text else { return false }
    return pasteRunApply(model, payload: payload, base: offset) { doc, effective in
        pasteClipboardTextInto(doc, text: payload, offset: effective,
                               preserveLayers: preserveLayers)
    }
}

/// Whether the `paste` op, which landed nothing, was refused for the lock of the
/// active layer: with that layer open it lands. An empty clipboard lands
/// nothing either way, and is no refusal. Mirrors Rust
/// `paste_refused_by_the_lock`.
private func pasteRefusedByTheLock(_ doc: Document, _ op: [String: Any], preserveLayers: Bool) -> Bool {
    guard doc.activeLayerLocked else { return false }
    var layers = doc.layers
    let active = min(max(doc.selectedLayer, 0), layers.count - 1)
    layers[active] = layers[active].withLocked(false)
    let open = doc.replacing(layers: layers)
    if op["text"] != nil {
        return pasteClipboardTextInto(open, text: strField(op, "text"), offset: 0, preserveLayers: preserveLayers) != nil
    }
    guard let svg = strField(op, "svg") else { return false }
    return pasteDrawingInto(open, svg: svg, offset: 0, preserveLayers: preserveLayers) != nil
}

/// Unpack the Group at `path`: extract its children, delete the group, and
/// re-insert the children at the vacated position with ascending indices
/// (children keep their ids). A non-Group target (or absent path) is a no-op.
/// Returns (changed, targets). Mirrors Rust `apply_unpack_group_at`.
func applyUnpackGroupAt(_ model: Model, _ path: ElementPath) -> (Bool, [String]) {
    let doc = model.document
    guard let elem = doc.tryGetElement(path), case .group(let g) = elem else { return (false, []) }
    let children = g.children
    let targets = children.compactMap { elementId($0) }
    let n = children.count
    let delTarget = doc.deletionTarget(path)
    var newDoc = doc.deleteElement(path)
    var insertPath = delTarget
    var moves: [(ElementPath, ElementPath)] = []
    moves.reserveCapacity(children.count)
    for (j, child) in children.enumerated() {
        moves.append((path + [j], insertPath))
        newDoc = insertElementAtPath(newDoc, Array(insertPath.dropLast()), insertPath[insertPath.count - 1], child)
        insertPath[insertPath.count - 1] += 1
    }
    newDoc = KeepPlace.keepPlaceFromMoves(doc, newDoc, moves)
    if !delTarget.isEmpty {
        let unpackRemap: PathRemap
        if delTarget == path {
            unpackRemap = .unpackGroup(path: path, childCount: n)
        } else {
            unpackRemap = .unpackWrappedGroup(path: path, target: delTarget, childCount: n)
        }
        let (remapped, remap) = remapSelectionAndLayer(doc, newDoc, unpackRemap)
        model.editDocument(remapped, remap: remap)
    } else {
        model.setDocument(newDoc)
    }
    return (true, targets)
}

// MARK: - set_character_attribute (TSPAN.md "Character attribute writes")

/// Drop the tspan's override for `attribute` when it equals the parent
/// element's effective value (identity omission, TSPAN.md step 3), so the
/// subsequent merge can collapse adjacent-equal tspans. ONLY the written
/// attribute is omission-checked — mirrors Rust `omit_text_identity` /
/// `omit_textpath_identity` exactly (per-attribute, exact equality).
private func omitCharacterAttributeIdentity(
    _ t: Tspan, _ attribute: String,
    fontFamily: String, fontSize: Double, fontWeight: String, fontStyle: String,
    parentFill: Fill?
) -> Tspan {
    switch attribute {
    case "font_family" where t.fontFamily == fontFamily,
         "font_size" where t.fontSize == fontSize,
         "font_weight" where t.fontWeight == fontWeight,
         "font_style" where t.fontStyle == fontStyle,
         "fill" where t.fill != nil && t.effectiveFill(parentFill) == parentFill:
        return tspanClearingCharacterAttribute(t, attribute)
    default:
        return t
    }
}

/// Apply the TSPAN.md "Character attribute writes" algorithm to the text
/// element at `path` over the character range `[charStart, charEnd)`:
/// splitTspanRange → set the attribute on every targeted tspan → identity
/// omission (drop overrides equal to the parent's effective value) →
/// mergeTspans. Attribute names are snake_case (`font_family` /
/// `font_size` / `font_weight` / `font_style` / `fill`); unsupported names are
/// silently ignored per-tspan. A missing element, a non-Text/TextPath
/// target, or a range that is inverted or runs past the content is a benign
/// no-op (never an error) — mirrors Rust `Controller::set_character_attribute`
/// exactly.
private func applySetCharacterAttribute(
    _ model: Model, _ path: ElementPath,
    _ charStart: Int, _ charEnd: Int,
    _ attribute: String, _ value: String
) {
    let doc = model.document
    guard let elem = doc.tryGetElement(path) else { return }

    func rewrite(_ tspans: [Tspan],
                 fontFamily: String, fontSize: Double,
                 fontWeight: String, fontStyle: String,
                 parentFill: Fill?) -> [Tspan]? {
        // `splitTspanRange` PRECONDITIONS on an in-bounds range, so an
        // out-of-range op used to TRAP here rather than be the no-op the doc
        // above promises (tspan_ops.json,
        // `tspan_set_attribute_past_the_content_is_a_noop`). Counted in
        // Unicode scalars, as the primitive counts. Twin: Rust
        // `char_range_fits`.
        let total = tspans.reduce(0) { $0 + $1.content.unicodeScalars.count }
        guard charStart <= charEnd, charEnd <= total else { return nil }
        var (split, first, last) = splitTspanRange(
            tspans, charStart: charStart, charEnd: charEnd)
        if let f = first, let l = last {
            // Not a paragraph's marker inside the range: it is empty.
            for i in f...l where !split[i].content.isEmpty {
                split[i] = tspanSettingCharacterAttribute(split[i], attribute, value)
                split[i] = omitCharacterAttributeIdentity(
                    split[i], attribute,
                    fontFamily: fontFamily, fontSize: fontSize,
                    fontWeight: fontWeight, fontStyle: fontStyle,
                    parentFill: parentFill)
            }
        }
        return mergeTspans(split)
    }

    let newElem: Element
    switch elem {
    case .text(let t):
        guard let tspans = rewrite(
            t.tspans, fontFamily: t.fontFamily, fontSize: t.fontSize,
            fontWeight: t.fontWeight, fontStyle: t.fontStyle,
            parentFill: t.fill) else { return }
        newElem = .text(t.withTspans(tspans))
    case .textPath(let tp):
        guard let tspans = rewrite(
            tp.tspans, fontFamily: tp.fontFamily, fontSize: tp.fontSize,
            fontWeight: tp.fontWeight, fontStyle: tp.fontStyle,
            parentFill: tp.fill) else { return }
        newElem = .textPath(tp.withTspans(tspans))
    default:
        return
    }
    model.editDocument(doc.replaceElement(path, with: newElem))
}

// MARK: - set_attr_on_selection (OP_LOG.md §9 Phase P6)

/// Apply one `set_attr_on_selection` brush attribute. `attr` selects the
/// Controller mutator; `value` is the RESOLVED literal — `Some(s)` sets, nil
/// (an empty resolved string) clears. Returns (changed, targets): `changed` is
/// false for an unknown attr OR when the write left every selected element
/// unchanged. Mirrors Rust `apply_set_attr_on_selection`.
func applySetAttrOnSelection(
    _ model: Model, _ controller: Controller, _ attr: String, _ value: String?
) -> (Bool, [String]) {
    if attr != "stroke_brush" && attr != "stroke_brush_overrides" { return (false, []) }
    let targets = selectionToIds(model.document)
    // Snapshot pre-edit layers to detect an effective change — the canonical
    // no-op rule (commitTxn) is blind to strokeBrush (documentToTestJson omits
    // it), so detect it here via Element equality.
    let before = model.document.layers
    switch attr {
    case "stroke_brush": controller.setSelectionStrokeBrush(value)
    case "stroke_brush_overrides": controller.setSelectionStrokeBrushOverrides(value)
    default: return (false, [])
    }
    let changed = model.document.layers != before
    return (changed, targets)
}

// MARK: - Transform trio (OP_LOG.md §9 Phase P7)
//
// scale_transform / rotate_transform / shear_transform journal the CONFIRM apply
// through the SHARED helpers, so the production confirm path and these replay
// arms compose the IDENTICAL matrix (the byte-gate). Each op carries RESOLVED
// LITERALS only (factors/angle/axis, resolved reference point rx/ry, scale flags).

/// True when a scale is the identity (both factors ≈ 1.0).
private func isScaleIdentity(_ sx: Double, _ sy: Double) -> Bool {
    abs(sx - 1.0) < 1e-9 && abs(sy - 1.0) < 1e-9
}

/// Compose `matrix` against every element at `paths` in `doc` (pre-multiplying
/// the element's existing transform), returning the new document. Honors
/// `strokeFactor` (scale_strokes) and `corners` (scale_corners). Mirrors Rust
/// `op_apply::compose_matrix_over_paths`.
///
/// `matrix` is a matrix of the PAGE. An element's own transform is read in its
/// parent's frame, so inside a transformed group or layer it is taken into that
/// frame first (`pageMatrixInParent`): the artwork turns where it is seen.
func composeMatrixOverPaths(
    _ doc: Document, _ paths: [ElementPath], _ matrix: Transform,
    strokeFactor: Double?, corners: (Double, Double)?
) -> Document {
    var newDoc = doc
    for path in paths {
        guard newDoc.tryGetElement(path) != nil else { continue }
        let elem = newDoc.getElement(path)
        var newElem = elem.withTransformPremultiplied(pageMatrixInParent(doc, path, matrix))
        if let f = strokeFactor { newElem = scaleElemStrokeWidth(newElem, f) }
        if let (sxAbs, syAbs) = corners { newElem = scaleElemCorners(newElem, sxAbs, syAbs) }
        newDoc = newDoc.replaceElement(path, with: newElem)
    }
    return newDoc
}

/// `matrix`, which acts on the PAGE, as it acts in the frame of `path`'s parent:
/// `P⁻¹ · matrix · P`, `P` the transforms of the groups and layer around it. With
/// no transform around it, or one that cannot be undone, `matrix` itself.
/// Twin: Rust `op_apply::page_matrix_in_parent`.
func pageMatrixInParent(_ doc: Document, _ path: ElementPath, _ matrix: Transform) -> Transform {
    guard let p = accumulatedTransform(doc, path, includeOwn: false),
          let inv = p.inverse() else { return matrix }
    return inv.multiply(matrix.multiply(p))
}

/// ROUTE 4 SLICE 5: apply a scale by WRAPPING each element at `paths` in a
/// Transformed wrapper instead of composing a stored transform. Twin of Rust
/// `op_apply::wrap_scale_over_paths`, rule for rule: a leaf or group becomes the
/// untouched child (Scale Corners OFF divides its radii first; the wrapper has
/// no id); an existing wrapper with the SAME flag and an own transform that is
/// at most a translation ABSORBS the scale (matrix S·W·M, own transform
/// cleared), any other wrapper is wrapped again; a layer path wraps its
/// children; a wrapped path's selection entry becomes `.all`.
func wrapScaleOverPathsWithRemap(
    _ doc: Document, _ paths: [ElementPath], _ matrix: Transform,
    scaleStrokes: Bool, corners: (Double, Double)?
) -> (Document, PathRemap?) {
    var targets: [ElementPath] = []
    for path in paths {
        if path.count == 1 {
            let n = path[0] < doc.layers.count ? doc.layers[path[0]].children.count : 0
            targets += (0..<n).map { [path[0], $0] }
        } else {
            targets.append(path)
        }
    }
    var newDoc = doc
    var steps: [PathRemap] = []
    for path in targets {
        guard let elem = newDoc.tryGetElement(path) else { continue }
        let matrix = pageMatrixInParent(doc, path, matrix)
        let wrapped: Element
        if case .live(.transformed(var t)) = elem, t.scaleStrokes == scaleStrokes,
           // A linked mask scales with the element, so wrap outside both.
           !(t.mask?.linked ?? false),
           t.transform.map({ $0.a == 1 && $0.b == 0 && $0.c == 0 && $0.d == 1 }) ?? true {
            let w = t.transform ?? Transform()
            t.transform = nil
            t.matrix = matrix.multiply(w).multiply(t.matrix)
            if let (sxAbs, syAbs) = corners { t.child = scaleElemCorners(t.child, sxAbs, syAbs) }
            wrapped = .live(.transformed(t))
        } else {
            var child = elem
            if let (sxAbs, syAbs) = corners { child = scaleElemCorners(child, sxAbs, syAbs) }
            steps.append(.rewrapGroup(path: path, childCount: 1))
            let liftedId = child.id
            if liftedId != nil { child = child.withId(nil) }
            wrapped = .live(.transformed(TransformedElem(child: child, matrix: matrix, scaleStrokes: scaleStrokes, id: liftedId)))
        }
        newDoc = newDoc.replaceElement(path, with: wrapped)
    }
    let selection = newDoc.selection.map { es in
        targets.contains(es.path) ? ElementSelection.all(es.path) : es
    }
    let remap: PathRemap? = steps.isEmpty ? nil : .sequence(steps)
    return (newDoc.replacing(selection: selection), remap)
}

func wrapScaleOverPaths(
    _ doc: Document, _ paths: [ElementPath], _ matrix: Transform,
    scaleStrokes: Bool, corners: (Double, Double)?
) -> Document {
    wrapScaleOverPathsWithRemap(doc, paths, matrix, scaleStrokes: scaleStrokes, corners: corners).0
}

func cornerCompensation(sx: Double, sy: Double, scaleCorners: Bool) -> (Double, Double)? {
    // Mirrors Rust `op_apply::corner_compensation`: under the stored transform
    // the radii already draw ×|sx|, ×|sy|; ON leaves them, OFF divides.
    // A degenerate (zero) factor collapses the shape: nothing to compensate.
    scaleCorners || sx == 0 || sy == 0 ? nil : (1.0 / abs(sx), 1.0 / abs(sy))
}

/// The factor the STORED stroke width is multiplied by, so the DRAWN width is
/// what SCALE_TOOL.md § Apply behavior says. The scale is stored as a transform,
/// which already scales the drawn stroke by √|sx·sy|: Scale Strokes ON leaves
/// the width (nil), OFF divides it. Exact for a uniform scale; the non-uniform
/// residue is a spec question (10-17 pack ask 4). Mirrors Rust
/// `op_apply::stroke_compensation`.
func strokeCompensation(sx: Double, sy: Double, scaleStrokes: Bool) -> Double? {
    let f = TransformApply.strokeWidthFactor(sx: sx, sy: sy)
    // A degenerate (zero) factor collapses the shape: nothing to compensate.
    return scaleStrokes || f == 0 ? nil : 1.0 / f
}

/// Multiply an element's stroke-width by `factor` (no-op without a stroke). A
/// container has no stroke of its own: the factor reaches every leaf under it,
/// since the container's transform scales them all. Mirrors Rust.
func scaleElemStrokeWidth(_ elem: Element, _ factor: Double) -> Element {
    switch elem {
    case .group(let g): return .group(g.withChildren(g.children.map { scaleElemStrokeWidth($0, factor) }))
    case .layer(let l): return .layer(l.withChildren(l.children.map { scaleElemStrokeWidth($0, factor) }))
    default: break
    }
    guard let stroke = elem.stroke else { return elem }
    let newStroke = Stroke(
        color: stroke.color, width: stroke.width * factor,
        linecap: stroke.linecap, linejoin: stroke.linejoin,
        miterLimit: stroke.miterLimit, align: stroke.align,
        dashPattern: stroke.dashPattern,
        dashOffset: stroke.dashOffset,
        dashAlignAnchors: stroke.dashAlignAnchors,
        startArrow: stroke.startArrow, endArrow: stroke.endArrow,
        startArrowScale: stroke.startArrowScale, endArrowScale: stroke.endArrowScale,
        arrowAlign: stroke.arrowAlign, opacity: stroke.opacity)
    return withStroke(elem, stroke: newStroke)
}

/// Scale a rounded-rect's rx/ry (no-op on other element types).
private func scaleElemCorners(_ elem: Element, _ sxAbs: Double, _ syAbs: Double) -> Element {
    switch elem {
    // A container's transform scales the rects under it. Mirrors Rust.
    case .group(let g): return .group(g.withChildren(g.children.map { scaleElemCorners($0, sxAbs, syAbs) }))
    case .layer(let l): return .layer(l.withChildren(l.children.map { scaleElemCorners($0, sxAbs, syAbs) }))
    case .rect(let r):
        // Clone, then mutate: the field-by-field rebuild this replaced dropped
        // id, name, both gradients, mask and blend mode (2026-10-16).
        var v = r
        v.rx = r.rx * sxAbs
        v.ry = r.ry * syAbs
        return .rect(v)
    default: return elem
    }
}

/// The resolved selection path list (in selection order).
private func selectionPaths(_ doc: Document) -> [ElementPath] {
    doc.selection.map { $0.path }
}

/// Apply a scale around `(rx, ry)` with RESOLVED factors + flags to the selection,
/// self-bracketing through `editDocument` (OP_LOG.md §9 Phase P7). Returns
/// `(changed, targets)`: `changed` is `false` (no-op, journals nothing) for an
/// IDENTITY scale; `targets` is the PRE-mutation selection ids. Shared between the
/// production confirm path and the opApply replay arm. Does NOT handle `copy` — the
/// caller journals `copy_selection` as a separate op first. Mirrors Rust `apply_scale`.
func applyScale(
    _ model: Model, sx: Double, sy: Double, rx: Double, ry: Double,
    scaleStrokes: Bool, scaleCorners: Bool, wrap: Bool = false
) -> (Bool, [String]) {
    if isScaleIdentity(sx, sy) { return (false, []) }
    let targets = selectionToIds(model.document)
    let matrix = TransformApply.scaleMatrix(sx: sx, sy: sy, rx: rx, ry: ry)
    let strokeFactor = strokeCompensation(sx: sx, sy: sy, scaleStrokes: scaleStrokes)
    let corners = cornerCompensation(sx: sx, sy: sy, scaleCorners: scaleCorners)
    let paths = selectionPaths(model.document)
    // `wrap` (route 4 slice 5, opt-in on the op): a wrapper, no stroke compensation.
    if wrap {
        let (newDoc, remap) = wrapScaleOverPathsWithRemap(
            model.document, paths, matrix, scaleStrokes: scaleStrokes, corners: corners)
        if let rm = remap {
            model.editDocument(newDoc, remap: rm)
        } else {
            model.setDocument(newDoc)
        }
    } else {
        model.setDocument(composeMatrixOverPaths(model.document, paths, matrix, strokeFactor: strokeFactor, corners: corners))
    }
    return (true, targets)
}

/// Apply a rotation of `thetaDeg` around `(rx, ry)`. Rigid — no stroke/corner
/// options. Returns (changed, targets); false for a zero-angle no-op. Mirrors
/// Rust `apply_rotate`.
func applyRotate(_ model: Model, thetaDeg: Double, rx: Double, ry: Double) -> (Bool, [String]) {
    if abs(thetaDeg) < 1e-9 { return (false, []) }
    let targets = selectionToIds(model.document)
    let matrix = TransformApply.rotateMatrix(thetaDeg: thetaDeg, rx: rx, ry: ry)
    let paths = selectionPaths(model.document)
    model.setDocument(composeMatrixOverPaths(model.document, paths, matrix, strokeFactor: nil, corners: nil))
    return (true, targets)
}

/// Apply a shear of `angleDeg` along `axis` (with `axisAngleDeg` for custom)
/// around `(rx, ry)`. Returns (changed, targets); false for a zero-angle no-op.
/// Mirrors Rust `apply_shear`.
func applyShear(
    _ model: Model, angleDeg: Double, axis: String, axisAngleDeg: Double, rx: Double, ry: Double
) -> (Bool, [String]) {
    if abs(angleDeg) < 1e-9 { return (false, []) }
    let targets = selectionToIds(model.document)
    let matrix = TransformApply.shearMatrix(angleDeg: angleDeg, axis: axis, axisAngleDeg: axisAngleDeg, rx: rx, ry: ry)
    let paths = selectionPaths(model.document)
    model.setDocument(composeMatrixOverPaths(model.document, paths, matrix, strokeFactor: nil, corners: nil))
    return (true, targets)
}

// MARK: - The op-error channel (Arc 1 S3)
//
// `opApply` SIGNALS a rejected op without changing document behavior: the
// silent-skip DOCUMENT semantics are golden-pinned spec (every skip mutates
// nothing and journals nothing, exactly as before), but the dispatcher now
// reports WHY an op was skipped. The invariant: an op errs exactly when the
// dispatcher rejects it for a FAULT before `recordOp` — a malformed envelope,
// an unknown verb, a missing/mistyped required param, or an addressed target
// that does not exist. Benign no-ops (empty-selection delete, identity
// transforms, move-up-at-top, empty wrap paths) and by-design defaults stay
// nil (success) — they are fully processed ops whose effect is legitimately
// nothing. Journals only ever contain succeeded ops, so replaying a journal
// must never err (the fixture runner asserts this). Mirrors Rust `OpError`.
//
// The six classes are FROZEN (the cross-language taxonomy; fixtures assert
// the bare class name via per-op `expected_error` fields). Detail payloads
// (param name / verb / target id) are description-only diagnostics.
public enum OpApplyError: Equatable, CustomStringConvertible {
    /// The op envelope has no string `"op"` verb.
    case malformedEnvelope
    /// The verb is not in the dispatch vocabulary.
    case unknownVerb(name: String)
    /// A required param is absent from the op object.
    case missingParam(name: String)
    /// A required param is present but has the wrong type / an unaccepted value.
    case badParamType(name: String)
    /// The op addresses a target (id or path) that does not exist.
    case missingTarget(id: String)
    /// The op would write into a layer that is locked (LAYER_STRUCTURE.md §17.3).
    case lockedTarget

    /// The bare class name — the cross-language `expected_error` contract
    /// (fixtures assert exactly this string). Mirrors Rust `class_name()`.
    public var className: String {
        switch self {
        case .malformedEnvelope: return "MalformedEnvelope"
        case .unknownVerb: return "UnknownVerb"
        case .missingParam: return "MissingParam"
        case .badParamType: return "BadParamType"
        case .missingTarget: return "MissingTarget"
        case .lockedTarget: return "LockedTarget"
        }
    }

    public var description: String {
        switch self {
        case .malformedEnvelope: return "MalformedEnvelope"
        case .unknownVerb(let name): return "UnknownVerb(\(name))"
        case .missingParam(let name): return "MissingParam(\(name))"
        case .badParamType(let name): return "BadParamType(\(name))"
        case .missingTarget(let id): return "MissingTarget(\(id))"
        case .lockedTarget: return "LockedTarget"
        }
    }
}

/// Classify a failed required-param read: absent key ⇒ `missingParam`,
/// present-but-unparsable (wrong type / unaccepted value) ⇒ `badParamType`.
/// The parse helpers (`parsePath` / `strField` / `parseSerdeElement` / …)
/// merge both cases into nil; this splits them. Mirrors Rust `req_err`.
private func reqErr(_ op: [String: Any], _ name: String) -> OpApplyError {
    op[name] == nil ? .missingParam(name: name) : .badParamType(name: name)
}

/// The single op dispatcher (OP_LOG.md §4). Applies one primitive op to the
/// model (via `controller`) and records it into the open transaction (the
/// `checkpoint_equivalence` gate, §5-6). History-navigation ops
/// (`snapshot`/`undo`/`redo`) manage the transaction boundary / journal cursor
/// and are NOT primitive ops, so they return WITHOUT being journaled. `recordOp`
/// is a no-op when no transaction is open, so this is safe to call
/// unconditionally. Mirrors Rust `op_apply`.
///
/// Returns the `OpApplyError` exactly when the op was rejected for a fault
/// before `recordOp` (Arc 1 S3 — a SIGNAL, not a behavior change: every error
/// path mutates nothing and journals nothing, byte-identical to the prior
/// silent skip); nil on success, including the benign no-ops. Deliberately an
/// Optional return, NOT `throws`: all production call sites are statement-
/// position and stay compile-safe under `@discardableResult`; the fixture
/// runners assert the result against per-op `expected_error` fields, and
/// journal replay asserts nil.
@discardableResult
public func opApply(
    _ model: Model, _ controller: Controller, _ op: [String: Any]
) -> OpApplyError? {
    guard let name = op["op"] as? String else {
        // A primitive op with no verb is malformed; skip it (never crash).
        return .malformedEnvelope
    }
    // History-navigation ops (OP_LOG.md §5): they manage transaction boundaries
    // / the journal cursor and are NOT primitive ops, so they are never
    // journaled. `snapshot` commits the prior action's transaction and opens a
    // new one; undo/redo end the open context and move the cursor.
    switch name {
    case "snapshot":
        model.commitTxn()
        model.beginTxn()
        return nil
    case "undo":
        model.undo()
        return nil
    case "redo":
        model.redo()
        return nil
    default:
        break
    }
    // OP_LOG.md §9 (Increment 3b-B) — close the subsequent-drag-frame journaling
    // hole. Every verb below except `select_rect` is an UNDOABLE mutation. On a
    // bare drag frame (selection.yaml emits `doc.snapshot` only on the FIRST
    // mousemove), no transaction is open, so `recordOp` would drop the op and
    // the batch owner's `nameTxn`/`commitTxn` would have nothing to commit.
    // Opening the transaction HERE — and leaving it OPEN — makes the mutation
    // land in `recordOp` and the batch owner (`runEffects`) names + commits the
    // single transaction. `beginTxn` is a no-op while one is already open, so
    // the harness (which always brackets around `opApply`) and the snapshot-led
    // first frame are byte-unchanged. `select_rect` is EXCLUDED: it only changes
    // selection (non-undoable, serialized state), so a bare marquee must stay
    // journal-neutral — opening a txn for it would spuriously journal a
    // selection-only batch as an undoable step. `select_by_ids` is the
    // id-primary twin (selection-only, non-undoable), so it is excluded for the
    // identical reason. `select_element` is the path-addressed click seam —
    // selection-only for exactly the same reason as `select_rect`, and excluded
    // on the same grounds. `select_all` (LAYER_STRUCTURE.md §16) and
    // `add_to_selection` join the list for the same reason; the set is named
    // once, in `isSelectionOnlyVerb`, so a new selection verb has ONE place to
    // register rather than a growing `&&` chain that is easy to miss.
    if !isSelectionOnlyVerb(name) && !model.isInTxn {
        model.beginTxn()
    }
    // Fork-4 `targets` (OP_LOG.md §9). Populated for the THREE replay-safe verbs
    // `captureRecipe` consumes; every other verb keeps it empty.
    // `move_selection`/`copy_selection` resolve the source ids BEFORE the
    // mutation (a copy is born id-less; a move can change which ids are
    // selected — pre-mutation avoids the post-mutation-id hazard). `select_rect`
    // resolves AFTER its Controller call (the selection it just established IS
    // the keystone targets).
    var targets: [String] = []
    if name == "move_selection" || name == "copy_selection" {
        targets = selectionToIds(model.document)
    }
    switch name {
    // id-primary op family (OP_LOG.md §5 Fork 4 / RECORDED_ELEMENTS.md).
    // Operand ids come from the OP'S OWN PARAMS (never doc.selection), so
    // snapshot and replay apply identical operands (the §7 determinism rule).
    // Each `*_by_ids` re-establishes the working selection from its own ids
    // (via the SHARED `applySelectByIds` body) BEFORE routing through the SAME
    // `Controller` mutator the selection-relative verb uses, so the replayed
    // document+selection is byte-identical to `[select_rect, move_selection]`
    // (the byte-gate reconciliation, OP_LOG.md §6).
    case "select_by_ids":
        // Selection-only / non-undoable (like select_rect): write the resolved
        // selection BY PATH in document order; targets = the resolved ids (the
        // keystone the recipe seeds its working set from).
        let ids = strListField(op, "ids")
        targets = applySelectByIds(model, controller, ids)
    case "move_by_ids":
        // Set the working selection from the OP's ids, then run the SAME
        // mutator `move_selection` uses. targets = the operand ids (from
        // params, resolved to the selection) — never inferred post-mutation.
        let ids = strListField(op, "ids")
        targets = applySelectByIds(model, controller, ids)
        controller.moveSelection(dx: numField(op, "dx"), dy: numField(op, "dy"))
    case "copy_by_ids":
        // Resolve source selection directly without an intermediate
        // unbracketed selection write so focus/typing state stays aligned until
        // the single remapped copy edit runs.
        let from = strListField(op, "from")
        let srcSel = outermost(selectionForIds(model.document, from))
        targets = srcSel.compactMap { model.document.tryGetElement($0.path)?.id }
        controller.copySelection(of: srcSel, dx: numField(op, "dx"), dy: numField(op, "dy"))
    case "select_rect":
        // `root` (G11): the innermost isolation entry, written by the marquee
        // effect ONLY while isolated. A present root must be an array of
        // non-negative integers, or the op is BadParamType and does not run
        // unscoped. Twin of Rust op_apply's "select_rect".
        var root: ElementPath? = nil
        if let raw = op["root"] {
            let arr = raw as? [Any] ?? []
            let parsed = arr.compactMap { v -> Int? in
                guard let n = v as? NSNumber, !n.isBool, n.intValue >= 0 else { return nil }
                return n.intValue
            }
            guard raw is [Any], parsed.count == arr.count else {
                return .badParamType(name: "root")
            }
            root = parsed
        }
        controller.selectRect(
            x: numField(op, "x"),
            y: numField(op, "y"),
            width: numField(op, "width"),
            height: numField(op, "height"),
            extend: boolField(op, "extend", false),
            root: root)
        // Keystone: the resolved selection is this op's targets, so
        // captureRecipe can seed its working set (empty targets ⇒ empty
        // recipe). Resolved AFTER the Controller call.
        targets = selectionToIds(model.document)
    // The path-addressed CLICK seam — the same `Controller.selectElement` the
    // Type / Type-on-Path tools call after they create an element, and the site
    // transcripts/LAYER_STRUCTURE.md §13 rules on (its own-flag `isLocked` read
    // sat one line above an INHERITED `effectiveVisibility` read). Selection-only
    // and non-undoable, exactly like `select_rect`. Routed through the production
    // Controller mutator, never a copy of it. Mirrors Rust's `select_element`.
    case "select_element":
        guard let path = parsePath(op["path"]) else { return reqErr(op, "path") }
        // A path that names no element is an addressed target that does not
        // exist — the MissingTarget class, not a benign no-op. (A REFUSED select
        // is a different thing: the element is there and the answer is "no",
        // which succeeds with an unchanged selection.) `selectElement` traps on
        // an empty or out-of-range path, so this guard is also what keeps a
        // malformed op an ERROR rather than a crash.
        guard !path.isEmpty, model.document.tryGetElement(path) != nil else {
            return .missingTarget(id: String(describing: path))
        }
        controller.selectElement(path)
        targets = selectionToIds(model.document)
    // The Layers select square's DIRECT selection (STATUS-jas item 38): the
    // selection becomes exactly the element at `path`, never lifted to a
    // grouped child's group (both native trees' squares do not lift). An
    // absent or empty path is MissingTarget. Mirrors Rust's `select_path`.
    case "select_path":
        guard let path = parsePath(op["path"]) else { return reqErr(op, "path") }
        guard !path.isEmpty, model.document.tryGetElement(path) != nil else {
            return .missingTarget(id: String(describing: path))
        }
        controller.setSelection([ElementSelection.all(path)])
        targets = selectionToIds(model.document)
    // The document's TARGET layer, where a new element lands (STATUS-jas item
    // 38 (iii)): the top-level index of `path`, the layer a Layers row belongs
    // to. Selection-class: no undo step. An empty path or an absent layer is
    // MissingTarget. Mirrors Rust's `set_target_layer`.
    case "set_target_layer":
        guard let path = parsePath(op["path"]) else { return reqErr(op, "path") }
        guard let layer = path.first, layer < model.document.layers.count else {
            return .missingTarget(id: String(describing: path))
        }
        model.setDocumentUnbracketed(model.document.replacing(selectedLayer: layer), intent: .activeLayer)
    // SELECT ALL — transcripts/LAYER_STRUCTURE.md §16 (RULED 2026-07-28): it
    // selects TOP-LEVEL objects, a group counting as ONE. Before this verb
    // nothing shared could reach `selectAll` in either port, which is how this
    // port's group-expanding version (a selection containing an element AND its
    // own descendants) survived unadjudicated. Routed through the production
    // `Controller.selectAll`, never a copy of it. Mirrors Rust's `select_all`.
    case "select_all":
        controller.selectAll()
        targets = selectionToIds(model.document)
    // The ADDITIVE selection seam — the same `Controller.addToSelection` the
    // YAML effect `doc.add_to_selection` calls (shift-click). It is the one
    // production site whose contract is "idempotent: no-op if the path is
    // already selected", so it is what a corpus case can use to watch the DEDUP
    // guard that `Selection` being an ordered array makes manual
    // (LAYER_STRUCTURE.md §10, "THE MIGRATION HAZARD").
    case "add_to_selection":
        guard let path = parsePath(op["path"]) else { return reqErr(op, "path") }
        guard !path.isEmpty, model.document.tryGetElement(path) != nil else {
            return .missingTarget(id: String(describing: path))
        }
        controller.addToSelection(path)
        targets = selectionToIds(model.document)
    case "move_selection":
        controller.moveSelection(dx: numField(op, "dx"), dy: numField(op, "dy"))
    case "copy_selection":
        controller.copySelection(dx: numField(op, "dx"), dy: numField(op, "dy"))
    case "assign_id":
        guard let path = parsePath(op["path"]) else { return reqErr(op, "path") }
        guard let id = strField(op, "id") else { return reqErr(op, "id") }
        controller.assignId(path, id: id)
    case "create_reference":
        guard let targetPath = parsePath(op["target_path"]) else {
            return reqErr(op, "target_path")
        }
        guard let targetId = strField(op, "target_id") else { return reqErr(op, "target_id") }
        guard let refId = strField(op, "ref_id") else { return reqErr(op, "ref_id") }
        controller.createReference(targetPath, targetId: targetId, refId: refId)
    // Symbols P2 operations (SYMBOLS.md §7). Value-in-op: the ids and paths are
    // read literally from the payload, exactly like the create_reference arm.
    case "make_symbol":
        guard let path = parsePath(op["path"]) else { return reqErr(op, "path") }
        guard let masterId = strField(op, "master_id") else { return reqErr(op, "master_id") }
        guard let refId = strField(op, "ref_id") else { return reqErr(op, "ref_id") }
        controller.makeSymbol(path, masterId: masterId, refId: refId)
    case "place_instance":
        guard let masterId = strField(op, "master_id") else { return reqErr(op, "master_id") }
        guard let refId = strField(op, "ref_id") else { return reqErr(op, "ref_id") }
        controller.placeInstance(masterId: masterId, refId: refId)
    // ── Concept-pack ops (CONCEPTS.md §6-7) ──
    // The two verbs the Concepts panel emits, given journal-replay arms so a
    // placed/edited concept instance survives capture+replay byte-identically
    // (the §7 determinism rule). Both carry every operand VALUE-IN-OP: the
    // concept id, the RESOLVED default params, and the minted elem id (place);
    // the path, param name, and committed value (set). Nothing is re-derived on
    // replay (the registry could have changed), so replay reconstructs the
    // exact Generated instance the live edit produced. A malformed payload SKIPS
    // (never crashes, never journals).
    case "place_concept_instance":
        guard let conceptId = strField(op, "concept_id") else { return reqErr(op, "concept_id") }
        guard let elemId = strField(op, "elem_id") else { return reqErr(op, "elem_id") }
        let params = (op["params"] as? [String: Any]) ?? [:]
        controller.placeConceptInstance(
            conceptId: conceptId, params: params, elemId: elemId)
    case "set_concept_param":
        guard let path = parsePath(op["path"]) else { return reqErr(op, "path") }
        guard let pname = strField(op, "name") else { return reqErr(op, "name") }
        controller.setConceptParam(path, name: pname, value: numField(op, "value"))
    // Apply a concept operation (CONCEPTS.md §9). `op_id` rides as journal
    // metadata (the semantic verb); `changes` is the production-RESOLVED param
    // map (value-in-op) that is actually applied — replay merges it and never
    // re-evaluates the operation's expressions nor consults the registry. A
    // malformed / missing payload SKIPS (the controller no-ops on an empty /
    // non-object `changes`, so nothing journals).
    case "apply_concept_operation":
        guard let path = parsePath(op["path"]) else { return reqErr(op, "path") }
        guard let changes = op["changes"] as? [String: Any] else {
            return reqErr(op, "changes")
        }
        controller.applyConceptOperation(path, changes: changes)
    // Promote a raw shape to a Generated concept instance (CONCEPTS.md §10 — the
    // fitter / `promote`). Every operand is value-in-op: the detection ran at
    // production time, so replay just rebuilds the element. The `transform` is the
    // 6-element matrix `[a,b,c,d,e,f]` (default identity); `params` defaults to
    // empty. A malformed / missing path or concept_id SKIPS (never crashes, never
    // journals). Mirrors the Rust `promote_to_concept` arm.
    case "promote_to_concept":
        guard let path = parsePath(op["path"]) else { return reqErr(op, "path") }
        guard let conceptId = strField(op, "concept_id") else { return reqErr(op, "concept_id") }
        let params = (op["params"] as? [String: Any]) ?? [:]
        let transform = parseTransform(op["transform"])
        controller.promoteToConcept(
            path, conceptId: conceptId, params: params, transform: transform)
    // The fill/stroke widget's Gradient button (GRADIENT.md §Fill-type
    // coupling): every selected member whose active attribute holds no
    // gradient takes its own solid colour's seed. Selection-relative: the seed
    // is a function of the document the op applies to, so replay rebuilds it.
    case "promote_to_gradient":
        guard let fillOnTop = requiredBool(op, "fill_on_top") else { return reqErr(op, "fill_on_top") }
        controller.promoteSelectionToGradient(fillOnTop: fillOnTop)
    // The fill/stroke widget's Color button (GRADIENT.md §Demotion to solid):
    // every selected member whose active attribute holds a gradient takes its
    // first stop as the solid. Selection-relative, as promote_to_gradient.
    case "demote_to_solid":
        guard let fillOnTop = requiredBool(op, "fill_on_top") else { return reqErr(op, "fill_on_top") }
        controller.demoteSelectionToSolid(fillOnTop: fillOnTop)
    case "detach":
        guard let path = parsePath(op["path"]) else { return reqErr(op, "path") }
        controller.detach(path)
    case "redefine":
        guard let masterId = strField(op, "master_id") else { return reqErr(op, "master_id") }
        guard let path = parsePath(op["path"]) else { return reqErr(op, "path") }
        guard let refId = strField(op, "ref_id") else { return reqErr(op, "ref_id") }
        controller.redefine(masterId: masterId, path, refId: refId)
    case "duplicate_symbol":
        guard let masterId = strField(op, "master_id") else { return reqErr(op, "master_id") }
        guard let newId = strField(op, "new_id") else { return reqErr(op, "new_id") }
        controller.duplicateSymbol(masterId: masterId, newId: newId, name: strField(op, "name"))
    case "delete_symbol":
        guard let masterId = strField(op, "master_id") else { return reqErr(op, "master_id") }
        controller.deleteSymbol(masterId: masterId)
    // Symbols P4 (SYMBOLS.md §4 / Fork F2). Value-in-op: the instance transform
    // is carried in the payload as {a,b,c,d,e,f} and applied verbatim.
    case "set_instance_transform":
        guard let path = parsePath(op["path"]) else { return reqErr(op, "path") }
        guard let t = op["transform"] as? [String: Any] else {
            return reqErr(op, "transform")
        }
        let transform = Transform(
            a: numField(t, "a"), b: numField(t, "b"), c: numField(t, "c"),
            d: numField(t, "d"), e: numField(t, "e"), f: numField(t, "f"))
        controller.setInstanceTransform(path, transform: transform)
    // Structural tree-mutation verbs (OP_LOG.md §9 Phase P4). delete_at /
    // delete_selection / insert_after / insert_at mutate the element TREE through
    // the SHARED helpers, so the production handlers and these arms share ONE
    // mutation body. The inserting verbs carry the WHOLE element as LITERAL serde
    // JSON (value-in-op) — `parseSerdeElement` deserializes it defensively (a
    // non-Element value SKIPS). A no-op edit (absent delete path / empty
    // selection) journals nothing.
    case "delete_at":
        guard let path = parsePath(op["path"]) else { return reqErr(op, "path") }
        // An empty path addresses no element (mirrors Rust, where getElement
        // on [] resolves nothing) — the addressed target is missing.
        guard !path.isEmpty else { return .missingTarget(id: "[]") }
        let (changed, t) = applyDeleteElementAt(model, path)
        if !changed {
            // The path resolves to no element — the addressed target is
            // missing (distinct from the benign empty-selection delete).
            return .missingTarget(id: String(describing: path))
        }
        targets = t
    case "delete_selection":
        let (changed, t) = applyDeleteSelection(model)
        if !changed {
            // Benign no-op: an empty-selection delete succeeds by the S3
            // taxonomy (the operand set is legitimately empty).
            return nil
        }
        targets = t
    case "insert_after":
        guard let path = parsePath(op["path"]) else { return reqErr(op, "path") }
        // Swift skips an empty-path insert_after (the top level is [Layer]);
        // classified as a missing target. (Rust journals it as a document-layer
        // no-op — an out-of-corpus divergence predating the error channel.)
        guard !path.isEmpty else { return .missingTarget(id: "[]") }
        guard let element = parseSerdeElement(op) else { return reqErr(op, "element") }
        targets = applyInsertElementAfter(model, path, element)
    case "insert_at":
        guard let parentPath = parsePath(op["parent_path"]) else {
            return reqErr(op, "parent_path")
        }
        guard let element = parseSerdeElement(op) else { return reqErr(op, "element") }
        let index = uintField(op, "index")
        targets = applyInsertElementAt(model, parentPath, index, element)
    // Group/layer wrapping verbs (OP_LOG.md §9 Phase P5). Each is a MULTI-STEP
    // mutation (collect, reverse-delete, build container, insert) that replays as
    // ONE deterministic op. `paths` is parsed defensively (malformed list SKIPS;
    // empty list is a no-op). `wrap_in_layer` carries the RESOLVED name LITERAL.
    // An optional value-in-op `id` assigns the container id.
    case "wrap_in_group":
        guard let paths = parsePathList(op["paths"]) else { return reqErr(op, "paths") }
        if paths.isEmpty {
            // Benign no-op: an empty paths list succeeds by the S3 taxonomy
            // (like an empty-selection delete).
            return nil
        }
        let (changed, t) = applyWrapInGroup(model, paths, strField(op, "id"))
        if !changed {
            // Non-empty paths but no source element resolved — the addressed
            // targets are missing.
            return .missingTarget(id: String(describing: paths))
        }
        targets = t
    // The Layers panel's drop (layers.yaml, Drag-and-Drop).
    case "move_elements":
        guard let paths = parsePathList(op["paths"]) else { return reqErr(op, "paths") }
        guard let parent = parsePath(op["parent"]) else { return reqErr(op, "parent") }
        guard let index = jsonInt(op["index"]), index >= 0 else { return reqErr(op, "index") }
        if paths.isEmpty {
            // Benign no-op (see wrap_in_group).
            return nil
        }
        guard let (changed, t) = applyMoveElements(model, paths, parent, index) else {
            return .missingTarget(id: "\(paths) to \(index) of \(parent)")
        }
        if !changed { return nil }
        targets = t
    case "wrap_in_layer":
        guard let paths = parsePathList(op["paths"]) else { return reqErr(op, "paths") }
        if paths.isEmpty {
            // Benign no-op (see wrap_in_group).
            return nil
        }
        let nm = strField(op, "name") ?? ""
        let (changed, t) = applyWrapInLayer(model, paths, nm, strField(op, "id"))
        if !changed {
            return .missingTarget(id: String(describing: paths))
        }
        targets = t
    // PASTE (LAYER_STRUCTURE.md R2/R3). VALUE-IN-OP, and it has to be: the
    // clipboard is EXTERNAL state, so a journaled paste that re-read the
    // pasteboard on replay would not be a function of the journal. `svg` is
    // therefore the fragment MARKUP, carried literally — the same string the
    // production path reads off `NSPasteboard`, parsed by the same
    // `svgToDocument`. `preserve_layers` selects R3 over R2 and defaults to
    // false; `offset` defaults to 0.0, which is `paste_in_place`.
    //
    // This arm and `EditClipboard.pasteClipboard` call ONE body
    // (`applyPasteClipboardText`), which is the point: LAYER_STRUCTURE.md §5
    // records that no corpus vector could reach ANY paste behaviour in EITHER
    // port, so R2/R3 would have landed unwatched. A verb that re-implemented the
    // paste would be a decoy.
    //
    // BOTH params also route through `pasteRunApply`, so the cumulative offset
    // run (`actions.yaml` paste) is the same run whichever one a vector uses.
    // `offset` is therefore the BASE STEP, not the distance travelled: a vector
    // pasting one payload three times at offset 24 lands at 24, 48, 72.
    case "paste":
        let offset = numField(op, "offset")
        let preserve = boolField(op, "preserve_layers", false)
        // `text` = the RAW CLIPBOARD PAYLOAD, before any branch is chosen — the
        // D4/D5 dispatch (`paste_clipboard_text.json`). JSON null (NSNull) means
        // the clipboard read FAILED; the empty string means it succeeded and was
        // empty; both are no-ops, and they are distinct inputs so the corpus can
        // pin each. `svg` = the fragment MARKUP, which presupposes the SVG
        // branch was already taken (`paste_layers.json`). Not two paths: a
        // `text` payload that IS SVG lands in the same `pasteFragmentInto` body,
        // which the two families pin by SHARING one golden file.
        let changed: Bool
        if op["text"] != nil {
            changed = applyPasteClipboardText(model, text: strField(op, "text"),
                                              offset: offset, preserveLayers: preserve)
        } else {
            guard let svg = strField(op, "svg") else { return reqErr(op, "svg") }
            changed = applyPaste(model, svg: svg, offset: offset,
                                 preserveLayers: preserve)
        }
        if !changed && pasteRefusedByTheLock(model.document, op, preserveLayers: preserve) {
            return .lockedTarget
        }
        if !changed {
            // Benign no-op by the S3 taxonomy: an empty / unreadable clipboard,
            // or an empty / unparseable fragment, is not a missing target.
            return nil
        }
        // `targets` stays EMPTY, matching Rust: paste is not one of the
        // replay-safe verbs `captureRecipe` consumes.
    case "unpack_group_at":
        guard let path = parsePath(op["path"]) else { return reqErr(op, "path") }
        let (changed, t) = applyUnpackGroupAt(model, path)
        if !changed {
            // No Group at the path (absent element or a non-Group) — the
            // addressed target is missing.
            return .missingTarget(id: String(describing: path))
        }
        targets = t
    // The Layers-panel LOCK BUTTON's document work (`actions.yaml`
    // §toggle_element_lock). Until LOCKINHERIT this behaviour lived only behind
    // a SwiftUI closure and a Dioxus click handler, so NO shared fixture could
    // reach it and the materialization design it implemented was watched by
    // nothing cross-language. The verb routes through the SAME pure
    // `Document.togglingElementLock` the panel calls. Mirrors Rust's arm.
    case "toggle_element_lock":
        guard let path = parsePath(op["path"]) else { return reqErr(op, "path") }
        guard !path.isEmpty, model.document.tryGetElement(path) != nil else {
            return .missingTarget(id: String(describing: path))
        }
        model.editDocument(model.document.togglingElementLock(at: path))
    // The Layers row's eye and rename commit (STATUS-jas item 38), through the
    // pure `Document.cyclingElementVisibility` / `namingElement`. Mirrors
    // Rust's arm.
    case "cycle_element_visibility", "set_element_name":
        guard let path = parsePath(op["path"]) else { return reqErr(op, "path") }
        guard !path.isEmpty, model.document.tryGetElement(path) != nil else {
            return .missingTarget(id: String(describing: path))
        }
        if name == "cycle_element_visibility" {
            model.editDocument(model.document.cyclingElementVisibility(at: path))
        } else {
            model.editDocument(model.document.namingElement(at: path, op["name"] as? String ?? ""))
        }
    // The Layers solo's write (STATUS-jas item 8): one element's own
    // visibility, by name. Mirrors Rust's arm: a path naming no element is a
    // missing target, an unknown name a missing required argument.
    case "set_element_visibility":
        guard let path = parsePath(op["path"]) else { return reqErr(op, "path") }
        // A table, not a `switch`: `check_op_vocabulary` reads every string
        // `case` in this function as an op name.
        let byName: [String: Visibility] = ["preview": .preview, "outline": .outline, "invisible": .invisible]
        guard let vis = (op["visibility"] as? String).flatMap({ byName[$0] }) else {
            return reqErr(op, "visibility")
        }
        guard !path.isEmpty, model.document.tryGetElement(path) != nil else {
            return .missingTarget(id: String(describing: path))
        }
        model.editDocument(model.document.settingElementVisibility(at: path, vis))
    case "lock_selection":
        controller.lockSelection()
    case "unlock_all":
        controller.unlockAll()
    // Row 169: the opacity-mask verbs by name (`doc.op`), each the Controller
    // law the Opacity panel's Make Mask / Release run; `clip` and `invert`
    // default false. Rust `op_apply` the same.
    case "make_mask":
        controller.makeMaskOnSelection(clip: boolField(op, "clip", false), invert: boolField(op, "invert", false))
    case "release_mask":
        controller.releaseMaskOnSelection()
    // Make Mask / Release as ONE verb: release when every selected element has
    // a mask (`selectionHasMask`), else make. Rust `op_apply` the same.
    // The Opacity menu's Disable / Unlink Opacity Mask (row 172). Rust the same.
    // The Opacity panel's Clip and Invert Mask checkboxes (row 169 slice 2).
    case "set_mask_clip":
        controller.setMaskClipOnSelection(boolField(op, "clip", false))
    case "set_mask_invert":
        controller.setMaskInvertOnSelection(boolField(op, "invert", false))
    case "toggle_mask_disabled":
        controller.toggleMaskDisabledOnSelection()
    case "toggle_mask_linked":
        controller.toggleMaskLinkedOnSelection()
    case "toggle_mask":
        if selectionHasMask(model.document) {
            controller.releaseMaskOnSelection()
        } else {
            controller.makeMaskOnSelection(clip: boolField(op, "clip", false), invert: boolField(op, "invert", false))
        }
    case "hide_selection":
        controller.hideSelection()
    case "show_all":
        controller.showAll()
    // The Object menu's composite verbs by name (`doc.op`), each the production
    // Controller law; none mints an id. Rust `op_apply` the same.
    case "group_selection":
        controller.groupSelection()
    case "ungroup_selection":
        controller.ungroupSelection()
    case "ungroup_all":
        controller.ungroupAll()
    // Tspan character-attribute write (TSPAN.md). char_start/char_end default
    // to 0 (an empty range no-ops inside the helper); a missing/non-text
    // target is a benign no-op. Mirrors the Rust arm exactly.
    case "set_character_attribute":
        guard let path = parsePath(op["path"]) else { return reqErr(op, "path") }
        guard let attribute = strField(op, "attribute") else {
            return reqErr(op, "attribute")
        }
        guard let value = strField(op, "value") else { return reqErr(op, "value") }
        applySetCharacterAttribute(
            model, path, uintField(op, "char_start"), uintField(op, "char_end"),
            attribute, value)
    // set_attr_on_selection (OP_LOG.md §9 Phase P6). A Model-runner verb, routed
    // through the SHARED helper so production and replay run the SAME Controller
    // mutator. An absent `value` key SKIPS; an empty `value` string maps to a
    // CLEAR (nil). An unknown attr or an ineffective edit records nothing.
    case "set_attr_on_selection":
        guard let attr = strField(op, "attr") else { return reqErr(op, "attr") }
        // An unsupported attribute is a param whose value is outside the
        // accepted domain — badParamType (classified here so the helper's
        // merged `changed == false` can stay the benign ineffective-edit
        // success below). Behavior-identical: the helper skips the same way.
        if attr != "stroke_brush" && attr != "stroke_brush_overrides" {
            return .badParamType(name: "attr")
        }
        // A missing `value` key is a hard skip (no silent clear). When present,
        // an empty string clears (nil); a non-empty string sets.
        guard op.keys.contains("value") else { return .missingParam(name: "value") }
        let value = (op["value"] as? String).flatMap { $0.isEmpty ? nil : $0 }
        let (changed, t) = applySetAttrOnSelection(model, controller, attr, value)
        if !changed {
            // Benign no-op: the write left every selected element unchanged
            // (or the selection is empty) — success by the taxonomy.
            return nil
        }
        targets = t
    // Transform trio (OP_LOG.md §9 Phase P7). scale_transform / rotate_transform
    // / shear_transform journal the CONFIRM apply through the SHARED helpers, so
    // the production confirm path and these replay arms compose the IDENTICAL
    // matrix. Each op carries RESOLVED LITERALS only. An IDENTITY transform is a
    // no-op that journals nothing. For copy=true the production confirm path
    // journals `copy_selection` as a SEPARATE op before the transform op.
    case "scale_transform":
        let (changed, t) = applyScale(
            model, sx: numField(op, "sx"), sy: numField(op, "sy"),
            rx: numField(op, "rx"), ry: numField(op, "ry"),
            scaleStrokes: boolField(op, "scale_strokes", true),
            scaleCorners: boolField(op, "scale_corners", false),
            // Absent: the stored-transform scale every earlier op meant.
            wrap: boolField(op, "wrap", false))
        if !changed {
            // Benign no-op: an identity transform succeeds by the S3 taxonomy.
            return nil
        }
        targets = t
    case "rotate_transform":
        let (changed, t) = applyRotate(
            model, thetaDeg: numField(op, "angle"),
            rx: numField(op, "rx"), ry: numField(op, "ry"))
        if !changed {
            // Benign no-op: a zero-angle rotation succeeds by the S3 taxonomy.
            return nil
        }
        targets = t
    case "shear_transform":
        let (changed, t) = applyShear(
            model, angleDeg: numField(op, "angle"),
            axis: strField(op, "axis") ?? "horizontal",
            axisAngleDeg: numField(op, "axis_angle"),
            rx: numField(op, "rx"), ry: numField(op, "ry"))
        if !changed {
            // Benign no-op: a zero-angle shear succeeds by the S3 taxonomy.
            return nil
        }
        targets = t
    // Boolean ops (OP_LOG.md §9): the destructive boolean combines the ≥2
    // selected sibling paths; `simplify` refits the (now-selected) output. Both
    // join the open transaction so the pair is one journaled Transaction.
    case "boolean_union":
        controller.applyDestructiveBoolean("union")
    case "simplify":
        controller.simplifySelection(precision: jsonNumber(op["precision"]) ?? 0.5)
    case "outline_stroke":
        controller.outlineStroke(brushes: op["brushes"] as? [String: Any] ?? [:])
    // Print-config field setters (OP_LOG.md §9 Phase P1). The eight print-config
    // doc.* verbs journal real ops: each op carries a RESOLVED `field`/`value`
    // (and `index` for ink). Routes through the SAME apply helpers as the print
    // dialog handlers. A type-mismatch skip mutates nothing AND records nothing.
    // targets stays EMPTY (document-global config).
    case let v where PRINT_CONFIG_VERBS.contains(v):
        guard let field = strField(op, "field") else { return reqErr(op, "field") }
        guard op.keys.contains("value") else { return .missingParam(name: "value") }
        guard let val = jsonToValue(op["value"]) else { return .badParamType(name: "value") }
        let index = uintField(op, "index")
        if !applyPrintConfigField(model, verb: v, field: field, val: val, index: index) {
            // Type-mismatch / unknown-field / out-of-range-ink-index skip: the
            // helper merges the three; the class is badParamType (the
            // field/value pair did not apply), matching Rust.
            return .badParamType(name: "value")
        }
    // Artboard doc.* setters (OP_LOG.md §9 Phase P2). Each carries RESOLVED
    // literals; the helper skips on a malformed payload / type mismatch / missing
    // id / no-op edit, in which case we journal nothing. targets carries the
    // written artboard id(s).
    case "set_artboard_field":
        guard let id = strField(op, "id") else { return reqErr(op, "id") }
        guard let field = strField(op, "field") else { return reqErr(op, "field") }
        guard op.keys.contains("value") else { return .missingParam(name: "value") }
        guard let val = jsonToValue(op["value"]) else { return .badParamType(name: "value") }
        // Split the helper's merged `false` for the error channel: a missing
        // artboard is missingTarget; an existing artboard with a field/value
        // that did not apply is badParamType. The existence pre-check reads
        // the same artboard list the helper does, so the behavior (skip,
        // journal nothing) is unchanged. Mirrors Rust.
        guard model.document.artboards.contains(where: { $0.id == id }) else {
            return .missingTarget(id: id)
        }
        if !applySetArtboardField(model, id: id, field: field, val: val) {
            return .badParamType(name: "value")
        }
        targets = [id]
    case "set_artboard_options_field":
        guard let field = strField(op, "field") else { return reqErr(op, "field") }
        guard op.keys.contains("value") else { return .missingParam(name: "value") }
        guard let val = jsonToValue(op["value"]) else { return .badParamType(name: "value") }
        if !applySetArtboardOptionsField(model, field: field, val: val) {
            // Non-bool value / unknown field (the helper merges both).
            return .badParamType(name: "value")
        }
    case "delete_artboard_by_id":
        guard let id = strField(op, "id") else { return reqErr(op, "id") }
        if !applyDeleteArtboardById(model, id: id) {
            // No artboard with this id — the addressed target is missing.
            return .missingTarget(id: id)
        }
        targets = [id]
    case "move_artboards_up":
        let ids = strListField(op, "ids")
        if !applyMoveArtboardsUp(model, ids) {
            // Benign no-op: move-up-at-top (or ids that select nothing)
            // succeeds by the S3 taxonomy.
            return nil
        }
        targets = ids
    case "move_artboards_down":
        let ids = strListField(op, "ids")
        if !applyMoveArtboardsDown(model, ids) {
            // Benign no-op (see move_artboards_up).
            return nil
        }
        targets = ids
    // The Artboards panel's drop.
    case "move_artboards_to":
        let ids = strListField(op, "ids")
        guard let index = jsonInt(op["index"]), index >= 0 else { return reqErr(op, "index") }
        guard let moved = moveArtboardsTo(model.document.artboards, ids, index) else {
            return .missingTarget(id: "place \(index)")
        }
        if moved.map(\.id) == model.document.artboards.map(\.id) { return nil }
        model.setDocument(withArtboards(model.document, moved))
        targets = ids
    // The OK of the dialog Rearrange All Artboards.
    case "rearrange_artboards":
        guard let layout = strField(op, "layout") else { return reqErr(op, "layout") }
        // 2.0 is a whole number; a dialog's field writes it so.
        guard let columns = jsonNumber(op["columns"] as Any), columns >= 1, columns == columns.rounded() else { return reqErr(op, "columns") }
        guard let spacing = jsonNumber(op["spacing"] as Any), spacing >= 0 else { return reqErr(op, "spacing") }
        let direction = op["direction"] == nil ? "ltr" : strField(op, "direction")
        guard direction == "ltr" || direction == "rtl" else { return reqErr(op, "direction") }
        let old = model.document
        guard let places = rearrangedArtboards(old.artboards, layout: layout, columns: Int(min(columns, 1e9)),
                                               rtl: direction == "rtl", spacing: spacing) else { return reqErr(op, "layout") }
        // One that stands there but for the last digit stands there.
        func way(_ from: Double, _ to: Double) -> Double { abs(to - from) < 1e-9 ? 0 : to - from }
        let by = Dictionary(zip(old.artboards, places).map { ($0.id, (way($0.x, $1.0), way($0.y, $1.1))) }, uniquingKeysWith: { a, _ in a })
        // Benign no-op: they stand there already.
        if by.values.allSatisfy({ $0 == (0, 0) }) { return nil }
        targets = old.artboards.map(\.id)
        model.setDocument(withArtboardsMoved(old, by: by, artwork: jsonBool(op["artwork"] as Any) ?? true))
    // Artboard id-minting verbs (OP_LOG.md §9 Phase P3). VALUE-IN-OP: the id was
    // minted ONCE at production capture time and recorded as a LITERAL; this arm
    // reads it VERBATIM and NEVER mints. targets carry the new id.
    case "create_artboard":
        // A missing id is missingParam; a present non-string / empty id is
        // badParamType (reqErr splits them). This arm must NEVER mint.
        guard let id = strField(op, "id"), !id.isEmpty else { return reqErr(op, "id") }
        let fields = op["fields"] as? [String: Any]
        applyCreateArtboard(model, id: id, fields: fields)
        targets = [id]
    case "duplicate_artboard":
        guard let sourceId = strField(op, "id"), !sourceId.isEmpty else {
            return reqErr(op, "id")
        }
        guard let newId = strField(op, "new_id"), !newId.isEmpty else {
            return reqErr(op, "new_id")
        }
        let name = strField(op, "name") ?? ""
        if !applyDuplicateArtboard(model, sourceId: sourceId, newId: newId, name: name,
                                   ox: numField(op, "offset_x"), oy: numField(op, "offset_y"),
                                   artwork: Set((op["artwork"] as? [[Int]]) ?? [])) {
            // No artboard with the source id — the addressed target is missing.
            return .missingTarget(id: sourceId)
        }
        targets = [newId]
    case "set_selection_fill":
        guard let rawColor = op["color"] else { return reqErr(op, "color") }
        if rawColor is NSNull {
            controller.setSelectionFill(nil)
        } else if let s = rawColor as? String,
                  let color = Color.fromHex(s.trimmingCharacters(in: .whitespacesAndNewlines)) {
            if let opacity = jsonNumber(op["opacity"]) {
                let clamped = min(1.0, max(0.0, opacity))
                controller.setSelectionFill(Fill(color: color, opacity: clamped))
            } else {
                controller.mapSelectionFill { ColorPanel.recolorFill($0, color) }
            }
        }
    case "edit_selection_color" where strField(op, "edit") == "swap":
        controller.swapSelectionPaint()
    case "swap_selection_arrowheads":
        controller.swapSelectionArrowheads()
    case "edit_selection_color":
        guard let edit = strField(op, "edit") else { return reqErr(op, "edit") }
        guard let fillOnTop = requiredBool(op, "fill_on_top") else { return reqErr(op, "fill_on_top") }
        let opacity = jsonNumber(op["opacity"])
        if edit == "fill_opacity" && opacity == nil {
            return reqErr(op, "opacity")
        }
        _ = controller.editSelectionColor(edit: edit, fillOnTop: fillOnTop, opacity: opacity)
    // Unknown verb: a malformed/unsupported production payload is skipped rather
    // than crashing. (The harness corpus only carries known verbs, so this never
    // fires under test — the byte-gate would catch a typo.)
    default:
        return .unknownVerb(name: name)
    }
    // Capture the op into the open transaction so the journal replays to the same
    // document — the checkpoint_equivalence gate (OP_LOG.md §5-6). `targets`
    // (Fork 4) is populated above for the three replay-safe verbs; empty for
    // every other verb. recordOp is a no-op when no transaction is open. `params`
    // carries the full op dict verbatim (verb included), matching the harness
    // recordOp site; the journal serializer strips the redundant "op" key.
    model.recordOp(PrimitiveOp(op: name, params: op, targets: targets))
    return nil
}
