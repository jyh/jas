//! The Layers panel's drop, as the document sees it (row 310):
//! where dragged rows would land ([`landing`]), and the move that puts them
//! there ([`moved`]). The canvas selection keeps its elements: every selected
//! element stays selected at its new path, a moved one included, and nothing
//! else becomes selected.

use super::document::{Document, ElementPath, ElementSelection};
use crate::geometry::element::Element;
use crate::geometry::live::LiveVariant;

/// What [`moved`] answers.
#[derive(Debug, Clone)]
pub enum Move {
    /// The document after the move, and the moved elements' new paths, in order.
    Moved(Document, Vec<ElementPath>),
    /// The drawing's rules forbid it: nothing changes.
    Refused(Refusal),
    /// A path names nothing, or the index is past the last place.
    NotThere,
}

/// Why elements may not go under a parent: the rules of layers.yaml,
/// Drag-and-Drop, in its order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    IntoItselfOrDescendant,
    LockedParent,
    WrongParentKind,
    /// The panel's own rule: a search or a type filter hides rows.
    FilterActive,
}

/// The row of the Layers panel that `path` names, or None when it names
/// nothing. A transformed wrapper is one row, whatever it holds, so a path
/// that goes into one names the wrapper.
fn panel_row(doc: &Document, path: &ElementPath) -> Option<ElementPath> {
    let row = (1..path.len()).map(|n| path[..n].to_vec())
        .find(|p| matches!(doc.get_element(p), Some(Element::Live(LiveVariant::Transformed(_)))))
        .unwrap_or_else(|| path.clone());
    doc.get_element(&row).is_some().then_some(row)
}

/// Why the elements at `roots` may not go under `parent` (empty is the top
/// level), or None when they may: the first rule that fails.
pub fn move_refusal(doc: &Document, roots: &[ElementPath], parent: &ElementPath) -> Option<Refusal> {
    if roots.iter().any(|r| parent.starts_with(r)) {
        return Some(Refusal::IntoItselfOrDescendant);
    }
    if doc.effective_locked(parent) {
        return Some(Refusal::LockedParent);
    }
    let holder = doc.get_element(parent);
    let may_stand = |r: &ElementPath| if doc.get_element(r).is_some_and(|e| e.is_layer()) {
        holder.is_none_or(|h| h.is_layer())
    } else {
        holder.is_some_and(|h| h.is_group_or_layer())
    };
    (!roots.iter().all(may_stand)).then_some(Refusal::WrongParentKind)
}

/// Of the rows `named`, in document order, those that move by themselves: one
/// named beside its own container travels inside it.
fn roots_of(named: &[ElementPath]) -> Vec<ElementPath> {
    let mut roots: Vec<ElementPath> = named.iter()
        .filter(|p| !(1..p.len()).any(|n| named.iter().any(|q| q[..] == p[..n])))
        .cloned().collect();
    roots.sort();
    roots.dedup();
    roots
}

/// The part of a row that a drop is over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zone {
    Before,
    Into,
    After,
}

/// Where dragged rows land: `move_elements`' `parent` and `index`, the part of
/// the row that says so, and the first rule that forbids it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Landing {
    pub zone: Zone,
    pub parent: ElementPath,
    pub index: usize,
    pub refused: Option<Refusal>,
}

/// Where the rows `dragged` land when they are let go over `row`, `at` of its
/// height from its top (0 to 1), or None when `row` names nothing. The top
/// quarter of a layer or group is before it, the bottom quarter after, and the
/// middle into it, on top of what it holds; any other row has an upper and a
/// lower half. The panel draws the top of the drawing first, so before is above
/// in the drawing. `index` counts the children that are not dragged.
/// `filtering`: a search or a type filter hides rows. Twins: JasSwift
/// `LayersPanel.landing`, the reference's `drop_landing`; the cases are
/// `algorithms/layers_drop_landing.json`.
pub fn landing(doc: &Document, dragged: &[ElementPath], row: &ElementPath, at: f64,
               filtering: bool) -> Option<Landing> {
    let over = doc.get_element(row)?;
    let (&slot, above) = row.split_last()?;
    let edge = if over.is_group_or_layer() { 0.25 } else { 0.5 };
    let (zone, parent, below) = if at < edge {
        (Zone::Before, above.to_vec(), slot + 1)
    } else if at < 1.0 - edge {
        (Zone::Into, row.clone(), over.children().map_or(0, |c| c.len()))
    } else {
        (Zone::After, above.to_vec(), slot)
    };
    let stays = |i: &usize| !dragged.iter().any(|d| d.split_last() == Some((i, &parent[..])));
    let index = (0..below).filter(stays).count();
    let refused = move_refusal(doc, &roots_of(dragged), &parent)
        .or(filtering.then_some(Refusal::FilterActive));
    Some(Landing { zone, parent, index, refused })
}

