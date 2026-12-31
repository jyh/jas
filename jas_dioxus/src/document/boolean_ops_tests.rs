//! Tests of the nine operations and of making a compound shape, by the
//! examples and tables of specification/BOOLEAN.md. Where the outlines run has
//! its own tests in `algorithms/outline_boolean_tests.rs`.
use super::*;
use crate::document::controller::Controller;
use crate::document::model::Model;

const RED: Color = Color::Rgb { r: 1.0, g: 0.0, b: 0.0, a: 1.0 };
const BLUE: Color = Color::Rgb { r: 0.0, g: 0.0, b: 1.0, a: 1.0 };
const K: f64 = 0.5522847498307933;

fn fill(c: Color) -> Option<Fill> {
    Some(Fill::new(c))
}
fn rect(x: f64, y: f64, w: f64, h: f64) -> Element {
    Element::Rect(RectElem {
        x, y, width: w, height: h, rx: 0.0, ry: 0.0, fill: fill(RED), stroke: None,
        common: CommonProps::default(), fill_gradient: None, stroke_gradient: None,
    })
}
fn disc(cx: f64, cy: f64, r: f64) -> Element {
    Element::Ellipse(EllipseElem {
        cx, cy, rx: r, ry: r, fill: fill(BLUE), stroke: None,
        common: CommonProps::default(), fill_gradient: None, stroke_gradient: None,
    })
}
fn polygon(points: &[Pt]) -> Element {
    Element::Polygon(PolygonElem {
        points: points.to_vec(), fill: fill(RED), stroke: None,
        common: CommonProps::default(), fill_gradient: None, stroke_gradient: None,
    })
}
fn polyline(points: &[Pt]) -> Element {
    Element::Polyline(PolylineElem {
        points: points.to_vec(), fill: fill(RED), stroke: None,
        common: CommonProps::default(), fill_gradient: None, stroke_gradient: None,
    })
}
fn line(x1: f64, y1: f64, x2: f64, y2: f64) -> Element {
    Element::Line(LineElem {
        x1, y1, x2, y2, stroke: Some(Stroke::new(RED, 2.0)), width_points: vec![],
        common: CommonProps::default(), stroke_gradient: None,
    })
}
fn text() -> Element {
    Element::Text(TextElem::from_string(0.0, 0.0, "hello", "sans-serif", 12.0, "normal", "normal", "none", 0.0, 0.0, fill(RED), None, CommonProps::default()))
}
/// A path without a fill, with a stroke.
fn pen(d: Vec<PathCommand>) -> Element {
    path_of(d, None)
}
fn path_of(d: Vec<PathCommand>, fill: Option<Fill>) -> Element {
    let Element::Path(p) = path(d, FillRule::NonZero) else { unreachable!() };
    Element::Path(PathElem { fill, stroke: Some(Stroke::new(BLUE, 1.0)), ..p })
}
fn m(x: f64, y: f64) -> PathCommand {
    PathCommand::MoveTo { x, y }
}
fn l(x: f64, y: f64) -> PathCommand {
    PathCommand::LineTo { x, y }
}
fn c(x1: f64, y1: f64, x2: f64, y2: f64, x: f64, y: f64) -> PathCommand {
    PathCommand::CurveTo { x1, y1, x2, y2, x, y }
}
const Z: PathCommand = PathCommand::ClosePath;

fn group(children: Vec<Element>) -> Element {
    Element::Group(GroupElem {
        children: children.into_iter().map(Rc::new).collect(), common: CommonProps::default(),
        isolated_blending: false, knockout_group: false,
    })
}
fn with(mut e: Element, set: impl FnOnce(&mut CommonProps)) -> Element {
    set(e.common_mut());
    e
}
fn id(e: Element, id: &str) -> Element {
    with(e, |c| c.id = Some(id.into()))
}
fn locked(e: Element) -> Element {
    with(e, |c| c.locked = true)
}
fn under(e: Element, a: f64, d: f64, x: f64, y: f64) -> Element {
    with(e, |c| c.transform = Some(Transform { a, b: 0.0, c: 0.0, d, e: x, f: y }))
}
fn doc(children: Vec<Element>, chosen: &[usize]) -> Document {
    let mut d = Document { selection: chosen.iter().map(|k| ElementSelection::all(vec![0, *k])).collect(), ..Document::default() };
    *d.layers[0].children_mut().unwrap() = children.into_iter().map(Rc::new).collect();
    d
}
fn kids(d: &Document) -> Vec<Element> {
    d.layers[0].children().unwrap().iter().map(|e| (**e).clone()).collect()
}

/// A number with at most four digits after the point.
fn n(x: f64) -> String {
    let x = (x * 1e4).round() / 1e4;
    format!("{}", if x == 0.0 { 0.0 } else { x })
}
fn pt(p: Pt) -> String {
    format!("{},{}", n(p.0), n(p.1))
}
fn show_d(d: &[PathCommand]) -> String {
    let one = |c: &PathCommand| match *c {
        PathCommand::MoveTo { x, y } => format!("M{}", pt((x, y))),
        PathCommand::LineTo { x, y } => format!("L{}", pt((x, y))),
        PathCommand::CurveTo { x1, y1, x2, y2, x, y } => format!("C{} {} {}", pt((x1, y1)), pt((x2, y2)), pt((x, y))),
        PathCommand::ClosePath => "Z".into(),
        ref c => format!("{c:?}"),
    };
    d.iter().map(one).collect::<Vec<_>>().join(" ")
}
/// An element in short: its type and numbers, then `#id` when it has one.
fn show(e: &Element) -> String {
    let what = match e {
        Element::Rect(r) => format!("rect {} {}x{}", pt((r.x, r.y)), n(r.width), n(r.height)),
        Element::Ellipse(e) => format!("disc {} {}", pt((e.cx, e.cy)), n(e.rx)),
        Element::Line(l) => format!("line {} {}", pt((l.x1, l.y1)), pt((l.x2, l.y2))),
        Element::Polygon(p) => format!("polygon {}", p.points.iter().map(|p| pt(*p)).collect::<Vec<_>>().join(" ")),
        Element::Polyline(p) => format!("polyline {}", p.points.iter().map(|p| pt(*p)).collect::<Vec<_>>().join(" ")),
        Element::Path(p) => format!("path {}", show_d(&p.d)),
        Element::Text(_) => "text".into(),
        Element::Group(g) => format!("({})", g.children.iter().map(|c| show(c)).collect::<Vec<_>>().join("; ")),
        Element::Live(LiveVariant::CompoundShape(c)) => format!("compound({})", c.operands.iter().map(|c| show(c)).collect::<Vec<_>>().join("; ")),
        Element::Live(LiveVariant::Reference(r)) => format!("instance of {}", r.target.0),
        e => format!("{e:?}"),
    };
    e.common().id.as_ref().map_or(what.clone(), |id| format!("{what} #{id}"))
}

struct After {
    doc: Document,
    changed: bool,
    told: Option<Told>,
}
impl After {
    fn shown(&self) -> Vec<String> {
        kids(&self.doc).iter().map(show).collect()
    }
    fn chosen(&self) -> Vec<usize> {
        self.doc.selection.iter().map(|s| { assert_eq!(s.path.len(), 2); s.path[1] }).collect()
    }
    fn only(&self) -> Element {
        let k = kids(&self.doc);
        assert_eq!(k.len(), 1, "{:?}", self.shown());
        k.into_iter().next().unwrap()
    }
}

fn run_with(d: Document, op: &str, options: BooleanOptions) -> After {
    let mut count = 0;
    let mut mint = || { count += 1; format!("new{count}") };
    let out = operate(&d, op, &options, &mut mint);
    After { changed: out.edit.is_some(), told: out.told, doc: out.edit.map_or(d, |e| e.0) }
}
fn run_doc(d: Document, op: &str) -> After {
    run_with(d, op, BooleanOptions::default())
}
/// The operation on these elements, all of them selected.
fn run(op: &str, children: Vec<Element>) -> After {
    let all: Vec<usize> = (0..children.len()).collect();
    run_doc(doc(children, &all), op)
}

#[track_caller]
fn assert_shown(a: &After, want: &[&str]) {
    assert_eq!(a.shown(), want);
}

/// How many sides the outline of a path or polygon has, and its anchors.
fn anchors(e: &Element) -> Vec<Pt> {
    let rings = match e {
        Element::Path(p) => Outline::from_path(&p.d, p.fill_rule.into()),
        Element::Polygon(p) => Outline::from_points(&p.points, crate::algorithms::boolean::PolyFillRule::EvenOdd),
        e => panic!("{}", show(e)),
    };
    rings.sides().map(|s| s.a).collect()
}
#[track_caller]
fn assert_anchors(e: &Element, want: &[Pt]) {
    let got = anchors(e);
    let has = |all: &[Pt], p: &Pt| all.iter().any(|q| dist(*p, *q) < 1e-4);
    assert!(got.len() == want.len() && got.iter().all(|p| has(want, p)) && want.iter().all(|p| has(&got, p)), "{got:?} is not {want:?}");
}

const SHAPE_OPS: [&str; 9] =
    ["union", "intersection", "exclude", "subtract_front", "subtract_back", "crop", "divide", "trim", "merge"];

// -- which elements take part ----------------------------------------------

#[test]
fn nothing_happens_without_two_elements_of_one_parent() {
    for op in SHAPE_OPS {
        let pair = || vec![rect(0.0, 0.0, 10.0, 10.0), group(vec![rect(5.0, 5.0, 10.0, 10.0)])];
        let mut cases = vec![doc(pair(), &[]), doc(pair(), &[0]), doc(pair(), &[0, 7])];
        // Different parents; a group with its own member; the layers themselves.
        for paths in [vec![vec![0, 0], vec![0, 1, 0]], vec![vec![0, 1], vec![0, 1, 0]], vec![vec![0], vec![1]]] {
            let mut d = doc(pair(), &[]);
            d.layers.push(d.layers[0].clone());
            d.selection = paths.into_iter().map(ElementSelection::all).collect();
            cases.push(d);
        }
        for d in cases {
            let a = run_doc(d, op);
            assert!(!a.changed && a.told.is_none(), "{op}");
        }
    }
}

