import Testing
import Foundation
@testable import JasLib

// The Paragraph panel writes the POINT-TEXT anchor (council 2026-10-01, O25).
//
// Runs test_fixtures/paragraph_apply/text_anchor.json, the vector Rust runs as
// `paragraph_apply_text_anchor_corpus` (cross_language_test.rs). The corpus's
// `_doc` states the law: ALIGN_LEFT -> start (omitted, ""), ALIGN_CENTER ->
// middle, ALIGN_RIGHT -> end on the <text>; justify falls through to start;
// area text keeps the anchor the file gave it; text on a path has no field.

private func paragraphAnchorCorpus() -> [String: Any] {
    let thisFile = #filePath
    let panelsDir = (thisFile as NSString).deletingLastPathComponent
    let testsDir = (panelsDir as NSString).deletingLastPathComponent
    let jasSwiftDir = (testsDir as NSString).deletingLastPathComponent
    let fixtures = (jasSwiftDir as NSString).appendingPathComponent("../test_fixtures")
    let full = (fixtures as NSString)
        .appendingPathComponent("paragraph_apply/text_anchor.json")
    let path = (full as NSString).standardizingPath
    guard let data = FileManager.default.contents(atPath: path),
          let obj = try? JSONSerialization.jsonObject(with: data),
          let dict = obj as? [String: Any] else {
        fatalError("Failed to read paragraph_apply corpus: \(path)")
    }
    return dict
}

/// Each child of layer 0 as the corpus reads it: the anchor of a Text, `nil`
/// for anything with no anchor field.
private func anchorsOfLayer0(_ doc: Document) -> [String?] {
    doc.layers[0].children.map { e -> String? in
        if case .text(let t) = e { return t.textAnchor }
        return nil
    }
}

@Suite("Paragraph panel point-text anchor corpus")
struct ParagraphAnchorCorpusTests {

