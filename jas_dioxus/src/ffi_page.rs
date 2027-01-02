//! The Print dialog's picture of a sheet (ARTBOARDS_PRINT.md, The picture of the
//! page), for a shell that draws the plan. The web's is `renderer::page_picture`.

use serde_json::{json, Value};

use crate::ffi::JasEngine;
use crate::geometry::print_pages::{as_printed, pages, sheets, Page, Sheet};
use crate::interpreter::print_job::{sheet_shown, with_dialog_fields};

/// The last picture, and of what: a dialog's plan is read far more often than its
/// job changes.
pub(crate) struct LastPicture { of: String, uri: Option<String> }

/// Give each `page_preview` of an open dialog's plan its `display`: `picture`, a
/// BMP as the Color Picker's, drawn twice as fine as it is shown (none where the
/// drawing cannot be painted); `page.w` and `page.h`, its size in the widget's
/// place; `page.shown` of `page.count`, which sheet it is. The buttons `‹` and `›`
/// are the shell's, and commit the number of the sheet to show.
pub(crate) fn add_page_pictures(engine: &JasEngine, plan: &mut Value, spec: &Value, ctx: &Value) {
    for leaf in plan["leaves"].as_array_mut().into_iter().flatten() {
        if leaf["type"] != "page_preview" { continue; }
        let Some(node) = node_of(spec, &leaf["id"]) else { continue };
        for (key, value) in page_display(engine, node, ctx).into_iter().flatten() {
            leaf["display"][key] = Value::String(value);
        }
    }
}

fn node_of<'a>(node: &'a Value, id: &Value) -> Option<&'a Value> {
    match node {
        Value::Object(map) if map.get("id") == Some(id) => Some(node),
        Value::Object(map) => map.values().find_map(|v| node_of(v, id)),
        Value::Array(all) => all.iter().find_map(|v| node_of(v, id)),
        _ => None,
    }
}

fn page_display(engine: &JasEngine, node: &Value, ctx: &Value) -> Option<Vec<(&'static str, String)>> {
    use crate::interpreter::{expr::eval, expr_types::Value as Ev};
    let ws = crate::interpreter::workspace::Workspace::load()?;
    let action = ws.actions().get(node["job"].as_str()?)?;
    let fields = ctx["dialog"].as_object()?.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    let doc = engine.with_document(|d| with_dialog_fields(d, action, &fields));
    let asked = match eval(node["bind"]["value"].as_str().unwrap_or(""), ctx) { Ev::Number(n) => n, _ => 1.0 };
    let (pages, place) = (pages(&doc), |key: &str, plain| node["style"][key].as_f64().unwrap_or(plain));
    let sheets = sheets(&doc, &pages);
    let shown = sheet_shown(asked, sheets.len());
    let sheet = sheets.get(shown - 1)?;
    let k = (place("width", 200.0) / sheet.w).min(place("height", 260.0) / sheet.h);
    let (w, h) = ((sheet.w * k).max(1.0), (sheet.h * k).max(1.0));
    let brushes = engine.with_store_mut(|s| s.get_data_path("brush_libraries"));
    let of = {
        use std::hash::{Hash, Hasher};
        let mut told = std::collections::hash_map::DefaultHasher::new();
        brushes.to_string().hash(&mut told);
        format!("{:?} {} {} {shown} {:?}", engine.open_documents().front, engine.with_model(|m| m.generation()), told.finish(), doc.print_preferences)
    };
    let uri = {
        let mut last = engine.page_picture.borrow_mut();
        if last.as_ref().is_none_or(|l| l.of != of) {
            let _brushes = crate::algorithms::brush_json::register_brush_libraries(brushes);
            *last = Some(LastPicture { of, uri: picture(&as_printed(&doc), &pages[sheet.page], sheet, (w * 2.0).round(), (h * 2.0).round()) });
        }
        last.as_ref().and_then(|l| l.uri.clone())
    };
    let mut out = vec![("page.w", w), ("page.h", h), ("page.shown", shown as f64), ("page.count", sheets.len() as f64)]
        .into_iter().map(|(k, n)| (k, json!((n * 100.0).round() / 100.0).as_f64().unwrap_or(0.0).to_string())).collect::<Vec<_>>();
    out.extend(uri.map(|u| ("picture", u)));
    Some(out)
}

/// The sheet as a BMP of `w` by `h` pixels, painted by the painter of the canvas.
#[cfg(all(feature = "d2d", windows))]
fn picture(printed: &crate::document::document::Document, page: &Page, sheet: &Sheet, w: f64, h: f64) -> Option<String> {
    let (wide, high) = (w as usize, h as usize);
    let px = crate::ffi_paint::paint_picture(printed, w as u32, h as u32, |p| crate::document::page_paint::emit_sheet(p, printed, page, sheet, w, h))?;
    Some(crate::color_bar_picture::bmp_data_uri(wide, high, |u, v| {
        let at = 4 * ((v * h).round() as usize * wide + (u * w).round() as usize);
        (px[at + 2], px[at + 1], px[at])
    }))
}

/// Only Windows paints outside a browser; elsewhere the plan says all but the picture.
#[cfg(not(all(feature = "d2d", windows)))]
fn picture(_: &crate::document::document::Document, _: &Page, _: &Sheet, _: f64, _: f64) -> Option<String> { None }

#[cfg(test)]
mod tests {
    use crate::document::artboard::{Artboard, ArtboardFill};
    use crate::ffi::*;
    use crate::painter::recording::{Command, RecordingPainter};
    use serde_json::{json, Value};

