// Named Bezier-anchor buffers — the Swift analogue of
// jas_dioxus/src/interpreter/anchor_buffers.rs.
//
// Used by the Pen tool (and follow-on anchor-editing variants) where
// each accumulated entry has the anchor position plus incoming and
// outgoing handles plus a smooth/corner flag. Parallels PointBuffers
// but with richer per-entry state.
//
// Exposed to YAML via:
//   effect  anchor.push:          { buffer, x, y }  -> corner anchor
//   effect  anchor.set_last_out:  { buffer, hx, hy } -> smooth (mirrors in)
//   effect  anchor.pop:           { buffer }
//   effect  anchor.clear:         { buffer }
//   effect  anchor.take:          { buffer, x, y, radius } -> holds what is there
//   effect  anchor.move_taken:    { buffer, x, y, shift } -> it follows the pointer
//   primitive anchor_buffer_length("<name>") -> number
//   primitive anchor_buffer_close_hit("<name>", x, y, r) -> bool
//   primitive anchor_buffer_hit("<name>", x, y, r) -> bool
//   effect  doc.add_path_from_anchor_buffer: { buffer, closed, fill?, stroke? }
//   overlay render type `pen_overlay`

import Foundation

/// A single Bezier anchor — position plus incoming and outgoing tangent
/// handles, plus a smooth/corner flag.
public struct PenAnchor: Equatable {
    public var x: Double
    public var y: Double
    public var hxIn: Double
    public var hyIn: Double
    public var hxOut: Double
    public var hyOut: Double
    public var smooth: Bool

    /// Corner anchor — both handles coincide with the anchor position.
    public static func corner(_ x: Double, _ y: Double) -> PenAnchor {
        PenAnchor(x: x, y: y, hxIn: x, hyIn: y, hxOut: x, hyOut: y, smooth: false)
    }
}

// Thread-local storage — the Swift analogue of Rust's `thread_local!`
// in anchor_buffers.rs. Same rationale as PointBuffers: a pen gesture
// runs on one thread, and a process-global `var` would be shared across
// the swift-testing concurrent thread pool, letting two tests using the
// same buffer name corrupt each other's anchors. Thread-local isolates
// per-thread buffers, matching Rust.
private let _anchorBufferKey = "jas.anchorBuffers"

private func _anchorBufferStore() -> NSMutableDictionary {
    let dict = Thread.current.threadDictionary
    if let existing = dict[_anchorBufferKey] as? NSMutableDictionary {
        return existing
    }
    let fresh = NSMutableDictionary()
    dict[_anchorBufferKey] = fresh
    return fresh
}

private func _anchorBufferGet(_ name: String) -> [PenAnchor] {
    (_anchorBufferStore()[name] as? [PenAnchor]) ?? []
}

func anchorBuffersPush(_ name: String, _ x: Double, _ y: Double) {
    let store = _anchorBufferStore()
    var buf = (store[name] as? [PenAnchor]) ?? []
    buf.append(.corner(x, y))
    store[name] = buf
}

func anchorBuffersPop(_ name: String) {
    let store = _anchorBufferStore()
    guard var buf = store[name] as? [PenAnchor], !buf.isEmpty else { return }
    buf.removeLast()
    if buf.isEmpty {
        store.removeObject(forKey: name)
    } else {
        store[name] = buf
    }
}

func anchorBuffersClear(_ name: String) {
    _anchorBufferStore().removeObject(forKey: name)
    _anchorBufferStore().removeObject(forKey: _takenKey(name))
}

/// What of an anchor a press can take hold of. Twin of Rust `Part`.
enum PenPart { case anchor, handleIn, handleOut }

/// What a press has taken: which part of which anchor, that anchor as it was
/// then, and where the press was.
private struct TakenPart {
    let index: Int, part: PenPart, from: PenAnchor, x: Double, y: Double
}

private func _takenKey(_ name: String) -> String { "taken of " + name }

/// The handle or the anchor nearest to `(x, y)`, at most `radius` away; of
/// equally near ones a handle before an anchor, and the later placed first. A
/// handle that lies on its anchor, within 0.01, is none. Twin of Rust `hit`.
func anchorBuffersHit(_ name: String, _ x: Double, _ y: Double, _ radius: Double) -> (index: Int, part: PenPart)? {
    let anchors = Array(_anchorBufferGet(name).enumerated().reversed())
    var marks: [(Int, PenPart, Double, Double)] = []
    for (i, a) in anchors {
        for h in [(i, PenPart.handleOut, a.hxOut, a.hyOut), (i, PenPart.handleIn, a.hxIn, a.hyIn)]
        where hypot(h.2 - a.x, h.3 - a.y) > 0.01 { marks.append(h) }
    }
    for (i, a) in anchors { marks.append((i, .anchor, a.x, a.y)) }
    var best: (index: Int, part: PenPart, d: Double)? = nil
    for (i, part, px, py) in marks {
        let d = hypot(x - px, y - py)
        if d <= radius && d < (best?.d ?? .infinity) { best = (i, part, d) }
    }
    return best.map { ($0.index, $0.part) }
}

