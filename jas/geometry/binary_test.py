"""Tests for binary document serialization (MessagePack + deflate)."""

import dataclasses
import os
import struct

from absl.testing import absltest

from document.document import (
    Document, ElementSelection, SortedCps,
    _SelectionAll, _SelectionPartial,
)
from geometry.element import (
    Line, Rect, Circle, Ellipse, Polyline, Polygon,
    Path, Text, TextPath, Group, Layer,
    RgbColor, HsbColor, CmykColor,
    Fill, Stroke, Transform, Visibility,
    LineCap, LineJoin,
    MoveTo, LineTo as LineToCmd, CurveTo, SmoothCurveTo,
    QuadTo, SmoothQuadTo, ArcTo, ClosePath,
)
from geometry.binary import document_to_binary, binary_to_document, MAGIC, VERSION
from geometry.path_ops import plain_segments
from geometry.test_json import document_to_test_json, test_json_to_document

_FIXTURES = os.path.join(os.path.dirname(__file__), "..", "..", "test_fixtures")


def _read_fixture(path: str) -> str:
    full = os.path.join(_FIXTURES, path)
    with open(full) as f:
        return f.read().strip()


def _wrap(elem):
    """Wrap a single element in a Layer/Document for round-trip testing."""
    layer = Layer(children=(elem,))
    return Document(layers=(layer,), selected_layer=0, selection=frozenset())


def _roundtrip(doc):
    """Serialize to binary and back, return the deserialized Document."""
    data = document_to_binary(doc)
    return binary_to_document(data)


class BinaryHeaderTest(absltest.TestCase):

    def test_header_magic_bytes(self):
        doc = Document()
        data = document_to_binary(doc)
        self.assertEqual(data[:4], b"JAS\x00")

    def test_header_version(self):
        doc = Document()
        data = document_to_binary(doc)
        version = struct.unpack_from("<H", data, 4)[0]
        self.assertEqual(version, 2)  # v2: CommonProps id+name in common block

    def test_header_flags_deflate(self):
        doc = Document()
        data = document_to_binary(doc, compress=True)
        flags = struct.unpack_from("<H", data, 6)[0]
        self.assertEqual(flags & 0x03, 1)

    def test_header_flags_no_compression(self):
        doc = Document()
        data = document_to_binary(doc, compress=False)
        flags = struct.unpack_from("<H", data, 6)[0]
        self.assertEqual(flags & 0x03, 0)

    def test_invalid_magic_rejected(self):
        doc = Document()
        data = bytearray(document_to_binary(doc))
        data[0:4] = b"XXX\x00"
        with self.assertRaises(ValueError):
            binary_to_document(bytes(data))

    def test_unsupported_version_rejected(self):
        doc = Document()
        data = bytearray(document_to_binary(doc))
        struct.pack_into("<H", data, 4, 99)
        with self.assertRaises(ValueError):
            binary_to_document(bytes(data))

    def test_legacy_v1_rejected(self):
        # v1 used a different positional layout (no generic name/id slots),
        # so v2 readers must reject it rather than silently mis-parse.
        doc = Document()
        data = bytearray(document_to_binary(doc))
        struct.pack_into("<H", data, 4, 1)
        with self.assertRaises(ValueError):
            binary_to_document(bytes(data))

    def test_unsupported_compression_rejected(self):
        doc = Document()
        data = bytearray(document_to_binary(doc))
        struct.pack_into("<H", data, 6, 3)
        with self.assertRaises(ValueError):
            binary_to_document(bytes(data))

    def test_truncated_data_rejected(self):
        with self.assertRaises(ValueError):
            binary_to_document(b"JAS\x00\x01")


