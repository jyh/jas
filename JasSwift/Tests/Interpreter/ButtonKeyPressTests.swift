import Foundation
import Testing
@testable import JasLib

// Row 358: Space on a focused `buttonKeyPress` view runs its action AFTER the
// key event's dispatch, never inside the handler. Read live on the Mac test
// box (12-01, an instrumented build): Space on a focused dock tab ran the
// tab's closure, but the layout write it made inside `onKeyPress` did not
// take (`selectTab` read the layout back unchanged in the same call), while
// the same `selectTab` from the tab's accessibility action took. The same
// write deferred one main-queue turn took (the panel showed, twice), with the
// synchronous form's control red in the same build. These arms pin the
// deferral; the live read is the harness's `keyboard` verb (DOCKSPACE).

@Suite struct ButtonKeyPressTests {
    @Test func theActionDoesNotRunInsideTheKeyHandler() {
        var ran = 0
        var scheduled: [() -> Void] = []
        buttonKeyPressHandle({ ran += 1 }, schedule: { scheduled.append($0) })
        #expect(ran == 0, "the action ran inside the key handler, where a layout write does not take")
        #expect(scheduled.count == 1, "the action was not scheduled exactly once (\(scheduled.count))")
    }

    @Test func theScheduledWorkRunsTheActionOnce() {
        var ran = 0
        var scheduled: [() -> Void] = []
        buttonKeyPressHandle({ ran += 1 }, schedule: { scheduled.append($0) })
        scheduled.forEach { $0() }
        #expect(ran == 1, "running the scheduled work ran the action \(ran) times")
    }

    @Test func theDefaultScheduleIsTheMainQueue() async {
        // The default schedule defers, and the deferred action runs on the main queue.
        let probe = MainQueueProbe()
        await MainActor.run {
            buttonKeyPressHandle({ probe.record(Thread.isMainThread) })
            #expect(probe.runs == 0, "the default schedule ran the action synchronously")
        }
        // ⛔ NO TIMED POLL: one hop onto the main actor runs after the deferred
        // action, because both wait on the main queue in order, however long
        // something else holds it. A 1-second poll failed 41 s into the
        // parallel suite, where other tests held the main queue (row 621).
        await MainActor.run {}
        #expect(probe.runs == 1)
        #expect(probe.onMain == true)
    }
}

private final class MainQueueProbe: @unchecked Sendable {
    private(set) var runs = 0
    private(set) var onMain: Bool? = nil
    func record(_ main: Bool) { runs += 1; onMain = main }
}
