//! Artboards: print-page regions attached to the document root.
//!
//! See `transcripts/ARTBOARDS.md` for the full specification. In
//! summary, every document has at least one artboard; `Artboard`
//! carries position, size, fill, display toggles, and a stable
//! 8-char base36 `id`. The 1-based `number` shown in the panel is
//! derived from list position, not stored.
//!
//! Serialization format (matches Python `StateStore._document["artboards"]`
//! exactly — cross-app contract, ART-441):
//!
//! ```text
//! {
//!   "id": "abc12345",
//!   "name": "Artboard 1",
//!   "x": 0, "y": 0,
//!   "width": 612, "height": 792,
//!   "fill": "transparent",  // or a "#rrggbb" hex
//!   "show_center_mark": false,
//!   "show_cross_hairs": false,
//!   "show_video_safe_areas": false,
//!   "video_ruler_pixel_aspect_ratio": 1.0
//! }
//! ```

// Module-wide allow: this is a foundational types module (Artboard,
// ArtboardOptions, ID generation, JSON shape) most of whose surface
// is consumed by tests, the test_json fixture pipeline, and panels
// that read individual fields lazily. Per-item annotation would
// approach one allow per public type.
#![allow(dead_code)]

const ARTBOARD_ID_ALPHABET: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
const ARTBOARD_ID_LENGTH: usize = 8;

/// The `fill` property is a sum type: either `Transparent` or an
/// opaque color literal. The string form (`"transparent"` or
/// `"#rrggbb"`) is the canonical serialization.
#[derive(Debug, Clone, PartialEq)]
pub enum ArtboardFill {
    Transparent,
    Color(String),
}

impl ArtboardFill {
    pub fn as_canonical(&self) -> String {
        match self {
            ArtboardFill::Transparent => "transparent".to_string(),
            ArtboardFill::Color(hex) => hex.clone(),
        }
    }

