//! LiveElement framework: shared infrastructure for non-destructive
//! element kinds that store source inputs and evaluate them on demand.
//!
//! CompoundShape is the first conformer (non-destructive boolean over
//! an operand tree). Future Live Effects (drop shadow, blend, ...) add
//! a variant to `LiveVariant` and implement `LiveElement`; the top-
//! level `Element` enum only ever grows one `Live(LiveVariant)` arm.
//!
//! See `transcripts/BOOLEAN.md` § Live element framework.

// Module-wide allow: LiveElement framework infrastructure. Most of
// the trait surface is reserved for future Live Effects (drop shadow,
// blend, etc.) per project_live_element_framework; CompoundShape is
// the only current conformer and wires only a subset.
#![allow(dead_code)]

use std::rc::Rc;

use crate::algorithms::boolean::{
    self, canonicalize, PolygonSet, RuledPolygonSet,
};

use super::element::{translate_element, Bounds, CommonProps, Element, Fill, Stroke, Transform};
// RECORDED_ELEMENTS.md: the recipe is a normalized op-segment from the journal.
use crate::document::op_log::PrimitiveOp;

/// Default geometric tolerance in points. Matches the `Precision`
/// default in the Boolean Options dialog (BOOLEAN.md § Boolean
/// Options dialog). Equals 0.01 mm.
pub(crate) const DEFAULT_PRECISION: f64 = 0.0283;

// ---------------------------------------------------------------------------
// Reference resolution seam (REFERENCE_GRAPH.md §2.1)
// ---------------------------------------------------------------------------

/// A by-id reference to another element's `common.id`. Stable across
/// insert/delete (unlike a tree path); resolved through an `ElementResolver`,
/// never stored as an `Rc`. `Ord` is load-bearing: deterministic recompute
/// order derives from sorted ids, never hashmap iteration order.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord,
         serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub struct ElementRef(pub String);

/// A resolved concept definition the geometry layer needs to evaluate a
/// `Generated` element: the generator expression and whether its point list
/// closes into a polygon (CONCEPTS.md).
#[derive(Debug, Clone, PartialEq)]
pub struct ConceptDef {
    pub generator: String,
    pub closed: bool,
}

/// The evaluated rings of any live kind (`Reference` / `Recorded` / `Generated`
/// / `Transformed` / `CompoundShape`, since a compound shape's operands may
/// hold a live copy), or `None` for non-live elements.
///
/// `Some(empty)` and `None` mean DIFFERENT things and callers must not conflate
/// them: `None` is "this kind carries its own coordinates, ask it"; `Some([])`
/// is "this kind's geometry is resolved, and it resolved to nothing" — a
/// dangling target, an unknown concept, or a cycle, each of which evaluates to
/// empty rather than trapping (REFERENCE_GRAPH.md §3).
///
/// THE ONE definition, shared by hit-testing and bounds. Both need the same
/// answer to "where is this instance", and a second copy is how they would come
/// to disagree.
pub fn resolved_rings(
    elem: &Element,
    resolver: &dyn ElementResolver,
) -> Option<crate::algorithms::boolean::PolygonSet> {
    let Element::Live(v) = elem else { return None };
    let mut visiting = VisitSet::new();
    match v {
        LiveVariant::Reference(r) => {
            Some(r.evaluate_with(DEFAULT_PRECISION, resolver, &mut visiting))
        }
        LiveVariant::Recorded(rec) => {
            Some(rec.evaluate_with(DEFAULT_PRECISION, resolver, &mut visiting))
        }
        LiveVariant::Generated(g) => {
            Some(g.evaluate_with(DEFAULT_PRECISION, resolver, &mut visiting))
        }
        LiveVariant::Transformed(t) => {
            Some(t.evaluate_with(DEFAULT_PRECISION, resolver, &mut visiting))
        }
        LiveVariant::CompoundShape(cs) => {
            Some(cs.evaluate_with(DEFAULT_PRECISION, resolver, &mut visiting))
        }
    }
}

/// The resolver inside an original: everything `outside` resolves, but for the
/// original being read, so one that draws itself stops there.
pub struct Within<'a> {
    pub outside: &'a dyn ElementResolver,
    pub original: &'a ElementRef,
}

impl ElementResolver for Within<'_> {
    fn resolve(&self, id: &ElementRef) -> Option<Rc<Element>> {
        (id != self.original).then(|| self.outside.resolve(id)).flatten()
    }
    fn resolve_concept(&self, concept_id: &str) -> Option<ConceptDef> {
        self.outside.resolve_concept(concept_id)
    }
}

/// Axis-aligned bounding box of a ring set, or `None` when it holds no points.
pub fn rings_bbox(
    rings: &crate::algorithms::boolean::PolygonSet,
) -> Option<(f64, f64, f64, f64)> {
    let mut pts = rings.iter().flatten();
    let &(x0, y0) = pts.next()?;
    let (mut minx, mut miny, mut maxx, mut maxy) = (x0, y0, x0, y0);
    for &(x, y) in pts {
        minx = minx.min(x);
        miny = miny.min(y);
        maxx = maxx.max(x);
        maxy = maxy.max(y);
    }
    Some((minx, miny, maxx - minx, maxy - miny))
}

/// Look up a concept pack in the bundled workspace registry (CONCEPTS.md 3b).
///
/// THE SINGLE definition shared by every resolver that answers
/// `resolve_concept` — the canvas's paint-time resolver and the document-level
/// hit-test resolver. Written once on purpose: the two must agree about what a
/// `Generated` element's geometry IS, and a second copy is exactly how a
/// concept instance ends up drawn in one place and selected in another.
/// `Workspace::load` is cached, so this is cheap.
pub fn workspace_concept(concept_id: &str) -> Option<ConceptDef> {
    let ws = crate::interpreter::workspace::Workspace::load()?;
    let c = ws.concept(concept_id)?;
    Some(ConceptDef {
        generator: c.get("generator")?.as_str()?.to_string(),
        closed: c.get("closed").and_then(|v| v.as_bool()).unwrap_or(true),
    })
}

/// Resolves a stable element id to the element it currently names. Lets the
/// geometry layer evaluate by-id references without depending on
/// Model/Document. Phase 1 backs this with a rebuild-on-demand resolver; the
/// persistent-incremental index is Phase 4 (REFERENCE_GRAPH.md §2.4).
pub trait ElementResolver {
    fn resolve(&self, id: &ElementRef) -> Option<Rc<Element>>;

    /// Resolve a concept pack by id from the workspace registry (CONCEPTS.md).
    /// Defaulted to `None` so resolver-unaware paths (and tests with no concept
    /// registry) treat a `Generated` element as empty, never a panic.
    fn resolve_concept(&self, _concept_id: &str) -> Option<ConceptDef> {
        None
    }
}

/// A resolver that resolves nothing. Used on the resolver-unaware call paths
/// (and wherever no live references are present) so existing geometry behavior
/// is unchanged: a reference resolved through it is treated as dangling.
pub struct NullResolver;

impl ElementResolver for NullResolver {
    fn resolve(&self, _id: &ElementRef) -> Option<Rc<Element>> {
        None
    }
}

/// The cycle-guard set threaded through evaluation. Carried as an explicit
/// parameter (never instance/thread state) so all five apps break reference
/// cycles identically (REFERENCE_GRAPH.md §3).
pub(crate) type VisitSet = std::collections::BTreeSet<ElementRef>;

// ---------------------------------------------------------------------------
// Reference-geometry recompute cache (REFERENCE_GRAPH.md Phase 4c, first
// increment). RUST-ONLY perf cache — NO behavior change. Equivalence with the
// other four apps is pinned on resolve()/eval RESULTS, which this never alters
// (gated by a debug-assert on every hit). See also the P4b index==rebuild gate
// in `model.rs`.
// ---------------------------------------------------------------------------
//
// What is cached: the RESOLVED TARGET's UNTRANSFORMED geometry —
// `element_to_polygon_set_with(resolved_target, precision, ..)`. This is shared
// across every reference that points at the same target, so the key is the
// TARGET (its id + the precision it was tessellated at), never the reference.
// The per-reference instance `transform` is applied AFTER the cached geometry,
// in `ReferenceElem::evaluate_with`, so it is not part of the cached value.
//
// Why pure-geometry-only (the crux): a target T that is a Group containing a
// Reference to X has geometry that changes when X is edited even though T's
// `Rc::as_ptr` is unchanged (T points to X by id, not by embedding). A
// `(target_id, Rc::as_ptr)` cache on T would therefore be STALE. By caching
// ONLY targets whose owned subtree contains NO Reference (`subtree_has_reference`
// is false), the geometry is a pure function of the target's `Rc` value, so
// `Rc::as_ptr` is a complete invalidation signal and that hazard is
// structurally excluded. Ref-containing targets fall through to today's exact
// uncached eval (recorded as `HasRefs` so a repeat lookup skips the purity walk
// but never serves cached geometry).
//
// Precision in the key: render makes two passes that may use different
// precision (the fill pass uses the Boolean-panel precision; the
// selection-trace pass uses `DEFAULT_PRECISION`). A coarse vs. fine
// tessellation are DIFFERENT geometry, so precision is part of the key
// (bit-encoded via `f64::to_bits`) — a coarse entry never serves a fine
// request and vice versa.
//
// Lifetime + invalidation: the cache is a thread-local that PERSISTS across
// paints, so repaints between edits (pan / zoom / hover, plus render's two
// passes) reuse it. It is generation-epoched off `model.generation`, which is
// bumped on every mutation / undo / redo: `set_recompute_cache_generation` (the
// paint entry, called from `render()`) clears all entries whenever the
// generation changes. Coarse but trivially correct — any edit drops the whole
// cache — while keeping the win across no-edit repaints. (A future refinement
// is a Model-companion cache paired with the snapshot and carried through
// undo/redo in O(1), mirroring the P4b id-index pairing; this first increment
// keeps the simpler thread-local-persistent form, relying on the per-hit gate
// for correctness.)

/// One cache slot keyed by `(target_id, precision_bits)`. `Pure` holds the
/// target's untransformed geometry, valid while `target` is still the same
/// allocation the geometry was computed from (a pure-geometry target's geometry
/// is a pure function of its `Rc`). `HasRefs` records that the target's subtree
/// contains a nested reference, so its geometry is NOT cacheable; the entry
/// exists only to short-circuit the purity walk on a repeat lookup — it never
/// serves geometry.
///
/// THE ENTRY OWNS A STRONG `Rc`, AND THAT IS THE CORRECTNESS ARGUMENT, not a
/// convenience. These slots used to store `ptr: usize` from `Rc::as_ptr` and
/// compare it on every hit. A raw address identifies an allocation only while
/// that allocation is alive: drop the target, allocate a different element of
/// the same size, and the allocator will hand back the same address — measured
/// here as immediate reuse on the first attempt. The guard then passes and the
/// wrong geometry is served. That is textbook ABA, and it is what reddened
/// main's Windows lane at HEAD, where `symbols_basic`'s `m1` rect was dropped
/// and `locked_all_kinds`' different `m1` rect landed on its address.
///
/// Holding the `Rc` makes the pointer a sound identity by construction: the
/// address cannot be recycled while the entry that names it exists. The cost is
/// bounded and already paid — the whole map is cleared on every generation
/// change, which is every edit, undo and redo.
enum CacheEntry {
    Pure { target: Rc<Element>, geom: PolygonSet },
    HasRefs { target: Rc<Element> },
}

/// The thread-local recompute cache, epoched by `generation`. Entries are
/// cleared whenever `generation` changes (any edit / undo / redo).
struct RecomputeCache {
    generation: u64,
    entries: std::collections::HashMap<(String, u64), CacheEntry>,
}

thread_local! {
    static RECOMPUTE_CACHE: std::cell::RefCell<RecomputeCache> =
        std::cell::RefCell::new(RecomputeCache {
            generation: 0,
            entries: std::collections::HashMap::new(),
        });
}

/// Generation-epoch the recompute cache: if `generation` differs from the
/// cache's current epoch, CLEAR every entry and adopt the new epoch. Called at
/// the paint entry (`render()`) with `model.generation()`. Because the
/// generation is bumped on every mutation / undo / redo, this drops the cache on
/// any edit while preserving it across no-edit repaints.
pub fn set_recompute_cache_generation(generation: u64) {
    RECOMPUTE_CACHE.with(|c| {
        let mut cache = c.borrow_mut();
        if cache.generation != generation {
            cache.entries.clear();
            cache.generation = generation;
        }
    });
}

/// Observable cache state for a `(target_id, precision)` slot, for tests only:
/// `Pure` (geometry cached), `HasRefs` (recorded uncacheable), or absent (no
/// entry). Lets the focused Phase-4c tests assert WHAT was cached, beyond just
/// the eval result.
#[cfg(test)]
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum CacheState { Pure, HasRefs }

/// Test-only: report the cache state for `(target_id, precision)`.
#[cfg(test)]
pub(crate) fn recompute_cache_state_for_test(target_id: &str, precision: f64) -> Option<CacheState> {
    RECOMPUTE_CACHE.with(|c| {
        c.borrow().entries.get(&(target_id.to_string(), precision.to_bits())).map(|e| match e {
            CacheEntry::Pure { .. } => CacheState::Pure,
            CacheEntry::HasRefs { .. } => CacheState::HasRefs,
        })
    })
}

/// Test-only: drop all entries and reset the epoch to 0, so each focused test
/// starts from an empty cache regardless of prior tests on the same thread.
#[cfg(test)]
pub(crate) fn clear_recompute_cache_for_test() {
    RECOMPUTE_CACHE.with(|c| {
        let mut cache = c.borrow_mut();
        cache.entries.clear();
        cache.generation = 0;
    });
}

/// True iff `elem`'s OWNED subtree contains a `Reference` anywhere — the purity
/// test that decides whether a target's geometry may be cached. A cheap walk:
/// recurse Group / Layer children and CompoundShape operands (every
/// containment edge `element_to_polygon_set_with` itself descends), and report
/// a hit on any `Element::Live(LiveVariant::Reference(..))`. A reference reached
/// by-id is NOT part of the owned subtree (it is a `dependencies()` edge), so it
/// is the very thing this detects at its own node, not something it follows.
fn subtree_has_reference(elem: &Rc<Element>) -> bool {
    match elem.as_ref() {
        Element::Live(LiveVariant::Reference(_)) => true,
        Element::Live(LiveVariant::CompoundShape(cs)) => {
            cs.operands.iter().any(subtree_has_reference)
        }
        Element::Live(LiveVariant::Transformed(t)) => subtree_has_reference(&t.child),
        Element::Group(g) => g.children.iter().any(subtree_has_reference),
        Element::Layer(l) => l.children.iter().any(subtree_has_reference),
        // Leaf geometry kinds own no element subtree.
        _ => false,
    }
}

/// Obtain the resolved target's UNTRANSFORMED geometry, via the recompute
/// cache. Caches only pure-geometry targets (no nested reference); ref-containing
/// targets are evaluated fresh every time (recorded as `HasRefs`). The
/// per-reference instance transform is applied by the caller AFTER this returns.
///
/// Correctness gate: on every `Pure` hit, `debug_assert!(cached == fresh)`
/// (mirroring the P4b index==rebuild gate). Combined with the per-paint
/// generation epoch and the `Rc::as_ptr` check, this is the proof the cache
/// never diverges from a fresh eval.
/// One-line shape summary of a ring set, for the divergence message above.
/// Ring and point counts separate "different geometry" from "same shape,
/// different numbers"; the bounding box separates "the same shape somewhere
/// else" from "a different shape". Deliberately not a full dump: a diverging
/// entry can hold thousands of points, and a message nobody reads to the end is
/// the tally mark this replaces.
#[cfg(debug_assertions)]
fn polygon_set_digest(ps: &PolygonSet) -> String {
    if ps.is_empty() {
        return "empty (0 rings)".to_string();
    }
    let (mut min_x, mut min_y) = (f64::INFINITY, f64::INFINITY);
    let (mut max_x, mut max_y) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
    for ring in ps {
        for (x, y) in ring {
            min_x = min_x.min(*x);
            min_y = min_y.min(*y);
            max_x = max_x.max(*x);
            max_y = max_y.max(*y);
        }
    }
    let counts: Vec<String> = ps.iter().map(|r| r.len().to_string()).collect();
    if min_x > max_x {
        return format!("{} ring(s) [{}] with no points", ps.len(), counts.join("+"));
    }
    format!(
        "{} ring(s) [{}] bbox({min_x}, {min_y})-({max_x}, {max_y})",
        ps.len(),
        counts.join("+")
    )
}

fn cached_target_geometry(
    target_id: &str,
    target: &Rc<Element>,
    precision: f64,
    resolver: &dyn ElementResolver,
    visiting: &mut VisitSet,
) -> PolygonSet {
    let key = (target_id.to_string(), precision.to_bits());

    // Fast path: a live entry whose ptr still matches.
    enum Hit { Reuse(PolygonSet), FreshUncached, Miss }
    let hit = RECOMPUTE_CACHE.with(|c| {
        let cache = c.borrow();
        match cache.entries.get(&key) {
            Some(CacheEntry::Pure { target: t, geom }) if Rc::ptr_eq(t, target) => {
                Hit::Reuse(geom.clone())
            }
            Some(CacheEntry::HasRefs { target: t }) if Rc::ptr_eq(t, target) => Hit::FreshUncached,
            _ => Hit::Miss,
        }
    });

    match hit {
        Hit::Reuse(geom) => {
            // GATE: the cached geometry must equal a fresh eval. Mirrors the
            // P4b model.rs index==rebuild debug-assert.
            //
            // THE MESSAGE NAMES THE COLLISION. This assertion fired on three
            // recorded occasions saying only that it had fired -- no id, no
            // key, no geometry -- so every sighting was a tally mark and the
            // defect was carried as "a flake" for two weeks. A guard that
            // cannot describe what it caught costs more than it saves.
            #[cfg(debug_assertions)]
            {
                let mut fresh_visit = VisitSet::new();
                let fresh = element_to_polygon_set_with(
                    target, precision, resolver, &mut fresh_visit);
                assert!(
                    geom == fresh,
                    "reference geometry recompute cache diverged from fresh eval\n  \
                     target_id = {target_id:?}\n  precision = {precision}\n  \
                     generation = {}\n  entries = {} in this thread's cache\n  \
                     cached = {}\n  fresh  = {}\n\
                     The entry's `target` Rc is the SAME allocation as the one \
                     being evaluated, so both answers claim the same element and \
                     one of them is wrong. This is a real divergence, not the \
                     address-reuse (ABA) hazard the entry's owned Rc closes.",
                    RECOMPUTE_CACHE.with(|c| c.borrow().generation),
                    RECOMPUTE_CACHE.with(|c| c.borrow().entries.len()),
                    polygon_set_digest(&geom),
                    polygon_set_digest(&fresh),
                );
            }
            geom
        }
        Hit::FreshUncached => {
            // Target contains nested references — never cache its geometry.
            element_to_polygon_set_with(target, precision, resolver, visiting)
        }
        Hit::Miss => {
            // Cache miss or stale ptr: evaluate fresh, then record by purity.
            let fresh = element_to_polygon_set_with(target, precision, resolver, visiting);
            let entry = if subtree_has_reference(target) {
                CacheEntry::HasRefs { target: Rc::clone(target) }
            } else {
                CacheEntry::Pure { target: Rc::clone(target), geom: fresh.clone() }
            };
            RECOMPUTE_CACHE.with(|c| { c.borrow_mut().entries.insert(key, entry); });
            fresh
        }
    }
}

// ---------------------------------------------------------------------------
// Trait
// ---------------------------------------------------------------------------