    fn take(b: JasBytes) -> Value {
        if b.ptr.is_null() { return Value::Null; }
        let s = unsafe { std::slice::from_raw_parts(b.ptr, b.len) }.to_vec();
        unsafe { jas_free(b) };
        serde_json::from_slice(&s).unwrap()
    }

    /// An engine with three artboards, the second blue and half as high as the others, and the Print dialog open.
    fn printing() -> *mut JasEngine {
        let e = jas_engine_new();
        let engine = unsafe { e.as_ref() }.unwrap();
        engine.with_model_mut(|m| {
            let mut d = m.document().clone();
            d.artboards = (0..3).map(|i| Artboard {
                x: 700.0 * f64::from(i), height: if i == 1 { 396.0 } else { 792.0 },
                fill: if i == 1 { ArtboardFill::Color("#0000ff".into()) } else { ArtboardFill::Transparent },
                ..Artboard::default_with_id(format!("a{i}"))
            }).collect();
            m.set_document_for_test(d);
        });
        let s = json!({"action": "open_print_dialog"}).to_string();
        take(unsafe { jas_dispatch_action(e, s.as_ptr(), s.len()) });
        e
    }

    fn leaf(e: *mut JasEngine) -> Value {
        let plan = take(unsafe { jas_dialog_plan(e, 620, 0) });
        plan["plan"]["leaves"].as_array().unwrap().iter().find(|l| l["type"] == "page_preview").expect("the picture of the page").clone()
    }

    fn send(e: *mut JasEngine, ev: Value) -> Value {
        let s = ev.to_string();
        take(unsafe { jas_dialog_event(e, s.as_ptr(), s.len()) })
    }

    #[test]
    fn the_print_dialog_goes_from_sheet_to_sheet() {
        let _counters = crate::ffi_instr::test_lock::lock();
        let e = printing();
        let said = || {
            let d = leaf(e)["display"].clone();
            ["page.shown", "page.count", "page.w", "page.h"].map(|k| d[k].as_str().unwrap_or("-").to_string())
        };
        assert_eq!(said(), ["1", "3", "200", "258.82"]);
        send(e, json!({"widget": "pr_page_preview", "event": "commit", "value": "2"}));
        assert_eq!(said(), ["2", "3", "200", "129.41"], "the sheet the button asked for, in its own shape");
        send(e, json!({"widget": "pr_page_preview", "event": "commit", "value": "9"}));
        assert_eq!(said()[0], "3", "no sheet after the last");
        assert_eq!(leaf(e)["rect"]["h"], json!(288), "the picture's place and the buttons' under it");
        unsafe { jas_engine_free(e) };
    }

    #[test]
    fn a_sheet_is_white_paper_the_board_the_artwork_and_the_marks() {
        use crate::geometry::print_pages::{as_printed, pages, sheets};
        let _counters = crate::ffi_instr::test_lock::lock();
        let e = printing();
        let engine = unsafe { e.as_ref() }.unwrap();
        let mut doc = engine.with_model(|m| m.document().clone());
        doc.print_preferences.marks_and_bleed.trim_marks = true;
        let doc = as_printed(&doc);
        let pages = pages(&doc);
        let sheets = sheets(&doc, &pages);
        let mut p = RecordingPainter::new();
        crate::document::page_paint::emit_sheet(&mut p, &doc, &pages[1], &sheets[1], sheets[1].w, sheets[1].h);
        let fills: Vec<_> = p.commands().iter().filter_map(|c| match c {
            Command::FillRect { rect, brush: crate::painter::Brush::Solid(c), .. } => Some((rect.w, rect.h, c.to_hex())), _ => None }).collect();
        assert_eq!((fills[0].clone(), fills[1].clone()),
            ((sheets[1].w, sheets[1].h, "ffffff".to_string()), (612.0, 396.0, "0000ff".to_string())), "{fills:?}");
        let clip = p.commands().iter().position(|c| matches!(c, Command::Clip { .. })).expect("nothing beyond the bleed");
        let marks = p.commands().iter().rposition(|c| matches!(c, Command::StrokePath { .. })).expect("the trim marks");
        assert!(clip < marks);
        unsafe { jas_engine_free(e) };
    }

    /// The picture itself: paper, a blue board, and the trim marks beside it.
    #[cfg(all(feature = "d2d", windows))]
    #[test]
    fn the_picture_of_a_sheet_is_painted() {
        let _counters = crate::ffi_instr::test_lock::lock();
        let e = printing();
        send(e, json!({"widget": "pr_page_preview", "event": "commit", "value": "2"}));
        let uri = leaf(e)["display"]["picture"].as_str().expect("a picture").to_string();
        let (w, h, rows) = crate::color_picker_picture::tests::decode(&uri);
        assert_eq!((w, h), (400, 259));
        assert_eq!(rows[h / 2][w / 2], (0, 0, 255), "the blue board");
        send(e, json!({"widget": "print_tabs", "event": "change", "value": "marks_and_bleed"}));
        send(e, json!({"widget": "pr_trim_marks", "event": "click"}));
        let marked = leaf(e)["display"]["picture"].as_str().expect("a picture").to_string();
        assert_ne!(marked, uri, "the fields of the dialog are in the picture");
        let (w, h, rows) = crate::color_picker_picture::tests::decode(&marked);
        assert_eq!(rows[h / 2][w / 2], (0, 0, 255));
        assert_eq!(rows[1][1], (255, 255, 255), "the paper beside the board");
        unsafe { jas_engine_free(e) };
    }
}
