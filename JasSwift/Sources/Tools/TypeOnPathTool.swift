import AppKit
import Foundation

// MARK: - Type-on-path tool with native in-place text editing
//
// Click on a Path to convert it to a TextPath and start editing; click
// on an existing TextPath to edit; drag to create a new TextPath along
// a curve; drag the orange diamond to reposition the start offset.
// While editing, mouse drag extends the selection and standard editing
// keys are routed via `onKeyEvent`.

private let offsetHandleRadius: Double = 5.0

private func nowMs() -> Double { textEditNowMs() }
private func cursorVisible(_ epochMs: Double) -> Bool { textEditCursorVisible(epochMs) }

class TypeOnPathTool: CanvasTool {
    var dragStart: (Double, Double)?
    var dragEnd: (Double, Double)?
    var controlPt: (Double, Double)?
    // Offset handle drag
    var offsetDragging = false
    var offsetDragPath: ElementPath?
    var offsetPreview: Double?
    /// The press was refused: the active layer takes no new drawing.
    private var refused = false

    func takeOpenedDialog() -> (id: String, params: [String: Any])? {
        defer { refused = false }
        return refused ? drawingRefusedNotice : nil
    }
    // Editing session
    /// The session, while typing goes on: one the Model has closed is none.
    private var session: TextEditSession? { stored?.isOpen == true ? stored : nil }
    private var stored: TextEditSession?
    /// The clipboard this session copies to and pastes from; a test gives its own.
    var pasteboard: NSPasteboard = .general

    var currentSession: TextEditSession? { session }

    private func buildLayout(_ ctx: ToolContext) -> (TextPath, PathTextLayout)? {
        guard let s = session, s.target == .textPath else { return nil }
        guard pathIsValid(ctx.document, s.path) else { return nil }
        guard case .textPath(var tp) = ctx.document.getElement(s.path) else { return nil }
        if tp.content != s.content { tp = tp.withTspans([Tspan(id: 0, content: s.content)]) }
        let lay = layoutPathElement(tp, letters: pathLetterWidths(tp))
        return (tp, lay)
    }

    func caretPos(_ ctx: ToolContext) -> (Double, Double, Double)? {
        guard let s = session, let (tp, lay) = buildLayout(ctx) else { return nil }
        return lay.cursorPos(CaseMap(textPath: tp).toDrawn(s.insertion))
    }

    private func cursorAt(_ ctx: ToolContext, _ x: Double, _ y: Double) -> Int {
        guard let s = session, let (tp, lay) = buildLayout(ctx),
              let (x, y) = pointInElement(ctx.document, s.path, x, y) else { return 0 }
        return CaseMap(textPath: tp).toSource(lay.hitTest(x, y))
    }

    private func syncToModel(_ ctx: ToolContext) {
        guard let s = session else { return }
        if let newDoc = s.applyToDocument(ctx.document) {
            ctx.model.writeTyping(newDoc)
        }
    }

    private func beginSessionExisting(_ ctx: ToolContext, path: ElementPath, elem: Element, cursor: Int) {
        let content: String
        if case .textPath(let tp) = elem { content = tp.content } else { content = "" }
        ctx.controller.selectElement(path)
        openSession(ctx, TextEditSession(path: path, target: .textPath, content: content, insertion: cursor))
    }

    private func openSession(_ ctx: ToolContext, _ s: TextEditSession) {
        s.blinkEpochMs = nowMs()
        s.sendKey = { [weak self] key, mods in self?.onKeyEvent(ctx, key, mods) ?? false }
        stored = s
        ctx.model.beginTyping(s)
    }

    /// What was typed is one undo step (``Model/endTyping()``).
    private func endSession(_ ctx: ToolContext) {
        ctx.model.endTyping()
        dragStart = nil
        dragEnd = nil
        controlPt = nil
    }

