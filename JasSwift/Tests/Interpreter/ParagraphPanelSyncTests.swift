import Foundation
import Testing
@testable import JasLib

// MARK: - Selection → Paragraph panel text-kind gating (Phase 3a)

@Test func paragraphPanelLiveOverridesEmpty() {
    let model = Model()
    let o = paragraphPanelLiveOverrides(model: model)
    #expect(o["text_selected"] as? Bool == false)
    #expect(o["area_text_selected"] as? Bool == false)
}

@Test func paragraphPanelLiveOverridesNonTextSelected() {
    let model = Model()
    let rect = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10))
    model.setDocumentForTest(Document(layers: [Layer(children: [rect])],
                              selectedLayer: 0,
                              selection: [ElementSelection(path: [0, 0])]))
    let o = paragraphPanelLiveOverrides(model: model)
    #expect(o["text_selected"] as? Bool == false)
    #expect(o["area_text_selected"] as? Bool == false)
}

@Test func paragraphPanelLiveOverridesPointText() {
    // Point text — width and height both zero → text_selected true,
    // area_text_selected false (JUSTIFY/indent/hyphenate disabled).
    let model = Model()
    let text = Element.text(Text(x: 0, y: 0, content: "hi",
                                  fontSize: 16, width: 0, height: 0))
    model.setDocumentForTest(Document(layers: [Layer(children: [text])],
                              selectedLayer: 0,
                              selection: [ElementSelection(path: [0, 0])]))
    let o = paragraphPanelLiveOverrides(model: model)
    #expect(o["text_selected"] as? Bool == true)
    #expect(o["area_text_selected"] as? Bool == false)
}

@Test func paragraphPanelLiveOverridesAreaText() {
    // Area text — width > 0 and height > 0 → both flags true.
    let model = Model()
    let text = Element.text(Text(x: 0, y: 0, content: "hello",
                                  fontSize: 16, width: 200, height: 100))
    model.setDocumentForTest(Document(layers: [Layer(children: [text])],
                              selectedLayer: 0,
                              selection: [ElementSelection(path: [0, 0])]))
    let o = paragraphPanelLiveOverrides(model: model)
    #expect(o["text_selected"] as? Bool == true)
    #expect(o["area_text_selected"] as? Bool == true)
}

@Test func paragraphPanelLiveOverridesTextPath() {
    // Text-on-path is never area text.
    let model = Model()
    let tp = Element.textPath(TextPath(d: [], content: "path",
                                        fontFamily: "Helvetica", fontSize: 14))
    model.setDocumentForTest(Document(layers: [Layer(children: [tp])],
                              selectedLayer: 0,
                              selection: [ElementSelection(path: [0, 0])]))
    let o = paragraphPanelLiveOverrides(model: model)
    #expect(o["text_selected"] as? Bool == true)
    #expect(o["area_text_selected"] as? Bool == false)
}

@Test func paragraphPanelLiveOverridesMixedAreaAndPoint() {
    // Multi-element selection: one area text + one point text.
    // PARAGRAPH.md: "a control is enabled iff every selected text
    // element supports it" — area_text_selected stays false.
    let model = Model()
    let area = Element.text(Text(x: 0, y: 0, content: "area",
                                  fontSize: 16, width: 200, height: 100))
    let point = Element.text(Text(x: 0, y: 0, content: "point",
                                   fontSize: 16, width: 0, height: 0))
    model.setDocumentForTest(Document(layers: [Layer(children: [area, point])],
                              selectedLayer: 0,
                              selection: [
                                ElementSelection(path: [0, 0]),
                                ElementSelection(path: [0, 1]),
                              ]))
    let o = paragraphPanelLiveOverrides(model: model)
    #expect(o["text_selected"] as? Bool == true)
    #expect(o["area_text_selected"] as? Bool == false)
}

// MARK: - Phase 3b paragraph attribute reads