class BinaryRoundtripTest(absltest.TestCase):

    def _assert_roundtrip(self, doc):
        """Assert binary round-trip produces identical test JSON."""
        expected = document_to_test_json(doc)
        doc2 = _roundtrip(doc)
        actual = document_to_test_json(doc2)
        self.assertEqual(actual, expected)

    def _assert_opens_plain(self, *d, **paint):
        """Work saved with a curve that carries on from the last, or an arc, in
        it opens with the curves those stand for, so each number and flag is
        read: a flag lost would be another curve."""
        for kind in (Path, TextPath):
            doc2 = _roundtrip(_wrap(kind(d=d, **paint)))
            self.assertEqual(document_to_test_json(doc2),
                             document_to_test_json(_wrap(kind(d=plain_segments(d), **paint))))
            self.assertFalse([c for c in doc2.layers[0].children[0].d
                              if isinstance(c, (SmoothCurveTo, SmoothQuadTo, ArcTo))])

    # -- Basic element types --

    def test_roundtrip_empty_document(self):
        self._assert_roundtrip(Document())

    def test_roundtrip_line(self):
        self._assert_roundtrip(_wrap(
            Line(x1=10.0, y1=20.0, x2=30.0, y2=40.0,
                 stroke=Stroke(color=RgbColor(1.0, 0.0, 0.0),
                               width=2.0))))

    def test_roundtrip_rect(self):
        self._assert_roundtrip(_wrap(
            Rect(x=5.0, y=10.0, width=100.0, height=50.0,
                 rx=3.0, ry=3.0,
                 fill=Fill(color=RgbColor(0.0, 0.0, 1.0)),
                 stroke=Stroke(color=RgbColor(0.0, 0.0, 0.0),
                               width=1.0))))

    def test_roundtrip_round_ellipse(self):
        # ONE ROUND KIND (2026-07-30): a round shape is an Ellipse with
        # rx == ry. The legacy circle tag's read path has its own arm in the
        # corpus harness (a_legacy_circle_tag_still_reads_as_a_round_ellipse).
        self._assert_roundtrip(_wrap(
            Ellipse(cx=50.0, cy=50.0, rx=25.0, ry=25.0,
                    fill=Fill(color=RgbColor(0.0, 1.0, 0.0)))))

    def test_roundtrip_ellipse(self):
        self._assert_roundtrip(_wrap(
            Ellipse(cx=50.0, cy=50.0, rx=30.0, ry=20.0,
                    fill=Fill(color=RgbColor(1.0, 1.0, 0.0)))))

    def test_roundtrip_polyline(self):
        self._assert_roundtrip(_wrap(
            Polyline(points=((0.0, 0.0), (10.0, 20.0), (30.0, 10.0)),
                     stroke=Stroke(color=RgbColor(0.0, 0.0, 0.0),
                                   width=1.0))))

    def test_roundtrip_polygon(self):
        self._assert_roundtrip(_wrap(
            Polygon(points=((0.0, 0.0), (50.0, 0.0), (25.0, 40.0)),
                    fill=Fill(color=RgbColor(0.5, 0.5, 0.5)))))

    def test_roundtrip_path_all_commands(self):
        self._assert_opens_plain(
            MoveTo(10.0, 20.0),
            LineToCmd(30.0, 40.0),
            CurveTo(1.0, 2.0, 3.0, 4.0, 5.0, 6.0),
            SmoothCurveTo(7.0, 8.0, 9.0, 10.0),
            QuadTo(11.0, 12.0, 13.0, 14.0),
            SmoothQuadTo(15.0, 16.0),
            ArcTo(20.0, 20.0, 0.0, True, False, 50.0, 50.0),
            ClosePath(),
            fill=Fill(color=RgbColor(0.0, 0.0, 0.0)),
            stroke=Stroke(color=RgbColor(1.0, 0.0, 0.0), width=1.0))

    def test_roundtrip_text(self):
        self._assert_roundtrip(_wrap(
            Text(x=10.0, y=20.0, content="Hello World",
                 font_family="Helvetica", font_size=12.0,
                 font_weight="normal", font_style="normal",
                 text_decoration="none",
                 width=0.0, height=0.0,
                 fill=Fill(color=RgbColor(0.0, 0.0, 0.0)))))

    def test_roundtrip_text_path(self):
        self._assert_roundtrip(_wrap(
            TextPath(d=(MoveTo(0.0, 0.0), LineToCmd(100.0, 0.0)),
                     content="On a path",
                     start_offset=0.0,
                     font_family="Arial", font_size=14.0,
                     font_weight="bold", font_style="italic",
                     text_decoration="underline",
                     fill=Fill(color=RgbColor(0.0, 0.0, 0.0)))))

    def test_roundtrip_group(self):
        self._assert_roundtrip(_wrap(
            Group(children=(
                Rect(x=0.0, y=0.0, width=10.0, height=10.0),
                Ellipse(cx=5.0, cy=5.0, rx=3.0, ry=3.0),
            ))))

    def test_roundtrip_nested_group(self):
        inner = Group(children=(
            Line(x1=0.0, y1=0.0, x2=10.0, y2=10.0),))
        outer = Group(children=(inner,))
        self._assert_roundtrip(_wrap(outer))

    # -- Edge cases --

    def test_roundtrip_nil_transform(self):
        self._assert_roundtrip(_wrap(
            Rect(x=0.0, y=0.0, width=10.0, height=10.0, transform=None)))

    def test_roundtrip_with_transform(self):
        self._assert_roundtrip(_wrap(
            Rect(x=0.0, y=0.0, width=10.0, height=10.0,
                 transform=Transform(1.0, 0.0, 0.0, 1.0, 10.0, 20.0))))

    def test_roundtrip_nil_fill_nil_stroke(self):
        self._assert_roundtrip(_wrap(
            Rect(x=0.0, y=0.0, width=10.0, height=10.0,
                 fill=None, stroke=None)))

    def test_roundtrip_hsb_color(self):
        self._assert_roundtrip(_wrap(
            Rect(x=0.0, y=0.0, width=10.0, height=10.0,
                 fill=Fill(color=HsbColor(120.0, 0.8, 0.9, 0.5)))))

    def test_roundtrip_cmyk_color(self):
        self._assert_roundtrip(_wrap(
            Rect(x=0.0, y=0.0, width=10.0, height=10.0,
                 fill=Fill(color=CmykColor(0.1, 0.2, 0.3, 0.4, 0.75)))))

    def test_roundtrip_multi_layer(self):
        layer1 = Layer(name="Layer 1", children=(
            Rect(x=0.0, y=0.0, width=10.0, height=10.0),))
        layer2 = Layer(name="Layer 2", children=(
            Ellipse(cx=5.0, cy=5.0, rx=3.0, ry=3.0),))
        doc = Document(layers=(layer1, layer2), selected_layer=1)
        self._assert_roundtrip(doc)

    def test_roundtrip_selection_all(self):
        layer = Layer(children=(
            Rect(x=0.0, y=0.0, width=10.0, height=10.0),))
        sel = frozenset([ElementSelection.all((0, 0))])
        doc = Document(layers=(layer,), selection=sel)
        self._assert_roundtrip(doc)

    def test_roundtrip_selection_partial(self):
        layer = Layer(children=(
            Path(d=(MoveTo(0.0, 0.0), LineToCmd(10.0, 10.0))),))
        sel = frozenset([ElementSelection.partial((0, 0), [0, 1])])
        doc = Document(layers=(layer,), selection=sel)
        self._assert_roundtrip(doc)

    def test_roundtrip_selection_empty(self):
        doc = Document(selection=frozenset())
        self._assert_roundtrip(doc)

    def test_roundtrip_locked_invisible(self):
        self._assert_roundtrip(_wrap(
            Rect(x=0.0, y=0.0, width=10.0, height=10.0,
                 locked=True, visibility=Visibility.INVISIBLE)))

    def test_roundtrip_visibility_outline(self):
        self._assert_roundtrip(_wrap(
            Rect(x=0.0, y=0.0, width=10.0, height=10.0,
                 visibility=Visibility.OUTLINE)))

    def test_roundtrip_linecap_linejoin_variants(self):
        for cap in LineCap:
            for join in LineJoin:
                self._assert_roundtrip(_wrap(
                    Rect(x=0.0, y=0.0, width=10.0, height=10.0,
                         stroke=Stroke(color=RgbColor(0.0, 0.0, 0.0),
                                       width=1.0,
                                       linecap=cap, linejoin=join))))

    def test_roundtrip_empty_points(self):
        self._assert_roundtrip(_wrap(Polyline(points=())))

    def test_roundtrip_empty_path(self):
        self._assert_roundtrip(_wrap(Path(d=())))

    def test_roundtrip_arc_flags(self):
        for large in (False, True):
            for sweep in (False, True):
                self._assert_opens_plain(
                    MoveTo(0.0, 0.0),
                    ArcTo(30.0, 20.0, 45.0, large, sweep, 20.0, 20.0),
                    ArcTo(10.0, 10.0, 0.0, not large, sweep, 30.0, 30.0))


