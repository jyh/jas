import Foundation

/// The panel `state:` keys every open document shares (STATUS-jas row 490).
///
/// SCHEMA.md §Per-Document State keys a panel field by the document only when
/// its panel declares it `per_document: true`; every other field survives a
/// document switch (§Lifecycle Summary). jas_dioxus holds those in ONE
/// app-wide table, `AppState::panel_state`. The Mac kept every key in the
/// document's ``Model/stateStore``, of which there is one per canvas, so a key
/// the spec leaves app-wide (Align's Use Preview Bounds, a panel's thumbnail
/// size, the Character and Paragraph working values) changed at a document
/// switch: 136 of the 145 declared keys, measured.
///
/// The workspace owns one instance and installs it into every adopted
/// canvas's store (``StateStore/sharedPanelState``), as it installs
/// ``AppBrushLibraries``; the store then keeps a key its panel declares
/// `per_document: true` in its own table and every other key HERE. A bare
/// `Model` (a test, a headless path) has no tier installed and keeps every key
/// its own, as before.
public final class AppPanelState {
    /// `{ panel content id: { key: value } }`: the keys no panel declares per
    /// document. Untyped, as the store's own panel tables are.
    public var panels: [String: [String: Any]] = [:]

    /// `{ panel content id: the keys its `state:` declares per_document: true }`.
    private let perDocument: [String: Set<String>]

    /// The declarations the bundle makes.
    public convenience init() {
        self.init(perDocument: WorkspaceData.load()?.perDocumentPanelKeys() ?? [:])
    }

    /// `perDocument` is keyed by panel content id; a short id is normalised.
    public init(perDocument: [String: Set<String>]) {
        var byContentId: [String: Set<String>] = [:]
        for (pid, keys) in perDocument { byContentId[StateStore.panelContentId(pid), default: []].formUnion(keys) }
        self.perDocument = byContentId
    }

    /// Whether `panelId`'s `state:` declares `key` `per_document: true`: the
    /// one question that decides which table holds the key.
    public func isPerDocument(_ panelId: String, _ key: String) -> Bool {
        perDocument[StateStore.panelContentId(panelId)]?.contains(key) == true
    }
}
