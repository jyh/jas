import Foundation

/// Artboards: print-page regions attached to the document root.
///
/// See `transcripts/ARTBOARDS.md` for the full specification. In
/// summary, every document has at least one artboard; `Artboard`
/// carries position, size, fill, display toggles, and a stable
/// 8-char base36 `id`. The 1-based `number` shown in the panel is
/// derived from list position, not stored.
///
/// Serialization format matches Python + Rust exactly (cross-app
/// contract, ART-441):
///
/// ```text
/// {
///   "id": "abc12345",
///   "name": "Artboard 1",
///   "x": 0, "y": 0,
///   "width": 612, "height": 792,
///   "fill": "transparent",  // or a "#rrggbb" hex
///   "show_center_mark": false,
///   "show_cross_hairs": false,
///   "show_video_safe_areas": false,
///   "video_ruler_pixel_aspect_ratio": 1.0
/// }
/// ```

// MARK: - ArtboardFill

/// The `fill` property is a sum type: either `.transparent` or an
/// opaque color literal. The string form (`"transparent"` or
/// `"#rrggbb"`) is the canonical serialization.
public enum ArtboardFill: Equatable, Hashable {
    case transparent
    case color(String)

    public var asCanonical: String {
        switch self {
        case .transparent: return "transparent"
        case .color(let hex): return hex
        }
    }

    public static func fromCanonical(_ s: String) -> ArtboardFill {
        if s == "transparent" {
            return .transparent
        }
        return .color(s)
    }
}

// MARK: - Artboard

public struct Artboard: Equatable, Hashable {
    public let id: String
    public let name: String
    public let x: Double
    public let y: Double
    public let width: Double
    public let height: Double
    public let fill: ArtboardFill
    public let showCenterMark: Bool
    public let showCrossHairs: Bool
    public let showVideoSafeAreas: Bool
    public let videoRulerPixelAspectRatio: Double

    public init(
        id: String,
        name: String = "Artboard 1",
        x: Double = 0,
        y: Double = 0,
        width: Double = 612,
        height: Double = 792,
        fill: ArtboardFill = .transparent,
        showCenterMark: Bool = false,
        showCrossHairs: Bool = false,
        showVideoSafeAreas: Bool = false,
        videoRulerPixelAspectRatio: Double = 1.0
    ) {
        self.id = id
        self.name = name
        self.x = x
        self.y = y
        self.width = width
        self.height = height
        self.fill = fill
        self.showCenterMark = showCenterMark
        self.showCrossHairs = showCrossHairs
        self.showVideoSafeAreas = showVideoSafeAreas
        self.videoRulerPixelAspectRatio = videoRulerPixelAspectRatio
    }

    /// Canonical default: Letter 612×792 at origin, transparent fill,
    /// all display toggles off. The `id` argument comes from the
    /// id generator (seeded in tests; platform-sourced in production).
    public static func defaultWithId(_ id: String) -> Artboard {
        Artboard(id: id)
    }

    /// Copy the artboard with the given field changes (builder shim —
    /// Document is immutable-by-convention).
    public func with(
        name: String? = nil,
        x: Double? = nil,
        y: Double? = nil,
        width: Double? = nil,
        height: Double? = nil,
        fill: ArtboardFill? = nil,
        showCenterMark: Bool? = nil,
        showCrossHairs: Bool? = nil,
        showVideoSafeAreas: Bool? = nil,
        videoRulerPixelAspectRatio: Double? = nil
    ) -> Artboard {
        Artboard(
            id: self.id,
            name: name ?? self.name,
            x: x ?? self.x,
            y: y ?? self.y,
            width: width ?? self.width,
            height: height ?? self.height,
            fill: fill ?? self.fill,
            showCenterMark: showCenterMark ?? self.showCenterMark,
            showCrossHairs: showCrossHairs ?? self.showCrossHairs,
            showVideoSafeAreas: showVideoSafeAreas ?? self.showVideoSafeAreas,
            videoRulerPixelAspectRatio: videoRulerPixelAspectRatio ?? self.videoRulerPixelAspectRatio
        )
    }
}

// MARK: - ArtboardOptions

/// Document-global artboard toggles. Both default to on.
public struct ArtboardOptions: Equatable, Hashable {
    public let fadeRegionOutsideArtboard: Bool
    public let updateWhileDragging: Bool