class BinaryPagesTest(absltest.TestCase):

    def test_pages_that_do_not_read_cost_only_themselves(self):
        # A stored drawing whose pages are no JSON is still a drawing.
        import msgpack
        doc = _wrap(Rect(x=1, y=2, width=3, height=4))
        blob = document_to_binary(doc, compress=False)
        head = len(MAGIC) + 4
        top = msgpack.unpackb(blob[head:], raw=False)
        for junk in ('{"artboards":[{"width":inf}]}', "{", None, 7, []):
            data = blob[:head] + msgpack.packb([*top[:4], junk])
            self.assertEqual(binary_to_document(data).layers, doc.layers, repr(junk))

    def test_a_number_without_an_end_is_not_said(self):
        from geometry.svg import svg_to_document
        for n in ("inf", "-inf", "infinity", "nan", "1e999"):
            doc = svg_to_document(
                '<svg xmlns="http://www.w3.org/2000/svg" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape"'
                ' xmlns:sodipodi="http://sodipodi.sourceforge.net/DTD/sodipodi-0.dtd" viewBox="0 0 96 96">'
                f'<sodipodi:namedview><inkscape:page id="p" x="{n}" y="8" width="{n}" height="80"/></sodipodi:namedview>'
                f'<rect x="{n}" y="8" width="16" height="{n}" opacity="{n}"/></svg>')
            p, r = doc.artboards[0], doc.layers[0].children[0]
            self.assertEqual((p.x, p.y, p.width, p.height), (0, 6, 0, 60), n)
            self.assertEqual((r.x, r.y, r.width, r.height, r.opacity), (0, 6, 12, 0, 1), n)


class BinaryJsonCrossFormatTest(absltest.TestCase):
    """Round-trip through binary and verify against canonical JSON fixtures."""

    _FIXTURE_NAMES = [
        "line_basic", "rect_basic", "rect_with_stroke",
        "circle_basic", "ellipse_basic",
        "polyline_basic", "polygon_basic", "path_all_commands",
        "text_basic", "text_path_basic",
        "group_nested", "transform_translate", "transform_rotate",
        "multi_layer", "complex_document",
    ]

    def test_binary_json_roundtrip_all_fixtures(self):
        for name in self._FIXTURE_NAMES:
            with self.subTest(name=name):
                expected = _read_fixture(f"expected/{name}.json")
                doc = test_json_to_document(expected)
                binary_data = document_to_binary(doc)
                doc2 = binary_to_document(binary_data)
                actual = document_to_test_json(doc2)
                self.assertEqual(actual, expected,
                    f"Binary round-trip '{name}' failed")


class BinaryCompressionTest(absltest.TestCase):

    def test_compressed_smaller_than_uncompressed(self):
        expected = _read_fixture("expected/complex_document.json")
        doc = test_json_to_document(expected)
        compressed = document_to_binary(doc, compress=True)
        uncompressed = document_to_binary(doc, compress=False)
        self.assertLess(len(compressed), len(uncompressed))

    def test_uncompressed_roundtrip(self):
        expected = _read_fixture("expected/complex_document.json")
        doc = test_json_to_document(expected)
        data = document_to_binary(doc, compress=False)
        doc2 = binary_to_document(data)
        actual = document_to_test_json(doc2)
        self.assertEqual(actual, expected)