/// Shared behavior of every LiveKind's inner struct. Implemented by
/// each concrete kind (e.g. `CompoundShape`) and also by `LiveVariant`
/// via delegation, so consumers holding a `LiveVariant` can invoke
/// these methods without an inner match.
pub trait LiveElement {
    /// Stable tag used in serialized form and in UI code to identify
    /// the live kind (e.g. `"compound_shape"`).
    fn kind(&self) -> &'static str;

    /// Version of the params schema for this kind. Incremented when a
    /// kind's serialized shape changes in a backwards-incompatible way.
    fn kind_schema_version(&self) -> u32;

    fn common(&self) -> &CommonProps;
    fn common_mut(&mut self) -> &mut CommonProps;
    fn fill(&self) -> Option<&Fill>;
    fn stroke(&self) -> Option<&Stroke>;

    /// Element-valued inputs. Per-feature conventions dictate the
    /// index ordering (compound shape: operands in z-order; blend:
    /// `[a, b, spine?]`; drop shadow: `[source]`).
    fn children(&self) -> &[Rc<Element>];
    /// Mutable access to element-valued inputs, or `None` for kinds with no
    /// owned children (e.g. a reference, whose input is a `dependencies()`
    /// edge, not an operand).
    fn children_mut(&mut self) -> Option<&mut Vec<Rc<Element>>>;

    /// Stable-id inputs reached by reference rather than containment, in
    /// deterministic order. Default empty: containment kinds (e.g.
    /// CompoundShape) own their inputs and expose them via `children()`. The
    /// reference-graph index reads this; it is the only by-id edge source.
    fn dependencies(&self) -> Vec<ElementRef> {
        Vec::new()
    }

    /// Stroke-inclusive bounding box of the evaluated output.
    fn bounds(&self) -> Bounds;

    /// Mark the kind's internal cache dirty. Default: no-op. Kinds
    /// that introduce a cache override this.
    fn invalidate(&mut self) {}

    /// Flatten to one-or-more static elements. The evaluated geometry
    /// becomes concrete Path / Polygon elements that no longer depend
    /// on the source tree. See BOOLEAN.md § Expand and Release
    /// semantics. `precision` governs any Bézier refit.
    fn expand(&self, precision: f64) -> Vec<Rc<Element>>;

    /// Restore the source elements as independent children. Each
    /// returned element retains its original paint; the LiveElement
    /// wrapper's own paint is discarded.
    fn release(&self) -> Vec<Rc<Element>>;
}

// ---------------------------------------------------------------------------
// CompoundShape — first LiveKind
// ---------------------------------------------------------------------------

/// Which boolean operation a compound shape evaluates to. Only the
/// four Shape Mode operations can be compound; the destructive-only
/// path operations never produce compound shapes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompoundOperation {
    Union,
    SubtractFront,
    Intersection,
    Exclude,
}

/// A live, non-destructive boolean element: stores the operation and
/// its operand tree; evaluates to a polygon set on demand.
///
/// See `transcripts/BOOLEAN.md` § Compound shape data model.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CompoundShape {
    pub operation: CompoundOperation,
    pub operands: Vec<Rc<Element>>,
    pub fill: Option<Fill>,
    pub stroke: Option<Stroke>,
    pub common: CommonProps,
}

impl CompoundShape {
    /// Evaluate the compound shape: flatten every operand into a
    /// polygon set, then apply the boolean operation across them.
    ///
    /// Pure function — no cache today. A cache lives in a future
    /// phase once render performance demands it.
    ///
    /// Convenience wrapper that resolves no references (a compound's operands
    /// are owned, not referenced); see `evaluate_with` for the resolver-aware
    /// form used when an operand subtree may contain by-id references.
    pub fn evaluate(&self, precision: f64) -> PolygonSet {
        let mut visiting = VisitSet::new();
        self.evaluate_with(precision, &NullResolver, &mut visiting)
    }

    /// Resolver-aware evaluation: flattens each operand where the compound
    /// sees it, through the operand's own transform (threading the resolver +
    /// cycle-guard set so a referenced operand resolves through `resolver`),
    /// then applies the boolean operation.
    pub fn evaluate_with(
        &self,
        precision: f64,
        resolver: &dyn ElementResolver,
        visiting: &mut VisitSet,
    ) -> PolygonSet {
        let operands: Vec<PolygonSet> = self.operands.iter()
            .map(|e| element_to_placed_polygon_set_with(e, precision, resolver, visiting))
            .collect();
        apply_operation(self.operation, &operands)
    }
}

impl LiveElement for CompoundShape {
    fn kind(&self) -> &'static str { "compound_shape" }
    fn kind_schema_version(&self) -> u32 { COMPOUND_SCHEMA }
    fn common(&self) -> &CommonProps { &self.common }
    fn common_mut(&mut self) -> &mut CommonProps { &mut self.common }
    fn fill(&self) -> Option<&Fill> { self.fill.as_ref() }
    fn stroke(&self) -> Option<&Stroke> { self.stroke.as_ref() }
    fn children(&self) -> &[Rc<Element>] { &self.operands }
    fn children_mut(&mut self) -> Option<&mut Vec<Rc<Element>>> { Some(&mut self.operands) }

    fn bounds(&self) -> Bounds {
        bounds_of_polygon_set(&self.evaluate(DEFAULT_PRECISION))
    }

    /// Expand a compound shape to one `Polygon` element per ring of
    /// the evaluated geometry. Each produced element inherits the
    /// compound shape's own fill / stroke and every `common` field the
    /// PRESERVATION LAW makes it keep; the operand tree is dropped.
    /// Phase 2's polygon output is already a set of closed rings, so no
    /// Bézier refit is performed; refitting via `algorithms::fit_curve`
    /// lands in a later pass.
    ///
    /// IDENTITY is the exception, and the arrow is counted off the ring
    /// count (T5, transcripts/EDIT_SEMANTICS_FREEZE.md §3.6's "Compound
    /// Shape EXPAND" row):
    ///
    ///   one ring    -> 1 -> 1. The identity is preservable, so it is
    ///                  preserved. Killing it would be as much a guess as
    ///                  carrying one that is not — the branch `path_erase_
    ///                  at_rect` and the DIVIDE arm already take.
    ///   two or more -> 1 -> N. The identity DIES (the cardinality law).
    ///                  This function is pure and has no document, so it
    ///                  cannot mint the replacements: it clears `id` and
    ///                  the effect that owns the document — `Controller::
    ///                  expand_compound_shape_minting` — mints a fresh id
    ///                  per fragment against an avoid-set, all-or-nothing.
    ///
    /// It used to hand EVERY ring `self.common.clone()`, id included, so an
    /// expansion of a two-ring compound put two live elements wearing one id
    /// into the caller's hands. That breaks REFERENCE_GRAPH.md §2.5's
    /// uniqueness invariant and is strictly worse than a loud break: a
    /// reference to that id silently REBINDS to whichever element the index
    /// walk reaches first (§3.7).
    ///
    /// Everything else — appearance, `transform`, `mask`, `visibility`,
    /// `tool_origin` AND `name` — copies to every fragment (§3.2).
    fn expand(&self, precision: f64) -> Vec<Rc<Element>> {
        let rings: Vec<_> = self
            .evaluate(precision)
            .into_iter()
            .filter(|ring| ring.len() >= 3)
            .collect();
        let identity_dies = rings.len() > 1;
        rings
            .into_iter()
            .map(|ring| {
                let mut common = self.common.clone();
                if identity_dies {
                    common.id = None;
                }
                Rc::new(Element::Polygon(super::element::PolygonElem {
                    points: ring,
                    fill: self.fill.clone(),
                    stroke: self.stroke.clone(),
                    common,
                    fill_gradient: None,
                    stroke_gradient: None,
                }))
            })
            .collect()
    }

    /// Each operand where the compound showed it: the compound's own transform
    /// composes onto the operand's (EDIT_SEMANTICS_FREEZE.md §3.4, COMPOSE).
    fn release(&self) -> Vec<Rc<Element>> {
        let Some(w) = self.common.transform else { return self.operands.clone() };
        self.operands
            .iter()
            .map(|op| {
                let mut e = (**op).clone();
                let t = e.common().transform.map_or(w, |t| w.multiply(&t));
                e.common_mut().transform = Some(t);
                Rc::new(e)
            })
            .collect()
    }
}

// ---------------------------------------------------------------------------
// ReferenceElem — by-id reference to another element (REFERENCE_GRAPH.md §1.1)
// ---------------------------------------------------------------------------

/// A live element that evaluates to another element's geometry, resolved by
/// stable id at evaluate time — the "instance of" primitive (mirrored eyes,
/// connector-follows-block). Its target is named by id, not embedded, so it
/// is a `dependencies()` edge rather than a `children()` operand.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ReferenceElem {
    /// Stable id of the referenced element.
    pub target: ElementRef,
    /// Optional instance transform applied to the resolved geometry. Declared
    /// now (Fork F2) but always `None` until Phase 3 wires it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transform: Option<crate::geometry::element::Transform>,
    /// Own paint; `None` inherits the resolved target's paint (Fork F3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<Fill>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stroke: Option<Stroke>,
    pub common: CommonProps,
}

impl ReferenceElem {
    /// Construct a reference to `target` with no overrides.
    pub fn new(target: ElementRef, common: CommonProps) -> Self {
        Self {
            target,
            transform: None,
            fill: None,
            stroke: None,
            common,
        }
    }

    /// What the copy draws: its original, standing in the copy's own frame.
    /// Every reader of a live copy reads this in its place, so a copy is
    /// drawn, measured, hit and printed as the original itself is (SYMBOLS.md
    /// §3). The copy's own `common` is the caller's, as for any element.
    ///
    /// The original keeps everything about how it looks, its own transform
    /// too (the instance transform goes over it), under the copy's own paint
    /// where the copy sets one. It is neither locked nor hidden here: those
    /// are about its own place on the page. `None` when there is no such
    /// original. Read it through [`Within`], or one that draws itself never
    /// ends.
    pub fn drawn(&self, resolver: &dyn ElementResolver) -> Option<Rc<Element>> {
        use crate::geometry::element::Visibility;
        let mut original = resolver.resolve(&self.target)?;
        if self.fill.is_some() || self.stroke.is_some() {
            original = Rc::new(self.painted(&original));
        }
        if self.transform.is_some() || original.locked() || original.visibility() != Visibility::Preview {
            let own = Rc::make_mut(&mut original).common_mut();
            (own.locked, own.visibility) = (false, Visibility::Preview);
            own.transform = match (self.transform, own.transform) {
                (Some(over), Some(own)) => Some(over.multiply(&own)),
                (over, own) => over.or(own),
            };
        }
        Some(original)
    }

    /// `elem` in the copy's own paint, down to every shape in it: a group's
    /// members, and what a scale of its own stands over.
    fn painted(&self, elem: &Element) -> Element {
        use crate::geometry::element::{map_paintable, with_fill, with_fill_gradient, with_stroke, with_stroke_gradient};
        map_paintable(elem, &|leaf| {
            if let Element::Live(LiveVariant::Transformed(t)) = leaf {
                return Element::Live(LiveVariant::Transformed(TransformedElem { child: Rc::new(self.painted(&t.child)), ..t.clone() }));
            }
            let mut leaf = leaf.clone();
            if self.fill.is_some() {
                leaf = with_fill(&with_fill_gradient(&leaf, None), self.fill);
            }
            if self.stroke.is_some() {
                leaf = with_stroke(&with_stroke_gradient(&leaf, None), self.stroke);
            }
            leaf
        })
    }

    /// What Detach leaves in the copy's place (SYMBOLS.md §7): what the copy
    /// draws, wearing what the copy wore, so that nothing on the page moves.
    /// The original wears it itself, or, where it cannot, a group round it does:
    /// two modes are two blendings, a faded copy shuts its original's mode off
    /// from the page, and the copy's mask stands where the copy
    /// does and not where its original is turned to. `None` when there is no
    /// original. The ids are the caller's to clear.
    pub fn detached(&self, resolver: &dyn ElementResolver) -> Option<Element> {
        use crate::geometry::element::{BlendMode, GroupElem};
        let mut plain = (*self.drawn(resolver)?).clone();
        let (worn, own) = (&self.common, plain.common_mut());
        let blends = own.mode != BlendMode::Normal;
        if blends && (worn.mode != BlendMode::Normal || worn.opacity < 1.0)
            || worn.mask.is_some() && (blends || own.mask.is_some() || own.transform.is_some())
        {
            return Some(Element::Group(GroupElem {
                children: vec![Rc::new(plain)],
                common: worn.clone(),
                isolated_blending: false,
                knockout_group: false,
            }));
        }
        own.opacity *= worn.opacity;
        (own.locked, own.visibility) = (worn.locked, worn.visibility);
        if worn.mode != BlendMode::Normal { own.mode = worn.mode; }
        if worn.mask.is_some() { own.mask = worn.mask.clone(); }
        if worn.name.is_some() { own.name = worn.name.clone(); }
        if let Some(placed) = worn.transform {
            own.transform = Some(own.transform.map_or(placed, |own| placed.multiply(&own)));
        }
        Some(plain)
    }

    /// Resolver-aware evaluation: resolve the target and return its geometry.
    /// A cycle (target already being visited) or a dangling reference
    /// (unresolved) yields an empty set — never a panic (REFERENCE_GRAPH.md §3).
    pub fn evaluate_with(
        &self,
        precision: f64,
        resolver: &dyn ElementResolver,
        visiting: &mut VisitSet,
    ) -> PolygonSet {
        if visiting.contains(&self.target) {
            return PolygonSet::new(); // cycle: break at the re-entry edge
        }
        match resolver.resolve(&self.target) {
            Some(target) => {
                visiting.insert(self.target.clone());
                // Phase 4c: obtain the resolved target's UNTRANSFORMED geometry
                // through the recompute cache (shared across all references to
                // this target; cached only for pure-geometry targets). The
                // per-reference instance transform is applied AFTER, below.
                let mut ps = cached_target_geometry(
                    &self.target.0, &target, precision, resolver, visiting);
                visiting.remove(&self.target);
                // The original stands as it stands where it is drawn.
                if let Some(own) = target.common().transform {
                    ps = map_polygon_set(ps, &own);
                }
                // Symbols P4 (SYMBOLS.md §4 / Fork F2): the instance `transform`
                // field (distinct from common.transform, which renders as the
                // CTM) is applied to the resolved geometry here, so an instance
                // can be mirrored/scaled relative to its master. This single
                // seam covers every consumer of the resolved set — both render
                // sites, polygon-set, and compound-operand use. None ⇒ return
                // the geometry unchanged (no transform, no double-apply).
                match self.transform {
                    Some(t) => ps.into_iter()
                        .map(|ring| ring.into_iter()
                            .map(|(x, y)| t.apply_point(x, y))
                            .collect())
                        .collect(),
                    None => ps,
                }
            }
            None => PolygonSet::new(), // dangling: target not found
        }
    }
}

impl LiveElement for ReferenceElem {
    fn kind(&self) -> &'static str { "reference" }
    fn kind_schema_version(&self) -> u32 { 1 }
    fn common(&self) -> &CommonProps { &self.common }
    fn common_mut(&mut self) -> &mut CommonProps { &mut self.common }
    fn fill(&self) -> Option<&Fill> { self.fill.as_ref() }
    fn stroke(&self) -> Option<&Stroke> { self.stroke.as_ref() }
    fn children(&self) -> &[Rc<Element>] { &[] }
    fn children_mut(&mut self) -> Option<&mut Vec<Rc<Element>>> { None }
    fn dependencies(&self) -> Vec<ElementRef> { vec![self.target.clone()] }

    /// Resolver-free bounds are degenerate for a reference (its geometry lives
    /// elsewhere); the resolver-aware bounds lands with the render wiring (1b).
    fn bounds(&self) -> Bounds { (0.0, 0.0, 0.0, 0.0) }

    /// A reference owns no source to expand or release; both are no-ops until
    /// the resolver-aware expand path lands.
    fn expand(&self, _precision: f64) -> Vec<Rc<Element>> { Vec::new() }
    fn release(&self) -> Vec<Rc<Element>> { Vec::new() }
}

// ---------------------------------------------------------------------------
// RecordedElem — history-based (recorded) LiveKind (RECORDED_ELEMENTS.md)
// ---------------------------------------------------------------------------

/// A recorded (history-based) live element (RECORDED_ELEMENTS.md): a normalized,
/// input-addressed op-segment captured from the journal, replayed against the
/// *current* inputs to produce derived geometry. Edit a source input and the
/// derivative re-derives live. Output ids are derived deterministically from
/// (this element's own id + a position-in-trace counter), never minted, so
/// replay keeps stable output identity (OP_LOG.md §7 / RECORDED_ELEMENTS.md §5).
///
/// The recipe draws from a replay-safe subset of the op vocabulary (input-
/// addressed, side-effect-free). 3b-A.1 supports `copy` (clone inputs at an
/// offset, producing the output) and `translate` (move named working elements);
/// further verbs (reflect/transform) extend the same replay.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RecordedElem {
    /// The normalized, input-addressed recipe ops, replayed verbatim in order.
    pub ops: Vec<PrimitiveOp>,
    /// Source element ids the recipe rebinds against (by stable `common.id`).
    pub inputs: Vec<ElementRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<Fill>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stroke: Option<Stroke>,
    pub common: CommonProps,
}

impl RecordedElem {
    pub fn new(ops: Vec<PrimitiveOp>, inputs: Vec<ElementRef>, common: CommonProps) -> Self {
        Self { ops, inputs, fill: None, stroke: None, common }
    }

    /// Replay the recipe against the resolved inputs and return the derived
    /// output geometry. A dangling input or a cycle (an input already being
    /// visited) yields an empty set — never a panic (REFERENCE_GRAPH.md §3).
    /// Replay is a pure, deterministic function of the inputs (OP_LOG.md §7).
    pub fn evaluate_with(
        &self,
        precision: f64,
        resolver: &dyn ElementResolver,
        visiting: &mut VisitSet,
    ) -> PolygonSet {
        // Resolve inputs into a working set keyed by stable id. A cycle breaks
        // to empty at the re-entry edge; a dangling input yields empty.
        let mut working: std::collections::HashMap<String, Element> =
            std::collections::HashMap::new();
        for input in &self.inputs {
            if visiting.contains(input) {
                return PolygonSet::new();
            }
            match resolver.resolve(input) {
                Some(el) => {
                    working.insert(input.0.clone(), (*el).clone());
                }
                None => return PolygonSet::new(),
            }
        }
        // Replay. Derived (produced) elements are keyed by a capture-stable
        // production-index handle `$n`, so the recipe is independent of this
        // element's own id (the recipe is portable across re-id). When a
        // recorded element later EXPANDS to concrete elements, those carry ids
        // derived from (own_id + n) — RECORDED_ELEMENTS.md §5; geometry replay
        // here needs only the internal handle.
        let mut output_ids: Vec<String> = Vec::new();
        let mut counter: usize = 0;
        let str_ids = |v: Option<&serde_json::Value>| -> Vec<String> {
            v.and_then(|x| x.as_array())
                .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
                .unwrap_or_default()
        };
        let num = |p: &serde_json::Value, k: &str| p.get(k).and_then(|v| v.as_f64()).unwrap_or(0.0);
        for op in &self.ops {
            match op.op.as_str() {
                "copy" => {
                    let (dx, dy) = (num(&op.params, "dx"), num(&op.params, "dy"));
                    for src in str_ids(op.params.get("from")) {
                        if let Some(el) = working.get(&src) {
                            let derived_id = format!("${counter}");
                            counter += 1;
                            let copy = translate_element(el, dx, dy);
                            working.insert(derived_id.clone(), copy);
                            output_ids.push(derived_id);
                        }
                    }
                }
                "translate" => {
                    let (dx, dy) = (num(&op.params, "dx"), num(&op.params, "dy"));
                    for id in str_ids(op.params.get("ids")) {
                        if let Some(el) = working.get(&id) {
                            let moved = translate_element(el, dx, dy);
                            working.insert(id, moved);
                        }
                    }
                }
                _ => {} // outside the replay-safe subset: skip
            }
        }
        // Output = the UNION of the derived elements' regions, each where it is
        // seen (row 349, row 346's sibling; row 512). Concatenating their rings, as this did, cancelled
        // any overlap between two outputs under the bare even-odd reading, so
        // the live element drew a hole its expanded elements do not have.
        // The fold starts from the first output's own set, so one output is
        // exactly its rings, as before.
        let mut sets = output_ids
            .iter()
            .filter_map(|id| working.get(id))
            .map(|el| element_to_placed_polygon_set(el, precision));
        let Some(first) = sets.next() else { return PolygonSet::new() };
        sets.fold(first, |acc, s| boolean::boolean_union(&acc, &s))
    }
}

