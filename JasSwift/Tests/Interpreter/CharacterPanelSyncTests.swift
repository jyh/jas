import Foundation
import Testing
@testable import JasLib

// MARK: - Selection → Character panel live overrides

@Test func characterPanelLiveOverridesEmpty() {
    let model = Model()
    // No selection, no overrides.
    #expect(characterPanelLiveOverrides(model: model) == nil)
}

@Test func characterPanelLiveOverridesNonTextSelected() {
    let model = Model()
    let rect = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10))
    let layer = Layer(children: [rect])
    model.setDocumentForTest(Document(layers: [layer],
                              selectedLayer: 0,
                              selection: [ElementSelection(path: [0, 0])]))
    #expect(characterPanelLiveOverrides(model: model) == nil)
}

@Test func characterPanelLiveOverridesText() {
    let model = Model()
    let text = Element.text(Text(
        x: 0, y: 0, content: "hello",
        fontFamily: "Helvetica", fontSize: 18,
        fontWeight: "bold", fontStyle: "italic",
        textDecoration: "underline line-through",
        textTransform: "uppercase", fontVariant: "",
        baselineShift: "super", lineHeight: "",
        letterSpacing: "0.05em", xmlLang: "en",
        aaMode: "Smooth", rotate: "15",
        horizontalScale: "120", verticalScale: "110",
        kerning: "0.02em"))
    let layer = Layer(children: [text])
    model.setDocumentForTest(Document(layers: [layer],
                              selectedLayer: 0,
                              selection: [ElementSelection(path: [0, 0])]))

    guard let o = characterPanelLiveOverrides(model: model) else {
        #expect(Bool(false), "expected overrides from text selection")
        return
    }
    #expect(o["font_family"] as? String == "Helvetica")
    #expect((o["font_size"] as? Double) == 18)
    #expect(o["style_name"] as? String == "Bold Italic")
    #expect(o["underline"] as? Bool == true)
    #expect(o["strikethrough"] as? Bool == true)
    #expect(o["all_caps"] as? Bool == true)
    #expect(o["superscript"] as? Bool == true)
    #expect(o["subscript"] as? Bool == false)
    // super/sub suppress numeric baseline-shift.
    #expect((o["baseline_shift"] as? Double) == 0.0)
    // tracking = 0.05em → 50 thousandths.
    #expect((o["tracking"] as? Double) == 50.0)
    // kerning combo_box display: numeric "0.02em" → "20" (1/1000 em).
    #expect(o["kerning"] as? String == "20")
    #expect((o["character_rotation"] as? Double) == 15.0)
    #expect((o["horizontal_scale"] as? Double) == 120.0)
    #expect((o["vertical_scale"] as? Double) == 110.0)
    #expect(o["language"] as? String == "en")
    #expect(o["anti_aliasing"] as? String == "Smooth")
}

@Test func characterPanelLiveOverridesLeadingAuto() {
    // Empty line_height → panel shows 120% Auto (font_size * 1.2).
    let model = Model()
    let text = Element.text(Text(x: 0, y: 0, content: "hi",
                                  fontSize: 20, lineHeight: ""))
    model.setDocumentForTest(Document(layers: [Layer(children: [text])],
                              selectedLayer: 0,
                              selection: [ElementSelection(path: [0, 0])]))
    let o = characterPanelLiveOverrides(model: model)!
    #expect((o["leading"] as? Double) == 24.0)
}

@Test func characterElementHasAutoLeadingTrueWhenLineHeightEmpty() {
    // Empty element line_height = Auto = 120% of font_size.
    let model = Model()
    let text = Element.text(Text(x: 0, y: 0, content: "hi",
                                  fontSize: 20, lineHeight: ""))
    model.setDocumentForTest(Document(layers: [Layer(children: [text])],
                              selectedLayer: 0,
                              selection: [ElementSelection(path: [0, 0])]))
    #expect(characterElementHasAutoLeading(model: model) == true)
}

@Test func characterElementHasAutoLeadingFalseWhenLineHeightSet() {
    // Explicit line_height override = no Auto.
    let model = Model()
    let text = Element.text(Text(x: 0, y: 0, content: "hi",
                                  fontSize: 20, lineHeight: "30pt"))
    model.setDocumentForTest(Document(layers: [Layer(children: [text])],
                              selectedLayer: 0,
                              selection: [ElementSelection(path: [0, 0])]))
    #expect(characterElementHasAutoLeading(model: model) == false)
}

@Test func characterElementHasAutoLeadingFalseWhenNoSelection() {
    let model = Model()
    #expect(characterElementHasAutoLeading(model: model) == false)
}

@Test func characterElementHasAutoLeadingFalseForNonText() {
    // Rect / other non-text element → false.
    let model = Model()
    let rect = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10))
    model.setDocumentForTest(Document(layers: [Layer(children: [rect])],
                              selectedLayer: 0,
                              selection: [ElementSelection(path: [0, 0])]))
    #expect(characterElementHasAutoLeading(model: model) == false)
}

@Test func characterElementHasAutoLeadingTrueForTextPath() {
    let model = Model()
    let tp = Element.textPath(TextPath(d: [], content: "x", fontSize: 20,
                                        lineHeight: ""))
    model.setDocumentForTest(Document(layers: [Layer(children: [tp])],
                              selectedLayer: 0,
                              selection: [ElementSelection(path: [0, 0])]))
    #expect(characterElementHasAutoLeading(model: model) == true)
}

// MARK: - The element-side sibling derivations

@Test func decorationFlagsToleratesAnyWhitespace() {
    // ONE derivation feeds the DECORATION sibling rule and the panel display
    // mirror, so its tolerance has to match its peers: Rust splits with
    // `split_whitespace()`, the reference with a bare `str.split()`. A tab,
    // a newline or a doubled space between tokens is legal CSS.
    #expect(decorationFlags("underline line-through") == (true, true))
    #expect(decorationFlags("line-through  underline") == (true, true))
    #expect(decorationFlags("underline\tline-through") == (true, true))
    #expect(decorationFlags("underline\nline-through") == (true, true))
    #expect(decorationFlags("  line-through  ") == (false, true))
    #expect(decorationFlags("none") == (false, false))
    #expect(decorationFlags("") == (false, false))
}

// MARK: - The Auto-leading post-write hook
//
// The hook keeps STORED panel state saying what the reference says by
// ABSENCE. It mirrors Rust's `AppState::character_panel_post_write` one for
// one, including where it sits in the sequence (field write → hook → apply);
// `characterPanelPostWriteBumpsLeadingWhenAuto` and Rust's
// `post_write_font_size_bumps_leading_when_auto` are the same vector, and
// `fontSizeCommitThenDeselectShowsTheBumpedAutoLeading` is the paired
// cross-port pin of the outcome that is VISIBLE — what the Leading field
// reads once the selection clears and there is no element to pull from.

/// A model with one 12pt Auto-leading Text selected, plus an initialised
/// Character panel scope holding the workspace-declared defaults for the two
/// fields the hook touches.
private func modelWithAutoLeadingTextAndPanel(
    lineHeight: String = ""
) -> Model {
    let model = Model()
    let text = Element.text(Text(x: 0, y: 0, content: "hi",
                                 fontSize: 12, lineHeight: lineHeight))
    model.setDocumentForTest(Document(layers: [Layer(children: [text])],
                                      selectedLayer: 0,
                                      selection: [ElementSelection(path: [0, 0])]))
    model.stateStore.initPanel("character_panel_content",
                               defaults: ["font_size": 12.0, "leading": 14.4])
    return model
}

