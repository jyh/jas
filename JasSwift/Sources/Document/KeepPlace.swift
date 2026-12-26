import Foundation

/// Preserve on-page geometry across reparenting operations
/// (`transcripts/EDIT_SEMANTICS_FREEZE.md` §3.4, COMPOSE).
///
/// When an element moves from ancestor transform chain `oldAnc` to `newAnc`,
/// its own transform is premultiplied by `M = F_new^-1 * F_old` (after canceling
/// shared leading ancestors so ungrouping under a singular outer container still
/// composes without inverting the outer frame). If the remaining `F_new` is
/// singular (`|det| < 1e-12`), the element's transform is left unchanged. An
/// element with an unlinked mask (`!mask.linked`) updates `mask.unlinkTransform`
/// by the same `M`.
///
/// Live copies (`ReferenceElem`) draw their target with the target's own
/// transform under `instanceTransform`; whenever an element with an `id` has its
/// own transform premultiplied by `M_target` (and a copy's own frame changes by
/// `M_copy`), the copy's `transform` becomes
/// `M_copy * T * I * M_target^-1 * I^-1`.
///
/// Mirrors Python `jas/document/keep_place.py` and Rust `document::keep_place`.
enum KeepPlace {
    static func transformsNear(_ a: Transform, _ b: Transform) -> Bool {
        let pairs: [(Double, Double)] = [
            (a.a, b.a), (a.b, b.b), (a.c, b.c),
            (a.d, b.d), (a.e, b.e), (a.f, b.f),
        ]
        return pairs.allSatisfy { x, y in
            abs(x - y) <= 1e-9 * max(1.0, max(abs(x), abs(y)))
        }
    }

    private static func transformIsFinite(_ t: Transform) -> Bool {
        t.a.isFinite && t.b.isFinite && t.c.isFinite
            && t.d.isFinite && t.e.isFinite && t.f.isFinite
    }

    /// Non-nil transforms of all proper ancestors of `path` in `doc`, including
    /// each enclosing `TransformedElem`'s `matrix`.
    static func ancestorTransforms(_ doc: Document, _ path: ElementPath) -> [Transform] {
        guard path.count > 1 else { return [] }
        var out: [Transform] = []
        for depth in 1..<path.count {
            guard let anc = doc.tryGetElement(Array(path.prefix(depth))) else { break }
            if let tf = anc.transform {
                out.append(tf)
            }
            if case .live(.transformed(let t)) = anc {
                out.append(t.matrix)
            }
        }
        return out
    }

    private static func product(_ ts: ArraySlice<Transform>) -> Transform {
        var acc = Transform.identity
        for t in ts {
            acc = acc.multiply(t)
        }
        return acc
    }

    private static func relativeTransform(
        _ oldAnc: [Transform], _ newAnc: [Transform]
    ) -> Transform? {
        var k = 0
        let limit = min(oldAnc.count, newAnc.count)
        while k < limit && transformsNear(oldAnc[k], newAnc[k]) {
            k += 1
        }
        let b = product(oldAnc[k...])
        let c = product(newAnc[k...])
        let m: Transform
        if transformsNear(c, .identity) {
            m = b
        } else {
            guard let cInv = c.inverse() else { return nil }
            m = cInv.multiply(b)
        }
        if !transformIsFinite(m) || transformsNear(m, .identity) {
            return nil
        }
        return m
    }

    private static func applyFrameChange(_ elem: Element, _ m: Transform) -> Element {
        let tOld = elem.transform ?? .identity
        let tNew = m.multiply(tOld)
        var out = elem.withTransformOpt(transformsNear(tNew, .identity) ? nil : tNew)
        if let mask = out.mask, !mask.linked {
            let uOld = mask.unlinkTransform ?? .identity
            let uNew = m.multiply(uOld)
            let updatedMask = Mask(
                subtreeElement: mask.subtreeElement,
                clip: mask.clip,
                invert: mask.invert,
                disabled: mask.disabled,
                linked: mask.linked,
                unlinkTransform: transformsNear(uNew, .identity) ? nil : uNew
            )
            out = withMask(out, mask: updatedMask)
        }
        return out
    }