@Test func paragraphPanelLiveOverridesReadsParaWrapper() {
    // Area text whose tspans contain a wrapper carrying the 5
    // panel-surface paragraph attrs. The reader picks them up and
    // populates panel.left_indent / panel.right_indent / etc.
    let model = Model()
    let wrapper = Tspan(id: 0, content: "",
                        jasRole: "paragraph",
                        jasLeftIndent: 18,
                        jasRightIndent: 9,
                        jasHyphenate: true,
                        jasHangingPunctuation: true,
                        jasListStyle: "bullet-disc")
    let content = Tspan(id: 1, content: "hello")
    let area = Element.text(Text(
        x: 0, y: 0, tspans: [wrapper, content],
        fontSize: 16, width: 200, height: 100))
    model.setDocumentForTest(Document(layers: [Layer(children: [area])],
                              selectedLayer: 0,
                              selection: [ElementSelection(path: [0, 0])]))
    let o = paragraphPanelLiveOverrides(model: model)
    #expect(o["text_selected"] as? Bool == true)
    #expect(o["area_text_selected"] as? Bool == true)
    #expect(o["left_indent"] as? Double == 18)
    #expect(o["right_indent"] as? Double == 9)
    #expect(o["hyphenate"] as? Bool == true)
    #expect(o["hanging_punctuation"] as? Bool == true)
    #expect(o["bullets"] as? String == "bullet-disc")
    #expect(o["numbered_list"] as? String == "")
}

@Test func paragraphPanelLiveOverridesNumListPopulatesNumberedDropdown() {
    // jas:list-style "num-*" routes to panel.numbered_list and
    // clears panel.bullets.
    let model = Model()
    let wrapper = Tspan(id: 0, content: "", jasRole: "paragraph",
                        jasListStyle: "num-decimal")
    let content = Tspan(id: 1, content: "1. item")
    let area = Element.text(Text(x: 0, y: 0, tspans: [wrapper, content],
                                  fontSize: 16, width: 200, height: 100))
    model.setDocumentForTest(Document(layers: [Layer(children: [area])],
                              selectedLayer: 0,
                              selection: [ElementSelection(path: [0, 0])]))
    let o = paragraphPanelLiveOverrides(model: model)
    #expect(o["numbered_list"] as? String == "num-decimal")
    #expect(o["bullets"] as? String == "")
}

@Test func paragraphPanelLiveOverridesAbsentWrapperLeavesDefaults() {
    // Area text without any wrapper tspan — text-kind flags fire and
    // default wrapper values are emitted so stale panel state never
    // leaks onto a wrapper-less text.
    let model = Model()
    let area = Element.text(Text(x: 0, y: 0, content: "hi",
                                  fontSize: 16, width: 200, height: 100))
    model.setDocumentForTest(Document(layers: [Layer(children: [area])],
                              selectedLayer: 0,
                              selection: [ElementSelection(path: [0, 0])]))
    let o = paragraphPanelLiveOverrides(model: model)
    #expect(o["text_selected"] as? Bool == true)
    #expect(o["area_text_selected"] as? Bool == true)
    #expect(o["left_indent"] as? Double == 0.0)
    #expect(o["bullets"] as? String == "")
    #expect(o["hyphenate"] as? Bool == false)
}

// MARK: - Phase 3c mixed-state aggregation

@Test func paragraphPanelLiveOverridesAgreesAcrossWrappers() {
    // Two wrapper tspans inside one text element, agreeing on every
    // attribute → those attributes appear in the override map.
    let model = Model()
    let w1 = Tspan(id: 0, content: "", jasRole: "paragraph",
                   jasLeftIndent: 12, jasHyphenate: true,
                   jasListStyle: "bullet-disc")
    let c1 = Tspan(id: 1, content: "first ")
    let w2 = Tspan(id: 2, content: "", jasRole: "paragraph",
                   jasLeftIndent: 12, jasHyphenate: true,
                   jasListStyle: "bullet-disc")
    let c2 = Tspan(id: 3, content: "second")
    let area = Element.text(Text(
        x: 0, y: 0, tspans: [w1, c1, w2, c2],
        fontSize: 16, width: 200, height: 100))
    model.setDocumentForTest(Document(layers: [Layer(children: [area])],
                              selectedLayer: 0,
                              selection: [ElementSelection(path: [0, 0])]))
    let o = paragraphPanelLiveOverrides(model: model)
    #expect(o["left_indent"] as? Double == 12)
    #expect(o["hyphenate"] as? Bool == true)
    #expect(o["bullets"] as? String == "bullet-disc")
}

