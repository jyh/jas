// YAML tool-runtime effects — the platformEffects set that YamlTool
// (SWIFT_TOOL_RUNTIME.md Phase 5) registers before dispatching a tool
// handler. Mirrors the doc.* dispatcher the Rust port built inline in
// interpreter/effects.rs.
//
// Phase 2 of the Swift migration covers the selection-family effects
// that only depend on existing Controller APIs:
//   doc.snapshot
//   doc.clear_selection
//   doc.set_selection          { paths: [...] }
//   doc.add_to_selection       path  (raw array or expr)
//   doc.toggle_selection       path
//   doc.translate_selection    { dx, dy }
//   doc.copy_selection         { dx, dy }
//   doc.select_in_rect         { x1, y1, x2, y2, additive }
//   doc.partial_select_in_rect { x1, y1, x2, y2, additive }
//
// Later phases add doc.add_element, the buffer.* / anchor.* effects,
// and the doc.path.* suite as their supporting infra lands.

import Foundation

// MARK: - Public entrypoint

/// Build the platformEffects map YamlTool will hand to runEffects on
/// each dispatch. The returned closures capture `model` by reference
/// (Model is a class), so mutations apply in place.
///
/// Internal (not public) because `PlatformEffect` is a module-private
/// typealias in Effects.swift; same-module callers still see this.
func buildYamlToolEffects(model: Model) -> [String: PlatformEffect] {
    var effects: [String: PlatformEffect] = [:]

    // doc.snapshot — open the journal transaction (OP_LOG.md §9, Increment
    // 3b-B). `beginTxn` pushes the pre-edit undo checkpoint exactly like
    // `snapshot` did (so undo still works), but leaves the transaction OPEN so
    // the subsequent journaled verbs (select_rect / copy_selection /
    // move_selection) record into it; the batch owner (YamlTool.dispatch via
    // runEffects) names + commits it. Mirrors Rust's `doc.snapshot` →
    // `begin_txn`. `beginTxn` is a no-op while a transaction is already open, and
    // the no-op rule in `commitTxn` drops a zero-edit gesture's checkpoint. In a
    // pointer gesture it stays open to the gesture's end.
    effects["doc.snapshot"] = { _, _, _ in
        model.snapshotTxn()
        return nil
    }

    // doc.snapshot.restore — cancel the gesture (Escape, or the tool being
    // left): back to the document `doc.snapshot` opened its transaction on, and
    // no step. Mirrors Rust's `doc.snapshot.restore` -> `model.abort_txn()`.
    effects["doc.snapshot.restore"] = { _, _, _ in
        model.abortTxn()
        return nil
    }

    // doc.selection.capture / restore — the selection before a selection
    // tool's press, and back to it when the gesture is cancelled
    // (SELECTION_TOOL.md, Escape).
    effects["doc.selection.capture"] = { _, _, _ in
        model.captureSelection()
        return nil
    }
    effects["doc.selection.restore"] = { _, _, _ in
        model.restoreSelection()
        return nil
    }

    // doc.clear_selection — drop the whole selection.
    effects["doc.clear_selection"] = { _, _, _ in
        Controller(model: model).setSelection([])
        return nil
    }

    // doc.set_selection — { paths: [<path-spec>, ...] }. Invalid paths
    // (no element at path) are filtered out, matching the Rust port.
    effects["doc.set_selection"] = { spec, ctx, store in
        let paths = extractPathList(spec, store: store, ctx: ctx)
        let doc = model.document
        // UNGUARDED, matching jas_dioxus: it builds this selection with a plain
        // `collect()` and does not dedup either. Under `Set` this site silently
        // deduped a spec that named one path twice; it now behaves as the
        // canonical port does. Nothing in either port's corpus reaches a
        // repeated path here, so the choice is parity rather than measurement,
        // and it is stated rather than assumed (LAYER_STRUCTURE.md §10).
        var valid: Selection = []
        for p in paths where pathIsValid(doc, p) {
            valid.append(ElementSelection.all(p))
        }
        Controller(model: model).setSelection(valid)
        return nil
    }

    // doc.add_to_selection — `path` (raw array or expression).
    // Idempotent: no-op if the path is already in the selection. The guard used
    // to be inlined HERE, in the interpreter, where nothing shared could reach
    // it; it now lives in `Controller.addToSelection` exactly as Rust's does,
    // and the `add_to_selection` op verb drives the same function
    // (LAYER_STRUCTURE.md §10, "THE MIGRATION HAZARD").
    effects["doc.add_to_selection"] = { spec, ctx, store in
        guard let path = extractPath(spec, store: store, ctx: ctx) else {
            return nil
        }
        Controller(model: model).addToSelection(path)
        return nil
    }

    // doc.toggle_selection — add if absent, remove if present.
    effects["doc.toggle_selection"] = { spec, ctx, store in
        guard let path = extractPath(spec, store: store, ctx: ctx) else {
            return nil
        }
        var sel = model.document.selection
        if let pos = sel.firstIndex(where: { $0.path == path }) {
            sel.remove(at: pos)
        } else {
            // A path covered by a selected ANCESTOR toggles to nothing (§16.4,
            // `outermost`, at the write).
            sel.append(ElementSelection.all(path))
        }
        Controller(model: model).setSelection(sel)
        return nil
    }

    // doc.translate_selection — { dx, dy } (either numbers or expressions).
    // OP_LOG.md §9 (Increment 3b-B): one of the THREE production-journaled verbs.
    // Route through `opApply` (which calls the SAME `Controller.moveSelection`,
    // so the document mutation is byte-identical) so the move is journaled as
    // `move_selection` with pre-mutation `targets`. The op_apply call is INSIDE
    // the closure, reading the live selection at CALL TIME (the closure captures
    // `model` by reference). Mirrors Rust's `doc.translate_selection`.
    effects["doc.translate_selection"] = { spec, ctx, store in
        guard let args = spec as? [String: Any] else { return nil }
        let dx = evalNumber(args["dx"], store: store, ctx: ctx)
        let dy = evalNumber(args["dy"], store: store, ctx: ctx)
        if dx == 0 && dy == 0 { return nil }
        opApply(model, Controller(model: model),
                ["op": "move_selection", "dx": dx, "dy": dy])
        return nil
    }

    // data.set — { path, value }. Writes a value at a dotted path
    // inside store.data. Mirrors the JS Phase 1.13 effect.
    effects["data.set"] = { spec, ctx, store in
        guard let args = spec as? [String: Any],
              let path = args["path"] as? String, !path.isEmpty
        else { return nil }
        let value = resolveValueOrExpr(args["value"], store: store, ctx: ctx)
        store.setDataPath(path, value)
        return nil
    }

    effects["data.list_append"] = { spec, ctx, store in
        guard let args = spec as? [String: Any],
              let path = args["path"] as? String, !path.isEmpty
        else { return nil }
        let value = resolveValueOrExpr(args["value"], store: store, ctx: ctx)
        var arr = (store.getDataPath(path) as? [Any]) ?? []
        arr.append(value ?? NSNull())
        store.setDataPath(path, arr)
        return nil
    }

    effects["data.list_remove"] = { spec, ctx, store in
        guard let args = spec as? [String: Any],
              let path = args["path"] as? String, !path.isEmpty
        else { return nil }
        // saturatingInt mirrors Rust's `as usize` (risk R9).
        let index = saturatingInt(evalNumber(args["index"], store: store, ctx: ctx))
        guard var arr = store.getDataPath(path) as? [Any] else { return nil }
        if index >= 0 && index < arr.count {
            arr.remove(at: index)
            store.setDataPath(path, arr)
        }
        return nil
    }

    effects["data.list_insert"] = { spec, ctx, store in
        guard let args = spec as? [String: Any],
              let path = args["path"] as? String, !path.isEmpty
        else { return nil }
        let value = resolveValueOrExpr(args["value"], store: store, ctx: ctx)
        // saturatingInt mirrors Rust's `as usize` (risk R9).
        let index = saturatingInt(evalNumber(args["index"], store: store, ctx: ctx))
        var arr = (store.getDataPath(path) as? [Any]) ?? []
        let i = max(0, min(index, arr.count))
        arr.insert(value ?? NSNull(), at: i)
        store.setDataPath(path, arr)
        return nil
    }

    // brush.options_confirm — per-mode dispatch reading dialog
    // state. Phase 1 Calligraphic only. Used by the YAML
    // brush_options_confirm action's effects chain.
    effects["brush.options_confirm"] = { spec, ctx, store in
        let dialog = store.getDialogState()
        let params = store.getDialogParams() ?? [:]
        let mode = (params["mode"] as? String) ?? "create"
        let library = (params["library"] as? String) ?? ""
        let brushSlug = (params["brush_slug"] as? String) ?? ""
        let name = (dialog["brush_name"] as? String) ?? "Brush"
        let brushType = (dialog["brush_type"] as? String) ?? "calligraphic"
        // Through NSNumber: a dialog commit stores a whole number as a Swift
        // Int, which `as? Double` does not read (the artboard resize, #470).
        // A JSON true/false is an NSNumber too, and is NOT a number here
        // (Rust's `as_f64`; the brush_confirm corpus, row 417(b)).
        let angle = brushDialogNumber(dialog["angle"]) ?? 0.0
        let roundness = brushDialogNumber(dialog["roundness"]) ?? 100.0
        let size = brushDialogNumber(dialog["size"]) ?? 5.0
        // Each variation is assembled from three FLAT dialog keys (row 412):
        // the variation widget's nested binds (`dialog.size_variation.mode`)
        // were targets no port's event layer writes.
        let angleVar = brushDialogVariation(dialog, "angle")
        let roundnessVar = brushDialogVariation(dialog, "roundness")
        let sizeVar = brushDialogVariation(dialog, "size")

        var libKey = library
        if libKey.isEmpty {
            if let libs = store.getDataPath("brush_libraries") as? [String: Any],
               let firstKey = libs.keys.sorted().first {
                libKey = firstKey
            }
        }
        if libKey.isEmpty { return nil }

        switch mode {
        case "create":
            // Slug from name: ASCII letters and digits lowercased, every other
            // character -> '_', one for one ("Café²" is `caf__`), as the
            // reference and Rust do (row 417(a)). `isLetter` / `isNumber` alone
            // are Unicode and kept both of those characters.
            var raw = ""
            for ch in name {
                if ch.isASCII && (ch.isLetter || ch.isNumber) {
                    raw += String(ch).lowercased()
                } else {
                    raw += "_"
                }
            }
            let path = "brush_libraries.\(libKey).brushes"
            let existing: Set<String> = {
                guard let arr = store.getDataPath(path) as? [[String: Any]] else { return [] }
                return Set(arr.compactMap { $0["slug"] as? String })
            }()
            var slug = raw
            var n = 2
            while existing.contains(slug) {
                slug = "\(raw)_\(n)"
                n += 1
            }
            var brush: [String: Any] = [
                "name": name, "slug": slug, "type": brushType,
            ]
            if brushType == "calligraphic" {
                brush["angle"] = angle
                brush["roundness"] = roundness
                brush["size"] = size
                brush["angle_variation"] = angleVar
                brush["roundness_variation"] = roundnessVar
                brush["size_variation"] = sizeVar
            }
            brushAppendToLibrary(store: store, libId: libKey, brush: brush)
            store.setPanel("brushes", "selected_library", libKey)
            store.setPanel("brushes", "selected_brushes", [slug])
            syncCanvasBrushes(store: store)

        case "library_edit":
            if brushSlug.isEmpty { return nil }
            var patch: [String: Any] = ["name": name]
            if brushType == "calligraphic" {
                patch["angle"] = angle
                patch["roundness"] = roundness
                patch["size"] = size
                patch["angle_variation"] = angleVar
                patch["roundness_variation"] = roundnessVar
                patch["size_variation"] = sizeVar
            }
            brushUpdateInLibrary(store: store, libId: libKey, slug: brushSlug, patch: patch)
            syncCanvasBrushes(store: store)

        case "instance_edit":
            // The string is saved verbatim as `jas:stroke-brush-overrides`, so
            // it is written in Rust's and the reference's bytes (sorted keys,
            // a float as a float): the brush_confirm corpus pins them, and
            // JSONSerialization wrote `{"roundness":60,"size":40,"angle":30}`.
            // A Double's description is `30.0` / `12.5`, as serde_json and
            // `json.dumps` spell them. LIMIT: below 1e-4 and from 1e16 the
            // three spell exponents differently; the dialog never gets there.
            do {
                let s = "{\"angle\":\(angle),\"roundness\":\(roundness),\"size\":\(size)}"
                // OP_LOG.md §9 Phase P6 — route the brush-overrides write on the
                // selection through the SHARED `opApply` dispatcher
                // (`set_attr_on_selection`, the SAME setSelectionStrokeBrushOverrides
                // mutator) so this dialog-confirm gesture JOURNALS a real op. The
                // brush_options_confirm action emits no `snapshot`, so this owns
                // its own one-step named transaction (the write was previously a
                // self-bracketing editDocument).
                model.withTxn {
                    model.nameTxn("brush_options_confirm")
                    opApply(model, Controller(model: model),
                            ["op": "set_attr_on_selection",
                             "attr": "stroke_brush_overrides", "value": s])
                }
            }

        default:
            break
        }
        return nil
    }

    // brush.delete_selected — filter library.brushes against the
    // selected slug list, clear panel.brushes.selected_brushes, and
    // sync the canvas brush registry. Mirrors the JS Phase 1.13
    // effect.
    effects["brush.delete_selected"] = { spec, ctx, store in
        guard let args = spec as? [String: Any] else { return nil }
        let libId = evalStringValue(args["library"], store: store, ctx: ctx)
        let slugs = evalStringList(args["slugs"], store: store, ctx: ctx)
        if libId.isEmpty || slugs.isEmpty { return nil }
        brushFilterLibraryBySlug(store: store, libId: libId, slugs: Set(slugs))
        store.setPanel("brushes", "selected_brushes", [String]())
        // A brush for new strokes that is deleted is one no longer.
        AppBrushLibraries.forget(slugs, of: libId, from: store)
        syncCanvasBrushes(store: store)
        return nil
    }

    // brush.duplicate_selected — same library, " copy" name suffix,
    // unique <slug>_copy[_N] slug. Selection becomes the new copies.
    effects["brush.duplicate_selected"] = { spec, ctx, store in
        guard let args = spec as? [String: Any] else { return nil }
        let libId = evalStringValue(args["library"], store: store, ctx: ctx)
        let slugs = evalStringList(args["slugs"], store: store, ctx: ctx)
        if libId.isEmpty || slugs.isEmpty { return nil }
        let newSlugs = brushDuplicateInLibrary(store: store, libId: libId, slugs: slugs)
        store.setPanel("brushes", "selected_brushes", newSlugs)
        syncCanvasBrushes(store: store)
        return nil
    }

    // brush.sort_by_name — { library }: stable sort by name in CODE-POINT
    // order, as the reference's Python `str` and Rust's `str` compare. NOT
    // String `<`, which is canonical-equivalence aware and reads a decomposed
    // and a precomposed "é" as equal. A missing name is "".
    effects["brush.sort_by_name"] = { spec, ctx, store in
        guard let args = spec as? [String: Any] else { return nil }
        let libId = evalStringValue(args["library"], store: store, ctx: ctx)
        let path = "brush_libraries.\(libId).brushes"
        guard !libId.isEmpty, let brushes = store.getDataPath(path) as? [[String: Any]] else { return nil }
        func name(_ b: [String: Any]) -> String.UnicodeScalarView {
            ((b["name"] as? String) ?? "").unicodeScalars
        }
        let sorted = brushes.enumerated().sorted { x, y in
            let (a, b) = (name(x.element), name(y.element))
            if a.elementsEqual(b) { return x.offset < y.offset }
            return a.lexicographicallyPrecedes(b)
        }.map(\.element)
        store.setDataPath(path, sorted)
        syncCanvasBrushes(store: store)
        return nil
    }

    // brush.save_library — { library, name }: Save Brush Library's confirm
    // (the 2026-10-28 jas brush-library design, B.2; the reference's arm in
    // effects.py). Slug: ASCII letters lower-cased, ASCII letters and digits
    // kept, every other run one `_`, ends trimmed, `library` if empty. The
    // source's own slug saves IN PLACE; another existing slug takes the first
    // free `_2`, `_3`, … . A NEW library opens expanded and becomes the
    // selected library. One `{kind, slug, manifest}` request goes on
    // `store.pendingWrites` for the host. An empty name or a missing source
    // is a no-op.
    effects["brush.save_library"] = { spec, ctx, store in
        guard let args = spec as? [String: Any],
              let libs = store.getDataPath("brush_libraries") as? [String: Any],
              let (slug, saved) = savedLibrary(libs, args: args, store: store, ctx: ctx) else { return nil }
        store.setDataPath("brush_libraries.\(slug.slug)", saved)
        finishLibrarySave(store, kind: "brush", panel: "brushes", slug: slug, saved: saved)
        syncCanvasBrushes(store: store)
        return nil
    }

    // swatch.save_library — { library, name }: the same law over the swatch
    // libraries (design §3.4), which are app-global here
    // (`model.swatchLibraries`), queuing a `swatch_library` write.
    effects["swatch.save_library"] = { spec, ctx, store in
        guard let args = spec as? [String: Any],
              let (slug, saved) = savedLibrary(model.swatchLibraries.libs, args: args,
                                               store: store, ctx: ctx) else { return nil }
        model.swatchLibraries.libs[slug.slug] = saved
        finishLibrarySave(store, kind: "swatch", panel: "swatches", slug: slug, saved: saved)
        return nil
    }

    // gradient.save_library — { library, name }: the same law over the
    // app-global gradient tier (`model.gradientLibraries`, design 2026-11-17
    // §2); a NEW library becomes the active one.
    effects["gradient.save_library"] = { spec, ctx, store in
        guard let args = spec as? [String: Any],
              let (slug, saved) = savedLibrary(model.gradientLibraries.libs, args: args,
                                               store: store, ctx: ctx) else { return nil }
        model.gradientLibraries.libs[slug.slug] = saved
        finishLibrarySave(store, kind: "gradient", panel: "gradient", slug: slug, saved: saved)
        return nil
    }

    // brush.select_unused — { library }: replace the panel's brush selection
    // with every slug of that library, in library order, that no element in
    // the document carries as `strokeBrush == "<library>/<slug>"` (at any
    // depth, selected or not; only paths carry one).
    effects["brush.select_unused"] = { spec, ctx, store in
        guard let args = spec as? [String: Any] else { return nil }
        let libId = evalStringValue(args["library"], store: store, ctx: ctx)
        let path = "brush_libraries.\(libId).brushes"
        guard !libId.isEmpty, let brushes = store.getDataPath(path) as? [[String: Any]] else { return nil }
        var used = Set<String>()
        func walk(_ e: Element) {
            switch e {
            case .path(let p):
                if let b = p.strokeBrush, !b.isEmpty { used.insert(b) }
            case .group(let g):
                g.children.forEach(walk)
            case .layer(let l):
                l.children.forEach(walk)
            default:
                break
            }
        }
        model.document.layers.forEach { walk(.layer($0)) }
        let unused = brushes.compactMap { $0["slug"] as? String }
            .filter { !used.contains("\(libId)/\($0)") }
        store.setPanel("brushes", "selected_brushes", unused)
        return nil
    }

    // THE SWATCHES PANEL'S FIVE LIBRARY VERBS (actions.yaml; the reference is
    // workspace_interpreter/effects.py). They act on `model.swatchLibraries`,
    // the app-global libraries (``AppSwatchLibraries``), never the per-canvas
    // store; the selection is the panel's `selected_swatches` (INDICES).
    func swatchIndices(_ arg: Any?, _ store: StateStore, _ ctx: [String: Any]) -> [Int] {
        var raw: [Any] = []
        if let a = arg as? [Any] { raw = a }
        else if let e = arg as? String, case .list(let items) = evalExprAsValue(e, store: store, ctx: ctx) {
            raw = items.map { $0.value as Any }
        }
        return raw.compactMap { v -> Int? in
            guard let n = v as? NSNumber, CFGetTypeID(n) != CFBooleanGetTypeID(), n.doubleValue >= 0 else { return nil }
            return Int(n.doubleValue)
        }
    }
    func swatchLibrary(_ spec: Any?, _ store: StateStore, _ ctx: [String: Any]) -> (String, [[String: Any]])? {
        guard let args = spec as? [String: Any] else { return nil }
        let libId = evalStringValue(args["library"], store: store, ctx: ctx)
        guard !libId.isEmpty, let swatches = model.swatchLibraries.swatches(of: libId) else { return nil }
        return (libId, swatches)
    }
    func swatchHex(_ s: [String: Any]) -> String {
        SwatchesPanel.normalizeHex((s["color"] as? String) ?? "")
    }
    effects["swatch.duplicate_selected"] = { spec, ctx, store in
        guard var (libId, swatches) = swatchLibrary(spec, store, ctx) else { return nil }
        let indices = swatchIndices((spec as? [String: Any])?["indices"], store, ctx)
        var offset = 0
        var picked: [Int] = []
        for i in indices.sorted() {
            let pos = i + offset
            guard pos < swatches.count else { continue }
            var copy = swatches[pos]
            copy["name"] = "\((copy["name"] as? String) ?? "") copy"
            swatches.insert(copy, at: pos + 1)
            picked.append(pos + 1)
            offset += 1
        }
        model.swatchLibraries.setSwatches(swatches, of: libId)
        store.setPanel("swatches", "selected_swatches", picked)
        _ = libId
        return nil
    }
    effects["swatch.delete_selected"] = { spec, ctx, store in
        guard var (libId, swatches) = swatchLibrary(spec, store, ctx) else { return nil }
        let indices = swatchIndices((spec as? [String: Any])?["indices"], store, ctx)
        for i in indices.sorted(by: >) where i < swatches.count {
            swatches.remove(at: i)
        }
        model.swatchLibraries.setSwatches(swatches, of: libId)
        store.setPanel("swatches", "selected_swatches", [Int]())
        _ = libId
        return nil
    }
    // Stable, by CODE POINT (the brush sort's law): not String `<`, which is
    // canonical-equivalence aware, and not `sort`, which is not stable.
    effects["swatch.sort_by_name"] = { spec, ctx, store in
        guard let (libId, swatches) = swatchLibrary(spec, store, ctx) else { return nil }
        func name(_ s: [String: Any]) -> String.UnicodeScalarView { ((s["name"] as? String) ?? "").unicodeScalars }
        let sorted = swatches.enumerated().sorted { x, y in
            let (a, b) = (name(x.element), name(y.element))
            if a.elementsEqual(b) { return x.offset < y.offset }
            return a.lexicographicallyPrecedes(b)
        }.map(\.element)
        model.swatchLibraries.setSwatches(sorted, of: libId)
        store.setPanel("swatches", "selected_swatches", [Int]())
        return nil
    }
    effects["swatch.select_unused"] = { spec, ctx, store in
        guard let (_, swatches) = swatchLibrary(spec, store, ctx) else { return nil }
        let used = SwatchesPanel.documentColors(model.document)
        store.setPanel("swatches", "selected_swatches",
                       swatches.indices.filter { !used.contains(swatchHex(swatches[$0])) })
        return nil
    }
    effects["swatch.add_used_colors"] = { spec, ctx, store in
        guard var (libId, swatches) = swatchLibrary(spec, store, ctx) else { return nil }
        let have = Set(swatches.map(swatchHex))
        for hex in SwatchesPanel.documentColors(model.document).sorted() {
            guard !have.contains(hex), hex.count == 6,
                  let r = UInt8(hex.prefix(2), radix: 16),
                  let g = UInt8(hex.dropFirst(2).prefix(2), radix: 16),
                  let b = UInt8(hex.dropFirst(4).prefix(2), radix: 16) else { continue }
            swatches.append(["name": "R=\(r) G=\(g) B=\(b)", "color": "#\(hex)",
                             "color_mode": "rgb", "color_type": "process", "global": false])
        }
        model.swatchLibraries.setSwatches(swatches, of: libId)
        _ = libId
        return nil
    }

    // swatch.store — Swatch Options' OK: edit REPLACES the swatch at `index`
    // (a non-integer, negative or out-of-range index changes nothing), create
    // appends; every operand is an expression. On the app-global libraries.
    effects["swatch.store"] = { spec, ctx, store in
        guard let args = spec as? [String: Any] else { return nil }
        let libId = evalStringValue(args["library"], store: store, ctx: ctx)
        guard !libId.isEmpty, var swatches = model.swatchLibraries.swatches(of: libId) else { return nil }
        func value(_ k: String) -> Value { evalExprAsValue(args[k], store: store, ctx: ctx) }
        var hex = "000000"
        switch value("color") {
        case .color(let c), .string(let c): hex = SwatchesPanel.normalizeHex(c)
        default: break
        }
        var mode = "rgb"
        if case .string(let m) = value("color_mode"), !m.isEmpty { mode = m }
        var name = ""
        if case .string(let n) = value("name") { name = n }
        let swatch: [String: Any] = ["name": name, "color": "#\(hex)", "color_mode": mode,
                                     "color_type": "process", "global": false]
        if case .string("edit") = value("mode") {
            guard case .number(let i) = value("index"), i >= 0, i == i.rounded(), Int(i) < swatches.count
            else { return nil }
            swatches[Int(i)] = swatch
        } else {
            swatches.append(swatch)
        }
        model.swatchLibraries.setSwatches(swatches, of: libId)
        return nil
    }

    // brush.append — append a new brush to a library. Used by
    // brush_options_confirm in create mode.
    effects["brush.append"] = { spec, ctx, store in
        guard let args = spec as? [String: Any] else { return nil }
        let libId = evalStringValue(args["library"], store: store, ctx: ctx)
        guard !libId.isEmpty else { return nil }
        let brush = resolveValueOrExpr(args["brush"], store: store, ctx: ctx)
        if let brushDict = brush as? [String: Any] {
            brushAppendToLibrary(store: store, libId: libId, brush: brushDict)
            syncCanvasBrushes(store: store)
        }
        return nil
    }

    // brush.update — patch an existing master brush in place by slug.
    effects["brush.update"] = { spec, ctx, store in
        guard let args = spec as? [String: Any] else { return nil }
        let libId = evalStringValue(args["library"], store: store, ctx: ctx)
        let slug = evalStringValue(args["slug"], store: store, ctx: ctx)
        guard !libId.isEmpty, !slug.isEmpty else { return nil }
        let patch = resolveValueOrExpr(args["patch"], store: store, ctx: ctx)
        if let patchDict = patch as? [String: Any] {
            brushUpdateInLibrary(store: store, libId: libId, slug: slug, patch: patchDict)
            syncCanvasBrushes(store: store)
        }
        return nil
    }

    // doc.set_attr_on_selection — { attr, value }. Phase 1 supports
    // brush attributes only; other attrs ignored. Used by
    // apply_brush_to_selection / remove_brush_from_selection in
    // actions.yaml. Mirrors the JS Phase 1.8 effect.
    // OP_LOG.md §9 Phase P6: route through the SHARED `opApply` dispatcher
    // (`apply_set_attr_on_selection`, the SAME Controller brush mutator) so the
    // brush-apply gesture JOURNALS a real `set_attr_on_selection` op (verb +
    // RESOLVED literal value + targets). The op carries the RESOLVED value: an
    // empty/null resolved value maps to a CLEAR, encoded as the empty string
    // (the arm reads a present-but-empty `value` as nil/clear; an ABSENT `value`
    // key would hard-skip). Mirrors Rust's `doc.set_attr_on_selection`.
    effects["doc.set_attr_on_selection"] = { spec, ctx, store in
        guard let args = spec as? [String: Any],
              let attr = args["attr"] as? String else { return nil }
        let value: String = {
            let v = evalExprAsValue(args["value"], store: store, ctx: ctx)
            if case .string(let s) = v, !s.isEmpty { return s }
            return ""
        }()
        opApply(model, Controller(model: model),
                ["op": "set_attr_on_selection", "attr": attr, "value": value])
        return nil
    }

    // doc.copy_selection — { dx, dy }. Duplicates the selected elements
    // at an offset and reselects the copies.
    // OP_LOG.md §9 (Increment 3b-B): one of the THREE production-journaled verbs.
    // Route through `opApply` (same `Controller.copySelection`, byte-identical
    // mutation) so the copy is journaled as `copy_selection` with pre-mutation
    // source `targets`. (The copy is born id-less via `clearingIds()`, so a
    // following move's targets are correctly empty.) Mirrors Rust's
    // `doc.copy_selection`.
    effects["doc.copy_selection"] = { spec, ctx, store in
        guard let args = spec as? [String: Any] else { return nil }
        let dx = evalNumber(args["dx"], store: store, ctx: ctx)
        let dy = evalNumber(args["dy"], store: store, ctx: ctx)
        opApply(model, Controller(model: model),
                ["op": "copy_selection", "dx": dx, "dy": dy])
        return nil
    }

    // doc.select_in_rect — { x1, y1, x2, y2, additive }. Uses the
    // axis-aligned box between (x1,y1) and (x2,y2); additive bool
    // maps to the Controller's `extend` flag.
    // OP_LOG.md §9 (Increment 3b-B): the keystone of the THREE production-
    // journaled verbs — `select_rect` records `targets` (resolved AFTER the
    // Controller call), which `captureRecipe` seeds its working set from (empty
    // targets ⇒ empty recipe). CRITICAL PARAM-SHAPE TRANSLATION: the YAML
    // marquee delivers corner coords `x1/y1/x2/y2` + `additive`, but the
    // journaled `select_rect` verb (and thus replay / `opApply`) expects
    // `x/y/width/height` + `extend`. Translate here so the journaled op replays
    // BYTE-IDENTICALLY through the same `Controller.selectRect`.
    effects["doc.select_in_rect"] = { spec, ctx, store in
        guard let args = spec as? [String: Any] else { return nil }
        let (rx, ry, rw, rh, additive) = normalizeRectArgs(args, store: store, ctx: ctx)
        var op: [String: Any] = ["op": "select_rect", "x": rx, "y": ry,
                                 "width": rw, "height": rh, "extend": additive]
        // G11: `root` (selection.yaml passes the innermost isolation entry)
        // rides the op ONLY when non-empty, so an op recorded outside isolation
        // is byte-identical to before. Twin of Rust effects.rs.
        if let e = args["root"] as? String {
            var root: [Int] = []
            switch evalExprAsValue(e, store: store, ctx: ctx) {
            case .path(let p): root = p
            case .list(let items):
                let ints = items.compactMap { v -> Int? in
                    guard let n = v.value as? NSNumber, CFGetTypeID(n) != CFBooleanGetTypeID(),
                          n.intValue >= 0 else { return nil }
                    return n.intValue
                }
                if ints.count == items.count { root = ints }
            default: break
            }
            if !root.isEmpty { op["root"] = root }
        }
        opApply(model, Controller(model: model), op)
        return nil
    }

    // doc.partial_select_in_rect — same shape, routes through
    // directSelectRect so each entry becomes SelectionKind.partial
    // (control-point granularity) rather than .all.
    effects["doc.partial_select_in_rect"] = { spec, ctx, store in
        guard let args = spec as? [String: Any] else { return nil }
        let (rx, ry, rw, rh, additive) = normalizeRectArgs(args, store: store, ctx: ctx)
        Controller(model: model).directSelectRect(x: rx, y: ry, width: rw, height: rh, extend: additive)
        return nil
    }

    // doc.add_element — { element: { type: rect|line|polygon|star, ... } }.
    // Builds an Element from the spec and appends it to the document via
    // Controller.addElement (which targets the selected layer, matching
    // the native drawing-tool semantics). Unknown types no-op.
    effects["doc.add_element"] = { spec, ctx, store in
        guard let args = spec as? [String: Any],
              let elemSpec = args["element"] as? [String: Any] else {
            return nil
        }
        guard let element = buildElement(
            elemSpec, model: model, store: store, ctx: ctx
        ) else { return nil }
        Controller(model: model).drawElement(element)
        return nil
    }

    // doc.path.delete_anchor_near — { x, y, hit_radius? }.
    // Finds the anchor under the cursor and deletes it via
    // deleteAnchorFromPath. If the path would drop below 2 anchors, the
    // whole element is removed. Snapshots once on commit.
    effects["doc.path.delete_anchor_near"] = { spec, ctx, store in
        guard let args = spec as? [String: Any] else { return nil }
        let x = evalNumber(args["x"], store: store, ctx: ctx)
        let y = evalNumber(args["y"], store: store, ctx: ctx)
        let rawR = evalNumber(args["hit_radius"], store: store, ctx: ctx)
        let radius = rawR == 0 ? 8.0 : rawR
        pathDeleteAnchorNear(model: model, x: x, y: y, radius: radius)
        return nil
    }

    // doc.path.insert_anchor_on_segment_near — { x, y, hit_radius? }.
    // Walks all unlocked Paths in the document, finds the segment
    // closest to (x, y), and inserts a new anchor at that t. Snapshots
    // once on commit.
    effects["doc.path.insert_anchor_on_segment_near"] = { spec, ctx, store in
        guard let args = spec as? [String: Any] else { return nil }
        let x = evalNumber(args["x"], store: store, ctx: ctx)
        let y = evalNumber(args["y"], store: store, ctx: ctx)
        let rawR = evalNumber(args["hit_radius"], store: store, ctx: ctx)
        let radius = rawR == 0 ? 8.0 : rawR
        pathInsertAnchorOnSegmentNear(model: model, x: x, y: y, radius: radius)
        return nil
    }

    // doc.path.erase_at_rect — { last_x, last_y, x, y, eraser_size? }.
    // Sweeps a rectangle from (last_x, last_y) to (x, y) expanded by
    // eraser_size. Paths whose bbox fits inside get deleted; hit paths
    // are split via De Casteljau-preserving geometry. Snapshot is the
    // YAML handler's responsibility (typically on mousedown).
    effects["doc.path.erase_at_rect"] = { spec, ctx, store in
        guard let args = spec as? [String: Any] else { return nil }
        let lastX = evalNumber(args["last_x"], store: store, ctx: ctx)
        let lastY = evalNumber(args["last_y"], store: store, ctx: ctx)
        let x = evalNumber(args["x"], store: store, ctx: ctx)
        let y = evalNumber(args["y"], store: store, ctx: ctx)
        let raw = evalNumber(args["eraser_size"], store: store, ctx: ctx)
        let eraserSize = raw == 0 ? 2.0 : raw
        pathEraseAtRect(model: model, lastX: lastX, lastY: lastY,
                        x: x, y: y, eraserSize: eraserSize)
        return nil
    }

    // doc.paintbrush.edit_start — { x, y, within }.
    // Paintbrush edit-gesture target selection at mousedown. See
    // PAINTBRUSH_TOOL.md §Edit gesture. Scans selected Paths, picks
    // the one whose closest flat point is nearest and ≤ within px of
    // (x, y). Writes tool.paintbrush.mode='edit' + edit_target_path
    // + edit_entry_idx. Leaves tool state untouched when no target
    // qualifies (mode stays 'drawing').
    effects["doc.paintbrush.edit_start"] = { spec, ctx, store in
        guard let args = spec as? [String: Any] else { return nil }
        let x = evalNumber(args["x"], store: store, ctx: ctx)
        let y = evalNumber(args["y"], store: store, ctx: ctx)
        let within = evalNumber(args["within"], store: store, ctx: ctx)
        paintbrushEditStart(model: model, store: store,
                            x: x, y: y, within: within)
        return nil
    }

    // doc.paintbrush.edit_commit — { buffer, fit_error?, within }.
    // Paintbrush edit-gesture splice at mouseup. Reads target and
    // entry_idx stashed by edit_start, computes exit_idx on the
    // target's flat polyline nearest the buffer's last point, and if
    // within range, replaces the target's [c0..c1] command range
    // with a fit_curve of the drag buffer (start-point prepended for
    // seamless splice, mirroring pathSmoothAtCursor). Preserves all
    // non-`d` attributes on the target.
    effects["doc.paintbrush.edit_commit"] = { spec, ctx, store in
        guard let args = spec as? [String: Any],
              let buffer = args["buffer"] as? String else { return nil }
        let rawE = evalNumber(args["fit_error"], store: store, ctx: ctx)
        let fitError = rawE == 0 ? 4.0 : rawE
        let within = evalNumber(args["within"], store: store, ctx: ctx)
        paintbrushEditCommit(model: model, store: store,
                             buffer: buffer, fitError: fitError,
                             within: within)
        return nil
    }

    // doc.blob_brush.sweep_sample — { buffer, x, y }.
    // Blob Brush on_mousemove dab accumulation (BLOB_BRUSH_TOOL.md
    // §Gestures): push the current point into the named buffer only when the
    // cumulative arc-length since the last buffered point exceeds the tip's
    // spacing — so a curved drag deposits dabs ALONG the path instead of
    // leaving the buffer with only the press + release points (which would
    // sweep a single straight segment). Spacing matches the painted dab size:
    // half the tip's min dimension, floored at 0.5. First point always lands.
    // Mirrors Rust's `doc.blob_brush.sweep_sample`.
    effects["doc.blob_brush.sweep_sample"] = { spec, ctx, store in
        guard let args = spec as? [String: Any],
              let name = args["buffer"] as? String,
              !name.isEmpty else { return nil }
        let x = evalNumber(args["x"], store: store, ctx: ctx)
        let y = evalNumber(args["y"], store: store, ctx: ctx)
        let (size, _, roundness) = blobBrushEffectiveTip(store: store, ctx: ctx)
        let minDim = min(size, size * roundness / 100.0)
        let spacing = max(minDim * 0.5, 0.5)
        let push: Bool
        if let last = pointBuffersPoints(name).last {
            let (lx, ly) = last
            push = ((x - lx) * (x - lx) + (y - ly) * (y - ly)).squareRoot() >= spacing
        } else {
            push = true
        }
        if push {
            pointBuffersPush(name, x, y)
        }
        return nil
    }

    // doc.blob_brush.commit_painting — {
    //   buffer, fidelity_epsilon?,
    //   merge_only_with_selection?, keep_selected?
    // }.
    // Blob Brush painting-mode commit. Builds the swept region from
    // the named buffer, merges with qualifying existing blob-brush
    // elements (per BLOB_BRUSH_TOOL.md §Merge condition +
    // §Multi-element merge), and commits a single filled Path at the
    // lowest matching z-index (or appends to layer 0 when no matches).
    effects["doc.blob_brush.commit_painting"] = { spec, ctx, store in
        guard let args = spec as? [String: Any],
              let buffer = args["buffer"] as? String,
              !buffer.isEmpty else { return nil }
        let epsilon = evalNumber(args["fidelity_epsilon"], store: store, ctx: ctx)
        let mergeOnlyWithSelection = evalBool(
            args["merge_only_with_selection"], store: store, ctx: ctx)
        let keepSelected = evalBool(args["keep_selected"], store: store, ctx: ctx)
        blobBrushCommitPainting(
            model: model, store: store, ctx: ctx,
            buffer: buffer, fidelityEpsilon: epsilon,
            mergeOnlyWithSelection: mergeOnlyWithSelection,
            keepSelected: keepSelected)
        return nil
    }

    // doc.blob_brush.commit_erasing — { buffer }.
    // Blob Brush erasing-mode commit. Same sweep-region generation as
    // painting; then boolean_subtract the region from each overlapping
    // jas:tool-origin == "blob_brush" element (fill match not
    // required). Empty remainder → delete; non-empty update in place.
    // See BLOB_BRUSH_TOOL.md §Erase gesture.
    effects["doc.blob_brush.commit_erasing"] = { spec, ctx, store in
        guard let args = spec as? [String: Any],
              let buffer = args["buffer"] as? String,
              !buffer.isEmpty else { return nil }
        blobBrushCommitErasing(
            model: model, store: store, ctx: ctx, buffer: buffer)
        return nil
    }

    // doc.scale.apply / doc.rotate.apply / doc.shear.apply.
    // Each accepts both calling conventions:
    //   - drag: press_x/y + cursor_x/y + shift + copy (from
    //     workspace/tools/<tool>.yaml on_mouseup)
    //   - dialog: tool-specific direct params (sx/sy, angle,
    //     axis, axis_angle) + copy (from workspace/actions.yaml
    //     <tool>_options_confirm)
    // The point: `namedReferencePoint`, else the middle of the selection.
    // See SCALE_TOOL.md / ROTATE_TOOL.md / SHEAR_TOOL.md
    // §Apply behavior.
    effects["doc.scale.apply"] = { spec, ctx, store in
        guard let args = spec as? [String: Any] else { return nil }
        let copy = evalBool(args["copy"], store: store, ctx: ctx)
        let named = namedReferencePoint(args, store: store, ctx: ctx)
        let (sx, sy): (Double, Double) = {
            if args["sx"] != nil {
                return (evalNumber(args["sx"], store: store, ctx: ctx),
                        evalNumber(args["sy"], store: store, ctx: ctx))
            }
            let (rx, ry) = referencePoint(model, named)
            let px = evalNumber(args["press_x"],  store: store, ctx: ctx)
            let py = evalNumber(args["press_y"],  store: store, ctx: ctx)
            let cx = evalNumber(args["cursor_x"], store: store, ctx: ctx)
            let cy = evalNumber(args["cursor_y"], store: store, ctx: ctx)
            let shift = evalBool(args["shift"], store: store, ctx: ctx)
            return dragToScaleFactors(px: px, py: py, cx: cx, cy: cy,
                                      rx: rx, ry: ry, shift: shift)
        }()
        // OP_LOG.md §9 Phase P7 — the CONFIRM/PREVIEW boundary. journal:true
        // (set only by the CONFIRM action in workspace.json) routes through
        // opApply (a BRACKETED edit + one recorded scale_transform op). Absent/
        // false journal (the PREVIEW path and live drag) keeps the unbracketed
        // scaleApply, which journals nothing (the out-of-band preview channel).
        // The flags the caller PASSES win over state (the dialog's confirm
        // and preview do): an action's context carries its own `state` map,
        // which shadows the store. Mirrors Rust (2026-10-16).
        let (stStrokes, stCorners) = resolveScaleFlags(store: store, ctx: ctx)
        let flags = (
            args["scale_strokes"] != nil ? evalBool(args["scale_strokes"], store: store, ctx: ctx) : stStrokes,
            args["scale_corners"] != nil ? evalBool(args["scale_corners"], store: store, ctx: ctx) : stCorners)
        // `wrap` (route 4 slice 5): emit a Transformed wrapper, opt-in.
        let wrap = evalBool(args["wrap"], store: store, ctx: ctx)
        if evalBool(args["journal"], store: store, ctx: ctx) {
            scaleApplyJournaled(model: model, named: named,
                                sx: sx, sy: sy, copy: copy, flags: flags, wrap: wrap)
        } else {
            scaleApply(model: model, named: named,
                       sx: sx, sy: sy, copy: copy, flags: flags, wrap: wrap)
        }
        return nil
    }
    effects["doc.rotate.apply"] = { spec, ctx, store in
        guard let args = spec as? [String: Any] else { return nil }
        let copy = evalBool(args["copy"], store: store, ctx: ctx)
        let named = namedReferencePoint(args, store: store, ctx: ctx)
        let thetaDeg: Double = {
            if args["angle"] != nil {
                return evalNumber(args["angle"], store: store, ctx: ctx)
            }
            let (rx, ry) = referencePoint(model, named)
            let px = evalNumber(args["press_x"],  store: store, ctx: ctx)
            let py = evalNumber(args["press_y"],  store: store, ctx: ctx)
            let cx = evalNumber(args["cursor_x"], store: store, ctx: ctx)
            let cy = evalNumber(args["cursor_y"], store: store, ctx: ctx)
            let shift = evalBool(args["shift"], store: store, ctx: ctx)
            return dragToRotateAngle(px: px, py: py, cx: cx, cy: cy,
                                     rx: rx, ry: ry, shift: shift)
        }()
        // OP_LOG.md §9 Phase P7 — journal:true (CONFIRM) journals a
        // rotate_transform op; PREVIEW stays out-of-band (see scale above).
        if evalBool(args["journal"], store: store, ctx: ctx) {
            rotateApplyJournaled(model: model, named: named,
                                 thetaDeg: thetaDeg, copy: copy)
        } else {
            rotateApply(model: model, named: named,
                        thetaDeg: thetaDeg, copy: copy)
        }
        return nil
    }
    effects["doc.shear.apply"] = { spec, ctx, store in
        guard let args = spec as? [String: Any] else { return nil }
        let copy = evalBool(args["copy"], store: store, ctx: ctx)
        let named = namedReferencePoint(args, store: store, ctx: ctx)
        let (angleDeg, axis, axisAngleDeg): (Double, String, Double) = {
            if args["angle"] != nil && args["axis"] != nil {
                let a = evalNumber(args["angle"], store: store, ctx: ctx)
                let ax = evalStringValue(args["axis"], store: store, ctx: ctx)
                let aa = evalNumber(args["axis_angle"], store: store, ctx: ctx)
                return (a, ax, aa)
            }
            let (rx, ry) = referencePoint(model, named)
            let px = evalNumber(args["press_x"],  store: store, ctx: ctx)
            let py = evalNumber(args["press_y"],  store: store, ctx: ctx)
            let cx = evalNumber(args["cursor_x"], store: store, ctx: ctx)
            let cy = evalNumber(args["cursor_y"], store: store, ctx: ctx)
            let shift = evalBool(args["shift"], store: store, ctx: ctx)
            return dragToShearParams(px: px, py: py, cx: cx, cy: cy,
                                     rx: rx, ry: ry, shift: shift)
        }()
        // OP_LOG.md §9 Phase P7 — journal:true (CONFIRM) journals a
        // shear_transform op; PREVIEW stays out-of-band (see scale above).
        if evalBool(args["journal"], store: store, ctx: ctx) {
            shearApplyJournaled(model: model, named: named,
                                angleDeg: angleDeg, axis: axis,
                                axisAngleDeg: axisAngleDeg, copy: copy)
        } else {
            shearApply(model: model, named: named,
                       angleDeg: angleDeg, axis: axis,
                       axisAngleDeg: axisAngleDeg, copy: copy)
        }
        return nil
    }

    // doc.preview.capture / restore / clear — out-of-band document
    // snapshot for dialog Preview flows (Scale / Rotate / Shear).
    // See SCALE_TOOL.md §Preview.
    effects["doc.preview.capture"] = { _, _, _ in
        model.capturePreviewSnapshot()
        return nil
    }
    effects["doc.preview.restore"] = { _, _, _ in
        model.restorePreviewSnapshot()
        return nil
    }
    // doc.paragraph_dialog.preview: <dialog id>: what OK in the open
    // Justification or Hyphenation dialog would write, shown and not recorded.
    effects["doc.paragraph_dialog.preview"] = { spec, _, store in
        DialogWidgetActions.previewParagraphDialog(spec as? String ?? "", model: model, store: store)
        return nil
    }
    effects["doc.preview.clear"] = { _, _, _ in
        model.clearPreviewSnapshot()
        return nil
    }

    // doc.magic_wand.apply — { seed, mode? }.
    // Magic Wand selection per MAGIC_WAND_TOOL.md §Predicate.
    // Reads the seed path + mode (replace / add / subtract) from
    // the spec, walks the document, applies the eligibility filter
    // and the AND-of-enabled-criteria predicate, mutates the
    // selection accordingly.
    effects["doc.magic_wand.apply"] = { spec, ctx, store in
        guard let args = spec as? [String: Any],
              let seedPath = extractPath(args["seed"],
                                         store: store, ctx: ctx)
        else { return nil }
        let modeRaw = evalStringValue(args["mode"], store: store, ctx: ctx)
        let mode = modeRaw.isEmpty ? "replace" : modeRaw
        magicWandApply(
            model: model, store: store, ctx: ctx,
            seedPath: seedPath, mode: mode)
        return nil
    }

    // doc.eyedropper.sample — { source }.
    // Snapshot source's attrs into state.eyedropper_cache; if
    // selection ≠ ∅, also apply to every eligible target in the
    // selection. See EYEDROPPER_TOOL.md §Gestures.
    effects["doc.eyedropper.sample"] = { spec, ctx, store in
        guard let args = spec as? [String: Any],
              let sourcePath = extractPath(args["source"],
                                           store: store, ctx: ctx)
        else { return nil }
        eyedropperSample(model: model, store: store, ctx: ctx,
                         sourcePath: sourcePath)
        return nil
    }

    // doc.eyedropper.apply_loaded — { target }.
    // Apply state.eyedropper_cache to the clicked target. Falls
    // through to plain-sample when the cache is null.
    effects["doc.eyedropper.apply_loaded"] = { spec, ctx, store in
        guard let args = spec as? [String: Any],
              let targetPath = extractPath(args["target"],
                                           store: store, ctx: ctx)
        else { return nil }
        eyedropperApplyLoaded(model: model, store: store, ctx: ctx,
                              targetPath: targetPath)
        return nil
    }

    // ──────────────────────────────────────────────────────────
    // doc.zoom.* and doc.pan.apply — view-state effects per
    // ZOOM_TOOL.md and HAND_TOOL.md. None of these modify document
    // content; they only update the per-tab view state on Model:
    // zoomLevel, viewOffsetX, viewOffsetY.
    // ──────────────────────────────────────────────────────────

    // doc.zoom.apply — apply a multiplicative factor anchored at
    // (anchor_x, anchor_y) in viewport-local pixels. Document
    // point under the anchor stays under the anchor after the
    // zoom. Clamps to [min_zoom, max_zoom]; the *actual* applied
    // factor (post-clamp) is used for pan recompute so the anchor
    // stays glued at the boundary. anchor_x / anchor_y default to
    // -1, meaning "viewport center" for keyboard / menu callers.
    effects["doc.zoom.apply"] = { spec, ctx, store in
        guard let args = spec as? [String: Any] else { return nil }
        let factor = evalNumber(args["factor"], store: store, ctx: ctx)
        let anchorXRaw = evalNumber(args["anchor_x"], store: store, ctx: ctx)
        let anchorYRaw = evalNumber(args["anchor_y"], store: store, ctx: ctx)
        let minZoom = readPrefNumber("min_zoom", default: 0.1)
        let maxZoom = readPrefNumber("max_zoom", default: 64.0)
        let z = model.zoomLevel
        let px = model.viewOffsetX
        let py = model.viewOffsetY
        // Default-anchor convention: -1 means the VIEWPORT CENTRE, per
        // ZOOM_TOOL.md's ruling "the DEFAULT ZOOM ANCHOR is the viewport
        // centre" (2026-07-27) and matching Rust's arm of the same name.
        // The Model carries viewportW / viewportH (synced from the canvas
        // widget), so the centre is computable here; fall back to the doc
        // origin's screen position ONLY while the viewport is unmeasured.
        // Before this, `anchorXRaw < 0 ? px : anchorXRaw` had no
        // viewport-centre branch at all — it carried viewportW and never
        // read it — and, because the dispatcher did not merge declared
        // param defaults either, anchorXRaw arrived 0 (null) rather than
        // the declared -1, so a keyboard/menu zoom anchored at the doc
        // origin's screen position instead of at what the artist was
        // looking at. Both causes are fixed together; either alone leaves
        // the corpus vector zoom_in_default_anchor red.
        let viewportCx = model.viewportW > 0 ? model.viewportW / 2.0 : px
        let viewportCy = model.viewportH > 0 ? model.viewportH / 2.0 : py
        let ax = anchorXRaw < 0 ? viewportCx : anchorXRaw
        let ay = anchorYRaw < 0 ? viewportCy : anchorYRaw
        let docAx = (ax - px) / z
        let docAy = (ay - py) / z
        let zNew = min(max(z * factor, minZoom), maxZoom)
        model.zoomLevel = zNew
        model.viewOffsetX = ax - docAx * zNew
        model.viewOffsetY = ay - docAy * zNew
        return nil
    }

    // doc.zoom.set — absolute zoom_level, anchored at the VIEWPORT
    // CENTRE. Used by zoom_to_actual_size (level: 1.0).
    //
    // RULED 2026-07-27 (ZOOM_TOOL.md, "zoom_to_actual_size RECENTRES"):
    // this recomputes view_offset so the doc point under the viewport
    // centre stays under it. It used to write zoom_level alone and leave
    // the pan literally unchanged, which the spec said in four places and
    // which is the wrong requirement: view_offset is the DOC ORIGIN's
    // screen position, so holding it fixed while zoom goes 4x -> 1x
    // quadruples the visible region around that point and the artwork
    // walks off the canvas. Matches Rust's doc.zoom.set (ff4d46d).
    //
    // Falls back to literal pan-unchanged only while the viewport is
    // unmeasured (viewportW / viewportH still 0, before the canvas widget
    // reports its size) — there is no centre to anchor on then. zOld != 0
    // guards the division; the Model never persists a zero zoom.
    effects["doc.zoom.set"] = { spec, ctx, store in
        guard let args = spec as? [String: Any] else { return nil }
        let level = evalNumber(args["level"], store: store, ctx: ctx)
        let minZoom = readPrefNumber("min_zoom", default: 0.1)
        let maxZoom = readPrefNumber("max_zoom", default: 64.0)
        let zOld = model.zoomLevel
        let zNew = min(max(level, minZoom), maxZoom)
        if model.viewportW > 0, model.viewportH > 0, zOld != 0 {
            let cx = model.viewportW / 2.0
            let cy = model.viewportH / 2.0
            let docCx = (cx - model.viewOffsetX) / zOld
            let docCy = (cy - model.viewOffsetY) / zOld
            model.viewOffsetX = cx - docCx * zNew
            model.viewOffsetY = cy - docCy * zNew
        }
        model.zoomLevel = zNew
        return nil
    }

    // doc.zoom.set_full — atomic write of zoom_level + offsets.
    // Used by Zoom-tool Escape-cancel to restore the press snapshot.
    effects["doc.zoom.set_full"] = { spec, ctx, store in
        guard let args = spec as? [String: Any] else { return nil }
        let zoom = evalNumber(args["zoom"], store: store, ctx: ctx)
        let offsetX = evalNumber(args["offset_x"], store: store, ctx: ctx)
        let offsetY = evalNumber(args["offset_y"], store: store, ctx: ctx)
        let minZoom = readPrefNumber("min_zoom", default: 0.1)
        let maxZoom = readPrefNumber("max_zoom", default: 64.0)
        model.zoomLevel = min(max(zoom, minZoom), maxZoom)
        model.viewOffsetX = offsetX
        model.viewOffsetY = offsetY
        return nil
    }

    // doc.zoom.scrubby — continuous scrubby zoom from press
    // snapshot. exp-gain factor from cumulative drag distance with
    // Alt-flip semantics. Anchored at the press point.
    effects["doc.zoom.scrubby"] = { spec, ctx, store in
        guard let args = spec as? [String: Any] else { return nil }
        let pressX = evalNumber(args["press_x"], store: store, ctx: ctx)
        let pressY = evalNumber(args["press_y"], store: store, ctx: ctx)
        let cursorX = evalNumber(args["cursor_x"], store: store, ctx: ctx)
        _ = evalNumber(args["cursor_y"], store: store, ctx: ctx)
        let altHeld = evalBool(args["alt_held"], store: store, ctx: ctx)
        let altAtPress = evalBool(args["alt_at_press"], store: store, ctx: ctx)
        let gain = readPrefNumber("scrubby_zoom_gain", default: 144.0)
        let minZoom = readPrefNumber("min_zoom", default: 0.1)
        let maxZoom = readPrefNumber("max_zoom", default: 64.0)
        let initialZoom = readToolZoomState(store, "initial_zoom", default: 1.0)
        let initialOffx = readToolZoomState(store, "initial_offx", default: 0.0)
        let initialOffy = readToolZoomState(store, "initial_offy", default: 0.0)
        let dx = cursorX - pressX
        let direction = (altAtPress != altHeld) ? -1.0 : 1.0
        let factor = exp(dx * direction / gain)
        let zNew = min(max(initialZoom * factor, minZoom), maxZoom)
        let docAx = (pressX - initialOffx) / initialZoom
        let docAy = (pressY - initialOffy) / initialZoom
        model.zoomLevel = zNew
        model.viewOffsetX = pressX - docAx * zNew
        model.viewOffsetY = pressY - docAy * zNew
        return nil
    }

    // doc.pan.apply — Hand-tool drag pan. Idempotent: recomputes
    // from press + initial offset each call rather than
    // accumulating per-event deltas.
    effects["doc.pan.apply"] = { spec, ctx, store in
        guard let args = spec as? [String: Any] else { return nil }
        let pressX = evalNumber(args["press_x"], store: store, ctx: ctx)
        let pressY = evalNumber(args["press_y"], store: store, ctx: ctx)
        let cursorX = evalNumber(args["cursor_x"], store: store, ctx: ctx)
        let cursorY = evalNumber(args["cursor_y"], store: store, ctx: ctx)
        let initialOffx = evalNumber(args["initial_offx"], store: store, ctx: ctx)
        let initialOffy = evalNumber(args["initial_offy"], store: store, ctx: ctx)
        model.viewOffsetX = initialOffx + (cursorX - pressX)
        model.viewOffsetY = initialOffy + (cursorY - pressY)
        return nil
    }

    // doc.zoom.fit_rect — fit a document-coordinate rectangle into
    // the visible canvas with screen-space padding. Used by
    // fit_active_artboard.
    effects["doc.zoom.fit_rect"] = { spec, ctx, store in
        guard let args = spec as? [String: Any] else { return nil }
        let rectX = evalNumber(args["rect_x"], store: store, ctx: ctx)
        let rectY = evalNumber(args["rect_y"], store: store, ctx: ctx)
        let rectW = evalNumber(args["rect_w"], store: store, ctx: ctx)
        let rectH = evalNumber(args["rect_h"], store: store, ctx: ctx)
        let padding = evalNumber(args["padding"], store: store, ctx: ctx)
        fitRectIntoViewport(model: model, x: rectX, y: rectY,
                            w: rectW, h: rectH, padding: padding)
        return nil
    }

    // doc.zoom.fit_marquee — fit a viewport-pixel marquee
    // (press → cursor) into the canvas. Exact fit. Below 10px in
    // either dimension is a no-op.
    effects["doc.zoom.fit_marquee"] = { spec, ctx, store in
        guard let args = spec as? [String: Any] else { return nil }
        let pressX = evalNumber(args["press_x"], store: store, ctx: ctx)
        let pressY = evalNumber(args["press_y"], store: store, ctx: ctx)
        let cursorX = evalNumber(args["cursor_x"], store: store, ctx: ctx)
        let cursorY = evalNumber(args["cursor_y"], store: store, ctx: ctx)
        let mx = min(pressX, cursorX)
        let my = min(pressY, cursorY)
        let mw = abs(pressX - cursorX)
        let mh = abs(pressY - cursorY)
        if mw < 10 || mh < 10 { return nil }
        let z = model.zoomLevel
        let px = model.viewOffsetX
        let py = model.viewOffsetY
        let docX = (mx - px) / z
        let docY = (my - py) / z
        let docW = mw / z
        let docH = mh / z
        fitRectIntoViewport(model: model, x: docX, y: docY,
                            w: docW, h: docH, padding: 0)
        return nil
    }

    // doc.zoom.fit_elements — fit the bounding box of all elements
    // with padding. Empty document → 100% centered on origin.
    effects["doc.zoom.fit_elements"] = { spec, ctx, store in
        guard let args = spec as? [String: Any] else { return nil }
        let padding = evalNumber(args["padding"], store: store, ctx: ctx)
        let bounds = documentBounds(model.document)
        if bounds.w <= 0 || bounds.h <= 0 {
            model.zoomLevel = 1.0
            model.viewOffsetX = model.viewportW / 2.0
            model.viewOffsetY = model.viewportH / 2.0
        } else {
            fitRectIntoViewport(model: model,
                                x: bounds.x, y: bounds.y,
                                w: bounds.w, h: bounds.h,
                                padding: padding)
        }
        return nil
    }

    // doc.zoom.fit_selection — fit the box around what is selected.
    effects["doc.zoom.fit_selection"] = { spec, ctx, store in
        guard let args = spec as? [String: Any] else { return nil }
        let padding = evalNumber(args["padding"], store: store, ctx: ctx)
        if let b = model.document.selectionBounds {
            fitBoxIntoViewport(model: model, x: b.x, y: b.y,
                               w: b.width, h: b.height, padding: padding)
        }
        return nil
    }

    // doc.zoom.fit_all_artboards — fit the union of all artboard
    // rectangles with padding.
    effects["doc.zoom.fit_all_artboards"] = { spec, ctx, store in
        guard let args = spec as? [String: Any] else { return nil }
        let padding = evalNumber(args["padding"], store: store, ctx: ctx)
        let abs = model.document.artboards
        guard !abs.isEmpty else { return nil }
        var minX = Double.infinity
        var minY = Double.infinity
        var maxX = -Double.infinity
        var maxY = -Double.infinity
        for ab in abs {
            let x = Double(ab.x), y = Double(ab.y)
            let w = Double(ab.width), h = Double(ab.height)
            minX = min(minX, x)
            minY = min(minY, y)
            maxX = max(maxX, x + w)
            maxY = max(maxY, y + h)
        }
        fitRectIntoViewport(model: model, x: minX, y: minY,
                            w: maxX - minX, h: maxY - minY,
                            padding: padding)
        return nil
    }

    // doc.path.smooth_at_cursor — { x, y, radius?, fit_error? }.
    // Iterates selected unlocked Paths, finds the contiguous flat
    // range within `radius` of (x, y), re-fits it via fitCurve with
    // the given error tolerance (defaults radius=100, fit_error=8).
    effects["doc.path.smooth_at_cursor"] = { spec, ctx, store in
        guard let args = spec as? [String: Any] else { return nil }
        let x = evalNumber(args["x"], store: store, ctx: ctx)
        let y = evalNumber(args["y"], store: store, ctx: ctx)
        let rawR = evalNumber(args["radius"], store: store, ctx: ctx)
        let radius = rawR == 0 ? 100.0 : rawR
        let rawE = evalNumber(args["fit_error"], store: store, ctx: ctx)
        let fitError = rawE == 0 ? 8.0 : rawE
        pathSmoothAtCursor(model: model, x: x, y: y,
                           radius: radius, fitError: fitError)
        return nil
    }

    // doc.path.probe_anchor_hit — { x, y, hit_radius? }. Hit-tests in
    // priority order (handle → smooth → corner) and stashes the result
    // on the anchor_point tool scope (`mode`, `handle_type`,
    // `hit_anchor_idx`, `hit_path` as a {__path__: [ints]} dict).
    effects["doc.path.probe_anchor_hit"] = { spec, ctx, store in
        guard let args = spec as? [String: Any] else { return nil }
        let x = evalNumber(args["x"], store: store, ctx: ctx)
        let y = evalNumber(args["y"], store: store, ctx: ctx)
        let rawR = evalNumber(args["hit_radius"], store: store, ctx: ctx)
        let radius = rawR == 0 ? 8.0 : rawR
        pathProbeAnchorHit(model: model, store: store,
                           x: x, y: y, radius: radius)
        return nil
    }

    // doc.path.commit_anchor_edit — { target_x, target_y, origin_x,
    // origin_y }. Reads the latched anchor_point state and applies the
    // corresponding mutation: smooth→corner, corner→smooth-at-target,
    // handle→move-by-delta.
    effects["doc.path.commit_anchor_edit"] = { spec, ctx, store in
        guard let args = spec as? [String: Any] else { return nil }
        let tx = evalNumber(args["target_x"], store: store, ctx: ctx)
        let ty = evalNumber(args["target_y"], store: store, ctx: ctx)
        let ox = evalNumber(args["origin_x"], store: store, ctx: ctx)
        let oy = evalNumber(args["origin_y"], store: store, ctx: ctx)
        pathCommitAnchorEdit(model: model, store: store,
                             originX: ox, originY: oy,
                             targetX: tx, targetY: ty)
        return nil
    }

    // doc.gradient.probe_hit: { x, y, reach, alt }. The Gradient tool's press
    // (GRADIENT_TOOL.md, *Hit test*): the handle under the page point (x, y),
    // within `reach` screen points of it, to tool.gradient.handle, or null.
    effects["doc.gradient.probe_hit"] = { spec, ctx, store in
        guard let args = spec as? [String: Any] else { return nil }
        let p = (x: evalNumber(args["x"], store: store, ctx: ctx), y: evalNumber(args["y"], store: store, ctx: ctx))
        let hit = gradientHandleAt(model.document, fillOnTop: jsonBool(store.get("fill_on_top")) ?? true, p,
                                   reach: evalNumber(args["reach"], store: store, ctx: ctx) / model.zoomLevel,
                                   alt: evalBool(args["alt"], store: store, ctx: ctx))
        store.setTool("gradient", "handle", hit?.rawValue)
        return nil
    }

    // doc.gradient.drag: { handle, press_x, press_y, x, y, reach, shift }. What
    // a drag from the press to (x, y) says, onto the document as it was at the
    // press. `handle` null: the drag began on none.
    effects["doc.gradient.drag"] = { spec, ctx, store in
        guard let args = spec as? [String: Any] else { return nil }
        let n = { (k: String) in evalNumber(args[k], store: store, ctx: ctx) }
        var handle: GradientHandle?
        if case .string(let name) = evalExprAsValue(args["handle"], store: store, ctx: ctx) {
            handle = GradientHandle(rawValue: name)
        }
        gradientDragTo(model, fillOnTop: jsonBool(store.get("fill_on_top")) ?? true, handle: handle,
                       press: (n("press_x"), n("press_y")), to: (n("x"), n("y")),
                       shift: evalBool(args["shift"], store: store, ctx: ctx), reach: n("reach") / model.zoomLevel)
        return nil
    }

    // doc.box.probe_hit: { x, y, shift, shown }. The Selection tool's box with
    // handles (BOX.md, *What a press takes*): what a press at the page point
    // would take, to tool.selection.box_hit, a square's name, `turn` or null,
    // and the pointer for it to tool.selection.box_cursor.
    effects["doc.box.probe_hit"] = { spec, ctx, store in
        guard let args = spec as? [String: Any] else { return nil }
        let p = (x: evalNumber(args["x"], store: store, ctx: ctx), y: evalNumber(args["y"], store: store, ctx: ctx))
        let shape = evalBool(args["shown"], store: store, ctx: ctx) ? boxed(model.document)?.shape : nil
        let hit = shape?.press(p, zoom: model.zoomLevel, shift: evalBool(args["shift"], store: store, ctx: ctx))
        store.setTool("selection", "box_hit", hit)
        store.setTool("selection", "box_cursor", hit.flatMap { shape?.cursor($0) })
        return nil
    }

    // doc.box.drag: { hit, press_x, press_y, x, y, shift, alt }. What a drag
    // from the press to (x, y) does, onto the document as it was at the press;
    // tool.selection.box_drawn is how the box lies.
    effects["doc.box.drag"] = { spec, ctx, store in
        guard let args = spec as? [String: Any],
              case .string(let hit) = evalExprAsValue(args["hit"], store: store, ctx: ctx) else { return nil }
        let n = { (k: String) in evalNumber(args[k], store: store, ctx: ctx) }
        store.setTool("selection", "box_drawn", boxDrag(
            model, hit: hit, press: (n("press_x"), n("press_y")), to: (n("x"), n("y")),
            shift: evalBool(args["shift"], store: store, ctx: ctx), alt: evalBool(args["alt"], store: store, ctx: ctx)))
        return nil
    }

    // doc.path.probe_partial_hit — { x, y, hit_radius?, shift }. Hit
    // priority: handle on selected Path (→ "handle"), any unlocked CP
    // (→ "moving_pending" plus selection update), else "marquee".
    effects["doc.path.probe_partial_hit"] = { spec, ctx, store in
        guard let args = spec as? [String: Any] else { return nil }
        let x = evalNumber(args["x"], store: store, ctx: ctx)
        let y = evalNumber(args["y"], store: store, ctx: ctx)
        let rawR = evalNumber(args["hit_radius"], store: store, ctx: ctx)
        let radius = rawR == 0 ? 8.0 : rawR
        let shift = evalBool(args["shift"], store: store, ctx: ctx)
        pathProbePartialHit(model: model, store: store,
                            x: x, y: y, radius: radius, shift: shift)
        return nil
    }

    // doc.move_path_handle — { dx, dy }. Reads the latched
    // partial_selection handle state and applies a handle move by
    // (dx, dy). No-op if nothing's latched.
    effects["doc.move_path_handle"] = { spec, ctx, store in
        guard let args = spec as? [String: Any] else { return nil }
        let dx = evalNumber(args["dx"], store: store, ctx: ctx)
        let dy = evalNumber(args["dy"], store: store, ctx: ctx)
        pathMoveLatchedHandle(model: model, store: store, dx: dx, dy: dy)
        return nil
    }

    // doc.path.commit_partial_marquee — { x1, y1, x2, y2, additive }.
    // Called on mouseup in Partial Selection's marquee mode; empty-ish
    // rects without shift clear the selection.
    effects["doc.path.commit_partial_marquee"] = { spec, ctx, store in
        guard let args = spec as? [String: Any] else { return nil }
        let (rx, ry, rw, rh, additive) = normalizeRectArgs(args, store: store, ctx: ctx)
        if max(rw, rh) * model.zoomLevel > 1.0 {
            // Marquee commit is selection-only (non-undoable), so no
            // transaction: directSelectRect writes unbracketed (.selection). A
            // beginTxn here was KEPT, not dropped (the selection is a net
            // document change), and left an undo step a selection must not
            // have (OP_LOG.md section 4; row 243, measured). Mirrors Rust.
            Controller(model: model).directSelectRect(
                x: rx, y: ry, width: rw, height: rh, extend: additive)
        } else if !additive {
            Controller(model: model).setSelection([])
        }
        return nil
    }

    // ── Buffer effects (Phase 3) ─────────────────────────────────

    // buffer.push: { buffer, x, y } — append to named point buffer.
    effects["buffer.push"] = { spec, ctx, store in
        guard let args = spec as? [String: Any],
              let name = args["buffer"] as? String else { return nil }
        let x = evalNumber(args["x"], store: store, ctx: ctx)
        let y = evalNumber(args["y"], store: store, ctx: ctx)
        pointBuffersPush(name, x, y)
        return nil
    }

    // buffer.clear: { buffer }
    effects["buffer.clear"] = { spec, ctx, _ in
        guard let args = spec as? [String: Any],
              let name = args["buffer"] as? String else { return nil }
        pointBuffersClear(name)
        return nil
    }

    // anchor.push: { buffer, x, y } — append a corner anchor.
    effects["anchor.push"] = { spec, ctx, store in
        guard let args = spec as? [String: Any],
              let name = args["buffer"] as? String else { return nil }
        let x = evalNumber(args["x"], store: store, ctx: ctx)
        let y = evalNumber(args["y"], store: store, ctx: ctx)
        anchorBuffersPush(name, x, y)
        return nil
    }

    // anchor.set_last_out: { buffer, hx, hy } — convert last anchor
    // into smooth, mirroring the in-handle.
    effects["anchor.set_last_out"] = { spec, ctx, store in
        guard let args = spec as? [String: Any],
              let name = args["buffer"] as? String else { return nil }
        let hx = evalNumber(args["hx"], store: store, ctx: ctx)
        let hy = evalNumber(args["hy"], store: store, ctx: ctx)
        anchorBuffersSetLastOutHandle(name, hx, hy)
        return nil
    }

    // anchor.pop: { buffer } — drop last anchor.
    effects["anchor.pop"] = { spec, _, _ in
        guard let args = spec as? [String: Any],
              let name = args["buffer"] as? String else { return nil }
        anchorBuffersPop(name)
        return nil
    }

    // anchor.take: { buffer, x, y, radius } — hold the handle or the anchor
    // there. anchor.move_taken: { buffer, x, y, shift } — it follows the
    // pointer. The last anchor's place goes into the state `last_x`, `last_y`
    // of the tool that the buffer is named for.
    effects["anchor.take"] = { spec, ctx, store in
        guard let args = spec as? [String: Any],
              let name = args["buffer"] as? String else { return nil }
        let at = { (k: String) in evalNumber(args[k], store: store, ctx: ctx) }
        // Where the anchor lies goes into the tool's state; null for a handle.
        let anchor = anchorBuffersTake(name, at("x"), at("y"), at("radius"))
        store.setTool(name, "taken_x", anchor?.0)
        store.setTool(name, "taken_y", anchor?.1)
        return nil
    }
    effects["anchor.move_taken"] = { spec, ctx, store in
        guard let args = spec as? [String: Any],
              let name = args["buffer"] as? String else { return nil }
        let at = { (k: String) in evalNumber(args[k], store: store, ctx: ctx) }
        if let last = anchorBuffersMoveTaken(name, at("x"), at("y"), shift: evalBool(args["shift"], store: store, ctx: ctx)) {
            store.setTool(name, "last_x", last.0)
            store.setTool(name, "last_y", last.1)
        }
        return nil
    }

    // anchor.clear: { buffer }
    effects["anchor.clear"] = { spec, _, _ in
        guard let args = spec as? [String: Any],
              let name = args["buffer"] as? String else { return nil }
        anchorBuffersClear(name)
        return nil
    }

    // doc.select_polygon_from_buffer: { buffer, additive }
    // Uses the named point buffer as a selection polygon.
    effects["doc.select_polygon_from_buffer"] = { spec, ctx, store in
        guard let args = spec as? [String: Any],
              let name = args["buffer"] as? String else { return nil }
        let additive = evalBool(args["additive"], store: store, ctx: ctx)
        let points = pointBuffersPoints(name)
        guard points.count >= 3 else { return nil }
        Controller(model: model).selectPolygon(polygon: points, extend: additive)
        return nil
    }

    // doc.add_path_from_buffer: {
    //   buffer, fit_error?,
    //   stroke_brush?, stroke_brush_overrides?,  // Paintbrush semantics
    //   fill_new_strokes?, close?, keep_selected?,
    //   fill?, stroke?                             // Pencil-style defaults
    // }
    //
    // Runs fitCurve on the named buffer and appends a cubic-Bezier Path
    // to the document. Used by Pencil (no stroke_brush key) and
    // Paintbrush (passes stroke_brush + friends). See
    // PAINTBRUSH_TOOL.md §Fill and stroke for the stroke-width commit
    // rule when stroke_brush is present.
    effects["doc.add_path_from_buffer"] = { spec, ctx, store in
        guard let args = spec as? [String: Any],
              let name = args["buffer"] as? String else { return nil }
        let fitError = evalNumberWithDefault(args["fit_error"],
                                             default: 4.0,
                                             store: store, ctx: ctx)
        let points = pointBuffersPoints(name)
        guard points.count >= 2 else { return nil }
        let segments = fitCurve(points: points, error: fitError)
        guard !segments.isEmpty else { return nil }
        var cmds: [PathCommand] = []
        cmds.append(.moveTo(segments[0].p1x, segments[0].p1y))
        for seg in segments {
            cmds.append(.curveTo(
                x1: seg.c1x, y1: seg.c1y,
                x2: seg.c2x, y2: seg.c2y,
                x: seg.p2x, y: seg.p2y
            ))
        }
        // Paintbrush §Gestures close-at-release: when close=true, append
        // ClosePath after the last CurveTo.
        if evalBool(args["close"], store: store, ctx: ctx) {
            cmds.append(.closePath)
        }
        let pathElem = makePathFromCommands(
            cmds, model: model, spec: args,
            store: store, ctx: ctx)
        // Drawing selects the new path. With `keep_selected` false (the
        // Paintbrush's option), what was selected stays so. A caller or a host
        // that says nothing gets the default, true.
        var leave = false
        if !model.drawingRefused,
           case .bool(false) = evalExprAsValue(args["keep_selected"], store: store, ctx: ctx) { leave = true }
        let before = model.document.selection
        Controller(model: model).drawElement(.path(pathElem))
        if leave { model.editDocument(model.document.replacing(selection: before)) }
        return nil
    }

    // doc.add_path_from_anchor_buffer: { buffer, closed }
    // Walks the anchor buffer emitting MoveTo + CurveTo per adjacent
    // pair; appends a closing CurveTo + ClosePath when closed=true.
    effects["doc.add_path_from_anchor_buffer"] = { spec, ctx, store in
        guard let args = spec as? [String: Any],
              let name = args["buffer"] as? String else { return nil }
        let closed = evalBool(args["closed"], store: store, ctx: ctx)
        let anchors = anchorBuffersAnchors(name)
        guard anchors.count >= 2 else { return nil }
        var cmds: [PathCommand] = [.moveTo(anchors[0].x, anchors[0].y)]
        for i in 1..<anchors.count {
            let prev = anchors[i - 1]
            let curr = anchors[i]
            cmds.append(.curveTo(
                x1: prev.hxOut, y1: prev.hyOut,
                x2: curr.hxIn, y2: curr.hyIn,
                x: curr.x, y: curr.y
            ))
        }
        if closed {
            let last = anchors.last!
            let first = anchors[0]
            cmds.append(.curveTo(
                x1: last.hxOut, y1: last.hyOut,
                x2: first.hxIn, y2: first.hyIn,
                x: first.x, y: first.y
            ))
            cmds.append(.closePath)
        }
        let pathElem = makePathFromCommands(
            cmds, model: model, spec: args,
            store: store, ctx: ctx)
        Controller(model: model).drawElement(.path(pathElem))
        return nil
    }

    // ── Artboard tool effects (ARTBOARD_TOOL.md) ────────────────

    // doc.artboard.probe_hit — press-time hit-test classifier per
    // ARTBOARD_TOOL.md §Mousedown disambiguation order. Sets
    // tool.artboard.{mode, hit_artboard_id, hit_handle_pos} and
    // (for interior / empty hits) writes panel-selection per the
    // click rules from ARTBOARDS.md §Selection semantics. The tool runs
    // on its own store, so the writes go to the MODEL's store, where the
    // Artboards panel reads them (`artboardsPanelWrite`); Rust queues them
    // and its host applies them after the event. Until 2026-10-16 they
    // went to the tool's own store, which no panel reads.
    effects["doc.artboard.probe_hit"] = { spec, ctx, store in
        guard let args = spec as? [String: Any] else { return nil }
        let x = evalNumber(args["x"], store: store, ctx: ctx)
        let y = evalNumber(args["y"], store: store, ctx: ctx)
        let shift = evalBool(args["shift"], store: store, ctx: ctx)
        let cmd = evalBool(args["cmd"], store: store, ctx: ctx)
        let alt = evalBool(args["alt"], store: store, ctx: ctx)
        artboardProbeHit(model: model, store: store, ctx: ctx,
                         x: x, y: y,
                         shiftHeld: shift, cmdHeld: cmd, altHeld: alt)
        return nil
    }

    // doc.artboard.probe_hover — read-only hover classification for
    // dynamic cursor. Mirrors probe_hit's hit-test priority but only
    // writes tool.artboard.hover_kind. Per ARTBOARD_TOOL.md
    // §Cursor states.
    effects["doc.artboard.probe_hover"] = { spec, ctx, store in
        guard let args = spec as? [String: Any] else { return nil }
        let x = evalNumber(args["x"], store: store, ctx: ctx)
        let y = evalNumber(args["y"], store: store, ctx: ctx)
        artboardProbeHover(model: model, store: store, ctx: ctx, x: x, y: y)
        return nil
    }

    // The artboard drags (ARTBOARD_TOOL.md): each `_apply` draws a live frame
    // and each `_commit` writes the same frame in whole points as one undoable
    // edit. `artboard.yaml` passes DOCUMENT points (`event.doc_x`) to both.
    // Until 2026-12-18 the commits read the tool's canvas pixels, so away from
    // 100 % a drag jumped when it was released.
    for (effect, commit) in [("doc.artboard.move_apply", false), ("doc.artboard.move_commit", true)] {
        effects[effect] = { spec, ctx, store in
            guard let args = spec as? [String: Any] else { return nil }
            artboardMove(model: model, store: store, ctx: ctx,
                         drag: ArtboardDrag(args, store: store, ctx: ctx), commit: commit)
            return nil
        }
    }

    // doc.artboard.click_narrow — the mouseup half of a plain click on an
    // artboard that was already selected (tool.artboard.click_narrows,
    // latched by probe_hit): the selection narrows to it. A no-op when the
    // press latched nothing. ARTBOARD_TOOL.md §Click-to-activate.
    effects["doc.artboard.click_narrow"] = { _, _, store in
        let abCtx = (store.evalContext()["tool"] as? [String: Any])?["artboard"] as? [String: Any]
        if let id = abCtx?["click_narrows"] as? String { artboardSelectOnly(model, id) }
        return nil
    }

    // Once, as an Alt-drag passes the threshold: mint the copy's id and latch
    // which artboard it copies. The document is not touched; each frame draws
    // the copy (§Alt-drag duplicate).
    effects["doc.artboard.duplicate_init"] = { _, _, store in
        artboardDuplicateInit(model: model, store: store)
        return nil
    }
    for (effect, commit) in [("doc.artboard.duplicate_apply", false), ("doc.artboard.duplicate_commit", true)] {
        effects[effect] = { spec, ctx, store in
            guard let args = spec as? [String: Any] else { return nil }
            let copy = artboardDuplicate(model: model, store: store,
                                         drag: ArtboardDrag(args, store: store, ctx: ctx), commit: commit)
            if commit, let copy { artboardSelectOnly(model, copy) }
            return nil
        }
    }
    for (effect, commit) in [("doc.artboard.resize_apply", false), ("doc.artboard.resize_commit", true)] {
        effects[effect] = { spec, ctx, store in
            guard let args = spec as? [String: Any], let raw = args["handle_pos"] as? String else { return nil }
            // A literal handle name, else an expression that names one.
            var handle = raw
            if !artboardHandles.contains(raw) {
                guard case .string(let named) = evalExprAsValue(raw, store: store, ctx: ctx) else { return nil }
                handle = named
            }
            artboardResize(model: model, store: store, handle: handle,
                           drag: ArtboardDrag(args, store: store, ctx: ctx), commit: commit)
            return nil
        }
    }

    // doc.artboard.delete_panel_selected — deletes panel-selected
    // artboards subject to the at-least-one invariant from
    // ARTBOARDS.md §At-least-one-artboard invariant. Snapshots for
    // undo. Silent no-op when selection spans every artboard
    // (tooltip surface deferred per spec).
    effects["doc.artboard.delete_panel_selected"] = { _, ctx, store in
        artboardDeletePanelSelected(model: model, store: store, ctx: ctx)
        return nil
    }

    // `dispatch: delete_selection` from a tool (the Artboard tool's Delete
    // falls through to it): the reference-aware delete, actions.yaml's, run on
    // the model with the full active-document view (a tool's own context
    // carries only part of it), the confirm presented as the Mac's NSAlert.
    effects["action:delete_selection"] = { _, _, _ in
        JasCommands.runDeleteSelection(model)
        return nil
    }

    // doc.artboard.create_commit — drag-to-create commit. Builds a
    // rect from (x1,y1)-(x2,y2), rounds to integer pt, clamps each
    // dimension to >= 1 pt, mints a fresh id (collision-retry),
    // picks the next "Artboard N" name, and appends to
    // document.artboards. Per ARTBOARD_TOOL.md §Drag-to-create.
    effects["doc.artboard.create_commit"] = { spec, ctx, store in
        guard let args = spec as? [String: Any] else { return nil }
        let x1 = evalNumber(args["x1"], store: store, ctx: ctx)
        let y1 = evalNumber(args["y1"], store: store, ctx: ctx)
        let x2 = evalNumber(args["x2"], store: store, ctx: ctx)
        let y2 = evalNumber(args["y2"], store: store, ctx: ctx)

        let rawX = (min(x1, x2)).rounded()
        let rawY = (min(y1, y2)).rounded()
        let rawW = max(abs(x1 - x2).rounded(), 1.0)
        let rawH = max(abs(y1 - y2).rounded(), 1.0)

        let doc = model.document
        // Collision-retry id mint through THE ONE MINT LOOP.
        var existing: Set<String> = Set(doc.artboards.map { $0.id })
        guard let minted = mintUniqueIds(1, existing: &existing,
                                         mint: { generateArtboardId() })
        else { return nil }
        let newId = minted[0]
        let newName = nextArtboardName(doc.artboards)
        let ab = Artboard(
            id: newId, name: newName,
            x: rawX, y: rawY, width: rawW, height: rawH)
        let newAbs = doc.artboards + [ab]
        // Undoable create: editDocument self-brackets (joins the owner txn if
        // open). Mirrors Rust artboard_create_commit's edit_document.
        model.editDocument(doc.replacing(artboards: newAbs))
        artboardSelectOnly(model, newId)
        return nil
    }

    // G11 (STATUS-jas row 73): an isolation action dispatched from a tool
    // writes panel.isolation_stack, which is the DOCUMENT's stack. The routes
    // are shared with the Layers panel's table (`layersStackEffects`).
    effects.merge(layersStackEffects(model: model)) { mine, _ in mine }

    // A step of the view starts from where the last one leads, and glides
    // there from what is shown when it says so.
    for (name, run) in effects where name.hasPrefix("doc.zoom.") || name == "doc.pan.apply" {
        effects[name] = { spec, ctx, store in
            let shown = model.view
            model.finishGlide()
            let result = run(spec, ctx, store)
            if evalBool((spec as? [String: Any])?["glide"], store: store, ctx: ctx) {
                model.glide(from: shown)
            }
            return result
        }
    }
    return effects
}

