//! The Layers panel's drop, as the document sees it (STATUS-jas row 307).
//!
//! A drop removes the dragged elements and inserts them, in the order given,
//! at an insertion path the panel computed from the document before the
//! drag. [`dropped`] performs exactly those edits, and carries the canvas
//! selection through them: every selected element stays selected at its new
//! path, the moved ones included. This is the Mac's `LayersPanel.dropped`
//! (jyh/jas #1177), whose control build trapped on a stale selected path in
//! the M9 sitting; his notes on the fork read "Selection does not change, as
//! expected". Before this, the web replaced the canvas selection with the
//! moved elements.
//!
//! Where a drop LANDS (the insertion path) is the panel's and is unchanged
//! here; row 310 owns that rule.

use super::document::{Document, ElementPath, ElementSelection};
use crate::geometry::element::Element;
use crate::geometry::live::LiveVariant;

/// `p` after the element at `removed` is taken out: None when `p` is that
/// element or inside it; one lower where `p` passes through a later sibling
/// of it. Twin: JasSwift `LayersPanel.pathAfterRemoving`.
pub fn path_after_removing(p: &[usize], removed: &[usize]) -> Option<ElementPath> {
    let Some(k) = removed.len().checked_sub(1) else { return Some(p.to_vec()) };
    if p.len() <= k || p[..k] != removed[..k] {
        return Some(p.to_vec());
    }
    if p[k] == removed[k] {
        return None;
    }
    let mut q = p.to_vec();
    if q[k] > removed[k] {
        q[k] -= 1;
    }
    Some(q)
}

/// `p` after an element is inserted to sit at `at`: one higher where `p`
/// passes through that slot or a later sibling. Twin: JasSwift
/// `LayersPanel.pathAfterInserting`.
pub fn path_after_inserting(p: &[usize], at: &[usize]) -> ElementPath {
    let mut q = p.to_vec();
    let Some(k) = at.len().checked_sub(1) else { return q };
    if q.len() > k && q[..k] == at[..k] && q[k] >= at[k] {
        q[k] += 1;
    }
    q
}

/// The document after moving `sources` (in this order) to `insert_path`, and
/// the moved elements' new paths. The edits are the web panel's own: every
/// source is deleted, highest path first, then each element is inserted at
/// `insert_path`, the next one slot after it. A source that does not resolve
/// is not moved. The canvas selection keeps its elements.
pub fn dropped(doc: &Document, sources: &[ElementPath], insert_path: &ElementPath)
    -> (Document, Vec<ElementPath>)
{
    let moved: Vec<(ElementPath, _)> = sources.iter()
        .filter_map(|s| doc.get_element(s).map(|e| (s.clone(), e.clone())))
        .collect();
    let mut order = sources.to_vec();
    order.sort();
    order.reverse();
    let mut out = doc.clone();
    let mut removed = Vec::with_capacity(order.len());
    for src in &order {
        removed.push(out.deletion_target(src));
        out = out.delete_element(src);
    }
    let mut at = insert_path.clone();
    let mut new_paths = Vec::with_capacity(moved.len());
    for (_, elem) in &moved {
        out = out.insert_element_at(&at, elem.clone());
        new_paths.push(at.clone());
        if let Some(last) = at.last_mut() {
            *last += 1;
        }
    }
    let mut selection = Vec::with_capacity(doc.selection.len());
    for es in &doc.selection {
        let p = &es.path;
        let next = if let Some(j) = moved.iter().position(|(s, _)| p.starts_with(s)) {
            let mut n = new_paths[j].clone();
            n.extend_from_slice(&p[moved[j].0.len()..]);
            Some(n)
        } else if let Some(j) = moved.iter().position(|(s, _)| {
            p.starts_with(&doc.deletion_target(s))
        }) {
            Some(new_paths[j].clone())  // the wrapper (or its frame) of a moved element
        } else {
            removed.iter()
                .try_fold(p.clone(), |q, r| path_after_removing(&q, r))
                .map(|q| new_paths.iter().fold(q, |q, at| path_after_inserting(&q, at)))
        };
        if let Some(path) = next {
            selection.push(ElementSelection { path, kind: es.kind.clone() });
        }
    }
    out.selection = selection;
    (out, new_paths)
}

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