impl LiveElement for RecordedElem {
    fn kind(&self) -> &'static str { "recorded" }
    fn kind_schema_version(&self) -> u32 { 1 }
    fn common(&self) -> &CommonProps { &self.common }
    fn common_mut(&mut self) -> &mut CommonProps { &mut self.common }
    fn fill(&self) -> Option<&Fill> { self.fill.as_ref() }
    fn stroke(&self) -> Option<&Stroke> { self.stroke.as_ref() }
    /// A recorded element owns no children — its inputs are by-id edges (see
    /// `dependencies`), like a reference.
    fn children(&self) -> &[Rc<Element>] { &[] }
    fn children_mut(&mut self) -> Option<&mut Vec<Rc<Element>>> { None }
    fn dependencies(&self) -> Vec<ElementRef> { self.inputs.clone() }
    /// Resolver-free bounds are degenerate (geometry is replayed from inputs);
    /// resolver-aware bounds land with the render wiring, like ReferenceElem.
    fn bounds(&self) -> Bounds { (0.0, 0.0, 0.0, 0.0) }
    /// Expand/release are no-ops until the resolver-aware expand path lands
    /// (mirrors ReferenceElem — a recorded element owns no static source tree).
    fn expand(&self, _precision: f64) -> Vec<Rc<Element>> { Vec::new() }
    fn release(&self) -> Vec<Rc<Element>> { Vec::new() }
}

/// A `Generated` live element: a parametric concept instance. It stores the
/// concept pack id and the parameter values; its geometry is produced by
/// evaluating the concept's generator expression with the parameters bound under
/// `param` (CONCEPTS.md §6). Unlike `Recorded`/`Reference` it has no by-id inputs
/// — a generator is self-contained — so it needs only the concept registry, not
/// element resolution.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct GeneratedElem {
    /// The concept pack this instance is generated from.
    pub concept_id: String,
    /// Parameter values, bound under `param` when the generator runs.
    pub params: serde_json::Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<Fill>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stroke: Option<Stroke>,
    pub common: CommonProps,
}

impl GeneratedElem {
    pub fn new(concept_id: String, params: serde_json::Value, common: CommonProps) -> Self {
        Self { concept_id, params, fill: None, stroke: None, common }
    }

    /// Resolve the concept via the registry, evaluate its generator with `params`
    /// bound under `param`, and turn the resulting list of [x,y] points into a
    /// ring. An unknown concept, or a generator that does not produce a point
    /// list, yields an empty set — never a panic. Pure and deterministic.
    pub fn evaluate_with(
        &self,
        _precision: f64,
        resolver: &dyn ElementResolver,
        _visiting: &mut VisitSet,
    ) -> PolygonSet {
        let def = match resolver.resolve_concept(&self.concept_id) {
            Some(d) => d,
            None => return PolygonSet::new(),
        };
        let ctx = serde_json::json!({ "param": self.params.clone() });
        let items = match crate::interpreter::expr::eval(&def.generator, &ctx) {
            crate::interpreter::expr_types::Value::List(items) => items,
            _ => return PolygonSet::new(),
        };
        let ring: Vec<(f64, f64)> = items
            .iter()
            .filter_map(|p| {
                let a = p.as_array()?;
                if a.len() != 2 {
                    return None;
                }
                Some((a[0].as_f64()?, a[1].as_f64()?))
            })
            .collect();
        if ring.len() < 2 {
            PolygonSet::new()
        } else {
            vec![ring]
        }
    }
}

impl LiveElement for GeneratedElem {
    fn kind(&self) -> &'static str { "generated" }
    fn kind_schema_version(&self) -> u32 { 1 }
    fn common(&self) -> &CommonProps { &self.common }
    fn common_mut(&mut self) -> &mut CommonProps { &mut self.common }
    fn fill(&self) -> Option<&Fill> { self.fill.as_ref() }
    fn stroke(&self) -> Option<&Stroke> { self.stroke.as_ref() }
    /// A generated element owns no children and has no by-id dependencies — it is
    /// self-contained (its inputs are the concept id + parameters).
    fn children(&self) -> &[Rc<Element>] { &[] }
    fn children_mut(&mut self) -> Option<&mut Vec<Rc<Element>>> { None }
    fn dependencies(&self) -> Vec<ElementRef> { Vec::new() }
    /// Resolver-free bounds are degenerate (geometry comes from the generator);
    /// resolver-aware bounds land with the render wiring, like ReferenceElem.
    fn bounds(&self) -> Bounds { (0.0, 0.0, 0.0, 0.0) }
    /// Expand/release are no-ops until the resolver-aware expand path lands
    /// (mirrors ReferenceElem / RecordedElem — no static source tree).
    fn expand(&self, _precision: f64) -> Vec<Rc<Element>> { Vec::new() }
    fn release(&self) -> Vec<Rc<Element>> { Vec::new() }
}

/// Normalize a captured journal op-segment into a recorded recipe
/// (RECORDED_ELEMENTS.md §1/§4): rewrite the captured ops into the input-addressed
/// `copy`/`translate` form `evaluate_with` consumes, tracking the working set as
/// recipe refs.
///
/// Two captured shapes are accepted:
///
/// **The id-primary family (OP_LOG.md §5 Fork 4 — the 3c-1 form, NO selection
/// dependency).** When the segment is already id-primary, this is a PASS-THROUGH:
/// every operand id is read DIRECTLY from the op's OWN PARAMS, never from a select
/// op's selection-resolved `targets`, so the recipe is independent of any
/// document selection.
///   - `select_by_ids{ids}` establishes the working set from its `ids` PARAM; it
///     is NOT emitted (id-addressing replaces selection).
///   - `copy_by_ids{from, dx, dy}` emits `copy{from, dx, dy}` (source = its `from`
///     PARAM) and rebinds the working set to the produced `$n` handles.
///   - `move_by_ids{ids, dx, dy}` emits `translate{ids, dx, dy}` on the working
///     set (which, after a copy, is the produced `$n` handles — so a "copy then
///     move the copy" demonstration replays without ever naming the id-less copy).
///
/// **The legacy selection-relative family (OP_LOG.md §7 — kept verbatim).** A
/// `select_rect`/`select` op establishes the working set from its resolved
/// `targets`; `copy_selection`→`copy`, `move_selection`→`translate`. This bridge
/// stays for the selection-relative corpus; the id-primary path above does NOT
/// route through it.
///
/// Ops outside the replay-safe subset are dropped. The recipe's non-`$` refs are
/// the **inputs** — the elements it rebinds by stable id (the deterministic MVP
/// rule; no AI fitter). Returns `(recipe, input_ids)`; the caller wraps them in a
/// `RecordedElem`.
pub fn capture_recipe(segment: &[PrimitiveOp]) -> (Vec<PrimitiveOp>, Vec<String>) {
    let num = |p: &serde_json::Value, k: &str| p.get(k).and_then(|v| v.as_f64()).unwrap_or(0.0);
    let str_ids = |p: &serde_json::Value, k: &str| -> Vec<String> {
        p.get(k)
            .and_then(|v| v.as_array())
            .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
            .unwrap_or_default()
    };
    let mut working: Vec<String> = Vec::new();
    let mut recipe: Vec<PrimitiveOp> = Vec::new();
    let mut counter = 0usize;
    for op in segment {
        match op.op.as_str() {
            // ── id-primary family: operands from PARAMS (no selection dep) ──
            "select_by_ids" => {
                working = str_ids(&op.params, "ids");
            }
            "copy_by_ids" => {
                let (dx, dy) = (num(&op.params, "dx"), num(&op.params, "dy"));
                let from = str_ids(&op.params, "from");
                recipe.push(PrimitiveOp {
                    op: "copy".into(),
                    params: serde_json::json!({ "from": from, "dx": dx, "dy": dy }),
                    targets: Vec::new(),
                });
                let mut produced = Vec::new();
                for _ in &from {
                    produced.push(format!("${counter}"));
                    counter += 1;
                }
                working = produced;
            }
            "move_by_ids" => {
                let (dx, dy) = (num(&op.params, "dx"), num(&op.params, "dy"));
                // The working set is the produced `$n` handles after a copy, or the
                // op's own `ids` PARAM when it stands alone (a bare id-primary move).
                if working.is_empty() {
                    working = str_ids(&op.params, "ids");
                }
                recipe.push(PrimitiveOp {
                    op: "translate".into(),
                    params: serde_json::json!({ "ids": working, "dx": dx, "dy": dy }),
                    targets: Vec::new(),
                });
            }
            // ── legacy selection-relative family (kept verbatim) ──
            "select_rect" | "select" => {
                working = op.targets.clone();
            }
            "copy_selection" => {
                let (dx, dy) = (num(&op.params, "dx"), num(&op.params, "dy"));
                recipe.push(PrimitiveOp {
                    op: "copy".into(),
                    params: serde_json::json!({ "from": working, "dx": dx, "dy": dy }),
                    targets: Vec::new(),
                });
                let mut produced = Vec::new();
                for _ in &working {
                    produced.push(format!("${counter}"));
                    counter += 1;
                }
                working = produced;
            }
            "move_selection" => {
                let (dx, dy) = (num(&op.params, "dx"), num(&op.params, "dy"));
                recipe.push(PrimitiveOp {
                    op: "translate".into(),
                    params: serde_json::json!({ "ids": working, "dx": dx, "dy": dy }),
                    targets: Vec::new(),
                });
            }
            _ => {}
        }
    }
    // Inputs = the distinct non-`$` refs the recipe rebinds, in first-seen order.
    let mut inputs: Vec<String> = Vec::new();
    for op in &recipe {
        for key in ["from", "ids"] {
            if let Some(arr) = op.params.get(key).and_then(|v| v.as_array()) {
                for r in arr.iter().filter_map(|v| v.as_str()) {
                    if !r.starts_with('$') && !inputs.iter().any(|x| x == r) {
                        inputs.push(r.to_string());
                    }
                }
            }
        }
    }
    (recipe, inputs)
}

// ---------------------------------------------------------------------------
// Transformed — a live transform OPERATION over one child
// ---------------------------------------------------------------------------

/// A `Transformed` live element: one child drawn under an affine `matrix`,
/// with the operation's own Scale Strokes choice (council 2026-10-16, ruling
/// 4: *"the transform remains in the element tree, and the rectangle stays a
/// rectangle"*). The child is never rewritten, so nothing is destroyed and an
/// unwrap returns it exactly.
///
/// ⚖️ THE TWO CASES ARE TWO DRAWINGS, NOT TWO WIDTHS:
/// * `scale_strokes == true` draws the child UNDER the matrix, so its stroke
///   is scaled with everything else — "identical to converting the stroke to
///   outlines, then scaling".
/// * `scale_strokes == false` maps the child's GEOMETRY through the matrix and
///   draws the stroke at its own width over the mapped geometry — "the stroke
///   should stay 1pt", on every edge, under ANY matrix (a stored transform
///   with a divided width is right only for a uniform scale).
///
/// Wrappers stack: a wrapper's child may itself be a wrapper, and each applies
/// its own choice to what is inside it, which is how the stack order decides
/// the case. The renderer half lives in `painter::element_render`.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TransformedElem {
    /// The element the operation applies to.
    pub child: Rc<Element>,
    /// The operation's matrix, applied in the wrapper's own coordinates (a
    /// wrapper's `common.transform`, if any, applies outside it).
    pub matrix: Transform,
    /// The operation's Scale Strokes choice; see the type docs.
    pub scale_strokes: bool,
    pub common: CommonProps,
}

impl TransformedElem {
    pub fn new(child: Rc<Element>, matrix: Transform, scale_strokes: bool) -> Self {
        Self { child, matrix, scale_strokes, common: CommonProps::default() }
    }

    /// The operation's whole matrix over the child's LOCAL geometry: the
    /// child's own transform first, then the wrapper's `matrix`.
    pub fn child_to_wrapper(&self) -> Transform {
        match self.child.transform() {
            Some(t) => self.matrix.multiply(t),
            None => self.matrix,
        }
    }

    /// RELEASE TRANSFORM: the child alone, with the operation composed in so
    /// the picture is unchanged (EDIT_SEMANTICS_FREEZE §3.4: an unwrap
    /// composes the container into the child where composition is exact).
    ///
    /// * Scale Strokes ON composes the matrix into the child's transform: a
    ///   stored transform draws the stroke scaled, which is what ON drew.
    /// * OFF bakes the matrix into the child's coordinates with the width kept
    ///   ([`crate::geometry::transformed::map_element_geometry`]): a rect stays a
    ///   rect under an axis-aligned scale, and becomes a path only when the
    ///   matrix rotates or shears it.
    /// * The wrapper's own transform composes on top (it was outside), and the
    ///   child wears its looks ([`crate::geometry::transformed::wearing`]). Its
    ///   id and name END with it; the child keeps its own.
    /// * OFF over a live copy, a recorded or a generated shape is not ended:
    ///   the child has no coordinates to hold it, so the wrapper stays.
    pub fn released(&self) -> Element {
        use crate::geometry::transformed::{keeps_its_operation, map_element_geometry, place_under, wearing};
        if !self.scale_strokes && keeps_its_operation(&self.child) {
            return Element::Live(LiveVariant::Transformed(self.clone()));
        }
        let out = if self.scale_strokes {
            let mut c = (*self.child).clone();
            place_under(c.common_mut(), &self.matrix);
            c
        } else {
            map_element_geometry(&self.child, &self.matrix)
        };
        wearing(&self.common, out)
    }

    /// The child's region, mapped into the wrapper's coordinates. Geometry
    /// only: Scale Strokes is a property of how the stroke is DRAWN, and a
    /// region has no stroke.
    pub fn evaluate_with(
        &self,
        precision: f64,
        resolver: &dyn ElementResolver,
        visiting: &mut VisitSet,
    ) -> PolygonSet {
        let local = element_to_polygon_set_with(&self.child, precision, resolver, visiting);
        crate::geometry::path_ops::transform_polygon_set(&local, &self.child_to_wrapper())
    }
}

impl LiveElement for TransformedElem {
    fn kind(&self) -> &'static str { "transformed" }
    fn kind_schema_version(&self) -> u32 { 1 }
    fn common(&self) -> &CommonProps { &self.common }
    fn common_mut(&mut self) -> &mut CommonProps { &mut self.common }
    /// The paint is the child's: the wrapper is an operation, not a shape, so
    /// it REPORTS the child's paint (and `with_fill`/`with_stroke` write it
    /// there). JasSwift's `LiveVariant.fill`/`.stroke` answer the same.
    fn fill(&self) -> Option<&Fill> { self.child.fill() }
    fn stroke(&self) -> Option<&Stroke> { self.child.stroke() }
    fn children(&self) -> &[Rc<Element>] { std::slice::from_ref(&self.child) }
    /// ⚠️ NOT YET EDITABLE THROUGH: editing a child through the wrapper is its
    /// own slice (route 4, slice 3), with its own arms in both ports.
    fn children_mut(&mut self) -> Option<&mut Vec<Rc<Element>>> { None }
    /// The child's bounds, boxed through its own transform and then the matrix.
    fn bounds(&self) -> Bounds {
        crate::geometry::element::aabb_through(self.child.bounds(), &self.child_to_wrapper())
    }
    /// Expanding a wrapper is the child with the matrix written into its own
    /// transform: the Scale Strokes choice is the renderer's, so an expand that
    /// must preserve the drawn stroke under OFF needs a mapped-geometry child,
    /// which no slice has built yet. Empty, like the other kinds, until then.
    fn expand(&self, _precision: f64) -> Vec<Rc<Element>> { Vec::new() }
    /// Releasing the operation returns the child unchanged.
    fn release(&self) -> Vec<Rc<Element>> { vec![self.child.clone()] }
}

// ---------------------------------------------------------------------------
// LiveVariant — closed-world enum over the known LiveKinds
// ---------------------------------------------------------------------------

/// Closed-world enum over all known LiveKinds. Adding a new kind adds
/// one variant here and one match arm in each trait method; the top-
/// level `Element` enum only ever has one `Live(LiveVariant)` variant.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LiveVariant {
    CompoundShape(CompoundShape),
    Reference(ReferenceElem),
    Recorded(RecordedElem),
    Generated(GeneratedElem),
    Transformed(TransformedElem),
}

impl LiveVariant {
    /// The paint this element holds itself, which is what the codecs store. A
    /// Transformed wrapper holds none: `fill()` and `stroke()` answer with its
    /// child's.
    pub fn own_paint(&self) -> (Option<&Fill>, Option<&Stroke>) {
        match self {
            LiveVariant::Transformed(_) => (None, None),
            _ => (self.fill(), self.stroke()),
        }
    }
}

