"""ROTATE_TOOL.md and ROT-062 (P0): a positive angle turns the selection
COUNTER-clockwise as the artist sees it. The document is y-down, so a point at
3 o'clock moves toward 12 o'clock, which is toward SMALLER y. The same arm
lives in both active ports (transform_apply.rs, TransformApplyTests.swift).
Until 2026-10-24 every implementation turned a positive angle clockwise."""
import math

from algorithms.transform_apply import rotate_matrix, shear_matrix


def test_a_positive_angle_turns_a_three_oclock_point_toward_twelve():
    x, y = rotate_matrix(30.0, 0.0, 0.0).apply_point(1.0, 0.0)
    assert abs(x - math.cos(30.0 * (math.pi / 180))) < 1e-12
    assert y < 0.0, f"a 3 o'clock point moves UP the screen (smaller y), got {y}"
    assert abs(y + 0.5) < 1e-12


def test_shear_positive_angle_follows_shear_tool_spec():
    # SHEAR_TOOL.md: horizontal +angle slides points above ref RIGHT;
    # vertical +angle slides points right of ref UP.
    hx, hy = shear_matrix(45.0, "horizontal", 0.0, 0.0, 0.0).apply_point(0.0, -10.0)
    assert abs(hx - 10.0) < 1e-12 and abs(hy + 10.0) < 1e-12
    vx, vy = shear_matrix(45.0, "vertical", 0.0, 0.0, 0.0).apply_point(10.0, 0.0)
    assert abs(vx - 10.0) < 1e-12 and abs(vy + 10.0) < 1e-12


def test_shared_transform_apply_corpus():
    """Shared corpus ``test_fixtures/algorithms/transform_apply.json``."""
    import json
    import os
    from algorithms.transform_apply import scale_matrix, stroke_width_factor

    root = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
    fixture = os.path.join(root, "test_fixtures", "algorithms", "transform_apply.json")
    with open(fixture, encoding="utf-8") as fh:
        vectors = [v for v in json.load(fh)["vectors"] if not v.get("_skip", False)]

    checked = 0
    for tc in vectors:
        fn = tc["function"]
        want = tc["expected"]
        if fn == "stroke_width_factor":
            assert set(want.keys()) == {"factor"}, f"{tc['name']}: unexpected keys {sorted(want.keys())}"
            got = stroke_width_factor(tc.get("sx", 1.0), tc.get("sy", 1.0))
            assert abs(got - want["factor"]) <= 1e-12, f"{tc['name']}: {got} != {want['factor']}"
        else:
            if fn == "scale_matrix":
                t = scale_matrix(tc.get("sx", 1.0), tc.get("sy", 1.0), tc.get("rx", 0.0), tc.get("ry", 0.0))
            elif fn == "rotate_matrix":
                t = rotate_matrix(tc.get("theta_deg", 0.0), tc.get("rx", 0.0), tc.get("ry", 0.0))
            elif fn == "shear_matrix":
                t = shear_matrix(
                    tc.get("angle_deg", 0.0),
                    tc.get("axis", "horizontal"),
                    tc.get("axis_angle_deg", 0.0),
                    tc.get("rx", 0.0),
                    tc.get("ry", 0.0),
                )
            else:
                raise AssertionError(f"Unknown transform_apply function: {fn}")
            assert set(want.keys()) == {"m", "origin_image", "probe_image"}, (
                f"{tc['name']}: unexpected keys {sorted(want.keys())}"
            )
            got_m = [t.a, t.b, t.c, t.d, t.e, t.f]
            assert len(got_m) == len(want["m"]), f"{tc['name']}: matrix length {len(got_m)} != {len(want['m'])}"
            for g, w in zip(got_m, want["m"], strict=True):
                assert abs(g - w) <= 1e-12, f"{tc['name']}: m {got_m} != {want['m']}"
            ox, oy = t.apply_point(0.0, 0.0)
            wox, woy = want["origin_image"]
            assert abs(ox - wox) <= 1e-12 and abs(oy - woy) <= 1e-12, tc["name"]
            px, py = t.apply_point(100.0, 40.0)
            wpx, wpy = want["probe_image"]
            assert abs(px - wpx) <= 1e-12 and abs(py - wpy) <= 1e-12, tc["name"]
        checked += 1
    assert checked >= 22, f"expected >= 22 vectors, checked {checked}"
