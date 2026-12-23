//! The painter that writes PDF (PRINT.md, What is printed): the walk that draws
//! the canvas draws the page, so the page is the drawing.
//!
//! What the canvas does with surfaces PDF does with transparency groups. A group
//! is a *form*, a stream of its own: an isolated layer is an isolated group, a
//! mask is a soft mask. A gradient is a shading, and one that fades is a shading
//! under a soft mask, as a shading has no transparency of its own. A page that
//! knocks out is its layers, each less what the ones above it cover: PDF has a
//! group for that, and not every reader draws it.

use unicode_segmentation::UnicodeSegmentation;

use crate::geometry::element::{BlendMode, Color, FillRule, LineCap, LineJoin, PathCommand, StrokeAlign, Transform};
use crate::geometry::pdf::{push_num, push_path, PdfBuilder};
use crate::geometry::pdf_faces;
use crate::geometry::pdf_letters::{self, Pictures, PrintedFace, RasterRun, RunPicture};
use crate::painter::capability::Capability;
use crate::painter::{Brush, ColorStop, EllipseArc, Mask, Painter, Rect, StrokeStyle, TextRun};

/// A stream being written: a page, or a group in one.
struct Stream {
    out: String,
    /// From the space in hand to the one it was begun in, innermost last.
    space: Vec<Transform>,
    /// From the space it was begun in to the page's.
    to_page: Transform,
    /// The open groups: their alphas multiplied, and the innermost's mode.
    groups: Vec<(f64, BlendMode)>,
    /// What it names, as `(kind, name, object)`.
    uses: Vec<(&'static str, String, usize)>,
    /// The soft mask its layer is put down through.
    mask: Option<usize>,
}

impl Stream {
    fn new(to_page: Transform) -> Self {
        Self { out: String::new(), space: vec![Transform::IDENTITY], to_page, groups: vec![(1.0, BlendMode::Normal)], uses: vec![], mask: None }
    }

    fn here(&self) -> Transform {
        *self.space.last().expect("a pop for each push")
    }

    /// From the space in hand to the page's.
    fn on_page(&self) -> Transform {
        self.to_page.multiply(&self.here())
    }

    /// The name for `object` in this stream.
    fn name(&mut self, kind: &'static str, object: usize) -> String {
        let name = format!("{}{object}", &kind[..1]);
        if !self.uses.iter().any(|(_, n, _)| *n == name) {
            self.uses.push((kind, name.clone(), object));
        }
        name
    }

    fn resources(&self) -> String {
        let mut out = String::from("<<");
        for kind in ["ExtGState", "Font", "Pattern", "Shading", "XObject"] {
            let of_kind: Vec<_> = self.uses.iter().filter(|(k, _, _)| *k == kind).collect();
            if !of_kind.is_empty() {
                out += &format!(" /{kind} <<{}>>", of_kind.iter().map(|(_, n, o)| format!(" /{n} {o} 0 R")).collect::<String>() + " ");
            }
        }
        out + " >>"
    }
}

/// What a colour is put on: the inside of a path or a letter, its edge, or both as
/// one thing.
#[derive(Clone, Copy, PartialEq)]
enum On { Inside, Edge, Both }

/// What letters are drawn with.
#[derive(Clone, Copy)]
struct Ink<'a> {
    brush: &'a Brush,
    alpha: f64,
    /// Their edges, in this style, and not their insides.
    edge: Option<&'a StrokeStyle>,
    /// The text is on the page already, under this: a reader is told that this says
    /// nothing more, and those that listen to that find it once (poppler; Quartz does
    /// not, nor in a page that Chrome makes. MEASURED 2026-12-22).
    said: bool,
}

/// What is being bracketed, innermost last.
enum Open {
    Layer { alpha: f64, mode: BlendMode },
    Mask(Mask),
    /// A knockout group's children so far, each its shape and, once it is closed,
    /// what it paints.
    Knockout(Vec<(Stream, Option<Stream>)>),
    /// A child's shape.
    Shape,
}

/// Writes one page. Finished by [`PdfPainter::finish`].
pub(crate) struct PdfPainter<'a> {
    file: &'a mut PdfBuilder,
    /// The page's box, which nothing shows outside of.
    page: Rect,
    streams: Vec<Stream>,
    open: Vec<Open>,
    /// Whether anything was blended, so that the paper under it matters.
    pub blended: bool,
}

impl<'a> PdfPainter<'a> {
    /// A page whose own space, up the page, is `page`.
    pub fn new(file: &'a mut PdfBuilder, page: Rect) -> Self {
        Self { file, page, streams: vec![Stream::new(Transform::IDENTITY)], open: vec![], blended: false }
    }

    /// Write operators as they are, in the page's own space.
    pub fn write(&mut self, operators: &str) {
        self.top().out.push_str(operators);
    }

    /// How much is written: a place for [`PdfPainter::write_at`].
    pub fn written(&self) -> usize {
        self.streams[0].out.len()
    }

    /// Write operators on the page at a place kept earlier.
    pub fn write_at(&mut self, place: usize, operators: &str) {
        self.streams[0].out.insert_str(place, operators);
    }

    /// The name of a font, to write with.
    pub fn font_name(&mut self, font: usize) -> String {
        self.top().name("Font", font)
    }

    /// The page's content and its resources.
    pub fn finish(mut self) -> (String, String) {
        assert!(self.open.is_empty() && self.streams.len() == 1, "a bracket was left open");
        let page = self.streams.pop().expect("the page");
        let resources = page.resources();
        (page.out, resources)
    }

    fn top(&mut self) -> &mut Stream {
        self.streams.last_mut().expect("the page")
    }

    /// The page's box seen from the space in hand: as much as a group or a mask
    /// there need hold.
    fn visible(&self) -> Rect {
        let s = self.streams.last().expect("the page");
        let Some(back) = s.on_page().inverse() else { return Rect { x: 0.0, y: 0.0, w: 0.0, h: 0.0 } };
        let Rect { x, y, w, h } = self.page;
        let at = [(x, y), (x + w, y), (x, y + h), (x + w, y + h)].map(|(x, y)| back.apply_point(x, y));
        let (x0, x1) = (at.iter().map(|p| p.0).fold(f64::MAX, f64::min), at.iter().map(|p| p.0).fold(f64::MIN, f64::max));
        let (y0, y1) = (at.iter().map(|p| p.1).fold(f64::MAX, f64::min), at.iter().map(|p| p.1).fold(f64::MIN, f64::max));
        Rect { x: x0, y: y0, w: x1 - x0, h: y1 - y0 }
    }

    /// Start a group whose space is the space in hand.
    fn begin(&mut self) {
        let s = self.streams.last().expect("the page");
        let to_page = s.on_page();
        self.streams.push(Stream::new(to_page));
    }

    /// End the group begun last and write it, as an object. `how` is what it says
    /// of itself beyond being transparent.
    fn end(&mut self, how: &str) -> (usize, Option<usize>) {
        let s = self.streams.pop().expect("a group");
        (self.form(&s.out, &s.resources(), how), s.mask)
    }

    /// A group with `content`, in the space in hand.
    ///
    /// Its own space is the page's, and `content` starts by going to the one in
    /// hand. The standard places a gradient in the own space of the group that names
    /// it, and Quartz places it on the page (MEASURED 2026-12-21: a gradient under a
    /// mask was one flat colour in Preview). Where the two spaces are one, every
    /// reader has it in its place. ⛔ Not by the group's `/Matrix`: under one, Quartz
    /// loses the masks inside the group. [`PdfPainter::on_page`] has the operators.
    fn form(&mut self, content: &str, resources: &str, how: &str) -> usize {
        let here = self.top().on_page();
        let Rect { x, y, w, h } = self.page;
        let mut bbox = String::new();
        for n in [x, y, x + w, y + h] { push_num(&mut bbox, n); }
        self.file.write_stream(&format!(
            "/Type /XObject /Subtype /Form /BBox [{}] /Group << /S /Transparency {how} >> /Resources {resources}", bbox.trim_end()),
            &format!("{} cm\n{content}", six(&here)))
    }

    /// Write `operators`, which put a group down or set a mask, in the page's space,
    /// and go on in the one in hand. Nothing where there is no way back from that:
    /// nothing shows there.
    fn on_page(&mut self, operators: &str) {
        let here = self.top().on_page();
        let Some(back) = here.inverse() else { return };
        self.top().out.push_str(&format!("{} cm\n{operators}{} cm\n", six(&back), six(&here)));
    }

    /// Set the graphics state `state`.
    fn set(&mut self, state: Option<String>, masked: bool) {
        match state {
            Some(g) if masked => self.on_page(&format!("/{g} gs\n")),
            Some(g) => self.top().out.push_str(&format!("/{g} gs\n")),
            None => {}
        }
    }