    @Test("the shared text_anchor corpus")
    func textAnchorCorpus() {
        let corpus = paragraphAnchorCorpus()
        let setup = svgToDocument(corpus["setup_svg"] as! String)
        // The setup is a PRECONDITION, refused by name (mirrors the Rust arm).
        let kinds = setup.layers[0].children.map { e -> String in
            switch e {
            case .text(let t): return t.isAreaText ? "area" : "point"
            case .textPath: return "path"
            default: return "other"
            }
        }
        #expect(kinds == ["point", "point", "area", "path", "point"],
                "paragraph_apply setup does not load as the corpus describes")
        var ran = 0
        for vec in corpus["vectors"] as! [[String: Any]] {
            let name = vec["name"] as! String
            let select = (vec["select"] as! [NSNumber]).map { ElementSelection.all([0, $0.intValue]) }
            let model = Model()
            model.setDocumentForTest(setup.replacing(selection: select))
            let store = model.stateStore
            store.initPanel("paragraph_panel_content", defaults: [:])
            for (k, v) in vec["panel"] as! [String: Any] {
                store.setPanel("paragraph_panel_content", k, v)
            }
            applyParagraphPanelToSelection(store: store, controller: Controller(model: model))
            let want = (vec["expected"] as! [Any]).map { $0 is NSNull ? nil : ($0 as! String) }
            #expect(anchorsOfLayer0(model.document) == want,
                    "paragraph_apply text_anchor '\(name)'")
            ran += 1
        }
        #expect(ran >= 5, "paragraph_apply corpus ran only \(ran) vectors")
    }

    @Test("the shared single_field_write corpus")
    func singleFieldWriteCorpus() {
        let thisFile = #filePath
        let panelsDir = (thisFile as NSString).deletingLastPathComponent
        let testsDir = (panelsDir as NSString).deletingLastPathComponent
        let jasSwiftDir = (testsDir as NSString).deletingLastPathComponent
        let fixtures = (jasSwiftDir as NSString).appendingPathComponent("../test_fixtures")
        let full = (fixtures as NSString)
            .appendingPathComponent("paragraph_apply/single_field_write.json")
        let path = (full as NSString).standardizingPath
        guard let data = FileManager.default.contents(atPath: path),
              let obj = try? JSONSerialization.jsonObject(with: data),
              let corpus = obj as? [String: Any] else {
            fatalError("Failed to read single_field_write corpus: \(path)")
        }

        func wrapperDict(_ tspans: [Tspan]) -> [String: Any] {
            guard let w = tspans.first(where: { $0.jasRole == "paragraph" }) else {
                Issue.record("expected paragraph wrapper")
                return [:]
            }
            var m: [String: Any] = [:]
            if let v = w.textAlign { m["text_align"] = v }
            if let v = w.textAlignLast { m["text_align_last"] = v }
            if let v = w.textIndent { m["text_indent"] = v }
            if let v = w.jasLeftIndent { m["jas_left_indent"] = v }
            if let v = w.jasRightIndent { m["jas_right_indent"] = v }
            if let v = w.jasSpaceBefore { m["jas_space_before"] = v }
            if let v = w.jasSpaceAfter { m["jas_space_after"] = v }
            if let v = w.jasHyphenate { m["jas_hyphenate"] = v }
            if let v = w.jasHangingPunctuation { m["jas_hanging_punctuation"] = v }
            if let v = w.jasListStyle { m["jas_list_style"] = v }
            return m
        }

        func dictsEqual(_ a: [String: Any], _ b: [String: Any]) -> Bool {
            guard a.count == b.count else { return false }
            for (k, va) in a {
                guard let vb = b[k] else { return false }
                if let ba = jsonBool(va), let bb = jsonBool(vb) {
                    if ba != bb { return false }
                } else if let na = jsonNumber(va), let nb = jsonNumber(vb) {
                    if abs(na - nb) > 1e-9 { return false }
                } else if let sa = va as? String, let sb = vb as? String {
                    if sa != sb { return false }
                } else {
                    return false
                }
            }
            return true
        }

        var ran = 0
        for vec in corpus["vectors"] as! [[String: Any]] {
            let name = vec["name"] as! String
            let setup = svgToDocument(vec["svg"] as! String)
            let select = (vec["select"] as! [NSNumber]).map { ElementSelection.all([0, $0.intValue]) }
            let model = Model()
            model.setDocumentForTest(setup.replacing(selection: select))
            let store = model.stateStore
            store.initPanel("paragraph_panel_content", defaults: [:])
            if let seed = vec["seed_panel"] as? [String: Any] {
                for (k, v) in seed {
                    store.setPanel("paragraph_panel_content", k, v)
                }
            }
            if let lb = vec["expect_live_before"] as? [String: Any] {
                let lv = paragraphPanelLiveOverrides(model: model)
                for (k, want) in lb {
                    let got = lv[k]
                    let ok: Bool
                    if let wb = jsonBool(want), let gb = jsonBool(got) { ok = (wb == gb) }
                    else if let wn = jsonNumber(want), let gn = jsonNumber(got) { ok = abs(wn - gn) < 1e-9 }
                    else if let ws = want as? String, let gs = got as? String { ok = (ws == gs) }
                    else { ok = false }
                    #expect(ok, "\(name) live_before[\(k)] got \(String(describing: got)) want \(want)")
                }
            }
            for step in vec["writes"] as! [[String: Any]] {
                if (step["reset"] as? Bool) == true {
                    resetParagraphPanel(store: store, controller: Controller(model: model))
                } else {
                    let field = step["field"] as! String
                    commitPanelField(
                        model: model,
                        panelId: "paragraph_panel_content",
                        key: field,
                        value: step["value"]
                    )
                }
            }
            if let la = vec["expect_live_after"] as? [String: Any] {
                let lv = paragraphPanelLiveOverrides(model: model)
                for (k, want) in la {
                    let got = lv[k]
                    let ok: Bool
                    if let wb = jsonBool(want), let gb = jsonBool(got) { ok = (wb == gb) }
                    else if let wn = jsonNumber(want), let gn = jsonNumber(got) { ok = abs(wn - gn) < 1e-9 }
                    else if let ws = want as? String, let gs = got as? String { ok = (ws == gs) }
                    else { ok = false }
                    #expect(ok, "\(name) live_after[\(k)] got \(String(describing: got)) want \(want)")
                }
            }
            let children = model.document.layers[0].children
            for (idx, exp) in (vec["expect_elements"] as! [[String: Any]]).enumerated() {
                let wantW = exp["wrapper"] as! [String: Any]
                switch children[idx] {
                case .text(let t):
                    if let wantA = exp["text_anchor"] as? String {
                        #expect(t.textAnchor == wantA, "\(name)[\(idx)] text_anchor got \(t.textAnchor) want \(wantA)")
                    }
                    let gotW = wrapperDict(t.tspans)
                    #expect(dictsEqual(gotW, wantW), "\(name)[\(idx)] wrapper got \(gotW) want \(wantW)")
                case .textPath(let tp):
                    let gotW = wrapperDict(tp.tspans)
                    #expect(dictsEqual(gotW, wantW), "\(name)[\(idx)] wrapper got \(gotW) want \(wantW)")
                default:
                    Issue.record("\(name)[\(idx)]: expected Text/TextPath")
                }
            }
            if let wantSteps = (vec["expect_undo_steps"] as? NSNumber)?.intValue {
                var undoSteps = 0
                while model.canUndo {
                    model.undo()
                    undoSteps += 1
                }
                #expect(undoSteps == wantSteps, "\(name) undo_steps got \(undoSteps) want \(wantSteps)")
            }
            ran += 1
        }
        #expect(ran >= 26, "single_field_write corpus ran only \(ran) vectors")
    }
}