    private func findSelectedTextPathHandle(_ ctx: ToolContext, _ x: Double, _ y: Double)
        -> (ElementPath, TextPath)? {
        let r = (offsetHandleRadius + 2) / ctx.model.zoomLevel
        for es in ctx.document.selection {
            guard pathIsValid(ctx.document, es.path) else { continue }
            let elem = ctx.document.getElement(es.path)
            if case .textPath(let tp) = elem, !tp.d.isEmpty {
                // Drawn at one size on the screen, and pressed there.
                let at = pathPointAtOffset(tp.d, t: tp.startOffset)
                let (hx, hy) = accumulatedTransform(ctx.document, es.path, includeOwn: true)?.applyPoint(at.0, at.1) ?? at
                if abs(x - hx) <= r && abs(y - hy) <= r {
                    return (es.path, tp)
                }
            }
        }
        return nil
    }

    func onPress(_ ctx: ToolContext, x rawX: Double, y rawY: Double, shift: Bool, alt: Bool) {
        let (x, y) = toPage(ctx.model, rawX, rawY)
        // 1) If editing, click that stays on the edited element moves the caret
        if let s = session {
            if pathIsValid(ctx.document, s.path), case .textPath(let tp) = ctx.document.getElement(s.path),
               distanceToCurve(ctx.document, s.path, tp.d, x, y) * ctx.model.zoomLevel <= 20 {
                let cursor = cursorAt(ctx, x, y)
                s.setInsertion(cursor, extend: false)
                s.dragActive = true
                s.blinkEpochMs = nowMs()
                ctx.requestUpdate()
                return
            }
            endSession(ctx)
        }
        beginPressNoSession(ctx, x: x, y: y)
    }

    private func beginPressNoSession(_ ctx: ToolContext, x: Double, y: Double) {
        // 2) Offset handle drag
        if let (path, _) = findSelectedTextPathHandle(ctx, x, y) {
            offsetDragging = true
            offsetDragPath = path
            offsetPreview = nil
            return
        }
        // 3) Hit existing Path or TextPath
        if let (path, elem) = ctx.hitTestPathCurve(x, y) {
            switch elem {
            case .textPath:
                beginSessionExisting(ctx, path: path, elem: elem, cursor: 0)
                if let s = session {
                    let cursor = cursorAt(ctx, x, y)
                    s.setInsertion(cursor, extend: false)
                    s.dragActive = true
                    s.blinkEpochMs = nowMs()
                    ctx.requestUpdate()
                }
            case .path(let v):
                let (ex, ey) = pointInElement(ctx.document, path, x, y) ?? (x, y)
                let startOff = pathClosestOffset(v.d, px: ex, py: ey)
                var tp = TextPath(d: v.d, content: "", startOffset: startOff,
                                  fontSize: 16.0,
                                  fill: Fill(color: Color(r: 0, g: 0, b: 0)))
                // Its place and all that it wears: it is the same thing on the page.
                (tp.name, tp.id, tp.opacity, tp.transform, tp.locked) = (v.name, v.id, v.opacity, v.transform, v.locked)
                (tp.visibility, tp.blendMode, tp.mask) = (v.visibility, v.blendMode, v.mask)
                ctx.controller.selectElement(path)
                openSession(ctx, TextEditSession(path: path, target: .textPath, content: "", insertion: 0))
                ctx.model.writeTyping(ctx.document.replaceElement(path, with: .textPath(tp)))
                ctx.requestUpdate()
            default:
                break
            }
            return
        }
        // The layer is asked while a mask is edited too: the text goes there.
        if ctx.document.activeLayerRefusesDrawing {
            refused = true
            return
        }
        // 4) Start drag-create
        dragStart = (x, y)
        dragEnd = (x, y)
        controlPt = nil
    }

