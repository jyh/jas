// A choice of a `select` with `disabled: true` is grey on the Mac and cannot
// be picked (WIDGET_EVENTS.md, `select`): read off the menu of the button that
// is on the screen.

import AppKit
import SwiftUI
import Testing
@testable import JasLib

@MainActor
@Suite(.serialized) struct GreyChoiceTests {
    private func button(_ options: [[String: Any]], bound: String) -> (NSWindow, NSPopUpButton?) {
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 300, height: 100),
                              styleMask: [.titled], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        let view = YamlElementView(element: ["type": "select", "options": options, "bind": ["value": "dialog.mode"]],
                                   context: ["dialog": ["mode": bound]])
        let host = NSHostingView(rootView: view)
        host.frame = NSRect(x: 0, y: 0, width: 300, height: 100)
        window.contentView = host
        host.layoutSubtreeIfNeeded()
        RunLoop.main.run(until: Date().addingTimeInterval(0.05))
        func find(_ v: NSView) -> NSPopUpButton? {
            (v as? NSPopUpButton) ?? v.subviews.lazy.compactMap(find).first
        }
        return (window, find(host))
    }

    private let options: [[String: Any]] = [
        ["value": "fixed", "label": "Fixed"], ["value": "random", "label": "Random"],
        ["value": "rotation", "label": "Rotation", "disabled": true]]

    @Test func aDisabledOptionIsGreyInTheMenuAndTheOthersAreNot() throws {
        let (window, found) = button(options, bound: "random")
        defer { window.close() }
        let b = try #require(found)
        b.menu?.update()
        #expect(b.itemTitles == ["Fixed", "Random", "Rotation"])
        #expect(b.itemArray.map(\.isEnabled) == [true, true, false])
        #expect(b.titleOfSelectedItem == "Random")
        #expect(b.frame.width > 40 && b.frame.width < 200)
    }

    @Test func aDisabledOptionThatIsTheBoundOneIsShown() throws {
        let (window, found) = button(options, bound: "rotation")
        defer { window.close() }
        #expect(try #require(found).titleOfSelectedItem == "Rotation")
    }

    @Test func aPickIsHandedOnAndTheButtonShowsTheStoredChoiceUntilItIsTaken() {
        var picked: [String] = []
        let view = PopUpWithGreyChoices(entries: pickerEntries(options), current: "fixed", small: false) { picked.append($0) }
        let b = NSPopUpButton(frame: .zero, pullsDown: false)
        let target = view.makeCoordinator()
        target.owner = view
        view.fill(b)
        b.selectItem(at: 1)
        target.picked(b)
        #expect(picked == ["random"])
        #expect(b.titleOfSelectedItem == "Fixed")
    }
}
