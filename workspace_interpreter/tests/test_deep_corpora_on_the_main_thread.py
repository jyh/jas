"""A Swift test that reads a deeply nested drawing runs on the main thread.

A thread of Swift's test pool has 512 KB, and a debug build fills it six groups
deep: the whole suite then dies by signal 10 and names no test. File > Open
reads on the main thread, which has 8 MB, so a corpus test does too.

A drawing that a test builds in code, by `String(repeating: "<g>", count: 100)`,
is held to the same rule (2026-12-23: one such test ended the suite).

What this does not see: depth built in any other way (a loop, a helper above the
test), and a corpus file whose name the test does not write out."""
import json
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
DEEPEST = 5


def _depth(svg: str) -> int:
    now = most = 0
    for t in re.finditer(r"<(/?)[A-Za-z][^>]*?(/?)>", svg):
        now += -1 if t[1] else 0 if t[2] else 1
        most = max(most, now)
    return most


def _drawings(value):
    if isinstance(value, str):
        if "<svg" in value:
            yield value
    elif isinstance(value, (list, dict)):
        for v in value.values() if isinstance(value, dict) else value:
            yield from _drawings(v)


def _tests_of(source: str):
    """Each `@Test` function: its attributes and first line, and all of it."""
    for part in re.split(r"(?m)^(?=[ \t]*@Test\b)", source)[1:]:
        yield part.split("{", 1)[0], part


def test_a_deep_corpus_is_read_on_the_main_thread():
    deep = {}
    for p in sorted((ROOT / "test_fixtures").rglob("*.json")):
        text = p.read_text(encoding="utf-8")
        if "<svg" in text:
            most = max((_depth(s) for s in _drawings(json.loads(text))), default=0)
            if most > DEEPEST:
                deep[p.name] = most
    assert len(deep) >= 3, deep
    seen, wrong = set(), []
    for swift in sorted((ROOT / "JasSwift" / "Tests").rglob("*.swift")):
        for head, body in _tests_of(swift.read_text(encoding="utf-8")):
            for name in deep:
                if re.search(r'["/]' + re.escape(name) + '"', body):
                    seen.add(name)
                    if "@MainActor" not in head:
                        wrong.append(f"{swift.name}: {head.strip()} reads {name}, {deep[name]} deep")
    assert not wrong, "\n".join(wrong)
    assert len(seen) >= 3, f"found in the Swift tests: {seen}, of {deep}"


# An opening tag, repeated: `String(repeating: "<g opacity=\\"0.5\\">", count: 64)`. A tag that closes itself nests nothing.
_REPEATED = re.compile(r'String\(repeating: "<[A-Za-z](?:[^"\\]|\\.)*(?<!/)>", count: ([\w.]+)\)')


def _built_depth(body: str) -> int:
    """The deepest drawing a test builds by repeating an opening tag; a count that is not a number counts as deep."""
    found = [int(n.replace("_", "")) if n.replace("_", "").isdigit() else 10**6 for n in _REPEATED.findall(body)]
    return max(found, default=0)


def test_a_deep_drawing_built_in_code_is_read_on_the_main_thread():
    assert _built_depth('String(repeating: "<g opacity=\\"0.9\\">", count: 1_000)') == 1000
    assert _built_depth('String(repeating: "<g>", count: n)') > DEEPEST
    assert _built_depth('String(repeating: "<rect width=\\"1\\"/>", count: 2000)') == 0
    seen, wrong = 0, []
    for swift in sorted((ROOT / "JasSwift" / "Tests").rglob("*.swift")):
        for head, body in _tests_of(swift.read_text(encoding="utf-8")):
            most = _built_depth(body)
            if most > DEEPEST:
                seen += 1
                if "@MainActor" not in head:
                    wrong.append(f"{swift.name}: {head.strip()} builds a drawing {most} deep")
    assert not wrong, "\n".join(wrong)
    assert seen >= 3, seen
