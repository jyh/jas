//! ⭐ ROW DU / NODE 5, PR 1 — THE ARM THE RULING NAMES.
//!
//! *"the web path keeps its behaviour through the existing Painter adapter
//! over CanvasRenderingContext2d, and the arm that proves it is the web
//! goldens + the live overlay unchanged (the trait change is safe exactly
//! when that arm is green)."*
//!
//! The web goldens are the DOCUMENT half and they run already. This file is
//! the OVERLAY half, and it is the half that had no arm at all: before this
//! node `draw_overlay` took a `CanvasRenderingContext2d`, so the only way to
//! see its output was to open a browser and look. Nothing in CI ever did.
//!
//! Now that the overlay draws into a `&mut dyn Painter`, a `RecordingPainter`
//! can read back the exact display list every workspace tool emits — no
//! browser, on both lanes. That is what these arms do.

use crate::painter::overlay_ctx::OverlayCtx;
use crate::painter::recording::{Command, RecordingPainter};
use crate::painter::{Brush, PathCommand, Transform};
use crate::tools::tool::CanvasTool;
use crate::tools::yaml_tool::YamlTool;
use crate::document::document::Document;
use crate::document::model::Model;
use crate::geometry::element::{CommonProps, Element, LayerElem, RectElem};

/// The embedded workspace bundle's tool spec, the same one the running app
/// builds from (`recorder::replay::build_gesture_tool`, inlined because that
/// helper is itself still `#[cfg(feature = "web")]`).
fn tool(id: &str) -> YamlTool {
    let ws = crate::interpreter::workspace::Workspace::load()
        .expect("embedded workspace must parse");
    let spec = ws.data().get("tools").and_then(|t| t.get(id))
        .unwrap_or_else(|| panic!("workspace declares no tool '{id}'"));
    YamlTool::from_workspace_tool(spec)
        .unwrap_or_else(|| panic!("tool spec '{id}' failed to parse"))
}

/// One layer holding one 100x80 rect at (20,30), SELECTED — the state most
/// overlays are about (handles, bounds, the reference-point cross).
fn model_with_a_selected_rect() -> Model {
    let rect = Element::Rect(RectElem {
        x: 20.0, y: 30.0, width: 100.0, height: 80.0,
        rx: 0.0, ry: 0.0, fill: None, stroke: None,
        fill_gradient: None, stroke_gradient: None,
        common: CommonProps { name: Some("R".to_string()), ..Default::default() },
    });
    let layer = Element::Layer(LayerElem {
        children: vec![std::rc::Rc::new(rect)],
        isolated_blending: false,
        knockout_group: false,
        common: CommonProps { name: Some("L".to_string()), ..Default::default() },
        color: None, prints: true,
    });
    Model::new(
        Document {
            layers: vec![layer],
            selected_layer: 0,
            selection: vec![crate::document::document::ElementSelection::all(vec![0, 0])],
            ..Document::default()
        },
        None,
    )
}

fn overlay_of(t: &dyn CanvasTool, m: &Model) -> Vec<Command> {
    let mut rec = RecordingPainter::new();
    {
        let mut ctx = OverlayCtx::new(&mut rec);
        t.draw_overlay(m, &mut ctx);
        ctx.finish();
    }
    rec.commands().to_vec()
}

