import Foundation
import Testing
@testable import JasLib

/// The toolbar's double-click on a tool with a `tool_options_dialog` (Rotate,
/// Scale, Shear, the brushes, the eyedropper): ``DialogWidgetActions/openToolOptions``,
/// which ``ContentView`` calls. The dialog must open IN THE STORE, as a menu
/// or panel opener's does, or nothing behind it works: a typed field's write
/// (``DialogWidgetActions/write``) is a store write and is dropped with no
/// dialog open, `on_change` never fires, and no preview snapshot exists.
@Suite struct ToolOptionsDialogTests {
    @Test func theToolbarOpensRotateOptionsInTheStoreAndATypedFieldIsKept() throws {
        let m = Model(document: Document())
        let opened = DialogWidgetActions.openToolOptions("rotate_options", model: m)
        #expect(opened?.id == "rotate_options")
        #expect(m.stateStore.getDialogId() == "rotate_options",
                "the dialog is open in the store, not only in the view")
        DialogWidgetActions.write("angle", 30, store: m.stateStore)
        let angle = (m.stateStore.getDialogState()["angle"] as? NSNumber)?.doubleValue
        #expect(angle == 30, "a typed angle is kept by the open dialog")
        #expect((opened?.state["angle"] as? NSNumber) != nil,
                "the view's state comes from the store's dialog, so it carries its fields")
    }

    /// The Mac starts with no document. A dialog the app itself opens then (the
    /// notice of a file that is not opened) is shown, and its OK closes it.
    @Test func aNoticeOpensAndClosesWithNoDocument() throws {
        for m in [nil, Model(document: Document())] {
            let d = try #require(DialogWidgetActions.openFromHost("open_refused_notice", params: ["filename": "not finished.svg"], model: m))
            #expect(d.state["filename"] as? String == "not finished.svg")
            #expect(DialogWidgetActions.press("no_such_action", params: [:], d, model: nil)?.id == d.id, "no document: only a close acts")
            #expect(DialogWidgetActions.press("dismiss_dialog", params: [:], d, model: m) == nil)
        }
    }

    /// A param is a VALUE. The toolbar's Fill square opens the picker on the
    /// fill: evaluated, the word `fill` was null, so the picker opened with the
    /// stroke's colour and its OK, which asks for `fill` or `stroke`, set neither.
    @Test func thePickerOfTheToolbarKnowsItsTarget() throws {
        let live: [String: Any] = ["fill_color": "#112233", "stroke_color": "#445566"]
        for (target, want) in [("fill", "#112233"), ("stroke", "#445566")] {
            let d = try #require(openYamlDialog(dialogId: "color_picker", params: ["target": target], liveState: live))
            #expect(d.params["target"] as? String == target)
            #expect(d.state["color"] as? String == want)
        }
    }

    /// Opening through the store must not change what the dialog OPENS with:
    /// `init` now reads the model's store where it read `stateDefaults()`, so
    /// an unseeded store would open every field at null (the risk STATUS-jas
    /// named before item 11 seeded it). Every tool's options dialog, read from
    /// the bundle, opens with the values the view-only route gave it.
    @Test func everyToolOptionsDialogOpensWithTheValuesTheViewRouteGave() throws {
        let ws = try #require(WorkspaceData.load())
        let tools = ws.data["tools"] as? [String: Any] ?? [:]
        let ids = tools.values.compactMap { ($0 as? [String: Any])?["tool_options_dialog"] as? String }
        #expect(ids.count >= 6, "the bundle's tools declare \(ids.count) options dialogs")
        for id in Set(ids).sorted() {
            let old = try #require(openYamlDialog(dialogId: id, params: [:], liveState: ws.stateDefaults()))
            let new = try #require(DialogWidgetActions.openToolOptions(id, model: Model(document: Document())))
            // The view's route may leave a null field out (a transform dialog's point).
            let filled = { (state: [String: Any]) in Set(state.filter { !($0.value is NSNull) }.keys) }
            #expect(filled(new.state) == filled(old.state), "\(id): the same fields")
            for (k, v) in old.state {
                #expect("\(new.state[k] ?? "nil")" == "\(v)", "\(id).\(k): store \(new.state[k] ?? "nil"), view \(v)")
            }
        }
    }

    private func findWidget(in node: Any?, id: String) -> [String: Any]? {
        if let dict = node as? [String: Any] {
            if dict["id"] as? String == id { return dict }
            for v in dict.values {
                if let found = findWidget(in: v, id: id) { return found }
            }
        } else if let arr = node as? [Any] {
            for item in arr {
                if let found = findWidget(in: item, id: id) { return found }
            }
        }
        return nil
    }

    /// Row 871: File > Document Setup opens in the model's store so a typed
    /// Bleed Top value stays after Tab and OK writes it into the document.
    @Test func documentSetupOpenedFromHostKeepsTypedBleedTopAndCommitsOnOk() throws {
        let m = Model(document: Document())
        let opened = try #require(DialogWidgetActions.openFromHost("document_setup", params: [:], model: m))
        #expect(opened.id == "document_setup")
        #expect(m.stateStore.getDialogId() == "document_setup")

        DialogWidgetActions.write("bleed_top", 7.0, store: m.stateStore)
        let typed = (m.stateStore.getDialogState()["bleed_top"] as? NSNumber)?.doubleValue
        #expect(typed == 7.0, "a typed bleed_top stays in the store instead of reverting to 0")

        let ws = try #require(WorkspaceData.load())
        let dlgDef = try #require(ws.dialog("document_setup"))
        let okBtn = try #require(findWidget(in: dlgDef, id: "ds_ok"))
        let rawParams = (okBtn["params"] as? [String: Any]) ?? [:]
        var ds = opened
        ds.state = m.stateStore.getDialogState()
        let ctx = dialogBodyContext(ds, model: m, outer: ["active_document": buildActiveDocumentView(model: m)])
        let resolved = DialogWidgetActions.resolveParams(rawParams, context: ctx)
        let after = DialogWidgetActions.press("document_setup_confirm", params: resolved, ds, model: m)
        #expect(after == nil, "OK closes Document Setup")
        #expect(m.stateStore.getDialogId() == nil)
        #expect(m.document.documentSetup.bleedTop == 7.0, "OK commits bleed_top into the document")
    }

    /// Row 871: File > Print opens in the model's store so typing Placement X = 3
    /// keeps both 3 and the Range menu ("all"), and Done writes it to the document.
    @Test func printDialogOpenedFromHostKeepsATypedFieldAndRangeMenu() throws {
        let m = Model(document: Document())
        let opened = try #require(DialogWidgetActions.openFromHost("print", params: [:], model: m))
        #expect(opened.id == "print")
        #expect(m.stateStore.getDialogId() == "print")
        #expect(opened.state["artboard_range_mode"] as? String == "all")

        DialogWidgetActions.write("placement_x", 3, store: m.stateStore)
        let storeState = m.stateStore.getDialogState()
        #expect((storeState["placement_x"] as? NSNumber)?.intValue == 3, "the typed placement stays 3")
        #expect(storeState["artboard_range_mode"] as? String == "all",
                "Range menu keeps 'all' instead of going empty")

        let ws = try #require(WorkspaceData.load())
        let dlgDef = try #require(ws.dialog("print"))
        let doneBtn = try #require(findWidget(in: dlgDef, id: "pr_done"))
        let rawParams = (doneBtn["params"] as? [String: Any]) ?? [:]
        var ds = opened
        ds.state = storeState
        let ctx = dialogBodyContext(ds, model: m, outer: ["active_document": buildActiveDocumentView(model: m)])
        let resolved = DialogWidgetActions.resolveParams(rawParams, context: ctx)
        let after = DialogWidgetActions.press("print_dialog_done", params: resolved, ds, model: m)
        #expect(after == nil, "Done closes Print")
        #expect(m.stateStore.getDialogId() == nil)
        #expect(m.document.printPreferences.placementX == 3, "Done commits it into the document")
    }

    /// Row 871: the toolbar's Color Picker opens in the model's store for both
    /// fill and stroke, runs YAML hex setters, applies on OK, and closes.
    @Test func toolbarColorPickerOpensInStoreKeepsTypedHexAndAppliesOnOk() throws {
        let ws = try #require(WorkspaceData.load())
        let dlgDef = try #require(ws.dialog("color_picker"))
        let okBtn = try #require(findWidget(in: dlgDef, id: "cp_ok"))

        for (forFill, target) in [(true, "fill"), (false, "stroke")] {
            let m = Model(document: Document())
            m.defaultFill = Fill(color: .rgb(r: 0, g: 0, b: 1, a: 1))
            m.defaultStroke = Stroke(color: .rgb(r: 0, g: 1, b: 0, a: 1))

            let opened = try #require(DialogWidgetActions.openToolbarColorPicker(forFill: forFill, model: m))
            #expect(opened.id == "color_picker")
            #expect(m.stateStore.getDialogId() == "color_picker")
            #expect(opened.params["target"] as? String == target)
            #expect(opened.state["color"] as? String == (forFill ? "#0000ff" : "#00ff00"))

            DialogWidgetActions.write("hex", "ff0000", store: m.stateStore)
            #expect(m.stateStore.getDialogState()["color"] as? String == "#ff0000",
                    "\(target): hex setter updates dialog.color in store")

            var ds = opened
            ds.state = m.stateStore.getDialogState()
            let ctx = dialogBodyContext(ds, model: m, outer: ["active_document": buildActiveDocumentView(model: m)])
            var closed = false
            let route = PanelWidgetEvents(model: m, panelId: nil, scope: ctx, onDialogClosed: { closed = true })
            _ = route.click(okBtn)
            #expect(closed, "\(target): OK closes the Color Picker overlay")
            #expect(m.stateStore.getDialogId() == nil, "\(target): OK closes the dialog in the store")
            if forFill {
                #expect(m.defaultFill?.color == .rgb(r: 1, g: 0, b: 0, a: 1))
            } else {
                #expect(m.defaultStroke?.color == .rgb(r: 1, g: 0, b: 0, a: 1))
            }
        }
    }

    /// Row 871: `openFromHost` passes literal param values verbatim when a
    /// document is open (filenames with spaces, boolean unread-part flags).
    @Test func openFromHostPassesLiteralParamsVerbatimWithDocumentOpen() throws {
        let m = Model(document: Document())
        let refused = try #require(DialogWidgetActions.openFromHost(
            "open_refused_notice",
            params: ["filename": "not finished.svg"],
            model: m
        ))
        #expect(m.stateStore.getDialogId() == "open_refused_notice")
        #expect(refused.state["filename"] as? String == "not finished.svg")

        let unread = try #require(DialogWidgetActions.openFromHost(
            "open_unread_notice",
            params: ["mask": true, "filter": true, "can_overwrite": true],
            model: m
        ))
        #expect(m.stateStore.getDialogId() == "open_unread_notice")
        #expect(jsonBool(unread.state["can_overwrite"]) == true)
        #expect(unread.state["parts"] as? String == "masks and filters")
    }

    /// Row 871 LOW: with no document open (`model: nil`), OK closes view-only
    /// dialogs (tool options, Document Setup, Color Picker) while non-closing
    /// actions (Reset, unknown action) keep the dialog open.
    @Test func okClosesDialogWithNoDocumentOpenWhileNonClosingActionStaysOpen() throws {
        let rot = try #require(DialogWidgetActions.openToolOptions("rotate_options", model: nil))
        #expect(DialogWidgetActions.press("rotate_options_reset", params: [:], rot, model: nil)?.id == "rotate_options")
        #expect(DialogWidgetActions.press("rotate_options_confirm", params: [:], rot, model: nil) == nil)

        let ds = try #require(DialogWidgetActions.openFromHost("document_setup", params: [:], model: nil))
        #expect(DialogWidgetActions.press("document_setup_confirm", params: [:], ds, model: nil) == nil)

        let ws = try #require(WorkspaceData.load())
        let cpDef = try #require(ws.dialog("color_picker"))
        let cpOk = try #require(findWidget(in: cpDef, id: "cp_ok"))
        #expect(DialogWidgetActions.clickBehaviorClosesDialog(cpOk))
        #expect(!DialogWidgetActions.clickBehaviorClosesDialog(["id": "noop", "type": "button"]))
    }
}
