//! The faces of this machine for a page about to be exported, as the browser gives
//! them after the person's yes (PRINT.md, Letters). A browser says no more of the face
//! it draws a text in than how wide its letters are, so a face is taken where its
//! family and its style are those asked for and its letters are as wide as the
//! canvas's: one that is not proved is not printed in.

use std::collections::{BTreeMap, BTreeSet};

use crate::geometry::pdf::PrintedFace;

/// What a face is called: `Bold Italic`.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Style {
    weight: u16,
    slanted: bool,
    /// Neither condensed nor extended.
    plain: bool,
}

/// What the words of a style name say of it. The names are the makers' own; what one
/// means by a word that is not here is for the widths to tell.
fn style_of(name: &str) -> Style {
    let name: String = name.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
    let has = |words: &[&str]| words.iter().any(|w| name.contains(w));
    let weight = if has(&["thin", "hairline"]) { 100 }
        else if has(&["extralight", "ultralight"]) { 200 }
        else if has(&["light"]) { 300 }
        else if has(&["medium"]) { 500 }
        else if has(&["semibold", "demi"]) { 600 }
        else if has(&["extrabold", "ultrabold", "heavy"]) { 800 }
        else if has(&["black"]) { 900 }
        else if has(&["bold"]) { 700 }
        // The Japanese makers' numbers.
        else if let Some(n) = name.strip_prefix('w').and_then(|n| n.parse::<u16>().ok()) { (n * 100).clamp(100, 900) }
        else { 400 };
    Style { weight, slanted: has(&["italic", "oblique", "slanted"]), plain: !has(&["cond", "compressed", "narrow", "extended", "expanded", "wide"]) }
}

/// How far a face is from the one asked for: the least is the one CSS takes (Fonts 4,
/// 5.2: its width, its slant, then its weight, where a plain text looks heavier first
/// up to 500, a light one lighter, and a bold one heavier).
fn distance(asked: (u16, bool), has: Style) -> (bool, bool, u8, u16) {
    let (weight, slanted) = asked;
    let off = has.weight.abs_diff(weight);
    let side = match (weight, has.weight) {
        (a, h) if a == h => 0,
        (400..=500, h) if h > weight && h <= 500 => 1,
        (400..=500, h) if h < weight => 2,
        (0..400, h) if h < weight => 1,
        (501.., h) if h > weight => 1,
        _ => 3,
    };
    (!has.plain, has.slanted != slanted, side, off)
}

/// The weight and the slant of a run's font, and its families, where a generic one, and
/// the one a browser takes for a family it has not, are those a system gives for it.
fn asked_of(font: &str) -> ((u16, bool), Vec<String>) {
    let [style, weight, family] = crate::geometry::pdf_faces::parts(font);
    let weight = match weight { "bold" | "bolder" => 700, "lighter" => 100, w => w.parse().unwrap_or(400) };
    let plain: [&[&str]; 3] = [&["Times", "Times New Roman", "Liberation Serif", "DejaVu Serif", "Noto Serif"],
                 &["Helvetica", "Arial", "Liberation Sans", "DejaVu Sans", "Roboto", "Noto Sans"],
                 &["Courier", "Courier New", "Menlo", "Consolas", "Liberation Mono", "DejaVu Sans Mono", "Noto Sans Mono"]];
    let mut families = vec![];
    for family in family.split(',').map(|f| f.trim().trim_matches(['"', '\'']).trim()).chain(["serif", "sans-serif"]) {
        match family.to_lowercase().as_str() {
            "serif" => families.extend(plain[0].iter().map(|f| f.to_string())),
            "sans-serif" | "system-ui" => families.extend(plain[1].iter().map(|f| f.to_string())),
            "monospace" => families.extend(plain[2].iter().map(|f| f.to_string())),
            _ => families.push(family.to_string()),
        }
    }
    ((weight, matches!(style, "italic" | "oblique")), families)
}

