import Testing
@testable import JasLib

// Mirrors `text_edit_test.py`, `text_edit_test.ml`, and the unit tests
// in `jas_dioxus/src/tools/text_edit.rs`.

private func session(_ content: String) -> TextEditSession {
    TextEditSession(path: [0, 0], target: .text, content: content, insertion: 0)
}

@Test func newSessionHasCaretAtInsertion() {
    let s = TextEditSession(path: [0, 0], target: .text, content: "abc", insertion: 2)
    #expect(s.insertion == 2)
    #expect(s.anchor == 2)
    #expect(!s.hasSelection)
}

@Test func insertAtCaretAdvancesPosition() {
    let s = session("hello")
    s.setInsertion(5, extend: false)
    s.insert(" world")
    #expect(s.content == "hello world")
    #expect(s.insertion == 11)
}

@Test func insertReplacesSelection() {
    let s = session("hello")
    s.setInsertion(0, extend: false)
    s.setInsertion(5, extend: true)
    s.insert("hi")
    #expect(s.content == "hi")
    #expect(s.insertion == 2)
    #expect(!s.hasSelection)
}

@Test func backspaceDeletesCharBeforeCursor() {
    let s = session("hello")
    s.setInsertion(5, extend: false)
    s.backspace()
    #expect(s.content == "hell")
    #expect(s.insertion == 4)
}

@Test func backspaceAtStartIsNoop() {
    let s = session("hi")
    s.setInsertion(0, extend: false)
    s.backspace()
    #expect(s.content == "hi")
}

@Test func backspaceWithSelectionDeletesRange() {
    let s = session("hello")
    s.setInsertion(1, extend: false)
    s.setInsertion(4, extend: true)
    s.backspace()
    #expect(s.content == "ho")
    #expect(s.insertion == 1)
}

@Test func deleteForwardRemovesCharAfter() {
    let s = session("hello")
    s.setInsertion(0, extend: false)
    s.deleteForward()
    #expect(s.content == "ello")
}

@Test func deleteForwardAtEndIsNoop() {
    let s = session("hi")
    s.setInsertion(2, extend: false)
    s.deleteForward()
    #expect(s.content == "hi")
}

@Test func selectAllExtendsToFullContent() {
    let s = session("hello")
    s.selectAll()
    let (lo, hi) = s.selectionRange
    #expect(lo == 0 && hi == 5)
}

@Test func copySelectionReturnsSubstring() {
    let s = session("hello")
    s.setInsertion(1, extend: false)
    s.setInsertion(4, extend: true)
    #expect(s.copySelection() == "ell")
}

@Test func copyWithNoSelectionReturnsNil() {
    let s = session("hello")
    #expect(s.copySelection() == nil)
}

@Test func undoRestoresPreviousState() {
    let s = session("")
    s.insert("a")
    s.insert("b")
    #expect(s.content == "ab")
    s.undo()
    #expect(s.content == "a")
    s.undo()
    #expect(s.content == "")
}

@Test func redoReplaysUndoneState() {
    let s = session("")
    s.insert("a")
    s.undo()
    s.redo()
    #expect(s.content == "a")
}

@Test func newEditClearsRedo() {
    let s = session("")
    s.insert("a")
    s.undo()
    s.insert("b")
    s.redo()
    #expect(s.content == "b")
}

@Test func setInsertionClampsPastEnd() {
    let s = session("hi")
    s.setInsertion(99, extend: false)
    #expect(s.insertion == 2)
    #expect(s.anchor == 2)
}

@Test func extendSelectionKeepsAnchor() {
    let s = session("hello")
    s.setInsertion(2, extend: false)
    s.setInsertion(4, extend: true)
    #expect(s.hasSelection)
    #expect(s.anchor == 2)
    #expect(s.insertion == 4)
    let (lo, hi) = s.selectionRange
    #expect(lo == 2 && hi == 4)
}

@Test func reverseSelectionOrdersRange() {
    let s = session("hello")
    s.setInsertion(4, extend: false)
    s.setInsertion(1, extend: true)
    let (lo, hi) = s.selectionRange
    #expect(lo == 1 && hi == 4)
}

