//! `test_fixtures/tool_overlays/overlays.json`: what a tool draws over the
//! drawing after some events, said as places with ink and places without.
//! Swift reads the same file (`toolOverlayCorpus`), there off a bitmap; here a
//! `RecordingPainter` says what was drawn, and a dashed line counts as whole.

use crate::document::document::ElementSelection;
use crate::document::model::Model;
use crate::geometry::svg::svg_to_document;
use crate::painter::overlay_ctx::OverlayCtx;
use crate::painter::recording::{Command, RecordingPainter};
use crate::painter::{EllipseArc, PathCommand};
use crate::tools::tool::{CanvasTool, KeyMods};
use crate::tools::yaml_tool::YamlTool;
use serde_json::Value;

type P = (f64, f64);

fn fixture(p: &str) -> String {
    std::fs::read_to_string(format!("{}/../test_fixtures/{p}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

fn to_segment((x, y): P, a: P, b: P) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len = dx * dx + dy * dy;
    let t = if len == 0.0 { 0.0 } else { (((x - a.0) * dx + (y - a.1) * dy) / len).clamp(0.0, 1.0) };
    (x - a.0 - t * dx).hypot(y - a.1 - t * dy)
}

/// The path as runs of short lines.
fn runs(path: &[PathCommand]) -> Vec<Vec<P>> {
    let mut out: Vec<Vec<P>> = Vec::new();
    for c in path {
        match *c {
            PathCommand::MoveTo { x, y } => out.push(vec![(x, y)]),
            PathCommand::LineTo { x, y } => out.last_mut().unwrap().push((x, y)),
            PathCommand::CurveTo { x1, y1, x2, y2, x, y } => {
                let run = out.last_mut().unwrap();
                let a = *run.last().unwrap();
                run.extend((1..=40).map(|i| {
                    let t = i as f64 / 40.0;
                    let m = 1.0 - t;
                    let at = |a: f64, b: f64, c: f64, d: f64| m * m * m * a + 3.0 * m * m * t * b + 3.0 * m * t * t * c + t * t * t * d;
                    (at(a.0, x1, x2, x), at(a.1, y1, y2, y))
                }));
            }
            PathCommand::ClosePath => {
                let run = out.last_mut().unwrap();
                let first = run[0];
                run.push(first);
            }
            _ => panic!("an overlay path has a command this reader does not know: {c:?}"),
        }
    }
    out
}

fn inside(p: P, runs: &[Vec<P>]) -> bool {
    let mut odd = false;
    for run in runs {
        for i in 0..run.len() {
            let (a, b) = (run[i], run[(i + 1) % run.len()]);
            if (a.1 > p.1) != (b.1 > p.1) && p.0 < a.0 + (p.1 - a.1) / (b.1 - a.1) * (b.0 - a.0) {
                odd = !odd;
            }
        }
    }
    odd
}

fn arc_run(a: &EllipseArc) -> Vec<P> {
    (0..=72).map(|i| {
        let t = a.start + (a.end - a.start) * i as f64 / 72.0;
        let (x, y) = (a.rx * t.cos(), a.ry * t.sin());
        let (s, c) = a.rotation.sin_cos();
        (a.cx + x * c - y * s, a.cy + x * s + y * c)
    }).collect()
}

/// How far the nearest ink of this command is from `p`.
fn away(cmd: &Command, p: P) -> f64 {
    let line = |runs: &[Vec<P>], width: f64| {
        let d = runs.iter().flat_map(|r| r.windows(2)).map(|w| to_segment(p, w[0], w[1])).fold(f64::INFINITY, f64::min);
        (d - width / 2.0).max(0.0)
    };
    let area = |runs: &[Vec<P>]| if inside(p, runs) { 0.0 } else { line(runs, 0.0) };
    let corners = |r: &crate::painter::Rect| {
        let (x, y, w, h) = (r.x, r.y, r.w, r.h);
        vec![vec![(x, y), (x + w, y), (x + w, y + h), (x, y + h), (x, y)]]
    };
    match cmd {
        Command::FillPath { path, .. } => area(&runs(path)),
        Command::StrokePath { path, stroke, .. } => line(&runs(path), stroke.width),
        Command::FillRect { rect, .. } => area(&corners(rect)),
        Command::StrokeRect { rect, stroke, .. } => line(&corners(rect), stroke.width),
        Command::FillEllipseArc { arc, .. } => area(&[arc_run(arc)]),
        Command::StrokeEllipseArc { arc, stroke, .. } => line(&[arc_run(arc)], stroke.width),
        _ => f64::INFINITY,
    }
}

#[test]
fn tool_overlay_corpus() {
    let ws = crate::interpreter::workspace::Workspace::load().unwrap();
    let corpus: Value = serde_json::from_str(&fixture("tool_overlays/overlays.json")).unwrap();
    let cases = corpus["cases"].as_array().unwrap();
    assert!(cases.len() >= 14);
    for case in cases {
        let name = case["name"].as_str().unwrap();
        let mut doc = svg_to_document(&fixture(&format!("svg/{}", case["setup_svg"].as_str().unwrap())));
        doc.selection = case.get("selection").and_then(Value::as_array).into_iter().flatten().map(|p| {
            ElementSelection::all(p.as_array().unwrap().iter().map(|i| i.as_u64().unwrap() as usize).collect())
        }).collect();
        let mut model = Model::new(doc, None);
        let view = |k: &str| case["view"][k].as_f64().unwrap();
        (model.zoom_level, model.view_offset_x, model.view_offset_y) =
            (view("zoom_level"), view("view_offset_x"), view("view_offset_y"));
        let mut tool = YamlTool::from_workspace_tool(&ws.data()["tools"][case["tool"].as_str().unwrap()]).unwrap();
        tool.activate(&mut model);
        for e in case["events"].as_array().unwrap() {
            let flag = |k: &str| e.get(k).and_then(Value::as_bool).unwrap_or(false);
            if e["kind"] == "modifier" {
                let (key, down) = (e["key"].as_str().unwrap(), e["down"].as_bool().unwrap());
                if down {
                    tool.on_key_event(&mut model, key, KeyMods { alt: key == "Alt", shift: key == "Shift", ..Default::default() });
                } else {
                    tool.on_key_up(&mut model, key);
                }
                continue;
            }
            let (x, y) = (e["x"].as_f64().unwrap(), e["y"].as_f64().unwrap());
            match e["kind"].as_str().unwrap() {
                "press" => tool.on_press(&mut model, x, y, flag("shift"), flag("alt")),
                "move" => tool.on_move(&mut model, x, y, flag("shift"), flag("alt"), flag("dragging")),
                "release" => tool.on_release(&mut model, x, y, flag("shift"), flag("alt")),
                other => panic!("{name}: {other}"),
            }
        }
        let mut rec = RecordingPainter::new();
        {
            let mut ctx = OverlayCtx::new(&mut rec);
            tool.draw_overlay(&model, &mut ctx);
            ctx.finish();
        }
        let nearest = |p: P| rec.commands().iter().map(|c| away(c, p)).fold(f64::INFINITY, f64::min);
        for (key, wanted) in [("ink", true), ("clear", false)] {
            for at in case[key].as_array().unwrap() {
                let n = |i: usize| at[i].as_f64().unwrap();
                let d = nearest((n(0), n(1)));
                assert_eq!(d <= n(2), wanted, "{name}: {key} at {at}, but the nearest is {d} away");
            }
        }
        // Another tool, so that no buffer of this case is left to the next.
        tool.deactivate(&mut model);
    }
}