#[test]
fn an_unknown_operation_does_nothing() {
    assert!(!run("outline", vec![rect(0.0, 0.0, 10.0, 10.0), rect(5.0, 5.0, 10.0, 10.0)]).changed);
}

#[test]
fn the_table_of_what_counts_as_what() {
    // Under each a big disc; Subtract Back takes a shape away whole, leaves
    // nothing of a line inside, and passes over all else.
    let open = vec![m(0.0, 0.0), l(10.0, 0.0), l(10.0, 10.0)];
    let closed = vec![m(0.0, 0.0), l(10.0, 0.0), l(10.0, 10.0), Z];
    let nearly = vec![m(0.0, 0.0), l(10.0, 0.0), l(10.0, 10.0), l(0.005, 0.0)];
    let not_quite = vec![m(0.0, 0.0), l(10.0, 0.0), l(10.0, 10.0), l(0.02, 0.0)];
    let polyline = |points: Vec<Pt>, fill: Option<Fill>| Element::Polyline(PolylineElem {
        points, fill, stroke: Some(Stroke::new(RED, 1.0)), common: CommonProps::default(), fill_gradient: None, stroke_gradient: None,
    });
    let three = || vec![(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)];
    let cases: Vec<(Element, &str)> = vec![
        (rect(0.0, 0.0, 5.0, 5.0), "shape"),
        (disc(0.0, 0.0, 5.0), "shape"),
        (path_of(open.clone(), fill(RED)), "shape"),
        (pen(closed.clone()), "shape"),
        (pen(nearly), "shape"),
        (pen(not_quite), "line"),
        (pen(open.clone()), "line"),
        (pen([closed.clone(), open].concat()), "line"),
        (pen(vec![m(0.0, 0.0), l(10.0, 0.0), Z]), "line"),
        (polyline(three(), fill(RED)), "shape"),
        (polyline(three(), None), "line"),
        (polyline([three(), vec![(0.0, 0.009)]].concat(), None), "shape"),
        (polyline([three(), vec![(0.0, 0.02)]].concat(), None), "line"),
        (line(0.0, 0.0, 5.0, 5.0), "line"),
        (text(), "text"),
        (locked(rect(0.0, 0.0, 5.0, 5.0)), "locked"),
        (rect(0.0, 0.0, 0.0, 5.0), "nothing"),
        (group(vec![]), "nothing"),
        (group(vec![rect(0.0, 0.0, 5.0, 5.0), text()]), "shape"),
        (group(vec![line(0.0, 0.0, 5.0, 5.0)]), "line"),
    ];
    for (e, what) in cases {
        // As the cutter it says itself what it is.
        let a = run("subtract_front", vec![disc(0.0, 0.0, 50.0), e.clone()]);
        let want = match what {
            "shape" => None,
            other => Some(Told::CannotCut(match other { "text" => "text", "line" => "line", "locked" => "locked", _ => "nothing" })),
        };
        let told = a.told.filter(|t| matches!(t, Told::CannotCut(_)));
        assert_eq!((a.changed, told), (what == "shape", want), "{what}: {}", show(&e));
        // Under a big disc it goes, unless it takes no part.
        let a = run("subtract_back", vec![disc(0.0, 0.0, 50.0), e.clone()]);
        let gone = matches!(what, "shape" | "line");
        assert_eq!(a.changed, gone, "{what}: {}", show(&e));
        // The text of the group that is used up stays in it.
        let left = usize::from(e.is_group_or_layer() && show(&e).contains("text"));
        assert_eq!(kids(&a.doc).len(), if gone { left } else { 2 }, "{what}: {:?}", a.shown());
    }
}

#[test]
fn an_open_path_with_a_fill_is_closed_by_a_straight_side() {
    let a = run("intersection", vec![
        path_of(vec![m(0.0, 0.0), l(20.0, 0.0), l(20.0, 20.0)], fill(RED)),
        rect(0.0, 0.0, 20.0, 10.0),
    ]);
    assert_shown(&a, &["polygon 0,0 20,0 20,10 10,10"]);
}

#[test]
fn a_text_above_changes_neither_paint_nor_name_and_is_told() {
    let named = |e, name: &str| with(e, |c| c.name = Some(name.into()));
    let a = run("union", vec![rect(0.0, 0.0, 10.0, 10.0), named(rect(5.0, 0.0, 10.0, 10.0), "B"), named(text(), "T")]);
    let k = kids(&a.doc);
    assert_eq!((k.len(), a.told), (2, Some(Told::Texts(1))));
    assert_eq!(k[0].common().name.as_deref(), Some("B"));
    assert_eq!(a.chosen(), [0, 1], "the result and what took no part");
    // Told too when too little is left, and with several in a group.
    let a = run("union", vec![rect(0.0, 0.0, 10.0, 10.0), group(vec![text(), group(vec![text()])])]);
    assert_eq!((a.changed, a.told), (false, Some(Told::Texts(2))));
}

/// A million points is as far as an operation goes. What reaches
/// farther stays as it is, and jas says so.
#[test]
fn what_reaches_too_far_takes_no_part_and_is_told() {
    let (a, b) = (|| rect(0.0, 0.0, 10.0, 10.0), || rect(5.0, 0.0, 10.0, 10.0));
    let sheared = |k: f64| with(disc(0.0, 0.0, 5.0), |c| c.transform = Some(Transform { a: 1.0, b: 0.0, c: k, d: 1.0, e: 0.0, f: 0.0 }));
    for far in [sheared(1e9), rect(0.0, 0.0, 2e6, 5.0), rect(1e17, 0.0, 5e16, 5.0), rect(0.0, 0.0, 1e300, 1e300)] {
        for op in ["union", "intersection", "exclude", "divide", "trim", "merge"] {
            let r = run(op, vec![a(), b(), far.clone()]);
            assert_eq!((r.changed, r.told), (true, Some(Told::Far(1))), "{op}");
            assert!(kids(&r.doc).contains(&far), "{op}");
        }
        let r = run("union", vec![a(), far.clone()]);
        assert_eq!((r.changed, r.told), (false, Some(Told::Far(1))));
        let r = run("subtract_front", vec![a(), far.clone()]);
        assert_eq!((r.changed, r.told), (false, Some(Told::CannotCut("far"))));
    }
    // A line is a line first: Union never speaks of one, and it cannot cut.
    let far_line = || line(0.0, 5.0, 2e6, 5.0);
    for (op, told) in [("divide", Some(Told::Far(1))), ("union", None)] {
        let r = run(op, vec![a(), b(), far_line()]);
        assert_eq!((r.changed, r.told), (true, told), "{op}");
    }
    let r = run("subtract_front", vec![a(), far_line()]);
    assert_eq!((r.changed, r.told), (false, Some(Told::CannotCut("line"))));
    // Up to there it is like any other.
    for near in [sheared(1e5), rect(0.0, 0.0, 9e5, 5.0)] {
        let r = run("union", vec![a(), near]);
        assert_eq!((r.changed, r.told), (true, None));
    }
}

#[test]
fn a_line_that_union_leaves_alone_is_not_told() {
    let a = run("union", vec![rect(0.0, 0.0, 10.0, 10.0), line(0.0, 5.0, 90.0, 5.0), rect(5.0, 0.0, 10.0, 10.0)]);
    assert_eq!(a.told, None);
    assert_shown(&a, &["polygon 0,0 5,0 10,0 15,0 15,10 10,10 5,10 0,10", "line 0,5 90,5"]);
}

#[test]
fn the_reason_of_a_group_that_cannot_cut_is_its_undermost_members() {
    let told = |members| run("subtract_front", vec![rect(0.0, 0.0, 9.0, 9.0), rect(5.0, 0.0, 9.0, 9.0), group(members)]).told;
    assert_eq!(told(vec![line(0.0, 0.0, 9.0, 9.0), text()]), Some(Told::CannotCut("line")));
    assert_eq!(told(vec![text(), line(0.0, 0.0, 9.0, 9.0)]), Some(Told::CannotCut("text")));
    assert_eq!(told(vec![group(vec![locked(rect(0.0, 0.0, 9.0, 9.0))])]), Some(Told::CannotCut("locked")));
    assert_eq!(told(vec![]), Some(Told::CannotCut("nothing")));
}

#[test]
fn what_stands_in_a_locked_group_is_locked() {
    let mut d = doc(vec![locked(group(vec![rect(0.0, 0.0, 9.0, 9.0), rect(5.0, 0.0, 9.0, 9.0)]))], &[]);
    d.selection = vec![ElementSelection::all(vec![0, 0, 0]), ElementSelection::all(vec![0, 0, 1])];
    for op in SHAPE_OPS {
        assert!(!run_doc(d.clone(), op).changed, "{op}");
    }
    assert_eq!(run_doc(d, "crop").told, Some(Told::CannotCut("locked")));
}

#[test]
fn a_shape_with_a_number_that_is_not_finite_takes_no_part() {
    for op in SHAPE_OPS {
        let a = run(op, vec![rect(0.0, 0.0, f64::NAN, 9.0), rect(5.0, 0.0, 9.0, 9.0)]);
        assert!(!a.changed, "{op}: {:?}", a.shown());
        let a = run(op, vec![rect(0.0, 0.0, f64::INFINITY, 9.0), rect(5.0, 0.0, 9.0, 9.0), rect(0.0, 0.0, 9.0, 9.0)]);
        assert!(show(&kids(&a.doc)[0]).starts_with("rect 0,0 inf"), "{op}: {:?}", a.shown());
    }
}

// -- groups ----------------------------------------------------------------

