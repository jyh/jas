//! *one step*: the same operations, each a step of its own or all in one, give
//! the same drawing.

use crate::compare::{Tolerance, as_value, values};
use crate::deed;
use crate::drawing::ids;
use crate::found::Found;
use crate::run::does_not_end;
use jas_dioxus::document::document::Document;
use jas_dioxus::document::model::Model;
use serde_json::{Value, json};

const LAW: &str = "one step";

/// The drawing with every id that is not in `known` called by its number, for
/// new ids are drawn by chance.
pub fn with_numbered_ids(doc: &Document, known: &Document) -> Value {
    fn number(value: &mut Value, known: &[String], new: &mut Vec<String>) {
        match value {
            Value::Object(fields) => {
                for (key, value) in fields {
                    let Some(id) = value.as_str().filter(|_| key == "id" || key == "target") else {
                        number(value, known, new);
                        continue;
                    };
                    if !known.iter().any(|k| k == id) {
                        let n = new.iter().position(|x| x == id).unwrap_or_else(|| {
                            new.push(id.to_string());
                            new.len() - 1
                        });
                        *value = json!(format!("new{n}"));
                    }
                }
            }
            Value::Array(list) => list.iter_mut().for_each(|v| number(v, known, new)),
            _ => {}
        }
    }
    let mut value = as_value(doc);
    number(&mut value, &ids(known), &mut vec![]);
    value
}

/// True when an operation means an element by an id that neither the drawing nor
/// an operation before it has.
fn names_a_new_id(first: &Document, ops: &[&Value]) -> bool {
    let mut known = ids(first);
    for op in ops {
        let one = ["target_id", "master_id"].iter().filter_map(|key| op[key].as_str());
        let many = ["ids", "from"].iter().filter_map(|key| op[key].as_array()).flatten().filter_map(|id| id.as_str());
        let given = op["op"] == json!("create_reference");
        if !given && one.chain(many).any(|id| !known.iter().any(|k| k == id)) {
            return true;
        }
        let strings = op.as_object().into_iter().flat_map(|o| o.values()).filter_map(|v| v.as_str());
        known.extend(strings.map(String::from));
    }
    false
}

/// `last` is what came out when the steps were done one by one from `first`.
pub fn check(first: &Document, last: &Document, steps: &[Value], found: &mut Found) {
    let of_the_log = |s: &Value| s["k"] == json!("sel") || s["k"] == json!("ops");
    if steps.is_empty() || !steps.iter().all(of_the_log) {
        return;
    }
    if steps.iter().any(|step| does_not_end(step, first) || does_not_end(step, last)) {
        return;
    }
    let mut ops: Vec<&Value> = vec![];
    for step in steps {
        ops.extend(step["ops"].as_array().into_iter().flatten());
        ops.extend(step.get("op"));
    }
    // What a paste takes is not in the list, and an id that was given on the way
    // is another one this time.
    if ops.iter().any(|op| op["op"] == json!("paste")) || names_a_new_id(first, &ops) {
        return;
    }
    found.asked(LAW);
    deed::restart_ids();
    let mut model = Model::new(first.clone(), None);
    model.begin_txn();
    for op in ops {
        let _ = deed::apply(&mut model, op, None);
    }
    model.commit_txn();
    let (want, have) = (with_numbered_ids(last, first), with_numbered_ids(model.document(), first));
    found.add_all(LAW, "all in one step", values(&want, &have, Tolerance::Exact));
}