    private static func compensateReferences(
        _ elem: Element, _ named: [[UInt8]: Transform]
    ) -> Element {
        var cur = elem
        var maskDelta: Transform? = nil
        if case .live(.reference(var r)) = cur {
            let key = Array(r.target.id.utf8)
            if let mTarget = named[key], let back = mTarget.inverse() {
                let tCur = r.transform ?? .identity
                let tNewOpt: Transform?
                let dmOpt: Transform?
                if let inst = r.instanceTransform {
                    if let away = inst.inverse() {
                        tNewOpt = tCur.multiply(inst).multiply(back).multiply(away)
                        dmOpt = inst.multiply(mTarget).multiply(away)
                    } else {
                        tNewOpt = nil
                        dmOpt = nil
                    }
                } else {
                    tNewOpt = tCur.multiply(back)
                    dmOpt = mTarget
                }
                if let tNew = tNewOpt, transformIsFinite(tNew) {
                    r.transform = transformsNear(tNew, .identity) ? nil : tNew
                    cur = .live(.reference(r))
                    if let dm = dmOpt, transformIsFinite(dm), !transformsNear(dm, .identity) {
                        maskDelta = dm
                    }
                }
            }
        }
        if let mask = cur.mask {
            var newSub = compensateReferences(mask.subtreeElement, named)
            if mask.linked, let dm = maskDelta {
                newSub = applyFrameChange(newSub, dm)
            }
            if newSub != mask.subtreeElement {
                let updatedMask = Mask(
                    subtreeElement: newSub,
                    clip: mask.clip,
                    invert: mask.invert,
                    disabled: mask.disabled,
                    linked: mask.linked,
                    unlinkTransform: mask.unlinkTransform
                )
                cur = withMask(cur, mask: updatedMask)
            }
        }
        switch cur {
        case .group(let g):
            let newKids = g.children.map { compensateReferences($0, named) }
            return newKids == g.children ? cur : .group(g.withChildren(newKids))
        case .layer(let l):
            let newKids = l.children.map { compensateReferences($0, named) }
            return newKids == l.children ? cur : .layer(l.withChildren(newKids))
        case .live(.compoundShape(var cs)):
            let newOps = cs.operands.map { compensateReferences($0, named) }
            if newOps != cs.operands {
                cs.operands = newOps
                return .live(.compoundShape(cs))
            }
            return cur
        case .live(.transformed(var t)):
            let newChild = compensateReferences(t.child, named)
            if newChild != t.child {
                t.child = newChild
                return .live(.transformed(t))
            }
            return cur
        default:
            return cur
        }
    }