    func onMove(_ ctx: ToolContext, x rawX: Double, y rawY: Double, shift: Bool, alt: Bool, dragging: Bool) {
        let (x, y) = toPage(ctx.model, rawX, rawY)
        // Editing-session selection drag
        if let s = session, s.dragActive, dragging {
            let cursor = cursorAt(ctx, x, y)
            s.setInsertion(cursor, extend: true)
            s.blinkEpochMs = nowMs()
            ctx.requestUpdate()
            return
        }
        // Offset handle drag
        if offsetDragging, let path = offsetDragPath {
            if pathIsValid(ctx.document, path) {
                if case .textPath(let tp) = ctx.document.getElement(path), !tp.d.isEmpty,
                   let (x, y) = pointInElement(ctx.document, path, x, y) {
                    offsetPreview = pathClosestOffset(tp.d, px: x, py: y)
                    ctx.requestUpdate()
                }
            }
            return
        }
        // Drag-create
        guard let (sx, sy) = dragStart else { return }
        dragEnd = (x, y)
        let dx = x - sx, dy = y - sy
        let dist = (dx * dx + dy * dy).squareRoot()
        if dist * ctx.model.zoomLevel > dragThreshold {
            let nx = -dy / dist, ny = dx / dist
            let mx = (sx + x) / 2, my = (sy + y) / 2
            controlPt = (mx + nx * dist * 0.3, my + ny * dist * 0.3)
        }
        ctx.requestUpdate()
    }

    func onRelease(_ ctx: ToolContext, x rawX: Double, y rawY: Double, shift: Bool, alt: Bool) {
        let (x, y) = toPage(ctx.model, rawX, rawY)
        // Finish editing-session selection drag
        if let s = session, s.dragActive {
            s.dragActive = false
            s.blinkEpochMs = nowMs()
            ctx.requestUpdate()
            return
        }
        // Commit offset handle drag
        if offsetDragging {
            if let path = offsetDragPath, let newOffset = offsetPreview,
               pathIsValid(ctx.document, path) {
                // Standalone undoable commit: controller.setDocument below
                // self-brackets one undo step via editDocument (== Rust's
                // begin_txn + set_document + commit_txn here). No snapshot.
                if case .textPath(let tp) = ctx.document.getElement(path) {
                    var new = tp
                    new.startOffset = newOffset
                    ctx.controller.setDocument(ctx.document.replaceElement(path, with: .textPath(new)))
                }
            }
            offsetDragging = false
            offsetDragPath = nil
            offsetPreview = nil
            ctx.requestUpdate()
            return
        }
        // Drag-create commit
        guard let (sx, sy) = dragStart else { return }
        dragStart = nil
        dragEnd = nil
        let w = abs(x - sx), h = abs(y - sy)
        if max(w, h) * ctx.model.zoomLevel <= dragThreshold {
            controlPt = nil
            return
        }
        let d: [PathCommand]
        if let (cx, cy) = controlPt {
            d = [.moveTo(sx, sy), .curveTo(x1: cx, y1: cy, x2: cx, y2: cy, x: x, y: y)]
        } else {
            d = [.moveTo(sx, sy), .lineTo(x, y)]
        }
        let tp = TextPath(d: d, content: "", startOffset: 0.0,
                          fontSize: 16.0,
                          fill: Fill(color: Color(r: 0, g: 0, b: 0)))
        let li = ctx.document.selectedLayer
        let path: ElementPath = [li, ctx.document.layers[li].children.count]
        openSession(ctx, TextEditSession(path: path, target: .textPath, content: "", insertion: 0))
        // Inserting the element is the session's first change (create and typing
        // are one undo step).
        ctx.model.typingEvent {
            ctx.controller.drawIntoActiveLayer(.textPath(tp))
            ctx.controller.selectElement(path)
        }
        controlPt = nil
        ctx.requestUpdate()
    }

    func onDoubleClick(_ ctx: ToolContext, x: Double, y: Double) {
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
        // While editing always use the system I-beam (matches TypeTool).
        session != nil ? "ibeam" : nil
    }