    pub fn from_canonical(s: &str) -> Self {
        if s == "transparent" {
            ArtboardFill::Transparent
        } else {
            ArtboardFill::Color(s.to_string())
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Artboard {
    pub id: String,
    pub name: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub fill: ArtboardFill,
    pub show_center_mark: bool,
    pub show_cross_hairs: bool,
    pub show_video_safe_areas: bool,
    pub video_ruler_pixel_aspect_ratio: f64,
}

impl Artboard {
    /// Canonical default: Letter 612x792 at origin, transparent fill,
    /// all display toggles off. The `id` argument comes from the
    /// id generator (seeded in tests; platform-sourced in production).
    pub fn default_with_id(id: String) -> Self {
        Self {
            id,
            name: "Artboard 1".to_string(),
            x: 0.0,
            y: 0.0,
            width: 612.0,
            height: 792.0,
            fill: ArtboardFill::Transparent,
            show_center_mark: false,
            show_cross_hairs: false,
            show_video_safe_areas: false,
            video_ruler_pixel_aspect_ratio: 1.0,
        }
    }
}

/// Document-global artboard toggles. Both default to on.
#[derive(Debug, Clone, PartialEq)]
pub struct ArtboardOptions {
    pub fade_region_outside_artboard: bool,
    pub update_while_dragging: bool,
}

impl Default for ArtboardOptions {
    fn default() -> Self {
        Self {
            fade_region_outside_artboard: true,
            update_while_dragging: true,
        }
    }
}

/// Platform-sourced 32-bit entropy. In wasm uses `Math::random()`;
/// on other targets a one-shot draw from `std::collections::hash_map::RandomState`.
fn platform_entropy() -> u32 {
    #[cfg(target_arch = "wasm32")]
    {
        (js_sys::Math::random() * (u32::MAX as f64)) as u32
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::collections::hash_map::RandomState;
        use std::hash::{BuildHasher, Hasher};
        let mut h = RandomState::new().build_hasher();
        h.write_usize(std::process::id() as usize);
        // Also mix current nanoseconds for some intra-process variation.
        if let Ok(dur) = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
        {
            h.write_u128(dur.as_nanos());
        }
        h.finish() as u32
    }
}

thread_local! {
    /// Test-only deterministic id source. When set, BOTH id minters draw from
    /// it instead of platform entropy (for a `None` rng arg). The cross-language
    /// action corpus installs a simple per-char counter (0,1,2,… → first id
    /// "01234567") so creation verbs (new_artboard / new_symbol / …) mint a
    /// fixed id, byte-identical across all four apps. Never set in production.
    static TEST_ID_RNG: std::cell::RefCell<Option<Box<dyn FnMut() -> u32>>> =
        std::cell::RefCell::new(None);
}

/// Install (or clear) the test-only deterministic id source — see `TEST_ID_RNG`.
/// The action-corpus harness sets a counter before dispatch and clears it after.
pub fn set_test_id_rng(f: Option<Box<dyn FnMut() -> u32>>) {
    TEST_ID_RNG.with(|c| *c.borrow_mut() = f);
}

/// Resolve the next 32-bit id source value: an explicit `rng` arg wins, then the
/// thread-local test override, then platform entropy. Keeps the two public
/// minters byte-identical and routes the deterministic test seam through `None`.
fn next_id_value(rng: &mut Option<&mut dyn FnMut() -> u32>) -> u32 {
    if let Some(source) = rng.as_mut() {
        return source();
    }
    if let Some(v) = TEST_ID_RNG.with(|c| c.borrow_mut().as_mut().map(|f| f())) {
        return v;
    }
    platform_entropy()
}

fn mint_id(mut rng: Option<&mut dyn FnMut() -> u32>) -> String {
    let mut bytes = [0u8; ARTBOARD_ID_LENGTH];
    for slot in bytes.iter_mut() {
        let idx = (next_id_value(&mut rng) as usize) % ARTBOARD_ID_ALPHABET.len();
        *slot = ARTBOARD_ID_ALPHABET[idx];
    }
    // Safe: the alphabet contains only ASCII characters.
    String::from_utf8(bytes.to_vec()).expect("base36 alphabet is ASCII")
}

/// Mint a fresh 8-char base36 id. Optionally seeded via ``rng`` for
/// deterministic tests; otherwise the thread-local test override (if any),
/// then the platform entropy source, is tapped fresh per character.
pub fn generate_artboard_id(rng: Option<&mut dyn FnMut() -> u32>) -> String {
    mint_id(rng)
}

/// Mint a fresh 8-char base36 stable-element id. Identical in shape to
/// [`generate_artboard_id`] (same alphabet, same length, same rng seam:
/// `None` taps the test override then platform entropy, `Some` is
/// deterministic) but minted for element identity rather than artboard
/// identity. This is a UI-layer minter and must never be called inside a
/// Controller method (controllers take ids as parameters so they stay
/// deterministic).
pub fn generate_element_id(rng: Option<&mut dyn FnMut() -> u32>) -> String {
    mint_id(rng)
}

/// How many draws one collision-free id gets before the mint is reported
/// failed. 100 — the value every open-coded copy of this loop used before
/// [`mint_unique_ids`] absorbed them; Swift's `idMintRetryBudget` holds the
/// same number so the ports cannot drift on give-up behaviour.
pub const ID_MINT_RETRY_BUDGET: usize = 100;

/// THE ONE MINT LOOP: mint `count` ids that collide neither with `existing`
/// nor with each other.
///
/// `mint` is the id source (`generate_element_id(None)` or
/// `generate_artboard_id(None)` at every production caller, so the
/// thread-local test override in this module is what makes a corpus run
/// deterministic). Every accepted id is inserted into `existing`, which is
/// what keeps one batch internally distinct — the caller may keep using the
/// set for later batches.
///
/// Returns `None` — and the caller must then mint NOTHING and abort — as soon
/// as one id exhausts [`ID_MINT_RETRY_BUDGET`] consecutive collisions. That is
/// exactly what each open-coded copy did.
///
/// Swift's `mintUniqueIds` in `Sources/Document/Artboard.swift` is the twin,
/// and both ports' tests drive the same per-char counter and assert the same
/// literal ids, so neither the draw count per batch nor the collision
/// behaviour can drift between them.
pub fn mint_unique_ids(
    count: usize,
    existing: &mut std::collections::HashSet<String>,
    mint: &mut dyn FnMut() -> String,
) -> Option<Vec<String>> {
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let mut chosen: Option<String> = None;
        for _ in 0..ID_MINT_RETRY_BUDGET {
            let candidate = mint();
            if !existing.contains(&candidate) {
                chosen = Some(candidate);
                break;
            }
        }
        let id = chosen?;
        existing.insert(id.clone());
        out.push(id);
    }
    Some(out)
}

/// Match a name against the default `Artboard N` pattern and return
/// N on success. Case-sensitive, exactly one space between `Artboard`
/// and the digits (ARTBOARDS.md §Numbering and naming).
fn parse_default_name(name: &str) -> Option<u32> {
    let prefix = "Artboard ";
    if !name.starts_with(prefix) {
        return None;
    }
    let rest = &name[prefix.len()..];
    if rest.is_empty() {
        return None;
    }
    // Exactly-one-space enforcement: `rest` must start with a digit.
    if !rest.chars().next().unwrap().is_ascii_digit() {
        return None;
    }
    // All remaining chars must be ASCII digits.
    if !rest.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    rest.parse::<u32>().ok()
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
/// place: the renderer's active-document payload and the Align panel's
/// artboard reference each carried their own `.find(..).or_else(..)`, and
/// other sites reached for a bare `artboards.first()`, which is the same
/// answer only while nothing is panel-selected. Both inline copies now call
/// here. Mirrors Swift `currentArtboard(_:selection:)`.
///
/// NOT YET MECHANICALLY GATED. Nothing stops a future site writing the rule
/// out a third time; the two known copies were found by an adversarial read,
/// which is the same kind of evidence that let them diverge in the first
/// place. An earlier revision of this comment claimed every other site used
/// bare `first()` — that was measurably false, and it is recorded here rather
/// than quietly deleted.
pub fn current_artboard<'a>(
    artboards: &'a [Artboard],
    panel_selection: &[String],
) -> Option<&'a Artboard> {
    let sel: std::collections::HashSet<&str> =
        panel_selection.iter().map(|s| s.as_str()).collect();
    artboards
        .iter()
        .find(|a| sel.contains(a.id.as_str()))
        .or_else(|| artboards.first())
}

/// Where the artboards come to stand when they are rearranged, each one's top
/// left corner, in the order of the list (ARTBOARDS_PRINT.md, *Rearranging all
/// artboards*). The first stays. `layout` is `grid_by_row`, `grid_by_column`,
/// `row` or `column`; none for another word.
pub fn rearranged(artboards: &[Artboard], layout: &str, columns: usize, rtl: bool, spacing: f64) -> Option<Vec<(f64, f64)>> {
    let n = artboards.len().max(1);
    let rows = n.div_ceil(columns.max(1));
    let cell = |i: usize| match layout {
        "grid_by_row" => Some((i % columns.max(1), i / columns.max(1))),
        "grid_by_column" => Some((i / rows, i % rows)),
        "row" => Some((i, 0)),
        "column" => Some((0, i)),
        _ => None,
    };
    let cells: Vec<(usize, usize)> = (0..artboards.len()).map(cell).collect::<Option<_>>()?;
    let (mut wide, mut high) = (vec![0.0_f64; n], vec![0.0_f64; n]);
    for (&(c, r), a) in cells.iter().zip(artboards) {
        wide[c] = wide[c].max(a.width);
        high[r] = high[r].max(a.height);
    }
    let (x, y) = artboards.first().map_or((0.0, 0.0), |a| (a.x, a.y));
    Some(cells.iter().map(|&(c, r)| {
        // To the left each column makes room for itself, not for the one before.
        let along: f64 = if rtl { -wide[..=c].iter().skip(1).map(|w| w + spacing).sum::<f64>() }
            else { wide[..c].iter().map(|w| w + spacing).sum() };
        (x + along, y + high[..r].iter().map(|h| h + spacing).sum::<f64>())
    }).collect())
}

/// What the canvas writes above the artboard at `index`: its number, two blanks
/// and its name (CANVAS.md, layer 7).
pub fn name_label(index: usize, ab: &Artboard) -> String {
    format!("{}  {}", index + 1, ab.name)
}

/// The size of that label's letters, in points.
pub(crate) const NAME_SIZE: f64 = 11.0;

/// The width of a piece of that label.
pub fn name_width(text: &str) -> f64 {
    crate::text_measure::make_measurer("11px sans-serif", NAME_SIZE)(text)
}

/// Where that label takes a press, in points: (left, top, width, height), from
/// the artboard's top edge up over the letters.
pub fn name_box(index: usize, ab: &Artboard) -> (f64, f64, f64, f64) {
    let h = 3.0 + NAME_SIZE * 1.2;
    (ab.x, ab.y - h, name_width(&name_label(index, ab)), h)
}

/// Where the field for a new name lies, in canvas pixels: `bottom` is its lower
/// edge, `size` that of its letters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NameFieldPlace {
    pub left: f64,
    pub bottom: f64,
    pub width: f64,
    pub size: f64,
}

