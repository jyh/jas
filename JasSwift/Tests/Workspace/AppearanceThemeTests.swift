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
            // 4. Toolbar context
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

    /// Row 706 (mutant H): the toolbar's context has the colours of the appearance that is on. Without its
    /// `appearance:` argument `themeColors` answers with the base's, Dark Gray's.
    @MainActor @Test func theToolbarsContextHasItsAppearancesColours() throws {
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
    }

    /// The picture this host paints of `view`.
    @MainActor
    private func picture(of view: some View, size: NSSize) throws -> NSBitmapImageRep {
        let host = NSHostingView(rootView: view.frame(width: size.width, height: size.height))
        host.frame = NSRect(origin: .zero, size: size)
        let win = NSWindow(contentRect: host.frame, styleMask: [.borderless], backing: .buffered, defer: false)
        win.isReleasedWhenClosed = false
        win.contentView = host
        host.layoutSubtreeIfNeeded()
        RunLoop.main.run(until: Date().addingTimeInterval(0.08))
        host.layoutSubtreeIfNeeded()
        let rep = try #require(host.bitmapImageRepForCachingDisplay(in: host.bounds))
        host.cacheDisplay(in: host.bounds, to: rep)
        win.contentView = nil
        return rep
    }

    private func channels(_ rep: NSBitmapImageRep, _ x: Int, _ y: Int) -> [CGFloat]? {
        rep.colorAt(x: x, y: y)?.usingColorSpace(.sRGB).map { [$0.redComponent, $0.greenComponent, $0.blueComponent] }
    }

    /// How many square points of the top left `corner` of `view` are painted in `hex`, to within 0.03 a channel.
    /// The colour looked for is the one this host paints a plain field of `hex` in: a screen's own profile moves
    /// every colour of a picture, and on GitHub's Mac by more than that (12-23).
    @MainActor
    private func painted(_ hex: String, corner: NSSize, of view: some View, size: NSSize) throws -> Int {
        let value = try #require(UInt32(hex.dropFirst(), radix: 16))
        let c = [16, 8, 0].map { Double((value >> UInt32($0)) & 0xff) / 255 }
        let field = try picture(of: SwiftUI.Color(.sRGB, red: c[0], green: c[1], blue: c[2], opacity: 1), size: size)
        let want = try #require(channels(field, field.pixelsWide / 2, field.pixelsHigh / 2))
        let rep = try picture(of: view, size: size)
        let scale = max(1, rep.pixelsWide / Int(size.width))
        var hist: [String: Int] = [:]
        for y in 0..<min(rep.pixelsHigh, Int(corner.height) * scale) { for x in 0..<min(rep.pixelsWide, Int(corner.width) * scale) {
            if let g = channels(rep, x, y) { hist[g.map { String(format: "%02x", Int(($0 * 255).rounded())) }.joined(), default: 0] += 1 } } }
        print("HIST \(hex) wants", want.map { Int(($0 * 255).rounded()) }, "scale", scale, rep.colorSpace.localizedName ?? "-",
              hist.sorted { $0.value > $1.value }.prefix(6).map { "\($0.key)x\($0.value)" }.joined(separator: " "))
        var n = 0
        for y in 0..<min(rep.pixelsHigh, Int(corner.height) * scale) {
            for x in 0..<min(rep.pixelsWide, Int(corner.width) * scale) {
                guard let got = channels(rep, x, y) else { continue }
                if zip(got, want).allSatisfy({ abs($0 - $1) < 0.03 }) { n += 1 }
            }
        }
        return n / (scale * scale)
    }

    /// Row 706 (mutant H), in the picture: the Selection tool's slot, the first of the toolbar, is filled with the
    /// checked colour of the appearance that is on, and with no other appearance's.
    @MainActor @Test func theToolInUseIsFilledWithItsAppearancesCheckedColour() throws {
        for (appearance, checked, other) in [("light_gray", "#d4d4d8", "#505050"), ("dark_gray", "#505050", "#d4d4d8")] {
            let toolbar = BundleToolbarPane(
                currentTool: .constant(.selection),
                model: Model(),
                theme: resolveAppearance(appearance),
                yamlDialogState: .constant(nil)
            )
            let size = NSSize(width: 80, height: 320), slot = NSSize(width: 40, height: 44)
            let own = try painted(checked, corner: slot, of: toolbar, size: size)
            let others = try painted(other, corner: slot, of: toolbar, size: size)
            #expect(own > 300, "\(appearance): \(own) square points of the slot are \(checked)")
            #expect(others < 80, "\(appearance): \(others) square points of the slot are \(other)")
        }
    }

    /// A checked button is filled with the `checked_bg` its own spec names, and with the theme's where it names none.
    @MainActor @Test func aCheckedButtonIsFilledWithTheColourItsSpecNames() throws {
        let size = NSSize(width: 40, height: 40)
        func button(_ style: [String: Any], checked: String = "true") -> YamlElementView {
            YamlElementView(
                element: ["type": "icon_button", "icon": "fill_solid", "summary": "A", "style": style, "bind": ["checked": checked]],
                context: ["theme": ["colors": ["accent": "#3366cc"]]],
                theme: resolveAppearance("light_gray")
            )
        }
        #expect(try painted("#3366cc", corner: size, of: button(["checked_bg": "{{theme.colors.accent}}"]), size: size) > 100)
        #expect(try painted("#3366cc", corner: size, of: button(["checked_bg": "#3366cc"]), size: size) > 100)
        #expect(try painted("#3366cc", corner: size, of: button(["checked_bg": "#3366cc"], checked: "false"), size: size) == 0)
        #expect(try painted("#d4d4d8", corner: size, of: button([:]), size: size) > 100)
    }
}