/// Take hold of what ``anchorBuffersHit`` finds; nothing there, nothing held.
/// Answers where the anchor lies that is held; none for a handle.
@discardableResult
func anchorBuffersTake(_ name: String, _ x: Double, _ y: Double, _ radius: Double) -> (Double, Double)? {
    guard let (index, part) = anchorBuffersHit(name, x, y, radius) else {
        _anchorBufferStore().removeObject(forKey: _takenKey(name))
        return nil
    }
    let from = _anchorBufferGet(name)[index]
    _anchorBufferStore()[_takenKey(name)] = TakenPart(index: index, part: part, from: from, x: x, y: y)
    return part == .anchor ? (from.x, from.y) : nil
}

/// Move what is held as far as the pointer, now at `(x, y)`, is from the press.
/// An anchor takes its handles along. A handle turns the one opposite, which
/// keeps its own length, as in a finished path. With `shift` an anchor's way,
/// or a handle's place about its anchor, is held to steps of 45 degrees.
/// Answers where the last anchor is now. Twin of Rust `move_taken`.
@discardableResult
func anchorBuffersMoveTaken(_ name: String, _ x: Double, _ y: Double, shift: Bool) -> (Double, Double)? {
    let store = _anchorBufferStore()
    guard let t = store[_takenKey(name)] as? TakenPart,
          var buf = store[name] as? [PenAnchor], buf.indices.contains(t.index) else { return nil }
    var a = t.from
    // Where the held part stands about the point that Shift holds it to.
    let (ox, oy) = switch t.part {
    case .anchor: (0.0, 0.0)
    case .handleOut: (a.hxOut - a.x, a.hyOut - a.y)
    case .handleIn: (a.hxIn - a.x, a.hyIn - a.y)
    }
    var dx = x - t.x, dy = y - t.y
    if shift {
        let held = hold45(ox + dx, oy + dy)
        (dx, dy) = (held.0 - ox, held.1 - oy)
    }
    switch t.part {
    case .anchor:
        a.x += dx; a.y += dy
        a.hxIn += dx; a.hyIn += dy
        a.hxOut += dx; a.hyOut += dy
    case .handleOut:
        a.hxOut += dx; a.hyOut += dy
        (a.hxIn, a.hyIn) = reflectHandleKeepDistance(
            ax: a.x, ay: a.y, nhx: a.hxOut, nhy: a.hyOut, oppHx: a.hxIn, oppHy: a.hyIn)
    case .handleIn:
        a.hxIn += dx; a.hyIn += dy
        (a.hxOut, a.hyOut) = reflectHandleKeepDistance(
            ax: a.x, ay: a.y, nhx: a.hxIn, nhy: a.hyIn, oppHx: a.hxOut, oppHy: a.hyOut)
    }
    buf[t.index] = a
    store[name] = buf
    return buf.last.map { ($0.x, $0.y) }
}

func anchorBuffersLength(_ name: String) -> Int {
    _anchorBufferGet(name).count
}

/// Update the last anchor's out-handle to (hx, hy), mirror the
/// in-handle for tangent continuity, and flip `smooth` to true.
/// No-op when the buffer is empty.
func anchorBuffersSetLastOutHandle(_ name: String, _ hx: Double, _ hy: Double) {
    let store = _anchorBufferStore()
    guard var buf = store[name] as? [PenAnchor], !buf.isEmpty else { return }
    var last = buf[buf.count - 1]
    last.hxOut = hx
    last.hyOut = hy
    last.hxIn = 2 * last.x - hx
    last.hyIn = 2 * last.y - hy
    last.smooth = true
    buf[buf.count - 1] = last
    store[name] = buf
}

/// First anchor, if any. Used by close-hit detection.
func anchorBuffersFirst(_ name: String) -> PenAnchor? {
    _anchorBufferGet(name).first
}

/// Borrow the buffer's anchors as an array.
func anchorBuffersAnchors(_ name: String) -> [PenAnchor] {
    _anchorBufferGet(name)
}