/// Where the paragraphs differ in Hyphenate its box shows a dash, which is a
/// null; a marker that says nothing counts as off. Mirrors
/// `hyphenate_is_null_where_the_paragraphs_differ`.
@Test func hyphenateIsNullWhereTheParagraphsDiffer() {
    for (a, b, shown) in [(true, true, true), (nil, false, false), (true, nil, nil), (false, true, nil)] as [(Bool?, Bool?, Bool?)] {
        let model = Model()
        let text = Element.text(Text(x: 0, y: 0, tspans: [
            Tspan(id: 0, content: "", jasRole: "paragraph", jasHyphenate: a), Tspan(id: 1, content: "first "),
            Tspan(id: 2, content: "", jasRole: "paragraph", jasHyphenate: b), Tspan(id: 3, content: "second"),
        ], fontSize: 16, width: 200, height: 100))
        model.setDocumentForTest(Document(layers: [Layer(children: [text])], selectedLayer: 0,
                                          selection: [ElementSelection(path: [0, 0])]))
        let o = paragraphPanelLiveOverrides(model: model)["hyphenate"]
        #expect(shown == nil ? o is NSNull : o as? Bool == shown, "\(String(describing: a)) beside \(String(describing: b))")
    }
}

@Test func paragraphPanelNumberOnWhichTheParagraphsDifferIsBlank() {
    // PARAGRAPH.md §Selection model rule 2: two wrappers that differ on
    // left_indent (12 vs 24) have no one value, so the field is blank, and
    // not the number the panel held. A field they agree on shows its value.
    let model = Model()
    let w1 = Tspan(id: 0, content: "", jasRole: "paragraph", jasLeftIndent: 12)
    let c1 = Tspan(id: 1, content: "first ")
    let w2 = Tspan(id: 2, content: "", jasRole: "paragraph", jasLeftIndent: 24)
    let c2 = Tspan(id: 3, content: "second")
    let area = Element.text(Text(
        x: 0, y: 0, tspans: [w1, c1, w2, c2],
        fontSize: 16, width: 200, height: 100))
    model.setDocumentForTest(Document(layers: [Layer(children: [area])],
                              selectedLayer: 0,
                              selection: [ElementSelection(path: [0, 0])]))
    let o = paragraphPanelLiveOverrides(model: model)
    #expect(o["left_indent"] is NSNull)
    #expect(o["space_after"] as? Double == 0)
    // What the panel's body reads, and what its field then shows.
    let pid = "paragraph_panel_content"
    model.stateStore.initPanel(pid, defaults: ["left_indent": 7.0])
    let panel = model.stateStore.getPanelState(pid).merging(shownPanelState(pid, model: model)) { $1 }
    #expect(numberInputText(numberInputValue("panel.left_indent", least: 0, context: ["panel": panel])) == "")
    // An edit of another field writes that field alone, and no blank to the store.
    commitPanelField(model: model, panelId: pid, key: "right_indent", value: 5.0)
    guard case .text(let t) = model.document.getElement([0, 0]) else { Issue.record("no text"); return }
    let held = t.tspans.filter { $0.jasRole == "paragraph" }
    #expect(held.map { $0.jasLeftIndent } == [12, 24])
    #expect(held.map { $0.jasRightIndent } == [5, 5])
    #expect(model.stateStore.getPanel(pid, "left_indent") as? Double == 7)
}