    public init(
        fadeRegionOutsideArtboard: Bool = true,
        updateWhileDragging: Bool = true
    ) {
        self.fadeRegionOutsideArtboard = fadeRegionOutsideArtboard
        self.updateWhileDragging = updateWhileDragging
    }

    public static let `default` = ArtboardOptions()
}

// MARK: - Id generation

private let artboardIdAlphabet: [Character] = Array("0123456789abcdefghijklmnopqrstuvwxyz")
private let artboardIdLength = 8

// MARK: Test-only deterministic id source
//
// Mirrors jas_dioxus `artboard.rs` `TEST_ID_RNG`. When installed, BOTH
// NO-ARG minters (the ones the create paths call) draw each character index
// from this counter instead of platform entropy, so creation verbs mint a
// fixed id that is byte-identical across all four apps. The cross-language
// action corpus installs a simple per-char counter (0,1,2,… → first id
// "01234567"). Production is UNCHANGED: the override path indexes the
// alphabet with `counter() % alphabet.count` (NOT the production
// `Int.random` rejection-sampling, which would not match `value % 36` in the
// other apps even with the same counter); the generic `using: &rng` minters
// and the `SystemRandomNumberGenerator` fall-through below are never touched.
// Stored thread-local (like `DocPrimitives._currentDocument`) so the parallel
// test runner keeps each thread's registration isolated. Never set in
// production.
private let _testIdRngTLSKey = "JasLib._testIdRng"

/// Box so a `() -> Int` closure can live in the thread dictionary (which
/// stores reference types only).
private final class TestIdRngBox {
    let fn: () -> Int
    init(_ fn: @escaping () -> Int) { self.fn = fn }
}

private var _testIdRng: (() -> Int)? {
    get { (Thread.current.threadDictionary[_testIdRngTLSKey] as? TestIdRngBox)?.fn }
    set {
        if let fn = newValue {
            Thread.current.threadDictionary[_testIdRngTLSKey] = TestIdRngBox(fn)
        } else {
            Thread.current.threadDictionary.removeObject(forKey: _testIdRngTLSKey)
        }
    }
}

/// Install (or clear) the test-only deterministic id source — see the note
/// above. The action-corpus harness sets a counter before dispatch and clears
/// it after (via `defer`). Never call in production.
public func setTestIdRng(_ fn: (() -> Int)?) {
    _testIdRng = fn
}

/// Build an 8-char id from the installed test counter, indexing the alphabet
/// with `counter() % alphabet.count` (plain modulo, matching the other apps —
/// NOT `Int.random` rejection-sampling). Returns nil when no override is set.
private func mintIdFromTestRng() -> String? {
    guard let testRng = _testIdRng else { return nil }
    return String((0..<artboardIdLength).map { _ in
        artboardIdAlphabet[testRng() % artboardIdAlphabet.count]
    })
}

/// Mint a fresh 8-char base36 id. Pass a seeded RNG for deterministic
/// tests; default uses `SystemRandomNumberGenerator`.
public func generateArtboardId<RNG: RandomNumberGenerator>(
    using rng: inout RNG
) -> String {
    var chars = ""
    for _ in 0..<artboardIdLength {
        let idx = Int.random(in: 0..<artboardIdAlphabet.count, using: &rng)
        chars.append(artboardIdAlphabet[idx])
    }
    return chars
}

/// Non-generic wrapper that taps a system RNG each call. In tests, a thread-
/// local override (see `setTestIdRng`) takes precedence so creation verbs mint
/// deterministic ids; production always falls through to the system RNG.
public func generateArtboardId() -> String {
    if let id = mintIdFromTestRng() { return id }
    var rng = SystemRandomNumberGenerator()
    return generateArtboardId(using: &rng)
}

/// Mint a fresh 8-char base36 stable-element id. Identical in shape to
/// `generateArtboardId` (same alphabet, same length, same rng seam) but
/// minted for element identity rather than artboard identity. This is a
/// UI-layer minter and must never be called inside a Controller method
/// (controllers take ids as parameters so they stay deterministic).
/// Mirrors Rust `generate_element_id`.
public func generateElementId<RNG: RandomNumberGenerator>(
    using rng: inout RNG
) -> String {
    var chars = ""
    for _ in 0..<artboardIdLength {
        let idx = Int.random(in: 0..<artboardIdAlphabet.count, using: &rng)
        chars.append(artboardIdAlphabet[idx])
    }
    return chars
}