@Test func selectAllThenInsertReplacesEverything() {
    let s = session("hello")
    s.selectAll()
    s.insert("X")
    #expect(s.content == "X")
    #expect(s.insertion == 1)
    #expect(!s.hasSelection)
}

@Test func multiUndoRedoWalksHistory() {
    let s = session("")
    s.insert("a")
    s.insert("b")
    s.insert("c")
    #expect(s.content == "abc")
    s.undo(); s.undo()
    #expect(s.content == "a")
    s.redo()
    #expect(s.content == "ab")
    s.redo()
    #expect(s.content == "abc")
}

@Test func undoAtBottomOfStackIsNoop() {
    let s = session("hi")
    s.undo()
    #expect(s.content == "hi")
}

@Test func deleteForwardWithSelectionDeletesRange() {
    let s = session("hello")
    s.setInsertion(1, extend: false)
    s.setInsertion(4, extend: true)
    s.deleteForward()
    #expect(s.content == "ho")
}

// Multibyte (Swift Character) handling — Swift uses extended grapheme
// clusters, so 'é' is a single Character regardless of underlying bytes.

@Test func insertHandlesMultibyteContent() {
    let s = session("aéb")
    s.setInsertion(2, extend: false)
    s.insert("X")
    #expect(s.content == "aéXb")
}

@Test func copySelectionHandlesMultibyte() {
    let s = session("aéb")
    s.setInsertion(0, extend: false)
    s.setInsertion(2, extend: true)
    #expect(s.copySelection() == "aé")
}

// MARK: - applyToDocument

@Test func applyToDocumentReturnsNilOnStalePath() {
    let s = session("X")
    let doc = Document()  // empty: path [0, 0] does not resolve
    #expect(s.applyToDocument(doc) == nil)
}

/// A letter typed at the end of the first of two paragraphs, with bold chosen
/// for it: both keep their markers, and so what the Paragraph panel gave them
/// (TSPAN.md, Merge adjacent equal). Twin: Rust
/// `typing_leaves_each_paragraph_its_own_formatting`.
@Test func typingLeavesEachParagraphItsOwnFormatting() throws {
    func marker(_ id: UInt32, _ align: String) -> Tspan { Tspan(id: id, jasRole: "paragraph", jasLeftIndent: 20, textAlign: align) }
    let text = Text(x: 0, y: 0, tspans: [marker(0, "justify"), Tspan(id: 1, content: "one"), marker(2, "center"), Tspan(id: 3, content: "two")],
                    fontFamily: "sans-serif", fontSize: 16, width: 200, height: 100)
    let s = TextEditSession(path: [0, 0], target: .text, content: "onetwo", insertion: 3)
    s.setPendingOverride(Tspan(id: 0, content: "", fontWeight: "bold"))
    s.insert("X")
    let doc = try #require(s.applyToDocument(Document(layers: [Layer(name: "Layer", children: [.text(text)])])))
    guard case .text(let typed) = doc.getElement([0, 0]) else { Issue.record("no text"); return }
    #expect(typed.tspans.map(\.content) == ["", "one", "X", "", "two"])
    #expect(typed.tspans.map(\.textAlign) == ["justify", nil, nil, "center", nil])
    #expect(typed.tspans.map(\.jasLeftIndent) == [20, nil, nil, 20, nil])
    #expect(typed.tspans.map(\.fontWeight) == [nil, nil, "bold", nil, nil])
}

@Test func applyToDocumentWritesContentBack() {
    let layer = Layer(name: "L", children: [.text(emptyTextElem(x: 0, y: 0, width: 0, height: 0))])
    let doc = Document(layers: [layer])
    let s = session("")
    s.insert("hi")
    let newDoc = s.applyToDocument(doc)
    #expect(newDoc != nil)
    if let nd = newDoc, case .text(let t) = nd.layers[0].children[0] {
        #expect(t.content == "hi")
    } else {
        Issue.record("Expected text element with updated content")
    }
}

// MARK: - session-scoped tspan clipboard

