//! The maker of random drawings.
//!
//! A drawing is made as JSON, in the form in which jas's own types are read by
//! serde. So a case can be written to a file, made smaller field by field, and
//! read again. The maker is meant to hold everything a document can hold; what
//! it never makes, no law can see broken.

use crate::random::Random;
use serde_json::{Value, json};

pub struct Maker {
    pub random: Random,
    /// The ids given so far, for references to point at.
    pub ids: Vec<String>,
    /// How many more elements this drawing may get.
    pub room: i64,
    /// Rare things too: odd numbers, HSB and CMYK, arcs, matrices without inverse.
    pub wild: bool,
    next_id: usize,
}

const MODES: [&str; 16] = [
    "normal",
    "darken",
    "multiply",
    "color_burn",
    "lighten",
    "screen",
    "color_dodge",
    "overlay",
    "soft_light",
    "hard_light",
    "difference",
    "exclusion",
    "hue",
    "saturation",
    "color",
    "luminosity",
];
const NAMES: [&str; 12] =
    ["Box", "a", "Layer", "Layer 2", " two  blanks ", "é<&\">'", "名前", "50%", "#x", "x;y,z", "Group", "0"];
const WORDS: [&str; 16] = [
    "a",
    "ab",
    "Hello world",
    " a",
    "a ",
    "a  b",
    "é",
    "<&>\"'",
    "one\ntwo",
    "\n",
    "x\n\ny",
    "A,b.",
    "a\tb",
    "日本",
    "a b c d e f g",
    "]]>",
];
const ARROWS: [&str; 15] = [
    "None",
    "SimpleArrow",
    "OpenArrow",
    "ClosedArrow",
    "StealthArrow",
    "BarbedArrow",
    "HalfArrowUpper",
    "HalfArrowLower",
    "Circle",
    "OpenCircle",
    "Square",
    "OpenSquare",
    "Diamond",
    "OpenDiamond",
    "Slash",
];

/// A stroke with nothing special about it.
fn plain_stroke(color: Value, width: f64) -> Value {
    json!({
        "color": color, "width": width, "linecap": "Butt", "linejoin": "Miter", "miter_limit": 10.0,
        "align": "Center", "dash_pattern": [0.0, 0.0, 0.0, 0.0, 0.0, 0.0], "dash_len": 0, "dash_offset": 0.0,
        "dash_align_anchors": false, "start_arrow": "None", "end_arrow": "None", "start_arrow_scale": 100.0,
        "end_arrow_scale": 100.0, "arrow_align": "TipAtEnd", "opacity": 1.0
    })
}

/// The piece of a text has no arrowheads: SVG_TEXT.md, *What a text loses*.
pub fn without_arrows(stroke: &mut Value) {
    stroke["start_arrow"] = json!("None");
    stroke["end_arrow"] = json!("None");
    stroke["start_arrow_scale"] = json!(100.0);
    stroke["end_arrow_scale"] = json!(100.0);
    stroke["arrow_align"] = json!("TipAtEnd");
}

impl Maker {
    pub fn new(seed: u64, size: usize, wild: bool) -> Self {
        Maker { random: Random::new(seed), ids: vec![], room: size as i64, wild, next_id: 0 }
    }

    // ---- numbers and colours ------------------------------------------------

    /// A coordinate or a distance.
    pub fn number(&mut self) -> f64 {
        match self.random.below(12) {
            0 => 0.0,
            1 => -(self.random.below(60) as f64),
            2 => self.random.below(1000) as f64 / 10.0,
            3 => self.random.below(10000) as f64 / 100.0 - 20.0,
            4 => 1.0 / 3.0,
            5 => 1234.5678,
            6 => 0.0625,
            7 if self.wild => *self.random.of(&[1e-7, 1e6, -0.0001, 99999.99999]),
            _ => self.random.below(120) as f64,
        }
    }

