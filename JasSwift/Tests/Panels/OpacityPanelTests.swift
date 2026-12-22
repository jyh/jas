import AppKit
import Foundation
import SwiftUI
import Testing
@testable import JasLib

// ── OpacityPanelState defaults ───────────────────────────────

@Test func opacityPanelStateDefaultBlendModeIsNormal() {
    let s = OpacityPanelState()
    #expect(s.blendMode == .normal)
}

@Test func opacityPanelStateDefaultOpacityIs100() {
    let s = OpacityPanelState()
    #expect(s.opacity == 100.0)
}

@Test func opacityPanelStateDefaultTogglesAreFalse() {
    let s = OpacityPanelState()
    #expect(s.thumbnailsHidden == false)
    #expect(s.optionsShown == false)
}

@Test func opacityPanelStateDefaultNewMasksClippingTrue() {
    let s = OpacityPanelState()
    #expect(s.newMasksClipping == true)
}

@Test func opacityPanelStateDefaultNewMasksInvertedFalse() {
    let s = OpacityPanelState()
    #expect(s.newMasksInverted == false)
}

// ── Menu shape ───────────────────────────────────────────────

@Test func opacityPanelMenuHasSpecItemsPlusClose() {
    // Ten spec items (OPACITY.md panel menu) + Close Opacity = 11 non-separator
    // items. Three separators divide the spec groups; a fourth precedes Close.
    let items = OpacityPanel.menuItems()
    let seps = items.filter { if case .separator = $0 { return true }; return false }.count
    let others = items.count - seps
    #expect(seps == 4)
    #expect(others == 11)
}

@Test func opacityPanelMenuHasFourPanelLocalToggles() {
    let items = OpacityPanel.menuItems()
    var toggleCmds: [String] = []
    for item in items {
        if case .toggle(_, let cmd) = item {
            toggleCmds.append(cmd)
        }
    }
    #expect(toggleCmds.contains("toggle_opacity_thumbnails"))
    #expect(toggleCmds.contains("toggle_opacity_options"))
    #expect(toggleCmds.contains("toggle_new_masks_clipping"))
    #expect(toggleCmds.contains("toggle_new_masks_inverted"))
}

@Test func opacityPanelMenuHasFourMaskLifecycleActionsInOrder() {
    // The menu DATA now comes from workspace/panels/opacity.yaml
    // (review #15). A row with a `checked_when` is a toggle, so Page Isolated
    // Blending (checked from the document's flag since row 192) and Page
    // Knockout Group (since row 209, when every active renderer built the A7
    // bracket) are toggles, and `close_panel` follows the mask-lifecycle
    // group directly.
    let items = OpacityPanel.menuItems()
    var actionCmds: [String] = []
    var toggleCmds: [String] = []
    for item in items {
        if case .action(_, let cmd, _) = item {
            actionCmds.append(cmd)
        }
        if case .toggle(_, let cmd) = item {
            toggleCmds.append(cmd)
        }
    }
    #expect(actionCmds == [
        "make_opacity_mask",
        "release_opacity_mask",
        "disable_opacity_mask",
        "unlink_opacity_mask",
        "close_panel",
    ])
    #expect(toggleCmds.contains("toggle_page_isolated_blending"), "\(toggleCmds)")
    #expect(toggleCmds.contains("toggle_page_knockout_group"), "\(toggleCmds)")
}

// ── Dispatch toggles panel-local state ───────────────────────

private func makeLayoutAndAddr() -> (WorkspaceLayout, PanelAddr) {
    var layout = WorkspaceLayout.defaultLayout()
    // First panel of the first group in the first anchored dock. Opacity
    // tests only need a valid addr; close_panel isn't called in these.
    let addr = PanelAddr(
        group: GroupAddr(dockId: layout.anchored[0].1.id, groupIdx: 0),
        panelIdx: 0
    )
    return (layout, addr)
}