private func storedLeading(_ model: Model) -> Double? {
    model.stateStore.getPanel("character_panel_content", "leading") as? Double
}

@Test func characterPanelPostWriteBumpsLeadingWhenAuto() {
    let model = modelWithAutoLeadingTextAndPanel()
    model.stateStore.setPanel("character_panel_content", "font_size", 24.0)
    characterPanelPostWrite(store: model.stateStore, model: model,
                            key: "font_size")
    #expect(storedLeading(model) == 24.0 * 1.2)
}

@Test func characterPanelPostWriteDoesNothingForOtherKeys() {
    let model = modelWithAutoLeadingTextAndPanel()
    model.stateStore.setPanel("character_panel_content", "font_size", 24.0)
    characterPanelPostWrite(store: model.stateStore, model: model,
                            key: "tracking")
    #expect(storedLeading(model) == 14.4)
}

@Test func characterPanelPostWriteDoesNothingWhenLeadingIsExplicit() {
    // The element carries an explicit line-height, so leading is NOT in Auto
    // mode and the stored number is the user's own override — untouchable.
    let model = modelWithAutoLeadingTextAndPanel(lineHeight: "20pt")
    model.stateStore.setPanel("character_panel_content", "leading", 20.0)
    model.stateStore.setPanel("character_panel_content", "font_size", 24.0)
    characterPanelPostWrite(store: model.stateStore, model: model,
                            key: "font_size")
    #expect(storedLeading(model) == 20.0)
}

@Test func fontSizeCommitThenDeselectShowsTheBumpedAutoLeading() {
    // THE CROSS-PORT PIN. Commit font_size 24 on an Auto-leading element
    // through the real funnel, then clear the selection: with nothing
    // selected the panel has no element to pull from and the Leading field
    // reads STORED state, so both ports must store 28.8. Paired with Rust's
    // `font_size_commit_then_deselect_shows_the_bumped_auto_leading`.
    let model = modelWithAutoLeadingTextAndPanel()
    model.stateStore.setPanel("character_panel_content", "font_size", 24.0)
    notifyPanelStateChanged("character_panel_content", store: model.stateStore,
                            model: model, edited: "font_size")
    // The apply is field-scoped, so Auto survives on the element itself.
    guard case .text(let t) = model.document.getElement([0, 0]) else {
        Issue.record("expected Text"); return
    }
    #expect(t.fontSize == 24.0)
    #expect(t.lineHeight == "", "Auto is an ABSENT line-height")
    // Now the selection clears — the display falls back to stored state.
    model.setDocumentForTest(Document(layers: model.document.layers,
                                      selectedLayer: 0, selection: []))
    #expect(characterPanelLiveOverrides(model: model) == nil,
            "no selection means no pull, so the stored value is what shows")
    // Spelled as the product, not as 28.8: both ports evaluate `24.0 * 1.2`
    // in IEEE double and land on the same bits (28.799999999999997), and the
    // pin is that they agree, not that the decimal reads prettily.
    #expect(storedLeading(model) == 24.0 * 1.2)
}

@Test func applyCharacterPanelLeadingNilPreservesAutoLineHeight() {
    // End-to-end nullable-clear: when the user clears the leading
    // input the renderer drops panel.leading from the store. The
    // apply pipeline must re-derive line_height = "" (empty Auto)
    // rather than write a stale numeric override. Mirrors the Rust
    // `render_length_input` Character branch where clearing leading
    // sets panel.leading = font_size * 1.2 and re-applies.
    let model = Model()
    // Element starts with an explicit leading (non-Auto). After the
    // clear, line_height should round-trip back to empty.
    let text = Element.text(Text(x: 0, y: 0, content: "hi",
                                  fontSize: 20, lineHeight: "30pt"))
    model.setDocumentForTest(Document(layers: [Layer(children: [text])],
                              selectedLayer: 0,
                              selection: [ElementSelection(path: [0, 0])]))
    // Seed the production-id panel with a font_size and *no* leading
    // entry (the clear path's effective state once setPanel(...,
    // "leading", nil) removes the key).
    model.stateStore.initPanel("character_panel_content", defaults: [
        "font_family": "sans-serif",
        "font_size": 20.0,
        "style_name": "Regular",
        "all_caps": false, "small_caps": false,
        "superscript": false, "subscript": false,
        "underline": false, "strikethrough": false,
        "language": "",
        "anti_aliasing": "Sharp",
        "tracking": 0.0,
        "kerning": "Auto",
        "vertical_scale": 100.0, "horizontal_scale": 100.0,
        "baseline_shift": 0.0, "character_rotation": 0.0,
    ])
    applyCharacterPanelToSelection(store: model.stateStore,
                                    controller: Controller(model: model),
                                    edited: "leading")
    guard case .text(let t) = model.document.getElement([0, 0]) else {
        #expect(Bool(false), "expected Text"); return
    }
    #expect(t.lineHeight == "",
            "leading missing from panel state must round-trip to empty Auto line_height")
}

@Test func applyCharacterPanelLeadingAtAutoValueWritesEmpty() {
    // Equivalent of the explicit Rust behavior: when the panel
    // carries leading = font_size * 1.2 the apply still writes
    // line_height = "" (Auto preserved).
    let model = Model()
    let text = Element.text(Text(x: 0, y: 0, content: "hi",
                                  fontSize: 20, lineHeight: "30pt"))
    model.setDocumentForTest(Document(layers: [Layer(children: [text])],
                              selectedLayer: 0,
                              selection: [ElementSelection(path: [0, 0])]))
    model.stateStore.initPanel("character_panel_content", defaults: [
        "font_family": "sans-serif",
        "font_size": 20.0,
        "style_name": "Regular",
        "all_caps": false, "small_caps": false,
        "superscript": false, "subscript": false,
        "underline": false, "strikethrough": false,
        "language": "",
        "anti_aliasing": "Sharp",
        "leading": 24.0,   // = 20 * 1.2 → Auto
        "tracking": 0.0,
        "kerning": "Auto",
        "vertical_scale": 100.0, "horizontal_scale": 100.0,
        "baseline_shift": 0.0, "character_rotation": 0.0,
    ])
    applyCharacterPanelToSelection(store: model.stateStore,
                                    controller: Controller(model: model),
                                    edited: "leading")
    guard case .text(let t) = model.document.getElement([0, 0]) else {
        #expect(Bool(false), "expected Text"); return
    }
    #expect(t.lineHeight == "",
            "leading at the Auto ratio must write line_height = \"\"")
}

@Test func characterPanelLiveOverridesTextPath() {
    let model = Model()
    let tp = Element.textPath(TextPath(
        d: [], content: "path",
        fontFamily: "Courier", fontSize: 14,
        fontVariant: "small-caps"))
    model.setDocumentForTest(Document(layers: [Layer(children: [tp])],
                              selectedLayer: 0,
                              selection: [ElementSelection(path: [0, 0])]))
    let o = characterPanelLiveOverrides(model: model)!
    #expect(o["font_family"] as? String == "Courier")
    #expect(o["small_caps"] as? Bool == true)
}

