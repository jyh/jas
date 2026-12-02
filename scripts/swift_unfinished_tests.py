#!/usr/bin/env python3
"""Name the Swift tests that STARTED and never finished, from a `swift test` console.

WHY THIS EXISTS
---------------
On 2026-12-02 three CI runs sat in the Swift suite step for one to two hours
(main at #1252's and #1253's merges, and #1254's head) while the same trees
passed elsewhere in about eleven minutes, and the job log held nothing: the
workflow sends `swift test` to a file (to keep the relay from dropping bytes,
see check_swift_suite_ran.py) and prints it only after `swift test` RETURNS. A
hang returns never, so it held a runner for the 6 h default and named nothing.

The suite step now has a timeout, and when it fails this script reads the
console it left behind. swift-testing prints one line when a test or suite
starts and one when it ends:

    ◇ Test name() started.              ◇ Suite Name started.
    ◇ Test "display name" started.
    ✔ Test name() passed after 0.001 seconds.
    ✘ Test name() failed after 0.002 seconds with 1 issue.
    ➜ Test name() skipped: "reason"

A test that STARTED and has no ending line is still running, or hung, when
the console stops. `recorded an issue` is NOT an ending: a test records an
issue and goes on running (and can hang after it).

WHAT IT DOES NOT SEE
--------------------
A test the console never reached (it prints nothing for one not yet started),
and a hang before the first test (the build, or the runner).

Usage:
    python3 scripts/swift_unfinished_tests.py <swift-test.log>
    python3 scripts/swift_unfinished_tests.py --self-test

Exit 0 always for a log (it is a diagnosis printed beside a red, not a gate);
the self-test exits 1 on a failure.
"""

import re
import sys

_ANSI = re.compile(r"\x1b\[[0-9;]*m")
_CAP = 60
_START = re.compile(r"^\S+ (Test|Suite) (.+?) started\.$")
_END = re.compile(r"^\S+ (Test|Suite) (.+?) (?:(?:passed|failed) after |skipped)")


def unfinished(text: str) -> tuple[list[str], int, int]:
    """(the `Test …`/`Suite …` names that started with no ending line, in
    the order they started; the count started; the count ended)."""
    started: dict[str, None] = {}
    ended: set[str] = set()
    for raw in text.splitlines():
        line = _ANSI.sub("", raw).rstrip()
        m = _START.match(line)
        if m and m.group(2) != "run":
            started.setdefault(f"{m.group(1)} {m.group(2)}", None)
            continue
        m = _END.match(line)
        if m and m.group(2) != "run":
            ended.add(f"{m.group(1)} {m.group(2)}")
    return [n for n in started if n not in ended], len(started), len(ended)


def _self_test() -> int:
    log = "\n".join([
        "◇ Test run started.",
        "◇ Suite Finished started.",
        "◇ Test done() started.",
        "✔ Test done() passed after 0.001 seconds.",
        "◇ Test \"a display name\" started.",
        "◇ Test hangsAfterAnIssue() started.",
        "✘ Test hangsAfterAnIssue() recorded an issue at X.swift:1:1: Expectation failed",
        "◇ Test skippedOne() started.",
        "➜ Test skippedOne() skipped: \"not yet\"",
        "◇ Test failedOne(arg:) started.",
        "\x1b[1;31m✘\x1b[0m Test failedOne(arg:) failed after 0.002 seconds with 1 issue.",
        "✔ Suite Finished passed after 0.1 seconds.",
        "◇ Suite StillOpen started.",
    ])
    got, n_started, n_ended = unfinished(log)
    want = ['Test "a display name"', "Test hangsAfterAnIssue()", "Suite StillOpen"]
    ok = True
    if got != want:
        print(f"FAIL: unfinished {got}, want {want}")
        ok = False
    if (n_started, n_ended) != (7, 4):
        print(f"FAIL: counts {(n_started, n_ended)}, want (7, 4)")
        ok = False
    complete = unfinished("◇ Test a() started.\n✔ Test a() passed after 0.1 seconds.")[0]
    if complete != []:
        print(f"FAIL: a finished log reads {complete}")
        ok = False
    print("swift_unfinished_tests --self-test:", "OK" if ok else "FAILED")
    return 0 if ok else 1


def main(argv: list[str]) -> int:
    if argv[1:] == ["--self-test"]:
        return _self_test()
    if len(argv) != 2:
        print(__doc__.strip().splitlines()[0])
        print("usage: swift_unfinished_tests.py <swift-test.log> | --self-test")
        return 2
    try:
        with open(argv[1], encoding="utf-8", errors="replace") as f:
            text = f.read()
    except OSError as e:
        print(f"no console to read ({e}): the step ended before swift test began")
        return 0
    names, n_started, n_ended = unfinished(text)
    tests = [n for n in names if n.startswith("Test ")]
    suites = [n for n in names if n.startswith("Suite ")]
    print(f"swift console: {n_started} tests and suites started, {n_ended} ended; "
          f"{len(tests)} TESTS and {len(suites)} suites started and never ended.")
    print("(swift-testing prints `started` for most tests up front, so a LONG list means the console")
    print(" stopped early, with most tests not yet run; a SHORT one names the tests that never ended.)")
    for n in tests[:_CAP]:
        print(f"  {n}")
    if len(tests) > _CAP:
        print(f"  ... and {len(tests) - _CAP} more tests")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