    /// The graphics state for an alpha, a mode and a mask. None for the plain one.
    fn state(&mut self, alpha: f64, mode: BlendMode, mask: Option<usize>) -> Option<String> {
        if alpha >= 1.0 && mode == BlendMode::Normal && mask.is_none() { return None; }
        self.blended |= mode != BlendMode::Normal;
        let mut d = String::from("<< /Type /ExtGState ");
        if alpha < 1.0 {
            for key in ["/ca ", "/CA "] { d += key; push_num(&mut d, alpha.max(0.0)); }
        }
        if mode != BlendMode::Normal { d += &format!("/BM /{} ", blend_name(mode)); }
        if let Some(m) = mask { d += &format!("/SMask {m} 0 R "); }
        let id = self.file.write_dict(&(d + ">>"));
        Some(self.top().name("ExtGState", id))
    }

    /// A soft mask: what `group` is worth, by its light or by its alpha.
    fn soft_mask(&mut self, by: &str, group: usize) -> usize {
        self.file.write_dict(&format!("<< /Type /Mask /S /{by} /G {group} 0 R >>"))
    }

    /// Paint in the space in hand, between a save and a restore: `paint` writes
    /// the path and how it is painted, once the colour and the state are set.
    fn paint(&mut self, brush: &Brush, alpha: f64, on: On, paint: impl FnOnce(&mut String)) {
        let (group, mode) = *self.top().groups.last().expect("the page's own");
        let mut alpha = alpha * group;
        let (inside, edge) = (on != On::Edge, on != On::Inside);
        let (mut colour, mut mask) = (String::new(), None);
        match brush {
            Brush::Solid(c) => {
                let mut rgb = String::new();
                alpha *= push_rgb(&mut rgb, c);
                if inside { colour += &format!("{rgb}rg\n"); }
                if edge { colour += &format!("{rgb}RG\n"); }
            }
            Brush::Linear(_) | Brush::Radial(_) | Brush::Again(_) => {
                let Some((stops, shading, whole)) = shading_of(brush) else { return };
                match whole {
                    Some(a) => alpha *= a,
                    // It fades along the way: a shading of its light, as a mask.
                    None => {
                        let light = self.file.write_dict(&format!("{shading} /ColorSpace /DeviceGray /Function {} >>", ramp(&stops, |c| vec![c.to_rgba().3])));
                        let group = self.form(&format!("/S{light} sh\n"), &format!("<< /Shading << /S{light} {light} 0 R >> >>"), "/CS /DeviceGray");
                        mask = Some(self.soft_mask("Luminosity", group));
                    }
                }
                let d = format!("<< /Type /Pattern /PatternType 2 /Matrix [{}] /Shading {shading} /ColorSpace /DeviceRGB /Function {} >> >>",
                                six(&self.top().on_page()), ramp(&stops, |c| { let (r, g, b, _) = c.to_rgba(); vec![r, g, b] }));
                let id = self.file.write_dict(&d);
                let name = self.top().name("Pattern", id);
                if inside { colour += &format!("/Pattern cs /{name} scn\n"); }
                if edge { colour += &format!("/Pattern CS /{name} SCN\n"); }
            }
        }
        let state = self.state(alpha, mode, mask);
        self.top().out.push_str("q\n");
        self.set(state, mask.is_some());
        let out = &mut self.top().out;
        out.push_str(&colour);
        paint(out);
        out.push_str("Q\n");
    }

    fn fill(&mut self, winding: FillRule, brush: &Brush, alpha: f64, path: impl FnOnce(&mut String)) {
        self.paint(brush, alpha, On::Inside, |out| {
            path(out);
            out.push_str(if winding == FillRule::EvenOdd { "f*\n" } else { "f\n" });
        });
    }

    fn stroke(&mut self, style: &StrokeStyle, brush: &Brush, alpha: f64, path: impl FnOnce(&mut String)) {
        // A width of 0 is the thinnest line a reader can draw, and not none.
        if !(style.width > 0.0 && style.width.is_finite()) { return; }
        self.paint(brush, alpha, On::Edge, |out| {
            push_style(out, style);
            path(out);
            out.push_str("S\n");
        });
    }

    /// Put the group `form` down.
    fn put(&mut self, form: usize, alpha: f64, mode: BlendMode, mask: Option<usize>) {
        let state = self.state(alpha, mode, mask);
        let name = self.top().name("XObject", form);
        self.top().out.push_str("q\n");
        self.on_page(&format!("{}/{name} Do\n", state.map_or(String::new(), |g| format!("/{g} gs\n"))));
        self.top().out.push_str("Q\n");
    }

    /// Close the child of the knockout group in hand, if one is open.
    fn close_child(&mut self) {
        if let Some(Open::Knockout(children)) = self.open.last_mut() {
            if let Some((_, body @ None)) = children.last_mut() {
                *body = self.streams.pop();
            }
        }
    }

    /// Go on with what `s` holds, as if it had been written here.
    fn append(&mut self, s: Stream) {
        let top = self.top();
        top.out.push_str(&s.out);
        for (kind, _, object) in s.uses { top.name(kind, object); }
    }
}

const ISOLATED: &str = "/I true /CS /DeviceRGB";

impl Painter for PdfPainter<'_> {
    fn supports(&self, _cap: Capability) -> bool { true }

    fn fill_path(&mut self, path: &[PathCommand], winding: FillRule, brush: &Brush, paint_alpha: f64) {
        self.fill(winding, brush, paint_alpha, |out| push_path(out, path));
    }

    fn stroke_path(&mut self, path: &[PathCommand], brush: &Brush, stroke: &StrokeStyle, paint_alpha: f64) {
        let opened = crate::painter::open_zero_length_subpaths(path, stroke.cap, stroke.width);
        self.stroke(stroke, brush, paint_alpha, |out| push_path(out, &opened));
    }

    fn fill_rect(&mut self, rect: Rect, brush: &Brush, paint_alpha: f64) {
        self.fill(FillRule::NonZero, brush, paint_alpha, |out| push_rect(out, &rect));
    }

    fn stroke_rect(&mut self, rect: Rect, brush: &Brush, stroke: &StrokeStyle, paint_alpha: f64) {
        self.stroke(stroke, brush, paint_alpha, |out| push_rect(out, &rect));
    }

    fn fill_ellipse_arc(&mut self, arc: &EllipseArc, winding: FillRule, brush: &Brush, paint_alpha: f64) {
        self.fill(winding, brush, paint_alpha, |out| push_path(out, &arc_path(arc)));
    }

    fn stroke_ellipse_arc(&mut self, arc: &EllipseArc, brush: &Brush, stroke: &StrokeStyle, align: StrokeAlign, paint_alpha: f64) {
        let path = arc_path(arc);
        if align == StrokeAlign::Center {
            return self.stroke_path(&path, brush, stroke, paint_alpha);
        }
        self.push_state(Transform::IDENTITY);
        if align == StrokeAlign::Inside {
            self.clip(&path, FillRule::NonZero);
        } else {
            self.clip(&[&path[..], &crate::painter::element_render::huge_rect_path()].concat(), FillRule::EvenOdd);
        }
        self.stroke_path(&path, brush, &StrokeStyle { width: stroke.width * 2.0, ..stroke.clone() }, paint_alpha);
        self.pop_state();
    }

    fn clip(&mut self, path: &[PathCommand], winding: FillRule) {
        let out = &mut self.top().out;
        push_path(out, path);
        out.push_str(if winding == FillRule::EvenOdd { "W* n\n" } else { "W n\n" });
    }

    fn push_state(&mut self, t: Transform) {
        let s = self.top();
        s.out.push_str("q\n");
        if t != Transform::IDENTITY { s.out.push_str(&format!("{} cm\n", six(&t))); }
        s.space.push(s.here().multiply(&t));
    }

    fn pop_state(&mut self) {
        let s = self.top();
        s.out.push_str("Q\n");
        s.space.pop();
    }

    fn push_group(&mut self, alpha: f64, blend: BlendMode) {
        let s = self.top();
        let (over, _) = *s.groups.last().expect("the page's own");
        s.groups.push((over * alpha, blend));
    }

    fn pop_group(&mut self) {
        self.top().groups.pop();
    }

    fn push_isolated_layer(&mut self, alpha: f64, mode: BlendMode) {
        self.open.push(Open::Layer { alpha, mode });
        self.begin();
    }

    fn pop_isolated_layer(&mut self) {
        let Some(Open::Layer { alpha, mode }) = self.open.pop() else { panic!("pop_isolated_layer with no layer open") };
        let (form, mask) = self.end(ISOLATED);
        let (over, _) = *self.top().groups.last().expect("the page's own");
        self.put(form, over * alpha, mode, mask);
    }

    fn push_mask_layer(&mut self, mask: Mask) {
        self.open.push(Open::Mask(mask));
        self.begin();
    }

    fn pop_mask_layer(&mut self) {
        let Some(Open::Mask(mask)) = self.open.pop() else { panic!("pop_mask_layer with no mask open") };
        let (artwork, _) = self.end(ISOLATED);
        let worth = match mask {
            // By its light, on black: what is bright there is kept.
            Mask::LuminanceClipIn => self.soft_mask("Luminosity", artwork),
            // Everything, less what the artwork covers; or the artwork in its
            // box, and everything outside it. Said by light, as a mask by alpha
            // cannot be turned round in every reader: a page of white, and what
            // the artwork covers painted on it through a mask of its own.
            Mask::AlphaClipOut => self.white_less(artwork, None),
            Mask::AlphaRevealOutsideBbox { bbox } => self.white_less(artwork, Some(bbox)),
        };
        self.top().mask = Some(worth);
    }

    fn push_knockout_layer(&mut self) {
        self.open.push(Open::Knockout(vec![]));
    }

    fn push_knockout_shape(&mut self) {
        self.close_child();
        self.open.push(Open::Shape);
        self.begin();
    }

    fn pop_knockout_shape(&mut self) {
        let Some(Open::Shape) = self.open.pop() else { panic!("pop_knockout_shape with no shape open") };
        let shape = self.streams.pop().expect("the shape");
        let Some(Open::Knockout(children)) = self.open.last_mut() else { panic!("a knockout shape outside its group") };
        children.push((shape, None));
        self.begin();
    }

    fn pop_knockout_layer(&mut self) {
        self.close_child();
        let Some(Open::Knockout(children)) = self.open.pop() else { panic!("pop_knockout_layer with no group open") };
        // From the top down: what is above each, and so what is cut out of it.
        let (mut above, mut cut): (Option<usize>, Vec<(Stream, Option<usize>)>) = (None, vec![]);
        for (shape, body) in children.into_iter().rev() {
            cut.push((body.expect("a child is closed"), above.map(|covered| self.white_less(covered, None))));
            self.begin();
            if let Some(covered) = above { self.put(covered, 1.0, BlendMode::Normal, None); }
            self.append(shape);
            above = Some(self.end(ISOLATED).0);
        }
        for (body, mask) in cut.into_iter().rev() {
            match mask {
                None => self.append(body),
                Some(mask) => {
                    let form = self.form(&body.out, &body.resources(), "/CS /DeviceRGB");
                    self.put(form, 1.0, BlendMode::Normal, Some(mask));
                }
            }
        }
    }

    fn draw_text_run(&mut self, run: &TextRun, brush: &Brush, paint_alpha: f64) {
        // An edge is its letters again, stroked and not filled. A width of 0 is none.
        let (run, edge, said) = match run {
            TextRun::Edge { stroke, .. } if !(stroke.width > 0.0 && stroke.width.is_finite()) => return,
            TextRun::Edge { of, stroke, said } => (&**of, Some(stroke), *said),
            _ => (run, None, false),
        };
        if said { self.top().out.push_str("/Span << /ActualText () >> BDC\n"); }
        self.letters(run, &Ink { brush, alpha: paint_alpha, edge, said });
        if said { self.top().out.push_str("EMC\n"); }
    }
}

