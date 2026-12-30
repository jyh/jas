from absl.testing import absltest

from document.document import Document
from dataclasses import replace

# Text.bounds() uses QFontMetricsF for accurate widths; it requires
# a QGuiApplication. Instantiate one at import time so the svg tests
# don't depend on another test module having done it first.
try:
    from PySide6.QtWidgets import QApplication
    if QApplication.instance() is None:
        _qapp_for_svg_tests = QApplication([])
except ImportError:
    pass

from geometry.element import (
    ArcTo, Circle, ClosePath, RgbColor, CurveTo, Ellipse, Fill, Group, Layer,
    Line, LineCap, LineJoin, LineTo, MoveTo, Path, Polygon, Polyline,
    QuadTo, Rect, SmoothCurveTo, SmoothQuadTo, Stroke, Text, TextPath,
    Transform,
)
from geometry.svg import document_to_svg, svg_to_document
from geometry.tspan import Tspan


# 1 pt = 96/72 px = 4/3 px
_S = 96.0 / 72.0

def _pt(px: float) -> float:
    """Convert px to pt (matching the import conversion)."""
    return px * 72.0 / 96.0


class SvgTest(absltest.TestCase):

    def test_empty_document(self):
        doc = Document(layers=(Layer(),))
        svg = document_to_svg(doc)
        self.assertIn('<?xml version="1.0"', svg)
        self.assertIn('<svg xmlns=', svg)
        self.assertIn('</svg>', svg)

    def test_line_coordinates_converted(self):
        layer = Layer(children=(
            Line(x1=0, y1=0, x2=72, y2=36,
                 stroke=Stroke(color=RgbColor(0, 0, 0))),
        ))
        svg = document_to_svg(Document(layers=(layer,)))
        # 72pt -> 96px, 36pt -> 48px
        self.assertIn('x2="96"', svg)
        self.assertIn('y2="48"', svg)

    def test_rect_with_fill_and_stroke(self):
        layer = Layer(children=(
            Rect(x=0, y=0, width=72, height=72,
                 fill=Fill(color=RgbColor(1, 0, 0)),
                 stroke=Stroke(color=RgbColor(0, 0, 0))),
        ))
        svg = document_to_svg(Document(layers=(layer,)))
        self.assertIn('<rect', svg)
        self.assertIn('fill="rgb(255,0,0)"', svg)
        self.assertIn('stroke="rgb(0,0,0)"', svg)
        self.assertIn('width="96"', svg)

    def test_rect_rounded(self):
        layer = Layer(children=(
            Rect(x=0, y=0, width=72, height=72, rx=6, ry=6),
        ))
        svg = document_to_svg(Document(layers=(layer,)))
        self.assertIn('rx="8"', svg)
        self.assertIn('ry="8"', svg)

    def test_circle(self):
        layer = Layer(children=(
            Circle(cx=36, cy=36, r=18, fill=Fill(color=RgbColor(0, 0, 1))),
        ))
        svg = document_to_svg(Document(layers=(layer,)))
        self.assertIn('cx="48"', svg)
        self.assertIn('r="24"', svg)
        self.assertIn('fill="rgb(0,0,255)"', svg)

    def test_ellipse(self):
        layer = Layer(children=(
            Ellipse(cx=36, cy=36, rx=24, ry=12),
        ))
        svg = document_to_svg(Document(layers=(layer,)))
        self.assertIn('<ellipse', svg)
        self.assertIn('rx="32"', svg)
        self.assertIn('ry="16"', svg)

    def test_polygon(self):
        layer = Layer(children=(
            Polygon(points=((0, 0), (72, 0), (36, 72)),
                    stroke=Stroke(color=RgbColor(0, 0, 0))),
        ))
        svg = document_to_svg(Document(layers=(layer,)))
        self.assertIn('<polygon', svg)
        self.assertIn('0,0 96,0 48,96', svg)

    def test_polyline(self):
        layer = Layer(children=(
            Polyline(points=((0, 0), (36, 72)),
                     stroke=Stroke(color=RgbColor(0, 0, 0))),
        ))
        svg = document_to_svg(Document(layers=(layer,)))
        self.assertIn('<polyline', svg)
        self.assertIn('0,0 48,96', svg)

    def test_path(self):
        layer = Layer(children=(
            Path(d=(MoveTo(0, 0), LineTo(72, 72), ClosePath()),
                 stroke=Stroke(color=RgbColor(0, 0, 0))),
        ))
        svg = document_to_svg(Document(layers=(layer,)))
        self.assertIn('<path', svg)
        self.assertIn('M0,0', svg)
        self.assertIn('L96,96', svg)
        self.assertIn('Z', svg)

    def test_path_curve_commands(self):
        layer = Layer(children=(
            Path(d=(
                MoveTo(0, 0),
                CurveTo(0, 36, 36, 72, 72, 72),
                SmoothCurveTo(108, 72, 144, 0),
                QuadTo(36, 36, 72, 0),
                SmoothQuadTo(144, 0),
                ArcTo(36, 36, 0, True, False, 72, 72),
            ), stroke=Stroke(color=RgbColor(0, 0, 0))),
        ))
        svg = document_to_svg(Document(layers=(layer,)))
        self.assertIn('C0,48 48,96 96,96', svg)
        self.assertIn('S144,96 192,0', svg)
        self.assertIn('Q48,48 96,0', svg)
        self.assertIn('T192,0', svg)
        self.assertIn('A48,48 0 1,0 96,96', svg)

    def test_text(self):
        layer = Layer(children=(
            Text(x=10, y=20, content="Hello", font_family="Arial",
                 font_size=12, fill=Fill(color=RgbColor(0, 0, 0))),
        ))
        svg = document_to_svg(Document(layers=(layer,)))
        self.assertIn('<text', svg)
        self.assertIn('font-family="Arial"', svg)
        self.assertIn('>Hello</text>', svg)

    def test_text_y_round_trip_preserves_top(self):
        # Internally `text.y` is the top of the layout box. Round-tripping
        # through SVG (where `y` is the baseline) must put us back at the
        # same top-of-box position.
        layer = Layer(children=(
            Text(x=10, y=20, content="Hi", font_family="Arial",
                 font_size=16, fill=Fill(color=RgbColor(0, 0, 0))),
        ))
        svg = document_to_svg(Document(layers=(layer,)))
        from geometry.svg import svg_to_document
        doc2 = svg_to_document(svg)
        t2 = doc2.layers[0].children[0]
        self.assertAlmostEqual(t2.y, 20.0, places=3)
        self.assertAlmostEqual(t2.x, 10.0, places=3)

    def test_flat_text_has_no_tspan_wrapper(self):
        """A Text with a single no-override tspan round-trips as flat
        SVG — no <tspan> wrapper, no xml:space="preserve"."""
        layer = Layer(children=(Text(x=0, y=0, content="Hello"),))
        svg = document_to_svg(Document(layers=(layer,)))
        self.assertNotIn("<tspan", svg)
        self.assertNotIn("xml:space", svg)
        self.assertIn(">Hello</text>", svg)

    def test_multi_tspan_text_emits_tspan_children(self):
        """Two tspans with distinct overrides round-trip as <tspan>
        children + xml:space="preserve" on the parent <text>."""
        t = Text(x=0, y=0, content="Hello world")
        t = replace(t, tspans=(
            Tspan(id=0, content="Hello "),
            Tspan(id=1, content="world", font_weight="bold"),
        ))
        svg = document_to_svg(Document(layers=(Layer(children=(t,)),)))
        self.assertIn('xml:space="preserve"', svg)
        self.assertIn("<tspan>Hello </tspan>", svg)
        self.assertIn('<tspan font-weight="bold">world</tspan>', svg)

    def test_tspan_round_trip_preserves_overrides(self):
        """Round-trip a two-tspan text: content, override attributes,
        and tspan count survive."""
        t = Text(x=0, y=0, content="AB")
        t = replace(t, tspans=(
            Tspan(id=0, content="A"),
            Tspan(id=1, content="B", font_family="Courier",
                  font_weight="bold",
                  text_decoration=("line-through", "underline")),
        ))
        doc = Document(layers=(Layer(children=(t,)),))
        doc2 = svg_to_document(document_to_svg(doc))
        t2 = doc2.layers[0].children[0]
        self.assertEqual(len(t2.tspans), 2)
        self.assertEqual(t2.tspans[0].content, "A")
        self.assertTrue(t2.tspans[0].has_no_overrides())
        self.assertEqual(t2.tspans[1].content, "B")
        self.assertEqual(t2.tspans[1].font_family, "Courier")
        self.assertEqual(t2.tspans[1].font_weight, "bold")
        self.assertEqual(t2.tspans[1].text_decoration,
                         ("line-through", "underline"))

    def test_text_path_tspan_round_trip(self):
        tp = TextPath(d=(MoveTo(0, 0), LineTo(100, 0)), content="foo bar")
        tp = replace(tp, tspans=(
            Tspan(id=0, content="foo "),
            Tspan(id=1, content="bar", font_style="italic"),
        ))
        doc = Document(layers=(Layer(children=(tp,)),))
        svg = document_to_svg(doc)
        self.assertIn("<tspan>foo </tspan>", svg)
        self.assertIn('<tspan font-style="italic">bar</tspan>', svg)
        doc2 = svg_to_document(svg)
        tp2 = doc2.layers[0].children[0]
        self.assertEqual(len(tp2.tspans), 2)
        self.assertEqual(tp2.tspans[1].font_style, "italic")

    def test_text_escaping(self):
        layer = Layer(children=(
            Text(x=0, y=0, content="<b>&amp;</b>"),
        ))
        svg = document_to_svg(Document(layers=(layer,)))
        self.assertIn('&lt;b&gt;&amp;amp;&lt;/b&gt;', svg)

    def test_no_fill(self):
        layer = Layer(children=(
            Rect(x=0, y=0, width=72, height=72,
                 stroke=Stroke(color=RgbColor(0, 0, 0))),
        ))
        svg = document_to_svg(Document(layers=(layer,)))
        self.assertIn('fill="none"', svg)

    def test_no_stroke(self):
        layer = Layer(children=(
            Rect(x=0, y=0, width=72, height=72,
                 fill=Fill(color=RgbColor(1, 1, 1))),
        ))
        svg = document_to_svg(Document(layers=(layer,)))
        self.assertIn('stroke="none"', svg)

    def test_opacity(self):
        layer = Layer(children=(
            Rect(x=0, y=0, width=72, height=72, opacity=0.5),
        ))
        svg = document_to_svg(Document(layers=(layer,)))
        self.assertIn('opacity="0.5"', svg)

    def test_full_opacity_omitted(self):
        layer = Layer(children=(
            Rect(x=0, y=0, width=72, height=72, opacity=1.0),
        ))
        svg = document_to_svg(Document(layers=(layer,)))
        self.assertNotIn('opacity=', svg)

    def test_transform(self):
        layer = Layer(children=(
            Rect(x=0, y=0, width=72, height=72,
                 transform=Transform.translate(36, 18)),
        ))
        svg = document_to_svg(Document(layers=(layer,)))
        # translate(36pt, 18pt) -> matrix with e=48, f=24
        self.assertIn('transform="matrix(1.0,0.0,0.0,1.0,48,24)"', svg)

    def test_stroke_linecap_linejoin(self):
        layer = Layer(children=(
            Line(x1=0, y1=0, x2=72, y2=72,
                 stroke=Stroke(color=RgbColor(0, 0, 0),
                               linecap=LineCap.ROUND,
                               linejoin=LineJoin.BEVEL)),
        ))
        svg = document_to_svg(Document(layers=(layer,)))
        self.assertIn('stroke-linecap="round"', svg)
        self.assertIn('stroke-linejoin="bevel"', svg)

    def test_color_alpha(self):
        layer = Layer(children=(
            Rect(x=0, y=0, width=72, height=72,
                 fill=Fill(color=RgbColor(1, 0, 0, 0.5))),
        ))
        svg = document_to_svg(Document(layers=(layer,)))
        self.assertIn('rgba(255,0,0,0.5)', svg)

    def test_group(self):
        layer = Layer(children=(
            Group(children=(
                Rect(x=0, y=0, width=72, height=72),
                Circle(cx=36, cy=36, r=18),
            )),
        ))
        svg = document_to_svg(Document(layers=(layer,)))
        self.assertIn('<g>', svg)  # inner group
        self.assertEqual(svg.count('</g>'), 2)  # group + layer

    def test_layer_name(self):
        layer = Layer(name="Background", children=(
            Rect(x=0, y=0, width=72, height=72),
        ))
        svg = document_to_svg(Document(layers=(layer,)))
        self.assertIn('inkscape:label="Background"', svg)

    def test_viewbox(self):
        layer = Layer(children=(
            Rect(x=10, y=20, width=72, height=36),
        ))
        svg = document_to_svg(Document(layers=(layer,)))
        # bounds: (10,20,72,36) in pt -> (13.3333,26.6667,96,48) in px
        self.assertIn('viewBox="13.3333 26.6667 96 48"', svg)

    def test_multiple_layers(self):
        layer1 = Layer(name="L1", children=(
            Line(x1=0, y1=0, x2=72, y2=72,
                 stroke=Stroke(color=RgbColor(0, 0, 0))),
        ))
        layer2 = Layer(name="L2", children=(
            Circle(cx=36, cy=36, r=18),
        ))
        svg = document_to_svg(Document(layers=(layer1, layer2)))
        self.assertIn('inkscape:label="L1"', svg)
        self.assertIn('inkscape:label="L2"', svg)