    /// A length: not below 0.
    pub fn length(&mut self) -> f64 {
        match self.random.below(14) {
            0 => 0.0,
            1 => 0.5,
            2 => 1.0 / 3.0,
            3 => 72.25,
            _ => 1.0 + self.random.below(80) as f64,
        }
    }

    /// Something from 0 to 1.
    pub fn part(&mut self) -> f64 {
        *self.random.of(&[0.0, 0.25, 0.5, 0.333, 0.75, 1.0, 1.0, 0.1])
    }

    pub fn color(&mut self) -> Value {
        if self.wild && self.random.chance(15) {
            return if self.random.chance(50) {
                json!({"Hsb": {"h": self.random.below(360) as f64, "s": self.part(), "b": self.part(), "a": 1.0}})
            } else {
                json!({"Cmyk": {"c": self.part(), "m": self.part(), "y": self.part(), "k": self.part(), "a": 1.0}})
            };
        }
        let mut level = || *self.random.of(&[0.0, 255.0, 128.0, 51.0, 1.0, 200.0]) / 255.0;
        json!({"Rgb": {"r": level(), "g": level(), "b": level(), "a": 1.0}})
    }

    // ---- paint --------------------------------------------------------------

    fn fill(&mut self) -> Value {
        if self.random.chance(30) {
            return Value::Null;
        }
        let opacity = if self.random.chance(75) { 1.0 } else { self.part() };
        json!({"color": self.color(), "opacity": opacity})
    }

    pub fn stroke(&mut self) -> Value {
        if self.random.chance(45) {
            return Value::Null;
        }
        let color = self.color();
        let width = self.length();
        let mut s = plain_stroke(color, width);
        let r = &mut self.random;
        if r.chance(50) {
            return s;
        }
        if r.chance(30) {
            s["linecap"] = json!(r.of(&["Butt", "Round", "Square"]));
        }
        if r.chance(30) {
            s["linejoin"] = json!(r.of(&["Miter", "Round", "Bevel"]));
        }
        if r.chance(30) {
            s["miter_limit"] = json!(r.of(&[4.0, 1.0, 10.0, 2.5]));
        }
        if r.chance(30) {
            s["align"] = json!(r.of(&["Center", "Inside", "Outside"]));
        }
        if r.chance(35) {
            let n = 1 + r.below(6);
            for i in 0..n {
                s["dash_pattern"][i] = json!(1.0 + r.below(9) as f64);
            }
            s["dash_len"] = json!(n);
            if r.chance(40) {
                s["dash_offset"] = json!(self.number());
            }
        }
        let r = &mut self.random;
        if r.chance(25) {
            s["dash_align_anchors"] = json!(true);
        }
        for end in ["start", "end"] {
            if r.chance(30) {
                s[format!("{end}_arrow")] = json!(r.of(&ARROWS));
                s[format!("{end}_arrow_scale")] = json!(r.of(&[100.0, 50.0, 250.0]));
            }
        }
        if r.chance(20) {
            s["arrow_align"] = json!("CenterAtEnd");
        }
        if r.chance(25) {
            s["opacity"] = json!(self.part());
        }
        s
    }