/// Build a Path element from a command list, applying model defaults
/// for fill/stroke when the spec omits them. Shared by
/// doc.add_path_from_buffer and doc.add_path_from_anchor_buffer.
///
/// Pencil-style callers (no `stroke_brush` key) get the default-fill/
/// default-stroke behaviour from resolveFillField/resolveStrokeField.
///
/// Paintbrush-style callers (presence of `stroke_brush` key) switch on
/// the PAINTBRUSH_TOOL.md §Fill and stroke commit rules:
///   - stroke = Stroke(state.stroke_color, paintbrushStrokeWidth(...))
///     where the width is brush.size (Calligraphic/Scatter/Bristle)
///     or state.stroke_width (no brush, or Art/Pattern).
///   - fill = state.fill_color when fill_new_strokes is true, else nil.
///   - stroke_brush_overrides passed through onto the committed Path.
private func makePathFromCommands(
    _ cmds: [PathCommand],
    model: Model,
    spec: [String: Any],
    store: StateStore,
    ctx: [String: Any]
) -> Path {
    let hasStrokeBrushArg = spec.keys.contains("stroke_brush")
    let strokeBrush = resolveStrokeBrushField(spec["stroke_brush"],
                                              hasKey: hasStrokeBrushArg,
                                              store: store, ctx: ctx)
    let strokeBrushOverrides = resolveStrokeBrushField(
        spec["stroke_brush_overrides"],
        hasKey: spec.keys.contains("stroke_brush_overrides"),
        store: store, ctx: ctx)

    let fill: Fill? = {
        if spec.keys.contains("fill_new_strokes") {
            if evalBool(spec["fill_new_strokes"], store: store, ctx: ctx) {
                let v = evalExprAsValue("state.fill_color",
                                        store: store, ctx: ctx)
                switch v {
                case .color(let c): return Color.fromHex(c).map { Fill(color: $0) }
                case .string(let s): return Color.fromHex(s).map { Fill(color: $0) }
                default: return nil
                }
            }
            return nil
        }
        return resolveFillField(spec["fill"],
                                hasKey: spec.keys.contains("fill"),
                                default: model.defaultFill,
                                store: store, ctx: ctx)
    }()

    let stroke: Stroke? = {
        if hasStrokeBrushArg {
            let colorVal = evalExprAsValue("state.stroke_color",
                                           store: store, ctx: ctx)
            let color: Color
            switch colorVal {
            case .color(let c): color = Color.fromHex(c) ?? .black
            case .string(let s): color = Color.fromHex(s) ?? .black
            default: color = .black
            }
            let width = paintbrushStrokeWidth(
                strokeBrush: strokeBrush,
                overrides: strokeBrushOverrides,
                store: store, ctx: ctx)
            return Stroke(color: color, width: width)
        }
        return resolveStrokeField(spec["stroke"],
                                  hasKey: spec.keys.contains("stroke"),
                                  default: model.defaultStroke,
                                  store: store, ctx: ctx)
    }()

    return Path(d: cmds, fill: fill, stroke: stroke,
                strokeBrush: strokeBrush,
                strokeBrushOverrides: strokeBrushOverrides,
                // A tool-drawn path is fresh geometry, not a boolean
                // result. Matches Rust's commit sites in effects.rs.
                fillRule: .nonzero)
}