@Test func paragraphPanelLiveOverridesMixedListStyleOmitsBothDropdowns() {
    // Wrappers split bullet vs numbered → both dropdowns omitted.
    let model = Model()
    let w1 = Tspan(id: 0, content: "", jasRole: "paragraph",
                   jasListStyle: "bullet-disc")
    let c1 = Tspan(id: 1, content: "•")
    let w2 = Tspan(id: 2, content: "", jasRole: "paragraph",
                   jasListStyle: "num-decimal")
    let c2 = Tspan(id: 3, content: "1.")
    let area = Element.text(Text(
        x: 0, y: 0, tspans: [w1, c1, w2, c2],
        fontSize: 16, width: 200, height: 100))
    model.setDocumentForTest(Document(layers: [Layer(children: [area])],
                              selectedLayer: 0,
                              selection: [ElementSelection(path: [0, 0])]))
    let o = paragraphPanelLiveOverrides(model: model)
    #expect(o["bullets"] == nil)
    #expect(o["numbered_list"] == nil)
}

// MARK: - Phase 4 panel→selection writes

private func selectAreaTextWithWrapper(_ model: Model) {
    let wrapper = Tspan(id: 0, content: "", jasRole: "paragraph")
    let body = Tspan(id: 1, content: "hello")
    let area = Element.text(Text(
        x: 0, y: 0, tspans: [wrapper, body],
        fontSize: 16, width: 200, height: 100))
    model.setDocumentForTest(Document(layers: [Layer(children: [area])],
                              selectedLayer: 0,
                              selection: [ElementSelection(path: [0, 0])]))
}

@Test func setParagraphPanelMutualExclusionRadio() {
    // Writing one of the seven alignment radio bools clears the
    // other six so the panel state can hold only one at a time.
    let store = StateStore()
    store.initPanel("paragraph_panel_content", defaults: [
        "align_left": true, "align_center": false, "align_right": false,
        "justify_left": false, "justify_center": false,
        "justify_right": false, "justify_all": false,
    ])
    applyParagraphPanelMutualExclusion(
        store: store, key: "justify_center", value: true)
    #expect(store.getPanel("paragraph_panel_content", "align_left") as? Bool == false)
    #expect(store.getPanel("paragraph_panel_content", "align_center") as? Bool == false)
    #expect(store.getPanel("paragraph_panel_content", "justify_left") as? Bool == false)
    // The function clears siblings only — the caller writes the new
    // value for `justify_center` itself.
}

@Test func setParagraphPanelMutualExclusionBulletsNumbered() {
    let store = StateStore()
    store.initPanel("paragraph_panel_content", defaults: [
        "bullets": "", "numbered_list": "num-decimal",
    ])
    applyParagraphPanelMutualExclusion(
        store: store, key: "bullets", value: "bullet-disc")
    #expect(store.getPanel("paragraph_panel_content", "numbered_list") as? String == "")
    // The reverse case.
    store.setPanel("paragraph_panel_content", "bullets", "bullet-disc")
    applyParagraphPanelMutualExclusion(
        store: store, key: "numbered_list", value: "num-decimal")
    #expect(store.getPanel("paragraph_panel_content", "bullets") as? String == "")
}

@Test func setParagraphPanelEmptyDoesNotClearOther() {
    // Setting bullets to "" (the "None" option) shouldn't blow away
    // the user's chosen numbered_list value.
    let store = StateStore()
    store.initPanel("paragraph_panel_content", defaults: [
        "bullets": "", "numbered_list": "num-decimal",
    ])
    applyParagraphPanelMutualExclusion(
        store: store, key: "bullets", value: "")
    #expect(store.getPanel("paragraph_panel_content", "numbered_list") as? String == "num-decimal")
}