impl LiveElement for LiveVariant {
    fn kind(&self) -> &'static str {
        match self {
            LiveVariant::CompoundShape(cs) => cs.kind(),
            LiveVariant::Reference(r) => r.kind(),
            LiveVariant::Recorded(rec) => rec.kind(),
            LiveVariant::Generated(ge) => ge.kind(),
            LiveVariant::Transformed(t) => t.kind(),
        }
    }
    fn kind_schema_version(&self) -> u32 {
        match self {
            LiveVariant::CompoundShape(cs) => cs.kind_schema_version(),
            LiveVariant::Reference(r) => r.kind_schema_version(),
            LiveVariant::Recorded(rec) => rec.kind_schema_version(),
            LiveVariant::Generated(ge) => ge.kind_schema_version(),
            LiveVariant::Transformed(t) => t.kind_schema_version(),
        }
    }
    fn common(&self) -> &CommonProps {
        match self {
            LiveVariant::CompoundShape(cs) => cs.common(),
            LiveVariant::Reference(r) => r.common(),
            LiveVariant::Recorded(rec) => rec.common(),
            LiveVariant::Generated(ge) => ge.common(),
            LiveVariant::Transformed(t) => t.common(),
        }
    }
    fn common_mut(&mut self) -> &mut CommonProps {
        match self {
            LiveVariant::CompoundShape(cs) => cs.common_mut(),
            LiveVariant::Reference(r) => r.common_mut(),
            LiveVariant::Recorded(rec) => rec.common_mut(),
            LiveVariant::Generated(ge) => ge.common_mut(),
            LiveVariant::Transformed(t) => t.common_mut(),
        }
    }
    fn fill(&self) -> Option<&Fill> {
        match self {
            LiveVariant::CompoundShape(cs) => cs.fill(),
            LiveVariant::Reference(r) => r.fill(),
            LiveVariant::Recorded(rec) => rec.fill(),
            LiveVariant::Generated(ge) => ge.fill(),
            LiveVariant::Transformed(t) => t.fill(),
        }
    }
    fn stroke(&self) -> Option<&Stroke> {
        match self {
            LiveVariant::CompoundShape(cs) => cs.stroke(),
            LiveVariant::Reference(r) => r.stroke(),
            LiveVariant::Recorded(rec) => rec.stroke(),
            LiveVariant::Generated(ge) => ge.stroke(),
            LiveVariant::Transformed(t) => t.stroke(),
        }
    }
    fn children(&self) -> &[Rc<Element>] {
        match self {
            LiveVariant::CompoundShape(cs) => cs.children(),
            LiveVariant::Reference(r) => r.children(),
            LiveVariant::Recorded(rec) => rec.children(),
            LiveVariant::Generated(ge) => ge.children(),
            LiveVariant::Transformed(t) => t.children(),
        }
    }
    fn children_mut(&mut self) -> Option<&mut Vec<Rc<Element>>> {
        match self {
            LiveVariant::CompoundShape(cs) => cs.children_mut(),
            LiveVariant::Reference(r) => r.children_mut(),
            LiveVariant::Recorded(rec) => rec.children_mut(),
            LiveVariant::Generated(ge) => ge.children_mut(),
            LiveVariant::Transformed(t) => t.children_mut(),
        }
    }
    fn dependencies(&self) -> Vec<ElementRef> {
        match self {
            LiveVariant::CompoundShape(cs) => cs.dependencies(),
            LiveVariant::Reference(r) => r.dependencies(),
            LiveVariant::Recorded(rec) => rec.dependencies(),
            LiveVariant::Generated(ge) => ge.dependencies(),
            LiveVariant::Transformed(t) => t.dependencies(),
        }
    }
    fn bounds(&self) -> Bounds {
        match self {
            LiveVariant::CompoundShape(cs) => cs.bounds(),
            LiveVariant::Reference(r) => r.bounds(),
            LiveVariant::Recorded(rec) => rec.bounds(),
            LiveVariant::Generated(ge) => ge.bounds(),
            LiveVariant::Transformed(t) => t.bounds(),
        }
    }
    fn invalidate(&mut self) {
        match self {
            LiveVariant::CompoundShape(cs) => cs.invalidate(),
            LiveVariant::Reference(r) => r.invalidate(),
            LiveVariant::Recorded(rec) => rec.invalidate(),
            LiveVariant::Generated(ge) => ge.invalidate(),
            LiveVariant::Transformed(t) => t.invalidate(),
        }
    }
    fn expand(&self, precision: f64) -> Vec<Rc<Element>> {
        match self {
            LiveVariant::CompoundShape(cs) => cs.expand(precision),
            LiveVariant::Reference(r) => r.expand(precision),
            LiveVariant::Recorded(rec) => rec.expand(precision),
            LiveVariant::Generated(ge) => ge.expand(precision),
            LiveVariant::Transformed(t) => t.expand(precision),
        }
    }
    fn release(&self) -> Vec<Rc<Element>> {
        match self {
            LiveVariant::CompoundShape(cs) => cs.release(),
            LiveVariant::Reference(r) => r.release(),
            LiveVariant::Recorded(rec) => rec.release(),
            LiveVariant::Generated(ge) => ge.release(),
            LiveVariant::Transformed(t) => t.release(),
        }
    }
}

// ---------------------------------------------------------------------------
// Evaluation helpers — Element → PolygonSet, boolean dispatch, bounds
// ---------------------------------------------------------------------------

/// Flatten a document element into a polygon set suitable for the
/// boolean algorithm. Per BOOLEAN.md § Geometry and precision:
///
/// - Rect / Polygon / Polyline / Circle / Ellipse → direct conversion.
///   Polyline is implicitly closed.
/// - Group / Layer → the UNION of the children's regions, each through its own
///   transform, at every depth (rows 346 and 512; see [`union_of_members`]).
/// - Live → recursively evaluate.
/// - Path / Text / TextPath / Line → empty for now. Path flattening
///   (Bézier → polyline) lands in a follow-up phase; Text glyph
///   flattening is deferred; Line has zero area.
pub(crate) fn element_to_polygon_set(elem: &Element, precision: f64) -> PolygonSet {
    let mut visiting = VisitSet::new();
    element_to_polygon_set_with(elem, precision, &NullResolver, &mut visiting)
}

/// Resolver-aware flattening. Identical to [`element_to_polygon_set`] except
/// that by-id references (added in a follow-up) resolve through `resolver`,
/// with `visiting` breaking cycles. The 2-arg wrapper above passes a
/// [`NullResolver`], so existing call sites are behavior-identical.
pub(crate) fn element_to_polygon_set_with(
    elem: &Element,
    precision: f64,
    resolver: &dyn ElementResolver,
    visiting: &mut VisitSet,
) -> PolygonSet {
    match elem {
        Element::Rect(r) => vec![vec![
            (r.x, r.y),
            (r.x + r.width, r.y),
            (r.x + r.width, r.y + r.height),
            (r.x, r.y + r.height),
        ]],
        Element::Polygon(p) => {
            if p.points.is_empty() { PolygonSet::new() } else { vec![p.points.clone()] }
        }
        Element::Polyline(p) => {
            if p.points.is_empty() { PolygonSet::new() } else { vec![p.points.clone()] }
        }
        Element::Ellipse(e) => vec![ellipse_to_ring(e.cx, e.cy, e.rx, e.ry, precision)],
        Element::Group(g) => union_of_members(&g.children, precision, resolver, visiting),
        Element::Layer(l) => union_of_members(&l.children, precision, resolver, visiting),
        Element::Live(v) => match v {
            LiveVariant::CompoundShape(cs) => cs.evaluate_with(precision, resolver, visiting),
            LiveVariant::Reference(r) => r.evaluate_with(precision, resolver, visiting),
            LiveVariant::Recorded(rec) => rec.evaluate_with(precision, resolver, visiting),
            LiveVariant::Generated(ge) => ge.evaluate_with(precision, resolver, visiting),
            LiveVariant::Transformed(t) => t.evaluate_with(precision, resolver, visiting),
        },
        // THE CARRIED RULE CROSSES HERE (transcripts/BOOLEAN.md,
        // "Fill rule: the polygon set carries it"). A path's subpaths
        // are only a region once a fill rule reads them, and the
        // element says which — so hand the declared rule to the
        // algorithm layer and let `canonicalize` spend it. Dropping it
        // and letting the sweep's bare even-odd convention take over
        // would make this boundary LIE: a document declaring
        // `fill-rule="nonzero"` would come back from a boolean op with
        // a hole cut into it that the artist never drew.
        //
        // Cost: canonicalization is the same O(E^2) scan the boolean
        // pipeline already pays on every operand, so this is a
        // constant-factor addition, and it is idempotent — its output
        // is canonical, so the downstream pass is a pure pass-through.
        Element::Path(p) => canonicalize(&RuledPolygonSet::new(
            super::element::flatten_path_to_rings(&p.d),
            p.fill_rule.into(),
        )),
        Element::TextPath(tp) => {
            // Treat text-on-path's underlying path as a ring; the
            // glyph layout itself is not a polygon-set concept. There
            // is no fill rule to carry: TextPath's `d` is a baseline,
            // not a filled region, so the bare even-odd reading of the
            // ring list is all this can mean.
            super::element::flatten_path_to_rings(&tp.d)
        }
        // Line has zero area; Text glyph flattening is deferred until
        // we have a font-outline pipeline.
        Element::Line(_) | Element::Text(_) => PolygonSet::new(),
    }
}

/// Whether the elements' own points can be compared as they stand: every leaf
/// wears the same transform, and no container adds one of its own.
///
/// Then an operation may work on the points as stored ([`leaves_polygon_set`])
/// and its product wears that one transform. JasSwift and the reference carry
/// the same two functions.
pub(crate) fn wear_one_frame(elems: &[Rc<Element>]) -> bool {
    fn agrees(e: &Element, worn: &mut Option<Option<Transform>>) -> bool {
        let t = e.common().transform;
        let children = match e {
            Element::Group(g) => &g.children,
            Element::Layer(l) => &l.children,
            _ => return *worn.get_or_insert(t) == t,
        };
        t.is_none() && children.iter().all(|c| agrees(c, worn))
    }
    let mut worn = None;
    elems.iter().all(|e| agrees(e, &mut worn))
}

/// The region of an element's leaves in the one frame they all wear
/// ([`wear_one_frame`]): no transform is applied at any depth.
pub(crate) fn leaves_polygon_set(elem: &Element, precision: f64) -> PolygonSet {
    let children = match elem {
        Element::Group(g) => &g.children,
        Element::Layer(l) => &l.children,
        _ => return element_to_polygon_set(elem, precision),
    };
    let mut sets = children.iter().map(|c| leaves_polygon_set(c, precision));
    let Some(first) = sets.next() else { return PolygonSet::new() };
    sets.fold(first, |acc, s| boolean::boolean_union(&acc, &s))
}

/// [`element_to_placed_polygon_set_with`], resolving no references.
pub(crate) fn element_to_placed_polygon_set(elem: &Element, precision: f64) -> PolygonSet {
    let mut visiting = VisitSet::new();
    element_to_placed_polygon_set_with(elem, precision, &NullResolver, &mut visiting)
}

/// The element's region where its PARENT sees it: its own region carried
/// through its transform.
///
/// [`element_to_polygon_set`] answers in the element's own coordinates, where
/// two elements wearing different transforms cannot be compared.
pub(crate) fn element_to_placed_polygon_set_with(
    elem: &Element,
    precision: f64,
    resolver: &dyn ElementResolver,
    visiting: &mut VisitSet,
) -> PolygonSet {
    let rings = element_to_polygon_set_with(elem, precision, resolver, visiting);
    match elem.common().transform {
        Some(t) => map_polygon_set(rings, &t),
        None => rings,
    }
}

/// What a compound shape's saved form means. 1: MAKE could copy its operands'
/// transform onto the wrapper, and the operands' own were not drawn. 2: each
/// operand is drawn through its own transform. A file that says nothing is 1.
pub(crate) const COMPOUND_SCHEMA: u32 = 2;

/// The transform a compound shape saved under schema 1 wears under schema 2.
///
/// MAKE used to put the operands' transform on the wrapper because the
/// operands' own were not drawn; now they are, so it would count twice. `worn`
/// is the wrapper's, `operands_worn` the operands' own in order, all as saved.
/// Taken off where it can be told: the wrapper still wears exactly what the
/// front operand wears, or every operand wears one transform and the wrapper
/// was turned again after. Anything else is left. JasSwift and the reference
/// carry the same function.
pub(crate) fn without_carried_transform(
    worn: Option<Transform>,
    operands_worn: &[Option<Transform>],
) -> Option<Transform> {
    let (Some(w), Some(Some(front))) = (worn, operands_worn.last()) else { return worn };
    if w == *front {
        return None;
    }
    match front.inverse() {
        Some(back) if operands_worn.iter().all(|t| *t == Some(*front)) => Some(w.multiply(&back)),
        _ => worn,
    }
}

/// Every point of every ring through `t`.
pub(crate) fn map_polygon_set(rings: PolygonSet, t: &Transform) -> PolygonSet {
    rings
        .into_iter()
        .map(|ring| ring.into_iter().map(|(x, y)| t.apply_point(x, y)).collect())
        .collect()
}

/// A container's region: the UNION of its members' regions, each through the
/// member's own transform (spec's S4 §1; BOOLEAN.md "Groups"; rows 346 and
/// 512). This used to CONCATENATE the members'
/// rings, and a bare polygon set is read even-odd, so two overlapping members
/// CANCELLED: a group {[0,100], [50,150]} read with [50,100] uncovered, and
/// every boolean, compound shape, reference or transform over it inherited
/// the hole. Folding `boolean_union` reads each member even-odd (the bare-set
/// convention) and returns canonical rings.
///
/// The fold starts from the FIRST member's own set, so an empty container is
/// empty and a one-member container is exactly its member's rings, unchanged
/// (the container-seeded relation wraps one leaf and compares results).
fn union_of_members(
    children: &[Rc<Element>],
    precision: f64,
    resolver: &dyn ElementResolver,
    visiting: &mut VisitSet,
) -> PolygonSet {
    let mut sets = children
        .iter()
        .map(|child| element_to_placed_polygon_set_with(child, precision, resolver, visiting));
    let Some(first) = sets.next() else { return PolygonSet::new() };
    sets.fold(first, |acc, s| boolean::boolean_union(&acc, &s))
}

/// Sample a circle at enough points that the max perpendicular
/// distance between the polyline and the true arc is ≤ `precision`.
///
/// Error per segment on a circle of radius r is ≈ r·(1 − cos(π/n)),
/// which for large n is ≈ r·(π/n)²/2. Solving for n:
///
/// ```text
/// n ≥ π · √(r / (2 · precision))
/// ```
fn circle_to_ring(cx: f64, cy: f64, r: f64, precision: f64) -> Vec<(f64, f64)> {
    let n = segments_for_arc(r, precision);
    (0..n)
        .map(|i| {
            let theta = (i as f64) / (n as f64) * std::f64::consts::TAU;
            (cx + r * theta.cos(), cy + r * theta.sin())
        })
        .collect()
}

/// Same formula as `circle_to_ring`, using the larger radius to pick
/// the segment count conservatively.
fn ellipse_to_ring(cx: f64, cy: f64, rx: f64, ry: f64, precision: f64) -> Vec<(f64, f64)> {
    let n = segments_for_arc(rx.max(ry), precision);
    (0..n)
        .map(|i| {
            let theta = (i as f64) / (n as f64) * std::f64::consts::TAU;
            (cx + rx * theta.cos(), cy + ry * theta.sin())
        })
        .collect()
}

/// Segment count for sampling a circular / elliptical ring.
///
/// The finiteness tests are part of the guard, not decoration: `radius <= 0.0`
/// is FALSE for NaN, so a NaN radius used to fall through to
/// `nan.ceil().max(8.0) as usize` = 8 here while JasSwift's `radius > 0` guard
/// is also false for NaN and returned 32 — a display-list divergence with no
/// crash on either side. An infinite radius was worse: usize::MAX segments here
/// and a precondition failure there. A non-finite radius is not a circle, so
/// both ports now take the same fallback they take for a non-positive one.
/// Risk R9, transcripts/CORPUS_CENSUS.md §7.
fn segments_for_arc(radius: f64, precision: f64) -> usize {
    if !(radius > 0.0) || !radius.is_finite() || !(precision > 0.0) || !precision.is_finite() {
        return 32;
    }
    let approx = std::f64::consts::PI * (radius / (2.0 * precision)).sqrt();
    approx.ceil().max(8.0) as usize
}

/// Dispatch a boolean operation across an arbitrary number of operands.
/// Binary ops are folded left-to-right; SubtractFront consumes the
/// last operand as the cutter and unions the remaining survivors
/// after each one has the cutter removed, matching the semantics in
/// BOOLEAN.md § Operand and paint rules.
pub(crate) fn apply_operation(op: CompoundOperation, operands: &[PolygonSet]) -> PolygonSet {
    if operands.is_empty() {
        return PolygonSet::new();
    }
    match op {
        CompoundOperation::Union => {
            operands[1..]
                .iter()
                .fold(operands[0].clone(), |acc, b| boolean::boolean_union(&acc, b))
        }
        CompoundOperation::Intersection => {
            operands[1..]
                .iter()
                .fold(operands[0].clone(), |acc, b| boolean::boolean_intersect(&acc, b))
        }
        CompoundOperation::SubtractFront => {
            if operands.len() < 2 {
                return operands[0].clone();
            }
            let (survivors, cutter_slice) = operands.split_at(operands.len() - 1);
            let cutter = &cutter_slice[0];
            survivors
                .iter()
                .map(|s| boolean::boolean_subtract(s, cutter))
                .fold(PolygonSet::new(), |acc, s| boolean::boolean_union(&acc, &s))
        }
        CompoundOperation::Exclude => {
            operands[1..]
                .iter()
                .fold(operands[0].clone(), |acc, b| boolean::boolean_exclude(&acc, b))
        }
    }
}