class SvgImportTest(absltest.TestCase):

    def _roundtrip(self, doc):
        """Export to SVG, re-import, compare."""
        svg = document_to_svg(doc)
        return svg_to_document(svg)

    def test_roundtrip_empty(self):
        doc = Document(layers=(Layer(),))
        doc2 = self._roundtrip(doc)
        self.assertEqual(len(doc2.layers), 1)

    def test_roundtrip_line(self):
        layer = Layer(children=(
            Line(x1=0, y1=0, x2=72, y2=36,
                 stroke=Stroke(color=RgbColor(0, 0, 0))),
        ))
        doc2 = self._roundtrip(Document(layers=(layer,)))
        elem = doc2.layers[0].children[0]
        self.assertIsInstance(elem, Line)
        self.assertAlmostEqual(elem.x2, 72, places=2)
        self.assertAlmostEqual(elem.y2, 36, places=2)

    def test_roundtrip_rect(self):
        layer = Layer(children=(
            Rect(x=10, y=20, width=72, height=36,
                 fill=Fill(color=RgbColor(1, 0, 0)),
                 stroke=Stroke(color=RgbColor(0, 0, 0))),
        ))
        doc2 = self._roundtrip(Document(layers=(layer,)))
        elem = doc2.layers[0].children[0]
        self.assertIsInstance(elem, Rect)
        self.assertAlmostEqual(elem.width, 72, places=2)
        self.assertAlmostEqual(elem.height, 36, places=2)
        self.assertIsNotNone(elem.fill)
        self.assertAlmostEqual(elem.fill.color.r, 1.0, places=1)

    def test_roundtrip_round_ellipse_through_the_circle_tag(self):
        # ONE ROUND KIND (2026-07-30): a round Ellipse writes as <circle>,
        # and <circle> reads back as a round Ellipse.
        layer = Layer(children=(
            Ellipse(cx=36, cy=36, rx=18, ry=18,
                    fill=Fill(color=RgbColor(0, 0, 1))),
        ))
        doc = Document(layers=(layer,))
        self.assertIn("<circle ", document_to_svg(doc))
        doc2 = self._roundtrip(doc)
        elem = doc2.layers[0].children[0]
        self.assertIsInstance(elem, Ellipse)
        self.assertAlmostEqual(elem.rx, 18, places=2)
        self.assertAlmostEqual(elem.ry, 18, places=2)

    def test_roundtrip_ellipse(self):
        layer = Layer(children=(
            Ellipse(cx=36, cy=36, rx=24, ry=12),
        ))
        doc2 = self._roundtrip(Document(layers=(layer,)))
        elem = doc2.layers[0].children[0]
        self.assertIsInstance(elem, Ellipse)
        self.assertAlmostEqual(elem.rx, 24, places=2)
        self.assertAlmostEqual(elem.ry, 12, places=2)

    def test_roundtrip_polygon(self):
        layer = Layer(children=(
            Polygon(points=((0, 0), (72, 0), (36, 72)),
                    stroke=Stroke(color=RgbColor(0, 0, 0))),
        ))
        doc2 = self._roundtrip(Document(layers=(layer,)))
        elem = doc2.layers[0].children[0]
        self.assertIsInstance(elem, Polygon)
        self.assertEqual(len(elem.points), 3)
        self.assertAlmostEqual(elem.points[1][0], 72, places=2)

    def test_roundtrip_path(self):
        layer = Layer(children=(
            Path(d=(MoveTo(0, 0), LineTo(72, 72), ClosePath()),
                 stroke=Stroke(color=RgbColor(0, 0, 0))),
        ))
        doc2 = self._roundtrip(Document(layers=(layer,)))
        elem = doc2.layers[0].children[0]
        self.assertIsInstance(elem, Path)
        self.assertEqual(len(elem.d), 3)
        self.assertIsInstance(elem.d[0], MoveTo)
        self.assertIsInstance(elem.d[1], LineTo)
        self.assertAlmostEqual(elem.d[1].x, 72, places=2)

    def test_roundtrip_path_curves(self):
        layer = Layer(children=(
            Path(d=(
                MoveTo(0, 0),
                CurveTo(0, 36, 36, 72, 72, 72),
                SmoothCurveTo(108, 72, 144, 0),
                QuadTo(36, 36, 72, 0),
                SmoothQuadTo(144, 0),
                ArcTo(36, 36, 0, True, False, 72, 72),
            ), stroke=Stroke(color=RgbColor(0, 0, 0))),
        ))
        doc2 = self._roundtrip(Document(layers=(layer,)))
        elem = doc2.layers[0].children[0]
        self.assertIsInstance(elem, Path)
        # The curves that carry on, and the arc, come back as plain curves.
        kinds = [type(c) for c in elem.d]
        self.assertEqual(kinds[:5], [MoveTo, CurveTo, CurveTo, QuadTo, QuadTo])
        self.assertEqual(set(kinds[5:]), {CurveTo})
        self.assertEqual((elem.d[-1].x, elem.d[-1].y), (72, 72))

    def test_roundtrip_text(self):
        layer = Layer(children=(
            Text(x=10, y=20, content="Hello", font_family="Arial",
                 font_size=12, fill=Fill(color=RgbColor(0, 0, 0))),
        ))
        doc2 = self._roundtrip(Document(layers=(layer,)))
        elem = doc2.layers[0].children[0]
        self.assertIsInstance(elem, Text)
        self.assertEqual(elem.content, "Hello")
        self.assertEqual(elem.font_family, "Arial")

    def test_roundtrip_opacity(self):
        layer = Layer(children=(
            Rect(x=0, y=0, width=72, height=72, opacity=0.5),
        ))
        doc2 = self._roundtrip(Document(layers=(layer,)))
        elem = doc2.layers[0].children[0]
        self.assertAlmostEqual(elem.opacity, 0.5, places=2)

    def test_roundtrip_transform(self):
        layer = Layer(children=(
            Rect(x=0, y=0, width=72, height=72,
                 transform=Transform.translate(36, 18)),
        ))
        doc2 = self._roundtrip(Document(layers=(layer,)))
        elem = doc2.layers[0].children[0]
        self.assertIsNotNone(elem.transform)
        self.assertAlmostEqual(elem.transform.e, 36, places=2)
        self.assertAlmostEqual(elem.transform.f, 18, places=2)

    def test_roundtrip_layer_name(self):
        doc = Document(layers=(
            Layer(name="Background", children=(
                Rect(x=0, y=0, width=72, height=72),
            )),
        ))
        doc2 = self._roundtrip(doc)
        self.assertEqual(doc2.layers[0].name, "Background")

    def test_roundtrip_multiple_layers(self):
        doc = Document(layers=(
            Layer(name="L1", children=(
                Line(x1=0, y1=0, x2=72, y2=72,
                     stroke=Stroke(color=RgbColor(0, 0, 0))),
            )),
            Layer(name="L2", children=(
                Circle(cx=36, cy=36, r=18),
            )),
        ))
        doc2 = self._roundtrip(doc)
        self.assertEqual(len(doc2.layers), 2)
        self.assertEqual(doc2.layers[0].name, "L1")
        self.assertEqual(doc2.layers[1].name, "L2")

    def test_roundtrip_element_id(self):
        """A Rect with a set id survives document -> SVG -> document,
        mirroring the name round-trip. The standard SVG ``id`` attribute
        carries the value."""
        doc = Document(layers=(
            Layer(children=(
                Rect(x=0, y=0, width=72, height=72, id="rect-42"),
            )),
        ))
        svg = document_to_svg(doc)
        self.assertIn(' id="rect-42"', svg)
        doc2 = svg_to_document(svg)
        elem = doc2.layers[0].children[0]
        self.assertIsInstance(elem, Rect)
        self.assertEqual(elem.id, "rect-42")

    def test_roundtrip_text_family_id(self):
        """The text family (Text/TextPath) hand-inlines its SVG attributes,
        so its id needs the same round-trip guard as the shapes — this is
        the element kind whose id the reference writer once dropped."""
        doc = Document(layers=(
            Layer(children=(
                Text(x=10, y=20, content="Hi", id="text-7"),
                TextPath(d=(MoveTo(0, 0), LineTo(50, 0)),
                         content="Hi", id="textpath-7"),
            )),
        ))
        doc2 = self._roundtrip(doc)
        self.assertEqual(doc2.layers[0].children[0].id, "text-7")
        self.assertEqual(doc2.layers[0].children[1].id, "textpath-7")

    def test_roundtrip_layer_id(self):
        """A Layer's id survives the round-trip via the <g> id attribute."""
        doc = Document(layers=(
            Layer(name="Background", id="layer-1", children=(
                Rect(x=0, y=0, width=72, height=72),
            )),
        ))
        doc2 = self._roundtrip(doc)
        self.assertEqual(doc2.layers[0].id, "layer-1")

    def test_idless_output_byte_identical(self):
        """An element with no id must serialize byte-for-byte the same as
        before the id feature — guards the existing fixtures / cross-
        language comparison."""
        doc = Document(layers=(
            Layer(name="L", children=(
                Rect(x=0, y=0, width=72, height=72,
                     fill=Fill(color=RgbColor(1, 0, 0)),
                     stroke=Stroke(color=RgbColor(0, 0, 0))),
                Circle(cx=36, cy=36, r=18),
                Line(x1=0, y1=0, x2=72, y2=72,
                     stroke=Stroke(color=RgbColor(0, 0, 0))),
            )),
        ))
        svg = document_to_svg(doc)
        # No id-less element may emit an id attribute.
        self.assertNotIn(' id="', svg)

    def test_element_id_escaped(self):
        """An id with XML-special characters is escaped on write and
        recovered on read. Mirrors the name attribute's escaping (the
        shared ``escape`` helper handles & < >)."""
        doc = Document(layers=(
            Layer(children=(
                Rect(x=0, y=0, width=72, height=72, id='a&b<c>d'),
            )),
        ))
        svg = document_to_svg(doc)
        self.assertNotIn('a&b<c>d', svg)
        self.assertIn('id="a&amp;b&lt;c&gt;d"', svg)
        doc2 = svg_to_document(svg)
        self.assertEqual(doc2.layers[0].children[0].id, 'a&b<c>d')

    def test_roundtrip_color_alpha(self):
        layer = Layer(children=(
            Rect(x=0, y=0, width=72, height=72,
                 fill=Fill(color=RgbColor(1, 0, 0, 0.5))),
        ))
        doc2 = self._roundtrip(Document(layers=(layer,)))
        elem = doc2.layers[0].children[0]
        # After roundtrip + normalization, alpha moves to fill.opacity
        self.assertAlmostEqual(elem.fill.color.a, 1.0, places=2)
        self.assertAlmostEqual(elem.fill.opacity, 0.5, places=1)

    def test_roundtrip_group(self):
        layer = Layer(children=(
            Group(children=(
                Rect(x=0, y=0, width=72, height=72),
                Circle(cx=36, cy=36, r=18),
            )),
        ))
        doc2 = self._roundtrip(Document(layers=(layer,)))
        elem = doc2.layers[0].children[0]
        self.assertIsInstance(elem, Group)
        self.assertEqual(len(elem.children), 2)

    def test_roundtrip_live_reference_and_compound(self):
        """Phase 2 SVG codec (REFERENCE_GRAPH.md): a reference emits/parses
        as <use href="#id"> and a compound emits/parses as
        <g data-jas-live="compound_shape" data-jas-operation=...> — both
        round-trip (the compound previously demoted to a plain Group and
        lost its operation). Mirrors the Rust
        ``live_reference_and_compound_round_trip_through_svg`` test."""
        from geometry.element import (
            CompoundOperation, CompoundShape, ReferenceElem,
        )

        def rect_at(x):
            return Rect(x=x, y=0, width=10, height=10,
                        fill=Fill(color=RgbColor(0, 0, 0)))

        target = Rect(x=0, y=0, width=10, height=10,
                      fill=Fill(color=RgbColor(0, 0, 0)), id="r1")
        reference = ReferenceElem(target="r1", id="ref1")
        compound = CompoundShape(
            operation=CompoundOperation.SUBTRACT_FRONT,
            operands=(rect_at(0), rect_at(5)))
        doc = Document(layers=(
            Layer(children=(target, reference, compound)),
        ))
        svg = document_to_svg(doc)
        self.assertIn('<use href="#r1"', svg)
        self.assertIn('data-jas-operation="subtract_front"', svg)

        doc2 = svg_to_document(svg)
        kids = doc2.layers[0].children
        ref = kids[1]
        self.assertIsInstance(ref, ReferenceElem)
        self.assertEqual(ref.target, "r1")
        self.assertEqual(ref.id, "ref1")
        cs = kids[2]
        self.assertIsInstance(cs, CompoundShape)
        self.assertEqual(cs.operation, CompoundOperation.SUBTRACT_FRONT)
        self.assertEqual(len(cs.operands), 2)

    def test_compound_wrapper_paint_round_trips(self):
        """BOOLEAN.md: a compound shape carries paint of its own on the
        wrapper. The codec used to write no paint on the wrapper's <g> and
        read it back as no fill and no stroke, so a saved compound reopened
        unpainted. The operands are unpainted, so the wrapper's paint cannot
        come from them; 1.5 pt is 2 px exactly. Mirrors the Rust
        ``compound_wrapper_paint_round_trips_through_svg`` test."""
        from geometry.element import CompoundOperation, CompoundShape, Stroke

        def round_trip(fill, stroke):
            operands = tuple(Rect(x=x, y=0, width=10, height=10, fill=None)
                             for x in (0, 5))
            cs = CompoundShape(operation=CompoundOperation.UNION,
                               operands=operands, fill=fill, stroke=stroke)
            doc = Document(layers=(Layer(children=(cs,)),))
            back = svg_to_document(document_to_svg(doc)).layers[0].children[0]
            self.assertIsInstance(back, CompoundShape)
            return back.fill, back.stroke

        blue, red = RgbColor(0, 0, 1), RgbColor(1, 0, 0)
        fill, stroke = round_trip(Fill(color=blue), Stroke(color=red, width=1.5))
        self.assertIsNotNone(fill, "wrapper fill round-trips")
        self.assertEqual(fill.color, blue)
        self.assertIsNotNone(stroke, "wrapper stroke round-trips")
        self.assertEqual((stroke.color, stroke.width), (red, 1.5))
        # The control: an unpainted wrapper stays unpainted.
        self.assertEqual(round_trip(None, None), (None, None))

    def test_import_relative_path_commands(self):
        """Relative (lowercase) path commands are converted to absolute."""
        # m 10,20 l 30,0 l 0,40 z => absolute M 10,20 L 40,20 L 40,60 Z
        svg = ('<svg xmlns="http://www.w3.org/2000/svg">'
               '<g><path d="m 10,20 l 30,0 l 0,40 z" '
               'stroke="rgb(0,0,0)" stroke-width="1"/></g></svg>')
        doc = svg_to_document(svg)
        elem = doc.layers[0].children[0]
        self.assertIsInstance(elem, Path)
        self.assertEqual(len(elem.d), 4)
        self.assertIsInstance(elem.d[0], MoveTo)
        self.assertAlmostEqual(elem.d[0].x, _pt(10), places=2)
        self.assertAlmostEqual(elem.d[0].y, _pt(20), places=2)
        self.assertIsInstance(elem.d[1], LineTo)
        self.assertAlmostEqual(elem.d[1].x, _pt(40), places=2)
        self.assertAlmostEqual(elem.d[1].y, _pt(20), places=2)
        self.assertIsInstance(elem.d[2], LineTo)
        self.assertAlmostEqual(elem.d[2].x, _pt(40), places=2)
        self.assertAlmostEqual(elem.d[2].y, _pt(60), places=2)
        self.assertIsInstance(elem.d[3], ClosePath)

    def test_import_relative_curve(self):
        """Relative cubic Bezier curve (c command)."""
        svg = ('<svg xmlns="http://www.w3.org/2000/svg">'
               '<g><path d="M 0,0 c 10,20 30,40 50,60" '
               'stroke="rgb(0,0,0)" stroke-width="1"/></g></svg>')
        doc = svg_to_document(svg)
        elem = doc.layers[0].children[0]
        self.assertIsInstance(elem.d[1], CurveTo)
        self.assertAlmostEqual(elem.d[1].x1, _pt(10), places=2)
        self.assertAlmostEqual(elem.d[1].y1, _pt(20), places=2)
        self.assertAlmostEqual(elem.d[1].x, _pt(50), places=2)
        self.assertAlmostEqual(elem.d[1].y, _pt(60), places=2)

    def test_import_h_v_commands(self):
        """H/h/V/v horizontal and vertical lineto commands."""
        svg = ('<svg xmlns="http://www.w3.org/2000/svg">'
               '<g><path d="M 10,10 H 50 V 80 h -20 v -30" '
               'stroke="rgb(0,0,0)" stroke-width="1"/></g></svg>')
        doc = svg_to_document(svg)
        elem = doc.layers[0].children[0]
        self.assertEqual(len(elem.d), 5)
        # H 50 => LineTo(50, 10)
        self.assertAlmostEqual(elem.d[1].x, _pt(50), places=2)
        self.assertAlmostEqual(elem.d[1].y, _pt(10), places=2)
        # V 80 => LineTo(50, 80)
        self.assertAlmostEqual(elem.d[2].x, _pt(50), places=2)
        self.assertAlmostEqual(elem.d[2].y, _pt(80), places=2)
        # h -20 => LineTo(30, 80)
        self.assertAlmostEqual(elem.d[3].x, _pt(30), places=2)
        self.assertAlmostEqual(elem.d[3].y, _pt(80), places=2)
        # v -30 => LineTo(30, 50)
        self.assertAlmostEqual(elem.d[4].x, _pt(30), places=2)
        self.assertAlmostEqual(elem.d[4].y, _pt(50), places=2)

    def test_import_hex_color_6(self):
        """Import #RRGGBB hex color."""
        svg = ('<svg xmlns="http://www.w3.org/2000/svg">'
               '<g><rect x="0" y="0" width="96" height="96" fill="#ff8000"/></g></svg>')
        doc = svg_to_document(svg)
        elem = doc.layers[0].children[0]
        self.assertIsInstance(elem, Rect)
        self.assertIsNotNone(elem.fill)
        self.assertAlmostEqual(elem.fill.color.r, 1.0, places=2)
        self.assertAlmostEqual(elem.fill.color.g, 128 / 255.0, places=2)
        self.assertAlmostEqual(elem.fill.color.b, 0.0, places=2)

    def test_import_hex_color_3(self):
        """Import #RGB shorthand hex color."""
        svg = ('<svg xmlns="http://www.w3.org/2000/svg">'
               '<g><rect x="0" y="0" width="96" height="96" fill="#f00"/></g></svg>')
        doc = svg_to_document(svg)
        elem = doc.layers[0].children[0]
        self.assertIsNotNone(elem.fill)
        self.assertAlmostEqual(elem.fill.color.r, 1.0, places=2)
        self.assertAlmostEqual(elem.fill.color.g, 0.0, places=2)
        self.assertAlmostEqual(elem.fill.color.b, 0.0, places=2)

    def test_import_hex_stroke(self):
        """Import hex color on stroke attribute."""
        svg = ('<svg xmlns="http://www.w3.org/2000/svg">'
               '<g><line x1="0" y1="0" x2="96" y2="96" stroke="#0000ff" stroke-width="2"/></g></svg>')
        doc = svg_to_document(svg)
        elem = doc.layers[0].children[0]
        self.assertIsNotNone(elem.stroke)
        self.assertAlmostEqual(elem.stroke.color.b, 1.0, places=2)

    def test_roundtrip_stroke_linecap_linejoin(self):
        layer = Layer(children=(
            Line(x1=0, y1=0, x2=72, y2=72,
                 stroke=Stroke(color=RgbColor(0, 0, 0),
                               linecap=LineCap.ROUND,
                               linejoin=LineJoin.BEVEL)),
        ))
        doc2 = self._roundtrip(Document(layers=(layer,)))
        elem = doc2.layers[0].children[0]
        self.assertEqual(elem.stroke.linecap, LineCap.ROUND)
        self.assertEqual(elem.stroke.linejoin, LineJoin.BEVEL)


    def test_roundtrip_arc_large_sweep(self):
        """Arc with large_arc=True, sweep=True."""
        layer = Layer(children=(
            Path(d=(
                MoveTo(0, 0),
                ArcTo(rx=36, ry=36, x_rotation=0, large_arc=True, sweep=True, x=72, y=0),
            ), stroke=Stroke(color=RgbColor(0, 0, 0))),
        ))
        doc2 = self._roundtrip(Document(layers=(layer,)))
        elem = doc2.layers[0].children[0]
        # A half circle over the line between its ends, in two curves.
        self.assertEqual([type(c) for c in elem.d], [MoveTo, CurveTo, CurveTo])
        self.assertAlmostEqual(elem.d[1].x, 36, places=3)
        self.assertAlmostEqual(elem.d[1].y, -36, places=3)
        self.assertAlmostEqual(elem.d[2].x, 72, places=3)

    def test_roundtrip_arc_small_nosweep(self):
        """Arc with large_arc=False, sweep=False."""
        layer = Layer(children=(
            Path(d=(
                MoveTo(0, 0),
                ArcTo(rx=36, ry=18, x_rotation=30, large_arc=False, sweep=False, x=72, y=36),
            ), stroke=Stroke(color=RgbColor(0, 0, 0))),
        ))
        doc2 = self._roundtrip(Document(layers=(layer,)))
        elem = doc2.layers[0].children[0]
        # Its ends are too far apart for its size, so it is half a turn, under
        # the line between them.
        self.assertEqual([type(c) for c in elem.d], [MoveTo, CurveTo, CurveTo])
        self.assertGreater(elem.d[1].y, 18)
        self.assertEqual((elem.d[2].x, elem.d[2].y), (72, 36))

    def test_import_named_color(self):
        """Named SVG colors like 'red', 'steelblue'."""
        svg = ('<svg xmlns="http://www.w3.org/2000/svg">'
               '<g><rect x="0" y="0" width="96" height="96" fill="red"/></g></svg>')
        doc = svg_to_document(svg)
        elem = doc.layers[0].children[0]
        self.assertAlmostEqual(elem.fill.color.r, 1.0, places=2)
        self.assertAlmostEqual(elem.fill.color.g, 0.0, places=2)

    def test_import_named_color_steelblue(self):
        svg = ('<svg xmlns="http://www.w3.org/2000/svg">'
               '<g><rect x="0" y="0" width="96" height="96" fill="steelblue"/></g></svg>')
        doc = svg_to_document(svg)
        elem = doc.layers[0].children[0]
        self.assertAlmostEqual(elem.fill.color.r, 70 / 255, places=2)
        self.assertAlmostEqual(elem.fill.color.g, 130 / 255, places=2)
        self.assertAlmostEqual(elem.fill.color.b, 180 / 255, places=2)

    # ── Tspan rotate roundtrip (multi-value handling) ───────────────

    def _svg_with_tspan(self, markup: str) -> str:
        return ('<?xml version="1.0" encoding="UTF-8"?>'
                '<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100">'
                f'<text x="0" y="20" font-size="12">{markup}</text>'
                '</svg>')

    def test_svg_single_value_tspan_rotate_roundtrip(self):
        svg = self._svg_with_tspan('<tspan rotate="30">abc</tspan>')
        doc = svg_to_document(svg)
        elem = doc.layers[0].children[0]
        self.assertEqual(len(elem.tspans), 1)
        self.assertEqual(elem.tspans[0].content, "abc")
        self.assertEqual(elem.tspans[0].rotate, 30.0)

    def test_svg_multi_value_tspan_rotate_splits_per_glyph(self):
        svg = self._svg_with_tspan('<tspan rotate="45 90 0">abc</tspan>')
        doc = svg_to_document(svg)
        elem = doc.layers[0].children[0]
        self.assertEqual(len(elem.tspans), 3)
        self.assertEqual(elem.tspans[0].content, "a")
        self.assertEqual(elem.tspans[0].rotate, 45.0)
        self.assertEqual(elem.tspans[1].content, "b")
        self.assertEqual(elem.tspans[1].rotate, 90.0)
        self.assertEqual(elem.tspans[2].content, "c")
        self.assertEqual(elem.tspans[2].rotate, 0.0)
        self.assertEqual(elem.tspans[0].id, 0)
        self.assertEqual(elem.tspans[1].id, 1)
        self.assertEqual(elem.tspans[2].id, 2)

    def test_svg_multi_value_tspan_rotate_reuses_last_angle(self):
        svg = self._svg_with_tspan('<tspan rotate="45 90">abcd</tspan>')
        doc = svg_to_document(svg)
        elem = doc.layers[0].children[0]
        self.assertEqual(len(elem.tspans), 4)
        self.assertEqual(elem.tspans[0].rotate, 45.0)
        self.assertEqual(elem.tspans[1].rotate, 90.0)
        self.assertEqual(elem.tspans[2].rotate, 90.0)
        self.assertEqual(elem.tspans[3].rotate, 90.0)

    def test_svg_per_glyph_tspan_rotate_full_roundtrip(self):
        from geometry.element import Layer, Text
        from geometry.tspan import Tspan
        t = Text(
            x=10, y=20, content="abc",
            tspans=(
                Tspan(id=0, content="a", rotate=45.0),
                Tspan(id=1, content="b", rotate=90.0),
                Tspan(id=2, content="c", rotate=0.0),
            ))
        layer = Layer(children=(t,))
        doc = Document(layers=(layer,))
        doc2 = self._roundtrip(doc)
        elem = doc2.layers[0].children[0]
        self.assertEqual(len(elem.tspans), 3)
        self.assertEqual(elem.tspans[0].rotate, 45.0)
        self.assertEqual(elem.tspans[1].rotate, 90.0)
        self.assertEqual(elem.tspans[2].rotate, 0.0)

    def test_svg_jas_role_emitted_on_tspan(self):
        # A wrapper Tspan with jas_role="paragraph" emits
        # jas:role="paragraph" on the <tspan> element and declares
        # xmlns:jas="urn:jas:1" on the root <svg>.
        from geometry.element import Layer, Text
        t = Text(
            x=10, y=20, content="hello",
            tspans=(
                Tspan(id=0, content="", jas_role="paragraph"),
                Tspan(id=1, content="hello"),
            ))
        layer = Layer(children=(t,))
        doc = Document(layers=(layer,))
        svg = document_to_svg(doc)
        self.assertIn('xmlns:jas="urn:jas:1"', svg)
        self.assertIn('jas:role="paragraph"', svg)
        self.assertIn(">hello</tspan>", svg)

    def test_svg_phase1b1_paragraph_attrs_emitted_on_tspan(self):
        # text-align / text-align-last / text-indent serialise as bare
        # CSS-style attribute names; jas:space-before / jas:space-after
        # use the jas: namespace prefix.
        from geometry.element import Layer, Text
        t = Text(
            x=10, y=20, content="X",
            tspans=(
                Tspan(id=0, content="", jas_role="paragraph",
                      text_align="justify", text_align_last="left",
                      text_indent=-12.0,
                      jas_space_before=6.0, jas_space_after=3.0),
                Tspan(id=1, content="X"),
            ))
        layer = Layer(children=(t,))
        doc = Document(layers=(layer,))
        svg = document_to_svg(doc)
        self.assertIn('text-align="justify"', svg)
        self.assertIn('text-align-last="left"', svg)
        self.assertIn('text-indent="-12"', svg)
        self.assertIn('jas:space-before="6"', svg)
        self.assertIn('jas:space-after="3"', svg)

    def test_svg_reads_paragraph_justified_fixture_jas_attrs(self):
        import pathlib
        fixture = (pathlib.Path(__file__).resolve().parents[2]
                   / "test_fixtures" / "svg" / "paragraph_justified.svg")
        doc = svg_to_document(fixture.read_text(encoding="utf-8"))
        text_elem = doc.layers[0].children[0]
        self.assertIsInstance(text_elem, Text)
        para = text_elem.tspans[0]
        self.assertEqual(para.jas_role, "paragraph")
        self.assertEqual(para.jas_word_spacing_min, 70.0)
        self.assertEqual(para.jas_word_spacing_desired, 95.0)
        self.assertEqual(para.jas_word_spacing_max, 140.0)
        self.assertEqual(para.jas_auto_leading, 110.0)
        self.assertEqual(para.jas_single_word_justify, "left")

    def test_svg_paragraph_wrapper_space_before_roundtrips(self):
        t = Text(
            x=10, y=20, content="hello",
            tspans=(
                Tspan(id=0, content="", jas_role="paragraph",
                      jas_space_before=6.0, jas_space_after=3.0,
                      jas_hyphenate=True, jas_hyphenate_capitalized=False),
                Tspan(id=1, content="hello"),
            ))
        doc = Document(layers=(Layer(children=(t,)),))
        svg = document_to_svg(doc)
        self.assertIn('xmlns:jas="urn:jas:1"', svg)
        self.assertNotIn("urn:jas:1:", svg)
        doc2 = svg_to_document(svg)
        self.assertEqual(len(doc2.layers), 1)
        self.assertEqual(len(doc2.layers[0].children), 1)
        elem = doc2.layers[0].children[0]
        self.assertIsInstance(elem, Text)
        self.assertEqual(elem.tspans[0].jas_role, "paragraph")
        self.assertEqual(elem.tspans[0].jas_space_before, 6.0)
        self.assertEqual(elem.tspans[0].jas_space_after, 3.0)
        self.assertIs(elem.tspans[0].jas_hyphenate, True)
        self.assertIs(elem.tspans[0].jas_hyphenate_capitalized, False)

    def test_svg_text_aa_mode_and_kerning_mode_roundtrip(self):
        t = Text(x=10, y=20, content="hi", aa_mode="sharp", kerning="optical")
        doc = Document(layers=(Layer(children=(t,)),))
        svg = document_to_svg(doc)
        self.assertIn('xmlns:jas="urn:jas:1"', svg)
        self.assertIn('jas:aa-mode="sharp"', svg)
        self.assertIn('jas:kerning-mode="optical"', svg)
        self.assertNotIn("urn:jas:1:", svg)
        doc2 = svg_to_document(svg)
        elem = doc2.layers[0].children[0]
        self.assertIsInstance(elem, Text)
        self.assertEqual(elem.aa_mode, "sharp")
        self.assertEqual(elem.kerning, "optical")

    def test_svg_all_28_jas_attrs_roundtrip(self):
        para_attrs = (
            ("jas_role", "role", "paragraph"),
            ("jas_left_indent", "left-indent", 12.5),
            ("jas_right_indent", "right-indent", 8.25),
            ("jas_hyphenate", "hyphenate", True),
            ("jas_hanging_punctuation", "hanging-punctuation", True),
            ("jas_list_style", "list-style", "bullet-disc"),
            ("jas_space_before", "space-before", 6.0),
            ("jas_space_after", "space-after", 4.5),
            ("jas_word_spacing_min", "word-spacing-min", 75.0),
            ("jas_word_spacing_desired", "word-spacing-desired", 95.0),
            ("jas_word_spacing_max", "word-spacing-max", 140.0),
            ("jas_letter_spacing_min", "letter-spacing-min", -5.0),
            ("jas_letter_spacing_desired", "letter-spacing-desired", 2.0),
            ("jas_letter_spacing_max", "letter-spacing-max", 10.0),
            ("jas_glyph_scaling_min", "glyph-scaling-min", 90.0),
            ("jas_glyph_scaling_desired", "glyph-scaling-desired", 102.0),
            ("jas_glyph_scaling_max", "glyph-scaling-max", 115.0),
            ("jas_auto_leading", "auto-leading", 135.0),
            ("jas_single_word_justify", "single-word-justify", "center"),
            ("jas_hyphenate_min_word", "hyphenate-min-word", 7.0),
            ("jas_hyphenate_min_before", "hyphenate-min-before", 3.0),
            ("jas_hyphenate_min_after", "hyphenate-min-after", 4.0),
            ("jas_hyphenate_limit", "hyphenate-limit", 2.0),
            ("jas_hyphenate_zone", "hyphenate-zone", 36.0),
            ("jas_hyphenate_bias", "hyphenate-bias", 4.0),
            ("jas_hyphenate_capitalized", "hyphenate-capitalized", True),
        )
        text_attrs = (
            ("aa_mode", "aa-mode", "crisp"),
            ("kerning", "kerning-mode", "optical"),
        )
        self.assertEqual(len(para_attrs), 26)
        self.assertEqual(len(text_attrs), 2)

        wrapper = Tspan(
            id=0,
            content="",
            **{field: val for field, _svg_name, val in para_attrs},
        )
        t = Text(
            x=10,
            y=20,
            content="hello",
            tspans=(wrapper, Tspan(id=1, content="hello")),
            **{field: val for field, _svg_name, val in text_attrs},
        )
        doc = Document(layers=(Layer(children=(t,)),))
        svg = document_to_svg(doc)
        self.assertIn('xmlns:jas="urn:jas:1"', svg)
        for _field, svg_name, _val in para_attrs + text_attrs:
            self.assertIn(f'jas:{svg_name}="', svg, f"missing jas:{svg_name}")
        self.assertNotIn("urn:jas:1:", svg)

        doc2 = svg_to_document(svg)
        elem = doc2.layers[0].children[0]
        self.assertIsInstance(elem, Text)
        para = elem.tspans[0]
        for field, svg_name, expected in para_attrs:
            got = getattr(para, field)
            if isinstance(expected, bool):
                self.assertIs(got, expected, f"{field} (jas:{svg_name})")
            else:
                self.assertEqual(got, expected, f"{field} (jas:{svg_name})")
        for field, svg_name, expected in text_attrs:
            self.assertEqual(
                getattr(elem, field), expected, f"{field} (jas:{svg_name})"
            )

    def test_svg_bare_role_attr_on_tspan_is_not_read_as_jas_role(self):
        svg = (
            '<svg xmlns="http://www.w3.org/2000/svg" xmlns:jas="urn:jas:1">'
            '<g><text x="0" y="0" xml:space="preserve">'
            '<tspan role="img">foreign</tspan>'
            '<tspan jas:role="paragraph"></tspan>'
            '</text></g></svg>'
        )
        doc = svg_to_document(svg)
        elem = doc.layers[0].children[0]
        self.assertIsInstance(elem, Text)
        self.assertIsNone(elem.tspans[0].jas_role)
        self.assertEqual(elem.tspans[1].jas_role, "paragraph")

    # ── DASH_ALIGN.md §Persistence ─────────────────────────────

    def test_dash_align_anchors_roundtrips_when_true(self):
        stroke = Stroke(color=RgbColor(0, 0, 0), width=1.0,
                        dash_align_anchors=True)
        rect = Rect(x=0, y=0, width=100, height=60,
                    fill=None, stroke=stroke)
        doc = Document(layers=(Layer(children=(rect,)),))
        svg = document_to_svg(doc)
        self.assertIn('data-jas-dash-align-anchors="true"', svg)
        doc2 = svg_to_document(svg)
        r = doc2.layers[0].children[0]
        self.assertIsInstance(r, Rect)
        self.assertTrue(r.stroke.dash_align_anchors)

    def test_dash_align_anchors_omitted_when_false(self):
        stroke = Stroke(color=RgbColor(0, 0, 0), width=1.0)
        rect = Rect(x=0, y=0, width=100, height=60,
                    fill=None, stroke=stroke)
        doc = Document(layers=(Layer(children=(rect,)),))
        svg = document_to_svg(doc)
        self.assertNotIn("data-jas-dash-align-anchors", svg)

    def test_dash_align_anchors_defaults_false_on_import(self):
        svg = ('<?xml version="1.0"?>'
               '<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100">'
               '<rect x="0" y="0" width="100" height="60" '
               'stroke="black" stroke-width="1"/></svg>')
        doc = svg_to_document(svg)
        r = doc.layers[0].children[0]
        self.assertIsInstance(r, Rect)
        self.assertFalse(r.stroke.dash_align_anchors)

    def test_dash_offset_roundtrips_through_svg_binary_test_json_and_scaling(self):
        from geometry.binary import binary_to_document, document_to_binary
        from geometry.element import Transform, TransformedElem
        from geometry.test_json import document_to_test_json, test_json_to_document

        stroke = Stroke(color=RgbColor(0, 0, 0), width=2.0,
                        dash_pattern=(6.0, 3.0), dash_offset=-1.5)
        rect = Rect(x=0, y=0, width=100, height=60, fill=None, stroke=stroke)
        doc = Document(layers=(Layer(children=(rect,)),))

        # SVG round-trip (-1.5 pt -> -2 px).
        svg = document_to_svg(doc)
        self.assertIn('stroke-dashoffset="-2"', svg)
        from_svg = svg_to_document(svg)
        self.assertAlmostEqual(from_svg.layers[0].children[0].stroke.dash_offset, -1.5, places=9)

        # Test JSON round-trip.
        tj = document_to_test_json(doc)
        self.assertIn('"dash_offset":-1.5', tj)
        from_tj = test_json_to_document(tj)
        self.assertAlmostEqual(from_tj.layers[0].children[0].stroke.dash_offset, -1.5, places=9)

        # Binary round-trip.
        blob = document_to_binary(doc, compress=False)
        from_bin = binary_to_document(blob)
        self.assertAlmostEqual(from_bin.layers[0].children[0].stroke.dash_offset, -1.5, places=9)

        # Identity omission when dash_offset == 0.0.
        zero_doc = Document(layers=(Layer(children=(
            Rect(x=0, y=0, width=100, height=60, fill=None,
                 stroke=Stroke(color=RgbColor(0, 0, 0), width=1.0)),
        )),))
        self.assertNotIn("stroke-dashoffset", document_to_svg(zero_doc))
        self.assertNotIn("dash_offset", document_to_test_json(zero_doc))

        # Transformed scaling: child's own transform scales dash_offset by sqrt(|det|);
        # wrapper Scale-Strokes-OFF transform leaves dash_offset unchanged.
        scale2 = Transform(a=2.0, b=0.0, c=0.0, d=2.0, e=0.0, f=0.0)
        scaled_rect = Rect(x=0, y=0, width=100, height=60, fill=None,
                           stroke=stroke, transform=scale2)
        r_on = TransformedElem(child=scaled_rect, matrix=Transform(),
                               scale_strokes=False).released()
        self.assertAlmostEqual(r_on.stroke.dash_offset, -3.0, places=9)
        r_off = TransformedElem(child=rect, matrix=scale2,
                                scale_strokes=False).released()
        self.assertAlmostEqual(r_off.stroke.dash_offset, -1.5, places=9)