@Test func opacityPanelDispatchToggleThumbnailsFlipsField() {
    var (layout, addr) = makeLayoutAndAddr()
    let m = Model()
    #expect(layout.opacityPanel.thumbnailsHidden == false)
    OpacityPanel.dispatch("toggle_opacity_thumbnails", addr: addr, layout: &layout, model: m)
    #expect(layout.opacityPanel.thumbnailsHidden == true)
    OpacityPanel.dispatch("toggle_opacity_thumbnails", addr: addr, layout: &layout, model: m)
    #expect(layout.opacityPanel.thumbnailsHidden == false)
}

@Test func opacityPanelPreferencesToggleWithNoDocumentOpen() {
    // With no document open the dock passes no model; the four panel-local
    // toggles are the layout's and still flip (the native route did).
    var (layout, addr) = makeLayoutAndAddr()
    OpacityPanel.dispatch("toggle_opacity_thumbnails", addr: addr, layout: &layout)
    OpacityPanel.dispatch("toggle_new_masks_clipping", addr: addr, layout: &layout)
    #expect(layout.opacityPanel.thumbnailsHidden == true)
    #expect(layout.opacityPanel.newMasksClipping == false)
}

@Test func opacityPanelDispatchToggleOptionsFlipsField() {
    var (layout, addr) = makeLayoutAndAddr()
    let m = Model()
    #expect(layout.opacityPanel.optionsShown == false)
    OpacityPanel.dispatch("toggle_opacity_options", addr: addr, layout: &layout, model: m)
    #expect(layout.opacityPanel.optionsShown == true)
}

@Test func opacityPanelDispatchToggleNewMasksClippingFlipsFromDefaultTrue() {
    var (layout, addr) = makeLayoutAndAddr()
    let m = Model()
    #expect(layout.opacityPanel.newMasksClipping == true)
    OpacityPanel.dispatch("toggle_new_masks_clipping", addr: addr, layout: &layout, model: m)
    #expect(layout.opacityPanel.newMasksClipping == false)
}

@Test func opacityPanelDispatchToggleNewMasksInvertedFlipsFromDefaultFalse() {
    var (layout, addr) = makeLayoutAndAddr()
    let m = Model()
    #expect(layout.opacityPanel.newMasksInverted == false)
    OpacityPanel.dispatch("toggle_new_masks_inverted", addr: addr, layout: &layout, model: m)
    #expect(layout.opacityPanel.newMasksInverted == true)
}

@Test func opacityPanelDispatchMaskLifecycleDoesNotTouchPanelState() {
    // Mask-lifecycle commands route to the Controller and operate on
    // the document; they must not mutate panel-local state (which
    // governs UI chrome).
    var (layout, addr) = makeLayoutAndAddr()
    let m = Model()
    let before = layout.opacityPanel
    OpacityPanel.dispatch("make_opacity_mask", addr: addr, layout: &layout, model: m)
    OpacityPanel.dispatch("release_opacity_mask", addr: addr, layout: &layout, model: m)
    OpacityPanel.dispatch("disable_opacity_mask", addr: addr, layout: &layout, model: m)
    OpacityPanel.dispatch("unlink_opacity_mask", addr: addr, layout: &layout, model: m)
    #expect(before == layout.opacityPanel)
}

// ── Integration: dispatch routes to Controller when model is passed ──

private func setupOneRectSelectionModel() -> Model {
    let rect = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10))
    let layer = Layer(name: "L0", children: [rect])
    let doc = Document(layers: [layer], selection: [
        ElementSelection.all([0, 0]),
    ])
    return Model(document: doc)
}

@Test func dispatchMakeOpacityMaskCreatesMaskOnSelection() {
    var (layout, addr) = makeLayoutAndAddr()
    let model = setupOneRectSelectionModel()
    OpacityPanel.dispatch("make_opacity_mask", addr: addr, layout: &layout, model: model)
    #expect(selectionHasMask(model.document) == true)
}