@Test func applyParagraphPanelWritesIndentToWrapper() {
    let model = Model()
    selectAreaTextWithWrapper(model)
    let store = model.stateStore
    store.initPanel("paragraph_panel_content", defaults: [
        "left_indent": 18.0, "right_indent": 9.0,
    ])
    applyParagraphPanelToSelection(
        store: store, controller: Controller(model: model))
    let elem = model.document.getElement([0, 0])
    if case .text(let t) = elem {
        #expect(t.tspans[0].jasLeftIndent == 18.0)
        #expect(t.tspans[0].jasRightIndent == 9.0)
        #expect(t.tspans[0].jasRole == "paragraph")
    } else {
        #expect(Bool(false), "expected Text")
    }
}

@Test func applyParagraphPanelOmitsDefaults() {
    // Identity rule: zero / false / empty values produce nil on the
    // wrapper, not explicit zeros.
    let model = Model()
    selectAreaTextWithWrapper(model)
    let store = model.stateStore
    store.initPanel("paragraph_panel_content", defaults: [
        "align_left": true, "left_indent": 0.0, "right_indent": 0.0,
        "first_line_indent": 0.0, "space_before": 0.0, "space_after": 0.0,
        "hyphenate": false, "hanging_punctuation": false,
        "bullets": "", "numbered_list": "",
    ])
    applyParagraphPanelToSelection(
        store: store, controller: Controller(model: model))
    let elem = model.document.getElement([0, 0])
    if case .text(let t) = elem {
        let w = t.tspans[0]
        #expect(w.jasLeftIndent == nil)
        #expect(w.jasRightIndent == nil)
        #expect(w.jasSpaceBefore == nil)
        #expect(w.jasSpaceAfter == nil)
        #expect(w.jasHyphenate == nil)
        #expect(w.jasHangingPunctuation == nil)
        #expect(w.jasListStyle == nil)
        #expect(w.textAlign == nil)
        #expect(w.textAlignLast == nil)
    }
}

@Test func applyParagraphPanelAlignmentRadio() {
    // justify_center → text-align="justify", text-align-last="center".
    let model = Model()
    selectAreaTextWithWrapper(model)
    let store = model.stateStore
    store.initPanel("paragraph_panel_content", defaults: [
        "align_left": false, "justify_center": true,
    ])
    applyParagraphPanelToSelection(
        store: store, controller: Controller(model: model))
    let elem = model.document.getElement([0, 0])
    if case .text(let t) = elem {
        #expect(t.tspans[0].textAlign == "justify")
        #expect(t.tspans[0].textAlignLast == "center")
    }
}

@Test func resetParagraphPanelClearsWrapperAttrs() {
    let model = Model()
    selectAreaTextWithWrapper(model)
    let store = model.stateStore
    // Populate wrapper via apply.
    store.initPanel("paragraph_panel_content", defaults: [
        "left_indent": 24.0, "hyphenate": true, "bullets": "bullet-disc",
    ])
    applyParagraphPanelToSelection(
        store: store, controller: Controller(model: model))
    // Reset.
    resetParagraphPanel(store: store, controller: Controller(model: model))
    let elem = model.document.getElement([0, 0])
    if case .text(let t) = elem {
        let w = t.tspans[0]
        #expect(w.jasLeftIndent == nil)
        #expect(w.jasHyphenate == nil)
        #expect(w.jasListStyle == nil)
    }
    // Panel state itself reset.
    #expect(store.getPanel("paragraph_panel_content", "left_indent") as? Double == 0.0)
    #expect(store.getPanel("paragraph_panel_content", "hyphenate") as? Bool == false)
    #expect(store.getPanel("paragraph_panel_content", "bullets") as? String == "")
    #expect(store.getPanel("paragraph_panel_content", "align_left") as? Bool == true)
}

