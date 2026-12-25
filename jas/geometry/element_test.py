import math
import os
import sys

from absl.testing import absltest

# Ensure repo root is on sys.path so `workspace_interpreter.*` imports
# resolve when the test runs via pytest from the repo root.
_REPO_ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
if _REPO_ROOT not in sys.path:
    sys.path.insert(0, _REPO_ROOT)

from geometry.element import (
    BlendMode, Color, RgbColor, HsbColor, CmykColor,
    Fill, Mask, Stroke, LineCap, LineJoin, Transform,
    MoveTo, LineTo, CurveTo, SmoothCurveTo, QuadTo, SmoothQuadTo, ArcTo, ClosePath,
    flatten_path_commands,
    Line, Rect, Circle, Ellipse, Polyline, Polygon, Path, Text, TextPath, Group, Layer,
    path_point_at_offset, path_closest_offset, path_distance_to_point, path_length, PathWalk,
    clear_ids, CompoundShape, CompoundOperation,
    with_fill, with_stroke,
    Gradient, GradientStop, GradientNode, GradientType, GradientMethod, StrokeSubMode,
)


class ElementTest(absltest.TestCase):
    """Test SVG-conforming immutable document elements."""

    def test_color_defaults(self):
        c = RgbColor(1.0, 0.0, 0.0)
        self.assertEqual(c.a, 1.0)

    def test_color_immutable(self):
        c = RgbColor(1.0, 0.0, 0.0)
        with self.assertRaises(AttributeError):
            c.r = 0.5

    def test_stroke_defaults(self):
        s = Stroke(RgbColor(0, 0, 0))
        self.assertEqual(s.width, 1.0)
        self.assertEqual(s.linecap, LineCap.BUTT)
        self.assertEqual(s.linejoin, LineJoin.MITER)

    def test_transform_identity(self):
        t = Transform()
        self.assertEqual((t.a, t.b, t.c, t.d, t.e, t.f), (1, 0, 0, 1, 0, 0))

    def test_transform_translate(self):
        t = Transform.translate(10, 20)
        self.assertEqual(t.e, 10)
        self.assertEqual(t.f, 20)

    def test_transform_scale(self):
        t = Transform.scale(2, 3)
        self.assertEqual(t.a, 2)
        self.assertEqual(t.d, 3)

    def test_transform_rotate(self):
        t = Transform.rotate(90)
        self.assertAlmostEqual(t.a, 0, places=10)
        self.assertAlmostEqual(t.b, 1, places=10)

    def test_transform_scale_uniform(self):
        t = Transform.scale(3)
        self.assertEqual(t.a, 3)
        self.assertEqual(t.d, 3)

    def test_line_bounds(self):
        ln = Line(x1=0, y1=0, x2=10, y2=20)
        self.assertEqual(ln.bounds(), (0, 0, 10, 20))

    def test_line_reversed(self):
        ln = Line(x1=10, y1=20, x2=0, y2=0)
        self.assertEqual(ln.bounds(), (0, 0, 10, 20))

    def test_line_immutable(self):
        ln = Line(x1=0, y1=0, x2=10, y2=10)
        with self.assertRaises(AttributeError):
            ln.x1 = 5

    def test_rect_bounds(self):
        r = Rect(x=5, y=10, width=100, height=50)
        self.assertEqual(r.bounds(), (5, 10, 100, 50))

    def test_group_boxes_hold_a_turned_member_where_it_is_drawn(self):
        # The second member wears a quarter turn and lies at (40, 0)-(50, 20),
        # not at its stored (0, 0)-(20, 10).
        turned = Rect(x=0, y=0, width=20, height=10,
                      transform=Transform(a=0, b=1, c=-1, d=0, e=50, f=0))
        g = Group(children=(Rect(x=0, y=0, width=10, height=10), turned))
        self.assertEqual(g.geometric_bounds(), (0, 0, 50, 20))
        self.assertEqual(g.bounds(), (0, 0, 50, 20))

    def test_rect_rounded(self):
        r = Rect(x=0, y=0, width=10, height=10, rx=2, ry=2)
        self.assertEqual(r.rx, 2)
        self.assertEqual(r.ry, 2)

    def test_rect_immutable(self):
        r = Rect(x=0, y=0, width=10, height=10)
        with self.assertRaises(AttributeError):
            r.x = 5

    def test_circle_bounds(self):
        c = Circle(cx=50, cy=50, r=25)
        self.assertEqual(c.bounds(), (25, 25, 50, 50))

    def test_circle_with_fill_and_stroke(self):
        c = Circle(cx=50, cy=50, r=25,
                   fill=Fill(RgbColor(0, 1, 0)),
                   stroke=Stroke(RgbColor(0, 0, 0), width=3.0))
        self.assertEqual(c.fill.color.g, 1.0)
        self.assertEqual(c.stroke.width, 3.0)

    def test_ellipse_bounds(self):
        e = Ellipse(cx=50, cy=50, rx=25, ry=15)
        self.assertEqual(e.bounds(), (25, 35, 50, 30))

    def test_ellipse_with_fill_and_stroke(self):
        e = Ellipse(cx=50, cy=50, rx=25, ry=15,
                    fill=Fill(RgbColor(0, 0, 1)),
                    stroke=Stroke(RgbColor(1, 1, 1), linecap=LineCap.SQUARE))
        self.assertEqual(e.fill.color.b, 1.0)
        self.assertEqual(e.stroke.linecap, LineCap.SQUARE)

    def test_polyline_bounds(self):
        pl = Polyline(points=((0, 0), (10, 5), (20, 0)))
        self.assertEqual(pl.bounds(), (0, 0, 20, 5))

    def test_empty_polyline(self):
        pl = Polyline(points=())
        self.assertEqual(pl.bounds(), (0, 0, 0, 0))

    def test_polygon_bounds(self):
        pg = Polygon(points=((0, 0), (10, 0), (5, 10)))
        self.assertEqual(pg.bounds(), (0, 0, 10, 10))

    def test_empty_polygon(self):
        pg = Polygon(points=())
        self.assertEqual(pg.bounds(), (0, 0, 0, 0))

    def test_path_bounds(self):
        p = Path(d=(MoveTo(0, 0), LineTo(10, 20), LineTo(5, 15), ClosePath()))
        self.assertEqual(p.bounds(), (0, 0, 10, 20))

    def test_path_cubic_bezier(self):
        p = Path(d=(MoveTo(0, 0), CurveTo(5, 10, 15, 10, 20, 0)))
        bx, by, bw, bh = p.bounds()
        self.assertAlmostEqual(bx, 0)
        self.assertAlmostEqual(by, 0)
        self.assertAlmostEqual(bw, 20)
        self.assertAlmostEqual(bh, 7.5)  # true Bezier extremum, not control point

    def test_path_smooth_curve_to(self):
        p = Path(d=(MoveTo(0, 0), CurveTo(1, 2, 3, 4, 5, 6), SmoothCurveTo(8, 9, 10, 12)))
        self.assertEqual(p.bounds(), (0, 0, 10, 12))

    def test_path_quad_to(self):
        p = Path(d=(MoveTo(0, 0), QuadTo(5, 10, 10, 0)))
        bx, by, bw, bh = p.bounds()
        self.assertAlmostEqual(bx, 0)
        self.assertAlmostEqual(by, 0)
        self.assertAlmostEqual(bw, 10)
        self.assertAlmostEqual(bh, 5.0)  # true Bezier extremum, not control point

    def test_path_arc_extrema_large_arc(self):
        # Long-way arc from (10,0) to (0,10): SVG picks center (10,10) and
        # sweeps the 3/4 reaching (20,10),(10,20),(0,0). Endpoint-only bounds
        # would wrongly be (0,0,10,10); extrema-aware bounds reach (0,0,20,20).
        p = Path(d=(MoveTo(10, 0),
                    ArcTo(10, 10, 0, True, True, 0, 10)))
        bx, by, bw, bh = p.bounds()
        self.assertAlmostEqual(bx, 0)
        self.assertAlmostEqual(by, 0)
        self.assertAlmostEqual(bw, 20)
        self.assertAlmostEqual(bh, 20)

    def test_path_arc_zero_radius_is_line(self):
        p = Path(d=(MoveTo(0, 0),
                    ArcTo(0, 0, 0, False, False, 100, 50)))
        self.assertEqual(p.bounds(), (0, 0, 100, 50))

    def test_flatten_multi_subpath_closes_to_subpath_start(self):
        # Two disjoint squares. Each Z must close to the CURRENT subpath
        # start, not the whole-path first point. The second Z closing to
        # (0,0) instead of (20,0) was the multi-subpath divergence.
        d = (MoveTo(0, 0), LineTo(10, 0), LineTo(10, 10), LineTo(0, 10), ClosePath(),
             MoveTo(20, 0), LineTo(30, 0), LineTo(30, 10), LineTo(20, 10), ClosePath())
        pts = flatten_path_commands(d)
        self.assertEqual(pts, [
            (0, 0), (10, 0), (10, 10), (0, 10), (0, 0),
            (20, 0), (30, 0), (30, 10), (20, 10), (20, 0),
        ])

    def test_path_smooth_quad_to(self):
        p = Path(d=(MoveTo(0, 0), QuadTo(5, 10, 10, 0), SmoothQuadTo(20, 5)))
        bx, by, bw, bh = p.bounds()
        self.assertAlmostEqual(bx, 0)
        self.assertAlmostEqual(by, 0)
        self.assertAlmostEqual(bw, 20)
        self.assertAlmostEqual(bh, 5.0)  # tight quadratic bounds

    def test_path_arc_to(self):
        # Semicircle from (0,0) to (50,0), r=25: bulges 25 units off the chord.
        # (Previously asserted height 0 — the endpoint-only bug this fixes.)
        p = Path(d=(MoveTo(0, 0), ArcTo(rx=25, ry=25, x_rotation=0, large_arc=True, sweep=False, x=50, y=0)))
        self.assertEqual(p.bounds(), (0, 0, 50, 25.0))

    def test_path_empty(self):
        p = Path(d=())
        self.assertEqual(p.bounds(), (0, 0, 0, 0))

    def test_path_with_fill_and_stroke(self):
        fill = Fill(RgbColor(1, 0, 0))
        stroke = Stroke(RgbColor(0, 0, 0), width=2.0, linecap=LineCap.ROUND)
        p = Path(d=(MoveTo(0, 0), LineTo(10, 10), ClosePath()), fill=fill, stroke=stroke)
        self.assertEqual(p.fill.color.r, 1.0)
        self.assertEqual(p.stroke.width, 2.0)
        self.assertEqual(p.stroke.linecap, LineCap.ROUND)

    def test_text_bounds(self):
        t = Text(x=10, y=30, content="Hello")
        x, y, w, h = t.bounds()
        self.assertEqual(x, 10)
        self.assertEqual(y, 30)  # y is treated as the top edge
        self.assertGreater(w, 0)
        self.assertEqual(h, 16)

    def test_text_bounds_multiline(self):
        t = Text(x=0, y=0, content="ab\nc")
        _, _, _, h = t.bounds()
        # 16, and one Auto leading (120 percent) for the second line.
        self.assertAlmostEqual(h, 35.2)

    def test_text_attributes(self):
        t = Text(x=0, y=0, content="Hi", font_family="monospace", font_size=24.0)
        self.assertEqual(t.font_family, "monospace")
        self.assertEqual(t.font_size, 24.0)

    def test_group_bounds(self):
        r = Rect(x=0, y=0, width=10, height=10)
        e = Ellipse(cx=100, cy=100, rx=5, ry=5)
        g = Group(children=(r, e))
        self.assertEqual(g.bounds(), (0, 0, 105, 105))

    def test_group_empty(self):
        g = Group(children=())
        self.assertEqual(g.bounds(), (0, 0, 0, 0))

    def test_nested_group(self):
        inner = Group(children=(Rect(x=10, y=10, width=5, height=5),))
        outer = Group(children=(Rect(x=0, y=0, width=1, height=1), inner))
        self.assertEqual(outer.bounds(), (0, 0, 15, 15))

    def test_group_with_transform(self):
        g = Group(children=(Rect(x=0, y=0, width=10, height=10),),
                  transform=Transform.translate(100, 200))
        self.assertIsNotNone(g.transform)
        self.assertEqual(g.transform.e, 100)

    def test_element_opacity(self):
        r = Rect(x=0, y=0, width=10, height=10, opacity=0.5)
        self.assertEqual(r.opacity, 0.5)

    def test_group_all_element_types(self):
        children = (
            Line(x1=0, y1=0, x2=10, y2=10),
            Rect(x=0, y=0, width=20, height=20),
            Circle(cx=50, cy=50, r=10),
            Ellipse(cx=50, cy=50, rx=10, ry=5),
            Polyline(points=((0, 0), (10, 10))),
            Polygon(points=((0, 0), (10, 0), (5, 10))),
            Path(d=(MoveTo(0, 0), LineTo(10, 10))),
            Text(x=0, y=20, content="test"),
        )
        g = Group(children=children)
        x, y, w, h = g.bounds()
        self.assertEqual(x, 0)
        self.assertEqual(y, 0)
        self.assertGreater(w, 0)
        self.assertGreater(h, 0)

    def test_deeply_nested_groups(self):
        inner = Group(children=(Rect(x=10, y=10, width=5, height=5),))
        mid = Group(children=(Rect(x=0, y=0, width=1, height=1), inner))
        outer = Group(children=(Rect(x=20, y=20, width=3, height=3), mid))
        x, y, w, h = outer.bounds()
        self.assertEqual(x, 0)
        self.assertEqual(y, 0)
        self.assertEqual(w, 23)
        self.assertEqual(h, 23)

    def test_layer_default_name(self):
        # After Layer.name → common-name merge, Layer with no name
        # defaults to None (unnamed); display-time fallback is the
        # layers panel's "Layer N" auto-naming.
        layer = Layer(children=(Rect(x=0, y=0, width=10, height=10),))
        self.assertIsNone(layer.name)

    def test_layer_custom_name(self):
        layer = Layer(children=(Rect(x=0, y=0, width=10, height=10),), name="Background")
        self.assertEqual(layer.name, "Background")

    def test_layer_bounds(self):
        layer = Layer(children=(
            Rect(x=0, y=0, width=10, height=10),
            Circle(cx=50, cy=50, r=5),
        ), name="Shapes")
        self.assertEqual(layer.bounds(), (0, 0, 55, 55))

    def test_layer_empty(self):
        layer = Layer(children=(), name="Empty")
        self.assertEqual(layer.bounds(), (0, 0, 0, 0))

    def test_layer_is_group(self):
        layer = Layer(children=(), name="Test")
        self.assertIsInstance(layer, Group)