// MARK: - notifyPanelStateChanged routing

@Test func notifyPanelStateChangedCharacterRoute() {
    // End-to-end: set panel.font_family → notifyPanelStateChanged →
    // applyCharacterPanelToSelection writes to selected text.
    let model = Model()
    let text = Element.text(Text(x: 0, y: 0, content: "hello", fontFamily: "Helvetica"))
    model.setDocumentForTest(Document(layers: [Layer(children: [text])],
                              selectedLayer: 0,
                              selection: [ElementSelection(path: [0, 0])]))
    model.stateStore.initPanel("character_panel_content",
                               defaults: ["font_family": "Arial", "font_size": 12.0])
    notifyPanelStateChanged("character_panel_content", store: model.stateStore,
                            model: model, edited: "font_family")
    if case .text(let t) = model.document.getElement([0, 0]) {
        #expect(t.fontFamily == "Arial")
    } else {
        #expect(Bool(false), "expected Text element")
    }
}

@Test func characterPanelLiveOverridesKerningNamedMode() {
    // Element kerning "Optical" passes through verbatim to the panel.
    let model = Model()
    let text = Element.text(Text(x: 0, y: 0, content: "hi",
                                  fontSize: 12, kerning: "Optical"))
    model.setDocumentForTest(Document(layers: [Layer(children: [text])],
                              selectedLayer: 0,
                              selection: [ElementSelection(path: [0, 0])]))
    let o = characterPanelLiveOverrides(model: model)!
    #expect(o["kerning"] as? String == "Optical")
}

@Test func characterPanelLiveOverridesKerningEmptyShowsAuto() {
    // Empty element attribute → "Auto" in the panel (spec default).
    let model = Model()
    let text = Element.text(Text(x: 0, y: 0, content: "hi", fontSize: 12, kerning: ""))
    model.setDocumentForTest(Document(layers: [Layer(children: [text])],
                              selectedLayer: 0,
                              selection: [ElementSelection(path: [0, 0])]))
    let o = characterPanelLiveOverrides(model: model)!
    #expect(o["kerning"] as? String == "Auto")
}

@Test func applyCharacterPanelKerningNamedModesPassThrough() {
    let model = Model()
    let text = Element.text(Text(x: 0, y: 0, content: "hi"))
    model.setDocumentForTest(Document(layers: [Layer(children: [text])],
                              selectedLayer: 0,
                              selection: [ElementSelection(path: [0, 0])]))
    // Auto / "" / "0" all produce an empty element attribute.
    for mode in ["Auto", "", "0"] {
        model.stateStore.initPanel("character_panel_content", defaults: ["kerning": mode])
        applyCharacterPanelToSelection(store: model.stateStore,
                                        controller: Controller(model: model),
                                        edited: "kerning")
        if case .text(let t) = model.document.getElement([0, 0]) {
            #expect(t.kerning == "", "mode \(mode) should clear kerning")
        }
    }
    // Named mode passes through verbatim.
    model.stateStore.initPanel("character_panel_content", defaults: ["kerning": "Optical"])
    applyCharacterPanelToSelection(store: model.stateStore,
                                    controller: Controller(model: model),
                                    edited: "kerning")
    if case .text(let t) = model.document.getElement([0, 0]) {
        #expect(t.kerning == "Optical")
    }
    // Numeric string converts to "{N}em".
    model.stateStore.initPanel("character_panel_content", defaults: ["kerning": "25"])
    applyCharacterPanelToSelection(store: model.stateStore,
                                    controller: Controller(model: model),
                                    edited: "kerning")
    if case .text(let t) = model.document.getElement([0, 0]) {
        #expect(t.kerning == "0.025em")
    }
}

@Test func notifyPanelStateChangedUnknownPanelIsNoOp() {
    // No crash and no mutation for panels without a subscriber.
    let model = Model()
    model.stateStore.initPanel("something_else", defaults: ["k": "v"])
    notifyPanelStateChanged("something_else", store: model.stateStore, model: model)
    #expect(model.stateStore.getPanel("something_else", "k") as? String == "v")
}

@Test func applyCharacterPanelLanguageFlowsToElement() {
    // Production panel id ("character_panel_content") flow: changing
    // panel.language should update the selected element's xmlLang.
    let model = Model()
    let text = Element.text(Text(x: 0, y: 0, content: "hi", xmlLang: ""))
    model.setDocumentForTest(Document(layers: [Layer(children: [text])],
                              selectedLayer: 0,
                              selection: [ElementSelection(path: [0, 0])]))
    model.stateStore.initPanel("character_panel_content", defaults: [
        "font_family": "sans-serif",
        "font_size": 16.0,
        "style_name": "Regular",
        "language": "fr",
        "anti_aliasing": "Sharp",
        "leading": 19.2,
        "tracking": 0.0,
        "kerning": "Auto",
        "vertical_scale": 100.0, "horizontal_scale": 100.0,
        "baseline_shift": 0.0, "character_rotation": 0.0,
        "all_caps": false, "small_caps": false,
        "superscript": false, "subscript": false,
        "underline": false, "strikethrough": false,
    ])
    applyCharacterPanelToSelection(store: model.stateStore,
                                    controller: Controller(model: model),
                                    edited: "language")
    guard case .text(let t) = model.document.getElement([0, 0]) else {
        #expect(Bool(false), "expected Text"); return
    }
    #expect(t.xmlLang == "fr")
}

@Test func applyCharacterPanelWritesAttrsToSelection() {
    // Direct test of the pipeline: seed panel scope with new values, then
    // commit each field in turn. The apply is FIELD-SCOPED, so four
    // attributes take four commits — one apply can only write the group the
    // named field owns. (That is the point: the panel no longer stamps the
    // other three on every edit.)
    let model = Model()
    let text = Element.text(Text(x: 0, y: 0, content: "hi",
                                  fontFamily: "Helvetica", fontSize: 12))
    model.setDocumentForTest(Document(layers: [Layer(children: [text])],
                              selectedLayer: 0,
                              selection: [ElementSelection(path: [0, 0])]))
    model.stateStore.initPanel("character_panel_content", defaults: [
        "font_family": "Arial",
        "font_size": 18.0,
        "all_caps": true,
        "superscript": false, "subscript": false,
        "underline": true, "strikethrough": false,
    ])
    for field in ["font_family", "font_size", "all_caps", "underline"] {
        applyCharacterPanelToSelection(store: model.stateStore,
                                        controller: Controller(model: model),
                                        edited: field)
    }
    guard case .text(let t) = model.document.getElement([0, 0]) else {
        #expect(Bool(false), "expected Text"); return
    }
    #expect(t.fontFamily == "Arial")
    #expect(t.fontSize == 18.0)
    #expect(t.textTransform == "uppercase")
    #expect(t.textDecoration == "underline")
}

// MARK: - Phase 3: Character panel → pending override routing

