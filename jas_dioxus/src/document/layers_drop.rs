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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::test_fixture::{group, rect};
    use crate::geometry::element::Element;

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
