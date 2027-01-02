// Tests for the effect interpreter inside static/js/app.js: what a click on
// a panel's widget runs. app.js is one closure over the page, so the
// functions under test are cut out of the file by name and run over a state,
// a panel state and an action table of the test's own; the text that runs is
// app.js's, never a copy.
//
// Run by tests/test_app_js.py (pytest), or `node --test` on this file.

import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const here = (path) => new URL(path, import.meta.url);
const SOURCE = readFileSync(here("../../static/js/app.js"), "utf8");
const WORKSPACE = JSON.parse(
  readFileSync(here("../../../workspace/workspace.json"), "utf8"));
const EXPR_CONFORMANCE = JSON.parse(
  readFileSync(here("../../../test_fixtures/expressions/conformance.json"), "utf8"));

// `  function name(` to the first line that is `  }` alone.
function cutFunction(name) {
  const start = SOURCE.indexOf(`  function ${name}(`);
  assert.ok(start >= 0, `app.js has no function ${name}`);
  const end = SOURCE.indexOf("\n  }\n", start);
  assert.ok(end > start, `app.js: ${name} has no end`);
  return SOURCE.slice(start, end + 5);
}

// `  var name = ` to the first `;` that ends a line.
function cutVar(name) {
  const start = SOURCE.indexOf(`  var ${name} = `);
  assert.ok(start >= 0, `app.js has no var ${name}`);
  return SOURCE.slice(start, SOURCE.indexOf(";\n", start) + 2);
}

// `  var name = {` to the first `\n  };\n` closing the top-level object literal.
function cutObjectVar(name) {
  const start = SOURCE.indexOf(`  var ${name} = {`);
  assert.ok(start >= 0, `app.js has no object var ${name}`);
  const end = SOURCE.indexOf("\n  };\n", start);
  assert.ok(end > start, `app.js: ${name} has no closing };`);
  return SOURCE.slice(start, end + 6);
}

const FUNCTIONS = ["parseColor", "rgbToHsb", "hsbToRgb", "cmykToRgb", "rgbToHexStr",
  "rgbToCmyk", "_isBound", "_toCmpStr", "_splitTopLevel", "resolve", "evalExpr",
  "evalCondition", "setState", "runEffects", "runEffect", "dispatch"];

function page(state, panelState, actions = {}, activeDocumentCtx = {}) {
  const body = [
    "var workspaceCtx = {};",
    "var dialogState = null;",
    "var console = { log() {}, warn() {} };",
    "function updateBindings() {}",
    "function syncPanelColorState() {}",
    cutVar("_NAMESPACES"),
    cutVar("OUTER_WHITE_SPACE"),
    cutVar("STATE_TO_PANEL_FIELD"),
    cutObjectVar("colorFunctions"),
    ...FUNCTIONS.map(cutFunction),
    "return { runEffects, dispatch, resolve, evalExpr };",
  ].join("\n");
  const make = new Function("state", "panelState", "actions", "activeDocumentCtx", body);
  return { state, panelState, activeDocumentCtx, ...make(state, panelState, actions, activeDocumentCtx) };
}

function run(effects, { state = {}, panel = {}, actions = {}, ctx = {} } = {}) {
  const p = page(state, panel, actions);
  p.runEffects(effects, ctx);
  return p;
}

function widget(node, id) {
  if (!node || typeof node !== "object") return null;
  if (node.id === id) return node;
  for (const child of node.children || []) {
    const found = widget(child, id);
    if (found) return found;
  }
  return null;
}