    pub fn gradient(&mut self) -> Value {
        let kind = *self.random.of(&["linear", "linear", "radial", "radial", "freeform"]);
        let stops: Vec<Value> = (0..self.random.below(4))
            .map(|i| {
                json!({
                    "color": self.color(),
                    "opacity": *self.random.of(&[100.0, 100.0, 40.0]),
                    "location": (i * 30) as f64 + self.random.below(3) as f64,
                    "midpoint_to_next": *self.random.of(&[50.0, 50.0, 20.0])
                })
            })
            .collect();
        let mut nodes: Vec<Value> = vec![];
        if kind == "freeform" {
            for _ in 0..self.random.below(3) {
                nodes.push(json!({
                    "x": self.part(), "y": self.part(), "color": self.color(), "opacity": 100.0, "spread": 25.0
                }));
            }
        }
        let mut g = json!({
            "type": kind,
            "angle": *self.random.of(&[0.0, 30.0, -45.0, 90.0, 370.0]),
            "aspect_ratio": *self.random.of(&[100.0, 100.0, 50.0, 200.0]),
            "stops": stops,
            "nodes": nodes
        });
        let r = &mut self.random;
        if r.chance(30) {
            g["method"] = json!(r.of(&["classic", "smooth", "points", "lines"]));
        }
        if r.chance(30) {
            g["dither"] = json!(true);
        }
        if r.chance(30) {
            g["stroke_sub_mode"] = json!(r.of(&["within", "along", "across"]));
        }
        if r.chance(30) {
            g["spread_method"] = json!(r.of(&["pad", "reflect", "repeat"]));
        }
        if r.chance(30) {
            g["radius"] = json!(r.of(&[100.0, 60.0, 150.0]));
            g["center_x"] = json!(self.part());
            g["center_y"] = json!(self.part());
        }
        if self.random.chance(20) {
            g["focus_x"] = json!(self.part());
            g["focus_y"] = json!(self.part());
        }
        g
    }

    /// Fill and stroke, sometimes with gradients.
    fn paint(&mut self, element: &mut Value) {
        element["fill"] = self.fill();
        element["stroke"] = self.stroke();
        if self.random.chance(15) {
            element["fill_gradient"] = self.gradient();
        }
        if self.random.chance(10) && !element["stroke"].is_null() {
            element["stroke_gradient"] = self.gradient();
        }
    }

    // ---- what every element has -----------------------------------------------

    /// A transform; in half of the cases none.
    pub fn transform(&mut self) -> Value {
        let matrix =
            |a: f64, b: f64, c: f64, d: f64, e: f64, f: f64| json!({"a": a, "b": b, "c": c, "d": d, "e": e, "f": f});
        match self.random.below(20) {
            0 | 1 => matrix(1.0, 0.0, 0.0, 1.0, self.number(), self.number()),
            2 => matrix(2.0, 0.0, 0.0, 2.0, 0.0, 0.0),
            3 => matrix(0.5, 0.0, 0.0, 3.0, self.number(), 5.0),
            4 => matrix(0.0, 1.0, -1.0, 0.0, self.number(), 0.0),
            5 => {
                let a = (self.random.below(12) as f64 * 30.0).to_radians();
                matrix(a.cos(), a.sin(), -a.sin(), a.cos(), self.number(), self.number())
            }
            6 => matrix(-1.0, 0.0, 0.0, 1.0, 40.0, 0.0),
            7 => matrix(1.0, 0.0, -0.36397, 1.0, 0.0, 0.0),
            8 => matrix(1.0, 0.0, 0.0, 1.0, 0.0, 0.0),
            9 if self.wild => matrix(1.0, 0.0, 0.0, 0.0, 0.0, 0.0),
            _ => Value::Null,
        }
    }

    pub fn new_id(&mut self) -> String {
        self.next_id += 1;
        format!("i{}", self.next_id)
    }

    fn common(&mut self, depth: usize) -> Value {
        let mut c = json!({
            "opacity": 1.0, "mode": "normal", "transform": self.transform(), "locked": self.random.chance(8),
            "visibility": "Preview", "mask": null
        });
        if self.random.chance(18) {
            c["opacity"] = json!(self.part());
        }
        if self.random.chance(12) {
            c["mode"] = json!(self.random.of(&MODES));
        }
        if self.random.chance(12) {
            c["visibility"] = json!(self.random.of(&["Outline", "Invisible"]));
        }
        if self.random.chance(20) {
            c["name"] = json!(self.random.of(&NAMES));
        }
        if self.random.chance(35) {
            let id = if self.wild && self.random.chance(10) {
                format!("{} {}%2", self.random.of(&["a b", "x\"", "ü"]), self.next_id)
            } else {
                self.new_id()
            };
            self.next_id += 1;
            self.ids.push(id.clone());
            c["id"] = json!(id);
        }
        if depth < 3 && self.random.chance(7) {
            self.room -= 1;
            let shape = self.element(depth + 2);
            let linked = self.random.chance(65);
            c["mask"] = json!({
                "subtree": shape, "clip": self.random.chance(60), "invert": self.random.chance(30),
                "disabled": self.random.chance(25), "linked": linked,
                "unlink_transform": if linked { Value::Null } else { self.transform() }
            });
        }
        c
    }