class ColorConversionTest(absltest.TestCase):
    """Tests for color space conversions."""

    # -- Factory methods --

    def test_color_rgb_factory(self):
        c = Color.rgb(1.0, 0.0, 0.0)
        self.assertIsInstance(c, RgbColor)
        self.assertEqual(c.r, 1.0)

    def test_color_hsb_factory(self):
        c = Color.hsb(120.0, 1.0, 1.0)
        self.assertIsInstance(c, HsbColor)
        self.assertEqual(c.h, 120.0)

    def test_color_cmyk_factory(self):
        c = Color.cmyk(1.0, 0.0, 0.0, 0.0)
        self.assertIsInstance(c, CmykColor)
        self.assertEqual(c.c, 1.0)

    # -- Constants --

    def test_color_black(self):
        self.assertEqual(Color.BLACK, RgbColor(0.0, 0.0, 0.0))

    def test_color_white(self):
        self.assertEqual(Color.WHITE, RgbColor(1.0, 1.0, 1.0))

    # -- Alpha property --

    def test_alpha_rgb(self):
        c = RgbColor(1.0, 0.0, 0.0, 0.5)
        self.assertEqual(c.alpha, 0.5)

    def test_alpha_hsb(self):
        c = HsbColor(0.0, 0.0, 0.0, 0.3)
        self.assertEqual(c.alpha, 0.3)

    def test_alpha_cmyk(self):
        c = CmykColor(0.0, 0.0, 0.0, 0.0, 0.7)
        self.assertEqual(c.alpha, 0.7)

    # -- RGB identity --

    def test_rgb_to_rgba(self):
        c = RgbColor(0.2, 0.4, 0.6, 0.8)
        self.assertEqual(c.to_rgba(), (0.2, 0.4, 0.6, 0.8))

    # -- RGB -> HSB -> RGB round-trip --

    def test_rgb_red_to_hsba(self):
        h, s, b, a = RgbColor(1.0, 0.0, 0.0).to_hsba()
        self.assertAlmostEqual(h, 0.0)
        self.assertAlmostEqual(s, 1.0)
        self.assertAlmostEqual(b, 1.0)
        self.assertAlmostEqual(a, 1.0)

    def test_rgb_green_to_hsba(self):
        h, s, b, a = RgbColor(0.0, 1.0, 0.0).to_hsba()
        self.assertAlmostEqual(h, 120.0)
        self.assertAlmostEqual(s, 1.0)
        self.assertAlmostEqual(b, 1.0)

    def test_rgb_blue_to_hsba(self):
        h, s, b, a = RgbColor(0.0, 0.0, 1.0).to_hsba()
        self.assertAlmostEqual(h, 240.0)
        self.assertAlmostEqual(s, 1.0)
        self.assertAlmostEqual(b, 1.0)

    def test_rgb_white_to_hsba(self):
        h, s, b, a = RgbColor(1.0, 1.0, 1.0).to_hsba()
        self.assertAlmostEqual(s, 0.0)
        self.assertAlmostEqual(b, 1.0)

    def test_rgb_black_to_hsba(self):
        h, s, b, a = RgbColor(0.0, 0.0, 0.0).to_hsba()
        self.assertAlmostEqual(s, 0.0)
        self.assertAlmostEqual(b, 0.0)

    # -- HSB -> RGB --

    def test_hsb_red_to_rgba(self):
        r, g, b, a = HsbColor(0.0, 1.0, 1.0).to_rgba()
        self.assertAlmostEqual(r, 1.0)
        self.assertAlmostEqual(g, 0.0)
        self.assertAlmostEqual(b, 0.0)

    def test_hsb_green_to_rgba(self):
        r, g, b, a = HsbColor(120.0, 1.0, 1.0).to_rgba()
        self.assertAlmostEqual(r, 0.0)
        self.assertAlmostEqual(g, 1.0)
        self.assertAlmostEqual(b, 0.0)

    def test_hsb_blue_to_rgba(self):
        r, g, b, a = HsbColor(240.0, 1.0, 1.0).to_rgba()
        self.assertAlmostEqual(r, 0.0)
        self.assertAlmostEqual(g, 0.0)
        self.assertAlmostEqual(b, 1.0)

    def test_hsb_gray_to_rgba(self):
        """Saturation 0 should produce gray."""
        r, g, b, a = HsbColor(0.0, 0.0, 0.5).to_rgba()
        self.assertAlmostEqual(r, 0.5)
        self.assertAlmostEqual(g, 0.5)
        self.assertAlmostEqual(b, 0.5)

    def test_hsb_yellow_to_rgba(self):
        r, g, b, a = HsbColor(60.0, 1.0, 1.0).to_rgba()
        self.assertAlmostEqual(r, 1.0)
        self.assertAlmostEqual(g, 1.0)
        self.assertAlmostEqual(b, 0.0)

    def test_hsb_cyan_to_rgba(self):
        r, g, b, a = HsbColor(180.0, 1.0, 1.0).to_rgba()
        self.assertAlmostEqual(r, 0.0)
        self.assertAlmostEqual(g, 1.0)
        self.assertAlmostEqual(b, 1.0)

    def test_hsb_magenta_to_rgba(self):
        r, g, b, a = HsbColor(300.0, 1.0, 1.0).to_rgba()
        self.assertAlmostEqual(r, 1.0)
        self.assertAlmostEqual(g, 0.0)
        self.assertAlmostEqual(b, 1.0)

    # -- HSB round-trip through RGB --

    def test_hsb_roundtrip(self):
        original = HsbColor(210.0, 0.7, 0.8, 0.9)
        r, g, b, a = original.to_rgba()
        h2, s2, b2, a2 = RgbColor(r, g, b, a).to_hsba()
        self.assertAlmostEqual(h2, 210.0, places=5)
        self.assertAlmostEqual(s2, 0.7, places=5)
        self.assertAlmostEqual(b2, 0.8, places=5)
        self.assertAlmostEqual(a2, 0.9, places=5)

    # -- RGB -> CMYK --

    def test_rgb_to_cmyka_red(self):
        c, m, y, k, a = RgbColor(1.0, 0.0, 0.0).to_cmyka()
        self.assertAlmostEqual(c, 0.0)
        self.assertAlmostEqual(m, 1.0)
        self.assertAlmostEqual(y, 1.0)
        self.assertAlmostEqual(k, 0.0)

    def test_rgb_to_cmyka_black(self):
        c, m, y, k, a = RgbColor(0.0, 0.0, 0.0).to_cmyka()
        self.assertAlmostEqual(k, 1.0)
        self.assertAlmostEqual(c, 0.0)
        self.assertAlmostEqual(m, 0.0)
        self.assertAlmostEqual(y, 0.0)

    def test_rgb_to_cmyka_white(self):
        c, m, y, k, a = RgbColor(1.0, 1.0, 1.0).to_cmyka()
        self.assertAlmostEqual(c, 0.0)
        self.assertAlmostEqual(m, 0.0)
        self.assertAlmostEqual(y, 0.0)
        self.assertAlmostEqual(k, 0.0)

    # -- CMYK -> RGB --

    def test_cmyk_to_rgba_cyan(self):
        r, g, b, a = CmykColor(1.0, 0.0, 0.0, 0.0).to_rgba()
        self.assertAlmostEqual(r, 0.0)
        self.assertAlmostEqual(g, 1.0)
        self.assertAlmostEqual(b, 1.0)

    def test_cmyk_to_rgba_black(self):
        r, g, b, a = CmykColor(0.0, 0.0, 0.0, 1.0).to_rgba()
        self.assertAlmostEqual(r, 0.0)
        self.assertAlmostEqual(g, 0.0)
        self.assertAlmostEqual(b, 0.0)

    def test_cmyk_to_rgba_white(self):
        r, g, b, a = CmykColor(0.0, 0.0, 0.0, 0.0).to_rgba()
        self.assertAlmostEqual(r, 1.0)
        self.assertAlmostEqual(g, 1.0)
        self.assertAlmostEqual(b, 1.0)

    # -- CMYK round-trip through RGB --

    def test_cmyk_roundtrip_via_rgb(self):
        """CMYK -> RGB -> CMYK -> RGB should produce the same RGB values."""
        original = CmykColor(0.3, 0.5, 0.7, 0.1, 0.8)
        r1, g1, b1, a1 = original.to_rgba()
        c2, m2, y2, k2, a2 = RgbColor(r1, g1, b1, a1).to_cmyka()
        r2, g2, b2, a3 = CmykColor(c2, m2, y2, k2, a2).to_rgba()
        self.assertAlmostEqual(r1, r2, places=10)
        self.assertAlmostEqual(g1, g2, places=10)
        self.assertAlmostEqual(b1, b2, places=10)
        self.assertAlmostEqual(a1, a3, places=10)

    # -- HSB identity --

    def test_hsb_to_hsba(self):
        c = HsbColor(90.0, 0.5, 0.8, 0.3)
        self.assertEqual(c.to_hsba(), (90.0, 0.5, 0.8, 0.3))

    # -- CMYK identity --

    def test_cmyk_to_cmyka(self):
        c = CmykColor(0.1, 0.2, 0.3, 0.4, 0.5)
        self.assertEqual(c.to_cmyka(), (0.1, 0.2, 0.3, 0.4, 0.5))

    # -- Cross-space conversions (HSB <-> CMYK via RGB) --

    def test_hsb_to_cmyka(self):
        c = HsbColor(0.0, 1.0, 1.0)  # red
        cm, m, y, k, a = c.to_cmyka()
        self.assertAlmostEqual(cm, 0.0)
        self.assertAlmostEqual(m, 1.0)
        self.assertAlmostEqual(y, 1.0)
        self.assertAlmostEqual(k, 0.0)

    def test_cmyk_to_hsba(self):
        c = CmykColor(1.0, 0.0, 0.0, 0.0)  # cyan
        h, s, b, a = c.to_hsba()
        self.assertAlmostEqual(h, 180.0)
        self.assertAlmostEqual(s, 1.0)
        self.assertAlmostEqual(b, 1.0)

    # -- Color is base class --

    def test_rgb_is_color(self):
        self.assertIsInstance(RgbColor(0, 0, 0), Color)

    def test_hsb_is_color(self):
        self.assertIsInstance(HsbColor(0, 0, 0), Color)

    def test_cmyk_is_color(self):
        self.assertIsInstance(CmykColor(0, 0, 0, 0), Color)

    # -- Immutability --

    def test_hsb_immutable(self):
        c = HsbColor(0.0, 0.0, 0.0)
        with self.assertRaises(AttributeError):
            c.h = 1.0

    def test_cmyk_immutable(self):
        c = CmykColor(0.0, 0.0, 0.0, 0.0)
        with self.assertRaises(AttributeError):
            c.c = 1.0


