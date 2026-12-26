//! Preserve on-page geometry across reparenting operations
//! (`transcripts/EDIT_SEMANTICS_FREEZE.md` §3.4, COMPOSE).
//!
//! When an element moves from ancestor transform chain `old_anc` to `new_anc`,
//! its own transform is premultiplied by `M = F_new^-1 * F_old` (after canceling
//! shared leading ancestors so ungrouping under a singular outer container still
//! composes without inverting the outer frame). If the remaining `F_new` is
//! singular (`|det| < 1e-12`), the element's transform is left unchanged. An
//! element with an unlinked mask (`!mask.linked`) updates `mask.unlink_transform`
//! by the same `M`.
//!
//! Live copies (`ReferenceElem`) draw their target with the target's own
//! transform under `instance_transform` (`ReferenceElem.transform`); whenever an
//! element with an `id` has its own transform premultiplied by `M_target` (and a
//! copy's own frame changes by `M_copy`), the copy's `common.transform` becomes
//! `M_copy * T * I * M_target^-1 * I^-1`.
//!
//! Mirrors Python `jas/document/keep_place.py` and Swift `KeepPlace.swift`.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use super::document::{Document, ElementPath};
use crate::geometry::element::{Element, Transform};
use crate::geometry::live::LiveVariant;

fn transforms_near(a: &Transform, b: &Transform) -> bool {
    let pairs = [
        (a.a, b.a),
        (a.b, b.b),
        (a.c, b.c),
        (a.d, b.d),
        (a.e, b.e),
        (a.f, b.f),
    ];
    pairs
        .iter()
        .all(|&(x, y)| (x - y).abs() <= 1e-9 * 1.0_f64.max(x.abs()).max(y.abs()))
}

fn transform_is_finite(t: &Transform) -> bool {
    t.a.is_finite()
        && t.b.is_finite()
        && t.c.is_finite()
        && t.d.is_finite()
        && t.e.is_finite()
        && t.f.is_finite()
}

/// Non-None transforms of all proper ancestors of `path` in `doc`, including
/// each enclosing `TransformedElem`'s `matrix`.
pub fn ancestor_transforms(doc: &Document, path: &ElementPath) -> Vec<Transform> {
    let mut out = Vec::new();
    for depth in 1..path.len() {
        let prefix = path[..depth].to_vec();
        let Some(anc) = doc.get_element(&prefix) else {
            break;
        };
        if let Some(tf) = anc.transform() {
            out.push(*tf);
        }
        if let Element::Live(LiveVariant::Transformed(t)) = anc {
            out.push(t.matrix);
        }
    }
    out
}

fn product(ts: &[Transform]) -> Transform {
    let mut acc = Transform::IDENTITY;
    for t in ts {
        acc = acc.multiply(t);
    }
    acc
}

fn relative_transform(old_anc: &[Transform], new_anc: &[Transform]) -> Option<Transform> {
    let mut k = 0usize;
    let limit = old_anc.len().min(new_anc.len());
    while k < limit && transforms_near(&old_anc[k], &new_anc[k]) {
        k += 1;
    }
    let b = product(&old_anc[k..]);
    let c = product(&new_anc[k..]);
    let m = if transforms_near(&c, &Transform::IDENTITY) {
        b
    } else {
        let c_inv = c.inverse()?;
        c_inv.multiply(&b)
    };
    if !transform_is_finite(&m) || transforms_near(&m, &Transform::IDENTITY) {
        return None;
    }
    Some(m)
}

fn apply_frame_change(elem: &mut Element, m: &Transform) {
    let common = elem.common_mut();
    let t_old = common.transform.unwrap_or(Transform::IDENTITY);
    let t_new = m.multiply(&t_old);
    common.transform = if transforms_near(&t_new, &Transform::IDENTITY) {
        None
    } else {
        Some(t_new)
    };
    if let Some(mask) = common.mask.as_mut()
        && !mask.linked
    {
        let u_old = mask.unlink_transform.unwrap_or(Transform::IDENTITY);
        let u_new = m.multiply(&u_old);
        mask.unlink_transform = if transforms_near(&u_new, &Transform::IDENTITY) {
            None
        } else {
            Some(u_new)
        };
    }
}

