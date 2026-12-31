//! The nine boolean operations on the selected elements, and which of them a
//! compound shape is made of (specification/BOOLEAN.md). Where the new
//! outlines run is [`crate::algorithms::outline_boolean`]'s, how a line is cut
//! [`crate::algorithms::line_cut`]'s; here is told who takes part, what the
//! results wear, and where they stand.

use std::collections::BTreeSet;
use std::rc::Rc;

use crate::algorithms::gradient_remap::{kept_in_place, BBox};
use crate::algorithms::line_cut::{self, Cover, Left, Piece, Stretch};
use crate::algorithms::offset_path::evaluate_width_at;
use crate::algorithms::outline::{closed_ring, dist, piece_sides, winding, inside, Outline, Pt, Side};
use crate::algorithms::outline_boolean::{has_area, with_net_at, Net, Region, Whose, TOUCH};
use crate::algorithms::outline_tidy::{open_without_idle, without_idle};
use crate::document::document::{Document, ElementPath, ElementSelection};
use crate::document::id_index::DocResolver;
use crate::document::op_apply::PathRemap;
use crate::geometry::boolean_result::{back, of_outline, of_several, path, tidy};
use crate::geometry::element::*;
use crate::painter::element_render::gradient_bbox;
use crate::geometry::live::{
    composed, leaves, united, CompoundOperation, CompoundShape, ElementResolver, Leaf, LiveVariant, VisitSet, Within,
};

/// The two settings of the Boolean Options dialog.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct BooleanOptions {
    /// Takes idle anchors out of the results.
    pub remove_redundant_points: bool,
    /// Divide leaves out results with neither fill nor stroke.
    pub divide_remove_unpainted: bool,
}

/// What a command makes of the document, and what it tells the artist.
#[derive(Debug, Default)]
pub struct Outcome {
    pub edit: Option<(Document, PathRemap)>,
    pub told: Option<Told>,
}

// ---------------------------------------------------------------------------
// Which elements take part
// ---------------------------------------------------------------------------

/// Why an element takes no part.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Why {
    Text,
    Line,
    Locked,
    /// It reaches farther than the operations can tell places apart.
    Far,
    Nothing,
}

/// A selected element, or a member of a selected group.
#[derive(Debug)]
enum Node {
    /// The number of the shape among the operand's, and the element that stands
    /// in the document.
    Shape(usize, Rc<Element>),
    Line(usize, Rc<Element>),
    Rest(Rc<Element>, Why),
    /// `elem` is the group as it counts: that which `detach` would leave of an
    /// instance.
    Group { was: Rc<Element>, elem: Rc<Element>, members: Vec<Node> },
}

/// A shape that takes part.
#[derive(Debug)]
struct Shape {
    leaf: Leaf,
    /// The product of the opacities from the operand down to it.
    opacity: f64,
    /// Whether it is the child of a transformed element.
    transformed: bool,
    paint: Paint,
    /// That of the instance whose only shape it is, else its own.
    id: Option<String>,
}

#[derive(Debug)]
struct Line {
    /// The element as it counts.
    elem: Rc<Element>,
    frame: Option<Transform>,
    /// In its own numbers, and in those of the operands' parent.
    own: Vec<Piece>,
    pieces: Vec<Piece>,
    /// How many sides of each piece are painted: all but a closing one that no
    /// `Z` draws.
    painted: Vec<usize>,
}

#[derive(Debug, Clone, Default)]
struct Paint {
    fill: Option<Fill>,
    fill_gradient: Option<Box<Gradient>>,
    stroke: Option<Stroke>,
    stroke_gradient: Option<Box<Gradient>>,
    place: Place,
}

impl Paint {
    /// The paint of a leaf under `over`.
    fn of(leaf: &Element, over: Option<Transform>) -> Paint {
        Paint {
            fill: leaf.fill().copied(),
            fill_gradient: leaf.fill_gradient().cloned().map(Box::new),
            stroke: leaf.stroke().copied(),
            stroke_gradient: leaf.stroke_gradient().cloned().map(Box::new),
            place: Place { bbox: gradient_bbox(leaf), frame: composed(over, leaf.common().transform) },
        }
    }

    fn is_none(&self) -> bool {
        self.fill.is_none() && self.fill_gradient.is_none() && self.stroke.is_none() && self.stroke_gradient.is_none()
    }

    /// What Merge calls the same fill. A gradient is the same only where it is.
    fn same_fill(&self, other: &Paint) -> bool {
        self.fill.map(|f| f.color) == other.fill.map(|f| f.color)
            && self.fill_gradient == other.fill_gradient
            && (self.fill_gradient.is_none() || self.place.is_at(&other.place))
    }
}

/// Where a gradient lies: on the box of the leaf that wears it, and what leads
/// from the leaf's numbers into those of the operands' parent.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Place {
    bbox: BBox,
    frame: Option<Transform>,
}

impl Place {
    fn is_at(&self, other: &Place) -> bool {
        let corners = |p: &Place| {
            let (x, y, w, h) = p.bbox;
            [(x, y), (x + w, y), (x + w, y + h), (x, y + h)].map(|c| p.frame.map_or(c, |t| t.apply_point(c.0, c.1)))
        };
        corners(self).iter().zip(corners(other)).all(|(a, b)| dist(*a, b) <= TOUCH)
    }

    /// The gradient of this place on `e`, so that no colour moves.
    fn on(&self, g: &Option<Box<Gradient>>, e: &Element) -> Option<Box<Gradient>> {
        let worn = e.common().transform;
        let through = if self.frame == worn {
            // Without an inverse nothing can be told.
            if worn.is_some_and(|t| t.inverse().is_none()) { return g.clone() }
            None
        } else {
            let back = match worn { Some(t) => t.inverse(), None => Some(Transform::IDENTITY) };
            let Some(back) = back else { return g.clone() };
            Some(self.frame.map_or(back, |f| back.multiply(&f)))
        };
        g.as_ref().map(|g| Box::new(kept_in_place(g, self.bbox, gradient_bbox(e), through)))
    }
}

/// One selected element, with what of it takes part.
#[derive(Debug)]
struct Entry {
    path: ElementPath,
    node: Node,
    shapes: Vec<Shape>,
    lines: Vec<Line>,
    texts: usize,
    /// The shapes that reach too far, and the lines.
    far: usize,
    far_lines: usize,
}

impl Entry {
    fn read(path: ElementPath, elem: Rc<Element>, resolver: &dyn ElementResolver) -> Entry {
        let mut e = Entry { path, node: Node::Rest(elem.clone(), Why::Nothing), shapes: Vec::new(), lines: Vec::new(), texts: 0, far: 0, far_lines: 0 };
        e.node = e.collect(elem, Around { over: None, opacity: 1.0, transformed: false }, resolver);
        e
    }

    fn collect(&mut self, was: Rc<Element>, around: Around, resolver: &dyn ElementResolver) -> Node {
        if was.locked() {
            return self.locked(was.clone(), &was, around.over);
        }
        self.counted(was.clone(), was, around, resolver)
    }

    /// A locked element, which counts as `elem`. For the notice a text is a text
    /// all the same and a line a line; into a group nobody looks.
    fn locked(&mut self, was: Rc<Element>, elem: &Rc<Element>, over: Option<Transform>) -> Node {
        let why = match &**elem {
            Element::Text(_) | Element::TextPath(_) => {
                self.texts += 1;
                Why::Text
            }
            _ if is_line(elem, over) => Why::Line,
            _ => Why::Locked,
        };
        Node::Rest(was, why)
    }

