import Foundation
import Testing
@testable import JasLib

/// Red-first regression tests for Item 36(b) & (c) (row 675):
/// Swift Group A JSON scalar sites must match Rust `serde_json::Value` —
/// JSON booleans (`true`/`false`) are never numbers (`1`/`0`), and JSON
/// numbers (`0`/`1`) are never booleans (`false`/`true`).
struct JsonScalarSitesTests {

    private func jsonObj(_ s: String) throws -> [String: Any] {
        try #require(try JSONSerialization.jsonObject(with: Data(s.utf8)) as? [String: Any])
    }

    private func jsonVal(_ s: String) throws -> Any {
        let arr = try #require(try JSONSerialization.jsonObject(with: Data("[\(s)]".utf8)) as? [Any])
        return arr[0]
    }

    // MARK: - 36(b) Core: LiveElement, TspanPrimitives, WorkspaceTestJson, LayoutApply, OpApply, FifoEvents

    @Test func liveElementRecordedOpIgnoresBoolDx() {
        let svg = """
        <svg xmlns="http://www.w3.org/2000/svg" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" width="100" height="100">
          <g inkscape:groupmode="layer" inkscape:label="Layer 1">
            <rect id="r1" x="10" y="10" width="20" height="20" fill="#0000ff"/>
            <g id="rec1" data-jas-live="recorded" data-jas-inputs="r1" fill="#00a0a0"
               data-jas-ops='[{"op":"copy","params":{"from":["r1"],"dx":true,"dy":false},"targets":[]}]'>
              <path d="M0,0 L1,0 L1,1 Z"/>
            </g>
          </g>
        </svg>
        """
        let doc = svgToDocument(svg)
        let saved = documentToSvg(doc)
        // Rust reads `dx: true` as 0.0 -> copy stays at x=10 (not shifted to 11.3333).
        #expect(!saved.contains("11.3333"), "LiveElement recordedNum must ignore JSON bool true for dx")
    }

    @Test func tspanClipboardRejectsBoolNumberAndNumberBool() {
        let raw = #"{"tspans":[{"content":"a","font_size":true,"jas_no_break":1,"jas_hyphenate":1}]}"#
        let spans = tspansFromJsonClipboard(raw)
        #expect(spans != nil)
        #expect(spans?.first?.fontSize == nil, "JSON true must not coerce to fontSize 1.0")
        #expect(spans?.first?.jasNoBreak == nil, "JSON 1 must not coerce to jasNoBreak true")
        #expect(spans?.first?.jasHyphenate == nil, "JSON 1 must not coerce to jasHyphenate true")
    }

    @Test func workspaceTestJsonSeparatesBoolsAndNumbers() throws {
        var layout = WorkspaceLayout.defaultLayout()
        layout.ensurePaneLayout(viewportW: 1200, viewportH: 800)
        let base = workspaceToTestJson(layout)
        var obj = try jsonObj(base)
        obj["viewport_width"] = try jsonVal("true")
        if var anchored = obj["anchored"] as? [[String: Any]], !anchored.isEmpty,
           var dock = anchored[0]["dock"] as? [String: Any] {
            dock["width"] = try jsonVal("true")
            dock["collapsed"] = try jsonVal("1")
            dock["auto_hide"] = try jsonVal("1")
            if var groups = dock["groups"] as? [[String: Any]], !groups.isEmpty {
                groups[0]["collapsed"] = try jsonVal("1")
                groups[0]["active"] = try jsonVal("true")
                dock["groups"] = groups
            }
            anchored[0]["dock"] = dock
            obj["anchored"] = anchored
        }
        if var pl = obj["pane_layout"] as? [String: Any] {
            pl["viewport_width"] = try jsonVal("true")
            pl["canvas_maximized"] = try jsonVal("1")
            obj["pane_layout"] = pl
        }
        let mutatedData = try JSONSerialization.data(withJSONObject: obj)
        let mutatedJson = String(decoding: mutatedData, as: UTF8.self)
        let parsed = testJsonToWorkspace(mutatedJson)

        #expect(parsed.paneLayout?.viewportWidth == 0.0, "viewport_width: true must read as 0.0")
        #expect(parsed.paneLayout?.canvasMaximized == false, "canvas_maximized: 1 must read as false")
        if let firstDock = parsed.anchored.first?.1 {
            #expect(firstDock.width == 0.0, "dock.width: true must read as 0.0")
            #expect(firstDock.collapsed == false, "dock.collapsed: 1 must read as false")
            #expect(firstDock.autoHide == false, "dock.auto_hide: 1 must read as false")
            if let grp = firstDock.groups.first {
                #expect(grp.collapsed == false, "group.collapsed: 1 must read as false")
                #expect(grp.active == 0, "group.active: true must read as 0")
            }
        }
    }