/// What the tree draws while rows are dragged over it.
pub struct DropMark {
    /// The row the pointer is over.
    pub over: ElementPath,
    pub zone: Zone,
    pub refused: bool,
    /// The row that the line is drawn on, when there is one: a drop after a row
    /// lands under everything that the row holds, so its line is under the last
    /// row of these.
    pub line_at: Option<ElementPath>,
    /// The depth of the row the pointer is over, which a line starts at.
    pub depth: usize,
}

/// The drag's mark over the rows `rows` (path and depth, in the order drawn).
pub fn drop_mark<'a>(target: &Option<(ElementPath, Landing)>,
                     rows: impl Iterator<Item = (&'a [usize], usize)> + Clone) -> Option<DropMark> {
    let (over, landing) = target.as_ref()?;
    let (_, depth) = rows.clone().find(|(p, _)| p == over)?;
    let line_at = match landing.zone {
        _ if landing.refused.is_some() => None,
        Zone::Into => None,
        Zone::Before => Some(over.clone()),
        Zone::After => rows.filter(|(p, _)| p.starts_with(over)).last().map(|(p, _)| p.to_vec()),
    };
    Some(DropMark { over: over.clone(), zone: landing.zone, refused: landing.refused.is_some(), line_at, depth })
}

/// Where the line of a drop beside a row of depth `depth` begins, from the left
/// of the panel: behind the eye, the lock and the row's indentation.
pub fn line_from(depth: usize) -> usize { 40 + depth * 16 }

