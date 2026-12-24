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

const FUNCTIONS = ["_isBound", "_toCmpStr", "_splitTopLevel", "resolve", "evalExpr",
  "evalCondition", "setState", "runEffects", "runEffect", "dispatch"];

function page(state, panelState, actions = {}) {
  const body = [
    "var colorFunctions = {}, activeDocumentCtx = {}, workspaceCtx = {};",
    "var dialogState = null;",
    "var console = { log() {}, warn() {} };",
    "function updateBindings() {}",
    "function syncPanelColorState() {}",
    cutVar("_NAMESPACES"),
    cutVar("STATE_TO_PANEL_FIELD"),
    ...FUNCTIONS.map(cutFunction),
    "return { runEffects, dispatch };",
  ].join("\n");
  const make = new Function("state", "panelState", "actions", body);
  return { state, panelState, ...make(state, panelState, actions) };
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