fn compensate_references(elem: &mut Element, named: &HashMap<String, Transform>) {
    let mut mask_delta: Option<Transform> = None;
    if let Element::Live(LiveVariant::Reference(r)) = elem
        && let Some(m_target) = named.get(&r.target.0)
        && let Some(back) = m_target.inverse()
    {
        let t_cur = r.common.transform.unwrap_or(Transform::IDENTITY);
        let (t_new_opt, dm_opt) = match r.transform {
            None => (Some(t_cur.multiply(&back)), Some(*m_target)),
            Some(inst) => match inst.inverse() {
                Some(away) => (
                    Some(t_cur.multiply(&inst).multiply(&back).multiply(&away)),
                    Some(inst.multiply(m_target).multiply(&away)),
                ),
                None => (None, None),
            },
        };
        if let Some(t_new) = t_new_opt
            && transform_is_finite(&t_new)
        {
            r.common.transform = if transforms_near(&t_new, &Transform::IDENTITY) {
                None
            } else {
                Some(t_new)
            };
            if let Some(dm) = dm_opt
                && transform_is_finite(&dm)
                && !transforms_near(&dm, &Transform::IDENTITY)
            {
                mask_delta = Some(dm);
            }
        }
    }
    if let Some(mask) = elem.common_mut().mask.as_mut() {
        compensate_references(&mut mask.subtree, named);
        if mask.linked
            && let Some(dm) = mask_delta
        {
            apply_frame_change(&mut mask.subtree, &dm);
        }
    }
    match elem {
        Element::Group(g) => {
            for c in &mut g.children {
                compensate_references(Rc::make_mut(c), named);
            }
        }
        Element::Layer(l) => {
            for c in &mut l.children {
                compensate_references(Rc::make_mut(c), named);
            }
        }
        Element::Live(LiveVariant::CompoundShape(cs)) => {
            for op in &mut cs.operands {
                compensate_references(Rc::make_mut(op), named);
            }
        }
        Element::Live(LiveVariant::Transformed(t)) => {
            compensate_references(Rc::make_mut(&mut t.child), named);
        }
        Element::Line(_)
        | Element::Rect(_)
        | Element::Ellipse(_)
        | Element::Polyline(_)
        | Element::Polygon(_)
        | Element::Path(_)
        | Element::Text(_)
        | Element::TextPath(_)
        | Element::Live(LiveVariant::Reference(_))
        | Element::Live(LiveVariant::Recorded(_))
        | Element::Live(LiveVariant::Generated(_)) => {}
    }
}

/// Compose ancestor frame changes for each moved path in `doc` and compensate
/// live copies (`ReferenceElem`) referencing changed originals.
pub fn keep_place(mut doc: Document, moved: &HashMap<ElementPath, Vec<Transform>>) -> Document {
    if moved.is_empty() {
        return doc;
    }

    let mut ancestor_prefixes: HashSet<ElementPath> = HashSet::new();
    for p in moved.keys() {
        for depth in 1..p.len() {
            ancestor_prefixes.insert(p[..depth].to_vec());
        }
    }

    let mut named: HashMap<String, Transform> = HashMap::new();

    fn walk(
        elem: &mut Element,
        path: &mut ElementPath,
        new_anc: &[Transform],
        moved: &HashMap<ElementPath, Vec<Transform>>,
        ancestor_prefixes: &HashSet<ElementPath>,
        named: &mut HashMap<String, Transform>,
    ) {
        let own_tf = elem.transform().copied();
        let mut child_anc: Vec<Transform> = if let Some(old_anc) = moved.get(path) {
            if let Some(m) = relative_transform(old_anc, new_anc) {
                apply_frame_change(elem, &m);
                if let Some(eid) = elem.common().id.clone() {
                    named.entry(eid).or_insert(m);
                }
                old_anc.clone()
            } else {
                new_anc.to_vec()
            }
        } else {
            new_anc.to_vec()
        };
        if let Some(tf) = own_tf {
            child_anc.push(tf);
        }

        if ancestor_prefixes.contains(path) {
            if let Element::Live(LiveVariant::Transformed(t)) = elem {
                child_anc.push(t.matrix);
                path.push(0);
                walk(
                    Rc::make_mut(&mut t.child),
                    path,
                    &child_anc,
                    moved,
                    ancestor_prefixes,
                    named,
                );
                path.pop();
            } else if let Some(kids) = elem.children_mut() {
                for (i, c) in kids.iter_mut().enumerate() {
                    path.push(i);
                    walk(Rc::make_mut(c), path, &child_anc, moved, ancestor_prefixes, named);
                    path.pop();
                }
            }
        }
    }

    let mut path = Vec::new();
    for (i, layer) in doc.layers.iter_mut().enumerate() {
        path.push(i);
        walk(layer, &mut path, &[], moved, &ancestor_prefixes, &mut named);
        path.pop();
    }

    if !named.is_empty() {
        for layer in &mut doc.layers {
            compensate_references(layer, &named);
        }
        for sym in &mut doc.symbols {
            compensate_references(sym, &named);
        }
    }
    doc
}