    /// Compose ancestor frame changes for each moved path in `doc` and compensate
    /// live copies (`ReferenceElem`) referencing changed originals.
    static func keepPlace(_ doc: Document, moved: [ElementPath: [Transform]]) -> Document {
        guard !moved.isEmpty else { return doc }

        var ancestorPrefixes: Set<ElementPath> = []
        for p in moved.keys where p.count > 1 {
            for depth in 1..<p.count {
                ancestorPrefixes.insert(Array(p.prefix(depth)))
            }
        }

        var named: [[UInt8]: Transform] = [:]

        func walk(_ elem: Element, _ path: ElementPath, _ newAnc: [Transform]) -> Element {
            let ownTf = elem.transform
            var updated = elem
            var childAnc: [Transform]
            if let oldAnc = moved[path], let m = relativeTransform(oldAnc, newAnc) {
                updated = applyFrameChange(elem, m)
                if let eid = elem.id {
                    let key = Array(eid.utf8)
                    if named[key] == nil {
                        named[key] = m
                    }
                }
                childAnc = oldAnc
            } else {
                childAnc = newAnc
            }
            if let tf = ownTf {
                childAnc.append(tf)
            }
            if ancestorPrefixes.contains(path) {
                switch updated {
                case .group(let g):
                    let newKids = g.children.enumerated().map { i, c in
                        walk(c, path + [i], childAnc)
                    }
                    if newKids != g.children {
                        updated = .group(g.withChildren(newKids))
                    }
                case .layer(let l):
                    let newKids = l.children.enumerated().map { i, c in
                        walk(c, path + [i], childAnc)
                    }
                    if newKids != l.children {
                        updated = .layer(l.withChildren(newKids))
                    }
                case .live(.transformed(var t)):
                    var innerAnc = childAnc
                    innerAnc.append(t.matrix)
                    let newChild = walk(t.child, path + [0], innerAnc)
                    if newChild != t.child {
                        t.child = newChild
                        updated = .live(.transformed(t))
                    }
                default:
                    break
                }
            }
            return updated
        }

        var newLayers: [Layer] = []
        newLayers.reserveCapacity(doc.layers.count)
        for (i, layer) in doc.layers.enumerated() {
            let walked = walk(.layer(layer), [i], [])
            if case .layer(let l) = walked {
                newLayers.append(l)
            } else {
                newLayers.append(layer)
            }
        }
        var newSymbols = doc.symbols
        if !named.isEmpty {
            newLayers = newLayers.map { layer in
                if case .layer(let l) = compensateReferences(.layer(layer), named) {
                    return l
                }
                return layer
            }
            if !doc.symbols.isEmpty {
                newSymbols = doc.symbols.map { compensateReferences($0, named) }
            }
        }
        return doc.replacing(layers: newLayers, symbols: newSymbols)
    }

    /// Apply `keepPlace` given `(oldPath, newPath)` pairs.
    static func keepPlaceFromMoves(
        _ oldDoc: Document,
        _ newDoc: Document,
        _ moves: [(ElementPath, ElementPath)]
    ) -> Document {
        var moved: [ElementPath: [Transform]] = [:]
        moved.reserveCapacity(moves.count)
        for (oldP, newP) in moves {
            moved[newP] = ancestorTransforms(oldDoc, oldP)
        }
        return keepPlace(newDoc, moved: moved)
    }

    /// One ancestor frame step, tracking whether it scales stroke widths.
    struct AncestorStep {
        let transform: Transform
        let scaleStrokes: Bool
    }

    /// Ordered ancestor frame steps (outer -> inner) of `path` in `doc`.
    static func ancestorSteps(_ doc: Document, _ path: ElementPath) -> [AncestorStep] {
        guard path.count > 1 else { return [] }
        var out: [AncestorStep] = []
        for depth in 1..<path.count {
            guard let anc = doc.tryGetElement(Array(path.prefix(depth))) else { break }
            if let tf = anc.transform {
                out.append(AncestorStep(transform: tf, scaleStrokes: true))
            }
            if case .live(.transformed(let t)) = anc {
                out.append(AncestorStep(transform: t.matrix, scaleStrokes: t.scaleStrokes))
            }
        }
        return out
    }

    private static func productSteps(_ steps: ArraySlice<AncestorStep>) -> Transform {
        var acc = Transform.identity
        for st in steps {
            acc = acc.multiply(st.transform)
        }
        return acc
    }

    private static func safeUniformScale(_ t: Transform) -> Double {
        let s = max(max(abs(t.a), abs(t.b)), max(abs(t.c), abs(t.d)))
        if s == 0.0 { return 0.0 }
        if !s.isFinite { return .infinity }
        let a = t.a / s, b = t.b / s, c = t.c / s, d = t.d / s
        return s * abs(a * d - b * c).squareRoot()
    }

    private static func strokeScale(_ steps: ArraySlice<AncestorStep>) -> Double {
        var acc = 1.0
        for st in steps where st.scaleStrokes {
            acc *= safeUniformScale(st.transform)
        }
        return acc
    }