@Test func paragraphPanelSyncReadsWrapperAlignment() {
    // Wrapper carries text_align="justify", text_align_last="right"
    // → live overrides set justify_right=true, others false.
    let model = Model()
    let wrapper = Tspan(id: 0, content: "", jasRole: "paragraph",
                        textAlign: "justify", textAlignLast: "right")
    let body = Tspan(id: 1, content: "hi")
    let area = Element.text(Text(x: 0, y: 0, tspans: [wrapper, body],
                                  fontSize: 16, width: 200, height: 100))
    model.setDocumentForTest(Document(layers: [Layer(children: [area])],
                              selectedLayer: 0,
                              selection: [ElementSelection(path: [0, 0])]))
    let o = paragraphPanelLiveOverrides(model: model)
    #expect(o["justify_right"] as? Bool == true)
    #expect(o["align_left"] as? Bool == false)
    #expect(o["align_center"] as? Bool == false)
}

// MARK: - Phase 8 Justification dialog OK commit

@Test func applyJustificationDialogWritesNonDefaultAttrs() {
    let model = Model()
    selectAreaTextWithWrapper(model)
    let v = JustificationDialogValues(
        wordSpacingMin: 75, wordSpacingDesired: 95, wordSpacingMax: 150,
        letterSpacingMin: -5, letterSpacingDesired: 0, letterSpacingMax: 10,
        glyphScalingMin: 95, glyphScalingDesired: 100, glyphScalingMax: 105,
        autoLeading: 140, singleWordJustify: "left")
    applyJustificationDialogToSelection(v,
        controller: Controller(model: model))
    let elem = model.document.getElement([0, 0])
    if case .text(let t) = elem {
        let w = t.tspans[0]
        #expect(w.jasWordSpacingMin == 75)
        #expect(w.jasWordSpacingDesired == 95)
        #expect(w.jasWordSpacingMax == 150)
        #expect(w.jasLetterSpacingMin == -5)
        #expect(w.jasLetterSpacingDesired == nil)  // identity-omit
        #expect(w.jasLetterSpacingMax == 10)
        #expect(w.jasGlyphScalingMin == 95)
        #expect(w.jasGlyphScalingDesired == nil)   // identity-omit
        #expect(w.jasGlyphScalingMax == 105)
        #expect(w.jasAutoLeading == 140)
        #expect(w.jasSingleWordJustify == "left")
    }
}

@Test func applyJustificationDialogAllDefaultsWritesNothing() {
    let model = Model()
    selectAreaTextWithWrapper(model)
    let v = JustificationDialogValues(
        wordSpacingMin: 80, wordSpacingDesired: 100, wordSpacingMax: 133,
        letterSpacingMin: 0, letterSpacingDesired: 0, letterSpacingMax: 0,
        glyphScalingMin: 100, glyphScalingDesired: 100, glyphScalingMax: 100,
        autoLeading: 120, singleWordJustify: "justify")
    applyJustificationDialogToSelection(v,
        controller: Controller(model: model))
    let elem = model.document.getElement([0, 0])
    if case .text(let t) = elem {
        let w = t.tspans[0]
        #expect(w.jasWordSpacingMin == nil)
        #expect(w.jasWordSpacingDesired == nil)
        #expect(w.jasWordSpacingMax == nil)
        #expect(w.jasLetterSpacingMin == nil)
        #expect(w.jasLetterSpacingDesired == nil)
        #expect(w.jasLetterSpacingMax == nil)
        #expect(w.jasGlyphScalingMin == nil)
        #expect(w.jasGlyphScalingDesired == nil)
        #expect(w.jasGlyphScalingMax == nil)
        #expect(w.jasAutoLeading == nil)
        #expect(w.jasSingleWordJustify == nil)
    }
}

// MARK: - Phase 9 Hyphenation dialog OK commit

