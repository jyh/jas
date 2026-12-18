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

private struct PathRender {
    let d: [PathCommand]
    let startOffset: Double
    let fontSize: Double
    let fill: Fill?
    let stroke: Stroke?
}

class TypeOnPathTool: CanvasTool {
    var dragStart: (Double, Double)?
    var dragEnd: (Double, Double)?
    var controlPt: (Double, Double)?
    // Offset handle drag
    var offsetDragging = false
    var offsetDragPath: ElementPath?
    var offsetPreview: Double?
    // Editing session
    private var session: TextEditSession?
    /// The clipboard this session copies to and pastes from; a test gives its own.
    var pasteboard: NSPasteboard = .general

    var currentSession: TextEditSession? { session }

    private func buildLayout(_ ctx: ToolContext) -> (PathRender, PathTextLayout)? {
        guard let s = session, s.target == .textPath else { return nil }
        guard pathIsValid(ctx.document, s.path) else { return nil }
        guard case .textPath(let tp) = ctx.document.getElement(s.path) else { return nil }
        let measure = makeMeasurer(family: tp.fontFamily, weight: tp.fontWeight,
                                   style: tp.fontStyle, size: tp.fontSize)
        let lay = layoutPathText(tp.d, content: s.content,
                                 startOffset: tp.startOffset,
                                 fontSize: tp.fontSize, measure: measure)
        let pr = PathRender(d: tp.d, startOffset: tp.startOffset,
                            fontSize: tp.fontSize, fill: tp.fill, stroke: tp.stroke)
        return (pr, lay)
    }

