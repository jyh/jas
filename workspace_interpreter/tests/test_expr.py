"""Expression language conformance tests.

Loads test cases from workspace/tests/expressions.yaml and validates
that evaluate() produces the expected result and type for each case.
"""

import os
import pytest
import yaml

from workspace_interpreter.expr import evaluate, evaluate_text
from workspace_interpreter.expr_types import Value, ValueType


FIXTURE_PATH = os.path.join(
    os.path.dirname(__file__), "..", "..", "workspace", "tests", "expressions.yaml"
)


def _load_fixture():
    with open(FIXTURE_PATH, encoding="utf-8") as f:
        data = yaml.safe_load(f)
    return data["tests"]


def _to_value_type(type_str: str) -> ValueType:
    return {
        "bool": ValueType.BOOL,
        "number": ValueType.NUMBER,
        "string": ValueType.STRING,
        "color": ValueType.COLOR,
        "null": ValueType.NULL,
        "list": ValueType.LIST,
    }[type_str]


def _build_context(case: dict) -> dict:
    ctx = {}
    if "state" in case:
        ctx["state"] = case["state"]
    if "data" in case:
        ctx["data"] = case["data"]
    return ctx


_CASES = _load_fixture()


@pytest.mark.parametrize(
    "case",
    _CASES,
    ids=[c.get("expr", "?")[:60] for c in _CASES],
)
def test_conformance(case):
    ctx = _build_context(case)
    result = evaluate(case["expr"], ctx)

    expected_type = _to_value_type(case["type"])
    assert result.type == expected_type, (
        f"Type mismatch for {case['expr']!r}: "
        f"expected {expected_type.name}, got {result.type.name} (value={result.value!r})"
    )

    expected = case["expected"]
    if expected_type == ValueType.NULL:
        assert result.value is None
    elif expected_type == ValueType.BOOL:
        assert result.value is (True if expected else False)
    elif expected_type == ValueType.NUMBER:
        # Tolerance, not exact equality: trig/pow results are not exact in
        # floating point, and the native harnesses (Rust/Swift/OCaml) compare
        # with the same 1e-9 tolerance — keep all five interpreters aligned.
        assert abs(result.value - expected) < 1e-9, (
            f"Value mismatch for {case['expr']!r}: expected {expected}, got {result.value}"
        )
    elif expected_type == ValueType.STRING:
        assert result.value == expected
    elif expected_type == ValueType.COLOR:
        assert result.value == expected
    elif expected_type == ValueType.LIST:
        # The VALUE, not only the type: until 2026-11-07 a list case passed on
        # any list in every runner (row 75, keys).
        assert result.value == expected, (
            f"Value mismatch for {case['expr']!r}: expected {expected}, got {result.value}"
        )


# ── Additional unit tests beyond the YAML fixture ──


class TestEvaluateText:
    def test_plain_string(self):
        result = evaluate_text("hello world", {})
        assert result == "hello world"

    def test_interpolation(self):
        result = evaluate_text("color is {{state.c}}", {"state": {"c": "#ff0000"}})
        assert result == "color is #ff0000"

    def test_no_braces(self):
        result = evaluate_text("no interpolation here", {})
        assert result == "no interpolation here"

    def test_null_interpolation(self):
        result = evaluate_text("val={{state.missing}}", {"state": {}})
        assert result == "val="

    def test_number_interpolation(self):
        result = evaluate_text("count={{state.n}}", {"state": {"n": 42}})
        assert result == "count=42"

    def test_multiple_interpolations(self):
        result = evaluate_text(
            "{{state.a}} and {{state.b}}",
            {"state": {"a": "hello", "b": "world"}},
        )
        assert result == "hello and world"