#[test]
fn a_group_of_a_rect_and_a_text_cut_by_a_disc() {
    let a = run("subtract_front", vec![id(group(vec![rect(0.0, 0.0, 10.0, 10.0), text()]), "g"), disc(10.0, 10.0, 4.0)]);
    let shown = a.shown();
    // The text lay on the rect and lies on what is left of it.
    assert_eq!(shown.len(), 2);
    assert_eq!(shown[1], "(text) #g");
    assert!(shown[0].starts_with("path"), "{shown:?}");
    assert_anchors(&kids(&a.doc)[0], &[(0.0, 0.0), (10.0, 0.0), (10.0, 6.0), (6.0, 10.0), (0.0, 10.0)]);
    assert_eq!((a.chosen(), a.told), (vec![0, 1], Some(Told::Texts(1))));
}

#[test]
fn the_lines_of_a_group_are_cut_each_by_itself_and_stay_in_it() {
    let g = group(vec![rect(20.0, 0.0, 10.0, 10.0), line(0.0, 5.0, 40.0, 5.0), group(vec![line(0.0, 7.0, 8.0, 7.0)])]);
    let a = run("subtract_front", vec![g, rect(0.0, 0.0, 10.0, 10.0)]);
    // The rect of the group is not touched, so it stays where it is; its own
    // group's line is cut, and the inner group emptied.
    assert_shown(&a, &["(rect 20,0 10x10; line 10,5 40,5)"]);
    // A cutter group's shapes are gone, its lines stay whole.
    let g = group(vec![rect(20.0, 0.0, 10.0, 10.0), line(0.0, 5.0, 40.0, 5.0)]);
    let a = run("subtract_front", vec![rect(15.0, 0.0, 10.0, 10.0), g]);
    assert_shown(&a, &["polygon 15,0 20,0 20,10 15,10", "(line 0,5 40,5)"]);
}

#[test]
fn a_group_is_the_union_of_its_shapes() {
    let g = group(vec![rect(0.0, 0.0, 20.0, 10.0), rect(10.0, 0.0, 20.0, 10.0)]);
    let a = run("intersection", vec![g, rect(5.0, 0.0, 20.0, 10.0)]);
    assert_eq!(kids(&a.doc).len(), 1);
    // Its own seams at 10 and 20 are anchors of leaves that lie on the outline.
    assert_anchors(&a.only(), &[(5.0, 0.0), (10.0, 0.0), (20.0, 0.0), (25.0, 0.0), (25.0, 10.0), (20.0, 10.0), (10.0, 10.0), (5.0, 10.0)]);
}

// -- the results and their order -------------------------------------------

#[test]
fn a_rect_a_text_and_a_disc_trimmed() {
    let a = run("trim", vec![rect(0.0, 0.0, 10.0, 10.0), text(), disc(10.0, 10.0, 4.0)]);
    let shown = a.shown();
    assert!(shown[0].starts_with("path"), "{shown:?}");
    assert_eq!(shown[1..], ["text", "disc 10,10 4"]);
    assert_eq!(a.chosen(), [0, 1, 2]);
}

#[test]
fn the_results_stand_where_the_undermost_stood_and_all_else_keeps_its_order() {
    let d = doc(vec![
        rect(50.0, 0.0, 1.0, 1.0), rect(0.0, 0.0, 10.0, 10.0), rect(60.0, 0.0, 1.0, 1.0), rect(5.0, 0.0, 10.0, 10.0),
        rect(70.0, 0.0, 1.0, 1.0),
    ], &[3, 1]);
    let a = run_doc(d, "union");
    assert_shown(&a, &["rect 50,0 1x1", "polygon 0,0 5,0 10,0 15,0 15,10 10,10 5,10 0,10", "rect 60,0 1x1", "rect 70,0 1x1"]);
    assert_eq!(a.chosen(), [1]);
}

#[test]
fn the_order_of_the_selection_says_nothing() {
    for op in SHAPE_OPS {
        let make = || vec![id(rect(0.0, 0.0, 10.0, 10.0), "a"), line(-5.0, 3.0, 40.0, 3.0), disc(10.0, 10.0, 7.0), rect(3.0, 3.0, 20.0, 2.0)];
        let one = run_doc(doc(make(), &[0, 1, 2, 3]), op);
        for order in [[3, 2, 1, 0], [2, 0, 3, 1]] {
            let other = run_doc(doc(make(), &order), op);
            assert_eq!((kids(&one.doc), one.chosen()), (kids(&other.doc), other.chosen()), "{op}");
        }
    }
}

#[test]
fn each_operation_on_two_rects_and_the_strip_they_share() {
    let of = |op| run(op, vec![id(rect(0.0, 0.0, 30.0, 10.0), "a"), id(rect(20.0, 0.0, 30.0, 10.0), "b")]);
    assert_shown(&of("union"), &["polygon 0,0 20,0 30,0 50,0 50,10 30,10 20,10 0,10 #new1"]);
    assert_shown(&of("intersection"), &["polygon 20,0 30,0 30,10 20,10 #new1"]);
    assert_shown(&of("exclude"), &["path M0,0 L20,0 L20,10 L0,10 Z M30,0 L50,0 L50,10 L30,10 Z #new1"]);
    assert_shown(&of("subtract_front"), &["polygon 0,0 20,0 20,10 0,10 #a"]);
    assert_shown(&of("subtract_back"), &["polygon 30,0 50,0 50,10 30,10 #b"]);
    assert_shown(&of("crop"), &["polygon 20,0 30,0 30,10 20,10 #a"]);
    assert_shown(&of("trim"), &["polygon 0,0 20,0 20,10 0,10 #a", "rect 20,0 30x10 #b"]);
    assert_shown(&of("merge"), &["polygon 0,0 20,0 30,0 50,0 50,10 30,10 20,10 0,10 #new1"]);
    // A ∩ B is B's, A − B is A's, B − A is B's: B has two regions, A one. Each
    // stands where its operand stood.
    assert_shown(&of("divide"), &["polygon 0,0 20,0 20,10 0,10 #a", "polygon 20,0 30,0 30,10 20,10 #new1", "polygon 30,0 50,0 50,10 30,10 #new2"]);
}

#[test]
fn exclude_is_an_odd_number() {
    let a = run("exclude", vec![rect(0.0, 0.0, 10.0, 10.0), rect(0.0, 0.0, 10.0, 10.0), rect(0.0, 0.0, 10.0, 10.0)]);
    assert_shown(&a, &["rect 0,0 10x10"]);
    let a = run("exclude", vec![rect(0.0, 0.0, 10.0, 10.0), rect(0.0, 0.0, 10.0, 10.0)]);
    assert!(a.changed && a.shown().is_empty(), "both are gone and nothing is left");
}

#[test]
fn an_empty_result_is_left_out() {
    let a = run("intersection", vec![rect(0.0, 0.0, 10.0, 10.0), rect(20.0, 0.0, 10.0, 10.0)]);
    assert!(a.changed && a.shown().is_empty() && a.chosen().is_empty());
    let a = run("trim", vec![rect(2.0, 2.0, 5.0, 5.0), rect(0.0, 0.0, 10.0, 10.0)]);
    assert_shown(&a, &["rect 0,0 10x10"]);
}

#[test]
fn a_shape_in_front_of_all_leaves_a_hole() {
    let a = run("subtract_front", vec![rect(0.0, 0.0, 30.0, 30.0), rect(10.0, 10.0, 10.0, 10.0)]);
    assert_shown(&a, &["path M0,0 L30,0 L30,30 L0,30 Z M10,10 L20,10 L20,20 L10,20 Z"]);
    let Element::Path(p) = a.only() else { unreachable!() };
    assert_eq!(p.fill_rule, FillRule::EvenOdd);
}

// -- Merge -----------------------------------------------------------------

#[test]
fn merge_unites_those_of_one_fill_though_they_do_not_touch() {
    let mut top = rect(40.0, 0.0, 10.0, 10.0);
    if let Element::Rect(r) = &mut top {
        r.stroke = Some(Stroke::new(BLUE, 3.0));
        r.fill = Some(Fill { opacity: 0.5, ..Fill::new(RED) });
    }
    let a = run("merge", vec![rect(0.0, 0.0, 10.0, 10.0), disc(30.0, 5.0, 4.0), top, line(0.0, 50.0, 9.0, 50.0)]);
    let k = kids(&a.doc);
    assert_shown(&a, &["path M0,0 L10,0 L10,10 L0,10 Z M40,0 L50,0 L50,10 L40,10 Z", "disc 30,5 4", "line 0,50 9,50"]);
    assert_eq!(k[0].fill().map(|f| f.opacity), Some(1.0), "the undermost's fill with its opacity");
    assert_eq!(k[0].stroke().map(|s| s.width), Some(3.0), "the topmost's stroke");
}

#[test]
fn what_has_no_fill_joins_nothing_in_merge() {
    let bare = |x| with_fill(&rect(x, 0.0, 10.0, 10.0), None);
    let a = run("merge", vec![bare(0.0), bare(20.0)]);
    assert_shown(&a, &["rect 0,0 10x10", "rect 20,0 10x10"]);
}

// -- Divide ----------------------------------------------------------------

#[test]
fn divide_gives_the_list_in_its_order_and_new_ids_where_an_operand_has_several() {
    let a = run("divide", vec![rect(0.0, 0.0, 30.0, 10.0), rect(10.0, 0.0, 10.0, 10.0)]);
    // B lies in A: B is whole, and what is left of A is one region in two parts.
    assert_shown(&a, &["path M0,0 L10,0 L10,10 L0,10 Z M20,0 L30,0 L30,10 L20,10 Z", "rect 10,0 10x10"]);
    let a = run("divide", vec![rect(0.0, 0.0, 10.0, 30.0), rect(0.0, 10.0, 20.0, 10.0)]);
    assert_shown(&a, &["path M0,0 L10,0 L10,10 L0,10 Z M0,20 L10,20 L10,30 L0,30 Z", "polygon 0,10 10,10 10,20 0,20 #new1", "polygon 10,10 20,10 20,20 10,20 #new2"]);
}

