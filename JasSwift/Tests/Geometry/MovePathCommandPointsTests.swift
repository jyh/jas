import Testing
import Foundation
@testable import JasLib

private func movePathFixtureURL() -> URL {
    URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent()
        .deletingLastPathComponent()
        .deletingLastPathComponent()
        .deletingLastPathComponent()
        .appendingPathComponent("test_fixtures")
        .appendingPathComponent("algorithms/move_path_command_points.json")
}

@Test func movePathCommandPointsCorpus() throws {
    let data = try Data(contentsOf: movePathFixtureURL())
    let root = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
    let cases = try #require(root["cases"] as? [[String: Any]])
    #expect(!cases.isEmpty)

    for c in cases {
        let name = try #require(c["name"] as? String)
        let docData = try JSONSerialization.data(withJSONObject: try #require(c["doc"]))
        let docJson = try #require(String(data: docData, encoding: .utf8))
        let doc = testJsonToDocument(docJson)

        let expData = try JSONSerialization.data(withJSONObject: try #require(c["expected"]))
        let expJson = try #require(String(data: expData, encoding: .utf8))
        let want = documentToTestJson(testJsonToDocument(expJson))

        let dx = try #require((c["dx"] as? NSNumber)?.doubleValue)
        let dy = try #require((c["dy"] as? NSNumber)?.doubleValue)

        let model = Model(document: doc)
        let ctrl = Controller(model: model)
        model.beginTxn()
        let err = opApply(model, ctrl, ["op": "move_selection", "dx": dx, "dy": dy])
        model.commitTxn()
        #expect(err == nil, "\(name): opApply error \(String(describing: err))")

        let got = documentToTestJson(model.document)
        #expect(got == want, "\(name): document mismatch")
    }
}

@Test func pathHandleBehindNonCubicCorpus() throws {
    let url = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent()
        .deletingLastPathComponent()
        .deletingLastPathComponent()
        .deletingLastPathComponent()
        .appendingPathComponent("test_fixtures")
        .appendingPathComponent("algorithms/path_handle_behind_non_cubic.json")
    let data = try Data(contentsOf: url)
    let root = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])

    func num(_ d: [String: Any], _ k: String) throws -> Double {
        try #require((d[k] as? NSNumber)?.doubleValue, "missing \(k)")
    }
    func parseCmd(_ c: [String: Any]) throws -> PathCommand {
        let op = try #require(c["op"] as? String)
        switch op {
        case "L": return .lineTo(try num(c, "x"), try num(c, "y"))
        case "C": return .curveTo(
            x1: try num(c, "x1"), y1: try num(c, "y1"),
            x2: try num(c, "x2"), y2: try num(c, "y2"),
            x: try num(c, "x"), y: try num(c, "y")
        )
        case "Q": return .quadTo(
            x1: try num(c, "x1"), y1: try num(c, "y1"),
            x: try num(c, "x"), y: try num(c, "y")
        )
        case "S": return .smoothCurveTo(
            x2: try num(c, "x2"), y2: try num(c, "y2"),
            x: try num(c, "x"), y: try num(c, "y")
        )
        case "T": return .smoothQuadTo(try num(c, "x"), try num(c, "y"))
        case "A": return .arcTo(
            rx: try num(c, "rx"), ry: try num(c, "ry"),
            rotation: try num(c, "rotation"),
            largeArc: try #require(c["large_arc"] as? Bool),
            sweep: try #require(c["sweep"] as? Bool),
            x: try num(c, "x"), y: try num(c, "y")
        )
        default: throw NSError(domain: "PathHandleTests", code: 1)
        }
    }
    func expectPt(_ got: (Double, Double)?, _ wantAny: Any?, _ label: String, tol: Double = 1e-6) {
        if wantAny == nil || wantAny is NSNull {
            #expect(got == nil, "\(label): expected nil, got \(String(describing: got))")
        } else if let arr = wantAny as? [NSNumber], arr.count == 2 {
            let g = got
            #expect(g != nil, "\(label): expected [\(arr[0]), \(arr[1])], got nil")
            if let g {
                #expect(
                    abs(g.0 - arr[0].doubleValue) < tol && abs(g.1 - arr[1].doubleValue) < tol,
                    "\(label): (\(g.0), \(g.1)) != (\(arr[0]), \(arr[1]))"
                )
            }
        } else {
            Issue.record("\(label): bad expected value")
        }
    }

    let nxt = PathCommand.curveTo(x1: 95.0, y1: 80.0, x2: 115.0, y2: 80.0, x: 130.0, y: 60.0)
    let handleCases = try #require(root["handle_ops_cases"] as? [[String: Any]])
    for c in handleCases {
        let name = try #require(c["name"] as? String)
        let inc = try parseCmd(try #require(c["incoming"] as? [String: Any]))
        let d: [PathCommand] = [.moveTo(20.0, 60.0), inc, nxt]

        let (hIn, hOut) = pathHandlePositions(d, anchorIdx: 1)
        expectPt(hIn, c["expect_in"], "\(name).pos.in")
        expectPt(hOut, c["expect_out"], "\(name).pos.out")
        #expect(isSmoothPoint(d, anchorIdx: 1), "\(name): expected smooth")

        let moved = movePathHandle(d, anchorIdx: 1, handleType: "out", dx: 10.0, dy: -15.0)
        if case .curveTo(let x1, let y1, _, _, _, _) = moved[2] {
            #expect(abs(x1 - 105.0) < 1e-6 && abs(y1 - 65.0) < 1e-6, "\(name).move.out")
        } else {
            Issue.record("\(name): expected curveTo at moved[2]")
        }
        let inChanged = Array(moved[..<2]) != Array(d[..<2])
        let wantInChanged = try #require(c["expect_in_changes_on_out_drag"] as? Bool)
        #expect(inChanged == wantInChanged, "\(name): inChanged=\(inChanged) want \(wantInChanged)")

        let indep = movePathHandleIndependent(d, anchorIdx: 1, handleType: "out", dx: 10.0, dy: -15.0)
        if case .curveTo(let x1, let y1, _, _, _, _) = indep[2] {
            #expect(abs(x1 - 105.0) < 1e-6 && abs(y1 - 65.0) < 1e-6, "\(name).indep.out")
        } else {
            Issue.record("\(name): expected curveTo at indep[2]")
        }
        #expect(Array(indep[..<2]) == Array(d[..<2]), "\(name): cusp drag changed incoming")

        let corner = convertSmoothToCorner(d, anchorIdx: 1)
        #expect(!isSmoothPoint(corner, anchorIdx: 1), "\(name): smooth->corner stayed smooth")
        let (chIn, chOut) = pathHandlePositions(corner, anchorIdx: 1)
        #expect(chIn == nil && chOut == nil, "\(name): handles remained")

        let smooth = convertCornerToSmooth(corner, anchorIdx: 1, hx: 90.0, hy: 70.0)
        let (shIn, shOut) = pathHandlePositions(smooth, anchorIdx: 1)
        expectPt(shIn, c["expect_smooth_in_after_corner_to_smooth"], "\(name).smooth.in")
        expectPt(shOut, [NSNumber(value: 90.0), NSNumber(value: 70.0)], "\(name).smooth.out")

        let dLine: [PathCommand] = [.moveTo(20.0, 60.0), inc, .lineTo(130.0, 60.0)]
        let smoothLine = convertCornerToSmooth(dLine, anchorIdx: 1, hx: 90.0, hy: 70.0)
        let (_, slOut) = pathHandlePositions(smoothLine, anchorIdx: 1)
        expectPt(slOut, [NSNumber(value: 90.0), NSNumber(value: 70.0)], "\(name).smooth_line.out")

        // Order 345(b): convertCornerToSmooth on a LineTo after Q/S/T/A (anchorIdx = 2).
        let smoothAfter = convertCornerToSmooth(dLine, anchorIdx: 2, hx: 140.0, hy: 75.0)
        if case .curveTo(let x1, let y1, let x2, let y2, _, _) = smoothAfter[2] {
            expectPt((x1, y1), c["expect_line_after_incoming_c1"], "\(name).after_line.c1")
            expectPt((x2, y2), c["expect_line_after_incoming_c2"], "\(name).after_line.c2")
        } else {
            Issue.record("\(name).after_line: expected curveTo at smoothAfter[2]")
        }
    }

    let ctrlCases = try #require(root["controller_rotated_cases"] as? [[String: Any]])
    for c in ctrlCases {
        let name = try #require(c["name"] as? String)
        let doc = svgToDocument(try #require(c["svg"] as? String))
        let model = Model(document: doc)
        let ctrl = Controller(model: model)
        let path = try #require((c["path"] as? [NSNumber])?.map { $0.intValue })
        let anchorIdx = try #require(c["anchor_idx"] as? Int)
        let handleType = try #require(c["handle_type"] as? String)
        let dx = try num(c, "dx")
        let dy = try num(c, "dy")
        ctrl.movePathHandle(path, anchorIdx: anchorIdx, handleType: handleType, dx: dx, dy: dy)
        guard case .path(let pe) = model.document.tryGetElement(path) else {
            Issue.record("\(name): expected Path")
            continue
        }
        let (_, gotOut) = pathHandlePositions(pe.d, anchorIdx: anchorIdx)
        expectPt(gotOut, c["expect_out"], "\(name).ctrl.out", tol: 1e-4)
    }
}