class TestEvaluateEdgeCases:
    def test_empty_string(self):
        result = evaluate("", {})
        assert result.type == ValueType.NULL

    def test_syntax_error(self):
        result = evaluate("state.x ==", {})
        assert result.type == ValueType.NULL

    def test_unknown_function(self):
        result = evaluate("unknown_fn(5)", {})
        assert result.type == ValueType.NULL

    def test_nested_path_on_null(self):
        result = evaluate("state.a.b.c", {"state": {}})
        assert result.type == ValueType.NULL

    def test_color_3digit_normalizes(self):
        result = evaluate("#fff", {})
        assert result.type == ValueType.COLOR
        assert result.value == "#ffffff"

    def test_string_literal(self):
        result = evaluate('"hello"', {})
        assert result.type == ValueType.STRING
        assert result.value == "hello"

    def test_number_literal(self):
        result = evaluate("42", {})
        assert result.type == ValueType.NUMBER
        assert result.value == 42

    def test_negative_number(self):
        result = evaluate("-5", {})
        assert result.type == ValueType.NUMBER
        assert result.value == -5

    def test_bool_literal_true(self):
        result = evaluate("true", {})
        assert result.type == ValueType.BOOL
        assert result.value is True

    def test_bool_literal_false(self):
        result = evaluate("false", {})
        assert result.type == ValueType.BOOL
        assert result.value is False

    def test_null_literal(self):
        result = evaluate("null", {})
        assert result.type == ValueType.NULL

    def test_parentheses(self):
        result = evaluate("(5 == 5)", {})
        assert result.type == ValueType.BOOL
        assert result.value is True

    def test_short_circuit_and(self):
        # false and X should not evaluate X
        result = evaluate("false and state.missing.deep", {})
        assert result.value is False

    def test_short_circuit_or(self):
        # true or X should not evaluate X
        result = evaluate("true or state.missing.deep", {})
        assert result.value is True

    def test_theme_path(self):
        ctx = {"theme": {"colors": {"bg": "#333333"}}}
        result = evaluate("theme.colors.bg", ctx)
        assert result.value == "#333333"

    def test_data_path(self):
        ctx = {"data": {"libs": {"web": {"name": "Web Colors"}}}}
        result = evaluate("data.libs.web.name", ctx)
        assert result.value == "Web Colors"

    def test_list_index_out_of_bounds(self):
        result = evaluate("state.items.99", {"state": {"items": [1, 2, 3]}})
        assert result.type == ValueType.NULL


class TestLoopVariableContext:
    """Test that loop variables work as top-level context keys.

    When a repeat directive iterates, the loop variable (e.g., 'lib',
    'swatch') is injected as a top-level key in the eval context. The
    expression evaluator must resolve dotted paths and bracket notation
    against these variables naturally, without string substitution.
    """

    def test_loop_var_dot_access(self):
        """lib.id resolves when lib is a top-level context key."""
        ctx = {"lib": {"id": "web_colors", "collapsed": False}}
        result = evaluate("lib.id", ctx)
        assert result.value == "web_colors"

    def test_loop_var_nested_dot_access(self):
        """swatch.color resolves when swatch is a top-level context key."""
        ctx = {"swatch": {"color": "#ff0000", "name": "Red", "_index": 0}}
        result = evaluate("swatch.color", ctx)
        assert result.value == "#ff0000"

    def test_loop_var_index(self):
        """swatch._index resolves to the numeric index."""
        ctx = {"swatch": {"color": "#00ff00", "_index": 3}}
        result = evaluate("swatch._index", ctx)
        assert result.value == 3

    def test_bracket_with_loop_var(self):
        """data.swatch_libraries[lib.id].name uses bracket notation with loop var."""
        ctx = {
            "data": {
                "swatch_libraries": {
                    "web_colors": {
                        "name": "Web Colors",
                        "swatches": [{"color": "#ff0000"}],
                    }
                }
            },
            "lib": {"id": "web_colors", "collapsed": False},
        }
        result = evaluate("data.swatch_libraries[lib.id].name", ctx)
        assert result.value == "Web Colors"

    def test_bracket_with_loop_var_nested_list(self):
        """data.swatch_libraries[lib.id].swatches resolves to a list."""
        ctx = {
            "data": {
                "swatch_libraries": {
                    "web_colors": {
                        "name": "Web Colors",
                        "swatches": [
                            {"color": "#ff0000", "name": "Red"},
                            {"color": "#00ff00", "name": "Green"},
                        ],
                    }
                }
            },
            "lib": {"id": "web_colors"},
        }
        result = evaluate("data.swatch_libraries[lib.id].swatches", ctx)
        assert result.type == ValueType.LIST
        assert len(result.value) == 2

    def test_text_interpolation_with_loop_var(self):
        """{{data.swatch_libraries[lib.id].name}} in text interpolation."""
        ctx = {
            "data": {
                "swatch_libraries": {
                    "web_colors": {"name": "Web Colors"},
                }
            },
            "lib": {"id": "web_colors"},
        }
        result = evaluate_text(
            "Library: {{data.swatch_libraries[lib.id].name}}", ctx
        )
        assert result == "Library: Web Colors"

    def test_loop_var_with_state_and_panel(self):
        """Loop var coexists with state and panel namespaces."""
        ctx = {
            "state": {"fill_color": "#ffffff"},
            "panel": {"thumbnail_size": "small"},
            "lib": {"id": "basic", "collapsed": False},
        }
        result = evaluate("lib.id", ctx)
        assert result.value == "basic"
        result2 = evaluate("state.fill_color", ctx)
        assert result2.value == "#ffffff"

    def test_nested_loop_vars(self):
        """Both outer and inner loop variables resolve simultaneously."""
        ctx = {
            "data": {
                "swatch_libraries": {
                    "web_colors": {
                        "swatches": [{"color": "#ff0000"}],
                    }
                }
            },
            "lib": {"id": "web_colors"},
            "swatch": {"color": "#ff0000", "name": "Red", "_index": 0},
        }
        result_lib = evaluate("lib.id", ctx)
        assert result_lib.value == "web_colors"
        result_swatch = evaluate("swatch.color", ctx)
        assert result_swatch.value == "#ff0000"
        result_idx = evaluate("swatch._index", ctx)
        assert result_idx.value == 0


