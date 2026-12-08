import Foundation

/// The Align operations' input, read from the Align panel's own state by THE
/// ALIGN INPUT LAW (`test_fixtures/align_input/align_input.json`, `law`): the
/// four keys `workspace/panels/align.yaml` declares on `align_panel_content`,
/// and nothing else. The reference (`AlignInput.from_panel_state` in
/// `workspace_interpreter/align_law.py`) and Rust (`AlignInput::from_panel_state`
/// in `jas_dioxus/src/interpreter/align_host.rs`) read them the same way, and
/// all three runners read that corpus.
///
/// A JSON bool and a JSON number are both `NSNumber` here, and `as? Bool` /
/// `as? Int` bridge either into the other, so every read below tells them
/// apart by `CFBooleanGetTypeID` before it casts.
public struct AlignInput: Equatable, CustomStringConvertible {
    /// "selection", "artboard" or "key_object".
    public var alignTo: String
    public var keyObjectPath: ElementPath?
    public var distributeSpacing: Double
    public var usePreviewBounds: Bool

    public init(alignTo: String, keyObjectPath: ElementPath?,
                distributeSpacing: Double, usePreviewBounds: Bool) {
        self.alignTo = alignTo
        self.keyObjectPath = keyObjectPath
        self.distributeSpacing = distributeSpacing
        self.usePreviewBounds = usePreviewBounds
    }

    public static let panelId = "align_panel_content"
    /// The keys align.yaml declares, in the order the reference and Rust name them.
    public static let panelKeys = ["align_to", "key_object_path",
                                   "distribute_spacing_value", "use_preview_bounds"]
    static let alignToValues: Set<String> = ["selection", "artboard", "key_object"]

    /// Build the input from the panel's state. A missing or mistyped value
    /// reads as the declared default: `align_to` one of the three values, else
    /// "selection"; the key path by ``alignPathValue(_:)``; the gap a number
    /// (a bool is not one), else 0; the preview flag true only for the boolean
    /// true.
    public static func fromPanelState(_ store: StateStore, panelId: String = panelId) -> AlignInput {
        let to = store.getPanel(panelId, "align_to") as? String
        let gap = store.getPanel(panelId, "distribute_spacing_value")
        let preview = store.getPanel(panelId, "use_preview_bounds")
        return AlignInput(
            alignTo: to.flatMap { alignToValues.contains($0) ? $0 : nil } ?? "selection",
            keyObjectPath: alignPathValue(store.getPanel(panelId, "key_object_path")),
            distributeSpacing: alignJSONNumber(gap) ?? 0.0,
            usePreviewBounds: alignJSONBool(preview) ?? false)
    }

    /// Distribute Spacing's explicit gap: the panel's gap in key-object mode
    /// with a designated key, else nil (average mode). ALIGN.md §Distribute
    /// Spacing; Rust's `AlignInput::explicit_gap`.
    public var explicitGap: Double? {
        alignTo == "key_object" && keyObjectPath != nil ? distributeSpacing : nil
    }

    public var description: String {
        "AlignInput(alignTo: \(alignTo), keyObjectPath: \(keyObjectPath.map { "\($0)" } ?? "nil"), "
            + "distributeSpacing: \(distributeSpacing), usePreviewBounds: \(usePreviewBounds))"
    }
}

/// A path read by the law: `{"__path__": [..]}` (how a path round-trips
/// through the store) or a bare list, every entry a non-negative integer. A
/// list with ANY other entry is no path at all, never the list with that entry
/// dropped, because a shortened path names a different element (the parent of
/// the one meant). Anything else, null included, is no path.
public func alignPathValue(_ raw: Any?) -> ElementPath? {
    let list: [Any]
    if let marker = raw as? [String: Any] {
        guard let l = marker["__path__"] as? [Any] else { return nil }
        list = l
    } else if let l = raw as? [Any] {
        list = l
    } else {
        return nil
    }
    var path: ElementPath = []
    for entry in list {
        // An entry is an index only as a JSON INTEGER: not a bool, not a float
        // (an integral one, `2.0`, included: the reference reads it as a float
        // and Rust's `as_u64` refuses an f64), and not negative.
        guard let n = entry as? NSNumber, CFGetTypeID(n) != CFBooleanGetTypeID(),
              !CFNumberIsFloatType(n as CFNumber), n.int64Value >= 0
        else { return nil }
        path.append(n.intValue)
    }
    return path
}

/// A JSON number as a Double, or nil for anything else (a bool included).
func alignJSONNumber(_ raw: Any?) -> Double? {
    guard let n = raw as? NSNumber, CFGetTypeID(n) != CFBooleanGetTypeID() else { return nil }
    return n.doubleValue
}

/// A JSON bool, or nil for anything else (a number included).
func alignJSONBool(_ raw: Any?) -> Bool? {
    guard let n = raw as? NSNumber, CFGetTypeID(n) == CFBooleanGetTypeID() else { return nil }
    return n.boolValue
}