describe("let", () => {
  it("binds for every effect after it in the list", () => {
    const p = run([
      { let: { ticked: "not panel.on" } },
      { set_panel_state: { key: "on", value: "ticked" } },
      { set: { on: "ticked" } },
    ], { panel: { on: false } });
    assert.equal(p.panelState.on, true);
    assert.equal(p.state.on, true, "the second write reads the binding, not the panel");
  });

  it("does not bind for the effects before it, nor for the next list", () => {
    const p = page({}, {});
    p.runEffects([{ set: { a: "x" } }, { let: { x: "7" } }], {});
    p.runEffects([{ set: { b: "x" } }], {});
    assert.deepEqual([p.state.a, p.state.b], ["x", "x"]);
  });

  it("leaves the caller's context as it was", () => {
    const ctx = { params: { n: 1 } };
    run([{ let: { x: "param.n" } }, { set: { a: "x" } }], { ctx });
    assert.deepEqual(ctx, { params: { n: 1 } });
  });

  it("reads the bindings before it, of the same let and of an earlier one", () => {
    const p = run([
      { let: { one: "state.n", two: "one" } },
      { let: { three: "two" } },
      { set: { out: "three" } },
    ], { state: { n: 5 } });
    assert.equal(p.state.out, 5);
  });

  it("takes the latest of two bindings of one name", () => {
    const p = run([
      { let: { x: "state.a" } }, { let: { x: "state.b" } }, { set: { out: "x" } },
    ], { state: { a: 1, b: 2 } });
    assert.equal(p.state.out, 2);
  });

  it("holds false, zero, null and the empty string as values", () => {
    for (const value of [false, 0, null, ""]) {
      const p = run([{ let: { x: "state.v" } }, { set: { out: "x" } }],
        { state: { v: value } });
      assert.equal(p.state.out, value, `bound to ${JSON.stringify(value)}`);
    }
  });

  it("does not rename a key that is called as the binding is", () => {
    const p = run([
      { let: { dashed: "not panel.dashed", on: "state.on" } },
      { set_panel_state: { key: "dashed", value: "dashed" } },
      { toggle: "on" },
      { toggle: "{{param.side}}_open" },
    ], { state: { on: true, left_open: true }, panel: { dashed: false },
      ctx: { params: { side: "left" } } });
    assert.deepEqual([p.panelState, p.state],
      [{ dashed: true }, { on: false, left_open: false }]);
  });

  it("takes the literals null, true and false as values, as `set` does", () => {
    const p = run([
      { let: { n: "null", t: "true", f: "if state.on then true else false" } },
      { set_panel_state: { key: "n", value: "n" } },
      { set_panel_state: { key: "t", value: "t" } },
      { set_panel_state: { key: "f", value: "f" } },
    ], { state: { on: false } });
    assert.deepEqual(p.panelState, { n: null, t: true, f: false });
  });

  it("is read in a condition, a comparison, a negation and a ternary", () => {
    for (const [on, expected] of [[true, ["yes", true, false, "a"]],
      [false, ["no", false, true, "b"]]]) {
      const p = run([
        { let: { x: "state.on" } },
        { if: { condition: "x",
          then: [{ set: { seen: '"yes"' } }], else: [{ set: { seen: '"no"' } }] } },
        { set: { same: "x == true", other: "not x", pick: 'if x then "a" else "b"' } },
      ], { state: { on } });
      assert.deepEqual(
        [p.state.seen, p.state.same, p.state.other, p.state.pick], expected);
    }
  });

  it("is read inside a longer text", () => {
    const p = run([{ let: { n: "state.n" } }, { set: { out: "no. {{n}}!" } }],
      { state: { n: 3 } });
    assert.equal(p.state.out, "no. 3!");
  });

  it("gives a field of the value it bound, and null past the end of one", () => {
    const p = run([
      { let: { e: "param.elem" } },
      { set: { name: "e.name", deep: "e.common.locked", none: "e.nothing.at.all" } },
    ], { ctx: { params: { elem: { name: "A", common: { locked: true } } } } });
    assert.deepEqual([p.state.name, p.state.deep, p.state.none], ["A", true, null]);
  });

  it("with `in` binds for that list alone", () => {
    const p = run([
      { let: { x: "state.n" }, in: [{ set: { inside: "x" } }] },
      { set: { outside: "x" } },
    ], { state: { n: 4 } });
    assert.deepEqual([p.state.inside, p.state.outside], [4, "x"]);
  });

  it("with `in` leaves an outer binding of the same name as it was", () => {
    const p = run([
      { let: { x: "state.a" } },
      { let: { x: "state.b" }, in: [{ set: { inside: "x" } }] },
      { set: { outside: "x" } },
    ], { state: { a: 1, b: 2 } });
    assert.deepEqual([p.state.inside, p.state.outside], [2, 1]);
  });

  it("reaches an action the list dispatches, through its params", () => {
    const p = run([
      { let: { x: "state.n" } },
      { dispatch: { action: "act", params: { given: "x" } } },
    ], { state: { n: 4 },
      actions: { act: { effects: [{ set: { got: "param.given" } }] } } });
    assert.equal(p.state.got, 4);
  });

  it("binds no name of its own accord", () => {
    const p = run([
      { let: { x: "1" } }, { set: { a: "toString", b: "constructor" } }]);
    assert.deepEqual([p.state.a, p.state.b], ["toString", "constructor"]);
  });
});

describe("the Dashed box of the Stroke panel", () => {
  const box = widget(
    WORKSPACE.panels.stroke_panel_content.content, "stk_dashed");
  const click = box.behavior.find((b) => b.event === "click").effects;

  it("ticks, unticks and ticks again", () => {
    const p = page({ stroke_dashed: false }, { dashed: false });
    for (const expected of [true, false, true]) {
      p.runEffects(click, {});
      assert.equal(p.panelState.dashed, expected);
      assert.equal(p.state.stroke_dashed, expected);
    }
  });

  it("writes one answer where the panel and the global differ", () => {
    const p = page({ stroke_dashed: false }, { dashed: true });
    p.runEffects(click, {});
    assert.deepEqual([p.panelState.dashed, p.state.stroke_dashed], [false, false]);
  });

  it("is unticked by the action of the same name too", () => {
    const p = page({ stroke_dashed: true }, { dashed: true },
      WORKSPACE.actions);
    p.dispatch("toggle_dashed_line", {});
    assert.deepEqual([p.panelState.dashed, p.state.stroke_dashed], [false, false]);
  });
});

