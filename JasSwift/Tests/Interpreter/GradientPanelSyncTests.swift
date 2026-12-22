/// The Gradient panel's writeback in JasSwift. The read direction is
/// `gradientPanelLiveOverrides` (GradientPanelLiveTests.swift); the
/// store-writing sync it replaced had no caller and was deleted (row 151).

import Foundation
import Testing
@testable import JasLib

private func sampleGradient() -> Gradient {
    Gradient(
        type: .radial,
        angle: 30,
        aspectRatio: 200,
        method: .smooth,
        dither: true,
        strokeSubMode: .within,
        stops: [
            GradientStop(color: "#00ff00", opacity: 100, location: 0,   midpointToNext: 50),
            GradientStop(color: "#0000ff", opacity: 100, location: 100, midpointToNext: 50),
        ]
    )
}

private func rectWithFillGradient(_ g: Gradient?) -> Element {
    .rect(Rect(
        x: 0, y: 0, width: 100, height: 50,
        fill: Fill(color: .rgb(r: 1, g: 0, b: 0, a: 1)),
        fillGradient: g
    ))
}

private func modelWithRect(_ r: Element) -> Model {
    let layer = Layer(children: [r])
    let doc = Document(
        layers: [layer], selectedLayer: 0,
        selection: [ElementSelection.all([0, 0])]
    )
    return Model(document: doc)
}

// MARK: - Phase 5: panel writeback

@Test func applyGradientPanelWritesFillGradient() {
    let model = modelWithRect(rectWithFillGradient(nil))
    let store = model.stateStore
    store.set("fill_on_top", true)
    store.set("gradient_type", "radial")
    store.set("gradient_angle", 90.0)
    store.set("gradient_aspect_ratio", 150.0)
    store.set("gradient_method", "smooth")
    store.set("gradient_dither", true)
    store.set("gradient_stroke_sub_mode", "across")
    // The solid rect shows a seeded preview (the live overrides, the one source
    // the dock and the Gradient menu read since row 147).
    #expect((gradientPanelLiveOverrides(model: model)["preview_state"] as? Bool) == true)
    applyGradientPanelToSelection(store: store, controller: Controller(model: model))
    let elem = model.document.getElement([0, 0])
    let g = elem.fillGradient
    #expect(g != nil)
    #expect(g?.type == .radial)
    #expect(g?.angle == 90)
    #expect(g?.aspectRatio == 150)
    #expect(g?.method == .smooth)
    #expect(g?.dither == true)
    #expect(g?.strokeSubMode == .across)
    // The first edit ends the preview: the rect now holds a gradient.
    #expect((gradientPanelLiveOverrides(model: model)["preview_state"] as? Bool) == false)
}

