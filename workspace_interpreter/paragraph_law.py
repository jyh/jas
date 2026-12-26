"""The Paragraph-panel apply law — the reference interpreter's executable meaning.

Mirrors Rust's ``jas_dioxus/src/interpreter/paragraph_host.rs`` and Swift's
``JasSwift/Sources/Interpreter/ParagraphPanelSync.swift``.

Unlike Character (which is field-scoped), a Paragraph-panel apply writes all
ten panel-owned wrapper attributes from panel state onto every paragraph wrapper
tspan of every selected ``Text`` / ``TextPath`` element, omitting attributes at
their identity default (``align_left`` -> ``None``, ``0.0`` -> ``None``,
``False`` -> ``None``, ``""`` -> ``None``), while leaving the nineteen
Justification/Hyphenation dialog attributes on the wrapper untouched.

For POINT text (``Text`` with ``not is_area_text``), alignment also writes
``Text.text_anchor`` (``align_center`` -> ``"middle"``, ``align_right`` ->
``"end"``, everything else -> ``""`` omitted default) per ``PARAGRAPH.md
§Storage`` and ``test_fixtures/paragraph_apply/text_anchor.json``. Area text
keeps its existing ``text_anchor`` unchanged; ``TextPath`` carries no anchor
field.
"""

from __future__ import annotations

import dataclasses
from collections.abc import Mapping, Sequence
from dataclasses import dataclass
from typing import Any

#: The Paragraph panel's id: the store scope its keys live in
#: (``workspace/panels/paragraph.yaml``).
PARAGRAPH_PANEL: str = "paragraph_panel_content"

#: The seven alignment radio keys, in panel order.
ALIGN_KEYS: tuple[str, ...] = (
    "align_left",
    "align_center",
    "align_right",
    "justify_left",
    "justify_center",
    "justify_right",
    "justify_all",
)

#: The sixteen writable Paragraph-panel fields and their declared YAML defaults.
#: The panel's ``state:`` block declares two further keys — ``text_selected``
#: and ``area_text_selected`` — which are derived read-only predicates driving
#: ``disabled:`` bindings and own no document attribute.
PARAGRAPH_PANEL_FIELDS: dict[str, Any] = {
    "align_left": True,
    "align_center": False,
    "align_right": False,
    "justify_left": False,
    "justify_center": False,
    "justify_right": False,
    "justify_all": False,
    "bullets": "",
    "numbered_list": "",
    "left_indent": 0.0,
    "right_indent": 0.0,
    "first_line_indent": 0.0,
    "space_before": 0.0,
    "space_after": 0.0,
    "hyphenate": False,
    "hanging_punctuation": False,
}

#: All twenty-eight paragraph attributes a wrapper tspan carries, moved together
#: when repairing a corrupt non-empty wrapper tspan. Mirrors Rust's
#: ``clear_paragraph_attrs!`` macro in ``paragraph_host.rs``.
_PARAGRAPH_WRAPPER_ATTRS: tuple[str, ...] = (
    "text_align",
    "text_align_last",
    "text_indent",
    "jas_left_indent",
    "jas_right_indent",
    "jas_space_before",
    "jas_space_after",
    "jas_hyphenate",
    "jas_hanging_punctuation",
    "jas_list_style",
    "jas_word_spacing_min",
    "jas_word_spacing_desired",
    "jas_word_spacing_max",
    "jas_letter_spacing_min",
    "jas_letter_spacing_desired",
    "jas_letter_spacing_max",
    "jas_glyph_scaling_min",
    "jas_glyph_scaling_desired",
    "jas_glyph_scaling_max",
    "jas_auto_leading",
    "jas_single_word_justify",
    "jas_hyphenate_min_word",
    "jas_hyphenate_min_before",
    "jas_hyphenate_min_after",
    "jas_hyphenate_limit",
    "jas_hyphenate_zone",
    "jas_hyphenate_bias",
    "jas_hyphenate_capitalized",
)

_NUMERIC_FIELDS: frozenset[str] = frozenset({
    "left_indent",
    "right_indent",
    "first_line_indent",
    "space_before",
    "space_after",
})

_BOOL_FIELDS: frozenset[str] = frozenset({
    "hyphenate",
    "hanging_punctuation",
})


