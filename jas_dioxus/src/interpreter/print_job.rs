//! The document as the Print dialog's fields would have it, before they are written
//! (specification/ARTBOARDS_PRINT.md, The picture of the page). Swift's twin is
//! `PrintJob.swift`.

use serde_json::Value;

use crate::document::document::Document;
use crate::document::op_apply::set_print_config_field;

/// `doc` with what `action`'s field writes would put into it, were it run with the
/// dialog's own fields as its params. So what the picture shows is what Done writes:
/// there is no second list of which field is which setting.
pub fn with_dialog_fields(doc: &Document, action: &Value, fields: &std::collections::HashMap<String, Value>) -> Document {
    let mut out = doc.clone();
    for effect in action["effects"].as_array().into_iter().flatten() {
        for (verb, args) in effect.as_object().into_iter().flatten() {
            let Some(verb) = verb.strip_prefix("doc.").filter(|v| v.starts_with("set_") && v.ends_with("_field")) else { continue };
            let Some(value) = args["value"].as_str().and_then(|v| v.strip_prefix("param.")).and_then(|name| fields.get(name)) else { continue };
            let Some(field) = args["field"].as_str() else { continue };
            set_print_config_field(&mut out, verb, field, value, args["index"].as_u64().unwrap_or(0) as usize);
        }
    }
    out
}

/// The sheet to show of `count`, from 1, when the dialog asks for `asked`.
pub fn sheet_shown(asked: f64, count: usize) -> usize {
    (asked.max(1.0) as usize).clamp(1, count.max(1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_picture_shows_what_done_would_write() {
        let ws = crate::interpreter::workspace::Workspace::load().unwrap();
        let action = &ws.actions()["print_dialog_done"];
        let fields = [("media_size", json!("a4")), ("mab_trim_marks", json!(true)), ("out_mode", json!("separations")), ("out_ink2_print", json!(false)),
            ("gfx_flatness", json!(3)), ("cm_rendering_intent", json!("saturation")), ("tile_overlap_v", json!(7)), ("page", json!(4))]
            .into_iter().map(|(k, v)| (k.to_string(), v)).collect();
        let mut want = Document::default();
        want.print_preferences.copies = 9;
        let doc = want.clone();
        use crate::document::print_preferences::*;
        let p = &mut want.print_preferences;
        p.media_size = MediaSize::A4;
        p.marks_and_bleed.trim_marks = true;
        p.output.mode = OutputMode::Separations;
        p.output.inks[2].print = false;
        p.graphics.flatness = 3.0;
        p.color_management.rendering_intent = RenderingIntent::Saturation;
        p.tile_overlap_v = 7.0;
        assert_eq!(with_dialog_fields(&doc, action, &fields).print_preferences, want.print_preferences);
        // Print writes the same as Done.
        assert_eq!(with_dialog_fields(&doc, &ws.actions()["print_dialog_print"], &fields).print_preferences, want.print_preferences);
    }

    #[test]
    fn the_picture_goes_through_the_sheets_there_are() {
        for (asked, count, want) in [(1.0, 3, 1), (3.0, 3, 3), (4.0, 3, 3), (0.0, 3, 1), (-2.0, 3, 1), (2.0, 0, 1)] {
            assert_eq!(sheet_shown(asked, count), want, "{asked} of {count}");
        }
    }
}