/// Paintbrush-tool stroke-width commit rule per PAINTBRUSH_TOOL.md
/// §Fill and stroke:
///   - No brush slug → state.stroke_width.
///   - Brush with `size` (Calligraphic / Scatter / Bristle) → effective
///     size (overrides.size first, else brush.size).
///   - Brush with no `size` field (Art / Pattern) → state.stroke_width.
private func paintbrushStrokeWidth(
    strokeBrush: String?,
    overrides: String?,
    store: StateStore,
    ctx: [String: Any]
) -> Double {
    let stateWidth: Double = {
        let v = evalExprAsValue("state.stroke_width", store: store, ctx: ctx)
        if case .number(let n) = v { return n }
        return 1.0
    }()
    guard let slug = strokeBrush else { return stateWidth }
    // overrides.size takes precedence.
    if let json = overrides,
       let data = json.data(using: .utf8),
       let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
       let sz = jsonNumber(obj["size"]) {
        return sz
    }
    // Parse "libId/brushSlug" and look up brush.size from libraries.
    let parts = slug.split(separator: "/", maxSplits: 1,
                           omittingEmptySubsequences: false)
    guard parts.count == 2 else { return stateWidth }
    let libId = String(parts[0])
    let brushSlug = String(parts[1])
    let path = "brush_libraries.\(libId).brushes"
    guard let arr = store.getDataPath(path) as? [[String: Any]] else {
        return stateWidth
    }
    for brush in arr {
        if let s = brush["slug"] as? String, s == brushSlug {
            return jsonNumber(brush["size"]) ?? stateWidth
        }
    }
    return stateWidth
}