    private func cursorAt(_ ctx: ToolContext, _ x: Double, _ y: Double) -> Int {
        guard let (_, lay) = buildLayout(ctx) else { return 0 }
        return lay.hitTest(x, y)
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

    private func beginSessionExisting(_ ctx: ToolContext, path: ElementPath, elem: Element, cursor: Int) {
        let content: String
        if case .textPath(let tp) = elem { content = tp.content } else { content = "" }
        let s = TextEditSession(path: path, target: .textPath, content: content, insertion: cursor)
        s.blinkEpochMs = nowMs()
        session = s
        ctx.model.currentEditSession = s
        s.sendKey = { [weak self] key, mods in self?.onKeyEvent(ctx, key, mods) ?? false }
        ctx.controller.selectElement(path)
    }

    private func endSession(_ ctx: ToolContext? = nil) {
        // Commit the session's transaction (no-op if none opened). Mirrors Rust
        // type_on_path end_session's commit_txn.
        ctx?.model.commitTxn()
        session?.sendKey = nil
        session = nil
        dragStart = nil
        dragEnd = nil
        controlPt = nil
        ctx?.model.currentEditSession = nil
    }

    private func findSelectedTextPathHandle(_ ctx: ToolContext, _ x: Double, _ y: Double)
        -> (ElementPath, TextPath)? {
        let r = offsetHandleRadius + 2
        for es in ctx.document.selection {
            guard pathIsValid(ctx.document, es.path) else { continue }
            let elem = ctx.document.getElement(es.path)
            if case .textPath(let tp) = elem, !tp.d.isEmpty {
                let (hx, hy) = pathPointAtOffset(tp.d, t: tp.startOffset)
                if abs(x - hx) <= r && abs(y - hy) <= r {
                    return (es.path, tp)
                }
            }
        }
        return nil
    }

    // Convert canvas-widget px -> document coords (view pan + zoom).
    // Path hit-tests and stored geometry are in doc coords; mirrors
    // TypeTool.toDoc and the Rust reference.
    private func toDoc(_ ctx: ToolContext, _ x: Double, _ y: Double) -> (Double, Double) {
        let z = ctx.model.zoomLevel
        if z == 0 { return (x, y) }
        return ((x - ctx.model.viewOffsetX) / z,
                (y - ctx.model.viewOffsetY) / z)
    }

    func onPress(_ ctx: ToolContext, x rawX: Double, y rawY: Double, shift: Bool, alt: Bool) {
        let (x, y) = toDoc(ctx, rawX, rawY)
        // 1) If editing, click that stays on the edited element moves the caret
        if let s = session {
            let editedPath = s.path
            if let (path, _) = ctx.hitTestPathCurve(x, y), path == editedPath {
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
                // Open the session txn; setDocument below joins it, endSession
                // commits. Mirrors Rust begin_session_convert_path's begin_txn.
                ctx.model.beginTxn()
                let startOff = pathClosestOffset(v.d, px: x, py: y)
                let tp = TextPath(d: v.d, content: "", startOffset: startOff,
                                  fontSize: 16.0,
                                  fill: Fill(color: Color(r: 0, g: 0, b: 0)))
                let newDoc = ctx.document.replaceElement(path, with: .textPath(tp))
                ctx.controller.setDocument(newDoc)
                ctx.controller.selectElement(path)
                let s = TextEditSession(path: path, target: .textPath, content: "", insertion: 0)
                s.blinkEpochMs = nowMs()
                session = s
                ctx.model.currentEditSession = s
                s.sendKey = { [weak self] key, mods in self?.onKeyEvent(ctx, key, mods) ?? false }
                ctx.requestUpdate()
            default:
                break
            }
            return
        }
        // 4) Start drag-create
        dragStart = (x, y)
        dragEnd = (x, y)
        controlPt = nil
    }

    func onMove(_ ctx: ToolContext, x rawX: Double, y rawY: Double, shift: Bool, alt: Bool, dragging: Bool) {
        let (x, y) = toDoc(ctx, rawX, rawY)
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
                if case .textPath(let tp) = ctx.document.getElement(path), !tp.d.isEmpty {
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
        if dist > dragThreshold {
            let nx = -dy / dist, ny = dx / dist
            let mx = (sx + x) / 2, my = (sy + y) / 2
            controlPt = (mx + nx * dist * 0.3, my + ny * dist * 0.3)
        }
        ctx.requestUpdate()
    }

    func onRelease(_ ctx: ToolContext, x rawX: Double, y rawY: Double, shift: Bool, alt: Bool) {
        let (x, y) = toDoc(ctx, rawX, rawY)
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
                    let new = TextPath(d: tp.d, content: tp.content, startOffset: newOffset,
                                       fontFamily: tp.fontFamily, fontSize: tp.fontSize,
                                       fontWeight: tp.fontWeight, fontStyle: tp.fontStyle,
                                       textDecoration: tp.textDecoration,
                                       fill: tp.fill, stroke: tp.stroke,
                                       opacity: tp.opacity, transform: tp.transform, locked: tp.locked)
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
        if w <= dragThreshold && h <= dragThreshold {
            controlPt = nil
            return
        }
        // Open the session txn; addElement joins it, endSession commits (one
        // undo step for create + typing). Mirrors Rust begin_session's begin_txn.
        ctx.model.beginTxn()
        let d: [PathCommand]
        if let (cx, cy) = controlPt {
            d = [.moveTo(sx, sy), .curveTo(x1: cx, y1: cy, x2: cx, y2: cy, x: x, y: y)]
        } else {
            d = [.moveTo(sx, sy), .lineTo(x, y)]
        }
        let tp = TextPath(d: d, content: "", startOffset: 0.0,
                          fontSize: 16.0,
                          fill: Fill(color: Color(r: 0, g: 0, b: 0)))
        ctx.controller.addElement(.textPath(tp))
        let doc = ctx.document
        let li = doc.selectedLayer
        let ci = doc.layers[li].children.count - 1
        let path: ElementPath = [li, ci]
        ctx.controller.selectElement(path)
        let s = TextEditSession(path: path, target: .textPath, content: "", insertion: 0)
        s.blinkEpochMs = nowMs()
        session = s
        ctx.model.currentEditSession = s
        s.sendKey = { [weak self] key, mods in self?.onKeyEvent(ctx, key, mods) ?? false }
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
        let spliced = { [pasteboard] (tspans: [Tspan]) -> [Tspan]? in
            s.tryPasteTspans(tspans, text: text)
                ?? richClipboardReadTspans(pasteboard: pasteboard).map { insertTspansAt(tspans, charPos: s.insertion, $0) }
        }
        let elemTspans = currentElementTspans(ctx)
        // Rich-paste preference: session-scoped clipboard, then the
        // multi-format OS pasteboard, then flat insert.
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
        // Joins the session transaction (callers ensureSnapshot first).
        ctx.model.setDocument(ctx.model.document.replaceElement(path, with: newElem))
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
                ensureSnapshot(ctx)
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
                _ = pasteText(ctx, text)
                bump(); ctx.requestUpdate()
            }
            return true
        }
        switch key {
        case "Escape":
            endSession(ctx); ctx.requestUpdate(); return true
        case "Backspace":
            ensureSnapshot(ctx); s.backspace()
            bump(); syncToModel(ctx); ctx.requestUpdate(); return true
        case "Delete":
            ensureSnapshot(ctx); s.deleteForward()
            bump(); syncToModel(ctx); ctx.requestUpdate(); return true
        case "ArrowLeft":
            s.setInsertion(s.insertion - 1, extend: mods.shift)
            bump(); ctx.requestUpdate(); return true
        case "ArrowRight":
            s.setInsertion(s.insertion + 1, extend: mods.shift)
            bump(); ctx.requestUpdate(); return true
        case "Home":
            s.setInsertion(0, extend: mods.shift)
            bump(); ctx.requestUpdate(); return true
        case "End":
            s.setInsertion(s.content.count, extend: mods.shift)
            bump(); ctx.requestUpdate(); return true
        default:
            if key.count == 1 && !cmd {
                ensureSnapshot(ctx); s.insert(key)
                bump(); syncToModel(ctx); ctx.requestUpdate(); return true
            }
            return false
        }
    }