class BinaryKeepsEveryFieldTest(absltest.TestCase):
    """A saved session gives every element back as it was: both apps keep
    their open documents in this format, so a field with no place in it is a
    setting that a reload takes away (row 778: tracking, caps, kerning and
    nine more settings of a text).

    The kinds are the subclasses of `Element` and the fields are the
    dataclass's own, so a new kind or a new field is asked for here by itself.
    Mirrors `every_field_of_every_element_comes_back` in jas_dioxus and
    `everyFieldOfEveryElementComesBack` in JasSwift."""

    @staticmethod
    def _kinds():
        import inspect
        from geometry.element import Element
        out, todo = [], [Element]
        while todo:
            for c in todo.pop().__subclasses__():
                todo.append(c)
                if not inspect.isabstract(c) and c.__module__ == "geometry.element":
                    out.append(c)
        # Read and no longer written: the model has one round kind.
        out.remove(Circle)
        return sorted(out, key=lambda c: c.__name__)

    @staticmethod
    def _worn():
        """A value for every field, never the field's default. A key of
        `Kind.field` is for that kind alone."""
        from document.op_log import PrimitiveOp
        from geometry.element import (
            ArrowAlign, Arrowhead, BlendMode, CompoundOperation, FillRule,
            Gradient, GradientMethod, GradientNode, GradientStop,
            GradientType, Mask, SpreadMethod, StrokeAlign, StrokeSubMode,
            StrokeWidthPoint)
        from geometry.tspan import Tspan
        turn = Transform(2.0, 0.5, 0.25, 3.0, 5.0, 7.0)
        red = Fill(HsbColor(120.0, 0.5, 0.75, 0.5), 0.5)
        line = Stroke(
            CmykColor(0.5, 0.25, 0.125, 0.75, 0.5), width=4.5,
            linecap=LineCap.ROUND, linejoin=LineJoin.BEVEL, opacity=0.75,
            miter_limit=7.5, align=StrokeAlign.INSIDE, dash_pattern=(3.0, 1.5),
            dash_align_anchors=True, start_arrow=Arrowhead.CLOSED_ARROW,
            end_arrow=Arrowhead.CIRCLE, start_arrow_scale=150.0,
            end_arrow_scale=75.0, arrow_align=ArrowAlign.CENTER_AT_END,
            dash_offset=2.5)
        ramp = Gradient(
            type=GradientType.RADIAL, angle=45.0, aspect_ratio=200.0,
            method=GradientMethod.SMOOTH, dither=True,
            stroke_sub_mode=StrokeSubMode.ALONG,
            stops=(GradientStop("#ff0000", 0.0, 50.0, 25.0),
                   GradientStop("#0000ff", 100.0, 75.0, 30.0)),
            nodes=(GradientNode(1.0, 2.0, "#00ff00", 50.0, 10.0),),
            radius=50.0, center_x=0.25, center_y=0.75, focus_x=0.125,
            focus_y=0.375, spread_method=SpreadMethod.REFLECT)
        words = {}
        for f in dataclasses.fields(Tspan):
            kind = str(f.type)
            words[f.name] = (
                True if "bool" in kind else 1.5 if "float" in kind
                else f"a {f.name}")
        words |= dict(id=3, content="hi", fill=red, stroke=line, transform=turn,
                      text_decoration=("underline",))
        path = (MoveTo(0.0, 0.0), LineToCmd(10.0, 10.0), ClosePath())
        kid = Rect(x=1.0, y=2.0, width=3.0, height=4.0, id="kid")
        mask_kid = Rect(x=1.0, y=2.0, width=3.0, height=4.0, id="mask-kid")
        worn = dict(
            # what every kind wears
            id="an id", name="a name", opacity=0.5, transform=turn, locked=True,
            visibility=Visibility.OUTLINE, blend_mode=BlendMode.MULTIPLY,
            mask=Mask(subtree=mask_kid, clip=False, invert=True, disabled=True,
                      linked=False, unlink_transform=turn),
            fill=red, stroke=line, fill_gradient=ramp, stroke_gradient=ramp,
            width_points=(StrokeWidthPoint(0.0, 1.0, 2.0),
                          StrokeWidthPoint(1.0, 3.0, 4.0)),
            # the shapes
            x=1.0, y=2.0, width=30.0, height=40.0, rx=5.0, ry=6.0, cx=7.0,
            cy=8.0, x1=1.0, y1=2.0, x2=3.0, y2=4.0, d=path,
            points=((0.0, 0.0), (1.0, 1.0), (2.0, 0.0)),
            fill_rule=FillRule.EVENODD, tool_origin="blob_brush",
            stroke_brush="basic/calligraphic_5",
            stroke_brush_overrides='{"angle":30}',
            # the containers
            children=(kid,), isolated_blending=True, knockout_group=True,
            color="#4a90d9", prints=False,
            # a text
            content="hi", tspans=(Tspan(**words),), start_offset=9.0,
            font_family="Arial", font_size=12.0, font_weight="bold",
            font_style="italic", text_decoration="underline",
            text_transform="uppercase", font_variant="small-caps",
            baseline_shift="super", line_height="14.4pt",
            letter_spacing="0.2em", xml_lang="fr", aa_mode="Sharp",
            rotate="15", horizontal_scale="150", vertical_scale="80",
            kerning="0.025em", text_anchor="middle",
            # the live kinds
            operation=CompoundOperation.EXCLUDE, operands=(kid,),
            target="kid", instance_transform=turn, inputs=("kid",),
            ops=(PrimitiveOp(op="copy", params={"dx": 1}, targets=["kid"]),),
            concept_id="spiral", params={"turns": 3}, child=kid, matrix=turn,
            scale_strokes=True)
        return worn

    def _unworn(self, value, at):
        """The fields of `value`, and of what it holds, that say no more than
        their default: a loss of one of them could not be seen."""
        if isinstance(value, (tuple, list)):
            return [u for i, v in enumerate(value) for u in self._unworn(v, f"{at}[{i}]")]
        if not dataclasses.is_dataclass(value) or value in (
            self._worn()["child"], self._worn()["mask"].subtree
        ):
            return []
        out = []
        for f in dataclasses.fields(value):
            v = getattr(value, f.name)
            default = f.default if f.default is not dataclasses.MISSING else (
                f.default_factory() if f.default_factory is not dataclasses.MISSING
                else dataclasses.MISSING)
            here = f"{at}.{f.name}"
            out += [here] if default is not dataclasses.MISSING and v == default else self._unworn(v, here)
        return out

    def _element(self, kind):
        worn = self._worn()
        names = [f.name for f in dataclasses.fields(kind) if f.init]
        missing = [n for n in names if f"{kind.__name__}.{n}" not in worn and n not in worn]
        self.assertEqual(missing, [], f"{kind.__name__} has fields that this test gives no value: "
                                      "say one in _worn, and give each a place in the format")
        return kind(**{n: worn.get(f"{kind.__name__}.{n}", worn.get(n)) for n in names})

    def test_every_kind_is_asked(self):
        self.assertEqual([k.__name__ for k in self._kinds()], [
            "CompoundShape", "Ellipse", "GeneratedElem", "Group", "Layer",
            "Line", "Path", "Polygon", "Polyline", "RecordedElem", "Rect",
            "ReferenceElem", "Text", "TextPath", "TransformedElem"])

    def test_the_values_asked_with_are_no_defaults(self):
        for kind in self._kinds():
            self.assertEqual(self._unworn(self._element(kind), kind.__name__), [])
        # The question has an answer when a value IS the default.
        plain = dataclasses.replace(self._element(Text), kerning="")
        self.assertEqual(self._unworn(plain, "Text"), ["Text.kerning"])

    def test_every_field_of_every_element_comes_back(self):
        lost = []
        for kind in self._kinds():
            worn = self._element(kind)
            top = worn if kind is Layer else Layer(children=(worn,))
            try:
                back = binary_to_document(document_to_binary(Document(layers=(top,)))).layers[0]
            except (TypeError, ValueError) as e:
                lost.append(f"{kind.__name__}: {e}")
                continue
            back = back if kind is Layer else back.children[0]
            self.assertIs(type(back), kind)
            lost += [f"{kind.__name__}.{f.name}: {getattr(back, f.name)!r}"
                     for f in dataclasses.fields(kind)
                     if getattr(back, f.name) != getattr(worn, f.name)]
        self.assertEqual(lost, [])