def is_field_key(key: str) -> bool:
    """True when a write to the Paragraph panel's ``key`` reaches the document.

    Derived predicates (``text_selected``, ``area_text_selected``) answer False.
    """
    return key in PARAGRAPH_PANEL_FIELDS


@dataclass
class ParagraphPanelState:
    """Paragraph panel state — the sixteen writable fields declared in
    ``workspace/panels/paragraph.yaml``.
    """

    align_left: bool = True
    align_center: bool = False
    align_right: bool = False
    justify_left: bool = False
    justify_center: bool = False
    justify_right: bool = False
    justify_all: bool = False
    bullets: str = ""
    numbered_list: str = ""
    left_indent: float = 0.0
    right_indent: float = 0.0
    first_line_indent: float = 0.0
    space_before: float = 0.0
    space_after: float = 0.0
    hyphenate: bool = False
    hanging_punctuation: bool = False

    def _clear_aligns(self) -> None:
        for k in ALIGN_KEYS:
            setattr(self, k, False)

    def set_field(self, key: str, value: Any) -> None:
        """Write ONE field from a YAML-interpreted value.

        A value of the wrong JSON type leaves the field alone. Enforces the
        two mutual exclusions upstream of the document write:
        - setting any alignment bool True clears the other six;
        - setting a non-empty ``bullets`` clears ``numbered_list`` and vice
          versa (empty string means "no marker" and does NOT clear the other).
        """
        if key in ALIGN_KEYS:
            if isinstance(value, bool) and value:
                self._clear_aligns()
                setattr(self, key, True)
            return
        if key == "bullets":
            if isinstance(value, str):
                self.bullets = value
                if value:
                    self.numbered_list = ""
            return
        if key == "numbered_list":
            if isinstance(value, str):
                self.numbered_list = value
                if value:
                    self.bullets = ""
            return
        if key in _NUMERIC_FIELDS:
            if isinstance(value, (int, float)) and not isinstance(value, bool):
                setattr(self, key, float(value))
            return
        if key in _BOOL_FIELDS:
            if isinstance(value, bool):
                setattr(self, key, value)
            return

    @classmethod
    def from_mapping(cls, panel: Mapping[str, Any] | None) -> "ParagraphPanelState":
        """Build state from a panel-field mapping over the declared defaults."""
        pp = cls()
        if panel:
            for field in PARAGRAPH_PANEL_FIELDS:
                if field in panel and panel[field] is not None:
                    pp.set_field(field, panel[field])
        return pp

    @classmethod
    def from_store(cls, store) -> "ParagraphPanelState":
        """The Paragraph panel as ``store`` holds it (panel scope only)."""
        pp = cls()
        for field in PARAGRAPH_PANEL_FIELDS:
            val = store.get_panel(PARAGRAPH_PANEL, field)
            if val is not None:
                pp.set_field(field, val)
        return pp


def paragraph_align_attrs(pp: ParagraphPanelState) -> tuple[str | None, str | None]:
    """Collapse the seven alignment radio bools to ``(text_align, text_align_last)``.

    ``align_left`` is the default and writes nothing (``(None, None)``).
    """
    if pp.align_center:
        return ("center", None)
    if pp.align_right:
        return ("right", None)
    if pp.justify_left:
        return ("justify", "left")
    if pp.justify_center:
        return ("justify", "center")
    if pp.justify_right:
        return ("justify", "right")
    if pp.justify_all:
        return ("justify", "justify")
    return (None, None)


def paragraph_text_anchor(pp: ParagraphPanelState) -> str | None:
    """Map alignment radio bools to SVG ``text-anchor`` for point text.

    ``align_center`` -> ``"middle"``, ``align_right`` -> ``"end"``, everything
    else (``align_left`` and the four justify buttons) -> ``None`` (omitted
    ``start`` default).
    """
    if pp.align_center:
        return "middle"
    if pp.align_right:
        return "end"
    return None


def apply_align_radio(pp: ParagraphPanelState, ta: str, tal: str) -> None:
    """Inverse of :func:`paragraph_align_attrs`: set the radio bool a
    ``(text_align, text_align_last)`` pair denotes.
    """
    pp._clear_aligns()
    if ta == "center":
        pp.align_center = True
    elif ta == "right":
        pp.align_right = True
    elif ta == "justify" and tal == "left":
        pp.justify_left = True
    elif ta == "justify" and tal == "center":
        pp.justify_center = True
    elif ta == "justify" and tal == "right":
        pp.justify_right = True
    elif ta == "justify" and tal == "justify":
        pp.justify_all = True
    else:
        pp.align_left = True