/// Apply [`keep_place`] given `(old_path, new_path)` pairs.
pub fn keep_place_from_moves(
    old_doc: &Document,
    new_doc: Document,
    moves: &[(ElementPath, ElementPath)],
) -> Document {
    let mut moved: HashMap<ElementPath, Vec<Transform>> = HashMap::with_capacity(moves.len());
    for (old_p, new_p) in moves {
        moved.insert(new_p.clone(), ancestor_transforms(old_doc, old_p));
    }
    keep_place(new_doc, &moved)
}

/// One ancestor frame step, tracking whether it scales stroke widths.
#[derive(Clone, Copy, Debug)]
pub struct AncestorStep {
    pub transform: Transform,
    pub scale_strokes: bool,
}

/// Ordered ancestor frame steps (outer -> inner) of `path` in `doc`.
pub fn ancestor_steps(doc: &Document, path: &ElementPath) -> Vec<AncestorStep> {
    let mut out = Vec::new();
    for depth in 1..path.len() {
        let prefix = path[..depth].to_vec();
        let Some(anc) = doc.get_element(&prefix) else {
            break;
        };
        if let Some(tf) = anc.transform() {
            out.push(AncestorStep { transform: *tf, scale_strokes: true });
        }
        if let Element::Live(LiveVariant::Transformed(t)) = anc {
            out.push(AncestorStep { transform: t.matrix, scale_strokes: t.scale_strokes });
        }
    }
    out
}

fn product_steps(steps: &[AncestorStep]) -> Transform {
    let mut acc = Transform::IDENTITY;
    for st in steps {
        acc = acc.multiply(&st.transform);
    }
    acc
}

fn safe_uniform_scale(t: &Transform) -> f64 {
    let s = t.a.abs().max(t.b.abs()).max(t.c.abs()).max(t.d.abs());
    if s == 0.0 {
        return 0.0;
    }
    if !s.is_finite() {
        return f64::INFINITY;
    }
    let (a, b, c, d) = (t.a / s, t.b / s, t.c / s, t.d / s);
    s * (a * d - b * c).abs().sqrt()
}

fn stroke_scale(steps: &[AncestorStep]) -> f64 {
    let mut acc = 1.0_f64;
    for st in steps {
        if st.scale_strokes {
            acc *= safe_uniform_scale(&st.transform);
        }
    }
    acc
}

fn is_similarity_with_scale(m: &Transform, k: f64) -> bool {
    let s = m.a.abs().max(m.b.abs()).max(m.c.abs()).max(m.d.abs()).max(k.abs());
    if s == 0.0 {
        return true;
    }
    if !s.is_finite() {
        return false;
    }
    let (a, b, c, d, ks) = (m.a / s, m.b / s, m.c / s, m.d / s, k / s);
    let n1 = a * a + b * b;
    let n2 = c * c + d * d;
    let dot = a * c + b * d;
    let k2 = ks * ks;
    let tol = 1e-9 * k2.max(n1).max(n2).max(1e-30);
    (n1 - k2).abs() <= tol && (n2 - k2).abs() <= tol && dot.abs() <= tol
}

