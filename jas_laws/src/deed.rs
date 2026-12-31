//! What a step does: an operation of the log, or what the app calls directly.

use jas_dioxus::document::boolean_ops::BooleanOptions;
use jas_dioxus::document::controller::Controller;
use jas_dioxus::document::document::Document;
use jas_dioxus::document::model::Model;
use jas_dioxus::document::op_apply::{apply_paste_clipboard_text, op_apply};
use jas_dioxus::geometry::element::control_point_count;
use jas_dioxus::geometry::live::CompoundOperation;
use jas_dioxus::interpreter::boolean_host;
use serde_json::{Value, json};

/// New ids come from here, so that the same case gives the same ids.
pub fn restart_ids() {
    let mut n: u32 = 7;
    let next = move || {
        n = n.wrapping_mul(1664525).wrapping_add(1013904223);
        n >> 8
    };
    jas_dioxus::document::artboard::set_test_id_rng(Some(Box::new(next)));
}

/// Does `op` in the open step of `model`. An error is a refusal, by its name.
pub fn apply(model: &mut Model, op: &Value, clipboard: Option<&str>) -> Result<(), String> {
    let operation = op["operation"].as_str().unwrap_or("union");
    let boolean = |model: &mut Model, key: &str| {
        boolean_host::run(model, key, &BooleanOptions::default());
    };
    match op["op"].as_str().unwrap_or("") {
        "x_select_point" => {
            let path: Vec<usize> = serde_json::from_value(op["path"].clone()).unwrap_or_default();
            let index = op["index"].as_u64().unwrap_or(0) as usize;
            if model.document().get_element(&path).is_some_and(|e| index < control_point_count(e)) {
                Controller::select_control_point(model, &path, index);
            }
        }
        "x_select_paths" => {
            for (i, path) in op["paths"].as_array().into_iter().flatten().enumerate() {
                let name = if i == 0 { "select_path" } else { "add_to_selection" };
                let _ = op_apply(model, &json!({"op": name, "path": path}));
            }
        }
        "x_release_transform" => Controller::release_transform(model),
        "x_release_compound" => Controller::release_compound_shape(model),
        "x_expand_compound" => boolean(model, "expand_compound_shape"),
        "x_make_compound" => {
            let operation = match operation {
                "subtract_front" => CompoundOperation::SubtractFront,
                "intersection" => CompoundOperation::Intersection,
                "exclude" => CompoundOperation::Exclude,
                _ => CompoundOperation::Union,
            };
            let _ = Controller::make_compound_shape_with_op(model, operation);
        }
        "x_boolean" => boolean(model, &format!("boolean_{operation}")),
        "x_set_stroke" => {
            Controller::set_selection_stroke(model, serde_json::from_value(op["stroke"].clone()).unwrap_or(None));
        }
        "x_set_fill_gradient" => {
            let gradient = serde_json::from_value(op["gradient"].clone()).unwrap_or(None);
            Controller::set_selection_fill_gradient(model, gradient);
        }
        "x_set_stroke_gradient" => {
            let gradient = serde_json::from_value(op["gradient"].clone()).unwrap_or(None);
            Controller::set_selection_stroke_gradient(model, gradient);
        }
        "paste" if op["clip"] == json!(true) => {
            let offset = op["offset"].as_f64().unwrap_or(0.0);
            apply_paste_clipboard_text(model, clipboard, offset, op["preserve_layers"].as_bool().unwrap_or(false));
        }
        _ => return op_apply(model, op).map_err(|e| e.class_name().to_string()),
    }
    Ok(())
}

/// Does `op` as one undo step.
pub fn step(model: &mut Model, op: &Value) {
    model.begin_txn();
    let _ = apply(model, op, None);
    model.commit_txn();
}

/// The drawing after `ops`, each a step of its own.
pub fn after(doc: &Document, ops: &[Value]) -> Document {
    let mut model = Model::new(doc.clone(), None);
    ops.iter().for_each(|op| step(&mut model, op));
    model.document().clone()
}
