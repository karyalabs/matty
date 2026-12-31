//! Fonts the page downloads only once text needs them. IBM Plex Sans has no
//! Arabic, and GPUI can have the browser draw only scripts whose letters
//! stand alone, so Arabic and Persian were empty boxes on the web. The first
//! message with either brings IBM Plex Sans Arabic, about 200 KB.

use std::borrow::Cow;
use std::cell::Cell;

use gpui_kit::{App, AsyncApp};
use wasm_bindgen::{JsCast as _, JsValue};
use wasm_bindgen_futures::JsFuture;

/// Whether `text` has a letter of the Arabic script, which Persian and Urdu
/// use too.
fn is_arabic(text: &str) -> bool {
    text.chars().any(|c| {
        matches!(c, '\u{600}'..='\u{6ff}' | '\u{750}'..='\u{77f}' | '\u{8a0}'..='\u{8ff}'
            | '\u{fb50}'..='\u{fdff}' | '\u{fe70}'..='\u{fefc}')
    })
}

/// Downloads the Arabic fonts the first time text is drawn without them.
/// When the download fails, the next such text tries again.
pub fn load_when_needed(cx: &mut App) {
    thread_local! {
        static ASKED: Cell<bool> = const { Cell::new(false) };
    }
    cx.on_missing_glyphs(|missing, cx| {
        if ASKED.get() || !missing.iter().any(|glyph| is_arabic(glyph.grapheme())) {
            return;
        }
        ASKED.set(true);
        cx.spawn(async move |cx: &mut AsyncApp| match download().await {
            Ok(fonts) => cx.update(|cx| {
                if let Err(error) = cx.text_system().add_fonts(fonts) {
                    tracing::warn!(%error, "could not load the Arabic fonts");
                }
                cx.refresh_windows();
            }),
            Err(error) => {
                tracing::warn!(?error, "could not download the Arabic fonts");
                ASKED.set(false);
            }
        })
        .detach();
    })
    .detach();
}

/// The files `window.mattyArabicFonts` names (index.html).
async fn download() -> Result<Vec<Cow<'static, [u8]>>, JsValue> {
    let window = web_sys::window().ok_or(JsValue::NULL)?;
    let names =
        js_sys::Reflect::get(&window, &"mattyArabicFonts".into())?.dyn_into::<js_sys::Array>()?;
    let mut fonts = Vec::new();
    for name in names.iter().filter_map(|name| name.as_string()) {
        let response = JsFuture::from(window.fetch_with_str(&format!("./matty-web-{name}.ttf")))
            .await?
            .dyn_into::<web_sys::Response>()?;
        if !response.ok() {
            return Err(response.status().into());
        }
        let bytes = JsFuture::from(response.array_buffer()?).await?;
        fonts.push(Cow::Owned(js_sys::Uint8Array::new(&bytes).to_vec()));
    }
    Ok(fonts)
}