class PathInPiecesTest(absltest.TestCase):
    """Row 821: a move draws nothing, so the jump between two pieces is 0 long and no part of the path."""

    TWO = (MoveTo(15, 30), LineTo(60, 30), MoveTo(15, 80), LineTo(60, 80))

    def test_its_length_is_that_of_its_pieces(self):
        self.assertAlmostEqual(path_length(self.TWO), 90.0)
        self.assertAlmostEqual(path_length((MoveTo(200, 5),) + self.TWO + (MoveTo(0, 0),)), 90.0)
        self.assertEqual(path_length((MoveTo(1, 1), MoveTo(9, 9))), 0.0)
        self.assertEqual(path_length(()), 0.0)
        # A close goes back to where its own piece begins, not to the first point of all.
        self.assertEqual(path_length((MoveTo(200, 5), LineTo(210, 5), MoveTo(0, 0), LineTo(30, 0), LineTo(30, 40), ClosePath())), 130.0)
        # An arc and the two smooth curves are each taken as a line; a path may begin with one.
        short = (MoveTo(0, 0), ArcTo(9, 9, 0, False, False, 30, 0), SmoothCurveTo(9, 9, 30, 40), SmoothQuadTo(0, 40))
        self.assertEqual(path_length(short), 100.0)
        self.assertEqual(path_length(short[2:]), 30.0)

    def test_a_share_of_it_is_a_point_of_a_piece(self):
        for t, want in ((-1.0, (15, 30)), (0.0, (15, 30)), (0.25, (37.5, 30)), (0.5, (60, 30)), (0.75, (37.5, 80)), (1.0, (60, 80)), (2.0, (60, 80))):
            for d in (self.TWO, (MoveTo(200, 5),) + self.TWO + (MoveTo(0, 0),)):
                x, y = path_point_at_offset(d, t)
                self.assertAlmostEqual(x, want[0]); self.assertAlmostEqual(y, want[1])
        # A path that draws nothing is its first point, and turns nothing.
        for d, want in (((), (0, 0, 0)), ((MoveTo(3, 4),), (3, 4, 0)), ((MoveTo(3, 4), MoveTo(9, 9)), (3, 4, 0))):
            self.assertEqual(PathWalk(d).at(0.5), want)

    def test_no_point_of_the_jump_is_near(self):
        self.assertAlmostEqual(path_closest_offset(self.TWO, 38, 52), 23 / 90)
        self.assertAlmostEqual(path_closest_offset(self.TWO, 38, 58), 68 / 90)
        self.assertAlmostEqual(path_distance_to_point(self.TWO, 37.5, 55), 25.0)
        self.assertAlmostEqual(path_closest_offset(self.TWO, 37.5, 55), 0.25)  # as near to both: the first
        # Off the two ends of the path the end itself is the nearest.
        self.assertEqual((path_closest_offset(self.TWO, 0, 30), path_distance_to_point(self.TWO, 0, 30)), (0.0, 15.0))
        self.assertEqual((path_closest_offset(self.TWO, 70, 80), path_distance_to_point(self.TWO, 70, 80)), (1.0, 10.0))
        self.assertEqual(path_distance_to_point((MoveTo(3, 4),), 0, 0), 5.0)
        self.assertEqual(path_closest_offset((MoveTo(3, 4),), 0, 0), 0.0)
        for d in ((), (MoveTo(3, 4), MoveTo(0, 1))):
            self.assertEqual(path_distance_to_point(d, 0, 0), float("inf"))

    def test_a_curve_is_turned_by_its_own_direction(self):
        """Row 826: not as the short line that stands for it. The handles stand at equal steps across, so how
        far across a place is says where on the curve it is, and how the curve goes there."""
        quad, cubic = PathWalk((MoveTo(0, 50), QuadTo(40, 0, 80, 50))), PathWalk((MoveTo(0, 80), CurveTo(40, 10, 80, 40, 120, 20)))
        for i in range(-5, 106):
            x, _, angle = quad.at(i / 100 * quad.total)
            self.assertAlmostEqual(angle, math.atan2(-50 * (1 - x / 80) + 50 * x / 80, 40), places=9)
            x, _, angle = cubic.at(i / 100 * cubic.total)
            t, mt = x / 120, 1 - x / 120
            self.assertAlmostEqual(angle, math.atan2(-70 * mt * mt + 60 * mt * t - 20 * t * t, 40), delta=3e-3)
        # The same two curves with across and down exchanged.
        quad, cubic = PathWalk((MoveTo(50, 0), QuadTo(0, 40, 50, 80))), PathWalk((MoveTo(80, 0), CurveTo(10, 40, 40, 80, 20, 120)))
        for i in range(-5, 106):
            _, y, angle = quad.at(i / 100 * quad.total)
            self.assertAlmostEqual(angle, math.atan2(40, -50 * (1 - y / 80) + 50 * y / 80), places=9)
            _, y, angle = cubic.at(i / 100 * cubic.total)
            t, mt = y / 120, 1 - y / 120
            self.assertAlmostEqual(angle, math.atan2(40, -70 * mt * mt + 60 * mt * t - 20 * t * t), delta=3e-3)
        still = PathWalk((MoveTo(10, 20), CurveTo(10, 20, 40, 60, 40, 60)))
        for share in (0.0, 0.3, 1.0):
            self.assertAlmostEqual(still.at(share * still.total)[2], math.atan2(40, 30))