/// Tight bounding box of a polygon set. Returns `(0, 0, 0, 0)` for
/// empty input.
pub(crate) fn bounds_of_polygon_set(ps: &PolygonSet) -> Bounds {
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for ring in ps {
        for &(x, y) in ring {
            if x < min_x { min_x = x; }
            if y < min_y { min_y = y; }
            if x > max_x { max_x = x; }
            if y > max_y { max_y = y; }
        }
    }
    if !min_x.is_finite() {
        return (0.0, 0.0, 0.0, 0.0);
    }
    (min_x, min_y, max_x - min_x, max_y - min_y)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::element::RectElem;

    /// A wrapper's paint IS its child's: it reports the child's fill and stroke
    /// (as JasSwift's `LiveVariant.fill`/`.stroke` do), and a paint write lands
    /// on the child. A panel reading the selection's paint sees the same value
    /// in both ports.
    #[test]
    fn a_transformed_wrapper_reports_and_writes_its_childs_paint() {
        use crate::geometry::element::{with_fill, with_stroke, Color, Fill, Stroke, Transform};
        let child = Element::Rect(RectElem {
            x: 0.0, y: 0.0, width: 1.0, height: 1.0, rx: 0.0, ry: 0.0,
            fill: Some(Fill::new(Color::rgb(1.0, 0.0, 0.0))),
            stroke: Some(Stroke::new(Color::rgb(0.0, 0.0, 1.0), 2.0)),
            common: CommonProps::default(), fill_gradient: None, stroke_gradient: None,
        });
        let w = Element::Live(LiveVariant::Transformed(
            TransformedElem::new(Rc::new(child.clone()), Transform::scale(2.0, 3.0), false)));
        assert_eq!(w.fill(), child.fill(), "the wrapper reports its child's fill");
        assert_eq!(w.stroke(), child.stroke(), "the wrapper reports its child's stroke");
        let green = Some(Fill::new(Color::rgb(0.0, 1.0, 0.0)));
        let w2 = with_stroke(&with_fill(&w, green), None);
        let Element::Live(LiveVariant::Transformed(t)) = &w2 else { panic!("{w2:?}") };
        assert_eq!(t.child.fill(), green.as_ref(), "a fill write lands on the child");
        assert_eq!(t.child.stroke(), None, "a stroke write lands on the child");
        assert_eq!(w2.fill(), green.as_ref());
    }

    /// ANY ELEMENT CARRIES A NAME, live kinds included: `Element::common()`
    /// reaches `name` for all four conformers, and `common_mut()` writes it.
    ///
    /// This is the port twin of JasSwift's `LiveElementNameTests`, and it is
    /// here to keep the two ports' batteries symmetric — this side was already
    /// correct (every conformer holds a whole `CommonProps`), which is exactly
    /// why the divergence was invisible from inside this port. The shared
    /// goldens `test_fixtures/expected/live_named{,_recipe}.json` gate the
    /// codecs; this gates the accessor pair.
    #[test]
    fn common_name_reaches_every_live_kind() {
        use crate::document::op_log::PrimitiveOp;
        use crate::geometry::element::{CommonProps, Element};

        fn named(n: &str) -> CommonProps {
            CommonProps { name: Some(n.into()), ..CommonProps::default() }
        }

        let kinds: Vec<(Element, &str)> = vec![
            (
                Element::Live(LiveVariant::CompoundShape(CompoundShape {
                    operation: CompoundOperation::Union,
                    operands: vec![],
                    fill: None,
                    stroke: None,
                    common: named("hull"),
                })),
                "hull",
            ),
            (
                Element::Live(LiveVariant::Reference(ReferenceElem::new(
                    ElementRef("op-back".into()),
                    named("eye"),
                ))),
                "eye",
            ),
            (
                Element::Live(LiveVariant::Recorded(RecordedElem::new(
                    vec![PrimitiveOp {
                        op: "copy".into(),
                        params: serde_json::json!({"from": ["src"]}),
                        targets: vec![],
                    }],
                    vec![ElementRef("src".into())],
                    named("stamp"),
                ))),
                "stamp",
            ),
            (
                Element::Live(LiveVariant::Generated(GeneratedElem::new(
                    "regular_polygon".into(),
                    serde_json::json!({"sides": 6.0}),
                    named("gear"),
                ))),
                "gear",
            ),
        ];

        for (elem, expected) in kinds {
            assert_eq!(
                elem.common().name.as_deref(),
                Some(expected),
                "common().name did not reach a live element"
            );
            // The setter half: a rename must land, and only on the name.
            let mut renamed = elem.clone();
            renamed.common_mut().name = Some("keel".into());
            assert_eq!(renamed.common().name.as_deref(), Some("keel"));
            let Element::Live(before) = &elem else { unreachable!() };
            let Element::Live(after) = &renamed else {
                panic!("a rename changed the element kind")
            };
            assert_eq!(after.kind(), before.kind());
        }
    }

    /// Risk R9 (transcripts/CORPUS_CENSUS.md §7): the two ports' guards here
    /// were not mirror images. `radius <= 0.0` is FALSE for NaN, so a NaN radius
    /// fell through to `nan.ceil().max(8.0) as usize` = 8 while JasSwift's
    /// `radius > 0` guard (also false for NaN) returned 32 — a display-list
    /// divergence with no crash on either side, which no cast fix would catch.
    /// Twin: `R9NaNLeaksThroughGuardTests.segmentsForArcRejectsNonFiniteRadius`.
    #[test]
    fn segments_for_arc_rejects_non_finite_radius() {
        assert_eq!(segments_for_arc(f64::NAN, 1.0), 32);
        assert_eq!(segments_for_arc(f64::INFINITY, 1.0), 32);
        assert_eq!(segments_for_arc(10.0, f64::NAN), 32);
        assert_eq!(segments_for_arc(0.0, 1.0), 32);
        assert_eq!(segments_for_arc(-1.0, 1.0), 32);
        // A real radius is untouched.
        assert_eq!(segments_for_arc(10.0, 1.0), 8);
        assert_eq!(segments_for_arc(100.0, 0.1), 71);
    }

    /// Shoelace signed area of one ring.
    fn ring_area(ring: &[(f64, f64)]) -> f64 {
        let n = ring.len();
        if n < 3 {
            return 0.0;
        }
        let mut sum = 0.0;
        for i in 0..n {
            let (x1, y1) = ring[i];
            let (x2, y2) = ring[(i + 1) % n];
            sum += x1 * y2 - x2 * y1;
        }
        sum / 2.0
    }

    fn empty_compound(op: CompoundOperation) -> CompoundShape {
        CompoundShape {
            operation: op,
            operands: vec![],
            fill: None,
            stroke: None,
            common: CommonProps::default(),
        }
    }

    fn rc_rect(x: f64, y: f64, w: f64, h: f64) -> Rc<Element> {
        Rc::new(Element::Rect(RectElem {
            x, y, width: w, height: h, rx: 0.0, ry: 0.0,
            fill: None, stroke: None, common: CommonProps::default(),
                    fill_gradient: None,
            stroke_gradient: None,
        }))
    }

    fn bbox_of_ring(ring: &[(f64, f64)]) -> (f64, f64, f64, f64) {
        let min_x = ring.iter().map(|(x, _)| *x).fold(f64::INFINITY, f64::min);
        let max_x = ring.iter().map(|(x, _)| *x).fold(f64::NEG_INFINITY, f64::max);
        let min_y = ring.iter().map(|(_, y)| *y).fold(f64::INFINITY, f64::min);
        let max_y = ring.iter().map(|(_, y)| *y).fold(f64::NEG_INFINITY, f64::max);
        (min_x, min_y, max_x, max_y)
    }

    #[test]
    fn compound_shape_kind_and_version() {
        let cs = empty_compound(CompoundOperation::Union);
        assert_eq!(cs.kind(), "compound_shape");
        assert_eq!(cs.kind_schema_version(), COMPOUND_SCHEMA);
    }

    #[test]
    fn live_variant_delegates_to_inner() {
        let lv = LiveVariant::CompoundShape(empty_compound(CompoundOperation::Intersection));
        assert_eq!(lv.kind(), "compound_shape");
        assert_eq!(lv.children().len(), 0);
        // Empty compound → empty bounds.
        assert_eq!(lv.bounds(), (0.0, 0.0, 0.0, 0.0));
    }

    #[test]
    fn serde_roundtrip_via_element() {
        let cs = empty_compound(CompoundOperation::SubtractFront);
        let element = Element::Live(LiveVariant::CompoundShape(cs));
        let json = serde_json::to_string(&element).expect("serialize");
        let back: Element = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(element, back);
    }

    #[test]
    fn live_variant_is_kind_tagged() {
        let lv = LiveVariant::CompoundShape(empty_compound(CompoundOperation::Union));
        let json = serde_json::to_string(&lv).expect("serialize");
        assert!(json.contains("\"kind\":\"compound_shape\""),
                "expected kind tag in {json}");
        assert!(json.contains("\"operation\":\"union\""),
                "expected snake_case operation in {json}");
    }

    #[test]
    fn evaluate_union_of_two_overlapping_rects() {
        // r1 = [0..10]×[0..10], r2 = [5..15]×[0..10]. Union spans
        // x∈[0,15], y∈[0,10], as a single ring.
        let cs = CompoundShape {
            operation: CompoundOperation::Union,
            operands: vec![rc_rect(0.0, 0.0, 10.0, 10.0), rc_rect(5.0, 0.0, 10.0, 10.0)],
            fill: None, stroke: None, common: CommonProps::default(),
        };
        let polygons = cs.evaluate(DEFAULT_PRECISION);
        assert_eq!(polygons.len(), 1, "union of overlapping rects = 1 ring");
        let (min_x, min_y, max_x, max_y) = bbox_of_ring(&polygons[0]);
        assert!((min_x - 0.0).abs() < 1e-6, "min_x = {min_x}");
        assert!((max_x - 15.0).abs() < 1e-6, "max_x = {max_x}");
        assert!((min_y - 0.0).abs() < 1e-6, "min_y = {min_y}");
        assert!((max_y - 10.0).abs() < 1e-6, "max_y = {max_y}");
    }

    #[test]
    fn evaluate_intersection_of_two_overlapping_rects() {
        let cs = CompoundShape {
            operation: CompoundOperation::Intersection,
            operands: vec![rc_rect(0.0, 0.0, 10.0, 10.0), rc_rect(5.0, 0.0, 10.0, 10.0)],
            fill: None, stroke: None, common: CommonProps::default(),
        };
        let polygons = cs.evaluate(DEFAULT_PRECISION);
        assert_eq!(polygons.len(), 1);
        let (min_x, min_y, max_x, max_y) = bbox_of_ring(&polygons[0]);
        assert!((min_x - 5.0).abs() < 1e-6, "min_x = {min_x}");
        assert!((max_x - 10.0).abs() < 1e-6, "max_x = {max_x}");
        assert!((min_y - 0.0).abs() < 1e-6, "min_y = {min_y}");
        assert!((max_y - 10.0).abs() < 1e-6, "max_y = {max_y}");
    }

    #[test]
    fn evaluate_subtract_front_removes_frontmost_operand() {
        // Front (last) = cutter at [5..15]×[0..10]. Survivor at
        // [0..10]×[0..10]. Subtraction leaves x∈[0,5], y∈[0,10].
        let cs = CompoundShape {
            operation: CompoundOperation::SubtractFront,
            operands: vec![rc_rect(0.0, 0.0, 10.0, 10.0), rc_rect(5.0, 0.0, 10.0, 10.0)],
            fill: None, stroke: None, common: CommonProps::default(),
        };
        let polygons = cs.evaluate(DEFAULT_PRECISION);
        assert_eq!(polygons.len(), 1);
        let (min_x, _, max_x, _) = bbox_of_ring(&polygons[0]);
        assert!((min_x - 0.0).abs() < 1e-6);
        assert!((max_x - 5.0).abs() < 1e-6, "max_x = {max_x}");
    }

    #[test]
    fn evaluate_exclude_is_symmetric_difference() {
        // XOR of two overlapping rects → two disjoint rings.
        let cs = CompoundShape {
            operation: CompoundOperation::Exclude,
            operands: vec![rc_rect(0.0, 0.0, 10.0, 10.0), rc_rect(5.0, 0.0, 10.0, 10.0)],
            fill: None, stroke: None, common: CommonProps::default(),
        };
        let polygons = cs.evaluate(DEFAULT_PRECISION);
        // Two non-overlapping strips.
        assert_eq!(polygons.len(), 2, "xor of partially overlapping rects = 2 rings");
    }

    #[test]
    fn bounds_reflects_evaluated_geometry() {
        let cs = CompoundShape {
            operation: CompoundOperation::Union,
            operands: vec![rc_rect(0.0, 0.0, 10.0, 10.0), rc_rect(5.0, 0.0, 10.0, 10.0)],
            fill: None, stroke: None, common: CommonProps::default(),
        };
        let (bx, by, bw, bh) = cs.bounds();
        assert!((bx - 0.0).abs() < 1e-6);
        assert!((by - 0.0).abs() < 1e-6);
        assert!((bw - 15.0).abs() < 1e-6);
        assert!((bh - 10.0).abs() < 1e-6);
    }

    #[test]
    fn empty_compound_has_empty_bounds() {
        let cs = empty_compound(CompoundOperation::Union);
        assert_eq!(cs.bounds(), (0.0, 0.0, 0.0, 0.0));
    }

    #[test]
    fn element_to_polygon_set_rect() {
        let rect = Element::Rect(RectElem {
            x: 1.0, y: 2.0, width: 3.0, height: 4.0, rx: 0.0, ry: 0.0,
            fill: None, stroke: None, common: CommonProps::default(),
                    fill_gradient: None,
            stroke_gradient: None,
        });
        let ps = element_to_polygon_set(&rect, DEFAULT_PRECISION);
        assert_eq!(ps.len(), 1);
        assert_eq!(ps[0], vec![(1.0, 2.0), (4.0, 2.0), (4.0, 6.0), (1.0, 6.0)]);
    }

    // ---- The carried rule at the document boundary (BOOLEAN.md) ----

    /// Two nested CCW subpaths in one path: [0,20]^2 and [5,15]^2,
    /// carrying `rule`. This is the shape whose meaning the two fill
    /// rules disagree about — donut under even-odd, solid under
    /// non-zero — so it is the operand that proves the rule crossed
    /// the boundary.
    fn nested_subpath_path(rule: crate::geometry::element::FillRule) -> Element {
        use crate::geometry::element::{PathCommand as C, PathElem};
        let ring = |x0: f64, y0: f64, x1: f64, y1: f64| {
            vec![
                C::MoveTo { x: x0, y: y0 },
                C::LineTo { x: x1, y: y0 },
                C::LineTo { x: x1, y: y1 },
                C::LineTo { x: x0, y: y1 },
                C::ClosePath,
            ]
        };
        let mut d = ring(0.0, 0.0, 20.0, 20.0);
        d.extend(ring(5.0, 5.0, 15.0, 15.0));
        Element::Path(PathElem {
            d,
            fill: None,
            stroke: None,
            width_points: Vec::new(),
            common: CommonProps::default(),
            fill_gradient: None,
            stroke_gradient: None,
            stroke_brush: None,
            stroke_brush_overrides: None,
            fill_rule: rule,
        })
    }

    #[test]
    fn path_operand_honours_its_declared_fill_rule() {
        use crate::geometry::element::FillRule;

        // Even-odd: a ray from inside the inner subpath crosses two
        // edges, so the middle is a HOLE. Both rings survive; net
        // filled area 400 - 100 = 300.
        let eo = element_to_polygon_set(
            &nested_subpath_path(FillRule::EvenOdd),
            DEFAULT_PRECISION,
        );
        assert_eq!(eo.len(), 2, "even-odd keeps the hole: {:?}", eo);
        assert!((ring_area(&eo[0]).abs() - 400.0).abs() < 1e-9);
        assert!((ring_area(&eo[1]).abs() - 100.0).abs() < 1e-9);

        // Non-zero (the SVG default, so what most imported artwork
        // carries): inside the inner subpath the winding is 1 + 1 = 2,
        // so the middle is FILLED and the operand is a solid square of
        // 400. Before the carried-rule ruling this document was
        // silently reinterpreted as the donut above.
        let nz = element_to_polygon_set(
            &nested_subpath_path(FillRule::NonZero),
            DEFAULT_PRECISION,
        );
        assert_eq!(nz.len(), 1, "non-zero fills the middle: {:?}", nz);
        assert!((ring_area(&nz[0]).abs() - 400.0).abs() < 1e-9);
    }

    #[test]
    fn svg_round_trip_keeps_a_declared_rule_through_a_boolean() {
        // THE CORRECTNESS ARGUMENT THAT DECIDED THE RULING, gated end
        // to end: a path that declares its fill rule in SVG must come
        // back out of a boolean operation with that rule respected.
        use crate::algorithms::boolean::boolean_subtract;
        use crate::geometry::element::FillRule;
        use crate::geometry::svg::{document_to_svg, svg_to_document};

        // Same two nested subpaths, written the way an SVG file does.
        // SVG user units are px and the document works in points, so
        // the importer scales everything by PX_TO_PT = 72/96 = 0.75:
        // the outer subpath lands as [0,15]^2 and the inner as
        // [3.75,11.25]^2. Every number below is in POINTS for that
        // reason, and is written as (px value) * 0.75 so the
        // derivation stays readable.
        const S: f64 = 0.75;
        let doc_svg = |rule: &str| {
            format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="40" viewBox="0 0 40 40">
<path d="M0 0 L20 0 L20 20 L0 20 Z M5 5 L15 5 L15 15 L5 15 Z" fill-rule="{}"/>
</svg>"#,
                rule
            )
        };

        // Areas, derived in px then converted (area scales by S^2):
        //   nonzero: solid 20x20 = 400 px^2, minus the 20x3 strip = 60,
        //            leaves 340 px^2 -> 340 * 0.5625 = 191.25 pt^2,
        //            one ring.
        //   evenodd: donut 400 - 100 = 300 px^2, minus the same strip
        //            (which sits below the hole, so it cuts only the
        //            outer ring) leaves 340 - 100 = 240 px^2 net
        //            -> 135 pt^2, two rings.
        for (attr, want_rule, want_rings, want_area) in [
            ("nonzero", FillRule::NonZero, 1usize, 340.0 * S * S),
            ("evenodd", FillRule::EvenOdd, 2usize, 240.0 * S * S),
        ] {
            let doc = svg_to_document(&doc_svg(attr));
            let elem = doc.layers[0]
                .children()
                .expect("layer has children")[0]
                .clone();
            match elem.as_ref() {
                Element::Path(p) => assert_eq!(
                    p.fill_rule, want_rule,
                    "import lost fill-rule=\"{}\"",
                    attr
                ),
                other => panic!("expected a Path, got {:?}", other),
            }

            // The operand the boolean layer sees must mean what the
            // document said. Subtract the strip [0,20]x[0,3] px, which
            // sits below the hole (which starts at y=5 px) and inside
            // the outer subpath.
            let operand =
                element_to_polygon_set(elem.as_ref(), DEFAULT_PRECISION);
            let strip = vec![vec![
                (0.0, 0.0),
                (20.0 * S, 0.0),
                (20.0 * S, 3.0 * S),
                (0.0, 3.0 * S),
            ]];
            let cut = boolean_subtract(&operand, &strip);
            assert_eq!(
                cut.len(),
                want_rings,
                "fill-rule=\"{}\" produced {:?}",
                attr,
                cut
            );
            let net: f64 = if want_rings == 1 {
                ring_area(&cut[0]).abs()
            } else {
                let mut areas: Vec<f64> =
                    cut.iter().map(|r| ring_area(r).abs()).collect();
                areas.sort_by(|a, b| a.partial_cmp(b).unwrap());
                areas[1] - areas[0]
            };
            assert!(
                (net - want_area).abs() < 1e-9,
                "fill-rule=\"{}\" net area {} != {}",
                attr,
                net,
                want_area
            );

            // And the rule survives export, so the round trip is
            // closed. `nonzero` is the SVG default and is written by
            // omission; `evenodd` must appear explicitly.
            let out = document_to_svg(&doc);
            if want_rule == FillRule::EvenOdd {
                assert!(
                    out.contains("fill-rule=\"evenodd\""),
                    "export dropped evenodd: {}",
                    out
                );
            } else {
                assert!(
                    !out.contains("fill-rule="),
                    "export wrote a redundant default: {}",
                    out
                );
            }
            assert_eq!(svg_to_document(&out).layers, doc.layers);
        }
    }

    #[test]
    fn expand_produces_one_polygon_per_ring() {
        use crate::geometry::element::{Color, Fill};
        let red = Fill::new(Color::Rgb { r: 1.0, g: 0.0, b: 0.0, a: 1.0 });
        let cs = CompoundShape {
            operation: CompoundOperation::Exclude,
            operands: vec![rc_rect(0.0, 0.0, 10.0, 10.0), rc_rect(5.0, 0.0, 10.0, 10.0)],
            fill: Some(red),
            stroke: None,
            common: CommonProps::default(),
        };
        let expanded = cs.expand(DEFAULT_PRECISION);
        // XOR of two overlapping rects → two non-overlapping rings.
        assert_eq!(expanded.len(), 2);
        // Each produced element is a Polygon carrying the compound
        // shape's own fill.
        for rc in &expanded {
            match rc.as_ref() {
                Element::Polygon(p) => {
                    assert_eq!(p.fill, Some(red));
                }
                other => panic!("expected Polygon, got {other:?}"),
            }
        }
    }

    // ── THE PRESERVATION LAW at `CompoundShape::expand` ───────────────────
    //
    // EDIT_SEMANTICS_FREEZE.md §3.6's "Compound Shape EXPAND" row, §3.2
    // (splits) and the cardinality law's identity projection. `expand` is a
    // PURE function with no document in hand, so it cannot mint; what it owes
    // the law is that a 1 -> N expansion does not REPLICATE the compound's
    // identity onto every ring. The fresh ids are minted one layer up, in
    // `Controller::expand_compound_shape_minting`, where the avoid-set exists.

    /// A rich `common` — differs from `CommonProps::default()` in every field
    /// the law legislates, so the batteries below cannot pass on nothing
    /// (§3.1 ANTI-VACUITY, mandatory).
    fn rich_common(id: &str) -> CommonProps {
        use crate::geometry::element::{BlendMode, Color, Fill, Mask, Visibility};
        CommonProps {
            opacity: 0.25,
            mode: BlendMode::Multiply,
            transform: None,
            locked: false,
            visibility: Visibility::Outline,
            mask: Some(Box::new(Mask {
                subtree: Box::new(Element::Rect(RectElem {
                    x: 0.0, y: 0.0, width: 4.0, height: 4.0, rx: 0.0, ry: 0.0,
                    fill: Some(Fill::new(Color::BLACK)), stroke: None,
                    common: CommonProps::default(),
                    fill_gradient: None, stroke_gradient: None,
                })),
                clip: false,
                invert: false,
                disabled: false,
                linked: true,
                unlink_transform: None,
            })),
            tool_origin: Some("blob_brush".to_string()),
            name: Some("hull".to_string()),
            id: Some(id.to_string()),
        }
    }

    fn assert_common_is_rich(c: &CommonProps) {
        let d = CommonProps::default();
        assert_ne!(c.opacity, d.opacity, "fixture opacity decayed to default");
        assert_ne!(c.mode, d.mode, "fixture blend mode decayed to default");
        assert_ne!(c.visibility, d.visibility, "fixture visibility decayed");
        assert_ne!(c.mask, d.mask, "fixture mask decayed to default");
        assert_ne!(c.tool_origin, d.tool_origin, "fixture tool_origin decayed");
        assert_ne!(c.name, d.name, "fixture name decayed to default");
        assert!(c.id.is_some(), "fixture must carry an id");
    }

    /// `common: self.common.clone()` handed EVERY emitted ring the compound's
    /// whole `common`, ID INCLUDED. Excluding two overlapping rects yields two
    /// rings, so expanding put TWO live elements wearing `cs-1` into the
    /// caller's hands — the silent-rebinding hazard §3.7 exists to prevent and
    /// a direct breach of REFERENCE_GRAPH.md §2.5's uniqueness invariant.
    #[test]
    fn expand_of_a_split_compound_does_not_replicate_its_id() {
        let common = rich_common("cs-1");
        assert_common_is_rich(&common);
        let cs = CompoundShape {
            operation: CompoundOperation::Exclude,
            operands: vec![rc_rect(0.0, 0.0, 10.0, 10.0), rc_rect(5.0, 0.0, 10.0, 10.0)],
            fill: None,
            stroke: None,
            common,
        };
        let expanded = cs.expand(DEFAULT_PRECISION);
        // MANDATORY GEOMETRY PAIRING: XOR really is the two outer bars.
        assert_eq!(expanded.len(), 2, "XOR of two overlapping rects -> 2 rings");
        let mut boxes: Vec<(f64, f64)> = expanded
            .iter()
            .map(|rc| match rc.as_ref() {
                Element::Polygon(p) => {
                    // `bbox_of_ring` is (min_x, min_y, max_x, max_y).
                    let b = bbox_of_ring(&p.points);
                    (b.0, b.2)
                }
                other => panic!("expected Polygon, got {other:?}"),
            })
            .collect();
        boxes.sort_by(|a, b| a.0.partial_cmp(&b.0).expect("finite coordinates"));
        assert!((boxes[0].0 - 0.0).abs() < 1e-9 && (boxes[0].1 - 5.0).abs() < 1e-9,
                "left bar should span x 0..5, got {:?}", boxes[0]);
        assert!((boxes[1].0 - 10.0).abs() < 1e-9 && (boxes[1].1 - 15.0).abs() < 1e-9,
                "right bar should span x 10..15, got {:?}", boxes[1]);
        let ids: Vec<Option<String>> =
            expanded.iter().map(|rc| rc.common().id.clone()).collect();
        assert_eq!(ids, vec![None, None],
                   "a 1 -> N expansion may not hand its identity to any ring; \
                    the effect layer mints instead");
    }

    /// The other half of §3.2: identity is the ONLY thing the split takes.
    #[test]
    fn expand_of_a_split_compound_copies_every_other_field_to_every_ring() {
        let cs = CompoundShape {
            operation: CompoundOperation::Exclude,
            operands: vec![rc_rect(0.0, 0.0, 10.0, 10.0), rc_rect(5.0, 0.0, 10.0, 10.0)],
            fill: None,
            stroke: None,
            common: rich_common("cs-1"),
        };
        let want = rich_common("cs-1");
        let expanded = cs.expand(DEFAULT_PRECISION);
        assert_eq!(expanded.len(), 2);
        for rc in &expanded {
            let c = rc.common();
            assert_eq!(c.name, want.name, "a split copies `name` to every fragment");
            assert_eq!(c.opacity, want.opacity);
            assert_eq!(c.mode, want.mode);
            assert_eq!(c.visibility, want.visibility);
            assert_eq!(c.mask, want.mask);
            assert_eq!(c.tool_origin, want.tool_origin);
            assert_eq!(c.transform, want.transform);
        }
    }

    /// The guard against over-reach, and the cardinality law's own boundary:
    /// a compound that evaluates to ONE ring is 1 -> 1, so its identity is
    /// preservable — and killing a preservable identity is as much a guess as
    /// carrying one that is not. Same branch `path_erase_at_rect` and the
    /// DIVIDE arm take.
    #[test]
    fn expand_of_a_single_ring_compound_keeps_its_identity() {
        let cs = CompoundShape {
            operation: CompoundOperation::Union,
            operands: vec![rc_rect(0.0, 0.0, 10.0, 10.0), rc_rect(5.0, 0.0, 10.0, 10.0)],
            fill: None,
            stroke: None,
            common: rich_common("cs-1"),
        };
        let expanded = cs.expand(DEFAULT_PRECISION);
        assert_eq!(expanded.len(), 1, "union of two overlapping rects -> 1 ring");
        // MANDATORY GEOMETRY PAIRING: the ring is the merged bar [0..15].
        match expanded[0].as_ref() {
            Element::Polygon(p) => {
                let (min_x, _, max_x, _) = bbox_of_ring(&p.points);
                assert!((min_x - 0.0).abs() < 1e-9 && (max_x - 15.0).abs() < 1e-9,
                        "union should span x 0..15, got {min_x}..{max_x}");
            }
            other => panic!("expected Polygon, got {other:?}"),
        }
        assert_eq!(expanded[0].common().id.as_deref(), Some("cs-1"),
                   "a 1 -> 1 expansion preserves the identity it could keep");
        assert_eq!(expanded[0].common().name.as_deref(), Some("hull"));
    }

    #[test]
    fn release_returns_operands_verbatim() {
        let r1 = rc_rect(0.0, 0.0, 10.0, 10.0);
        let r2 = rc_rect(5.0, 0.0, 10.0, 10.0);
        let cs = CompoundShape {
            operation: CompoundOperation::Union,
            operands: vec![r1.clone(), r2.clone()],
            fill: None, stroke: None, common: CommonProps::default(),
        };
        let released = cs.release();
        assert_eq!(released.len(), 2);
        // Same Rc instances — no deep clone.
        assert!(Rc::ptr_eq(&released[0], &r1));
        assert!(Rc::ptr_eq(&released[1], &r2));
    }

    #[test]
    fn element_live_bounds_come_from_evaluation() {
        // Wrap a CompoundShape in an Element and verify the top-level
        // Element::bounds() accessor delegates into LiveElement::bounds.
        let cs = CompoundShape {
            operation: CompoundOperation::Union,
            operands: vec![rc_rect(0.0, 0.0, 10.0, 10.0), rc_rect(5.0, 0.0, 10.0, 10.0)],
            fill: None, stroke: None, common: CommonProps::default(),
        };
        let elem = Element::Live(LiveVariant::CompoundShape(cs));
        let (bx, by, bw, bh) = elem.bounds();
        assert!((bx - 0.0).abs() < 1e-6);
        assert!((by - 0.0).abs() < 1e-6);
        assert!((bw - 15.0).abs() < 1e-6);
        assert!((bh - 10.0).abs() < 1e-6);
    }

    #[test]
    fn path_flattens_into_polygon_set_for_boolean() {
        use crate::geometry::element::{PathCommand, PathElem};
        // Path equivalent of a 10x10 square at origin, closed.
        let sq = Rc::new(Element::Path(PathElem {
            d: vec![
                PathCommand::MoveTo { x: 0.0, y: 0.0 },
                PathCommand::LineTo { x: 10.0, y: 0.0 },
                PathCommand::LineTo { x: 10.0, y: 10.0 },
                PathCommand::LineTo { x: 0.0, y: 10.0 },
                PathCommand::ClosePath,
            ],
            fill: None, stroke: None, width_points: vec![],
            common: CommonProps::default(),
                    fill_gradient: None,
            stroke_gradient: None,
            stroke_brush: None,
            stroke_brush_overrides: None,
            fill_rule: crate::geometry::element::FillRule::NonZero,
        }));
        let ps = element_to_polygon_set(&sq, DEFAULT_PRECISION);
        assert_eq!(ps.len(), 1, "closed square path → 1 ring");
        let (min_x, min_y, max_x, max_y) = bbox_of_ring(&ps[0]);
        assert!((min_x - 0.0).abs() < 1e-6);
        assert!((min_y - 0.0).abs() < 1e-6);
        assert!((max_x - 10.0).abs() < 1e-6);
        assert!((max_y - 10.0).abs() < 1e-6);
    }

    #[test]
    fn compound_shape_with_path_operand_evaluates() {
        use crate::geometry::element::{PathCommand, PathElem};
        let sq = |ox: f64| Rc::new(Element::Path(PathElem {
            d: vec![
                PathCommand::MoveTo { x: ox, y: 0.0 },
                PathCommand::LineTo { x: ox + 10.0, y: 0.0 },
                PathCommand::LineTo { x: ox + 10.0, y: 10.0 },
                PathCommand::LineTo { x: ox, y: 10.0 },
                PathCommand::ClosePath,
            ],
            fill: None, stroke: None, width_points: vec![],
            common: CommonProps::default(),
                    fill_gradient: None,
            stroke_gradient: None,
            stroke_brush: None,
            stroke_brush_overrides: None,
            fill_rule: crate::geometry::element::FillRule::NonZero,
        }));
        let cs = CompoundShape {
            operation: CompoundOperation::Union,
            operands: vec![sq(0.0), sq(5.0)],
            fill: None, stroke: None, common: CommonProps::default(),
        };
        let ps = cs.evaluate(DEFAULT_PRECISION);
        // Union of two overlapping path-rects → 1 ring spanning
        // x ∈ [0, 15], y ∈ [0, 10].
        assert_eq!(ps.len(), 1);
        let (min_x, min_y, max_x, max_y) = bbox_of_ring(&ps[0]);
        assert!((min_x - 0.0).abs() < 1e-6);
        assert!((min_y - 0.0).abs() < 1e-6);
        assert!((max_x - 15.0).abs() < 1e-6);
        assert!((max_y - 10.0).abs() < 1e-6);
    }

    #[test]
    fn multi_subpath_path_yields_multi_ring_polygon_set() {
        use crate::geometry::element::{PathCommand, PathElem};
        // Two disjoint squares in one path.
        let p = Rc::new(Element::Path(PathElem {
            d: vec![
                PathCommand::MoveTo { x: 0.0, y: 0.0 },
                PathCommand::LineTo { x: 10.0, y: 0.0 },
                PathCommand::LineTo { x: 10.0, y: 10.0 },
                PathCommand::LineTo { x: 0.0, y: 10.0 },
                PathCommand::ClosePath,
                PathCommand::MoveTo { x: 20.0, y: 0.0 },
                PathCommand::LineTo { x: 30.0, y: 0.0 },
                PathCommand::LineTo { x: 30.0, y: 10.0 },
                PathCommand::LineTo { x: 20.0, y: 10.0 },
                PathCommand::ClosePath,
            ],
            fill: None, stroke: None, width_points: vec![],
            common: CommonProps::default(),
                    fill_gradient: None,
            stroke_gradient: None,
            stroke_brush: None,
            stroke_brush_overrides: None,
            fill_rule: crate::geometry::element::FillRule::NonZero,
        }));
        let ps = element_to_polygon_set(&p, DEFAULT_PRECISION);
        assert_eq!(ps.len(), 2, "two disjoint subpaths → 2 rings");
    }

    /// ROW 346 (spec's S4 §1): A CONTAINER'S REGION IS THE UNION OF ITS
    /// MEMBERS' REGIONS, AT EVERY DEPTH. A bare polygon set is read even-odd,
    /// so concatenating two overlapping members' rings CANCELS their overlap:
    /// a group {[0,100], [50,150]} read that way leaves [50,100] uncovered, and
    /// every boolean over it inherits the hole (S4's C2). The probe x = 75 sits
    /// in exactly that overlap; x = 25 and x = 125 are the control cells each
    /// covered by one member only, and x = 175 lies outside both.
    #[test]
    fn a_containers_region_is_the_union_of_its_members_at_every_depth() {
        use crate::algorithms::polygon_metrics::point_in_polygon_set;
        use crate::geometry::element::{GroupElem, LayerElem};
        let pair = || vec![rc_rect(0.0, 0.0, 100.0, 100.0), rc_rect(50.0, 0.0, 100.0, 100.0)];
        let group = Element::Group(GroupElem { children: pair(), ..Default::default() });
        let layer = Element::Layer(LayerElem { children: pair(), ..Default::default() });
        // Depth two: the overlapping pair one level down, plus a sibling.
        let nested = Element::Group(GroupElem {
            children: vec![
                Rc::new(Element::Group(GroupElem { children: pair(), ..Default::default() })),
                rc_rect(150.0, 0.0, 100.0, 100.0),
            ],
            ..Default::default()
        });
        for (label, elem, covered, uncovered) in [
            ("group", &group, &[25.0, 75.0, 125.0][..], &[175.0, -5.0][..]),
            ("layer", &layer, &[25.0, 75.0, 125.0][..], &[175.0, -5.0][..]),
            ("nested group", &nested, &[25.0, 75.0, 125.0, 200.0][..], &[255.0, -5.0][..]),
        ] {
            let ps = element_to_polygon_set(elem, DEFAULT_PRECISION);
            for &x in covered {
                assert!(point_in_polygon_set(&ps, (x, 50.0)),
                        "{label}: x = {x} is inside a member and must be covered; rings = {ps:?}");
            }
            for &x in uncovered {
                assert!(!point_in_polygon_set(&ps, (x, 50.0)),
                        "{label}: x = {x} is outside every member; rings = {ps:?}");
            }
        }
    }

    #[test]
    fn element_to_polygon_set_recurses_into_live() {
        let inner = Rc::new(Element::Live(LiveVariant::CompoundShape(CompoundShape {
            operation: CompoundOperation::Union,
            operands: vec![rc_rect(0.0, 0.0, 10.0, 10.0), rc_rect(5.0, 0.0, 10.0, 10.0)],
            fill: None, stroke: None, common: CommonProps::default(),
        })));
        let ps = element_to_polygon_set(&inner, DEFAULT_PRECISION);
        assert_eq!(ps.len(), 1, "nested compound shape evaluates to one ring");
        let (min_x, _, max_x, _) = bbox_of_ring(&ps[0]);
        assert!((min_x - 0.0).abs() < 1e-6);
        assert!((max_x - 15.0).abs() < 1e-6);
    }

    // --- ReferenceElem (REFERENCE_GRAPH.md Phase 1a) -------------------------

    /// A test resolver backed by an id→element map.
    struct MapResolver(std::collections::HashMap<String, Rc<Element>>);
    impl ElementResolver for MapResolver {
        fn resolve(&self, id: &ElementRef) -> Option<Rc<Element>> {
            self.0.get(&id.0).cloned()
        }
    }

    #[test]
    fn reference_evaluates_to_target_geometry() {
        let mut map = std::collections::HashMap::new();
        map.insert("r1".to_string(), rc_rect(0.0, 0.0, 10.0, 10.0));
        let resolver = MapResolver(map);
        let reference = ReferenceElem::new(ElementRef("r1".into()), CommonProps::default());
        let mut visiting = VisitSet::new();
        let ps = reference.evaluate_with(DEFAULT_PRECISION, &resolver, &mut visiting);
        assert_eq!(ps.len(), 1, "reference resolves to the target rect's ring");
        let (min_x, _, max_x, _) = bbox_of_ring(&ps[0]);
        assert!((min_x - 0.0).abs() < 1e-6);
        assert!((max_x - 10.0).abs() < 1e-6);
        // The cycle-guard set is left clean after a successful resolve.
        assert!(visiting.is_empty());
    }

    #[test]
    fn dangling_reference_evaluates_empty() {
        let reference = ReferenceElem::new(ElementRef("missing".into()), CommonProps::default());
        let mut visiting = VisitSet::new();
        let ps = reference.evaluate_with(DEFAULT_PRECISION, &NullResolver, &mut visiting);
        assert!(ps.is_empty(), "dangling reference evaluates to empty, never panics");
    }

    // --- RecordedElem (RECORDED_ELEMENTS.md — history-based provenance) ------

    fn recorded_op(op: &str, params: serde_json::Value) -> PrimitiveOp {
        PrimitiveOp { op: op.to_string(), params, targets: Vec::new() }
    }

    #[test]
    fn recorded_replays_copy_translate_and_re_derives_when_input_changes() {
        // Recipe: copy the input "eye", then translate that derived copy +50x.
        // The derived copy is the recorded element's output; editing the source
        // eye must re-derive it live.
        let recipe = vec![
            recorded_op("copy", serde_json::json!({"from": ["eye"], "dx": 0.0, "dy": 0.0})),
            recorded_op("translate", serde_json::json!({"ids": ["$0"], "dx": 50.0, "dy": 0.0})),
        ];
        let mut common = CommonProps::default();
        common.id = Some("rec".into());
        let recorded = RecordedElem::new(recipe, vec![ElementRef("eye".into())], common);

        // Source eye at (0,0,10,10) → derived copy translated +50 → bbox [50,60].
        let mut map = std::collections::HashMap::new();
        map.insert("eye".to_string(), rc_rect(0.0, 0.0, 10.0, 10.0));
        let mut visiting = VisitSet::new();
        let ps = recorded.evaluate_with(DEFAULT_PRECISION, &MapResolver(map), &mut visiting);
        assert_eq!(ps.len(), 1, "one derived output element");
        let (min_x, _, max_x, _) = bbox_of_ring(&ps[0]);
        assert!((min_x - 50.0).abs() < 1e-6 && (max_x - 60.0).abs() < 1e-6);

        // Edit the source eye (move to x=100) → the derived copy follows.
        let mut map2 = std::collections::HashMap::new();
        map2.insert("eye".to_string(), rc_rect(100.0, 0.0, 10.0, 10.0));
        let mut visiting2 = VisitSet::new();
        let ps2 = recorded.evaluate_with(DEFAULT_PRECISION, &MapResolver(map2), &mut visiting2);
        let (min_x2, _, max_x2, _) = bbox_of_ring(&ps2[0]);
        assert!((min_x2 - 150.0).abs() < 1e-6 && (max_x2 - 160.0).abs() < 1e-6,
            "derived copy re-derived against the edited source");
    }

    /// ROW 349, row 346's sibling: a recorded element's region is the UNION
    /// of its derived outputs. Two copies of a 10-wide rect, the second
    /// shifted +5, overlap on [5,10]. Concatenating their rings under the
    /// bare even-odd reading cancels that band, so the live element would
    /// render a hole that its two expanded elements do not have. x = 7.5 is
    /// the overlap; x = 2.5 and x = 12.5 are the cells one copy covers alone;
    /// x = 17.5 is outside both.
    #[test]
    fn a_recorded_elements_region_is_the_union_of_its_outputs() {
        use crate::algorithms::polygon_metrics::point_in_polygon_set;
        let recipe = vec![
            recorded_op("copy", serde_json::json!({"from": ["eye"], "dx": 0.0, "dy": 0.0})),
            recorded_op("copy", serde_json::json!({"from": ["eye"], "dx": 5.0, "dy": 0.0})),
        ];
        let recorded = RecordedElem::new(recipe, vec![ElementRef("eye".into())], CommonProps::default());
        let mut map = std::collections::HashMap::new();
        map.insert("eye".to_string(), rc_rect(0.0, 0.0, 10.0, 10.0));
        let mut visiting = VisitSet::new();
        let ps = recorded.evaluate_with(DEFAULT_PRECISION, &MapResolver(map), &mut visiting);
        for x in [2.5, 7.5, 12.5] {
            assert!(point_in_polygon_set(&ps, (x, 5.0)),
                    "x = {x} is inside a derived copy and must be covered; rings = {ps:?}");
        }
        assert!(!point_in_polygon_set(&ps, (17.5, 5.0)), "x = 17.5 is outside both copies");
    }

    #[test]
    fn recorded_dangling_input_evaluates_empty() {
        let recipe = vec![recorded_op("copy", serde_json::json!({"from": ["x"], "dx": 0.0, "dy": 0.0}))];
        let recorded = RecordedElem::new(recipe, vec![ElementRef("x".into())], CommonProps::default());
        let mut visiting = VisitSet::new();
        let ps = recorded.evaluate_with(DEFAULT_PRECISION, &NullResolver, &mut visiting);
        assert!(ps.is_empty(), "dangling input evaluates empty, never panics");
    }

    #[test]
    fn recorded_live_variant_round_trips_and_serializes() {
        // RecordedElem as a real LiveVariant in a document: it survives the
        // binary codec round-trip and serializes the recorded kind + recipe via
        // test_json (Document is not PartialEq, so compare the canonical JSON).
        use crate::document::document::Document;
        use crate::geometry::binary::{binary_to_document, document_to_binary};
        use crate::geometry::element::LayerElem;
        use crate::geometry::test_json::document_to_test_json;

        let recipe = vec![
            recorded_op("copy", serde_json::json!({"from": ["eye"], "dx": 0.0, "dy": 0.0})),
            recorded_op("translate", serde_json::json!({"ids": ["$0"], "dx": 50.0, "dy": 0.0})),
        ];
        let mut common = CommonProps::default();
        common.id = Some("rec".into());
        let rec = RecordedElem::new(recipe, vec![ElementRef("eye".into())], common);
        let layer = Element::Layer(LayerElem {
            children: vec![Rc::new(Element::Live(LiveVariant::Recorded(rec)))],
            isolated_blending: false,
            knockout_group: false,
            common: CommonProps::default(),
            color: None,
        });
        // No artboards, so the round-trip comparison isolates the recorded
        // element (the default artboard's minted id is unrelated noise here).
        let doc = Document { layers: vec![layer], artboards: vec![], ..Document::default() };

        let json = document_to_test_json(&doc);
        assert!(json.contains("\"kind\":\"recorded\""), "serializes kind=recorded");
        assert!(json.contains("\"inputs\":[\"eye\"]"), "serializes the input ids");
        assert!(json.contains("\"op\":\"copy\""), "serializes the recipe ops");

        let bytes = document_to_binary(&doc, false);
        let back = binary_to_document(&bytes).unwrap();
        assert_eq!(document_to_test_json(&back), json,
            "recorded element survives the binary round-trip");
    }

    #[test]
    fn generated_live_variant_round_trips_and_serializes() {
        // GeneratedElem as a real LiveVariant in a document: it survives the
        // test_json and binary round-trips and serializes kind=generated +
        // concept + params (CONCEPTS.md §6).
        use crate::document::document::Document;
        use crate::geometry::binary::{binary_to_document, document_to_binary};
        use crate::geometry::element::LayerElem;
        use crate::geometry::test_json::{document_to_test_json, test_json_to_document};

        let mut common = CommonProps::default();
        common.id = Some("poly1".into());
        let ge = GeneratedElem::new(
            "regular_polygon".into(),
            serde_json::json!({"sides": 6, "radius": 50}),
            common,
        );
        let layer = Element::Layer(LayerElem {
            children: vec![Rc::new(Element::Live(LiveVariant::Generated(ge)))],
            isolated_blending: false,
            knockout_group: false,
            common: CommonProps::default(),
            color: None,
        });
        let doc = Document { layers: vec![layer], artboards: vec![], ..Document::default() };

        let json = document_to_test_json(&doc);
        assert!(json.contains("\"kind\":\"generated\""), "serializes kind=generated");
        assert!(json.contains("\"concept\":\"regular_polygon\""), "serializes the concept id");
        assert!(json.contains("\"params\""), "serializes the params");

        // test_json round-trip (parse → emit is byte-identical).
        let back = test_json_to_document(&json);
        assert_eq!(document_to_test_json(&back), json,
            "generated element survives the test_json round-trip");

        // binary round-trip.
        let bytes = document_to_binary(&doc, false);
        let back_bin = binary_to_document(&bytes).unwrap();
        assert_eq!(document_to_test_json(&back_bin), json,
            "generated element survives the binary round-trip");
    }

    #[test]
    fn generated_evaluates_via_concept_resolver() {
        // A resolver supplying one concept generator; the Generated element
        // evaluates through it to the concept's geometry (registry → generator →
        // points). With no concept (NullResolver) it evaluates empty, never panics.
        struct OneConcept;
        impl ElementResolver for OneConcept {
            fn resolve(&self, _id: &ElementRef) -> Option<Rc<Element>> { None }
            fn resolve_concept(&self, id: &str) -> Option<ConceptDef> {
                if id == "regular_polygon" {
                    Some(ConceptDef {
                        generator: "map(range(0, param.sides), fun i -> \
                            let a = 360 * i / param.sides in \
                            [param.radius * cos(a), param.radius * sin(a)])".into(),
                        closed: true,
                    })
                } else {
                    None
                }
            }
        }

        let ge = GeneratedElem::new(
            "regular_polygon".into(),
            serde_json::json!({"sides": 4, "radius": 10}),
            CommonProps::default(),
        );
        let mut visiting = VisitSet::new();
        let ps = ge.evaluate_with(1.0, &OneConcept, &mut visiting);
        assert_eq!(ps.len(), 1, "one ring");
        assert_eq!(ps[0].len(), 4, "a square has 4 vertices");
        assert!((ps[0][0].0 - 10.0).abs() < 1e-9 && ps[0][0].1.abs() < 1e-9,
            "first vertex on +x at radius 10");

        // Unknown concept (NullResolver) → empty, no panic.
        let mut v2 = VisitSet::new();
        assert!(ge.evaluate_with(1.0, &NullResolver, &mut v2).is_empty());
    }

    #[test]
    fn capture_recipe_normalizes_select_copy_move_to_input_addressed() {
        // A captured journal segment ("watch what I did"): select the eye, copy
        // it, move the copy. select_rect carries its resolved targets (the
        // selected ids), as the op-capture path will populate.
        let segment = vec![
            PrimitiveOp { op: "select_rect".into(), params: serde_json::json!({}), targets: vec!["eye".into()] },
            recorded_op("copy_selection", serde_json::json!({"dx": 0.0, "dy": 0.0})),
            recorded_op("move_selection", serde_json::json!({"dx": 50.0, "dy": 0.0})),
        ];
        let (recipe, inputs) = capture_recipe(&segment);

        // Normalized to the input-addressed recipe; the read element is the input.
        assert_eq!(inputs, vec!["eye".to_string()]);
        assert_eq!(recipe.len(), 2);
        assert_eq!(recipe[0].op, "copy");
        assert_eq!(recipe[0].params["from"], serde_json::json!(["eye"]));
        assert_eq!(recipe[1].op, "translate");
        assert_eq!(recipe[1].params["ids"], serde_json::json!(["$0"]),
            "the move targets the produced copy, not the input");

        // The captured recipe replays + re-derives like the hand-built one.
        let mut common = CommonProps::default();
        common.id = Some("rec".into());
        let recorded = RecordedElem::new(
            recipe, inputs.into_iter().map(ElementRef).collect(), common);
        let mut map = std::collections::HashMap::new();
        map.insert("eye".to_string(), rc_rect(0.0, 0.0, 10.0, 10.0));
        let mut visiting = VisitSet::new();
        let ps = recorded.evaluate_with(DEFAULT_PRECISION, &MapResolver(map), &mut visiting);
        assert_eq!(ps.len(), 1);
        let (min_x, _, max_x, _) = bbox_of_ring(&ps[0]);
        assert!((min_x - 50.0).abs() < 1e-6 && (max_x - 60.0).abs() < 1e-6,
            "the captured recipe replays to the demonstrated output");
    }

    #[test]
    fn capture_recipe_passes_through_id_primary_segment_no_selection_dep() {
        // OP_LOG.md §5 Fork 4 / 3c-1: an id-primary journal segment captures as a
        // PASS-THROUGH — every operand id is read from the op PARAMS, never from a
        // select op's selection-resolved `targets` (note targets is EMPTY here, so
        // a capture that read targets would produce an empty recipe). select_by_ids
        // sets the working set; copy_by_ids → copy{from}; move_by_ids → translate
        // on the produced $0 handle.
        let segment = vec![
            PrimitiveOp { op: "select_by_ids".into(),
                params: serde_json::json!({"ids": ["eye"]}), targets: vec![] },
            recorded_op("copy_by_ids", serde_json::json!({"from": ["eye"], "dx": 0.0, "dy": 0.0})),
            recorded_op("move_by_ids", serde_json::json!({"ids": [], "dx": 50.0, "dy": 0.0})),
        ];
        let (recipe, inputs) = capture_recipe(&segment);

        // Operands came from params (targets was empty), so the recipe is non-empty.
        assert_eq!(inputs, vec!["eye".to_string()]);
        assert_eq!(recipe.len(), 2);
        assert_eq!(recipe[0].op, "copy");
        assert_eq!(recipe[0].params["from"], serde_json::json!(["eye"]));
        assert_eq!(recipe[1].op, "translate");
        assert_eq!(recipe[1].params["ids"], serde_json::json!(["$0"]),
            "the move targets the produced copy handle, not the id-less copy");

        // The captured recipe replays + re-derives identically to the
        // selection-relative capture (proving the two capture forms agree).
        let mut common = CommonProps::default();
        common.id = Some("rec".into());
        let recorded = RecordedElem::new(
            recipe, inputs.into_iter().map(ElementRef).collect(), common);
        let mut map = std::collections::HashMap::new();
        map.insert("eye".to_string(), rc_rect(0.0, 0.0, 10.0, 10.0));
        let mut visiting = VisitSet::new();
        let ps = recorded.evaluate_with(DEFAULT_PRECISION, &MapResolver(map), &mut visiting);
        assert_eq!(ps.len(), 1);
        let (min_x, _, max_x, _) = bbox_of_ring(&ps[0]);
        assert!((min_x - 50.0).abs() < 1e-6 && (max_x - 60.0).abs() < 1e-6,
            "the id-primary captured recipe replays to the demonstrated output");
    }

    #[test]
    fn capture_recipe_id_primary_bare_move_reads_ids_from_params() {
        // A bare id-primary move (no preceding copy): the working set is the op's
        // own `ids` PARAM, so translate operates on the named input directly.
        let segment = vec![
            PrimitiveOp { op: "select_by_ids".into(),
                params: serde_json::json!({"ids": ["eye"]}), targets: vec![] },
            recorded_op("move_by_ids", serde_json::json!({"ids": ["eye"], "dx": 50.0, "dy": 0.0})),
        ];
        let (recipe, inputs) = capture_recipe(&segment);
        assert_eq!(inputs, vec!["eye".to_string()]);
        assert_eq!(recipe.len(), 1);
        assert_eq!(recipe[0].op, "translate");
        assert_eq!(recipe[0].params["ids"], serde_json::json!(["eye"]),
            "a bare id-primary move translates the named input directly");
    }

    #[test]
    fn reference_cycle_breaks_to_empty() {
        // Resolver where id "a" resolves to a reference back to "a" — a
        // self-cycle. The threaded visited-set must break it.
        struct CycleResolver;
        impl ElementResolver for CycleResolver {
            fn resolve(&self, id: &ElementRef) -> Option<Rc<Element>> {
                if id.0 == "a" {
                    Some(Rc::new(Element::Live(LiveVariant::Reference(
                        ReferenceElem::new(ElementRef("a".into()), CommonProps::default()),
                    ))))
                } else {
                    None
                }
            }
        }
        let reference = ReferenceElem::new(ElementRef("a".into()), CommonProps::default());
        let mut visiting = VisitSet::new();
        let ps = reference.evaluate_with(DEFAULT_PRECISION, &CycleResolver, &mut visiting);
        assert!(ps.is_empty(), "reference cycle breaks to empty, no infinite recursion");
        assert!(visiting.is_empty(), "cycle-guard set is restored after evaluation");
    }

    #[test]
    fn reference_reports_its_target_as_dependency() {
        let reference = ReferenceElem::new(ElementRef("t".into()), CommonProps::default());
        assert_eq!(reference.dependencies(), vec![ElementRef("t".into())]);
        assert!(reference.children().is_empty());
    }

    // --- Symbols P4: the instance `transform` field (SYMBOLS.md §4 / Fork F2) -

    #[test]
    fn reference_instance_transform_scales_target_geometry() {
        // A reference whose instance `transform` is scale(2,2), targeting a
        // 10x10 rect at the origin, evaluates to the rect geometry scaled 2x
        // (a 20x20 ring). The instance transform is applied to every point of
        // the resolved PolygonSet (composition: instance.transform ∘ geometry).
        use crate::geometry::element::Transform;
        let mut map = std::collections::HashMap::new();
        map.insert("r1".to_string(), rc_rect(0.0, 0.0, 10.0, 10.0));
        let resolver = MapResolver(map);
        let mut reference = ReferenceElem::new(ElementRef("r1".into()), CommonProps::default());
        reference.transform = Some(Transform::scale(2.0, 2.0));
        let mut visiting = VisitSet::new();
        let scaled = reference.evaluate_with(DEFAULT_PRECISION, &resolver, &mut visiting);

        // Unscaled reference for comparison.
        let plain = ReferenceElem::new(ElementRef("r1".into()), CommonProps::default());
        let mut visiting2 = VisitSet::new();
        let mut map2 = std::collections::HashMap::new();
        map2.insert("r1".to_string(), rc_rect(0.0, 0.0, 10.0, 10.0));
        let resolver2 = MapResolver(map2);
        let unscaled = plain.evaluate_with(DEFAULT_PRECISION, &resolver2, &mut visiting2);

        assert_eq!(scaled.len(), unscaled.len(), "same ring count, just scaled");
        let (sminx, sminy, smaxx, smaxy) = bbox_of_ring(&scaled[0]);
        let (uminx, uminy, umaxx, umaxy) = bbox_of_ring(&unscaled[0]);
        assert!((sminx - uminx * 2.0).abs() < 1e-6);
        assert!((sminy - uminy * 2.0).abs() < 1e-6);
        assert!((smaxx - umaxx * 2.0).abs() < 1e-6);
        assert!((smaxy - umaxy * 2.0).abs() < 1e-6);
        // Concretely: the 10x10 rect at origin scales to a 20x20 box.
        assert!((sminx - 0.0).abs() < 1e-6 && (sminy - 0.0).abs() < 1e-6);
        assert!((smaxx - 20.0).abs() < 1e-6 && (smaxy - 20.0).abs() < 1e-6);
        assert!(visiting.is_empty());
    }

    #[test]
    fn reference_none_instance_transform_leaves_eval_unchanged() {
        // The default instance transform is None; eval is byte-identical to the
        // resolved target geometry (no transform applied, no double-apply).
        let mut map = std::collections::HashMap::new();
        map.insert("r1".to_string(), rc_rect(0.0, 0.0, 10.0, 10.0));
        let resolver = MapResolver(map);
        let reference = ReferenceElem::new(ElementRef("r1".into()), CommonProps::default());
        assert!(reference.transform.is_none(), "instance transform defaults to None");
        let mut visiting = VisitSet::new();
        let via_ref = reference.evaluate_with(DEFAULT_PRECISION, &resolver, &mut visiting);
        // Equal to evaluating the target rect directly.
        let direct = element_to_polygon_set(
            &Element::Rect(crate::geometry::element::RectElem {
                x: 0.0, y: 0.0, width: 10.0, height: 10.0, rx: 0.0, ry: 0.0,
                fill: None, stroke: None, common: CommonProps::default(),
                fill_gradient: None, stroke_gradient: None,
            }),
            DEFAULT_PRECISION);
        assert_eq!(via_ref, direct,
            "None instance transform leaves the resolved geometry unchanged");
    }

    // --- Symbols P1: an instance resolves a master from doc.symbols ----------

    #[test]
    fn instance_resolves_to_master_geometry_from_symbols() {
        // SYMBOLS.md §10 RESOLVE gate: the symbols_basic doc — ONE master rect
        // (id "m1") in doc.symbols and ONE instance (a ReferenceElem id "i1"
        // targeting "m1") in a layer. A resolver that indexes doc.symbols (as
        // canvas::render::register_ref_index does) makes the instance evaluate
        // to the master's geometry — non-empty and equal to the rect's polygon
        // set. This is the whole point of the off-canvas store: masters are
        // resolvable but never in `layers`.
        use crate::document::document::Document;
        use crate::geometry::element::RectElem;

        let master_rect = RectElem {
            x: 9.0, y: 18.0, width: 27.0, height: 36.0, rx: 0.0, ry: 0.0,
            fill: None, stroke: None,
            common: CommonProps { id: Some("m1".into()), ..Default::default() },
            fill_gradient: None, stroke_gradient: None,
        };
        let mut doc = Document::default();
        doc.symbols = vec![Element::Rect(master_rect.clone())];
        // The instance lives in a layer, off the master.
        doc.layers[0].children_mut().unwrap().push(Rc::new(Element::Live(
            LiveVariant::Reference(ReferenceElem::new(
                ElementRef("m1".into()),
                CommonProps { id: Some("i1".into()), ..Default::default() },
            )),
        )));

        // Build an id->element index over doc.symbols (the symbols half of
        // register_ref_index): a master's OWN id is the target.
        let mut map = std::collections::HashMap::new();
        for m in &doc.symbols {
            if let Some(id) = &m.common().id {
                map.insert(id.clone(), Rc::new(m.clone()));
            }
        }
        let resolver = MapResolver(map);

        // Pull the instance out of the layer and evaluate it.
        let instance = doc.layers[0].children().unwrap().last().unwrap().clone();
        let mut visiting = VisitSet::new();
        let resolved = element_to_polygon_set_with(
            &instance, DEFAULT_PRECISION, &resolver, &mut visiting);

        // Non-empty, and equal to evaluating the master rect directly.
        assert!(!resolved.is_empty(), "instance must resolve to the master geometry");
        let master_ps = element_to_polygon_set(
            &Element::Rect(master_rect), DEFAULT_PRECISION);
        assert_eq!(resolved, master_ps,
            "resolved instance geometry must equal the master rect's polygon set");
        assert!(visiting.is_empty(), "cycle-guard set restored after resolve");
    }

    // --- Phase 4c: reference-geometry recompute cache ------------------------
    //
    // RUST-ONLY perf cache. No behavior change: every assertion below pins
    // eval RESULTS against a fresh `element_to_polygon_set_with`, while
    // additionally checking the cache STATE (Pure / HasRefs / absent) so the
    // caching itself is observable. The debug-assert gate inside the lookup
    // (`cached == fresh`) also fires on every Pure hit in these tests.

    /// A resolver whose backing map can be mutated between evaluations so a
    /// test can simulate an edit to the target (new `Rc`, hence new ptr).
    struct CellResolver(std::cell::RefCell<std::collections::HashMap<String, Rc<Element>>>);
    impl ElementResolver for CellResolver {
        fn resolve(&self, id: &ElementRef) -> Option<Rc<Element>> {
            self.0.borrow().get(&id.0).cloned()
        }
    }
    impl CellResolver {
        fn new() -> Self {
            Self(std::cell::RefCell::new(std::collections::HashMap::new()))
        }
        fn set(&self, id: &str, elem: Rc<Element>) {
            self.0.borrow_mut().insert(id.to_string(), elem);
        }
    }

    /// Evaluate the target the cache would obtain, threading a fresh visit set
    /// so the comparison oracle is independent of cache state.
    fn fresh_target_geom(target: &Rc<Element>, precision: f64, resolver: &dyn ElementResolver)
        -> PolygonSet
    {
        let mut v = VisitSet::new();
        element_to_polygon_set_with(target, precision, resolver, &mut v)
    }

    #[test]
    fn subtree_has_reference_detects_nested_reference() {
        // A bare rect has no reference.
        let rect = rc_rect(0.0, 0.0, 10.0, 10.0);
        assert!(!subtree_has_reference(&rect));

        // A group of rects has no reference.
        let group = Rc::new(Element::Group(crate::geometry::element::GroupElem {
            children: vec![rc_rect(0.0, 0.0, 5.0, 5.0), rc_rect(5.0, 0.0, 5.0, 5.0)],
            common: CommonProps::default(),
            ..Default::default()
        }));
        assert!(!subtree_has_reference(&group));

        // A group containing a reference DOES have one (the stale hazard).
        let group_with_ref = Rc::new(Element::Group(crate::geometry::element::GroupElem {
            children: vec![
                rc_rect(0.0, 0.0, 5.0, 5.0),
                Rc::new(Element::Live(LiveVariant::Reference(ReferenceElem::new(
                    ElementRef("x".into()), CommonProps::default())))),
            ],
            common: CommonProps::default(),
            ..Default::default()
        }));
        assert!(subtree_has_reference(&group_with_ref));

        // A compound shape whose operand is a reference also has one.
        let compound_with_ref = Rc::new(Element::Live(LiveVariant::CompoundShape(CompoundShape {
            operation: CompoundOperation::Union,
            operands: vec![
                rc_rect(0.0, 0.0, 5.0, 5.0),
                Rc::new(Element::Live(LiveVariant::Reference(ReferenceElem::new(
                    ElementRef("x".into()), CommonProps::default())))),
            ],
            fill: None, stroke: None, common: CommonProps::default(),
        })));
        assert!(subtree_has_reference(&compound_with_ref));
    }

    #[test]
    fn pure_target_reference_is_cached_and_second_eval_hits() {
        // (a) A pure-geometry target (a plain rect) referenced by an instance:
        // first eval populates a Pure entry; a second eval at the same
        // generation + same target ptr reuses the cached geometry (gate
        // confirms cached == fresh) and the RESULT equals a fresh eval.
        clear_recompute_cache_for_test();
        set_recompute_cache_generation(7);

        let resolver = CellResolver::new();
        resolver.set("r1", rc_rect(0.0, 0.0, 10.0, 10.0));
        let reference = ReferenceElem::new(ElementRef("r1".into()), CommonProps::default());

        // Before any eval: no entry.
        assert!(recompute_cache_state_for_test("r1", DEFAULT_PRECISION).is_none());

        let mut v1 = VisitSet::new();
        let first = reference.evaluate_with(DEFAULT_PRECISION, &resolver, &mut v1);

        // After first eval: a Pure entry exists.
        assert_eq!(recompute_cache_state_for_test("r1", DEFAULT_PRECISION),
                   Some(CacheState::Pure));

        // Result equals a fresh eval of the resolved target.
        let target = resolver.resolve(&ElementRef("r1".into())).unwrap();
        assert_eq!(first, fresh_target_geom(&target, DEFAULT_PRECISION, &resolver));

        // Second eval hits the cache (gate fires: cached == fresh) and the
        // result is identical.
        let mut v2 = VisitSet::new();
        let second = reference.evaluate_with(DEFAULT_PRECISION, &resolver, &mut v2);
        assert_eq!(first, second, "second eval reuses cached geometry, same result");
        assert_eq!(recompute_cache_state_for_test("r1", DEFAULT_PRECISION),
                   Some(CacheState::Pure));
    }

    #[test]
    fn editing_target_new_generation_re_evaluates_no_stale() {
        // (b) Editing the target bumps the model generation; the epoch clears
        // the cache so the next eval recomputes against the NEW target. No
        // stale geometry survives.
        clear_recompute_cache_for_test();
        set_recompute_cache_generation(1);

        let resolver = CellResolver::new();
        resolver.set("r1", rc_rect(0.0, 0.0, 10.0, 10.0));
        let reference = ReferenceElem::new(ElementRef("r1".into()), CommonProps::default());

        let mut v1 = VisitSet::new();
        let before = reference.evaluate_with(DEFAULT_PRECISION, &resolver, &mut v1);
        let (_, _, bmaxx, _) = bbox_of_ring(&before[0]);
        assert!((bmaxx - 10.0).abs() < 1e-6);
        assert_eq!(recompute_cache_state_for_test("r1", DEFAULT_PRECISION),
                   Some(CacheState::Pure));

        // Edit: replace the target with a larger rect (a fresh Rc → new ptr)
        // AND advance the generation, as a real edit would.
        resolver.set("r1", rc_rect(0.0, 0.0, 40.0, 40.0));
        set_recompute_cache_generation(2);
        // The epoch bump cleared the cache.
        assert!(recompute_cache_state_for_test("r1", DEFAULT_PRECISION).is_none());

        let mut v2 = VisitSet::new();
        let after = reference.evaluate_with(DEFAULT_PRECISION, &resolver, &mut v2);
        let (_, _, amaxx, _) = bbox_of_ring(&after[0]);
        assert!((amaxx - 40.0).abs() < 1e-6, "re-evaluated against the EDITED target");
        // And it equals a fresh eval of the new target (no stale).
        let target = resolver.resolve(&ElementRef("r1".into())).unwrap();
        assert_eq!(after, fresh_target_geom(&target, DEFAULT_PRECISION, &resolver));
    }

    #[test]
    fn ref_containing_target_is_not_cached_and_tracks_nested_edits() {
        // (c) A target that CONTAINS a nested reference must NOT be cached as
        // Pure (its geometry depends on the nested target, which can change
        // with the same outer Rc ptr). It records HasRefs and re-resolves
        // fresh each time. We then change the NESTED target's geometry WITHOUT
        // bumping the generation; because the outer target is uncached, the
        // change is reflected — the stale-nested-ref hazard does NOT occur.
        clear_recompute_cache_for_test();
        set_recompute_cache_generation(5);

        let resolver = CellResolver::new();
        // Nested leaf target "x" — a 10x10 rect.
        resolver.set("x", rc_rect(0.0, 0.0, 10.0, 10.0));
        // Outer target "g" — a GROUP containing a reference to "x". Its Rc
        // never changes below, but its geometry depends on "x".
        let group_referencing_x = Rc::new(Element::Group(crate::geometry::element::GroupElem {
            children: vec![Rc::new(Element::Live(LiveVariant::Reference(
                ReferenceElem::new(ElementRef("x".into()), CommonProps::default()))))],
            common: CommonProps::default(),
            ..Default::default()
        }));
        resolver.set("g", group_referencing_x);

        // An instance pointing at the ref-containing target "g".
        let outer_ref = ReferenceElem::new(ElementRef("g".into()), CommonProps::default());

        let mut v1 = VisitSet::new();
        let first = outer_ref.evaluate_with(DEFAULT_PRECISION, &resolver, &mut v1);
        // The outer target was recorded as HasRefs (NOT cached as Pure).
        assert_eq!(recompute_cache_state_for_test("g", DEFAULT_PRECISION),
                   Some(CacheState::HasRefs));
        let (_, _, fmaxx, _) = bbox_of_ring(&first[0]);
        assert!((fmaxx - 10.0).abs() < 1e-6);

        // Mutate the NESTED target "x" WITHOUT bumping the generation. (This
        // is the stale hazard a (target_id, Rc::as_ptr) Pure cache on "g"
        // would suffer: "g"'s ptr is unchanged.)
        resolver.set("x", rc_rect(0.0, 0.0, 30.0, 30.0));

        let mut v2 = VisitSet::new();
        let second = outer_ref.evaluate_with(DEFAULT_PRECISION, &resolver, &mut v2);
        let (_, _, smaxx, _) = bbox_of_ring(&second[0]);
        assert!((smaxx - 30.0).abs() < 1e-6,
            "ref-containing target re-resolves: nested edit is reflected, not stale");
        // Still HasRefs, never promoted to Pure.
        assert_eq!(recompute_cache_state_for_test("g", DEFAULT_PRECISION),
                   Some(CacheState::HasRefs));
        // Equals a fresh eval of the (unchanged-ptr) outer target.
        let target = resolver.resolve(&ElementRef("g".into())).unwrap();
        assert_eq!(second, fresh_target_geom(&target, DEFAULT_PRECISION, &resolver));
    }

    #[test]
    fn instance_transform_composes_on_top_of_cached_pure_geometry() {
        // (d) The per-reference instance transform is applied AFTER the
        // (shared, cached) target geometry. A plain instance caches the
        // untransformed target; a scaled instance of the SAME target reuses
        // that cached geometry and applies its own transform on top.
        clear_recompute_cache_for_test();
        set_recompute_cache_generation(9);

        let resolver = CellResolver::new();
        resolver.set("r1", rc_rect(0.0, 0.0, 10.0, 10.0));

        // Plain instance populates the Pure cache with UNTRANSFORMED geometry.
        let plain = ReferenceElem::new(ElementRef("r1".into()), CommonProps::default());
        let mut v1 = VisitSet::new();
        let plain_ps = plain.evaluate_with(DEFAULT_PRECISION, &resolver, &mut v1);
        assert_eq!(recompute_cache_state_for_test("r1", DEFAULT_PRECISION),
                   Some(CacheState::Pure));
        let (_, _, pmaxx, pmaxy) = bbox_of_ring(&plain_ps[0]);
        assert!((pmaxx - 10.0).abs() < 1e-6 && (pmaxy - 10.0).abs() < 1e-6);

        // Scaled instance of the SAME target: hits the cached (untransformed)
        // geometry, then applies scale(2,2) on top.
        let mut scaled = ReferenceElem::new(ElementRef("r1".into()), CommonProps::default());
        scaled.transform = Some(crate::geometry::element::Transform::scale(2.0, 2.0));
        let mut v2 = VisitSet::new();
        let scaled_ps = scaled.evaluate_with(DEFAULT_PRECISION, &resolver, &mut v2);
        let (sminx, sminy, smaxx, smaxy) = bbox_of_ring(&scaled_ps[0]);
        assert!((sminx - 0.0).abs() < 1e-6 && (sminy - 0.0).abs() < 1e-6);
        assert!((smaxx - 20.0).abs() < 1e-6 && (smaxy - 20.0).abs() < 1e-6,
            "instance transform composes on top of the cached target geometry");

        // The cache still holds the UNTRANSFORMED geometry (Pure), shared.
        assert_eq!(recompute_cache_state_for_test("r1", DEFAULT_PRECISION),
                   Some(CacheState::Pure));
        // And the scaled result equals applying the transform to a fresh eval.
        let target = resolver.resolve(&ElementRef("r1".into())).unwrap();
        let fresh = fresh_target_geom(&target, DEFAULT_PRECISION, &resolver);
        let t = crate::geometry::element::Transform::scale(2.0, 2.0);
        let fresh_scaled: PolygonSet = fresh.into_iter()
            .map(|ring| ring.into_iter().map(|(x, y)| t.apply_point(x, y)).collect())
            .collect();
        assert_eq!(scaled_ps, fresh_scaled);
    }

    #[test]
    fn cache_keys_on_precision_so_two_render_passes_dont_collide() {
        // The two render passes use different precision (fill precision vs
        // DEFAULT_PRECISION). The cache key includes precision, so a circle
        // target tessellated at one precision never serves a request at
        // another precision (which would be a wrong-detail result).
        clear_recompute_cache_for_test();
        set_recompute_cache_generation(3);

        let resolver = CellResolver::new();
        resolver.set("c1", Rc::new(Element::Ellipse(crate::geometry::element::EllipseElem {
            cx: 0.0, cy: 0.0, rx: 100.0, ry: 100.0,
            fill: None, stroke: None, common: CommonProps::default(),
            fill_gradient: None, stroke_gradient: None,
        })));
        let reference = ReferenceElem::new(ElementRef("c1".into()), CommonProps::default());

        let coarse = 1.0;
        let fine = 0.01;

        let mut v1 = VisitSet::new();
        let ps_coarse = reference.evaluate_with(coarse, &resolver, &mut v1);
        let mut v2 = VisitSet::new();
        let ps_fine = reference.evaluate_with(fine, &resolver, &mut v2);

        // Distinct precisions tessellate to distinct ring lengths — they must
        // not have served each other from one cache slot.
        assert_ne!(ps_coarse[0].len(), ps_fine[0].len(),
            "different precision must produce different tessellation");
        // Both keys are live in the cache simultaneously.
        assert_eq!(recompute_cache_state_for_test("c1", coarse), Some(CacheState::Pure));
        assert_eq!(recompute_cache_state_for_test("c1", fine), Some(CacheState::Pure));

        // Each equals its own fresh eval.
        let target = resolver.resolve(&ElementRef("c1".into())).unwrap();
        assert_eq!(ps_coarse, fresh_target_geom(&target, coarse, &resolver));
        assert_eq!(ps_fine, fresh_target_geom(&target, fine, &resolver));
    }
    /// THE ABA HAZARD, MADE FALSIFIABLE.
    ///
    /// The cache validates a `Pure` entry by comparing `Rc::as_ptr(target)`
    /// against the pointer it stored. A raw address is only an identity while
    /// the thing it addresses is alive: drop the target, allocate a different
    /// element of the same size, and the allocator may hand back the same
    /// address -- at which point the guard passes and stale geometry is served.
    ///
    /// That is not theoretical. It is what reddened main's Windows lane at
    /// HEAD: inside `svg_roundtrip_all_fixtures`, `symbols_basic`'s `m1` rect
    /// is dropped and `locked_all_kinds`' DIFFERENT `m1` rect lands on the same
    /// address. Measured on mac at 2 failures in 200 full runs; on the Windows
    /// lane, both runs that ever reached the step.
    ///
    /// The repair keeps the target ALIVE inside the entry, so its address
    /// cannot be reused while the entry that names it exists. This test asserts
    /// exactly that property, and it is deterministic in both directions:
    /// before the repair the address is reused within a few thousand tries;
    /// after it, reuse is impossible rather than merely unlikely.
    #[test]
    fn a_cached_targets_address_is_never_reused_by_a_different_element() {
        clear_recompute_cache_for_test();

        let mut map = std::collections::HashMap::new();
        let seeded = rc_rect(200.0, 200.0, 10.0, 20.0);
        let seeded_addr = Rc::as_ptr(&seeded) as usize;
        map.insert("m1".to_string(), Rc::clone(&seeded));
        let resolver = MapResolver(map);
        let reference =
            ReferenceElem::new(ElementRef("m1".into()), CommonProps::default());
        let mut visiting = VisitSet::new();
        let _ = reference.evaluate_with(DEFAULT_PRECISION, &resolver, &mut visiting);
        assert_eq!(
            recompute_cache_state_for_test("m1", DEFAULT_PRECISION),
            Some(CacheState::Pure),
            "the seeding evaluation must populate the entry, or this test \
             proves nothing"
        );

        // Release every handle this test holds. If the cache does not keep one,
        // the allocation is now free for reuse.
        drop(seeded);
        drop(resolver);

        // Try hard to land a DIFFERENT element on that address.
        let mut collided = None;
        let mut ballast: Vec<Rc<Element>> = Vec::new();
        for _ in 0..20_000 {
            let candidate = rc_rect(5.0, 7.0, 10.0, 20.0);
            if Rc::as_ptr(&candidate) as usize == seeded_addr {
                collided = Some(candidate);
                break;
            }
            ballast.push(candidate);
        }

        assert!(
            collided.is_none(),
            "a different element was allocated at {seeded_addr:#x}, the exact \
             address a live cache entry still names. The entry's pointer guard \
             would accept it and serve the seeded geometry for it."
        );
    }

    // --- Row 512: every live region is read where its parts are SEEN ---------

    /// (x, y) -> (50 - y, x).
    fn quarter_turn() -> Transform {
        Transform { a: 0.0, b: 1.0, c: -1.0, d: 0.0, e: 50.0, f: 0.0 }
    }

    /// 10 wide and 20 high as stored; seen at 30..50 by 0..10.
    fn turned_rect() -> Rc<Element> {
        let mut e = (*rc_rect(0.0, 0.0, 10.0, 20.0)).clone();
        e.common_mut().transform = Some(quarter_turn());
        Rc::new(e)
    }

    fn corners(ps: &PolygonSet) -> (f64, f64, f64, f64) {
        let (x, y, w, h) = bounds_of_polygon_set(ps);
        (x, y, x + w, y + h)
    }

    #[test]
    fn a_compound_reads_each_operand_through_its_own_transform() {
        let cs = CompoundShape {
            operation: CompoundOperation::Intersection,
            operands: vec![rc_rect(35.0, -5.0, 10.0, 10.0), turned_rect()],
            fill: None, stroke: None, common: CommonProps::default(),
        };
        assert_eq!(corners(&cs.evaluate(DEFAULT_PRECISION)), (35.0, 0.0, 45.0, 5.0));
    }

    #[test]
    fn a_containers_own_region_holds_its_members_where_it_shows_them() {
        let group = Element::Group(crate::geometry::element::GroupElem {
            children: vec![turned_rect()], isolated_blending: false, knockout_group: false,
            common: CommonProps { transform: Some(quarter_turn()), ..CommonProps::default() },
        });
        assert_eq!(corners(&element_to_polygon_set(&group, DEFAULT_PRECISION)), (30.0, 0.0, 50.0, 10.0));
        assert_eq!(corners(&element_to_placed_polygon_set(&group, DEFAULT_PRECISION)), (40.0, 30.0, 50.0, 50.0));
    }

    #[test]
    fn a_recording_replays_a_turned_input_where_it_is_seen() {
        let recipe = vec![
            recorded_op("copy", serde_json::json!({"from": ["eye"], "dx": 100.0, "dy": 0.0})),
            recorded_op("translate", serde_json::json!({"ids": ["$0"], "dx": 0.0, "dy": 7.0})),
        ];
        let rec = RecordedElem::new(recipe, vec![ElementRef("eye".into())], CommonProps::default());
        let resolver = MapResolver([("eye".to_string(), turned_rect())].into());
        let ps = rec.evaluate_with(DEFAULT_PRECISION, &resolver, &mut VisitSet::new());
        assert_eq!(corners(&ps), (130.0, 7.0, 150.0, 17.0));
    }

    #[test]
    fn the_carried_transform_comes_off_only_where_it_can_be_told() {
        let off = |w, worn: &[Option<Transform>]| without_carried_transform(w, worn);
        let (q, moved) = (quarter_turn(), Transform::default().translated(12.0, 0.0));
        let flat = Transform { a: 0.0, b: 0.0, c: 0.0, d: 1.0, e: 0.0, f: 0.0 }; // no inverse
        assert_eq!(off(None, &[Some(q), Some(q)]), None);
        assert_eq!(off(Some(q), &[]), Some(q));
        assert_eq!(off(Some(q), &[Some(q), None]), Some(q), "the front wears none");
        assert_eq!(off(Some(q), &[Some(q), Some(q)]), None);
        assert_eq!(off(Some(q), &[None, Some(q)]), None, "the front one was elected");
        assert_eq!(off(Some(moved.multiply(&q)), &[Some(q), Some(q)]), Some(moved));
        assert_eq!(off(Some(moved.multiply(&q)), &[None, Some(q)]), Some(moved.multiply(&q)));
        assert_eq!(off(Some(moved), &[Some(flat), Some(flat)]), Some(moved));
    }
}