/// Resolve an optional `stroke_brush:` field on a path-creating
/// effect. Absent or evaluates to null/empty → nil (plain native
/// stroke); a non-empty string → that brush slug. Mirrors the JS and
/// Rust passthroughs.
private func resolveStrokeBrushField(
    _ arg: Any?, hasKey: Bool,
    store: StateStore, ctx: [String: Any]
) -> String? {
    guard hasKey else { return nil }
    let v = evalExprAsValue(arg, store: store, ctx: ctx)
    if case .string(let s) = v, !s.isEmpty {
        return s
    }
    return nil
}

/// Resolve an optional `fill:` field. Absent → default; null → nil;
/// explicit color (Value or hex string) → Fill with that color.
private func resolveFillField(
    _ arg: Any?, hasKey: Bool, default defVal: Fill?,
    store: StateStore, ctx: [String: Any]
) -> Fill? {
    guard hasKey else { return defVal }
    let v = evalExprAsValue(arg, store: store, ctx: ctx)
    switch v {
    case .null: return nil
    case .color(let c): return Color.fromHex(c).map { Fill(color: $0) } ?? defVal
    case .string(let s): return Color.fromHex(s).map { Fill(color: $0) } ?? defVal
    default: return defVal
    }
}

/// Resolve an optional `stroke:` field — same semantics as
/// resolveFillField, building a 1pt-wide Stroke with default caps/joins.
private func resolveStrokeField(
    _ arg: Any?, hasKey: Bool, default defVal: Stroke?,
    store: StateStore, ctx: [String: Any]
) -> Stroke? {
    guard hasKey else { return defVal }
    let v = evalExprAsValue(arg, store: store, ctx: ctx)
    switch v {
    case .null: return nil
    case .color(let c):
        return Color.fromHex(c).map { Stroke(color: $0, width: 1.0) } ?? defVal
    case .string(let s):
        return Color.fromHex(s).map { Stroke(color: $0, width: 1.0) } ?? defVal
    default: return defVal
    }
}

// MARK: - Path-editing helpers (doc.path.* effects)

/// Find a Path with an anchor within `radius` of (x, y), comparing each
/// anchor where it is DRAWN (see `findInEditablePaths`, which also skips a
/// locked Path at any depth). Returns `(element path, command index)`. Twin
/// of Rust `find_path_anchor_near`.
private func findPathAnchorNear(
    _ doc: Document, x: Double, y: Double, radius: Double
) -> (ElementPath, Int)? {
    findInEditablePaths(doc) { path, pe, frame in
        anchorIndexNear(pe.d, frame: frame, x: x, y: y, radius: radius).map { (path, $0) }
    }
}

/// Return the command index of the anchor on `d` within `radius` of (x, y),
/// each anchor compared where `frame` draws it. Only MoveTo / LineTo /
/// CurveTo count as anchors.
private func anchorIndexNear(
    _ d: [PathCommand], frame: Transform?, x: Double, y: Double, radius: Double
) -> Int? {
    for (i, cmd) in d.enumerated() {
        let pt: (Double, Double)
        switch cmd {
        case .moveTo(let px, let py): pt = (px, py)
        case .lineTo(let px, let py): pt = (px, py)
        case .curveTo(_, _, _, _, let px, let py): pt = (px, py)
        case .quadTo(_, _, let px, let py): pt = (px, py)
        default: continue
        }
        let a = drawnPoint(frame, pt)
        let dx = x - a.0, dy = y - a.1
        if (dx * dx + dy * dy).squareRoot() <= radius {
            return i
        }
    }
    return nil
}

/// Which element the rebuilt Path *is*, relative to its source. There is no
/// default, deliberately: the compiler, not a reviewer, then enumerates the
/// call sites whenever this distinction changes — the same reason
/// `Path.init` requires `fillRule`.
private enum PathEditIdentity {
    /// The edit yielded ONE element: it is the same object, so `id` travels
    /// with everything else.
    case sameElement
    /// The edit SEVERED the source into several elements. Each fragment
    /// carries appearance, transform and `name` from the source but is a NEW
    /// element, so it wears the FRESH id the caller minted for it — never the
    /// source's. See `pathWithCommands`.
    case splitFragment(id: String)
}

/// Reconstruct a Path element with a replaced command list.
///
/// THE SHIP OF THESEUS LAW (JYH, ratified 2026-07-26): a path edit preserves
/// everything except `d`. Stated as a law, not a field list, so it cannot rot
/// as properties are added to `Path` — an earlier enumeration omitted
/// `transform`, and dropping `transform` RELOCATES the artwork.
///
/// Rust's twin sites are `PathElem { d: new, ..pe.clone() }` and so cannot
/// drop a property. Swift has no struct-update syntax, so this function is
/// one of two places in this file that forward them by hand (the other is
/// `blobBrushCommitErasing`), and
/// `Tests/Tools/PathEditTheseusTests.swift` pins it with a Mirror-driven
/// battery that compares every reflected property except `d` — a property
/// added to `Path` later is checked without editing the test.
///
/// `identity: .splitFragment(id:)` swaps in the caller's freshly minted id and
/// carries everything else: copying the source's id onto every fragment would
/// leave N live elements sharing one id and break the unique-id invariant of
/// REFERENCE_GRAPH.md §2.5. The severing case ALSO re-expresses each
/// fragment's LINEAR gradients on its own extent — see
/// `remapFragmentGradients`, applied by the caller after this returns.
/// Re-express `frag`'s LINEAR and RADIAL fill and stroke gradients on its own
/// local box, given the `parent` local bbox they were authored against.
/// Freeform and gradient-less slots are returned untouched.
///
/// `parent` and `fragment` must be the local boxes the PAINTER resolves
/// gradients against, which for a Path is `Element.bounds` on both the fill
/// and the stroke arm. Mirrors Rust `remap_gradients`.
private func remapFragmentGradients(
    _ frag: Path, parent: GradientBBox, fragment: GradientBBox
) -> Path {
    func remapped(_ g: Gradient?) -> Gradient? {
        guard let g = g else { return nil }
        switch g.type {
        case .linear:
            return g.with(stops: remapLinearStops(g.stops, angleDeg: g.angle,
                                                  parent: parent,
                                                  fragment: fragment))
        case .radial:
            return remapRadialGradient(g, parent: parent, fragment: fragment)
        case .freeform:
            return g
        }
    }
    return Path(d: frag.d, fill: frag.fill, stroke: frag.stroke,
                widthPoints: frag.widthPoints,
                opacity: frag.opacity, transform: frag.transform,
                locked: frag.locked,
                visibility: frag.visibility,
                blendMode: frag.blendMode,
                mask: frag.mask,
                fillGradient: remapped(frag.fillGradient),
                strokeGradient: remapped(frag.strokeGradient),
                strokeBrush: frag.strokeBrush,
                strokeBrushOverrides: frag.strokeBrushOverrides,
                toolOrigin: frag.toolOrigin,
                name: frag.name, id: frag.id,
                fillRule: frag.fillRule)
}

/// Where the rebuilt Path's ring structure came from — T1's RING TERM
/// (EDIT_SEMANTICS_FREEZE.md §1.1, third closure): *the fill rule belongs to
/// whoever made the rings.* There is no default, deliberately, for the same
/// reason `PathEditIdentity` has none: the compiler, not a reviewer, then
/// enumerates every call site whenever this distinction changes — and this is
/// exactly the distinction a hand audit got wrong at the blob-brush arms.
private enum PathEditRings {
    /// The edit rewrote `d` while PRESERVING the ring structure the artist's
    /// own path had — anchor move, insert, smooth, eraser split. The declared
    /// `fillRule` still describes those rings, so it is preserved.
    case preserved
    /// The edit RE-DERIVED the rings through the polygon-set layer (a boolean
    /// union / subtract). The rings on the way out are machine-wound, so the
    /// generated-geometry constant is stamped: a non-zero declaration over
    /// machine-wound rings silently fills holes (`Boolean.swift` documents
    /// why in its own words).
    case regenerated
}

private func pathWithCommands(_ pe: Path, _ cmds: [PathCommand],
                              identity: PathEditIdentity,
                              rings: PathEditRings) -> Path {
    let newId: String?
    switch identity {
    case .sameElement: newId = pe.id
    case .splitFragment(let id): newId = id
    }
    let newFillRule: FillRule
    switch rings {
    case .preserved: newFillRule = pe.fillRule
    case .regenerated: newFillRule = FillRule(boolResultFillRule)
    }
    return Path(d: cmds, fill: pe.fill, stroke: pe.stroke,
                widthPoints: pe.widthPoints,
                opacity: pe.opacity, transform: pe.transform,
                locked: pe.locked,
                visibility: pe.visibility,
                blendMode: pe.blendMode,
                mask: pe.mask,
                fillGradient: pe.fillGradient,
                strokeGradient: pe.strokeGradient,
                strokeBrush: pe.strokeBrush,
                strokeBrushOverrides: pe.strokeBrushOverrides,
                toolOrigin: pe.toolOrigin,
                name: pe.name,
                id: newId,
                fillRule: newFillRule)
}

/// Implementation of doc.path.delete_anchor_near.
private func pathDeleteAnchorNear(
    model: Model, x: Double, y: Double, radius: Double
) {
    guard let (path, anchorIdx) = findPathAnchorNear(
        model.document, x: x, y: y, radius: radius
    ) else { return }
    guard case .path(let pe) = model.document.getElement(path) else { return }
    // Undoable edit: editDocument self-brackets one undo step (joins the
    // runEffects owner txn when one is open). Mirrors Rust's doc.snapshot ->
    // begin_txn pattern; replaces the legacy snapshot() + bare write.
    if let newCmds = deleteAnchorFromPath(pe.d, anchorIdx) {
        let newPe = pathWithCommands(pe, newCmds, identity: .sameElement, rings: .preserved)
        var doc = model.document.replaceElement(path, with: .path(newPe))
        // Keep the path in the selection (matches native Delete-anchor).
        var sel = doc.selection
        sel = sel.filter { $0.path != path }
        sel.append(ElementSelection.all(path))
        doc = doc.replacing(selection: outermost(sel))
        model.editDocument(doc)
    } else {
        // Path too small — remove the element entirely.
        let doc = model.document
        let actualDel = doc.deletionTarget(path)
        let (remapped, remap) = remapSelectionAndLayer(
            doc, doc.deleteElement(path), .delete(delPath: actualDel)
        )
        model.editDocument(remapped, remap: remap)
    }
}

/// Implementation of doc.path.insert_anchor_on_segment_near.
private func pathInsertAnchorOnSegmentNear(
    model: Model, x: Double, y: Double, radius: Double
) {
    var best: (ElementPath, Int, Double, Double)? = nil
    // `d` is the path's commands mapped to DOCUMENT space, so the closest
    // segment, its `t` and the distance are measured where the path is drawn.
    // The `t` carries back to the local commands exactly (an affine map takes
    // a segment's point at `t` to its image's point at `t`). Mapping the
    // cursor into local space instead is wrong under a non-uniform scale.
    // Twin of Rust `path_insert_anchor_on_segment_near`.
    func tryPath(_ d: [PathCommand], at path: ElementPath) {
        guard let (segIdx, t) = closestSegmentAndT(d, x, y) else { return }
        let dist = projectionDistance(d, segIdx: segIdx, x: x, y: y)
        if let cur = best, cur.3 <= dist { return }
        best = (path, segIdx, t, dist)
    }
    // Every editable Path at any depth; the visitor never stops the walk, so
    // the globally closest segment wins.
    let _: Bool? = findInEditablePaths(model.document) { path, pe, frame in
        tryPath(frame.map { mapPathCommands(pe.d, $0) } ?? pe.d, at: path)
        return nil
    }
    guard let hit = best, hit.3 <= radius else { return }
    guard case .path(let pe) = model.document.getElement(hit.0) else { return }
    let ins = insertPointInPath(pe.d, hit.1, hit.2)
    let newPe = pathWithCommands(pe, ins.commands, identity: .sameElement, rings: .preserved)
    // Undoable edit (editDocument self-brackets; joins the owner txn if open).
    model.editDocument(model.document.replaceElement(hit.0, with: .path(newPe)))
}

/// Re-project (x, y) onto the segment at `segIdx` to recover the
/// distance value (closestSegmentAndT returns (idx, t) only).
private func projectionDistance(
    _ d: [PathCommand], segIdx: Int, x: Double, y: Double
) -> Double {
    var cx: Double = 0, cy: Double = 0
    var sx: Double = 0, sy: Double = 0
    for (i, cmd) in d.enumerated() {
        switch cmd {
        case .moveTo(let mx, let my): cx = mx; cy = my; sx = mx; sy = my
        case .lineTo(let lx, let ly):
            if i == segIdx {
                let (dist, _) = closestOnLine(cx, cy, lx, ly, x, y)
                return dist
            }
            cx = lx; cy = ly
        case .curveTo(let x1, let y1, let x2, let y2, let ex, let ey):
            if i == segIdx {
                let (dist, _) = closestOnCubic(cx, cy, x1, y1, x2, y2, ex, ey, x, y)
                return dist
            }
            cx = ex; cy = ey
        case .quadTo(let x1, let y1, let ex, let ey):
            if i == segIdx {
                let (dist, _) = closestOnQuad(cx, cy, x1, y1, ex, ey, x, y)
                return dist
            }
            cx = ex; cy = ey
        case .closePath:
            if i == segIdx && hypot(sx - cx, sy - cy) > 1e-12 {
                let (dist, _) = closestOnLine(cx, cy, sx, sy, x, y)
                return dist
            }
            cx = sx; cy = sy
        default:
            if let (ex, ey) = cmdEndpoint(cmd) { cx = ex; cy = ey }
        }
    }
    return .infinity
}

/// Implementation of doc.path.erase_at_rect.
///
/// MINTS IDS. A severing erase replaces one identified element with several,
/// so each fragment needs a fresh id — and the fragment count is not knowable
/// until the geometry is split, so the initiator cannot carry the ids in an
/// operation payload the way creation verbs do. The mint happens here, where
/// the document is in hand for the collision check, through the shared
/// `mintUniqueIds` loop; determinism across ports comes from seeding both
/// ports' id source identically (`setTestIdRng`), exactly as the creation
/// verbs are already gated. See OP_LOG.md §9 for what the 33-verb unification
/// owes this verb. Mirrors Rust `path_erase_at_rect`.
private func pathEraseAtRect(
    model: Model, lastX: Double, lastY: Double,
    x: Double, y: Double, eraserSize: Double
) {
    let minX = min(lastX, x) - eraserSize
    let minY = min(lastY, y) - eraserSize
    let maxX = max(lastX, x) + eraserSize
    let maxY = max(lastY, y) + eraserSize

    // The avoid-set for the fragment ids minted below. Built ONCE from the
    // pre-edit document and carried across the whole call, so fragments of
    // different paths cannot collide with each other either. It still holds
    // the ids of the sources being replaced — those are about to vanish, so
    // avoiding them is merely conservative, never wrong.
    var existingIds = model.document.elementIds

    // F3 (the helm's ruling, 2026-10-17): the eraser DESCENDS into groups,
    // by the anchor tools' rule: any group depth, anything locked or hidden
    // skipped (with all it holds). The fragments of an erased path are
    // spliced into the SAME parent at the erased path's index, under the
    // parent's transform, and nothing is hoisted. A Transformed live element
    // is ONE element and is not entered (its child slot holds exactly one
    // element, so a split could not be spliced there). The walk is FORWARD,
    // so fragment ids are minted in document order. Twin of Rust
    // `erase_in_children` / `erase_one_path`.
    var aborted = false

    /// One path: nil when not hit, its fragments when hit (empty when nothing
    /// larger than the eraser is left). A failed mint sets `aborted`.
    func eraseOnePath(_ pe: Path, _ path: ElementPath) -> [Element]? {
        // The path's points are asked where they are DRAWN. Where a line is
        // cut is said as how far along it, which a transform does not change,
        // so nothing has to be brought back. A path with a singular frame is
        // left alone. Twin of Rust `erase_one_path`.
        let frame = accumulatedTransform(model.document, path, includeOwn: true)
        if let f = frame, f.inverse() == nil { return nil }
        // A move that nothing is drawn after is no piece.
        let pieces = pathPieces(pe.d).filter { $0.count > 1 }
        let left = pieces.map { piece in
            erasePiece(piece, place: { x, y in frame.map { $0.applyPoint(x, y) } ?? (x, y) },
                       rect: (minX, minY, maxX, maxY), size: eraserSize * 2)
        }
        if left.allSatisfy({ $0 == nil }) { return nil }
        // One piece: each stretch that is left is an element. Several pieces are
        // one element whatever is cut out of them, a square and its hole say: a
        // piece the eraser did not touch is as it was, its close too.
        let results: [[PathCommand]]
        if pieces.count == 1 {
            results = left[0] ?? []
        } else {
            let d = zip(pieces, left).flatMap { piece, left in left.map { $0.flatMap { $0 } } ?? piece }
            results = d.isEmpty ? [] : [d]
        }
        // ERASE DOES NOT REMOVE IDENTITY — "it is still the same object."
        // Branch on the surviving-fragment count; Rust's path_erase_at_rect
        // branches identically so the two ports agree in BOTH arms. One
        // fragment is the one-element case and keeps everything including
        // `id`; a severing erase gives each fragment a FRESH id (see
        // pathWithCommands). A failed mint aborts the whole erase — never
        // a half-identified split. The child list is rebuilt FRONT-TO-BACK
        // and Rust rebuilds it the same way, so fragment ids are handed
        // out in document order in both ports.
        var identities: [PathEditIdentity] = [.sameElement]
        if results.count > 1 {
            guard let minted = mintUniqueIds(
                results.count, existing: &existingIds,
                mint: { generateElementId() })
            else { aborted = true; return nil }
            identities = minted.map { .splitFragment(id: $0) }
        }
        let severed = results.count > 1
        let localBounds = pe.bounds
        var out: [Element] = []
        for (cmds, identity) in zip(results, identities) {
            var frag = pathWithCommands(pe, cmds, identity: identity, rings: .preserved)
            if severed {
                // LINEAR and RADIAL GRADIENTS ARE REMAPPED on the severing arm
                // (S-2, row 633): linear stops re-express on the fragment's
                // span, and radial place fields (`centerX`, `centerY`,
                // `focusX`, `focusY`, `radius`) re-express on the fragment's
                // local box so the oval stays in place. FREEFORM paints
                // nothing. Mirrors Rust's `remap_gradients` call site.
                let fb = Element.path(frag).bounds
                frag = remapFragmentGradients(
                    frag,
                    parent: (localBounds.x, localBounds.y, localBounds.width, localBounds.height),
                    fragment: (fb.x, fb.y, fb.width, fb.height))
            }
            out.append(.path(frag))
        }
        return Element.keepingMaskIdsOnce(out)
    }

    var steps: [PathRemap] = []

    /// One child list at `origPrefix` (original document path) / `livePrefix`
    /// (path after earlier sibling edits): the rebuilt list when anything in
    /// it (at any group depth) was erased, else nil.
    func eraseInChildren(_ children: [Element], _ origPrefix: ElementPath, _ livePrefix: ElementPath, _ parentVis: Visibility) -> [Element]? {
        var out: [Element] = []
        var changed = false
        for (ci, child) in children.enumerated() {
            if aborted { return nil }
            let origPath = origPrefix + [ci]
            let outIdx = out.count
            let livePath = livePrefix + [outIdx]
            // INVISIBLE (2026-10-17): a hidden element, or one under a hidden
            // ancestor or layer, is not erased; nor is a locked one.
            let vis = min(parentVis, child.visibility)
            if child.isLocked || vis == .invisible {
                out.append(child)
                continue
            }
            var replaced: [Element]? = nil
            switch child {
            case .group(let g):
                if let rebuilt = eraseInChildren(g.children, origPath, livePath, vis) {
                    replaced = [.group(g.withChildren(rebuilt))]
                }
            case .layer(let l):
                if let rebuilt = eraseInChildren(l.children, origPath, livePath, vis) {
                    replaced = [.layer(l.withChildren(rebuilt))]
                }
            case .path(let pe):
                replaced = eraseOnePath(pe, origPath)
            default:
                break
            }
            if let r = replaced {
                if r.count != 1 {
                    steps.append(.delete(delPath: livePath))
                    for k in 0..<r.count {
                        steps.append(.insert(parent: livePrefix, index: outIdx + k))
                    }
                }
                out.append(contentsOf: r)
                changed = true
            } else {
                out.append(child)
            }
        }
        return changed ? out : nil
    }

    var newLayers = model.document.layers
    var changed = false
    for li in 0..<newLayers.count {
        let layer = newLayers[li]
        if layer.locked { continue }
        let rebuilt = eraseInChildren(layer.children, [li], [li], layer.visibility)
        if aborted { return }
        if let newChildren = rebuilt {
            // T4, THE BYSTANDER CLAUSE: the layer is a container this edit
            // rebuilt only to reach the paths inside it, so it must come back
            // unchanged. This was a ten-field hand list that forwarded
            // everything EXCEPT `id` — nine right and the tenth is identity.
            // `Layer.withChildren` is the whole-struct copy that cannot drop
            // one; Rust's twin never rebuilds the layer at all
            // (`children_mut()` writes the slot in place).
            newLayers[li] = layer.withChildren(newChildren)
            changed = true
        }
    }
    if changed {
        let doc = model.document
        // Undoable erase. editDocument joins the open drag txn (doc.snapshot at
        // mousedown) or self-brackets standalone. Mirrors Rust path_erase_at_rect,
        // which clones the whole document and mutates it — so `replacing` (not a
        // five-of-eight hand list, which dropped `symbols`, `documentSetup` and
        // `printPreferences`) is what makes the two ports agree.
        let updated = doc.replacing(layers: newLayers, selection: [])
        if steps.isEmpty {
            model.editDocument(updated)
        } else {
            model.editDocument(updated, remap: .sequence(steps))
        }
    }
}

// MARK: - Anchor / handle probe helpers

/// Serialize an ElementPath into the `{"__path__": [Int]}` dict
/// representation used by tool-scope state.
private func encodePath(_ path: ElementPath) -> [String: Any] {
    return ["__path__": path as [Any]]
}

/// Decode a path from tool-scope state. Returns nil on malformed input.
func decodePath(_ v: Any?) -> ElementPath? {
    guard let obj = v as? [String: Any], let arr = obj["__path__"] as? [Any] else {
        return nil
    }
    var out: ElementPath = []
    for item in arr {
        guard let i = jsonInt(item) else { return nil }
        out.append(i)
    }
    return out
}

/// Visit every Path the anchor tools may edit, in document order, with the
/// FRAME that maps its LOCAL space to DOCUMENT space (every ancestor's frame
/// and its own transform; `nil` is the identity). The first non-nil result
/// the visitor returns stops the walk and is returned.
///
/// The walk is the Partial Selection probe's (`findElementCpNear`): any group
/// depth, anything locked or hidden skipped (a hidden ancestor hides it too:
/// INVISIBLE, 2026-10-17), and a Transformed wrapper gone through
/// (`reachesIn`) under the frame `W·M` it gives its child. The order stays FORWARD (the first hit is the bottom-most
/// path), as these tools have always done; a path whose frame is SINGULAR is
/// skipped, because a point drawn on a collapsed path cannot be mapped back.
/// Twin of Rust `find_in_editable_paths`.
private func findInEditablePaths<R>(
    _ doc: Document,
    _ visit: (ElementPath, Path, Transform?) -> R?
) -> R? {
    func compose(_ outer: Transform?, _ inner: Transform?) -> Transform? {
        guard let o = outer else { return inner }
        guard let i = inner else { return o }
        return o.multiply(i)
    }
    func walk(_ elem: Element, _ path: ElementPath, _ frame: Transform?) -> R? {
        if elem.isLocked { return nil }
        // INVISIBLE (the helm's ruling, 2026-10-17): a hidden element is not
        // hit, and returning here hides its whole subtree, as in
        // `findElementCpNear`.
        if elem.visibility == .invisible { return nil }
        if case .live(.transformed(let t)) = elem, reachesIn(t) {
            return walk(t.child, path + [0], compose(frame, elem.childFrameTransform))
        }
        if let members = elem.members {
            let childFrame = compose(frame, elem.transform)
            for (i, child) in members.enumerated() {
                if let r = walk(child, path + [i], childFrame) { return r }
            }
            return nil
        }
        if case .path(let pe) = elem {
            let full = compose(frame, elem.transform)
            if let f = full, f.inverse() == nil { return nil }
            return visit(path, pe, full)
        }
        return nil
    }
    for (li, layer) in doc.layers.enumerated() where layer.visibility != .invisible && !layer.locked {
        for (ci, child) in layer.children.enumerated() {
            if let r = walk(child, [li, ci], layer.transform) { return r }
        }
    }
    return nil
}

/// Where a path-local point is DRAWN, through the path's frame.
private func drawnPoint(_ frame: Transform?, _ p: (Double, Double)) -> (Double, Double) {
    frame.map { $0.applyPoint(p.0, p.1) } ?? p
}

/// Find a path-handle hit, comparing each handle where it is DRAWN (see
/// `findInEditablePaths`): (element path, anchor index, "in"|"out", where the
/// handle and its anchor are drawn).
private func findPathHandleNear(
    _ doc: Document, x: Double, y: Double, radius: Double
) -> (ElementPath, Int, String, handle: (Double, Double), anchor: (Double, Double))? {
    findInEditablePaths(doc) { path, pe, frame in
        let anchors = Element.path(pe).controlPointPositions
        for ai in anchors.indices {
            let (hIn, hOut) = pathHandlePositions(pe.d, anchorIdx: ai)
            for (h, kind) in [(hIn, "in"), (hOut, "out")] {
                guard let h = h else { continue }
                let d = drawnPoint(frame, h)
                if hypot(x - d.0, y - d.1) < radius {
                    return (path, ai, kind, handle: d, anchor: drawnPoint(frame, anchors[ai]))
                }
            }
        }
        return nil
    }
}

/// Find a path-anchor hit using the control-point enumeration, comparing each
/// anchor where it is DRAWN (see `findInEditablePaths`). Returns (element
/// path, anchor index within controlPointPositions, where it is drawn).
private func findPathAnchorByCp(
    _ doc: Document, x: Double, y: Double, radius: Double
) -> (ElementPath, Int, (Double, Double))? {
    findInEditablePaths(doc) { path, pe, frame in
        for (i, a) in Element.path(pe).controlPointPositions.enumerated() {
            let d = drawnPoint(frame, a)
            if hypot(x - d.0, y - d.1) < radius { return (path, i, d) }
        }
        return nil
    }
}

/// Tell a tool where the handle it has hit and the handle's anchor are drawn, in
/// document space: what Shift needs to hold the handle to steps of 45 degrees
/// about its anchor. Rust `set_tool_handle_and_anchor`.
private func setToolHandleAndAnchor(
    _ store: StateStore, _ tool: String, handle: (Double, Double), anchor: (Double, Double)
) {
    store.setTool(tool, "handle_x", handle.0)
    store.setTool(tool, "handle_y", handle.1)
    store.setTool(tool, "anchor_x", anchor.0)
    store.setTool(tool, "anchor_y", anchor.1)
}

