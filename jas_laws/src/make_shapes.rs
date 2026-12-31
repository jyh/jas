//! Drawings for the boolean operations: a few shapes that lie over each other,
//! with things between them that take no part.

use crate::make_drawing::{Maker, body_mut};
use crate::make_steps::{BOOLEANS, Sight};
use serde_json::{Value, json};

impl Maker {
    /// A coordinate where the shapes are. Many fall on each other, some nearly:
    /// 0.01 is touching (BOOLEAN.md, *How near is touching*).
    fn near(&mut self) -> f64 {
        let even = 10.0 * self.random.below(11) as f64;
        match self.random.below(10) {
            0..=3 => even,
            4 => even + *self.random.of(&[0.005, -0.005, 0.02, -0.02]),
            _ => self.random.below(10_000) as f64 / 100.0,
        }
    }
    fn size(&mut self) -> f64 {
        10.0 + self.near().abs() * 0.7
    }

    /// Mostly a solid colour, often a gradient, now and then nothing.
    fn shape_paint(&mut self, shape: &mut Value) {
        let opacity = *self.random.of(&[1.0, 1.0, 1.0, 0.5]);
        shape["fill"] = json!({"color": self.color(), "opacity": opacity});
        shape["stroke"] = if self.random.chance(60) { Value::Null } else { self.stroke() };
        if self.random.chance(35) {
            let stops: Vec<Value> = (0..2 + self.random.below(2))
                .map(|i| {
                    json!({
                        "color": self.color(), "opacity": *self.random.of(&[100.0, 100.0, 40.0]),
                        "location": (i * 40) as f64 + self.random.below(20) as f64, "midpoint_to_next": 50.0
                    })
                })
                .collect();
            let radial = self.random.chance(40);
            let mut gradient = json!({
                "type": if radial { "radial" } else { "linear" },
                "angle": *self.random.of(&[0.0, 0.0, 30.0, -45.0, 90.0]), "aspect_ratio": 100.0, "stops": stops, "nodes": [],
                "spread_method": *self.random.of(&["pad", "pad", "pad", "reflect", "repeat"])
            });
            if radial {
                gradient["aspect_ratio"] = json!(self.random.of(&[100.0, 50.0]));
                gradient["radius"] = json!(self.random.of(&[100.0, 60.0, 150.0]));
                gradient["center_x"] = json!(self.random.of(&[0.5, 0.25]));
            }
            shape["fill_gradient"] = gradient;
        }
    }

    fn shape(&mut self) -> Value {
        let (kind, mut e) = match self.random.below(10) {
            0..=2 => {
                let round = if self.random.chance(35) { 1.0 + self.random.below(12) as f64 } else { 0.0 };
                (
                    "Rect",
                    json!({
                        "x": self.near(), "y": self.near(), "width": self.size(), "height": self.size(),
                        "rx": round, "ry": round
                    }),
                )
            }
            3 | 4 => {
                let r = self.size() / 2.0;
                let other = if self.random.chance(60) { r } else { self.size() / 2.0 };
                ("Ellipse", json!({"cx": self.near(), "cy": self.near(), "rx": r, "ry": other}))
            }
            5 => {
                let n = 3 + self.random.below(3);
                let mut points: Vec<(f64, f64)> = (0..n).map(|_| (self.near(), self.near())).collect();
                if self.random.chance(40) {
                    // An anchor that a straight side does not need stays all the same.
                    let ((x, y), (u, v)) = (points[0], points[1]);
                    points.insert(1, ((x + u) / 2.0, (y + v) / 2.0));
                }
                (if self.random.chance(70) { "Polygon" } else { "Polyline" }, json!({"points": points}))
            }
            _ => {
                let mut d = vec![];
                for _ in 0..1 + self.random.below(4) / 3 {
                    d.push(json!({"MoveTo": {"x": self.near(), "y": self.near()}}));
                    for _ in 0..2 + self.random.below(3) {
                        d.push(match self.random.below(5) {
                            0 | 1 => json!({"LineTo": {"x": self.near(), "y": self.near()}}),
                            2 => json!({"QuadTo": {
                                "x1": self.near(), "y1": self.near(), "x": self.near(), "y": self.near()
                            }}),
                            _ => json!({"CurveTo": {
                                "x1": self.near(), "y1": self.near(), "x2": self.near(), "y2": self.near(),
                                "x": self.near(), "y": self.near()
                            }}),
                        });
                    }
                    if self.random.chance(80) {
                        d.push(json!("ClosePath"));
                    }
                }
                let rule = *self.random.of(&["nonzero", "evenodd"]);
                ("Path", json!({"d": d, "width_points": [], "fill_rule": rule}))
            }
        };
        self.shape_paint(&mut e);
        e["common"] = self.shape_common();
        json!({kind: e})
    }