/// Families that hold the letters of many languages, for those a text's own has not.
const OTHERS: [&str; 20] = ["Hiragino Sans", "Yu Gothic", "Meiryo", "MS Gothic", "Noto Sans CJK JP", "Hiragino Sans GB", "Microsoft YaHei", "Noto Sans CJK SC",
                            "Apple SD Gothic Neo", "Malgun Gothic", "Lucida Grande", "Arial", "Segoe UI", "DejaVu Sans", "Noto Sans", "Segoe UI Symbol",
                            "Apple Symbols", "Zapf Dingbats", "Menlo", "Arial Unicode MS"];

/// Letters whose widths tell one face of a family from the next, where a text's own do not.
const TELLING: &str = "Wagm&1";

/// What a page needs: each font of the drawing, and the letters it draws.
pub(crate) type Asked = BTreeMap<String, BTreeSet<char>>;
/// What it is given.
pub(crate) type Given = BTreeMap<String, Vec<PrintedFace>>;

/// Whether this browser gives faces at all.
pub(crate) fn offered() -> bool {
    #[cfg(target_arch = "wasm32")]
    return browser::asks().is_some();
    #[cfg(not(target_arch = "wasm32"))]
    false
}

#[cfg(target_arch = "wasm32")]
pub(crate) use browser::faces_for;

#[cfg(target_arch = "wasm32")]
mod browser {
    use super::*;
    use crate::geometry::font_file::FontFile;
    use js_sys::{Function, Promise, Reflect};
    use std::rc::Rc;
    use wasm_bindgen::{JsCast, JsValue};
    use wasm_bindgen_futures::JsFuture;

    pub(super) fn asks() -> Option<Function> {
        Reflect::get(&JsValue::from(web_sys::window()?), &"queryLocalFonts".into()).ok()?.dyn_into().ok()
    }

    /// A face as the browser lists it, and its file once that was read: None inside for
    /// one that a page cannot hold.
    struct Listed {
        family: String,
        style: Style,
        name: String,
        face: JsValue,
        file: Option<Option<Rc<FontFile>>>,
    }

    impl Listed {
        async fn file(&mut self) -> Option<Rc<FontFile>> {
            if self.file.is_none() {
                let file = bytes_of(&self.face).await.and_then(|b| FontFile::read(&b, &self.name)).and_then(|f| {
                    // A variable face read at its own PostScript name (or resolved to a
                    // named instance by `FontFile::read`) is ready; otherwise instantiate
                    // at the listed style's weight (`gvar`/`avar`).
                    if !f.varies() || f.name() == self.name {
                        Some(f)
                    } else {
                        f.at_name(&self.name).or_else(|| f.at_weight(self.style.weight))
                    }
                });
                self.file = Some(file.map(Rc::new));
            }
            self.file.clone().flatten()
        }
    }

    async fn bytes_of(face: &JsValue) -> Option<Vec<u8>> {
        let read: Function = Reflect::get(face, &"blob".into()).ok()?.dyn_into().ok()?;
        let blob = JsFuture::from(read.call0(face).ok()?.dyn_into::<Promise>().ok()?).await.ok()?;
        let bytes = JsFuture::from(blob.dyn_into::<web_sys::Blob>().ok()?.array_buffer()).await.ok()?;
        Some(js_sys::Uint8Array::new(&bytes).to_vec())
    }

    async fn listed() -> Option<Vec<Listed>> {
        let all = JsFuture::from(asks()?.call0(&web_sys::window()?.into()).ok()?.dyn_into::<Promise>().ok()?).await.ok()?;
        Some(js_sys::Array::from(&all).iter().filter_map(|face| {
            let says = |what: &str| Reflect::get(&face, &what.into()).ok()?.as_string();
            Some(Listed { family: says("family")?, style: style_of(&says("style")?), name: says("postscriptName")?, face, file: None })
        }).collect())
    }

    /// The faces of a family, the nearest to the one asked for first.
    fn nearest(all: &[Listed], family: &str, asked: (u16, bool)) -> Vec<usize> {
        let mut of: Vec<usize> = (0..all.len()).filter(|i| all[*i].family.eq_ignore_ascii_case(family)).collect();
        of.sort_by_key(|i| distance(asked, all[*i].style));
        of
    }

