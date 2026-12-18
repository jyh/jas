import AppKit
import Foundation

// MARK: - Type tool with native in-place text editing
//
// Click on existing unlocked text to edit; click on empty canvas to
// create a new empty Text element and enter editing immediately. Drag
// on empty canvas to create an area-text element. While editing, mouse
// drag extends the selection and standard editing keys flow through
// `onKeyEvent`.

private func nowMs() -> Double { textEditNowMs() }
private func cursorVisible(_ epochMs: Double) -> Bool { textEditCursorVisible(epochMs) }

private struct TextRender {
    let x: Double
    let y: Double
    let fontSize: Double
    let textWidth: Double
    let textHeight: Double
    let fill: Fill?
    let stroke: Stroke?
    let content: String
}

/// Editing-overlay bounds for a Text element. `(x, y)` is the *top* of
/// the layout box (the baseline is `y + 0.8 * fontSize`); for area text
/// the bounds come from `(width, height)` directly, for point text from
/// the rendered line widths and the line count.
private func textDrawBounds(_ elem: Element) -> (Double, Double, Double, Double) {
    guard case .text(let t) = elem else { return (0, 0, 0, 0) }
    if t.width > 0 && t.height > 0 {
        return (t.x, t.y, max(t.width, 1), max(t.height, 1))
    }
    let raw = t.content.isEmpty ? " " : t.content
    let lines = raw.split(separator: "\n", omittingEmptySubsequences: false)
    var maxW: Double = 0
    for l in lines {
        let w = renderedTextWidth(String(l), family: t.fontFamily,
                                  weight: t.fontWeight, style: t.fontStyle, size: t.fontSize)
        if w > maxW { maxW = w }
    }
    let h = Double(lines.count) * t.fontSize
    return (t.x, t.y, max(maxW, 1), h)
}

private func inBox(_ b: (Double, Double, Double, Double), _ x: Double, _ y: Double) -> Bool {
    x >= b.0 && x <= b.0 + b.2 && y >= b.1 && y <= b.1 + b.3
}

/// Hit-test all unlocked Text elements in the document, top-down.
private func hitTestText(_ doc: Document, _ x: Double, _ y: Double) -> (ElementPath, Element)? {
    var result: (ElementPath, Element)?
    func walk(_ elem: Element, _ path: ElementPath) {
        if result != nil { return }
        switch elem {
        case .layer(let l):
            for (i, c) in l.children.enumerated() { walk(c, path + [i]) }
        case .group(let g):
            if !g.locked {
                for (i, c) in g.children.enumerated() { walk(c, path + [i]) }
            }
        case .text:
            if !elem.isLocked && inBox(textDrawBounds(elem), x, y) {
                result = (path, elem)
            }
        default:
            break
        }
    }
    for (li, layer) in doc.layers.enumerated() {
        walk(.layer(layer), [li])
    }
    return result
}

/// Drag-to-create state machine. Sealed so "dragging without a start"
/// is unrepresentable.
private enum DragState {
    case idle
    case dragging(startX: Double, startY: Double, curX: Double, curY: Double)
}

class TypeTool: CanvasTool {
    private var state: DragState = .idle
    private var session: TextEditSession?
    /// The clipboard this session copies to and pastes from; a test gives its own.
    var pasteboard: NSPasteboard = .general
    private var hoverText = false

    /// Public test accessor.
    var currentSession: TextEditSession? { session }

    /// Convert screen-space (x, y) into document-space coords by
    /// undoing the canvas's pan + zoom transform. CanvasNSView passes
    /// raw `pt.x` / `pt.y` to `onPress`/`onMove`/etc; YamlTool's
    /// pointerPayload runs the same math internally, but TypeTool
    /// historically used the raw values, which placed text at the
    /// pointer's screen position rather than its doc position.
    private func toDoc(_ ctx: ToolContext, _ x: Double, _ y: Double) -> (Double, Double) {
        let z = ctx.model.zoomLevel
        if z == 0 { return (x, y) }
        return ((x - ctx.model.viewOffsetX) / z,
                (y - ctx.model.viewOffsetY) / z)
    }