@Test func applyHyphenationDialogWritesNonDefaultAttrs() {
    let model = Model()
    selectAreaTextWithWrapper(model)
    let store = StateStore()
    store.initPanel("paragraph_panel_content", defaults: ["hyphenate": false])
    let v = HyphenationDialogValues(
        hyphenate: true,
        minWord: 8, minBefore: 3, minAfter: 2,  // minAfter default -> omitted
        limit: 2, zone: 36, bias: 0,            // bias default -> omitted
        capitalized: true)
    applyHyphenationDialogToSelection(v,
        controller: Controller(model: model), store: store)
    let elem = model.document.getElement([0, 0])
    if case .text(let t) = elem {
        let w = t.tspans[0]
        #expect(w.jasHyphenate == true)
        #expect(w.jasHyphenateMinWord == 8)
        #expect(w.jasHyphenateMinBefore == 3)
        #expect(w.jasHyphenateMinAfter == nil)  // identity-omit
        #expect(w.jasHyphenateLimit == 2)
        #expect(w.jasHyphenateZone == 36)
        #expect(w.jasHyphenateBias == nil)      // identity-omit
        #expect(w.jasHyphenateCapitalized == true)
    }
    // Master mirror: panel.hyphenate updated to dialog value.
    #expect(store.getPanel("paragraph_panel_content", "hyphenate") as? Bool == true)
}

@Test func applyHyphenationDialogAllDefaultsWritesNothing() {
    let model = Model()
    selectAreaTextWithWrapper(model)
    let store = StateStore()
    store.initPanel("paragraph_panel_content", defaults: ["hyphenate": false])
    let v = HyphenationDialogValues(
        hyphenate: false,
        minWord: 6, minBefore: 2, minAfter: 2,
        limit: 0, zone: 0, bias: 0, capitalized: false)
    applyHyphenationDialogToSelection(v,
        controller: Controller(model: model), store: store)
    let elem = model.document.getElement([0, 0])
    if case .text(let t) = elem {
        let w = t.tspans[0]
        #expect(w.jasHyphenate == nil)
        #expect(w.jasHyphenateMinWord == nil)
        #expect(w.jasHyphenateMinBefore == nil)
        #expect(w.jasHyphenateMinAfter == nil)
        #expect(w.jasHyphenateLimit == nil)
        #expect(w.jasHyphenateZone == nil)
        #expect(w.jasHyphenateBias == nil)
        #expect(w.jasHyphenateCapitalized == nil)
    }
}

/// The Hyphenation dialog's declared defaults ARE what an unattributed
/// paragraph renders with (ruled 2026-10-15, A2: 6 / 2 / 2). Derived from
/// the dialog's YAML, never typed: OK on the defaults writes no attribute,
/// and the layout reads an absent attribute as the same value. Mirrors Rust
/// `the_hyphenation_dialogs_defaults_are_what_an_unattributed_paragraph_renders`.
@Test func theHyphenationDialogsDefaultsAreWhatAnUnattributedParagraphRenders() throws {
    let defaults = try #require(WorkspaceData.load()?.dialogStateDefaults("paragraph_hyphenation"))
    func def(_ k: String) throws -> Double { try #require((defaults[k] as? NSNumber)?.doubleValue, "\(k)") }
    let (word, before, after) = (try def("hyphenate_min_word"), try def("hyphenate_min_before"),
                                 try def("hyphenate_min_after"))
    let model = Model()
    selectAreaTextWithWrapper(model)
    let store = StateStore()
    store.initPanel("paragraph_panel_content", defaults: ["hyphenate": false])
    applyHyphenationDialogToSelection(
        HyphenationDialogValues(hyphenate: true, minWord: word, minBefore: before, minAfter: after,
                                limit: try def("hyphenate_limit"), zone: try def("hyphenate_zone"),
                                bias: try def("hyphenate_bias"), capitalized: false),
        controller: Controller(model: model), store: store)
    guard case .text(let t) = model.document.getElement([0, 0]) else {
        Issue.record("the fixture is text"); return
    }
    #expect(t.tspans[0].jasHyphenate == true, "the control: the master switch was written")
    #expect(t.tspans[0].jasHyphenateMinWord == nil && t.tspans[0].jasHyphenateMinBefore == nil
            && t.tspans[0].jasHyphenateMinAfter == nil, "OK on the declared defaults writes no attribute")
    let seg = try #require(buildParagraphSegments(tspans: t.tspans, content: t.content, isArea: true).first)
    #expect(Double(seg.hyphenateMinWord) == word)
    #expect(Double(seg.hyphenateMinBefore) == before)
    #expect(Double(seg.hyphenateMinAfter) == after)
}