@Test func copySelectionWithTspansCapturesAndReturnsFlat() {
    let elementTspans = [
        Tspan(id: 0, content: "foo"),
        Tspan(id: 1, content: "bar", fontWeight: "bold"),
    ]
    let s = TextEditSession(path: [0, 0], target: .text,
                             content: "foobar", insertion: 0)
    s.setInsertion(1, extend: false)
    s.setInsertion(5, extend: true) // select "ooba"
    let flat = s.copySelectionWithTspans(elementTspans)
    #expect(flat == "ooba")
    guard let (savedFlat, saved) = s.tspanClipboard else {
        Issue.record("clipboard should be populated"); return
    }
    #expect(savedFlat == "ooba")
    #expect(saved.count == 2)
    #expect(saved[0].content == "oo")
    #expect(saved[0].fontWeight == nil)
    #expect(saved[1].content == "ba")
    #expect(saved[1].fontWeight == "bold")
}

@Test func tryPasteTspansMatchesClipboardAndSplices() {
    let elementTspans = [Tspan(id: 0, content: "foo")]
    let s = TextEditSession(path: [0, 0], target: .text,
                             content: "foo", insertion: 0)
    s.tspanClipboard = (
        flat: "X",
        tspans: [Tspan(id: 0, content: "X", fontWeight: "bold")]
    )
    s.setInsertion(1, extend: false)
    guard let result = s.tryPasteTspans(elementTspans, text: "X") else {
        Issue.record("expected paste result"); return
    }
    #expect(result.count == 3)
    #expect(result[0].content == "f")
    #expect(result[1].content == "X")
    #expect(result[1].fontWeight == "bold")
    #expect(result[2].content == "oo")
}

@Test func tryPasteTspansReturnsNilWhenTextDoesntMatch() {
    let elementTspans = [Tspan(id: 0, content: "foo")]
    let s = TextEditSession(path: [0, 0], target: .text,
                             content: "foo", insertion: 0)
    s.tspanClipboard = (flat: "X", tspans: [])
    #expect(s.tryPasteTspans(elementTspans, text: "DIFFERENT") == nil)
}

// MARK: - caret affinity

@Test func newSessionCaretHasLeftAffinity() {
    let s = session("abc")
    #expect(s.caretAffinity == .left)
}

@Test func insertionTspanPosLeftDefaultAtBoundary() {
    let tspans = [
        Tspan(id: 0, content: "foo"),
        Tspan(id: 1, content: "bar", fontWeight: "bold"),
    ]
    let s = session("foobar")
    s.setInsertion(3, extend: false)
    #expect(s.caretAffinity == .left)
    let pos = s.insertionTspanPos(tspans)
    #expect(pos.tspanIdx == 0 && pos.offset == 3)
}

@Test func setInsertionWithAffinityRightCrossesBoundary() {
    let tspans = [
        Tspan(id: 0, content: "foo"),
        Tspan(id: 1, content: "bar", fontWeight: "bold"),
    ]
    let s = session("foobar")
    s.setInsertion(3, affinity: .right, extend: false)
    #expect(s.caretAffinity == .right)
    let pos = s.insertionTspanPos(tspans)
    #expect(pos.tspanIdx == 1 && pos.offset == 0)
}

@Test func anchorTspanPosUsesCaretAffinity() {
    let tspans = [
        Tspan(id: 0, content: "foo"),
        Tspan(id: 1, content: "bar"),
    ]
    let s = session("foobar")
    s.setInsertion(3, extend: false)
    s.setInsertion(5, affinity: .right, extend: true)
    let anchor = s.anchorTspanPos(tspans)
    #expect(anchor.tspanIdx == 1 && anchor.offset == 0)
    let caret = s.insertionTspanPos(tspans)
    #expect(caret.tspanIdx == 1 && caret.offset == 2)
}

// MARK: - next-typed-character state

private func boldPending() -> Tspan {
    Tspan(fontWeight: "bold")
}

@Test func setPendingOverrideCapturesAnchorAtInsertion() {
    let s = session("hello")
    s.setInsertion(3, extend: false)
    s.setPendingOverride(boldPending())
    #expect(s.hasPendingOverride)
    #expect(s.pendingCharStart == 3)
}