class Phase2MetadataSvgTest(absltest.TestCase):
    """DocumentSetup + PrintPreferences SVG persistence (PRINT.md §Phase 2)."""

    def test_default_doc_emits_no_jas_blocks(self):
        doc = Document(layers=(Layer(children=()),))
        svg = document_to_svg(doc)
        self.assertNotIn('<jas:document-setup', svg)
        self.assertNotIn('<jas:print-preferences', svg)
        self.assertNotIn('<sodipodi:namedview', svg)

    def test_non_default_document_setup_round_trips(self):
        from document.document_setup import DocumentSetup
        s = DocumentSetup(
            bleed_top=9.0, bleed_right=18.0,
            bleed_bottom=36.0, bleed_left=12.0,
            bleed_uniform=False,
            show_images_outline=True,
            highlight_substituted_glyphs=True)
        doc = Document(layers=(Layer(children=()),), document_setup=s)
        svg = document_to_svg(doc)
        self.assertIn('<jas:document-setup', svg)
        self.assertIn('xmlns:jas=', svg)
        parsed = svg_to_document(svg)
        self.assertEqual(parsed.document_setup, s)

    def test_advanced_sub_record_round_trips_through_svg(self):
        from document.print_preferences import (
            PrintPreferences, Advanced, FlattenerPreset,
        )
        a = Advanced(
            print_as_bitmap=True,
            overprint_flattener_preset=FlattenerPreset.HIGH_RESOLUTION,
        )
        p = PrintPreferences(advanced=a)
        doc = Document(layers=(Layer(children=()),), print_preferences=p)
        svg = document_to_svg(doc)
        self.assertIn('<jas:advanced', svg)
        self.assertIn('print-as-bitmap="true"', svg)
        self.assertIn('overprint-flattener-preset="high_resolution"', svg)
        parsed = svg_to_document(svg)
        self.assertEqual(parsed.print_preferences.advanced, a)

    def test_document_setup_phase6_fields_round_trip_through_svg(self):
        from document.document_setup import DocumentSetup
        from document.print_preferences import FlattenerPreset
        s = DocumentSetup(
            grid_size=36.0,
            grid_color="#0099ff",
            paper_color="#fff8e7",
            simulate_colored_paper=True,
            transparency_flattener_preset=FlattenerPreset.HIGH_RESOLUTION,
            discard_white_overprint=True,
        )
        doc = Document(layers=(Layer(children=()),), document_setup=s)
        svg = document_to_svg(doc)
        self.assertIn('grid-size="36"', svg)
        self.assertIn('paper-color="#fff8e7"', svg)
        self.assertIn('simulate-colored-paper="true"', svg)
        self.assertIn('transparency-flattener-preset="high_resolution"', svg)
        parsed = svg_to_document(svg)
        self.assertEqual(parsed.document_setup, s)

    def test_color_management_sub_record_round_trips_through_svg(self):
        from document.print_preferences import (
            PrintPreferences, ColorManagement, ColorHandling, RenderingIntent,
        )
        c = ColorManagement(
            document_profile="Adobe RGB (1998)",
            color_handling=ColorHandling.POSTSCRIPT_COLOR_MANAGEMENT,
            printer_profile="U.S. Web Coated (SWOP) v2",
            rendering_intent=RenderingIntent.SATURATION,
            preserve_rgb_numbers=True,
        )
        p = PrintPreferences(color_management=c)
        doc = Document(layers=(Layer(children=()),), print_preferences=p)
        svg = document_to_svg(doc)
        self.assertIn('<jas:color-management', svg)
        self.assertIn('color-handling="postscript_color_management"', svg)
        self.assertIn('rendering-intent="saturation"', svg)
        self.assertIn('Adobe RGB (1998)', svg)
        parsed = svg_to_document(svg)
        self.assertEqual(parsed.print_preferences.color_management, c)

    def test_graphics_sub_record_round_trips_through_svg(self):
        from document.print_preferences import (
            PrintPreferences, Graphics, FontDownload, PostScriptLevel, DataFormat,
        )
        g = Graphics(
            flatness=0.4,
            font_download=FontDownload.COMPLETE,
            postscript_level=PostScriptLevel.LEVEL_2,
            data_format=DataFormat.ASCII,
            compatible_gradient_printing=True,
            raster_effects_resolution=600.0,
        )
        p = PrintPreferences(graphics=g)
        doc = Document(layers=(Layer(children=()),), print_preferences=p)
        svg = document_to_svg(doc)
        self.assertIn('<jas:graphics', svg)
        self.assertIn('flatness="0.4"', svg)
        self.assertIn('font-download="complete"', svg)
        parsed = svg_to_document(svg)
        self.assertEqual(parsed.print_preferences.graphics, g)

    def test_output_sub_record_round_trips_through_svg(self):
        from document.print_preferences import (
            PrintPreferences, Output, OutputMode, Emulsion, ImagePolarity,
            DotShape, InkOverride,
        )
        o = Output(
            mode=OutputMode.SEPARATIONS,
            emulsion=Emulsion.DOWN_RIGHT,
            image_polarity=ImagePolarity.NEGATIVE,
            printer_resolution="150 lpi / 1200 dpi",
            convert_spot_to_process=True,
            overprint_black=True,
            inks=(
                InkOverride(name="Process Cyan", print=False,
                            frequency=100.0, angle=105.0,
                            dot_shape=DotShape.ELLIPSE),
                InkOverride(name="PANTONE 185 C", print=True,
                            frequency=85.0, angle=45.0,
                            dot_shape=DotShape.SQUARE),
            ),
        )
        p = PrintPreferences(output=o)
        doc = Document(layers=(Layer(children=()),), print_preferences=p)
        svg = document_to_svg(doc)
        self.assertIn('<jas:output', svg)
        self.assertIn('<jas:ink', svg)
        self.assertIn('PANTONE 185 C', svg)
        parsed = svg_to_document(svg)
        self.assertEqual(parsed.print_preferences.output, o)

    def test_non_default_print_preferences_round_trip(self):
        from document.print_preferences import (
            PrintPreferences, MarksAndBleed, ArtboardRangeMode, MediaSize,
            Orientation, PrintLayers, ScalingMode, PrinterMarkType,
        )
        m = MarksAndBleed(
            all_printer_marks=True, trim_marks=True,
            registration_marks=True, color_bars=True,
            page_information=True,
            printer_mark_type=PrinterMarkType.JAPANESE,
            trim_mark_weight=0.5, mark_offset=12.0,
            use_document_bleed=False,
            bleed_top=4.0, bleed_right=5.0,
            bleed_bottom=6.0, bleed_left=7.0)
        p = PrintPreferences(
            preset_name="My Preset",
            printer_name="LaserJet 5000",
            copies=3, collate=True, reverse_order=True,
            artboard_range_mode=ArtboardRangeMode.RANGE,
            artboard_range="1-3,5",
            ignore_artboards=True, skip_blank_artboards=True,
            media_size=MediaSize.A4,
            media_width=595.0, media_height=842.0,
            orientation=Orientation.LANDSCAPE,
            auto_rotate=False, transverse=True,
            print_layers=PrintLayers.VISIBLE,
            placement_x=12.5, placement_y=-3.25,
            scaling_mode=ScalingMode.CUSTOM, custom_scale=75.0,
            tile_overlap_h=1.0, tile_overlap_v=2.0, tile_range="1-2",
            marks_and_bleed=m)
        doc = Document(layers=(Layer(children=()),), print_preferences=p)
        svg = document_to_svg(doc)
        self.assertIn('<jas:print-preferences', svg)
        self.assertIn('<jas:marks-and-bleed', svg)
        parsed = svg_to_document(svg)
        self.assertEqual(parsed.print_preferences, p)