/// Implementation of doc.path.probe_anchor_hit. Writes state into the
/// `anchor_point` tool scope.
private func pathProbeAnchorHit(
    model: Model, store: StateStore,
    x: Double, y: Double, radius: Double
) {
    if let (path, anchorIdx, handleType, handle, anchor) = findPathHandleNear(
        model.document, x: x, y: y, radius: radius
    ) {
        store.setTool("anchor_point", "mode", "pressed_handle")
        store.setTool("anchor_point", "handle_type", handleType)
        setToolHandleAndAnchor(store, "anchor_point", handle: handle, anchor: anchor)
        store.setTool("anchor_point", "hit_anchor_idx", anchorIdx)
        store.setTool("anchor_point", "hit_path", encodePath(path))
        return
    }
    if let (path, anchorIdx, anchor) = findPathAnchorByCp(
        model.document, x: x, y: y, radius: radius
    ) {
        guard case .path(let pe) = model.document.getElement(path) else { return }
        let mode = isSmoothPoint(pe.d, anchorIdx: anchorIdx)
            ? "pressed_smooth" : "pressed_corner"
        setToolHandleAndAnchor(store, "anchor_point", handle: anchor, anchor: anchor)
        store.setTool("anchor_point", "mode", mode)
        store.setTool("anchor_point", "hit_anchor_idx", anchorIdx)
        store.setTool("anchor_point", "hit_path", encodePath(path))
        return
    }
    store.setTool("anchor_point", "mode", "idle")
}

/// Implementation of doc.path.commit_anchor_edit.
private func pathCommitAnchorEdit(
    model: Model, store: StateStore,
    originX: Double, originY: Double,
    targetX: Double, targetY: Double
) {
    let mode = (store.getTool("anchor_point", "mode") as? String) ?? "idle"
    if mode == "idle" { return }
    guard let path = decodePath(store.getTool("anchor_point", "hit_path")) else {
        return
    }
    let anchorIdx: Int = {
        jsonInt(store.getTool("anchor_point", "hit_anchor_idx")) ?? 0
    }()
    guard case .path(let pe) = model.document.getElement(path) else { return }
    // Each arm is one undoable anchor-point edit: editDocument self-brackets
    // one undo step (joins the runEffects owner txn when open). Replaces the
    // legacy snapshot() + bare write.
    // The release point is in DOCUMENT space; the handle it places lives in
    // the path's LOCAL space. The mirrored handle `2a - h` commutes with any
    // affine map, so mapping the one point is exact.
    func pullHandles() {
        let (hx, hy) = documentPointToPathLocal(model.document, path, targetX, targetY)
        let newCmds = convertCornerToSmooth(pe.d, anchorIdx: anchorIdx, hx: hx, hy: hy)
        model.editDocument(model.document.replaceElement(
            path, with: .path(pathWithCommands(pe, newCmds, identity: .sameElement, rings: .preserved))))
    }
    // How far the pointer went, on the screen.
    let moved = hypot(targetX - originX, targetY - originY) * model.zoomLevel
    switch mode {
    case "pressed_smooth":
        // A click takes the handles away; a drag of more than 3 pixels of the
        // screen pulls new ones out, as from a corner.
        if moved > 3.0 { return pullHandles() }
        let newCmds = convertSmoothToCorner(pe.d, anchorIdx: anchorIdx)
        model.editDocument(model.document.replaceElement(
            path, with: .path(pathWithCommands(pe, newCmds, identity: .sameElement, rings: .preserved))))
    case "pressed_corner":
        if moved <= 1.0 { return }
        pullHandles()
    case "pressed_handle":
        let handleType = (store.getTool("anchor_point", "handle_type") as? String) ?? ""
        let dx = targetX - originX, dy = targetY - originY
        if max(abs(dx), abs(dy)) * model.zoomLevel <= 0.5 { return }
        // The drag is a DOCUMENT-space delta; the handle moves in the path's
        // LOCAL space (the mapping `Controller.movePathHandle` uses). The
        // threshold above is a distance on the screen.
        let (ldx, ldy) = documentDeltaToPathLocal(model.document, path, dx, dy)
        let newCmds = movePathHandleIndependent(
            pe.d, anchorIdx: anchorIdx,
            handleType: handleType, dx: ldx, dy: ldy)
        model.editDocument(model.document.replaceElement(
            path, with: .path(pathWithCommands(pe, newCmds, identity: .sameElement, rings: .preserved))))
    default: break
    }
}

/// Implementation of doc.path.probe_partial_hit.
private func pathProbePartialHit(
    model: Model, store: StateStore,
    x: Double, y: Double, radius: Double, shift: Bool
) {
    // 1. Handle hit on a selected Path.
    for es in model.document.selection {
        // A selected transformed element stands for the path it holds.
        let path = drawnPath(model.document, es.path)
        guard case .path(let pe) = model.document.getElement(path) else { continue }
        // A handle is compared where it is DRAWN, through the path's full
        // frame; `Controller.movePathHandle` maps the drag back through it.
        let frame = accumulatedTransform(model.document, path, includeOwn: true)
        func drawn(_ h: (Double, Double)?) -> (Double, Double)? {
            guard let h = h else { return nil }
            return frame.map { $0.applyPoint(h.0, h.1) } ?? h
        }
        let anchors = Element.path(pe).controlPointPositions
        for ai in anchors.indices {
            let (localIn, localOut) = pathHandlePositions(pe.d, anchorIdx: ai)
            let (hIn, hOut) = (drawn(localIn), drawn(localOut))
            func matches(_ h: (Double, Double)?) -> Bool {
                guard let h = h else { return false }
                return hypot(x - h.0, y - h.1) < radius
            }
            if matches(hIn) {
                setToolHandleAndAnchor(store, "partial_selection",
                                       handle: hIn!, anchor: drawnPoint(frame, anchors[ai]))
                store.setTool("partial_selection", "mode", "handle")
                store.setTool("partial_selection", "handle_anchor_idx", ai)
                store.setTool("partial_selection", "handle_type", "in")
                store.setTool("partial_selection", "handle_path", encodePath(path))
                return
            }
            if matches(hOut) {
                setToolHandleAndAnchor(store, "partial_selection",
                                       handle: hOut!, anchor: drawnPoint(frame, anchors[ai]))
                store.setTool("partial_selection", "mode", "handle")
                store.setTool("partial_selection", "handle_anchor_idx", ai)
                store.setTool("partial_selection", "handle_type", "out")
                store.setTool("partial_selection", "handle_path", encodePath(path))
                return
            }
        }
    }
    // 2. Control-point hit on any unlocked element (recurses into groups).
    if let (path, cpIdx, place) = findElementCpNear(
        model.document, x: x, y: y, radius: radius
    ) {
        // In an element selected WHOLE no point is chosen: a press on one takes
        // that one alone, so that a drag moves the corner and not the shape.
        let alreadySelected = model.document.selection.contains { es in
            guard es.path == path, case .partial = es.kind else { return false }
            return es.kind.contains(cpIdx)
        }
        if !alreadySelected || shift {
            // A selection is not an edit, so it opens no transaction. Until
            // 2026-12-18 this did, and a press that only picked a point left an
            // undo step and marked the document modified: commitTxn's rule that
            // drops an empty transaction compares the selection too. Twin of
            // Rust `path_probe_partial_hit`.
            if shift {
                var sel = Array(pointsReached(model.document, model.document.selection, met: [path]))
                if let pos = sel.firstIndex(where: { $0.path == path }) {
                    let elem = model.document.getElement(path)
                    let total = elem.controlPointCount
                    var cps = sel[pos].kind.toSorted(total: total).toArray()
                    if let p = cps.firstIndex(of: cpIdx) {
                        cps.remove(at: p)
                    } else {
                        cps.append(cpIdx)
                    }
                    sel[pos] = ElementSelection.partial(path, cps)
                } else {
                    sel.append(ElementSelection.partial(path, [cpIdx]))
                }
                Controller(model: model).setSelection(sel)
            } else {
                Controller(model: model).selectControlPoint(path: path, index: cpIdx)
            }
        }
        // Where the point lies, for what it catches on (SNAPPING.md); null when
        // Shift took it out, for then the others move.
        let chosen = model.document.selection.contains { $0.path == path && $0.kind.contains(cpIdx) }
        for (key, at) in [("point_x", place.0), ("point_y", place.1)] {
            store.setTool("partial_selection", key, chosen ? at : NSNull())
        }
        store.setTool("partial_selection", "mode", "moving_pending")
        return
    }
    store.setTool("partial_selection", "mode", "marquee")
}

/// Recurse through layer / group children looking for a control-point
/// hit on an unlocked, visible element.
private func findElementCpNear(
    _ doc: Document, x: Double, y: Double, radius: Double
) -> (ElementPath, Int, (Double, Double))? {
    let cpResolver = IdIndexResolver(index: rebuildIdIndex(doc))
    // `frame` maps the element's PARENT space to DOCUMENT space (`nil` is the
    // identity). A control point is compared where it is DRAWN, through the
    // parent frame and the element's own transform, which is where
    // `selectionHandleRects` draws its square. Twin of Rust `cp_recursive`.
    func compose(_ outer: Transform?, _ inner: Transform?) -> Transform? {
        guard let o = outer else { return inner }
        guard let i = inner else { return o }
        return o.multiply(i)
    }
    // A Transformed wrapper round a drawn shape has no points of its own: the
    // probe goes through it (`reachesIn`) to the shape, under the frame `W·M`
    // it gives its child. Twin of Rust `cp_recursive`.
    func recurse(_ elem: Element, _ path: ElementPath, _ frame: Transform?) -> (ElementPath, Int, (Double, Double))? {
        if elem.visibility == .invisible { return nil }
        if case .live(.transformed(let t)) = elem, reachesIn(t) {
            if t.child.isLocked { return nil }
            return recurse(t.child, path + [0], compose(frame, elem.childFrameTransform))
        }
        if let members = elem.members {
            let childFrame = compose(frame, elem.transform)
            for (i, child) in members.enumerated().reversed() {
                if child.isLocked { continue }
                if let r = recurse(child, path + [i], childFrame) { return r }
            }
            return nil
        }
        let full = compose(frame, elem.transform)
        // RESOLVED: the resolver-less form collapses a symbol instance's four
        // corners onto the document ORIGIN, so a click near (0,0) grabbed a
        // "handle" of an instance drawn somewhere else entirely.
        let cps = elem.controlPointPositions(resolvedBy: cpResolver)
        for (i, local) in cps.enumerated() {
            let pt = full.map { $0.applyPoint(local.0, local.1) } ?? local
            if hypot(x - pt.0, y - pt.1) < radius {
                return (path, i, pt)
            }
        }
        return nil
    }
    for (li, layer) in doc.layers.enumerated() {
        if layer.visibility == .invisible || layer.locked { continue }
        for (ci, child) in layer.children.enumerated().reversed() {
            if child.isLocked { continue }
            if child.visibility == .invisible { continue }
            if let r = recurse(child, [li, ci], layer.transform) { return r }
        }
    }
    return nil
}

/// Implementation of doc.move_path_handle.
private func pathMoveLatchedHandle(
    model: Model, store: StateStore, dx: Double, dy: Double
) {
    guard let path = decodePath(store.getTool("partial_selection", "handle_path")) else {
        return
    }
    let anchorIdx: Int = {
        jsonInt(store.getTool("partial_selection", "handle_anchor_idx")) ?? 0
    }()
    let handleType = (store.getTool("partial_selection", "handle_type") as? String) ?? ""
    Controller(model: model).movePathHandle(
        path, anchorIdx: anchorIdx, handleType: handleType, dx: dx, dy: dy)
}

/// Implementation of doc.paintbrush.edit_start. See
/// PAINTBRUSH_TOOL.md §Edit gesture — Target selection.
private func paintbrushEditStart(
    model: Model, store: StateStore,
    x: Double, y: Double, within: Double
) {
    let withinSq = within * within
    var best: (path: ElementPath, entryIdx: Int, dsq: Double)? = nil
    for es in model.document.selection {
        // A selected transformed element stands for the path it holds.
        let path = drawnPath(model.document, es.path)
        guard case .path(let pe) = model.document.getElement(path),
              !pe.locked, pe.d.count >= 2 else { continue }
        // Compared where the path is DRAWN (transform-correct path verbs
        // S4b): each flat point through the path's full frame; a singular
        // frame is skipped. Twin of Rust `path_paintbrush_edit_start`.
        let frame = accumulatedTransform(model.document, path, includeOwn: true)
        if let f = frame, f.inverse() == nil { continue }
        let pieces = flatPieces(pe.d) { p in frame.map { $0.applyPoint(p.0, p.1) } ?? p }
        // Counted over all the path's pieces.
        for (i, pt) in pieces.flatMap(\.points).enumerated() {
            let dx = pt.0 - x, dy = pt.1 - y
            let dsq = dx * dx + dy * dy
            if dsq > withinSq { continue }
            if let b = best, b.dsq <= dsq { continue }
            best = (path: path, entryIdx: i, dsq: dsq)
        }
    }
    if let b = best {
        store.setTool("paintbrush", "mode", "edit")
        store.setTool("paintbrush", "edit_target_path", encodePath(b.path))
        store.setTool("paintbrush", "edit_entry_idx", b.entryIdx)
    }
}

/// Implementation of doc.paintbrush.edit_commit. See
/// PAINTBRUSH_TOOL.md §Edit gesture — Splice.
private func paintbrushEditCommit(
    model: Model, store: StateStore,
    buffer: String, fitError: Double, within: Double
) {
    guard let targetPath = decodePath(store.getTool("paintbrush", "edit_target_path")) else {
        return
    }
    var entryIdx: Int = {
        jsonInt(store.getTool("paintbrush", "edit_entry_idx")) ?? -1
    }()
    guard entryIdx >= 0 else { return }
    let dragPoints = pointBuffersPoints(buffer)
    guard dragPoints.count >= 2 else { return }

    guard case .path(let targetPe) = model.document.getElement(targetPath),
          !targetPe.locked, targetPe.d.count >= 2 else { return }
    // The drag buffer is in DOCUMENT space, so the exit search and the fit run
    // there too (transform-correct path verbs S4b, fork F4): flat points and
    // the splice's start point go through the path's full frame, and the
    // fitted control points come back through its inverse. A singular frame
    // is skipped. Twin of Rust `path_paintbrush_edit_commit`.
    let frame = accumulatedTransform(model.document, targetPath, includeOwn: true)
    var inv: Transform? = nil
    if let f = frame {
        guard let i = f.inverse() else { return }
        inv = i
    }
    func place(_ p: (Double, Double)) -> (Double, Double) { frame.map { $0.applyPoint(p.0, p.1) } ?? p }
    func back(_ p: (Double, Double)) -> (Double, Double) { inv.map { $0.applyPoint(p.0, p.1) } ?? p }
    var pieces = flatPieces(targetPe.d, place: place)
    // The piece the press was on, and the press's place on it. The edit stays there: what
    // is beside it in the same path is another line.
    guard let k = pieces.firstIndex(where: { piece in
        if entryIdx < piece.points.count { return true }
        entryIdx -= piece.points.count
        return false
    }) else { return }
    let piece = pieces[k]

    let last = dragPoints.last!
    let withinSq = within * within
    var best: (idx: Int, dsq: Double)? = nil
    for (i, pt) in piece.points.enumerated() {
        let dx = pt.0 - last.0, dy = pt.1 - last.1
        let dsq = dx * dx + dy * dy
        if let b = best, b.dsq <= dsq { continue }
        best = (idx: i, dsq: dsq)
    }
    guard let b = best, b.dsq <= withinSq else { return }
    let exitIdx = b.idx

    let lo = min(entryIdx, exitIdx), hi = max(entryIdx, exitIdx)
    if piece.of[lo] == piece.of[hi] { return }

    // A closed piece has two ways round: the drag goes along one of them.
    let overStart = piece.runsOverStart(lo, hi, drawn: dragPoints)
    // Reverse drag if user dragged back-to-front so splice matches
    // the path's flow.
    let through = (exitIdx < entryIdx) != overStart ? dragPoints.reversed() : dragPoints
    pieces[k].cmds = overStart
        ? piece.refitOverStart(lo: lo, hi: hi, through: through, error: fitError, place: place, back: back)
        : piece.refit(from: lo, to: hi, through: through, error: fitError, place: place, back: back)
    let newCmds = pieces.flatMap(\.cmds)

    let newDoc = model.document.replaceElement(
        targetPath, with: .path(pathWithCommands(targetPe, newCmds, identity: .sameElement, rings: .preserved)))
    model.editDocument(newDoc)
}

/// Implementation of doc.path.smooth_at_cursor.
private func pathSmoothAtCursor(
    model: Model, x: Double, y: Double, radius: Double, fitError: Double
) {
    let radiusSq = radius * radius
    var newDoc = model.document
    var changed = false
    for es in model.document.selection {
        // A selected transformed element stands for what it holds.
        let path = drawnPath(model.document, es.path)
        guard case .path(let pe) = model.document.getElement(path),
              !pe.locked else { continue }
        // Hit and fit where the path is DRAWN (transform-correct path verbs
        // S4, fork F4): the flattened points are mapped through the path's
        // full frame, so the radius and `fitError` are document-space
        // tolerances, and the fitted control points are mapped back through
        // the inverse. `of` carries over (uniform flattening). A singular
        // frame is skipped; with no frame nothing is mapped. Twin of Rust
        // `path_smooth_at_cursor`.
        let frame = accumulatedTransform(model.document, path, includeOwn: true)
        var inv: Transform? = nil
        if let f = frame {
            guard let i = f.inverse() else { continue }
            inv = i
        }
        func place(_ p: (Double, Double)) -> (Double, Double) { frame.map { $0.applyPoint(p.0, p.1) } ?? p }
        func back(_ p: (Double, Double)) -> (Double, Double) { inv.map { $0.applyPoint(p.0, p.1) } ?? p }
        func under(_ p: (Double, Double)) -> Bool {
            let dx = p.0 - x, dy = p.1 - y
            return dx * dx + dy * dy <= radiusSq
        }
        // Each piece by itself (SMOOTH_TOOL.md § Algorithm): from its first
        // point under the cursor to its last, and only where that takes fewer
        // commands than there were. Mirrors Rust.
        var pieces = flatPieces(pe.d, place: place)
        var refitted = false
        for k in pieces.indices {
            let piece = pieces[k]
            guard let from = piece.points.firstIndex(where: under),
                  let to = piece.points.lastIndex(where: under) else { continue }
            let first = max(piece.of[from], 1), last = piece.of[to]
            // Every point of those commands, the ones outside the cursor too. None when only
            // the piece's first point is under it: `last` is before `first` then, which a
            // range would stop the app for.
            let through = zip(piece.points, piece.of).filter { $0.1 >= first && $0.1 <= last }.map(\.0)
            let cmds = piece.refit(
                from: from, to: to, through: through, error: fitError, place: place, back: back)
            if cmds.count < piece.cmds.count {
                pieces[k].cmds = cmds
                refitted = true
            }
        }
        guard refitted else { continue }
        let newCmds = pieces.flatMap(\.cmds)
        newDoc = newDoc.replaceElement(
            path, with: .path(pathWithCommands(pe, newCmds, identity: .sameElement, rings: .preserved)))
        changed = true
    }
    if changed {
        model.editDocument(newDoc)
    }
}

/// Build an Element from a `{ type, ...params }` spec. Supports rect
/// (incl. rx/ry), line, polygon (regular N-gon from first-edge spec),
/// and star (inscribed in an axis-aligned bounding box). Unknown types
/// return nil.
private func buildElement(
    _ spec: [String: Any], model: Model,
    store: StateStore, ctx: [String: Any]
) -> Element? {
    guard let type = spec["type"] as? String else { return nil }
    let hasFill = spec.keys.contains("fill")
    let hasStroke = spec.keys.contains("stroke")
    let fill = resolveFillField(spec["fill"], hasKey: hasFill,
                                 default: model.defaultFill,
                                 store: store, ctx: ctx)
    let stroke = resolveStrokeField(spec["stroke"], hasKey: hasStroke,
                                     default: model.defaultStroke,
                                     store: store, ctx: ctx)
    switch type {
    case "rect":
        let x = evalNumber(spec["x"], store: store, ctx: ctx)
        let y = evalNumber(spec["y"], store: store, ctx: ctx)
        let w = evalNumber(spec["width"], store: store, ctx: ctx)
        let h = evalNumber(spec["height"], store: store, ctx: ctx)
        let rx = evalNumber(spec["rx"], store: store, ctx: ctx)
        let ry = evalNumber(spec["ry"], store: store, ctx: ctx)
        return .rect(Rect(x: x, y: y, width: w, height: h,
                          rx: rx, ry: ry, fill: fill, stroke: stroke))
    case "line":
        let x1 = evalNumber(spec["x1"], store: store, ctx: ctx)
        let y1 = evalNumber(spec["y1"], store: store, ctx: ctx)
        let x2 = evalNumber(spec["x2"], store: store, ctx: ctx)
        let y2 = evalNumber(spec["y2"], store: store, ctx: ctx)
        return .line(Line(x1: x1, y1: y1, x2: x2, y2: y2, stroke: stroke))
    case "polygon":
        let x1 = evalNumber(spec["x1"], store: store, ctx: ctx)
        let y1 = evalNumber(spec["y1"], store: store, ctx: ctx)
        let x2 = evalNumber(spec["x2"], store: store, ctx: ctx)
        let y2 = evalNumber(spec["y2"], store: store, ctx: ctx)
        // saturatingInt mirrors Rust's `as usize` (risk R9).
        let sidesRaw = saturatingInt(evalNumber(spec["sides"], store: store, ctx: ctx))
        let sides = sidesRaw <= 0 ? 5 : sidesRaw
        let pts = regularPolygonPoints(x1, y1, x2, y2, sides)
        return .polygon(Polygon(points: pts, fill: fill, stroke: stroke))
    case "star":
        let x1 = evalNumber(spec["x1"], store: store, ctx: ctx)
        let y1 = evalNumber(spec["y1"], store: store, ctx: ctx)
        let x2 = evalNumber(spec["x2"], store: store, ctx: ctx)
        let y2 = evalNumber(spec["y2"], store: store, ctx: ctx)
        // saturatingInt mirrors Rust's `as usize` (risk R9).
        let raw = saturatingInt(evalNumber(spec["points"], store: store, ctx: ctx))
        let n = raw <= 0 ? 5 : raw
        let pts = starPoints(x1, y1, x2, y2, n)
        return .polygon(Polygon(points: pts, fill: fill, stroke: stroke))
    case "ellipse":
        let cx = evalNumber(spec["cx"], store: store, ctx: ctx)
        let cy = evalNumber(spec["cy"], store: store, ctx: ctx)
        let rx = evalNumber(spec["rx"], store: store, ctx: ctx)
        let ry = evalNumber(spec["ry"], store: store, ctx: ctx)
        return .ellipse(Ellipse(cx: cx, cy: cy, rx: rx, ry: ry,
                                 fill: fill, stroke: stroke))
    default:
        return nil
    }
}

/// Evaluate a Value-returning arg, handling nil / number-literal /
/// string-expression cases.
private func evalExprAsValue(
    _ arg: Any?, store: StateStore, ctx: [String: Any]
) -> Value {
    guard let arg = arg else { return .null }
    if let s = arg as? String {
        let evalCtx = store.evalContext(extra: ctx)
        return evaluate(s, context: evalCtx)
    }
    return Value.fromJson(arg)
}

/// Evaluate a number-returning arg with a default when the spec omits
/// the field (nil — NOT the same as the field being present with a
/// 0-valued expression).
private func evalNumberWithDefault(
    _ arg: Any?, default defVal: Double,
    store: StateStore, ctx: [String: Any]
) -> Double {
    guard arg != nil else { return defVal }
    let v = evalNumber(arg, store: store, ctx: ctx)
    return v == 0 ? defVal : v
}

// MARK: - Brush Options confirm helpers (row 417(b))

/// A Brush Options dialog number as Rust's `as_f64` reads it: any JSON
/// number (a Swift Int or Double included), never a Bool, which bridges to
/// an NSNumber too.
func brushDialogNumber(_ v: Any?) -> Double? {
    guard let n = v as? NSNumber, CFGetTypeID(n) != CFBooleanGetTypeID() else { return nil }
    return n.doubleValue
}

/// A Brush Options variation, assembled from the dialog's flat keys
/// `<p>_variation_mode`, `<p>_variation_min` and `<p>_variation_max` (row 412;
/// the brush_confirm corpus's `_doc`). An absent or null mode becomes `fixed`;
/// any other value is kept verbatim (`""` and `false` included: the corpus's
/// create_falsy_non_null_variation_kept). `min` and `max` are added only when
/// each is a number by ``brushDialogNumber(_:)`` (a Bool or a string is not;
/// zero is), stored as a Double. The stored object's shape is unchanged.
func brushDialogVariation(_ dialog: [String: Any], _ p: String) -> [String: Any] {
    let mode = dialog["\(p)_variation_mode"]
    var v: [String: Any] = ["mode": (mode == nil || mode is NSNull) ? "fixed" : mode!]
    if let lo = brushDialogNumber(dialog["\(p)_variation_min"]) { v["min"] = lo }
    if let hi = brushDialogNumber(dialog["\(p)_variation_max"]) { v["max"] = hi }
    return v
}

// MARK: - Blob Brush commit helpers + effects

/// Resolve the effective tip shape (size pt, angle deg, roundness
/// percent) at commit time per BLOB_BRUSH_TOOL.md §Runtime tip
/// resolution. When state.stroke_brush points to a Calligraphic
/// library brush, its size/angle/roundness drive the tip (with
/// state.stroke_brush_overrides layered on top). Otherwise the
/// dialog defaults state.blob_brush_* are used.
///
/// Variation modes other than `fixed` are evaluated as the base
/// value in Phase 1 (matches the Paintbrush Phase 1 decision for
/// pressure/tilt/bearing).
private func blobBrushEffectiveTip(
    store: StateStore, ctx: [String: Any]
) -> (Double, Double, Double) {
    func numOr(_ expr: String, _ def: Double) -> Double {
        if case .number(let n) = evalExprAsValue(expr, store: store, ctx: ctx) {
            return n
        }
        return def
    }
    let defaultSize = numOr("state.blob_brush_size", 10.0)
    let defaultAngle = numOr("state.blob_brush_angle", 0.0)
    let defaultRoundness = numOr("state.blob_brush_roundness", 100.0)

    let slugVal = evalExprAsValue("state.stroke_brush", store: store, ctx: ctx)
    let slug: String
    if case .string(let s) = slugVal, !s.isEmpty {
        slug = s
    } else {
        return (defaultSize, defaultAngle, defaultRoundness)
    }
    guard let slashIdx = slug.firstIndex(of: "/") else {
        return (defaultSize, defaultAngle, defaultRoundness)
    }
    let libId = String(slug[..<slashIdx])
    let brushSlug = String(slug[slug.index(after: slashIdx)...])
    guard let brushes = store.getDataPath("brush_libraries.\(libId).brushes") as? [[String: Any]],
          let brush = brushes.first(where: { ($0["slug"] as? String) == brushSlug }) else {
        return (defaultSize, defaultAngle, defaultRoundness)
    }
    guard (brush["type"] as? String) == "calligraphic" else {
        return (defaultSize, defaultAngle, defaultRoundness)
    }
    let size = jsonNumber(brush["size"]) ?? defaultSize
    let angle = jsonNumber(brush["angle"]) ?? defaultAngle
    let roundness = jsonNumber(brush["roundness"]) ?? defaultRoundness

    // Apply state.stroke_brush_overrides (compact JSON) if present.
    let overridesVal = evalExprAsValue("state.stroke_brush_overrides",
                                       store: store, ctx: ctx)
    guard case .string(let overridesRaw) = overridesVal,
          !overridesRaw.isEmpty,
          let data = overridesRaw.data(using: .utf8),
          let obj = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any]
    else {
        return (size, angle, roundness)
    }
    let sizeOut = jsonNumber(obj["size"]) ?? size
    let angleOut = jsonNumber(obj["angle"]) ?? angle
    let roundnessOut = jsonNumber(obj["roundness"]) ?? roundness
    return (sizeOut, angleOut, roundnessOut)
}

/// Generate a 16-segment polygon ring approximating an ellipse
/// centered at (cx, cy) with horizontal axis = size/2, vertical
/// axis = size × roundness/100 / 2, rotated by `angleDeg`.
private func blobBrushOvalRing(
    cx: Double, cy: Double,
    size: Double, angleDeg: Double, roundnessPct: Double
) -> BoolRing {
    let segments = 16
    let rx = size * 0.5
    let ry = size * (roundnessPct / 100.0) * 0.5
    let rad = angleDeg * (Double.pi / 180)
    let cs = cos(rad), sn = sin(rad)
    var out: BoolRing = []
    out.reserveCapacity(segments)
    for i in 0..<segments {
        let t = 2.0 * .pi * Double(i) / Double(segments)
        let lx = rx * cos(t)
        let ly = ry * sin(t)
        let x = cx + lx * cs - ly * sn
        let y = cy + lx * sn + ly * cs
        out.append((x, y))
    }
    return out
}

/// Arc-length resample a point sequence at uniform `spacing`
/// intervals, interpolating between input points so consecutive
/// output dabs are at most `spacing` apart regardless of input
/// density. Always keeps the first and last points.
private func blobBrushArcLengthSubsample(
    _ points: [(Double, Double)], spacing: Double
) -> [(Double, Double)] {
    if points.count < 2 || spacing <= 0 { return points }
    var out: [(Double, Double)] = [points[0]]
    var remaining = spacing
    for i in 0..<(points.count - 1) {
        let (ax, ay) = points[i]
        let (bx, by) = points[i + 1]
        let dx = bx - ax
        let dy = by - ay
        let segLen = (dx * dx + dy * dy).squareRoot()
        if segLen <= 0 { continue }
        var tAt = 0.0
        while tAt + remaining <= segLen {
            tAt += remaining
            let t = tAt / segLen
            out.append((ax + dx * t, ay + dy * t))
            remaining = spacing
        }
        remaining -= segLen - tAt
    }
    if let tail = points.last,
       let lastOut = out.last,
       (lastOut.0, lastOut.1) != tail {
        out.append(tail)
    }
    return out
}