/// The elements at `paths` moved under `parent`, side by side in document
/// order: the Layers panel's drop. Every path names a row of the panel in the
/// document as it stands before the move. `index` counts the children of
/// `parent` that do not move, 0 at the bottom. An element named beside its own
/// container travels inside it. The selection keeps its elements at their new
/// paths, and new shapes go into the layer they went into before, or into the
/// top-level layer that holds it now. Twins: JasSwift `LayersPanel.moved`, the reference's
/// `apply_move_elements`; the cases are `operations/move_elements.json`.
pub fn moved(doc: &Document, paths: &[ElementPath], parent: &ElementPath, index: usize) -> Move {
    let Some(mut named) = paths.iter().map(|p| panel_row(doc, p)).collect::<Option<Vec<_>>>() else {
        return Move::NotThere;
    };
    named.sort();
    named.dedup();
    let parent = if parent.is_empty() { Some(Vec::new()) } else { panel_row(doc, parent) };
    let Some(parent) = parent else { return Move::NotThere };
    let roots: Vec<ElementPath> = named.iter()
        .filter(|p| !(1..p.len()).any(|n| named.iter().any(|q| q[..] == p[..n])))
        .cloned().collect();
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
    for (r, to) in roots.iter().zip(&landed) {
        if let Some(e) = doc.get_element(r) {
            out = out.insert_element_at(to, e.clone());
        }
    }
    out.selection = doc.selection.iter()
        .map(|es| ElementSelection { path: after(&es.path), kind: es.kind.clone() }).collect();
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

    fn x(doc: &Document, p: &[usize]) -> Option<f64> {
        match doc.get_element(&p.to_vec()) {
            Some(Element::Rect(r)) => Some(r.x),
            _ => None,
        }
    }

    fn selected_xs(doc: &Document) -> Vec<Option<f64>> {
        doc.selection.iter().map(|es| x(doc, &es.path)).collect()
    }

    #[test]
    fn the_m9_drag_keeps_the_canvas_selection_on_its_element() {
        // Window B1 selected; Window B2 dropped at Wall B's slot.
        let doc = block_b(&[&[0, 0, 1, 0]]);
        let (out, moved) = dropped(&doc, &[vec![0, 0, 1, 1]], &vec![0, 0, 0]);
        assert_eq!(moved, vec![vec![0, 0, 0]]);
        assert_eq!(x(&out, &[0, 0, 0]), Some(2.0), "B2 lands at Wall B's slot");
        assert_eq!(selected_xs(&out), vec![Some(1.0)], "Window B1 stays selected at its new path");
    }

    #[test]
    fn a_selected_element_that_is_dragged_stays_selected_where_it_lands() {
        let doc = block_b(&[&[0, 0, 1, 1]]);
        let (out, _) = dropped(&doc, &[vec![0, 0, 1, 1]], &vec![0, 0, 0]);
        assert_eq!(selected_xs(&out), vec![Some(2.0)]);
    }

    #[test]
    fn every_selected_element_keeps_its_selection_through_a_drop() {
        // B1 and B3 around the source in its group, and Door B in a later
        // sibling of the source's group; Wall B is pushed up by the landing.
        let doc = block_b(&[&[0, 0, 1, 0], &[0, 0, 1, 2], &[0, 0, 2], &[0, 0, 0]]);
        let (out, _) = dropped(&doc, &[vec![0, 0, 1, 1]], &vec![0, 0, 0]);
        assert_eq!(selected_xs(&out), vec![Some(1.0), Some(3.0), Some(200.0), Some(100.0)]);
    }

    #[test]
    fn two_sources_move_in_order_and_both_keep_their_selection() {
        let doc = block_b(&[&[0, 0, 1, 0], &[0, 0, 1, 2]]);
        let (out, moved) = dropped(&doc, &[vec![0, 0, 1, 0], vec![0, 0, 1, 2]], &vec![0, 0, 0]);
        assert_eq!(moved, vec![vec![0, 0, 0], vec![0, 0, 1]]);
        assert_eq!(selected_xs(&out), vec![Some(1.0), Some(3.0)]);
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

    #[test]
    fn the_path_helpers_shift_only_their_own_level() {
        assert_eq!(path_after_removing(&[0, 2, 1], &[0, 1]), Some(vec![0, 1, 1]));
        assert_eq!(path_after_removing(&[0, 0, 1], &[0, 1]), Some(vec![0, 0, 1]));
        assert_eq!(path_after_removing(&[0, 1, 3], &[0, 1]), None);
        assert_eq!(path_after_removing(&[1], &[0, 1]), Some(vec![1]));
        assert_eq!(path_after_inserting(&[0, 1, 4], &[0, 1]), vec![0, 2, 4]);
        assert_eq!(path_after_inserting(&[0, 0, 4], &[0, 1]), vec![0, 0, 4]);
        assert_eq!(path_after_inserting(&[0], &[0, 1]), vec![0]);
    }
}