def ensure_paragraph_wrapper(tspans: list) -> list[int]:
    """Find or insert paragraph wrapper tspan(s), repairing any corrupt wrapper.

    Mutates ``tspans`` in place and returns the list of wrapper indices.
    A wrapper carrying non-empty content is demoted to a body tspan (keeping
    its id, content, and per-character overrides; losing ``jas_role`` and all
    paragraph attributes) and a fresh empty wrapper inheriting those paragraph
    attributes is inserted immediately before it with ``id = max(ids) + 1``.
    If no wrapper exists anywhere, an empty wrapper with ``id = max(ids) + 1``
    is prepended at index 0.
    """
    from geometry.tspan import Tspan

    def fresh(ts: list) -> int:
        return (max(t.id for t in ts) + 1) if ts else 0

    bad = [
        i for i, t in enumerate(tspans)
        if t.jas_role == "paragraph" and t.content
    ]
    clear_map = {"jas_role": None, **{a: None for a in _PARAGRAPH_WRAPPER_ATTRS}}
    for i in reversed(bad):
        src = tspans[i]
        inherited = {a: getattr(src, a) for a in _PARAGRAPH_WRAPPER_ATTRS}
        new_wrapper = Tspan(id=fresh(tspans), jas_role="paragraph", **inherited)
        tspans[i] = dataclasses.replace(src, **clear_map)
        tspans.insert(i, new_wrapper)

    existing = [i for i, t in enumerate(tspans) if t.jas_role == "paragraph"]
    if existing:
        return existing

    tspans.insert(0, Tspan(id=fresh(tspans), jas_role="paragraph"))
    return [0]


def apply_to_document(doc, pp: ParagraphPanelState) -> tuple[Any, bool]:
    """Push ``pp`` onto every selected ``Text`` / ``TextPath`` in ``doc``.

    Returns ``(new_doc, changed)``. Writes the ten panel-owned attributes on
    each paragraph wrapper (omitting identity defaults) while leaving all
    Justification/Hyphenation dialog attributes on the wrapper untouched.
    For point ``Text`` (``not elem.is_area_text``), writes ``text_anchor``.
    Area ``Text`` keeps its existing ``text_anchor``; ``TextPath`` has none.
    """
    from geometry.element import Text, TextPath

    text_align, text_align_last = paragraph_align_attrs(pp)
    text_anchor = paragraph_text_anchor(pp) or ""
    if pp.bullets:
        list_style: str | None = pp.bullets
    elif pp.numbered_list:
        list_style = pp.numbered_list
    else:
        list_style = None

    def opt_f(v: float) -> float | None:
        return None if v == 0.0 else v

    def opt_b(v: bool) -> bool | None:
        return True if v else None

    updates = {
        "text_align": text_align,
        "text_align_last": text_align_last,
        "text_indent": opt_f(pp.first_line_indent),
        "jas_left_indent": opt_f(pp.left_indent),
        "jas_right_indent": opt_f(pp.right_indent),
        "jas_space_before": opt_f(pp.space_before),
        "jas_space_after": opt_f(pp.space_after),
        "jas_hyphenate": opt_b(pp.hyphenate),
        "jas_hanging_punctuation": opt_b(pp.hanging_punctuation),
        "jas_list_style": list_style,
    }

    paths = []
    for es in doc.selection:
        elem = doc.get_element_opt(es.path)
        if elem is None:
            continue
        if isinstance(elem, (Text, TextPath)):
            paths.append(es.path)

    new_doc = doc
    changed = False
    for path in paths:
        elem = new_doc.get_element(path)
        tspans = list(elem.tspans)
        for idx in ensure_paragraph_wrapper(tspans):
            tspans[idx] = dataclasses.replace(tspans[idx], **updates)
        if isinstance(elem, Text):
            if elem.is_area_text:
                new_elem = dataclasses.replace(elem, tspans=tuple(tspans))
            else:
                new_elem = dataclasses.replace(
                    elem, tspans=tuple(tspans), text_anchor=text_anchor,
                )
        elif isinstance(elem, TextPath):
            new_elem = dataclasses.replace(elem, tspans=tuple(tspans))
        else:
            continue
        new_doc = new_doc.replace_element(path, new_elem)
        changed = True
    return new_doc, changed


