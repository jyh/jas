import Foundation
import Testing
@testable import JasLib

/// Shared Scale parity corpus (`test_fixtures/algorithms/scale_wrap.json`),
/// covering `drag_to_scale_factors` and `wrap_scale_over_paths`.
/// Reference twin: `workspace_interpreter/tests/test_scale_wrap_corpus.py`.
/// Rust twins:
/// - `jas_dioxus/src/interpreter/effects.rs::scale_drag_corpus_matches_in_every_vector`
/// - `jas_dioxus/src/document/op_apply.rs::scale_wrap_corpus_matches_in_every_vector`
struct ScaleWrapCorpusTests {
    private static func isJsonBool(_ v: Any) -> Bool {
        guard let n = v as? NSNumber else { return false }
        return CFGetTypeID(n) == CFBooleanGetTypeID()
    }

    private static func jsonDiff(_ got: Any, _ expected: Any, _ path: String) -> String? {
        if got is NSNull || expected is NSNull {
            return (got is NSNull && expected is NSNull)
                ? nil
                : "\(path): got \(got), expected \(expected)"
        }
        if isJsonBool(got) || isJsonBool(expected) {
            if isJsonBool(got), isJsonBool(expected),
               let gb = got as? Bool, let eb = expected as? Bool, gb == eb {
                return nil
            }
            return "\(path): got \(got), expected \(expected)"
        }
        if let gn = got as? NSNumber, let en = expected as? NSNumber {
            let gd = gn.doubleValue
            let ed = en.doubleValue
            if abs(gd - ed) <= 1e-9 {
                return nil
            }
            return "\(path): got \(gd), expected \(ed)"
        }
        if let gs = got as? String, let es = expected as? String {
            return gs == es ? nil : "\(path): got \(gs), expected \(es)"
        }
        if let ga = got as? [Any], let ea = expected as? [Any] {
            if ga.count != ea.count {
                return "\(path): array length got \(ga.count), expected \(ea.count)"
            }
            for i in 0..<ga.count {
                if let diff = jsonDiff(ga[i], ea[i], "\(path)[\(i)]") {
                    return diff
                }
            }
            return nil
        }
        if let gd = got as? [String: Any], let ed = expected as? [String: Any] {
            let keys = Set(gd.keys).union(ed.keys).sorted()
            for k in keys {
                switch (gd[k], ed[k]) {
                case (.some(let gv), .some(let ev)):
                    if let diff = jsonDiff(gv, ev, "\(path).\(k)") {
                        return diff
                    }
                case (nil, .some):
                    return "\(path): missing key `\(k)`"
                case (.some, nil):
                    return "\(path): unexpected key `\(k)`"
                case (nil, nil):
                    break
                }
            }
            return nil
        }
        return "\(path): got \(got), expected \(expected)"
    }

    private static func fixture(_ name: String) -> URL {
        URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent().deletingLastPathComponent()
            .appendingPathComponent("test_fixtures")
            .appendingPathComponent(name)
    }