impl PdfPainter<'_> {
    /// Draw the letters of a run.
    fn letters(&mut self, run: &TextRun, how: &Ink) {
        let TextRun::FastRun { font, size, text, letter_spacing, x, y } = run else { return };
        // A hyphen that only says where a word may be broken is no letter, though a face has one.
        let text = &text.replace('\u{ad}', "");
        let faces = self.file.letters.of(font, text);
        let face_of = |c: char| faces.iter().enumerate().find_map(|(i, f)| Some((i, f.glyph(c)?)));
        let letters: Vec<(char, Option<(usize, u16)>)> = text.chars().map(|c| (c, face_of(c))).collect();
        // What no face has a letter for is drawn as the screen draws it, where the platform
        // can: the whole of a line whose letters are drawn as their neighbours have them,
        // and of any other only what is missing (an emoji), so that the rest stays letters.
        let mut drawn = vec![false; letters.len()];
        let pictures = self.file.letters.pictures.clone().filter(|_| *size > 0.0);
        if let Some(pictures) = &pictures {
            let missing = |l: &(char, Option<(usize, u16)>)| l.1.is_none() && !pdf_faces::can_encode(l.0);
            if letters.iter().any(|l| missing(l) && pdf_letters::needs_its_neighbours(l.0))
                && self.drawn(pictures, (font, *size, text, *letter_spacing), (*x, *y), how)
            {
                return;
            }
            let mut at = 0;
            for cluster in text.graphemes(true) {
                let end = at + cluster.chars().count();
                if letters[at..end].iter().any(missing) { drawn[at..end].fill(true); }
                at = end;
            }
        }
        let measure = crate::text_measure::try_make_measurer(font, *size);
        if *size <= 0.0 || letters.iter().zip(&drawn).all(|(l, d)| l.1.is_none() && !d) {
            return self.standard(font, *size, text, *letter_spacing, measure.map(|m| m(text)), (*x, *y), how);
        }
        let measure = measure.unwrap_or_else(|| crate::text_measure::page_measurer(font, *size));
        // Each letter where the drawing has it, and not where its face would.
        let widths = crate::algorithms::text_layout::letter_widths(text, &*measure);
        let widths = crate::algorithms::text_layout::character_widths(text, widths, &*measure);
        let spaced = crate::algorithms::text_layout::add_shaped_spacing(text, widths.clone(), *letter_spacing, &*measure);
        let (mut at, mut x) = (0, *x);
        let letters: Vec<_> = letters.into_iter().zip(drawn).collect();
        type Letter = ((char, Option<(usize, u16)>), bool);
        let face = |l: &Letter| l.0.1.map(|of| of.0);
        // A sign made of several is one picture, whichever of them a face has.
        for piece in letters.chunk_by(|a, b| a.1 == b.1 && (a.1 || face(a) == face(b))) {
            if let (Some(pictures), true) = (&pictures, piece[0].1) {
                let part: String = piece.iter().map(|l| l.0.0).collect();
                if self.drawn(pictures, (font, *size, &part, *letter_spacing), (x, *y), how) {
                    // Several signs that are one picture are as wide as it is, and not as each.
                    x += measure(&part)
                        + crate::algorithms::text_layout::shaped_spacing_total(&part, *letter_spacing, &*measure);
                    at += piece.len();
                    continue;
                }
            }
            for piece in piece.chunk_by(|a, b| face(a) == face(b)) {
                let widths = &widths[at..at + piece.len()];
                let spaced_piece = &spaced[at..at + piece.len()];
                let wide: f64 = widths.iter().sum();
                let spaced_wide: f64 = spaced_piece.iter().sum();
                match face(&piece[0]) {
                    None => {
                        let part: String = piece.iter().map(|l| l.0.0).collect();
                        self.standard(font, *size, &part, *letter_spacing, Some(wide), (x, *y), how);
                    }
                    Some(face) => {
                        let mut shaped: Vec<(String, u16, f64)> = piece
                            .iter()
                            .zip(spaced_piece)
                            .map(|(((c, l), _), &w)| (c.to_string(), l.expect("of this face").1, w))
                            .collect();
                        if *letter_spacing == 0.0 {
                            shaped = faces[face].file.ligate(shaped);
                        }
                        self.own(&faces[face], *size, &shaped, (x, *y), how);
                    }
                }
                (at, x) = (at + piece.len(), x + spaced_wide);
            }
        }
    }

    /// Letters in a face of the file: each a text cluster, its glyph, and how
    /// far on the next one is.
    fn own(&mut self, face: &PrintedFace, size: f64, letters: &[(String, u16, f64)], (x, y): (f64, f64), how: &Ink) {
        let Ink { brush, alpha, edge, .. } = *how;
        let whole = alpha * self.top().groups.last().expect("the page's own").0;
        if let (true, Brush::Solid(c)) = (face.thicker > 0.0 && edge.is_none(), brush) && whole * c.alpha() < 1.0 {
            // Its edge and its inside are one thing, faded once; a reader may fade each.
            let mode = self.top().groups.last().expect("the page's own").1;
            self.begin();
            self.own(face, size, letters, (x, y), &Ink { brush: &Brush::Solid(c.with_alpha(1.0)), alpha: 1.0, ..*how });
            let (form, _) = self.end(ISOLATED);
            return self.put(form, whole * c.alpha(), mode, None);
        }
        let (mut show, mut object, mut owed) = (String::from("[<"), 0, 0.0);
        for (text, glyph, wide) in letters {
            // What the face's own width is past the drawing's is taken back, in thousandths of the size.
            if f64::abs(owed) >= 0.5 {
                show += ">";
                push_num(&mut show, owed);
                show += "<";
                owed = 0.0;
            }
            let code;
            (object, code) = self.file.letter(&face.file, *glyph, text);
            show += &format!("{code:04X}");
            owed += face.file.advance(*glyph).round() - *wide * 1000.0 / size;
        }
        let name = self.top().name("Font", object);
        self.paint(brush, alpha, if edge.is_some() { On::Edge } else if face.thicker > 0.0 { On::Both } else { On::Inside }, |out| {
            out.push_str(&format!("BT\n/{name} "));
            push_num(out, size);
            out.push_str("Tf\n");
            if let Some(s) = edge {
                // A letter made thicker has an edge as much wider, as a canvas has it.
                push_edge(out, &StrokeStyle { width: s.width + face.thicker * size, ..s.clone() });
            } else if face.thicker > 0.0 {
                push_num(out, face.thicker * size);
                out.push_str("w 2 Tr\n");
            }
            // The space is down the page; a letter stands up it.
            out.push_str("1 0 ");
            for n in [face.slant, -1.0, x, y] { push_num(out, n); }
            out.push_str(&format!("Tm\n{show}>] TJ\nET\n"));
        });
    }

    /// Text in the nearest of the faces every reader has, as wide as the drawing has it.
    #[allow(clippy::too_many_arguments)] // a run's parts, each once
    fn standard(&mut self, font: &str, size: f64, text: &str, letter_spacing: f64, drawn: Option<f64>, (x, y): (f64, f64), how: &Ink) {
        let face = pdf_faces::nearest(font);
        let id = self.file.font(face.name);
        let printed = face.width(text, size);
        let drawn = drawn.unwrap_or(printed);
        let fit = if printed > 0.0 && drawn > 0.0 { drawn / printed } else { 1.0 };
        let name = self.top().name("Font", id);
        self.paint(how.brush, how.alpha, if how.edge.is_some() { On::Edge } else { On::Inside }, |out| {
            out.push_str(&format!("BT\n/{name} "));
            push_num(out, size);
            out.push_str("Tf\n");
            if let Some(s) = how.edge { push_edge(out, s); }
            if (fit - 1.0).abs() > 1e-4 {
                push_num(out, fit * 100.0);
                out.push_str("Tz\n");
            }
            if letter_spacing != 0.0 {
                // The fit is of the spacing too.
                push_num(out, letter_spacing / fit);
                out.push_str("Tc\n");
            }
            out.push_str("1 0 0 -1 ");
            push_num(out, x);
            push_num(out, y);
            out.push_str(&format!("Tm\n({}) Tj\nET\n", pdf_faces::string(text)));
        });
    }

    /// Text as the screen draws it, 288 pixels to an inch of the page, with the text itself
    /// over it and not seen, so that it is found; whether there is such a picture.
    fn drawn(&mut self, pictures: &Pictures, (font, size, text, letter_spacing): (&str, f64, &str, f64), (x, y): (f64, f64), how: &Ink) -> bool {
        let here = self.top().on_page();
        let scale = 4.0 * f64::hypot(here.a, here.b).max(f64::hypot(here.c, here.d));
        if !(scale > 0.0 && scale.is_finite()) { return false; }
        let Some(pic) = pictures(&RasterRun { font, size, text, letter_spacing, x, y, brush: how.brush, edge: how.edge, scale }) else { return false };
        self.picture(&pic, how.brush, how.alpha);
        if !how.said { self.hidden_text(text, size, pic.advance, (x, y)); }
        true
    }

    /// Place a rasterized text run as an RGB + SMask Image XObject at `pic.rect`
    /// (in local y-down user space), preserving group alpha, brush alpha, and blend mode.
    fn picture(&mut self, pic: &RunPicture, brush: &Brush, paint_alpha: f64) {
        if pic.width == 0 || pic.height == 0 || pic.rect.w <= 0.0 || pic.rect.h <= 0.0 {
            return;
        }
        let (group, mode) = *self.top().groups.last().expect("the page's own");
        let brush_alpha = match brush {
            Brush::Solid(c) => c.alpha(),
            _ => 1.0,
        };
        let alpha = paint_alpha * group * brush_alpha;
        if alpha <= 0.0 {
            return;
        }
        let smask = if pic.alpha.iter().any(|&a| a < 255) {
            Some(self.file.write_packed(
                &format!(
                    "/Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceGray /BitsPerComponent 8",
                    pic.width, pic.height
                ),
                &pic.alpha,
            ))
        } else {
            None
        };
        let smask_entry = smask.map_or(String::new(), |id| format!(" /SMask {id} 0 R"));
        let img = self.file.write_packed(
            &format!(
                "/Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB /BitsPerComponent 8{smask_entry}",
                pic.width, pic.height
            ),
            &pic.rgb,
        );
        let img_name = self.top().name("XObject", img);
        let state = self.state(alpha, mode, None);
        self.top().out.push_str("q\n");
        self.set(state, false);
        let out = &mut self.top().out;
        // Image XObjects map [0,1]^2 with row 0 at y=1; in our y-down space, d = -h puts
        // row 0 at pic.rect.y and the last row at pic.rect.y + pic.rect.h (right-side up).
        for n in [pic.rect.w, 0.0, 0.0, -pic.rect.h, pic.rect.x, pic.rect.y + pic.rect.h] {
            push_num(out, n);
        }
        out.push_str(&format!("cm\n/{img_name} Do\nQ\n"));
    }

    /// Write `text` invisibly (`3 Tr`) over a rasterized run using the synthetic
    /// empty-glyph Type0 Unicode font, ordered visually left-to-right so PDF search
    /// (`pdftotext`, Quartz `PDFKit`, PDFium) finds the exact logical words.
    fn hidden_text(&mut self, text: &str, size: f64, advance: f64, (x, y): (f64, f64)) {
        let tokens = pdf_letters::from_the_left(text);
        if tokens.is_empty() || size <= 0.0 {
            return;
        }
        let mut hex = String::with_capacity(tokens.len() * 4);
        let mut font_obj = 0usize;
        for c in &tokens {
            let (obj, cid) = self.file.hidden_letter(c);
            font_obj = obj;
            hex += &format!("{cid:04X}");
        }
        let name = self.top().name("Font", font_obj);
        let nominal = tokens.len() as f64 * size * 0.5;
        let fit = if advance > 0.0 && nominal > 0.0 { (advance / nominal).clamp(0.01, 100.0) } else { 1.0 };
        let out = &mut self.top().out;
        out.push_str(&format!("q\nBT\n/{name} "));
        push_num(out, size);
        out.push_str("Tf\n3 Tr\n");
        if (fit - 1.0).abs() > 1e-4 {
            push_num(out, fit * 100.0);
            out.push_str("Tz\n");
        }
        out.push_str("1 0 0 -1 ");
        push_num(out, x);
        push_num(out, y);
        out.push_str(&format!("Tm\n<{hex}> Tj\nET\nQ\n"));
    }

    /// A mask that is white, less what `artwork` covers; or, with a box, white
    /// outside it and what the artwork covers inside.
    fn white_less(&mut self, artwork: usize, inside: Option<Rect>) -> usize {
        let all = self.visible();
        self.begin();
        let covered = self.soft_mask("Alpha", artwork);
        let white = Brush::Solid(Color::WHITE);
        match inside {
            None => self.fill_rect(all, &white, 1.0),
            Some(b) => self.fill(FillRule::EvenOdd, &white, 1.0, |out| { push_rect(out, &all); push_rect(out, &b); }),
        }
        let state = self.state(1.0, BlendMode::Normal, Some(covered)).expect("a mask is a state");
        self.top().out.push_str("q\n");
        self.set(Some(state), true);
        let out = &mut self.top().out;
        out.push_str(&format!("{} g\n", if inside.is_some() { 1 } else { 0 }));
        push_rect(out, &inside.unwrap_or(all));
        out.push_str("f\nQ\n");
        let (group, _) = self.end(ISOLATED);
        self.soft_mask("Luminosity", group)
    }
}