#[test]
fn divide_puts_the_parts_of_a_line_at_the_end_of_the_list() {
    let mut a = run("divide", vec![rect(0.0, 0.0, 10.0, 10.0), line(-5.0, 5.0, 15.0, 5.0)]);
    assert_shown(&a, &["rect 0,0 10x10", "path M-5,5 L0,5 M10,5 L15,5 #new1", "line 0,5 10,5 #new2"]);
    assert_eq!(a.chosen(), [0, 1, 2]);
    // A shape above it takes what it covers.
    a = run("divide", vec![rect(0.0, 0.0, 10.0, 10.0), line(-5.0, 5.0, 15.0, 5.0), rect(-9.0, 0.0, 14.0, 10.0)]);
    let shown = a.shown();
    assert!(shown.iter().any(|s| s.starts_with("line 5,5 10,5")) && shown.iter().any(|s| s.starts_with("line 10,5 15,5")), "{shown:?}");
}

#[test]
fn divide_leaves_out_the_unpainted_when_asked() {
    let on = BooleanOptions { divide_remove_unpainted: true, ..Default::default() };
    let bare = with_fill(&rect(5.0, 0.0, 10.0, 10.0), None);
    let make = || doc(vec![rect(0.0, 0.0, 10.0, 10.0), bare.clone()], &[0, 1]);
    assert_eq!(run_doc(make(), "divide").shown().len(), 3);
    let a = run_with(make(), "divide", on);
    assert_shown(&a, &["polygon 0,0 5,0 5,10 0,10"]);
}

// -- lines -----------------------------------------------------------------

#[test]
fn the_line_over_the_disc() {
    let under = |op, l: Element| run(op, vec![l, disc(50.0, 50.0, 20.0)]);
    let a = under("subtract_front", line(0.0, 50.0, 100.0, 50.0));
    assert_shown(&a, &["path M0,50 L30,50 M70,50 L100,50"]);
    assert!(a.only().fill().is_none() && a.only().stroke().is_some());
    assert_shown(&under("crop", line(0.0, 50.0, 100.0, 50.0)), &["line 30,50 70,50"]);
    let a = under("subtract_front", pen(vec![m(0.0, 60.0), c(30.0, 0.0, 70.0, 120.0, 100.0, 60.0)]));
    let Element::Path(p) = a.only() else { panic!() };
    let want = [
        m(0.0, 60.0), c(9.391821, 41.216359, 19.763711, 40.073976, 30.502029, 45.527284),
        m(59.283656, 67.719379), c(73.619953, 78.901546, 87.656440, 84.687119, 100.0, 60.0),
    ];
    assert_eq!(show_d(&p.d), show_d(&want));
}

#[test]
fn what_each_operation_leaves_of_a_line() {
    // Two rects above it, sharing 20 to 30; the line runs from -10 to 60.
    let of = |op: &str| {
        let a = run(op, vec![line(-10.0, 5.0, 60.0, 5.0), rect(0.0, 0.0, 30.0, 10.0), rect(20.0, 0.0, 30.0, 10.0)]);
        kids(&a.doc).iter().filter(|e| e.fill().is_none()).map(show).collect::<Vec<_>>()
    };
    assert_eq!(of("union"), ["line -10,5 60,5"]);
    assert_eq!(of("intersection"), ["line 20,5 30,5"]);
    assert_eq!(of("exclude"), ["path M-10,5 L0,5 M20,5 L30,5 M50,5 L60,5"]);
    assert_eq!(of("subtract_front"), ["path M-10,5 L20,5 M50,5 L60,5"]);
    assert_eq!(of("crop"), ["line 20,5 50,5"]);
    for op in ["divide", "trim", "merge"] {
        assert_eq!(of(op), ["path M-10,5 L0,5 M50,5 L60,5"], "{op}");
    }
    let a = run("subtract_back", vec![rect(0.0, 0.0, 30.0, 10.0), line(-10.0, 5.0, 60.0, 5.0)]);
    assert_shown(&a, &["path M-10,5 L0,5 M30,5 L60,5"]);
}

#[test]
fn a_line_that_is_not_cut_stays_the_element_it_is() {
    // Along the rect's upper side, and touching a disc.
    let l = id(line(-5.0, 0.0, 15.0, 0.0), "l");
    for top in [rect(0.0, 0.0, 10.0, 10.0), disc(5.0, 5.0, 5.0)] {
        for op in ["subtract_front", "trim", "merge", "divide"] {
            let a = run(op, vec![l.clone(), top.clone()]);
            assert_eq!(kids(&a.doc)[0], l, "{op}");
        }
    }
}

// -- the type of a result --------------------------------------------------

#[test]
fn an_operand_that_is_not_changed_stays_with_everything_it_wears() {
    let mut round = id(rect(0.0, 0.0, 10.0, 10.0), "r");
    if let Element::Rect(r) = &mut round { (r.rx, r.ry) = (3.0, 3.0) }
    let g = id(group(vec![rect(0.0, 0.0, 10.0, 10.0), text()]), "g");
    for e in [round, g, id(under(disc(5.0, 5.0, 3.0), 2.0, 1.0, 0.0, 0.0), "d")] {
        // Beside the cutter, touching it, and in the cutter with Crop.
        for (op, cutter) in [("subtract_front", rect(50.0, 0.0, 9.0, 9.0)), ("subtract_front", rect(16.0, 0.0, 9.0, 9.0)), ("crop", rect(-5.0, -5.0, 90.0, 90.0))] {
            assert_eq!(kids(&run(op, vec![e.clone(), cutter]).doc), vec![e.clone()], "{op}");
        }
        for op in ["trim", "merge"] {
            let green = with_fill(&rect(0.0, 0.0, 6.0, 6.0), fill(Color::Rgb { r: 0.0, g: 1.0, b: 0.0, a: 1.0 }));
            assert_eq!(kids(&run(op, vec![green, e.clone()]).doc).pop().map(|x| x.common().id.clone()), Some(e.common().id.clone()), "{op}");
        }
    }
}

#[test]
fn a_result_with_the_outline_of_a_leaf_is_of_its_type() {
    let a = run("union", vec![disc(10.0, 10.0, 5.0), disc(10.0, 10.0, 5.0)]);
    assert_shown(&a, &["disc 10,10 5"]);
    let a = run("union", vec![disc(12.0, 10.0, 5.0), disc(10.0, 10.0, 50.0)]);
    assert_shown(&a, &["disc 10,10 50"]);
    // Not so where a transform lies between, unless the result wears it.
    let twice = |e| under(e, 2.0, 2.0, 0.0, 0.0);
    let a = run("union", vec![twice(disc(5.0, 5.0, 2.5)), disc(10.0, 10.0, 2.0)]);
    assert!(a.shown()[0].starts_with("path"), "{:?}", a.shown());
    let a = run("union", vec![twice(disc(5.0, 5.0, 2.5)), twice(disc(5.0, 5.0, 1.0))]);
    assert_shown(&a, &["disc 5,5 2.5"]);
    assert_eq!(a.only().common().transform.map(|t| t.a), Some(2.0));
    // A disc cropped by a smaller one is a path of four curves.
    let a = run("crop", vec![disc(0.0, 0.0, 20.0), disc(0.0, 0.0, 10.0)]);
    let Element::Path(p) = a.only() else { panic!("{:?}", a.shown()) };
    assert_eq!(p.d.iter().filter(|c| matches!(c, PathCommand::CurveTo { .. })).count(), 4);
    assert_anchors(&Element::Path(p), &[(0.0, -10.0), (10.0, 0.0), (0.0, 10.0), (-10.0, 0.0)]);
}

#[test]
fn two_discs_united_are_eight_curves() {
    let a = run("union", vec![disc(100.0, 100.0, 40.0), disc(150.0, 100.0, 40.0)]);
    assert_anchors(&a.only(), &[
        (100.0, 60.0), (60.0, 100.0), (100.0, 140.0), (150.0, 60.0), (190.0, 100.0), (150.0, 140.0),
        (125.0, 68.773145), (125.0, 131.226855),
    ]);
    let Element::Path(p) = a.only() else { panic!() };
    assert_eq!(p.fill_rule, FillRule::EvenOdd);
    assert!(!p.d.iter().any(|c| matches!(c, PathCommand::LineTo { .. })), "{}", show_d(&p.d));
    let h = 40.0 * K;
    assert!((100.0 + h - 122.091390).abs() < 1e-5, "the page's own handle");
}

#[test]
fn three_discs_have_no_anchor_where_the_third_covers_a_crossing() {
    let a = run("union", vec![disc(100.0, 100.0, 40.0), disc(150.0, 100.0, 40.0), disc(125.0, 68.0, 20.0)]);
    assert!(!anchors(&a.only()).iter().any(|p| dist(*p, (125.0, 68.773145)) < 1.0));
}

// -- what the results wear -------------------------------------------------

#[test]
fn names_ids_and_opacity_of_a_union() {
    let named = |e, name: &str| with(e, |c| c.name = Some(name.into()));
    let (a, b) = (|| rect(0.0, 0.0, 10.0, 10.0), || rect(5.0, 0.0, 10.0, 10.0));
    let name = |x, y| run("union", vec![x, y]).only().common().name.clone();
    assert_eq!(name(a(), named(b(), "B")).as_deref(), Some("B"));
    assert_eq!(name(named(a(), "A"), named(b(), "B")), None);
    assert_eq!(name(named(a(), "A"), named(b(), "A")).as_deref(), Some("A"));
    let half = |e| with(e, |c| c.opacity = 0.5);
    let r = run("union", vec![a(), half(group(vec![half(b())]))]).only();
    assert_eq!((r.common().opacity, r.common().id.clone()), (0.25, None));
    // An id of an operand or a leaf wants a new one; one of a group inside not.
    let new = |e| run("union", vec![a(), e]).only().common().id.is_some();
    assert!(new(id(b(), "b")) && new(group(vec![id(b(), "b")])) && new(id(group(vec![b()]), "g")));
    assert!(!new(group(vec![id(group(vec![b()]), "inner")])));
}