class BinaryTextSettingsTest(absltest.TestCase):
    """The slot of a text's settings: after the gradient pair, only when one
    of them says something. Twin of `text_settings_*` in jas_dioxus's
    binary.rs and `textSettings*` in JasSwift."""

    def _texts(self, **kw):
        return (Text(x=1, y=2, content="hi", **kw),
                TextPath(d=(MoveTo(0, 0), LineToCmd(1, 1)), content="hi", **kw))

    def test_a_text_without_settings_has_no_slot_for_them(self):
        from geometry.binary import _pack_element
        self.assertEqual([len(_pack_element(e)) for e in self._texts()], [25, 23])
        self.assertEqual([len(_pack_element(e)) for e in self._texts(kerning="0.1em")], [26, 24])
        self.assertEqual([len(_pack_element(e)) for e in self._texts(text_anchor="middle")], [26, 24])

    def test_a_session_saved_before_the_slot_opens_as_it_did(self):
        # What the last release wrote: the same array without its last slot.
        from geometry.binary import _pack_element, _unpack_element
        from geometry.element import BlendMode
        for worn in self._texts(letter_spacing="0.2em", blend_mode=BlendMode.HUE):
            back = _unpack_element(_pack_element(worn)[:-1])
            self.assertEqual(back, dataclasses.replace(worn, letter_spacing=""))

    def test_settings_that_are_no_words_read_as_none(self):
        from geometry.binary import _pack_element, _unpack_element
        for worn in self._texts(letter_spacing="0.2em", kerning="0.1em"):
            plain = dataclasses.replace(worn, letter_spacing="", kerning="")
            arr = _pack_element(worn)
            for bad in (None, 5, "0.2em", [], [None] * 12, [1] * 12, {"a": 1}):
                self.assertEqual(_unpack_element(arr[:-1] + [bad]), plain, bad)
            # Each is read by itself: a short array, or one bad word in it.
            self.assertEqual(_unpack_element(arr[:-1] + [arr[-1][:5]]),
                             dataclasses.replace(worn, kerning=""))
            self.assertEqual(_unpack_element(arr[:-1] + [arr[-1][:4] + [7] + arr[-1][5:]]),
                             dataclasses.replace(worn, letter_spacing=""))
            # A longer one, from a later release, gives what this one knows.
            self.assertEqual(_unpack_element(arr[:-1] + [arr[-1] + ["more", "x"]]), worn)

    def test_a_transformed_element_without_a_matrix_is_refused(self):
        from geometry.binary import _pack_element, _unpack_element
        from geometry.element import TransformedElem
        arr = _pack_element(TransformedElem(child=Rect(x=0, y=0, width=1, height=1)))
        for bad in ([None, True], [[1.0, 0.0, 0.0, 1.0, 0.0, 0.0], None]):
            with self.assertRaises(ValueError):
                _unpack_element(arr[:9] + [bad] + arr[10:])