@Test func panelWriteWithBareCaretSetsPendingOnSession() {
    let model = Model()
    let text = Element.text(Text(
        x: 0, y: 0, content: "hello",
        fontFamily: "sans-serif", fontSize: 16,
        fontWeight: "normal", fontStyle: "normal"))
    model.setDocumentForTest(Document(layers: [Layer(children: [text])],
                              selectedLayer: 0,
                              selection: [ElementSelection(path: [0, 0])]))
    // Install an active session with a bare caret at char 3.
    let session = TextEditSession(path: [0, 0], target: .text,
                                   content: "hello", insertion: 3)
    model.currentEditSession = session

    model.stateStore.initPanel("character_panel_content", defaults: [
        "font_family": "sans-serif",
        "font_size": 16.0,
        "style_name": "Bold",
        "all_caps": false, "small_caps": false,
        "superscript": false, "subscript": false,
        "underline": false, "strikethrough": false,
        "language": "",
        "character_rotation": 0.0,
    ])
    applyCharacterPanelToSelection(store: model.stateStore,
                                    controller: Controller(model: model),
                                    edited: "style_name")
    // Session picked up pending; element untouched.
    #expect(session.hasPendingOverride)
    #expect(session.pendingCharStart == 3)
    #expect(session.pendingOverride?.fontWeight == "bold")
    if case .text(let t) = model.document.getElement([0, 0]) {
        #expect(t.fontWeight == "normal")  // unchanged
    }
}

@Test func panelWriteWithRangeSelectionWritesToRange() {
    let model = Model()
    // Text with three plain tspans' worth of content (single tspan).
    let text = Element.text(Text(
        x: 0, y: 0, content: "hello",
        fontFamily: "sans-serif", fontSize: 16,
        fontWeight: "normal", fontStyle: "normal"))
    model.setDocumentForTest(Document(layers: [Layer(children: [text])],
                              selectedLayer: 0,
                              selection: [ElementSelection(path: [0, 0])]))
    let session = TextEditSession(path: [0, 0], target: .text,
                                   content: "hello", insertion: 1)
    session.setInsertion(4, extend: true)  // selection [1, 4) → "ell"
    model.currentEditSession = session

    model.stateStore.initPanel("character_panel_content", defaults: [
        "font_family": "sans-serif",
        "font_size": 16.0,
        "style_name": "Bold",
        "all_caps": false, "small_caps": false,
        "superscript": false, "subscript": false,
        "underline": false, "strikethrough": false,
        "language": "",
        "character_rotation": 0.0,
    ])
    applyCharacterPanelToSelection(store: model.stateStore,
                                    controller: Controller(model: model),
                                    edited: "style_name")
    // Bare caret pending stays empty.
    #expect(!session.hasPendingOverride)
    // Element-level weight is unchanged; the range picks up bold via
    // a tspan override.
    guard case .text(let t) = model.document.getElement([0, 0]) else {
        Issue.record("expected Text"); return
    }
    #expect(t.fontWeight == "normal")
    // Three tspans now: "h" plain, "ell" bold, "o" plain.
    #expect(t.tspans.count == 3)
    #expect(t.tspans[0].content == "h")
    #expect(t.tspans[0].fontWeight != "bold")
    #expect(t.tspans[1].content == "ell")
    #expect(t.tspans[1].fontWeight == "bold")
    #expect(t.tspans[2].content == "o")
    #expect(t.tspans[2].fontWeight != "bold")
}

// MARK: - writing on a part of a text

private func plainText() -> Text {
    Text(x: 0, y: 0, content: "", fontFamily: "sans-serif", fontSize: 16, fontWeight: "normal", fontStyle: "normal")
}

/// `writeOnLetters` with one and the same thing written on every piece.
private func laid(_ base: [Tspan], _ lo: Int, _ hi: Int, _ write: Tspan, on text: Text = plainText()) -> [Tspan] {
    writeOnLetters(base, charStart: lo, charEnd: hi, elem: .text(text)) { $0 = mergeTspanOverrides($0, write) }
}

private let bold = Tspan(id: 0, fontWeight: "bold")

@Test func aPartOfAWordIsSplitOff() {
    let out = laid([Tspan(id: 0, content: "hello")], 1, 4, bold)
    #expect(out.map(\.content) == ["h", "ell", "o"])
    #expect(out.map(\.fontWeight) == [nil, "bold", nil])
}

/// Letters of two paragraphs made bold together: the marker between them is no
/// letter, and takes nothing. Twin: Rust
/// `a_range_over_two_paragraphs_leaves_the_marker_between_alone`.
@Test func aRangeOverTwoParagraphsLeavesTheMarkerBetweenAlone() {
    func marker(_ id: UInt32) -> Tspan { Tspan(id: id, jasRole: "paragraph", textAlign: "center") }
    let out = laid([marker(0), Tspan(id: 1, content: "one"), marker(2), Tspan(id: 3, content: "two")], 2, 5, bold)
    #expect(out.map(\.content) == ["", "on", "e", "", "tw", "o"])
    #expect(out.map(\.jasRole) == ["paragraph", nil, nil, "paragraph", nil, nil])
    #expect(out.map(\.fontWeight) == [nil, nil, "bold", nil, "bold", nil])
}

/// Some files write a paragraph's letters into its marker. Made bold, all of
/// them, it is the same paragraph still.
@Test func aMarkerWithLettersOfItsOwnStaysOneWhenTheyAreMadeBold() {
    let marker = Tspan(id: 0, content: "ab", jasRole: "paragraph", jasLeftIndent: 20, textAlign: "center")
    var want = marker
    want.fontWeight = "bold"
    #expect(laid([marker], 0, 2, bold) == [want])
}

@Test func anEmptyRangeChangesNothing() {
    let base = [Tspan(id: 0, content: "hello")]
    #expect(laid(base, 2, 2, bold) == base)
}

/// The range comes from the live edit session and the pieces from the
/// document, so a document shortened under a session would otherwise reach
/// `splitTspanRange`'s precondition. Twin: Rust
/// `a_range_past_the_content_changes_nothing`.
@Test func aRangePastTheContentChangesNothing() {
    let base = [Tspan(id: 0, content: "hi")]
    #expect(laid(base, 1, 5, bold) == base)
}

@Test func neighboursThatBecomeTheSameAreJoined() {
    let out = laid([Tspan(id: 0, content: "foo"), Tspan(id: 1, content: "bar")], 0, 6, bold)
    #expect(out.map(\.content) == ["foobar"])
    #expect(out[0].fontWeight == "bold")
}

@Test func whatIsTheTextsOwnInAnyCaseIsLeftOut() {
    let out = laid([Tspan(id: 0, content: "foo", fontWeight: "bold")], 0, 3, Tspan(id: 0, fontWeight: "normal"))
    #expect(out == [Tspan(id: 0, content: "foo")])
}

// MARK: - identity-omission

@Test func identityOmitClearsFontWeightMatchingElement() {
    let t = Tspan(id: 0, content: "X", fontWeight: "normal")
    let elem = Element.text(emptyTextElem(x: 0, y: 0, width: 0, height: 0))
    // empty_text_elem has fontWeight="normal", so Some("normal") is redundant.
    let out = identityOmitTspan(t, elem)
    #expect(out.fontWeight == nil)
}