@Test func dispatchMakeUsesDocumentDefaultsForClipInvert() {
    var (layout, addr) = makeLayoutAndAddr()
    layout.opacityPanel.newMasksClipping = false
    layout.opacityPanel.newMasksInverted = true
    let model = setupOneRectSelectionModel()
    OpacityPanel.dispatch("make_opacity_mask", addr: addr, layout: &layout, model: model)
    let m = model.document.getElement([0, 0]).mask
    #expect(m?.clip == false)
    #expect(m?.invert == true)
}

@Test func dispatchReleaseClearsMaskOnSelection() {
    var (layout, addr) = makeLayoutAndAddr()
    let model = setupOneRectSelectionModel()
    OpacityPanel.dispatch("make_opacity_mask", addr: addr, layout: &layout, model: model)
    OpacityPanel.dispatch("release_opacity_mask", addr: addr, layout: &layout, model: model)
    #expect(selectionHasMask(model.document) == false)
}

@Test func dispatchDisableAndUnlinkToggleMaskFields() {
    var (layout, addr) = makeLayoutAndAddr()
    let model = setupOneRectSelectionModel()
    OpacityPanel.dispatch("make_opacity_mask", addr: addr, layout: &layout, model: model)
    OpacityPanel.dispatch("disable_opacity_mask", addr: addr, layout: &layout, model: model)
    #expect(model.document.getElement([0, 0]).mask?.disabled == true)
    OpacityPanel.dispatch("unlink_opacity_mask", addr: addr, layout: &layout, model: model)
    #expect(model.document.getElement([0, 0]).mask?.linked == false)
}

// ── isChecked ────────────────────────────────────────────────

@Test func opacityPanelIsCheckedReflectsPanelState() {
    var layout = WorkspaceLayout.defaultLayout()
    #expect(panelIsChecked(.opacity, cmd: "toggle_opacity_thumbnails", layout: layout) == false)
    #expect(panelIsChecked(.opacity, cmd: "toggle_new_masks_clipping", layout: layout) == true)
    layout.opacityPanel.thumbnailsHidden = true
    layout.opacityPanel.newMasksClipping = false
    #expect(panelIsChecked(.opacity, cmd: "toggle_opacity_thumbnails", layout: layout) == true)
    #expect(panelIsChecked(.opacity, cmd: "toggle_new_masks_clipping", layout: layout) == false)
}

@Test func opacityPanelIsCheckedReturnsFalseForUnknownCommand() {
    let layout = WorkspaceLayout.defaultLayout()
    #expect(panelIsChecked(.opacity, cmd: "nonexistent", layout: layout) == false)
    #expect(panelIsChecked(.opacity, cmd: "make_opacity_mask", layout: layout) == false)
}

// ── Opacity preview law & rendering (Row 664 / Item 33) ──────

