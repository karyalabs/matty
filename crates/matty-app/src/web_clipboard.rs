//! Pictures on the browser's clipboard. GPUI's web platform writes text
//! only, so Copy image hands its PNG to `navigator.clipboard.write` here.

use wasm_bindgen::{JsCast as _, JsValue};

/// Puts `png`, a PNG file's bytes, on the clipboard. The browser answers
/// later: an error when it refuses, as one without `ClipboardItem` does, or
/// when the page has lost the click that allows the write.
pub async fn write_png(png: &[u8]) -> Result<(), JsValue> {
    let window = web_sys::window().ok_or(JsValue::NULL)?;
    let parts = js_sys::Array::of1(&js_sys::Uint8Array::from(png));
    let options = web_sys::BlobPropertyBag::new();
    options.set_type("image/png");
    let blob = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &options)?;
    // web-sys has `ClipboardItem` and `Clipboard.write` behind its
    // unstable flag only, so both are reached by name.
    let kinds = js_sys::Object::new();
    js_sys::Reflect::set(&kinds, &"image/png".into(), &blob)?;
    let item = js_sys::Reflect::get(&window, &"ClipboardItem".into())?
        .dyn_into::<js_sys::Function>()
        .and_then(|class| js_sys::Reflect::construct(&class, &js_sys::Array::of1(&kinds)))?;
    let clipboard = js_sys::Reflect::get(&window.navigator(), &"clipboard".into())?;
    let written = js_sys::Reflect::get(&clipboard, &"write".into())?
        .dyn_into::<js_sys::Function>()?
        .call1(&clipboard, &js_sys::Array::of1(&item))?;
    wasm_bindgen_futures::JsFuture::from(written.dyn_into::<js_sys::Promise>()?).await?;
    Ok(())
}