/// ⭐ EVERY WORKSPACE OVERLAY, DRIVEN THROUGH THE REAL SEAM.
///
/// Twenty-two of the twenty-four tools that declare an overlay emit a real display
/// list from a hover and a drag. The list is pinned BY NAME: a tool that goes
/// dark fails here, which is the regression this node could otherwise
/// introduce invisibly (the old signature could only be watched by eye, in a
/// browser).
#[test]
fn every_workspace_overlay_draws_through_the_painter_seam() {
    // ⛔ THE FILTER READS THE PARSER, NOT THE JSON. `overlay:` is authored in
    // two shapes -- a single `{if, render}` object and a list of them -- and a
    // filter that knew only about the list saw 5 of 20. The spec parser
    // already normalises both, so ask IT what a tool declares.
    let ws = crate::interpreter::workspace::Workspace::load().unwrap();
    let ids: Vec<String> = ws.data().get("tools").unwrap().as_object().unwrap()
        .keys()
        .filter(|id| !tool(id).spec().overlay.is_empty())
        .cloned()
        .collect();
    assert_eq!(ids.len(), 24, "the workspace's overlay tools: {ids:?}");

    let mut drew: Vec<String> = Vec::new();
    let mut dark: Vec<String> = Vec::new();
    for id in &ids {
        let mut t = tool(id);
        let mut m = model_with_a_selected_rect();

        // Row 529: `artboard`'s outline preview only draws when
        // `update_while_dragging` is OFF (when ON, the artboard moves live on
        // the document and no outline overlay is needed). Before row 529,
        // `draw_overlay` omitted `active_document`, so `not null` falsely
        // opened the guard even with `update_while_dragging = true`. Turn it
        // off here so the outline preview legitimately exercises the seam.
        if id == "artboard" {
            let mut doc = m.document().clone();
            doc.artboard_options.update_while_dragging = false;
            m.with_txn(|mm| mm.set_document(doc));
        }

        // The Zoom tool's rectangle is a marquee's, and by default its drag zooms
        // as it goes and has none: ask for the marquee.
        crate::interpreter::preferences::load_overrides_json(
            if id == "zoom" { r#"{"viewport.scrubby_zoom": false}"# } else { "{}" });

        // BOTH gestures, because tools guard on different ones: a marquee
        // needs a DRAG, while `blob_brush` / `eyedropper` gate a cursor
        // ornament on `has_hovered`, which a non-dragging move is what sets.
        // Driving only the drag and calling the rest dark was my own first
        // reading of this list.
        t.on_move(&mut m, 45.0, 55.0, false, false, false);
        let hovered = overlay_of(&t, &m);
        t.on_press(&mut m, 10.0, 20.0, false, false);
        t.on_move(&mut m, 60.0, 90.0, false, false, true);
        let dragged = overlay_of(&t, &m);

        // ⛔ AND NEITHER PASS MAY LEAK A FRAME. ⚠️ FOR THESE TOOLS THIS IS A
        // TRIPWIRE, NOT A PROOF: no YAML overlay opens a frame at all, so it
        // asserts 0 == 0 and a mutant that gutted `finish()` survived it. The
        // arm below is the one that actually loads it -- `type_tool` and
        // `type_on_path_tool` are hand-written and DO translate/rotate/scale. `OverlayCtx::finish` closes
        // what a tool left open; without it a stray `translate` would transform
        // everything drawn AFTER the overlay -- in the app, the next frame's
        // document. Asserted per tool, not once, because only one tool needs
        // to be unbalanced for the app to be wrong.
        for cmds in [&hovered, &dragged] {
            let push = cmds.iter().filter(|c| matches!(c, Command::PushState { .. })).count();
            let pop = cmds.iter().filter(|c| matches!(c, Command::PopState)).count();
            assert_eq!(push, pop, "tool '{id}' leaked {} frame(s)", push as i64 - pop as i64);
        }

        if hovered.is_empty() && dragged.is_empty() { dark.push(id.clone()); }
        else { drew.push(id.clone()); }
    }
    crate::interpreter::preferences::load_overrides_json("{}");

    assert_eq!(
        drew,
        ["artboard", "blob_brush", "ellipse", "gradient", "interior_selection", "lasso",
         "line", "paintbrush", "partial_selection", "path_eraser", "pen", "pencil",
         "polygon", "rect", "rotate", "rounded_rect", "scale", "selection",
         "shear", "smooth", "star", "zoom"],
        "the overlays that reach the seam",
    );

    // ⛔ NAMED, NOT SHRUGGED AT — and this list is one shorter than my first
    // reading of it. `blob_brush` was dark here, and I wrote a comment blaming
    // its guard; a mutant that forced EVERY guard open survived, which proved
    // the guard was not the cause. It was this node's own regression: its YAML
    // passes an unevaluated expression as the stroke colour, canvas ignores an
    // unparseable style and draws in black, and the façade's first draft
    // treated it as "draw nothing" (see `an_unparseable_style_keeps_the_
    // previous_colour`). `eyedropper` alone stays dark, and legitimately -- but
    // NOT for the reason its guard advertises: a mutant that forces every guard
    // open leaves it dark all the same, because `draw_cursor_color_chip_overlay`
    // resolves `state.eyedropper_cache` ITSELF and returns on a null. The gate
    // is the renderer, not the `if:`. (Twice now in this file a plausible
    // reading blamed the guard; twice the mutant said otherwise.) An APP-level
    // cache no gesture sets is what it wants. Pinned so that if it ever starts
    // drawing, this arm says so rather than quietly widening.
    // `anchor_point` shows the handles of a path's anchor, and this document has
    // no path; `overlay_corpus_test` has one.
    assert_eq!(dark, ["anchor_point", "eyedropper"], "the overlays still dark");
}

/// ⭐ THE PICTURE ITSELF, not merely that something was drawn: the selection
/// marquee is the rectangle the drag described, in the colours the YAML names.
///
/// This is the overlay half of "the live overlay unchanged". Every number here
/// comes from the workspace spec and the two pointer positions below, so a
/// facade that dropped the dash, lost the alpha, or mislaid the rectangle
/// fails on the number rather than on a screenshot nobody runs.
#[test]
fn the_selection_marquee_is_the_rectangle_the_drag_described() {
    let mut t = tool("selection");
    let mut m = model_with_a_selected_rect();
    // Beside a corner of the box round a selection, a drag would turn it.
    let mut doc = m.document().clone();
    doc.selection.clear();
    m.edit_document(doc);
    t.on_press(&mut m, 10.0, 20.0, false, false);
    t.on_move(&mut m, 60.0, 90.0, false, false, true);
    let cmds = overlay_of(&t, &m);

    assert_eq!(cmds.len(), 2, "a translucent body and a dashed outline: {cmds:?}");

    let Command::FillRect { rect, brush, .. } = &cmds[0] else {
        panic!("the marquee body must be a fill: {cmds:?}")
    };
    assert_eq!((rect.x, rect.y, rect.w, rect.h), (10.0, 20.0, 50.0, 70.0),
               "press (10,20) -> move (60,90)");
    let Brush::Solid(body) = brush else { panic!("solid: {brush:?}") };
    // ⛔ THE BODY IS NEARLY TRANSPARENT (0.08) AND THE OUTLINE IS NOT. A facade
    // that read CSS alpha as 0..255 would make this an opaque blue slab over
    // the user's document -- a plausible picture, and the wrong one.
    assert!((body.to_rgba().3 - 0.08).abs() < 1e-9, "body alpha: {:?}", body.to_rgba());

    let Command::StrokeRect { rect, brush, stroke, .. } = &cmds[1] else {
        panic!("the marquee outline must be a stroke: {cmds:?}")
    };
    assert_eq!((rect.x, rect.y, rect.w, rect.h), (10.0, 20.0, 50.0, 70.0),
               "outline and body describe the SAME rectangle");
    let Brush::Solid(edge) = brush else { panic!("solid: {brush:?}") };
    assert!((edge.to_rgba().3 - 1.0).abs() < 1e-9, "the outline is opaque");
    assert_eq!(edge.to_rgba().0, body.to_rgba().0, "same hue as the body");
    assert_eq!(stroke.dash, vec![4.0, 4.0], "the marquee is DASHED");
    assert_eq!(stroke.width, 1.0);
}


/// ⭐ THE FRAME-BALANCE LAW, WHERE IT IS LOAD-BEARING.
///
/// `TypeTool` opens its overlay with `translate` + `scale`. Before this node it
/// carried its own `CtxSaveGuard` for exactly the reason its comment gives --
/// two early returns between the save and the restore; now
/// `OverlayCtx::finish()` closes what it opens, for every overlay at once. If
/// it ever stops doing so, a stray transform survives the overlay and poisons
/// the NEXT thing painted -- in the app, the document.
///
/// ⛔ THE `push > 0` LINE IS A POSITIVE CONTROL, NOT DECORATION. It is what
/// told me `TypeOnPathTool` opens no frame from a bare model (it wants a
/// TextPath edit session, which no gesture on a rect can produce) -- so it is
/// named here rather than sitting in the list proving nothing.
#[test]
fn the_hand_written_overlay_leaves_no_frame_open() {
    let m = model_with_a_selected_rect();
    let t = crate::tools::type_tool::TypeTool::new();
    let cmds = overlay_of(&t, &m);
    let push = cmds.iter().filter(|c| matches!(c, Command::PushState { .. })).count();
    let pop = cmds.iter().filter(|c| matches!(c, Command::PopState)).count();
    assert_eq!(push, 2, "translate + scale each open one: {cmds:?}");
    assert_eq!(pop, push, "and finish() closes both");
}

// Rows 537 and 538 (TYPE_TOOL.md, What a click opens): what the type tools draw
// over a text, and which letter a press reaches, whatever view and transforms
// the text is under.

/// How wide each letter of the one text in `svg` is, in the font this platform
/// draws it in.
fn letters(svg: &str) -> Vec<f64> {
    use crate::algorithms::text_runs::{tspan_face, RunFace};
    let wide = |f: &RunFace, s: &str| { let m = crate::text_measure::face_measurer(f); s.chars().map(|c| m(&c.to_string())).collect::<Vec<_>>() };
    match crate::geometry::svg::svg_to_document(svg).get_element(&vec![0, 0]).unwrap() {
        Element::Text(t) => t.tspans.iter().flat_map(|r| wide(&tspan_face(t, r), &r.content)).collect(),
        Element::TextPath(t) => t.tspans.iter().flat_map(|r| wide(&RunFace { family: &t.font_family, size: t.font_size,
            weight: r.font_weight.as_deref().unwrap_or(&t.font_weight), style: &t.font_style }, &r.content)).collect(),
        e => panic!("no text: {e:?}"),
    }
}

/// Just inside the right end of that text, from its own left end.
fn right_end(svg: &str) -> f64 { letters(svg).iter().sum::<f64>() - 0.5 }

/// Where on the canvas the selection's boxes are (their centres) and the caret
/// (its two ends), and how wide its line is there.
fn marks(t: &dyn CanvasTool, m: &Model) -> (Vec<(f64, f64)>, Vec<(f64, f64)>, f64) {
    let (mut frames, mut boxes, mut caret, mut width) = (vec![Transform::IDENTITY], vec![], vec![], 0.0);
    for c in overlay_of(t, m) {
        let at = *frames.last().unwrap();
        match c {
            Command::PushState { transform } => frames.push(at.multiply(&transform)),
            Command::PopState => { frames.pop(); }
            Command::FillRect { rect, .. } => boxes.push(at.apply_point(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)),
            Command::StrokePath { path, stroke, .. } if path.len() == 2 => {
                caret = path.iter().map(|p| match p {
                    PathCommand::MoveTo { x, y } | PathCommand::LineTo { x, y } => at.apply_point(*x, *y), _ => unreachable!() }).collect();
                width = stroke.width * at.a.hypot(at.b);
            }
            _ => {}
        }
    }
    (boxes, caret, width)
}

#[test]
fn the_type_tools_draw_on_the_letters_and_press_the_letter_under_the_pointer() {
    let turned = " transform=\"rotate(90 100 200)\"";
    let svg = |tool: &str, own: &str, layer: &str| {
        let text = if tool == "type" { format!("<text font-size=\"40\" x=\"100\" y=\"200\"{own}>letters</text>") }
            else { format!("<text font-size=\"40\"{own}><textPath path=\"M100,200 L300,200\">letters</textPath></text>") };
        format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 400 400\"><g{layer}>{text}</g></svg>")
    };
    // The same turn as the SVG's, in points: a quarter about (75, 150).
    let quarter = |(x, y): (f64, f64)| (75.0 - (y - 150.0), 150.0 + (x - 75.0));
    let double = |(x, y): (f64, f64)| (2.0 * x, 2.0 * y);
    let here = |p: (f64, f64)| p;
    let near = |a: &[(f64, f64)], b: &[(f64, f64)]| a.len() == b.len() && a.iter().zip(b).all(|(p, q)| (p.0 - q.0).hypot(p.1 - q.1) < 1e-6);
    for tool in ["type", "type_on_path"] {
        let right = 75.0 + right_end(&svg(tool, "", ""));
        // One press on the text at `local` in its own space, seen through the view.
        let open = |doc: &str, place: &dyn Fn((f64, f64)) -> (f64, f64), (zoom, ox, oy): (f64, f64, f64), local: (f64, f64)| {
            let mut m = Model::new(crate::geometry::svg::svg_to_document(doc), None);
            (m.zoom_level, m.view_offset_x, m.view_offset_y) = (zoom, ox, oy);
            let mut t: Box<dyn CanvasTool> = if tool == "type" { Box::new(crate::tools::type_tool::TypeTool::new()) }
                else { Box::new(crate::tools::type_on_path_tool::TypeOnPathTool::new()) };
            let press = |t: &mut Box<dyn CanvasTool>, m: &mut Model, p: (f64, f64)| {
                let (x, y) = place(p);
                t.on_press(m, x * zoom + ox, y * zoom + oy, false, false);
                t.on_release(m, x * zoom + ox, y * zoom + oy, false, false);
                t.edit_session_mut().map(|s| s.insertion)
            };
            let first = press(&mut t, &mut m, local);
            // Again, on the text already open, at each end.
            let y = if tool == "type" { 140.0 } else { 150.0 };
            let ends = (press(&mut t, &mut m, (75.5, y)), press(&mut t, &mut m, (right, y)));
            t.edit_session_mut().expect("still open").select_all();
            (first, ends, marks(t.as_ref(), &m))
        };
        let y = if tool == "type" { 140.0 } else { 150.0 };
        let (first, ends, (boxes, caret, width)) = open(&svg(tool, "", ""), &here, (1.0, 0.0, 0.0), (right, y));
        assert_eq!((first, ends), (Some(7), (Some(0), Some(7))), "{tool}: the last letter's end, then both ends");
        assert!((width - 1.5).abs() < 1e-9 && caret.len() == 2);
        if tool == "type_on_path" {
            assert_eq!(boxes.len(), 7, "a box a letter");
            let wide = letters(&svg(tool, "", ""));
            assert!(boxes.windows(2).zip(wide.windows(2)).all(|(b, w)| (b[1].1 - b[0].1).abs() < 1e-6 && (b[1].0 - b[0].0 - (w[0] + w[1]) / 2.0).abs() < 1e-6),
                    "each box on its own letter, one advance from the last: {boxes:?}");
            assert!((caret[0].0 - boxes[6].0 - wide[6] / 2.0).abs() < 1e-6, "the caret after the last letter: {caret:?}");
            // A run in a larger face: its letters are as wide as they are drawn.
            let mixed = svg(tool, "", "").replace(">letters<", "><tspan font-size=\"60\">let</tspan><tspan>ters</tspan><");
            let (_, _, (mixed, ..)) = open(&mixed, &here, (1.0, 0.0, 0.0), (76.0, y));
            let want: Vec<f64> = wide.iter().enumerate().map(|(i, w)| if i < 3 { 1.5 * w } else { *w }).collect();
            assert!(mixed.len() == 7 && mixed.windows(2).zip(want.windows(2)).all(|(b, w)| (b[1].0 - b[0].0 - (w[0] + w[1]) / 2.0).abs() < 1e-6),
                    "half as large again, half as wide again: {mixed:?}");
        }
        let mut cases = vec![("plain", svg(tool, "", ""), &here as &dyn Fn((f64, f64)) -> (f64, f64)), ("turned", svg(tool, turned, ""), &quarter),
                             ("in a turned layer", svg(tool, "", turned), &quarter), ("twice as big", svg(tool, " transform=\"scale(2)\"", ""), &double)];
        let wide = |(x, y): (f64, f64)| (3.0 * x, y);
        cases.push(("three times as wide", svg(tool, " transform=\"scale(3,1)\"", ""), &wide));
        let down = svg(tool, "", "").replace("L300,200", "L100,400");
        let wide_down = |p: (f64, f64)| wide(quarter(p));
        if tool == "type_on_path" {
            cases.push(("on a path that runs down", down.clone(), &quarter));
            cases.push(("on one three times as wide", down.replace("<g>", "<g transform=\"scale(3,1)\">"), &wide_down));
        }
        for (what, doc, place) in cases {
            for view in [(1.0, 0.0, 0.0), (2.0, 100.0, 50.0)] {
                let got = open(&doc, place, view, (right, y));
                let on = |ps: &[(f64, f64)]| ps.iter().map(|p| { let (x, y) = place(*p);
                    (x * view.0 + view.1, y * view.0 + view.2) }).collect::<Vec<_>>();
                assert_eq!((got.0, got.1), (first, ends), "{tool} {what} {view:?}: the letters pressed");
                assert!(near(&got.2.0, &on(&boxes)), "{tool} {what} {view:?}: boxes {:?} want {:?}", got.2.0, on(&boxes));
                assert!(near(&got.2.1, &on(&caret)), "{tool} {what} {view:?}: caret {:?} want {:?}", got.2.1, on(&caret));
                assert!((got.2.2 - 1.5).abs() < 1e-9, "{tool} {what} {view:?}: the caret is as wide on screen: {}", got.2.2);
            }
        }
    }
}

/// A path dragged with Type on a Path lands under the pointer, and its start
/// handle is pressed and dragged where it is drawn, at any view.
#[test]
fn type_on_a_path_works_under_the_pointer_at_any_view() {
    for (zoom, ox, oy) in [(1.0, 0.0, 0.0), (2.0, 100.0, 50.0)] {
        let (mut m, mut t) = (Model::default(), crate::tools::type_on_path_tool::TypeOnPathTool::new());
        (m.zoom_level, m.view_offset_x, m.view_offset_y) = (zoom, ox, oy);
        let at = |x: f64, y: f64| (x * zoom + ox, y * zoom + oy);
        let drag = |t: &mut crate::tools::type_on_path_tool::TypeOnPathTool, m: &mut Model, a: (f64, f64), b: (f64, f64)| {
            t.on_press(m, a.0, a.1, false, false);
            t.on_move(m, b.0, b.1, false, false, true);
            t.on_release(m, b.0, b.1, false, false);
        };
        let path = |m: &Model| match m.document().get_element(&vec![0, 0]) { Some(Element::TextPath(p)) => p.clone(), o => panic!("{o:?}") };
        drag(&mut t, &mut m, at(50.0, 60.0), at(150.0, 60.0));
        assert!(matches!(path(&m).d[..], [PathCommand::MoveTo { x, y }, PathCommand::CurveTo { x: x2, y: y2, .. }]
            if (x, y, x2, y2) == (50.0, 60.0, 150.0, 60.0)), "at {zoom}: {:?}", path(&m).d);
        t.on_key_event(&mut m, "Escape", crate::tools::tool::KeyMods::default());
        drag(&mut t, &mut m, at(50.0, 60.0), at(150.0, 60.0));
        assert!((path(&m).start_offset - 1.0).abs() < 1e-6, "at {zoom}: the handle went to the end: {}", path(&m).start_offset);
    }
}

/// What a moved or turned text keeps of its own: a press inside it while typing
/// stays in the session, its start handle is where it is drawn, and a turned
/// path becomes text at the point pressed.
#[test]
fn a_turned_text_is_one_session_with_its_handle_in_place() {
    use crate::tools::tool::KeyMods;
    let doc = |body: &str| format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 400 400\"><g>{body}</g></svg>");
    let on_path = |own: &str| doc(&format!("<text font-size=\"40\"{own}><textPath path=\"M100,200 L300,200\">letters</textPath></text>"));
    let (turned, down) = (" transform=\"rotate(90 100 200)\"", " transform=\"translate(0,100)\"");
    let model = |svg: String| Model::new(crate::geometry::svg::svg_to_document(&svg), None);
    let click = |t: &mut dyn CanvasTool, m: &mut Model, p: (f64, f64)| {
        t.on_press(m, p.0, p.1, false, false);
        t.on_release(m, p.0, p.1, false, false);
    };
    // Type at one end, press at the other, type there: one session, one step.
    let plain = doc(&format!("<text font-size=\"40\" x=\"100\" y=\"200\"{turned}>letters</text>"));
    for (svg, x, mut t) in [(plain, 85.0, Box::new(crate::tools::type_tool::TypeTool::new()) as Box<dyn CanvasTool>),
                            (on_path(turned), 75.0, Box::new(crate::tools::type_on_path_tool::TypeOnPathTool::new()))] {
        let far = 150.0 + right_end(&svg) - 1.0;
        let mut m = model(svg);
        let before = m.document().get_element(&vec![0, 0]).unwrap().clone();
        click(t.as_mut(), &mut m, (x, 150.5));
        t.on_key_event(&mut m, "X", KeyMods::default());
        click(t.as_mut(), &mut m, (x, far));
        t.on_key_event(&mut m, "Y", KeyMods::default());
        t.on_key_event(&mut m, "Escape", KeyMods::default());
        assert_eq!(m.journal_head(), 1, "one session, one step");
        m.undo();
        assert_eq!(m.document().get_element(&vec![0, 0]), Some(&before));
    }
    // The handle: drawn, pressed and dragged where the path is.
    let handle = |t: &dyn CanvasTool, m: &Model| overlay_of(t, m).into_iter().find_map(|c| match c {
        Command::StrokePath { path, .. } if path.len() == 5 => match path[0] { PathCommand::MoveTo { x, y } => Some((x, y)), _ => None },
        _ => None,
    }).expect("the start handle");
    let selected = |svg: String| {
        let mut m = model(svg);
        crate::document::controller::Controller::select_element(&mut m, &vec![0, 0]);
        (m, crate::tools::type_on_path_tool::TypeOnPathTool::new())
    };
    let offset = |m: &Model| match m.document().get_element(&vec![0, 0]) { Some(Element::TextPath(p)) => p.start_offset, o => panic!("{o:?}") };
    let (m0, t0) = selected(on_path(""));
    let (mut m, mut t) = selected(on_path(down));
    let (a, b) = (handle(&t0, &m0), handle(&t, &m));
    // The curve is shown first, where its letters are.
    assert!(matches!(overlay_of(&t, &m).iter().find_map(|c| match c { Command::StrokePath { path, .. } => Some(path.clone()), _ => None }).as_deref(),
                     Some([PathCommand::MoveTo { x: 75.0, y: 225.0 }, PathCommand::LineTo { x: 225.0, y: 225.0 }])), "{:?}", overlay_of(&t, &m));
    assert!((b.0 - a.0).abs() < 1e-9 && (b.1 - a.1 - 75.0).abs() < 1e-9, "the handle moved with its path: {a:?} {b:?}");
    for (svg, from, to) in [(None, (75.0, 225.0), (225.0, 225.0)), (Some(on_path(turned)), (75.0, 150.0), (75.0, 300.0))] {
        if let Some(svg) = svg { (m, t) = selected(svg); }
        t.on_press(&mut m, from.0, from.1, false, false);
        t.on_move(&mut m, to.0, to.1, false, false, true);
        t.on_release(&mut m, to.0, to.1, false, false);
        assert!((offset(&m) - 1.0).abs() < 1e-6, "dragged to the end: {}", offset(&m));
    }
    // A turned path, pressed at its middle.
    let mut m = model(doc(&format!("<path d=\"M100,200 L300,200\" fill=\"none\" stroke=\"rgb(0,0,0)\"{turned}/>")));
    click(&mut t, &mut m, (75.0, 225.0));
    assert!((offset(&m) - 0.5).abs() < 1e-6, "the text starts where it was pressed: {}", offset(&m));
}