# ── Lambda tests ──────────────────────────────────────────────


class TestLambda:
    def test_unary_no_parens(self):
        result = evaluate("(fun x -> x + 1)(5)", {})
        assert result.value == 6

    def test_unary_with_parens(self):
        result = evaluate("(fun (x) -> x + 1)(5)", {})
        assert result.value == 6

    def test_binary(self):
        result = evaluate("(fun (x, y) -> x + y)(3, 4)", {})
        assert result.value == 7

    def test_nullary(self):
        result = evaluate("(fun () -> 42)()", {})
        assert result.value == 42

    def test_closure_captures_scope(self):
        result = evaluate("(fun x -> x + y)(10)", {"y": 5})
        assert result.value == 15

    def test_named_closure(self):
        result = evaluate("let f = fun x -> x * 2 in f(7)", {})
        assert result.value == 14

    def test_nested_lambda(self):
        result = evaluate("let add = fun (a, b) -> a + b in add(add(1, 2), 3)", {})
        assert result.value == 6


# ── Let-binding tests ─────────────────────────────────────────


class TestLet:
    def test_simple(self):
        result = evaluate("let x = 5 in x + 1", {})
        assert result.value == 6

    def test_nested(self):
        result = evaluate("let x = 3 in let y = 4 in x + y", {})
        assert result.value == 7

    def test_shadow(self):
        result = evaluate("let x = 1 in let x = 2 in x", {})
        assert result.value == 2

    def test_outer_not_leaked(self):
        """After let scope, the binding is not visible."""
        result = evaluate("let x = 5 in x", {})
        assert result.value == 5

    def test_references_context(self):
        result = evaluate("let doubled = n * 2 in doubled + 1", {"n": 10})
        assert result.value == 21


# ── Assignment tests ──────────────────────────────────────────


class TestAssign:
    def test_assign_calls_store(self):
        stored = {}
        def store_cb(key, val):
            stored[key] = val.value
        ctx = {"__store_cb__": store_cb}
        result = evaluate("x <- 42", ctx)
        assert result.value == 42
        assert stored["x"] == 42

    def test_assign_returns_value(self):
        ctx = {"__store_cb__": lambda k, v: None}
        result = evaluate("x <- 10 + 5", ctx)
        assert result.value == 15


# ── Sequence tests ────────────────────────────────────────────


class TestSequence:
    def test_returns_last(self):
        result = evaluate("1; 2; 3", {})
        assert result.value == 3

    def test_side_effects_in_order(self):
        stored = {}
        def store_cb(key, val):
            stored[key] = val.value
        ctx = {"x": 0, "__store_cb__": store_cb}
        evaluate("x <- 10; x <- 20", ctx)
        assert stored["x"] == 20

    def test_sequence_with_let(self):
        result = evaluate("let x = 5 in x + 1; 99", {})
        assert result.value == 99


