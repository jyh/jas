#!/usr/bin/env python3
"""No Swift test may release its pasteboard.

`NSPasteboard.releaseGlobally()` in a test hangs the whole Swift suite on CI:
three runs of five on 2026-12-02, and again on 2026-12-18, when the 41st of
3,914 tests never ended and the step timed out after 30 minutes. It does not
hang here, so nobody sees it before the push. A private pasteboard needs no
release: it goes with the test process.

What this reads: the call by name in every tracked `.swift` file under
`JasSwift/Tests`, comments left out. What it does not see: a helper outside the
tests that releases one for them.
"""
from __future__ import annotations

import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TESTS = "JasSwift/Tests"
FLOOR = 100
# A comment, or a string (kept whole, so a `//` inside one opens nothing).
TOKEN = re.compile(r'"(?:\\.|[^"\\\n])*"|//[^\n]*|/\*.*?\*/', re.S)
CALL = re.compile(r"\breleaseGlobally\b")


def code_only(text: str) -> str:
    """`text` with comments blanked, every line still where it was."""
    return TOKEN.sub(lambda m: m[0] if m[0][0] == '"' else re.sub(r"[^\n]", " ", m[0]), text)


def calls(text: str) -> list[int]:
    return [n for n, line in enumerate(code_only(text).split("\n"), 1) if CALL.search(line)]


def test_files() -> list[str]:
    out = subprocess.run(["git", "ls-files", "--", TESTS], cwd=ROOT, capture_output=True,
                         text=True, encoding="utf-8", check=True)
    return [p for p in out.stdout.splitlines() if p.endswith(".swift")]


def self_test() -> int:
    arms = [
        ("a call", "let p = NSPasteboard.withUniqueName()\ndefer { p.releaseGlobally() }\n", [2]),
        ("a call split over two lines", "p\n    .releaseGlobally()\n", [2]),
        ("a call after a string holding //", 'let u = "http://x"; p.releaseGlobally()\n', [1]),
        ("the reference without a call", "let f = NSPasteboard.releaseGlobally\n", [1]),
        ("a line comment", "// never `releaseGlobally()` here\nlet a = 1\n", []),
        ("a block comment over lines", "/* no\n   releaseGlobally()\n*/\np.releaseGlobally()\n", [4]),
        ("a longer name", "p.releaseGloballyLater()\n", []),
    ]
    bad = [f"{name}: read {calls(text)}, want {want}" for name, text, want in arms if calls(text) != want]
    for b in bad:
        print(f"SELF-TEST FAIL: {b}")
    if bad:
        return 1
    print(f"check_swift_test_pasteboards SELF-TEST: OK ({len(arms)} arms)")
    return 0


def main() -> int:
    if "--self-test" in sys.argv:
        return self_test()
    files = test_files()
    if len(files) < FLOOR:
        print(f"FAIL: {len(files)} Swift test files tracked under {TESTS}, fewer than {FLOOR}: not the suite.")
        return 1
    hits = [(p, n) for p in files for n in calls((ROOT / p).read_text(encoding="utf-8"))]
    for p, n in hits:
        print(f"  {p}:{n}")
    if hits:
        print(f"FAIL: {len(hits)} releaseGlobally() in the Swift tests. It hangs the suite on CI "
              "(BareVerbLawTests.swift says how that was found). A private pasteboard needs no release: delete the call.")
        return 1
    print(f"check_swift_test_pasteboards: OK ({len(files)} files; a helper outside {TESTS} is not read)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