/// The numbers of a space with their digits. A drawing in small units has a small
/// scale to the page, and four decimals of it are a third of a percent; and one space
/// and its way back are to cancel. What the arithmetic leaves of a zero is a zero: by
/// it a reader knows a right angle, and a line that runs along the page.
fn six(t: &Transform) -> String {
    let scale = [t.a, t.b, t.c, t.d].iter().fold(0.0_f64, |m, n| m.max(n.abs()));
    [(t.a, scale), (t.b, scale), (t.c, scale), (t.d, scale), (t.e, 1.0), (t.f, 1.0)]
        .map(|(n, of)| (if n.is_finite() && n.abs() > of * 1e-12 { n } else { 0.0 }).to_string()).join(" ")
}

fn blend_name(m: BlendMode) -> &'static str {
    match m {
        BlendMode::Normal => "Normal", BlendMode::Darken => "Darken", BlendMode::Multiply => "Multiply",
        BlendMode::ColorBurn => "ColorBurn", BlendMode::Lighten => "Lighten", BlendMode::Screen => "Screen",
        BlendMode::ColorDodge => "ColorDodge", BlendMode::Overlay => "Overlay", BlendMode::SoftLight => "SoftLight",
        BlendMode::HardLight => "HardLight", BlendMode::Difference => "Difference", BlendMode::Exclusion => "Exclusion",
        BlendMode::Hue => "Hue", BlendMode::Saturation => "Saturation", BlendMode::Color => "Color", BlendMode::Luminosity => "Luminosity",
    }
}

/// The colour's light, and its alpha back.
fn push_rgb(out: &mut String, c: &Color) -> f64 {
    let (r, g, b, a) = c.to_rgba();
    for n in [r, g, b] { push_num(out, n); }
    a
}

fn push_rect(out: &mut String, r: &Rect) {
    for n in [r.x, r.y, r.w, r.h] { push_num(out, n); }
    out.push_str("re\n");
}

/// Letters shown from here on are stroked in this style, and not filled. A width is in
/// the drawing's units, whatever the size of the letters.
fn push_edge(out: &mut String, s: &StrokeStyle) {
    push_style(out, s);
    out.push_str("1 Tr\n");
}