#[test]
fn a_union_wears_the_topmost_paint_and_what_all_leaves_share() {
    let hidden = |e| with(e, |c| { c.visibility = Visibility::Outline; c.mode = BlendMode::Multiply; c.tool_origin = Some("pen".into()) });
    let r = run("union", vec![hidden(rect(0.0, 0.0, 10.0, 10.0)), hidden(disc(10.0, 5.0, 5.0))]).only();
    let c = r.common();
    assert_eq!((c.visibility, c.mode, c.tool_origin.as_deref()), (Visibility::Outline, BlendMode::Multiply, Some("pen")));
    assert_eq!(r.fill().map(|f| f.color), Some(BLUE));
    let r = run("union", vec![rect(0.0, 0.0, 10.0, 10.0), hidden(disc(10.0, 5.0, 5.0))]).only();
    let c = r.common();
    assert_eq!((c.visibility, c.mode, c.tool_origin.as_deref()), (Visibility::default(), BlendMode::Multiply, None));
}

#[test]
fn a_group_with_one_leaf_gives_the_leafs_fields_and_the_groups_mode() {
    let g = with(group(vec![id(with(rect(0.0, 0.0, 10.0, 10.0), |c| { c.name = Some("leaf".into()); c.opacity = 0.5 }), "leaf")]),
                 |c| { c.name = Some("group".into()); c.id = Some("group".into()); c.opacity = 0.5; c.mode = BlendMode::Screen });
    let r = run("subtract_front", vec![g, rect(5.0, 0.0, 10.0, 10.0)]).only();
    let c = r.common();
    assert_eq!((c.name.as_deref(), c.id.as_deref(), c.opacity, c.mode), (Some("leaf"), Some("leaf"), 0.25, BlendMode::Screen));
}

#[test]
fn a_transform_that_the_result_wears_is_taken_out_of_its_numbers() {
    let a = run("subtract_front", vec![under(rect(0.0, 0.0, 12.0, 12.0), 2.0, 2.0, 0.0, 0.0), rect(0.0, 0.0, 30.0, 6.0)]);
    assert_shown(&a, &["polygon 0,3 12,3 12,12 0,12"]);
    assert_eq!(a.only().common().transform, Some(Transform { a: 2.0, b: 0.0, c: 0.0, d: 2.0, e: 0.0, f: 0.0 }));
}

// -- width points and brushes ----------------------------------------------

fn wide(d: Vec<PathCommand>, points: &[(f64, f64)]) -> Element {
    let Element::Path(p) = pen(d) else { unreachable!() };
    Element::Path(PathElem { width_points: points.iter().map(|(t, w)| StrokeWidthPoint { t: *t, width_left: *w, width_right: *w }).collect(), ..p })
}

#[test]
fn a_line_with_width_points_becomes_one_element_for_each_stretch() {
    let l = id(wide(vec![m(0.0, 50.0), l(100.0, 50.0)], &[(0.0, 0.0), (0.5, 2.0), (1.0, 0.0)]), "w");
    let a = run("subtract_front", vec![l.clone(), disc(50.0, 50.0, 20.0)]);
    assert_shown(&a, &["path M0,50 L30,50 #w", "path M70,50 L100,50 #new1"]);
    let k = kids(&a.doc);
    let ends = |e: &Element| {
        let Element::Path(p) = e else { panic!() };
        let (a, b) = (p.width_points.first().unwrap(), p.width_points.last().unwrap());
        assert_eq!((a.t, b.t), (0.0, 1.0));
        ((a.width_left * 1e6).round() / 1e6, (b.width_left * 1e6).round() / 1e6)
    };
    assert_eq!((ends(&k[0]), ends(&k[1])), ((0.0, 1.296), (1.296, 0.0)));
    // In between it is as wide as it was, to a twentieth of the greatest.
    let (Element::Path(old), Element::Path(new)) = (&l, &k[0]) else { panic!() };
    for i in 0..=100 {
        let s = i as f64 / 100.0;
        let (was, is) = (evaluate_width_at(&old.width_points, 0.3 * s).0, evaluate_width_at(&new.width_points, s).0);
        assert!((was - is).abs() <= 0.1, "at {s}: {was} {is}");
    }
}

#[test]
fn a_cut_path_keeps_its_brush_and_a_divided_one_does_not() {
    let Element::Path(p) = path_of(vec![m(0.0, 0.0), l(20.0, 0.0), l(20.0, 20.0), l(0.0, 20.0), Z], fill(RED)) else { unreachable!() };
    let brushed = Element::Path(PathElem { stroke_brush: Some("b".into()), stroke_brush_overrides: Some("{}".into()), ..p });
    let brush = |e: &Element| match e { Element::Path(p) => p.stroke_brush.clone(), _ => None };
    for op in ["subtract_front", "crop", "trim"] {
        let a = run(op, vec![brushed.clone(), rect(10.0, 0.0, 30.0, 20.0)]);
        assert_eq!(brush(&kids(&a.doc)[0]).as_deref(), Some("b"), "{op}");
        assert!(a.shown()[0].starts_with("path"), "a polygon has no brush");
    }
    // The rect below divides it into two regions; both lose the brush.
    let a = run("divide", vec![rect(10.0, 0.0, 30.0, 20.0), brushed.clone()]);
    assert!(kids(&a.doc).iter().all(|e| brush(e).is_none()), "{:?}", a.shown());
    let a = run("union", vec![rect(10.0, 0.0, 30.0, 20.0), brushed]);
    assert_eq!(brush(&a.only()), None);
}

// -- the options -----------------------------------------------------------

#[test]
fn idle_anchors_go_with_the_option_and_the_type_is_told_before() {
    let on = BooleanOptions { remove_redundant_points: true, ..Default::default() };
    let make = || doc(vec![rect(0.0, 0.0, 30.0, 20.0), rect(10.0, 5.0, 20.0, 15.0)], &[0, 1]);
    // The page's own example has the smaller rect's two free corners idle.
    assert_shown(&run_doc(make(), "union"), &["polygon 0,0 30,0 30,5 30,20 10,20 0,20"]);
    assert_shown(&run_with(make(), "union", on), &["polygon 0,0 30,0 30,20 0,20"]);
    // An operand that stays keeps all its points.
    let idle = polygon(&[(0.0, 0.0), (5.0, 0.0), (10.0, 0.0), (10.0, 10.0)]);
    let a = run_with(doc(vec![idle, rect(50.0, 0.0, 9.0, 9.0)], &[0, 1]), "trim", on);
    assert_eq!(a.shown()[0], "polygon 0,0 5,0 10,0 10,10");
}

/// A result that keeps its type: a polygon, a polyline open and closed by its
/// first point, a path open and closed.
#[test]
fn every_type_loses_its_idle_anchors_alike() {
    let on = BooleanOptions { remove_redundant_points: true, ..Default::default() };
    // One idle anchor in the middle, then the first point itself idle.
    for (points, left) in [
        ([(0.0, 0.0), (10.0, 0.0), (20.0, 0.0), (20.0, 20.0), (0.0, 20.0)], "0,0 20,0 20,20 0,20"),
        ([(10.0, 0.0), (20.0, 0.0), (20.0, 20.0), (0.0, 20.0), (0.0, 0.0)], "20,0 20,20 0,20 0,0"),
    ] {
        let first = left.split(' ').next().unwrap();
        for op in ["union", "intersection", "merge"] {
            // Merge leaves the upper of two equal ones as it is, so there a
            // small one lies in the large one.
            let two = |e: Element| {
                let other = if op == "merge" { rect(5.0, 5.0, 5.0, 5.0) } else { e.clone() };
                run_with(doc(vec![e, other], &[0, 1]), op, on).shown()
            };
            assert_eq!(two(polygon(&points)), [format!("polygon {left}")], "{op}");
            let around: Vec<Pt> = points.iter().copied().chain([points[0]]).collect();
            for p in [&points[..], &around] {
                assert_eq!(two(polyline(p)), [format!("polyline {left} {first}")], "{op}");
            }
            let lines: Vec<PathCommand> = [m(points[0].0, points[0].1)].into_iter().chain(points[1..].iter().map(|p| l(p.0, p.1))).collect();
            let d = format!("path M{} Z", left.replace(' ', " L"));
            for end in [vec![], vec![Z]] {
                assert_eq!(two(path_of([lines.clone(), end].concat(), fill(RED))), [d.clone()], "{op}");
            }
        }
    }
    // Without the option each keeps them.
    let whole = [(0.0, 0.0), (10.0, 0.0), (20.0, 0.0), (20.0, 20.0), (0.0, 20.0)];
    assert_shown(&run("union", vec![polyline(&whole), polyline(&whole)]), &["polyline 0,0 10,0 20,0 20,20 0,20 0,0"]);
}

/// The 0.001 pt of an idle anchor are those of the operands' parent, not of
/// the numbers under the transform that they all wear.
#[test]
fn an_idle_anchor_is_measured_in_the_parent() {
    let on = BooleanOptions { remove_redundant_points: true, ..Default::default() };
    for (by, beside, n) in [(100.0, 0.0005, 5), (0.01, 0.05, 4)] {
        let points = [(0.0, 0.0), (10.0, beside), (20.0, 0.0), (20.0, 20.0), (0.0, 20.0)];
        let lines: Vec<PathCommand> = [m(0.0, 0.0)].into_iter().chain(points[1..].iter().map(|p| l(p.0, p.1))).chain([Z]).collect();
        for e in [polygon(&points), polyline(&points), path_of(lines, fill(RED))] {
            let e = under(e, by, by, 0.0, 0.0);
            let a = run_with(doc(vec![e.clone(), e], &[0, 1]), "union", on).only();
            let got = match &a {
                Element::Polyline(p) => p.points.len() - 1,
                a => anchors(a).len(),
            };
            assert_eq!(got, n, "{by}: {}", show(&a));
        }
    }
}