class SvgCodecFieldsTest(absltest.TestCase):
    """The attributes the ports' SVG codec carries and this one dropped, each
    measured by `codec_field_survival` (test_fixtures/expected/). Mirrors
    jas_dioxus/src/geometry/svg.rs: `stroke-dasharray` / `stroke-miterlimit`,
    `jas:locked`, `jas:isolated-blending` / `jas:knockout-group`, and the
    stroke profile (`jas:width-points`, `jas:stroke-brush`,
    `jas:stroke-brush-overrides`). Every one is omitted at its default, so a
    plain document serializes byte-identically to before."""

    def _round_trip(self, *children):
        doc = Document(layers=(Layer(name="L", children=tuple(children)),))
        svg = document_to_svg(doc)
        return svg, svg_to_document(svg).layers[0].children

    def _stroke(self, **kw):
        return Stroke(color=RgbColor(0, 0, 0), **kw)

    def test_plain_stroke_writes_none_of_the_new_attributes(self):
        svg, _ = self._round_trip(
            Path(d=(MoveTo(0, 0), LineTo(10, 10)), stroke=self._stroke()))
        for attr in ("stroke-dasharray", "jas:locked",
                     "jas:isolated-blending", "jas:knockout-group",
                     "jas:width-points", "jas:stroke-brush"):
            self.assertNotIn(attr, svg)
        # stroke-miterlimit is always emitted (row 589: SVG default is 4, ours is 10).
        self.assertIn('stroke-miterlimit="10"', svg)
        self.assertNotIn("xmlns:jas", svg)

    def test_dash_pattern_and_miter_limit_round_trip(self):
        stroke = self._stroke(dash_pattern=(3.0, 1.5, 6.0, 0.75), miter_limit=7.5)
        svg, (p,) = self._round_trip(Path(d=(MoveTo(0, 0), LineTo(10, 10)), stroke=stroke))
        self.assertIn('stroke-dasharray="4,2,8,1"', svg)  # pt -> px
        self.assertIn('stroke-miterlimit="7.5"', svg)     # a ratio: unitless
        self.assertEqual(p.stroke.dash_pattern, (3.0, 1.5, 6.0, 0.75))
        self.assertEqual(p.stroke.miter_limit, 7.5)

    def _read_stroke(self, extra):
        svg = ('<svg xmlns="http://www.w3.org/2000/svg"><g>'
               f'<path d="M0 0 L10 10" stroke="#000000"{extra}/></g></svg>')
        return svg_to_document(svg).layers[0].children[0].stroke

    def test_dasharray_reader_accepts_both_separators_and_none(self):
        self.assertEqual(self._read_stroke(' stroke-dasharray="4, 2  8"').dash_pattern,
                         (3.0, 1.5, 6.0))
        self.assertEqual(self._read_stroke(' stroke-dasharray="none"').dash_pattern, ())
        self.assertEqual(self._read_stroke("").dash_pattern, ())
        self.assertEqual(self._read_stroke("").miter_limit, 4.0)

    def test_dasharray_reader_truncates_at_six_and_refuses_a_bad_token(self):
        # The ports hold at most six: a repeating period <= 6 is kept by that
        # period, a longer non-periodic list is cut to six, and a token that is
        # not a number empties the pattern rather than half-reading it.
        self.assertEqual(
            len(self._read_stroke(' stroke-dasharray="20 10 5 10 40 10 5 10"').dash_pattern), 6)
        self.assertEqual(
            len(self._read_stroke(' stroke-dasharray="4 4 4 4 4 4 4 4"').dash_pattern), 1)
        self.assertEqual(
            len(self._read_stroke(' stroke-dasharray="20 10 5 10 20 10 5 10"').dash_pattern), 4)
        self.assertEqual(self._read_stroke(' stroke-dasharray="4 x 4"').dash_pattern, ())

    def test_locked_survives_on_every_kind(self):
        # The writer's id helper is called by every arm, so the flag rides
        # each one; a missed arm would be a silent drop.
        kinds = (
            Line(x1=0, y1=0, x2=1, y2=1, stroke=self._stroke(), locked=True),
            Rect(x=0, y=0, width=1, height=1, locked=True),
            Ellipse(cx=0, cy=0, rx=1, ry=2, locked=True),
            Ellipse(cx=0, cy=0, rx=1, ry=1, locked=True),
            Polyline(points=((0, 0), (1, 1)), locked=True),
            Polygon(points=((0, 0), (1, 0), (1, 1)), locked=True),
            Path(d=(MoveTo(0, 0), LineTo(1, 1)), locked=True),
            Text(x=0, y=0, content="a", locked=True),
            TextPath(d=(MoveTo(0, 0), LineTo(10, 0)), content="a", locked=True),
            Group(children=(Rect(x=0, y=0, width=1, height=1),), locked=True),
        )
        svg, back = self._round_trip(*kinds)
        self.assertEqual(svg.count('jas:locked="true"'), len(kinds))
        self.assertIn("xmlns:jas", svg)
        self.assertEqual([type(e).__name__ for e in back],
                         [type(e).__name__ for e in kinds])
        self.assertEqual([e.locked for e in back], [True] * len(kinds))

    def test_locked_layer_and_live_kinds_survive(self):
        from geometry.element import CompoundOperation, CompoundShape, ReferenceElem
        cs = CompoundShape(operation=CompoundOperation.UNION,
                           operands=(Rect(x=0, y=0, width=1, height=1),), locked=True)
        ref = ReferenceElem(target="t", locked=True)
        doc = Document(layers=(Layer(name="L", children=(cs, ref), locked=True),))
        back = svg_to_document(document_to_svg(doc)).layers[0]
        self.assertTrue(back.locked)
        self.assertEqual([e.locked for e in back.children], [True, True])

    def test_only_the_string_true_locks(self):
        svg = ('<svg xmlns="http://www.w3.org/2000/svg" xmlns:jas="urn:jas:1"><g>'
               '<rect x="0" y="0" width="1" height="1" jas:locked="yes"/>'
               '<rect x="0" y="0" width="1" height="1" jas:locked="true"/>'
               '<rect x="0" y="0" width="1" height="1" locked="true"/>'
               '</g></svg>')
        kids = svg_to_document(svg).layers[0].children
        # The third is a foreign file's own `locked`, outside the jas
        # namespace: it must not lock anything.
        self.assertEqual([k.locked for k in kids], [False, True, False])

    def test_container_blend_flags_round_trip_on_group_and_layer(self):
        g = Group(children=(Rect(x=0, y=0, width=1, height=1),),
                  isolated_blending=True, knockout_group=True)
        doc = Document(layers=(Layer(name="L", children=(g,),
                                     isolated_blending=True, knockout_group=True),))
        svg = document_to_svg(doc)
        self.assertEqual(svg.count('jas:isolated-blending="true"'), 2)
        self.assertEqual(svg.count('jas:knockout-group="true"'), 2)
        layer = svg_to_document(svg).layers[0]
        self.assertEqual((layer.isolated_blending, layer.knockout_group), (True, True))
        grp = layer.children[0]
        self.assertEqual((grp.isolated_blending, grp.knockout_group), (True, True))

    def test_container_blend_flags_are_independent(self):
        g = Group(children=(Rect(x=0, y=0, width=1, height=1),), knockout_group=True)
        _, (back,) = self._round_trip(g)
        self.assertEqual((back.isolated_blending, back.knockout_group), (False, True))

    def test_stroke_profile_round_trips_on_a_path(self):
        from geometry.element import StrokeWidthPoint
        overrides = '{"angle":30,"name":"a \\"q\\" & <b>"}'
        p = Path(d=(MoveTo(0, 0), LineTo(10, 10)), stroke=self._stroke(),
                 width_points=(StrokeWidthPoint(t=0.0, width_left=1.0, width_right=2.0),
                               StrokeWidthPoint(t=1.0, width_left=3.0, width_right=4.5)),
                 stroke_brush="basic/calligraphic_5",
                 stroke_brush_overrides=overrides)
        svg, (back,) = self._round_trip(p)
        self.assertIn('jas:width-points="0,1,2 1,3,4.5"', svg)
        self.assertEqual(back.width_points, p.width_points)
        self.assertEqual(back.stroke_brush, "basic/calligraphic_5")
        self.assertEqual(back.stroke_brush_overrides, overrides)

    def test_width_points_reader_refuses_a_row_with_a_fourth_field(self):
        svg = ('<svg xmlns="http://www.w3.org/2000/svg" xmlns:jas="urn:jas:1"><g>'
               '<path d="M0 0 L1 1" jas:width-points="0,1,2 0.5,1,2,9 1,3,4"/>'
               '</g></svg>')
        (p,) = svg_to_document(svg).layers[0].children
        self.assertEqual([(w.t, w.width_left, w.width_right) for w in p.width_points],
                         [(0.0, 1.0, 2.0), (1.0, 3.0, 4.0)])


class SvgFillRuleTest(absltest.TestCase):
    """`fill-rule="evenodd"` on a path, only when it is not the default; any
    other value reads as nonzero. Mirrors jas_dioxus svg.rs."""

    def test_evenodd_round_trips_and_nonzero_is_omitted(self):
        from geometry.element import FillRule
        odd = Path(d=(MoveTo(0, 0), LineTo(1, 1)), fill_rule=FillRule.EVENODD)
        plain = Path(d=(MoveTo(0, 0), LineTo(1, 1)))
        svg = document_to_svg(Document(layers=(Layer(children=(odd, plain)),)))
        self.assertEqual(svg.count('fill-rule="evenodd"'), 1)
        self.assertNotIn('fill-rule="nonzero"', svg)
        back = svg_to_document(svg).layers[0].children
        self.assertEqual([p.fill_rule for p in back], [FillRule.EVENODD, FillRule.NONZERO])

    def test_an_unrecognised_value_reads_nonzero(self):
        from geometry.element import FillRule
        svg = ('<svg xmlns="http://www.w3.org/2000/svg"><g>'
               '<path d="M0 0 L1 1" fill-rule="inherit"/></g></svg>')
        (p,) = svg_to_document(svg).layers[0].children
        self.assertEqual(p.fill_rule, FillRule.NONZERO)