@Test func identityOmitKeepsFontWeightDifferingFromElement() {
    let t = Tspan(id: 0, content: "X", fontWeight: "bold")
    let elem = Element.text(emptyTextElem(x: 0, y: 0, width: 0, height: 0))
    let out = identityOmitTspan(t, elem)
    #expect(out.fontWeight == "bold")
}

@Test func identityOmitClearsLineHeightMatchingAutoDefault() {
    // Element's empty line_height = auto = 120% of fontSize.
    let t = Tspan(id: 0, content: "X", lineHeight: 16.0 * 1.2)
    let elem = Element.text(emptyTextElem(x: 0, y: 0, width: 0, height: 0))
    let out = identityOmitTspan(t, elem)
    #expect(out.lineHeight == nil)
}

@Test func identityOmitUsesPieceFontSizeForAutoLeading() {
    var base = emptyTextElem(x: 0, y: 0, width: 0, height: 0)
    base.fontSize = 30.0
    let elem = Element.text(base)
    // 36pt is 120% of the text's 30pt, NOT the 20pt piece's 24pt Auto: stays.
    let keep = Tspan(id: 0, content: "X", fontSize: 20.0, lineHeight: 36.0)
    #expect(identityOmitTspan(keep, elem).lineHeight == 36.0)
    // 24pt IS 120% of the 20pt piece's own size under Auto: omitted.
    let dropOwn = Tspan(id: 0, content: "X", fontSize: 20.0, lineHeight: 24.0)
    #expect(identityOmitTspan(dropOwn, elem).lineHeight == nil)
}

// MARK: - one law for a part of a text

private let characterPanel = "character_panel_content"

/// The cases of a shared file, by its path under `test_fixtures`.
private func readFixture(_ path: String) throws -> [[String: Any]] {
    let root = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    let data = try Data(contentsOf: root.appendingPathComponent("test_fixtures/\(path)"))
    let fixture = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
    return try #require(fixture["cases"] as? [[String: Any]])
}

/// A piece of the shared files as a tspan.
private func pieceFrom(_ settings: [String: Any]) -> Tspan {
    var t = Tspan.defaultTspan()
    for (key, v) in settings {
        switch key {
        case "content": t.content = v as? String ?? ""
        case "font_family": t.fontFamily = v as? String
        case "font_size": t.fontSize = jsonNumber(v)
        case "font_weight": t.fontWeight = v as? String
        case "font_style": t.fontStyle = v as? String
        case "text_decoration": t.textDecoration = v as? [String]
        case "text_transform": t.textTransform = v as? String
        case "font_variant": t.fontVariant = v as? String
        case "baseline_shift": t.baselineShift = jsonNumber(v)
        case "line_height": t.lineHeight = jsonNumber(v)
        case "letter_spacing": t.letterSpacing = jsonNumber(v)
        case "rotate": t.rotate = jsonNumber(v)
        case "xml_lang": t.xmlLang = v as? String
        case "jas_aa_mode": t.jasAaMode = v as? String
        case "jas_role": t.jasRole = v as? String
        case "text_align": t.textAlign = v as? String
        default: Issue.record("a piece's setting this runner does not read: \(key)")
        }
    }
    return t
}

/// What a piece holds of its own, by the names of the shared files.
private func settings(_ t: Tspan) -> [String: Any] {
    let all: [String: Any?] = [
        "font_family": t.fontFamily, "font_size": t.fontSize, "font_weight": t.fontWeight,
        "font_style": t.fontStyle, "text_decoration": t.textDecoration, "text_transform": t.textTransform,
        "font_variant": t.fontVariant, "baseline_shift": t.baselineShift, "line_height": t.lineHeight,
        "letter_spacing": t.letterSpacing, "rotate": t.rotate, "xml_lang": t.xmlLang, "jas_aa_mode": t.jasAaMode,
        "jas_role": t.jasRole, "text_align": t.textAlign,
    ]
    return all.compactMapValues { $0 }
}