fn relative_frame(
    old_anc: &[AncestorStep],
    new_anc: &[AncestorStep],
) -> Option<(Transform, f64, bool)> {
    let mut i = 0usize;
    let limit = old_anc.len().min(new_anc.len());
    while i < limit
        && old_anc[i].scale_strokes == new_anc[i].scale_strokes
        && transforms_near(&old_anc[i].transform, &new_anc[i].transform)
    {
        i += 1;
    }
    let b = product_steps(&old_anc[i..]);
    let c = product_steps(&new_anc[i..]);
    let m = if transforms_near(&c, &Transform::IDENTITY) {
        b
    } else {
        let c_inv = c.inverse()?;
        c_inv.multiply(&b)
    };
    if !transform_is_finite(&m) {
        return None;
    }
    let has_off = old_anc[i..].iter().any(|s| !s.scale_strokes)
        || new_anc[i..].iter().any(|s| !s.scale_strokes);
    if !has_off {
        return (!transforms_near(&m, &Transform::IDENTITY)).then_some((m, 1.0, false));
    }
    let s_old = stroke_scale(&old_anc[i..]);
    let s_new = stroke_scale(&new_anc[i..]);
    if !s_old.is_finite() || !s_new.is_finite() || s_new == 0.0 {
        return (!transforms_near(&m, &Transform::IDENTITY)).then_some((m, 1.0, false));
    }
    let mut k = s_old / s_new;
    if !k.is_finite() {
        return (!transforms_near(&m, &Transform::IDENTITY)).then_some((m, 1.0, false));
    }
    if (k - 1.0).abs() <= 1e-9 {
        k = 1.0;
    }
    if k == 0.0 || is_similarity_with_scale(&m, k) {
        return (!transforms_near(&m, &Transform::IDENTITY)).then_some((m, k, false));
    }
    if k != 1.0 {
        let inv_k = 1.0 / k;
        if !inv_k.is_finite() || !transform_is_finite(&m.multiply(&Transform::scale(inv_k, inv_k))) {
            return (!transforms_near(&m, &Transform::IDENTITY)).then_some((m, k, false));
        }
    }
    Some((m, k, true))
}

fn has_off_ancestor(doc: &Document, moved: &HashMap<ElementPath, Vec<AncestorStep>>) -> bool {
    if moved.values().any(|anc| anc.iter().any(|s| !s.scale_strokes)) {
        return true;
    }
    for p in moved.keys() {
        for depth in 1..p.len() {
            let prefix = p[..depth].to_vec();
            let Some(anc) = doc.get_element(&prefix) else {
                break;
            };
            if let Element::Live(LiveVariant::Transformed(t)) = anc
                && !t.scale_strokes
            {
                return true;
            }
        }
    }
    false
}