    /// `elem` is what `was` counts as.
    fn counted(&mut self, was: Rc<Element>, elem: Rc<Element>, around: Around, resolver: &dyn ElementResolver) -> Node {
        match &*elem {
            Element::Text(_) | Element::TextPath(_) => {
                self.texts += 1;
                Node::Rest(was, Why::Text)
            }
            Element::Group(GroupElem { children, common, .. }) | Element::Layer(LayerElem { children, common, .. }) => {
                let around = around.within(common);
                let members = children.iter().map(|c| self.collect(c.clone(), around, resolver)).collect();
                Node::Group { was, elem: elem.clone(), members }
            }
            Element::Live(LiveVariant::Reference(r)) => {
                // What it draws is read without itself, or one that draws
                // itself would never end.
                let Some(mut plain) = r.detached(resolver) else { return Node::Rest(was, Why::Nothing) };
                clear_ids(&mut plain);
                plain.common_mut().id = r.common.id.clone();
                let within = Within { outside: resolver, original: &r.target };
                let before = self.shapes.len();
                let node = self.counted(was, Rc::new(plain), around, &within);
                // One element that comes of it has the instance's id.
                if let [only] = &mut self.shapes[before..] {
                    only.id = r.common.id.clone();
                }
                node
            }
            Element::Live(LiveVariant::Transformed(t)) => match t.released() {
                Element::Live(LiveVariant::Transformed(same)) if same == *t => self.shape(was, elem, around, resolver),
                child if child.locked() => self.locked(was, &Rc::new(child), around.over),
                child => self.counted(was, Rc::new(child), Around { transformed: true, ..around }, resolver),
            },
            _ if is_line(&elem, around.over) => {
                let frame = composed(around.over, elem.common().transform);
                let (own, painted) = pieces_of(&elem, frame);
                let pieces: Vec<Piece> = own.iter().map(|p| Piece { sides: placed(&p.sides, frame), closed: p.closed }).collect();
                let sides = || pieces.iter().flat_map(|p| &p.sides);
                if sides().next().is_none() {
                    return Node::Rest(was, Why::Line);
                }
                if !sides().all(Side::is_in_reach) {
                    self.far_lines += 1;
                    return Node::Rest(was, Why::Line);
                }
                self.lines.push(Line { elem, frame, own, pieces, painted });
                Node::Line(self.lines.len() - 1, was)
            }
            _ => self.shape(was, elem, around, resolver),
        }
    }

    fn shape(&mut self, was: Rc<Element>, elem: Rc<Element>, around: Around, resolver: &dyn ElementResolver) -> Node {
        let mut found = leaves(&elem, around.over, resolver, &mut VisitSet::new());
        let leaf = match (found.len(), &*elem) {
            (0, _) => None,
            (1, e) if !matches!(e, Element::Live(LiveVariant::Transformed(_))) => found.pop(),
            // As it is shown.
            _ => Some(Leaf {
                frame: composed(around.over, elem.common().transform), outline: united(found), elem: elem.clone(),
            }),
        };
        match leaf {
            Some(leaf) if has_area(std::slice::from_ref(&leaf.outline)) => {
                let opacity = around.opacity * elem.common().opacity;
                let id = elem.common().id.clone();
                self.shapes.push(Shape { leaf, opacity, transformed: around.transformed, paint: shown_paint(&elem, around.over, resolver), id });
                Node::Shape(self.shapes.len() - 1, was)
            }
            Some(leaf) if !leaf.outline.is_in_reach() => {
                self.far += 1;
                Node::Rest(was, Why::Far)
            }
            _ => Node::Rest(was, Why::Nothing),
        }
    }

    fn is_group(&self) -> bool {
        matches!(self.node, Node::Group { .. })
    }

    fn elem(&self) -> &Rc<Element> {
        match &self.node {
            Node::Shape(_, e) | Node::Line(_, e) | Node::Rest(e, _) | Node::Group { was: e, .. } => e,
        }
    }

    /// The element as it counts.
    fn counts_as(&self) -> &Rc<Element> {
        match &self.node {
            Node::Shape(i, _) => &self.shapes[*i].leaf.elem,
            Node::Line(i, _) => &self.lines[*i].elem,
            Node::Rest(e, _) => e,
            Node::Group { elem, .. } => elem,
        }
    }

    fn leaves(&self) -> Vec<Leaf> {
        self.shapes.iter().map(|s| s.leaf.clone()).collect()
    }

    fn had_id(&self) -> bool {
        self.elem().common().id.is_some() || self.counts_as().common().id.is_some()
            || self.shapes.iter().any(|s| s.leaf.elem.common().id.is_some())
    }
}

#[derive(Clone, Copy)]
struct Around {
    over: Option<Transform>,
    opacity: f64,
    transformed: bool,
}

impl Around {
    fn within(self, group: &CommonProps) -> Around {
        Around { over: composed(self.over, group.transform), opacity: self.opacity * group.opacity, ..self }
    }
}

fn placed(sides: &[Side], frame: Option<Transform>) -> Vec<Side> {
    frame.map_or_else(|| sides.to_vec(), |t| sides.iter().map(|s| s.mapped(&t)).collect())
}

/// The pieces of a line in its own numbers, and how many sides of each are
/// painted. One without a side is none here.
fn pieces_of(elem: &Element, frame: Option<Transform>) -> (Vec<Piece>, Vec<usize>) {
    let open = |sides: Vec<Side>| {
        let n = sides.len();
        (vec![Piece { sides, closed: false }], vec![n])
    };
    match elem {
        Element::Line(l) => open(vec![Side::line((l.x1, l.y1), (l.x2, l.y2))]),
        Element::Polyline(p) => open(p.points.windows(2).filter(|w| w[0] != w[1]).map(|w| Side::line(w[0], w[1])).collect()),
        Element::Path(p) => path_pieces(&p.d)
            .iter()
            .map(|piece| piece_sides(piece))
            .filter(|(sides, _)| !sides.is_empty())
            .map(|(sides, z)| {
                let closed = is_closed(&sides, z, frame);
                let open = sides.len();
                let sides = if closed { closed_ring(sides) } else { sides };
                let painted = if z { sides.len() } else { open };
                (Piece { sides, closed }, painted)
            })
            .unzip(),
        _ => (Vec::new(), Vec::new()),
    }
}

/// Whether a piece ends where it began, seen in the operands' parent.
fn is_closed(sides: &[Side], z: bool, frame: Option<Transform>) -> bool {
    z || sides.first().zip(sides.last()).is_none_or(|(a, b)| near(a.a, b.b, frame))
}

fn near(a: Pt, b: Pt, frame: Option<Transform>) -> bool {
    let to = |p: Pt| frame.map_or(p, |t| t.apply_point(p.0, p.1));
    dist(to(a), to(b)) < TOUCH
}

/// Whether an element is cut like a line: BOOLEAN.md, the table of *Which
/// elements take part*. The lengths are those of the operands' parent.
fn is_line(elem: &Rc<Element>, over: Option<Transform>) -> bool {
    let frame = composed(over, elem.common().transform);
    match &**elem {
        Element::Line(_) => true,
        Element::Polyline(p) => {
            p.fill.is_none() && p.fill_gradient.is_none()
                && !p.points.first().zip(p.points.last()).is_some_and(|(a, b)| near(*a, *b, frame))
        }
        Element::Path(p) if p.fill.is_none() && p.fill_gradient.is_none() => {
            let closed = path_pieces(&p.d).iter().map(|piece| piece_sides(piece)).all(|(sides, z)| is_closed(&sides, z, frame));
            let outline = Outline::from_path(&p.d, p.fill_rule.into());
            !closed || !has_area(&[frame.map_or_else(|| outline.clone(), |t| outline.mapped(&t))])
        }
        _ => false,
    }
}

/// The paint of a shape as the drawing shows it, under `over`.
fn shown_paint(elem: &Rc<Element>, over: Option<Transform>, resolver: &dyn ElementResolver) -> Paint {
    first_with_area(elem, over, 1.0, resolver).map_or_else(|| Paint::of(elem, over), |(paint, _)| paint)
}