/// Build the swept region from buffer points and tip params.
/// Subsamples the buffer at ½ × min tip dimension, places an oval
/// at each sample, and unites the ovals, neighbours first, so that a
/// long stroke does not read all of its area again at every oval.
func blobBrushSweepRegion(
    _ points: [(Double, Double)],
    tip: (Double, Double, Double)
) -> BoolPolygonSet {
    unionOfNeighbours(blobBrushSweepOvals(points, tip: tip), booleanUnion)
}

/// The ovals of `blobBrushSweepRegion`, in the order of the stroke.
func blobBrushSweepOvals(
    _ points: [(Double, Double)],
    tip: (Double, Double, Double)
) -> [BoolPolygonSet] {
    let (size, angle, roundness) = tip
    let minDim = min(size, size * roundness / 100.0)
    let spacing = max(minDim * 0.5, 0.5)
    let samples = blobBrushArcLengthSubsample(points, spacing: spacing)
    return samples.map { cx, cy in
        [blobBrushOvalRing(cx: cx, cy: cy,
                           size: size, angleDeg: angle, roundnessPct: roundness)]
    }
}

/// The drag a painted blob follows: `points` smoothed by the curve fitter, with
/// `error` as for the Paintbrush, and flattened again (BLOB_BRUSH_TOOL.md
/// §Fidelity). A drag of two places or fewer has nothing to smooth.
private func blobBrushSmoothed(
    _ points: [(Double, Double)], error: Double
) -> [(Double, Double)] {
    let steps = 20
    var places: [(Double, Double)] = []
    for p in points where places.last.map({ $0 != p }) ?? true { places.append(p) }
    if places.count < 3 || error <= 0 { return points }
    var out = [places[0]]
    for s in fitCurve(points: places, error: error) {
        for i in 1...steps {
            let t = Double(i) / Double(steps)
            let u = 1.0 - t
            let a = u * u * u, b = 3.0 * u * u * t, c = 3.0 * u * t * t, d = t * t * t
            out.append((a * s.p1x + b * s.c1x + c * s.c2x + d * s.p2x,
                        a * s.p1y + b * s.c1y + c * s.c2y + d * s.p2y))
        }
    }
    return out
}

/// Compare two Fill values for merge purposes per BLOB_BRUSH_TOOL.md
/// §Merge condition. Returns true iff both are solid colors with
/// matching sRGB hex and opacity, neither is nil.
private func blobBrushFillMatches(_ a: Fill?, _ b: Fill?) -> Bool {
    guard let fa = a, let fb = b else { return false }
    return fa.color.toHex().lowercased() == fb.color.toHex().lowercased()
        && abs(fa.opacity - fb.opacity) < 1e-9
}

/// Implementation of doc.blob_brush.commit_painting.
/// See BLOB_BRUSH_TOOL.md §Commit pipeline + §Multi-element merge.
///
/// MINTS AN ID in the N -> 1 merge arm (N >= 2 matches). A merge consumes
/// identified elements and produces one, so the result needs a fresh id — and
/// the initiator cannot carry it in an operation payload, because whether a
/// merge happens at all falls out of the geometry (the overlap test below).
/// The mint happens here, where the document is in hand for the collision
/// check; determinism across ports comes from seeding both ports' id source
/// identically (`setTestIdRng`). See OP_LOG.md §9 for what the 33-verb
/// unification owes this verb.
private func blobBrushCommitPainting(
    model: Model, store: StateStore, ctx: [String: Any],
    buffer: String,
    fidelityEpsilon: Double,
    mergeOnlyWithSelection: Bool,
    keepSelected: Bool
) {
    let points = pointBuffersPoints(buffer)
    if points.count < 2 { return }

    let tip = blobBrushEffectiveTip(store: store, ctx: ctx)
    let swept = blobBrushSweepRegion(blobBrushSmoothed(points, error: fidelityEpsilon), tip: tip)
    if swept.isEmpty || model.drawingRefused { return }

    // Resolve fill from state.fill_color.
    let fillVal = evalExprAsValue("state.fill_color", store: store, ctx: ctx)
    let fillColor: Color?
    switch fillVal {
    case .color(let c): fillColor = Color.fromHex(c)
    case .string(let s): fillColor = Color.fromHex(s)
    default: fillColor = nil
    }
    let newFill: Fill? = fillColor.map { Fill(color: $0) }

    // While a mask is edited the blob goes into it, as any drawn element, and
    // joins no blob of the drawing.
    if Controller(model: model).addToEditedMask(.path(Path(
        d: polygonSetToPath(swept), fill: newFill, stroke: nil,
        toolOrigin: "blob_brush", fillRule: FillRule(boolResultFillRule))), drawn: true) { return }

    // Find matching existing blob-brush elements in top-level layers'
    // children. Matching == toolOrigin == "blob_brush" + fill matches
    // newFill + (optional) selection-scoped.
    let doc = model.document
    let selectedPaths = Set(doc.selection.map { $0.path })
    var matches: [ElementPath] = []
    var unified = swept
    for (li, layer) in doc.layers.enumerated() {
        // No layer that is locked or not seen is painted into.
        if doc.effectiveLocked([li]) || doc.effectiveVisibility([li]) == .invisible { continue }
        for (ci, child) in layer.children.enumerated() {
            guard case .path(let pe) = child else { continue }
            guard pe.toolOrigin == "blob_brush" else { continue }
            guard blobBrushFillMatches(pe.fill, newFill) else { continue }
            let path: ElementPath = [li, ci]
            if mergeOnlyWithSelection && !selectedPaths.contains(path) {
                continue
            }
            // BOTH SIDES IN DOCUMENT SPACE (BLOB_BRUSH_TOOL.md §Transform).
            // `swept` came from the point buffer in document coordinates;
            // `pe.d` is in the element's own space, which its transform and its
            // layer's map to the document. Testing them against each other without the matrix
            // matches on where the artwork is STORED, not where it is DRAWN: a
            // scaled blob 300 units away used to union with a sweep that never
            // came near it.
            //
            // A SINGULAR matrix disqualifies the element rather than matching
            // it. Such an element collapses to a line or a point on screen, so
            // there is nothing to paint into, and the n == 1 arm below could
            // not write the result back into its space anyway — the inverse
            // that maps the unified doc-space region into local coordinates
            // does not exist. Skipping is the only answer that leaves the
            // document unchanged instead of guessing at one.
            //
            // NO FIXTURE SEPARATES THIS GUARD, matching Rust's note at the
            // twin site: `transformPolygonSet` maps a singular source onto a
            // zero-area figure and `booleanIntersect` reports empty for that,
            // so the loop `continue`s one line later anyway. The guard makes
            // the skip a stated RULE rather than a consequence of the boolean
            // layer's treatment of degenerate input.
            let existing: BoolPolygonSet
            if let t = accumulatedTransform(doc, path, includeOwn: true) {
                if t.inverse() == nil { continue }
                existing = transformPolygonSet(pathToPolygonSet(pe.d), t)
            } else {
                existing = pathToPolygonSet(pe.d)
            }
            // Cheap reject: skip if no spatial overlap.
            if booleanIntersect(unified, existing).isEmpty { continue }
            unified = booleanUnion(unified, existing)
            matches.append(path)
        }
    }

    // Insertion z = lowest matching (layer, child); default append to the
    // active layer, as every new element.
    let insertLayer: Int
    let insertIdx: Int?
    if matches.isEmpty {
        insertLayer = min(max(doc.selectedLayer, 0), max(doc.layers.count - 1, 0))
        insertIdx = nil
    } else {
        let lowest = matches[0]
        insertLayer = lowest[0]
        insertIdx = lowest[1]
    }

    // `unified` is in DOCUMENT space. Where it is written back depends on the
    // arm below: the n == 1 arm keeps the source element, hence the source's
    // `transform`, so its `d` must be expressed in the source's LOCAL space;
    // the n == 0 and n >= 2 arms build a transform-less element, whose local
    // space is its layer's. The emptiness guard reads the document-space set,
    // which is the one that decides whether anything was painted at all.
    if polygonSetToPath(unified).isEmpty { return }
    // THE CARDINALITY LAW (JYH, ratified 2026-07-26): "Identity survives a
    // one-to-one edit. It does not survive a change in cardinality." The arm
    // is chosen by the MATCH COUNT, and Rust's blob_brush_commit_painting
    // branches on the same predicate so the two cannot drift.
    let mergedSource: Path? = {
        guard matches.count == 1 else { return nil }
        guard case .path(let pe) = doc.getElement(matches[0]) else { return nil }
        return pe
    }()
    // Unreachable: matches[0] was collected from this same `doc` above. Rust
    // ABORTS the effect here rather than continuing (`_ => return`), so abort
    // too — otherwise a nil source would fall through to the n >= 2 arm and
    // COMMIT a fresh element, which is a different document than Rust produces
    // from the same input. Agreeing on unreachable paths costs one line and
    // stops a future refactor turning it into a silent divergence.
    if matches.count == 1 && mergedSource == nil { return }
    let newElem: Path
    if let src = mergedSource {
        // 1 -> 1: one existing path in, one out with a rewritten `d`. It is the
        // same object, so everything but `d` travels — pathWithCommands, never
        // a field list here (an earlier enumeration of this law omitted
        // `transform`, which RELOCATES the artwork).
        //
        // `fill` deliberately keeps the SOURCE's value rather than `newFill`:
        // the match loop above ran blobBrushFillMatches, so the source's fill
        // already equals the stroke's under that comparison (lowercased hex
        // plus opacity within 1e-9) — a MATCH criterion, NOT an equality
        // guarantee: `Color.toHex()` discards alpha and flattens the Color
        // case, so a translucent, a CMYK, or a near-rounding colour all
        // hex-compare equal. Keeping the source's fill follows from the
        // cardinality law (a surviving element keeps its own attributes), not
        // from the fills being identical. Consequence: painting into a
        // translucent or CMYK blob preserves its colour rather than
        // overwriting it with the tool's.
        //
        // The survivor keeps its `transform`, so its `d` is read through that
        // matrix — write the unified region back in the element's OWN space.
        // The nil arm of `inverse()` is not reachable (the match loop
        // `continue`d past every singular source), and is written as an abort
        // rather than a force-unwrap so that a future change to that loop
        // degrades into a no-op edit instead of a crash in the tool.
        let local: BoolPolygonSet
        if let t = accumulatedTransform(doc, matches[0], includeOwn: true) {
            guard let inv = t.inverse() else { return }
            local = transformPolygonSet(unified, inv)
        } else {
            local = unified
        }
        // `rings: .regenerated` — T1's RING TERM. `local` came out of
        // `booleanUnion` above, so the rings this arm writes are MACHINE-WOUND,
        // not the artist's, and `fillRule` is therefore a field this edit
        // SPEAKS TO. Carrying the source's rule here is OVER-preservation,
        // which the law forbids in the same breath as under-preservation.
        // Everything else still travels, because the arm is 1 -> 1.
        newElem = pathWithCommands(src, polygonSetToPath(local),
                                   identity: .sameElement, rings: .regenerated)
    } else {
        // 0 -> 1 (a brand-new blob) and N -> 1 with N >= 2 (a merge) both build
        // a fresh element carrying the tool's own attributes. For the merge
        // that is the law's verdict on identity: no source's id may travel
        // ("the largest source keeps the id" was explicitly rejected in both
        // directions), so the result wears a FRESH id, minted HERE through the
        // shared `mintUniqueIds` loop — the effect is where the document is in
        // hand for the collision check, and the initiator cannot know that a
        // merge is happening at all until the match loop above has run.
        //
        // The 0 -> 1 arm deliberately does NOT mint: a brand-new blob is a
        // creation, and no creation tool in this app mints an element id (a
        // drawn rect, ellipse or pen path all commit id-less). Giving one to
        // the blob brush alone would single it out; when creation-time ids
        // land, they land for every tool at once.
        //
        // This branch is `matches.count != 1`, so a non-empty `matches` here
        // is exactly the N >= 2 merge.
        var freshId: String? = nil
        // The tool's own defaults, matching `Path.init`'s and Rust's
        // `CommonProps::default()`. Overwritten below only where the sources
        // are UNANIMOUS.
        var opacity = 1.0
        var locked = false
        var visibility: Visibility = .preview
        var blendMode: BlendMode = .normal
        var mask: Mask? = nil
        var name: String? = nil
        if matches.count >= 2 {
            var existingIds = doc.elementIds
            guard let minted = mintUniqueIds(1, existing: &existingIds,
                                             mint: { generateElementId() })
            else { return }
            freshId = minted[0]

            // UNANIMITY CARRY (JYH, ratified 2026-07-26): if EVERY source
            // agrees on a non-paint attribute, the merged element carries it;
            // if they disagree, the default above stands. No winner is ever
            // picked — "the largest source keeps it" was rejected in both
            // directions. The rationale is the Theseus principle: an edit
            // preserves what it does not speak to, and painting a stroke says
            // nothing about opacity, so merging two 50%-opaque blobs must not
            // yield a fully opaque one.
            //
            // `transform` is EXCLUDED regardless of agreement. The reason has
            // changed and the exclusion has not: it was excluded because the
            // merge matched RAW geometry against a DOCUMENT-space sweep, so
            // carrying a matrix would have compounded that. That blindness is
            // now fixed — `unified` is document-space and this arm's element
            // is transform-less, which is CONSISTENT on its own terms. So the
            // exclusion is no longer forced by a bug; whether a unanimous
            // transform should now carry (and `d` be expressed in its space)
            // is JYH's to rule. Until then this stays as ruled.
            // `toolOrigin` is set by the tool
            // below, `id` is minted fresh, and the paint attributes are what
            // the stroke DOES speak to — so these five compositing fields are
            // the whole list. Rust's twin carries the same five.
            let sources: [Path] = matches.compactMap {
                if case .path(let pe) = doc.getElement($0) { return pe }
                return nil
            }
            func unanimous<T: Equatable>(_ get: (Path) -> T) -> T? {
                guard let first = sources.first.map(get) else { return nil }
                return sources.allSatisfy { get($0) == first } ? first : nil
            }
            if let v = unanimous({ $0.opacity }) { opacity = v }
            if let v = unanimous({ $0.blendMode }) { blendMode = v }
            if let v = unanimous({ $0.visibility }) { visibility = v }
            if let v = unanimous({ $0.locked }) { locked = v }
            if let v = unanimous({ $0.mask }) { mask = v }

            // `name` — ASSERTING-SOURCES (JYH, ratified 2026-07-27;
            // EDIT_SEMANTICS_FREEZE.md §3.3). For `name` ONLY, unanimity
            // ranges over the sources that ASSERT one: silence is not a
            // competing claim, so "hull" + unnamed yields "hull". Two
            // DIFFERENT assertions are T2 shape 2 — a value across disagreeing
            // sources — and take the documented default (no name) per T3; no
            // winner is elected by z-order, area or document position.
            //
            // Why not strict unanimity: no drawing tool writes `name`, so the
            // commonest real case is one named source among unnamed
            // neighbours. Strict unanimity would delete the artist's word
            // exactly there, and the id is already dying at this arm — the
            // product would be left with no handle of any kind. Rust's twin
            // carries the identical rule.
            let asserted = sources.compactMap { $0.name }
            if let first = asserted.first,
               asserted.allSatisfy({ $0 == first }) {
                name = first
            }
        }
        // `transform` is left nil on this arm — for n == 0 because a fresh
        // blob has no matrix, for n >= 2 because the unanimity carry excludes
        // `transform`. So the element's local space is its layer's, and the
        // document-space union is written into that (`inserted`, below).
        newElem = Path(
            d: polygonSetToPath(unified),
            fill: newFill, stroke: nil,
            widthPoints: [],
            opacity: opacity,
            locked: locked,
            visibility: visibility,
            blendMode: blendMode,
            mask: mask,
            toolOrigin: "blob_brush",
            name: name,
            id: freshId,
            // T1's RING TERM, as on the 1 -> 1 arm above: `unified` is a
            // machine-wound polygon set (the swept dabs on the 0 -> 1 arm, the
            // union with the sources on the N -> 1 arm), so the
            // generated-rings constant is stamped. This used to be a literal
            // `.nonzero` — "parity, not preference", as the comment here
            // conceded — which fills exactly the holes `booleanUnion` can wind.
            fillRule: FillRule(boolResultFillRule)
        )
    }

    // 1 -> 1 replaces in place so no path shifts and selection/focus survive.
    if matches.count == 1 {
        var newDoc = doc.replaceElement(matches[0], with: .path(newElem))
        if keepSelected { newDoc = newDoc.replacing(selection: [ElementSelection.all(matches[0])]) }
        model.editDocument(newDoc)
        return
    }

    let inserted = doc.drawn(.path(newElem), intoLayer: insertLayer)
    // Build new document: remove matches in reverse (so earlier
    // indices stay valid), then insert the unified element.
    var newDoc = doc
    let deletedRev = Array(matches.sorted(by: { $0.lexicographicallyPrecedes($1) }).reversed())
    for path in deletedRev {
        newDoc = newDoc.deleteElement(path)
    }
    let remap: PathRemap
    let insertPath: ElementPath
    if let idx = insertIdx {
        insertPath = [insertLayer, idx]
        // Lowest matching (layer, child). The post-delete layer may
        // be shorter, but the lowest match's child index is still a
        // valid insertion point at (insertLayer, idx).
        newDoc = blobBrushInsertAt(newDoc, layerIdx: insertLayer,
                                   childIdx: idx, element: inserted)
        remap = .sequence([
            .deleteMany(deletedPaths: deletedRev),
            .insert(parent: [insertLayer], index: idx),
        ])
    } else {
        // No matches — append as a top-level child of layer 0.
        let children = newDoc.layers[insertLayer].children
        insertPath = [insertLayer, children.count]
        newDoc = blobBrushInsertAt(
            newDoc, layerIdx: insertLayer,
            childIdx: children.count, element: inserted)
        remap = .insert(parent: [insertLayer], index: children.count)
    }
    var (remapped, _) = remapSelectionAndLayer(doc, newDoc, remap)
    if keepSelected { remapped = remapped.replacing(selection: [ElementSelection.all(insertPath)]) }
    model.editDocument(remapped, remap: remap)
}

/// Implementation of doc.blob_brush.commit_erasing.
/// See BLOB_BRUSH_TOOL.md §Erase gesture → Commit.
private func blobBrushCommitErasing(
    model: Model, store: StateStore, ctx: [String: Any],
    buffer: String
) {
    let points = pointBuffersPoints(buffer)
    if points.count < 2 { return }

    let tip = blobBrushEffectiveTip(store: store, ctx: ctx)
    let swept = blobBrushSweepRegion(points, tip: tip)
    if swept.isEmpty { return }

    let doc = model.document
    // While a mask is edited the eraser is at work in it, as the brush is, and
    // no blob of the drawing is touched. A mask that is no container takes no
    // drawing, so there it erases in the drawing too.
    if case .mask(let at) = model.editingTarget, let masked = doc.tryGetElement(at), let mask = masked.mask,
       takesChildren(mask.subtreeElement) {
        var sweptThere = swept
        if let frame = model.seenMaskFrame(at) {
            guard let inv = frame.inverse() else { return }
            sweptThere = transformPolygonSet(swept, inv)
        }
        let inside = Document(layers: [Layer(children: [mask.subtreeElement])], selectedLayer: 0, selection: [])
        let left = blobsWithout(inside, sweptThere).0.layers[0].children[0]
        if left != mask.subtreeElement {
            model.editDocument(doc.replaceElement(at, with: withMask(masked, mask: mask.withSubtree(left))))
        }
        return
    }

    let (newDoc, deleted) = blobsWithout(doc, swept)
    if !deleted.isEmpty {
        let remap = PathRemap.deleteMany(deletedPaths: deleted)
        let (remapped, _) = remapSelectionAndLayer(doc, newDoc, remap)
        model.editDocument(remapped, remap: remap)
    } else {
        model.editDocument(newDoc)
    }
}

private func takesChildren(_ element: Element) -> Bool {
    switch element {
    case .group, .layer: return true
    default: return false
    }
}

/// `doc` with the area `swept` of the page taken out of its blobs, and the
/// paths of those of which nothing is left, the last first.
private func blobsWithout(_ doc: Document, _ swept: BoolPolygonSet) -> (Document, [ElementPath]) {
    var newDoc = doc
    var deleted: [ElementPath] = []
    // Iterate in reverse so deletions don't invalidate earlier indices. Blobs
    // in groups are reached too, at any depth.
    func blobs(_ children: [Element], _ at: ElementPath) -> [(ElementPath, Path)] {
        children.enumerated().flatMap { i, child -> [(ElementPath, Path)] in
            switch child {
            case .path(let pe) where pe.toolOrigin == "blob_brush": return [(at + [i], pe)]
            case .group(let g): return blobs(g.children, at + [i])
            case .layer(let l): return blobs(l.children, at + [i])
            default: return []
            }
        }
    }
    let found = doc.layers.enumerated().flatMap { blobs($1.children, [$0]) }
    for (path, pe) in found.reversed() {
        // The sweep is on the PAGE, `d` in the element's own space: the
        // sweep is taken into that space, so it erases the ink where it is
        // seen, and the outline it does not touch keeps its numbers. A
        // frame with no inverse draws nothing there is to erase.
        var swept = swept
        if let t = accumulatedTransform(doc, path, includeOwn: true) {
            guard let inv = t.inverse() else { continue }
            swept = transformPolygonSet(swept, inv)
        }
        let existing = pathToPolygonSet(pe.d)
        if booleanIntersect(existing, swept).isEmpty { continue }
        let remainder = booleanSubtract(existing, swept)
        let newD = polygonSetToPath(remainder)
        if newD.isEmpty {
            newDoc = newDoc.deleteElement(path)
            deleted.append(path)
        } else {
            // A surviving remainder is 1 -> 1, so everything but the
            // geometry travels — routed through `pathWithCommands` rather
            // than a second hand-written field list, which is how this
            // site used to be spelled and is exactly the omission
            // pathology §3.1 exists to stop.
            //
            // `rings: .regenerated` — T1's RING TERM, and this is the arm
            // where the failure mode bites hardest: `booleanSubtract` can
            // punch a HOLE ring into the source, and a carried `.nonzero`
            // declaration over machine-wound rings fills exactly that hole
            // back in — the artist erases a doughnut and sees a disc.
            let newPe = pathWithCommands(pe, newD,
                                         identity: .sameElement,
                                         rings: .regenerated)
            newDoc = newDoc.replaceElement(path, with: .path(newPe))
        }
    }
    return (newDoc, deleted)
}

/// Insert `element` at `doc.layers[layerIdx].children[childIdx]`,
/// shifting later children down. Used by blob_brush commit_painting
/// where Controller.addElement would always append + re-select.
private func blobBrushInsertAt(
    _ doc: Document, layerIdx: Int, childIdx: Int, element: Element
) -> Document {
    var layers = doc.layers
    guard layerIdx < layers.count else { return doc }
    let layer = layers[layerIdx]
    var children = layer.children
    let clamped = max(0, min(childIdx, children.count))
    children.insert(element, at: clamped)
    // THE BYSTANDER CLAUSE (EDIT_SEMANTICS_FREEZE.md T4): an edit preserves
    // every element it does not name, INCLUDING the containers it rebuilds to
    // reach its target. This line used to be an inline
    // `Layer(name:children:opacity:transform:)` — one of the 41 literals §3.5
    // enumerates — which forwarded four fields and destroyed the layer's `id`,
    // `mask`, `blendMode`, `visibility`, `isolatedBlending` and
    // `knockoutGroup` on EVERY blob commit. `Layer.withChildren` is the
    // whole-struct copy that cannot drop one. Found red by the corpus, not by
    // reading: `blob_paint_beside_everything_creates_without_minting` reported
    // `id_survival VIOLATED: ["lyr_blob"]` in the Swift lane while Rust's twin
    // held.
    layers[layerIdx] = layer.withChildren(children)
    // The document is a container too, and this rebuild reaches through it. The
    // hand list that stood here forwarded all eight fields CORRECTLY — and that
    // is the pathology, not the cure: a hand list is right until someone adds a
    // ninth field. `Document.replacing` (Document.swift) is the port's
    // preserving whole-document copy; there is no reason for a second body.
    return doc.replacing(layers: layers)
}

// MARK: - Arg helpers

/// Evaluate a dx/dy/x1/... argument that may be a number literal, a
/// numeric string expression, or a JSON number. Missing → 0.
// ──────────────────────────────────────────────────────────────────
// Transform tools (Scale / Rotate / Shear) apply effects.
// See SCALE_TOOL.md / ROTATE_TOOL.md / SHEAR_TOOL.md §Apply behavior.
// ──────────────────────────────────────────────────────────────────

/// The point a transform-tool apply names, if any: `about_x` / `about_y` where
/// the caller gives them (the options dialog, which gives null when no point
/// was clicked for it), else the tool's own `state.transform_reference_point`.
/// Rust `named_reference_point`.
private func namedReferencePoint(
    _ args: [String: Any], store: StateStore, ctx: [String: Any]
) -> (Double, Double)? {
    let evalCtx = store.evalContext(extra: ctx)
    if args["about_x"] != nil {
        let number = { (key: String) -> Double? in
            guard let expr = args[key] as? String,
                  case .number(let n) = evaluate(expr, context: evalCtx) else { return nil }
            return n
        }
        guard let x = number("about_x"), let y = number("about_y") else { return nil }
        return (x, y)
    }
    guard case .list(let items) = evaluate("state.transform_reference_point", context: evalCtx),
          items.count >= 2, let x = jsonNumber(items[0].value), let y = jsonNumber(items[1].value)
    else { return nil }
    return (x, y)
}

/// The named point, or the middle of what the page shows selected, the box the
/// Properties panel reads. (0, 0) when nothing selected resolves.
private func referencePoint(_ model: Model, _ named: (Double, Double)?) -> (Double, Double) {
    if let named { return named }
    let bb = selectionEvaluatedBounds(model.document)
    return (bb.x + bb.width / 2, bb.y + bb.height / 2)
}

/// Convert drag inputs (press, cursor, ref) to scale factors per
/// SCALE_TOOL.md §Gestures: sx = (cx-rx)/(px-rx), sy = (cy-ry)/(py-ry).
/// Shift forces signed geometric mean onto both axes.
/// Internal (not `private`) so `ScaleWrapCorpusTests` can read the shared corpus directly.
func dragToScaleFactors(
    px: Double, py: Double, cx: Double, cy: Double,
    rx: Double, ry: Double, shift: Bool
) -> (Double, Double) {
    let denomX = px - rx
    let denomY = py - ry
    let sx = abs(denomX) < 1e-9 ? 1.0 : (cx - rx) / denomX
    let sy = abs(denomY) < 1e-9 ? 1.0 : (cy - ry) / denomY
    if shift {
        let prod = sx * sy
        let sign: Double = prod >= 0 ? 1.0 : -1.0
        let s = sign * sqrt(abs(prod))
        return (s, s)
    }
    return (sx, sy)
}

/// Convert drag inputs to a rotation angle (degrees) per
/// ROTATE_TOOL.md §Gestures. Shift snaps to nearest 45 deg.
func dragToRotateAngle(
    px: Double, py: Double, cx: Double, cy: Double,
    rx: Double, ry: Double, shift: Bool
) -> Double {
    // `atan2` in the y-down document grows CLOCKWISE on screen, and the angle
    // is counter-clockwise (``TransformApply/rotateMatrix(thetaDeg:rx:ry:)``),
    // so the swept angle is press minus cursor: the selection still follows
    // the cursor.
    let thetaPress  = atan2(py - ry, px - rx)
    let thetaCursor = atan2(cy - ry, cx - rx)
    var thetaDeg = (thetaPress - thetaCursor) * (180 / Double.pi)
    if shift { thetaDeg = (thetaDeg / 45.0).rounded() * 45.0 }
    return thetaDeg
}

/// Convert drag inputs to (angle_deg, axis, axis_angle_deg) per
/// SHEAR_TOOL.md §Gestures.
func dragToShearParams(
    px: Double, py: Double, cx: Double, cy: Double,
    rx: Double, ry: Double, shift: Bool
) -> (Double, String, Double) {
    // What lies level with the reference point does not slide at all, so a
    // press there can lead nothing. The nearer to it, the steeper: no steeper
    // than the options dialog takes.
    func angle(_ slid: Double, _ arm: Double) -> Double {
        if abs(arm) < 1e-9 { return 0 }
        return min(max(atan(-slid / arm) * (180 / Double.pi), -89.9), 89.9)
    }
    let dx = cx - px, dy = cy - py
    let ax = px - rx, ay = py - ry
    if shift {
        // Along the axis nearer to the motion. The sign of (press - ref) stays,
        // so the pressed point follows the cursor on both sides of it.
        return abs(dx) >= abs(dy)
            ? (angle(dx, ay), "horizontal", 0)
            : (angle(dy, ax), "vertical", 0)
    }
    // Along the line from ref to press; across it (rotated +90°) is (-y, x).
    let len = sqrt(ax * ax + ay * ay)
    let unit = max(len, 1e-9)
    let slid = dx * (-ay / unit) + dy * (ax / unit)
    return (angle(slid, len), "custom", atan2(-ay, ax) * (180 / Double.pi))
}

/// Resolve state.scale_strokes (default true) and state.scale_corners
/// (default false) against the live eval context. Mirrors Rust
/// `resolve_scale_flags`.
private func resolveScaleFlags(store: StateStore, ctx: [String: Any]) -> (Bool, Bool) {
    let evalCtx = store.evalContext(extra: ctx)
    let scaleStrokes: Bool = {
        if case .bool(let b) = evaluate("state.scale_strokes", context: evalCtx) { return b }
        return true
    }()
    let scaleCorners: Bool = {
        if case .bool(let b) = evaluate("state.scale_corners", context: evalCtx) { return b }
        return false
    }()
    return (scaleStrokes, scaleCorners)
}