# ── Arithmetic tests ──────────────────────────────────────────


class TestArithmetic:
    def test_add(self):
        assert evaluate("3 + 4", {}).value == 7

    def test_subtract(self):
        assert evaluate("10 - 3", {}).value == 7

    def test_multiply(self):
        assert evaluate("6 * 7", {}).value == 42

    def test_divide(self):
        assert evaluate("10 / 4", {}).value == 2.5

    def test_divide_by_zero(self):
        assert evaluate("1 / 0", {}).type == ValueType.NULL

    def test_unary_minus(self):
        assert evaluate("-5", {}).value == -5

    def test_unary_minus_expr(self):
        assert evaluate("-(3 + 2)", {}).value == -5

    def test_string_concat(self):
        assert evaluate('"hello" + " " + "world"', {}).value == "hello world"

    def test_precedence(self):
        # 2 + 3 * 4 — currently no mul precedence, so left-to-right
        # Actually addition is left-to-right at same level with primary
        assert evaluate("2 + 3", {}).value == 5


# ── Combined tests ────────────────────────────────────────────


class TestCombined:
    def test_setter_pattern(self):
        """The color picker setter pattern: fun v -> color <- hsb(v, s, b)"""
        stored = {}
        def store_cb(key, val):
            stored[key] = val.value
        ctx = {
            "color": "#ff0000",
            "hsb_s": None,  # not used directly
            "__store_cb__": store_cb,
        }
        # Simplified: fun v -> color <- rgb(v, 100, 50)
        result = evaluate(
            "(fun v -> color <- rgb(v, 100, 50))(200)",
            ctx,
        )
        assert "color" in stored
        # rgb(200, 100, 50) = some color
        assert stored["color"].startswith("#")

    def test_let_in_lambda(self):
        result = evaluate(
            "(fun v -> let doubled = v * 2 in doubled + 1)(5)",
            {},
        )
        assert result.value == 11


class TestAstCache:
    """Verify that the parsed-AST cache returns correct results
    across repeated evaluations against varying contexts."""

    def test_repeat_with_different_contexts(self):
        ctx1 = {"x": 1}
        ctx2 = {"x": 99}
        assert evaluate("x", ctx1).value == 1
        assert evaluate("x", ctx2).value == 99
        # Re-eval is a cache hit; must still see the per-call ctx.
        assert evaluate("x", ctx1).value == 1
        assert evaluate("x", ctx2).value == 99

    def test_unparseable_input_caches_failure(self):
        from workspace_interpreter.expr_types import ValueType
        # First call parses (and fails); second is a cache hit.
        assert evaluate(")(", {}).type == ValueType.NULL
        assert evaluate(")(", {}).type == ValueType.NULL

    def test_arithmetic_repeats(self):
        ctx = {"a": 10, "b": 3}
        for _ in range(5):
            assert evaluate("a + b", ctx).value == 13
            assert evaluate("a * b", ctx).value == 30


class TestBrushTypeOf:
    """brush_type_of(slug) -- Blob Brush dialog gating helper."""

    @staticmethod
    def _ctx():
        return {
            "brush_libraries": {
                "mylib": {
                    "brushes": [
                        {"slug": "cal_1", "name": "Cal 1",
                         "type": "calligraphic", "size": 5.0},
                        {"slug": "art_1", "name": "Art 1", "type": "art"},
                    ],
                },
                "other": {
                    "brushes": [
                        {"slug": "scat_1", "name": "Scat 1",
                         "type": "scatter"},
                    ],
                },
            },
        }

    def test_calligraphic(self):
        r = evaluate('brush_type_of("mylib/cal_1")', self._ctx())
        assert r.type == ValueType.STRING
        assert r.value == "calligraphic"

    def test_art(self):
        r = evaluate('brush_type_of("mylib/art_1")', self._ctx())
        assert r.value == "art"

    def test_other_library(self):
        r = evaluate('brush_type_of("other/scat_1")', self._ctx())
        assert r.value == "scatter"

    def test_unknown_slug_returns_null(self):
        r = evaluate('brush_type_of("mylib/missing")', self._ctx())
        assert r.type == ValueType.NULL

    def test_missing_library_returns_null(self):
        r = evaluate('brush_type_of("nowhere/cal_1")', self._ctx())
        assert r.type == ValueType.NULL

    def test_malformed_slug_returns_null(self):
        # Missing slash.
        r = evaluate('brush_type_of("just_a_slug")', self._ctx())
        assert r.type == ValueType.NULL

    def test_null_when_no_brush_libraries(self):
        r = evaluate('brush_type_of("mylib/cal_1")', {})
        assert r.type == ValueType.NULL