    private static func isSimilarityWithScale(_ m: Transform, _ k: Double) -> Bool {
        let s = max(max(max(abs(m.a), abs(m.b)), max(abs(m.c), abs(m.d))), abs(k))
        if s == 0.0 { return true }
        if !s.isFinite { return false }
        let a = m.a / s, b = m.b / s, c = m.c / s, d = m.d / s, ks = k / s
        let n1 = a * a + b * b
        let n2 = c * c + d * d
        let dot = a * c + b * d
        let k2 = ks * ks
        let tol = 1e-9 * max(max(k2, n1), max(n2, 1e-30))
        return abs(n1 - k2) <= tol && abs(n2 - k2) <= tol && abs(dot) <= tol
    }

    private static func relativeFrame(
        _ oldAnc: [AncestorStep], _ newAnc: [AncestorStep]
    ) -> (Transform, Double, Bool)? {
        var i = 0
        let limit = min(oldAnc.count, newAnc.count)
        while i < limit
            && oldAnc[i].scaleStrokes == newAnc[i].scaleStrokes
            && transformsNear(oldAnc[i].transform, newAnc[i].transform)
        {
            i += 1
        }
        let b = productSteps(oldAnc[i...])
        let c = productSteps(newAnc[i...])
        let m: Transform
        if transformsNear(c, .identity) {
            m = b
        } else {
            guard let cInv = c.inverse() else { return nil }
            m = cInv.multiply(b)
        }
        if !transformIsFinite(m) { return nil }
        let hasOff = oldAnc[i...].contains(where: { !$0.scaleStrokes })
            || newAnc[i...].contains(where: { !$0.scaleStrokes })
        if !hasOff {
            return transformsNear(m, .identity) ? nil : (m, 1.0, false)
        }
        let sOld = strokeScale(oldAnc[i...])
        let sNew = strokeScale(newAnc[i...])
        if !sOld.isFinite || !sNew.isFinite || sNew == 0.0 {
            return transformsNear(m, .identity) ? nil : (m, 1.0, false)
        }
        var k = sOld / sNew
        if !k.isFinite {
            return transformsNear(m, .identity) ? nil : (m, 1.0, false)
        }
        if abs(k - 1.0) <= 1e-9 { k = 1.0 }
        if k == 0.0 || isSimilarityWithScale(m, k) {
            return transformsNear(m, .identity) ? nil : (m, k, false)
        }
        if k != 1.0 {
            let invK = 1.0 / k
            if !invK.isFinite || !transformIsFinite(m.multiply(.scale(invK, invK))) {
                return transformsNear(m, .identity) ? nil : (m, k, false)
            }
        }
        return (m, k, true)
    }

    private static func hasOffAncestor(
        _ doc: Document, _ moved: [ElementPath: [AncestorStep]]
    ) -> Bool {
        if moved.values.contains(where: { anc in anc.contains(where: { !$0.scaleStrokes }) }) {
            return true
        }
        for p in moved.keys where p.count > 1 {
            for depth in 1..<p.count {
                guard let anc = doc.tryGetElement(Array(p.prefix(depth))) else { break }
                if case .live(.transformed(let t)) = anc, !t.scaleStrokes {
                    return true
                }
            }
        }
        return false
    }

