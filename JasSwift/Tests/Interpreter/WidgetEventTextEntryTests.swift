import Foundation
import Testing
@testable import JasLib

// WIDGET_EVENTS.md, "Typing in a text field" (STATUS-jas item 40): a
// `text_input`'s `keydown` carries `event.key` and `event.value` (the text
// before the key acts), `blur` and `input` carry `event.value` and no key, and
// only the event's own behaviors run. The reference's `TestTextEntry`
// (test_widget_event.py); Rust `a_text_field_carries_its_key_and_its_text`.

private func field() -> [String: Any] {
    ["type": "text_input", "bind": ["value": "panel.name"], "behavior": [
        ["event": "keydown", "condition": "event.key == 'Enter'",
         "effects": [["set": ["confirmed": "event.value"]]]],
        ["event": "keydown", "condition": "event.key == 'Escape'",
         "effects": [["set": ["cancelled": "true"]]]],
        ["event": "blur", "effects": [["set": ["blurred": "event.value", "blur_key": "event.key"]]]],
        ["event": "input", "effects": [["set": ["typed": "event.value"]]]],
        ["event": "commit", "effects": [["set": ["never": "1"]]]],
    ] as [[String: Any]]]
}

@Test func enterCarriesTheKeyAndTheText() {
    let store = StateStore()
    let r = WidgetEvent.textEntry(widget: field(), event: "keydown", store: store, panel: nil,
                                  text: "Sun", key: "Enter")
    #expect(r.outcome == "committed" && r.behaviorsRun == 1)
    #expect(store.get("confirmed") as? String == "Sun")
    #expect(store.get("cancelled") == nil)
    #expect(store.get("never") == nil, "a key is not a commit")
}

@Test func escapeAndOtherKeys() {
    let store = StateStore()
    #expect(WidgetEvent.textEntry(widget: field(), event: "keydown", store: store, panel: nil,
                                  text: "x", key: "Escape").behaviorsRun == 1)
    #expect(store.get("cancelled") as? Bool == true)
    #expect(store.get("confirmed") == nil)
    #expect(WidgetEvent.textEntry(widget: field(), event: "keydown", store: store, panel: nil,
                                  text: "Su", key: "n").outcome == "inert")
}

@Test func blurAndInputCarryTheTextAndNoKey() {
    let store = StateStore()
    #expect(WidgetEvent.textEntry(widget: field(), event: "blur", store: store, panel: nil,
                                  text: "Sun", key: "Enter").behaviorsRun == 1)
    #expect(store.get("blurred") as? String == "Sun")
    #expect(store.get("blur_key") == nil, "a key rides on keydown only")
    #expect(WidgetEvent.textEntry(widget: field(), event: "input", store: store, panel: nil,
                                  text: "S").behaviorsRun == 1)
    #expect(store.get("typed") as? String == "S")
}

@Test func textEntryRefusals() {
    let store = StateStore()
    let reason = { (w: [String: Any], e: String, t: String?, k: String?) in
        WidgetEvent.textEntry(widget: w, event: e, store: store, panel: nil, text: t, key: k).reason }
    #expect(reason(["type": "number_input"], "keydown", "1", "Enter") == WidgetEvent.wrongKind)
    #expect(reason(field(), "commit", "x", nil) == WidgetEvent.wrongEvent)
    #expect(reason(field(), "keydown", "x", nil) == WidgetEvent.missingValue, "a keydown names its key")
    #expect(reason(field(), "blur", nil, nil) == WidgetEvent.missingValue)
}


@Test func bindBoundsCommitCorpus() throws {
    let root = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    let data = try Data(contentsOf: root
        .appendingPathComponent("test_fixtures")
        .appendingPathComponent("widget_events/bind_bounds_commit.json"))
    let fixture = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
    let cases = try #require(fixture["cases"] as? [[String: Any]])
    #expect(cases.count >= 10)
    for c in cases {
        let name = try #require(c["name"] as? String)
        let widget = try #require(c["widget"] as? [String: Any])
        let ctx = (c["ctx"] as? [String: Any]) ?? [:]
        let text = try #require(c["text"] as? String)
        let want = try #require(c["expect"] as? Double)
        let got = WidgetEvent.parseCommit(widget: widget, text: text, context: ctx)
        #expect(got.accepted == true, "\(name): accepted")
        #expect(got.value as? Double == want, "\(name): got \(String(describing: got.value)), want \(want)")
    }
}

@Test func anAutomaticValueStandsInParentheses() throws {
    let root = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    let data = try Data(contentsOf: root.appendingPathComponent("test_fixtures")
        .appendingPathComponent("widget_events/automatic_value.json"))
    let fixture = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
    for c in try #require(fixture["shown"] as? [[String: Any]]) {
        let widget = try #require(c["widget"] as? [String: Any])
        let got = WidgetEvent.automaticText(widget, try #require(c["text"] as? String),
                                            context: try #require(c["ctx"] as? [String: Any]))
        #expect(got == c["expect"] as? String, "\(c["name"] ?? "")")
    }
    let committed = try #require(fixture["committed"] as? [[String: Any]])
    #expect(committed.count >= 10)
    for c in committed {
        let widget = try #require(c["widget"] as? [String: Any])
        let got = WidgetEvent.parseCommit(widget: widget, text: try #require(c["text"] as? String))
        #expect(got.accepted == (c["expect"] != nil), "\(c["name"] ?? "")")
        #expect(got.value.map { Value.fromJson($0) } == c["expect"].map { Value.fromJson($0) }, "\(c["name"] ?? "")")
    }
}