class BinaryCommonExtensionTest(absltest.TestCase):
    """The per-tag trailing extension the ports write (jas_dioxus
    binary.rs, "the per-tag trailing common extension"): every tag carries
    [mode, mask, tool_origin] after its base slots; a path then carries its
    brush pair, a group or layer its blending pair. Read TOLERANTLY: an
    absent, nil or ill-typed slot is the field's default. VERSION stays 2.
    Measured by `codec_field_survival`; the slot layout by
    test_fixtures/expected/binary_wire.json."""

    def _rt(self, *children):
        doc = Document(layers=(Layer(name="L", children=tuple(children)),))
        return binary_to_document(document_to_binary(doc)).layers[0].children

    def _mask(self):
        from geometry.element import Mask
        return Mask(subtree=Rect(x=1, y=2, width=3, height=4),
                    clip=False, invert=True, disabled=True, linked=False,
                    unlink_transform=Transform.translate(9, 9))

    def test_mode_mask_and_tool_origin_round_trip_on_a_path(self):
        from geometry.element import BlendMode
        p = Path(d=(MoveTo(0, 0), LineToCmd(1, 1)), blend_mode=BlendMode.MULTIPLY,
                 mask=self._mask(), tool_origin="blob_brush")
        (back,) = self._rt(p)
        self.assertEqual(back.blend_mode, BlendMode.MULTIPLY)
        self.assertEqual(back.mask, p.mask)
        self.assertEqual(back.tool_origin, "blob_brush")

    def test_mode_and_mask_ride_every_tag(self):
        from geometry.element import (
            BlendMode, CompoundOperation, CompoundShape, GeneratedElem,
            RecordedElem, ReferenceElem)
        m = self._mask()
        kinds = (
            Line(x1=0, y1=0, x2=1, y2=1),
            Rect(x=0, y=0, width=1, height=1),
            Ellipse(cx=0, cy=0, rx=1, ry=2),
            Polyline(points=((0, 0), (1, 1))),
            Polygon(points=((0, 0), (1, 1), (2, 0))),
            Text(x=0, y=0, content="a"),
            TextPath(d=(MoveTo(0, 0), LineToCmd(1, 1)), content="a"),
            Group(children=()),
            CompoundShape(operation=CompoundOperation.UNION, operands=()),
            ReferenceElem(target="m1"),
            RecordedElem(inputs=(), ops=()),
            GeneratedElem(concept_id="spiral", params={}),
        )
        from dataclasses import replace
        kinds = tuple(replace(k, blend_mode=BlendMode.SCREEN, mask=m) for k in kinds)
        back = self._rt(*kinds)
        self.assertEqual([type(b).__name__ for b in back],
                         [type(k).__name__ for k in kinds])
        for k, b in zip(kinds, back):
            self.assertEqual((type(b).__name__, b.blend_mode, b.mask),
                             (type(k).__name__, BlendMode.SCREEN, m))

    def test_a_layer_carries_the_extension_too(self):
        from geometry.element import BlendMode
        doc = Document(layers=(Layer(name="L", blend_mode=BlendMode.HUE,
                                     mask=self._mask(), isolated_blending=True,
                                     knockout_group=True),))
        back = binary_to_document(document_to_binary(doc)).layers[0]
        self.assertEqual((back.blend_mode, back.mask), (BlendMode.HUE, self._mask()))
        self.assertEqual((back.isolated_blending, back.knockout_group), (True, True))

    def test_group_blending_pair_round_trips_independently(self):
        (a, b) = self._rt(Group(children=(), isolated_blending=True),
                          Group(children=(), knockout_group=True))
        self.assertEqual((a.isolated_blending, a.knockout_group), (True, False))
        self.assertEqual((b.isolated_blending, b.knockout_group), (False, True))

    def test_path_brush_pair_round_trips(self):
        p = Path(d=(MoveTo(0, 0), LineToCmd(1, 1)),
                 stroke_brush="basic/calligraphic_5",
                 stroke_brush_overrides='{"angle":30}')
        (back,) = self._rt(p)
        self.assertEqual((back.stroke_brush, back.stroke_brush_overrides),
                         ("basic/calligraphic_5", '{"angle":30}'))

    def test_path_writes_the_fill_rule_slot_the_extension_is_counted_from(self):
        # Rust and Swift carry fill_rule at slot 11, so a path's extension
        # starts at 12; without the slot every later path slot would sit one
        # index early. A default path writes 0 (nonzero) there.
        from geometry.binary import _pack_element
        arr = _pack_element(Path(d=(MoveTo(0, 0), LineToCmd(1, 1))))
        self.assertEqual(arr[11], 0)

    def test_tag_arity_matches_the_shared_wire_fixture(self):
        import json
        from geometry.binary import element_tag_label, packed_element_slot_count
        from geometry.element import (
            CompoundOperation, CompoundShape, GeneratedElem, RecordedElem,
            ReferenceElem)
        here = os.path.dirname(os.path.abspath(__file__))
        with open(os.path.join(here, "..", "..", "test_fixtures", "expected",
                               "binary_wire.json"), encoding="utf-8") as f:
            arity = json.load(f)["tag_arity"]
        elems = (
            Layer(children=()), Group(children=()),
            Line(x1=0, y1=0, x2=1, y2=1), Rect(x=0, y=0, width=1, height=2),
            Ellipse(cx=0, cy=0, rx=1, ry=2),
            Polyline(points=((0, 0), (1, 1))),
            Polygon(points=((0, 0), (1, 1), (2, 0))),
            Path(d=(MoveTo(0, 0), LineToCmd(1, 1))),
            Text(x=1, y=2, content="hi"),
            TextPath(d=(MoveTo(0, 0), LineToCmd(1, 1)), content="hi"),
            CompoundShape(operation=CompoundOperation.UNION, operands=()),
            ReferenceElem(target="m1"), RecordedElem(inputs=(), ops=()),
            GeneratedElem(concept_id="spiral", params={}),
        )
        seen = set()
        for e in elems:
            label = element_tag_label(e)
            self.assertIn(label, arity)
            self.assertEqual(packed_element_slot_count(e), arity[label],
                             f"tag '{label}' packs a different slot count than the fixture")
            seen.add(label)
        self.assertEqual(seen, set(arity), "every tag the fixture declares must be reached")

    def test_a_blob_written_before_the_extension_reads_defaults(self):
        from geometry.binary import _pack_element, _unpack_element
        from geometry.element import BlendMode
        for e, base in ((Path(d=(MoveTo(0, 0), LineToCmd(1, 1))), 12),
                        (Group(children=()), 8),
                        (Rect(x=0, y=0, width=1, height=1), 15)):
            back = _unpack_element(_pack_element(e)[:base])
            self.assertEqual((back.blend_mode, back.mask), (BlendMode.NORMAL, None))
            if isinstance(back, Path):
                self.assertEqual((back.tool_origin, back.stroke_brush,
                                  back.stroke_brush_overrides), (None, None, None))
            if isinstance(back, Group):
                self.assertEqual((back.isolated_blending, back.knockout_group),
                                 (False, False))

    def test_ill_typed_extension_slots_read_as_defaults(self):
        from geometry.binary import _pack_element, _unpack_element
        from geometry.element import BlendMode
        arr = _pack_element(Path(d=(MoveTo(0, 0), LineToCmd(1, 1))))
        arr[12:17] = ["multiply", 5, 3, 7, ["x"]]   # mode mask tool brush overrides
        back = _unpack_element(arr)
        self.assertEqual((back.blend_mode, back.mask, back.tool_origin,
                          back.stroke_brush, back.stroke_brush_overrides),
                         (BlendMode.NORMAL, None, None, None, None))
        # A group's base is 8: mode 8, mask 9, tool_origin 10, then the pair.
        g = _pack_element(Group(children=()))
        self.assertEqual(len(g), 15)   # ... then the two gradient slots (I1b)
        g[8] = True                  # a boolean is not a mode tag (True == 1)
        g[9] = [5, True]             # a mask whose subtree slot is not an element
        g[11:13] = ["yes", 1]        # the blending pair, not booleans
        back = _unpack_element(g)
        self.assertEqual((back.blend_mode, back.mask, back.isolated_blending,
                          back.knockout_group),
                         (BlendMode.NORMAL, None, False, False))

    def test_a_short_mask_array_takes_the_field_defaults(self):
        from geometry.binary import _pack_element, _unpack_element
        p = _pack_element(Path(d=(MoveTo(0, 0), LineToCmd(1, 1))))
        p[13] = [_pack_element(Rect(x=0, y=0, width=1, height=1))]   # subtree only
        m = _unpack_element(p).mask
        self.assertEqual((m.clip, m.invert, m.disabled, m.linked, m.unlink_transform),
                         (True, False, False, True, None))

    def test_blend_tags_follow_the_enum_declaration_order_the_ports_share(self):
        # The table is written by name so the enum cannot renumber files; the
        # two statements must still agree, because every port numbers its tags
        # in this declaration order. A swap of two tags no fixture uses would
        # otherwise round-trip symmetrically and pass everything else.
        from geometry.binary import _BLEND_MODE_TO_INT
        from geometry.element import BlendMode
        self.assertEqual(_BLEND_MODE_TO_INT, {m: i for i, m in enumerate(BlendMode)})