/// Non-generic wrapper that taps a system RNG each call. In tests, a thread-
/// local override (see `setTestIdRng`) takes precedence so creation verbs mint
/// deterministic ids; production always falls through to the system RNG.
public func generateElementId() -> String {
    if let id = mintIdFromTestRng() { return id }
    var rng = SystemRandomNumberGenerator()
    return generateElementId(using: &rng)
}

// MARK: - The one mint loop

/// How many draws one collision-free id gets before the mint is reported
/// failed. 100 — the value every open-coded copy of this loop used before
/// `mintUniqueIds` absorbed them; Rust's `ID_MINT_RETRY_BUDGET` holds the same
/// number so the ports cannot drift on give-up behaviour.
public let idMintRetryBudget = 100

/// THE ONE MINT LOOP: mint `count` ids that collide neither with `existing`
/// nor with each other.
///
/// `mint` is the id source (`generateElementId()` or `generateArtboardId()` at
/// every production caller, so the thread-local test override above is what
/// makes a corpus run deterministic). Every accepted id is inserted into
/// `existing`, which is what keeps one batch internally distinct — the caller
/// may keep using the set for later batches.
///
/// Returns nil — and the caller must then mint NOTHING and abort — as soon as
/// one id exhausts `idMintRetryBudget` consecutive collisions. That is exactly
/// what each open-coded copy did.
///
/// Rust's `mint_unique_ids` in `src/document/artboard.rs` is the twin, and both
/// ports' tests drive the same per-char counter and assert the same literal
/// ids, so neither the draw count per batch nor the collision behaviour can
/// drift between them.
public func mintUniqueIds(_ count: Int, existing: inout Set<String>,
                          mint: () -> String) -> [String]? {
    var out: [String] = []
    out.reserveCapacity(count)
    for _ in 0..<count {
        var chosen: String? = nil
        for _ in 0..<idMintRetryBudget {
            let candidate = mint()
            if !existing.contains(candidate) {
                chosen = candidate
                break
            }
        }
        guard let id = chosen else { return nil }
        existing.insert(id)
        out.append(id)
    }
    return out
}

// MARK: - Default-name rule

/// Match a name against the default `Artboard N` pattern and return
/// N on success. Case-sensitive, exactly one space between
/// `Artboard` and the digits (ARTBOARDS.md §Numbering and naming).
private func parseDefaultName(_ name: String) -> Int? {
    let prefix = "Artboard "
    guard name.hasPrefix(prefix) else { return nil }
    let rest = String(name.dropFirst(prefix.count))
    guard !rest.isEmpty else { return nil }
    guard let first = rest.first, first.isASCII, first.isNumber else { return nil }
    guard rest.allSatisfy({ $0.isASCII && $0.isNumber }) else { return nil }
    return Int(rest)
}

/// THE `active_document.current_artboard` rule, in one place: the topmost
/// PANEL-SELECTED artboard, else the first (ARTBOARDS.md §Selection
/// semantics).
///
/// "Topmost" is document order, not click order — the panel lists artboards in
/// document order, and the workspace expression `active_document
/// .current_artboard` resolves to the first row in that order carrying the
/// selection.
///
/// WHY IT IS A FUNCTION. The rule was written out inline in more than one
/// place: `ActiveDocumentView` and the Align panel's artboard reference each
/// carried their own `first(where:) ?? first`, and other sites reached for a
/// bare `artboards.first`, which is the same answer only while nothing is
/// panel-selected. Both inline copies now call here. Mirrors Rust
/// `document::artboard::current_artboard`.
///
/// NOT YET MECHANICALLY GATED. Nothing stops a future site writing the rule
/// out a third time; the two known copies were found by an adversarial read,
/// which is the same kind of evidence that let them diverge in the first
/// place. An earlier revision of this comment claimed every other site used
/// bare `first` — that was measurably false, and it is recorded here rather
/// than quietly deleted.
public func currentArtboard(_ artboards: [Artboard],
                            selection: [String]) -> Artboard? {
    let selected = Set(selection)
    return artboards.first(where: { selected.contains($0.id) })
        ?? artboards.first
}