    // ---- the kinds of element ---------------------------------------------------

    fn points(&mut self) -> Vec<Value> {
        let least = usize::from(!self.wild);
        (0..self.random.below(5) + least).map(|_| json!([self.number(), self.number()])).collect()
    }

    /// The commands of a path.
    fn commands(&mut self) -> Vec<Value> {
        let mut d = vec![];
        if self.random.chance(4) {
            return d;
        }
        for _ in 0..1 + self.random.below(2) {
            d.push(json!({"MoveTo": {"x": self.number(), "y": self.number()}}));
            for _ in 0..self.random.below(4) {
                let kind = if self.wild { self.random.below(9) } else { self.random.below(5) };
                d.push(match kind {
                    0..=2 => json!({"LineTo": {"x": self.number(), "y": self.number()}}),
                    3 => json!({"CurveTo": {
                        "x1": self.number(), "y1": self.number(), "x2": self.number(), "y2": self.number(),
                        "x": self.number(), "y": self.number()
                    }}),
                    4 => json!({"QuadTo": {
                        "x1": self.number(), "y1": self.number(), "x": self.number(), "y": self.number()
                    }}),
                    5 => json!({"SmoothCurveTo": {
                        "x2": self.number(), "y2": self.number(), "x": self.number(), "y": self.number()
                    }}),
                    6 => json!({"SmoothQuadTo": {"x": self.number(), "y": self.number()}}),
                    7 => json!({"ArcTo": {
                        "rx": self.length(), "ry": self.length(), "x_rotation": 30.0,
                        "large_arc": self.random.chance(50), "sweep": self.random.chance(50),
                        "x": self.number(), "y": self.number()
                    }}),
                    _ => json!("ClosePath"),
                });
            }
            if self.random.chance(40) {
                d.push(json!("ClosePath"));
            }
        }
        d
    }

    fn width_points(&mut self) -> Vec<Value> {
        if !self.random.chance(15) {
            return vec![];
        }
        (0..1 + self.random.below(3))
            .map(|i| json!({"t": i as f64 / 3.0, "width_left": self.length(), "width_right": self.length()}))
            .collect()
    }

    /// One look of a piece of a text that differs from the text's own.
    fn piece_look(&mut self, piece: &mut Value) {
        let (field, value) = match self.random.below(23) {
            0 => ("font_weight", json!("bold")),
            1 => ("font_size", json!(self.length().max(1.0))),
            2 => {
                let fill = self.fill();
                ("fill", if fill.is_null() { json!("none") } else { fill })
            }
            3 => {
                let mut stroke = self.stroke();
                if stroke.is_null() {
                    stroke = json!("none");
                } else {
                    without_arrows(&mut stroke);
                }
                ("stroke", stroke)
            }
            4 => ("font_style", json!("italic")),
            5 => ("font_family", json!(self.random.of(&["Helvetica", "Font 9", "Times New Roman"]))),
            6 => ("baseline_shift", json!(self.number().clamp(-20.0, 20.0))),
            7 => ("letter_spacing", json!(self.random.of(&[0.1, 0.25, 0.0]))),
            8 => ("rotate", json!(self.random.of(&[10.0, -30.0, 0.0]))),
            9 => {
                let words = [vec!["underline"], vec![], vec!["line-through", "underline"]];
                ("text_decoration", json!(self.random.of(&words)))
            }
            10 => ("dx", json!(0.5)),
            11 => ("line_height", json!(14.0)),
            12 => ("font_variant", json!("small-caps")),
            13 => ("xml_lang", json!("de")),
            14 => ("style_name", json!("Bold")),
            15 => ("jas_no_break", json!(true)),
            16 => ("text_transform", json!(self.random.of(&["uppercase", "none"]))),
            17 => ("jas_aa_mode", json!("Crisp")),
            18 => ("jas_kerning_mode", json!(self.random.of(&["Auto", "0.1em", "Optical"]))),
            19 => ("jas_script", json!(self.random.of(&["super", "sub", "none"]))),
            20 => ("horizontal_scale", json!(self.random.of(&[50.0, 150.0]))),
            21 => ("vertical_scale", json!(200.0)),
            _ => ("jas_fractional_widths", json!(false)),
        };
        piece[field] = value;
    }