/// The paint of the first leaf that has an area where all counts, as in a
/// compound shape, and the product of the opacities from `elem` down to it.
fn first_with_area(elem: &Rc<Element>, over: Option<Transform>, above: f64, resolver: &dyn ElementResolver) -> Option<(Paint, f64)> {
    let common = elem.common();
    match &**elem {
        Element::Group(GroupElem { children, .. }) | Element::Layer(LayerElem { children, .. }) => {
            let (over, above) = (composed(over, common.transform), above * common.opacity);
            children.iter().find_map(|c| first_with_area(c, over, above, resolver))
        }
        Element::Live(LiveVariant::Reference(r)) => {
            let plain = Rc::new(r.detached(resolver)?);
            first_with_area(&plain, over, above, &Within { outside: resolver, original: &r.target })
        }
        Element::Live(LiveVariant::Transformed(t)) => {
            let released = t.released();
            if !matches!(&released, Element::Live(LiveVariant::Transformed(same)) if same == t) {
                return first_with_area(&Rc::new(released), over, above, resolver);
            }
            // As it is drawn: what is under the operation, mapped.
            let (over, above) = (composed(over, common.transform), above * common.opacity);
            match &*t.child {
                Element::Live(LiveVariant::Reference(r)) => {
                    let mut around = GroupElem { children: vec![r.drawn(resolver)?], common: r.common.clone(), isolated_blending: false, knockout_group: false };
                    around.common.id = None;
                    let mapped = crate::geometry::transformed::map_element_geometry(&Element::Group(around), &t.matrix);
                    first_with_area(&Rc::new(mapped), over, above, &Within { outside: resolver, original: &r.target })
                }
                child => Some((Paint::of(child, composed(over, Some(t.matrix))), above * child.common().opacity)),
            }
        }
        _ => {
            let found = leaves(elem, over, resolver, &mut VisitSet::new());
            let outlines: Vec<Outline> = found.into_iter().map(|l| l.outline).collect();
            has_area(&outlines).then(|| (Paint::of(elem, over), above * common.opacity))
        }
    }
}

/// The selected elements in the order of the document, when there are two or
/// more with the same parent; `depth` is the least length of their paths.
fn selected(doc: &Document, depth: usize) -> Option<Vec<Entry>> {
    let paths: BTreeSet<&ElementPath> = doc.selection.iter().map(|es| &es.path).collect();
    let first = *paths.first()?;
    let (_, parent) = first.split_last()?;
    if paths.len() < 2 || first.len() < depth || paths.iter().any(|p| p.split_last().is_none_or(|(_, q)| q != parent)) {
        return None;
    }
    let resolver = DocResolver::new(doc);
    let mut out = Vec::new();
    for p in &paths {
        let elem = doc.get_element(p)?;
        // What stands in a locked group or layer is locked too.
        out.push(Entry::read((*p).clone(), Rc::new(elem.clone()), &resolver));
    }
    let within_locked = (1..first.len()).any(|n| doc.get_element(&first[..n].to_vec()).is_some_and(|e| e.locked()));
    if within_locked {
        for e in &mut out {
            let was = e.elem().clone();
            *e = Entry { path: e.path.clone(), node: Node::Rest(was.clone(), Why::Locked), shapes: Vec::new(), lines: Vec::new(), texts: 0, far: 0, far_lines: 0 };
            e.node = e.locked(was.clone(), &was, None);
        }
    }
    Some(out)
}

// ---------------------------------------------------------------------------
// What is told
// ---------------------------------------------------------------------------

/// Why an element without a shape cannot cut: a group for its undermost
/// member's reason.
fn reason(node: &Node) -> Why {
    match node {
        Node::Line(..) => Why::Line,
        Node::Rest(_, why) => *why,
        Node::Group { members, .. } => members.first().map_or(Why::Nothing, reason),
        Node::Shape(..) => Why::Nothing,
    }
}

/// What the notice `boolean_left_out_notice` tells. Its sentences are in the
/// YAML, one for each of these.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Told {
    /// The cutter cannot cut: "text", "line", "locked", "far", "nothing".
    CannotCut(&'static str),
    Texts(usize),
    /// So many reach too far.
    Far(usize),
    Lines(usize),
}

impl Told {
    /// The parameters of the notice.
    pub fn params(self) -> serde_json::Map<String, serde_json::Value> {
        let (what, many) = match self {
            Told::CannotCut(who) => (format!("cutter_{who}"), false),
            Told::Texts(n) => ("texts".into(), n > 1),
            Told::Far(n) => ("far".into(), n > 1),
            Told::Lines(n) => ("lines".into(), n > 1),
        };
        [("what".to_string(), what.into()), ("many".to_string(), many.into())].into_iter().collect()
    }
}

fn cannot_cut(node: &Node) -> Told {
    Told::CannotCut(match reason(node) {
        Why::Text => "text",
        Why::Line => "line",
        Why::Locked => "locked",
        Why::Far => "far",
        Why::Nothing => "nothing",
    })
}

/// The texts of what takes no part, else what reaches too far; of lines only
/// `with_lines`, where a line would have taken part.
fn texts_or_far<'a>(left: impl Iterator<Item = &'a Entry>, with_lines: bool) -> Option<Told> {
    let far_of = |e: &Entry| e.far + if with_lines { e.far_lines } else { 0 };
    let (texts, far) = left.fold((0, 0), |n, e| (n.0 + e.texts, n.1 + far_of(e)));
    if texts > 0 { Some(Told::Texts(texts)) } else { (far > 0).then_some(Told::Far(far)) }
}

fn lines_left(n: usize) -> Option<Told> {
    (n > 0).then_some(Told::Lines(n))
}

// ---------------------------------------------------------------------------
// The nine operations
// ---------------------------------------------------------------------------

/// What becomes of the shapes of one operand.
#[derive(Debug, Clone, PartialEq)]
enum Made {
    /// The operation takes nothing of it.
    Same,
    /// These are its results; none when nothing is left.
    Parts(Vec<Region>),
}

/// One of the nine operations on what is selected. An unknown name does
/// nothing. `mint` gives new ids.
pub fn operate(doc: &Document, op: &str, options: &BooleanOptions, mint: &mut dyn FnMut() -> String) -> Outcome {
    let Some(entries) = selected(doc, 2) else { return Outcome::default() };
    let last = entries.len() - 1;
    let cutter = match op {
        "subtract_front" | "crop" => Some(last),
        "subtract_back" => Some(0),
        "union" | "intersection" | "exclude" | "divide" | "trim" | "merge" => None,
        _ => return Outcome::default(),
    };
    if let Some(c) = cutter.filter(|c| entries[*c].shapes.is_empty()) {
        return Outcome { edit: None, told: Some(cannot_cut(&entries[c].node)) };
    }
    let told = texts_or_far(entries.iter(), op != "union");
    // In Union every line takes no part.
    let takes_part = |e: &Entry| !e.shapes.is_empty() || op != "union" && !e.lines.is_empty();
    let operands: Vec<usize> = (0..entries.len()).filter(|i| takes_part(&entries[*i])).collect();
    let shapes: Vec<usize> = (0..entries.len()).filter(|i| !entries[*i].shapes.is_empty()).collect();
    let enough = match op {
        "union" | "intersection" | "exclude" => shapes.len() >= 2,
        _ => operands.len() >= 2 && !shapes.is_empty(),
    };
    if !enough {
        return Outcome { edit: None, told };
    }
    let mut work = Work { doc, op, options, entries: &entries, operands, shapes, cutter, ids: doc.element_ids(), mint };
    let done = match op {
        "union" | "intersection" | "exclude" => work.one_of_all(),
        "divide" => work.divided(),
        _ => work.one_of_each(),
    };
    Outcome { edit: done.and_then(|d| work.placed(d)), told }
}

struct Work<'a> {
    doc: &'a Document,
    op: &'a str,
    options: &'a BooleanOptions,
    entries: &'a [Entry],
    /// The entries that take part, and those of them with a shape.
    operands: Vec<usize>,
    shapes: Vec<usize>,
    cutter: Option<usize>,
    ids: std::collections::HashSet<String>,
    mint: &'a mut dyn FnMut() -> String,
}

/// What an operation leaves in the place of each entry.
struct Done {
    at: Vec<Slot>,
}

/// What stands where an operand stood.
#[derive(Default)]
struct Slot {
    results: Vec<Rc<Element>>,
    /// The operand itself where it is as it was, or the group that stays of it.
    stays: Option<Rc<Element>>,
    /// Whether the results lie above what stays.
    above: bool,
}

impl Slot {
    fn len(&self) -> usize {
        self.results.len() + usize::from(self.stays.is_some())
    }
}

/// For each line of an entry what is left of it, None where it is not cut.
type Cut = Vec<Option<Vec<Rc<Element>>>>;

