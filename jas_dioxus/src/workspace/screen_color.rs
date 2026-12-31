//! The colour of a point that is seen: of the drawing under the Eyedropper
//! (TOOLS.md, *The Eyedropper*), and of any place on the screen, where the
//! browser lends a picker (PANELS.md, *The Color panel*).

#[cfg(feature = "web")]
use super::app_state::AppState;
use crate::geometry::element::Color;

/// The colour that a pixel of the drawing shows on white paper; none where
/// nothing is drawn. `rgba` is not multiplied by its alpha.
pub(crate) fn on_white(rgba: [u8; 4]) -> Option<Color> {
    let a = f64::from(rgba[3]) / 255.0;
    let part = |c: u8| ((f64::from(c) * a + 255.0 * (1.0 - a)).round()) / 255.0;
    (rgba[3] > 0).then(|| Color::rgb(part(rgba[0]), part(rgba[1]), part(rgba[2])))
}

/// The browser's picker for the screen, `EyeDropper`, if it has one.
#[cfg(target_arch = "wasm32")]
fn eye_dropper() -> Option<js_sys::Function> {
    use wasm_bindgen::JsCast;
    js_sys::Reflect::get(&web_sys::window()?.into(), &"EyeDropper".into()).ok()?.dyn_into().ok()
}

/// `host.picks_screen_color`.
pub(crate) fn can_pick() -> bool {
    #[cfg(target_arch = "wasm32")]
    return eye_dropper().is_some();
    #[cfg(not(target_arch = "wasm32"))]
    return false;
}

/// Pick from Screen: the browser asks the person for a place, and the colour
/// there is chosen as one of the Color panel is. Broken off, nothing happens.
#[cfg(feature = "web")]
pub(crate) fn pick(act: super::app_state::Act) {
    #[cfg(target_arch = "wasm32")]
    {
        use wasm_bindgen::JsCast;
        let opened = (|| {
            let dropper = js_sys::Reflect::construct(&eye_dropper()?, &js_sys::Array::new()).ok()?;
            let open: js_sys::Function = js_sys::Reflect::get(&dropper, &"open".into()).ok()?.dyn_into().ok()?;
            open.call0(&dropper).ok()?.dyn_into::<js_sys::Promise>().ok()
        })();
        let Some(opened) = opened else { return };
        wasm_bindgen_futures::spawn_local(async move {
            let Ok(picked) = wasm_bindgen_futures::JsFuture::from(opened).await else { return };
            let color = js_sys::Reflect::get(&picked, &"sRGBHex".into()).ok()
                .and_then(|h| h.as_string())
                .and_then(|h| Color::from_hex(h.trim_start_matches('#')));
            if let Some(color) = color {
                (act.0.borrow_mut())(Box::new(move |st: &mut AppState| st.set_active_color(color)));
            }
        });
    }
    #[cfg(not(target_arch = "wasm32"))]
    { let _ = act; }
}

#[cfg(feature = "web")]
impl AppState {
    /// The Eyedropper's click with Shift and without Alt: the colour of the
    /// drawing at the point becomes the fill or the stroke, whichever is on top.
    /// True when the press was that and no one else may have it.
    pub(crate) fn try_pick_drawn_color(&mut self, x: f64, y: f64, shift: bool, alt: bool) -> bool {
        if self.active_tool != crate::tools::tool::ToolKind::Eyedropper || !shift || alt { return false; }
        if let Some(color) = self.drawn_color_at(x, y) { self.set_active_color(color); }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drawn_pixel_is_seen_on_white_paper() {
        assert_eq!(on_white([10, 20, 30, 0]), None);
        assert_eq!(on_white([200, 90, 30, 255]), Some(Color::rgb(200.0 / 255.0, 90.0 / 255.0, 30.0 / 255.0)));
        assert_eq!(on_white([255, 0, 0, 51]), Some(Color::rgb(1.0, 204.0 / 255.0, 204.0 / 255.0)));
    }
}