/// Where the artboards come to stand when they are rearranged, each one's top
/// left corner, in the order of the list (ARTBOARDS_PRINT.md, *Rearranging all
/// artboards*). The first stays. `layout` is `grid_by_row`, `grid_by_column`,
/// `row` or `column`; nil for another word. Rust's `rearranged`.
func rearrangedArtboards(_ artboards: [Artboard], layout: String, columns: Int, rtl: Bool, spacing: Double) -> [(Double, Double)]? {
    let n = max(artboards.count, 1), columns = max(columns, 1)
    let rows = (n - 1) / columns + 1
    func cell(_ i: Int) -> (Int, Int)? {
        switch layout {
        case "grid_by_row": return (i % columns, i / columns)
        case "grid_by_column": return (i / rows, i % rows)
        case "row": return (i, 0)
        case "column": return (0, i)
        default: return nil
        }
    }
    let cells = artboards.indices.compactMap(cell)
    guard cells.count == artboards.count, let first = artboards.first else { return artboards.isEmpty ? [] : nil }
    var wide = [Double](repeating: 0, count: n), high = wide
    for ((c, r), a) in zip(cells, artboards) {
        wide[c] = max(wide[c], a.width)
        high[r] = max(high[r], a.height)
    }
    return cells.map { c, r in
        // To the left each column makes room for itself, not for the one before.
        let along = rtl ? -wide[...c].dropFirst().reduce(0) { $0 + $1 + spacing } : wide[..<c].reduce(0) { $0 + $1 + spacing }
        return (first.x + along, first.y + high[..<r].reduce(0) { $0 + $1 + spacing })
    }
}

/// What the canvas writes above the artboard at `index`: its number, two blanks
/// and its name (CANVAS.md, layer 7). Rust's `name_label`.
public func artboardNameLabel(_ index: Int, _ ab: Artboard) -> String { "\(index + 1)  \(ab.name)" }

/// The size of that label's letters, in points.
public let artboardNameSize = 11.0

/// The width of a piece of that label.
func artboardNameWidth(_ text: String) -> Double {
    renderedTextWidth(text, family: "sans-serif", weight: "normal", style: "normal", size: artboardNameSize)
}

/// Where that label takes a press, in points: (left, top, width, height), from
/// the artboard's top edge up over the letters. Rust's `name_box`.
func artboardNameBox(_ index: Int, _ ab: Artboard) -> (Double, Double, Double, Double) {
    let h = 3 + artboardNameSize * 1.2
    return (ab.x, ab.y - h, artboardNameWidth(artboardNameLabel(index, ab)), h)
}

/// Where the field for a new name lies, in canvas pixels: `bottom` is its lower
/// edge, `size` that of its letters. Rust's `NameFieldPlace`.
struct ArtboardNameFieldPlace: Equatable { var left, bottom, width, size: Double }

/// The field lies over the name, behind the number, in letters as large as the
/// view shows them but at least ``artboardNameSize`` pixels; it is 24 pixels wider
/// than the name and at least 120. Rust's `name_field_place`.
func artboardNameFieldPlace(_ index: Int, _ ab: Artboard, zoom: Double, offsetX: Double, offsetY: Double) -> ArtboardNameFieldPlace {
    let size = max(artboardNameSize * zoom, artboardNameSize)
    return ArtboardNameFieldPlace(
        left: (ab.x + artboardNameWidth("\(index + 1)  ")) * zoom + offsetX,
        bottom: ab.y * zoom + offsetY,
        width: max(artboardNameWidth(ab.name) * size / artboardNameSize + 24, 120),
        size: size)
}

/// Pick the next unused `Artboard N` name. Smallest N not used by
/// any default-pattern name.
public func nextArtboardName(_ artboards: [Artboard]) -> String {
    var used: Set<Int> = []
    for a in artboards {
        if let n = parseDefaultName(a.name) {
            used.insert(n)
        }
    }
    var n = 1
    while used.contains(n) { n += 1 }
    return "Artboard \(n)"
}

// MARK: - At-least-one-artboard invariant

/// Return a list that enforces `artboards.count >= 1`, minting a
/// default artboard with the supplied id when the input is empty.
/// `didRepair` is populated so the caller can emit the log line.
public func ensureArtboardsInvariant(
    _ artboards: [Artboard],
    idGenerator: () -> String = generateArtboardId
) -> (artboards: [Artboard], didRepair: Bool) {
    if !artboards.isEmpty {
        return (artboards, false)
    }
    return ([Artboard.defaultWithId(idGenerator())], true)
}