def apply_field_to_document(doc, key: str, value: Any) -> tuple[Any, bool]:
    """Write ONLY the attribute(s) owned by Paragraph-panel ``key`` onto every
    selected ``Text`` / ``TextPath`` in ``doc``, preserving every other
    attribute on each element (``transcripts/PARAGRAPH.md`` Selection model
    rule 5). Returns ``(new_doc, changed)``.
    """
    from geometry.element import Text, TextPath

    if not is_field_key(key):
        return doc, False

    write_anchor: str | None = None
    updates: dict[str, Any] = {}

    if key in ALIGN_KEYS:
        if not (isinstance(value, bool) and value):
            return doc, False
        pp = ParagraphPanelState()
        pp.set_field(key, True)
        ta, tal = paragraph_align_attrs(pp)
        updates = {"text_align": ta, "text_align_last": tal}
        write_anchor = paragraph_text_anchor(pp) or ""
    elif key in ("bullets", "numbered_list"):
        if not isinstance(value, str):
            return doc, False
        updates = {"jas_list_style": value if value else None}
    elif key == "left_indent":
        if not (isinstance(value, (int, float)) and not isinstance(value, bool)):
            return doc, False
        v = float(value)
        updates = {"jas_left_indent": None if v == 0.0 else v}
    elif key == "right_indent":
        if not (isinstance(value, (int, float)) and not isinstance(value, bool)):
            return doc, False
        v = float(value)
        updates = {"jas_right_indent": None if v == 0.0 else v}
    elif key == "first_line_indent":
        if not (isinstance(value, (int, float)) and not isinstance(value, bool)):
            return doc, False
        v = float(value)
        updates = {"text_indent": None if v == 0.0 else v}
    elif key == "space_before":
        if not (isinstance(value, (int, float)) and not isinstance(value, bool)):
            return doc, False
        v = float(value)
        updates = {"jas_space_before": None if v == 0.0 else v}
    elif key == "space_after":
        if not (isinstance(value, (int, float)) and not isinstance(value, bool)):
            return doc, False
        v = float(value)
        updates = {"jas_space_after": None if v == 0.0 else v}
    elif key == "hyphenate":
        if not isinstance(value, bool):
            return doc, False
        updates = {"jas_hyphenate": True if value else None}
    elif key == "hanging_punctuation":
        if not isinstance(value, bool):
            return doc, False
        updates = {"jas_hanging_punctuation": True if value else None}
    else:
        return doc, False

    paths = []
    for es in doc.selection:
        elem = doc.get_element_opt(es.path)
        if elem is None:
            continue
        if isinstance(elem, (Text, TextPath)):
            paths.append(es.path)

    new_doc = doc
    changed = False
    for path in paths:
        elem = new_doc.get_element(path)
        tspans = list(elem.tspans)
        for idx in ensure_paragraph_wrapper(tspans):
            tspans[idx] = dataclasses.replace(tspans[idx], **updates)
        if isinstance(elem, Text):
            if write_anchor is not None and not elem.is_area_text:
                new_elem = dataclasses.replace(
                    elem, tspans=tuple(tspans), text_anchor=write_anchor,
                )
            else:
                new_elem = dataclasses.replace(elem, tspans=tuple(tspans))
        elif isinstance(elem, TextPath):
            new_elem = dataclasses.replace(elem, tspans=tuple(tspans))
        else:
            continue
        new_doc = new_doc.replace_element(path, new_elem)
        changed = True
    return new_doc, changed


def selected_wrappers(doc) -> list:
    """Every paragraph wrapper tspan of every selected ``Text`` / ``TextPath``."""
    from geometry.element import Text, TextPath

    out = []
    for es in doc.selection:
        elem = doc.get_element_opt(es.path)
        if elem is None:
            continue
        if isinstance(elem, (Text, TextPath)):
            out.extend(ts for ts in elem.tspans if ts.jas_role == "paragraph")
    return out


