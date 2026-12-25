// Row 879: click, Direct/Group Selection marquees, Magic Wand, and live-copy
// marquee resolution over TransformedElem wrappers (Mac arm).
//
// Replays `test_fixtures/algorithms/selection_transformed_wrappers.json` on
// `test_fixtures/svg/transformed_hidden_locked.svg` and the inline hollow /
// live-copy SVGs. Mirrors Python (`test_selection_transformed_wrappers.py`)
// and Rust (`effects.rs::row879_selection_transformed_wrappers_corpus`).

import Foundation
import Testing
@testable import JasLib

private func selectionTransformedWrappersFixtureDir() -> URL {
    let thisFile = URL(fileURLWithPath: #filePath)
    return thisFile
        .deletingLastPathComponent() // Tools
        .deletingLastPathComponent() // Tests
        .deletingLastPathComponent() // JasSwift
        .deletingLastPathComponent() // repo root
        .appendingPathComponent("test_fixtures")
}

private func loadSelectionTransformedWrappersFixture() throws -> [String: Any] {
    let url = selectionTransformedWrappersFixtureDir()
        .appendingPathComponent("algorithms/selection_transformed_wrappers.json")
    let data = try Data(contentsOf: url)
    return try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
}

private func loadTransformedHiddenLockedDoc(_ fixture: [String: Any]) throws -> Document {
    let setupSvg = try #require(fixture["setup_svg"] as? String)
    let url = selectionTransformedWrappersFixtureDir()
        .appendingPathComponent("svg")
        .appendingPathComponent(setupSvg)
    let svg = try String(contentsOf: url, encoding: .utf8)
    return svgToDocument(svg)
}

private func wandDefaults(_ store: StateStore) {
    store.set("magic_wand_fill_color", true)
    store.set("magic_wand_fill_tolerance", 32.0)
    store.set("magic_wand_stroke_color", true)
    store.set("magic_wand_stroke_tolerance", 32.0)
    store.set("magic_wand_stroke_weight", true)
    store.set("magic_wand_stroke_weight_tolerance", 5.0)
    store.set("magic_wand_opacity", true)
    store.set("magic_wand_opacity_tolerance", 5.0)
    store.set("magic_wand_blending_mode", false)
}

@Test func row879ClickCasesOverTransformedHiddenLocked() throws {
    let fixture = try loadSelectionTransformedWrappersFixture()
    let doc = try loadTransformedHiddenLockedDoc(fixture)
    let cases = try #require(fixture["click_cases"] as? [[String: Any]])
    #expect(cases.count >= 21)

    let handle = registerDocument(doc)
    defer { _ = handle }

    for c in cases {
        let name = try #require(c["name"] as? String)
        let x = (c["x"] as? NSNumber)?.doubleValue ?? 0
        let y = (c["y"] as? NSNumber)?.doubleValue ?? 0
        let deep = (c["deep"] as? Bool) ?? false
        let got: Value
        if let root = c["root"] as? [Int] {
            got = docHitTest(x, y, root: root)
        } else if deep {
            got = docHitTestDeep(x, y)
        } else {
            got = docHitTest(x, y)
        }
        let expect: Value = (c["expect"] as? [Int]).map { .path($0) } ?? .null
        #expect(got == expect, "\(name): got \(got), want \(expect)")
    }
}

@Test func row879PartialAndGroupMarqueeCasesOverTransformedHiddenLocked() throws {
    let fixture = try loadSelectionTransformedWrappersFixture()
    let doc = try loadTransformedHiddenLockedDoc(fixture)

    let partialCases = try #require(fixture["partial_marquee_cases"] as? [[String: Any]])
    #expect(partialCases.count >= 11)
    for c in partialCases {
        let name = try #require(c["name"] as? String)
        let x = (c["x"] as? NSNumber)?.doubleValue ?? 0
        let y = (c["y"] as? NSNumber)?.doubleValue ?? 0
        let w = (c["width"] as? NSNumber)?.doubleValue ?? 0
        let h = (c["height"] as? NSNumber)?.doubleValue ?? 0
        let model = Model(document: doc)
        Controller(model: model).directSelectRect(x: x, y: y, width: w, height: h, extend: false)
        let got: [([Int], [Int])] = model.document.selection
            .map { es -> ([Int], [Int]) in
                switch es.kind {
                case .partial(let s): return (es.path, s.toArray())
                case .all: return (es.path, [-1])
                }
            }
            .sorted { $0.0.lexicographicallyPrecedes($1.0) }
        let expectRaw = try #require(c["expect"] as? [[String: Any]])
        let expect: [([Int], [Int])] = expectRaw.map { item in
            (item["path"] as? [Int] ?? [], item["cps"] as? [Int] ?? [])
        }
        #expect(got.count == expect.count, "\(name): got \(got), want \(expect)")
        for (g, e) in zip(got, expect) {
            #expect(g.0 == e.0 && g.1 == e.1, "\(name): got \(got), want \(expect)")
        }
    }

    let groupCases = try #require(fixture["group_marquee_cases"] as? [[String: Any]])
    #expect(groupCases.count >= 9)
    for c in groupCases {
        let name = try #require(c["name"] as? String)
        let x = (c["x"] as? NSNumber)?.doubleValue ?? 0
        let y = (c["y"] as? NSNumber)?.doubleValue ?? 0
        let w = (c["width"] as? NSNumber)?.doubleValue ?? 0
        let h = (c["height"] as? NSNumber)?.doubleValue ?? 0
        let model = Model(document: doc)
        Controller(model: model).groupSelectRect(x: x, y: y, width: w, height: h, extend: false)
        let got = model.document.selection
            .map { $0.path }
            .sorted { $0.lexicographicallyPrecedes($1) }
        let expect = try #require(c["expect"] as? [[Int]])
        #expect(got == expect, "\(name): got \(got), want \(expect)")
    }
}

@Test func row879MagicWandCasesOverTransformedHiddenLocked() throws {
    let fixture = try loadSelectionTransformedWrappersFixture()
    let baseDoc = try loadTransformedHiddenLockedDoc(fixture)
    let cases = try #require(fixture["magic_wand_cases"] as? [[String: Any]])
    #expect(cases.count >= 6)

    for c in cases {
        let name = try #require(c["name"] as? String)
        let fill: Fill? = (c["seed_fill"] as? [NSNumber]).map { rgb in
            Fill(color: .rgb(
                r: rgb[0].doubleValue / 255.0,
                g: rgb[1].doubleValue / 255.0,
                b: rgb[2].doubleValue / 255.0,
                a: 1.0
            ))
        }
        let seedRect = Element.rect(Rect(
            x: 200, y: 10, width: 16, height: 16, fill: fill, stroke: nil
        ))
        var layers = baseDoc.layers
        layers[0].children.append(seedRect)
        let doc = baseDoc.replacing(layers: layers)
        let model = Model(document: doc)
        let store = StateStore()
        wandDefaults(store)
        let seedPath = try #require(c["seed_path"] as? [Int])
        let effects: [[String: Any]] = [[
            "doc.magic_wand.apply": [
                "seed": seedPath,
                "mode": "'replace'",
            ]
        ]]
        let handlers = buildYamlToolEffects(model: model)
        var diags: [Diagnostic] = []
        runEffects(effects, ctx: [:], store: store, platformEffects: handlers, diagnostics: &diags)
        let got = model.document.selection
            .map { $0.path }
            .sorted { $0.lexicographicallyPrecedes($1) }
        let expect = try #require(c["expect"] as? [[Int]])
        #expect(got == expect, "\(name): got \(got), want \(expect)")
    }
}

@Test func row879HollowAndLiveCopyCases() throws {
    let fixture = try loadSelectionTransformedWrappersFixture()

    let hollowSvg = try #require(fixture["hollow_transformed_svg"] as? String)
    let hollowDoc = svgToDocument(hollowSvg)
    let hollowCases = try #require(fixture["hollow_click_cases"] as? [[String: Any]])
    do {
        let handle = registerDocument(hollowDoc)
        defer { _ = handle }
        for c in hollowCases {
            let name = try #require(c["name"] as? String)
            let x = (c["x"] as? NSNumber)?.doubleValue ?? 0
            let y = (c["y"] as? NSNumber)?.doubleValue ?? 0
            let deep = (c["deep"] as? Bool) ?? false
            let got = deep ? docHitTestDeep(x, y) : docHitTest(x, y)
            let expect: Value = (c["expect"] as? [Int]).map { .path($0) } ?? .null
            #expect(got == expect, "\(name): got \(got), want \(expect)")
        }
    }

    let liveSvg = try #require(fixture["live_copy_svg"] as? String)
    let liveDoc = svgToDocument(liveSvg)
    let liveCases = try #require(fixture["live_copy_cases"] as? [[String: Any]])
    for c in liveCases {
        let name = try #require(c["name"] as? String)
        let kind = try #require(c["kind"] as? String)
        switch kind {
        case "select_rect":
            let model = Model(document: liveDoc)
            Controller(model: model).selectRect(
                x: (c["x"] as? NSNumber)?.doubleValue ?? 0,
                y: (c["y"] as? NSNumber)?.doubleValue ?? 0,
                width: (c["width"] as? NSNumber)?.doubleValue ?? 0,
                height: (c["height"] as? NSNumber)?.doubleValue ?? 0,
                extend: false
            )
            let got = model.document.selection.map { $0.path }.sorted { $0.lexicographicallyPrecedes($1) }
            let expect = try #require(c["expect"] as? [[Int]])
            #expect(got == expect, "\(name): got \(got), want \(expect)")
        case "select_polygon":
            let model = Model(document: liveDoc)
            let rawPoly = try #require(c["polygon"] as? [[NSNumber]])
            let poly = rawPoly.map { ($0[0].doubleValue, $0[1].doubleValue) }
            Controller(model: model).selectPolygon(polygon: poly, extend: false)
            let got = model.document.selection.map { $0.path }.sorted { $0.lexicographicallyPrecedes($1) }
            let expect = try #require(c["expect"] as? [[Int]])
            #expect(got == expect, "\(name): got \(got), want \(expect)")
        case "hit_test":
            let handle = registerDocument(liveDoc)
            defer { _ = handle }
            let x = (c["x"] as? NSNumber)?.doubleValue ?? 0
            let y = (c["y"] as? NSNumber)?.doubleValue ?? 0
            let deep = (c["deep"] as? Bool) ?? false
            let got = deep ? docHitTestDeep(x, y) : docHitTest(x, y)
            let expect: Value = (c["expect"] as? [Int]).map { .path($0) } ?? .null
            #expect(got == expect, "\(name): got \(got), want \(expect)")
        default:
            Issue.record("unknown kind \(kind)")
        }
    }
}

@Test func row879ScaleStrokesOffClickWandAttrsAndLock() throws {
    let fixture = try loadSelectionTransformedWrappersFixture()

    let clickSvg = try #require(fixture["scale_strokes_off_click_svg"] as? String)
    let clickDoc = svgToDocument(clickSvg)
    let clickCases = try #require(fixture["scale_strokes_off_click_cases"] as? [[String: Any]])
    do {
        let handle = registerDocument(clickDoc)
        defer { _ = handle }
        for c in clickCases {
            let name = try #require(c["name"] as? String)
            let x = (c["x"] as? NSNumber)?.doubleValue ?? 0
            let y = (c["y"] as? NSNumber)?.doubleValue ?? 0
            let deep = (c["deep"] as? Bool) ?? false
            let got = deep ? docHitTestDeep(x, y) : docHitTest(x, y)
            let expect: Value = (c["expect"] as? [Int]).map { .path($0) } ?? .null
            #expect(got == expect, "\(name): got \(got), want \(expect)")
        }
    }

    let wandSvg = try #require(fixture["wand_wrapper_attrs_svg"] as? String)
    let wandDoc = svgToDocument(wandSvg)
    let wandCases = try #require(fixture["wand_wrapper_attrs_cases"] as? [[String: Any]])
    for c in wandCases {
        let name = try #require(c["name"] as? String)
        let model = Model(document: wandDoc)
        let store = StateStore()
        wandDefaults(store)
        store.set("magic_wand_blending_mode", (c["blending_mode"] as? Bool) ?? false)
        let seedPath = try #require(c["seed_path"] as? [Int])
        let effects: [[String: Any]] = [[
            "doc.magic_wand.apply": [
                "seed": seedPath,
                "mode": "'replace'",
            ]
        ]]
        let handlers = buildYamlToolEffects(model: model)
        var diags: [Diagnostic] = []
        runEffects(effects, ctx: [:], store: store, platformEffects: handlers, diagnostics: &diags)
        let got = model.document.selection
            .map { $0.path }
            .sorted { $0.lexicographicallyPrecedes($1) }
        let expect = try #require(c["expect"] as? [[Int]])
        #expect(got == expect, "\(name): got \(got), want \(expect)")
    }

    let child = Element.rect(Rect(
        x: 10, y: 10, width: 10, height: 10,
        fill: Fill(color: .rgb(r: 1, g: 0, b: 0, a: 1)),
        stroke: nil
    ))
    var inner = TransformedElem(child: child, matrix: .scale(2, 2), scaleStrokes: true)
    inner.locked = true
    let mapped = mapElementGeometry(.live(.transformed(inner)), .scale(2, 2))
    #expect(mapped.isLocked)
}

@Test func row887LiveChildrenSingularCyclesAndSkewedMarquees() throws {
    let fixture = try loadSelectionTransformedWrappersFixture()
    let svg = try #require(fixture["row887_live_wrappers_svg"] as? String)
    let doc = svgToDocument(svg)
    let cases = try #require(fixture["row887_live_wrappers_cases"] as? [[String: Any]])
    #expect(cases.count >= 45)

    for c in cases {
        let name = try #require(c["name"] as? String)
        let kind = try #require(c["kind"] as? String)
        switch kind {
        case "hit_test":
            let handle = registerDocument(doc)
            defer { _ = handle }
            let x = (c["x"] as? NSNumber)?.doubleValue ?? 0
            let y = (c["y"] as? NSNumber)?.doubleValue ?? 0
            let deep = (c["deep"] as? Bool) ?? false
            let got = deep ? docHitTestDeep(x, y) : docHitTest(x, y)
            let expect: Value = (c["expect"] as? [Int]).map { .path($0) } ?? .null
            #expect(got == expect, "\(name): got \(got), want \(expect)")
        case "select_rect":
            let model = Model(document: doc)
            Controller(model: model).selectRect(
                x: (c["x"] as? NSNumber)?.doubleValue ?? 0,
                y: (c["y"] as? NSNumber)?.doubleValue ?? 0,
                width: (c["width"] as? NSNumber)?.doubleValue ?? 0,
                height: (c["height"] as? NSNumber)?.doubleValue ?? 0,
                extend: false
            )
            let got = model.document.selection.map { $0.path }.sorted { $0.lexicographicallyPrecedes($1) }
            let expect = try #require(c["expect"] as? [[Int]])
            #expect(got == expect, "\(name): got \(got), want \(expect)")
        case "select_polygon":
            let model = Model(document: doc)
            let rawPoly = try #require(c["polygon"] as? [[NSNumber]])
            let poly = rawPoly.map { ($0[0].doubleValue, $0[1].doubleValue) }
            Controller(model: model).selectPolygon(polygon: poly, extend: false)
            let got = model.document.selection.map { $0.path }.sorted { $0.lexicographicallyPrecedes($1) }
            let expect = try #require(c["expect"] as? [[Int]])
            #expect(got == expect, "\(name): got \(got), want \(expect)")
        case "interior_select_rect":
            let model = Model(document: doc)
            Controller(model: model).groupSelectRect(
                x: (c["x"] as? NSNumber)?.doubleValue ?? 0,
                y: (c["y"] as? NSNumber)?.doubleValue ?? 0,
                width: (c["width"] as? NSNumber)?.doubleValue ?? 0,
                height: (c["height"] as? NSNumber)?.doubleValue ?? 0,
                extend: false
            )
            let got = model.document.selection.map { $0.path }.sorted { $0.lexicographicallyPrecedes($1) }
            let expect = try #require(c["expect"] as? [[Int]])
            #expect(got == expect, "\(name): got \(got), want \(expect)")
        case "partial_select_rect":
            let model = Model(document: doc)
            Controller(model: model).directSelectRect(
                x: (c["x"] as? NSNumber)?.doubleValue ?? 0,
                y: (c["y"] as? NSNumber)?.doubleValue ?? 0,
                width: (c["width"] as? NSNumber)?.doubleValue ?? 0,
                height: (c["height"] as? NSNumber)?.doubleValue ?? 0,
                extend: false
            )
            let got: [([Int], [Int])] = model.document.selection
                .map { es -> ([Int], [Int]) in
                    switch es.kind {
                    case .partial(let s): return (es.path, s.toArray())
                    case .all: return (es.path, [-1])
                    }
                }
                .sorted { $0.0.lexicographicallyPrecedes($1.0) }
            let expectRaw = try #require(c["expect"] as? [[String: Any]])
            let expect: [([Int], [Int])] = expectRaw.map { item in
                (item["path"] as? [Int] ?? [], item["cps"] as? [Int] ?? [])
            }
            #expect(got.count == expect.count, "\(name): got \(got), want \(expect)")
            for (g, e) in zip(got, expect) {
                #expect(g.0 == e.0 && g.1 == e.1, "\(name): got \(got), want \(expect)")
            }
        default:
            Issue.record("unknown kind \(kind)")
        }
    }
}