    /// Makes `piece` the mark at which a paragraph begins.
    fn paragraph_mark(&mut self, piece: &mut Value) {
        piece["content"] = json!("");
        piece["jas_role"] = json!("paragraph");
        match self.random.below(8) {
            0 => piece["text_align"] = json!("center"),
            1 => piece["jas_left_indent"] = json!(12.0),
            2 => piece["jas_space_before"] = json!(6.5),
            3 => piece["jas_hyphenate"] = json!(true),
            4 => piece["jas_list_style"] = json!("bullet-disc"),
            5 => piece["jas_word_spacing_min"] = json!(80.0),
            6 => {
                piece["text_align"] = json!("justify");
                piece["text_align_last"] = json!("right");
            }
            _ => piece["jas_hanging_punctuation"] = json!(true),
        }
    }

    /// Everything that a text and a text on a path have in common.
    fn text(&mut self, element: &mut Value) {
        let n = if self.random.chance(60) { 1 } else { 1 + self.random.below(4) };
        let mut pieces = vec![];
        for i in 0..n {
            let words = if self.random.chance(6) { "" } else { self.random.of(&WORDS) };
            let mut piece = json!({"id": i, "content": words});
            if n > 1 && self.random.chance(65) {
                for _ in 0..1 + self.random.below(3) {
                    self.piece_look(&mut piece);
                }
            }
            if n > 1 && self.random.chance(20) {
                self.paragraph_mark(&mut piece);
            }
            pieces.push(piece);
        }
        element["tspans"] = json!(pieces);
        element["font_family"] = json!("sans-serif");
        element["font_weight"] = json!("normal");
        element["font_style"] = json!("normal");
        element["text_decoration"] = json!("");
        element["font_size"] = json!(self.random.of(&[12.0, 16.0, 20.0, 7.5, 13.3]));
        for _ in 0..self.random.below(3) {
            let r = &mut self.random;
            let (field, value) = match r.below(15) {
                0 => ("font_family", *r.of(&["Helvetica", "Font 9", "Times New Roman", "It's", "A, B"])),
                1 => ("font_weight", *r.of(&["bold", "300"])),
                2 => ("font_style", "italic"),
                3 => ("text_decoration", *r.of(&["underline", "line-through", "line-through underline"])),
                4 => ("text_transform", *r.of(&["uppercase", "capitalize"])),
                5 => ("font_variant", "small-caps"),
                6 => ("baseline_shift", *r.of(&["super", "sub", "3pt"])),
                7 => ("line_height", *r.of(&["14pt", "22.5pt"])),
                8 => ("letter_spacing", "0.1em"),
                9 => ("xml_lang", "de"),
                10 => ("rotate", *r.of(&["10", "10 20"])),
                11 => ("horizontal_scale", "80"),
                12 => ("vertical_scale", "120"),
                13 => ("kerning", "Auto"),
                _ => ("aa_mode", "Crisp"),
            };
            element[field] = json!(value);
        }
        if self.random.chance(15) {
            element["text_anchor"] = json!(self.random.of(&["middle", "end"]));
        }
        element["fill"] =
            if self.random.chance(70) { json!({"color": self.color(), "opacity": 1.0}) } else { self.fill() };
        element["stroke"] = if self.random.chance(80) { Value::Null } else { self.stroke() };
    }

