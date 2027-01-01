import Foundation

/// The `preferences` namespace: the bundle's defaults
/// (`workspace/preferences.yaml`, compiled into `workspace.json`) with the
/// user's overrides applied (STATUS-jas item 37). Mirrors Rust
/// `interpreter::preferences` and the reference's `StateStore.preferences` /
/// `toggle_preference_member`.
///
/// One store per process, behind a lock: the readers include
/// ``readPrefNumber(_:default:)``, which has no model. The app saves them
/// across launches through ``onChange`` and imports them with
/// ``importOverrides(_:)`` before any canvas reads state (`JasApp.init`).
public enum Preferences {
    final class Store: @unchecked Sendable {
        fileprivate let lock = NSLock()
        fileprivate var overrides: [String: Any] = [:]
        fileprivate var onChange: ((String) -> Void)?
    }
    /// The process's store. A test that writes preferences runs with one of its
    /// own, so no other test reads what it wrote.
    @TaskLocal static var store = Store()

    private static func bundled() -> [String: Any]? {
        WorkspaceData.load()?.data["preferences"] as? [String: Any]
    }

    private static func at(_ root: Any?, _ key: String) -> Any? {
        key.split(separator: ".").reduce(root) { node, p in (node as? [String: Any])?[String(p)] }
    }

    private static func setting(_ root: [String: Any], _ parts: ArraySlice<Substring>, _ value: Any) -> [String: Any] {
        var out = root
        guard let head = parts.first else { return out }
        if parts.count == 1 {
            out[String(head)] = value
        } else {
            out[String(head)] = setting(out[String(head)] as? [String: Any] ?? [:], parts.dropFirst(), value)
        }
        return out
    }

    /// The app's storage key for ``exportOverrides()`` (UserDefaults), beside
    /// `AppConfig.storageKey`.
    public static let storageKey = "jas_preference_overrides"

    /// The app's save, called with ``exportOverrides()`` after every write
    /// (the app installs a UserDefaults write; nothing installed, nothing
    /// saved, which is what a test sees).
    public static var onChange: ((String) -> Void)? {
        get { store.lock.lock(); defer { store.lock.unlock() }; return store.onChange }
        set { store.lock.lock(); store.onChange = newValue; store.lock.unlock() }
    }

    /// The overrides as JSON (dotted key -> value), the form the app saves.
    public static func exportOverrides() -> String {
        store.lock.lock(); let o = store.overrides; store.lock.unlock()
        guard let data = try? JSONSerialization.data(withJSONObject: o, options: [.sortedKeys]),
              let json = String(data: data, encoding: .utf8) else { return "{}" }
        return json
    }

    /// Replace the overrides with a saved set, at launch. An unreadable save
    /// loads as no overrides (the bundle), never a crash.
    public static func importOverrides(_ json: String?) {
        let loaded = json.flatMap { $0.data(using: .utf8) }
            .flatMap { try? JSONSerialization.jsonObject(with: $0) } as? [String: Any] ?? [:]
        store.lock.lock(); store.overrides = loaded; store.lock.unlock()
    }

    /// The bundle's preferences with the overrides applied; nil when there is
    /// no bundle.
    public static func current() -> [String: Any]? {
        guard var prefs = bundled() else { return nil }
        store.lock.lock(); let o = store.overrides; store.lock.unlock()
        for (key, value) in o {
            prefs = setting(prefs, key.split(separator: ".")[...], value)
        }
        return prefs
    }

    /// `state.brushes_open_libraries` at startup (state.yaml; STATUS-jas item
    /// 37): one open, expanded section per slug of
    /// `preferences.brushes.persistent_libraries`, in order, or the declared
    /// fallback when the list is empty. Mirrors the reference's
    /// `open_libraries_at_launch`; shared fixture
    /// `test_fixtures/preferences/open_libraries_at_launch.json`.
    public static func openLibrariesAtLaunch(_ slugs: Any?) -> [[String: Any]] {
        var ids = (slugs as? [Any] ?? []).compactMap { $0 as? String }
        if ids.isEmpty { ids = ["default_brushes"] }
        return ids.map { ["id": $0, "collapsed": false] }
    }

    /// Add `value` to the LIST preference at `key` when absent, remove it when
    /// present, as an override; an override equal to the bundle's default is
    /// dropped. Refuses (false) a key the bundle does not declare as a list.
    @discardableResult
    public static func toggleMember(_ key: String, _ value: Any) -> Bool {
        guard let defaults = at(bundled(), key) as? [Any],
              let now = at(current(), key) as? [Any] else { return false }
        let same = { (a: Any) in (a as AnyObject).isEqual(value) }
        write(key, now.contains(where: same) ? now.filter { !same($0) } : now + [value], plain: defaults)
        return true
    }

    /// Give the preference at `key` a value, as an override. Refuses (false) a
    /// key that the bundle does not declare, or a value of another kind than its
    /// own: a yes or no, a number, or a text. Mirrors Rust `preferences::set`.
    @discardableResult
    public static func set(_ key: String, _ value: Any) -> Bool {
        guard let plain = at(bundled(), key) else { return false }
        let sameKind: Bool
        if jsonBool(plain) != nil {
            sameKind = jsonBool(value) != nil
        } else if jsonNumber(plain) != nil {
            sameKind = jsonBool(value) == nil && jsonNumber(value) != nil
        } else {
            sameKind = plain is String && value is String
        }
        if sameKind { write(key, value, plain: plain) }
        return sameKind
    }

    private static func write(_ key: String, _ next: Any, plain: Any) {
        store.lock.lock()
        if (next as AnyObject).isEqual(plain) {
            store.overrides.removeValue(forKey: key)
        } else {
            store.overrides[key] = next
        }
        store.lock.unlock()
        // Outside the lock: the save reads the overrides back.
        onChange?(exportOverrides())
    }
}