#[test]
fn a_quarter_disc_leaves_its_anchor_until_the_option_takes_it() {
    let on = BooleanOptions { remove_redundant_points: true, ..Default::default() };
    let quarter = path_of(vec![
        m(0.0, 0.0), l(50.0, 0.0), c(50.0, 13.807119, 44.403559, 26.307119, 35.355339, 35.355339),
        c(26.307119, 44.403559, 13.807119, 50.0, 0.0, 50.0), Z,
    ], fill(RED));
    let make = || doc(vec![disc(0.0, 0.0, 50.0), quarter.clone()], &[0, 1]);
    assert_eq!(anchors(&run_doc(make(), "union").only()).len(), 5);
    assert_anchors(&run_with(make(), "union", on).only(), &[(0.0, -50.0), (50.0, 0.0), (0.0, 50.0), (-50.0, 0.0)]);
}

// -- nearness --------------------------------------------------------------

#[test]
fn the_table_of_two_squares_side_by_side() {
    let at = |x, op| run(op, vec![rect(0.0, 0.0, 10.0, 10.0), rect(x, 0.0, 10.0, 10.0)]).shown();
    assert_eq!(at(9.995, "divide"), ["rect 0,0 10x10", "rect 9.995,0 10x10"]);
    assert_eq!(at(9.98, "divide").len(), 3);
}

// -- instances and live shapes ---------------------------------------------

#[test]
fn an_instance_counts_as_what_detach_would_leave() {
    let instance = |target: &str| Element::Live(LiveVariant::Reference(crate::geometry::live::ReferenceElem::new(
        crate::geometry::live::ElementRef(target.into()), CommonProps { id: Some("i".into()), ..CommonProps::default() })));
    let mut d = doc(vec![instance("m"), rect(5.0, 0.0, 10.0, 10.0)], &[0, 1]);
    d.symbols = vec![id(rect(0.0, 0.0, 10.0, 10.0), "m")];
    let a = run_doc(d.clone(), "subtract_front");
    assert_shown(&a, &["polygon 0,0 5,0 5,10 0,10 #i"]);
    // Not changed, it stays an instance.
    let a = run_doc(doc(vec![instance("m"), rect(50.0, 0.0, 10.0, 10.0)], &[0, 1]), "trim");
    assert!(!a.changed, "its original is missing: it shows nothing");
    *d.layers[0].children_mut().unwrap() = vec![Rc::new(instance("m")), Rc::new(rect(50.0, 0.0, 10.0, 10.0))];
    assert_eq!(run_doc(d, "trim").shown()[0], "instance of m #i");
}

#[test]
fn make_takes_shapes_only_and_says_what_it_left() {
    let d = doc(vec![rect(0.0, 0.0, 9.0, 9.0), text(), line(0.0, 0.0, 9.0, 9.0), group(vec![disc(5.0, 5.0, 3.0), text()]), locked(rect(0.0, 0.0, 9.0, 9.0))], &[0, 1, 2, 3, 4]);
    let made = |op| {
        let out = make_compound(&d, op);
        (out.edit.map(|e| After { doc: e.0, changed: true, told: None }), out.told)
    };
    let (a, told) = made(CompoundOperation::Union);
    let a = a.expect("two shapes went in");
    assert_eq!(a.shown()[..4], ["compound(rect 0,0 9x9; (disc 5,5 3; text))", "text", "line 0,0 9,9", "rect 0,0 9x9"]);
    assert_eq!(a.chosen(), [0, 1, 2, 3]);
    assert!(matches!(told, Some(Told::Texts(_))), "{told:?}");
    // The topmost cannot go in: Subtract Front does nothing.
    let (a, told) = made(CompoundOperation::SubtractFront);
    assert!(a.is_none(), "{told:?}");
}

#[test]
fn lines_are_told_only_where_the_operation_is_not_union() {
    let d = doc(vec![rect(0.0, 0.0, 9.0, 9.0), line(0.0, 0.0, 9.0, 9.0), rect(5.0, 0.0, 9.0, 9.0)], &[0, 1, 2]);
    assert_eq!(make_compound(&d, CompoundOperation::Union).told, None);
    assert_eq!(make_compound(&d, CompoundOperation::Exclude).told, Some(Told::Lines(1)));
}

#[test]
fn expand_makes_what_the_operation_makes() {
    for (op, live) in [("union", CompoundOperation::Union), ("intersection", CompoundOperation::Intersection),
                       ("exclude", CompoundOperation::Exclude), ("subtract_front", CompoundOperation::SubtractFront)] {
        for pair in [vec![rect(0.0, 0.0, 20.0, 10.0), rect(10.0, 5.0, 20.0, 10.0)], vec![disc(0.0, 0.0, 20.0), disc(25.0, 0.0, 20.0)],
                     vec![disc(0.0, 0.0, 20.0), disc(0.0, 0.0, 5.0)], vec![disc(0.0, 0.0, 20.0), disc(0.0, 0.0, 20.0)]] {
            let plain = run(op, pair.clone()).shown();
            let mut model = Model::new(doc(pair, &[0, 1]), None);
            Controller::make_compound_shape_with_op(&mut model, live);
            assert_eq!(kids(model.document()).len(), 1);
            Controller::expand_compound_shape(&mut model);
            let expanded: Vec<String> = kids(model.document()).iter().map(show).collect();
            assert_eq!(expanded, plain, "{op}");
        }
    }
}

#[test]
fn expand_leaves_a_shape_that_the_cutter_does_not_touch_as_it_was() {
    // A bow tie crosses itself; a shape that nothing is taken from keeps its four points.
    let mut tie = rect(0.0, 0.0, 1.0, 1.0);
    if let Element::Rect(r) = &tie {
        tie = Element::Polygon(PolygonElem {
            points: vec![(0.0, 0.0), (20.0, 20.0), (20.0, 0.0), (0.0, 20.0)], fill: r.fill, stroke: r.stroke,
            common: r.common.clone(), fill_gradient: None, stroke_gradient: None,
        });
    }
    for cutter in [disc(60.0, 10.0, 5.0), rect(20.0, 0.0, 9.0, 20.0)] {
        let pair = vec![tie.clone(), cutter];
        let plain = run("subtract_front", pair.clone()).shown();
        let mut model = Model::new(doc(pair, &[0, 1]), None);
        Controller::make_compound_shape_with_op(&mut model, CompoundOperation::SubtractFront);
        Controller::expand_compound_shape(&mut model);
        let expanded: Vec<String> = kids(model.document()).iter().map(show).collect();
        assert_eq!(expanded, plain);
    }
}

#[test]
fn a_locked_compound_is_neither_released_nor_expanded() {
    let mut model = Model::new(doc(vec![rect(0.0, 0.0, 9.0, 9.0), rect(5.0, 0.0, 9.0, 9.0)], &[0, 1]), None);
    Controller::make_compound_shape(&mut model);
    let mut d = model.document().clone();
    let compound = locked(kids(&d).remove(0));
    d = d.replace_element(&vec![0, 0], compound);
    let mut model = Model::new(d.clone(), None);
    Controller::release_compound_shape(&mut model);
    Controller::expand_compound_shape(&mut model);
    assert_eq!(kids(model.document()), kids(&d));
}

#[test]
fn an_operation_is_one_undo_step_and_none_when_nothing_happens() {
    let mut model = Model::new(doc(vec![rect(0.0, 0.0, 9.0, 9.0), rect(5.0, 0.0, 9.0, 9.0)], &[0, 1]), None);
    let before = model.document().clone();
    model.with_txn(|m| { Controller::apply_destructive_boolean(m, "union", &BooleanOptions::default()); });
    assert!(model.can_undo());
    model.undo();
    assert_eq!(kids(model.document()), kids(&before));
    let mut model = Model::new(doc(vec![rect(0.0, 0.0, 9.0, 9.0), text()], &[0, 1]), None);
    model.with_txn(|m| { Controller::apply_destructive_boolean(m, "union", &BooleanOptions::default()); });
    assert!(!model.can_undo());
}

// -- nothing jumps ---------------------------------------------------------

#[test]
fn what_comes_out_of_a_shape_stands_where_it_stood() {
    let (a, b) = (|| id(rect(0.0, 0.0, 20.0, 20.0), "a"), || id(rect(10.0, 0.0, 20.0, 20.0), "b"));
    assert_shown(&run("trim", vec![a(), text(), b()]), &["polygon 0,0 10,0 10,20 0,20 #a", "text", "rect 10,0 20x20 #b"]);
    let d = run("divide", vec![a(), text(), b()]);
    assert_shown(&d, &["polygon 0,0 10,0 10,20 0,20 #a", "text", "polygon 10,0 20,0 20,20 10,20 #new1", "polygon 20,0 30,0 30,20 20,20 #new2"]);
    assert_eq!(d.chosen(), [0, 1, 2, 3]);
    let u = run("union", vec![a(), text(), b()]);
    assert_shown(&u, &["polygon 0,0 10,0 20,0 30,0 30,20 20,20 10,20 0,20 #new1", "text"]);
    assert_eq!(u.chosen(), [0, 1]);
    // What was not selected keeps its place too, and is not selected afterwards.
    let d = doc(vec![line(0.0, 10.0, 40.0, 10.0), text(), a(), rect(100.0, 0.0, 9.0, 9.0), id(rect(10.0, 0.0, 20.0, 20.0), "c")], &[0, 2, 4]);
    let s = run_doc(d, "subtract_front");
    assert_shown(&s, &["path M0,10 L10,10 M30,10 L40,10", "text", "polygon 0,0 10,0 10,20 0,20 #a", "rect 100,0 9x9"]);
    assert_eq!(s.chosen(), [0, 2]);
    // A shape taken away wholly leaves those above it one place lower.
    let t = run("trim", vec![rect(2.0, 2.0, 2.0, 2.0), text(), a(), b()]);
    assert_shown(&t, &["text", "polygon 0,0 10,0 10,20 0,20 #a", "rect 10,0 20x20 #b"]);
}