@Test func setPendingOverrideMergesAcrossCalls() {
    let s = session("hello")
    s.setPendingOverride(boldPending())
    s.setPendingOverride(Tspan(fontStyle: "italic"))
    let p = s.pendingOverride!
    #expect(p.fontWeight == "bold")
    #expect(p.fontStyle == "italic")
    // Anchor is not moved by the second call.
    #expect(s.pendingCharStart == 0)
}

@Test func setInsertionToDifferentPositionClearsPending() {
    let s = session("hello")
    s.setInsertion(3, extend: false)
    s.setPendingOverride(boldPending())
    s.setInsertion(2, extend: false)
    #expect(!s.hasPendingOverride)
}

@Test func setInsertionSamePositionPreservesPending() {
    let s = session("hello")
    s.setInsertion(3, extend: false)
    s.setPendingOverride(boldPending())
    s.setInsertion(3, extend: false)
    #expect(s.hasPendingOverride)
}

@Test func setInsertionExtendPreservesPending() {
    let s = session("hello")
    s.setInsertion(3, extend: false)
    s.setPendingOverride(boldPending())
    s.setInsertion(4, extend: true)
    #expect(s.hasPendingOverride)
}

@Test func undoClearsPending() {
    let s = session("hello")
    s.insert("X")
    s.setPendingOverride(boldPending())
    s.undo()
    #expect(!s.hasPendingOverride)
}

@Test func applyToDocumentWritesOverrideToTypedRange() {
    let layer = Layer(name: "L", children: [
        .text(emptyTextElem(x: 0, y: 0, width: 0, height: 0)),
    ])
    // Pre-seed with content "hello" in a single plain tspan.
    var doc = Document(layers: [layer])
    if case .text(let t0) = doc.layers[0].children[0] {
        let t1 = t0.withTspans([Tspan(content: "hello")])
        doc = doc.replaceElement([0, 0], with: .text(t1))
    }
    let s = TextEditSession(path: [0, 0], target: .text,
                             content: "hello", insertion: 5)
    s.setPendingOverride(boldPending())
    s.insert("X")
    let newDoc = s.applyToDocument(doc)!
    guard case .text(let t) = newDoc.layers[0].children[0] else {
        Issue.record("expected Text"); return
    }
    #expect(t.tspans.count == 2)
    #expect(t.tspans[0].content == "hello")
    #expect(t.tspans[0].fontWeight == nil)
    #expect(t.tspans[1].content == "X")
    #expect(t.tspans[1].fontWeight == "bold")
}

@Test func applyWithNoPendingIsPassthrough() {
    let layer = Layer(name: "L", children: [
        .text(emptyTextElem(x: 0, y: 0, width: 0, height: 0)),
    ])
    var doc = Document(layers: [layer])
    if case .text(let t0) = doc.layers[0].children[0] {
        let t1 = t0.withTspans([Tspan(content: "hello")])
        doc = doc.replaceElement([0, 0], with: .text(t1))
    }
    let s = TextEditSession(path: [0, 0], target: .text,
                             content: "hello", insertion: 5)
    s.insert("X")
    let newDoc = s.applyToDocument(doc)!
    guard case .text(let t) = newDoc.layers[0].children[0] else {
        Issue.record("expected Text"); return
    }
    #expect(t.tspans.count == 1)
    #expect(t.tspans[0].content == "helloX")
    #expect(t.tspans[0].fontWeight == nil)
}

@Test func pendingAppliesToMultiCharRun() {
    let layer = Layer(name: "L", children: [
        .text(emptyTextElem(x: 0, y: 0, width: 0, height: 0)),
    ])
    var doc = Document(layers: [layer])
    if case .text(let t0) = doc.layers[0].children[0] {
        let t1 = t0.withTspans([Tspan(content: "hi")])
        doc = doc.replaceElement([0, 0], with: .text(t1))
    }
    let s = TextEditSession(path: [0, 0], target: .text,
                             content: "hi", insertion: 2)
    s.setPendingOverride(boldPending())
    s.insert("a")
    s.insert("b")
    s.insert("c")
    let newDoc = s.applyToDocument(doc)!
    guard case .text(let t) = newDoc.layers[0].children[0] else {
        Issue.record("expected Text"); return
    }
    #expect(t.tspans.count == 2)
    #expect(t.tspans[0].content == "hi")
    #expect(t.tspans[1].content == "abc")
    #expect(t.tspans[1].fontWeight == "bold")
}