/// The elements at `paths` moved under `parent`, side by side in document
/// order: the Layers panel's drop. Every path names a row of the panel in the
/// document as it stands before the move. `index` counts the children of
/// `parent` that do not move, 0 at the bottom. An element named beside its own
/// container travels inside it. The selection keeps its elements at their new
/// paths, except those that have come into a selected container and are
/// selected with it. New shapes go into the layer they went into before, or into the
/// top-level layer that holds it now. Twins: JasSwift `LayersPanel.moved`, the reference's
/// `apply_move_elements`; the cases are `operations/move_elements.json`.
pub fn moved(doc: &Document, paths: &[ElementPath], parent: &ElementPath, index: usize) -> Move {
    let Some(named) = paths.iter().map(|p| panel_row(doc, p)).collect::<Option<Vec<_>>>() else {
        return Move::NotThere;
    };
    let parent = if parent.is_empty() { Some(Vec::new()) } else { panel_row(doc, parent) };
    let Some(parent) = parent else { return Move::NotThere };
    let roots = roots_of(&named);
    if let Some(why) = move_refusal(doc, &roots, &parent) {
        return Move::Refused(why);
    }
    let kids = match doc.get_element(&parent) {
        Some(holder) => holder.children().map_or(0, |c| c.len()),
        None => doc.layers.len(),
    };
    let leaving = roots.iter().filter(|r| r[..r.len() - 1] == parent[..]).count();
    if index > kids - leaving {
        return Move::NotThere;
    }
    // `p` once the roots are gone.
    let left = |p: &[usize]| -> ElementPath {
        p.iter().enumerate().map(|(k, &i)| {
            i - roots.iter().filter(|r| r.len() == k + 1 && r[..k] == p[..k] && r[k] < i).count()
        }).collect()
    };
    let at = left(&parent);
    let k = at.len();
    let landed: Vec<ElementPath> = (0..roots.len()).map(|j| {
        at.iter().copied().chain([index + j]).collect()
    }).collect();
    let after = |p: &ElementPath| -> ElementPath {
        if let Some(j) = roots.iter().position(|r| p.starts_with(r)) {
            return landed[j].iter().chain(&p[roots[j].len()..]).copied().collect();
        }
        let mut q = left(p);
        if q.len() > k && q[..k] == at[..] && q[k] >= index {
            q[k] += roots.len();
        }
        q
    };
    let mut out = doc.clone();
    for r in roots.iter().rev() {
        out = out.delete_element(r);
    }
    let mut moves: Vec<(ElementPath, ElementPath)> = Vec::with_capacity(roots.len());
    for (r, to) in roots.iter().zip(&landed) {
        if let Some(e) = doc.get_element(r) {
            out = out.insert_element_at(to, e.clone());
            moves.push((r.clone(), to.clone()));
        }
    }
    let mut out = super::keep_place::keep_place_from_moves(doc, out, &moves);
    out.selection = doc.selection.iter()
        .map(|es| ElementSelection { path: after(&es.path), kind: es.kind.clone() }).collect();
    super::document::outermost(&mut out.selection);
    out.selected_layer = after(&vec![doc.selected_layer])[0];
    Move::Moved(out, landed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::document::SelectionKind;
    use crate::document::test_fixture::{group, rect};

    /// Block B of the M9 sitting's fixture (m9-street.svg), each leaf told
    /// apart by its x: [0,0] Block B = [Wall B (x 100), Windows B
    /// [B1 (1), B2 (2), B3 (3)], Door B (200)].
    fn block_b(selected: &[&[usize]]) -> Document {
        let mut doc = crate::document::test_fixture::model_with(
            vec![group(vec![rect(100.0, 0.0, 1.0, 1.0),
                            group(vec![rect(1.0, 0.0, 1.0, 1.0), rect(2.0, 0.0, 1.0, 1.0),
                                       rect(3.0, 0.0, 1.0, 1.0)]),
                            rect(200.0, 0.0, 1.0, 1.0)])],
            &[]).document().clone();
        doc.selection = selected.iter().map(|p| ElementSelection::all(p.to_vec())).collect();
        doc
    }

    /// No operation of the corpus selects single points, so this one is asked here.
    #[test]
    fn an_element_with_some_points_selected_keeps_them_through_a_move() {
        let mut doc = block_b(&[]);
        doc.selection = vec![ElementSelection::partial(vec![0, 0, 1, 1], [1usize, 2])];
        let Move::Moved(out, landed) = moved(&doc, &[vec![0, 0, 1, 1]], &vec![0, 0], 0) else { panic!("it may move") };
        assert_eq!(landed, vec![vec![0, 0, 0]]);
        // An entry's own equality is its path alone, so the kind is asked by itself.
        assert_eq!((out.selection.len(), &out.selection[0].path), (1, &landed[0]));
        assert_eq!(out.selection[0].kind, doc.selection[0].kind);
        assert_ne!(out.selection[0].kind, SelectionKind::All);
    }

    /// The drawing in one line, bottom first: a layer by its name, any other
    /// element by its id, and what a layer or a group holds in brackets. A
    /// scaled group is told as one element.
    fn outline(doc: &Document) -> String {
        fn one(e: &Element) -> String {
            match e {
                Element::Live(LiveVariant::Transformed(t)) => t.common.id.clone()
                    .or_else(|| t.child.common().id.clone()).unwrap_or_default(),
                _ => match e.children() {
                    Some(kids) => {
                        let label = if e.is_layer() { e.common().name.clone() } else { e.common().id.clone() };
                        let kids: Vec<String> = kids.iter().map(|k| one(k)).collect();
                        format!("{}({})", label.unwrap_or_default(), kids.join(" "))
                    }
                    None => e.common().id.clone().unwrap_or_default(),
                },
            }
        }
        doc.layers.iter().map(one).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn every_landing_of_the_shared_corpus() {
        use crate::document::{model::Model, op_apply::op_apply};
        let corpus: serde_json::Value = serde_json::from_str(include_str!(
            "../../../test_fixtures/algorithms/layers_drop_landing.json")).unwrap();
        assert_eq!(corpus["setup_svg"], "layers_drop.svg");
        let svg = include_str!("../../../test_fixtures/svg/layers_drop.svg");
        let path = |v: &serde_json::Value| -> ElementPath { serde_json::from_value(v.clone()).unwrap() };
        let cases = corpus["cases"].as_array().unwrap();
        assert!(cases.len() >= 48, "{} cases", cases.len());
        for case in cases {
            let name = case["name"].as_str().unwrap();
            let mut model = Model::new(crate::geometry::svg::svg_to_document(svg), None);
            let run = |model: &mut Model, op: &serde_json::Value| {
                model.with_txn(|m| { let _ = op_apply(m, op); });
            };
            for op in case["ops"].as_array().into_iter().flatten() {
                run(&mut model, op);
            }
            let before = outline(model.document());
            let dragged: Vec<ElementPath> = case["dragged"].as_array().unwrap().iter().map(path).collect();
            let got = landing(model.document(), &dragged, &path(&case["row"]), case["at"].as_f64().unwrap(),
                              case["filtering"].as_bool().unwrap_or(false));
            let told = got.map_or(serde_json::Value::Null, |l| serde_json::json!({
                "zone": match l.zone { Zone::Before => "before", Zone::Into => "into", Zone::After => "after" },
                "parent": l.parent, "index": l.index,
                "refused": l.refused.map(|r| match r {
                    Refusal::IntoItselfOrDescendant => "into_itself_or_descendant",
                    Refusal::LockedParent => "locked_parent",
                    Refusal::WrongParentKind => "wrong_parent_kind",
                    Refusal::FilterActive => "filter_active",
                }),
            }));
            let want = &case["want"];
            assert_eq!(&told, want, "{name}");
            // A search is the panel's own rule: the operation knows none.
            if want.is_null() || want["refused"] == "filter_active" {
                continue;
            }
            run(&mut model, &serde_json::json!({"op": "move_elements", "paths": case["dragged"],
                                                "parent": want["parent"], "index": want["index"]}));
            assert_eq!(outline(model.document()), case["after"].as_str().unwrap_or(&before), "{name}");
        }
    }
}