class PathOffsetTest(absltest.TestCase):
    """Tests for text-on-path offset calculation functions."""

    def _straight_path(self):
        """A straight horizontal path from (0,0) to (100,0)."""
        return (MoveTo(0, 0), LineTo(100, 0))

    def test_point_at_offset_start(self):
        x, y = path_point_at_offset(self._straight_path(), 0.0)
        self.assertAlmostEqual(x, 0.0)
        self.assertAlmostEqual(y, 0.0)

    def test_point_at_offset_end(self):
        x, y = path_point_at_offset(self._straight_path(), 1.0)
        self.assertAlmostEqual(x, 100.0)
        self.assertAlmostEqual(y, 0.0)

    def test_point_at_offset_midpoint(self):
        x, y = path_point_at_offset(self._straight_path(), 0.5)
        self.assertAlmostEqual(x, 50.0)
        self.assertAlmostEqual(y, 0.0)

    def test_point_at_offset_clamped_below(self):
        x, y = path_point_at_offset(self._straight_path(), -1.0)
        self.assertAlmostEqual(x, 0.0)
        self.assertAlmostEqual(y, 0.0)

    def test_point_at_offset_clamped_above(self):
        x, y = path_point_at_offset(self._straight_path(), 2.0)
        self.assertAlmostEqual(x, 100.0)
        self.assertAlmostEqual(y, 0.0)

    def test_point_at_offset_multi_segment(self):
        """L-shaped path: (0,0)->(100,0)->(100,100), midpoint at corner."""
        d = (MoveTo(0, 0), LineTo(100, 0), LineTo(100, 100))
        x, y = path_point_at_offset(d, 0.5)
        self.assertAlmostEqual(x, 100.0, places=1)
        self.assertAlmostEqual(y, 0.0, places=1)

    def test_closest_offset_on_line(self):
        """Point directly on the path should return the correct offset."""
        offset = path_closest_offset(self._straight_path(), 50.0, 0.0)
        self.assertAlmostEqual(offset, 0.5, places=2)

    def test_closest_offset_start(self):
        offset = path_closest_offset(self._straight_path(), -10.0, 0.0)
        self.assertAlmostEqual(offset, 0.0, places=2)

    def test_closest_offset_end(self):
        offset = path_closest_offset(self._straight_path(), 200.0, 0.0)
        self.assertAlmostEqual(offset, 1.0, places=2)

    def test_closest_offset_perpendicular(self):
        """Point perpendicular to midpoint projects to offset 0.5."""
        offset = path_closest_offset(self._straight_path(), 50.0, 30.0)
        self.assertAlmostEqual(offset, 0.5, places=2)

    def test_distance_to_point_on_path(self):
        dist = path_distance_to_point(self._straight_path(), 50.0, 0.0)
        self.assertAlmostEqual(dist, 0.0, places=5)

    def test_distance_to_point_perpendicular(self):
        dist = path_distance_to_point(self._straight_path(), 50.0, 30.0)
        self.assertAlmostEqual(dist, 30.0, places=5)

    def test_distance_to_point_beyond_end(self):
        """Distance to a point beyond the endpoint."""
        dist = path_distance_to_point(self._straight_path(), 100.0, 10.0)
        self.assertAlmostEqual(dist, 10.0, places=5)