    /// A random element with all that is in it.
    pub fn element(&mut self, depth: usize) -> Value {
        self.room -= 1;
        let which = self.random.below(100);
        let common = self.common(depth);
        let (kind, mut e) = match which {
            0..=19 => ("Rect", self.rect()),
            20..=27 => ("Ellipse", self.ellipse()),
            28..=34 => ("Line", self.line()),
            35..=44 => {
                let mut e = json!({"points": self.points()});
                self.paint(&mut e);
                (if which < 40 { "Polyline" } else { "Polygon" }, e)
            }
            45..=57 => ("Path", self.path()),
            58..=66 => {
                let mut e = json!({"x": self.number(), "y": self.number(), "width": 0.0, "height": 0.0});
                if self.random.chance(30) {
                    e["width"] = json!(80.0);
                    e["height"] = json!(50.5);
                }
                self.text(&mut e);
                ("Text", e)
            }
            67..=69 => {
                let mut e = json!({"d": self.commands(), "start_offset": *self.random.of(&[0.0, 0.25, 0.1])});
                self.text(&mut e);
                ("TextPath", e)
            }
            70..=84 => {
                let children = self.children(depth);
                let (isolated, knockout) = (self.random.chance(8), self.random.chance(8));
                (
                    "Group",
                    json!({
                        "children": children, "isolated_blending": isolated, "knockout_group": knockout
                    }),
                )
            }
            _ => ("Live", self.live(depth)),
        };
        e["common"] = common;
        if kind == "Path" && self.random.chance(8) {
            e["common"]["tool_origin"] = json!("blob_brush");
        }
        json!({kind: e})
    }

    fn rect(&mut self) -> Value {
        let round = self.random.chance(25);
        let mut e = json!({
            "x": self.number(), "y": self.number(), "width": self.length(), "height": self.length(),
            "rx": if round { 3.0 } else { 0.0 },
            "ry": if round { self.random.below(5) as f64 } else { 0.0 }
        });
        self.paint(&mut e);
        e
    }

    fn ellipse(&mut self) -> Value {
        let r = self.length();
        let mut e = json!({
            "cx": self.number(), "cy": self.number(), "rx": r,
            "ry": if self.random.chance(50) { r } else { self.length() }
        });
        self.paint(&mut e);
        e
    }

    fn line(&mut self) -> Value {
        let mut e = json!({
            "x1": self.number(), "y1": self.number(), "x2": self.number(), "y2": self.number(),
            "stroke": self.stroke(), "width_points": self.width_points()
        });
        if self.random.chance(12) && !e["stroke"].is_null() {
            e["stroke_gradient"] = self.gradient();
        }
        e
    }

    fn path(&mut self) -> Value {
        let mut e = json!({"d": self.commands(), "width_points": self.width_points()});
        self.paint(&mut e);
        if self.random.chance(25) {
            e["fill_rule"] = json!("evenodd");
        }
        if self.random.chance(12) {
            e["stroke_brush"] = json!("default_brushes/flat");
            if self.random.chance(40) {
                e["stroke_brush_overrides"] = json!("{\"size\":3}");
            }
        }
        e
    }

