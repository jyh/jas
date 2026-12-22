// Theme.swift — Centralized appearance theming for the vector illustration application.

import AppKit

// MARK: - Theme

/// A resolved appearance theme with all UI colors.
public struct Theme {
    public let name: String
    public let windowBg: NSColor
    public let paneBg: NSColor
    public let paneBgDark: NSColor
    public let titleBarBg: NSColor
    public let titleBarText: NSColor
    public let border: NSColor
    public let text: NSColor
    public let textDim: NSColor
    public let textBody: NSColor
    public let textHint: NSColor
    public let textButton: NSColor
    public let tabActive: NSColor
    public let tabInactive: NSColor
    public let buttonChecked: NSColor
    public let accent: NSColor
    public let snapPreview: NSColor
    public let handleHover: NSColor
    public let paneShadow: NSColor

    /// Whether this is a dark appearance (window background is dark). Drives
    /// the SwiftUI color scheme so AppKit-backed controls (Picker pop-up
    /// buttons, steppers) render light-on-dark instead of system-default
    /// dark text, which is dark-on-dark over a dark panel. Computed from the
    /// window background luminance so it tracks any custom appearance.
    public var isDark: Bool {
        let c = windowBg.usingColorSpace(.sRGB) ?? windowBg
        let lum = 0.299 * c.redComponent + 0.587 * c.greenComponent + 0.114 * c.blueComponent
        return lum < 0.5
    }
}

// MARK: - Predefined Appearances

/// Available appearance names and labels.
public struct AppearanceEntry {
    public let name: String
    public let label: String
}

/// All predefined appearances.
public let predefinedAppearances: [AppearanceEntry] = [
    AppearanceEntry(name: "dark_gray", label: "Dark Gray"),
    AppearanceEntry(name: "medium_gray", label: "Medium Gray"),
    AppearanceEntry(name: "light_gray", label: "Light Gray"),
]

/// Default appearance name.
public let defaultAppearanceName = "dark_gray"

/// Parse a CSS `#rrggbb` or `rgba(r,g,b,a)` string from workspace theme tables.
private func themeColor(_ raw: Any?, fallback: NSColor) -> NSColor {
    guard let s = raw as? String else { return fallback }
    let t = s.trimmingCharacters(in: .whitespacesAndNewlines)
    if t.hasPrefix("#") { return NSColor(hex: t) }
    if t.lowercased().hasPrefix("rgba("), t.hasSuffix(")") {
        let inner = t.dropFirst(5).dropLast()
        let parts = inner.split(separator: ",").compactMap { Double($0.trimmingCharacters(in: .whitespaces)) }
        if parts.count == 4 {
            let a = parts[3] > 1.0 ? parts[3] / 255.0 : parts[3]
            return NSColor(red: parts[0] / 255.0, green: parts[1] / 255.0, blue: parts[2] / 255.0, alpha: a)
        }
    }
    return fallback
}

/// Resolve an appearance by name from `workspace.json` via `resolvedThemeColors`
/// (falling back to the bundled Dark Gray defaults only when the workspace
/// cannot be loaded).
public func resolveAppearance(_ name: String) -> Theme {
    let resolvedName = predefinedAppearances.contains { $0.name == name } ? name : defaultAppearanceName
    let colors = WorkspaceData.load()?.themeColors(appearance: resolvedName) ?? [:]
    return Theme(
        name: resolvedName,
        windowBg: themeColor(colors["window_bg"], fallback: NSColor(hex: "#2e2e2e")),
        paneBg: themeColor(colors["pane_bg"], fallback: NSColor(hex: "#3c3c3c")),
        paneBgDark: themeColor(colors["pane_bg_dark"], fallback: NSColor(hex: "#333333")),
        titleBarBg: themeColor(colors["title_bar_bg"], fallback: NSColor(hex: "#2a2a2a")),
        titleBarText: themeColor(colors["title_bar_text"], fallback: NSColor(hex: "#d9d9d9")),
        border: themeColor(colors["border"], fallback: NSColor(hex: "#555555")),
        text: themeColor(colors["text"], fallback: NSColor(hex: "#cccccc")),
        textDim: themeColor(colors["text_dim"], fallback: NSColor(hex: "#999999")),
        textBody: themeColor(colors["text_body"], fallback: NSColor(hex: "#aaaaaa")),
        textHint: themeColor(colors["text_hint"], fallback: NSColor(hex: "#777777")),
        textButton: themeColor(colors["text_button"], fallback: NSColor(hex: "#888888")),
        tabActive: themeColor(colors["tab_active"], fallback: NSColor(hex: "#4a4a4a")),
        tabInactive: themeColor(colors["tab_inactive"], fallback: NSColor(hex: "#353535")),
        buttonChecked: themeColor(colors["button_checked"], fallback: NSColor(hex: "#505050")),
        accent: themeColor(colors["accent"], fallback: NSColor(hex: "#4a90d9")),
        snapPreview: themeColor(colors["snap_preview"], fallback: NSColor(red: 50/255, green: 120/255, blue: 220/255, alpha: 200/255)),
        handleHover: themeColor(colors["handle_hover"], fallback: NSColor(red: 74/255, green: 144/255, blue: 217/255, alpha: 0.5)),
        paneShadow: themeColor(colors["pane_shadow"], fallback: NSColor(white: 0, alpha: 0.3))
    )
}

// MARK: - NSColor hex initializer

extension NSColor {
    /// Create an NSColor from a hex string like "#3c3c3c" or "3c3c3c".
    convenience init(hex: String) {
        var h = hex.trimmingCharacters(in: .whitespacesAndNewlines)
        if h.hasPrefix("#") { h = String(h.dropFirst()) }
        var rgb: UInt64 = 0
        Scanner(string: h).scanHexInt64(&rgb)
        let r = Double((rgb >> 16) & 0xFF) / 255.0
        let g = Double((rgb >> 8) & 0xFF) / 255.0
        let b = Double(rgb & 0xFF) / 255.0
        self.init(red: r, green: g, blue: b, alpha: 1.0)
    }
}
