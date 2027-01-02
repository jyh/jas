import Testing
import Foundation
@testable import JasLib

/// STATUS-jas item 37: `toggle_brush_library_persistent` runs its YAML through
/// the Brushes panel's route (`BrushesPanel.dispatch` → `runYamlActionByName`)
/// (`preferences.toggle_member`), an override over the bundle's default list;
/// the Brushes menu's `checked_when` reads the result. Mirrors Rust
/// `interpreter::preferences` tests and the reference's.
/// `.serialized`: the overrides are one process-wide store, and two tests
/// here toggle it.
/// The preferences a test of this suite writes are its own: one that read the
/// process's while `theStateDefaultsOpenTheCurrentPreferencesLibraries` had a
/// library in them went red (2026-12-18, `BareVerbLawTests`).
private struct OwnPreferences: SuiteTrait, TestTrait, TestScoping {
    var isRecursive: Bool { true }
    func provideScope(for test: Test, testCase: Test.Case?, performing function: @Sendable () async throws -> Void) async throws {
        try await Preferences.$store.withValue(Preferences.Store()) { try await function() }
    }
}

@Suite(.serialized, OwnPreferences()) struct PreferenceWriteTests {

    private static func list(_ prefs: [String: Any]?) -> [String] {
        ((prefs?["brushes"] as? [String: Any])?["persistent_libraries"] as? [String]) ?? []
    }

    @Test func thePersistentToggleRunsItsYamlAndTheCheckFollows() {
        let bundled = Self.list(WorkspaceData.load()?.data["preferences"] as? [String: Any])
        #expect(!bundled.isEmpty, "the control: the bundle names a persistent library")
        let lib = "a_library_not_in_the_bundle_swift"
        let m = Model()
        m.stateStore.initPanel("brushes_panel_content", defaults: ["selected_library": lib])
        m.stateStore.setActivePanel("brushes_panel_content")
        runYamlActionByName("toggle_brush_library_persistent", params: [:], model: m)
        #expect(Self.list(Preferences.current()) == bundled + [lib], "toggled on")
        runYamlActionByName("toggle_brush_library_persistent", params: [:], model: m)
        #expect(Self.list(Preferences.current()) == bundled, "toggled off: the override is dropped")
        #expect(Self.list(WorkspaceData.load()?.data["preferences"] as? [String: Any]) == bundled,
                "the bundle is never written")
    }

    /// STATUS-jas item 7: the shared corpus case for the toggle
    /// (`test_fixtures/preference_actions/`), run HERE because this suite is
    /// the one that owns the process-wide overrides (`.serialized`). Each
    /// case starts from no overrides. Rust `the_preference_action_corpus_holds`.
    @Test func thePreferenceActionCorpusHolds() throws {
        let root = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent().deletingLastPathComponent()
        let url = root.appendingPathComponent("test_fixtures")
            .appendingPathComponent("preference_actions/toggle_brush_library_persistent.json")
        let json = try JSONSerialization.jsonObject(with: Data(contentsOf: url)) as? [String: Any]
        let cases = json?["cases"] as? [[String: Any]] ?? []
        #expect(cases.count >= 4, "the fixture is not vacuous")
        let bundled = Self.list(WorkspaceData.load()?.data["preferences"] as? [String: Any])
        for c in cases {
            let name = c["name"] as? String ?? ""
            let given = c["selected_library"] as? String ?? ""
            var sel = given
            if given.hasPrefix("bundle["), let n = Int(given.dropFirst(7).dropLast()) {
                try #require(n < bundled.count, "\(name): the bundle has no \(given)")
                sel = bundled[n]
            }
            Preferences.importOverrides(nil)
            let m = Model()
            m.stateStore.initPanel("brushes_panel_content", defaults: ["selected_library": sel])
            m.stateStore.setActivePanel("brushes_panel_content")
            for a in c["actions"] as? [[String: Any]] ?? [] {
                runYamlActionByName(a["action"] as? String ?? "", params: [:], model: m)
            }
            let want: [String]
            switch c["expected"] as? String ?? "" {
            case "bundle": want = bundled
            case "bundle + selected": want = bundled + [sel]
            case "bundle - selected": want = bundled.filter { $0 != sel }
            default: Issue.record("\(name): unknown expected form"); continue
            }
            #expect(Self.list(Preferences.current()) == want, "\(name)")
        }
        Preferences.importOverrides(nil)
    }

    /// `preferences.set`, against the shared cases: each from no overrides.
    /// Rust `a_preference_takes_a_value_of_its_own_kind`.
    @Test func aPreferenceTakesAValueOfItsOwnKind() throws {
        let root = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent().deletingLastPathComponent()
        let url = root.appendingPathComponent("test_fixtures").appendingPathComponent("preferences/set.json")
        let json = try JSONSerialization.jsonObject(with: Data(contentsOf: url)) as? [String: Any]
        let cases = json?["cases"] as? [[String: Any]] ?? []
        #expect(cases.count >= 8, "the fixture is not vacuous")
        for c in cases {
            Preferences.importOverrides(nil)
            for effect in c["effects"] as? [Any] ?? [] {
                // The preferences stand in the scope that the host builds.
                runEffects([effect], ctx: ["preferences": Preferences.current() ?? [:]], store: StateStore())
            }
            let got = try JSONSerialization.jsonObject(with: Data(Preferences.exportOverrides().utf8)) as? NSDictionary
            #expect(got == c["overrides"] as? NSDictionary, "\(c["name"] ?? "")")
        }
        Preferences.importOverrides(nil)
    }

    /// View > Show Bounding Box: the menu's tick and the canvas follow it.
    @Test func showBoundingBoxTurnsOverAndIsSeen() throws {
        let m = Model()
        let tick = { (buildMenuContext(model: m, tabCount: 1, hasSelection: nil, canUndo: nil, canRedo: nil, workspace: nil)["preferences"]
            as? [String: Any])?["selection"] as? [String: Any] }
        #expect(tick()?["show_bounding_box"] as? Bool == true)
        let before = CanvasRenderSignature(model: m, tool: .selection, artboardsPanelSelection: [])
        LayersPanel.dispatchYamlAction("toggle_bounding_box", model: m)
        #expect(tick()?["show_bounding_box"] as? Bool == false)
        #expect(!showsBoundingBox())
        #expect(CanvasRenderSignature(model: m, tool: .selection, artboardsPanelSelection: []) != before, "the canvas is painted again")
        #expect(!m.canUndo, "a preference is no step of the drawing")
        LayersPanel.dispatchYamlAction("toggle_bounding_box", model: m)
        #expect(showsBoundingBox())
    }

    /// View > Smart Snapping and the OK of Snapping Distance: the menu's tick and
    /// what the canvas says to the tools follow them. Rust
    /// `smart_snapping_and_its_distance_are_followed`.
    @Test func smartSnappingAndItsDistanceAreFollowed() {
        let m = Model(), now = { Snapping.now(free: false, painted: false) }
        let tick = { (buildMenuContext(model: m, tabCount: 1, hasSelection: nil, canUndo: nil, canRedo: nil, workspace: nil)["preferences"]
            as? [String: Any])?["smart_guides"] as? [String: Any] }
        #expect(now() == Snapping(reach: 8, painted: false) && tick()?["enabled"] as? Bool == true)
        #expect(Snapping.now(free: true, painted: false) == nil, "its key is held")
        for (typed, kept) in [(20.0, 20.0), (0.0, 1.0), (400.0, 50.0), (8.0, 8.0)] {
            runYamlActionByName("snapping_distance_confirm", params: ["distance": typed], model: m)
            #expect(now()?.reach == kept, "\(typed)")
            let shown = openYamlDialog(dialogId: "snapping_distance", params: [:], liveState: [:])?.state["distance"]
            #expect((shown as? NSNumber)?.doubleValue == kept, "the dialog opens with the number that holds")
        }
        LayersPanel.dispatchYamlAction("toggle_smart_snapping", model: m)
        #expect(now() == nil && !Snapping.isOn() && tick()?["enabled"] as? Bool == false)
        #expect(!m.canUndo, "a preference is no step of the drawing")
        LayersPanel.dispatchYamlAction("toggle_smart_snapping", model: m)
        #expect(now()?.reach == 8)
    }

    /// The launch half (state.yaml: `brushes_open_libraries` is initialised at
    /// startup from the preference), against the shared fixture the
    /// reference and Rust read.
    @Test func openLibrariesAtLaunchMatchesTheSharedFixture() throws {
        let root = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent().deletingLastPathComponent()
        let url = root.appendingPathComponent("test_fixtures").appendingPathComponent("preferences/open_libraries_at_launch.json")
        let json = try JSONSerialization.jsonObject(with: Data(contentsOf: url)) as? [String: Any]
        let cases = json?["cases"] as? [[String: Any]] ?? []
        #expect(cases.count >= 4, "the fixture is not vacuous")
        for c in cases {
            let got = Preferences.openLibrariesAtLaunch(c["persistent_libraries"])
            #expect(NSArray(array: got).isEqual(to: c["expected"] as? [Any] ?? []), "\(c["name"] ?? "")")
        }
    }

    @Test func theStateDefaultsOpenTheCurrentPreferencesLibraries() {
        let open = { WorkspaceData.load()?.stateDefaults()["brushes_open_libraries"] as? [[String: Any]] ?? [] }
        let ids = { open().compactMap { $0["id"] as? String } }
        #expect(ids() == ["default_brushes"], "the bundle")
        let lib = "a_library_not_in_the_bundle_swift_launch"
        #expect(Preferences.toggleMember("brushes.persistent_libraries", lib))
        let got = ids()
        #expect(Preferences.toggleMember("brushes.persistent_libraries", lib), "restore")
        #expect(got == ["default_brushes", lib], "the override is read")
        #expect(open().allSatisfy { ($0["collapsed"] as? Bool) == false })
    }

    /// Persistence across launches: every write hands the overrides to the
    /// app's hook, and a launch imports what was saved.
    @Test func theOverridesRoundTripThroughTheAppsStorage() {
        var saved: [String] = []
        Preferences.onChange = { saved.append($0) }
        defer { Preferences.onChange = nil; Preferences.importOverrides("{}") }
        let lib = "a_library_saved_across_launches_swift"
        #expect(Preferences.toggleMember("brushes.persistent_libraries", lib))
        let json = saved.last
        #expect(json != nil, "the toggle saved")
        Preferences.onChange = nil
        Preferences.importOverrides("{}")
        #expect(!Self.list(Preferences.current()).contains(lib), "the control: a fresh launch without the save")
        Preferences.importOverrides(json)
        #expect(Self.list(Preferences.current()).contains(lib), "the save restores the override")
        Preferences.importOverrides("garbage{{{")
        #expect(Self.list(Preferences.current()) == Self.list(WorkspaceData.load()?.data["preferences"] as? [String: Any]),
                "an unreadable save is the bundle, not a crash")
        #expect(Preferences.exportOverrides() == "{}")
    }

    /// What this suite writes is in no other's preferences.
    @Test func aWriteHereIsNotTheProcesss() async {
        let lib = "a_library_of_this_test_alone"
        #expect(Preferences.toggleMember("brushes.persistent_libraries", lib))
        #expect(Self.list(Preferences.current()).contains(lib))
        let elsewhere = await Task.detached { Self.list(Preferences.current()) }.value
        #expect(!elsewhere.contains(lib))
    }

    @Test func theToggleRefusesAKeyThatIsNotABundledList() {
        #expect(!Preferences.toggleMember("viewport.zoom_step", 2))
        #expect(!Preferences.toggleMember("brushes.no_such_list", "x"))
    }
}
