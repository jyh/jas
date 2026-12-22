import Foundation

/// Strict JSON scalar readers for Swift (matches Rust `serde_json::Value` and
/// Python `isinstance(v, bool)` / `isinstance(v, (int, float)) and not isinstance(v, bool)`).
///
/// Foundation's `JSONSerialization` boxes both JSON booleans (`true`/`false`)
/// and JSON numbers (`0`/`1`/...) as `NSNumber` (`__NSCFBoolean` vs
/// `__NSCFNumber`), so Swift's `is Bool` / `as? Bool` / `as? Double` / `as? Int`
/// bridge `0`/`1` to `Bool` and `true`/`false` to `NSNumber`. Checking
/// `CFBooleanGetTypeID()` distinguishes them cleanly for both
/// `JSONSerialization` output and native Swift values (`Bool`, `Int`, `Double`,
/// `CGFloat`, `Float`, `NSNumber`).

/// Read a JSON boolean, returning `nil` for numbers (`0`/`1`), strings, nulls,
/// and containers. Works identically for `JSONSerialization` values and native
/// Swift `Bool` / `NSNumber(value: Bool)`.
public func jsonBool(_ v: Any?) -> Bool? {
    guard let n = v as? NSNumber, CFGetTypeID(n) == CFBooleanGetTypeID() else { return nil }
    return n.boolValue
}

/// Read a JSON number as `Double`, returning `nil` for booleans (`true`/`false`),
/// strings, nulls, and containers. Works identically for `JSONSerialization`
/// values and native Swift numeric types (`Int`, `Double`, `Float`, `CGFloat`,
/// `NSNumber`).
public func jsonNumber(_ v: Any?) -> Double? {
    guard let n = v as? NSNumber, CFGetTypeID(n) != CFBooleanGetTypeID() else { return nil }
    return n.doubleValue
}

/// Read an exact integer JSON number, returning `nil` for booleans
/// (`true`/`false`), fractional numbers, strings, nulls, and containers.
public func jsonInt(_ v: Any?) -> Int? {
    guard let n = v as? NSNumber, CFGetTypeID(n) != CFBooleanGetTypeID() else { return nil }
    return Int(exactly: n)
}