describe("Color menu: Invert and Complement (row 782)", () => {
  const colorVectors = EXPR_CONFORMANCE.filter(
    (v) => /^(invert|complement)\(/.test(v.expr));

  it("matches every invert and complement vector in test_fixtures/expressions/conformance.json", () => {
    assert.ok(colorVectors.length >= 11, `expected >= 11 vectors, got ${colorVectors.length}`);
    for (const v of colorVectors) {
      const p = page(Object.assign({}, v.state || {}), {});
      const got = p.evalExpr(v.expr, {});
      assert.equal(got, v.expected, `${v.expr} -> ${JSON.stringify(got)}, expected ${JSON.stringify(v.expected)}`);
    }
  });

  it("invert_active_color inverts fill or stroke and pushes to recent_colors", () => {
    const pFill = page(
      { fill_on_top: true, fill_color: "#c86432", stroke_color: "#000000" },
      {}, WORKSPACE.actions, { has_selection: false, recent_colors: [] });
    pFill.dispatch("invert_active_color", {});
    assert.equal(pFill.state.fill_color, "#379bcd");
    assert.equal(pFill.state.stroke_color, "#000000");
    assert.deepEqual(pFill.activeDocumentCtx.recent_colors, ["#379bcd"]);

    const pStroke = page(
      { fill_on_top: false, fill_color: "#c86432", stroke_color: "#000000" },
      {}, WORKSPACE.actions, { has_selection: false, recent_colors: [] });
    pStroke.dispatch("invert_active_color", {});
    assert.equal(pStroke.state.fill_color, "#c86432");
    assert.equal(pStroke.state.stroke_color, "#ffffff");
    assert.deepEqual(pStroke.activeDocumentCtx.recent_colors, ["#ffffff"]);
  });

  it("abs takes the sign away from a number, and nothing else has one", () => {
    const p = page({}, {});
    assert.equal(p.evalExpr("abs(d)", { bindings: { d: -2.5 } }), 2.5);
    for (const d of ["wide", "", null, false]) assert.equal(p.evalExpr("abs(d)", { bindings: { d } }), null);
  });

  it("floor, sqrt and max of numbers, and null where the reference gives null", () => {
    const p = page({}, {}), f = (e, d) => p.evalExpr(e, { bindings: { d, e: 7 } });
    assert.deepEqual([f("floor(d)", 2.9), f("floor(d)", -2.1), f("sqrt(d)", 9), f("max(d, e)", 9), f("max(1, floor(d))", 0.5), f("max(1, floor(d))", 3.5), f("floor(2.5)"), f("sqrt(16)")], [2, -3, 3, 9, 1, 3, 2, 4]);
    assert.deepEqual([f("floor(d)", "x"), f("sqrt(d)", -1), f("max(d, d)", "x")], [null, null, null]);
    assert.equal(f("max(d, e)", "x"), 7);
  });

  it("complement_active_color rotates hue by 180° (exact form), leaves gray unchanged, and complements near-gray", () => {
    const pFill = page(
      { fill_on_top: true, fill_color: "#c86432", stroke_color: "#000000" },
      {}, WORKSPACE.actions, { has_selection: false, recent_colors: [] });
    pFill.dispatch("complement_active_color", {});
    assert.equal(pFill.state.fill_color, "#3296c8");
    assert.equal(pFill.state.stroke_color, "#000000");
    assert.deepEqual(pFill.activeDocumentCtx.recent_colors, ["#3296c8"]);

    const pStroke = page(
      { fill_on_top: false, fill_color: "#000000", stroke_color: "#ff0000" },
      {}, WORKSPACE.actions, { has_selection: false, recent_colors: [] });
    pStroke.dispatch("complement_active_color", {});
    assert.equal(pStroke.state.stroke_color, "#00ffff");
    assert.deepEqual(pStroke.activeDocumentCtx.recent_colors, ["#00ffff"]);

    const pGray = page(
      { fill_on_top: true, fill_color: "#808080", stroke_color: "#000000" },
      {}, WORKSPACE.actions, { has_selection: false, recent_colors: [] });
    pGray.dispatch("complement_active_color", {});
    assert.equal(pGray.state.fill_color, "#808080");
    assert.deepEqual(pGray.activeDocumentCtx.recent_colors, []);

    const pNearGray = page(
      { fill_on_top: true, fill_color: "#fffefe", stroke_color: "#000000" },
      {}, WORKSPACE.actions, { has_selection: false, recent_colors: [] });
    pNearGray.dispatch("complement_active_color", {});
    assert.equal(pNearGray.state.fill_color, "#feffff");
    assert.deepEqual(pNearGray.activeDocumentCtx.recent_colors, ["#feffff"]);
  });
});