impl Work<'_> {
    fn new_id(&mut self) -> Option<String> {
        crate::document::artboard::mint_unique_ids(1, &mut self.ids, self.mint).and_then(|mut v| v.pop())
    }

    fn outlines(&self) -> Vec<Vec<Outline>> {
        self.shapes.iter().map(|i| self.entries[*i].shapes.iter().map(|s| s.leaf.outline.clone()).collect()).collect()
    }

    /// What leads into the operands' own numbers when all shapes wear one and
    /// the same transform and no group around them has one: there their rings
    /// begin where they always did.
    fn home(&self) -> Option<Transform> {
        let mut shapes = self.shapes.iter().flat_map(|i| &self.entries[*i].shapes);
        let one = shapes.next()?.leaf.frame?;
        let own = |s: &Shape| s.leaf.frame == Some(one) && s.leaf.elem.common().transform == Some(one);
        self.shapes.iter().flat_map(|i| &self.entries[*i].shapes).all(own).then(|| one.inverse()).flatten()
    }

    /// Union, Intersection and Exclude.
    fn one_of_all(&mut self) -> Option<Done> {
        let op = self.op;
        let keep = |c: &[bool]| match op {
            "union" => c.contains(&true),
            "intersection" => !c.contains(&false),
            _ => c.iter().filter(|c| **c).count() % 2 == 1,
        };
        let region = with_net_at(self.home(), &self.outlines(), |net| net.region(&keep, Whose::All))?;
        let made = self.united(&region, &self.shapes.clone(), None);
        let line = |covers: &[Cover]| match op {
            "intersection" => !covers.contains(&Cover::Out),
            _ => covers.contains(&Cover::On) || covers.iter().filter(|c| **c == Cover::In).count() % 2 == 0,
        };
        let mut done = self.nothing_yet();
        done.at[self.shapes[0]].results.extend(made);
        for i in self.operands.clone() {
            let cut = if op == "union" { vec![None; self.entries[i].lines.len()] } else { self.cut_lines(i, |_, c| line(c)) };
            self.rest_of(i, &cut, &mut done);
        }
        Some(done)
    }

    /// Subtract Front and Back, Crop, Trim and Merge.
    fn one_of_each(&mut self) -> Option<Done> {
        let cutter = self.cutter.and_then(|c| self.shapes.iter().position(|i| *i == c));
        let op = self.op;
        // Whether the operation takes what these shapes cover from shape i.
        let takes = |i: usize, c: &[bool]| match cutter {
            Some(k) => c[k] != (op == "crop"),
            None => c[i + 1..].contains(&true),
        };
        let outlines = self.outlines();
        let joins = |made: &[Option<Made>]| if op == "merge" { self.same_fill(made) } else { Vec::new() };
        let (made, merged) = with_net_at(self.home(), &outlines, |net| {
            let mut made: Vec<Option<Made>> = Vec::new();
            for i in 0..outlines.len() {
                made.push(if Some(i) == cutter { None } else { Some(trimmed(net, &outlines, i, |c| takes(i, c))?) });
            }
            let mut merged = Vec::new();
            for group in joins(&made) {
                let keep = |c: &[bool]| c.iter().rposition(|c| *c).is_some_and(|top| group.contains(&top));
                merged.push((group.clone(), net.region(&keep, Whose::All)?));
            }
            Some((made, merged))
        })?;
        let mut done = self.nothing_yet();
        for i in self.operands.clone() {
            if Some(i) == self.cutter {
                self.rest_of(i, &vec![None; self.entries[i].lines.len()], &mut done);
                continue;
            }
            let at = self.shapes.iter().position(|s| *s == i);
            let cutter = self.cutter;
            // The numbers of the covers are those of the shapes.
            let above: Vec<usize> = (0..self.shapes.len()).filter(|k| self.shapes[*k] > i).collect();
            let k = cutter.and_then(|c| self.shapes.iter().position(|s| *s == c));
            let cut = self.cut_lines(i, |_, c| match k {
                Some(k) if op == "crop" => c[k] != Cover::Out,
                Some(k) => c[k] != Cover::In,
                None => above.iter().all(|a| c[*a] != Cover::In),
            });
            let Some(at) = at else {
                self.rest_of(i, &cut, &mut done);
                continue;
            };
            let group = merged.iter().find(|(g, _)| g.contains(&at));
            match (group, &made[at]) {
                (Some((g, region)), _) => {
                    self.rest_of(i, &cut, &mut done);
                    if g[0] == at {
                        let of: Vec<usize> = g.iter().map(|k| self.shapes[*k]).collect();
                        let fill = self.entries[i].shapes[0].paint.clone();
                        done.at[i].results.extend(self.united(region, &of, Some(fill)));
                    }
                }
                (None, Some(Made::Same)) => self.unchanged(i, &cut, &mut done),
                (None, Some(Made::Parts(parts))) => {
                    self.rest_of(i, &cut, &mut done);
                    for r in parts.iter().filter(|r| !r.is_empty()) {
                        let made = self.single(i, at, r, None, &done);
                        done.at[i].results.extend(made);
                    }
                }
                (None, None) => {}
            }
        }
        Some(done)
    }

    /// The groups of results that Merge unites, by the numbers of their shapes.
    fn same_fill(&self, made: &[Option<Made>]) -> Vec<Vec<usize>> {
        let paint = |k: usize| &self.entries[self.shapes[k]].shapes[0].paint;
        let filled = |k: usize| paint(k).fill.is_some() || paint(k).fill_gradient.is_some();
        let left = |k: usize| match &made[k] {
            Some(Made::Same) => true,
            Some(Made::Parts(p)) => p.iter().any(|r| !r.is_empty()),
            None => false,
        };
        let mut groups: Vec<Vec<usize>> = Vec::new();
        for k in (0..made.len()).filter(|k| left(*k) && filled(*k)) {
            match groups.iter_mut().find(|g| paint(g[0]).same_fill(paint(k))) {
                Some(g) => g.push(k),
                None => groups.push(vec![k]),
            }
        }
        groups.retain(|g| g.len() > 1);
        groups
    }

    fn divided(&mut self) -> Option<Done> {
        let outlines = self.outlines();
        let (regions, thin): (Vec<(Vec<bool>, Region)>, Vec<bool>) = with_net_at(self.home(), &outlines, |net| {
            let mut out = Vec::new();
            for set in net.covers() {
                let top = set.iter().rposition(|c| *c)?;
                let region = net.region(&|c: &[bool]| c == set, Whose::One(top))?;
                if !region.is_empty() {
                    out.push((set, region));
                }
            }
            // One so thin that no circle fits into it has no region. It stays as
            // it is, unless what lies above covers it.
            let mut thin = Vec::new();
            for k in 0..outlines.len() {
                let none = !out.iter().any(|(s, _)| s[k]) && net.region(&|c: &[bool]| c[k], Whose::One(k))?.is_empty();
                thin.push(none && !lies_in_what_goes(&outlines, k, &|c: &[bool]| c[k + 1..].contains(&true)));
            }
            Some((out, thin))
        })?;
        // The list, built operand by operand. An entry is the set of the shapes
        // so far that cover it, or what is left of a line.
        enum Item {
            Region(Vec<bool>),
            /// (entry, line, what is left of it).
            Line(usize, usize, Left),
        }
        let mut list: Vec<Item> = Vec::new();
        // The parts of each line, by entry and line.
        let mut parts: Vec<Vec<Vec<Left>>> = self.entries.iter().map(|e| vec![Vec::new(); e.lines.len()]).collect();
        let mut n = 0;
        for i in self.operands.clone() {
            let entry = &self.entries[i];
            let above = if entry.shapes.is_empty() { n } else { n + 1 };
            for (k, line) in entry.lines.iter().enumerate() {
                let sets: Vec<&Vec<bool>> = list.iter().filter_map(|x| if let Item::Region(s) = x { Some(s) } else { None }).collect();
                for left in divided_line(line, &outlines, &sets, n, above) {
                    if !entry.is_group() {
                        list.push(Item::Line(i, k, left.clone()));
                    }
                    parts[i][k].push(left);
                }
            }
            if entry.shapes.is_empty() {
                continue;
            }
            let there = |set: &[bool]| regions.iter().any(|(s, _)| s[..set.len()] == *set);
            let with = |set: &[bool], more: bool| { let mut s = set.to_vec(); s.push(more); s };
            let mut next = Vec::new();
            for item in list {
                match item {
                    Item::Region(s) => next.extend([true, false].map(|more| with(&s, more)).into_iter().filter(|s| there(s)).map(Item::Region)),
                    line => next.push(line),
                }
            }
            let new = with(&vec![false; n], true);
            if there(&new) {
                next.push(Item::Region(new));
            }
            list = next;
            n += 1;
        }

        let owner = |set: &[bool]| set.iter().rposition(|c| *c).unwrap_or(0);
        // How many regions belong to a shape, and whether it is as it was.
        let own = |k: usize| regions.iter().filter(|(s, _)| owner(s) == k).count();
        let same = |k: usize| thin[k] || own(k) == 1 && regions.iter().filter(|(s, _)| s[k]).count() == 1;
        let mut done = self.nothing_yet();
        for i in self.operands.clone() {
            let mut cut: Cut = Vec::new();
            for (k, lefts) in parts[i].iter().enumerate() {
                cut.push(self.line_parts(i, k, lefts));
            }
            match self.shapes.iter().position(|s| *s == i) {
                Some(k) if same(k) => {
                    if !(self.options.divide_remove_unpainted && self.holds_only_unpainted(&self.entries[i].node, &self.entries[i])) {
                        self.unchanged(i, &cut, &mut done);
                    }
                }
                None if !self.entries[i].is_group() => {}
                _ => self.rest_of(i, &cut, &mut done),
            }
        }
        for item in list {
            match item {
                Item::Region(set) => {
                    let k = owner(&set);
                    let i = self.shapes[k];
                    let unpainted = self.options.divide_remove_unpainted && self.entries[i].shapes[0].paint.is_none();
                    if same(k) || unpainted {
                        continue;
                    }
                    let Some((_, region)) = regions.iter().find(|(s, _)| *s == set) else { continue };
                    let id = if own(k) > 1 { Some(self.new_id()) } else { None };
                    let made = self.single(i, k, region, id, &done);
                    done.at[i].results.extend(made);
                }
                Item::Line(i, k, left) => {
                    let line = &self.entries[i].lines[k];
                    if self.options.divide_remove_unpainted && line.elem.stroke().is_none() && line.elem.stroke_gradient().is_none() {
                        continue;
                    }
                    if parts[i][k].len() == 1 && left.is_whole(&line.pieces) {
                        done.at[i].stays = Some(self.entries[i].elem().clone());
                        continue;
                    }
                    let elems = self.of_line(i, k, &left, parts[i][k].len() > 1, true);
                    done.at[i].results.extend(elems);
                }
            }
        }
        Some(done)
    }

    /// Whether nothing is in an operand but shapes without paint.
    fn holds_only_unpainted(&self, node: &Node, e: &Entry) -> bool {
        match node {
            Node::Shape(k, _) => e.shapes[*k].paint.is_none(),
            Node::Group { members, .. } => members.iter().all(|m| self.holds_only_unpainted(m, e)),
            Node::Line(..) | Node::Rest(..) => false,
        }
    }

    /// The elements of a line of a group in Divide; None when it is not cut.
    fn line_parts(&mut self, i: usize, k: usize, lefts: &[Left]) -> Option<Vec<Rc<Element>>> {
        let line = &self.entries[i].lines[k];
        if let [one] = lefts {
            if one.is_whole(&line.pieces) {
                return None;
            }
        }
        if !self.entries[i].is_group() {
            return None;
        }
        Some(lefts.iter().flat_map(|l| self.of_line(i, k, l, lefts.len() > 1, true)).collect())
    }

    // -- where things go ----------------------------------------------------

    fn nothing_yet(&self) -> Done {
        Done { at: self.entries.iter().map(|_| Slot::default()).collect() }
    }

    /// An operand whose shapes stay as they are.
    fn unchanged(&self, i: usize, cut: &Cut, done: &mut Done) {
        done.at[i].stays = rebuilt(&self.entries[i].node, false, cut).0.pop();
    }

    /// An operand whose shapes are used up: a group stays with what else is in
    /// it, a line leaves its stretches. The results of a group lie directly
    /// below what stays of it, so that a text on a shape still lies on it;
    /// above only when all that is left lay below the shapes.
    fn rest_of(&self, i: usize, cut: &Cut, done: &mut Done) {
        let e = &self.entries[i];
        let (mut left, changed) = rebuilt(&e.node, true, cut);
        let slot = &mut done.at[i];
        if e.is_group() || !changed {
            slot.stays = left.pop();
            slot.above = all_left_lies_below(&e.node, cut);
        } else {
            slot.results.extend(left);
        }
    }

    /// The document with what each operand leaves in its place; None when that
    /// is each operand itself.
    fn placed(&self, mut done: Done) -> Option<(Document, PathRemap)> {
        for slot in &mut done.at {
            crate::geometry::element::keep_mask_ids_once(&mut slot.results);
        }
        let is_as_it_was = |i: usize| {
            let was = self.entries[i].elem();
            done.at[i].results.is_empty() && done.at[i].stays.as_ref().is_some_and(|e| Rc::ptr_eq(e, was) || e == was)
        };
        if self.operands.iter().all(|i| is_as_it_was(*i)) {
            return None;
        }
        let (_, parent) = self.entries.first()?.path.split_last()?;
        let at = |index: usize| [parent, &[index]].concat();
        let mut doc = self.doc.clone();
        let mut steps = Vec::new();
        for i in self.operands.iter().rev() {
            let (path, slot) = (&self.entries[*i].path, &done.at[*i]);
            match &slot.stays {
                Some(e) if is_as_it_was(*i) || e == self.entries[*i].elem() => {}
                Some(e) => doc = doc.replace_element(path, (**e).clone()),
                None => {
                    doc = doc.delete_element(path);
                    steps.push(PathRemap::Delete { del_path: path.clone() });
                }
            }
            let start = path[parent.len()] + usize::from(slot.stays.is_some() && slot.above);
            for (k, r) in slot.results.iter().enumerate() {
                doc = doc.insert_element_at(&at(start + k), (**r).clone());
                steps.push(PathRemap::Insert { parent: parent.to_vec(), index: start + k });
            }
        }
        // All that comes out is selected, and what was and took no part.
        let mut chosen = Vec::new();
        let (mut more, mut fewer) = (0, 0);
        for (i, e) in self.entries.iter().enumerate() {
            let now = e.path[parent.len()] + more - fewer;
            let n = if self.operands.contains(&i) { done.at[i].len() } else { 1 };
            chosen.extend((now..now + n).map(|k| ElementSelection::all(at(k))));
            (more, fewer) = (more + n, fewer + 1);
        }
        doc.selection = chosen.into_iter().collect();
        Some((doc, PathRemap::Sequence(steps)))
    }

    // -- what the results wear ----------------------------------------------

    /// A result of several operands, and of a group with several leaves.
    fn worn_by_several(&self, of: &[usize]) -> CommonProps {
        let commons: Vec<&CommonProps> = of.iter().flat_map(|i| &self.entries[*i].shapes).map(|s| s.leaf.elem.common()).collect();
        fn common_to_all<T: PartialEq + Clone>(all: &[&CommonProps], get: impl Fn(&CommonProps) -> T, plain: T) -> T {
            let mut values = all.iter().map(|c| get(c));
            let Some(first) = values.next() else { return plain };
            if values.all(|v| v == first) { first } else { plain }
        }
        let plain = CommonProps::default();
        let named: Vec<&CommonProps> = commons.iter().copied().filter(|c| c.name.is_some()).collect();
        let top = &self.entries[of[of.len() - 1]];
        CommonProps {
            opacity: top.shapes[0].opacity,
            mode: top.counts_as().common().mode,
            transform: common_to_all(&commons, |c| c.transform, None).filter(|t| t.inverse().is_some()),
            visibility: common_to_all(&commons, |c| c.visibility, plain.visibility),
            mask: common_to_all(&commons, |c| c.mask.clone(), None),
            tool_origin: common_to_all(&commons, |c| c.tool_origin.clone(), None),
            name: common_to_all(&named, |c| c.name.clone(), None),
            ..plain
        }
    }

    /// The result of several operands. `under` is the paint of the undermost,
    /// whose fill a united one of Merge has.
    fn united(&mut self, region: &Region, of: &[usize], under: Option<Paint>) -> Option<Rc<Element>> {
        let mut common = self.worn_by_several(of);
        let leaves: Vec<Vec<Leaf>> = self.shapes.iter().map(|i| if of.contains(i) { self.entries[*i].leaves() } else { Vec::new() }).collect();
        let made = of_several(region, &leaves, common.transform, self.options.remove_redundant_points)?;
        if of.iter().any(|i| self.entries[*i].had_id()) {
            common.id = self.new_id();
        }
        let top = &self.entries[of[of.len() - 1]].shapes[0].paint;
        Some(dressed(made, under.as_ref().unwrap_or(top), top, common))
    }

    /// The result of one operand. `at` is its number among the shapes, `id` a
    /// new id in the place of its own. What stays of a group is in `done`: it
    /// keeps an id that it has.
    fn single(&mut self, i: usize, at: usize, region: &Region, id: Option<Option<String>>, done: &Done) -> Option<Rc<Element>> {
        let e = &self.entries[i];
        let first = &e.shapes[0];
        let mut common = if e.shapes.len() > 1 { self.worn_by_several(&[i]) } else { first.leaf.elem.common().clone() };
        if e.is_group() && e.shapes.len() == 1 {
            common.opacity = first.opacity;
            common.mode = e.counts_as().common().mode;
        }
        common.transform = common.transform.filter(|t| t.inverse().is_some());
        let several = id.is_some();
        common.id = id.unwrap_or_else(|| {
            let is_instance = matches!(&**e.elem(), Element::Live(LiveVariant::Reference(_)));
            let own = match e.shapes.len() {
                1 => first.id.clone(),
                _ if is_instance || self.op == "divide" => e.elem().common().id.clone(),
                _ => None,
            };
            own.filter(|id| !done.at[i].stays.as_ref().is_some_and(|e| has_id(e, id)))
        });
        let whole = region.outline();
        let kept = if self.options.remove_redundant_points { tidy(&whole) } else { whole.clone() };
        // Width points and a brush stay with a path that is cut but not divided.
        let profile = match &*first.leaf.elem {
            Element::Path(p) if !several && !first.transformed => Some(p),
            _ => None,
        };
        let widths = profile.filter(|p| !p.width_points.is_empty() && region.rings.len() == 1).map(|p| {
            closed_share(p, region, at, common.transform, kept.rings.first().and_then(|r| r.first()).map(|s| s.a))
        });
        // Nothing of the old line is left: no width to keep.
        let widths = widths.filter(|w| !w.is_empty());
        let brush = profile.and_then(|p| p.stroke_brush.clone());
        let made = of_outline(&back(&kept, common.transform), widths.is_some() || brush.is_some())?;
        let made = match made {
            Element::Path(mut p) => {
                p.width_points = widths.unwrap_or_default();
                p.stroke_brush_overrides = profile.filter(|_| brush.is_some()).and_then(|p| p.stroke_brush_overrides.clone());
                p.stroke_brush = brush;
                Element::Path(p)
            }
            e => e,
        };
        Some(dressed(made, &first.paint, &first.paint, common))
    }

    // -- lines --------------------------------------------------------------

    /// What is left of each line of an entry. `keep` gets the way a stretch lies
    /// to each of the shapes.
    fn cut_lines(&mut self, i: usize, keep: impl Fn(usize, &[Cover]) -> bool) -> Cut {
        let entry = &self.entries[i];
        if entry.lines.is_empty() {
            return Vec::new();
        }
        let outlines = self.outlines();
        // An own shape of its group says nothing to a line: it is out of it.
        let own = self.shapes.iter().position(|s| *s == i);
        let mut out = Vec::new();
        for k in 0..entry.lines.len() {
            let line = &entry.lines[k];
            let mut others = outlines.clone();
            if let Some(own) = own {
                others[own] = Vec::new();
            }
            let stretches = line_cut::stretches(&line.pieces, &others);
            let is_inside = self.op == "intersection";
            let left = line_cut::kept(&line.pieces, &stretches, |c| {
                let mut c = c.to_vec();
                if let (Some(own), true) = (own, is_inside) {
                    c[own] = Cover::In;
                }
                keep(k, &c)
            });
            out.push(if left.is_whole(&line.pieces) { None } else { Some(self.of_line(i, k, &left, false, false)) });
        }
        out
    }

    /// The elements for what is left of a line. In Divide those of a line with
    /// several entries get new ids, and so do the several elements that width
    /// points make of one entry.
    fn of_line(&mut self, i: usize, k: usize, left: &Left, several: bool, divide: bool) -> Vec<Rc<Element>> {
        let line = &self.entries[i].lines[k];
        let widths: &[StrokeWidthPoint] = match &*line.elem {
            Element::Line(l) => &l.width_points,
            Element::Path(p) => &p.width_points,
            _ => &[],
        };
        let each: Vec<Vec<(usize, f64, f64)>> = if widths.is_empty() {
            if left.stretches.is_empty() { Vec::new() } else { vec![left.stretches.clone()] }
        } else {
            left.stretches.iter().map(|s| vec![*s]).collect()
        };
        let place = Place { bbox: gradient_bbox(&line.elem), frame: line.elem.common().transform };
        let made: Vec<Element> = each
            .iter()
            .map(|s| in_place(line_of(line, s, widths, self.options.remove_redundant_points), &place, &place))
            .collect();
        let many = made.len() > 1;
        made.into_iter()
            .enumerate()
            .map(|(n, mut e)| {
                if several || many && (divide || n > 0) {
                    e.common_mut().id = self.new_id();
                }
                Rc::new(e)
            })
            .collect()
    }
}