    /// The five live kinds (LIVE.md).
    fn live(&mut self, depth: usize) -> Value {
        let mut own_paint = true;
        let mut e = match self.random.below(10) {
            0..=2 => {
                let n = 1 + self.random.below(3);
                let operation = *self.random.of(&["union", "subtract_front", "intersection", "exclude"]);
                let operands: Vec<Value> = (0..n).map(|_| self.element(depth + 1)).collect();
                json!({
                    "kind": "compound_shape", "operation": operation, "operands": operands, "fill": null, "stroke": null
                })
            }
            3..=6 => {
                let known = self.random.chance(85) && !self.ids.is_empty();
                let target = if known { self.random.of(&self.ids).clone() } else { "nowhere".into() };
                let mut e = json!({"kind": "reference", "target": target});
                if self.random.chance(25) {
                    let t = self.transform();
                    if !t.is_null() {
                        e["transform"] = t;
                    }
                }
                own_paint = self.random.chance(35);
                e
            }
            7 => json!({
                "kind": "generated",
                "concept_id": self.random.of(&["star", "regular_polygon", "gear", "spiral", "nothing"]),
                "params": {"sides": 5, "radius": 20.5, "points": 5, "outer": 30, "inner": 10}
            }),
            8 => {
                let matrix = loop {
                    let t = self.transform();
                    if !t.is_null() {
                        break t;
                    }
                };
                own_paint = false;
                json!({
                    "kind": "transformed", "child": self.element(depth + 1), "matrix": matrix,
                    "scale_strokes": self.random.chance(50)
                })
            }
            _ => {
                let from = self.ids.last().cloned().unwrap_or("nowhere".into());
                json!({
                    "kind": "recorded", "inputs": [from.clone()],
                    "ops": [{"op": "copy", "params": {"from": [from], "dx": 5.0, "dy": 0.0}, "targets": []}]
                })
            }
        };
        if own_paint {
            let compound = e["kind"] == "compound_shape";
            let fill = self.fill();
            if !fill.is_null() || compound {
                e["fill"] = fill;
            }
            let stroke = self.stroke();
            if !stroke.is_null() || compound {
                e["stroke"] = stroke;
            }
        }
        e
    }

    fn children(&mut self, depth: usize) -> Vec<Value> {
        let wanted = if depth == 0 { 1 + self.random.below(5) } else { self.random.below(4) };
        let mut children = vec![];
        for _ in 0..wanted {
            if self.room <= 0 || depth > 4 {
                break;
            }
            children.push(self.element(depth + 1));
        }
        children
    }

    fn layer(&mut self, depth: usize) -> Value {
        let mut l = json!({
            "children": self.children(depth), "common": self.common(1),
            "isolated_blending": self.random.chance(5), "knockout_group": self.random.chance(5)
        });
        if self.random.chance(60) {
            l["common"]["name"] = json!(self.random.of(&NAMES));
        }
        if self.random.chance(75) {
            l["common"]["transform"] = Value::Null;
            l["common"]["locked"] = json!(false);
            l["common"]["visibility"] = json!("Preview");
        }
        if self.random.chance(20) {
            l["color"] = json!("#ff8800");
        }
        // Goes by what the layer holds and not by chance, so that the drawings
        // behind the seeds stay as they are.
        if l["children"].as_array().unwrap().len() % 3 == 2 {
            l["prints"] = json!(false);
        }
        if depth < 2 && self.random.chance(12) {
            let inner = self.layer(depth + 1);
            l["children"].as_array_mut().unwrap().push(inner);
        }
        json!({"Layer": l})
    }

    // ---- the whole ----------------------------------------------------------------

    /// A drawing: layers, masters, artboards, and the settings as operations.
    pub fn drawing(&mut self) -> Value {
        let mut symbols = vec![];
        if self.random.chance(30) {
            for _ in 0..1 + self.random.below(2) {
                let id = self.new_id();
                let mut master = self.element(2);
                body_mut(&mut master)["common"]["id"] = json!(id);
                self.ids.push(id);
                symbols.push(master);
            }
        }
        let layer_count = if self.random.chance(60) { 1 } else { 1 + self.random.below(3) };
        let layers: Vec<Value> = (0..layer_count).map(|_| self.layer(0)).collect();
        let board_count = if self.random.chance(70) { 1 } else { 1 + self.random.below(3) };
        let artboards: Vec<Value> = (0..board_count).map(|i| self.artboard(i)).collect();
        let mut settings = vec![];
        if self.random.chance(25) {
            for _ in 0..1 + self.random.below(3) {
                settings.push(self.setting());
            }
        }
        json!({
            "layers": layers, "symbols": symbols, "selected_layer": self.random.below(layer_count), "selection": [],
            "artboards": artboards, "settings": settings
        })
    }