class PenToolPathTest(absltest.TestCase):
    """Tests for pen-path construction logic using Anchor buffers.

    Pen tool is YAML-driven post-migration; PenPoint is gone. These
    tests exercise the equivalent Anchor dataclass from
    workspace_interpreter.anchor_buffers (plus add_path_from_anchor_buffer
    is covered end-to-end in jas/tools/yaml_tool_effects_test.py)."""

    def test_straight_line_two_points(self):
        """Two points with no handle drag produces CurveTo with control points at anchors."""
        from workspace_interpreter.anchor_buffers import Anchor
        p0 = Anchor(0, 0, 0, 0, 0, 0, False)
        p1 = Anchor(100, 0, 100, 0, 100, 0, False)
        cmds = [MoveTo(p0.x, p0.y)]
        cmds.append(CurveTo(p0.hx_out, p0.hy_out, p1.hx_in, p1.hy_in, p1.x, p1.y))
        self.assertEqual(len(cmds), 2)
        self.assertIsInstance(cmds[0], MoveTo)
        self.assertIsInstance(cmds[1], CurveTo)
        self.assertEqual((cmds[1].x, cmds[1].y), (100, 0))

    def test_handle_drag_creates_smooth_curve(self):
        """Dragging a handle sets symmetric handles on the point."""
        from workspace_interpreter.anchor_buffers import Anchor
        p = Anchor(50, 50, 50, 50, 50, 50, False)
        p.hx_out = 70
        p.hy_out = 50
        p.hx_in = 2 * p.x - 70
        p.hy_in = 2 * p.y - 50
        self.assertEqual(p.hx_in, 30)
        self.assertEqual(p.hy_in, 50)

    def test_closed_path_has_close_command(self):
        """A closed pen path ends with CurveTo back to start and ClosePath."""
        from workspace_interpreter.anchor_buffers import Anchor
        pts = [Anchor(0, 0, 0, 0, 0, 0, False),
               Anchor(100, 0, 100, 0, 100, 0, False),
               Anchor(50, 50, 50, 50, 50, 50, False)]
        cmds = [MoveTo(pts[0].x, pts[0].y)]
        for i in range(1, len(pts)):
            prev, curr = pts[i - 1], pts[i]
            cmds.append(CurveTo(prev.hx_out, prev.hy_out,
                                curr.hx_in, curr.hy_in, curr.x, curr.y))
        last = pts[-1]
        cmds.append(CurveTo(last.hx_out, last.hy_out,
                            pts[0].hx_in, pts[0].hy_in, pts[0].x, pts[0].y))
        cmds.append(ClosePath())
        self.assertIsInstance(cmds[-1], ClosePath)
        self.assertEqual(len(cmds), 5)

    def test_anchor_default_handles_at_anchor(self):
        """An Anchor from anchor_buffers.push starts with all handles at (x, y)."""
        from workspace_interpreter import anchor_buffers
        anchor_buffers.clear("test_anchor_default")
        anchor_buffers.push("test_anchor_default", 42, 99)
        a = anchor_buffers.first("test_anchor_default")
        self.assertIsNotNone(a)
        self.assertEqual((a.hx_in, a.hy_in), (42, 99))
        self.assertEqual((a.hx_out, a.hy_out), (42, 99))
        self.assertFalse(a.smooth)
        anchor_buffers.clear("test_anchor_default")


class WithFillStrokeTest(absltest.TestCase):
    """Tests for with_fill and with_stroke helper functions."""

    def test_with_fill_sets_fill_on_rect(self):
        from geometry.element import with_fill
        r = Rect(x=10, y=20, width=100, height=50)
        red_fill = Fill(RgbColor(1, 0, 0))
        r2 = with_fill(r, red_fill)
        self.assertEqual(r2.fill, red_fill)
        # Original unchanged
        self.assertIsNone(r.fill)

    def test_with_fill_on_line_is_noop(self):
        from geometry.element import with_fill
        line = Line(x1=0, y1=0, x2=100, y2=100,
                    stroke=Stroke(RgbColor(0, 0, 0)))
        line2 = with_fill(line, Fill(RgbColor(1, 0, 0)))
        self.assertEqual(line2, line)

    def test_with_stroke_sets_stroke(self):
        from geometry.element import with_stroke
        p = Path(d=(MoveTo(0, 0), LineTo(10, 10)))
        blue_stroke = Stroke(RgbColor(0, 0, 1), width=3.0)
        p2 = with_stroke(p, blue_stroke)
        self.assertEqual(p2.stroke, blue_stroke)
        self.assertIsNone(p.stroke)

    def test_with_fill_on_group_is_noop(self):
        from geometry.element import with_fill
        g = Group(children=())
        g2 = with_fill(g, Fill(RgbColor(1, 0, 0)))
        self.assertEqual(g2, g)

    def test_with_fill_on_text_clears_tspan_fills_and_merges(self):
        from geometry.element import Text, with_fill
        from geometry.tspan import Tspan, TSPAN_FILL_NONE
        red = Fill(RgbColor(1, 0, 0))
        green = Fill(RgbColor(0, 1, 0))
        t = Text(
            x=0, y=0, content="a red!", fill=Fill(RgbColor(0, 0, 0)),
            tspans=(
                Tspan(id=0, content="a "),
                Tspan(id=1, content="red", fill=red),
                Tspan(id=2, content="!", fill=TSPAN_FILL_NONE),
            ),
        )
        t2 = with_fill(t, green)
        self.assertEqual(t2.fill, green)
        self.assertEqual(len(t2.tspans), 1)
        self.assertEqual(t2.tspans[0].content, "a red!")
        self.assertIsNone(t2.tspans[0].fill)

    def test_with_fill_on_text_preserves_non_fill_tspan_overrides(self):
        from geometry.element import Text, with_fill
        from geometry.tspan import Tspan
        red = Fill(RgbColor(1, 0, 0))
        blue = Fill(RgbColor(0, 0, 1))
        t = Text(
            x=0, y=0, content="AB", fill=Fill(RgbColor(0, 0, 0)),
            tspans=(
                Tspan(id=0, content="A"),
                Tspan(id=1, content="B", font_weight="bold", fill=red),
            ),
        )
        t2 = with_fill(t, blue)
        self.assertEqual(t2.fill, blue)
        self.assertEqual([ts.content for ts in t2.tspans], ["A", "B"])
        self.assertIsNone(t2.tspans[1].fill)
        self.assertEqual(t2.tspans[1].font_weight, "bold")

    def test_map_element_fills_transforms_each_range_independently(self):
        from geometry.element import Text, map_element_fills
        from geometry.tspan import Tspan, TSPAN_FILL_NONE
        black = Fill(RgbColor(0, 0, 0))
        red = Fill(RgbColor(1, 0, 0))
        t = Text(
            x=0, y=0, content="Hello", fill=black,
            tspans=(
                Tspan(id=0, content="H"),
                Tspan(id=1, content="el", fill=red),
                Tspan(id=2, content="l", fill=TSPAN_FILL_NONE),
                Tspan(id=3, content="o"),
            ),
        )
        def inv(f: Fill) -> Fill:
            r, g, b, a = f.color.to_rgba()
            return Fill(RgbColor(1.0 - r, 1.0 - g, 1.0 - b, a), f.opacity)
        t2 = map_element_fills(t, inv)
        self.assertEqual(t2.fill, Fill(RgbColor(1, 1, 1)))
        self.assertIsNone(t2.tspans[0].fill)
        self.assertEqual(t2.tspans[1].fill, Fill(RgbColor(0, 1, 1)))
        self.assertEqual(t2.tspans[2].fill, TSPAN_FILL_NONE)
        self.assertIsNone(t2.tspans[3].fill)