/// The line's width, ends, corners and dashes, each where it is not what PDF
/// starts with (butt, miter, 10, solid; PDF 1.7 §8.4.3).
fn push_style(out: &mut String, s: &StrokeStyle) {
    push_num(out, s.width);
    out.push_str("w\n");
    match s.cap { LineCap::Butt => {} LineCap::Round => out.push_str("1 J\n"), LineCap::Square => out.push_str("2 J\n") }
    match s.join { LineJoin::Miter => {} LineJoin::Round => out.push_str("1 j\n"), LineJoin::Bevel => out.push_str("2 j\n") }
    if s.miter != 10.0 {
        push_num(out, s.miter.max(1.0));
        out.push_str("M\n");
    }
    // Dashes that are all of no length are a whole line, which PDF does not let them say.
    if s.dash.iter().any(|d| *d > 0.0) {
        let mut d = String::new();
        for n in &s.dash { push_num(&mut d, *n); }
        // PDF 1.7 §8.4.3.6 requires a non-negative phase; double odd-length
        // dash arrays when an offset is present so every reader applies phase
        // over the full SVG on/off cycle (period = 2 * sum).
        if s.dash.len() % 2 == 1 && s.dash_offset != 0.0 {
            for n in &s.dash { push_num(&mut d, *n); }
        }
        let phase = crate::painter::normalized_dash_phase(&s.dash, s.dash_offset);
        let mut ph = String::new();
        push_num(&mut ph, phase);
        out.push_str(&format!("[{}] {} d\n", d.trim_end(), ph.trim_end()));
    }
}

/// An arc as curves, none longer than a quarter turn.
fn arc_path(a: &EllipseArc) -> Vec<PathCommand> {
    use std::f64::consts::{FRAC_PI_2, TAU};
    let mut sweep = a.end - a.start;
    if sweep.abs() < TAU {
        sweep = if a.ccw { -(a.start - a.end).rem_euclid(TAU) } else { sweep.rem_euclid(TAU) };
    } else {
        sweep = if a.ccw { -TAU } else { TAU };
    }
    let (sin, cos) = a.rotation.sin_cos();
    let at = |x: f64, y: f64| (a.cx + a.rx * x * cos - a.ry * y * sin, a.cy + a.rx * x * sin + a.ry * y * cos);
    let n = (sweep.abs() / FRAC_PI_2).ceil().max(1.0);
    let (step, mut t) = (sweep / n, a.start);
    let k = 4.0 / 3.0 * (step / 4.0).tan();
    let (x, y) = at(t.cos(), t.sin());
    let mut out = vec![PathCommand::MoveTo { x, y }];
    for _ in 0..n as usize {
        let ((s0, c0), (s1, c1)) = (t.sin_cos(), (t + step).sin_cos());
        let ((x1, y1), (x2, y2), (x, y)) = (at(c0 - k * s0, s0 + k * c0), at(c1 + k * s1, s1 - k * c1), at(c1, s1));
        out.push(PathCommand::CurveTo { x1, y1, x2, y2, x, y });
        t += step;
    }
    if sweep.abs() >= TAU { out.push(PathCommand::ClosePath); }
    out
}

/// A gradient as the open start of a shading, its stops in order, and their alpha
/// where it is one alpha. None for one that paints nothing.
fn shading_of(brush: &Brush) -> Option<(Vec<ColorStop>, String, Option<f64>)> {
    let (kind, coords, stops) = match brush {
        Brush::Again(a) => return shading_of(&a.said()),
        Brush::Linear(g) if (g.x0, g.y0) != (g.x1, g.y1) => (2, vec![g.x0, g.y0, g.x1, g.y1], &g.stops),
        Brush::Radial(g) if (g.x0, g.y0, g.r0) != (g.x1, g.y1, g.r1) => (3, vec![g.x0, g.y0, g.r0, g.x1, g.y1, g.r1], &g.stops),
        _ => return None,
    };
    let mut stops = stops.clone();
    stops.sort_by(|a, b| a.offset.total_cmp(&b.offset));
    let first = stops.first()?.color.to_rgba().3;
    let whole = stops.iter().all(|s| s.color.to_rgba().3 == first).then_some(first);
    let mut at = String::new();
    for n in coords { push_num(&mut at, n); }
    Some((stops, format!("<< /ShadingType {kind} /Coords [{}] /Extend [true true]", at.trim_end()), whole))
}

