import AppKit
import Foundation
import SwiftUI
import Testing
@testable import JasLib

/// Item 41: Active appearance theme colours overlaid over base theme colours
/// across all panels, dialogs, and toolbar scopes (`appearance_theme/appearance_colors.json`).
@Suite("Item 41: Appearance theme colours")
struct AppearanceThemeTests {

    @MainActor
    private func renderStrokeAndCharDock(appearance: String) throws -> NSBitmapImageRep {
        let layout = WorkspaceLayout.defaultLayout()
        var live = layout
        let rightDock = try #require(live.anchoredDock(.right))
        // Place Stroke + Character in the dock so `{{theme.colors.text}}` labels ("Weight",
        // "Cap", "Snap to Glyph") are immediately visible at the top of the photograph.
        live.anchored[0].1.groups = [
            PanelGroup(panels: [.stroke, .properties], active: 0, collapsed: false, height: nil),
            PanelGroup(panels: [.character, .paragraph], active: 0, collapsed: false, height: nil),
        ]
        let ws = WorkspaceState()
        let theme = resolveAppearance(appearance)
        let binding = Binding<WorkspaceLayout>(get: { live }, set: { live = $0 })
        let dockW = CGFloat(rightDock.width)
        let dockH: CGFloat = 560
        let view = DockPanelView(
            workspaceLayout: binding,
            dockId: rightDock.id,
            edge: .right,
            theme: theme,
            model: ws.dockModel
        )
        .frame(width: dockW, height: dockH)

        let host = NSHostingView(rootView: view)
        host.frame = NSRect(x: 0, y: 0, width: dockW, height: dockH)
        let win = NSWindow(contentRect: host.frame, styleMask: [.borderless], backing: .buffered, defer: false)
        win.isReleasedWhenClosed = false
        win.contentView = host
        host.layoutSubtreeIfNeeded()
        RunLoop.main.run(until: Date().addingTimeInterval(0.08))
        host.layoutSubtreeIfNeeded()

        let rep = try #require(host.bitmapImageRepForCachingDisplay(in: host.bounds))
        host.cacheDisplay(in: host.bounds, to: rep)

        if let dir = ProcessInfo.processInfo.environment["JAS_APPEARANCE_PHOTO_DIR"] {
            let outUrl = URL(fileURLWithPath: dir).appendingPathComponent("mac_\(appearance)_dock.png")
            try FileManager.default.createDirectory(atPath: dir, withIntermediateDirectories: true)
            if let png = rep.representation(using: .png, properties: [:]) {
                try png.write(to: outUrl)
            }
        }
        return rep
    }