    func pasteText(_ ctx: ToolContext, _ text: String) -> Bool {
        guard let s = session else { return false }
        // Nothing to paste is the session's to do nothing with.
        if text.isEmpty { return true }
        // Rich-paste preference: session-scoped clipboard, then the
        // multi-format OS pasteboard, then flat insert.
        let richPayload: [Tspan]? = { [pasteboard] in
            if let payload = s.matchingPasteTspans(text: text) {
                return normalizeTspanLineBreaks(payload)
            }
            return richClipboardReadTspans(pasteboard: pasteboard).map(normalizeTspanLineBreaks)
        }()
        // A tspan paste replaces the selected letters and is one undo entry of
        // the session, as the flat insert below is: open it, put the element
        // without those letters back in the document, then splice.
        if let payload = richPayload {
            s.openPaste()
            syncToModel(ctx)
            let new = insertTspansAt(currentElementTspans(ctx), charPos: s.insertion, payload)
            replaceElementTspans(ctx, path: s.path, tspans: new)
            let pastedScalars = concatTspanContent(payload).unicodeScalars.count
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

    private func currentElementTspans(_ ctx: ToolContext) -> [Tspan] {
        guard let s = session else { return [] }
        let elem = ctx.model.document.getElement(s.path)
        switch elem {
        case .text(let t): return t.tspans
        case .textPath(let tp): return tp.tspans
        default: return []
        }
    }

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
            s.selectAll(); bump(); ctx.requestUpdate(); return true
        }
        if cmd && lower == "z" {
            if mods.shift { s.redo() } else { s.undo() }
            bump(); syncToModel(ctx); ctx.requestUpdate(); return true
        }
        if cmd && lower == "c" {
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
            // Same routing as TypeTool: read the system pasteboard
            // and feed it through pasteText so the text lands at the
            // caret rather than spawning a new top-level text element.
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
        case "Backspace":
            s.backspace()
            bump(); syncToModel(ctx); ctx.requestUpdate(); return true
        case "Delete":
            s.deleteForward()
            bump(); syncToModel(ctx); ctx.requestUpdate(); return true
        case "ArrowLeft":
            s.setInsertion(prevGraphemeScalar(s.content, s.insertion), extend: mods.shift)
            bump(); ctx.requestUpdate(); return true
        case "ArrowRight":
            s.setInsertion(nextGraphemeScalar(s.content, s.insertion), extend: mods.shift)
            bump(); ctx.requestUpdate(); return true
        case "Home":
            s.setInsertion(0, extend: mods.shift)
            bump(); ctx.requestUpdate(); return true
        case "End":
            s.setInsertion(s.content.unicodeScalars.count, extend: mods.shift)
            bump(); ctx.requestUpdate(); return true
        default:
            if key.count == 1 && !cmd {
                s.insert(key)
                bump(); syncToModel(ctx); ctx.requestUpdate(); return true
            }
            return false
        }
    }