    fn shape_common(&mut self) -> Value {
        let transform = if self.random.chance(70) {
            Value::Null
        } else {
            let [a, b, c, d, e, f] = *self.random.of(&[
                [1.0, 0.0, 0.0, 1.0, 10.0, -5.5],
                [0.0, 1.0, -1.0, 0.0, 100.0, 0.0],
                [2.0, 0.0, 0.0, 0.5, -20.0, 10.0],
                [-1.0, 0.0, 0.0, 1.0, 100.0, 0.0],
                [1.0, 0.0, -0.36397, 1.0, 20.0, 0.0],
            ]);
            json!({"a": a, "b": b, "c": c, "d": d, "e": e, "f": f})
        };
        let mut common = json!({
            "opacity": *self.random.of(&[1.0, 1.0, 1.0, 0.5]), "mode": "normal", "transform": transform,
            "locked": false, "visibility": "Preview", "mask": null
        });
        if self.random.chance(30) {
            let id = self.new_id();
            self.ids.push(id.clone());
            common["id"] = json!(id);
        }
        common
    }

    /// One layer with two to five shapes or groups of shapes, and sometimes
    /// something between them that takes no part.
    pub fn overlapping_drawing(&mut self) -> Value {
        let mut drawing = Maker::new(self.random.below(1 << 30) as u64, 1, false).drawing();
        let mut children = vec![];
        for _ in 0..2 + self.random.below(3) {
            children.push(if self.random.chance(12) {
                let members: Vec<Value> = (0..1 + self.random.below(3)).map(|_| self.shape()).collect();
                json!({"Group": {
                    "children": members, "common": self.shape_common(), "isolated_blending": false,
                    "knockout_group": false
                }})
            } else {
                self.shape()
            });
            if self.random.chance(12) {
                let mut other = self.shape();
                if self.random.chance(50) {
                    body_mut(&mut other)["common"]["locked"] = json!(true);
                } else {
                    let x = json!({"x1": self.near(), "y1": self.near(), "x2": self.near(), "y2": self.near()});
                    other = json!({"Line": x});
                    body_mut(&mut other)["stroke"] = self.stroke();
                    body_mut(&mut other)["width_points"] = json!([]);
                    body_mut(&mut other)["common"] = self.shape_common();
                }
                children.push(other);
            }
        }
        let mut layer = json!({
            "children": children, "common": self.shape_common(), "isolated_blending": false, "knockout_group": false
        });
        layer["common"]["opacity"] = json!(1.0);
        drawing["layers"] = json!([{"Layer": layer}]);
        drawing["symbols"] = json!([]);
        drawing["selected_layer"] = json!(0);
        drawing
    }

    /// Selects all or some of the shapes and joins them, by the panel's button
    /// when in the app.
    pub fn boolean_steps(&mut self, sight: &Sight, in_app: bool) -> Vec<Value> {
        let shapes: Vec<&Vec<usize>> = sight.paths.iter().filter(|p| p.len() == 2).collect();
        let all = self.random.chance(75);
        let chosen: Vec<&&Vec<usize>> = shapes.iter().filter(|_| all || self.random.chance(60)).collect();
        let mut steps = vec![json!({"k": "sel", "op": {"op": "x_select_paths", "paths": chosen}})];
        let op = |op: Value| json!({"k": "ops", "ops": [op]});
        if self.random.chance(15) {
            let operation = *self.random.of(&["union", "subtract_front", "intersection", "exclude"]);
            steps.push(op(json!({"op": "x_make_compound", "operation": operation})));
            steps.push(op(json!({"op": "x_expand_compound"})));
        } else {
            let operation = *self.random.of(&BOOLEANS);
            steps.push(if in_app {
                json!({"k": "act", "action": format!("boolean_{operation}"), "params": {}})
            } else {
                op(json!({"op": "x_boolean", "operation": operation}))
            });
        }
        steps
    }

    /// Makes a stroke of the Blob Brush a long one, back and forth over itself:
    /// such a stroke once held the app for many seconds.
    pub fn lengthen_stroke(&mut self, gesture: &mut Value) {
        let events = gesture["events"].as_array_mut().unwrap();
        let release = events.pop().unwrap();
        let (x, y) = (release["x"].as_f64().unwrap(), release["y"].as_f64().unwrap());
        let mut last = release;
        for i in 1..60 + self.random.below(240) {
            let mut event = last.clone();
            event["kind"] = json!("move");
            event["x"] = json!(x + if i % 2 == 0 { 0.0 } else { 40.0 } + self.random.below(20) as f64);
            event["y"] = json!(y + (i / 2) as f64 * 0.5 + self.random.below(10) as f64);
            events.push(event.clone());
            last = event;
        }
        last["kind"] = json!("release");
        events.push(last);
    }
}