def effective_selected_wrappers(doc) -> list:
    """Effective paragraph wrapper views for every selected ``Text`` /
    ``TextPath`` for panel display: a text without a wrapper contributes a
    default wrapper, and a point ``Text`` whose wrapper omits ``text_align``
    (or has no wrapper) reflects its ``text_anchor`` (``"middle"`` ->
    ``"center"``, ``"end"`` -> ``"right"``).
    """
    from geometry.element import Text, TextPath
    from geometry.tspan import Tspan

    out = []
    for es in doc.selection:
        elem = doc.get_element_opt(es.path)
        if elem is None:
            continue
        if isinstance(elem, Text):
            anchor_align: str | None = None
            if not elem.is_area_text:
                if elem.text_anchor == "middle":
                    anchor_align = "center"
                elif elem.text_anchor == "end":
                    anchor_align = "right"
            ws = [ts for ts in elem.tspans if ts.jas_role == "paragraph"]
            if ws:
                for w in ws:
                    if w.text_align is None and anchor_align is not None:
                        out.append(dataclasses.replace(w, text_align=anchor_align))
                    else:
                        out.append(w)
            else:
                out.append(Tspan(jas_role="paragraph", text_align=anchor_align))
        elif isinstance(elem, TextPath):
            ws = [ts for ts in elem.tspans if ts.jas_role == "paragraph"]
            if ws:
                out.extend(ws)
            else:
                out.append(Tspan(jas_role="paragraph"))
    return out


def _agree(values: Sequence[Any]) -> tuple[bool, Any]:
    if not values:
        return (False, None)
    first = values[0]
    if all(v == first for v in values):
        return (True, first)
    return (False, None)


def sync_from_wrappers(pp: ParagraphPanelState, wrappers: Sequence) -> None:
    """Read wrapper attributes back into ``pp`` where every wrapper agrees.

    A mixed selection leaves disagreeing fields untouched. Mirrors Rust's
    ``paragraph_host::sync_from_wrappers``.
    """
    if not wrappers:
        return
    for attr, field in (
        ("jas_left_indent", "left_indent"),
        ("jas_right_indent", "right_indent"),
        ("text_indent", "first_line_indent"),
        ("jas_space_before", "space_before"),
        ("jas_space_after", "space_after"),
    ):
        ok, val = _agree([
            float(getattr(w, attr)) if getattr(w, attr) is not None else 0.0
            for w in wrappers
        ])
        if ok:
            setattr(pp, field, val)
    for attr, field in (
        ("jas_hyphenate", "hyphenate"),
        ("jas_hanging_punctuation", "hanging_punctuation"),
    ):
        ok, val = _agree([bool(getattr(w, attr)) for w in wrappers])
        if ok:
            setattr(pp, field, val)
    ok, ls = _agree([w.jas_list_style or "" for w in wrappers])
    if ok:
        if ls.startswith("bullet-"):
            pp.bullets = ls
            pp.numbered_list = ""
        elif ls.startswith("num-"):
            pp.numbered_list = ls
            pp.bullets = ""
        else:
            pp.bullets = ""
            pp.numbered_list = ""
    ok_ta, ta = _agree([w.text_align or "left" for w in wrappers])
    ok_tal, tal = _agree([w.text_align_last or "" for w in wrappers])
    if ok_ta and ok_tal:
        apply_align_radio(pp, ta, tal)
    else:
        pp._clear_aligns()


def panel_from_document(doc) -> ParagraphPanelState:
    """The Paragraph panel state derived from ``doc``'s current selection."""
    pp = ParagraphPanelState()
    sync_from_wrappers(pp, effective_selected_wrappers(doc))
    return pp


def _text_selection_facts(doc) -> tuple[bool, bool]:
    """``(any_text_selected, all_selected_text_is_area_text)``."""
    from geometry.element import Text, TextPath

    any_text = False
    all_area = True
    for es in doc.selection:
        elem = doc.get_element_opt(es.path)
        if elem is None:
            continue
        if isinstance(elem, Text):
            any_text = True
            if not elem.is_area_text:
                all_area = False
        elif isinstance(elem, TextPath):
            any_text = True
            all_area = False
    return (any_text, all_area)


def live_values(doc) -> dict[str, Any]:
    """The sixteen panel fields plus ``text_selected`` and ``area_text_selected``
    derived from ``doc``'s selection. Mirrors Rust ``paragraph_host::live_values``.
    """
    pp = panel_from_document(doc)
    out: dict[str, Any] = {field: getattr(pp, field) for field in PARAGRAPH_PANEL_FIELDS}
    any_text, all_area = _text_selection_facts(doc)
    out["text_selected"] = any_text
    out["area_text_selected"] = any_text and all_area
    return out