@Test func mergeTspanOverridesCopiesOnlySomeFields() {
    let target = Tspan(content: "hi",
                       fontStyle: "italic",   // should survive
                       fontWeight: "normal")  // should be overwritten
    let source = Tspan(fontWeight: "bold")
    let merged = mergeTspanOverrides(target, source)
    #expect(merged.content == "hi")
    #expect(merged.fontWeight == "bold")
    #expect(merged.fontStyle == "italic")
}

// MARK: - Row 636: scalar-indexed edit session ranges (decomposed accents & ZWJ emoji)

private func row636ToolContext(model: Model, ctrl: Controller) -> ToolContext {
    ToolContext(
        model: model,
        controller: ctrl,
        hitTestSelection: { _ in false },
        hitTestHandle: { _ in nil },
        hitTestText: { _ in nil },
        hitTestPathCurve: { _, _ in
            guard pathIsValid(model.document, [0, 0]) else { return nil }
            return ([0, 0], model.document.getElement([0, 0]))
        },
        requestUpdate: {},
        drawElementOverlay: { _, _, _ in }
    )
}

@MainActor @Test func row636DecomposedAccentLastLetterBoldAndColor() throws {
    let content = "ae\u{0301}b c" // 6 Unicode scalars, 5 grapheme clusters
    let model = Model()
    let elem = Element.text(Text(
        x: 20, y: 40, tspans: [Tspan(id: 1, content: content)],
        fontFamily: "Arial", fontSize: 20, fontWeight: "normal", fontStyle: "normal",
        fill: Fill(color: Color(r: 0, g: 0, b: 0))))
    model.setDocumentForTest(Document(
        layers: [Layer(name: "Layer", children: [elem])],
        selectedLayer: 0,
        selection: [ElementSelection(path: [0, 0])]))
    let ctrl = Controller(model: model)
    let ctx = row636ToolContext(model: model, ctrl: ctrl)
    let tool = TypeTool()
    tool.onPress(ctx, x: 25, y: 45, shift: false, alt: false)
    tool.onRelease(ctx, x: 25, y: 45, shift: false, alt: false)
    #expect(tool.onKeyEvent(ctx, "End", KeyMods()))
    #expect(tool.onKeyEvent(ctx, "ArrowLeft", KeyMods(shift: true)))
    let session = try #require(model.currentEditSession)
    #expect(session.copySelection() == "c")
    #expect(session.selectionRange == (5, 6))

    // Apply Bold through the Character panel route.
    model.stateStore.initPanel("character_panel_content", defaults: [
        "font_family": "Arial", "style_name": "Bold", "font_size": 20.0,
        "underline": false, "strikethrough": false, "all_caps": false, "small_caps": false,
        "superscript": false, "subscript": false, "baseline_shift": 0.0,
        "leading": 24.0, "tracking": 0.0, "kerning": "Auto",
        "horizontal_scale": 100.0, "vertical_scale": 100.0, "rotation": 0.0,
        "language": "English", "anti_alias": "Sharp",
    ])
    applyCharacterPanelToSelection(store: model.stateStore, controller: ctrl, edited: "style_name")

    // Apply a colour to the exact same session selectionRange via tspan range split.
    let red = TspanFill.paint(Fill(color: Color(r: 1, g: 0, b: 0)))
    let (lo, hi) = session.selectionRange
    guard case .text(let afterBold) = model.document.getElement([0, 0]) else {
        Issue.record("expected Text"); return
    }
    let coloredTspans = applyOverridesToTspanRange(
        afterBold.tspans, charStart: lo, charEnd: hi,
        overrides: Tspan(id: 0, content: "", fill: red),
        elem: .text(afterBold))
    model.setDocumentForTest(model.document.replaceElement([0, 0], with: .text(afterBold.withTspans(coloredTspans))))

    guard case .text(let finalText) = model.document.getElement([0, 0]) else {
        Issue.record("expected Text"); return
    }
    #expect(finalText.tspans.map(\.content) == ["ae\u{0301}b ", "c"])
    #expect(finalText.tspans[0].fontWeight == nil)
    #expect(finalText.tspans[0].fill == nil)
    #expect(finalText.tspans[1].fontWeight == "bold")
    #expect(finalText.tspans[1].fill == red)

    // Character panel sync reads Bold for the selected last letter.
    let live = try #require(characterPanelLiveOverrides(model: model))
    #expect(live["style_name"] as? String == "Bold")
}