/// An element in its paint and with what it wears.
fn dressed(mut e: Element, fill: &Paint, stroke: &Paint, common: CommonProps) -> Rc<Element> {
    *e.common_mut() = common;
    let e = with_fill_gradient(&with_fill(&e, fill.fill), fill.fill_gradient.clone());
    let e = with_stroke_gradient(&with_stroke(&e, stroke.stroke), stroke.stroke_gradient.clone());
    Rc::new(in_place(e, &fill.place, &stroke.place))
}

/// `e` with its gradients, which are those of the places given, told anew for
/// its own box (BOOLEAN.md, *Gradients*).
fn in_place(e: Element, fill: &Place, stroke: &Place) -> Element {
    let old = |g: Option<&Gradient>| g.cloned().map(Box::new);
    let (of_fill, of_stroke) = (old(e.fill_gradient()), old(e.stroke_gradient()));
    if of_fill.is_none() && of_stroke.is_none() {
        return e;
    }
    let (of_fill, of_stroke) = (fill.on(&of_fill, &e), stroke.on(&of_stroke, &e));
    with_stroke_gradient(&with_fill_gradient(&e, of_fill), of_stroke)
}

/// Whether an element or one in it has this id.
fn has_id(e: &Element, id: &str) -> bool {
    e.common().id.as_deref() == Some(id) || e.children().is_some_and(|c| c.iter().any(|c| has_id(c, id)))
}