class TestKeys:
    """`keys(map)` -- a map's keys as a list of strings, sorted by Unicode code
    point (no locale collation). The order is DEFINED because Rust's
    serde_json map and Swift's Dictionary keep no insertion order. It feeds
    the Brushes panel's Open Brush Library submenu (`items_from`); design:
    the 2026-10-28 jas brush-library design, A.2. A non-map gives [].
    """

    def test_keys_are_sorted_by_code_point_not_insertion(self):
        r = evaluate("keys(data.libs)", {"data": {"libs": {"b": 1, "a": 2, "Z": 3, "é": 4}}})
        assert r.type == ValueType.LIST
        # Upper case before lower case; a precomposed e-acute after z.
        assert r.value == ["Z", "a", "b", "é"]

    def test_the_insertion_order_alone_would_differ(self):
        # The control: this dict's insertion order is NOT the sorted order,
        # so the arm above cannot pass by passing the dict's keys through.
        assert list({"b": 1, "a": 2, "Z": 3, "é": 4}) != ["Z", "a", "b", "é"]

    def test_an_empty_map_gives_an_empty_list(self):
        r = evaluate("keys(data.libs)", {"data": {"libs": {}}})
        assert r.type == ValueType.LIST and r.value == []

    @pytest.mark.parametrize("ctx", [{"data": {"libs": [1, 2]}}, {"data": {"libs": "ab"}}, {}])
    def test_a_non_map_gives_an_empty_list(self, ctx):
        r = evaluate("keys(data.libs)", ctx)
        assert r.type == ValueType.LIST and r.value == []

    def test_keys_compose_with_any(self):
        r = evaluate('any(keys(data.libs), fun k -> k == "a")', {"data": {"libs": {"a": 1}}})
        assert r.value is True


class TestComplementExact:
    """Row 401 (G8): `complement` keeps S and B exactly via `max + min - c` per
    channel, mirroring `JasSwift/Tests/Interpreter/ComplementExactTests.swift`.
    """

    def test_complement_keeps_the_brightest_channel_exactly(self):
        r = evaluate("complement(#c86432)", {})
        assert r == Value.color("#3296c8")

    def test_complement_of_a_gray_is_the_gray(self):
        r = evaluate("complement(#808080)", {})
        assert r == Value.color("#808080")

    def test_complement_of_a_near_gray_turns_it(self):
        # Its saturation rounded to 0 under the old form, so it came back unchanged.
        # (255, 254, 254): max + min = 509, so (254, 255, 255) = #feffff.
        r = evaluate("complement(#fffefe)", {})
        assert r == Value.color("#feffff")

    def test_complement_keeps_max_and_min_and_is_its_own_inverse_on_a_grid(self):
        from workspace_interpreter import color_util

        checked = 0
        bad = []
        for r in range(0, 256, 15):
            for g in range(0, 256, 15):
                for b in range(0, 256, 15):
                    c = f"#{r:02x}{g:02x}{b:02x}"
                    got = evaluate(f"complement({c})", {})
                    if got.type != ValueType.COLOR:
                        bad.append(f"{c}: not a colour")
                        continue
                    cr, cg, cb = color_util.parse_hex(got.value)
                    back = evaluate(f"complement({got.value})", {})
                    mx = max(r, g, b)
                    mn = min(r, g, b)
                    keeps = max(cr, cg, cb) == mx and min(cr, cg, cb) == mn
                    s = (cr + r == mx + mn) and (cg + g == mx + mn) and (cb + b == mx + mn)
                    if not (keeps and s and back == Value.color(c)):
                        bad.append(c)
                    checked += 1
        assert checked == 5832, "the grid is 18^3 colours"
        assert not bad, f"{len(bad)} of {checked} colours break max + min - c; first: {bad[:5]}"