/// The field lies over the name, behind the number, in letters as large as the
/// view shows them but at least [`NAME_SIZE`] pixels; it is 24 pixels wider than
/// the name and at least 120.
pub fn name_field_place(index: usize, ab: &Artboard, zoom: f64, offset_x: f64, offset_y: f64) -> NameFieldPlace {
    let size = (NAME_SIZE * zoom).max(NAME_SIZE);
    NameFieldPlace {
        left: (ab.x + name_width(&format!("{}  ", index + 1))) * zoom + offset_x,
        bottom: ab.y * zoom + offset_y,
        width: (name_width(&ab.name) * size / NAME_SIZE + 24.0).max(120.0),
        size,
    }
}

/// Pick the next unused ``Artboard N`` name.
pub fn next_artboard_name(artboards: &[Artboard]) -> String {
    let mut used: std::collections::HashSet<u32> = std::collections::HashSet::new();
    for a in artboards {
        if let Some(n) = parse_default_name(&a.name) {
            used.insert(n);
        }
    }
    let mut n: u32 = 1;
    while used.contains(&n) {
        n += 1;
    }
    format!("Artboard {}", n)
}

/// Enforce the at-least-one-artboard invariant in place. Returns
/// true when a default artboard was inserted (caller emits log).
pub fn ensure_artboards_invariant(
    artboards: &mut Vec<Artboard>,
    id_generator: Option<&mut dyn FnMut() -> String>,
) -> bool {
    if !artboards.is_empty() {
        return false;
    }
    let id = match id_generator {
        Some(id_gen) => id_gen(),
        None => generate_artboard_id(None),
    };
    artboards.push(Artboard::default_with_id(id));
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The field for a new name lies behind the number, in letters as the view
    /// shows them, and keeps them readable in a small view.
    #[test]
    fn the_name_field_lies_over_the_name() {
        let mut ab = Artboard::default_with_id("a".into());
        (ab.x, ab.y, ab.name) = (100.0, 50.0, "A long enough name of it".into());
        let w = |t: &str| name_width(t);
        let p = name_field_place(0, &ab, 2.0, 7.0, 9.0);
        assert_eq!((p.left, p.bottom, p.size), ((100.0 + w("1  ")) * 2.0 + 7.0, 109.0, 22.0));
        assert!((p.width - (w(&ab.name) * 2.0 + 24.0)).abs() < 1e-9);
        ab.name = "B".into();
        let p = name_field_place(0, &ab, 0.1, 0.0, 0.0);
        assert_eq!((p.width, p.size), (120.0, 11.0));
        let (x, y, width, h) = name_box(0, &ab);
        assert_eq!((x, y + h, width), (100.0, 50.0, w("1  B")));
    }


    #[test]
    fn default_artboard_has_canonical_fields() {
        let ab = Artboard::default_with_id("seedfeed".to_string());
        assert_eq!(ab.id, "seedfeed");
        assert_eq!(ab.name, "Artboard 1");
        assert_eq!(ab.x, 0.0);
        assert_eq!(ab.y, 0.0);
        assert_eq!(ab.width, 612.0);
        assert_eq!(ab.height, 792.0);
        assert_eq!(ab.fill, ArtboardFill::Transparent);
        assert!(!ab.show_center_mark);
        assert!(!ab.show_cross_hairs);
        assert!(!ab.show_video_safe_areas);
        assert_eq!(ab.video_ruler_pixel_aspect_ratio, 1.0);
    }

    #[test]
    fn fill_canonical_roundtrip() {
        assert_eq!(ArtboardFill::Transparent.as_canonical(), "transparent");
        assert_eq!(
            ArtboardFill::Color("#ff0000".to_string()).as_canonical(),
            "#ff0000"
        );
        assert_eq!(
            ArtboardFill::from_canonical("transparent"),
            ArtboardFill::Transparent
        );
        assert_eq!(
            ArtboardFill::from_canonical("#ff0000"),
            ArtboardFill::Color("#ff0000".to_string())
        );
    }

    #[test]
    fn id_is_8_chars_base36_seeded() {
        let mut seq: u32 = 0;
        let mut id_gen = || {
            seq += 1;
            seq
        };
        let id = generate_artboard_id(Some(&mut id_gen));
        assert_eq!(id.len(), ARTBOARD_ID_LENGTH);
        assert!(id.chars().all(|c| ARTBOARD_ID_ALPHABET.contains(&(c as u8))));
    }

    #[test]
    fn id_deterministic_with_same_seed() {
        let mut seq_a = 42u32;
        let mut id_gen_a = || {
            seq_a = seq_a.wrapping_mul(1103515245).wrapping_add(12345);
            seq_a
        };
        let id_a = generate_artboard_id(Some(&mut id_gen_a));

        let mut seq_b = 42u32;
        let mut id_gen_b = || {
            seq_b = seq_b.wrapping_mul(1103515245).wrapping_add(12345);
            seq_b
        };
        let id_b = generate_artboard_id(Some(&mut id_gen_b));

        assert_eq!(id_a, id_b);
    }

    #[test]
    fn element_id_is_8_chars_base36_seeded() {
        let mut seq: u32 = 0;
        let mut id_gen = || {
            seq += 1;
            seq
        };
        let id = generate_element_id(Some(&mut id_gen));
        assert_eq!(id.len(), ARTBOARD_ID_LENGTH);
        assert!(id.chars().all(|c| ARTBOARD_ID_ALPHABET.contains(&(c as u8))));
    }

    #[test]
    fn element_id_deterministic_with_same_seed() {
        let mut seq_a = 42u32;
        let mut id_gen_a = || {
            seq_a = seq_a.wrapping_mul(1103515245).wrapping_add(12345);
            seq_a
        };
        let id_a = generate_element_id(Some(&mut id_gen_a));

        let mut seq_b = 42u32;
        let mut id_gen_b = || {
            seq_b = seq_b.wrapping_mul(1103515245).wrapping_add(12345);
            seq_b
        };
        let id_b = generate_element_id(Some(&mut id_gen_b));

        assert_eq!(id_a, id_b);
    }

    // ── mint_unique_ids: THE ONE MINT LOOP ──
    //
    // A per-char counter starting at 0 makes `mint_id` yield the alphabet in
    // order, 8 chars at a time: draw k gives alphabet[k % 36], so the first
    // two ids are "01234567" and "89abcdef". Swift's `mintUniqueIds` tests
    // assert the SAME literals from the same counter, so the two ports cannot
    // drift on how many draws a batch consumes or in what order.

    /// The per-char counter both corpus runners install, as a local closure.
    fn counter_from(start: u32) -> impl FnMut() -> String {
        let mut n = start;
        move || {
            let mut seq = n;
            n = n.wrapping_add(ARTBOARD_ID_LENGTH as u32);
            generate_element_id(Some(&mut || {
                let v = seq;
                seq = seq.wrapping_add(1);
                v
            }))
        }
    }

    #[test]
    fn mint_unique_ids_batch_is_sequential_and_distinct() {
        let mut existing = std::collections::HashSet::new();
        let mut mint = counter_from(0);
        let ids = mint_unique_ids(3, &mut existing, &mut mint)
            .expect("a fresh counter never collides");
        assert_eq!(ids, vec!["01234567", "89abcdef", "ghijklmn"]);
        // Every accepted id is folded back into `existing`, which is what
        // keeps a batch internally distinct.
        assert_eq!(existing.len(), 3);
        for id in &ids {
            assert!(existing.contains(id), "{id} was not recorded in existing");
        }
    }

    #[test]
    fn mint_unique_ids_skips_a_taken_id() {
        let mut existing: std::collections::HashSet<String> =
            ["01234567".to_string()].into_iter().collect();
        let mut mint = counter_from(0);
        let ids = mint_unique_ids(1, &mut existing, &mut mint)
            .expect("the second draw is free");
        // The FIRST draw collides with the taken id, so the loop redraws.
        assert_eq!(ids, vec!["89abcdef"]);
    }

    #[test]
    fn mint_unique_ids_gives_up_after_the_retry_budget() {
        let mut existing: std::collections::HashSet<String> =
            ["aaaaaaaa".to_string()].into_iter().collect();
        let mut draws = 0usize;
        // A CONSTANT minter: every draw collides, so the budget is the only
        // exit. `None` means the caller mints nothing and aborts.
        let mut mint = || {
            draws += 1;
            "aaaaaaaa".to_string()
        };
        assert_eq!(mint_unique_ids(1, &mut existing, &mut mint), None);
        assert_eq!(draws, ID_MINT_RETRY_BUDGET);
    }

    #[test]
    fn mint_unique_ids_zero_count_is_an_empty_batch() {
        let mut existing = std::collections::HashSet::new();
        let mut mint = || panic!("count 0 must not draw");
        assert_eq!(
            mint_unique_ids(0, &mut existing, &mut mint),
            Some(Vec::new())
        );
    }

    #[test]
    fn next_name_empty_is_artboard_1() {
        assert_eq!(next_artboard_name(&[]), "Artboard 1");
    }

    #[test]
    fn next_name_skips_used() {
        let abs = vec![
            Artboard {
                name: "Artboard 1".to_string(),
                ..Artboard::default_with_id("aaa".to_string())
            },
            Artboard {
                name: "Artboard 2".to_string(),
                ..Artboard::default_with_id("bbb".to_string())
            },
        ];
        assert_eq!(next_artboard_name(&abs), "Artboard 3");
    }

    #[test]
    fn next_name_fills_gaps() {
        let abs = vec![
            Artboard {
                name: "Artboard 1".to_string(),
                ..Artboard::default_with_id("aaa".to_string())
            },
            Artboard {
                name: "Artboard 3".to_string(),
                ..Artboard::default_with_id("bbb".to_string())
            },
        ];
        assert_eq!(next_artboard_name(&abs), "Artboard 2");
    }

    #[test]
    fn next_name_case_sensitive() {
        let abs = vec![
            Artboard {
                name: "artboard 1".to_string(),
                ..Artboard::default_with_id("aaa".to_string())
            },
            Artboard {
                name: "Artboard  1".to_string(), // two spaces
                ..Artboard::default_with_id("bbb".to_string())
            },
        ];
        // Neither matches the strict pattern; "Artboard 1" is free.
        assert_eq!(next_artboard_name(&abs), "Artboard 1");
    }

    #[test]
    fn parse_default_name_rejects_edge_cases() {
        assert_eq!(parse_default_name("Artboard 1"), Some(1));
        assert_eq!(parse_default_name("Artboard 42"), Some(42));
        assert_eq!(parse_default_name("artboard 1"), None);
        assert_eq!(parse_default_name("Artboard  1"), None); // two spaces
        assert_eq!(parse_default_name("Artboard 1 "), None); // trailing space
        assert_eq!(parse_default_name("Artboard"), None);
        assert_eq!(parse_default_name("Artboard "), None);
        assert_eq!(parse_default_name("Artboard abc"), None);
    }

    #[test]
    fn ensure_invariant_inserts_on_empty() {
        let mut abs: Vec<Artboard> = Vec::new();
        let mut seq = 0u32;
        let mut id_gen = || {
            seq += 1;
            format!("seed{:04}", seq)
        };
        let inserted = ensure_artboards_invariant(&mut abs, Some(&mut id_gen));
        assert!(inserted);
        assert_eq!(abs.len(), 1);
        assert_eq!(abs[0].name, "Artboard 1");
        assert_eq!(abs[0].id, "seed0001");
    }

    #[test]
    fn ensure_invariant_noop_when_nonempty() {
        let mut abs = vec![Artboard::default_with_id("existing".to_string())];
        let inserted = ensure_artboards_invariant(&mut abs, None);
        assert!(!inserted);
        assert_eq!(abs.len(), 1);
        assert_eq!(abs[0].id, "existing");
    }

    #[test]
    fn artboard_options_defaults() {
        let opts = ArtboardOptions::default();
        assert!(opts.fade_region_outside_artboard);
        assert!(opts.update_while_dragging);
    }
}