class ColorHexTest(absltest.TestCase):
    """Tests for Color.to_hex and Color.from_hex."""

    def test_color_to_hex_black(self):
        self.assertEqual(RgbColor(0, 0, 0).to_hex(), "000000")

    def test_color_to_hex_red(self):
        self.assertEqual(RgbColor(1, 0, 0).to_hex(), "ff0000")

    def test_color_from_hex_valid(self):
        c = Color.from_hex("ff0000")
        self.assertIsNotNone(c)
        self.assertIsInstance(c, RgbColor)
        r, g, b, a = c.to_rgba()
        self.assertEqual(r, 1.0)
        self.assertEqual(g, 0.0)
        self.assertEqual(b, 0.0)

    def test_color_from_hex_invalid(self):
        self.assertIsNone(Color.from_hex("xyz"))
        self.assertIsNone(Color.from_hex(""))
        self.assertIsNone(Color.from_hex("gg0000"))
        # `int` alone takes a sign, a space and a digit of another script.
        for word in ("+1+1+1", " 1 2 3", "\u0661\u0662\u0663\u0664\u0665\u0666", "#f0a", "###ff0000"):
            self.assertIsNone(Color.from_hex(word), word)

    def test_color_hex_roundtrip(self):
        c = RgbColor(0.5, 0.25, 0.75)
        hex_str = c.to_hex()
        c2 = Color.from_hex(hex_str)
        self.assertIsNotNone(c2)
        r1, g1, b1, _ = c.to_rgba()
        r2, g2, b2, _ = c2.to_rgba()
        self.assertAlmostEqual(r1, r2, places=2)
        self.assertAlmostEqual(g1, g2, places=2)
        self.assertAlmostEqual(b1, b2, places=2)

    def test_color_from_hex_with_hash(self):
        c = Color.from_hex("#00ff00")
        self.assertIsNotNone(c)
        r, g, b, a = c.to_rgba()
        self.assertEqual(r, 0.0)
        self.assertEqual(g, 1.0)
        self.assertEqual(b, 0.0)


class GeometricBoundsTest(absltest.TestCase):
    """geometric_bounds skips stroke inflation — used by Align when
    Use Preview Bounds is off, the default per ALIGN.md."""

    def test_line_ignores_stroke_inflation(self):
        ln = Line(x1=0, y1=0, x2=50, y2=50,
                  stroke=Stroke(color=RgbColor(0, 0, 0), width=4.0))
        self.assertEqual(ln.geometric_bounds(), (0, 0, 50, 50))

    def test_rect_matches_raw_dimensions(self):
        r = Rect(x=10, y=20, width=30, height=40)
        self.assertEqual(r.geometric_bounds(), (10, 20, 30, 40))

    def test_circle(self):
        c = Circle(cx=50, cy=50, r=20)
        self.assertEqual(c.geometric_bounds(), (30, 30, 40, 40))

    def test_ellipse(self):
        e = Ellipse(cx=50, cy=50, rx=30, ry=15)
        self.assertEqual(e.geometric_bounds(), (20, 35, 60, 30))

    def test_group_unions_children_without_inflation(self):
        g = Group(children=(
            Rect(x=0, y=0, width=10, height=10),
            Rect(x=20, y=20, width=10, height=10),
        ))
        self.assertEqual(g.geometric_bounds(), (0, 0, 30, 30))

    def test_matches_bounds_for_unstroked_shapes(self):
        c = Circle(cx=50, cy=50, r=20)
        self.assertEqual(c.geometric_bounds(), c.bounds())

    def test_narrower_than_preview_for_stroked_line(self):
        ln = Line(x1=0, y1=0, x2=50, y2=50,
                  stroke=Stroke(color=RgbColor(0, 0, 0), width=4.0))
        _, _, gw, gh = ln.geometric_bounds()
        _, _, pw, ph = ln.bounds()
        self.assertGreater(pw, gw)
        self.assertGreater(ph, gh)


class BlendModeTest(absltest.TestCase):
    """BlendMode enum — 16 values matching the cross-language contract."""

    def test_has_sixteen_values(self):
        self.assertEqual(len(list(BlendMode)), 16)

    def test_contains_all_expected_values(self):
        expected = [
            BlendMode.NORMAL,
            BlendMode.DARKEN, BlendMode.MULTIPLY, BlendMode.COLOR_BURN,
            BlendMode.LIGHTEN, BlendMode.SCREEN, BlendMode.COLOR_DODGE,
            BlendMode.OVERLAY, BlendMode.SOFT_LIGHT, BlendMode.HARD_LIGHT,
            BlendMode.DIFFERENCE, BlendMode.EXCLUSION,
            BlendMode.HUE, BlendMode.SATURATION, BlendMode.COLOR, BlendMode.LUMINOSITY,
        ]
        for m in expected:
            self.assertIn(m, list(BlendMode))

    def test_raw_values_are_snake_case(self):
        self.assertEqual(BlendMode.NORMAL.value, "normal")
        self.assertEqual(BlendMode.COLOR_BURN.value, "color_burn")
        self.assertEqual(BlendMode.COLOR_DODGE.value, "color_dodge")
        self.assertEqual(BlendMode.SOFT_LIGHT.value, "soft_light")
        self.assertEqual(BlendMode.HARD_LIGHT.value, "hard_light")
        self.assertEqual(BlendMode.LUMINOSITY.value, "luminosity")

    def test_round_trip_through_value(self):
        for m in BlendMode:
            self.assertEqual(BlendMode(m.value), m)

    def test_invalid_value_raises(self):
        with self.assertRaises(ValueError):
            BlendMode("not_a_mode")
        with self.assertRaises(ValueError):
            BlendMode("")
        with self.assertRaises(ValueError):
            BlendMode("ColorBurn")  # wrong case