@MainActor @Test func row636MultiScalarEmojiSelectionBoldAndColor() throws {
    let emoji = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}" // 5 Unicode scalars, 1 grapheme cluster
    let content = "a\(emoji)b" // 7 Unicode scalars, 3 grapheme clusters
    let model = Model()
    let elem = Element.text(Text(
        x: 20, y: 40, tspans: [Tspan(id: 1, content: content)],
        fontFamily: "Arial", fontSize: 20, fontWeight: "normal", fontStyle: "normal",
        fill: Fill(color: Color(r: 0, g: 0, b: 0))))
    model.setDocumentForTest(Document(
        layers: [Layer(name: "Layer", children: [elem])],
        selectedLayer: 0,
        selection: [ElementSelection(path: [0, 0])]))
    let ctrl = Controller(model: model)
    let ctx = row636ToolContext(model: model, ctrl: ctrl)
    let tool = TypeTool()
    tool.onPress(ctx, x: 25, y: 45, shift: false, alt: false)
    tool.onRelease(ctx, x: 25, y: 45, shift: false, alt: false)

    // 1. Select the last letter "b" via End + Shift+ArrowLeft.
    #expect(tool.onKeyEvent(ctx, "End", KeyMods()))
    #expect(tool.onKeyEvent(ctx, "ArrowLeft", KeyMods(shift: true)))
    let session = try #require(model.currentEditSession)
    #expect(session.copySelection() == "b")
    #expect(session.selectionRange == (6, 7))

    model.stateStore.initPanel("character_panel_content", defaults: [
        "font_family": "Arial", "style_name": "Bold", "font_size": 20.0,
        "underline": false, "strikethrough": false, "all_caps": false, "small_caps": false,
        "superscript": false, "subscript": false, "baseline_shift": 0.0,
        "leading": 24.0, "tracking": 0.0, "kerning": "Auto",
        "horizontal_scale": 100.0, "vertical_scale": 100.0, "rotation": 0.0,
        "language": "English", "anti_alias": "Sharp",
    ])
    applyCharacterPanelToSelection(store: model.stateStore, controller: ctrl, edited: "style_name")
    guard case .text(let afterB) = model.document.getElement([0, 0]) else {
        Issue.record("expected Text"); return
    }
    #expect(afterB.tspans.map(\.content) == ["a\(emoji)", "b"])
    #expect(afterB.tspans[0].fontWeight == nil)
    #expect(afterB.tspans[1].fontWeight == "bold")

    // 2. Select the multi-scalar emoji itself via Home -> ArrowRight -> Shift+ArrowRight.
    #expect(tool.onKeyEvent(ctx, "Home", KeyMods()))
    #expect(tool.onKeyEvent(ctx, "ArrowRight", KeyMods()))
    #expect(tool.onKeyEvent(ctx, "ArrowRight", KeyMods(shift: true)))
    #expect(session.copySelection() == emoji)
    #expect(session.selectionRange == (1, 6))
    let blue = TspanFill.paint(Fill(color: Color(r: 0, g: 0, b: 1)))
    let (eLo, eHi) = session.selectionRange
    let coloredEmoji = applyOverridesToTspanRange(
        afterB.tspans, charStart: eLo, charEnd: eHi,
        overrides: Tspan(id: 0, content: "", fill: blue),
        elem: .text(afterB))
    #expect(coloredEmoji.map(\.content) == ["a", emoji, "b"])
    #expect(coloredEmoji[0].fill == nil)
    #expect(coloredEmoji[1].fill == blue)
    #expect(coloredEmoji[2].fill == nil && coloredEmoji[2].fontWeight == "bold")
}