/// An artboard that moves with the pointer has no outline beside it, and one that
/// waits for the release has it where it will go (ARTBOARD_TOOL.md "Update while
/// dragging"). The guard reads the open document: an overlay that was not told of one
/// drew the outline whatever the preference said.
#[test]
fn a_dragged_artboard_has_an_outline_only_when_it_does_not_move_live() {
    for live in [true, false] {
        let mut m = model_with_a_selected_rect();
        let mut doc = m.document().clone();
        let mut a = crate::document::artboard::Artboard::default_with_id("A".into());
        (a.x, a.y, a.width, a.height) = (0.0, 0.0, 200.0, 200.0);
        doc.artboards = vec![a];
        doc.artboard_options.update_while_dragging = live;
        m.with_txn(|mm| mm.set_document(doc));
        let mut t = tool("artboard");
        t.activate(&mut m);
        t.set_document_facts(&serde_json::json!({"artboards_panel_selection_ids": ["A"]}));
        t.on_press(&mut m, 100.0, 100.0, false, false);
        t.on_move(&mut m, 160.0, 140.0, false, false, true);
        let outlines: Vec<_> = overlay_of(&t, &m).iter().filter_map(|c| match c {
            Command::StrokeRect { rect, .. } if rect.w == 200.0 && rect.h == 200.0 => Some((rect.x, rect.y)),
            _ => None,
        }).collect();
        assert_eq!(outlines, if live { vec![] } else { vec![(60.0, 40.0)] }, "moving live: {live}");
        assert_eq!(m.document().artboards[0].x, if live { 60.0 } else { 0.0 }, "control: the artboard itself, {live}");
    }
}