    func drawOverlay(_ ctx: ToolContext, _ cgCtx: CGContext) {
        // The canvas runs drawOverlay in screen space (post-transform). The
        // drag and the handle are on the page, so they go through the view
        // here; the caret and highlights go through `onCanvas`.
        let z = ctx.model.zoomLevel
        let ox = ctx.model.viewOffsetX
        let oy = ctx.model.viewOffsetY
        func sx(_ d: Double) -> Double { d * z + ox }
        func sy(_ d: Double) -> Double { d * z + oy }
        func sp(_ x: Double, _ y: Double) -> CGPoint { CGPoint(x: sx(x), y: sy(y)) }

        // Drag-create preview
        if let (dsx, dsy) = dragStart, let (dex, dey) = dragEnd {
            cgCtx.setStrokeColor(CGColor(gray: 0.4, alpha: 1.0))
            cgCtx.setLineWidth(1.0)
            cgCtx.setLineDash(phase: 0, lengths: [4, 4])
            cgCtx.move(to: sp(dsx, dsy))
            if let (cx, cy) = controlPt {
                cgCtx.addCurve(to: sp(dex, dey),
                               control1: sp(cx, cy),
                               control2: sp(cx, cy))
            } else {
                cgCtx.addLine(to: sp(dex, dey))
            }
            cgCtx.strokePath()
            cgCtx.setLineDash(phase: 0, lengths: [])
        }

        // A selected text on a path shows its curve and its start handle.
        for es in ctx.document.selection {
            guard pathIsValid(ctx.document, es.path) else { continue }
            let elem = ctx.document.getElement(es.path)
            guard case .textPath(let tp) = elem, !tp.d.isEmpty else { continue }
            let onCurve = onCanvas(ctx.model, es.path)
            cgCtx.setStrokeColor(CGColor(gray: 180.0 / 255.0, alpha: 0.4))
            cgCtx.setLineWidth(1.0)
            cgCtx.addLines(between: flattenPathCommands(tp.d).map { onCurve($0.0, $0.1) })
            cgCtx.strokePath()
            let offset: Double
            if offsetDragging, offsetDragPath == es.path, let preview = offsetPreview {
                offset = preview
            } else {
                offset = tp.startOffset
            }
            let own = pathPointAtOffset(tp.d, t: offset)
            let (hx, hy) = accumulatedTransform(ctx.document, es.path, includeOwn: true)?.applyPoint(own.0, own.1) ?? own
            let r = offsetHandleRadius / ctx.model.zoomLevel
            cgCtx.setLineWidth(1.5)
            cgCtx.move(to: sp(hx, hy - r))
            cgCtx.addLine(to: sp(hx + r, hy))
            cgCtx.addLine(to: sp(hx, hy + r))
            cgCtx.addLine(to: sp(hx - r, hy))
            cgCtx.closePath()
            cgCtx.setFillColor(CGColor(srgbRed: 1.0, green: 0.78, blue: 0.31, alpha: 1.0))
            cgCtx.fillPath()
            cgCtx.move(to: sp(hx, hy - r))
            cgCtx.addLine(to: sp(hx + r, hy))
            cgCtx.addLine(to: sp(hx, hy + r))
            cgCtx.addLine(to: sp(hx - r, hy))
            cgCtx.closePath()
            cgCtx.setStrokeColor(CGColor(srgbRed: 1.0, green: 0.55, blue: 0.0, alpha: 1.0))
            cgCtx.strokePath()
        }

        // Editing overlay: selection highlight + caret
        guard let s = session, let (tp, lay) = buildLayout(ctx) else { return }
        let cm = CaseMap(textPath: tp)
        let place = onCanvas(ctx.model, s.path)
        let (up, down) = (-tp.fontSize * 0.8, tp.fontSize * 0.2)
        // A point `along` the curve and `below` it at a letter's own angle.
        func at(_ p: (x: Double, y: Double, angle: Double), _ along: Double, _ below: Double) -> CGPoint {
            place(p.x + cos(p.angle) * along - sin(p.angle) * below, p.y + sin(p.angle) * along + cos(p.angle) * below)
        }

        if s.hasSelection {
            let (srcLo, srcHi) = s.selectionRange
            let (lo, hi) = (cm.toDrawn(srcLo), cm.toDrawn(srcHi))
            cgCtx.setFillColor(CGColor(srgbRed: 0.529, green: 0.808, blue: 0.980, alpha: 0.45))
            for g in lay.glyphs where g.idx >= lo && g.idx < hi && !g.overflow {
                let (p, left, right) = ((g.cx, g.cy, g.angle), -g.width / 2, g.width / 2 + g.after)
                cgCtx.addLines(between: [at(p, left, up), at(p, right, up), at(p, right, down), at(p, left, down)])
                cgCtx.closePath()
                cgCtx.fillPath()
            }
        }

        if cursorVisible(s.blinkEpochMs), let p = caretPos(ctx) {
            let color: Color
            if let f = tp.fill { color = f.color }
            else if let st = tp.stroke { color = st.color }
            else { color = Color(r: 0, g: 0, b: 0) }
            let (cr, cg, cb, _) = color.toRgba()
            cgCtx.setStrokeColor(CGColor(srgbRed: cr, green: cg, blue: cb, alpha: 1.0))
            cgCtx.setLineWidth(1.5)
            cgCtx.move(to: at(p, 0, up))
            cgCtx.addLine(to: at(p, 0, down))
            cgCtx.strokePath()
        }
    }
}