/// Opt-in 4-act `keep_place` preserving Scale Strokes OFF wrappers.
///
/// Fast-paths directly to untouched [`keep_place`] whenever no OFF wrapper
/// stands above any moved path in its old or new location. Returns
/// `(new_doc, wrapped_paths)` where `wrapped_paths` (in post-order) lists every
/// path newly wrapped in `TransformedElem` by `kept`, so callers can append
/// `RewrapGroup` remaps and preserve mask/typing focus.
pub fn keep_place_preserving_off(
    mut doc: Document,
    moved: &HashMap<ElementPath, Vec<AncestorStep>>,
) -> (Document, Vec<ElementPath>) {
    if moved.is_empty() {
        return (doc, Vec::new());
    }
    if !has_off_ancestor(&doc, moved) {
        let plain: HashMap<ElementPath, Vec<Transform>> = moved
            .iter()
            .map(|(p, anc)| (p.clone(), anc.iter().map(|s| s.transform).collect()))
            .collect();
        return (keep_place(doc, &plain), Vec::new());
    }

    let mut ancestor_prefixes: HashSet<ElementPath> = HashSet::new();
    for p in moved.keys() {
        for depth in 1..p.len() {
            ancestor_prefixes.insert(p[..depth].to_vec());
        }
    }

    let mut named: HashMap<String, Transform> = HashMap::new();
    let mut wrapped_paths: Vec<ElementPath> = Vec::new();

    #[allow(clippy::too_many_arguments)]
    fn walk(
        elem: &mut Element,
        path: &mut ElementPath,
        new_anc: &[AncestorStep],
        moved: &HashMap<ElementPath, Vec<AncestorStep>>,
        ancestor_prefixes: &HashSet<ElementPath>,
        named: &mut HashMap<String, Transform>,
        wrapped_paths: &mut Vec<ElementPath>,
    ) {
        let own_tf = elem.transform().copied();
        let old_anc = moved.get(path);
        let mut rel = old_anc.and_then(|oa| relative_frame(oa, new_anc));
        if let Some((m, k, use_kept)) = rel
            && use_kept
            && k != 1.0
        {
            let sk = Transform::scale(k, k);
            if !transform_is_finite(&sk)
                || own_tf.is_some_and(|tf| !transform_is_finite(&sk.multiply(&tf)))
            {
                rel = (!transforms_near(&m, &Transform::IDENTITY)).then_some((m, k, false));
            }
        }
        let mut child_anc: Vec<AncestorStep> = if let Some((m, k, use_kept)) = rel {
            if let Some(eid) = elem.common().id.clone() {
                if use_kept {
                    let delta = if k == 1.0 { Transform::IDENTITY } else { Transform::scale(k, k) };
                    named.entry(eid).or_insert(delta);
                } else {
                    named.entry(eid).or_insert(m);
                }
            }
            old_anc.unwrap().clone()
        } else {
            new_anc.to_vec()
        };
        if let Some(tf) = own_tf {
            child_anc.push(AncestorStep { transform: tf, scale_strokes: true });
        }

        if ancestor_prefixes.contains(path) {
            if let Element::Live(LiveVariant::Transformed(t)) = elem {
                child_anc.push(AncestorStep {
                    transform: t.matrix,
                    scale_strokes: t.scale_strokes,
                });
                path.push(0);
                walk(
                    Rc::make_mut(&mut t.child),
                    path,
                    &child_anc,
                    moved,
                    ancestor_prefixes,
                    named,
                    wrapped_paths,
                );
                path.pop();
            } else if let Some(kids) = elem.children_mut() {
                for (i, c) in kids.iter_mut().enumerate() {
                    path.push(i);
                    walk(
                        Rc::make_mut(c),
                        path,
                        &child_anc,
                        moved,
                        ancestor_prefixes,
                        named,
                        wrapped_paths,
                    );
                    path.pop();
                }
            }
        }

        if let Some((m, k, use_kept)) = rel {
            if use_kept {
                let wrapped = crate::geometry::transformed::kept(elem, &m, k);
                *elem = Element::Live(LiveVariant::Transformed(wrapped));
                wrapped_paths.push(path.clone());
            } else {
                apply_frame_change(elem, &m);
            }
        }
    }

    let mut path = Vec::new();
    for (i, layer) in doc.layers.iter_mut().enumerate() {
        path.push(i);
        walk(
            layer,
            &mut path,
            &[],
            moved,
            &ancestor_prefixes,
            &mut named,
            &mut wrapped_paths,
        );
        path.pop();
    }

    named.retain(|_, v| !transforms_near(v, &Transform::IDENTITY));
    if !named.is_empty() {
        for layer in &mut doc.layers {
            compensate_references(layer, &named);
        }
        for sym in &mut doc.symbols {
            compensate_references(sym, &named);
        }
    }
    (doc, wrapped_paths)
}