/// The function from 0 to 1 that goes through `stops`, by the numbers `of` gives
/// of a colour: a straight line from each to the next.
fn ramp(stops: &[ColorStop], of: impl Fn(&Color) -> Vec<f64>) -> String {
    let nums = |v: &[f64]| { let mut s = String::new(); for n in v { push_num(&mut s, *n); } s.trim_end().to_string() };
    let line = |a: &Color, b: &Color| format!("<< /FunctionType 2 /Domain [0 1] /C0 [{}] /C1 [{}] /N 1 >>", nums(&of(a)), nums(&of(b)));
    let (first, last) = (&stops[0], &stops[stops.len() - 1]);
    // The colour before the first stop and after the last is theirs.
    let mut at: Vec<(f64, &Color)> = vec![(0.0, &first.color)];
    at.extend(stops.iter().map(|s| (s.offset.clamp(0.0, 1.0), &s.color)));
    at.push((1.0, &last.color));
    // Two stops in one place are a step, and no part of the line.
    let parts: Vec<_> = at.windows(2).filter(|w| w[1].0 > w[0].0).collect();
    match &parts[..] {
        [] => line(&last.color, &last.color),
        [one] => line(one[0].1, one[1].1),
        _ => format!("<< /FunctionType 3 /Domain [0 1] /Functions [{}] /Bounds [{}] /Encode [{}] >>",
            parts.iter().map(|w| line(w[0].1, w[1].1)).collect::<Vec<_>>().join(" "),
            nums(&parts[1..].iter().map(|w| w[0].0).collect::<Vec<_>>()),
            vec!["0 1"; parts.len()].join(" ")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A letter made of several characters is as wide as the drawing has it, and each mark
    /// of it stands after what it is set on, not past the whole (a Thai vowel). Not on
    /// Windows, which measures by its own face whatever a test lends.
    #[cfg(not(all(feature = "d2d", windows)))]
    #[test]
    fn the_marks_of_a_letter_stand_on_it() {
        use crate::geometry::font_file::boxes;
        // The sun is a vowel here that is part of the letter before it.
        let mut tables = boxes::tables();
        let cmap = tables.get_mut(b"cmap").unwrap();
        for at in [12 + 14 + 4, 12 + 16 + 8 + 4] { cmap[at..at + 2].copy_from_slice(&0xe33u16.to_be_bytes()); }
        cmap[12 + 16 + 16 + 4..][..2].copy_from_slice(&4u16.wrapping_sub(0xe33).to_be_bytes());
        let face = std::rc::Rc::new(boxes::font(&tables).unwrap());
        assert_eq!(face.glyph('\u{e33}'), Some(4));
        // The widths of the face, and a vowel alone on a circle as wide as it is.
        fn joined(_: &str, size: f64) -> Box<dyn Fn(&str) -> f64> {
            Box::new(move |s| s.chars().enumerate().map(|(i, c)| size * match c {
                'A' => 0.6, 'B' => 0.7, _ if i == 0 => 2.0, _ => 1.0,
            }).sum())
        }
        for (spacing, want) in [(0.0, "[<000100040002>] TJ"), (1.0, "[<00010004>-100 <0002>] TJ")] {
            let mut file = PdfBuilder::new();
            let file_of = face.clone();
            file.letters.faces = Some(std::rc::Rc::new(move |_| vec![PrintedFace { file: file_of.clone(), thicker: 0.0, slant: 0.0, only: None }]));
            let mut p = PdfPainter::new(&mut file, Rect { x: 0.0, y: 0.0, w: 99.0, h: 99.0 });
            let run = TextRun::FastRun { font: "normal normal Boxes".into(), size: 10.0, text: "A\u{e33}B".into(), letter_spacing: spacing, x: 1.0, y: 9.0 };
            crate::text_measure::on_a_page(joined, || p.draw_text_run(&run, &Brush::Solid(Color::BLACK), 1.0));
            let (page, _) = p.finish();
            assert!(page.contains(want), "{want}\n{page}");
        }
    }

    /// A run takes the room the drawing gives it, whatever the face it is printed in:
    /// "ab" at 10 is 11.12 wide in Helvetica, and here 20 and two spaces of 2. Not on
    /// Windows, which measures by its own face whatever a test lends.
    #[cfg(not(all(feature = "d2d", windows)))]
    #[test]
    fn a_run_is_as_wide_as_the_drawing_has_it() {
        let run = |text: &str| {
            let mut file = PdfBuilder::new();
            let mut p = PdfPainter::new(&mut file, Rect { x: 0.0, y: 0.0, w: 10.0, h: 10.0 });
            p.draw_text_run(&TextRun::FastRun { font: "normal normal Arial".into(), size: 10.0, text: text.into(), letter_spacing: 2.0, x: 1.0, y: 2.0 },
                            &Brush::Solid(Color::BLACK), 1.0);
            p.finish().0
        };
        let wide = crate::text_measure::on_a_page(|_, size| Box::new(move |s| s.chars().count() as f64 * size), || run("ab"));
        assert!(wide.contains("\n179.8561 Tz\n1.112 Tc\n"), "{wide}");
        let own = crate::text_measure::on_a_page(crate::text_measure::page_measurer, || run("ab"));
        assert!(own.contains("Tf\n2 Tc\n"), "in its own face there is nothing to fit: {own}");
    }

    /// A letter made thicker is its inside and its edge, faded once as one: by the group
    /// it is in, by its fill and by its colour, none of them within.
    #[test]
    fn a_thicker_letter_is_faded_once() {
        use crate::geometry::{font_file::boxes, pdf::PrintedFace};
        let file_of = std::rc::Rc::new(boxes::font(&boxes::tables()).unwrap());
        let mut file = PdfBuilder::new();
        file.letters.faces = Some(std::rc::Rc::new(move |_| vec![PrintedFace { file: file_of.clone(), thicker: 0.1, slant: 0.0, only: None }]));
        let mut p = PdfPainter::new(&mut file, Rect { x: 0.0, y: 0.0, w: 99.0, h: 99.0 });
        p.push_group(0.5, BlendMode::Normal);
        let run = TextRun::FastRun { font: "normal bold Boxes".into(), size: 10.0, text: "A".into(), letter_spacing: 0.0, x: 1.0, y: 9.0 };
        crate::text_measure::on_a_page(crate::text_measure::page_measurer, || p.draw_text_run(&run, &Brush::Solid(Color::BLACK.with_alpha(0.5)), 0.5));
        p.pop_group();
        let (page, _) = p.finish();
        let held = String::from_utf8_lossy(&file.into_bytes()).into_owned();
        assert!(held.contains("/ca 0.125 /CA 0.125"), "{held}");
        assert_eq!((page.matches(" gs\n").count(), held.matches(" gs\n").count()), (1, 0), "{page}{held}");
    }

    /// Every group and every mask is put down in the page's own space, and a gradient
    /// says where it is on the page, whatever group it is painted in. The standard has
    /// a gradient placed in the space of the group that names it and Quartz in the
    /// page's, so the two are to be one space; and Quartz loses a mask inside a group
    /// that has a `/Matrix`. (Our reader in CI is by the standard. Quartz is asked by
    /// this arm alone, from what was measured on 2026-12-21.)
    #[test]
    fn a_gradient_is_placed_on_the_page_in_any_group() {
        let spun = Transform { a: 0.6, b: 0.8, c: -0.8, d: 0.6, e: 30.0, f: 7.0 };
        let wide = Transform { a: 37.0, b: 0.0, c: 0.0, d: 0.003, e: 1.0, f: 2.0 };
        let numbers = |s: &str| -> Transform {
            let n: Vec<f64> = s.split_whitespace().map(|n| n.parse().expect("a number")).collect();
            Transform { a: n[0], b: n[1], c: n[2], d: n[3], e: n[4], f: n[5] }
        };
        let near = |s: Transform, t: Transform, by: f64| [s.a - t.a, s.b - t.b, s.c - t.c, s.d - t.d, s.e - t.e, s.f - t.f].iter().all(|d| d.abs() < by);
        // How many groups and masks `operators` put down, each asked where.
        let put_down = |name: &str, operators: &str, masks: &[String]| {
            let (mut space, mut count) = (vec![Transform::IDENTITY], 0);
            for line in operators.lines() {
                let here = *space.last().unwrap();
                match line.rsplit(' ').next().unwrap() {
                    "q" => space.push(here),
                    "Q" => { space.pop(); }
                    "cm" => *space.last_mut().unwrap() = here.multiply(&numbers(line.trim_end_matches("cm"))),
                    "Do" => { count += 1; assert!(near(here, Transform::IDENTITY, 1e-9), "{name}: {line} at {here:?}"); }
                    "gs" if masks.iter().any(|m| line.starts_with(m)) => { count += 1; assert!(near(here, Transform::IDENTITY, 1e-9), "{name}: {line} at {here:?}"); }
                    _ => {}
                }
            }
            count
        };
        let draw = |p: &mut PdfPainter, last: Color| {
            p.push_state(wide);
            let line = Brush::Linear(crate::painter::LinearGradient { x0: 0.0, y0: 0.0, x1: 1.0, y1: 0.0, stops: vec![
                ColorStop { offset: 0.0, color: Color::BLACK }, ColorStop { offset: 1.0, color: last }] });
            p.fill_rect(Rect { x: 0.0, y: 0.0, w: 1.0, h: 1.0 }, &line, 1.0);
            p.pop_state();
        };
        type Around = fn(&mut PdfPainter, &dyn Fn(&mut PdfPainter));
        let cases: [(&str, usize, Around); 5] = [
            ("nothing", 0, |p, draw| draw(p)),
            ("a layer", 1, |p, draw| { p.push_isolated_layer(0.5, BlendMode::Normal); draw(p); p.pop_isolated_layer(); }),
            ("a masked layer in a turned one", 3, |p, draw| {
                let turn = Transform { a: 0.0, b: 1.0, c: -1.0, d: 0.0, e: 5.0, f: 0.0 };
                p.push_isolated_layer(0.5, BlendMode::Normal);
                p.push_state(turn);
                p.push_isolated_layer(0.5, BlendMode::Multiply);
                p.push_state(turn.inverse().unwrap());
                draw(p);
                p.push_mask_layer(Mask::LuminanceClipIn);
                draw(p);
                p.pop_mask_layer();
                p.pop_state();
                p.pop_isolated_layer();
                p.pop_state();
                p.pop_isolated_layer();
            }),
            ("a mask that hides", 3, |p, draw| {
                p.push_isolated_layer(1.0, BlendMode::Normal);
                draw(p);
                p.push_mask_layer(Mask::AlphaClipOut);
                draw(p);
                p.pop_mask_layer();
                p.pop_isolated_layer();
            }),
            ("a page that knocks out", 0, |p, draw| {
                p.push_knockout_layer();
                p.push_knockout_shape();
                draw(p);
                p.pop_knockout_shape();
                draw(p);
                p.pop_knockout_layer();
            }),
        ];
        // One gradient of whole colours, and one that fades: its light is one more mask.
        for (last, fades) in [(Color::WHITE, false), (Color::WHITE.with_alpha(0.0), true)] {
            for (name, puts, around) in cases {
                let mut file = PdfBuilder::new();
                let mut p = PdfPainter::new(&mut file, Rect { x: 0.0, y: 0.0, w: 99.0, h: 99.0 });
                p.push_state(spun);
                around(&mut p, &|p| draw(p, last));
                p.pop_state();
                let (page, _) = p.finish();
                let all = String::from_utf8_lossy(&file.into_bytes()).into_owned();
                let objects: Vec<&str> = all.split("endobj").collect();
                let places: Vec<_> = objects.iter().filter(|o| o.contains("/PatternType 2"))
                    .map(|o| numbers(o.split_once("/Matrix [").expect("a place").1.split_once(']').unwrap().0)).collect();
                assert!(!places.is_empty(), "{name}: no gradient");
                for place in &places {
                    assert!(near(*place, spun.multiply(&wide), 1e-9), "{name}: a gradient at {place:?}");
                }
                let masks: Vec<String> = objects.iter().filter(|o| o.contains("/SMask ")).map(|o| format!("/E{} ", o.trim().split(' ').next().unwrap())).collect();
                let groups: Vec<&str> = objects.iter().filter(|o| o.contains("/Subtype /Form")).copied().collect();
                assert!(groups.iter().all(|o| !o.contains("/Matrix")), "{name}: a group with a matrix");
                let inside: usize = groups.iter().map(|o| put_down(name, o.split_once("stream\n").unwrap().1.split_once("endstream").unwrap().0, &masks)).sum();
                let count = inside + put_down(name, &page, &masks);
                assert_eq!(count > puts, fades, "{name}: {count} groups and masks put down");
                assert!(count >= puts, "{name}: {count} groups and masks put down");
            }
        }
    }

    /// The contract of a layer (`Painter::pop_isolated_layer`): it is put down at
    /// its own alpha times that of the groups it is in. The document's walk gives a
    /// layer the whole product itself, so only this says it.
    #[test]
    fn a_layer_in_a_faded_group_is_faded_by_both() {
        let mut file = PdfBuilder::new();
        let mut p = PdfPainter::new(&mut file, Rect { x: 0.0, y: 0.0, w: 10.0, h: 10.0 });
        p.push_group(0.5, BlendMode::Normal);
        p.push_isolated_layer(0.5, BlendMode::Normal);
        p.fill_rect(Rect { x: 1.0, y: 1.0, w: 2.0, h: 2.0 }, &Brush::Solid(Color::BLACK), 1.0);
        p.pop_isolated_layer();
        p.pop_group();
        let (page, uses) = p.finish();
        let state = page.split("/E").nth(1).and_then(|s| s.split(' ').next()).expect("a graphics state");
        assert!(uses.contains(&format!("/E{state} {state} 0 R")), "{uses}");
        let written = String::from_utf8_lossy(&file.into_bytes()).into_owned();
        assert!(written.contains(&format!("{state} 0 obj\n<< /Type /ExtGState /ca 0.25 /CA 0.25 >>")), "{written}");
        // And what is in it is not faded once more.
        assert_eq!(written.matches("/ca ").count(), 1, "{written}");
    }

    /// Build a minimal OpenType GSUB table with one `liga` LookupType 4 subtable
    /// substituting `first + rest -> lig_glyph` (under `DFLT`/`dflt` and `latn`/`dflt`).
    fn synth_gsub_liga(first: u16, rest: &[u16], lig_glyph: u16) -> Vec<u8> {
        let mut out = Vec::new();
        let push_u16 = |v: &mut Vec<u8>, n: u16| v.extend_from_slice(&n.to_be_bytes());
        // Header (10 bytes): major=1, minor=0, scriptList=10, featureList=38, lookupList=52
        let script_off: u16 = 10;
        let feature_off: u16 = 38;
        let lookup_off: u16 = 52;
        for v in [1u16, 0, script_off, feature_off, lookup_off] { push_u16(&mut out, v); }
        // ScriptList at 10 (28 bytes): 1 script "DFLT" -> ScriptTable at +8 -> defaultLangSys at +4
        assert_eq!(out.len(), script_off as usize);
        push_u16(&mut out, 1); // scriptCount
        out.extend_from_slice(b"DFLT");
        push_u16(&mut out, 8); // scriptOffset relative to scriptList
        // ScriptTable at 18: defaultLangSysOffset=4, langSysCount=0
        push_u16(&mut out, 4);
        push_u16(&mut out, 0);
        // LangSysTable at 22: lookupOrder=0, reqFeature=0xFFFF, featureCount=1, featureIdx[0]=0
        push_u16(&mut out, 0);
        push_u16(&mut out, 0xFFFF);
        push_u16(&mut out, 1);
        push_u16(&mut out, 0);
        // Pad to 38
        out.resize(feature_off as usize, 0);
        // FeatureList at 38 (14 bytes): 1 feature "liga" -> FeatureTable at +8
        push_u16(&mut out, 1);
        out.extend_from_slice(b"liga");
        push_u16(&mut out, 8);
        // FeatureTable at 46: params=0, lookupCount=1, lookupIdx[0]=0
        push_u16(&mut out, 0);
        push_u16(&mut out, 1);
        push_u16(&mut out, 0);
        assert_eq!(out.len(), lookup_off as usize);
        // LookupList at 52: lookupCount=1, lookupOffset[0]=4
        push_u16(&mut out, 1);
        push_u16(&mut out, 4);
        // LookupTable at 56: type=4 (Ligature), flag=0, subtableCount=1, subtableOffset[0]=8
        push_u16(&mut out, 4);
        push_u16(&mut out, 0);
        push_u16(&mut out, 1);
        push_u16(&mut out, 8);
        // LigatureSubstFormat1 at 64: format=1, coverageOffset=8, ligSetCount=1, ligSetOffset[0]=14
        push_u16(&mut out, 1);
        push_u16(&mut out, 8);
        push_u16(&mut out, 1);
        push_u16(&mut out, 14);
        // CoverageFormat1 at 72 (6 bytes): format=1, glyphCount=1, glyph[0]=first
        push_u16(&mut out, 1);
        push_u16(&mut out, 1);
        push_u16(&mut out, first);
        // LigatureSet at 78: ligatureCount=1, ligatureOffset[0]=4
        push_u16(&mut out, 1);
        push_u16(&mut out, 4);
        // LigatureTable at 82: ligatureGlyph, componentCount, componentGlyphIDs...
        push_u16(&mut out, lig_glyph);
        push_u16(&mut out, (rest.len() + 1) as u16);
        for &g in rest { push_u16(&mut out, g); }
        out
    }

    /// Row 613(b): GSUB `liga` substitutes glyph sequences into one ligature glyph
    /// in the PDF TJ operator, writes the multi-character `/ToUnicode` entry so
    /// copy/search recovers the original text, subsets the ligature glyph into
    /// the embedded font, and suppresses ligatures when `letter_spacing != 0`.
    #[test]
    fn gsub_liga_substitutes_in_pdf_and_writes_multichar_tounicode() {
        use crate::geometry::{font_file::boxes, pdf::PrintedFace};
        use flate2::read::ZlibDecoder;
        use std::io::Read;

        let mut tables = boxes::tables();
        // In `boxes::tables()`, 'A' -> gid 1, 'B' -> gid 2, and gid 4 has an outline (1000 wide).
        // Make `GSUB` `liga` turn A+B (gid 1 + gid 2) into ligature gid 4.
        tables.insert(*b"GSUB", synth_gsub_liga(1, &[2], 4));
        let face_file = std::rc::Rc::new(boxes::font(&tables).expect("font with GSUB"));

        // 1. letter_spacing == 0.0 -> ligature gid 4 emitted, multi-char ToUnicode <0004> <00410042>.
        let mut file = PdfBuilder::new();
        let ff = face_file.clone();
        file.letters.faces = Some(std::rc::Rc::new(move |_| vec![PrintedFace {
            file: ff.clone(), thicker: 0.0, slant: 0.0, only: None,
        }]));
        let mut p = PdfPainter::new(&mut file, Rect { x: 0.0, y: 0.0, w: 99.0, h: 99.0 });
        let run = TextRun::FastRun {
            font: "normal normal Boxes".into(), size: 10.0, text: "AB".into(),
            letter_spacing: 0.0, x: 1.0, y: 9.0,
        };
        crate::text_measure::on_a_page(crate::text_measure::page_measurer, || {
            p.draw_text_run(&run, &Brush::Solid(Color::BLACK), 1.0)
        });
        let (page, _) = p.finish();
        assert!(
            page.contains("<0004>"),
            "expected ligature glyph <0004> in TJ stream, got:\n{page}"
        );
        assert!(
            !page.contains("<0001>") && !page.contains("<0002>"),
            "component glyphs must be replaced by ligature <0004>, got:\n{page}"
        );

        file.write_fonts();
        let pdf_bytes = file.into_bytes();
        // Decompress all FlateDecode streams and locate both the ToUnicode CMap
        // and the subsetted TrueType font stream.
        let mut found_tounicode = false;
        let mut found_subset_font = false;
        let mut pos = 0;
        while let Some(i) = pdf_bytes[pos..].windows(8).position(|w| w == b"stream\r\n" || w == b"\nstream\n") {
            let start = pos + i + 8;
            if let Some(end_rel) = pdf_bytes[start..].windows(9).position(|w| w == b"endstream") {
                let raw = &pdf_bytes[start..start + end_rel];
                let mut dec = ZlibDecoder::new(raw);
                let mut buf = Vec::new();
                if dec.read_to_end(&mut buf).is_ok() {
                    if let Ok(text) = std::str::from_utf8(&buf)
                        && text.contains("beginbfchar")
                    {
                        assert!(
                            text.contains("<0004> <00410042>"),
                            "ToUnicode must map ligature <0004> to \"AB\" (<00410042>), got:\n{text}"
                        );
                        found_tounicode = true;
                    } else if buf.starts_with(&[0, 1, 0, 0]) {
                        // Subsetted TrueType font: must include glyph 4 (so maxp.numGlyphs >= 5).
                        found_subset_font = true;
                    }
                }
                pos = start + end_rel + 9;
            } else {
                break;
            }
        }
        assert!(found_tounicode, "expected a ToUnicode CMap stream in PDF");
        assert!(found_subset_font, "expected a subsetted TrueType font stream in PDF");

        // 2. letter_spacing != 0.0 -> ligatures suppressed, separate <0001> and <0002>.
        let mut file2 = PdfBuilder::new();
        let ff2 = face_file.clone();
        file2.letters.faces = Some(std::rc::Rc::new(move |_| vec![PrintedFace {
            file: ff2.clone(), thicker: 0.0, slant: 0.0, only: None,
        }]));
        let mut p2 = PdfPainter::new(&mut file2, Rect { x: 0.0, y: 0.0, w: 99.0, h: 99.0 });
        let run2 = TextRun::FastRun {
            font: "normal normal Boxes".into(), size: 10.0, text: "AB".into(),
            letter_spacing: 1.5, x: 1.0, y: 9.0,
        };
        crate::text_measure::on_a_page(crate::text_measure::page_measurer, || {
            p2.draw_text_run(&run2, &Brush::Solid(Color::BLACK), 1.0)
        });
        let (page2, _) = p2.finish();
        assert!(
            page2.contains("0001") && page2.contains("0002") && !page2.contains("0004"),
            "non-zero letter_spacing must disable ligatures, got:\n{page2}"
        );

        // 3. Real Zapfino font (when present on macOS): "Zapfino ffi" emits
        //    single ligature glyphs and multi-char /ToUnicode entries in PDF.
        if let Ok(zf_bytes) = std::fs::read("/System/Library/Fonts/Supplemental/Zapfino.ttf")
            && let Some(zf) = crate::geometry::font_file::FontFile::read(&zf_bytes, "Zapfino")
        {
            let zf = std::rc::Rc::new(zf);
            let mut zfile = PdfBuilder::new();
            let zfc = zf.clone();
            zfile.letters.faces = Some(std::rc::Rc::new(move |_| vec![PrintedFace {
                file: zfc.clone(), thicker: 0.0, slant: 0.0, only: None,
            }]));
            let mut zp = PdfPainter::new(&mut zfile, Rect { x: 0.0, y: 0.0, w: 300.0, h: 100.0 });
            let zrun = TextRun::FastRun {
                font: "normal normal Zapfino".into(), size: 24.0, text: "Zapfino ffi".into(),
                letter_spacing: 0.0, x: 10.0, y: 50.0,
            };
            crate::text_measure::on_a_page(crate::text_measure::page_measurer, || {
                zp.draw_text_run(&zrun, &Brush::Solid(Color::BLACK), 1.0)
            });
            let _ = zp.finish();
            zfile.write_fonts();
            let zpdf = zfile.into_bytes();
            let mut z_cmap = String::new();
            let mut zpos = 0;
            while let Some(i) = zpdf[zpos..].windows(8).position(|w| w == b"stream\r\n" || w == b"\nstream\n") {
                let s = zpos + i + 8;
                if let Some(er) = zpdf[s..].windows(9).position(|w| w == b"endstream") {
                    let mut dec = ZlibDecoder::new(&zpdf[s..s + er]);
                    let mut txt = String::new();
                    if dec.read_to_string(&mut txt).is_ok() && txt.contains("beginbfchar") {
                        z_cmap = txt;
                    }
                    zpos = s + er + 9;
                } else {
                    break;
                }
            }
            assert!(z_cmap.contains("<005A0061007000660069006E006F>"), "missing Zapfino ToUnicode:\n{z_cmap}");
            assert!(z_cmap.contains("<006600660069>"), "missing ffi ToUnicode:\n{z_cmap}");
        }
    }

    /// Item 43 (row 686): PDF letter-spacing follows extended grapheme clusters like the
    /// canvas — a combining mark stays attached to its base glyph with no spacing before it,
    /// spacing is inserted once per cluster, and a following piece lands at the canvas's x.
    #[cfg(not(all(feature = "d2d", windows)))]
    #[test]
    fn pdf_letter_spacing_follows_grapheme_clusters_like_canvas() {
        use crate::geometry::{font_file::boxes, pdf::PrintedFace};
        // Extend the synthetic Boxes font so U+0301 (combining acute) maps to gid 4 with 0 advance.
        let mut tables = boxes::tables();
        let cmap = tables.get_mut(b"cmap").unwrap();
        // Format-4 subtable in boxes::tables() has endCode[2]=0x65e5, startCode[2]=0x65e5, idDelta[2]=4-0x65e5.
        for pair in [
            (30usize, 0x0301u16),                 // endCode[2]
            (40usize, 0x0301u16),                 // startCode[2]
            (48usize, 4u16.wrapping_sub(0x0301)), // idDelta[2]
        ] {
            cmap[pair.0..pair.0 + 2].copy_from_slice(&pair.1.to_be_bytes());
        }
        // gid 4 hmtx advance = 0 (at bytes 16..18).
        tables.get_mut(b"hmtx").unwrap()[16..18].copy_from_slice(&0u16.to_be_bytes());
        let face_file = std::rc::Rc::new(boxes::font(&tables).expect("synthetic font with U+0301"));

        fn measurer(_font: &str, _size: f64) -> Box<dyn Fn(&str) -> f64> {
            Box::new(|s: &str| {
                s.chars().map(|c| match c {
                    'A' => 6.0,
                    'B' => 7.0,
                    '\u{0301}' => 0.0,
                    _ => 5.0,
                }).sum()
            })
        }

        let render = |ls: f64| -> String {
            let mut file = PdfBuilder::new();
            let ff = face_file.clone();
            file.letters.faces = Some(std::rc::Rc::new(move |_| vec![PrintedFace {
                file: ff.clone(), thicker: 0.0, slant: 0.0, only: None,
            }]));
            let mut p = PdfPainter::new(&mut file, Rect { x: 0.0, y: 0.0, w: 99.0, h: 99.0 });
            // "A\u{0301}B" is in the embedded face (3 scalars, 2 graphemes); "x" falls back to standard.
            let run = TextRun::FastRun {
                font: "normal normal Boxes".into(), size: 10.0, text: "A\u{0301}Bx".into(),
                letter_spacing: ls, x: 1.0, y: 9.0,
            };
            crate::text_measure::on_a_page(measurer, || {
                p.draw_text_run(&run, &Brush::Solid(Color::BLACK), 1.0)
            });
            p.finish().0
        };

        // Spaced (ls = 2.0):
        // - 'A' (0001) and '\u{0301}' (0004) stay joined with NO -200 shift between them.
        // - -200 shift (2.0 pt) appears AFTER '\u{0301}' before 'B' (0002).
        // - Piece 2 ("x") starts at x = 1.0 + (6.0 + 0.0 + 7.0) + 2 * 2.0 = 18.0 (not 20.0).
        let spaced = render(2.0);
        assert!(
            spaced.contains("[<00010004>-200 <0002>] TJ"),
            "combining mark must stay attached to base glyph with spacing once per cluster, got:\n{spaced}"
        );
        assert!(
            spaced.contains("1 0 0 -1 18 9 Tm\n(x) Tj"),
            "next piece after 2-grapheme piece must start at x=18 (canvas width), got:\n{spaced}"
        );

        // 0-spacing control: no shift between glyphs and piece 2 starts at 1.0 + 13.0 = 14.0.
        let unspaced = render(0.0);
        assert!(
            unspaced.contains("[<000100040002>] TJ") && unspaced.contains("1 0 0 -1 14 9 Tm\n(x) Tj"),
            "0-spacing control must not move by a bit, got:\n{unspaced}"
        );
    }

    /// Row 709: invisible format characters (e.g. U+200B ZWSP) get 0 letter-spacing on the
    /// printed page, matching Chrome 159 and the canvas.
    #[cfg(not(all(feature = "d2d", windows)))]
    #[test]
    fn pdf_letter_spacing_skips_invisible_format_characters() {
        use crate::geometry::{font_file::boxes, pdf::PrintedFace};
        // Map U+200B (ZWSP) to gid 4 with 0 advance in the synthetic Boxes font.
        let mut tables = boxes::tables();
        let cmap = tables.get_mut(b"cmap").unwrap();
        for pair in [
            (30usize, 0x200Bu16),
            (40usize, 0x200Bu16),
            (48usize, 4u16.wrapping_sub(0x200B)),
        ] {
            cmap[pair.0..pair.0 + 2].copy_from_slice(&pair.1.to_be_bytes());
        }
        tables.get_mut(b"hmtx").unwrap()[16..18].copy_from_slice(&0u16.to_be_bytes());
        let face_file = std::rc::Rc::new(boxes::font(&tables).expect("synthetic font with U+200B"));

        fn measurer(_font: &str, _size: f64) -> Box<dyn Fn(&str) -> f64> {
            Box::new(|s: &str| {
                s.chars().map(|c| match c {
                    'A' => 6.0,
                    'B' => 7.0,
                    '\u{200b}' => 0.0,
                    _ => 5.0,
                }).sum()
            })
        }

        let render = |ls: f64| -> String {
            let mut file = PdfBuilder::new();
            let ff = face_file.clone();
            file.letters.faces = Some(std::rc::Rc::new(move |_| vec![PrintedFace {
                file: ff.clone(), thicker: 0.0, slant: 0.0, only: None,
            }]));
            let mut p = PdfPainter::new(&mut file, Rect { x: 0.0, y: 0.0, w: 99.0, h: 99.0 });
            // "A\u{200b}B" has 2 visible letters + 1 ZWSP; "x" falls back to standard.
            let run = TextRun::FastRun {
                font: "normal normal Boxes".into(), size: 10.0, text: "A\u{200b}Bx".into(),
                letter_spacing: ls, x: 1.0, y: 9.0,
            };
            crate::text_measure::on_a_page(measurer, || {
                p.draw_text_run(&run, &Brush::Solid(Color::BLACK), 1.0)
            });
            p.finish().0
        };

        // Spaced (ls = 2.0): A gets 2.0, U+200B gets 0.0, B gets 2.0 -> "x" starts at 1 + 13 + 4 = 18 (not 20).
        let spaced = render(2.0);
        assert!(
            spaced.contains("1 0 0 -1 18 9 Tm\n(x) Tj"),
            "invisible ZWSP must not add letter-spacing on the page (want x=18), got:\n{spaced}"
        );
        // 0-spacing control: unchanged at x=14.
        let unspaced = render(0.0);
        assert!(
            unspaced.contains("1 0 0 -1 14 9 Tm\n(x) Tj"),
            "0-spacing control must stay at x=14, got:\n{unspaced}"
        );
    }
}