    @Test func layoutApplySeparatesBoolsAndNumbers() throws {
        var layout = WorkspaceLayout.defaultLayout()
        layout.ensurePaneLayout(viewportW: 1200, viewportH: 800)
        let beforeMax = layout.paneLayout?.canvasMaximized
        let opMax = try jsonObj(#"{"op":"set_canvas_maximized","value":1}"#)
        layoutApply(&layout, opMax)
        #expect(layout.paneLayout?.canvasMaximized == beforeMax, "set_canvas_maximized value:1 must skip")

        let beforeJson = workspaceToTestJson(layout)
        let opResize = try jsonObj(#"{"op":"resize_pane","pane_id":true,"width":300,"height":true}"#)
        layoutApply(&layout, opResize)
        #expect(workspaceToTestJson(layout) == beforeJson, "resize_pane pane_id:true must skip")
    }

    @Test func opApplyMoveSelectionIgnoresBoolDx() throws {
        let svg = ##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><rect id="r1" x="10" y="10" width="20" height="20" fill="#ff0000"/></svg>"##
        let model = Model(document: svgToDocument(svg))
        let ctrl = Controller(model: model)
        ctrl.selectElement([0, 0])
        let before = model.document.layers[0].children[0].bounds
        let op = try jsonObj(#"{"op":"move_selection","dx":true,"dy":0}"#)
        _ = opApply(model, ctrl, op)
        let after = model.document.layers[0].children[0].bounds
        #expect(after.0 == before.0, "move_selection dx:true must read as 0.0, not 1.0")
    }

    @Test func fifoEventsRefusesBoolCoordinates() {
        #expect(throws: (any Error).self) {
            _ = try FifoEvents.parse(#"[{"kind":"left_down","at":[true,false]}]"#)
        }
    }

    // MARK: - 36(c) Interpreter, Panels, Dialogs, Menus

    @Test func settingGradientFieldRejectsBoolAngleAndNumberDither() throws {
        let g = Gradient()
        #expect(settingGradientField(g, "gradient_angle", try jsonVal("true")) == nil,
                "gradient_angle: true must be rejected")
        #expect(settingGradientField(g, "gradient_dither", try jsonVal("1")) == nil,
                "gradient_dither: 1 must be rejected")
        #expect(settingGradientField(g, "gradient_angle", try jsonVal("0"))?.angle == 0.0,
                "valid JSON 0 must still work for gradient_angle")
        #expect(settingGradientField(g, "gradient_angle", try jsonVal("1"))?.angle == 1.0,
                "valid JSON 1 must still work for gradient_angle")
    }

    @Test func exprValueFromJsonPathRejectsBoolElement() throws {
        let v = Value.fromJson(try jsonObj(#"{"__path__":[true]}"#))
        if case .path = v {
            Issue.record("Value.fromJson must not decode {\"__path__\":[true]} as .path")
        }
    }

    @Test func panelLayoutRejectsBoolWidthAndNumberVisible() throws {
        let panel = try jsonObj(#"{"content":{"type":"container","style":{"width":true,"padding":true},"children":[{"type":"button","id":"b1","visible":0}]}}"#)
        let res = PanelLayout.layoutPanel(panel, availW: 200)
        // With width: true ignored (stays 200, not 1), padding: true ignored (0, not 1),
        // and visible: 0 ignored (not hidden), both root and child [0] are present.
        #expect(res.count == 2, "visible: 0 must not hide widget")
        let rootRect = res.first?["rect"] as? [String: Any]
        #expect((rootRect?["w"] as? Int) == 200, "style.width: true must not clamp container to 1px")
        let childRect = res.last?["rect"] as? [String: Any]
        #expect((childRect?["x"] as? Int) == 0, "style.padding: true must not add 1px padding")
    }

    @Test func propertiesPanelSyncRejectsBoolNumber() throws {
        let svg = ##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><rect id="r1" x="20" y="20" width="30" height="30" fill="#ff0000"/></svg>"##
        let model = Model(document: svgToDocument(svg))
        let ctrl = Controller(model: model)
        ctrl.selectElement([0, 0])
        let before = model.document.layers[0].children[0].bounds
        applyPropertiesField(controller: ctrl, field: "x", value: try jsonVal("true"))
        let after = model.document.layers[0].children[0].bounds
        #expect(after.0 == before.0, "applyPropertiesField(x: true) must ignore JSON bool")
    }

    @Test func widgetSelectedInIdEqualsSeparatesBoolAndNumber() throws {
        #expect(!widgetSelectedInIdEquals(try jsonVal("true"), try jsonVal("1")))
        #expect(!widgetSelectedInIdEquals(try jsonVal("false"), try jsonVal("0")))
        #expect(widgetSelectedInIdEquals(try jsonVal("1"), try jsonVal("1.0")))
        #expect(widgetSelectedInIdEquals(try jsonVal("true"), true))
    }
}
