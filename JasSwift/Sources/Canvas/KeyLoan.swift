import Foundation

/// A tool's key that is down (TOOLS.md, *The key Z lends the Zoom tool*): the
/// Zoom tool is taken at once. If the pointer is pressed before the key goes
/// up, the tool was only lent; else the key was tapped, and the tool stays.
/// Twin of Rust's `KeyLoan` (workspace/app_state.rs).
struct KeyLoan {
    /// The place of the key on the keyboard: with Option it gives another letter.
    let keyCode: UInt16
    /// The tool that was in use.
    let prior: Tool
    /// The pointer was pressed since.
    var used = false

    /// Nil when the key lends nothing: another tool's key, or Zoom is in hand.
    init?(keyCode: UInt16, prior: Tool, takes tool: Tool) {
        guard tool == .zoom, prior != .zoom else { return nil }
        self.keyCode = keyCode
        self.prior = prior
    }

    enum End: Equatable {
        case stay
        case comesBack(Tool)
        /// The space bar has the Hand at the moment: what it gives back is that tool.
        case spaceGivesBack(Tool)
    }

    func ended(active: Tool, spaceGivesBack: Tool?) -> End {
        guard used else { return .stay }
        if spaceGivesBack == .zoom { return .spaceGivesBack(prior) }
        return active == .zoom ? .comesBack(prior) : .stay
    }
}