/// PARAGRAPH.md §Justification Dialog, "Mixed selection": a field the dialog
/// opened BLANK and the person did not touch is nil at OK, and leaves each
/// paragraph's own value; an edited field writes to all. Until 2026-10-15
/// nil CLEARED the attribute, although `JustificationDialogValues` already
/// said it "should not write". Mirrors Rust
/// `a_blank_justification_field_at_ok_leaves_each_paragraph_its_own_value`.
@Test func aBlankJustificationFieldAtOkLeavesEachParagraphItsOwnValue() throws {
    let here = URL(fileURLWithPath: #filePath)
    let svgURL = here.deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
        .appendingPathComponent("test_fixtures/svg/paragraph_justified_mixed.svg")
    let model = Model(document: svgToDocument(try String(contentsOf: svgURL, encoding: .utf8)))
    Controller(model: model).selectAll()
    func wrappers() -> [(Double?, Double?)] {
        model.document.selection.compactMap { es -> (Double?, Double?)? in
            guard case .text(let t) = model.document.getElement(es.path),
                  let w = t.tspans.first(where: { $0.jasRole == "paragraph" }) else { return nil }
            return (w.jasWordSpacingMin, w.jasWordSpacingDesired)
        }
    }
    let before = wrappers()
    #expect(before.count == 2 && before[0].0 == 70 && before[1].0 == 85, "the control: two paragraphs differ in min")
    applyJustificationDialogToSelection(JustificationDialogValues(
        wordSpacingMin: nil, wordSpacingDesired: 90, wordSpacingMax: 140,
        letterSpacingMin: 0, letterSpacingDesired: 0, letterSpacingMax: 0,
        glyphScalingMin: 100, glyphScalingDesired: 100, glyphScalingMax: 100,
        autoLeading: 110, singleWordJustify: "left"),
        controller: Controller(model: model))
    let after = wrappers()
    #expect(after.count == 2)
    #expect(after.map { $0.0 } == [70, 85], "the blank min is untouched on each paragraph")
    #expect(after.map { $0.1 } == [90, 90], "the edited desired writes to both")
}

/// The Hyphenation dialog's twin of the Justification rule. Mirrors Rust
/// `a_blank_hyphenation_field_at_ok_leaves_each_paragraph_its_own_value`.
@Test func aBlankHyphenationFieldAtOkLeavesEachParagraphItsOwnValue() throws {
    let here = URL(fileURLWithPath: #filePath)
    let svgURL = here.deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
        .appendingPathComponent("test_fixtures/svg/paragraph_hyphenated_mixed.svg")
    let model = Model(document: svgToDocument(try String(contentsOf: svgURL, encoding: .utf8)))
    Controller(model: model).selectAll()
    func wrappers() -> [(Double?, Double?)] {
        model.document.selection.compactMap { es -> (Double?, Double?)? in
            guard case .text(let t) = model.document.getElement(es.path),
                  let w = t.tspans.first(where: { $0.jasRole == "paragraph" }) else { return nil }
            return (w.jasHyphenateMinWord, w.jasHyphenateMinBefore)
        }
    }
    let before = wrappers()
    #expect(before.count == 2 && before[0].1 == 4 && before[1].1 == 5, "the control: min-before differs")
    let store = StateStore()
    store.initPanel("paragraph_panel_content", defaults: ["hyphenate": false])
    applyHyphenationDialogToSelection(HyphenationDialogValues(
        hyphenate: true, minWord: 9, minBefore: nil, minAfter: 3,
        limit: 0, zone: 0, bias: 0, capitalized: true),
        controller: Controller(model: model), store: store)
    let after = wrappers()
    #expect(after.map { $0.1 } == [4, 5], "the blank min-before is untouched on each paragraph")
    #expect(after.map { $0.0 } == [9, 9], "the edited min-word writes to both")
}