class BinaryGradientSlotTest(absltest.TestCase):
    """I1b, 2026-11-12: the fill and stroke gradients ride the last two slots
    of every tag. Session restore is binary in both apps, so before these
    slots a gradient was lost on every quit and relaunch."""

    @staticmethod
    def _grads():
        from geometry.element import (Gradient, GradientMethod, GradientStop,
                                      GradientType, StrokeSubMode)
        lin = Gradient(type=GradientType.LINEAR, angle=30, aspect_ratio=100,
                       method=GradientMethod.CLASSIC, dither=False,
                       stroke_sub_mode=StrokeSubMode.WITHIN,
                       stops=(GradientStop(color="#ff0000", opacity=100, location=20, midpoint_to_next=40),
                              GradientStop(color="#0000ff", opacity=40, location=80, midpoint_to_next=50)))
        rad = Gradient(type=GradientType.RADIAL, angle=45, aspect_ratio=200,
                       method=GradientMethod.SMOOTH, dither=True,
                       stroke_sub_mode=StrokeSubMode.ACROSS,
                       stops=(GradientStop(color="#00ff00", opacity=100, location=0, midpoint_to_next=50),
                              GradientStop(color="#ff00ff", opacity=0, location=100, midpoint_to_next=50)))
        return lin, rad

    def test_every_carrier_keeps_both_gradients(self):
        import dataclasses
        from geometry.binary import _pack_element, _unpack_element
        lin, rad = self._grads()
        carriers = [
            Rect(x=0, y=0, width=1, height=2),
            Ellipse(cx=0, cy=0, rx=1, ry=2),
            Polyline(points=((0, 0), (1, 1))),
            Polygon(points=((0, 0), (1, 1), (2, 0))),
            Path(d=(MoveTo(0, 0), LineToCmd(1, 1))),
        ]
        for e in carriers:
            e = dataclasses.replace(e, fill_gradient=lin, stroke_gradient=rad)
            back = _unpack_element(_pack_element(e))
            self.assertEqual((back.fill_gradient, back.stroke_gradient), (lin, rad),
                             type(e).__name__)
        line = dataclasses.replace(Line(x1=0, y1=0, x2=1, y2=1), stroke_gradient=rad)
        self.assertEqual(_unpack_element(_pack_element(line)).stroke_gradient, rad)

    def test_a_document_keeps_its_gradients_through_the_session_codec(self):
        import dataclasses
        lin, rad = self._grads()
        r = dataclasses.replace(Rect(x=0, y=0, width=1, height=2),
                                fill_gradient=lin, stroke_gradient=rad)
        doc = Document(layers=(Layer(children=(Group(children=(r,)),)),), selected_layer=0)
        back = binary_to_document(document_to_binary(doc, compress=True))
        kid = back.layers[0].children[0].children[0]
        self.assertEqual((kid.fill_gradient, kid.stroke_gradient), (lin, rad))

    def test_a_blob_written_before_the_slots_reads_no_gradient(self):
        import dataclasses
        from geometry.binary import _pack_element, _unpack_element
        lin, _ = self._grads()
        arr = _pack_element(dataclasses.replace(Rect(x=0, y=0, width=1, height=2), fill_gradient=lin))
        self.assertIsNotNone(arr[-2], "the control: the slot carries the gradient")
        back = _unpack_element(arr[:-2])
        self.assertEqual((back.fill_gradient, back.stroke_gradient, back.width), (None, None, 1))

    def test_ill_typed_gradient_slots_read_as_none(self):
        from geometry.binary import _pack_element, _unpack_element
        for bad in (7, True, "not json", "[1,2]", ["x"], "{"):
            arr = _pack_element(Rect(x=0, y=0, width=1, height=2))
            arr[-2] = bad
            arr[-1] = bad
            back = _unpack_element(arr)
            self.assertEqual((back.fill_gradient, back.stroke_gradient), (None, None), repr(bad))

    def test_no_gradient_writes_nil_slots(self):
        from geometry.binary import _pack_element
        for e in (Rect(x=0, y=0, width=1, height=2), Group(children=()), Layer(children=())):
            self.assertEqual(_pack_element(e)[-2:], [None, None], type(e).__name__)