    private static func loadVectors() throws -> [[String: Any]] {
        let root = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent().deletingLastPathComponent()
        let url = root.appendingPathComponent("test_fixtures")
            .appendingPathComponent("algorithms/scale_wrap.json")
        let data = try Data(contentsOf: url)
        let obj = try JSONSerialization.jsonObject(with: data)
        let corpus = try #require(
            obj as? [String: Any],
            "scale_wrap.json must be a JSON object"
        )
        return try #require(
            corpus["vectors"] as? [[String: Any]],
            "scale_wrap.json must carry a 'vectors' array"
        )
    }

    @Test func scaleDragCorpusMatchesInEveryVector() throws {
        let vectors = try Self.loadVectors()
        let dragVectors = vectors.filter { ($0["function"] as? String) == "drag_to_scale_factors" }
        #expect(
            dragVectors.count >= 9,
            "expected at least 9 drag_to_scale_factors vectors, got \(dragVectors.count)"
        )

        var failures: [String] = []
        for vec in dragVectors {
            let name = vec["name"] as? String ?? "<unnamed>"
            let args = try #require(vec["args"] as? [Any], "\(name): missing args array")
            try #require(args.count == 7, "\(name): expected 7 args")
            let px = try #require((args[0] as? NSNumber)?.doubleValue, "\(name): px")
            let py = try #require((args[1] as? NSNumber)?.doubleValue, "\(name): py")
            let cx = try #require((args[2] as? NSNumber)?.doubleValue, "\(name): cx")
            let cy = try #require((args[3] as? NSNumber)?.doubleValue, "\(name): cy")
            let rx = try #require((args[4] as? NSNumber)?.doubleValue, "\(name): rx")
            let ry = try #require((args[5] as? NSNumber)?.doubleValue, "\(name): ry")
            let shift = try #require(
                Self.isJsonBool(args[6]) ? (args[6] as? Bool) : nil,
                "\(name): shift"
            )

            let expected = try #require(vec["expected"] as? [Any], "\(name): missing expected array")
            try #require(expected.count == 2, "\(name): expected 2 factors")
            let expSx = try #require((expected[0] as? NSNumber)?.doubleValue, "\(name): expected[0]")
            let expSy = try #require((expected[1] as? NSNumber)?.doubleValue, "\(name): expected[1]")

            let (gotSx, gotSy) = dragToScaleFactors(
                px: px, py: py, cx: cx, cy: cy, rx: rx, ry: ry, shift: shift
            )
            let ok = abs(gotSx - expSx) <= 1e-12
                && abs(gotSy - expSy) <= 1e-12
                && gotSx.sign == expSx.sign
                && gotSy.sign == expSy.sign
            if !ok {
                failures.append(
                    "\(name): got (\(gotSx), \(gotSy)) [signs (\(gotSx.sign), \(gotSy.sign))], "
                    + "expected (\(expSx), \(expSy)) [signs (\(expSx.sign), \(expSy.sign))]"
                )
            }
        }

        #expect(
            failures.isEmpty,
            "\(failures.count) of \(dragVectors.count) drag_to_scale_factors vectors differ:\n\(failures.joined(separator: "\n"))"
        )
    }

    @Test func scaleWrapCorpusMatchesInEveryVector() throws {
        let vectors = try Self.loadVectors()
        let wrapVectors = vectors.filter { ($0["function"] as? String) == "wrap_scale_over_paths" }
        #expect(
            wrapVectors.count >= 13,
            "expected at least 13 wrap_scale_over_paths vectors, got \(wrapVectors.count)"
        )

        var failures: [String] = []
        for vec in wrapVectors {
            let name = vec["name"] as? String ?? "<unnamed>"
            let docObj = try #require(vec["document"], "\(name): missing document")
            let docData = try JSONSerialization.data(withJSONObject: docObj)
            let docStr = try #require(
                String(data: docData, encoding: .utf8),
                "\(name): document not UTF-8"
            )
            let doc = testJsonToDocument(docStr)

            let rawPaths = try #require(vec["paths"] as? [[NSNumber]], "\(name): missing paths")
            let paths: [ElementPath] = rawPaths.map { $0.map { $0.intValue } }

            let m = try #require(vec["matrix"] as? [String: Any], "\(name): missing matrix")
            let matrix = Transform(
                a: try #require((m["a"] as? NSNumber)?.doubleValue, "\(name): matrix.a"),
                b: try #require((m["b"] as? NSNumber)?.doubleValue, "\(name): matrix.b"),
                c: try #require((m["c"] as? NSNumber)?.doubleValue, "\(name): matrix.c"),
                d: try #require((m["d"] as? NSNumber)?.doubleValue, "\(name): matrix.d"),
                e: try #require((m["e"] as? NSNumber)?.doubleValue, "\(name): matrix.e"),
                f: try #require((m["f"] as? NSNumber)?.doubleValue, "\(name): matrix.f")
            )

            let rawScaleStrokes = try #require(vec["scale_strokes"], "\(name): missing scale_strokes")
            let scaleStrokes = try #require(
                Self.isJsonBool(rawScaleStrokes) ? (rawScaleStrokes as? Bool) : nil,
                "\(name): scale_strokes"
            )

            let corners: (Double, Double)?
            if let rawCorners = vec["corners"], !(rawCorners is NSNull) {
                let arr = try #require(rawCorners as? [NSNumber], "\(name): corners")
                try #require(arr.count == 2, "\(name): corners count")
                corners = (arr[0].doubleValue, arr[1].doubleValue)
            } else {
                corners = nil
            }

            let out = wrapScaleOverPaths(
                doc, paths, matrix, scaleStrokes: scaleStrokes, corners: corners
            )
            let emitted = documentToTestJson(out)
            guard let emittedData = emitted.data(using: .utf8),
                  let got = try? JSONSerialization.jsonObject(with: emittedData) else {
                failures.append("\(name): emitted invalid test JSON")
                continue
            }
            guard let expected = vec["expected"] else {
                failures.append("\(name): missing expected")
                continue
            }
            if let diff = Self.jsonDiff(got, expected, "$") {
                failures.append("\(name): \(diff)")
            }
        }

        #expect(
            failures.isEmpty,
            "\(failures.count) of \(wrapVectors.count) wrap_scale_over_paths vectors differ:\n\(failures.joined(separator: "\n"))"
        )
    }

    @Test func scaledOriginalLiveCopyCorpus() throws {
        let root = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent().deletingLastPathComponent()
        let url = root.appendingPathComponent("test_fixtures")
            .appendingPathComponent("algorithms/scaled_original_live_copy.json")
        let data = try Data(contentsOf: url)
        let corpus = try #require(
            try JSONSerialization.jsonObject(with: data) as? [String: Any],
            "scaled_original_live_copy.json must be a JSON object"
        )
        let cases = try #require(
            corpus["cases"] as? [[String: Any]],
            "scaled_original_live_copy.json must carry a 'cases' array"
        )
        #expect(cases.count >= 18)

        func replay(_ svg: String, _ steps: [[String: Any]], unwrapScales: Bool, caseName: String) throws -> (Document, String?) {
            var model = Model(document: svgToDocument(svg))
            var ctrl = Controller(model: model)
            for step in steps {
                let kind = step["kind"] as? String ?? ""
                switch kind {
                case "op":
                    var op = try #require(step["op"] as? [String: Any], "\(caseName): op")
                    if unwrapScales,
                       (op["op"] as? String) == "scale_transform",
                       let wrap = op["wrap"] as? Bool, wrap {
                        op["wrap"] = false
                    }
                    model.beginTxn()
                    opApply(model, ctrl, op)
                    model.commitTxn()
                case "release_transform":
                    ctrl.releaseTransform()
                case "undo":
                    model.undo()
                case "make_symbol":
                    let path = try #require((step["path"] as? [NSNumber])?.map { $0.intValue }, "\(caseName): path")
                    let masterId = try #require(step["master_id"] as? String, "\(caseName): master_id")
                    let refId = try #require(step["ref_id"] as? String, "\(caseName): ref_id")
                    ctrl.makeSymbol(path, masterId: masterId, refId: refId)
                case "save_and_open":
                    let saved = documentToSvg(model.document)
                    model = Model(document: svgToDocument(saved))
                    ctrl = Controller(model: model)
                default:
                    return (model.document, "unknown step kind \(kind)")
                }
            }
            return (model.document, nil)
        }

        var failures: [String] = []
        for tc in cases {
            let name = tc["name"] as? String ?? "<unnamed>"
            let svg = try #require(tc["svg"] as? String, "\(name): svg")
            let steps = try #require(tc["steps"] as? [[String: Any]], "\(name): steps")
            let checks = try #require(tc["checks"] as? [String: Any], "\(name): checks")

            let (doc, stepErr) = try replay(svg, steps, unwrapScales: false, caseName: name)
            if let stepErr {
                failures.append("\(name): \(stepErr)")
                continue
            }
            if let wchk = checks["wrapper_at"] as? [String: Any],
               let path = (wchk["path"] as? [NSNumber])?.map({ $0.intValue }) {
                let elem = doc.tryGetElement(path)
                let wantTransformed = (wchk["is_transformed"] as? Bool) ?? false
                let isTransformed: Bool
                if case .live(.transformed) = elem { isTransformed = true } else { isTransformed = false }
                if isTransformed != wantTransformed {
                    failures.append("\(name): is_transformed=\(isTransformed) want \(wantTransformed)")
                }
                let wantId = wchk["id"] as? String
                if elem?.id != wantId {
                    failures.append("\(name): elem.id=\(String(describing: elem?.id)) want \(String(describing: wantId))")
                }
                if wchk.keys.contains("child_id"), case .live(.transformed(let t)) = elem {
                    let wantChildId = wchk["child_id"] as? String
                    if t.child.id != wantChildId {
                        failures.append("\(name): child.id=\(String(describing: t.child.id)) want \(String(describing: wantChildId))")
                    }
                }
            }

            if let mchk = checks["symbol_master"] as? [String: Any],
               let wantId = mchk["id"] as? String {
                let matches = doc.symbols.filter { $0.id == wantId }
                if matches.count != 1 {
                    failures.append("\(name): symbol master \(wantId) count=\(matches.count)")
                } else {
                    let m = matches[0]
                    let wantTransformed = (mchk["is_transformed"] as? Bool) ?? false
                    let isTransformed: Bool
                    if case .live(.transformed) = m { isTransformed = true } else { isTransformed = false }
                    if isTransformed != wantTransformed {
                        failures.append("\(name): symbol master is_transformed=\(isTransformed)")
                    }
                    if mchk.keys.contains("child_id"), case .live(.transformed(let t)) = m {
                        let wantChildId = mchk["child_id"] as? String
                        if t.child.id != wantChildId {
                            failures.append("\(name): symbol master child.id=\(String(describing: t.child.id)) want \(String(describing: wantChildId))")
                        }
                    }
                }
            }

            let resolver = IdIndexResolver(index: rebuildIdIndex(doc))
            for key in ["copy_bbox", "copy_bbox_2"] {
                if let bchk = checks[key] as? [String: Any],
                   let path = (bchk["path"] as? [NSNumber])?.map({ $0.intValue }),
                   let wantNums = (bchk["bbox"] as? [NSNumber])?.map({ $0.doubleValue }),
                   wantNums.count == 4 {
                    if case .live(.reference(let copy))? = doc.tryGetElement(path) {
                        var visiting = VisitSet()
                        let rings = copy.evaluateWith(precision: 0.1, resolver: resolver, visiting: &visiting)
                        let xs = rings.flatMap { $0.map { $0.0 } }
                        let ys = rings.flatMap { $0.map { $0.1 } }
                        if let minX = xs.min(), let minY = ys.min(), let maxX = xs.max(), let maxY = ys.max() {
                            let got = [minX, minY, maxX, maxY]
                            if zip(got, wantNums).contains(where: { abs($0 - $1) > 1e-3 }) {
                                failures.append("\(name): \(key) got=\(got) want=\(wantNums)")
                            }
                        } else {
                            failures.append("\(name): \(key) evaluated empty, want=\(wantNums)")
                        }
                    } else {
                        failures.append("\(name): \(key) target is not ReferenceElem")
                    }
                }
            }

            let idx = DependencyIndex.build(doc)
            if let wantDangling = checks["dangling"] as? [String], idx.dangling != wantDangling {
                failures.append("\(name): dangling=\(idx.dangling) want \(wantDangling)")
            }
            if let wantTopo = checks["topo_order"] as? [String], idx.topoOrder != wantTopo {
                failures.append("\(name): topoOrder=\(idx.topoOrder) want \(wantTopo)")
            }
            if let wantCycles = checks["cycles"] as? [String], idx.cycles != wantCycles {
                failures.append("\(name): cycles=\(idx.cycles) want \(wantCycles)")
            }
            if let findIds = checks["find_by_id"] as? [String] {
                for fid in findIds where findElementById(doc, fid) == nil {
                    failures.append("\(name): findElementById(\(fid)) returned nil")
                }
            }
            if let rdeps = checks["rdeps"] as? [String: [String]] {
                for (target, wantRefs) in rdeps {
                    let gotRefs = idx.rdeps[target] ?? []
                    if gotRefs != wantRefs {
                        failures.append("\(name): rdeps[\(target)]=\(gotRefs) want \(wantRefs)")
                    }
                }
            }
            if let orphaned = checks["orphaned"] as? [[String: Any]] {
                for ochk in orphaned {
                    let delPaths = (ochk["delete"] as? [[NSNumber]] ?? []).map { $0.map { $0.intValue } }
                    let wantOrph = ochk["expected"] as? [String] ?? []
                    let gotOrph = DependencyIndex.orphanedReferences(doc, delPaths)
                    if gotOrph != wantOrph {
                        failures.append("\(name): orphaned(\(delPaths))=\(gotOrph) want \(wantOrph)")
                    }
                }
            }
            if let wantId = checks["svg_wrapper_has_id"] as? String {
                let saved = documentToSvg(doc)
                let token = "id=\"\(wantId)\""
                let count = saved.components(separatedBy: token).count - 1
                let onWrapper = saved.split(separator: "\n").contains {
                    $0.contains("data-jas-live=\"transformed\"") && $0.contains(token)
                }
                if count != 1 || !onWrapper {
                    failures.append("\(name): saved SVG count(\(token))=\(count) onWrapper=\(onWrapper)")
                }
            }
            if (checks["doc_bounds_matches_unwrapped"] as? Bool) == true {
                let (unwrappedDoc, uErr) = try replay(svg, steps, unwrapScales: true, caseName: name)
                if let uErr {
                    failures.append("\(name): unwrapped replay error \(uErr)")
                } else {
                    let gotB = doc.bounds
                    let refB = unwrappedDoc.bounds
                    if gotB.width <= 0 || gotB.height <= 0 {
                        failures.append("\(name): doc.bounds=\(gotB) is empty (unwrapped=\(refB))")
                    } else if abs(gotB.x - refB.x) > 1e-3
                        || abs(gotB.y - refB.y) > 1e-3
                        || abs(gotB.width - refB.width) > 1e-3
                        || abs(gotB.height - refB.height) > 1e-3 {
                        failures.append("\(name): doc.bounds=\(gotB) != unwrapped=\(refB)")
                    }
                }
            }
            if (checks["unique_ids"] as? Bool) == true {
                var seen: Set<[UInt8]> = []
                var dups: [String] = []
                let visit: (Element) -> Void = { e in
                    if let eid = e.id, !eid.isEmpty {
                        let key = Array(eid.utf8)
                        if !seen.insert(key).inserted {
                            dups.append(eid)
                        }
                    }
                }
                for layer in doc.layers {
                    Element.layer(layer).forEachPart(visit)
                }
                for sym in doc.symbols {
                    sym.forEachPart(visit)
                }
                if !dups.isEmpty {
                    failures.append("\(name): duplicate ids=\(dups.sorted())")
                }
            }
        }

        #expect(
            failures.isEmpty,
            "\(failures.count) failures across \(cases.count) cases:\n\(failures.joined(separator: "\n"))"
        )
    }

    @Test func copySelectionTransformAndTogetherCorpus() throws {
        let root = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent().deletingLastPathComponent()
        let url = root.appendingPathComponent("test_fixtures")
            .appendingPathComponent("algorithms/copy_selection_transform_and_together.json")
        let data = try Data(contentsOf: url)
        let corpus = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])

        func boxOnPage(_ doc: Document, _ path: ElementPath) throws -> BBox {
            try #require(
                elementBoxOnPage(doc, path, RebuildResolver(document: doc)) { $0.geometricBounds },
                "empty bounds at \(path)"
            )
        }

        let copyCases = try #require(corpus["copy_cases"] as? [[String: Any]])
        for tc in copyCases {
            let name = try #require(tc["name"] as? String)
            let selPath = try #require((tc["select_path"] as? [NSNumber])?.map { $0.intValue })
            let dx = try #require((tc["dx"] as? NSNumber)?.doubleValue)
            let dy = try #require((tc["dy"] as? NSNumber)?.doubleValue)
            let doc = svgToDocument(try #require(tc["svg"] as? String))
            let before = try boxOnPage(doc, selPath)
            let model = Model(document: doc.replacing(selection: [ElementSelection.all(selPath)]))
            let ctrl = Controller(model: model)
            model.beginTxn()
            let err = opApply(model, ctrl, ["op": "copy_selection", "dx": dx, "dy": dy])
            model.commitTxn()
            #expect(err == nil, "\(name): copy_selection failed: \(String(describing: err))")
            var copyPath = selPath
            copyPath[copyPath.count - 1] += 1
            let after = try boxOnPage(model.document, copyPath)
            let gdx = after.x - before.x
            let gdy = after.y - before.y
            #expect(abs(gdx - dx) < 1e-3 && abs(gdy - dy) < 1e-3,
                    "\(name): copy shifted by (\(gdx), \(gdy)), expected (\(dx), \(dy))")
        }

        let togetherCases = try #require(corpus["together_cases"] as? [[String: Any]])
        for tc in togetherCases {
            let name = try #require(tc["name"] as? String)
            let doc = svgToDocument(try #require(tc["svg"] as? String))
            let model = Model(document: doc)
            let ctrl = Controller(model: model)
            let setupOps = try #require(tc["setup_ops"] as? [[String: Any]])
            for op in setupOps {
                model.beginTxn()
                let err = opApply(model, ctrl, op)
                model.commitTxn()
                #expect(err == nil, "\(name): setup op failed: \(String(describing: err))")
            }
            let measure = try #require((tc["measure_path"] as? [NSNumber])?.map { $0.intValue })
            let before = try boxOnPage(model.document, measure)
            let movePaths = try #require(tc["move_paths"] as? [[NSNumber]]).map { $0.map { $0.intValue } }
            model.setDocumentUnbracketed(
                model.document.replacing(selection: movePaths.map(ElementSelection.all)),
                intent: .selection
            )
            let dx = try #require((tc["dx"] as? NSNumber)?.doubleValue)
            let dy = try #require((tc["dy"] as? NSNumber)?.doubleValue)
            model.beginTxn()
            let err = opApply(model, ctrl, ["op": "move_selection", "dx": dx, "dy": dy])
            model.commitTxn()
            #expect(err == nil, "\(name): move_selection failed: \(String(describing: err))")
            let after = try boxOnPage(model.document, measure)
            let gdx = after.x - before.x
            let gdy = after.y - before.y
            #expect(abs(gdx - dx) < 1e-3 && abs(gdy - dy) < 1e-3,
                    "\(name): moved by (\(gdx), \(gdy)), expected (\(dx), \(dy))")
        }
    }

    @Test func copySelectionWholeCorpus() throws {
        let root = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent().deletingLastPathComponent()
        let url = root.appendingPathComponent("test_fixtures")
            .appendingPathComponent("algorithms/copy_selection_whole.json")
        let data = try Data(contentsOf: url)
        let corpus = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
        let cases = try #require(corpus["cases"] as? [[String: Any]])
        for tc in cases {
            let name = try #require(tc["name"] as? String)
            let selPath = try #require((tc["select_path"] as? [NSNumber])?.map { $0.intValue })
            var copyPath = selPath
            copyPath[copyPath.count - 1] += 1
            let cps = try #require((tc["partial_cps"] as? [NSNumber])?.map { $0.intValue })
            let dx1 = try #require((tc["dx1"] as? NSNumber)?.doubleValue)
            let dy1 = try #require((tc["dy1"] as? NSNumber)?.doubleValue)
            let dx2 = try #require((tc["dx2"] as? NSNumber)?.doubleValue)
            let dy2 = try #require((tc["dy2"] as? NSNumber)?.doubleValue)
            let baseDoc = svgToDocument(try #require(tc["svg"] as? String))
            let origElem = try #require(baseDoc.tryGetElement(selPath))

            let mSplit = Model(document: baseDoc.replacing(selection: [
                ElementSelection(path: selPath, kind: .partial(SortedCps(cps)))
            ]))
            let cSplit = Controller(model: mSplit)
            cSplit.copySelection(dx: dx1, dy: dy1)
            cSplit.moveSelection(dx: dx2, dy: dy2)
            #expect(mSplit.document.tryGetElement(selPath) == origElem, "\(name): split moved original")
            let copySplit = try #require(mSplit.document.tryGetElement(copyPath))

            let mOne = Model(document: baseDoc.replacing(selection: [
                ElementSelection(path: selPath, kind: .partial(SortedCps(cps)))
            ]))
            let cOne = Controller(model: mOne)
            cOne.copySelection(dx: dx1 + dx2, dy: dy1 + dy2)
            #expect(mOne.document.tryGetElement(selPath) == origElem, "\(name): one moved original")
            let copyOne = try #require(mOne.document.tryGetElement(copyPath))

            let mAll = Model(document: baseDoc.replacing(selection: [ElementSelection.all(selPath)]))
            let cAll = Controller(model: mAll)
            cAll.copySelection(dx: dx1 + dx2, dy: dy1 + dy2)
            #expect(mAll.document.tryGetElement(selPath) == origElem, "\(name): all moved original")
            let copyAll = try #require(mAll.document.tryGetElement(copyPath))

            #expect(copyOne == copyAll, "\(name): partial copy(dx1+dx2) != whole copy")
            let cpsSplit = copySplit.controlPointPositions
            let cpsAll = copyAll.controlPointPositions
            #expect(cpsSplit.count == cpsAll.count, "\(name): cp count \(cpsSplit.count) != \(cpsAll.count)")
            for (i, (sp, ap)) in zip(cpsSplit, cpsAll).enumerated() {
                #expect(
                    abs(sp.0 - ap.0) < 1e-9 && abs(sp.1 - ap.1) < 1e-9,
                    "\(name): cp[\(i)] (\(sp.0), \(sp.1)) != (\(ap.0), \(ap.1))"
                )
            }
        }
    }

    @Test func wrapNestedPathsCorpus() throws {
        let data = try Data(contentsOf: Self.fixture("algorithms/wrap_nested_paths.json"))
        let corpus = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
        let svg = try #require(corpus["svg"] as? String)
        let cases = try #require(corpus["cases"] as? [[String: Any]])

        func countIdP(_ elem: Element) -> Int {
            var total = elem.id == "p" ? 1 : 0
            switch elem {
            case .group(let g):
                for c in g.children { total += countIdP(c) }
            case .layer(let l):
                for c in l.children { total += countIdP(c) }
            default:
                break
            }
            return total
        }

        for tc in cases {
            let name = try #require(tc["name"] as? String)
            let op = try #require(tc["op"] as? [String: Any])
            let model = Model(document: svgToDocument(svg))
            let ctrl = Controller(model: model)
            model.beginTxn()
            let err = opApply(model, ctrl, op)
            #expect(err == nil, "\(name): opApply failed: \(String(describing: err))")
            model.commitTxn()

            let doc = model.document
            let wantLayers = try #require((tc["expect_layer_count"] as? NSNumber)?.intValue)
            #expect(doc.layers.count == wantLayers, "\(name): layer count")
            let cpath = try #require((tc["expect_new_container_path"] as? [NSNumber])?.map { $0.intValue })
            let container = try #require(doc.tryGetElement(cpath), "\(name): container missing at \(cpath)")
            let childElems: [Element]
            switch container {
            case .group(let g): childElems = g.children
            case .layer(let l): childElems = l.children
            default: childElems = []
            }
            let gotIds = childElems.compactMap(\.id)
            let wantIds = try #require(tc["expect_child_ids"] as? [String])
            #expect(gotIds == wantIds, "\(name): container child ids")

            let pCount = doc.layers.reduce(0) { $0 + countIdP(.layer($1)) }
            let wantP = try #require((tc["expect_total_p_count"] as? NSNumber)?.intValue)
            #expect(pCount == wantP, "\(name): total count of id='p'")
        }
    }

    @Test func wrappedChildOpsCorpus() throws {
        let data = try Data(contentsOf: Self.fixture("algorithms/wrapped_child_ops.json"))
        let corpus = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
        let cases = try #require(corpus["cases"] as? [[String: Any]])

        func rect(_ x: Double, _ id: String) -> Element {
            .rect(Rect(x: x, y: 0, width: 10, height: 10, id: id))
        }

        struct Leaf: Equatable {
            let id: String?
            let x: Double
            let width: Double
        }

        func sortedSelection(_ doc: Document) -> [ElementPath] {
            let paths: [ElementPath] = doc.selection.map { $0.path }
            return paths.sorted { $0.lexicographicallyPrecedes($1) }
        }

        func leaves(_ doc: Document) -> [Leaf] {
            var out: [Leaf] = []
            func walk(_ e: Element, _ parentM: Transform) {
                let m = e.transform.map { parentM.multiply($0) } ?? parentM
                switch e {
                case .live(.transformed(let t)):
                    walk(t.child, m.multiply(t.matrix))
                case .group(let g):
                    for c in g.children { walk(c, m) }
                case .layer(let l):
                    for c in l.children { walk(c, m) }
                case .rect(let r):
                    let px = ((m.a * r.x + m.c * r.y + m.e) * 1000.0).rounded() / 1000.0
                    let pw = ((m.a * r.width) * 1000.0).rounded() / 1000.0
                    out.append(Leaf(id: r.id, x: px, width: pw))
                default:
                    break
                }
            }
            for l in doc.layers { walk(.layer(l), .identity) }
            return out
        }

        for tc in cases {
            let name = try #require(tc["name"] as? String)
            let subject = try #require(tc["subject"] as? String)
            let op = try #require(tc["op"] as? [String: Any])
            let child: Element = subject == "rect"
                ? rect(10, "in")
                : .group(Group(children: [rect(10, "a"), rect(30, "b")]))
            let w: Element = .live(.transformed(TransformedElem(
                child: child, matrix: Transform.scale(2.0, 2.0), scaleStrokes: true
            )))
            let initSel = try #require((tc["initial_selection"] as? [[NSNumber]])?.map {
                ElementSelection.all($0.map { $0.intValue })
            })
            let doc = Document(
                layers: [Layer(name: "L", children: [rect(500, "before"), w, rect(900, "after")])],
                selectedLayer: 0,
                selection: initSel
            )
            let beforeLeaves = leaves(doc)
            let beforeSel = sortedSelection(doc)

            let model = Model(document: doc)
            let ctrl = Controller(model: model)
            model.beginTxn()
            let err = opApply(model, ctrl, op)
            #expect(err == nil, "\(name): opApply failed: \(String(describing: err))")
            model.commitTxn()

            let gotLeaves = leaves(model.document)
            let wantRows = try #require(tc["expect_leaves"] as? [[Any]])
            var wantLeaves: [Leaf] = []
            for row in wantRows {
                try #require(row.count == 3, "\(name): a leaf row is [id, x, width]")
                let wx = try #require(row[1] as? NSNumber).doubleValue
                let ww = try #require(row[2] as? NSNumber).doubleValue
                wantLeaves.append(Leaf(id: row[0] as? String, x: wx, width: ww))
            }
            #expect(gotLeaves == wantLeaves, "\(name): leaves")

            let gotSel = sortedSelection(model.document)
            let wantNumbers = try #require(tc["expect_selection"] as? [[NSNumber]])
            let wantPaths: [ElementPath] = wantNumbers.map { row in row.map { $0.intValue } }
            let wantSel = wantPaths.sorted { $0.lexicographicallyPrecedes($1) }
            #expect(gotSel == wantSel, "\(name): selection got \(gotSel) want \(wantSel)")
            for p in gotSel {
                #expect(model.document.tryGetElement(p) != nil, "\(name): dangling selection \(p)")
            }

            if model.canUndo {
                model.undo()
                let undoLeaves = leaves(model.document)
                #expect(undoLeaves == beforeLeaves, "\(name): undo leaves")
                let undoSel = sortedSelection(model.document)
                #expect(undoSel == beforeSel, "\(name): undo selection mismatch")
            }
        }
    }

    @Test func o424FourActsPreserveScaleStrokesOffMaskFocusAndDupId() throws {
        func drawnStrokeAndCtm(_ doc: Document, _ targetId: String) throws -> (Double, Transform) {
            var hits: [(Element, [(Transform, Bool)])] = []
            func walk(_ el: Element, _ anc: [(Transform, Bool)]) {
                if el.id == targetId { hits.append((el, anc)) }
                var nxt = anc
                if let tf = el.transform { nxt.append((tf, true)) }
                switch el {
                case .live(.transformed(let t)):
                    nxt.append((t.matrix, t.scaleStrokes))
                    walk(t.child, nxt)
                case .group(let g):
                    for c in g.children { walk(c, nxt) }
                case .layer(let l):
                    for c in l.children { walk(c, nxt) }
                default:
                    break
                }
            }
            for lay in doc.layers { walk(.layer(lay), []) }
            try #require(hits.count == 1, "\(targetId): found \(hits.count)")
            let (el, baseSteps) = hits[0]
            var steps = baseSteps
            if let tf = el.transform { steps.append((tf, true)) }
            var ctm = Transform.identity
            var sScale = 1.0
            for (t, sc) in steps {
                ctm = ctm.multiply(t)
                if sc {
                    let s = max(max(abs(t.a), abs(t.b)), max(abs(t.c), abs(t.d)))
                    if s == 0.0 {
                        sScale = 0.0
                    } else {
                        let a = t.a / s, b = t.b / s, c = t.c / s, d = t.d / s
                        sScale *= s * abs(a * d - b * c).squareRoot()
                    }
                }
            }
            let sw = (el.stroke?.width ?? 0.0) * sScale
            return (sw, ctm)
        }

        func approx(_ a: Transform, _ b: Transform) -> Bool {
            [(a.a, b.a), (a.b, b.b), (a.c, b.c), (a.d, b.d), (a.e, b.e), (a.f, b.f)]
                .allSatisfy { x, y in abs(x - y) <= 1e-5 * max(1.0, max(abs(x), abs(y))) }
        }

        func mkRect(_ id: String, _ x: Double, mask: Mask? = nil) -> Element {
            .rect(Rect(x: x, y: 10.0, width: 20.0, height: 20.0,
                       stroke: Stroke(color: .black, width: 2.0), mask: mask, id: id))
        }
        func mkMask() -> Mask {
            Mask(subtreeElement: .group(Group(children: [mkRect("mc", 0.0)])),
                 clip: true, invert: false, disabled: false, linked: true, unlinkTransform: nil)
        }

        // 1. All 4 acts on scale2 OFF > Group + M2 mask focus + undo
        for act in ["group_selection", "wrap_in_layer", "unpack_group_at", "ungroup_selection"] {
            let w = Element.live(.transformed(TransformedElem(
                child: .group(Group(children: [mkRect("a", 0.0), mkRect("b", 30.0, mask: mkMask())])),
                matrix: .scale(2.0, 2.0),
                scaleStrokes: false
            )))
            let doc = Document(layers: [Layer(name: "L1", children: [w, mkRect("after", 80.0)])])
            let m = Model(document: doc)
            let ctrl = Controller(model: m)
            let origFocus: ElementPath = [0, 0, 0, 1]
            m.editingTarget = .mask(origFocus)
            m.maskIsolationPath = origFocus
            m.beginTxn()
            switch act {
            case "group_selection":
                ctrl.setSelection([.all(origFocus), .all([0, 1])])
                ctrl.groupSelection()
            case "wrap_in_layer":
                _ = applyWrapInLayer(m, [origFocus], "L2", nil)
            case "unpack_group_at":
                _ = applyUnpackGroupAt(m, [0, 0, 0])
            default:
                ctrl.setSelection([.all([0, 0, 0])])
                ctrl.ungroupSelection()
            }
            m.commitTxn()
            let (swB, ctmB) = try drawnStrokeAndCtm(m.document, "b")
            #expect(abs(swB - 2.0) <= 1e-6, "\(act): drawn stroke \(swB) != 2.0")
            #expect(approx(ctmB, .scale(2.0, 2.0)), "\(act): ctm \(ctmB)")
            guard case .mask(let fp) = m.editingTarget else {
                Issue.record("\(act): mask focus lost")
                continue
            }
            #expect(m.maskIsolationPath == fp, "\(act): maskIsolationPath mismatch")
            let focused = try #require(m.document.tryGetElement(fp))
            #expect(focused.id == "b")
            #expect(focused.mask != nil)
            m.undo()
            #expect(m.editingTarget == .mask(origFocus))
            #expect(m.maskIsolationPath == origFocus)
        }

        // 2. Nested OFF-in-ON, ON-in-OFF, L1 (k==0), L2 (small), L3 (huge)
        let nestedCases: [(String, Transform, Bool, Transform, Bool)] = [
            ("off_in_on", .scale(3.0, 3.0), true, .scale(2.0, 2.0), false),
            ("on_in_off", .scale(2.0, 2.0), false, .scale(3.0, 3.0), true),
            ("l1_rank1_on_in_off", .scale(2.0, 2.0), false, .scale(2.0, 0.0), true),
            ("l2_small_on_in_off", .scale(2.0, 2.0), false, .scale(1e-5, 1e-5), true),
            ("l3_huge_on_in_off", .scale(2.0, 2.0), false, .scale(1e200, 1e200), true),
        ]
        for (label, om, oon, im, ion) in nestedCases {
            let grp = Element.group(Group(children: [mkRect("r1", 10.0), mkRect("r2", 40.0)]))
            let inner = Element.live(.transformed(TransformedElem(child: grp, matrix: im, scaleStrokes: ion)))
            let outer = Element.live(.transformed(TransformedElem(child: inner, matrix: om, scaleStrokes: oon)))
            let doc = Document(layers: [Layer(name: "L1", children: [outer])])
            let (sw0, ctm0) = try drawnStrokeAndCtm(doc, "r1")
            let m = Model(document: doc)
            m.beginTxn()
            _ = applyUnpackGroupAt(m, [0, 0, 0, 0])
            m.commitTxn()
            let (sw1, ctm1) = try drawnStrokeAndCtm(m.document, "r1")
            #expect(abs(sw1 - sw0) <= 1e-5 * max(1.0, abs(sw0)), "\(label): stroke \(sw1) != \(sw0)")
            #expect(approx(ctm1, ctm0), "\(label): ctm \(ctm1) != \(ctm0)")
        }

        // 3. M1: Duplicate-ID <use> (non-OFF, OFF with k=2, and pure OFF with k=1)
        let turn = Transform.rotate(30.0)
        for (mode, wantU) in [
            ("non_off", Transform.scale(0.5, 0.5)),
            ("off_k2", Transform.scale(0.5, 0.5)),
            ("off_k1", Transform.identity),
        ] {
            let gInner = Element.group(Group(children: [mkRect("dup", 5.0)], transform: turn))
            let layMid = Element.layer(Layer(name: "Mid", children: [gInner], id: "dup"))
            let gOuter = Element.group(Group(
                children: [layMid],
                transform: mode == "off_k1" ? nil : .scale(2.0, 2.0)
            ))
            let topChild: Element = mode == "non_off"
                ? gOuter
                : .live(.transformed(TransformedElem(child: gOuter, matrix: .scale(3.0, 3.0), scaleStrokes: false)))
            let useEl = Element.live(.reference(ReferenceElem(target: ElementRef("dup"), name: nil, id: "u1")))
            let gOuterP: ElementPath = mode == "non_off" ? [0, 0] : [0, 0, 0]
            let gInnerP: ElementPath = mode == "non_off" ? [0, 0, 0, 0] : [0, 0, 0, 0, 0]
            let doc = Document(
                layers: [Layer(name: "L1", children: [topChild, useEl])],
                selection: [.all(gOuterP), .all(gInnerP)]
            )
            let m = Model(document: doc)
            let ctrl = Controller(model: m)
            m.beginTxn()
            ctrl.ungroupSelection()
            m.commitTxn()
            let u1 = try #require(m.document.layers[0].children.last)
            #expect(u1.id == "u1")
            let gotU = u1.transform ?? .identity
            #expect(approx(gotU, wantU), "M1 \(mode): u1.transform=\(gotU), want=\(wantU)")
        }
    }
}