class MaskTest(absltest.TestCase):
    """Mask dataclass — storage-only (Phase 3a)."""

    def test_element_default_mask_is_none(self):
        self.assertIsNone(Rect(x=0, y=0, width=10, height=10).mask)
        self.assertIsNone(Line(x1=0, y1=0, x2=10, y2=10).mask)
        self.assertIsNone(Group().mask)
        self.assertIsNone(Layer(name="L").mask)

    def test_mask_defaults_clip_true_linked_true_disabled_false(self):
        subtree = Rect(x=0, y=0, width=10, height=10)
        m = Mask(subtree=subtree)
        self.assertTrue(m.clip)
        self.assertFalse(m.invert)
        self.assertFalse(m.disabled)
        self.assertTrue(m.linked)
        self.assertIsNone(m.unlink_transform)

    def test_element_with_mask_propagates(self):
        subtree = Rect(x=0, y=0, width=10, height=10)
        m = Mask(subtree=subtree, clip=False, invert=True)
        r = Rect(x=0, y=0, width=20, height=20, mask=m)
        self.assertIsNotNone(r.mask)
        self.assertEqual(r.mask.clip, False)
        self.assertEqual(r.mask.invert, True)
        self.assertEqual(r.mask.subtree, subtree)

    def test_mask_immutable(self):
        m = Mask(subtree=Rect(x=0, y=0, width=10, height=10))
        with self.assertRaises(AttributeError):
            m.clip = False

    # Phase 1: gradient JSON round-trip.

    def test_gradient_roundtrip_linear(self):
        g = Gradient(
            type=GradientType.LINEAR, angle=45, aspect_ratio=100,
            method=GradientMethod.CLASSIC, dither=False,
            stroke_sub_mode=StrokeSubMode.WITHIN,
            stops=(
                GradientStop(color="#ff0000", opacity=100, location=0,   midpoint_to_next=50),
                GradientStop(color="#0000ff", opacity=100, location=100, midpoint_to_next=50),
            ),
        )
        self.assertEqual(Gradient.from_json(g.to_json()), g)

    def test_gradient_roundtrip_radial_midpoints_method_dither(self):
        g = Gradient(
            type=GradientType.RADIAL, angle=0, aspect_ratio=200,
            method=GradientMethod.SMOOTH, dither=True,
            stroke_sub_mode=StrokeSubMode.ACROSS,
            stops=(
                GradientStop(color="#ffff00", opacity=100, location=0,   midpoint_to_next=30),
                GradientStop(color="#800080", opacity=50,  location=50,  midpoint_to_next=70),
                GradientStop(color="#000000", opacity=0,   location=100, midpoint_to_next=50),
            ),
        )
        self.assertEqual(Gradient.from_json(g.to_json()), g)

    def test_gradient_roundtrip_freeform(self):
        g = Gradient(
            type=GradientType.FREEFORM, method=GradientMethod.POINTS,
            nodes=(
                GradientNode(x=0.25, y=0.25, color="#ff0000", opacity=100, spread=30),
                GradientNode(x=0.75, y=0.75, color="#0000ff", opacity=100, spread=25),
            ),
        )
        self.assertEqual(Gradient.from_json(g.to_json()), g)

    def test_gradient_wire_format_strings(self):
        g = Gradient()
        j = g.to_json()
        self.assertEqual(j["type"], "linear")
        self.assertEqual(j["method"], "classic")
        self.assertEqual(j["stroke_sub_mode"], "within")

    def test_gradient_stop_default_midpoint(self):
        # midpoint_to_next defaults to 50 when absent on parse.
        parsed = Gradient.from_json({
            "type": "linear", "angle": 0, "aspect_ratio": 100,
            "method": "classic", "dither": False, "stroke_sub_mode": "within",
            "stops": [{"color": "#ff0000", "opacity": 100, "location": 25}],
            "nodes": [],
        })
        self.assertEqual(parsed.stops[0].midpoint_to_next, 50.0)

    # Phase 1b: per-element gradient fields.

    def test_rect_fill_gradient_field(self):
        g = Gradient(
            type=GradientType.LINEAR, angle=45, aspect_ratio=100,
            stops=(
                GradientStop(color="#ff0000", opacity=100, location=0,   midpoint_to_next=50),
                GradientStop(color="#0000ff", opacity=100, location=100, midpoint_to_next=50),
            ),
        )
        r = Rect(x=0, y=0, width=10, height=10, fill_gradient=g)
        self.assertEqual(r.fill_gradient, g)
        self.assertIsNone(r.stroke_gradient)
        # Default: both fields None when not specified.
        r2 = Rect(x=0, y=0, width=10, height=10)
        self.assertIsNone(r2.fill_gradient)
        self.assertIsNone(r2.stroke_gradient)

    def test_circle_stroke_gradient_field(self):
        g = Gradient(type=GradientType.RADIAL)
        c = Circle(cx=0, cy=0, r=10, stroke_gradient=g)
        self.assertEqual(c.stroke_gradient, g)
        self.assertIsNone(c.fill_gradient)

    def test_line_only_has_stroke_gradient(self):
        # Line has no fill, so it only gets stroke_gradient.
        from dataclasses import fields
        line_field_names = {f.name for f in fields(Line)}
        self.assertIn("stroke_gradient", line_field_names)
        self.assertNotIn("fill_gradient", line_field_names)


class TextRenderIsFlatTest(absltest.TestCase):
    """``Text.render_is_flat`` — paragraph-aware fast-path predicate.

    Mirrors ``jas_dioxus/src/geometry/element.rs::render_is_flat``
    and ``JasSwift/.../renderIsFlat``."""

    def test_single_body_no_overrides_is_flat(self):
        from geometry.tspan import Tspan
        body = Tspan(id=0, content="hello")
        t = Text(x=0, y=0, content="hello", tspans=(body,),
                 font_family="sans-serif", font_size=16)
        self.assertTrue(t.render_is_flat())

    def test_empty_wrapper_plus_flat_body_is_flat(self):
        # Regression: after the Paragraph panel inserts a wrapper
        # before just-typed content the renderer must still take the
        # paragraph-aware fast path. Otherwise draw_segmented_text
        # (single-line) renders the body and the paragraph collapses.
        from geometry.tspan import Tspan
        wrapper = Tspan(id=0, content="", jas_role="paragraph")
        body = Tspan(id=1, content="hello world")
        t = Text(x=0, y=0, content="hello world", tspans=(wrapper, body),
                 font_family="sans-serif", font_size=16,
                 width=300, height=200)
        self.assertTrue(t.render_is_flat())

    def test_body_with_override_is_not_flat(self):
        from geometry.tspan import Tspan
        body = Tspan(id=0, content="hello", font_weight="bold")
        t = Text(x=0, y=0, content="hello", tspans=(body,),
                 font_family="sans-serif", font_size=16)
        self.assertFalse(t.render_is_flat())

    def test_wrapper_with_content_is_not_flat(self):
        # A wrapper carrying content is corrupt — render_is_flat
        # refuses it so the segmented path can show that something is
        # wrong (matches Rust assertion).
        from geometry.tspan import Tspan
        bad = Tspan(id=0, content="hello", jas_role="paragraph")
        t = Text(x=0, y=0, content="hello", tspans=(bad,),
                 font_family="sans-serif", font_size=16)
        self.assertFalse(t.render_is_flat())

    def test_multiple_empty_wrappers_plus_bodies_is_flat(self):
        from geometry.tspan import Tspan
        w1 = Tspan(id=0, content="", jas_role="paragraph")
        b1 = Tspan(id=1, content="first")
        w2 = Tspan(id=2, content="", jas_role="paragraph")
        b2 = Tspan(id=3, content="second")
        t = Text(x=0, y=0, content="firstsecond",
                 tspans=(w1, b1, w2, b2),
                 font_family="sans-serif", font_size=16,
                 width=300, height=200)
        self.assertTrue(t.render_is_flat())


class ClearIdsTest(absltest.TestCase):
    """clear_ids strips the stable id from an element and its descendants
    so a duplicated element never shares identity with its source."""

    def test_clears_leaf_id(self):
        rect = Rect(x=0, y=0, width=10, height=10, id="rect-1")
        cleared = clear_ids(rect)
        self.assertIsNone(cleared.id)
        # Source is untouched (frozen dataclass returns a copy).
        self.assertEqual(rect.id, "rect-1")

    def test_leaf_without_id_is_unchanged(self):
        rect = Rect(x=0, y=0, width=10, height=10)
        self.assertIsNone(clear_ids(rect).id)

    def test_clears_recursively_in_group(self):
        inner = Rect(x=0, y=0, width=10, height=10, id="inner-1")
        group = Group(children=(inner,), id="group-1")
        cleared = clear_ids(group)
        self.assertIsNone(cleared.id)
        self.assertIsNone(cleared.children[0].id)
        # Originals untouched.
        self.assertEqual(group.id, "group-1")
        self.assertEqual(group.children[0].id, "inner-1")

    def test_clears_recursively_in_layer(self):
        inner = Rect(x=0, y=0, width=10, height=10, id="inner-1")
        layer = Layer(children=(inner,), id="layer-1", name="L0")
        cleared = clear_ids(layer)
        self.assertIsInstance(cleared, Layer)
        self.assertIsNone(cleared.id)
        self.assertIsNone(cleared.children[0].id)
        # Other fields preserved.
        self.assertEqual(cleared.name, "L0")

    def test_clears_a_compound_shapes_operands(self):
        # A compound's operands are OWNED, but they are not `children`, so a
        # walk over children alone clears the compound's own id and leaves
        # every operand id duplicated on the copy. Both active ports fixed
        # this on 2026-07-27 (element.rs `clear_ids` descends `operands`,
        # mirroring `Document::element_ids`); the reference never received it.
        nested = Rect(x=5, y=5, width=2, height=2, id="nested-1")
        operands = (
            Rect(x=0, y=0, width=10, height=10, id="operand-a"),
            Group(children=(nested,), id="operand-b"),
        )
        compound = CompoundShape(operation=CompoundOperation.EXCLUDE,
                                 operands=operands, id="compound-1")
        cleared = clear_ids(compound)
        self.assertIsInstance(cleared, CompoundShape)
        self.assertIsNone(cleared.id)
        self.assertEqual([o.id for o in cleared.operands], [None, None])
        self.assertIsNone(cleared.operands[1].children[0].id)
        # Bystanders: the operation and the operand geometry are untouched.
        self.assertEqual(cleared.operation, CompoundOperation.EXCLUDE)
        self.assertEqual(cleared.operands[0].width, 10)
        # The source keeps every identity it had.
        self.assertEqual(compound.id, "compound-1")
        self.assertEqual([o.id for o in compound.operands],
                         ["operand-a", "operand-b"])
        self.assertEqual(compound.operands[1].children[0].id, "nested-1")