/// Scale apply — JOURNALED (CONFIRM) path (OP_LOG.md §9 Phase P7). Resolves every
/// param to a LITERAL (factors, reference point, scale_strokes/scale_corners) and
/// routes through `opApply` so the matrix is recorded as a `scale_transform` op
/// (a BRACKETED edit). For copy=true it FIRST journals a `copy_selection` op
/// (two ops in one transaction). The shared `applyScale` (OpApply.swift) makes
/// the live mutation byte-identical to replay. Mirrors Rust `scale_apply_journaled`.
private func scaleApplyJournaled(
    model: Model, named: (Double, Double)?,
    sx: Double, sy: Double, copy: Bool, flags: (Bool, Bool), wrap: Bool
) {
    if abs(sx - 1.0) < 1e-9 && abs(sy - 1.0) < 1e-9 { return }
    let controller = Controller(model: model)
    if copy {
        opApply(model, controller, ["op": "copy_selection", "dx": 0.0, "dy": 0.0])
    }
    // Resolve the reference point + flags AFTER the copy (matching the preview
    // path, which resolves the ref point post-copy against the duplicates).
    let (rx, ry) = referencePoint(model, named)
    let (scaleStrokes, scaleCorners) = flags
    var op: [String: Any] = [
        "op": "scale_transform", "sx": sx, "sy": sy, "rx": rx, "ry": ry,
        "scale_strokes": scaleStrokes, "scale_corners": scaleCorners,
    ]
    // Recorded only when set, as Rust does.
    if wrap { op["wrap"] = true }
    opApply(model, controller, op)
}

/// Rotate apply — JOURNALED (CONFIRM) path. Resolves angle + reference point to
/// literals and routes through `opApply` (`rotate_transform`). copy=true journals
/// `copy_selection` first. Mirrors Rust `rotate_apply_journaled`.
private func rotateApplyJournaled(
    model: Model, named: (Double, Double)?,
    thetaDeg: Double, copy: Bool
) {
    if abs(thetaDeg) < 1e-9 { return }
    let controller = Controller(model: model)
    if copy {
        opApply(model, controller, ["op": "copy_selection", "dx": 0.0, "dy": 0.0])
    }
    let (rx, ry) = referencePoint(model, named)
    opApply(model, controller, [
        "op": "rotate_transform", "angle": thetaDeg, "rx": rx, "ry": ry,
    ])
}

/// Shear apply — JOURNALED (CONFIRM) path. Resolves angle/axis/axis_angle +
/// reference point to literals and routes through `opApply` (`shear_transform`).
/// copy=true journals `copy_selection` first. Mirrors Rust `shear_apply_journaled`.
private func shearApplyJournaled(
    model: Model, named: (Double, Double)?,
    angleDeg: Double, axis: String, axisAngleDeg: Double, copy: Bool
) {
    if abs(angleDeg) < 1e-9 { return }
    let controller = Controller(model: model)
    if copy {
        opApply(model, controller, ["op": "copy_selection", "dx": 0.0, "dy": 0.0])
    }
    let (rx, ry) = referencePoint(model, named)
    opApply(model, controller, [
        "op": "shear_transform", "angle": angleDeg, "axis": axis,
        "axis_angle": axisAngleDeg, "rx": rx, "ry": ry,
    ])
}

/// Scale apply implementation. Pre-multiplies each selected
/// element's existing transform with the scale matrix. Honors
/// state.scale_strokes (geometric mean of |sx|, |sy|) and
/// state.scale_corners (rounded_rect rx/ry, axis-independent).
/// When copy is true, duplicates the selection first then applies
/// the matrix to the duplicates.
private func scaleApply(
    model: Model, named: (Double, Double)?,
    sx: Double, sy: Double, copy: Bool, flags: (Bool, Bool), wrap: Bool
) {
    if abs(sx - 1.0) < 1e-9 && abs(sy - 1.0) < 1e-9 { return }
    if copy { Controller(model: model).copySelection(dx: 0, dy: 0) }
    let (rx, ry) = referencePoint(model, named)
    let matrix = TransformApply.scaleMatrix(sx: sx, sy: sy, rx: rx, ry: ry)

    // The SHARED compose, as the confirm path and Rust's preview use, so the
    // preview draws what OK will commit (2026-10-16).
    let (scaleStrokes, scaleCorners) = flags
    let paths = model.document.selection.map { $0.path }
    let corners = cornerCompensation(sx: sx, sy: sy, scaleCorners: scaleCorners)
    let newDoc = wrap
        ? wrapScaleOverPaths(model.document, paths, matrix, scaleStrokes: scaleStrokes, corners: corners)
        : composeMatrixOverPaths(
            model.document, paths, matrix,
            strokeFactor: strokeCompensation(sx: sx, sy: sy, scaleStrokes: scaleStrokes),
            corners: corners)
    // PREVIEW (out-of-band) write: non-undoable; the copySelection above
    // self-brackets its own undo step. Mirrors Rust scale/rotate/shear_apply.
    model.setDocumentUnbracketed(newDoc, intent: .previewReapply)
}

/// Rotate apply. Rigid transform — no stroke / corner options.
private func rotateApply(
    model: Model, named: (Double, Double)?,
    thetaDeg: Double, copy: Bool
) {
    if abs(thetaDeg) < 1e-9 { return }
    if copy { Controller(model: model).copySelection(dx: 0, dy: 0) }
    let (rx, ry) = referencePoint(model, named)
    let matrix = TransformApply.rotateMatrix(thetaDeg: thetaDeg, rx: rx, ry: ry)

    var newDoc = model.document
    for es in newDoc.selection {
        guard pathIsValid(newDoc, es.path) else { continue }
        let elem = newDoc.getElement(es.path)
        let newElem = elem.withTransformPremultiplied(matrix)
        newDoc = newDoc.replaceElement(es.path, with: newElem)
    }
    // PREVIEW (out-of-band) write: non-undoable; the copySelection above
    // self-brackets its own undo step. Mirrors Rust scale/rotate/shear_apply.
    model.setDocumentUnbracketed(newDoc, intent: .previewReapply)
}

/// Shear apply. Pure shear has determinant 1 — strokes preserved
/// naturally; no stroke / corner options.
private func shearApply(
    model: Model, named: (Double, Double)?,
    angleDeg: Double, axis: String, axisAngleDeg: Double, copy: Bool
) {
    if abs(angleDeg) < 1e-9 { return }
    if copy { Controller(model: model).copySelection(dx: 0, dy: 0) }
    let (rx, ry) = referencePoint(model, named)
    let matrix = TransformApply.shearMatrix(
        angleDeg: angleDeg, axis: axis,
        axisAngleDeg: axisAngleDeg, rx: rx, ry: ry)

    var newDoc = model.document
    for es in newDoc.selection {
        guard pathIsValid(newDoc, es.path) else { continue }
        let elem = newDoc.getElement(es.path)
        let newElem = elem.withTransformPremultiplied(matrix)
        newDoc = newDoc.replaceElement(es.path, with: newElem)
    }
    // PREVIEW (out-of-band) write: non-undoable; the copySelection above
    // self-brackets its own undo step. Mirrors Rust scale/rotate/shear_apply.
    model.setDocumentUnbracketed(newDoc, intent: .previewReapply)
}

private func evalNumber(_ arg: Any?, store: StateStore, ctx: [String: Any]) -> Double {
    if arg == nil { return 0 }
    if let n = jsonNumber(arg) { return n }
    if let s = arg as? String {
        let evalCtx = store.evalContext(extra: ctx)
        let v = evaluate(s, context: evalCtx)
        if case .number(let n) = v { return n }
    }
    return 0
}

/// Read a numeric viewport preference from workspace.json. Returns
/// the provided default if the workspace can't be loaded or the
/// field isn't a number. Used by doc.zoom.* effects that need
/// min_zoom / max_zoom / scrubby_zoom_gain from
/// preferences.viewport.* — mirrors read_pref_number in
/// jas_dioxus/src/interpreter/effects.rs.
internal func readPrefNumber(_ key: String, default defaultValue: Double) -> Double {
    if let overridden = ViewportPrefOverride.values[key] { return overridden }
    if let prefs = Preferences.current(),
       let viewport = prefs["viewport"] as? [String: Any],
       let n = jsonNumber(viewport[key]) {
        return n
    }
    return defaultValue
}

/// TEST-ONLY seam: move a `preferences.viewport.*` value and watch the
/// behaviour follow.
///
/// WHY IT EXISTS. `preferences.viewport.*` today holds exactly the numbers the
/// code used to hardcode (zoom_step 1.2, min / max zoom 0.1 / 64.0,
/// fit_padding_px 20). So a test asserting "the fit used padding 20" cannot
/// tell a route that READS the preference from one that repeats the literal —
/// they agree by coincidence, which is the whole failure class the 2026-07-27
/// zoom wave was chasing. The tie only breaks by MOVING the preference. The
/// bundle is a `static let` parse cached for the process lifetime, so a test
/// cannot edit it; this stands in for that edit.
///
/// A task local, not a global: `swift-testing` runs tests concurrently, and a
/// task local is scoped to the task that binds it, so one test's override is
/// invisible to every other. `withValue` restores on exit, including when the
/// body throws. Empty in production — one dictionary lookup on a value that is
/// always `[:]`. Mirrors Rust's `#[cfg(test)]` `ViewportPrefOverride`.
public enum ViewportPrefOverride {
    @TaskLocal public static var values: [String: Double] = [:]
}

/// Read a numeric tool.zoom.<key> from the tool's store. Used by
/// doc.zoom.scrubby to recover the zoom + offset snapshot taken at
/// mousedown. An event's own scope holds no `tool`: read from there, every
/// drag began at 100 % and the origin. Rust's `read_tool_zoom_state`.
internal func readToolZoomState(_ store: StateStore, _ key: String, default defaultValue: Double) -> Double {
    jsonNumber(store.getTool("zoom", key)) ?? defaultValue
}

/// Compute fit-to-viewport zoom + pan that places the document
/// rectangle (x, y, w, h) inside the viewport with `padding`
/// screen-space pixels of breathing room. Letterbox aspect-ratio
/// resolution; centered. No-op when inputs are degenerate.
internal func fitRectIntoViewport(model: Model, x: Double, y: Double,
                                  w: Double, h: Double, padding: Double) {
    if w <= 0 || h <= 0 { return }
    fitBoxIntoViewport(model: model, x: x, y: y, w: w, h: h, padding: padding)
}

/// `fitRectIntoViewport` for a box that may be flat: one without a width or
/// without a height is fitted by the other, and a point comes to the middle at
/// the zoom there is.
private func fitBoxIntoViewport(model: Model, x: Double, y: Double,
                                w: Double, h: Double, padding: Double) {
    let vw = model.viewportW
    let vh = model.viewportH
    if vw <= 0 || vh <= 0 { return }
    let availW = vw - 2.0 * padding
    let availH = vh - 2.0 * padding
    if availW <= 0 || availH <= 0 { return }
    let minZoom = readPrefNumber("min_zoom", default: 0.1)
    let maxZoom = readPrefNumber("max_zoom", default: 64.0)
    let fit = min(w > 0 ? availW / w : .infinity, h > 0 ? availH / h : .infinity)
    let z = fit.isFinite ? min(max(fit, minZoom), maxZoom) : model.zoomLevel
    let rectCx = x + w / 2.0
    let rectCy = y + h / 2.0
    model.zoomLevel = z
    model.viewOffsetX = vw / 2.0 - rectCx * z
    model.viewOffsetY = vh / 2.0 - rectCy * z
}

/// Document bounding box — what `Fit in Window` frames. The law (resolved
/// instances; whatever occupies nothing contributes nothing) is
/// `Document.bounds`, the same box the SVG writer's `viewBox` uses, as in
/// Rust's `Document::bounds`. One law in one place: this only relabels it.
internal func documentBounds(_ doc: Document) -> (x: Double, y: Double, w: Double, h: Double) {
    let b = doc.bounds
    return (Double(b.x), Double(b.y), Double(b.width), Double(b.height))
}

private func evalBool(_ arg: Any?, store: StateStore, ctx: [String: Any]) -> Bool {
    if arg == nil { return false }
    if let b = jsonBool(arg) { return b }
    if let s = arg as? String {
        let evalCtx = store.evalContext(extra: ctx)
        let v = evaluate(s, context: evalCtx)
        if case .bool(let b) = v { return b }
    }
    return false
}

/// Extract a rect spec and normalize it to (x, y, w, h, additive).
/// Accepts {x1, y1, x2, y2, additive} with the axis-aligned rect
/// between the two corners — matches the Rust port.
private func normalizeRectArgs(
    _ args: [String: Any],
    store: StateStore, ctx: [String: Any]
) -> (Double, Double, Double, Double, Bool) {
    let x1 = evalNumber(args["x1"], store: store, ctx: ctx)
    let y1 = evalNumber(args["y1"], store: store, ctx: ctx)
    let x2 = evalNumber(args["x2"], store: store, ctx: ctx)
    let y2 = evalNumber(args["y2"], store: store, ctx: ctx)
    let additive = evalBool(args["additive"], store: store, ctx: ctx)
    return (min(x1, x2), min(y1, y2), abs(x2 - x1), abs(y2 - y1), additive)
}

/// Pull a single ElementPath out of a doc.* effect spec.
/// Accepts:
///   - a raw JSON array of ints
///   - a string that evaluates to Value.path (Path value)
///   - a string that evaluates to Value.list of integer Values
///   - {path: <expr>} dict (recurses)
private func extractPath(
    _ spec: Any?, store: StateStore, ctx: [String: Any]
) -> ElementPath? {
    if let arr = spec as? [Any] {
        var out: ElementPath = []
        for item in arr {
            guard let i = jsonInt(item) else { return nil }
            out.append(i)
        }
        return out
    }
    if let s = spec as? String {
        let evalCtx = store.evalContext(extra: ctx)
        let v = evaluate(s, context: evalCtx)
        if case .path(let indices) = v {
            return indices
        }
        if case .list(let items) = v {
            // AnyJSON.value is Any — downcast each entry to an int.
            var out: ElementPath = []
            for item in items {
                guard let i = jsonInt(item.value) else { return nil }
                out.append(i)
            }
            return out
        }
        return nil
    }
    if let obj = spec as? [String: Any], let inner = obj["path"] {
        return extractPath(inner, store: store, ctx: ctx)
    }
    return nil
}

/// Pull a list of paths out of a `{paths: [...]}` spec. Items that
/// don't resolve to a path are dropped.
private func extractPathList(
    _ spec: Any?, store: StateStore, ctx: [String: Any]
) -> [ElementPath] {
    guard let obj = spec as? [String: Any],
          let paths = obj["paths"] as? [Any] else {
        return []
    }
    var out: [ElementPath] = []
    for item in paths {
        if let p = extractPath(item, store: store, ctx: ctx) {
            out.append(p)
        }
    }
    return out
}

// MARK: - data.* / brush.* effect helpers

/// Resolve a YAML value field. Strings are evaluated as expressions
/// (matching the doc.set_attr / set: convention); non-strings are
/// used verbatim. Lets brush.append etc. accept inline JSON
/// dictionaries where the expression language has no object literal
/// syntax. Mirrors the JS resolveValueOrExpr helper.
private func resolveValueOrExpr(_ spec: Any?, store: StateStore, ctx: [String: Any]) -> Any? {
    guard let spec = spec else { return nil }
    if let s = spec as? String {
        let v = evalExprAsValue(s, store: store, ctx: ctx)
        return valueToAny(v)
    }
    return spec
}

private func valueToAny(_ v: Value) -> Any? {
    switch v {
    case .null: return nil
    case .bool(let b): return b
    case .number(let n): return n
    case .string(let s): return s
    case .color(let c): return c
    case .list(let items): return items.map { $0.value }
    case .path(let p): return p
    case .closure: return nil
    }
}

private func evalStringValue(_ arg: Any?, store: StateStore, ctx: [String: Any]) -> String {
    guard let arg = arg else { return "" }
    if let s = arg as? String {
        if case .string(let rs) = evalExprAsValue(s, store: store, ctx: ctx) {
            return rs
        }
    }
    return ""
}

private func evalStringList(_ arg: Any?, store: StateStore, ctx: [String: Any]) -> [String] {
    if let arr = arg as? [Any] {
        return arr.compactMap { $0 as? String }
    }
    if let s = arg as? String {
        if case .list(let items) = evalExprAsValue(s, store: store, ctx: ctx) {
            return items.compactMap { $0.value as? String }
        }
    }
    return []
}

/// Filter out brushes whose slug appears in `slugs` from the named
/// library; writes the resulting list back into store.data.
private func brushFilterLibraryBySlug(store: StateStore, libId: String, slugs: Set<String>) {
    let path = "brush_libraries.\(libId).brushes"
    guard let raw = store.getDataPath(path) as? [[String: Any]] else { return }
    let next = raw.filter { brush in
        guard let slug = brush["slug"] as? String else { return true }
        return !slugs.contains(slug)
    }
    store.setDataPath(path, next)
}

/// Duplicate selected brushes within a library. Each copy gets
/// " copy" appended to the name and a unique <slug>_copy[_N] slug.
/// Returns the new slugs in insertion order.
private func brushDuplicateInLibrary(store: StateStore, libId: String, slugs: [String]) -> [String] {
    var newSlugs: [String] = []
    let path = "brush_libraries.\(libId).brushes"
    guard let brushes = store.getDataPath(path) as? [[String: Any]] else { return newSlugs }
    var existingSlugs: Set<String> = Set(brushes.compactMap { $0["slug"] as? String })
    var next: [[String: Any]] = []
    next.reserveCapacity(brushes.count)
    for b in brushes {
        next.append(b)
        guard let slug = b["slug"] as? String, slugs.contains(slug) else { continue }
        var copy = b
        let name = (b["name"] as? String) ?? "Brush"
        copy["name"] = "\(name) copy"
        var newSlug = "\(slug)_copy"
        var n = 2
        while existingSlugs.contains(newSlug) {
            newSlug = "\(slug)_copy_\(n)"
            n += 1
        }
        existingSlugs.insert(newSlug)
        copy["slug"] = newSlug
        newSlugs.append(newSlug)
        next.append(copy)
    }
    store.setDataPath(path, next)
    return newSlugs
}

private func brushAppendToLibrary(store: StateStore, libId: String, brush: [String: Any]) {
    let path = "brush_libraries.\(libId).brushes"
    var brushes = (store.getDataPath(path) as? [[String: Any]]) ?? []
    brushes.append(brush)
    store.setDataPath(path, brushes)
}

private func brushUpdateInLibrary(store: StateStore, libId: String, slug: String, patch: [String: Any]) {
    let path = "brush_libraries.\(libId).brushes"
    guard var brushes = store.getDataPath(path) as? [[String: Any]] else { return }
    for i in brushes.indices {
        if (brushes[i]["slug"] as? String) == slug {
            for (k, v) in patch {
                brushes[i][k] = v
            }
            break
        }
    }
    store.setDataPath(path, brushes)
}

/// Push the current data.brush_libraries through to the canvas
/// renderer's brush registry so the next paint sees the updates.
/// The slug a library save writes under and whether it is a NEW library
/// (not the source's own slug).
private struct LibrarySlug { let slug: String; let isNew: Bool }

/// `brush.save_library` / `swatch.save_library`'s shared law over `libs`: the
/// slug from the name, in place on the source's own slug, else the first free
/// `_2`, `_3`, ...; the copy with `name` set. Nil (a no-op) for an empty name
/// or a missing source.
private func savedLibrary(_ libs: [String: Any], args: [String: Any], store: StateStore,
                          ctx: [String: Any]) -> (LibrarySlug, [String: Any])? {
    let libId = evalStringValue(args["library"], store: store, ctx: ctx)
    let name = evalStringValue(args["name"], store: store, ctx: ctx)
    guard !libId.isEmpty, !name.isEmpty, var saved = libs[libId] as? [String: Any] else { return nil }
    var slug = brushLibrarySlug(name)
    if slug != libId, libs[slug] != nil {
        var n = 2
        while libs["\(slug)_\(n)"] != nil { n += 1 }
        slug = "\(slug)_\(n)"
    }
    saved["name"] = name
    return (LibrarySlug(slug: slug, isNew: slug != libId), saved)
}

/// A NEW library opens expanded and becomes the selected library; every save
/// queues one `{kind: <kind>_library, slug, manifest}` write for the host.
private func finishLibrarySave(_ store: StateStore, kind: String, panel: String,
                               slug: LibrarySlug, saved: [String: Any]) {
    if slug.isNew && kind == "gradient" {
        // The Gradient panel shows ONE library: the new one becomes active.
        store.setPanel(panel, "active_library_id", slug.slug)
    } else if slug.isNew {
        store.listToggle(panel, "open_libraries", slug.slug, keyField: "id", insert: ["collapsed": false])
        store.setPanel(panel, "selected_library", slug.slug)
    }
    store.appendPendingWrite(["kind": "\(kind)_library", "slug": slug.slug, "manifest": saved])
}

/// Save Brush Library's slug (`brush.save_library`): ASCII-only lower-casing
/// (never `lowercased()`, which is Unicode-wide: the Kelvin sign becomes "k"),
/// ASCII letters and digits kept, every other run one `_`, ends trimmed,
/// `library` when nothing is left. The reference's `_brush_library_slug`.
func brushLibrarySlug(_ name: String) -> String {
    var out = ""
    var pendingSep = false
    for u in name.unicodeScalars {
        var v = u.value
        if v >= 65 && v <= 90 { v += 32 }
        if (v >= 97 && v <= 122) || (v >= 48 && v <= 57) {
            if pendingSep && !out.isEmpty { out.append("_") }
            pendingSep = false
            out.unicodeScalars.append(Unicode.Scalar(v)!)
        } else {
            pendingSep = true
        }
    }
    return out.isEmpty ? "library" : out
}

private func syncCanvasBrushes(store: StateStore) {
    let libs = (store.getDataPath("brush_libraries") as? [String: Any]) ?? [:]
    setCanvasBrushLibraries(libs)
}

// MARK: - Magic Wand effect

/// Implementation of doc.magic_wand.apply. See
/// MAGIC_WAND_TOOL.md §Predicate + §Eligibility filter.
private func magicWandApply(
    model: Model, store: StateStore, ctx: [String: Any],
    seedPath: ElementPath, mode: String
) {
    // Resolve the seed Element. Stale paths bail silently.
    let doc = model.document
    guard pathIsValid(doc, seedPath) else { return }
    let seed = doc.getElement(seedPath)
    let seedLeaves = unitLeaves(seed)
    guard !seedLeaves.isEmpty else { return }

    // Read state.magic_wand_* keys into a config.
    let cfg = readMagicWandConfig(store: store, ctx: ctx)

    // Walk the document and collect every eligible unit path that has a
    // leaf similar to any leaf of the seed unit under cfg. The seed
    // itself is always included regardless of self-match.
    var matches: [ElementPath] = []
    var cur: ElementPath = []
    walkEligible(doc: doc, cur: &cur) { path, candLeaves in
        if path == seedPath || seedLeaves.contains(where: { sl in
            candLeaves.contains(where: { cl in
                magicWandMatch(seed: sl, candidate: cl, config: cfg)
            })
        }) {
            matches.append(path)
        }
    }

    let newEntries = matches.map { ElementSelection.all($0) }
    switch mode {
    case "add":
        // GUARDED, because a wand match can already be selected. jas_dioxus
        // writes the same guard at the same site (`interpreter/effects.rs`,
        // magic-wand "add"); it is the only dedup in either port's selection
        // code outside `add_to_selection`.
        var existing = doc.selection
        for es in newEntries where !existing.contains(where: { $0.path == es.path }) {
            existing.append(es)
        }
        Controller(model: model).setSelection(existing)
    case "subtract":
        let toRemove = Set(newEntries.map { $0.path })
        let kept = doc.selection.filter { !toRemove.contains($0.path) }
        Controller(model: model).setSelection(kept)
    default:
        // "replace" — `matches` is walked in document order, so it cannot
        // repeat a path. Unguarded, exactly as jas_dioxus is here.
        Controller(model: model).setSelection(newEntries)
    }
}

/// Read the nine state.magic_wand_* keys into a MagicWandConfig.
private func readMagicWandConfig(
    store: StateStore, ctx: [String: Any]
) -> MagicWandConfig {
    var cfg = MagicWandConfig()
    let boolAt = { (key: String, fallback: Bool) -> Bool in
        switch evalExprAsValue("state.\(key)", store: store, ctx: ctx) {
        case .bool(let b): return b
        default: return fallback
        }
    }
    let numAt = { (key: String, fallback: Double) -> Double in
        switch evalExprAsValue("state.\(key)", store: store, ctx: ctx) {
        case .number(let n): return n
        default: return fallback
        }
    }
    cfg.fillColor = boolAt("magic_wand_fill_color", cfg.fillColor)
    cfg.fillTolerance = numAt("magic_wand_fill_tolerance", cfg.fillTolerance)
    cfg.strokeColor = boolAt("magic_wand_stroke_color", cfg.strokeColor)
    cfg.strokeTolerance = numAt("magic_wand_stroke_tolerance",
                                cfg.strokeTolerance)
    cfg.strokeWeight = boolAt("magic_wand_stroke_weight", cfg.strokeWeight)
    cfg.strokeWeightTolerance = numAt(
        "magic_wand_stroke_weight_tolerance", cfg.strokeWeightTolerance)
    cfg.opacity = boolAt("magic_wand_opacity", cfg.opacity)
    cfg.opacityTolerance = numAt("magic_wand_opacity_tolerance",
                                 cfg.opacityTolerance)
    cfg.blendingMode = boolAt("magic_wand_blending_mode", cfg.blendingMode)
    return cfg
}

/// Collect the eligible leaves of `elem` (a single leaf, group, or
/// TransformedElem unit), composing each TransformedElem wrapper's opacity
/// (product) and blend mode (where the child has normal) onto its leaves.
private func unitLeaves(_ elem: Element) -> [Element] {
    var out: [Element] = []
    func collect(_ cur: Element, _ op: Double, _ blend: BlendMode) {
        if cur.isLocked || cur.visibility == .invisible { return }
        switch cur {
        case .live(.transformed(let t)):
            let nextOp = op * t.opacity
            let nextBlend = t.blendMode != .normal ? t.blendMode : blend
            collect(t.child, nextOp, nextBlend)
        case .group(let g):
            for child in g.children { collect(child, op, blend) }
        case .layer(let l):
            for child in l.children { collect(child, op, blend) }
        default:
            let effOp = cur.opacity * op
            let effBlend = cur.blendMode != .normal ? cur.blendMode : blend
            if effOp != cur.opacity || effBlend != cur.blendMode {
                out.append(cur.withCommon(opacity: effOp, blendMode: effBlend))
            } else {
                out.append(cur)
            }
        }
    }
    collect(elem, 1.0, .normal)
    return out
}

/// Walk the document tree, invoking visit(path, leaves) for every
/// eligible unit (a leaf or TransformedElem wrapper holding at least
/// one eligible leaf) — locked / hidden elements skipped; Group / Layer
/// containers descend into children.
private func walkEligible(
    doc: Document, cur: inout ElementPath,
    visit: (ElementPath, [Element]) -> Void
) {
    for (li, layer) in doc.layers.enumerated() {
        cur.append(li)
        walkEligibleIn(.layer(layer), cur: &cur, visit: visit)
        cur.removeLast()
    }
}

private func walkEligibleIn(
    _ elem: Element, cur: inout ElementPath,
    visit: (ElementPath, [Element]) -> Void
) {
    if elem.isLocked || elem.visibility == .invisible { return }
    switch elem {
    case .group(let g):
        for (i, child) in g.children.enumerated() {
            cur.append(i)
            walkEligibleIn(child, cur: &cur, visit: visit)
            cur.removeLast()
        }
    case .layer(let l):
        for (i, child) in l.children.enumerated() {
            cur.append(i)
            walkEligibleIn(child, cur: &cur, visit: visit)
            cur.removeLast()
        }
    default:
        let leaves = unitLeaves(elem)
        if !leaves.isEmpty {
            visit(cur, leaves)
        }
    }
}

// MARK: - Eyedropper effects

/// Implementation of doc.eyedropper.sample. See
/// EYEDROPPER_TOOL.md §Gestures.
private func eyedropperSample(
    model: Model, store: StateStore, ctx: [String: Any],
    sourcePath: ElementPath
) {
    let doc = model.document
    guard pathIsValid(doc, sourcePath) else { return }
    let source = doc.getElement(sourcePath)
    guard isSourceEligible(source) else { return }

    let appearance = extractEyedropperAppearance(source)
    // StateStore.set takes the bare key (no `state.` prefix); the
    // eval-context layer is what surfaces it as state.eyedropper_cache.
    store.set("eyedropper_cache", appearance.toDict())

    if !doc.selection.isEmpty {
        let cfg = readEyedropperConfig(store: store, ctx: ctx)
        var newDoc = doc
        for es in doc.selection {
            newDoc = applyToTargetRecursive(
                doc: newDoc, path: es.path,
                appearance: appearance, config: cfg)
        }
        model.editDocument(newDoc)
    }
}