/// A text of 30 pt with a caret or a range in it, open in the Type tool, the
/// Character panel's store at its defaults, as the dock seeds it.
@MainActor private func typing(_ text: Text, _ lo: Int, _ hi: Int) throws -> (model: Model, letter: (String) -> Void) {
    let model = Model()
    model.setDocumentForTest(Document(layers: [Layer(name: "Layer", children: [.text(text)])],
                                      selectedLayer: 0, selection: [ElementSelection(path: [0, 0])]))
    let ctx = ToolContext(
        model: model, controller: Controller(model: model),
        hitTestSelection: { _ in false }, hitTestHandle: { _ in nil }, hitTestText: { _ in nil },
        hitTestPathCurve: { _, _ in nil }, requestUpdate: {}, drawElementOverlay: { _, _, _ in })
    let tool = TypeTool()
    tool.onPress(ctx, x: text.x + 5, y: text.y + 5, shift: false, alt: false)
    tool.onRelease(ctx, x: text.x + 5, y: text.y + 5, shift: false, alt: false)
    let session = try #require(model.currentEditSession, "the press opened the text")
    session.setInsertion(lo, extend: false)
    session.setInsertion(hi, extend: true)
    model.stateStore.initPanel(characterPanel,
                               defaults: try #require(WorkspaceData.load()).panelStateDefaults(characterPanel))
    return (model, { _ = tool.onKeyEvent(ctx, $0, KeyMods()) })
}

private func pieces(_ model: Model) -> [Tspan] {
    guard case .text(let t) = model.document.getElement([0, 0]) else { return [] }
    return t.tspans.map { var p = $0; p.id = 0; return p }
}

/// The shared presses on a part of a text (rows 909, 910, 911): each field
/// committed as a widget commits it, in a real typing session, and what the
/// panel shows at the end.
@MainActor @Test func pressesOnAPartOfATextFollowTheSharedCases() throws {
    let cases = try readFixture("character_apply/panel_presses.json")
    #expect(cases.count >= 51)
    for c in cases {
        let name = try #require(c["name"] as? String)
        var text = Text(x: 20, y: 40, tspans: [], fontFamily: "Helvetica", fontSize: 30,
                        fontWeight: "normal", fontStyle: "normal", fill: Fill(color: Color(r: 0, g: 0, b: 0)))
        for (key, v) in try #require(c["text"] as? [String: String], "\(name): text") {
            switch key {
            case "font_family": text.fontFamily = v
            case "font_weight": text.fontWeight = v
            case "text_decoration": text.textDecoration = v
            case "baseline_shift": text.baselineShift = v
            case "rotate": text.rotate = v
            case "xml_lang": text.xmlLang = v
            default: Issue.record("a text setting this runner does not read: \(key)")
            }
        }
        text.tspans = try #require(c["pieces"] as? [[String: Any]]).enumerated().map { i, p in
            var t = pieceFrom(p)
            t.id = UInt32(i)
            return t
        }
        let model: Model
        let letter: (String) -> Void
        if let caret = c["caret"] as? Int {
            (model, letter) = try typing(text, caret, caret)
        } else if let range = c["range"] as? [Int] {
            (model, letter) = try typing(text, range[0], range[1])
        } else {
            model = Model()
            model.setDocumentForTest(Document(layers: [Layer(name: "Layer", children: [.text(text)])],
                                              selectedLayer: 0, selection: [ElementSelection(path: [0, 0])]))
            model.stateStore.initPanel(characterPanel,
                                       defaults: try #require(WorkspaceData.load()).panelStateDefaults(characterPanel))
            letter = { _ in Issue.record("\(name): type press needs a typing session") }
        }
        let shown = { try #require(characterPanelLiveOverrides(model: model)?[$0], "\(name): \($0)") }
        for press in try #require(c["presses"] as? [[Any]]) {
            let field = try #require(press[0] as? String)
            if press.count == 1 {
                // A button writes the opposite of what the panel shows.
                let on = try #require(try shown(field) as? Bool)
                commitPanelWidgetValue(model: model, panelId: characterPanel, key: field, value: !on)
            } else if field == "type" {
                letter(try #require(press[1] as? String))
            } else if press[1] is NSNull {
                // The cleared Leading field, by its own widget.
                let panel = try #require(WorkspaceData.load()?.panel(characterPanel))
                let widget = try #require(WidgetEvent.findWidget(in: panel["content"], id: "ch_\(field)"))
                let cleared = PanelWidgetEvents(
                    model: model, panelId: characterPanel,
                    scope: ["panel": model.stateStore.getPanelState(characterPanel), "state": model.stateStore.getAll()]
                ).commit(widget, text: "")
                #expect(cleared.bindWritten, "\(name): the cleared field was committed")
            } else {
                commitPanelWidgetValue(model: model, panelId: characterPanel, key: field, value: press[1])
            }
        }
        let want = try #require((c["expected"] ?? c["pieces"]) as? [[String: Any]]).map(pieceFrom)
        let got = pieces(model)
        #expect(got == want, "\(name): \(got.map { "\($0.content) \(settings($0))" })")
        for (field, want) in c["shown"] as? [String: Any] ?? [:] {
            let got = try shown(field)
            let same: Bool
            switch got {
            case let on as Bool: same = on == (want as? Bool)
            case let n as Double: same = jsonNumber(want).map { abs($0 - n) < 1e-9 } ?? false
            case let word as String: same = word == want as? String
            default: same = got is NSNull && want is NSNull
            }
            #expect(same, "\(name): \(field) shows \(got), want \(want)")
        }
    }
}

/// The panel is told of every change of the letters it shows, in both text
/// tools and by the double click, and of nothing once typing is over.
@MainActor @Test func thePanelIsToldWhenTheLettersItShowsChange() throws {
    let model = Model()
    let session = TextEditSession(path: [0, 0], target: .textPath, content: "Hello", insertion: 0)
    model.beginTyping(session)
    var before = model.panelStateVersion
    func told(_ what: String, _ change: () -> Void) {
        change()
        #expect(model.panelStateVersion != before, "\(what)")
        before = model.panelStateVersion
    }
    told("the caret moves") { session.setInsertion(2, extend: false) }
    told("the range grows") { session.setInsertion(4, extend: true) }
    told("all is selected") { session.selectAll() }
    told("a range is dropped") { session.setInsertion(5, extend: false) }
    told("a press waits") { session.setPendingOverride(Tspan(fontWeight: "bold")) }
    told("what waits is dropped") { session.clearPendingOverride() }
    session.setInsertion(5, extend: false)
    #expect(model.panelStateVersion == before, "nothing changed")
}

/// Letters of several sizes show no size, so a cleared Leading takes 120 % of
/// the text's own; letters of one size, of theirs.
@MainActor @Test func aClearedLeadingOverSeveralSizesIsTheTextsOwn() throws {
    let text = Text(x: 20, y: 40, tspans: [Tspan(id: 0, content: "ab", fontSize: 20, lineHeight: 50), Tspan(id: 1, content: "cd")],
                    fontFamily: "Helvetica", fontSize: 30, fontWeight: "normal", fontStyle: "normal",
                    lineHeight: "50pt", fill: Fill(color: Color(r: 0, g: 0, b: 0)))
    let panel = try #require(WorkspaceData.load()?.panel(characterPanel))
    let widget = try #require(WidgetEvent.findWidget(in: panel["content"], id: "ch_leading"))
    for (hi, want) in [(4, 36.0), (2, 24.0)] {
        let (model, _) = try typing(text, 0, hi)
        _ = PanelWidgetEvents(
            model: model, panelId: characterPanel,
            scope: ["panel": model.stateStore.getPanelState(characterPanel), "state": model.stateStore.getAll()]
        ).commit(widget, text: "")
        #expect(pieces(model).first?.lineHeight == want, "the first \(hi) letters")
    }
}

/// A text on a path shows its letters too.
@MainActor @Test func aRangeOfATextOnAPathIsShown() throws {
    let model = Model()
    let tp = TextPath(d: [.moveTo(0, 100), .lineTo(200, 100)],
                      tspans: [Tspan(id: 0, content: "ab", fontWeight: "bold"), Tspan(id: 1, content: "cd")])
    model.setDocumentForTest(Document(layers: [Layer(name: "Layer", children: [.textPath(tp)])],
                                      selectedLayer: 0, selection: [ElementSelection(path: [0, 0])]))
    let session = TextEditSession(path: [0, 0], target: .textPath, content: "abcd", insertion: 0)
    model.beginTyping(session)
    session.setInsertion(2, extend: true)
    #expect(characterPanelLiveOverrides(model: model)?["style_name"] as? String == "Bold")
}

/// Row 912: a text (or text on a path, or several texts selected at once)
/// selected as an object shows what all its pieces share, blank or off where
/// they differ, while a text with no pieces shows its own settings.
@Test func objectSelectionReadsPiecesMultiSelectionAndTextPath() throws {
    let tMixed = Element.text(Text(
        x: 0, y: 0,
        tspans: [Tspan(id: 0, content: "Hello "), Tspan(id: 1, content: "World", fontWeight: "bold")],
        fontFamily: "Helvetica", fontSize: 30, fontWeight: "normal", fontStyle: "normal"
    ))
    let tEmpty = Element.text(Text(
        x: 0, y: 40, tspans: [],
        fontFamily: "Georgia", fontSize: 24, fontWeight: "bold", fontStyle: "normal",
        textDecoration: "underline"
    ))
    let tpMixed = Element.textPath(TextPath(
        d: [.moveTo(0, 80), .lineTo(200, 80)],
        tspans: [Tspan(id: 0, content: "ab", fontWeight: "bold"), Tspan(id: 1, content: "cd")],
        fontFamily: "Helvetica", fontSize: 30, fontWeight: "normal", fontStyle: "normal"
    ))
    let tpBold = Element.textPath(TextPath(
        d: [.moveTo(0, 120), .lineTo(200, 120)],
        tspans: [Tspan(id: 0, content: "ab", fontWeight: "bold"), Tspan(id: 1, content: "cd", fontWeight: "700")],
        fontFamily: "Helvetica", fontSize: 30, fontWeight: "normal", fontStyle: "normal"
    ))
    let rect = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10))
    let tUnder = Element.text(Text(
        x: 0, y: 160,
        tspans: [Tspan(id: 0, content: "u", textDecoration: ["underline"])],
        fontFamily: "Helvetica", fontSize: 20, fontWeight: "bold", fontStyle: "normal"
    ))
    let children = [tMixed, tEmpty, tpMixed, tpBold, rect, tUnder]
    func live(_ indices: [Int]) -> [String: Any]? {
        let model = Model()
        model.setDocumentForTest(Document(
            layers: [Layer(name: "Layer", children: children)],
            selectedLayer: 0,
            selection: indices.map { ElementSelection(path: [0, $0]) }
        ))
        return characterPanelLiveOverrides(model: model)
    }

    let vMixed = try #require(live([0]))
    #expect(vMixed["style_name"] is NSNull)
    #expect(vMixed["font_family"] as? String == "Helvetica")
    #expect(jsonNumber(vMixed["font_size"]) == 30.0)

    let vEmpty = try #require(live([1]))
    #expect(vEmpty["font_family"] as? String == "Georgia")
    #expect(vEmpty["style_name"] as? String == "Bold")
    #expect(vEmpty["underline"] as? Bool == true)

    let vTpMixed = try #require(live([2]))
    #expect(vTpMixed["style_name"] is NSNull)
    #expect(jsonNumber(vTpMixed["font_size"]) == 30.0)
    let vTpBold = try #require(live([3]))
    #expect(vTpBold["style_name"] as? String == "Bold")

    let vTwo = try #require(live([1, 5]))
    #expect(vTwo["style_name"] as? String == "Bold")
    #expect(vTwo["underline"] as? Bool == true)
    #expect(vTwo["font_family"] is NSNull)
    #expect(vTwo["font_size"] is NSNull)

    let vRectText = try #require(live([4, 0]))
    #expect(vRectText["style_name"] is NSNull)
    #expect(jsonNumber(vRectText["font_size"]) == 30.0)

    #expect(live([4]) == nil)
}