    func drawOverlay(_ ctx: ToolContext, _ cgCtx: CGContext) {
        // The canvas runs drawOverlay in screen space (post-transform). Our
        // geometry (drag rect from doc-converted onPress/onMove, path handle,
        // caret/selection from the doc-space layout) is in document coords, so
        // map each point doc -> screen here — otherwise it drifts under
        // zoom/pan. Mirrors TypeTool.drawOverlay and the Rust reference.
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

        // Offset handle for selected TextPath elements
        for es in ctx.document.selection {
            guard pathIsValid(ctx.document, es.path) else { continue }
            let elem = ctx.document.getElement(es.path)
            guard case .textPath(let tp) = elem, !tp.d.isEmpty else { continue }
            let offset: Double
            if offsetDragging, offsetDragPath == es.path, let preview = offsetPreview {
                offset = preview
            } else {
                offset = tp.startOffset
            }
            let (hx, hy) = pathPointAtOffset(tp.d, t: offset)
            let r = offsetHandleRadius
            cgCtx.setLineWidth(1.5)
            cgCtx.move(to: sp(hx, hy - r))
            cgCtx.addLine(to: sp(hx + r, hy))
            cgCtx.addLine(to: sp(hx, hy + r))
            cgCtx.addLine(to: sp(hx - r, hy))
            cgCtx.closePath()
            cgCtx.setFillColor(CGColor(red: 1.0, green: 0.78, blue: 0.31, alpha: 1.0))
            cgCtx.fillPath()
            cgCtx.move(to: sp(hx, hy - r))
            cgCtx.addLine(to: sp(hx + r, hy))
            cgCtx.addLine(to: sp(hx, hy + r))
            cgCtx.addLine(to: sp(hx - r, hy))
            cgCtx.closePath()
            cgCtx.setStrokeColor(CGColor(red: 1.0, green: 0.55, blue: 0.0, alpha: 1.0))
            cgCtx.strokePath()
        }

        // Editing overlay: selection highlight + caret
        guard let s = session, let (pr, lay) = buildLayout(ctx) else { return }

        if s.hasSelection {
            let (lo, hi) = s.selectionRange
            cgCtx.setFillColor(CGColor(red: 0.529, green: 0.808, blue: 0.980, alpha: 0.45))
            for g in lay.glyphs where g.idx >= lo && g.idx < hi && !g.overflow {
                let half = g.width / 2
                let h = pr.fontSize
                let bx = g.cx - cos(g.angle) * half
                let by = g.cy - sin(g.angle) * half
                let ax = g.cx + cos(g.angle) * half
                let ay = g.cy + sin(g.angle) * half
                let nx = -sin(g.angle) * (h / 2)
                let ny = cos(g.angle) * (h / 2)
                cgCtx.move(to: sp(bx + nx, by + ny))
                cgCtx.addLine(to: sp(ax + nx, ay + ny))
                cgCtx.addLine(to: sp(ax - nx, ay - ny))
                cgCtx.addLine(to: sp(bx - nx, by - ny))
                cgCtx.closePath()
                cgCtx.fillPath()
            }
        }

        if cursorVisible(s.blinkEpochMs), let (cx, cy, angle) = lay.cursorPos(s.insertion) {
            let h = pr.fontSize
            let nx = -sin(angle), ny = cos(angle)
            let color: Color
            if let f = pr.fill { color = f.color }
            else if let st = pr.stroke { color = st.color }
            else { color = Color(r: 0, g: 0, b: 0) }
            let (cr, cg, cb, _) = color.toRgba()
            cgCtx.setStrokeColor(CGColor(red: cr, green: cg, blue: cb, alpha: 1.0))
            cgCtx.setLineWidth(1.5)
            cgCtx.move(to: sp(cx + nx * (h * 0.7), cy + ny * (h * 0.7)))
            cgCtx.addLine(to: sp(cx - nx * (h * 0.2), cy - ny * (h * 0.2)))
            cgCtx.strokePath()
        }
    }
}