    /// Whether the browser makes `letter` thicker for a bold. It does not in a face that
    /// the system counts as bold, whatever the face calls itself (Impact).
    fn thickened(style: &str, weight: &str, family: &str, letter: char) -> bool {
        let drawn = |weight: &str| {
            let canvas: web_sys::HtmlCanvasElement = web_sys::window()?.document()?.create_element("canvas").ok()?.dyn_into().ok()?;
            (canvas.set_width(80), canvas.set_height(80));
            let ctx: web_sys::CanvasRenderingContext2d = canvas.get_context("2d").ok()??.dyn_into().ok()?;
            ctx.set_font(&crate::text_measure::font_string(style, weight, 64.0, family));
            ctx.fill_text(&letter.to_string(), 10.0, 70.0).ok()?;
            Some(ctx.get_image_data(0.0, 0.0, 80.0, 80.0).ok()?.data().0)
        };
        drawn(weight) != drawn("normal")
    }

    /// The faces of each font of `asked`. None of them where the person says no.
    pub(crate) async fn faces_for(asked: Asked) -> Given {
        let Some(mut all) = listed().await else { return Given::new() };
        let mut out = Given::new();
        for (font, letters) in asked {
            let [style, weight, family] = crate::geometry::pdf_faces::parts(&font);
            // Large, so that a screen's pixels do not round a width.
            let canvas = crate::text_measure::make_measurer(&crate::text_measure::font_string(style, weight, 1000.0, family), 1000.0);
            let drawn: BTreeMap<char, f64> = letters.iter().copied().chain(TELLING.chars()).map(|c| (c, canvas(&c.to_string()))).collect();
            let (asked, families) = asked_of(&font);
            let mut faces: Vec<PrintedFace> = vec![];
            // Skia makes a bold an outline thicker by a thirty-second, and leans a slant by a quarter.
            let made = |has: Style, file: &FontFile| {
                let shown = letters.iter().find(|c| !c.is_whitespace() && file.glyph(**c).is_some());
                let thicker = asked.0 >= 600 && has.weight < 600 && shown.is_none_or(|c| thickened(style, weight, family, *c));
                (if thicker { 1.0 / 32.0 } else { 0.0 }, if asked.1 && !has.slanted { 0.25 } else { 0.0 })
            };
            let off = |file: &FontFile, c: char| file.glyph(c).map(|g| (file.advance(g) - drawn[&c]).abs());
            // The text's own face: every letter it has is as wide as it is drawn.
            'own: for family in &families {
                for i in nearest(&all, family, asked) {
                    let has = all[i].style;
                    let Some(file) = all[i].file().await else { continue };
                    let matches = |f: &FontFile| {
                        letters.iter().any(|c| f.glyph(*c).is_some())
                            && letters.iter().copied().chain(TELLING.chars()).all(|c| off(f, c).is_none_or(|n| n < 1.0))
                    };
                    if matches(&file) {
                        let (thicker, slant) = made(has, &file);
                        faces.push(PrintedFace { file, thicker, slant, only: None });
                        break 'own;
                    }
                    // If the browser listed only the base variable face or the run asks for a
                    // continuous weight not listed as a named entry, try instancing at asked.0.
                    if file.varies() {
                        if let Some(inst) = file.at_weight(asked.0) {
                            if matches(&inst) {
                                let (thicker, slant) = made(Style { weight: asked.0, ..has }, &inst);
                                faces.push(PrintedFace { file: Rc::new(inst), thicker, slant, only: None });
                                break 'own;
                            }
                        }
                    }
                }
            }
            // The letters it has not, or all where it cannot be held.
            for family in families.iter().map(String::as_str).chain(OTHERS) {
                let left: Vec<char> = letters.iter().copied().filter(|c| !c.is_whitespace() && faces.iter().all(|f| f.glyph(*c).is_none())).collect();
                if left.is_empty() { break }
                let Some(i) = nearest(&all, family, asked).first().copied() else { continue };
                let has = all[i].style;
                let Some(file) = all[i].file().await else { continue };
                // The letters of an alphabet go together, or a word would be in two faces;
                // a Chinese one or a sign goes by itself, and is as wide in most faces.
                let (words, signs): (Vec<char>, Vec<char>) = left.into_iter().partition(|c| *c < '\u{2000}');
                let mut only: BTreeSet<char> = signs.into_iter().filter(|c| off(&file, *c).is_some_and(|n| n < 10.0)).collect();
                if words.iter().all(|c| off(&file, *c).is_none_or(|n| n < 1.0)) {
                    only.extend(words.into_iter().filter(|c| file.glyph(*c).is_some()).chain([' ']));
                }
                if only.iter().any(|c| *c != ' ') {
                    let (thicker, slant) = made(has, &file);
                    faces.push(PrintedFace { file, thicker, slant, only: Some(only) });
                }
            }
            out.insert(font, faces);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_style_is_read_from_its_name() {
        let said = |name| { let s = style_of(name); (s.weight, s.slanted, s.plain) };
        for (name, style) in [
            ("Regular", (400, false, true)), ("Bold Italic", (700, true, true)), ("Light Oblique", (300, true, true)), ("SemiBold", (600, false, true)),
            ("Condensed Black", (900, false, false)), ("UltraLight", (200, false, true)), ("W0", (100, false, true)), ("W4", (400, false, true)), ("W9", (900, false, true)),
            ("ExtraBold", (800, false, true)), ("Medium Italic", (500, true, true)), ("Book", (400, false, true)), ("Wide", (400, false, false)),
        ] { assert_eq!(said(name), style, "{name}"); }
    }

    /// The order in which CSS takes a family's faces.
    #[test]
    fn the_nearest_face_is_the_one_a_browser_takes() {
        let order = |asked: (u16, bool), names: &[&'static str]| {
            let mut of = names.to_vec();
            of.sort_by_key(|n| distance(asked, style_of(n)));
            of.join(" ")
        };
        let all = ["Thin", "Light", "Regular", "Medium", "Bold", "Black", "Italic", "Condensed"];
        assert_eq!(order((400, false), &all), "Regular Medium Light Thin Bold Black Italic Condensed");
        assert_eq!(order((700, false), &all), "Bold Black Medium Regular Light Thin Italic Condensed");
        assert_eq!(order((300, false), &all), "Light Thin Regular Medium Bold Black Italic Condensed");
        assert_eq!(order((700, true), &["Bold", "Italic", "Bold Italic"]), "Bold Italic Italic Bold");
    }

    #[test]
    fn a_font_names_its_families() {
        let (style, families) = asked_of("italic 600 \"Open Sans\", monospace");
        assert_eq!((style, &families[..3]), ((600, true), &["Open Sans".to_string(), "Courier".into(), "Courier New".into()][..]));
        // The family that is taken where the machine has none of them.
        assert!(asked_of("normal bold Nothing").1.iter().any(|f| f == "Times"));
        assert_eq!(asked_of("normal bold sans-serif").0, (700, false));
    }
}

#[cfg(all(test, target_arch = "wasm32"))]
pub(crate) mod browser_tests {
    use super::*;
    use crate::geometry::font_file::boxes;
    use wasm_bindgen::JsCast;
    use wasm_bindgen_test::*;