#[test]
fn a_result_of_several_lies_below_a_line_that_lay_on_its_undermost_shape() {
    let a = run("intersection", vec![rect(0.0, 0.0, 20.0, 20.0), line(5.0, 10.0, 40.0, 10.0), rect(10.0, 0.0, 20.0, 20.0)]);
    assert_shown(&a, &["polygon 10,0 20,0 20,20 10,20", "line 10,10 20,10"]);
    // United ones of Merge stand where their undermost stood, not at the bottom.
    let a = run("merge", vec![disc(0.0, 50.0, 5.0), rect(0.0, 0.0, 10.0, 10.0), text(), rect(5.0, 0.0, 10.0, 10.0)]);
    assert_shown(&a, &["disc 0,50 5", "polygon 0,0 5,0 10,0 15,0 15,10 10,10 5,10 0,10", "text"]);
}

#[test]
fn a_group_that_stays_lies_on_the_result_unless_all_in_it_lay_below_its_shape() {
    let (r, over) = (|| id(rect(0.0, 0.0, 20.0, 20.0), "a"), || rect(10.0, 0.0, 20.0, 20.0));
    let cut = "polygon 0,0 10,0 10,20 0,20 #a";
    let of = |kids: Vec<Element>| run("subtract_front", vec![id(group(kids), "g"), over()]);
    assert_shown(&of(vec![r(), text()]), &[cut, "(text) #g"]);
    assert_shown(&of(vec![text(), r()]), &["(text) #g", cut]);
    assert_shown(&of(vec![text(), r(), text()]), &[cut, "(text; text) #g"]);
    // A line above the shape that is cut away wholly is not left.
    assert_shown(&of(vec![text(), r(), line(12.0, 5.0, 18.0, 5.0)]), &["(text) #g", cut]);
    assert_eq!(of(vec![text(), r()]).chosen(), [0, 1]);
    // A group of lines keeps its place between two shapes.
    let g = id(group(vec![line(0.0, 10.0, 40.0, 10.0)]), "g");
    assert_shown(&run("trim", vec![r(), g, over()]), &[cut, "(path M0,10 L10,10 M30,10 L40,10) #g", "rect 10,0 20x20"]);
}

#[test]
fn when_no_element_changes_nothing_has_happened() {
    for op in ["trim", "divide", "merge"] {
        let mut kids = vec![rect(0.0, 0.0, 10.0, 10.0), text(), disc(50.0, 0.0, 5.0)];
        if op == "merge" { kids.push(line(0.0, 90.0, 9.0, 90.0)); }
        let d = doc(kids, &[2, 0, 1]);
        let a = run_doc(d.clone(), op);
        assert!(!a.changed, "{op}: {:?}", a.shown());
        assert_eq!(a.doc.selection, d.selection, "{op}: its order stays");
    }
}

// -- who wears what --------------------------------------------------------

#[test]
fn a_group_that_stays_keeps_its_id_and_no_id_stands_twice() {
    let two = |more: Option<Element>| {
        let mut kids = vec![id(rect(0.0, 0.0, 20.0, 20.0), "a"), rect(10.0, 10.0, 20.0, 20.0)];
        kids.extend(more);
        id(group(kids), "g")
    };
    let over = || rect(25.0, 25.0, 20.0, 20.0);
    let a = run("divide", vec![two(Some(text())), over()]);
    assert_eq!(a.shown()[1], "(text) #g");
    assert!(!a.shown()[0].contains('#'), "{:?}", a.shown());
    // Nothing stays of this one, so its one region passes on the id.
    assert!(run("divide", vec![two(None), over()]).shown()[0].ends_with(" #g"));
    // In the other operations a group of several leaves has none.
    assert!(!run("trim", vec![two(None), over()]).shown()[0].contains('#'));
}

#[test]
fn an_instance_of_a_group_passes_on_its_id_once() {
    let instance = || Element::Live(LiveVariant::Reference(crate::geometry::live::ReferenceElem::new(
        crate::geometry::live::ElementRef("m".into()), CommonProps { id: Some("i".into()), ..CommonProps::default() })));
    let of = |op, original: Vec<Element>| {
        let mut d = doc(vec![instance(), rect(10.0, 0.0, 20.0, 20.0)], &[0, 1]);
        d.symbols = vec![id(group(original), "m")];
        run_doc(d, op)
    };
    let r = || id(rect(0.0, 0.0, 20.0, 20.0), "a");
    assert_shown(&of("subtract_front", vec![r()]), &["polygon 0,0 10,0 10,20 0,20 #i"]);
    assert_shown(&of("subtract_front", vec![r(), rect(0.0, 0.0, 5.0, 5.0)]), &["polygon 0,0 5,0 10,0 10,20 0,20 0,5 #i"]);
    assert_shown(&of("subtract_front", vec![r(), text()]), &["polygon 0,0 10,0 10,20 0,20", "(text) #i"]);
}

#[test]
fn the_option_takes_a_group_only_when_nothing_in_it_has_paint() {
    let on = || BooleanOptions { divide_remove_unpainted: true, ..Default::default() };
    let bare = || with_fill(&rect(0.0, 0.0, 10.0, 10.0), None);
    let far = || rect(100.0, 0.0, 10.0, 10.0);
    let of = |kids: Vec<Element>| run_with(doc(vec![group(kids), far()], &[0, 1]), "divide", on());
    assert!(!of(vec![bare(), rect(5.0, 5.0, 10.0, 10.0)]).changed);
    assert!(!of(vec![bare(), text()]).changed);
    assert_shown(&of(vec![bare(), bare()]), &["rect 100,0 10x10"]);
}

#[test]
fn a_compound_takes_the_paint_of_the_first_leaf_with_an_area_in_it() {
    let bent = with_fill(&path_of(vec![m(0.0, 0.0), l(9.0, 0.0), l(9.0, 9.0)], None), None);
    let made = |inside: Vec<Element>| {
        let top = with(group(inside), |c| c.opacity = 0.5);
        let d = doc(vec![rect(0.0, 0.0, 9.0, 9.0), top], &[0, 1]);
        let e = make_compound(&d, CompoundOperation::Union).edit.expect("two shapes").0;
        let Element::Live(LiveVariant::CompoundShape(c)) = &kids(&e)[0] else { unreachable!() };
        (c.fill.map(|f| f.color), c.stroke.map(|s| s.color), c.common.opacity)
    };
    let half = |e| with(e, |c| c.opacity = 0.5);
    let shape = || half(disc(5.0, 5.0, 3.0));
    assert_eq!(made(vec![text(), line(0.0, 0.0, 9.0, 9.0), shape()]), (Some(BLUE), None, 0.25));
    assert_eq!(made(vec![text(), bent, shape()]), (None, Some(BLUE), 0.5), "an open path has an area there");
    assert_eq!(made(vec![locked(rect(0.0, 0.0, 3.0, 3.0)), shape()]), (Some(RED), None, 0.5), "and so has a locked rect");
}

#[test]
fn a_rect_with_one_radius_has_four_anchors() {
    let mut r = rect(0.0, 0.0, 40.0, 20.0);
    if let Element::Rect(r) = &mut r { r.rx = 5.0; }
    assert_shown(&run("union", vec![r, rect(20.0, 10.0, 40.0, 30.0)]), &["polygon 0,0 40,0 40,10 60,10 60,40 20,40 20,20 0,20"]);
}

// -- gradients stay where they were ----------------------------------------

fn stop(color: Color, location: f64) -> GradientStop {
    GradientStop { color, opacity: 100.0, location, midpoint_to_next: 50.0 }
}
fn red_to_blue(set: impl FnOnce(&mut Gradient)) -> Gradient {
    let mut g = Gradient { stops: vec![stop(RED, 0.0), stop(BLUE, 100.0)], ..Gradient::default() };
    set(&mut g);
    g
}
fn shaded(e: Element, g: Gradient) -> Element {
    with_fill_gradient(&e, Some(Box::new(g)))
}
/// The places and colours of the stops in short.
fn row(g: &Gradient) -> String {
    let one = |s: &GradientStop| { let (r, _, b, _) = s.color.to_rgba(); format!("{}:{},{}", n(s.location), n(r), n(b)) };
    g.stops.iter().map(one).collect::<Vec<_>>().join(" ")
}
fn fill_of(a: &After, k: usize) -> Gradient {
    kids(&a.doc)[k].fill_gradient().expect("a gradient").clone()
}

#[test]
fn a_linear_gradient_keeps_its_colours_on_the_page() {
    let r = || shaded(rect(0.0, 0.0, 60.0, 80.0), red_to_blue(|_| ()));
    let a = run("subtract_front", vec![r(), rect(30.0, -10.0, 40.0, 100.0)]);
    assert_eq!(row(&fill_of(&a, 0)), "0:1,0 9.0356:1,0 100:0.2235,0.7765");
    // A union is larger than the shape its paint comes from.
    let a = run("union", vec![rect(0.0, 0.0, 100.0, 60.0), shaded(rect(20.0, 20.0, 30.0, 40.0), red_to_blue(|_| ()))]);
    assert_eq!(row(&fill_of(&a, 0)), "0:1,0 15.7003:1,0 58.5749:0,1 100:0,1");
    // A hole changes no box, so no number either.
    let g = red_to_blue(|g| g.angle = 30.0);
    let a = run("subtract_front", vec![shaded(rect(0.0, 0.0, 30.0, 30.0), g.clone()), rect(10.0, 10.0, 10.0, 10.0)]);
    assert_eq!(fill_of(&a, 0), g);
}

#[test]
fn a_line_keeps_the_gradient_of_its_stroke_in_place() {
    let mut l = with_stroke_gradient(&line(0.0, 0.0, 100.0, 0.0), Some(Box::new(red_to_blue(|_| ()))));
    if let Element::Line(l) = &mut l { l.stroke = Some(Stroke::new(RED, 0.0)); }
    let a = run("crop", vec![l, rect(30.0, -10.0, 40.0, 20.0)]);
    let e = a.only();
    assert_eq!(row(e.stroke_gradient().expect("a gradient")), "0:0.702,0.302 100:0.302,0.702");
}