/// Whether all that is left in a group lay below the undermost of its shapes.
fn all_left_lies_below(node: &Node, cut: &Cut) -> bool {
    fn above(node: &Node, cut: &Cut, shape_below: &mut bool) -> bool {
        match node {
            Node::Shape(..) => {
                *shape_below = true;
                false
            }
            Node::Line(k, _) => *shape_below && !cut.get(*k).and_then(Option::as_ref).is_some_and(Vec::is_empty),
            Node::Rest(..) => *shape_below,
            Node::Group { members, .. } if members.is_empty() => *shape_below,
            Node::Group { members, .. } => members.iter().any(|m| above(m, cut, shape_below)),
        }
    }
    !above(node, cut, &mut false)
}

/// Shape `i` without what the operation takes, or that it takes nothing.
fn trimmed(net: &Net, outlines: &[Vec<Outline>], i: usize, takes: impl Fn(&[bool]) -> bool) -> Option<Made> {
    let lost = net.region(&|c: &[bool]| c[i] && takes(c), Whose::One(i))?;
    if lost.is_empty() {
        // One so thin that no circle fits into it has no region at all.
        let thin = net.region(&|c: &[bool]| c[i], Whose::One(i))?.is_empty();
        return Some(if thin && lies_in_what_goes(outlines, i, &takes) { Made::Parts(Vec::new()) } else { Made::Same });
    }
    Some(Made::Parts(vec![net.region(&|c: &[bool]| c[i] && !takes(c), Whose::One(i))?]))
}