    private func buildLayout(_ ctx: ToolContext) -> (TextRender, TextLayout)? {
        guard let s = session, s.target == .text else { return nil }
        guard pathIsValid(ctx.document, s.path) else { return nil }
        guard case .text(let t) = ctx.document.getElement(s.path) else { return nil }
        let measure = makeMeasurer(family: t.fontFamily, weight: t.fontWeight,
                                   style: t.fontStyle, size: t.fontSize)
        let maxW = (t.width > 0 && t.height > 0) ? t.width : 0.0
        // Use per-tspan glyph widths so the layout's char positions
        // line up with the canvas's per-tspan rendering — without this
        // a bold range would render wider than the layout assumed and
        // the selection-highlight rectangles would drift.
        let widths = textPerCharWidths(t.tspans, element: t)
        let lay = layoutText(s.content, maxWidth: maxW, fontSize: t.fontSize,
                             measure: measure, perCharWidths: widths)
        let tr = TextRender(x: t.x, y: t.y, fontSize: t.fontSize,
                            textWidth: t.width, textHeight: t.height,
                            fill: t.fill, stroke: t.stroke, content: s.content)
        return (tr, lay)
    }

    private func cursorAt(_ ctx: ToolContext, _ x: Double, _ y: Double) -> Int {
        guard let (tr, lay) = buildLayout(ctx) else { return 0 }
        return lay.hitTest(x - tr.x, y - tr.y)
    }

    private func ensureSnapshot(_ ctx: ToolContext) {
        // The session is one undo transaction, opened by its first content change
        // and committed by endSession (OP_LOG.md Increment 1). Asked for at every
        // change, because a save or an undo in the middle commits what there is;
        // while one is open this does nothing. Mirrors Rust ensure_snapshot.
        ctx.model.beginTxn()
    }

    private func syncToModel(_ ctx: ToolContext) {
        guard let s = session else { return }
        if let newDoc = s.applyToDocument(ctx.document) {
            ctx.controller.setDocument(newDoc)
        }
    }

    /// Force a Character-panel re-render by bumping panelStateVersion.
    /// Call after the session's insertion/anchor changes so range-aware
    /// panel widgets (style_name dropdown, all_caps highlight, etc.)
    /// re-evaluate against the new selection range. The canvas redraw
    /// is already handled by `ctx.requestUpdate()`, but the SwiftUI
    /// panel views observe panelStateVersion separately.
    private func bumpPanelStateVersion(_ ctx: ToolContext) {
        ctx.model.panelStateVersion &+= 1
    }

    private func beginSessionExisting(_ ctx: ToolContext, path: ElementPath, elem: Element, cursor: Int) {
        let content: String
        if case .text(let t) = elem { content = t.content } else { content = "" }
        let s = TextEditSession(path: path, target: .text, content: content, insertion: cursor)
        s.blinkEpochMs = nowMs()
        session = s
        ctx.model.currentEditSession = s
        s.sendKey = { [weak self] key, mods in self?.onKeyEvent(ctx, key, mods) ?? false }
        ctx.controller.selectElement(path)
    }

    private func beginSessionNew(_ ctx: ToolContext, x: Double, y: Double, w: Double, h: Double) {
        // Open the session's transaction; addElement joins it via editDocument
        // (one undo step for the whole placement+typing session). Mirrors Rust.
        ctx.model.beginTxn()
        let elem = Element.text(emptyTextElem(x: x, y: y, width: w, height: h))
        ctx.controller.addElement(elem)
        let doc = ctx.document
        let li = doc.selectedLayer
        let ci = doc.layers[li].children.count - 1
        let path: ElementPath = [li, ci]
        ctx.controller.selectElement(path)
        let s = TextEditSession(path: path, target: .text, content: "", insertion: 0)
        s.blinkEpochMs = nowMs()
        session = s
        ctx.model.currentEditSession = s
        s.sendKey = { [weak self] key, mods in self?.onKeyEvent(ctx, key, mods) ?? false }
    }

