import Foundation

/// The brush a canvas draws a brushed path with (row 410): the master
/// library brush, with the element's `stroke_brush_overrides` laid over it.
///
/// workspace/state.yaml: the overrides are "a partial dict layered over the
/// master library brush at render time". THE LAW, pinned for every active
/// port by test_fixtures/brush_overrides/effective_brush.json: parse
/// `overrides` as JSON; when it is an OBJECT, each of its keys replaces (or
/// adds) the master's key, SHALLOW (an object value replaces the master's
/// object whole); when it is absent, empty, unparseable or any other JSON
/// value, the result is the master. The master is a value and is never
/// modified.
///
/// The Blob Brush tip (`blobBrushEffectiveTip`, YamlToolEffects.swift) lays
/// `state.stroke_brush_overrides` over a brush by the same law, reading only
/// size, angle and roundness from the result.
func effectiveBrush(master: [String: Any], overrides: String?) -> [String: Any] {
    guard let raw = overrides, !raw.isEmpty,
          let data = raw.data(using: .utf8),
          let obj = (try? JSONSerialization.jsonObject(with: data, options: [.fragmentsAllowed]))
              as? [String: Any]
    else {
        return master
    }
    var out = master
    for (key, value) in obj {
        out[key] = value
    }
    return out
}
