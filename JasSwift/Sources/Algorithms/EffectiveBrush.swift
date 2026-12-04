import Foundation

/// The brush a canvas draws a brushed path with (row 410): the master
/// library brush, with the element's `stroke_brush_overrides` laid over it.
///
/// RED-FIRST STUB: returns the master unchanged, which is what every canvas
/// did before row 410 (the overrides were never read at render time).
func effectiveBrush(master: [String: Any], overrides: String?) -> [String: Any] {
    return master
}