    private func endSession(_ ctx: ToolContext? = nil) {
        // Commit the session's transaction (opened by ensureSnapshot /
        // beginSessionNew). No-op if none was opened (a click that typed
        // nothing). Mirrors the Rust TypeTool end_session's commit_txn.
        ctx?.model.commitTxn()
        session?.sendKey = nil
        session = nil
        state = .idle
        ctx?.model.currentEditSession = nil
    }

    func onPress(_ ctx: ToolContext, x screenX: Double, y screenY: Double, shift: Bool, alt: Bool) {
        let (x, y) = toDoc(ctx, screenX, screenY)
        if let s = session {
            if pathIsValid(ctx.document, s.path) {
                let elem = ctx.document.getElement(s.path)
                let inElem = inBox(textDrawBounds(elem), x, y)
                if inElem {
                    let cursor = cursorAt(ctx, x, y)
                    s.setInsertion(cursor, extend: false)
                    s.dragActive = true
                    s.blinkEpochMs = nowMs()
                    bumpPanelStateVersion(ctx)
                    ctx.requestUpdate()
                    return
                }
            }
            endSession(ctx)
        }
        if let (path, elem) = hitTestText(ctx.document, x, y) {
            beginSessionExisting(ctx, path: path, elem: elem, cursor: 0)
            if let s2 = session {
                let cursor = cursorAt(ctx, x, y)
                s2.setInsertion(cursor, extend: false)
                s2.dragActive = true
                s2.blinkEpochMs = nowMs()
                bumpPanelStateVersion(ctx)
                ctx.requestUpdate()
            }
        } else {
            state = .dragging(startX: x, startY: y, curX: x, curY: y)
        }
    }

    func onMove(_ ctx: ToolContext, x screenX: Double, y screenY: Double, shift: Bool, alt: Bool, dragging: Bool) {
        let (x, y) = toDoc(ctx, screenX, screenY)
        if let s = session, s.dragActive, dragging {
            let cursor = cursorAt(ctx, x, y)
            s.setInsertion(cursor, extend: true)
            s.blinkEpochMs = nowMs()
            bumpPanelStateVersion(ctx)
            ctx.requestUpdate()
            return
        }
        if case .dragging(let sx, let sy, _, _) = state {
            state = .dragging(startX: sx, startY: sy, curX: x, curY: y)
            ctx.requestUpdate()
        }
        if session == nil {
            hoverText = hitTestText(ctx.document, x, y) != nil
        } else {
            hoverText = false
        }
    }

    func onRelease(_ ctx: ToolContext, x screenX: Double, y screenY: Double, shift: Bool, alt: Bool) {
        let (x, y) = toDoc(ctx, screenX, screenY)
        if let s = session {
            s.dragActive = false
            s.blinkEpochMs = nowMs()
            state = .idle
            ctx.requestUpdate()
            return
        }
        guard case .dragging(let sx, let sy, _, _) = state else { return }
        state = .idle
        let w = abs(x - sx)
        let h = abs(y - sy)
        if w > dragThreshold || h > dragThreshold {
            beginSessionNew(ctx, x: min(sx, x), y: min(sy, y), w: w, h: h)
        } else {
            beginSessionNew(ctx, x: sx, y: sy, w: 0, h: 0)
        }
        ctx.requestUpdate()
    }

    func onDoubleClick(_ ctx: ToolContext, x screenX: Double, y screenY: Double) {
        let (_, _) = toDoc(ctx, screenX, screenY)
        guard let s = session else { return }
        s.selectAll()
        s.blinkEpochMs = nowMs()
        ctx.requestUpdate()
    }