/// A click on a tile of a gradient library, by what the shipped tile does: the
/// selection takes the whole gradient, in one step, and the panel shows it, also
/// where nothing is selected (GRADIENT.md, GRADIENT_TILE). Every tile of every
/// library that ships, and one that stands off to a side. Rust twins:
/// `a_gradient_tile_gives_the_whole_gradient_in_the_web_app` and, by the engine's
/// own door, `a_tapped_gradient_tile_gives_the_selection_the_whole_gradient`.
/// (The view's tap calls `handleWidgetClick`, which runs these effects; no test
/// taps the view.)
@Test func aGradientTileGivesTheWholeGradient() throws {
    func tile(_ v: Any) -> [String: Any]? {
        if let d = v as? [String: Any] {
            if d["type"] as? String == "gradient_tile" { return d }
            for x in d.values { if let t = tile(x) { return t } }
        }
        for x in v as? [Any] ?? [] { if let t = tile(x) { return t } }
        return nil
    }
    let panel = try #require(WorkspaceData.load()?.panel("gradient_panel_content"))
    let behavior = try #require(tile(panel)?["behavior"] as? [[String: Any]])
    let effects = try #require(behavior.first?["effects"] as? [Any])
    var gradients: [[String: Any]] = [[
        "name": "Off to a side", "type": "radial", "angle": 30, "aspect_ratio": 50, "radius": 70, "center_x": 0.25,
        "spread_method": "reflect", "method": "classic", "dither": false,
        "stops": [["color": "#ff0000", "opacity": 100, "location": 0],
                  ["color": "#00ff00", "opacity": 40, "location": 30, "midpoint_to_next": 20],
                  ["color": "#0000ff", "opacity": 100, "location": 90]]
    ]]
    let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent().appendingPathComponent("workspace/gradients")
    for id in ["neutrals", "simple_radial", "spectrums"] {
        let file = try Data(contentsOf: root.appendingPathComponent("\(id).json"))
        let library = try #require(try JSONSerialization.jsonObject(with: file) as? [String: Any])
        gradients += try #require(library["gradients"] as? [[String: Any]])
    }
    #expect(gradients.count >= 13, "the libraries shrank")
    func num(_ v: Any?) -> Double? { (v as? NSNumber)?.doubleValue }
    for said in gradients {
        let name = said["name"] as? String ?? "", stops = try #require(said["stops"] as? [[String: Any]])
        for selected in [true, false] {
            let model = modelWithRect(rectWithFillGradient(nil))
            if !selected { Controller(model: model).setSelection([]) }
            let store = model.stateStore
            store.set("fill_on_top", true)
            runEffects(effects, ctx: ["g": said], store: store, platformEffects: alignPlatformEffects(model: model), model: model)
            #expect(store.getPanel("gradient_panel_content", "type") as? String == said["type"] as? String, "\(name): the panel")
            #expect((store.getPanel("gradient_panel_content", "stops") as? [Any])?.count == stops.count, "\(name): the panel's stops")
            guard selected else { #expect(model.document.getElement([0, 0]).fillGradient == nil, "\(name): nothing selected"); continue }
            let g = try #require(model.document.getElement([0, 0]).fillGradient, "\(name): no gradient")
            #expect(g.type.rawValue == said["type"] as? String, "\(name)")
            #expect(g.angle == num(said["angle"]) && g.aspectRatio == num(said["aspect_ratio"]), "\(name): \(g)")
            #expect(g.radius == num(said["radius"]) ?? 100 && g.centerX == num(said["center_x"]) ?? 0.5, "\(name): \(g)")
            #expect(g.spreadMethod.rawValue == said["spread_method"] as? String ?? "pad", "\(name): \(g)")
            #expect(g.stops.count == stops.count, "\(name): \(g.stops)")
            for (stop, want) in zip(g.stops, stops) {
                #expect(stop.color.lowercased() == want["color"] as? String, "\(name): \(stop)")
                #expect(stop.opacity == num(want["opacity"]) && stop.location == num(want["location"]), "\(name): \(stop)")
                #expect(stop.midpointToNext == num(want["midpoint_to_next"]) ?? 50, "\(name): \(stop)")
            }
            model.undo()
            #expect(model.document.getElement([0, 0]).fillGradient == nil, "\(name): one step back")
        }
    }
}

@Test func theSlidersWholeListKeyWritesTheSelectionsStops() {
    // WIDGET_EVENTS.md §The stops kind: a finished slider gesture sets
    // `gradient_stops`, which the selection takes whole (from the seed here,
    // since the rect is solid). Mirrors renderer.rs's arm of the same name.
    let model = modelWithRect(rectWithFillGradient(nil))
    let store = model.stateStore
    store.set("fill_on_top", true)
    store.set(gradientStopsKey, [
        ["color": "#000000", "opacity": 100, "location": 0, "midpoint_to_next": 50],
        ["color": "#ff0000", "opacity": 75, "location": 25, "midpoint_to_next": 50],
        ["color": "#ffffff", "opacity": 100, "location": 100, "midpoint_to_next": 40]])
    applyGradientPanelToSelection(store: store, controller: Controller(model: model), key: gradientStopsKey)
    let stops = model.document.getElement([0, 0]).fillGradient?.stops ?? []
    #expect(stops.map { [$0.location, $0.opacity, $0.midpointToNext] }
        == [[0, 100, 50], [25, 75, 50], [100, 100, 40]])
    #expect(stops.map(\.color) == ["#000000", "#ff0000", "#ffffff"])
}

@Test func demoteGradientPanelClearsFillGradient() {
    let g = sampleGradient()
    let model = modelWithRect(rectWithFillGradient(g))
    let store = model.stateStore
    store.set("fill_on_top", true)
    // Sanity: fillGradient is set.
    #expect(model.document.getElement([0, 0]).fillGradient == g)
    demoteGradientPanelSelection(store: store, controller: Controller(model: model))
    #expect(model.document.getElement([0, 0]).fillGradient == nil)
    // Underlying solid fill is preserved.
    #expect(model.document.getElement([0, 0]).fill != nil)
}