/// Apply [`keep_place_preserving_off`] given `(old_path, new_path)` pairs.
pub fn keep_place_from_moves_preserving_off(
    old_doc: &Document,
    new_doc: Document,
    moves: &[(ElementPath, ElementPath)],
) -> (Document, Vec<ElementPath>) {
    let mut moved: HashMap<ElementPath, Vec<AncestorStep>> = HashMap::with_capacity(moves.len());
    for (old_p, new_p) in moves {
        moved.insert(new_p.clone(), ancestor_steps(old_doc, old_p));
    }
    keep_place_preserving_off(new_doc, &moved)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::document::ElementSelection;
    use crate::document::model::Model;
    use crate::document::op_apply::{op_apply, selection_clipboard_svg};
    use crate::geometry::element::{CommonProps, GroupElem, LayerElem, RectElem};
    use crate::geometry::test_json::test_json_to_document;

    fn index_by_id(doc: &Document) -> HashMap<String, (Element, Transform)> {
        let mut out = HashMap::new();
        fn walk(elem: &Element, frame: Transform, out: &mut HashMap<String, (Element, Transform)>) {
            if let Some(id) = elem.common().id.clone() {
                out.insert(id, (elem.clone(), frame));
            }
            let child_frame = match elem.transform() {
                Some(t) => frame.multiply(t),
                None => frame,
            };
            match elem {
                Element::Group(g) => {
                    for c in &g.children {
                        walk(c, child_frame, out);
                    }
                }
                Element::Layer(l) => {
                    for c in &l.children {
                        walk(c, child_frame, out);
                    }
                }
                Element::Live(LiveVariant::CompoundShape(cs)) => {
                    for op in &cs.operands {
                        walk(op, child_frame, out);
                    }
                }
                Element::Live(LiveVariant::Transformed(t)) => {
                    walk(&t.child, child_frame, out);
                }
                Element::Line(_)
                | Element::Rect(_)
                | Element::Ellipse(_)
                | Element::Polyline(_)
                | Element::Polygon(_)
                | Element::Path(_)
                | Element::Text(_)
                | Element::TextPath(_)
                | Element::Live(LiveVariant::Reference(_))
                | Element::Live(LiveVariant::Recorded(_))
                | Element::Live(LiveVariant::Generated(_)) => {}
            }
            if let Some(mask) = elem.common().mask.as_ref() {
                let m_frame = if mask.linked {
                    child_frame
                } else {
                    frame.multiply(&mask.unlink_transform.unwrap_or(Transform::IDENTITY))
                };
                walk(&mask.subtree, m_frame, out);
            }
        }
        for layer in &doc.layers {
            walk(layer, Transform::IDENTITY, &mut out);
        }
        for sym in &doc.symbols {
            walk(sym, Transform::IDENTITY, &mut out);
        }
        out
    }

    fn drawn_chain_transform(
        by_id: &HashMap<String, (Element, Transform)>,
        eid: &str,
        seen: &mut HashSet<String>,
    ) -> Transform {
        assert!(seen.insert(eid.to_string()), "cycle at {eid}");
        let (elem, _) = &by_id[eid];
        let own = elem.transform().copied().unwrap_or(Transform::IDENTITY);
        if let Element::Live(LiveVariant::Reference(r)) = elem {
            let inst = r.transform.unwrap_or(Transform::IDENTITY);
            let sub = drawn_chain_transform(by_id, &r.target.0, seen);
            own.multiply(&inst).multiply(&sub)
        } else {
            own
        }
    }

    fn effective_page_transform(
        by_id: &HashMap<String, (Element, Transform)>,
        eid: &str,
    ) -> Transform {
        let mut seen = HashSet::new();
        assert!(seen.insert(eid.to_string()));
        let (elem, frame) = &by_id[eid];
        let own = elem.transform().copied().unwrap_or(Transform::IDENTITY);
        let cur = frame.multiply(&own);
        if let Element::Live(LiveVariant::Reference(r)) = elem {
            let inst = r.transform.unwrap_or(Transform::IDENTITY);
            let sub = drawn_chain_transform(by_id, &r.target.0, &mut seen);
            cur.multiply(&inst).multiply(&sub)
        } else {
            cur
        }
    }

    fn assert_tf_close(got: Option<&Transform>, want: &serde_json::Value, label: &str) {
        if want.is_null() {
            assert!(got.is_none(), "{label}: expected None, got {got:?}");
            return;
        }
        let g = got.unwrap_or_else(|| panic!("{label}: expected {want}, got None"));
        let arr = want.as_array().expect("transform array");
        let gvals = [g.a, g.b, g.c, g.d, g.e, g.f];
        for (i, (&gv, wv)) in gvals.iter().zip(arr.iter()).enumerate() {
            let w = wv.as_f64().unwrap();
            assert!(
                (gv - w).abs() <= 1e-6 * 1.0_f64.max(w.abs()),
                "{label}: field[{i}] got {gv}, want {w} (full got={gvals:?}, want={arr:?})"
            );
        }
    }

    #[test]
    fn reparent_compose_transform_corpus() {
        let raw = include_str!(concat!(
            "../../../test_fixtures/",
            "algorithms/reparent_compose_transform.json"
        ));
        let root: serde_json::Value = serde_json::from_str(raw).unwrap();
        let cases = root["cases"].as_array().unwrap();
        assert!(!cases.is_empty());

        for case in cases {
            let name = case["name"].as_str().unwrap();
            let doc_json = serde_json::to_string(&case["doc"]).unwrap();
            let doc_before = test_json_to_document(&doc_json);
            let before_idx = index_by_id(&doc_before);

            let mut model = Model::new(doc_before, None);
            model.begin_txn();
            op_apply(&mut model, &case["op"]).unwrap_or_else(|e| panic!("{name}: {e:?}"));
            model.commit_txn();

            let after_idx = index_by_id(model.document());
            for (eid, want_tf) in case["expect_transforms"].as_object().unwrap() {
                let (elem, _) = after_idx
                    .get(eid)
                    .unwrap_or_else(|| panic!("{name}: missing {eid}"));
                assert_tf_close(elem.transform(), want_tf, &format!("{name}:{eid}.transform"));
            }
            if let Some(u_map) = case
                .get("expect_unlink_transforms")
                .and_then(|v| v.as_object())
            {
                for (eid, want_ut) in u_map {
                    let (elem, _) = &after_idx[eid];
                    let mask = elem
                        .common()
                        .mask
                        .as_ref()
                        .unwrap_or_else(|| panic!("{name}:{eid} missing mask"));
                    assert_tf_close(
                        mask.unlink_transform.as_ref(),
                        want_ut,
                        &format!("{name}:{eid}.mask.unlink_transform"),
                    );
                }
            }
            if let Some(inv_ids) = case.get("check_page_invariance").and_then(|v| v.as_array()) {
                for id_v in inv_ids {
                    let eid = id_v.as_str().unwrap();
                    let pb = effective_page_transform(&before_idx, eid);
                    let pa = effective_page_transform(&after_idx, eid);
                    let want = serde_json::json!([pb.a, pb.b, pb.c, pb.d, pb.e, pb.f]);
                    assert_tf_close(Some(&pa), &want, &format!("{name}:{eid} page invariance"));
                }
            }
        }
    }

    #[test]
    fn selection_clipboard_svg_preserves_ancestor_transform() {
        let rot = Transform {
            a: 0.0,
            b: 1.0,
            c: -1.0,
            d: 0.0,
            e: 100.0,
            f: 20.0,
        };
        let rect = Element::Rect(RectElem {
            x: 10.0,
            y: 20.0,
            width: 30.0,
            height: 20.0,
            rx: 0.0,
            ry: 0.0,
            fill: None,
            stroke: None,
            fill_gradient: None,
            stroke_gradient: None,
            common: CommonProps {
                id: Some("a".to_string()),
                ..Default::default()
            },
        });
        let group = Element::Group(GroupElem {
            children: vec![Rc::new(rect)],
            common: CommonProps {
                id: Some("g".to_string()),
                transform: Some(rot),
                ..Default::default()
            },
            isolated_blending: false,
            knockout_group: false,
        });
        let doc = Document {
            layers: vec![Element::Layer(LayerElem {
                children: vec![Rc::new(group)],
                common: CommonProps::default(),
                isolated_blending: false,
                knockout_group: false,
                color: None,
            })],
            selection: vec![ElementSelection::all(vec![0, 0, 0])],
            ..Document::default()
        };
        let svg = selection_clipboard_svg(&doc).expect("clipboard svg");
        let parsed = crate::geometry::svg::svg_to_document(&svg);
        let copied = parsed
            .get_element(&vec![0, 0])
            .expect("copied rect in layer 0");
        let tf = copied.transform().expect("ancestor transform preserved");
        assert!(
            (tf.a - rot.a).abs() <= 1e-9
                && (tf.b - rot.b).abs() <= 1e-9
                && (tf.c - rot.c).abs() <= 1e-9
                && (tf.d - rot.d).abs() <= 1e-9
                && (tf.e - rot.e).abs() <= 1e-3
                && (tf.f - rot.f).abs() <= 1e-3,
            "got {tf:?}, want {rot:?}"
        );
    }
}