/// Alt acts on a side that is being dragged as soon as the key goes down, and
/// lets go of it as soon as it goes up: the pointer has not moved. Swift:
/// `altResizesAnArtboardByItsMiddleAtTheKey`.
#[test]
fn alt_resizes_an_artboard_by_its_middle_at_the_key() {
    let mut m = model_with_a_selected_rect();
    let mut doc = m.document().clone();
    let mut a = crate::document::artboard::Artboard::default_with_id("A".into());
    (a.x, a.y, a.width, a.height) = (100.0, 100.0, 200.0, 200.0);
    doc.artboards = vec![a];
    doc.artboard_options.update_while_dragging = true;
    m.with_txn(|mm| mm.set_document(doc));
    (m.zoom_level, m.view_offset_x, m.view_offset_y) = (2.0, -50.0, 30.0);
    let mut t = tool("artboard");
    t.activate(&mut m);
    t.set_document_facts(&serde_json::json!({"artboards_panel_selection_ids": ["A"]}));
    // The middle of the right side, 300, 200 on the page, pulled to 320.
    t.on_press(&mut m, 550.0, 430.0, false, false);
    t.on_move(&mut m, 590.0, 430.0, false, false, true);
    let side = |m: &Model| (m.document().artboards[0].x, m.document().artboards[0].width);
    assert_eq!(side(&m), (100.0, 220.0));
    let (x, y, dragging) = t.move_to_repeat(false, true, None).expect("the tool follows the keys");
    t.on_move(&mut m, x, y, false, true, dragging);
    assert_eq!(side(&m), (80.0, 240.0), "the middle stays");
    let (x, y, dragging) = t.move_to_repeat(false, false, None).unwrap();
    t.on_move(&mut m, x, y, false, false, dragging);
    assert_eq!(side(&m), (100.0, 220.0), "the left side stays");
    t.on_release(&mut m, 590.0, 430.0, false, false);
    assert_eq!(side(&m), (100.0, 220.0));
}