class BrushPromotionTest(absltest.TestCase):
    """Applying a brush to a Line or an open Polyline PROMOTES it to a
    geometry-identical Path that carries the brush (the "upgrade naturally"
    convention, BRUSHES.md §Stroke styling interaction). Mirrors the Rust
    `brush_apply_promotes_*` arms beside `promote_to_path_for_brush`.

    The carried fields are DERIVED from the dataclasses, not listed: every
    field the source kind shares with Path is set away from its default in
    the fixture below and must arrive unchanged, so a field added to both
    kinds later is covered without editing this test."""

    def _decorated_line(self):
        from geometry.element import StrokeWidthPoint, Visibility
        return Line(
            x1=1.0, y1=2.0, x2=30.0, y2=40.0,
            stroke=Stroke(RgbColor(0.1, 0.2, 0.3), width=5.0),
            width_points=(StrokeWidthPoint(0.5, 2.0, 2.0),),
            opacity=0.5,
            transform=Transform(e=3.0, f=4.0),
            locked=True,
            visibility=Visibility.OUTLINE,
            blend_mode=BlendMode.MULTIPLY,
            mask=Mask(subtree=Rect(x=0, y=0, width=1, height=1)),
            stroke_gradient=Gradient(type=GradientType.RADIAL),
            name="my line",
            id="line-7")

    def _decorated_polyline(self):
        from geometry.element import Visibility
        return Polyline(
            points=((0.0, 0.0), (10.0, 5.0), (20.0, 0.0)),
            fill=Fill(RgbColor(1.0, 0.0, 0.0)),
            stroke=Stroke(RgbColor(0.0, 0.0, 0.0), width=3.0),
            opacity=0.25,
            transform=Transform(e=7.0, f=8.0),
            locked=True,
            visibility=Visibility.OUTLINE,
            blend_mode=BlendMode.SCREEN,
            mask=Mask(subtree=Rect(x=0, y=0, width=1, height=1)),
            fill_gradient=Gradient(type=GradientType.LINEAR, angle=30.0),
            stroke_gradient=Gradient(type=GradientType.RADIAL),
            name="my poly",
            id="poly-1")

    def _assert_shared_fields_carried(self, source, promoted):
        import dataclasses
        path_fields = {f.name for f in dataclasses.fields(Path)}
        shared = [f for f in dataclasses.fields(source)
                  if f.name in path_fields]
        self.assertGreaterEqual(len(shared), 10,
                                "the shared-field census found too few fields")
        for f in shared:
            value = getattr(source, f.name)
            default = (f.default if f.default is not dataclasses.MISSING
                       else dataclasses.MISSING)
            self.assertNotEqual(
                value, default,
                f"fixture leaves {type(source).__name__}.{f.name} at its "
                f"default, so this arm cannot see it dropped")
            self.assertEqual(getattr(promoted, f.name), value,
                             f"{f.name} was not carried across the promotion")

    def test_brush_apply_promotes_line_to_path_geometry_identical(self):
        from geometry.element import with_stroke_brush
        line = self._decorated_line()
        promoted = with_stroke_brush(line, "charcoal")
        self.assertIsInstance(promoted, Path,
                              "a brush on a Line must promote it to a Path")
        self.assertEqual(promoted.d, (MoveTo(1.0, 2.0), LineTo(30.0, 40.0)))
        self.assertEqual(promoted.stroke_brush, "charcoal")
        # A Line has no fill, so none is synthesised.
        self.assertIsNone(promoted.fill)
        self.assertIsNone(promoted.fill_gradient)
        self._assert_shared_fields_carried(line, promoted)

    def test_brush_apply_promotes_polyline_carrying_fill(self):
        from geometry.element import with_stroke_brush
        poly = self._decorated_polyline()
        promoted = with_stroke_brush(poly, "charcoal")
        self.assertIsInstance(promoted, Path,
                              "a brush on a Polyline must promote it to a Path")
        self.assertEqual(promoted.d, (MoveTo(0.0, 0.0), LineTo(10.0, 5.0),
                                      LineTo(20.0, 0.0)))
        self.assertEqual(promoted.stroke_brush, "charcoal")
        self._assert_shared_fields_carried(poly, promoted)

    def test_brush_overrides_on_a_line_also_promotes(self):
        from geometry.element import with_stroke_brush_overrides
        promoted = with_stroke_brush_overrides(self._decorated_line(),
                                               '{"angle":9}')
        self.assertIsInstance(promoted, Path)
        self.assertEqual(promoted.stroke_brush_overrides, '{"angle":9}')
        self.assertIsNone(promoted.stroke_brush)
        self.assertEqual(promoted.d, (MoveTo(1.0, 2.0), LineTo(30.0, 40.0)))

    def test_brush_overrides_on_a_polyline_also_promotes(self):
        from geometry.element import with_stroke_brush_overrides
        promoted = with_stroke_brush_overrides(self._decorated_polyline(),
                                               '{"angle":9}')
        self.assertIsInstance(promoted, Path)
        self.assertEqual(promoted.stroke_brush_overrides, '{"angle":9}')
        self.assertEqual(len(promoted.d), 3)

    def test_brush_clear_does_not_promote(self):
        # Clearing (None) is not a brush application.
        from geometry.element import (
            with_stroke_brush, with_stroke_brush_overrides)
        for elem in (self._decorated_line(), self._decorated_polyline()):
            self.assertIs(with_stroke_brush(elem, None), elem)
            self.assertIs(with_stroke_brush_overrides(elem, None), elem)

    def test_degenerate_polyline_is_not_promoted(self):
        from geometry.element import (
            with_stroke_brush, with_stroke_brush_overrides)
        for pts in ((), ((5.0, 5.0),)):
            poly = Polyline(points=pts, stroke=Stroke(RgbColor(0, 0, 0)))
            self.assertIs(with_stroke_brush(poly, "charcoal"), poly)
            self.assertIs(with_stroke_brush_overrides(poly, "{}"), poly)

    def test_other_kinds_are_unchanged(self):
        from geometry.element import with_stroke_brush
        for elem in (Rect(x=0, y=0, width=5, height=5),
                     Polygon(points=((0, 0), (5, 0), (5, 5))),
                     Ellipse(cx=0, cy=0, rx=2, ry=3)):
            self.assertIs(with_stroke_brush(elem, "charcoal"), elem)



class LayerColorTest(absltest.TestCase):
    """STATUS-jas row 53(b): the one normalizer every codec reads a layer
    colour through. Mirrors Rust `normalize_layer_color` and Swift
    `normalizeLayerColor`; the shared vector `layer_color.svg` pins the
    same four shapes across all three."""

    def test_a_layer_has_no_colour_by_default(self):
        from geometry.element import Layer
        self.assertIsNone(Layer().color)

    def test_normalize_layer_color(self):
        from geometry.element import normalize_layer_color as n
        self.assertEqual(n("#4a90d9"), "#4a90d9")
        self.assertEqual(n("#FF8000"), "#ff8000")
        for bad in (None, "", "blue", "#fff", "#4a90d9ff", "4a90d9#",
                    "#4a90dg", "#\u0664a90d9"[:7], 7):
            self.assertIsNone(n(bad), repr(bad))

if __name__ == "__main__":
    absltest.main()