    func deactivate(_ ctx: ToolContext) {
        endSession(ctx)
    }

    func capturesKeyboard() -> Bool { session != nil }
    func isEditing() -> Bool { session != nil }

    func cursorOverride() -> String? {
        // While an edit session is active or the pointer is hovering an
        // unlocked Text element, switch to the system I-beam.
        if session != nil { return "ibeam" }
        if hoverText { return "ibeam" }
        return nil
    }

    func pasteText(_ ctx: ToolContext, _ text: String) -> Bool {
        guard let s = session else { return false }
        // Rich-paste preference:
        //   1. Session-scoped tspan clipboard (within-session copy/paste).
        //   2. Rich-format pasteboard (application/x-jas-tspans, then
        //      image/svg+xml) — survives cross-app paste too.
        //   3. Flat insert.
        let spliced = { [pasteboard] (tspans: [Tspan]) -> [Tspan]? in
            s.tryPasteTspans(tspans, text: text)
                ?? richClipboardReadTspans(pasteboard: pasteboard).map { insertTspansAt(tspans, charPos: s.insertion, $0) }
        }
        let elemTspans = currentElementTspans(ctx)
        var newTspans: [Tspan]? = spliced(elemTspans)
        // A tspan paste replaces the selected letters and is one undo entry of
        // the session, as the flat insert below is: open it, put the element
        // without those letters back in the document, then splice.
        if newTspans != nil {
            ensureSnapshot(ctx)
            s.openPaste()
            syncToModel(ctx)
            newTspans = spliced(currentElementTspans(ctx))
        }
        if let new = newTspans {
            replaceElementTspans(ctx, path: s.path, tspans: new)
            s.setContent(concatTspanContent(new),
                         insertion: s.insertion + text.count,
                         anchor: s.insertion + text.count)
            s.blinkEpochMs = nowMs()
            ctx.requestUpdate()
            return true
        }
        ensureSnapshot(ctx)
        s.insert(text)
        s.blinkEpochMs = nowMs()
        syncToModel(ctx)
        ctx.requestUpdate()
        return true
    }

    /// Read the current element's tspans from the doc for cut/copy/paste.
    private func currentElementTspans(_ ctx: ToolContext) -> [Tspan] {
        guard let s = session else { return [] }
        let elem = ctx.model.document.getElement(s.path)
        switch elem {
        case .text(let t): return t.tspans
        case .textPath(let tp): return tp.tspans
        default: return []
        }
    }

    /// Replace the tspans on the element at `path` in the model's
    /// document. Used by the tspan-aware paste path.
    private func replaceElementTspans(_ ctx: ToolContext, path: ElementPath, tspans: [Tspan]) {
        let elem = ctx.model.document.getElement(path)
        let newElem: Element
        switch elem {
        case .text(let t): newElem = .text(t.withTspans(tspans))
        case .textPath(let tp): newElem = .textPath(tp.withTspans(tspans))
        default: return
        }
        // Joins the session transaction (callers ensureSnapshot first).
        ctx.model.setDocument(ctx.model.document.replaceElement(path, with: newElem))
    }