class BinaryFillRuleTest(absltest.TestCase):
    """A path's slot 11: 0 nonzero, 1 evenodd; absent or unrecognised reads
    nonzero. Mirrors jas_dioxus binary.rs `pack_fill_rule`."""

    def test_evenodd_rides_slot_eleven_and_round_trips(self):
        from geometry.binary import _pack_element
        from geometry.element import FillRule
        p = Path(d=(MoveTo(0, 0), LineToCmd(1, 1)), fill_rule=FillRule.EVENODD)
        self.assertEqual(_pack_element(p)[11], 1)
        doc = Document(layers=(Layer(children=(p,)),))
        (back,) = binary_to_document(document_to_binary(doc)).layers[0].children
        self.assertEqual(back.fill_rule, FillRule.EVENODD)

    def test_absent_or_unrecognised_reads_nonzero(self):
        from geometry.binary import _pack_element, _unpack_element
        from geometry.element import FillRule
        arr = _pack_element(Path(d=(MoveTo(0, 0), LineToCmd(1, 1)),
                                 fill_rule=FillRule.EVENODD))
        self.assertEqual(_unpack_element(arr[:11]).fill_rule, FillRule.NONZERO)
        for junk in (7, "evenodd", True, None):
            arr[11] = junk
            self.assertEqual(_unpack_element(arr).fill_rule, FillRule.NONZERO, repr(junk))


if __name__ == "__main__":
    absltest.main()