    @MainActor @Test func lightGrayStrokePanelLabelIsDarkNotWashedOutBaseGray() throws {
        let lightRep = try renderStrokeAndCharDock(appearance: "light_gray")
        _ = try renderStrokeAndCharDock(appearance: "dark_gray")

        // Inspect pixels in the left label column (x in 6..56, y in 36..110 — where
        // "Weight" and "Cap" stand inside the Stroke panel body on #f0f0f0 pane_bg).
        // With base #cccccc text, every pixel stays bright (luminance > 0.72).
        // With Light Gray #1d1d1f text, crisp dark glyphs (luminance < 0.35) stand out clearly.
        let w = lightRep.pixelsWide
        let h = lightRep.pixelsHigh
        let scale = w / 240
        let x0 = 6 * scale, x1 = min(w, 56 * scale)
        let y0 = 36 * scale, y1 = min(h, 115 * scale)
        var darkTextPixels = 0
        for y in y0..<y1 {
            for x in x0..<x1 {
                guard let c = lightRep.colorAt(x: x, y: y)?.usingColorSpace(.sRGB) else { continue }
                let lum = 0.2126 * c.redComponent + 0.7152 * c.greenComponent + 0.0722 * c.blueComponent
                if lum < 0.35 { darkTextPixels += 1 }
            }
        }
        #expect(darkTextPixels > 25,
                "Light Gray Stroke panel labels ('Weight', 'Cap') must render dark text (#1d1d1f), got only \(darkTextPixels) dark pixels")
    }

    @Test func appearanceThemeColorsCorpus() throws {
        let root = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent().deletingLastPathComponent()
        let data = try Data(contentsOf: root.appendingPathComponent("test_fixtures").appendingPathComponent("appearance_theme/appearance_colors.json"))
        let json = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
        let cases = try #require(json["cases"] as? [[String: Any]])
        #expect(cases.count >= 4)

        let ws = try #require(WorkspaceData.load())
        let ds = try #require(openYamlDialog(dialogId: "layer_options", rawParams: [:], liveState: [:]))

        for c in cases {
            let name = try #require(c["name"] as? String)
            let app = try #require(c["appearance"] as? String)
            let want = try #require(c["expected_colors"] as? [String: String])

            // 1. Direct resolver
            let direct = ws.themeColors(appearance: app)
            // 2. Panel body context
            let panelCtx = buildPanelBodyContext(ws: ws, model: nil, contentId: "stroke_panel_content",
                                                 opacityPanel: OpacityPanelState(), appearance: app)
            let panelColors = try #require((panelCtx["theme"] as? [String: Any])?["colors"] as? [String: Any])
            // 3. Dialog body context
            let dlgCtx = dialogBodyContext(ds, model: nil, outer: [:], appearance: app)
            let dlgColors = try #require((dlgCtx["theme"] as? [String: Any])?["colors"] as? [String: Any])
            // 4. Toolbar context (`ContentView.swift`: `ws?.themeColors(appearance: theme.name)`)
            let toolbarPane = BundleToolbarPaneBody(
                currentTool: .constant(.selection),
                model: Model(),
                theme: resolveAppearance(app),
                yamlDialogState: .constant(nil)
            )
            let tbCtx = toolbarPane.buildToolbarContext()
            let tbColors = try #require((tbCtx["theme"] as? [String: Any])?["colors"] as? [String: Any])

            for (k, expected) in want {
                #expect(direct[k] as? String == expected, "\(name) direct.\(k)")
                #expect(panelColors[k] as? String == expected, "\(name) panel.\(k)")
                #expect(dlgColors[k] as? String == expected, "\(name) dialog.\(k)")
                #expect(tbColors[k] as? String == expected, "\(name) toolbar.\(k)")
            }
        }
    }

    /// Row 700: `icon_button_group` active option uses `theme.buttonChecked` across appearances.
    @Test func iconButtonGroupActiveBackgroundUsesThemeButtonChecked() {
        for (appName, wantHex) in [
            ("dark_gray", "#505050"),
            ("medium_gray", "#686868"),
            ("light_gray", "#d4d4d8"),
        ] {
            let theme = resolveAppearance(appName)
            let got = iconButtonGroupActiveColor(theme)
            let want = SwiftUI.Color(nsColor: NSColor(hex: wantHex))
            #expect(got == want, "\(appName): expected buttonChecked \(wantHex)")
        }
    }

    /// Row 706 (mutant H): `BundleToolbarPane` draws its checked tool button through
    /// `buildToolbarContext()` -> `ws?.themeColors(appearance: theme.name)`. In Light Gray,
    /// `button_checked` resolves to `#d4d4d8` (bright light gray), whereas dropping the
    /// `appearance:` argument falls back to base Dark Gray `#505050` (mid-dark gray ~0.31 lum).
    @MainActor @Test func lightGrayToolbarDrawsThroughAppearanceThemeColors() throws {
        let model = Model()
        let lightTheme = resolveAppearance("light_gray")
        let darkTheme = resolveAppearance("dark_gray")

        // Direct context check on both appearances (preferences tested both ways).
        let lightBody = BundleToolbarPaneBody(
            currentTool: .constant(.selection),
            model: model,
            theme: lightTheme,
            yamlDialogState: .constant(nil)
        )
        let darkBody = BundleToolbarPaneBody(
            currentTool: .constant(.selection),
            model: model,
            theme: darkTheme,
            yamlDialogState: .constant(nil)
        )
        let lightColors = try #require((lightBody.buildToolbarContext()["theme"] as? [String: Any])?["colors"] as? [String: Any])
        let darkColors = try #require((darkBody.buildToolbarContext()["theme"] as? [String: Any])?["colors"] as? [String: Any])
        #expect(lightColors["button_checked"] as? String == "#d4d4d8")
        #expect(lightColors["pane_bg"] as? String == "#f0f0f0")
        #expect(lightColors["text"] as? String == "#1d1d1f")
        #expect(darkColors["button_checked"] as? String == "#505050")
        #expect(lightColors["button_checked"] as? String != darkColors["button_checked"] as? String)

        // Render the actual Mac toolbar pane in Light Gray and verify the active
        // Selection slot at top-left does not paint a Dark Gray `#505050` background.
        let view = BundleToolbarPane(
            currentTool: .constant(.selection),
            model: model,
            theme: lightTheme,
            yamlDialogState: .constant(nil)
        )
        .frame(width: 80, height: 320)

        let host = NSHostingView(rootView: view)
        host.frame = NSRect(x: 0, y: 0, width: 80, height: 320)
        let win = NSWindow(contentRect: host.frame, styleMask: [.borderless], backing: .buffered, defer: false)
        win.isReleasedWhenClosed = false
        win.contentView = host
        host.layoutSubtreeIfNeeded()
        RunLoop.main.run(until: Date().addingTimeInterval(0.08))
        host.layoutSubtreeIfNeeded()

        let rep = try #require(host.bitmapImageRepForCachingDisplay(in: host.bounds))
        host.cacheDisplay(in: host.bounds, to: rep)

        let w = rep.pixelsWide
        let h = rep.pixelsHigh
        let scale = max(1, w / 80)
        let x1 = min(w, 42 * scale)
        let y1 = min(h, 48 * scale)
        var darkGrayFillPixels = 0
        for y in 0..<y1 {
            for x in 0..<x1 {
                guard let c = rep.colorAt(x: x, y: y)?.usingColorSpace(.sRGB) else { continue }
                let lum = 0.2126 * c.redComponent + 0.7152 * c.greenComponent + 0.0722 * c.blueComponent
                // `#505050` has sRGB channel 0.314 (lum ~0.314); Light Gray pane/button are >0.82
                // and crisp vector icons are `#1d1d1f` (lum ~0.114).
                if lum >= 0.25 && lum <= 0.42 {
                    darkGrayFillPixels += 1
                }
            }
        }
        #expect(darkGrayFillPixels < 80 * scale * scale,
                "Light Gray toolbar active button must not draw Dark Gray #505050 fill (got \(darkGrayFillPixels) mid-dark pixels at scale \(scale))")
    }
}