    func onKeyEvent(_ ctx: ToolContext, _ key: String, _ mods: KeyMods) -> Bool {
        guard let s = session else { return false }
        let bump = { s.blinkEpochMs = nowMs() }
        let cmd = mods.cmd
        let lower = key.lowercased()

        if cmd && lower == "a" {
            s.selectAll(); bump(); bumpPanelStateVersion(ctx); ctx.requestUpdate(); return true
        }
        if cmd && lower == "z" {
            if mods.shift { s.redo() } else { s.undo() }
            bump(); syncToModel(ctx); ctx.requestUpdate(); return true
        }
        if cmd && lower == "c" {
            // Capture the selection's tspan overrides for both the
            // session-scoped fast path and the multi-format OS
            // pasteboard. Flat text goes as .string; the tspan list
            // rides on application/x-jas-tspans and image/svg+xml
            // for cross-element / cross-app paste.
            let elem = currentElementTspans(ctx)
            if let flat = s.copySelectionWithTspans(elem),
               let (_, payload) = s.tspanClipboard
            {
                richClipboardWrite(flat: flat, tspans: payload, pasteboard: pasteboard)
            }
            return true
        }
        if cmd && lower == "x" {
            let elem = currentElementTspans(ctx)
            if let flat = s.copySelectionWithTspans(elem),
               let (_, payload) = s.tspanClipboard
            {
                richClipboardWrite(flat: flat, tspans: payload, pasteboard: pasteboard)
                ensureSnapshot(ctx)
                s.backspace()
                bump(); syncToModel(ctx); ctx.requestUpdate()
            }
            return true
        }
        if cmd && lower == "v" {
            // Read the system pasteboard and route through the
            // tspan-aware paste path so the text lands at the caret
            // inside the active session — without this, the keystroke
            // falls through to JasCommands.pasteClipboard which
            // creates a NEW point-text element on the canvas (and
            // visually leaves the empty box the user just dragged).
            if let text = pasteboard.string(forType: .string),
               !text.isEmpty
            {
                _ = pasteText(ctx, text)
                bump(); ctx.requestUpdate()
            }
            return true
        }
        switch key {
        case "Escape":
            endSession(ctx); ctx.requestUpdate(); return true
        case "Enter":
            ensureSnapshot(ctx); s.insert("\n")
            bump(); syncToModel(ctx); ctx.requestUpdate(); return true
        case "Backspace":
            ensureSnapshot(ctx); s.backspace()
            bump(); syncToModel(ctx); ctx.requestUpdate(); return true
        case "Delete":
            ensureSnapshot(ctx); s.deleteForward()
            bump(); syncToModel(ctx); ctx.requestUpdate(); return true
        case "ArrowLeft":
            s.setInsertion(s.insertion - 1, extend: mods.shift)
            bump(); bumpPanelStateVersion(ctx); ctx.requestUpdate(); return true
        case "ArrowRight":
            s.setInsertion(s.insertion + 1, extend: mods.shift)
            bump(); bumpPanelStateVersion(ctx); ctx.requestUpdate(); return true
        case "ArrowUp", "ArrowDown":
            if let (_, lay) = buildLayout(ctx) {
                let np = key == "ArrowUp" ? lay.cursorUp(s.insertion) : lay.cursorDown(s.insertion)
                s.setInsertion(np, extend: mods.shift)
                bump(); bumpPanelStateVersion(ctx); ctx.requestUpdate()
            }
            return true
        case "Home":
            if let (_, lay) = buildLayout(ctx) {
                let lineNo = lay.lineForCursor(s.insertion)
                s.setInsertion(lay.lines[lineNo].start, extend: mods.shift)
                bump(); bumpPanelStateVersion(ctx); ctx.requestUpdate()
            }
            return true
        case "End":
            if let (_, lay) = buildLayout(ctx) {
                let lineNo = lay.lineForCursor(s.insertion)
                s.setInsertion(lay.lines[lineNo].end, extend: mods.shift)
                bump(); bumpPanelStateVersion(ctx); ctx.requestUpdate()
            }
            return true
        default:
            if key.count == 1 && !cmd {
                ensureSnapshot(ctx); s.insert(key)
                bump(); syncToModel(ctx); ctx.requestUpdate(); return true
            }
            return false
        }
    }