    fn artboard(&mut self, i: usize) -> Value {
        json!({
            "id": format!("board{i:03}"), "name": *self.random.of(&["Artboard 1", "Page", "é & \"b\""]),
            "x": self.number(), "y": self.number(), "width": 100.0 + self.length(), "height": 200.5,
            "fill": *self.random.of(&["transparent", "transparent", "#ff0000"]),
            "show_center_mark": self.random.chance(10), "show_cross_hairs": self.random.chance(10),
            "show_video_safe_areas": self.random.chance(10),
            "video_ruler_pixel_aspect_ratio": *self.random.of(&[1.0, 1.0, 1.5])
        })
    }

    /// The operation that changes one field of the document's or the printer's settings.
    pub fn setting(&mut self) -> Value {
        let length = json!(self.length() + 1.0);
        let on = json!(self.random.chance(50));
        let which = self.random.below(30);
        let mut ink = |field: &str, value: Value| {
            let index = self.random.below(4);
            json!({"op": "set_output_ink_field", "index": index, "field": field, "value": value})
        };
        let (group, field, value) = match which {
            0 => ("document_setup", "bleed_top", length),
            1 => ("document_setup", "bleed_uniform", on),
            2 => ("document_setup", "grid_size", length),
            3 => ("document_setup", "grid_color", json!("#ff0000")),
            4 => ("document_setup", "page_isolated_blending", on),
            5 => ("document_setup", "page_knockout_group", on),
            6 => ("document_setup", "transparency_flattener_preset", json!("high_resolution")),
            7 => ("print_preferences", "copies", json!(3)),
            8 => ("print_preferences", "printer_name", json!("P & \"Q\"")),
            9 => ("print_preferences", "artboard_range", json!("1-3, 5")),
            10 => ("print_preferences", "media_size", json!("a4")),
            11 => ("print_preferences", "scaling_mode", json!("custom")),
            12 => ("print_preferences", "custom_scale", length),
            13 => ("marks_and_bleed", "trim_mark_weight", length),
            14 => ("marks_and_bleed", "bleed_left", length),
            15 => ("output", "mode", json!("separations")),
            16 => return ink("angle", length),
            17 => return ink("print", json!(false)),
            18 => ("graphics", "flatness", length),
            19 => ("color_management", "printer_profile", json!("p")),
            20 => ("advanced", "print_as_bitmap", on),
            21 => ("artboard_options", "fade_region_outside_artboard", on),
            22 => ("artboard_options", "update_while_dragging", on),
            23 => ("print_preferences", "orientation", json!("landscape")),
            24 => ("output", "printer_resolution", json!("100 lpi")),
            25 => ("color_management", "rendering_intent", json!("perceptual")),
            26 => ("graphics", "font_download", json!("none")),
            27 => return json!({"op": "set_output_ink_field", "index": 1, "field": "dot_shape", "value": "ellipse"}),
            28 => ("print_preferences", "auto_rotate", on),
            _ => ("document_setup", "simulate_colored_paper", on),
        };
        json!({"op": format!("set_{group}_field"), "field": field, "value": value})
    }
}

/// The fields of an element written as `{"Rect": {...}}`.
pub fn body(element: &Value) -> (&String, &Value) {
    element.as_object().and_then(|o| o.iter().next()).expect("an element has one key, its kind")
}
pub fn body_mut(element: &mut Value) -> &mut Value {
    element.as_object_mut().and_then(|o| o.values_mut().next()).expect("an element has one key, its kind")
}