    /// Run `code`, which may wait, with `bytes`.
    pub(crate) async fn run(code: &str, bytes: &[u8]) {
        let f = js_sys::Function::new_with_args("bytes", &format!("return (async () => {{ {code} }})()"));
        let done = f.call1(&wasm_bindgen::JsValue::NULL, &js_sys::Uint8Array::from(bytes)).expect("it starts");
        wasm_bindgen_futures::JsFuture::from(done.dyn_into::<js_sys::Promise>().unwrap()).await.expect("it ends well");
    }

    fn asked(font: &str, letters: &str) -> Asked {
        Asked::from([(font.to_string(), letters.chars().collect())])
    }

    /// The browser's list is lent, as a test cannot say yes for a person: a canvas that
    /// draws in a face, and the same face and two others of its family in the list.
    #[wasm_bindgen_test]
    async fn a_page_is_given_the_face_the_canvas_draws() {
        let had = offered();
        run("const f = new FontFace('Boxes', bytes.slice()); await f.load(); document.fonts.add(f);
             const list = [['Boxes', 'Light', 'A'], ['Boxes', 'Regular', 'B'], ['Elsewhere', 'Regular', 'C']];
             window.jasAsked = 0; window.jasHad = window.queryLocalFonts;
             window.queryLocalFonts = async () => { window.jasAsked++; return list.map(([family, style, postscriptName]) =>
                 ({ family, style, postscriptName, blob: async () => new Blob([postscriptName == 'A' ? new Uint8Array(9) : bytes]) })) }", &boxes::file()).await;
        assert!(offered());
        let given = faces_for(asked("normal normal Boxes", "AB日")).await;
        let faces = &given["normal normal Boxes"];
        assert_eq!((faces.len(), faces[0].file.name(), faces[0].thicker, faces[0].slant, &faces[0].only), (1, "Boxes".to_string(), 0.0, 0.0, &None));
        // The browser makes a bold of it, and so does the page.
        let bold = faces_for(asked("italic bold Boxes", "A")).await;
        assert!(bold["italic bold Boxes"][0].thicker > 0.0 && bold["italic bold Boxes"][0].slant > 0.0);
        // A face that is as it should be by its name, and is not the one that is drawn.
        assert!(faces_for(asked("normal normal Elsewhere", "AB")).await["normal normal Elsewhere"].is_empty());

        // A letter that the text's own face cannot print is printed in another where it is
        // as wide there, and only such a letter: an A is not, here.
        let mut other = boxes::tables();
        other.get_mut(b"hmtx").unwrap()[4] = 1;
        run("const was = window.queryLocalFonts; window.jasWas = was; window.queryLocalFonts = async () => [{ family: 'Hiragino Sans', style: 'W4', postscriptName: 'D', blob: async () => new Blob([bytes]) }]",
            &boxes::file_of_tables(other)).await;
        let given = faces_for(asked("normal normal Boxes", "A日")).await;
        assert_eq!(given["normal normal Boxes"].iter().map(|f| f.only.clone()).collect::<Vec<_>>(), [Some(BTreeSet::from(['日']))]);
        // A letter as wide as it is drawn is not taken without the others of its alphabet.
        let given = faces_for(asked("normal normal Boxes", "AB")).await;
        assert!(given["normal normal Boxes"].is_empty());
        let given = faces_for(asked("normal normal Boxes", "B B")).await;
        assert_eq!(given["normal normal Boxes"][0].only, Some(BTreeSet::from([' ', 'B'])));
        // Nor is a sign that is not as wide as it is drawn.
        let lend = |faces: &str| format!("window.queryLocalFonts = async () => {faces}.map(([family, style, postscriptName]) => ({{ family, style, postscriptName, blob: async () => new Blob([bytes]) }}))");
        let mut narrow = boxes::tables();
        narrow.get_mut(b"hmtx").unwrap()[16..18].copy_from_slice(&[1, 0]);
        run(&lend("[['Hiragino Sans', 'W4', 'D']]"), &boxes::file_of_tables(narrow)).await;
        assert!(faces_for(asked("normal normal Boxes", "日")).await["normal normal Boxes"].is_empty());

        // A face with the family's name and the text's letters, whose other letters are not
        // the family's, is another face: here its A and B are called W and X.
        let mut lettered = boxes::tables();
        for at in [12 + 14 + 3, 12 + 16 + 8 + 3] { lettered.get_mut(b"cmap").unwrap()[at] += 0x16; }
        lettered.get_mut(b"cmap").unwrap()[12 + 16 + 16 + 3] -= 0x16;
        run(&lend("[['Boxes', 'Regular', 'D']]"), &boxes::file_of_tables(lettered)).await;
        assert_eq!(faces_for(asked("normal normal Boxes", "日")).await["normal normal Boxes"][0].only, Some(BTreeSet::from([' ', '日'])));

        // A face that can be any weight is stored in the one that has its name.
        let mut varies = boxes::tables();
        varies.insert(*b"fvar", vec![0; 16]);
        let varies = boxes::file_of_tables(varies);
        run(&lend("[['Boxes', 'Regular', 'Boxes-Medium']]"), &varies).await;
        assert!(faces_for(asked("normal normal Boxes", "A")).await["normal normal Boxes"].is_empty());
        run(&lend("[['Boxes', 'Medium', 'Boxes-Medium'], ['Boxes', 'Regular', 'Boxes']]"), &varies).await;
        assert_eq!(faces_for(asked("normal normal Boxes", "A")).await["normal normal Boxes"].len(), 1);

        // A face that the browser counts as bold already is not made thicker.
        run("const f = new FontFace('Solid', bytes.slice(), { weight: '400 900' }); await f.load(); document.fonts.add(f)", &boxes::file()).await;
        run(&lend("[['Solid', 'Regular', 'Solid']]"), &boxes::file()).await;
        assert_eq!(faces_for(asked("normal bold Solid", "A")).await["normal bold Solid"][0].thicker, 0.0);
        run("window.queryLocalFonts = window.jasWas", &[]).await;

        // The export asks once, and the file holds the face.
        let doc = crate::geometry::svg::svg_to_document(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 400 400\"><text x=\"20\" y=\"60\" font-family=\"Boxes\" font-size=\"40\">A B</text></svg>");
        let export = |doc: &crate::document::document::Document| crate::workspace::clipboard::export_pdf(doc, &serde_json::json!({}), "a.pdf".into());
        let saved = || crate::workspace::clipboard::LAST_DOWNLOAD.with(|l| l.borrow_mut().take()).map(|(_, _, bytes)| String::from_utf8_lossy(&bytes).matches("/FontFile2").count());
        export(&doc);
        assert_eq!(saved(), None, "it is not there before the faces are");
        run("for (let i = 0; i < 20; i++) await new Promise(r => setTimeout(r, 20)); if (document.getElementById('jas-fonts-wait')) throw 'still there'", &[]).await;
        assert_eq!(saved(), Some(1));
        // Without a letter, or where the dialog says no fonts, nobody is asked.
        let mut plain = doc.clone();
        plain.print_preferences.graphics.font_download = crate::document::print_preferences::FontDownload::None;
        export(&plain);
        assert_eq!(saved(), Some(0));
        export(&crate::geometry::svg::svg_to_document("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 400 400\"><rect width=\"9\" height=\"9\"/></svg>"));
        assert_eq!(saved(), Some(0));
        run("if (window.jasAsked != 4) throw 'asked ' + window.jasAsked", &[]).await;

        // The person says no: the page is printed all the same.
        run("window.queryLocalFonts = async () => { throw new DOMException('no', 'NotAllowedError') }", &[]).await;
        export(&doc);
        run("for (let i = 0; i < 20; i++) await new Promise(r => setTimeout(r, 20))", &[]).await;
        assert_eq!(saved(), Some(0));
        // The browser takes its time: the notice has a way out.
        run("window.queryLocalFonts = () => new Promise(() => {})", &[]).await;
        export(&doc);
        run("await new Promise(r => setTimeout(r, 50)); document.querySelector('#jas-fonts-wait button').click(); await new Promise(r => setTimeout(r, 50)); if (document.getElementById('jas-fonts-wait')) throw 'still there'", &[]).await;
        assert_eq!(saved(), Some(0));
        run("if (window.jasHad) window.queryLocalFonts = window.jasHad; else delete window.queryLocalFonts", &[]).await;
        assert_eq!(offered(), had);
    }

    /// Row 612 (web): a run with letters a page cannot hold as letters (Hebrew, Arabic,
    /// Devanagari, colour emoji) is drawn on a canvas at 288 dpi and placed on the page as
    /// an image with invisible (`3 Tr`) searchable text; plain Latin stays letters, never a picture.
    #[wasm_bindgen_test]
    async fn a_page_draws_scripts_and_emoji_as_pictures_with_hidden_text() {
        let pdf_of = |svg: &str| {
            let doc = crate::geometry::svg::svg_to_document(svg);
            String::from_utf8_lossy(&crate::geometry::pdf::document_to_pdf(&doc)).into_owned()
        };
        let image_dim = |pdf: &str, key: &str| -> Option<u32> {
            let after = pdf.split("/ColorSpace /DeviceRGB").next()?.rsplit(key).next()?;
            after.split_whitespace().next()?.parse().ok()
        };
        let scripts = pdf_of(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 640 80" width="640" height="80"><text x="10" y="32" font-family="Arial" font-size="20" fill="rgb(30,60,90)" stroke="none">עברית  العربية  हिन्दी</text></svg>"#);
        assert!(scripts.contains("/Subtype /Image"), "three-scripts line must be drawn as a picture");
        assert!(scripts.contains("/SMask"), "three-scripts picture must carry an alpha mask");
        assert!(scripts.contains("3 Tr\n"), "three-scripts picture must carry invisible searchable text");
        assert!(scripts.contains("/ToUnicode"), "invisible text must carry a /ToUnicode CMap");
        assert!(!scripts.contains("(?????) Tj"), "three-scripts line must not fall back to question marks");
        // At 288 dpi (4 px/pt) for 15pt (20px SVG) text, width > 150px and height > 30px.
        let sw = image_dim(&scripts, "/Width ").expect("scripts image /Width");
        let sh = image_dim(&scripts, "/Height ").expect("scripts image /Height");
        assert!(sw > 150 && sh > 30, "expected 288-dpi image dimensions for three-scripts line, got {sw}x{sh}");

        let emoji = pdf_of(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 320 80" width="320" height="80"><text x="10" y="32" font-family="Apple Color Emoji" font-size="20" fill="rgb(30,60,90)" stroke="none">Emoji 😀 end</text></svg>"#);
        assert!(emoji.contains("/Subtype /Image"), "emoji run must be drawn as a picture");
        assert!(emoji.contains("3 Tr\n"), "emoji run must carry invisible searchable text");
        assert!(emoji.contains("/ToUnicode"), "emoji invisible text must carry a /ToUnicode CMap");
        let ew = image_dim(&emoji, "/Width ").expect("emoji image /Width");
        let eh = image_dim(&emoji, "/Height ").expect("emoji image /Height");
        // The emoji alone is the picture (some 80 pixels), and not its sentence (over 300).
        assert!((20..150).contains(&ew) && eh > 30, "expected the emoji alone at 288 dpi, got {ew}x{eh}");
        assert!(emoji.contains("(Emoji ) Tj") && emoji.contains("( end) Tj"), "the words beside an emoji stay letters");

        // An edge is a picture too, larger by its width than that of the inside, and the
        // line is said once for both (row 678).
        let line = |paint: &str| pdf_of(&format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 320 80" width="320" height="80"><text x="20" y="40" font-family="Arial" font-size="20" {paint}>עברית</text></svg>"#));
        let (inside, edge) = (r#"fill="rgb(30,60,90)""#, r#"stroke="rgb(200,0,0)" stroke-width="6" stroke-linejoin="round""#);
        let high = |pdf: &str| image_dim(pdf, "/Height ").expect("a picture's /Height");
        let (plain, hollow, both) = (line(&format!(r#"{inside} stroke="none""#)), line(&format!(r#"fill="none" {edge}"#)), line(&format!("{inside} {edge}")));
        // 6 units of the drawing are 18 pixels at 288 to an inch.
        let more = high(&hollow) as i64 - high(&plain) as i64;
        assert!((15..=21).contains(&more), "the edge's picture is {more} pixels higher, and not 18");
        for (name, pdf, pictures) in [("inside", &plain, 1), ("edge", &hollow, 1), ("both", &both, 2)] {
            assert_eq!((pdf.matches("/ColorSpace /DeviceRGB").count(), pdf.matches("3 Tr\n").count()), (pictures, 1), "{name}");
        }

        // CONTROL: plain Latin still prints as letters, never as a picture.
        let latin = pdf_of(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 320 80" width="320" height="80"><text x="10" y="32" font-family="sans-serif" font-size="20" fill="rgb(30,60,90)" stroke="none">The plain face, AVATAR</text></svg>"#);
        assert!(!latin.contains("/Subtype /Image"), "plain Latin must NOT be drawn as a picture");
        assert!(!latin.contains("3 Tr\n"), "plain Latin must NOT use invisible text");
        assert!(latin.contains("(The plain face, AVATAR) Tj"), "plain Latin must stay letters");
    }
}