/// A menu command over letters that differ leaves the store its numbers.
@MainActor @Test func aMenuCommandLaysNoBlankOverTheStore() throws {
    let text = Text(x: 20, y: 40, tspans: [Tspan(id: 0, content: "ab", fontSize: 20), Tspan(id: 1, content: "cd")],
                    fontFamily: "Helvetica", fontSize: 30, fontWeight: "normal", fontStyle: "normal",
                    fill: Fill(color: Color(r: 0, g: 0, b: 0)))
    let (model, _) = try typing(text, 0, 4)
    #expect(characterPanelLiveOverrides(model: model)?["font_size"] is NSNull)
    var layout = WorkspaceLayout.defaultLayout()
    let addr = PanelAddr(group: GroupAddr(dockId: DockId(0), groupIdx: 0), panelIdx: 0)
    panelDispatch(.character, cmd: "toggle_all_caps", addr: addr, layout: &layout, model: model)
    #expect(jsonNumber(model.stateStore.getPanel(characterPanel, "font_size")) == 12)
    #expect(pieces(model).map(\.textTransform) == ["uppercase", "uppercase"])
}

/// What a piece is drawn with: each setting of its own over the text's.
@Test func aPieceIsDrawnWithItsOwnSettingsOverTheTexts() throws {
    let base = try #require(CharacterAttrs(element: .text(Text(
        x: 0, y: 0, content: "", fontFamily: "Georgia", fontSize: 30, fontWeight: "bold", fontStyle: "italic",
        textDecoration: "underline", textTransform: "uppercase", fontVariant: "small-caps", baselineShift: "4pt",
        lineHeight: "40pt", letterSpacing: "0.08em", xmlLang: "fr", aaMode: "Crisp", rotate: "15",
        horizontalScale: "120", verticalScale: "80", kerning: "Optical"))))
    #expect(attrsOver(base, Tspan.defaultTspan()) == base)
    let drawn = attrsOver(base, pieceFrom([
        "font_family": "Futura", "font_size": 7.0, "font_weight": "300", "font_style": "oblique",
        "text_decoration": ["overline", "underline"], "text_transform": "capitalize", "font_variant": "petite-caps",
        "baseline_shift": -2.5, "line_height": 9.0, "letter_spacing": 0.125, "rotate": 33.0,
        "xml_lang": "de", "jas_aa_mode": "Strong"]))
    #expect(drawn == CharacterAttrs(
        fontFamily: "Futura", fontSize: 7, fontWeight: "300", fontStyle: "oblique",
        textDecoration: "overline underline", textTransform: "capitalize", fontVariant: "petite-caps",
        baselineShift: "-2.5pt", lineHeight: "9pt", letterSpacing: "0.125em", xmlLang: "de", aaMode: "Strong",
        rotate: "33", horizontalScale: "120", verticalScale: "80", kerning: "Optical"))
    let zero = attrsOver(base, Tspan(baselineShift: 0, letterSpacing: 0, rotate: 0))
    #expect([zero.baselineShift, zero.letterSpacing, zero.rotate] == ["", "", ""])
}

/// The first letter of a paragraph joins its first letters and not its marker;
/// in an empty text it joins the empty piece.
@Test func aLetterJoinsNoParagraphMarker() {
    for letters in ["ab", ""] {
        let first = Tspan(id: 1, content: letters, fontWeight: "bold")
        #expect(pieceALetterJoins([Tspan(id: 0, jasRole: "paragraph"), first], 0) == first, "'\(letters)'")
    }
    #expect(pieceALetterJoins([Tspan(id: 0, content: "ab")], 3) == nil)
}

/// Superscript and Subscript on a piece: 35 % of ITS size up, 20 % down, on a
/// range and for the letter typed next. The Mac's alone until a piece can hold
/// the word (CHARACTER.md, Super / sub on a part of a text).
@MainActor @Test func aPieceIsRaisedByItsOwnSize() throws {
    let own = [Tspan(id: 0, content: "ab", fontSize: 20), Tspan(id: 1, content: "cd")]
    func text() -> Text { Text(x: 20, y: 40, tspans: own, fontFamily: "Helvetica", fontSize: 30) }
    for (field, up) in [("superscript", 0.35), ("subscript", -0.20)] {
        let (range, _) = try typing(text(), 0, 4)
        commitPanelWidgetValue(model: range, panelId: characterPanel, key: field, value: true)
        let shifts = pieces(range).map { $0.baselineShift ?? 0 }
        #expect(shifts.count == 2 && abs(shifts[0] - 20 * up) < 1e-9 && abs(shifts[1] - 30 * up) < 1e-9, "\(field): \(shifts)")
        #expect(pieces(range).map(\.fontSize) == [20, nil], "\(field): the size is not the shift's to change")
        let (caret, letter) = try typing(text(), 2, 2)
        commitPanelWidgetValue(model: caret, panelId: characterPanel, key: field, value: true)
        letter("x")
        let typed = pieces(caret)
        #expect(typed.map(\.content) == ["ab", "x", "cd"] && typed.map(\.fontSize) == [20, 20, nil], "\(field)")
        #expect(typed.count == 3 && abs((typed[1].baselineShift ?? 0) - 20 * up) < 1e-9, "\(field): \(typed.map(\.baselineShift))")
    }
}