@MainActor @Test func row636TypeOnPathAndPendingOverrideUseScalarOffsets() throws {
    let content = "ae\u{0301}b c"
    // Pending override typed after decomposed accent lands on the new letter alone.
    let text = Text(x: 0, y: 0, tspans: [Tspan(id: 0, content: content)],
                    fontFamily: "Arial", fontSize: 16)
    let doc0 = Document(layers: [Layer(name: "L", children: [.text(text)])])
    let s = TextEditSession(path: [0, 0], target: .text, content: content, insertion: content.unicodeScalars.count)
    s.setPendingOverride(Tspan(id: 0, content: "", fontWeight: "bold"))
    s.insert("Z")
    let doc1 = try #require(s.applyToDocument(doc0))
    guard case .text(let typed) = doc1.getElement([0, 0]) else { Issue.record("no text"); return }
    #expect(typed.tspans.map(\.content) == [content, "Z"])
    #expect(typed.tspans[0].fontWeight == nil)
    #expect(typed.tspans[1].fontWeight == "bold")

    // TypeOnPathTool: End + Shift+ArrowLeft selects "c" at scalar range (5, 6).
    let tp = TextPath(d: [.moveTo(0, 50), .lineTo(300, 50)], content: content, fontSize: 20,
                      fill: Fill(color: Color(r: 0, g: 0, b: 0)))
    let model = Model()
    model.setDocumentForTest(Document(
        layers: [Layer(name: "L", children: [.textPath(tp)])],
        selectedLayer: 0,
        selection: [ElementSelection(path: [0, 0])]))
    let ctrl = Controller(model: model)
    let ctx = row636ToolContext(model: model, ctrl: ctrl)
    let pathTool = TypeOnPathTool()
    pathTool.onPress(ctx, x: 10, y: 50, shift: false, alt: false)
    pathTool.onRelease(ctx, x: 10, y: 50, shift: false, alt: false)
    #expect(pathTool.onKeyEvent(ctx, "End", KeyMods()))
    #expect(pathTool.onKeyEvent(ctx, "ArrowLeft", KeyMods(shift: true)))
    let ps = try #require(model.currentEditSession)
    #expect(ps.copySelection() == "c")
    #expect(ps.selectionRange == (5, 6))
}

/// Rows 625 and 636 together: in capitals `ß` is drawn as two letters, and an accent
/// typed apart is two scalars and one letter. Every door of the type tool goes through both.

@MainActor @Test func aLetterDrawnAsTwoBesideAnAccentTypedApart() throws {
    let content = "ße\u{301}a\nße\u{301}a" // drawn SSÉA over SSÉA; the second line starts at scalar 5
    let model = Model()
    let elem = Element.text(Text(
        x: 20, y: 40, tspans: [Tspan(id: 1, content: content)],
        fontFamily: "Courier New", fontSize: 40, textTransform: "uppercase",
        fill: Fill(color: Color(r: 0, g: 0, b: 0))))
    model.setDocumentForTest(Document(layers: [Layer(name: "Layer", children: [elem])], selectedLayer: 0,
                                      selection: [ElementSelection(path: [0, 0])]))
    let ctx = row636ToolContext(model: model, ctrl: Controller(model: model))
    let tool = TypeTool()
    tool.onPress(ctx, x: 25, y: 50, shift: false, alt: false)
    tool.onRelease(ctx, x: 25, y: 50, shift: false, alt: false)
    let session = try #require(model.currentEditSession)
    func key(_ k: String) -> Int { _ = tool.onKeyEvent(ctx, k, KeyMods()); return session.insertion }
    #expect(key("Home") == 0)
    #expect(key("End") == 4)
    #expect(key("ArrowLeft") == 3)
    let top = try #require(tool.caret(ctx)).top
    #expect(key("ArrowDown") == 8)
    let below = try #require(tool.caret(ctx)).top
    #expect(abs(below.0 - top.0) < 0.01, "the caret stands after the same letter one line down")
    #expect(key("ArrowUp") == 3)
    #expect(key("ArrowLeft") == 1)
    let before = try #require(tool.caret(ctx)).top
    // A letter of Courier is as wide as any other: SS is two of them, the accent none.
    #expect(abs((top.0 - before.0) * 2 - (before.0 - 20)) < 0.01, "\(before.0) and \(top.0)")
    // A press where the caret stood finds the same place again.
    #expect(tool.cursorAt(ctx, top.0 + 1, 50) == 3 && tool.cursorAt(ctx, before.0 + 1, 50) == 1)
}