/// Implementation of doc.eyedropper.apply_loaded. See
/// EYEDROPPER_TOOL.md §Gestures.
private func eyedropperApplyLoaded(
    model: Model, store: StateStore, ctx: [String: Any],
    targetPath: ElementPath
) {
    let cacheAny = store.get("eyedropper_cache")
    guard let cacheDict = cacheAny as? [String: Any],
          let appearance = EyedropperAppearance(dict: cacheDict)
    else {
        // Empty / unparseable cache → fall through to plain sample.
        eyedropperSample(model: model, store: store, ctx: ctx,
                         sourcePath: targetPath)
        return
    }
    let cfg = readEyedropperConfig(store: store, ctx: ctx)
    let doc = model.document
    let newDoc = applyToTargetRecursive(
        doc: doc, path: targetPath,
        appearance: appearance, config: cfg)
    model.editDocument(newDoc)
}

/// Walk the document at `path`. If the element is a Group or Layer,
/// recurse into each child. Otherwise apply the appearance when the
/// element is target-eligible.
private func applyToTargetRecursive(
    doc: Document, path: ElementPath,
    appearance: EyedropperAppearance,
    config: EyedropperConfig
) -> Document {
    guard pathIsValid(doc, path) else { return doc }
    let elem = doc.getElement(path)
    switch elem {
    case .group(let g):
        var acc = doc
        for i in 0..<g.children.count {
            var childPath = path
            childPath.append(i)
            acc = applyToTargetRecursive(
                doc: acc, path: childPath,
                appearance: appearance, config: config)
        }
        return acc
    case .layer(let l):
        var acc = doc
        for i in 0..<l.children.count {
            var childPath = path
            childPath.append(i)
            acc = applyToTargetRecursive(
                doc: acc, path: childPath,
                appearance: appearance, config: config)
        }
        return acc
    default:
        if !isTargetEligible(elem) {
            return doc
        }
        let newElem = applyEyedropperAppearance(
            elem, appearance: appearance, config: config)
        return doc.replaceElement(path, with: newElem)
    }
}

/// Read the 25 state.eyedropper_* keys into an EyedropperConfig.
private func readEyedropperConfig(
    store: StateStore, ctx: [String: Any]
) -> EyedropperConfig {
    var cfg = EyedropperConfig()
    let boolAt = { (key: String, fallback: Bool) -> Bool in
        switch evalExprAsValue("state.\(key)", store: store, ctx: ctx) {
        case .bool(let b): return b
        default: return fallback
        }
    }
    cfg.fill                  = boolAt("eyedropper_fill",                  cfg.fill)
    cfg.stroke                = boolAt("eyedropper_stroke",                cfg.stroke)
    cfg.strokeColor           = boolAt("eyedropper_stroke_color",          cfg.strokeColor)
    cfg.strokeWeight          = boolAt("eyedropper_stroke_weight",         cfg.strokeWeight)
    cfg.strokeCapJoin         = boolAt("eyedropper_stroke_cap_join",       cfg.strokeCapJoin)
    cfg.strokeAlign           = boolAt("eyedropper_stroke_align",          cfg.strokeAlign)
    cfg.strokeDash            = boolAt("eyedropper_stroke_dash",           cfg.strokeDash)
    cfg.strokeArrowheads      = boolAt("eyedropper_stroke_arrowheads",     cfg.strokeArrowheads)
    cfg.strokeProfile         = boolAt("eyedropper_stroke_profile",        cfg.strokeProfile)
    cfg.strokeBrush           = boolAt("eyedropper_stroke_brush",          cfg.strokeBrush)
    cfg.opacity               = boolAt("eyedropper_opacity",               cfg.opacity)
    cfg.opacityAlpha          = boolAt("eyedropper_opacity_alpha",         cfg.opacityAlpha)
    cfg.opacityBlend          = boolAt("eyedropper_opacity_blend",         cfg.opacityBlend)
    cfg.character             = boolAt("eyedropper_character",             cfg.character)
    cfg.characterFont         = boolAt("eyedropper_character_font",        cfg.characterFont)
    cfg.characterSize         = boolAt("eyedropper_character_size",        cfg.characterSize)
    cfg.characterLeading      = boolAt("eyedropper_character_leading",     cfg.characterLeading)
    cfg.characterKerning      = boolAt("eyedropper_character_kerning",     cfg.characterKerning)
    cfg.characterTracking     = boolAt("eyedropper_character_tracking",    cfg.characterTracking)
    cfg.characterColor        = boolAt("eyedropper_character_color",       cfg.characterColor)
    cfg.paragraph             = boolAt("eyedropper_paragraph",             cfg.paragraph)
    cfg.paragraphAlign        = boolAt("eyedropper_paragraph_align",       cfg.paragraphAlign)
    cfg.paragraphIndent       = boolAt("eyedropper_paragraph_indent",      cfg.paragraphIndent)
    cfg.paragraphSpace        = boolAt("eyedropper_paragraph_space",       cfg.paragraphSpace)
    cfg.paragraphHyphenate    = boolAt("eyedropper_paragraph_hyphenate",   cfg.paragraphHyphenate)
    return cfg
}

// MARK: - Artboard tool helpers (ARTBOARD_TOOL.md)

/// Implementation of doc.artboard.probe_hit per
/// ARTBOARD_TOOL.md §Mousedown disambiguation order. Mirrors the
/// Rust artboard_probe_hit. Sets tool state and writes panel-
/// selection per the click rules. (x, y) are in document coordinates
/// — the canvas widget transforms viewport pixels before passing.
private func artboardProbeHit(
    model: Model, store: StateStore, ctx: [String: Any],
    x: Double, y: Double,
    shiftHeld: Bool, cmdHeld: Bool, altHeld: Bool
) {
    // Reset hit-state defaults.
    store.setTool("artboard", "hit_artboard_id", nil)
    store.setTool("artboard", "hit_handle_pos", nil)
    store.setTool("artboard", "click_narrows", nil)

    let doc = model.document

    // 1. Resize handle of the single panel-selected artboard.
    if let hit = artboardHandleAt(model, store, ctx, x: x, y: y) {
        store.setTool("artboard", "mode", "resizing")
        store.setTool("artboard", "hit_artboard_id", hit.id)
        store.setTool("artboard", "hit_handle_pos", hit.handle)
        return
    }

    // 2. Artboard interior (highest position wins on overlap —
    //    iterate in reverse for top-most-first hit).
    if let hit = doc.artboards.reversed().first(where: { ab in
        x >= ab.x && x <= ab.x + ab.width
            && y >= ab.y && y <= ab.y + ab.height
    }) {
        let mode = altHeld ? "duplicating_pending" : "moving_pending"
        store.setTool("artboard", "mode", mode)
        store.setTool("artboard", "hit_artboard_id", hit.id)

        // Panel-selection write per click rules.
        let currentSel = readArtboardPanelSelection(store, ctx)
        let anchor = artboardPanelFact(store, ctx, "artboards_panel_anchor") as? String

        if shiftHeld {
            // Range from anchor to hit, using document.artboards order.
            let ids = doc.artboards.map { $0.id }
            if let a = anchor, let ai = ids.firstIndex(of: a),
               let ti = ids.firstIndex(of: hit.id) {
                let lo = min(ai, ti); let hi = max(ai, ti)
                artboardsPanelWrite(model, "artboards_panel_selection",
                               Array(ids[lo...hi]))
                // Anchor unchanged.
            } else {
                // No anchor — fall back to plain replace.
                artboardsPanelWrite(model, "artboards_panel_selection", [hit.id])
                artboardsPanelWrite(model, "panel_selection_anchor", hit.id)
            }
        } else if cmdHeld {
            var newSel = currentSel
            if let pos = newSel.firstIndex(of: hit.id) {
                newSel.remove(at: pos)
            } else {
                newSel.append(hit.id)
            }
            artboardsPanelWrite(model, "artboards_panel_selection", newSel)
            // Anchor unchanged.
        } else if currentSel.contains(hit.id) {
            // Plain press on an artboard ALREADY selected: leave the
            // selection alone, so a drag moves every selected artboard
            // (§Drag-to-move, multi-select). The click resolves at mouseup
            // (§Click-to-activate): `doc.artboard.click_narrow`. Rust, the same.
            store.setTool("artboard", "click_narrows", hit.id)
        } else {
            // Plain — replace, set anchor.
            artboardsPanelWrite(model, "artboards_panel_selection", [hit.id])
            artboardsPanelWrite(model, "panel_selection_anchor", hit.id)
        }
        return
    }

    // 3. Empty canvas — drag-to-create on threshold; click clears
    //    panel-selection.
    store.setTool("artboard", "mode", "creating")
    artboardsPanelWrite(model, "artboards_panel_selection", [String]())
    artboardsPanelWrite(model, "panel_selection_anchor", nil)
}

/// The resize handles, by the names `tool.artboard.hit_handle_pos` takes.
private let artboardHandles = ["nw", "n", "ne", "e", "se", "s", "sw", "w"]

/// The resize handle at `(x, y)` (document points), with its artboard's id: the
/// single panel-selected artboard's corners and edge midpoints
/// (ARTBOARD_TOOL.md §Drag-to-resize, Handles). A handle is drawn the same size
/// on screen at every zoom, so its reach is in SCREEN pixels too. Twin of Rust
/// `artboard_handle_at`.
private func artboardHandleAt(
    _ model: Model, _ store: StateStore, _ ctx: [String: Any], x: Double, y: Double
) -> (id: String, handle: String)? {
    let reachPx = 8.0
    let sel = readArtboardPanelSelection(store, ctx)
    guard sel.count == 1, let ab = model.document.artboards.first(where: { $0.id == sel[0] }) else { return nil }
    let reach = reachPx / (model.zoomLevel > 0 ? model.zoomLevel : 1)
    let (l, t, r, b) = (ab.x, ab.y, ab.x + ab.width, ab.y + ab.height)
    let (cx, cy) = (ab.x + ab.width / 2, ab.y + ab.height / 2)
    let at = [(l, t), (cx, t), (r, t), (r, cy), (r, b), (cx, b), (l, b), (l, cy)]
    return zip(artboardHandles, at)
        .first { abs(x - $0.1.0) <= reach && abs(y - $0.1.1) <= reach }
        .map { (ab.id, $0.0) }
}

/// Implementation of doc.artboard.probe_hover per
/// ARTBOARD_TOOL.md §Cursor states. Read-only hover classification
/// for the dynamic cursor — sets tool.artboard.hover_kind to one of
/// "handle:<dir>" / "interior" / "empty".
private func artboardProbeHover(
    model: Model, store: StateStore, ctx: [String: Any], x: Double, y: Double
) {
    let doc = model.document

    // 1. Resize handle of the single panel-selected artboard, as a press finds
    //    it. Until 2026-12-18 this read the selection from the tool's own
    //    store, which never holds it, so the resize cursors never showed.
    if let hit = artboardHandleAt(model, store, ctx, x: x, y: y) {
        store.setTool("artboard", "hover_kind", "handle:\(hit.handle)")
        return
    }

    // 2. Interior.
    for ab in doc.artboards.reversed() {
        if x >= ab.x && x <= ab.x + ab.width
            && y >= ab.y && y <= ab.y + ab.height
        {
            store.setTool("artboard", "hover_kind", "interior")
            return
        }
    }

    // 3. Empty canvas.
    store.setTool("artboard", "hover_kind", "empty")
}

/// One `active_document` fact a canvas-side artboard effect reads (the
/// Artboards panel's selection or anchor): the CALL's `active_document` first,
/// then the store's own context. A tool runs on its own store, so its host
/// hands it the panel's facts before every event (`setDocumentFacts`); Rust's
/// `artboard_panel_fact`, the same order.
private func artboardPanelFact(_ store: StateStore, _ ctx: [String: Any], _ key: String) -> Any? {
    if let v = (ctx["active_document"] as? [String: Any])?[key], !(v is NSNull) { return v }
    return (store.evalContext()["active_document"] as? [String: Any])?[key]
}

/// The panel-selected artboard ids, by ``artboardPanelFact``.
private func readArtboardPanelSelection(_ store: StateStore, _ ctx: [String: Any]) -> [String] {
    (artboardPanelFact(store, ctx, "artboards_panel_selection_ids") as? [Any])?
        .compactMap { $0 as? String } ?? []
}

/// Write one Artboards-panel key in the MODEL's store, where the panel reads
/// it, seeding the panel's scope from its declared defaults first: `setPanel`
/// drops a write to a panel with no scope (Rust `apply_tool_panel_writes`).
private func artboardsPanelWrite(_ model: Model, _ key: String, _ value: Any?) {
    let store = model.stateStore
    if !store.hasPanel(artboardsPanelScope) {
        store.initPanel(artboardsPanelScope,
                        defaults: WorkspaceData.load()?.panelStateDefaults(artboardsPanelScope) ?? [:])
    }
    store.setPanel(artboardsPanelScope, key, value)
}

/// `id` is the whole selection and the anchor (a plain click, ARTBOARDS.md
/// §Selection semantics). Mirrors Rust `artboard_select_only`.
private func artboardSelectOnly(_ model: Model, _ id: String) {
    artboardsPanelWrite(model, "artboards_panel_selection", [id])
    artboardsPanelWrite(model, "panel_selection_anchor", id)
}

/// True iff `inner` (an element's bbox) is fully contained in
/// `outer` (an artboard's bounds). ≤ comparison so elements
/// touching the artboard edge count as contained.
private func artboardContainsBounds(
    _ outer: (Double, Double, Double, Double),
    _ inner: BBox
) -> Bool {
    let (ox, oy, ow, oh) = outer
    let (ix, iy, iw, ih) = inner
    return ix >= ox && iy >= oy
        && ix + iw <= ox + ow && iy + ih <= oy + oh
}

/// One artboard drag's pointer, as `artboard.yaml` passes it to a live effect
/// and to its commit alike: the press and the cursor in DOCUMENT points, and
/// the modifiers (absent reads as not held). Twin of Rust `ArtboardDrag`.
private struct ArtboardDrag {
    let pressX, pressY, cursorX, cursorY: Double
    let shift, alt: Bool

    init(_ args: [String: Any], store: StateStore, ctx: [String: Any]) {
        func num(_ k: String) -> Double { evalNumber(args[k], store: store, ctx: ctx) }
        (pressX, pressY) = (num("press_x"), num("press_y"))
        (cursorX, cursorY) = (num("cursor_x"), num("cursor_y"))
        shift = evalBool(args["shift_held"], store: store, ctx: ctx)
        alt = evalBool(args["alt_held"], store: store, ctx: ctx)
    }

    /// Cursor minus press; Shift keeps the longer axis only. A commit rounds
    /// the DISPLACEMENT to whole points, once, so artboards moved together keep
    /// their spacing (ARTBOARD_TOOL.md §Common rules).
    func displacement(commit: Bool) -> (Double, Double) {
        var (dx, dy) = (cursorX - pressX, cursorY - pressY)
        if shift { if abs(dx) > abs(dy) { dy = 0 } else { dx = 0 } }
        return commit ? (dx.rounded(), dy.rounded()) : (dx, dy)
    }
}

/// Write one frame of an artboard drag: `edit` of the document as it was before
/// the drag (`doc.preview.capture`, at the threshold), never of the last frame.
/// A live frame is not undoable. The commit is one edit whose undo step is that
/// same pre-drag document, so Undo takes the whole drag back. Without a
/// captured document there is no drag, and nothing is written. Twin of Rust
/// `artboard_drag_write`.
private func artboardDragWrite(_ model: Model, commit: Bool, _ edit: (Document) -> Document) {
    guard model.hasPreviewSnapshot else { return }
    // Row 529 (ARTBOARD_TOOL.md §Update while dragging): when OFF, live drag
    // frames change no document; the outline overlay tracks the cursor and
    // bounds/artwork commit once on mouseup (`commit == true`).
    if !commit && !model.document.artboardOptions.updateWhileDragging { return }
    model.restorePreviewSnapshot()
    let doc = edit(model.document)
    if commit {
        model.editDocument(doc)
    } else {
        model.setDocumentUnbracketed(doc, intent: .liveDrag)
    }
}

/// An id the artboard tool latched in its own state, when there is one.
private func artboardToolId(_ store: StateStore, _ key: String) -> String? {
    ((store.evalContext()["tool"] as? [String: Any])?["artboard"] as? [String: Any])?[key] as? String
}

/// Rebuild `elem` at `path`, moving every path in `carried` by `(dx, dy)` on
/// the page and settling live copies via `moves`. Twin of Rust
/// `apply_artboard_move_to_elem`.
private func applyArtboardMoveToElem(
    _ doc: Document, _ path: inout [Int], _ elem: Element,
    carried: Set<[Int]>, moves: Moves, dx: Double, dy: Double
) -> Element {
    if carried.contains(path) {
        return moves.settle(movedOnPage(doc, path, elem, dx: dx, dy: dy))
    }
    switch elem {
    case .group(let g):
        let children = g.children.enumerated().map { ci, child -> Element in
            path.append(ci)
            let out = applyArtboardMoveToElem(doc, &path, child, carried: carried, moves: moves, dx: dx, dy: dy)
            path.removeLast()
            return out
        }
        return .group(g.withChildren(children))
    case .layer(let l):
        let children = l.children.enumerated().map { ci, child -> Element in
            path.append(ci)
            let out = applyArtboardMoveToElem(doc, &path, child, carried: carried, moves: moves, dx: dx, dy: dy)
            path.removeLast()
            return out
        }
        return .layer(l.withChildren(children))
    default:
        return elem
    }
}

/// §Drag-to-move: the panel-selected artboards (the one pressed when none is)
/// and the artwork each wholly contains, moved together (recursing into
/// straddling groups leaf-by-leaf per Row 530). Twin of Rust `artboard_move`.
private func artboardMove(model: Model, store: StateStore, ctx: [String: Any], drag: ArtboardDrag, commit: Bool) {
    var ids = readArtboardPanelSelection(store, ctx)
    if ids.isEmpty { ids = [artboardToolId(store, "hit_artboard_id")].compactMap { $0 } }
    let (dx, dy) = drag.displacement(commit: commit)
    if ids.isEmpty { return }
    artboardDragWrite(model, commit: commit) { doc in
        if dx == 0 && dy == 0 { return doc }
        let carried = artworkCarriedByDrag(doc, ids: ids)
        let moves = Moves(onPage: doc, carried.map { ($0, (dx, dy)) })
        // T4: a layer is a bystander this rebuild only passes through.
        let layers = doc.layers.enumerated().map { li, layer in
            var path = [li, 0]
            return layer.withChildren(layer.children.enumerated().map { ci, child in
                path[1] = ci
                return applyArtboardMoveToElem(doc, &path, child, carried: carried, moves: moves, dx: dx, dy: dy)
            })
        }
        return doc.replacing(layers: layers, artboards: doc.artboards.map {
            ids.contains($0.id) ? $0.with(x: $0.x + dx, y: $0.y + dy) : $0
        })
    }
}

/// Compute new (x, y, w, h) for a resize gesture. Mirrors Rust's
/// artboard_resize_compute. See ARTBOARD_TOOL.md §Drag-to-resize
/// for the full modifier matrix; comments inline below.
internal func artboardResizeCompute(
    handlePos: String,
    origX: Double, origY: Double, origW: Double, origH: Double,
    cursorX: Double, cursorY: Double,
    shiftHeld: Bool, altHeld: Bool
) -> (Double, Double, Double, Double) {
    let origCx = origX + origW / 2.0
    let origCy = origY + origH / 2.0
    let origRatio = origH > 0 ? origW / origH : 1.0

    let isCorner = ["nw","ne","se","sw"].contains(handlePos)
    let isEdge = ["n","e","s","w"].contains(handlePos)

    func dominantWFromCorner(_ dx: Double, _ dy: Double) -> (Double, Double) {
        if dy <= 0 { return (max(dx, 1.0), max(dx / origRatio, 1.0)) }
        if dx / origW > dy / origH {
            let w = max(dx, 1.0)
            return (w, max(w / origRatio, 1.0))
        } else {
            let h = max(dy, 1.0)
            return (max(h * origRatio, 1.0), h)
        }
    }

    if altHeld && isCorner {
        var hw = abs(cursorX - origCx)
        var hh = abs(cursorY - origCy)
        if shiftHeld {
            let (rw, rh) = dominantWFromCorner(2.0 * hw, 2.0 * hh)
            hw = rw / 2.0; hh = rh / 2.0
        }
        let nw = max(2.0 * hw, 1.0)
        let nh = max(2.0 * hh, 1.0)
        return (origCx - nw / 2.0, origCy - nh / 2.0, nw, nh)
    }
    if altHeld && isEdge {
        var nx = origX, ny = origY, nw = origW, nh = origH
        switch handlePos {
        case "e", "w":
            let halfW = max(abs(cursorX - origCx), 0.5)
            nw = 2.0 * halfW
            nx = origCx - halfW
            if shiftHeld {
                nh = max(nw / origRatio, 1.0)
                ny = origCy - nh / 2.0
            }
        case "n", "s":
            let halfH = max(abs(cursorY - origCy), 0.5)
            nh = 2.0 * halfH
            ny = origCy - halfH
            if shiftHeld {
                nw = max(nh * origRatio, 1.0)
                nx = origCx - nw / 2.0
            }
        default: break
        }
        return (nx, ny, max(nw, 1.0), max(nh, 1.0))
    }

    if shiftHeld && isCorner {
        let right = origX + origW
        let bottom = origY + origH
        switch handlePos {
        case "se":
            let dx = max(cursorX - origX, 1.0)
            let dy = max(cursorY - origY, 1.0)
            let (nw, nh) = dominantWFromCorner(dx, dy)
            return (origX, origY, nw, nh)
        case "sw":
            let dx = max(right - cursorX, 1.0)
            let dy = max(cursorY - origY, 1.0)
            let (nw, nh) = dominantWFromCorner(dx, dy)
            return (right - nw, origY, nw, nh)
        case "ne":
            let dx = max(cursorX - origX, 1.0)
            let dy = max(bottom - cursorY, 1.0)
            let (nw, nh) = dominantWFromCorner(dx, dy)
            return (origX, bottom - nh, nw, nh)
        case "nw":
            let dx = max(right - cursorX, 1.0)
            let dy = max(bottom - cursorY, 1.0)
            let (nw, nh) = dominantWFromCorner(dx, dy)
            return (right - nw, bottom - nh, nw, nh)
        default: break
        }
    }

    if shiftHeld && isEdge {
        var nx = origX, ny = origY, nw = origW, nh = origH
        switch handlePos {
        case "e":
            nw = max(cursorX - origX, 1.0)
            nh = max(nw / origRatio, 1.0)
            ny = origCy - nh / 2.0
        case "w":
            let right = origX + origW
            nw = max(right - cursorX, 1.0)
            nx = right - nw
            nh = max(nw / origRatio, 1.0)
            ny = origCy - nh / 2.0
        case "s":
            nh = max(cursorY - origY, 1.0)
            nw = max(nh * origRatio, 1.0)
            nx = origCx - nw / 2.0
        case "n":
            let bottom = origY + origH
            nh = max(bottom - cursorY, 1.0)
            ny = bottom - nh
            nw = max(nh * origRatio, 1.0)
            nx = origCx - nw / 2.0
        default: break
        }
        return (nx, ny, nw, nh)
    }

    // Unmodified path.
    var nx = origX, ny = origY, nw = origW, nh = origH
    let right = origX + origW
    let bottom = origY + origH
    switch handlePos {
    case "nw":
        nx = min(cursorX, right - 1.0); ny = min(cursorY, bottom - 1.0)
        nw = right - nx; nh = bottom - ny
    case "n":
        ny = min(cursorY, bottom - 1.0); nh = bottom - ny
    case "ne":
        ny = min(cursorY, bottom - 1.0)
        nw = max(cursorX - origX, 1.0); nh = bottom - ny
    case "e":
        nw = max(cursorX - origX, 1.0)
    case "se":
        nw = max(cursorX - origX, 1.0); nh = max(cursorY - origY, 1.0)
    case "s":
        nh = max(cursorY - origY, 1.0)
    case "sw":
        nx = min(cursorX, right - 1.0); nw = right - nx
        nh = max(cursorY - origY, 1.0)
    case "w":
        nx = min(cursorX, right - 1.0); nw = right - nx
    default: break
    }
    return (nx, ny, nw, nh)
}

/// One axis of a resize, `from` a start and a size `to` another, in whole
/// points. The size is rounded, so two sides in proportion stay as near to it
/// as they can, and is laid from the side that did not move. When both moved
/// (Alt) the middle stays: they move alike. Twin of Rust
/// `resized_in_whole_points`.
private func resizedInWholePoints(from: (Double, Double), to: (Double, Double)) -> (Double, Double) {
    let end = from.0 + from.1, middle = from.0 + from.1 / 2, size = to.1.rounded()
    if abs(to.0 - from.0) < 1e-9 { return (to.0.rounded(), size) }
    if abs(to.0 + to.1 - end) < 1e-9 { return (end.rounded() - size, size) }
    let start = to.0.rounded()
    return (start, max((2 * (middle - start)).rounded(), 1))
}

/// §Drag-to-resize, one frame: the handle's artboard takes the bounds the
/// cursor gives it (`artboardResizeCompute` keeps each side at 1 or more). A
/// commit is in whole points (`resizedInWholePoints`).
/// Twin of Rust `artboard_resize`.
private func artboardResize(model: Model, store: StateStore, handle: String, drag: ArtboardDrag, commit: Bool) {
    guard let id = artboardToolId(store, "hit_artboard_id") else { return }
    artboardDragWrite(model, commit: commit) { doc in
        doc.replacing(artboards: doc.artboards.map { ab in
            if ab.id != id { return ab }
            let (x, y, w, h) = artboardResizeCompute(
                handlePos: handle,
                origX: ab.x, origY: ab.y, origW: ab.width, origH: ab.height,
                cursorX: drag.cursorX, cursorY: drag.cursorY,
                shiftHeld: drag.shift, altHeld: drag.alt)
            if !commit { return ab.with(x: x, y: y, width: w, height: h) }
            let across = resizedInWholePoints(from: (ab.x, ab.width), to: (x, w)), down = resizedInWholePoints(from: (ab.y, ab.height), to: (y, h))
            return ab.with(x: across.0, y: down.0, width: across.1, height: down.1)
        })
    }
}

/// The start of an Alt-drag duplicate (ARTBOARD_TOOL.md §Alt-drag duplicate):
/// mint the copy's id, once for the whole drag, and latch which artboard it
/// copies. From here `tool.artboard.hit_artboard_id` names the COPY. The
/// document is not touched: every frame draws the copy on the pre-drag one
/// (`artboardDuplicate`), so Escape leaves nothing behind. Twin of Rust
/// `artboard_duplicate_init`.
private func artboardDuplicateInit(model: Model, store: StateStore) {
    var taken = Set(model.document.artboards.map { $0.id })
    // Through THE ONE MINT LOOP.
    guard let source = artboardToolId(store, "hit_artboard_id"), taken.contains(source),
          let ids = mintUniqueIds(1, existing: &taken, mint: { generateArtboardId() })
    else { return }
    store.setTool("artboard", "duplicate_source_id", source)
    store.setTool("artboard", "hit_artboard_id", ids[0])
}

/// §Alt-drag duplicate, one frame: the original stays where it is; its copy,
/// and a copy of each element it alone contains, stand at the drag's
/// displacement. Only the pressed artboard is copied, whatever else is
/// panel-selected. Until 2026-12-18 the drag moved the panel-selected
/// artboards, which the press had just made the ORIGINAL. Twin of Rust
/// `artboard_duplicate`.
///
/// A COPY IS A NEW ELEMENT, so it is born id-less (`clearingIds`, as
/// `Controller.copySelection`'s): it may not wear the identity that is still
/// live on the original. Until 2026-12-18 this port's copies kept every id.
///
/// Answers with the copy's id: at the release it is the selected artboard
/// (§Selection coupling).
private func artboardDuplicate(model: Model, store: StateStore, drag: ArtboardDrag, commit: Bool) -> String? {
    guard let sourceId = artboardToolId(store, "duplicate_source_id"),
          let copyId = artboardToolId(store, "hit_artboard_id"),
          let source = model.document.artboards.first(where: { $0.id == sourceId })
    else { return nil }
    let (dx, dy) = drag.displacement(commit: commit)
    artboardDragWrite(model, commit: commit) { doc in
        let paths = artworkCarriedByDrag(doc, ids: [sourceId])
        let layers = layersWithCopies(doc, paths, dx: dx, dy: dy)
        let copy = Artboard(
            id: copyId,
            name: nextArtboardName(doc.artboards),
            x: source.x + dx, y: source.y + dy,
            width: source.width, height: source.height,
            fill: source.fill,
            showCenterMark: source.showCenterMark,
            showCrossHairs: source.showCrossHairs,
            showVideoSafeAreas: source.showVideoSafeAreas,
            videoRulerPixelAspectRatio: source.videoRulerPixelAspectRatio)
        return doc.replacing(layers: layers, artboards: doc.artboards + [copy])
    }
    return copyId
}

/// doc.artboard.delete_panel_selected — at-least-one invariant
/// per ARTBOARDS.md.
private func artboardDeletePanelSelected(model: Model, store: StateStore, ctx: [String: Any]) {
    let targetIds = readArtboardPanelSelection(store, ctx)
    if targetIds.isEmpty { return }
    let total = model.document.artboards.count
    if targetIds.count >= total { return }  // invariant block
    // Undoable: beginTxn opens the bracket (no-op if the runEffects owner
    // already did), setDocument writes into it, the owner commits. Mirrors Rust
    // artboard_delete_panel_selected_with_ids (begin_txn + set_document).
    model.beginTxn()
    let doc = model.document
    let newAbs = doc.artboards.filter { !targetIds.contains($0.id) }
    model.setDocument(doc.replacing(artboards: newAbs))
}
