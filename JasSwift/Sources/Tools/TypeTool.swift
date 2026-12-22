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

/// Editing-overlay bounds for a Text element. `(x, y)` is the *top* of
/// the layout box (the baseline is `y + 0.8 * fontSize`); for area text
/// the bounds come from `(width, height)` directly, for point text from
/// the rendered line widths and the line count.
private func textDrawBounds(_ elem: Element) -> (Double, Double, Double, Double) {
    guard case .text(let t) = elem else { return (0, 0, 0, 0) }
    let b = t.bounds
    let minW = t.isAreaText ? 1.0 : max(t.fontSize * 0.55, 1.0)
    return (b.x, b.y, max(b.width, minW), max(b.height, 1))
}

private func inBox(_ b: (Double, Double, Double, Double), _ x: Double, _ y: Double) -> Bool {
    x >= b.0 && x <= b.0 + b.2 && y >= b.1 && y <= b.1 + b.3
}

/// The text a press at (x, y) opens (``topElementToOpen(_:_:)``), by its draw
/// bounds.
private func hitTestText(_ doc: Document, _ x: Double, _ y: Double) -> (ElementPath, Element)? {
    topElementToOpen(doc, x, y) { e, _, x, y in
        guard case .text = e else { return false }
        return inBox(textDrawBounds(e), x, y)
    }
}

/// Drag-to-create state machine. Sealed so "dragging without a start"
/// is unrepresentable.
private enum DragState {
    case idle
    case dragging(startX: Double, startY: Double, curX: Double, curY: Double)
}

class TypeTool: CanvasTool {
    private var state: DragState = .idle
    /// The session, while typing goes on: one the Model has closed is none.
    private var session: TextEditSession? { stored?.isOpen == true ? stored : nil }
    private var stored: TextEditSession?
    /// The clipboard this session copies to and pastes from; a test gives its own.
    var pasteboard: NSPasteboard = .general
    private var hoverText = false

    /// Public test accessor.
    var currentSession: TextEditSession? { session }

    /// The text being typed and where the canvas draws its letters.
    private func buildLayout(_ ctx: ToolContext) -> (Text, TextLayout)? {
        guard let s = session, s.target == .text, pathIsValid(ctx.document, s.path),
              case .text(var t) = ctx.document.getElement(s.path) else { return nil }
        // The session's letters, where they are ahead of the document's.
        if t.content != s.content { t = t.withTspans([Tspan(id: 0, content: s.content)]) }
        return (t, anchored(t, textAsDrawn(t).layout))
    }

    func cursorAt(_ ctx: ToolContext, _ x: Double, _ y: Double) -> Int {
        guard let s = session, let (t, lay) = buildLayout(ctx),
              let (x, y) = pointInElement(ctx.document, s.path, x, y) else { return 0 }
        let grapheme: Int
        if isNudged(t) {
            grapheme = movedHitTest(t, movedRanges(t), x, y)
        } else {
            let scale = letterScale(t)
            grapheme = lay.hitTest((x - t.x) / scale.h, (y - t.y) / scale.v)
        }
        return graphemeToScalar(s.content, grapheme)
    }

    /// The caret's line `(top, bottom)` in the text's own frame, while one is being typed.
    func caret(_ ctx: ToolContext) -> (top: (Double, Double), bottom: (Double, Double))? {
        guard let s = session, let (t, lay) = buildLayout(ctx) else { return nil }
        return caretLine(t, lay, scalarToGrapheme(s.content, s.insertion))
    }