@Test func opacityPreviewCorpus() throws {
    let root = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    let data = try Data(
        contentsOf: root.appendingPathComponent("test_fixtures")
            .appendingPathComponent("opacity_preview/previews.json")
    )
    let json = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
    let cases = try #require(json["cases"] as? [[String: Any]])
    #expect(cases.count >= 18)
    for c in cases {
        let name = try #require(c["name"] as? String)
        let doc = svgToDocument(try #require(c["svg"] as? String))
        let rawSel = try #require(c["selection"] as? [[Int]])
        let key = try #require(c["key"] as? String)
        let exp = try #require(c["expect"] as? [String: Any])
        let got = resolveOpacityPreview(doc, selection: rawSel, key: key)
        #expect(got.kind.rawValue == (exp["kind"] as? String), "\(name): kind")
        let expPath = exp["element_path"] as? [Int]
        #expect(got.elementPath == expPath, "\(name): element_path")
        #expect(got.ground.rawValue == (exp["ground"] as? String), "\(name): ground")
        #expect(got.dimmed == (exp["dimmed"] as? Bool), "\(name): dimmed")
    }
}

@Test func opacityPreviewSvgEmitsGroundGlyphAndDimmedGroup() throws {
    let svgSrc = ##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:jas="urn:jas:1" viewBox="0 0 100 100"><defs><mask id="m1" jas:disabled="true"><circle cx="50" cy="50" r="30" fill="#ffffff"/></mask></defs><rect x="10" y="10" width="80" height="80" fill="#e00" jas:mask="url(#m1)"/></svg>"##
    var doc = svgToDocument(svgSrc)

    let (g0, s0) = opacityPreviewSvg(doc, key: "mask")
    #expect(g0 == .white)
    #expect(s0.contains("<circle") && s0.contains("<line"))
    #expect(NSImage(data: Data(s0.utf8)) != nil, "empty-mask glyph SVG must decode via NSImage")

    doc = doc.replacing(selection: [.all([0, 0])])
    let (gc, sc) = opacityPreviewSvg(doc, key: "content")
    #expect(gc == .white)
    #expect(sc.contains("#ffffff") && sc.contains("<rect") && !sc.contains("jas:mask="))
    #expect(NSImage(data: Data(sc.utf8)) != nil, "content preview SVG must decode via NSImage")

    let (gm, sm) = opacityPreviewSvg(doc, key: "mask")
    #expect(gm == .black)
    #expect(sm.contains("#000000") && sm.contains("opacity=\"0.3333\"") && sm.contains("<circle"))
    #expect(NSImage(data: Data(sm.utf8)) != nil, "disabled mask preview SVG must decode via NSImage")
}

@MainActor
@Test func opacityPanelRendersPreviewTilesOnMac() throws {
    let ws = try #require(WorkspaceData.load())
    let panel = try #require(ws.panel("opacity_panel_content"))
    let content = try #require(panel["content"] as? [String: Any])
    let svgSrc = ##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><defs><mask id="m1"><circle cx="50" cy="50" r="32" fill="#cccccc"/></mask></defs><rect x="10" y="10" width="80" height="80" fill="#ee2222" mask="url(#m1)"/></svg>"##
    let photoDir = ProcessInfo.processInfo.environment["JAS_OPACITY_PHOTO_DIR"]

    func rgbaPixels(_ rep: NSBitmapImageRep) throws -> [UInt8] {
        let cg = try #require(rep.cgImage)
        let w = cg.width, h = cg.height
        var buf = [UInt8](repeating: 0, count: w * h * 4)
        let cs = CGColorSpace(name: CGColorSpace.sRGB)!
        let ctx = try #require(CGContext(
            data: &buf,
            width: w,
            height: h,
            bitsPerComponent: 8,
            bytesPerRow: w * 4,
            space: cs,
            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
        ))
        ctx.draw(cg, in: CGRect(x: 0, y: 0, width: w, height: h))
        return buf
    }

    func countRedAndBlack(_ rep: NSBitmapImageRep) throws -> (red: Int, black: Int) {
        let px = try rgbaPixels(rep)
        var red = 0, black = 0
        for i in stride(from: 0, to: px.count, by: 4) {
            let r = px[i], g = px[i + 1], b = px[i + 2]
            if r > 180 && g < 70 && b < 70 { red += 1 }
            if r < 15 && g < 15 && b < 15 { black += 1 }
        }
        return (red, black)
    }

    func renderShot(_ name: String, doc: JasLib.Document) throws -> NSBitmapImageRep {
        let model = Model(document: doc)
        var ctx = buildSelectionPredicates(model: model)
        ctx["panel"] = [
            "blend_mode": "normal",
            "opacity": 100.0,
            "thumbnails_hidden": false,
            "slider_shown": false,
            "options_shown": false,
            "new_masks_clipping": true,
            "new_masks_inverted": false,
        ]
        ctx["theme"] = ["colors": ["text": "#e0e0e0", "bg": "#383838"]]
        let view = YamlPanelBodyView(
            contentSpec: content,
            context: ctx,
            model: model,
            panelId: "opacity_panel_content",
            theme: resolveAppearance("dark_gray")
        )
        .padding(4)
        .frame(width: 240, alignment: .topLeading)
        .background(SwiftUI.Color(red: 0.22, green: 0.22, blue: 0.22))

        // Dark Gray is a dark appearance, and the app says so to the system
        // (JasApp `.preferredColorScheme`). A test host has no app, and in a light
        // appearance the system's own controls write in near black.
        let host = NSHostingView(rootView: view.environment(\.colorScheme, .dark))
        host.appearance = NSAppearance(named: .darkAqua)
        host.frame = NSRect(x: 0, y: 0, width: 240, height: 150)
        let win = NSWindow(contentRect: host.frame, styleMask: [.borderless], backing: .buffered, defer: false)
        win.isReleasedWhenClosed = false
        win.contentView = host
        host.layoutSubtreeIfNeeded()
        RunLoop.main.run(until: Date().addingTimeInterval(0.05))
        host.layoutSubtreeIfNeeded()

        let rep = try #require(host.bitmapImageRepForCachingDisplay(in: host.bounds))
        host.cacheDisplay(in: host.bounds, to: rep)
        if let dir = photoDir {
            let png = try #require(rep.representation(using: .png, properties: [:]))
            try png.write(to: URL(fileURLWithPath: dir).appendingPathComponent("\(name).png"))
        }
        return rep
    }

    // 1. Unselected: white empty content tile, white empty-mask glyph tile.
    let docNone = svgToDocument(svgSrc)
    let repNone = try renderShot("mac_opacity_unselected", doc: docNone)

    // 2. Selected masked red rect: red content tile on white, grey circle on black mask tile.
    let docMasked = docNone.replacing(selection: [.all([0, 0])])
    let repMasked = try renderShot("mac_opacity_masked", doc: docMasked)

    // 3. Disabled mask (dimmed to 1/3 strength) and Clip off (white ground).
    let orig = try #require(docNone.tryGetElement([0, 0]))
    let m = try #require(orig.mask)
    let disabledDoc = docNone.replaceElement(
        [0, 0],
        with: withMask(orig, mask: Mask(subtreeElement: m.subtreeElement, clip: m.clip, invert: m.invert, disabled: true, linked: m.linked, unlinkTransform: m.unlinkTransform))
    ).replacing(selection: [.all([0, 0])])
    let repDisabled = try renderShot("mac_opacity_disabled_mask", doc: disabledDoc)

    let unclippedDoc = docNone.replaceElement(
        [0, 0],
        with: withMask(orig, mask: Mask(subtreeElement: m.subtreeElement, clip: false, invert: m.invert, disabled: false, linked: m.linked, unlinkTransform: m.unlinkTransform))
    ).replacing(selection: [.all([0, 0])])
    let repUnclipped = try renderShot("mac_opacity_unclipped_mask", doc: unclippedDoc)

    // Pixel proofs across all four states:
    let (noneRed, noneBlack) = try countRedAndBlack(repNone)
    let (maskedRed, maskedBlack) = try countRedAndBlack(repMasked)
    let (_, unclippedBlack) = try countRedAndBlack(repUnclipped)
    #expect(noneRed == 0, "Unselected Mac Opacity panel must have no red content pixels (got \(noneRed))")
    // The mask's black ground is over 500 dots. The panel's own controls may have a few
    // near-black ones: none on one Mac, 52 on GitHub's with the same code.
    let ground = 500
    #expect(noneBlack < ground, "Unselected Mac Opacity panel must have no black mask ground (got \(noneBlack))")
    #expect(maskedRed > 500, "Mac Opacity content preview must paint the selected red rect (redPx=\(maskedRed))")
    #expect(maskedBlack - noneBlack > ground, "Mac Opacity clipping mask preview must paint black ground (blackPx=\(maskedBlack), without a mask \(noneBlack))")
    #expect(unclippedBlack < maskedBlack / 4, "Clip-off mask preview must switch to white ground (unclippedBlack=\(unclippedBlack) vs maskedBlack=\(maskedBlack))")
    #expect(try rgbaPixels(repDisabled) != rgbaPixels(repMasked), "Disabled mask preview must dim relative to enabled mask")
}