#[test]
fn a_gradient_goes_through_transforms_that_the_result_does_not_wear() {
    let of = |set: fn(&mut Gradient)| {
        let top = under(shaded(rect(0.0, 0.0, 20.0, 20.0), red_to_blue(set)), 2.0, 1.0, 0.0, 0.0);
        fill_of(&run("union", vec![rect(0.0, 0.0, 60.0, 20.0), top]), 0)
    };
    let g = of(|g| g.angle = 45.0);
    assert_eq!((n(g.angle), row(&g)), ("63.4349".into(), "0:1,0 14.6447:1,0 71.2132:0,1 100:0,1".into()));
    let round = |g: Gradient| [g.center_x, g.center_y, g.radius, g.aspect_ratio, g.angle].map(n).join(" ");
    assert_eq!(round(of(|g| g.gtype = GradientType::Radial)), "0.3333 0.5 66.6667 50 0");
    let oval = of(|g| { g.gtype = GradientType::Radial; g.aspect_ratio = 50.0; g.angle = 45.0; });
    assert_eq!(round(oval), "0.3333 0.5 55.4084 36.1914 19.3299");
}

#[test]
fn a_gradient_that_goes_on_keeps_its_length() {
    let g = || red_to_blue(|g| {
        g.stops = vec![stop(RED, 40.0), stop(BLUE, 60.0)];
        g.spread_method = SpreadMethod::Repeat;
    });
    let a = run("crop", vec![shaded(rect(0.0, 0.0, 60.0, 80.0), g()), rect(0.0, 0.0, 30.0, 80.0)]);
    assert_eq!((row(&fill_of(&a, 0)).as_str(), fill_of(&a, 0).spread_method), ("55.8521:1,0 79.2603:0,1", SpreadMethod::Repeat));
    let a = run("crop", vec![shaded(rect(0.0, 0.0, 120.0, 160.0), g()), rect(0.0, 0.0, 15.0, 20.0)]);
    assert_eq!((row(&fill_of(&a, 0)).as_str(), fill_of(&a, 0).spread_method), ("0:0.1255,0.8745 20:0,1 20:1,0 100:0.502,0.502", SpreadMethod::Pad));
}

#[test]
fn merge_unites_one_gradient_only_at_one_place() {
    let r = |x: f64| shaded(rect(x, 0.0, 10.0, 10.0), red_to_blue(|_| ()));
    assert!(!run("merge", vec![r(0.0), r(10.0)]).changed);
    assert!(run("merge", vec![r(0.0), r(0.009)]).shown().len() == 1, "the corners are nearer than 0.01");
    // Two shapes on one box: the lower one's own place.
    let corner = |p: [Pt; 3]| Element::Polygon(PolygonElem {
        points: p.to_vec(), fill: fill(RED), stroke: None, common: CommonProps::default(),
        fill_gradient: Some(Box::new(red_to_blue(|_| ()))), stroke_gradient: None,
    });
    let a = run("merge", vec![corner([(0.0, 0.0), (20.0, 0.0), (0.0, 20.0)]), corner([(20.0, 0.0), (20.0, 20.0), (0.0, 20.0)])]);
    assert_eq!(a.shown(), ["polygon 0,0 20,0 20,20 0,20"]);
    assert_eq!(fill_of(&a, 0), red_to_blue(|_| ()));
}

// -- what a reviewer asked -------------------------------------------------

fn expanded(op: CompoundOperation, pair: Vec<Element>) -> Vec<String> {
    let mut model = Model::new(doc(pair, &[0, 1]), None);
    Controller::make_compound_shape_with_op(&mut model, op);
    assert_eq!(kids(model.document()).len(), 1);
    Controller::expand_compound_shape(&mut model);
    kids(model.document()).iter().map(show).collect()
}

/// The page's own example: the anchors of both stay on the common line.
#[test]
fn expand_keeps_the_cutters_anchors_on_a_common_line() {
    let pair = || vec![rect(0.0, 0.0, 10.0, 10.0), rect(10.0, 2.0, 10.0, 6.0)];
    assert_eq!(expanded(CompoundOperation::SubtractFront, pair()), ["polygon 0,0 10,0 10,2 10,8 10,10 0,10"]);
    assert_shown(&run("subtract_front", pair()), &["rect 0,0 10x10", "rect 10,2 10x6"][..1]);
}

/// A shape too thin for any region is not there when the cutter covers it.
#[test]
fn expand_gives_nothing_where_the_compound_shows_nothing() {
    let pair = vec![rect(5.0, 0.0, 0.005, 10.0), rect(0.0, -5.0, 20.0, 20.0)];
    assert_eq!(expanded(CompoundOperation::SubtractFront, pair), Vec::<String>::new());
}

/// BOOLEAN.md, *How near is touching*: a shape that is thin all over is not cut
/// and stays where the points on it stay.
#[test]
fn divide_keeps_a_thin_shape_that_nothing_covers() {
    let thin = || rect(50.0, 0.0, 0.005, 10.0);
    let a = run("divide", vec![rect(0.0, 0.0, 10.0, 10.0), rect(5.0, 0.0, 10.0, 10.0), thin()]);
    assert_eq!(a.shown().last().unwrap(), "rect 50,0 0.005x10");
    assert_eq!(a.shown().len(), 4);
    assert!(!run("divide", vec![rect(0.0, 0.0, 10.0, 10.0), thin()]).changed);
    // Under a shape that covers it, it goes.
    let a = run("divide", vec![rect(5.0, 1.0, 0.005, 5.0), rect(0.0, 0.0, 10.0, 10.0)]);
    assert_shown(&a, &["rect 0,0 10x10"]);
}

/// A transform without an inverse: the numbers stay the line's own.
#[test]
fn a_flat_line_keeps_its_own_numbers_when_idle_anchors_go() {
    let on = BooleanOptions { remove_redundant_points: true, ..Default::default() };
    let flat = under(pen(vec![m(0.0, 0.0), l(10.0, 0.0), l(20.0, 0.0), l(50.0, 0.0)]), 2.0, 0.0, 0.0, 5.0);
    let a = run_with(doc(vec![flat, rect(60.0, 0.0, 90.0, 10.0)], &[0, 1]), "subtract_front", on);
    let Element::Path(p) = a.only() else { panic!("{:?}", a.shown()) };
    let end = match p.d.last() { Some(PathCommand::LineTo { x, .. }) => *x, d => panic!("{d:?}") };
    assert!((end - 30.0).abs() < 1e-6, "{:?}", a.shown());
}

/// The first anchor of the new ring, its leftmost, goes with the option: the
/// widths stay at their places.
#[test]
fn widths_stay_at_their_places_when_the_first_anchor_is_idle() {
    // The left side is one curve, cut in its middle at 0,20, where the path begins.
    let bow = Side::curve((40.0, 40.0), (-40.0 / 3.0, 40.0), (-40.0 / 3.0, 0.0), (40.0, 0.0));
    let (u, v) = bow.split(0.5);
    let old = wide(vec![m(0.0, 20.0), v.command(), l(40.0, 40.0), u.command(), Z], &[(0.0, 1.0), (0.5, 5.0), (1.0, 1.0)]);
    let cut = |remove: bool| {
        let on = BooleanOptions { remove_redundant_points: remove, ..Default::default() };
        let a = run_with(doc(vec![old.clone(), rect(30.0, 10.0, 40.0, 20.0)], &[0, 1]), "subtract_front", on);
        match a.only() { Element::Path(q) => q, e => panic!("{}", show(&e)) }
    };
    // The width where the outline is nearest to `p`.
    let at = |q: &PathElem, p: Pt| -> f64 {
        let sides = Outline::from_path(&q.d, FillRule::NonZero.into()).rings.remove(0);
        let long: Vec<f64> = sides.iter().map(|s| line_cut::length(s, 0.0, 1.0)).collect();
        let (mut before, mut best) = (0.0, (f64::MAX, 0.0));
        for (s, l) in sides.iter().zip(&long) {
            for k in 0..=200 {
                let t = k as f64 / 200.0;
                best = if dist(s.at(t), p) < best.0 { (dist(s.at(t), p), before + line_cut::length(s, 0.0, t)) } else { best };
            }
            before += l;
        }
        evaluate_width_at(&q.width_points, best.1 / before).0
    };
    let (kept, tidied) = (cut(false), cut(true));
    assert_ne!(kept.d[0], tidied.d[0], "the first anchor went");
    for p in [(40.0, 5.0), (40.0, 35.0), bow.at(0.2), bow.at(0.4), bow.at(0.7)] {
        assert!((at(&kept, p) - at(&tidied, p)).abs() < 0.1, "{p:?}: {} {}", at(&kept, p), at(&tidied, p));
    }
}

/// None of the old line is left, so there is no width to keep.
#[test]
fn a_crop_inside_a_path_with_widths_is_a_polygon() {
    let old = wide(vec![m(0.0, 0.0), l(40.0, 0.0), l(40.0, 40.0), l(0.0, 40.0), Z], &[(0.0, 1.0), (1.0, 5.0)]);
    let a = run("crop", vec![old, rect(10.0, 10.0, 10.0, 10.0)]);
    assert!(a.shown()[0].starts_with("polygon"), "{:?}", a.shown());
}

/// What stands in a locked group is told as it is when it is locked itself.
#[test]
fn the_notice_in_a_locked_group_names_a_line_and_looks_into_no_group() {
    let within = |members: Vec<Element>, op: &str| {
        let n = members.len();
        let mut d = doc(vec![locked(group(members))], &[]);
        d.selection = (0..n).map(|k| ElementSelection::all(vec![0, 0, k])).collect();
        run_doc(d, op).told
    };
    assert_eq!(within(vec![rect(0.0, 0.0, 9.0, 9.0), line(0.0, 5.0, 90.0, 5.0)], "crop"), Some(Told::CannotCut("line")));
    assert_eq!(within(vec![rect(0.0, 0.0, 9.0, 9.0), group(vec![text()])], "union"), None);
    assert_eq!(within(vec![rect(0.0, 0.0, 9.0, 9.0), text()], "union"), Some(Told::Texts(1)));
}