    private func syncToModel(_ ctx: ToolContext) {
        guard let s = session else { return }
        if let newDoc = s.applyToDocument(ctx.document) {
            ctx.model.writeTyping(newDoc)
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
        ctx.controller.selectElement(path)
        openSession(ctx, TextEditSession(path: path, target: .text, content: content, insertion: cursor))
    }

    private func openSession(_ ctx: ToolContext, _ s: TextEditSession) {
        s.blinkEpochMs = nowMs()
        s.sendKey = { [weak self] key, mods in self?.onKeyEvent(ctx, key, mods) ?? false }
        stored = s
        ctx.model.beginTyping(s)
    }

    private func beginSessionNew(_ ctx: ToolContext, x: Double, y: Double, w: Double, h: Double) {
        let li = ctx.document.selectedLayer
        let path: ElementPath = [li, ctx.document.layers[li].children.count]
        openSession(ctx, TextEditSession(path: path, target: .text, content: "", insertion: 0))
        // Inserting the element is the session's first change.
        ctx.model.typingEvent {
            ctx.controller.addElement(.text(emptyTextElem(x: x, y: y, width: w, height: h)))
            ctx.controller.selectElement(path)
        }
    }

    /// What was typed is one undo step (``Model/endTyping()``).
    private func endSession(_ ctx: ToolContext) {
        ctx.model.endTyping()
        state = .idle
    }

    func onPress(_ ctx: ToolContext, x screenX: Double, y screenY: Double, shift: Bool, alt: Bool) {
        let (x, y) = toPage(ctx.model, screenX, screenY)
        if let s = session {
            if pathIsValid(ctx.document, s.path) {
                let elem = ctx.document.getElement(s.path)
                if let (ex, ey) = pointInElement(ctx.document, s.path, x, y), inBox(textDrawBounds(elem), ex, ey) {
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
        let (x, y) = toPage(ctx.model, screenX, screenY)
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
        let (x, y) = toPage(ctx.model, screenX, screenY)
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
        // Nothing to paste is the session's to do nothing with.
        if text.isEmpty { return true }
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
            s.openPaste()
            syncToModel(ctx)
            newTspans = spliced(currentElementTspans(ctx))
        }
        if let new = newTspans {
            replaceElementTspans(ctx, path: s.path, tspans: new)
            let pastedScalars = text.unicodeScalars.count
            s.setContent(concatTspanContent(new),
                         insertion: s.insertion + pastedScalars,
                         anchor: s.insertion + pastedScalars)
            s.blinkEpochMs = nowMs()
            ctx.requestUpdate()
            return true
        }
        // Artwork (a copied shape) is not letters: the paste is the document's.
        if clipboardTextIsSvg(text) { return false }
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
        ctx.model.writeTyping(ctx.model.document.replaceElement(path, with: newElem))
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
                guard pasteText(ctx, text) else { return false }
                bump(); ctx.requestUpdate()
            }
            return true
        }
        switch key {
        case "Escape":
            endSession(ctx); ctx.requestUpdate(); return true
        case "Enter":
            s.insert("\n")
            bump(); syncToModel(ctx); ctx.requestUpdate(); return true
        case "Backspace":
            s.backspace()
            bump(); syncToModel(ctx); ctx.requestUpdate(); return true
        case "Delete":
            s.deleteForward()
            bump(); syncToModel(ctx); ctx.requestUpdate(); return true
        case "ArrowLeft":
            s.setInsertion(prevGraphemeScalar(s.content, s.insertion), extend: mods.shift)
            bump(); bumpPanelStateVersion(ctx); ctx.requestUpdate(); return true
        case "ArrowRight":
            s.setInsertion(nextGraphemeScalar(s.content, s.insertion), extend: mods.shift)
            bump(); bumpPanelStateVersion(ctx); ctx.requestUpdate(); return true
        case "ArrowUp", "ArrowDown":
            if let (_, lay) = buildLayout(ctx) {
                let g = scalarToGrapheme(s.content, s.insertion)
                let np = key == "ArrowUp" ? lay.cursorUp(g) : lay.cursorDown(g)
                s.setInsertion(graphemeToScalar(s.content, np), extend: mods.shift)
                bump(); bumpPanelStateVersion(ctx); ctx.requestUpdate()
            }
            return true
        case "Home":
            if let (_, lay) = buildLayout(ctx) {
                let lineNo = lay.lineForCursor(scalarToGrapheme(s.content, s.insertion))
                s.setInsertion(graphemeToScalar(s.content, lay.lines[lineNo].start), extend: mods.shift)
                bump(); bumpPanelStateVersion(ctx); ctx.requestUpdate()
            }
            return true
        case "End":
            if let (_, lay) = buildLayout(ctx) {
                let lineNo = lay.lineForCursor(scalarToGrapheme(s.content, s.insertion))
                s.setInsertion(graphemeToScalar(s.content, lay.lines[lineNo].end), extend: mods.shift)
                bump(); bumpPanelStateVersion(ctx); ctx.requestUpdate()
            }
            return true
        default:
            if key.count == 1 && !cmd {
                s.insert(key)
                bump(); syncToModel(ctx); ctx.requestUpdate(); return true
            }
            return false
        }
    }

    func drawOverlay(_ ctx: ToolContext, _ cgCtx: CGContext) {
        // The canvas runs drawOverlay in screen space (post-transform)
        // so YamlTool's screen-stored marquee rect renders correctly.
        // The drag rect is on the page, so it goes through the view here;
        // the caret and highlights go through `onCanvas`.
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

        guard let s = session, let (t, lay) = buildLayout(ctx) else { return }
        let scale = letterScale(t)
        // A point of the text's own frame, where its letters are drawn.
        let place = onCanvas(ctx.model, s.path)

        // Selection highlight
        if s.hasSelection {
            let (srcLo, srcHi) = s.selectionRange
            let lo = scalarToGrapheme(s.content, srcLo)
            let hi = scalarToGrapheme(s.content, srcHi)
            cgCtx.setFillColor(CGColor(srgbRed: 0.529, green: 0.808, blue: 0.980, alpha: 0.45))
            if isNudged(t) {
                for r in movedRanges(t) {
                    let rLo = max(r.start, lo), rHi = min(r.end, hi)
                    if rLo >= rHi { continue }
                    let xLo = r.edges[rLo - r.start], xHi = r.edges[rHi - r.start]
                    let y0 = -0.8 * r.size, y1 = 0.2 * r.size
                    func at(_ lx: Double, _ ly: Double) -> CGPoint {
                        let (px, py) = r.transform.applyPoint(lx, ly)
                        return place(t.x + px, t.y + py)
                    }
                    cgCtx.addLines(between: [at(xLo, y0), at(xHi, y0), at(xHi, y1), at(xLo, y1)])
                    cgCtx.closePath()
                    cgCtx.fillPath()
                }
            } else {
            for (lineIdx, line) in lay.lines.enumerated() {
                let lineLo = max(line.start, lo)
                let lineHi = min(line.end, hi)
                if lineLo >= lineHi { continue }
                func glyphX(_ i: Int) -> Double? {
                    for g in lay.glyphs where g.idx == i && g.line == lineIdx { return g.x }
                    return nil
                }
                let xLo = lineLo == line.start ? lay.lineX(lineIdx) : (glyphX(lineLo) ?? 0.0)
                let xHi = lineHi == line.end ? line.width : (glyphX(lineHi) ?? line.width)
                func at(_ x: Double, _ y: Double) -> CGPoint { place(t.x + x * scale.h, t.y + y * scale.v) }
                cgCtx.addLines(between: [at(xLo, line.top), at(xHi, line.top),
                                         at(xHi, line.top + line.height), at(xLo, line.top + line.height)])
                cgCtx.closePath()
                cgCtx.fillPath()
            }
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
            let (top, bottom) = caretLine(t, lay, scalarToGrapheme(s.content, s.insertion))
            let color = t.fill?.color ?? t.stroke?.color ?? Color(r: 0, g: 0, b: 0)
            let (cr, cg, cb, _) = color.toRgba()
            cgCtx.setStrokeColor(CGColor(srgbRed: cr, green: cg, blue: cb, alpha: 1.0))
            cgCtx.setLineWidth(1.5)
            cgCtx.move(to: place(top.0, top.1))
            cgCtx.addLine(to: place(bottom.0, bottom.1))
            cgCtx.strokePath()
        }
    }
}