@MainActor @Test func row636GraphemeMappingInsertDeleteArrowAndCaret() throws {
    let textStr = "e\u{0301}ab" // 4 Unicode scalars: [0..2]="é", [2]="a", [3]="b" (3 graphemes)
    let map = CaseMap(tspans: [Tspan(id: 0, content: textStr)], textTransform: "none", fontVariant: "normal")
    #expect((0...4).map(map.toDrawn) == [0, 0, 1, 2, 3])

    // insert advances by scalar count; backspace & deleteForward delete whole grapheme clusters.
    let s = TextEditSession(path: [0, 0], target: .text, content: "", insertion: 0)
    s.insert("e\u{0301}")
    #expect(s.insertion == 2)
    s.insert("x")
    #expect(s.content == "e\u{0301}x" && s.insertion == 3)
    s.setInsertion(2, extend: false)
    s.backspace()
    #expect(s.content == "x" && s.insertion == 0)
    s.insert("e\u{0301}")
    #expect(s.content == "e\u{0301}x" && s.insertion == 2)
    s.setInsertion(0, extend: false)
    s.deleteForward()
    #expect(s.content == "x" && s.insertion == 0)

    // TypeTool: ArrowLeft crosses whole multi-scalar cluster; caret uses grapheme index.
    let elem = Element.text(Text(
        x: 20, y: 40, tspans: [Tspan(id: 1, content: textStr)],
        fontFamily: "Arial", fontSize: 20, fontWeight: "normal", fontStyle: "normal",
        fill: Fill(color: Color(r: 0, g: 0, b: 0))))
    let model = Model()
    model.setDocumentForTest(Document(
        layers: [Layer(name: "L", children: [elem])],
        selectedLayer: 0,
        selection: [ElementSelection(path: [0, 0])]))
    let ctrl = Controller(model: model)
    let ctx = row636ToolContext(model: model, ctrl: ctrl)
    let tool = TypeTool()
    tool.onPress(ctx, x: 25, y: 45, shift: false, alt: false)
    tool.onRelease(ctx, x: 25, y: 45, shift: false, alt: false)
    let ts = try #require(model.currentEditSession)

    // Place caret at scalar 2 (between "é" and "a", i.e. grapheme 1).
    ts.setInsertion(2, extend: false)
    let cAtScalar2 = try #require(tool.caret(ctx))
    ts.setInsertion(3, extend: false)
    let cAtScalar3 = try #require(tool.caret(ctx))
    #expect(cAtScalar2.top.0 < cAtScalar3.top.0 - 1.0)
    // Verify caret at scalar 2 matches caretLine at grapheme 1 (not grapheme 2).
    ts.setInsertion(2, extend: false)
    let rawT = Text(
        x: 20, y: 40, tspans: [Tspan(id: 1, content: textStr)],
        fontFamily: "Arial", fontSize: 20, fontWeight: "normal", fontStyle: "normal")
    let lay = textAsDrawn(rawT).layout
    let expectedX = 20.0 + lay.cursorXY(1).0
    #expect(abs(cAtScalar2.top.0 - expectedX) < 0.01)

    // ArrowLeft from scalar 2 jumps to scalar 0 (skipping both scalars of "é").
    #expect(tool.onKeyEvent(ctx, "ArrowLeft", KeyMods()))
    #expect(ts.insertion == 0)
}

@Test func row861InsertNormalizesSoftReturnsAndCrlf() {
    let s = session("ab")
    s.setInsertion(1, extend: false)
    s.insert("1\u{000B}2\u{2028}3\u{000C}4\r\n5\r6\u{2029}7\u{0085}8")
    let expected = "a1\n2\n3\n4\n5\n6\n7\n8b"
    #expect(s.content.utf8.elementsEqual(expected.utf8))
    #expect(s.insertion == 16)
    #expect(s.anchor == 16)
}