/// Whether most places on a thin shape are among what the operation takes.
fn lies_in_what_goes(outlines: &[Vec<Outline>], i: usize, takes: &impl Fn(&[bool]) -> bool) -> bool {
    let places: Vec<Pt> = outlines[i].iter().flat_map(|o| o.sides()).flat_map(|s| [0.21, 0.5, 0.83].map(|t| s.at(t))).collect();
    let taken = places.iter().filter(|p| takes(&covers_at(outlines, **p))).count();
    2 * taken > places.len()
}

/// Which shapes cover a point.
fn covers_at(outlines: &[Vec<Outline>], p: Pt) -> Vec<bool> {
    outlines.iter().map(|s| s.iter().any(|o| inside(o.rule, winding(&o.rings, p, false)))).collect()
}

/// The entries of a line in Divide, in their order. `sets` are the regions so
/// far, by which of the first `n` shapes cover them; the shapes from `above`
/// on stand above the line and cover it.
fn divided_line(line: &Line, outlines: &[Vec<Outline>], sets: &[&Vec<bool>], n: usize, above: usize) -> Vec<Left> {
    let stretches = line_cut::stretches(&line.pieces, outlines);
    let outside = sets.len();
    let region = |s: &Stretch| {
        let below = &s.covers[..n];
        let first = |set: &[bool]| sets.iter().position(|r| r[..] == *set);
        if !below.contains(&Cover::On) {
            let set: Vec<bool> = below.iter().map(|c| *c == Cover::In).collect();
            return first(&set).unwrap_or(outside);
        }
        // Along a border: what lies on its two sides.
        let piece = &line.pieces[s.piece];
        let mid = 0.5 * (s.from + s.to);
        let i = (mid.floor() as usize).min(piece.sides.len() - 1);
        let (p, v) = (piece.sides[i].at(mid - i as f64), piece.sides[i].speed(mid - i as f64));
        let l = (v.0 * v.0 + v.1 * v.1).sqrt().max(f64::MIN_POSITIVE);
        let off = 2.0 * TOUCH / l;
        [1.0, -1.0]
            .iter()
            .filter_map(|way| {
                let at = covers_at(&outlines[..n], (p.0 - way * off * v.1, p.1 + way * off * v.0));
                let set: Vec<bool> = below.iter().zip(at).map(|(c, a)| match c { Cover::In => true, Cover::Out => false, Cover::On => a }).collect();
                first(&set)
            })
            .min()
            .unwrap_or(outside)
    };
    let mut order: Vec<usize> = Vec::new();
    for s in &stretches {
        let r = region(s);
        if !order.contains(&r) {
            order.push(r);
        }
    }
    let kept = line_cut::joined(&line.pieces, &stretches, |s| (!s.covers[above..].contains(&Cover::In)).then(|| region(s)));
    let mut kept: Vec<(usize, Left)> = kept;
    kept.sort_by_key(|(r, _)| order.iter().position(|o| o == r));
    kept.into_iter().map(|(_, left)| left).collect()
}

/// A node after the operation, and whether anything of it is changed: without
/// its shapes when they are `used`, its lines as `cut`. A group that is emptied
/// goes; one of which nothing took part stays.
fn rebuilt(node: &Node, used: bool, cut: &Cut) -> (Vec<Rc<Element>>, bool) {
    match node {
        Node::Rest(e, _) => (vec![e.clone()], false),
        Node::Shape(_, _) if used => (Vec::new(), true),
        Node::Shape(_, e) => (vec![e.clone()], false),
        Node::Line(k, e) => match cut.get(*k) {
            Some(Some(parts)) => (parts.clone(), true),
            _ => (vec![e.clone()], false),
        },
        Node::Group { was, elem, members } => {
            let each: Vec<(Vec<Rc<Element>>, bool)> = members.iter().map(|m| rebuilt(m, used, cut)).collect();
            if !each.iter().any(|e| e.1) {
                return (vec![was.clone()], false);
            }
            let children: Vec<Rc<Element>> = each.into_iter().flat_map(|e| e.0).collect();
            if children.is_empty() {
                return (Vec::new(), true);
            }
            let group = match &**elem {
                Element::Layer(l) => Element::Layer(LayerElem { children, ..l.clone() }),
                Element::Group(g) => Element::Group(GroupElem { children, ..g.clone() }),
                _ => return (vec![was.clone()], false),
            };
            (vec![Rc::new(group)], true)
        }
    }
}

// ---------------------------------------------------------------------------
// Lines and width points
// ---------------------------------------------------------------------------

/// One element for these stretches of a line, with everything it wore.
fn line_of(line: &Line, stretches: &[(usize, f64, f64)], widths: &[StrokeWidthPoint], remove_idle: bool) -> Element {
    // Each stretch as sides in the line's own numbers.
    let sides: Vec<(Vec<Side>, bool)> = stretches
        .iter()
        .map(|s| {
            let whole = line.own[s.0].closed && line_cut::whole(&line.own[s.0], s);
            let own = line_cut::sides_between(&line.own[s.0], s.1, s.2);
            if !remove_idle {
                return (own, whole);
            }
            let there = line_cut::sides_between(&line.pieces[s.0], s.1, s.2);
            let tidied = if whole { without_idle(&there) } else { open_without_idle(&there) };
            // Without an inverse nothing leads back into the line's own numbers.
            let same = tidied.len() == there.len() || line.frame.is_some_and(|t| t.inverse().is_none());
            (if same { own } else { placed(&tidied, line.frame.and_then(|t| t.inverse())) }, whole)
        })
        .collect();
    let share = match (widths.is_empty(), stretches) {
        (false, [one]) => {
            let own = &line.own[one.0];
            let places = Shares::new(&own.sides[..line.painted[one.0]]);
            let runs = line_runs(own, one, &places);
            width_share(widths, &runs)
        }
        _ => widths.to_vec(),
    };
    let ends = |s: &[Side]| (s[0].a, s[s.len() - 1].b);
    if let ([(s, false)], Element::Line(l)) = (&sides[..], &*line.elem) {
        let (a, b) = ends(s);
        return Element::Line(LineElem { x1: a.0, y1: a.1, x2: b.0, y2: b.1, width_points: share, ..l.clone() });
    }
    if let ([(s, false)], Element::Polyline(p)) = (&sides[..], &*line.elem) {
        let mut points: Vec<Pt> = s.iter().map(|s| s.a).collect();
        points.push(ends(s).1);
        return Element::Polyline(PolylineElem { points, ..p.clone() });
    }
    let mut d = Vec::new();
    for (s, whole) in &sides {
        let (a, _) = ends(s);
        d.push(PathCommand::MoveTo { x: a.0, y: a.1 });
        for (k, side) in s.iter().enumerate() {
            if !(*whole && k + 1 == s.len() && side.is_straight()) {
                d.push(side.command());
            }
        }
        if *whole {
            d.push(PathCommand::ClosePath);
        }
    }
    match &*line.elem {
        Element::Path(p) => Element::Path(PathElem { d, width_points: share, ..p.clone() }),
        e => {
            let Element::Path(mut p) = path(d, FillRule::default()) else { return e.clone() };
            p.common = e.common().clone();
            p.stroke = e.stroke().copied();
            p.stroke_gradient = e.stroke_gradient().cloned().map(Box::new);
            p.width_points = share;
            Element::Path(p)
        }
    }
}