class SvgNamedColorsTest(absltest.TestCase):
    """Row 588: all 148 CSS Color 4 named colors and unknown-name paint
    inheritance from the shared Chrome-derived fixture."""

    @staticmethod
    def _load_fixture():
        import json
        import os
        path = os.path.join(
            os.path.dirname(__file__), "..", "..",
            "test_fixtures", "paint", "named_colors.json",
        )
        with open(path, encoding="utf-8") as f:
            return json.load(f)

    @staticmethod
    def _find_by_id(doc, target_id: str):
        def walk(elems):
            for e in elems:
                if getattr(e, "id", None) == target_id:
                    return e
                if isinstance(e, (Layer, Group)):
                    found = walk(e.children)
                    if found is not None:
                        return found
            return None
        return walk(doc.layers)

    @staticmethod
    def _rgb_bytes(color):
        r, g, b, _ = color.to_rgba()
        return [int(round(r * 255)), int(round(g * 255)), int(round(b * 255))]

    def test_all_148_css_named_colors_grid(self):
        fixture = self._load_fixture()
        colors = fixture["colors"]
        self.assertEqual(len(colors), 148)
        cols = 16
        cell = 16
        rects = []
        for idx, entry in enumerate(colors):
            x = (idx % cols) * cell
            y = (idx // cols) * cell
            name = entry["name"]
            rects.append(
                f'<rect id="{name}" x="{x}" y="{y}" width="{cell}" height="{cell}" '
                f'fill="{name}" stroke="{name}"/>'
            )
        svg = (
            '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 160">'
            + "".join(rects)
            + "</svg>"
        )
        doc = svg_to_document(svg)
        elems = doc.layers[0].children
        self.assertEqual(len(elems), 148)
        for elem, entry in zip(elems, colors):
            name = entry["name"]
            want = entry["rgb"]
            self.assertIsNotNone(elem.fill, f"fill vanished for named color {name!r}")
            self.assertEqual(self._rgb_bytes(elem.fill.color), want, f"fill rgb mismatch for {name!r}")
            self.assertIsNotNone(elem.stroke, f"stroke vanished for named color {name!r}")
            self.assertEqual(self._rgb_bytes(elem.stroke.color), want, f"stroke rgb mismatch for {name!r}")

    def test_unknown_color_and_keyword_cases(self):
        fixture = self._load_fixture()
        for case in fixture["cases"]:
            cname = case["name"]
            doc = svg_to_document(case["svg"])
            elem = self._find_by_id(doc, "t")
            self.assertIsNotNone(elem, f"missing target rect in {cname}")
            if case["fill"] is None:
                self.assertIsNone(elem.fill, f"{cname}: expected no fill, got {elem.fill}")
            else:
                self.assertIsNotNone(elem.fill, f"{cname}: fill vanished, expected {case['fill']}")
                self.assertEqual(self._rgb_bytes(elem.fill.color), case["fill"], f"{cname}: fill rgb")
            if case["stroke"] is None:
                self.assertIsNone(elem.stroke, f"{cname}: expected no stroke, got {elem.stroke}")
            else:
                self.assertIsNotNone(elem.stroke, f"{cname}: stroke vanished, expected {case['stroke']}")
                self.assertEqual(self._rgb_bytes(elem.stroke.color), case["stroke"], f"{cname}: stroke rgb")


class Row610SodipodiAndTransformTest(absltest.TestCase):
    def test_namedview_writes_real_sodipodi_namespace_and_reads_both(self):
        from document.document_setup import DocumentSetup
        doc = Document(
            layers=(Layer(children=()),),
            document_setup=DocumentSetup(bleed_top=9.0),
        )
        svg = document_to_svg(doc)
        self.assertIn(
            'xmlns:sodipodi="http://sodipodi.sourceforge.net/DTD/sodipodi-0.dtd"',
            svg,
        )
        self.assertNotIn("sodipodi-0.0.dtd", svg)

        two_pages_new = (
            '<?xml version="1.0" encoding="UTF-8"?>\n'
            '<svg xmlns="http://www.w3.org/2000/svg"'
            ' xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape"'
            ' xmlns:sodipodi="http://sodipodi.sourceforge.net/DTD/sodipodi-0.dtd"'
            ' viewBox="0 0 300 100" width="300" height="100">\n'
            '  <sodipodi:namedview id="namedview1">\n'
            '    <inkscape:page x="0" y="0" width="133.3333" height="106.6667" id="page1" inkscape:label="Artboard 1"/>\n'
            '    <inkscape:page x="160" y="0" width="133.3333" height="106.6667" id="page2" inkscape:label="Artboard 2"/>\n'
            '  </sodipodi:namedview>\n'
            '  <g inkscape:groupmode="layer" inkscape:label="Layer 1"/>\n'
            '</svg>'
        )
        for label, payload in (
            ("sodipodi-0.dtd", two_pages_new),
            ("sodipodi-0.0.dtd", two_pages_new.replace("sodipodi-0.dtd", "sodipodi-0.0.dtd")),
        ):
            reopened = svg_to_document(payload)
            self.assertEqual(len(reopened.artboards), 2, label)
            self.assertEqual(reopened.artboards[0].name, "Artboard 1", label)
            self.assertEqual(reopened.artboards[1].name, "Artboard 2", label)
            self.assertAlmostEqual(reopened.artboards[1].x, 120.0, places=3, msg=label)

    def test_parse_transform_rejects_units_and_trailing_garbage(self):
        from geometry.svg import _parse_transform_str
        self.assertIsNone(_parse_transform_str("translate(10px)"))
        self.assertIsNone(_parse_transform_str("translate(10, 20px)"))
        self.assertIsNone(_parse_transform_str("scale(2foo)"))
        self.assertIsNone(_parse_transform_str("rotate(45deg)"))
        self.assertIsNone(_parse_transform_str("translate(10e+)"))

        t1 = _parse_transform_str("translate(10-20)")
        self.assertIsNotNone(t1)
        self.assertAlmostEqual(t1.e, 7.5, places=6)
        self.assertAlmostEqual(t1.f, -15.0, places=6)

        t2 = _parse_transform_str("translate(.5.5)")
        self.assertIsNotNone(t2)
        self.assertAlmostEqual(t2.e, 0.375, places=6)
        self.assertAlmostEqual(t2.f, 0.375, places=6)

        doc = svg_to_document(
            '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">'
            '<rect id="r" x="0" y="0" width="20" height="20" transform="translate(10px)"/>'
            '</svg>'
        )
        self.assertIsNone(doc.layers[0].children[0].transform)


class Row579InstanceTransformSvgTest(absltest.TestCase):
    def test_live_copy_with_instance_transform_saves_as_drawn_group(self):
        from pathlib import Path
        from geometry.element import ReferenceElem

        src = (Path(__file__).resolve().parents[2]
               / "test_fixtures/svg/originals_and_copies.svg").read_text(encoding="utf-8")
        doc = svg_to_document(src)
        saved = document_to_svg(doc)

        self.assertIn(
            '<g data-jas-live="reference" data-jas-target="bar"'
            ' data-jas-instance-transform="matrix(3.0,0.0,0.0,3.0,0,0)"',
            saved,
        )
        self.assertIn(
            '<rect x="0" y="0" width="20" height="12" fill="rgb(255,0,0)"'
            ' stroke="none" transform="matrix(3.0,0.0,0.0,3.0,0,0)"/>',
            saved,
        )
        self.assertNotIn('<use href="#bar" transform="matrix(0.0,1.0,-1.0,0.0,300,0)" id="instance"', saved)

        reopened = svg_to_document(saved)
        r = reopened.layers[0].children[-1]
        self.assertIsInstance(r, ReferenceElem)
        self.assertEqual(r.target, "bar")
        self.assertEqual(r.id, "instance")
        self.assertIsNone(r.fill)
        self.assertIsNone(r.stroke)
        self.assertIsNotNone(r.instance_transform)
        self.assertAlmostEqual(r.instance_transform.a, 3.0, places=9)
        self.assertAlmostEqual(r.instance_transform.d, 3.0, places=9)
        self.assertIsNotNone(r.transform)
        self.assertAlmostEqual(r.transform.e, 225.0, places=6)


class Row639OpenUsesTest(absltest.TestCase):
    def test_symbol_glyph_use_opens_and_folds_into_path(self):
        from geometry.element import Path, ReferenceElem

        svg = (
            '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 200">'
            '<defs><g><symbol overflow="visible" id="glyph0-1">'
            '<path d="M 0 0 L 8 0 L 8 8 Z"/>'
            '</symbol></g></defs>'
            '<g fill="rgb(0,0,0)" stroke="none">'
            '<use href="#glyph0-1" x="100" y="40"/>'
            '</g></svg>'
        )
        doc = svg_to_document(svg)
        self.assertEqual(len(doc.symbols), 0)
        child = doc.layers[0].children[0]
        self.assertNotIsInstance(child, ReferenceElem)
        self.assertIsInstance(child, Path)
        self.assertIsNotNone(child.transform)
        self.assertAlmostEqual(child.transform.e, 75.0, places=6)
        self.assertAlmostEqual(child.transform.f, 30.0, places=6)

    def test_unpainted_defs_master_opens_while_self_painted_stays_live(self):
        from geometry.element import Rect, ReferenceElem

        svg = (
            '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 200">'
            '<defs>'
            '<rect id="unpainted" x="0" y="0" width="20" height="10"/>'
            '<rect id="painted" x="0" y="0" width="20" height="10" fill="rgb(255,0,0)" stroke="none"/>'
            '</defs>'
            '<g fill="rgb(0,0,255)" stroke="none">'
            '<use href="#unpainted" x="20" y="0"/>'
            '<use href="#painted" x="60" y="0"/>'
            '</g></svg>'
        )
        doc = svg_to_document(svg)
        # Only the self-painted master stays in doc.symbols.
        self.assertEqual([s.id for s in doc.symbols], ["painted"])
        c0, c1 = doc.layers[0].children
        self.assertIsInstance(c0, Rect)
        self.assertIsNotNone(c0.transform)
        self.assertAlmostEqual(c0.transform.e, 15.0, places=6)
        self.assertIsInstance(c1, ReferenceElem)
        self.assertEqual(c1.target, "painted")
        self.assertIsNotNone(c1.transform)
        self.assertAlmostEqual(c1.transform.e, 45.0, places=6)

    def test_boxed_symbol_and_cyclic_use_and_textpath_href(self):
        from geometry.element import Layer, Rect, ReferenceElem, Text, TextPath

        svg = (
            '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 240 240">'
            '<defs>'
            '<symbol id="box" viewBox="0 0 40 40">'
            '<rect x="0" y="0" width="40" height="40" fill="rgb(220,40,40)" stroke="none"/>'
            '</symbol>'
            '<text id="larger" font-size="1.5em">hi</text>'
            '<g id="cycA"><use href="#cycB"/></g>'
            '<g id="cycB"><use href="#cycA"/></g>'
            '<path id="curve" d="M 0 0 L 100 0"/>'
            '</defs>'
            '<use href="#box" x="40" y="40" width="80" height="80"/>'
            '<use href="#larger" x="30" y="30" font-size="20"/>'
            '<use href="#cycA"/>'
            '<text><textPath href="#curve">hi</textPath></text>'
            '</svg>'
        )
        doc = svg_to_document(svg)
        all_kids = [k for layer in doc.layers for k in layer.children]
        self.assertFalse(any(isinstance(k, ReferenceElem) for k in all_kids))
        # Top-level boxed symbol opens to <svg> -> <g>, promoted to Layer 0
        # matching Rust: scale(2) + translate(40,40) = (30,30) pt, with clip mask.
        self.assertIsInstance(doc.layers[0], Layer)
        self.assertIsNotNone(doc.layers[0].transform)
        self.assertAlmostEqual(doc.layers[0].transform.a, 2.0, places=6)
        self.assertAlmostEqual(doc.layers[0].transform.e, 30.0, places=6)
        self.assertIsNotNone(doc.layers[0].mask)
        self.assertEqual(len(doc.layers[0].children), 1)
        self.assertIsInstance(doc.layers[0].children[0], Rect)
        # Opened <text> keeps its text content and resolves 1.5em against font-size 20 -> 30px (22.5pt).
        texts = [k for k in all_kids if isinstance(k, Text)]
        self.assertEqual(len(texts), 1)
        self.assertAlmostEqual(texts[0].font_size, 22.5, places=6)
        tps = [k for k in all_kids if isinstance(k, TextPath)]
        self.assertEqual(len(tps), 1)
        self.assertGreater(len(tps[0].d), 0)

    def test_opened_use_hands_down_paint_stroke_and_visibility(self):
        from geometry.element import Layer, Rect, Visibility

        svg = (
            '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100" width="100" height="100">'
            '<defs>'
            '<symbol id="pair" overflow="visible">'
            '<rect x="10" y="10" width="20" height="10"/>'
            '<rect x="40" y="10" width="20" height="10" visibility="visible" stroke-width="inherit"/>'
            '</symbol>'
            '<symbol id="single" overflow="visible">'
            '<rect x="10" y="30" width="20" height="10" fill="inherit"/>'
            '</symbol>'
            '</defs>'
            '<use href="#pair" fill="rgb(255,0,0)" stroke="rgb(0,0,255)" stroke-width="4px" visibility="hidden"/>'
            '<use href="#single" fill="rgb(0,128,0)" stroke="none"/>'
            '</svg>'
        )
        doc = svg_to_document(svg)
        self.assertIsInstance(doc.layers[0], Layer)
        r0, r1 = doc.layers[0].children
        self.assertIsInstance(r0, Rect)
        self.assertIsInstance(r1, Rect)
        self.assertEqual(r0.visibility, Visibility.INVISIBLE)
        self.assertEqual(r1.visibility, Visibility.PREVIEW)
        self.assertAlmostEqual(r0.fill.color.r, 1.0, places=6)
        self.assertAlmostEqual(r0.stroke.width, 3.0, places=6)
        self.assertAlmostEqual(r1.stroke.width, 3.0, places=6)
        single_r = doc.layers[1].children[0]
        self.assertIsInstance(single_r, Rect)
        self.assertAlmostEqual(single_r.fill.color.g, 128.0 / 255.0, places=6)

    def test_soft_vp_clip_promotes_only_when_unsized_symbol_crosses_edge(self):
        from geometry.element import Layer, Rect

        svg_cross = (
            '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100" width="100" height="100">'
            '<defs><symbol id="s"><rect x="-10" y="10" width="40" height="20"/></symbol></defs>'
            '<use href="#s"/>'
            '</svg>'
        )
        doc_cross = svg_to_document(svg_cross)
        self.assertIsInstance(doc_cross.layers[0], Layer)
        self.assertIsNotNone(doc_cross.layers[0].mask)
        self.assertIsInstance(doc_cross.layers[0].children[0], Rect)

        # Miter stroke pad crossing the edge also triggers soft viewport clipping
        # (bounds() alone stays at x=5-3=2 >= 0, while miter pad extends to 2-12=-10 < 0).
        svg_stroke_cross = (
            '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100" width="100" height="100">'
            '<defs><symbol id="s"><rect x="5" y="10" width="20" height="20" stroke="blue" stroke-width="6"/></symbol></defs>'
            '<use href="#s"/>'
            '</svg>'
        )
        doc_stroke = svg_to_document(svg_stroke_cross)
        self.assertIsNotNone(doc_stroke.layers[0].mask)

        # Wholly inside [0, 0, 100, 100] stays on the main <g> road and folds to a bare Rect.
        svg_inside = (
            '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100" width="100" height="100">'
            '<defs><symbol id="s"><rect x="20" y="20" width="30" height="20"/></symbol></defs>'
            '<use href="#s"/>'
            '</svg>'
        )
        doc_inside = svg_to_document(svg_inside)
        self.assertIsNone(doc_inside.layers[0].mask)
        self.assertIsInstance(doc_inside.layers[0].children[0], Rect)
        self.assertIsNone(doc_inside.layers[0].children[0].mask)

        # overflow="visible" never clips even when crossing the edge.
        svg_vis = (
            '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100" width="100" height="100">'
            '<defs><symbol id="s" overflow="visible"><rect x="-10" y="10" width="40" height="20"/></symbol></defs>'
            '<use href="#s"/>'
            '</svg>'
        )
        doc_vis = svg_to_document(svg_vis)
        self.assertIsNone(doc_vis.layers[0].mask)
        self.assertIsNone(doc_vis.layers[0].children[0].mask)

    def test_fold_into_only_child_has_a_place_keeps_clip_and_mask_on_group(self):
        from geometry.element import Layer, Rect, ReferenceElem

        defs = (
            '<defs>'
            '<clipPath id="c"><rect x="0" y="0" width="60" height="60"/></clipPath>'
            '<mask id="m"><rect x="0" y="0" width="60" height="60" fill="#fff"/></mask>'
            '<rect id="live" x="0" y="0" width="20" height="10" fill="red" stroke="none"/>'
            '<symbol id="rot" overflow="visible"><rect x="34" y="34" width="50" height="16" transform="rotate(30 30 30)"/></symbol>'
            '<symbol id="sub" overflow="visible"><rect x="0" y="0" width="20" height="10"/></symbol>'
            '<symbol id="nest_open" overflow="visible"><use href="#sub" x="30" y="20"/></symbol>'
            '<symbol id="nest_live" overflow="visible"><use href="#live" x="30" y="20"/></symbol>'
            '<symbol id="still" overflow="visible"><rect x="34" y="34" width="50" height="16"/></symbol>'
            '<symbol id="blended" overflow="visible"><rect x="10" y="10" width="20" height="10" style="mix-blend-mode:multiply"/></symbol>'
            '</defs>'
        )
        wrap = lambda body: f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100" width="100" height="100">{defs}{body}</svg>'

        # Rotated child with clip-path or mask keeps clip/mask on the group (Layer 0), not the Rect.
        d_rot_clip = svg_to_document(wrap('<use href="#rot" clip-path="url(#c)"/>'))
        self.assertIsNotNone(d_rot_clip.layers[0].mask)
        self.assertIsInstance(d_rot_clip.layers[0].children[0], Rect)
        self.assertIsNone(d_rot_clip.layers[0].children[0].mask)

        d_rot_mask = svg_to_document(wrap('<use href="#rot" mask="url(#m)"/>'))
        self.assertIsNotNone(d_rot_mask.layers[0].mask)
        self.assertIsNone(d_rot_mask.layers[0].children[0].mask)

        # Nested opened <use> with x/y keeps clip on the group.
        d_nest_open = svg_to_document(wrap('<use href="#nest_open" clip-path="url(#c)"/>'))
        self.assertIsNotNone(d_nest_open.layers[0].mask)
        self.assertIsInstance(d_nest_open.layers[0].children[0], Rect)
        self.assertIsNone(d_nest_open.layers[0].children[0].mask)

        # Nested live <use> with x/y keeps clip on the group.
        d_nest_live = svg_to_document(wrap('<use href="#nest_live" clip-path="url(#c)"/>'))
        self.assertIsNotNone(d_nest_live.layers[0].mask)
        self.assertIsInstance(d_nest_live.layers[0].children[0], ReferenceElem)
        self.assertIsNone(d_nest_live.layers[0].children[0].mask)

        # Untransformed child DOES fold the clip onto the Rect.
        d_still = svg_to_document(wrap('<use href="#still" clip-path="url(#c)"/>'))
        self.assertIsNone(d_still.layers[0].mask)
        self.assertIsInstance(d_still.layers[0].children[0], Rect)
        self.assertIsNotNone(d_still.layers[0].children[0].mask)

        # Group opacity + child mix-blend-mode does NOT fold.
        d_blend = svg_to_document(wrap('<use href="#blended" opacity="0.5"/>'))
        self.assertIsInstance(d_blend.layers[0], Layer)
        self.assertAlmostEqual(d_blend.layers[0].opacity, 0.5, places=6)
        self.assertAlmostEqual(d_blend.layers[0].children[0].opacity, 1.0, places=6)


class Row626CssAndGroupInheritanceTest(absltest.TestCase):
    """Row 626: the Python reference inherits paint/stroke/visibility from
    enclosing groups and parses unit lengths on stroke-width like Rust/Swift."""

    def test_group_inherits_visibility_fill_opacity_and_stroke_props(self):
        from geometry.element import LineCap, Visibility

        svg = (
            '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100" width="100" height="100">'
            '<g visibility="hidden" fill="#ff0000" fill-opacity="0.5"'
            ' stroke="#0000ff" stroke-width="3px" stroke-linecap="round"'
            ' stroke-dasharray="4 2">'
            '  <rect id="r1" x="1" y="2" width="30" height="20"/>'
            '  <rect id="r2" x="1" y="2" width="30" height="20" visibility="visible"'
            '        stroke-width="x" stroke-dasharray="none"/>'
            '</g>'
            '</svg>'
        )
        doc = svg_to_document(svg)
        r1, r2 = doc.layers[0].children
        self.assertEqual(r1.visibility, Visibility.INVISIBLE)
        self.assertAlmostEqual(r1.fill.opacity, 0.5, places=6)
        self.assertAlmostEqual(r1.stroke.width, 3.0 * 0.75, places=6)
        self.assertEqual(r1.stroke.linecap, LineCap.ROUND)
        self.assertEqual(len(r1.stroke.dash_pattern), 2)
        self.assertAlmostEqual(r1.stroke.dash_pattern[0], 4.0 * 0.75, places=6)
        self.assertAlmostEqual(r1.stroke.dash_pattern[1], 2.0 * 0.75, places=6)
        # Child overrides visibility back to visible, drops dasharray with `none`,
        # and ignores invalid stroke-width="x" (keeping the group's 3px).
        self.assertEqual(r2.visibility, Visibility.PREVIEW)
        self.assertAlmostEqual(r2.stroke.width, 3.0 * 0.75, places=6)
        self.assertEqual(r2.stroke.dash_pattern, ())

    def test_stroke_width_with_px_unit_without_group(self):
        svg = (
            '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100" width="100" height="100">'
            '<style>rect { stroke: #0000ff; stroke-width: 3px; }</style>'
            '<rect x="1" y="2" width="30" height="20"/>'
            '</svg>'
        )
        doc = svg_to_document(svg)
        r = doc.layers[0].children[0]
        self.assertAlmostEqual(r.stroke.width, 3.0 * 0.75, places=6)

    def test_initial_keyword_percent_opacity_and_px_dash_units(self):
        from geometry.element import LineCap, Visibility

        svg = (
            '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100" width="100" height="100">'
            '<g visibility="hidden" fill="#ff0000" fill-opacity="50%"'
            ' stroke="#0000ff" stroke-width="2px" stroke-linecap="square"'
            ' stroke-dasharray="6px 2px" stroke-dashoffset="4px">'
            '  <rect id="inherited" x="0" y="0" width="10" height="10"/>'
            '  <rect id="reset" x="0" y="0" width="10" height="10"'
            '        visibility="initial" fill-opacity="initial" stroke-linecap="initial"/>'
            '</g>'
            '</svg>'
        )
        doc = svg_to_document(svg)
        layer = doc.layers[0]
        # Group visibility="hidden" hides shapes inside it, not the group itself.
        self.assertEqual(layer.visibility, Visibility.PREVIEW)
        r_inh, r_rst = layer.children
        self.assertEqual(r_inh.visibility, Visibility.INVISIBLE)
        self.assertAlmostEqual(r_inh.fill.opacity, 0.5, places=6)
        self.assertEqual(r_inh.stroke.linecap, LineCap.SQUARE)
        self.assertEqual(len(r_inh.stroke.dash_pattern), 2)
        self.assertAlmostEqual(r_inh.stroke.dash_pattern[0], 6.0 * 0.75, places=6)
        self.assertAlmostEqual(r_inh.stroke.dash_pattern[1], 2.0 * 0.75, places=6)
        self.assertAlmostEqual(r_inh.stroke.dash_offset, 4.0 * 0.75, places=6)
        # `initial` resets inherited properties to defaults.
        self.assertEqual(r_rst.visibility, Visibility.PREVIEW)
        self.assertAlmostEqual(r_rst.fill.opacity, 1.0, places=6)
        self.assertEqual(r_rst.stroke.linecap, LineCap.BUTT)


class Row638RootPageScaleTest(absltest.TestCase):
    @staticmethod
    def _drawing(root_attrs: str) -> str:
        return (
            f'<svg xmlns="http://www.w3.org/2000/svg" {root_attrs}>'
            '<rect id="r" x="10" y="2" width="5" height="3" fill="#000000" '
            'stroke="#111111" stroke-width="0.5" stroke-dasharray="1 2" stroke-dashoffset="0.25"/>'
            '<g transform="translate(1,0)">'
            '<line x1="0" y1="0" x2="4" y2="0" stroke="#000000"/>'
            '<circle cx="3" cy="3" r="1" fill="#000000"/>'
            '<text x="4" y="4" font-size="2">hi</text>'
            '</g></svg>'
        )

    def _assert_scaled(self, doc, k: float):
        children = doc.layers[0].children
        r = children[0]
        self.assertAlmostEqual(r.x, 10.0 * k, places=6)
        self.assertAlmostEqual(r.y, 2.0 * k, places=6)
        self.assertAlmostEqual(r.width, 5.0 * k, places=6)
        self.assertAlmostEqual(r.height, 3.0 * k, places=6)
        self.assertIsNotNone(r.stroke)
        self.assertAlmostEqual(r.stroke.width, 0.5 * k, places=6)
        self.assertEqual(len(r.stroke.dash_pattern), 2)
        self.assertAlmostEqual(r.stroke.dash_pattern[0], 1.0 * k, places=6)
        self.assertAlmostEqual(r.stroke.dash_pattern[1], 2.0 * k, places=6)
        self.assertAlmostEqual(r.stroke.dash_offset, 0.25 * k, places=6)
        g = doc.layers[1]
        self.assertIsNotNone(g.transform)
        self.assertAlmostEqual(g.transform.e, 1.0 * k, places=6)
        self.assertAlmostEqual(g.transform.f, 0.0, places=6)
        line, circle, text = g.children
        self.assertAlmostEqual(line.x2, 4.0 * k, places=6)
        self.assertAlmostEqual(circle.cx, 3.0 * k, places=6)
        self.assertAlmostEqual(circle.rx, 1.0 * k, places=6)
        self.assertAlmostEqual(text.x, 4.0 * k, places=6)
        self.assertAlmostEqual(text.font_size, 2.0 * k, places=6)

    def test_pt_root_over_viewbox_scales_by_four_thirds(self):
        # width="64pt" height="64pt" viewBox="0 0 64 64" -> 1 user unit = 1 pt (4/3 of 0.75).
        doc = svg_to_document(self._drawing('width="64pt" height="64pt" viewBox="0 0 64 64"'))
        self._assert_scaled(doc, 1.0)

    def test_inch_mm_and_every_absolute_unit(self):
        self._assert_scaled(
            svg_to_document(self._drawing('width="2in" height="1in" viewBox="0 0 20 10"')),
            2.0 * 72.0 / 20.0,
        )
        self._assert_scaled(
            svg_to_document(self._drawing('width="100mm" height="50mm" viewBox="0 0 100 50"')),
            72.0 / 25.4,
        )
        for w in ("1in", "2.54cm", "25.4mm", "72pt", "6pc", "96px", "96"):
            doc = svg_to_document(self._drawing(f'width="{w}" height="{w}" viewBox="0 0 10 10"'))
            self.assertAlmostEqual(doc.layers[0].children[0].x, 10.0 * 7.2, places=5, msg=w)

    def test_mismatched_aspect_no_viewbox_and_scope_restores(self):
        # Smaller axis scale wins (xMidYMid meet).
        self._assert_scaled(
            svg_to_document(self._drawing('width="2in" height="2in" viewBox="0 0 20 10"')),
            2.0 * 72.0 / 20.0,
        )
        # Unitless matching viewBox with non-zero origin keeps 0.75 pt and origin.
        self._assert_scaled(
            svg_to_document(self._drawing('width="420" height="267" viewBox="-54 50.6 420 267"')),
            0.75,
        )
        # No viewBox: user units are px whatever root width says.
        self._assert_scaled(
            svg_to_document(self._drawing('width="5in" height="3in"')),
            0.75,
        )
        # Round-trip through document_to_svg preserves scaled pt geometry.
        doc = svg_to_document(self._drawing('width="2in" height="1in" viewBox="0 0 20 10"'))
        again = svg_to_document(document_to_svg(doc))
        self._assert_scaled(again, 2.0 * 72.0 / 20.0)

    def test_single_axis_mask_crop_fallback_and_scale_restoration(self):
        from geometry import svg as svg_mod
        # Single-axis sizing: width-only and height-only each set the user-unit scale.
        self._assert_scaled(
            svg_to_document(self._drawing('width="2in" viewBox="0 0 20 10"')),
            2.0 * 72.0 / 20.0,
        )
        self._assert_scaled(
            svg_to_document(self._drawing('height="2in" viewBox="0 0 20 10"')),
            2.0 * 72.0 / 10.0,
        )
        # Global _USER_UNIT_SCALE is restored to _PX_TO_PT after svg_to_document returns.
        self.assertAlmostEqual(svg_mod._USER_UNIT_SCALE, svg_mod._PX_TO_PT, places=9)
        # userSpaceOnUse mask crop fallback uses viewport pt directly (not re-scaled by root).
        masked = (
            '<svg xmlns="http://www.w3.org/2000/svg" width="2in" height="1in" viewBox="0 0 20 10">'
            '<defs><mask id="m" maskUnits="userSpaceOnUse" x="auto" y="0" width="20" height="10">'
            '<rect x="0" y="0" width="20" height="10" fill="white"/></mask></defs>'
            '<rect x="0" y="0" width="20" height="10" fill="red" mask="url(#m)"/>'
            '</svg>'
        )
        mdoc = svg_to_document(masked)
        r = mdoc.layers[0].children[0]
        self.assertIsNotNone(r.mask)
        # Mask subtree is cropped by a clip Mask whose rect x = -0.1 * vp_w = -0.1 * 144.0 = -14.4 pt.
        self.assertIsNotNone(r.mask.subtree.mask)
        self.assertAlmostEqual(r.mask.subtree.mask.subtree.x, -14.4, places=4)


class TspanFontSizeUnitsTest(absltest.TestCase):
    """`<tspan font-size="...">` accepts SVG length units and percentages without raising."""

    def test_tspan_font_size_px_and_percent_and_keywords(self):
        svg = (
            '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 100">'
            '<text x="10" y="40" font-size="20px">'
            '<tspan font-size="12px">px</tspan>'
            '<tspan font-size="50%">pct</tspan>'
            '<tspan font-size="1.5em">em</tspan>'
            '<tspan font-size="large">kw</tspan>'
            '<tspan font-size="bogus">bad</tspan>'
            '</text></svg>'
        )
        doc = svg_to_document(svg)
        text = doc.layers[0].children[0]
        self.assertAlmostEqual(text.font_size, 15.0, places=6)
        sizes = [t.font_size for t in text.tspans]
        self.assertAlmostEqual(sizes[0], 9.0, places=6)
        self.assertAlmostEqual(sizes[1], 7.5, places=6)
        self.assertAlmostEqual(sizes[2], 22.5, places=6)
        self.assertAlmostEqual(sizes[3], 13.5, places=6)
        self.assertIsNone(sizes[4])


class ParsePointsFormatTest(absltest.TestCase):
    """SVG `points` accepts space-, comma-, and sign-separated numbers and drops odd trailing values."""

    def test_polyline_and_polygon_points_separators_and_odd_tail(self):
        svg = (
            '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">'
            '<polyline points="10 20 40 20 40 32"/>'
            '<polyline points="10,40,40,40,40,52"/>'
            '<polyline points="10, 60 40, 60 40, 72"/>'
            '<polygon points="10,80-40,80-40-92 999"/>'
            '</svg>'
        )
        doc = svg_to_document(svg)
        kids = doc.layers[0].children
        self.assertEqual(len(kids), 4)
        self.assertEqual(kids[0].points, ((7.5, 15.0), (30.0, 15.0), (30.0, 24.0)))
        self.assertEqual(kids[1].points, ((7.5, 30.0), (30.0, 30.0), (30.0, 39.0)))
        self.assertEqual(kids[2].points, ((7.5, 45.0), (30.0, 45.0), (30.0, 54.0)))
        self.assertEqual(kids[3].points, ((7.5, 60.0), (-30.0, 60.0), (-30.0, -69.0)))


class RgbPercentAndHslColorTest(absltest.TestCase):
    """`_parse_color` supports percentage `rgb()`, space/slash CSS Color 4 syntax, and `hsl()`."""

    def test_rgb_percent_and_space_and_hsl_colors(self):
        svg = (
            '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">'
            '<rect width="10" height="10" fill="rgb(40%, 60%, 100%)" stroke="rgb(0% 0% 0% / 50%)"/>'
            '<rect width="10" height="10" fill="hsl(120deg 100% 50%)" stroke="none"/>'
            '</svg>'
        )
        doc = svg_to_document(svg)
        r0, r1 = doc.layers[0].children
        self.assertIsNotNone(r0.fill)
        self.assertAlmostEqual(r0.fill.color.r, 0.4, places=6)
        self.assertAlmostEqual(r0.fill.color.g, 0.6, places=6)
        self.assertAlmostEqual(r0.fill.color.b, 1.0, places=6)
        self.assertIsNotNone(r0.stroke)
        self.assertAlmostEqual(r0.stroke.opacity, 0.5, places=6)
        self.assertIsNotNone(r1.fill)
        self.assertAlmostEqual(r1.fill.color.r, 0.0, places=6)
        self.assertAlmostEqual(r1.fill.color.g, 1.0, places=6)
        self.assertAlmostEqual(r1.fill.color.b, 0.0, places=6)


class DedupeLiveChildrenIdsTest(absltest.TestCase):
    """`dedupe_element_ids` clears duplicate ids inside `CompoundShape.operands` and `TransformedElem.child`."""

    def test_duplicate_id_cleared_on_compound_shape_operand(self):
        import os
        fixture = os.path.join(
            os.path.dirname(__file__), "..", "..", "test_fixtures", "svg", "dup_id_compound_operand.svg"
        )
        doc = svg_to_document(open(fixture, encoding="utf-8").read())
        r0, cs, r2 = doc.layers[0].children
        self.assertEqual(r0.id, "dup")
        self.assertIsNone(cs.operands[0].id)
        self.assertEqual(cs.operands[1].id, "op2")
        self.assertIsNone(r2.id)


class InkscapeLabelNameTest(absltest.TestCase):
    """`inkscape:label` survives on `<text>`, `<textPath>`, and promoted top-level `<g>` layers."""

    def test_label_preserved_on_text_textpath_and_promoted_group_layer(self):
        svg = (
            '<svg xmlns="http://www.w3.org/2000/svg"'
            ' xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape"'
            ' viewBox="0 0 200 100">'
            '<defs><path id="p1" d="M 0 0 L 100 0"/></defs>'
            '<g inkscape:label="Promoted Group">'
            '<text x="10" y="40" inkscape:label="A note">words</text>'
            '<text inkscape:label="Curved"><textPath href="#p1">along</textPath></text>'
            '</g></svg>'
        )
        doc = svg_to_document(svg)
        self.assertEqual(doc.layers[0].name, "Promoted Group")
        self.assertEqual(doc.layers[0].children[0].name, "A note")
        self.assertEqual(doc.layers[0].children[1].name, "Curved")


class Cause7TextWhitespaceTest(absltest.TestCase):
    """Cause 7: foreign <text> folds XML whitespace (leading line breaks,
    interior runs, inter-tspan spacing) unless xml:space="preserve",
    white-space:pre/pre-wrap, or jas's own text spelling applies."""

    def test_leading_line_break_and_preserve_override(self):
        wrap = lambda body: f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">{body}</svg>'

        d = svg_to_document(wrap('<text x="10" y="20" font-family="Verdana" font-size="12">\n  ABC000Z  </text>'))
        self.assertEqual(d.layers[0].children[0].content, "ABC000Z")

        # xml:space="preserve" on the text or an ancestor group keeps spaces.
        d_pres = svg_to_document(wrap('<text x="10" y="20" font-family="Verdana" font-size="12" xml:space="preserve">\n  ABC000Z  </text>'))
        self.assertEqual(d_pres.layers[0].children[0].content, "\n  ABC000Z  ")

        d_g = svg_to_document(wrap('<g xml:space="preserve"><text x="10" y="20" font-family="Verdana" font-size="12">\n  ABC000Z  </text></g>'))
        self.assertEqual(d_g.layers[0].children[0].content, "\n  ABC000Z  ")

        # Child xml:space="default" re-enables collapsing under a preserving group.
        d_def = svg_to_document(wrap('<g xml:space="preserve"><text x="10" y="20" font-family="Verdana" font-size="12" xml:space="default">\n  ABC000Z  </text></g>'))
        self.assertEqual(d_def.layers[0].children[0].content, "ABC000Z")

        # CSS white-space: pre keeps spaces; white-space: pre-line collapses them.
        d_pre = svg_to_document(wrap('<text x="10" y="20" font-family="Verdana" font-size="12" style="white-space: pre">\n  ABC  </text>'))
        self.assertEqual(d_pre.layers[0].children[0].content, "\n  ABC  ")

        d_preline = svg_to_document(wrap('<g xml:space="preserve"><text x="10" y="20" font-family="Verdana" font-size="12" style="white-space: pre-line">\n  ABC  </text></g>'))
        self.assertEqual(d_preline.layers[0].children[0].content, "ABC")

    def test_interior_run_of_spaces_and_ours_preservation(self):
        wrap = lambda body: f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">{body}</svg>'

        d = svg_to_document(wrap('<text x="10" y="20" font-family="Verdana" font-size="12">foo   \t\n  bar</text>'))
        self.assertEqual(d.layers[0].children[0].content, "foo bar")

        d_pres = svg_to_document(wrap('<text x="10" y="20" font-family="Verdana" font-size="12" xml:space="preserve">foo   \t\n  bar</text>'))
        self.assertEqual(d_pres.layers[0].children[0].content, "foo   \t\n  bar")

        # Our own saved <text> spelling keeps double spaces even without xml:space="preserve".
        d_ours = svg_to_document(wrap('<text x="10" y="20" font-family="Verdana" font-size="12" fill="rgb(0,0,0)" stroke="none">foo   bar</text>'))
        self.assertEqual(d_ours.layers[0].children[0].content, "foo   bar")

    def test_space_between_two_tspans(self):
        wrap = lambda body: f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">{body}</svg>'

        # Inter-tspan newline/spaces fold to a single space; leading/trailing fold away.
        d = svg_to_document(wrap('<text x="10" y="20" font-family="Verdana" font-size="12">\n  <tspan>a</tspan>\n  <tspan>b</tspan>\n</text>'))
        t = d.layers[0].children[0]
        self.assertEqual(t.content, "a b")
        self.assertEqual([s.content for s in t.tspans], ["a", " ", "b"])

        # Space at end of first tspan collapses subsequent space between tspans.
        d2 = svg_to_document(wrap('<text x="10" y="20" font-family="Verdana" font-size="12"><tspan>a </tspan>  <tspan>b</tspan></text>'))
        t2 = d2.layers[0].children[0]
        self.assertEqual(t2.content, "a b")
        self.assertEqual([s.content for s in t2.tspans], ["a ", "b"])

        # Under xml:space="preserve" on unplaced foreign tspans, inter-tspan line breaks become spaces
        # (matching Chrome); trailing indentation after the last tspan is dropped, and our own or placed
        # multi-line tspans still strip indentation.
        d3 = svg_to_document(wrap('<text x="10" y="20" font-family="Verdana" font-size="12" xml:space="preserve">\n  <tspan>a</tspan>\n  <tspan>b</tspan>\n</text>'))
        t3 = d3.layers[0].children[0]
        self.assertEqual([s.content for s in t3.tspans], ["   ", "a", "   ", "b"])
        d3_ours = svg_to_document(wrap('<text x="10" y="20" font-family="sans-serif" font-size="10" fill="rgb(0,0,0)" stroke="none">\n  <tspan>a</tspan>\n  <tspan>b</tspan>\n</text>'))
        t3_ours = d3_ours.layers[0].children[0]
        self.assertEqual([s.content for s in t3_ours.tspans], ["a", "b"])

        # A whitespace-only tspan folds away, while an originally empty tspan stays.
        d4 = svg_to_document(wrap('<text x="10" y="20" font-family="Verdana" font-size="12"><tspan>   </tspan>hello</text>'))
        self.assertEqual(d4.layers[0].children[0].content, "hello")

        d5 = svg_to_document(wrap('<text x="10" y="20" font-family="Verdana" font-size="12"><tspan></tspan>hello</text>'))
        self.assertEqual([s.content for s in d5.layers[0].children[0].tspans], ["", "hello"])
class Cause9JasGradientAttrsTest(absltest.TestCase):
    """Cause 9: jas:fill-gradient and jas:stroke-gradient parse losslessly
    and survive document_to_svg -> svg_to_document round-trip."""

    def test_parse_and_roundtrip_jas_gradient_fixtures(self):
        import os
        from geometry.test_json import document_to_test_json

        root = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
        cases = [
            ("gradient_fill_and_stroke.svg", True, True, 2),
            ("gradient_fill_only.svg", True, False, 2),
            ("gradient_three_stops.svg", True, False, 3),
        ]
        for fname, expect_fill, expect_stroke, stop_count in cases:
            svg = open(os.path.join(root, "test_fixtures", "svg", fname), encoding="utf-8").read()
            doc = svg_to_document(svg)
            el = doc.layers[0].children[0]
            if expect_fill:
                self.assertIsNotNone(el.fill_gradient, fname)
                self.assertEqual(len(el.fill_gradient.stops), stop_count, fname)
                self.assertAlmostEqual(el.fill_gradient.angle, -30.0, places=6)
                self.assertAlmostEqual(el.fill_gradient.aspect_ratio, 150.0, places=6)
                self.assertTrue(el.fill_gradient.dither, fname)
            if expect_stroke:
                stroke_el = doc.layers[0].children[1]
                self.assertIsNotNone(stroke_el.stroke_gradient, fname)
                self.assertAlmostEqual(stroke_el.stroke_gradient.radius, 200.0, places=6)
            else:
                self.assertIsNone(el.stroke_gradient, fname)
            saved = document_to_svg(doc)
            self.assertIn("jas:fill-gradient=", saved, fname)
            if expect_stroke:
                self.assertIn("jas:stroke-gradient=", saved, fname)
            reopened = svg_to_document(saved)
            self.assertEqual(document_to_test_json(reopened), document_to_test_json(doc), fname)

    def test_jas_gradient_wins_over_standard_url_and_malformed_falls_back(self):
        svg = (
            '<svg xmlns="http://www.w3.org/2000/svg" xmlns:jas="urn:jas:1" viewBox="0 0 100 100">'
            '<defs><linearGradient id="g"><stop offset="0" stop-color="#0000ff"/><stop offset="1" stop-color="#00ff00"/></linearGradient></defs>'
            '<rect x="10" y="10" width="40" height="40" fill="url(#g)"'
            ' jas:fill-gradient="{&quot;angle&quot;:45.0,&quot;aspect_ratio&quot;:120.0,&quot;dither&quot;:true,&quot;method&quot;:&quot;smooth&quot;,&quot;nodes&quot;:[],&quot;stops&quot;:[{&quot;color&quot;:{&quot;a&quot;:1.0,&quot;b&quot;:0.0,&quot;g&quot;:0.0,&quot;r&quot;:1.0,&quot;space&quot;:&quot;rgb&quot;},&quot;location&quot;:0.0,&quot;midpoint_to_next&quot;:35.0,&quot;opacity&quot;:100.0},{&quot;color&quot;:{&quot;a&quot;:1.0,&quot;b&quot;:1.0,&quot;g&quot;:0.0,&quot;r&quot;:0.0,&quot;space&quot;:&quot;rgb&quot;},&quot;location&quot;:100.0,&quot;midpoint_to_next&quot;:50.0,&quot;opacity&quot;:100.0}],&quot;stroke_sub_mode&quot;:&quot;within&quot;,&quot;type&quot;:&quot;linear&quot;}"/>'
            '<rect x="60" y="10" width="30" height="30" fill="url(#g)" jas:fill-gradient="{malformed"/>'
            '</svg>'
        )
        doc = svg_to_document(svg)
        r0, r1 = doc.layers[0].children
        self.assertIsNotNone(r0.fill_gradient)
        self.assertAlmostEqual(r0.fill_gradient.angle, 45.0, places=6)
        self.assertAlmostEqual(r0.fill_gradient.aspect_ratio, 120.0, places=6)
        self.assertAlmostEqual(r0.fill_gradient.stops[0].midpoint_to_next, 35.0, places=6)
        # Malformed jas:fill-gradient is ignored and falls back to standard url(#g).
        self.assertIsNotNone(r1.fill_gradient)
        self.assertAlmostEqual(r1.fill_gradient.angle, 0.0, places=6)

    def test_parse_gradient_field_by_field_ignores_wrong_typed_fields(self):
        # Wrong-typed fields (string for color, string for angle, int for dither,
        # non-list for stops, null radius) fall back field-by-field like Rust/Swift
        # instead of crashing or rejecting the whole gradient record.
        svg = (
            '<svg xmlns="http://www.w3.org/2000/svg" xmlns:jas="urn:jas:1" viewBox="0 0 100 100">'
            '<defs><linearGradient id="g"><stop offset="0" stop-color="#0000ff"/><stop offset="1" stop-color="#00ff00"/></linearGradient></defs>'
            '<rect x="10" y="10" width="40" height="40" fill="url(#g)"'
            ' jas:fill-gradient="{&quot;type&quot;:&quot;radial&quot;,&quot;angle&quot;:&quot;x&quot;,&quot;aspect_ratio&quot;:150,&quot;radius&quot;:null,&quot;dither&quot;:&quot;5&quot;,&quot;stops&quot;:[{&quot;color&quot;:&quot;x&quot;,&quot;opacity&quot;:true,&quot;location&quot;:&quot;5&quot;}]}"/>'
            '<rect x="60" y="10" width="30" height="30" fill="url(#g)"'
            ' jas:fill-gradient="{&quot;angle&quot;:30,&quot;stops&quot;:&quot;5&quot;,&quot;dither&quot;:1}"/>'
            '</svg>'
        )
        doc = svg_to_document(svg)
        r0, r1 = doc.layers[0].children
        self.assertIsNotNone(r0.fill_gradient)
        self.assertAlmostEqual(r0.fill_gradient.angle, 0.0, places=6)
        self.assertAlmostEqual(r0.fill_gradient.radius, 150.0, places=6)
        self.assertFalse(r0.fill_gradient.dither)
        self.assertEqual(len(r0.fill_gradient.stops), 1)
        self.assertEqual(r0.fill_gradient.stops[0].color, "#000000")
        self.assertAlmostEqual(r0.fill_gradient.stops[0].opacity, 100.0, places=6)
        self.assertAlmostEqual(r0.fill_gradient.stops[0].location, 0.0, places=6)
        self.assertIsNotNone(r1.fill_gradient)
        self.assertAlmostEqual(r1.fill_gradient.angle, 30.0, places=6)
        self.assertEqual(len(r1.fill_gradient.stops), 0)
        self.assertFalse(r1.fill_gradient.dither)
class Cause12TspanCharacterAttrsTest(absltest.TestCase):
    """Cause 12: all 11 extended per-<tspan> Character attributes parse and
    round-trip in the Python reference identically to Rust."""

    def test_all_eleven_tspan_character_attrs_parse_and_roundtrip(self):
        from geometry.test_json import document_to_test_json

        svg = (
            '<svg xmlns="http://www.w3.org/2000/svg" xmlns:jas="urn:jas:1" viewBox="0 0 200 100">'
            '<text x="10" y="30" font-family="sans-serif" font-size="16" fill="rgb(0,0,0)" stroke="none">'
            '<tspan letter-spacing="0.1em" line-height="1.5" font-variant="small-caps"'
            ' text-transform="uppercase" text-rendering="optimizeLegibility" xml:lang="fr"'
            ' jas:style-name="Heading" jas:aa-mode="strong" jas:kerning-mode="optical"'
            ' jas:fractional-widths="true" jas:no-break="true">Alpha</tspan>'
            '<tspan jas:fractional-widths="false" jas:no-break="false">Beta</tspan>'
            '</text></svg>'
        )
        doc = svg_to_document(svg)
        t0, t1 = doc.layers[0].children[0].tspans
        self.assertAlmostEqual(t0.letter_spacing, 0.1, places=6)
        self.assertAlmostEqual(t0.line_height, 1.5, places=6)
        self.assertEqual(t0.font_variant, "small-caps")
        self.assertEqual(t0.text_transform, "uppercase")
        self.assertEqual(t0.text_rendering, "optimizeLegibility")
        self.assertEqual(t0.xml_lang, "fr")
        self.assertEqual(t0.style_name, "Heading")
        self.assertEqual(t0.jas_aa_mode, "strong")
        self.assertEqual(t0.jas_kerning_mode, "optical")
        self.assertIs(t0.jas_fractional_widths, True)
        self.assertIs(t0.jas_no_break, True)
        self.assertIs(t1.jas_fractional_widths, False)
        self.assertIs(t1.jas_no_break, False)

        saved = document_to_svg(doc)
        reopened = svg_to_document(saved)
        self.assertEqual(document_to_test_json(reopened), document_to_test_json(doc))

    def test_tspan_string_attrs_escape_quotes_in_json_and_svg(self):
        import json
        from geometry.test_json import document_to_test_json

        val = 'a "b" & <c>'
        escaped = 'a &quot;b&quot; &amp; &lt;c&gt;'
        cases = (
            ("jas:style-name", "style_name"),
            ("jas:aa-mode", "jas_aa_mode"),
            ("jas:kerning-mode", "jas_kerning_mode"),
            ("font-variant", "font_variant"),
            ("text-transform", "text_transform"),
            ("text-rendering", "text_rendering"),
            ("xml:lang", "xml_lang"),
            ("font-family", "font_family"),
            ("font-weight", "font_weight"),
            ("font-style", "font_style"),
            ("jas:list-style", "jas_list_style"),
            ("jas:role", "jas_role"),
            ("text-align", "text_align"),
            ("text-align-last", "text_align_last"),
            ("jas:single-word-justify", "jas_single_word_justify"),
        )
        for svg_attr, json_key in cases:
            with self.subTest(attr=svg_attr):
                svg = (
                    '<svg xmlns="http://www.w3.org/2000/svg" xmlns:jas="urn:jas:1" viewBox="0 0 100 100">'
                    '<g><text x="1" y="9" font-family="sans-serif" font-size="16" fill="rgb(0,0,0)"'
                    ' stroke="none" xml:space="preserve">'
                    f'<tspan {svg_attr}="{escaped}">one</tspan>'
                    '</text></g></svg>'
                )
                doc = svg_to_document(svg)
                canon = document_to_test_json(doc)
                parsed = json.loads(canon)
                span_json = parsed["layers"][0]["children"][0]["tspans"][0]
                self.assertEqual(span_json[json_key], val)
                saved = document_to_svg(doc)
                if svg_attr == "text-transform":
                    # Item 281 saves text-transform in CSS style="..." (escaped), and Item 287 rejects invalid CSS keywords on reopen.
                    self.assertIn(f"text-transform: {escaped}", saved)
                    continue
                reopened = svg_to_document(saved)
                self.assertEqual(len(reopened.layers[0].children), 1)
                self.assertEqual(document_to_test_json(reopened), canon)

    def test_tspan_empty_xml_lang_is_empty_string_not_none(self):
        from geometry.test_json import document_to_test_json

        svg = (
            '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">'
            '<g><text x="1" y="9" font-family="sans-serif" font-size="16" fill="rgb(0,0,0)"'
            ' stroke="none" xml:space="preserve">'
            '<tspan xml:lang="">A</tspan><tspan>B</tspan>'
            '</text></g></svg>'
        )
        doc = svg_to_document(svg)
        t0, t1 = doc.layers[0].children[0].tspans
        self.assertEqual(t0.xml_lang, "")
        self.assertIsNone(t1.xml_lang)
        reopened = svg_to_document(document_to_svg(doc))
        r0, r1 = reopened.layers[0].children[0].tspans
        self.assertEqual(r0.xml_lang, "")
        self.assertIsNone(r1.xml_lang)
        self.assertEqual(document_to_test_json(reopened), document_to_test_json(doc))
class TspanTextDecorationNoneRoundtripTest(absltest.TestCase):
    """`<tspan text-decoration="none">` clears an inherited `<text>`
    decoration and must serialize back as `text-decoration="none"` rather than
    being omitted (which would re-inherit the parent's underline on reopen)."""

    def test_tspan_text_decoration_none_preserved_on_save(self):
        from geometry.test_json import document_to_test_json

        svg = (
            '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">'
            '<g><text x="1" y="9" font-family="sans-serif" font-size="16"'
            ' text-decoration="underline" fill="rgb(0,0,0)" stroke="none"'
            ' xml:space="preserve">'
            '<tspan text-decoration="none">plain</tspan>'
            '<tspan>under</tspan>'
            '<tspan text-decoration="line-through">strike</tspan>'
            '</text></g></svg>'
        )
        doc = svg_to_document(svg)
        t0, t1, t2 = doc.layers[0].children[0].tspans
        self.assertEqual(t0.text_decoration, ())
        self.assertIsNone(t1.text_decoration)
        self.assertEqual(t2.text_decoration, ("line-through",))

        saved = document_to_svg(doc)
        self.assertIn('<tspan text-decoration="none">plain</tspan>', saved)
        self.assertIn('<tspan>under</tspan>', saved)
        self.assertIn('<tspan text-decoration="line-through">strike</tspan>', saved)

        reopened = svg_to_document(saved)
        r0, r1, r2 = reopened.layers[0].children[0].tspans
        self.assertEqual(r0.text_decoration, ())
        self.assertIsNone(r1.text_decoration)
        self.assertEqual(r2.text_decoration, ("line-through",))
        self.assertEqual(document_to_test_json(reopened), document_to_test_json(doc))


class GradientPlaceRoundsHalfAwayFromZeroTest(absltest.TestCase):
    """A file's gradient is placed to 1e-9 of the shape's box, and a half goes
    away from zero, as in Rust and Swift. A box 1024 wide makes such halves."""

    def _fill(self, gradient: str, width: int = 1024):
        svg = (
            '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024">'
            f'<defs>{gradient}</defs>'
            f'<rect x="0" y="0" width="{width}" height="1024" fill="url(#g)"/></svg>'
        )
        return svg_to_document(svg).layers[0].children[0].fill_gradient

    def test_a_centre_beside_the_box(self):
        for cx, want in (("-1", -0.000976563), ("1", 0.000976563)):
            with self.subTest(cx=cx):
                g = self._fill(
                    f'<radialGradient id="g" gradientUnits="userSpaceOnUse" cx="{cx}" cy="512" r="300">'
                    '<stop offset="0" stop-color="red"/><stop offset="1" stop-color="blue"/></radialGradient>')
                self.assertEqual(g.center_x, want)

    def test_a_stop_on_a_half(self):
        g = self._fill(
            '<linearGradient id="g" x1="0" y1="0" x2="1" y2="0"><stop offset="0" stop-color="red"/>'
            '<stop offset="0.000732421875" stop-color="lime"/><stop offset="1" stop-color="blue"/></linearGradient>', width=768)
        # The box's diagonal is 1280, so the file's line is 20 to 80 of ours and
        # the stop is at 20.0439453125: to the even digit it would end in 2.
        self.assertIn(20.043945313, [stop.location for stop in g.stops])


class SettleTextFullTest(absltest.TestCase):
    """Unified iterative `foreign::settle_text` in Python: places, units,
    inherited font, spacing, dominant-baseline, nested `<tspan>`/`<a>` gather,
    whitespace folding, multi-line joining/splitting, and fill hoisting."""

    def test_deep_nested_tspans_do_not_overflow_stack(self):
        svg = (
            '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">'
            '<text x="0" y="20">' + "<tspan>" * 2000 + "hi" + "</tspan>" * 2000 + "</text></svg>"
        )
        doc = svg_to_document(svg)
        t = doc.layers[0].children[0]
        self.assertEqual(t.content, "hi")

    def test_foreign_text_without_tspan_settles_place_units_font_and_spacing(self):
        svg = (
            '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 100">'
            '<g font-family="Georgia" font-size="16">'
            '<text x="1em" y="2em" dominant-baseline="middle"'
            ' letter-spacing="2px" line-height="150%">hi</text>'
            '</g></svg>'
        )
        doc = svg_to_document(svg)
        t = doc.layers[0].children[0]
        self.assertEqual(t.font_family, "Georgia")
        self.assertAlmostEqual(t.x, 12.0, places=6)          # 1em = 16px = 12pt
        # baseline y = 32px + 0.27*16 = 36.32px -> 27.24pt; top = y - 0.8*12 = 17.64pt
        self.assertAlmostEqual(t.y, 17.64, places=6)
        self.assertEqual(t.letter_spacing, "0.125em")
        self.assertEqual(t.line_height, "18pt")

    def test_tspan_spacing_units_and_words(self):
        svg = (
            '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 100">'
            '<text x="0" y="20" font-size="16">'
            '<tspan letter-spacing="2px" line-height="24px" baseline-shift="super">hi</tspan>'
            '</text></svg>'
        )
        doc = svg_to_document(svg)
        ts = doc.layers[0].children[0].tspans[0]
        self.assertAlmostEqual(ts.letter_spacing, 0.125, places=6)
        self.assertAlmostEqual(ts.line_height, 18.0, places=6)  # 24px, in points
        self.assertAlmostEqual(ts.baseline_shift, 6.9, places=6)  # (16 * 0.575)px * 0.75 = 6.9pt

    def test_multiline_join_split_and_unanimous_fill_hoist(self):
        # Uniform pitch -> single Text with \n and line-height, unanimous fill hoisted.
        svg_join = (
            '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 100">'
            '<text x="10" y="20" font-size="16">'
            '<tspan x="10" y="20" fill="red">A</tspan>'
            '<tspan x="10" y="40" fill="red">B</tspan>'
            '<tspan x="10" y="60" fill="red">C</tspan>'
            '</text></svg>'
        )
        doc_j = svg_to_document(svg_join)
        t = doc_j.layers[0].children[0]
        self.assertEqual(t.content, "A\nB\nC")
        self.assertEqual(t.line_height, "15pt")
        self.assertAlmostEqual(t.fill.color.r, 1.0, places=6)
        self.assertTrue(all(sp.fill is None for sp in t.tspans))

        # Different x positions -> split into Group of two Texts.
        svg_split = (
            '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 100">'
            '<text x="0" y="20" font-size="16">'
            '<tspan x="10" y="20">Left</tspan>'
            '<tspan x="80" y="20">Right</tspan>'
            '</text></svg>'
        )
        doc_s = svg_to_document(svg_split)
        self.assertEqual(len(doc_s.layers[0].children), 2)
        self.assertEqual(doc_s.layers[0].children[0].content, "Left")
        self.assertEqual(doc_s.layers[0].children[1].content, "Right")

    def test_inline_link_flattens_and_keeps_words(self):
        svg = (
            '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 100">'
            '<text x="0" y="20">one <a fill="red">two</a> three</text></svg>'
        )
        doc = svg_to_document(svg)
        t = doc.layers[0].children[0]
        self.assertEqual(t.content, "one two three")
        self.assertEqual(len(t.tspans), 3)
        self.assertIsNotNone(t.tspans[1].fill)
        self.assertAlmostEqual(t.tspans[1].fill.color.r, 1.0, places=6)

    def test_alignment_baseline_settles_to_tspan_baseline_shift(self):
        svg = (
            '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 240 160">'
            '<text x="20" y="90" font-family="Helvetica" font-size="40">'
            'A<tspan alignment-baseline="middle">B<tspan>C</tspan>'
            '<tspan alignment-baseline="inherit">D</tspan></tspan>'
            '</text>'
            '<text x="20" y="90" font-family="Helvetica" font-size="40" dominant-baseline="middle">'
            'E<tspan alignment-baseline="alphabetic">F</tspan>'
            '</text>'
            '</svg>'
        )
        doc = svg_to_document(svg)
        t1, t2 = doc.layers[0].children
        self.assertEqual([sp.content for sp in t1.tspans], ["A", "B", "C", "D"])
        self.assertIsNone(t1.tspans[0].baseline_shift)
        self.assertAlmostEqual(t1.tspans[1].baseline_shift, -8.1, places=6)
        self.assertIsNone(t1.tspans[2].baseline_shift)
        self.assertAlmostEqual(t1.tspans[3].baseline_shift, -8.1, places=6)
        self.assertEqual([sp.content for sp in t2.tspans], ["E", "F"])
        self.assertIsNone(t2.tspans[0].baseline_shift)
        self.assertAlmostEqual(t2.tspans[1].baseline_shift, 8.1, places=6)
        self.assertNotIn("alignment-baseline", document_to_svg(doc))

        # MED-1: non-inherited alignment-baseline must not copy across <use>/<symbol> fold
        # unless child says inherit; MED-2: <a baseline-shift alignment-baseline> round
        # <textPath> applies baseline-shift on <text> (Item 295 convention; no alignment-baseline)
        # to the path text and sums both on direct sibling text.
        svg2 = (
            '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 240 160">'
            '<defs>'
            '<text id="u1" x="10" y="40" font-family="Helvetica" font-size="40">U</text>'
            '<text id="u2" x="10" y="40" font-family="Helvetica" font-size="40" alignment-baseline="inherit">V</text>'
            '<path id="p" d="M10 100 L210 100"/>'
            '</defs>'
            '<use href="#u1" alignment-baseline="middle"/>'
            '<use href="#u2" alignment-baseline="middle"/>'
            '<text x="10" y="100" font-family="Helvetica" font-size="40">'
            '<a href="#x" baseline-shift="10px" alignment-baseline="middle">A<textPath href="#p">B</textPath></a>'
            '</text>'
            '</svg>'
        )
        doc2 = svg_to_document(svg2)
        u1, u2 = doc2.layers[0].children[0], doc2.layers[0].children[1]
        self.assertIsNone(u1.tspans[0].baseline_shift)
        self.assertAlmostEqual(u2.tspans[0].baseline_shift, -8.1, places=6)
        split_layer = doc2.layers[1]
        sib_text, path_text = split_layer.children[0], split_layer.children[1]
        self.assertAlmostEqual(sib_text.tspans[0].baseline_shift, -0.6, places=6)
        self.assertEqual(path_text.baseline_shift, "7.5pt")
        self.assertIsNone(path_text.tspans[0].baseline_shift)

    def test_kept_carriage_return_escaped_and_round_tripped(self):
        import xml.etree.ElementTree as ET
        from geometry.svg import _escape_xml

        self.assertEqual(_escape_xml("a\r\nb"), "a&#13;\nb")
        self.assertEqual(_escape_xml("a\rb"), "a&#13;b")
        self.assertEqual(_escape_xml('&\r"'), "&amp;&#13;&quot;")

        for body, want in [
            ('<text x="10" y="50" font-family="sans-serif" font-size="16" xml:space="preserve">a&#13;&#10;b</text>', "a\r\nb"),
            ('<text x="10" y="50" font-family="sans-serif" font-size="16" xml:space="preserve">a&#13;b</text>', "a\rb"),
            ('<text x="10" y="50" font-family="sans-serif" font-size="16" xml:space="preserve">a&#13;&#10;b&#10;c</text>', "a\r\nb\nc"),
            ('<text font-family="sans-serif" font-size="16" xml:space="preserve"><textPath path="M10,50 L180,50">a&#13;&#10;b</textPath></text>', "a\r\nb"),
            ('<text x="10" y="50" font-family="sans-serif" font-size="16" xml:space="preserve"><tspan>a&#13;&#10;b</tspan><tspan fill="rgb(255,0,0)">c</tspan></text>', "a\r\nbc"),
        ]:
            svg = f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 100">{body}</svg>'
            d1 = svg_to_document(svg)
            self.assertEqual(d1.layers[0].children[0].content, want)
            s1 = document_to_svg(d1)
            self.assertNotIn("\r", s1)
            self.assertIn("&#13;", s1)
            ET.fromstring(s1)
            d2 = svg_to_document(s1)
            self.assertEqual(d2.layers[0].children[0].content, want)
            self.assertEqual(document_to_svg(d2), s1)

        attr_svg = (
            '<svg xmlns="http://www.w3.org/2000/svg" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" viewBox="0 0 100 100">'
            '<g inkscape:groupmode="layer" inkscape:label="a&#13;b"><rect width="10" height="10"/></g></svg>'
        )
        ad1 = svg_to_document(attr_svg)
        self.assertEqual(ad1.layers[0].name, "a\rb")
        as1 = document_to_svg(ad1)
        self.assertNotIn("\r", as1)
        self.assertIn('inkscape:label="a&#13;b"', as1)
        ET.fromstring(as1)
        ad2 = svg_to_document(as1)
        self.assertEqual(ad2.layers[0].name, "a\rb")
        self.assertEqual(document_to_svg(ad2), as1)

        from geometry.element import ReferenceElem
        from geometry.svg import _link_to, _link_fragment_id
        for tid, want_href in [
            ("a\r", "#a%0D"),
            ("a\rb", "#a%0Db"),
            ("a%0Db", "#a%250Db"),
            ("a\t", "#a%20"),
            ("a\n", "#a%20"),
        ]:
            self.assertEqual(_link_to(tid), want_href)
            xml = f'<svg xmlns="http://www.w3.org/2000/svg"><rect id="{_escape_xml(tid)}"/><use href="{_link_to(tid)}"/></svg>'
            root = ET.fromstring(xml)
            self.assertEqual(root[0].attrib["id"], _link_fragment_id(root[1].attrib["href"]))

        link_doc = Document(layers=(Layer(name="Layer 1", children=(
            Rect(x=10, y=10, width=20, height=20, id="a\rb"),
            ReferenceElem(target="a\rb"),
            Rect(x=10, y=40, width=20, height=20, id="c\r"),
            ReferenceElem(target="c\r"),
        )),))
        ls1 = document_to_svg(link_doc)
        self.assertNotIn("\r", ls1)
        self.assertIn('id="a&#13;b"', ls1)
        self.assertIn('href="#a%0Db"', ls1)
        self.assertIn('id="c&#13;"', ls1)
        self.assertIn('href="#c%0D"', ls1)
        ld2 = svg_to_document(ls1)
        self.assertEqual(ld2.layers[0].children[0].id, "a\rb")
        self.assertEqual(ld2.layers[0].children[1].target, "a\rb")
        self.assertEqual(ld2.layers[0].children[2].id, "c\r")
        self.assertEqual(ld2.layers[0].children[3].target, "c\r")
        self.assertEqual(document_to_svg(ld2), ls1)

    def test_fill_none_ignores_fill_opacity_when_comparing_ranges(self):
        def first_text(body: str):
            doc = svg_to_document(f'<svg xmlns="http://www.w3.org/2000/svg" width="200" height="70">{body}</svg>')
            return doc.layers[0].children[0]

        for body in (
            '<text x="10" y="50" fill="#fc0"><tspan fill="none" fill-opacity=".5" stroke="#00c">A</tspan><tspan fill="none" stroke="#090">N</tspan></text>',
            '<text x="10" y="50" fill="#fc0"><tspan fill="none" stroke="#00c">A</tspan><tspan fill="none" fill-opacity=".5" stroke="#090">N</tspan></text>',
            '<text x="10" y="50" fill="#fc0"><tspan fill=" NONE " fill-opacity=".5" stroke="#00c">A</tspan><tspan fill="none" stroke="#090">N</tspan></text>',
        ):
            t = first_text(body)
            self.assertIsNone(t.fill, body)
            self.assertIsNone(t.tspans[0].fill, body)
            self.assertIsNone(t.tspans[1].fill, body)

        # Non-lifted: parent fill="none" fill-opacity=".5", first span repeats fill="none" with another opacity,
        # second span has solid fill and still inherits parent fill-opacity=".5".
        t_mixed = first_text(
            '<text x="10" y="50" fill="none" fill-opacity=".5">'
            '<tspan fill="none" fill-opacity=".2" stroke="#00c">A</tspan>'
            '<tspan fill="#c00" stroke="#090">N</tspan></text>'
        )
        self.assertIsNone(t_mixed.fill)
        self.assertIsNone(t_mixed.tspans[0].fill)
        self.assertIsNotNone(t_mixed.tspans[1].fill)
        self.assertAlmostEqual(t_mixed.tspans[1].fill.opacity, 0.5, places=6)

        # Control: solid fill with differing fill-opacity stays distinct and is not lifted.
        t_solid = first_text(
            '<text x="10" y="50" fill="#fc0">'
            '<tspan fill="#00c" fill-opacity=".5" stroke="#00c">A</tspan>'
            '<tspan fill="#00c" stroke="#090">N</tspan></text>'
        )
        self.assertIsNotNone(t_solid.fill)
        self.assertAlmostEqual(t_solid.fill.color.r, 1.0, places=6)
        self.assertAlmostEqual(t_solid.tspans[0].fill.opacity, 0.5, places=6)
        self.assertAlmostEqual(t_solid.tspans[1].fill.opacity, 1.0, places=6)

        # Control: a single fill="none" fill-opacity=".5" span inside a filled text keeps fill="none" without fill-opacity.
        t_one = first_text(
            '<text x="10" y="50" fill="#fc0"><tspan>A</tspan>'
            '<tspan fill="none" fill-opacity=".5" stroke="#090">N</tspan></text>'
        )
        self.assertIsNotNone(t_one.fill)
        self.assertIsNone(t_one.tspans[0].fill)
        self.assertEqual(t_one.tspans[1].fill, "none")

    def test_unnamed_defs_children_are_not_masters(self):
        from geometry.element import Rect

        unnamed = svg_to_document(
            '<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100">'
            '<defs><g><rect width="10" height="10"/></g><rect id="" width="10" height="10"/></defs>'
            '</svg>'
        )
        self.assertEqual(unnamed.symbols, ())

        named = svg_to_document(
            '<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100">'
            '<defs><g id="m"><rect width="10" height="10" fill="#f00"/></g></defs>'
            '</svg>'
        )
        self.assertEqual([s.id for s in named.symbols], ["m"])

        empty_wrap = svg_to_document(
            '<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100">'
            '<defs><g id=""><rect id="inner" width="20" height="20" fill="#f00" stroke="none"/></g></defs>'
            '<use href="#inner"/></svg>'
        )
        self.assertEqual(empty_wrap.symbols, ())
        self.assertEqual(len(empty_wrap.layers[0].children), 1)
        self.assertIsInstance(empty_wrap.layers[0].children[0], Rect)

    def test_missing_stroke_gradient_url_paints_none_or_fallback(self):
        """Row 900: stroke='url(#no)' without a matching gradient paints none
        (including 'none'/'transparent' fallbacks), keeps explicit fallback
        colours, and keeps a placeholder Stroke for real or jas:stroke-gradient."""
        for stroke_val in ("url(#no)", "url(#no) none", "url(#no) transparent"):
            svg = (
                '<svg xmlns="http://www.w3.org/2000/svg" width="60" height="60">'
                f'<rect x="5" y="5" width="40" height="40" fill="none" stroke="{stroke_val}" stroke-width="6"/>'
                "</svg>"
            )
            r = svg_to_document(svg).layers[0].children[0]
            self.assertIsNone(r.stroke, f"{stroke_val} must not paint a black stroke")
            self.assertIsNone(r.stroke_gradient)

        svg_fb = (
            '<svg xmlns="http://www.w3.org/2000/svg" width="60" height="60">'
            '<rect x="5" y="5" width="40" height="40" fill="none" stroke="url(#no) red" stroke-width="6"/>'
            "</svg>"
        )
        r_fb = svg_to_document(svg_fb).layers[0].children[0]
        self.assertIsNotNone(r_fb.stroke)
        self.assertEqual(r_fb.stroke.color.to_rgba(), (1.0, 0.0, 0.0, 1.0))
        self.assertIsNone(r_fb.stroke_gradient)

        # Control: real gradient keeps Stroke + stroke_gradient.
        svg_real = (
            '<svg xmlns="http://www.w3.org/2000/svg" width="60" height="60">'
            '<defs><linearGradient id="g"><stop offset="0" stop-color="red"/><stop offset="1" stop-color="blue"/></linearGradient></defs>'
            '<rect x="5" y="5" width="40" height="40" fill="none" stroke="url(#g)" stroke-width="6"/>'
            "</svg>"
        )
        r_real = svg_to_document(svg_real).layers[0].children[0]
        self.assertIsNotNone(r_real.stroke)
        self.assertEqual(r_real.stroke.color.to_rgba(), (0.0, 0.0, 0.0, 1.0))
        self.assertIsNotNone(r_real.stroke_gradient)

        # Control: jas:stroke-gradient with missing url(#no) still keeps Stroke + stroke_gradient.
        jas_grad = (
            '{&quot;angle&quot;:0.0,&quot;aspect_ratio&quot;:100.0,&quot;dither&quot;:false,'
            '&quot;method&quot;:&quot;classic&quot;,&quot;nodes&quot;:[],&quot;stops&quot;:'
            '[{&quot;color&quot;:{&quot;a&quot;:1.0,&quot;b&quot;:0.0,&quot;g&quot;:0.0,&quot;r&quot;:1.0,&quot;space&quot;:&quot;rgb&quot;},'
            '&quot;location&quot;:0.0,&quot;midpoint_to_next&quot;:50.0,&quot;opacity&quot;:100.0},'
            '{&quot;color&quot;:{&quot;a&quot;:1.0,&quot;b&quot;:1.0,&quot;g&quot;:0.0,&quot;r&quot;:0.0,&quot;space&quot;:&quot;rgb&quot;},'
            '&quot;location&quot;:100.0,&quot;midpoint_to_next&quot;:50.0,&quot;opacity&quot;:100.0}],'
            '&quot;stroke_sub_mode&quot;:&quot;within&quot;,&quot;type&quot;:&quot;linear&quot;}'
        )
        svg_jas = (
            '<svg xmlns="http://www.w3.org/2000/svg" xmlns:jas="urn:jas:1" width="60" height="60">'
            f'<rect jas:stroke-gradient="{jas_grad}" x="5" y="5" width="40" height="40" fill="none" stroke="url(#no)" stroke-width="6"/>'
            "</svg>"
        )
        r_jas = svg_to_document(svg_jas).layers[0].children[0]
        self.assertIsNotNone(r_jas.stroke)
        self.assertIsNotNone(r_jas.stroke_gradient)

    def test_external_dtd_skipped_entity_in_text_and_unread(self):
        from geometry.svg import try_svg_to_document, _svg_unread_parts_counted

        svg = (
            '<!DOCTYPE svg SYSTEM "x.dtd">'
            '<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink">'
            '<defs><filter id="f"/><rect id="r" width="10" height="10"/></defs>'
            '<use xlink:href="#r" filter="url(#f)"/>'
            '<text id="t1" x="10" y="20">a&g;b</text>'
            '</svg>'
        )
        doc = try_svg_to_document(svg)
        self.assertIsNotNone(doc)
        kids = doc.layers[0].children
        self.assertEqual(len(kids), 2)
        self.assertEqual(kids[1].id, "t1")
        self.assertEqual(kids[1].content, "ab")
        parts, _, _ = _svg_unread_parts_counted(svg)
        self.assertIn("filter", parts)
        # Without an external DTD, or with a truncated root after skipped entity, still refused.
        self.assertIsNone(try_svg_to_document('<!DOCTYPE svg><svg xmlns="http://www.w3.org/2000/svg"><text>a&g;b</text></svg>'))
        self.assertIsNone(try_svg_to_document('<!DOCTYPE svg SYSTEM "x.dtd"><svg xmlns="http://www.w3.org/2000/svg"><text>a&g;b</text>'))
        # Encoding declaration ISO-8859-1 on a decoded str must still decode UTF-8 bytes as UTF-8.
        latin1_decl = (
            '<?xml version="1.0" encoding="ISO-8859-1"?>'
            '<!DOCTYPE svg SYSTEM "x.dtd">'
            '<svg xmlns="http://www.w3.org/2000/svg"><text x="10" y="20">caf\u00e9&g;</text></svg>'
        )
        doc_l1 = try_svg_to_document(latin1_decl)
        self.assertIsNotNone(doc_l1)
        self.assertEqual(doc_l1.layers[0].children[0].content, "caf\u00e9")

    def test_foreign_text_and_plain_twin_match_expected_golden(self):
        import json
        from pathlib import Path
        from geometry.test_json import document_to_test_json

        fixtures = Path(__file__).resolve().parents[2] / "test_fixtures"
        exp_text = (fixtures / "expected" / "foreign_text.json").read_text(encoding="utf-8")
        exp_plain = (fixtures / "expected" / "foreign_text_plain.json").read_text(encoding="utf-8")
        self.assertEqual(exp_text, exp_plain)
        expected = json.loads(exp_text)
        for name in ("foreign_text", "foreign_text_plain"):
            svg = (fixtures / "svg" / f"{name}.svg").read_text(encoding="utf-8")
            got = json.loads(document_to_test_json(svg_to_document(svg)))
            self.assertEqual(got, expected, name)


if __name__ == "__main__":
    absltest.main()