    func drawOverlay(_ ctx: ToolContext, _ cgCtx: CGContext) {
        // The canvas runs drawOverlay in screen space (post-transform)
        // so YamlTool's screen-stored marquee rect renders correctly.
        // TypeTool stores doc-space coords (text element x/y, drag
        // rect from doc-converted onPress/onMove); apply the canvas
        // transform here so caret + drag rect line up with the
        // rendered text.
        let z = ctx.model.zoomLevel
        let ox = ctx.model.viewOffsetX
        let oy = ctx.model.viewOffsetY
        func toScreenX(_ d: Double) -> Double { d * z + ox }
        func toScreenY(_ d: Double) -> Double { d * z + oy }

        // Drag-create rect preview
        if session == nil, case .dragging(let sx, let sy, let ex, let ey) = state {
            cgCtx.setStrokeColor(CGColor(gray: 0.4, alpha: 1.0))
            cgCtx.setLineWidth(1.0)
            cgCtx.setLineDash(phase: 0, lengths: [4, 4])
            let x0 = toScreenX(min(sx, ex))
            let y0 = toScreenY(min(sy, ey))
            let r = CGRect(x: x0, y: y0,
                           width: abs(ex - sx) * z,
                           height: abs(ey - sy) * z)
            cgCtx.addRect(r)
            cgCtx.strokePath()
            cgCtx.setLineDash(phase: 0, lengths: [])
        }

        guard let s = session, let (tr, lay) = buildLayout(ctx) else { return }

        // Layout-local origin in screen space. tr.x / tr.y are the
        // text element's doc coords; convert to screen so the caret
        // sits where the user sees the text drawn.
        let originX = toScreenX(tr.x)
        let originY = toScreenY(tr.y)

        // Selection highlight
        if s.hasSelection {
            let (lo, hi) = s.selectionRange
            cgCtx.setFillColor(CGColor(red: 0.529, green: 0.808, blue: 0.980, alpha: 0.45))
            for (lineIdx, line) in lay.lines.enumerated() {
                let lineLo = max(line.start, lo)
                let lineHi = min(line.end, hi)
                if lineLo >= lineHi { continue }
                func glyphX(_ i: Int) -> Double? {
                    for g in lay.glyphs where g.idx == i && g.line == lineIdx { return g.x }
                    return nil
                }
                let xLo = lineLo == line.start ? 0.0 : (glyphX(lineLo) ?? 0.0)
                let xHi = lineHi == line.end ? line.width : (glyphX(lineHi) ?? line.width)
                // Layout offsets (xLo / xHi / line.top / line.height)
                // are in the same coord space as the element's font
                // size — i.e. doc units. Scale by the canvas zoom so
                // the highlight tracks the rendered glyphs.
                let r = CGRect(x: originX + xLo * z,
                               y: originY + line.top * z,
                               width: (xHi - xLo) * z,
                               height: line.height * z)
                cgCtx.fill(r)
            }
        }

        // The bounding box around the edited text is not drawn here —
        // the Type tool selects the element when it starts editing,
        // so the selection overlay (see `drawElementOverlay` /
        // `drawSelectionOverlays` in `Canvas/CanvasSubwindow.swift`)
        // is responsible for rendering the box. That keeps the rule
        // "area text shows its bbox iff the element is selected" in
        // a single place.

        // Caret
        if cursorVisible(s.blinkEpochMs) {
            let (cx, cy, ch) = lay.cursorXY(s.insertion)
            let color: Color
            if let f = tr.fill { color = f.color }
            else if let st = tr.stroke { color = st.color }
            else { color = Color(r: 0, g: 0, b: 0) }
            let (cr, cg, cb, _) = color.toRgba()
            cgCtx.setStrokeColor(CGColor(red: cr, green: cg, blue: cb, alpha: 1.0))
            cgCtx.setLineWidth(1.5)
            // Same doc → screen scaling as the highlight rects above.
            let sx = originX + cx * z
            let topY = originY + (cy - ch * 0.8) * z
            let botY = originY + (cy + ch * 0.2) * z
            cgCtx.move(to: CGPoint(x: sx, y: topY))
            cgCtx.addLine(to: CGPoint(x: sx, y: botY))
            cgCtx.strokePath()
        }
    }
}