/// Where the places of a piece lie along it, as shares of its length.
struct Shares {
    sides: Vec<Side>,
    before: Vec<f64>,
    total: f64,
}

impl Shares {
    fn new(sides: &[Side]) -> Shares {
        let mut total = 0.0;
        let before = sides.iter().map(|s| { let at = total; total += line_cut::length(s, 0.0, 1.0); at }).collect();
        Shares { sides: sides.to_vec(), before, total }
    }
    /// The share at `t` of the side `i`; None for a side that is not painted.
    fn at(&self, i: usize, t: f64) -> Option<f64> {
        let s = self.sides.get(i)?;
        (self.total > 0.0).then(|| if i + 1 == self.sides.len() && t == 1.0 { 1.0 } else { (self.before[i] + line_cut::length(s, 0.0, t)) / self.total })
    }
}

/// A part of a new line: how long it is, and from where to where it was on the
/// old one, as shares of that; None for what was not on it.
struct Run {
    length: f64,
    was: Option<(f64, f64)>,
}

fn line_runs(piece: &Piece, s: &(usize, f64, f64), places: &Shares) -> Vec<Run> {
    let n = piece.sides.len();
    let mut runs = Vec::new();
    let mut at = s.1;
    while at < s.2 {
        let i = at.floor();
        let end = s.2.min(i + 1.0);
        let k = i as usize % n;
        let was = places.at(k, at - i).zip(places.at(k, end - i));
        runs.push(Run { length: line_cut::length(&piece.sides[k], at - i, end - i), was });
        at = end;
    }
    runs
}

/// The width points of a cut path on the one new ring of its result, which
/// will begin at the anchor `first`.
fn closed_share(old: &PathElem, region: &Region, at: usize, worn: Option<Transform>, first: Option<Pt>) -> Vec<StrokeWidthPoint> {
    let rings: Vec<Shares> = path_pieces(&old.d)
        .iter()
        .map(|p| piece_sides(p))
        .filter(|(sides, _)| !sides.is_empty())
        .map(|(sides, z)| Shares::new(&if z { closed_ring(sides) } else { sides }))
        .collect();
    let home = worn.and_then(|t| t.inverse());
    let new = &region.rings[0];
    let begin = new.iter().position(|s| Some(s.side.a) == first).unwrap_or(0);
    let runs: Vec<Run> = new[begin..]
        .iter()
        .chain(&new[..begin])
        .map(|s| {
            let side = home.map_or(s.side, |t| s.side.mapped(&t));
            let own = s.sources.iter().find(|o| o.operand == at && o.leaf == 0);
            let was = own.and_then(|o| rings.get(o.ring).and_then(|r| r.at(o.index, o.t0).zip(r.at(o.index, o.t1))));
            Run { length: line_cut::length(&side, 0.0, 1.0), was }
        })
        .collect();
    width_share(&old.width_points, &runs)
}

/// The width points of a new line, so that it is everywhere as wide as the old
/// one was there.
fn width_share(old: &[StrokeWidthPoint], runs: &[Run]) -> Vec<StrokeWidthPoint> {
    // Parts that follow one another on the old line too are one.
    let mut joined: Vec<Run> = Vec::new();
    for r in runs {
        match (joined.last_mut(), r.was) {
            (Some(Run { length, was: Some(was) }), Some(next)) if (was.1 - next.0).abs() < 1e-12 && (was.1 > was.0) == (next.1 > next.0) => {
                was.1 = next.1;
                *length += r.length;
            }
            _ => joined.push(Run { ..*r }),
        }
    }
    let total: f64 = joined.iter().map(|r| r.length).sum();
    let mut out: Vec<StrokeWidthPoint> = Vec::new();
    let mut before = 0.0;
    for r in &joined {
        if let Some((from, to)) = r.was {
            let (lo, hi) = (from.min(to), from.max(to));
            let mut ts = vec![lo, hi];
            ts.extend(old.iter().map(|p| p.t).filter(|t| *t > lo && *t < hi));
            // Between two old points of which one is cut away the width does
            // not run evenly: some more points in between.
            for w in old.windows(2) {
                let (a, b) = (w[0].t, w[1].t);
                if b > lo && a < hi && !(a >= lo && b <= hi) {
                    ts.extend((1..8).map(|k| a + (b - a) * k as f64 / 8.0).filter(|t| *t > lo && *t < hi));
                }
            }
            ts.sort_by(f64::total_cmp);
            ts.dedup_by(|b, a| (*b - *a).abs() < 1e-9);
            if from > to {
                ts.reverse();
            }
            for t in ts {
                let along = if hi > lo { (t - from) / (to - from) } else { 0.0 };
                let (left, right) = evaluate_width_at(old, t);
                // The other way along it the two sides change places.
                let (width_left, width_right) = if from > to { (right, left) } else { (left, right) };
                let t = if total > 0.0 { ((before + along * r.length) / total).clamp(0.0, 1.0) } else { 0.0 };
                out.push(StrokeWidthPoint { t, width_left, width_right });
            }
        }
        before += r.length;
    }
    out.dedup_by(|b, a| b == a);
    out
}

// ---------------------------------------------------------------------------
// Compound shapes
// ---------------------------------------------------------------------------

/// A compound shape of what is selected and can go in (BOOLEAN.md, *Compound
/// shapes from the panel*).
pub fn make_compound(doc: &Document, operation: CompoundOperation) -> Outcome {
    let Some(entries) = selected(doc, 1) else { return Outcome::default() };
    let goes_in = |e: &Entry| !e.shapes.is_empty();
    let last = &entries[entries.len() - 1];
    if operation == CompoundOperation::SubtractFront && !goes_in(last) {
        return Outcome { edit: None, told: Some(cannot_cut(&last.node)) };
    }
    let left = || entries.iter().filter(|e| !goes_in(e));
    let told = texts_or_far(left(), false).or_else(|| {
        let lines = |node: &Node| lines_in(node);
        if operation == CompoundOperation::Union { None } else { lines_left(left().map(|e| lines(&e.node)).sum()) }
    });
    let operands: Vec<&Entry> = entries.iter().filter(|e| goes_in(e)).collect();
    if operands.len() < 2 {
        return Outcome { edit: None, told };
    }
    let top = operands[operands.len() - 1];
    // In a compound more has an area than the shapes: LIVE.md, *Compound shapes*.
    let (paint, opacity) = first_with_area(top.counts_as(), None, 1.0, &DocResolver::new(doc))
        .unwrap_or_else(|| (top.shapes[0].paint.clone(), top.shapes[0].opacity));
    let compound = Element::Live(LiveVariant::CompoundShape(CompoundShape {
        operation,
        operands: operands.iter().map(|e| e.elem().clone()).collect(),
        fill: paint.fill,
        stroke: paint.stroke,
        common: CommonProps { opacity, mode: top.counts_as().common().mode, ..CommonProps::default() },
    }));
    let mut new = doc.clone();
    let mut steps = Vec::new();
    for e in operands.iter().rev() {
        new = new.delete_element(&e.path);
        steps.push(PathRemap::Delete { del_path: e.path.clone() });
    }
    let at = operands[0].path.clone();
    new = new.insert_element_at(&at, compound);
    let Some((&index, parent)) = at.split_last() else { return Outcome { edit: None, told } };
    steps.push(PathRemap::Insert { parent: parent.to_vec(), index });
    let mut chosen = vec![index];
    for e in left() {
        let was = e.path[parent.len()];
        let gone = operands.iter().filter(|o| o.path[parent.len()] < was).count();
        chosen.push(if was > index { was - gone + 1 } else { was });
    }
    chosen.sort_unstable();
    new.selection = chosen.into_iter().map(|k| ElementSelection::all([parent, &[k]].concat())).collect();
    Outcome { edit: Some((new, PathRemap::Sequence(steps))), told }
}

/// The lines in what does not go in, themselves or in a group.
fn lines_in(node: &Node) -> usize {
    match node {
        Node::Line(..) | Node::Rest(_, Why::Line) => 1,
        Node::Group { members, .. } => members.iter().map(lines_in).sum(),
        _ => 0,
    }
}

#[cfg(test)]
#[path = "boolean_ops_tests.rs"]
mod tests;