/// A group no piece can hold costs no undo step, on a range or at a caret, and
/// leaves nothing waiting.
@MainActor @Test func aKerningWhileTypingDoesNothingAtAll() throws {
    for hi in [0, 2] {
        let (model, _) = try typing(Text(x: 20, y: 40, content: "abcd", fontFamily: "Helvetica", fontSize: 30), 0, hi)
        for (field, value) in [("kerning", "Optical"), ("vertical_scale", 50.0), ("horizontal_scale", 50.0)] as [(String, Any)] {
            commitPanelWidgetValue(model: model, panelId: characterPanel, key: field, value: value)
        }
        #expect(!model.canUndo && model.currentEditSession?.hasPendingOverride == false, "to \(hi)")
        #expect(CharacterAttrs(element: model.document.getElement([0, 0]))?.kerning == "")
    }
}

/// Item 271: `character_apply/panel_edit_routes.json`: one press on one piece
/// with nothing of its own keeps a value of the text's that the panel can not
/// write. A caret's letter leaves out what is the text's own, as it does when
/// it is typed; a range's piece is shown before that.
@Test func foreignValuesAgreeAcrossAllThreeRoutes() throws {
    let cases = try readFixture("character_apply/panel_edit_routes.json")
    #expect(cases.count >= 21)
    for c in cases {
        let name = try #require(c["name"] as? String)
        let field = try #require(c["field"] as? String)
        let group = try #require(CharacterEditGroup.fromField(field), "\(name): unknown field \(field)")
        let b = try #require(c["base"] as? [String: String], "\(name): base")
        let elem = Element.text(Text(
            x: 0, y: 0, content: "hello world", fontFamily: "Helvetica", fontSize: 12,
            fontWeight: "normal", fontStyle: "normal",
            textDecoration: b["text_decoration"] ?? "", textTransform: b["text_transform"] ?? "",
            fontVariant: b["font_variant"] ?? "", baselineShift: b["baseline_shift"] ?? "",
            letterSpacing: b["letter_spacing"] ?? ""))
        let store = StateStore()
        store.initPanel(characterPanel, defaults: characterPanelDefaults)
        for (k, v) in try #require(c["panel"] as? [String: Any]) { store.setPanel(characterPanel, k, v) }
        var piece = Tspan.defaultTspan()
        pressOnPiece(&piece, drawn: try #require(CharacterAttrs(element: elem)), store: store, group: group)
        if c["route"] as? String == "caret" { piece = identityOmitTspan(piece, elem) }
        if c["expect_template_none"] as? Bool == true {
            #expect(piece == Tspan.defaultTspan(), "\(name)")
            continue
        }
        let got = settings(piece)
        for (key, want) in c where key.hasPrefix("expect_") {
            var k = String(key.dropFirst("expect_".count))
            if k.hasSuffix("_none") {
                k.removeLast("_none".count)
                #expect(got[k] == nil, "\(name): \(k)")
            } else if let word = want as? String {
                #expect(got[k] as? String == word, "\(name): \(k)")
            } else if let list = want as? [String] {
                #expect(got[k] as? [String] == list, "\(name): \(k)")
            } else {
                let n = try #require(jsonNumber(want), "\(name): \(k)")
                let g = try #require(got[k] as? Double, "\(name): no \(k)")
                #expect(abs(g - n) <= 1e-12 && g.sign == n.sign, "\(name): \(k) got=\(g) want=\(n)")
            }
        }
    }
}

/// Row 912 write half: object-selection press updates pieces across two texts
/// in one undo step, works on TextPath, preserves sibling settings and
/// paragraph markers, clears numeric shift on Superscript, and pushes no undo
/// step when nothing changes.
@MainActor @Test func objectSelectionWriteTwoTextsTextPathParagraphMarkerAndUndo() throws {
    let marker = Tspan(id: 1, content: "", jasRole: "paragraph", textAlign: "center")
    let t1 = Element.text(Text(
        x: 0, y: 0,
        tspans: [
            Tspan(id: 0, content: "Hello "),
            marker,
            Tspan(id: 2, content: "World", baselineShift: 5.0,
                  fontWeight: "bold", textDecoration: ["line-through"]),
        ],
        fontFamily: "Helvetica", fontSize: 30, fontWeight: "normal", fontStyle: "normal"
    ))
    let tp = Element.textPath(TextPath(
        d: [.moveTo(0, 80), .lineTo(200, 80)],
        tspans: [
            Tspan(id: 0, content: "ab", fontWeight: "bold"),
            Tspan(id: 1, content: "cd"),
        ],
        fontFamily: "Helvetica", fontSize: 30, fontWeight: "normal", fontStyle: "normal"
    ))
    let model = Model()
    model.setDocumentForTest(Document(
        layers: [Layer(name: "Layer", children: [t1, tp])],
        selectedLayer: 0,
        selection: [ElementSelection(path: [0, 0]), ElementSelection(path: [0, 1])]
    ))
    model.stateStore.initPanel(characterPanel,
                               defaults: try #require(WorkspaceData.load()).panelStateDefaults(characterPanel))
    #expect(!model.canUndo)

    // 1. Regular across both selected elements in ONE undo step.
    commitPanelWidgetValue(model: model, panelId: characterPanel, key: "style_name", value: "Regular")
    #expect(model.canUndo)
    if case .text(let updatedT) = model.document.getElement([0, 0]) {
        #expect(updatedT.tspans.count == 3, "paragraph marker stays intact")
        #expect(updatedT.tspans[1].jasRole == "paragraph")
        #expect(updatedT.tspans[1].textAlign == "center")
        #expect(updatedT.tspans[2].fontWeight == nil)
        #expect(updatedT.tspans[2].textDecoration == ["line-through"])
    } else {
        Issue.record("expected Text at [0, 0]")
    }
    if case .textPath(let updatedTp) = model.document.getElement([0, 1]) {
        #expect(updatedTp.tspans.count == 1)
        #expect(updatedTp.tspans[0].content == "abcd")
        #expect(updatedTp.tspans[0].fontWeight == nil)
    } else {
        Issue.record("expected TextPath at [0, 1]")
    }

    // One undo restores both; re-applying then pressing again pushes no undo step.
    model.undo()
    #expect(!model.canUndo)
    commitPanelWidgetValue(model: model, panelId: characterPanel, key: "style_name", value: "Regular")
    let clean = Model()
    clean.setDocumentForTest(model.document)
    clean.stateStore.initPanel(characterPanel,
                               defaults: try #require(WorkspaceData.load()).panelStateDefaults(characterPanel))
    commitPanelWidgetValue(model: clean, panelId: characterPanel, key: "style_name", value: "Regular")
    #expect(!clean.canUndo, "no-op press must push no undo step")

    // 2. Underline preserves piece strikethrough; Superscript drops its 5pt shift.
    commitPanelWidgetValue(model: model, panelId: characterPanel, key: "underline", value: true)
    if case .text(let updatedT) = model.document.getElement([0, 0]) {
        #expect(updatedT.textDecoration == "underline")
        #expect(updatedT.tspans[2].textDecoration == ["line-through", "underline"])
    }
    commitPanelWidgetValue(model: model, panelId: characterPanel, key: "superscript", value: true)
    if case .text(let updatedT) = model.document.getElement([0, 0]) {
        #expect(updatedT.baselineShift == "super")
        #expect(updatedT.tspans[2].baselineShift == nil)
    }
    #expect(characterPanelLiveOverrides(model: model)?["superscript"] as? Bool == true)
}