    /// Opt-in 4-act `keepPlace` preserving Scale Strokes OFF wrappers.
    ///
    /// Fast-paths directly to untouched `keepPlace` whenever no OFF wrapper
    /// stands above any moved path in its old or new location. Returns
    /// `(newDoc, wrappedPaths)` where `wrappedPaths` (in post-order) lists every
    /// path newly wrapped in `TransformedElem` by `kept`, so callers can append
    /// `.rewrapGroup` remaps and preserve mask/typing focus.
    static func keepPlacePreservingOff(
        _ doc: Document, moved: [ElementPath: [AncestorStep]]
    ) -> (Document, [ElementPath]) {
        guard !moved.isEmpty else { return (doc, []) }
        if !hasOffAncestor(doc, moved) {
            var plain: [ElementPath: [Transform]] = [:]
            plain.reserveCapacity(moved.count)
            for (p, anc) in moved {
                plain[p] = anc.map { $0.transform }
            }
            return (keepPlace(doc, moved: plain), [])
        }

        var ancestorPrefixes: Set<ElementPath> = []
        for p in moved.keys where p.count > 1 {
            for depth in 1..<p.count {
                ancestorPrefixes.insert(Array(p.prefix(depth)))
            }
        }

        var named: [[UInt8]: Transform] = [:]
        var wrappedPaths: [ElementPath] = []

        func walk(_ elem: Element, _ path: ElementPath, _ newAnc: [AncestorStep]) -> Element {
            let ownTf = elem.transform
            let oldAnc = moved[path]
            var rel = oldAnc.flatMap { relativeFrame($0, newAnc) }
            if let (m, k, useKept) = rel, useKept, k != 1.0 {
                let sk = Transform.scale(k, k)
                if !transformIsFinite(sk)
                    || (ownTf.map { !transformIsFinite(sk.multiply($0)) } ?? false)
                {
                    rel = transformsNear(m, .identity) ? nil : (m, k, false)
                }
            }
            var childAnc: [AncestorStep]
            if let (m, k, useKept) = rel {
                if let eid = elem.id {
                    let key = Array(eid.utf8)
                    if named[key] == nil {
                        if useKept {
                            named[key] = k == 1.0 ? .identity : .scale(k, k)
                        } else {
                            named[key] = m
                        }
                    }
                }
                childAnc = oldAnc!
            } else {
                childAnc = newAnc
            }
            if let tf = ownTf {
                childAnc.append(AncestorStep(transform: tf, scaleStrokes: true))
            }
            var updated = elem
            if ancestorPrefixes.contains(path) {
                switch updated {
                case .group(let g):
                    let newKids = g.children.enumerated().map { i, c in
                        walk(c, path + [i], childAnc)
                    }
                    if newKids != g.children {
                        updated = .group(g.withChildren(newKids))
                    }
                case .layer(let l):
                    let newKids = l.children.enumerated().map { i, c in
                        walk(c, path + [i], childAnc)
                    }
                    if newKids != l.children {
                        updated = .layer(l.withChildren(newKids))
                    }
                case .live(.transformed(var t)):
                    var innerAnc = childAnc
                    innerAnc.append(AncestorStep(transform: t.matrix, scaleStrokes: t.scaleStrokes))
                    let newChild = walk(t.child, path + [0], innerAnc)
                    if newChild != t.child {
                        t.child = newChild
                        updated = .live(.transformed(t))
                    }
                default:
                    break
                }
            }
            if let (m, k, useKept) = rel {
                if useKept {
                    updated = .live(.transformed(kept(updated, m, k)))
                    wrappedPaths.append(path)
                } else {
                    updated = applyFrameChange(updated, m)
                }
            }
            return updated
        }

        var newLayers: [Layer] = []
        newLayers.reserveCapacity(doc.layers.count)
        for (i, layer) in doc.layers.enumerated() {
            let walked = walk(.layer(layer), [i], [])
            if case .layer(let l) = walked {
                newLayers.append(l)
            } else {
                newLayers.append(layer)
            }
        }
        var newSymbols = doc.symbols
        named = named.filter { !transformsNear($0.value, .identity) }
        if !named.isEmpty {
            newLayers = newLayers.map { layer in
                if case .layer(let l) = compensateReferences(.layer(layer), named) {
                    return l
                }
                return layer
            }
            if !doc.symbols.isEmpty {
                newSymbols = doc.symbols.map { compensateReferences($0, named) }
            }
        }
        return (doc.replacing(layers: newLayers, symbols: newSymbols), wrappedPaths)
    }

    /// Apply `keepPlacePreservingOff` given `(oldPath, newPath)` pairs.
    static func keepPlaceFromMovesPreservingOff(
        _ oldDoc: Document,
        _ newDoc: Document,
        _ moves: [(ElementPath, ElementPath)]
    ) -> (Document, [ElementPath]) {
        var moved: [ElementPath: [AncestorStep]] = [:]
        moved.reserveCapacity(moves.count)
        for (oldP, newP) in moves {
            moved[newP] = ancestorSteps(oldDoc, oldP)
        }
        return keepPlacePreservingOff(newDoc, moved: moved)
    }
}
