//! Picture decoding in the browser, off the main thread (#818).
//!
//! On the web every GPUI "background" task runs on the page's one thread
//! (`matty_app::run_web`), so decoding a 4000 by 2500 JPEG in WebAssembly
//! froze scrolling for as long as it took. Here a small Web Worker hands the
//! bytes to the browser's own decoder (`createImageBitmap`), scales the
//! picture down and sends back its pixels. The main thread only copies them
//! into memory. A GIF's frames come one by one, from the browser's
//! `ImageDecoder`.
//!
//! The worker is made from a script in this file, so the page needs no extra
//! file, and it runs on plain `ArrayBuffer`s, not the app's shared memory.

use std::cell::RefCell;
use std::collections::HashMap;

use gpui_kit::ImageFormat;
use wasm_bindgen::{JsCast as _, JsValue, closure::Closure};

/// The worker: decode, scale to fit `max` on the longest side (EXIF
/// orientation applied, as everywhere in the browser), then the pixels as
/// GPUI's BGRA.
const SCRIPT: &str = r#"
// GPUI draws BGRA.
const bgra = (context, width, height) => {
  const pixels = context.getImageData(0, 0, width, height).data;
  for (let i = 0; i < pixels.length; i += 4) {
    const red = pixels[i];
    pixels[i] = pixels[i + 2];
    pixels[i + 2] = red;
  }
  return pixels.buffer;
};
const fitted = ({ width, height }, max) => {
  const scale = Math.min(1, max / Math.max(width, height));
  return [width, height].map((side) => Math.max(1, Math.round(side * scale)));
};
const gif = async ({ id, bytes, type, max }) => {
  const decoder = new ImageDecoder({ data: bytes, type, preferAnimation: true });
  let sent = 0;
  try {
    await decoder.tracks.ready;
    await decoder.completed;
    const { frameCount } = decoder.tracks.selectedTrack;
    let context;
    for (let frameIndex = 0; frameIndex < frameCount; frameIndex++) {
      const { image } = await decoder.decode({ frameIndex });
      const size = { width: image.displayWidth, height: image.displayHeight };
      const [width, height] = fitted(size, max);
      if (!context) {
        context = new OffscreenCanvas(width, height).getContext("2d", { willReadFrequently: true });
        context.imageSmoothingQuality = "high";
      }
      context.clearRect(0, 0, width, height);
      context.drawImage(image, 0, 0, width, height);
      const delay = (image.duration ?? 0) / 1000;
      image.close();
      const pixels = bgra(context, width, height);
      postMessage({ id, width, height, delay, pixels, more: true }, [pixels]);
      sent++;
    }
  } catch (error) {
    // The frames before the damage still play.
    if (!sent) throw error;
  } finally {
    decoder.close();
  }
  postMessage({ id });
};
onmessage = async ({ data }) => {
  const { id, bytes, type, max } = data;
  try {
    if (type === "image/gif") return await gif(data);
    let bitmap = await createImageBitmap(new Blob([bytes], { type }));
    const [width, height] = fitted(bitmap, max);
    if (width < bitmap.width || height < bitmap.height) {
      const scaled = await createImageBitmap(bitmap, {
        resizeWidth: width, resizeHeight: height, resizeQuality: "high",
      });
      bitmap.close();
      bitmap = scaled;
    }
    const canvas = new OffscreenCanvas(width, height);
    const context = canvas.getContext("2d", { willReadFrequently: true });
    context.drawImage(bitmap, 0, 0);
    bitmap.close();
    const pixels = bgra(context, width, height);
    postMessage({ id, width, height, pixels }, [pixels]);
  } catch (error) {
    postMessage({ id, error: String(error) });
  }
};
"#;

/// A decoded picture, or one frame of a GIF: its size and BGRA pixels.
pub struct Decoded {
    pub width: u32,
    pub height: u32,
    /// How long a GIF shows this frame, in milliseconds.
    pub delay: u32,
    pub bgra: Vec<u8>,
}

type Reply = async_channel::Sender<Result<Decoded, String>>;

struct Decoder {
    worker: web_sys::Worker,
    /// The browser refused to run the worker.
    broken: bool,
    waiting: HashMap<u32, Reply>,
    next: u32,
    _on_message: Closure<dyn FnMut(web_sys::MessageEvent)>,
    _on_error: Closure<dyn FnMut(web_sys::Event)>,
}

thread_local! {
    /// `None` inside once making the worker failed: decode in WebAssembly.
    static DECODER: RefCell<Option<Option<Decoder>>> = const { RefCell::new(None) };
}

/// Whether the browser decodes `format`. Chrome, Firefox and Safari all do
/// these, but a GIF's frames only where there is an `ImageDecoder`; the
/// worker answers with an error elsewhere.
pub fn handles(format: ImageFormat) -> bool {
    matches!(
        format,
        ImageFormat::Png
            | ImageFormat::Jpeg
            | ImageFormat::Webp
            | ImageFormat::Bmp
            | ImageFormat::Ico
            | ImageFormat::Gif
    )
}

/// Decodes `bytes` in the worker, scaled to fit `max_side`: one answer, or
/// one for each frame of a GIF until the channel closes. `None` when
/// there is no worker, and no answer when it turns out not to run; the
/// caller decodes in WebAssembly then.
pub fn decode(
    bytes: &[u8],
    format: ImageFormat,
    max_side: u32,
) -> Option<async_channel::Receiver<Result<Decoded, String>>> {
    DECODER.with(|decoder| {
        let mut decoder = decoder.borrow_mut();
        let decoder = decoder.get_or_insert_with(start).as_mut()?;
        if decoder.broken {
            return None;
        }
        let id = decoder.next;
        decoder.next = decoder.next.wrapping_add(1);
        // The app's memory is shared, which postMessage cannot transfer:
        // copy the bytes into a buffer of their own and hand that over.
        let buffer = js_sys::Uint8Array::new_with_length(bytes.len() as u32);
        buffer.copy_from(bytes);
        let message = js_sys::Object::new();
        let set = |key: &str, value: &JsValue| {
            let _ = js_sys::Reflect::set(&message, &key.into(), value);
        };
        set("id", &id.into());
        set("bytes", &buffer.buffer());
        set("type", &format.mime_type().into());
        set("max", &max_side.into());
        let transfer = js_sys::Array::of1(&buffer.buffer());
        if let Err(error) = decoder
            .worker
            .post_message_with_transfer(&message, &transfer)
        {
            tracing::debug!(?error, "could not send a picture to the decoder");
            return None;
        }
        let (reply, answer) = async_channel::unbounded();
        decoder.waiting.insert(id, reply);
        Some(answer)
    })
}

fn start() -> Option<Decoder> {
    let script = js_sys::Array::of1(&SCRIPT.into());
    let options = web_sys::BlobPropertyBag::new();
    options.set_type("text/javascript");
    let blob = web_sys::Blob::new_with_str_sequence_and_options(&script, &options).ok()?;
    let url = web_sys::Url::create_object_url_with_blob(&blob).ok()?;
    let worker = web_sys::Worker::new(&url);
    let _ = web_sys::Url::revoke_object_url(&url);
    let worker = match worker {
        Ok(worker) => worker,
        Err(error) => {
            tracing::info!(
                ?error,
                "no picture decoder worker; decoding on the main thread"
            );
            return None;
        }
    };
    let on_message = Closure::<dyn FnMut(web_sys::MessageEvent)>::new(answered);
    worker.set_onmessage(Some(on_message.as_ref().unchecked_ref()));
    let on_error = Closure::<dyn FnMut(web_sys::Event)>::new(failed);
    worker.set_onerror(Some(on_error.as_ref().unchecked_ref()));
    Some(Decoder {
        worker,
        broken: false,
        waiting: HashMap::new(),
        next: 0,
        _on_message: on_message,
        _on_error: on_error,
    })
}

/// The worker cannot run, for example because the page's policy blocks it:
/// what waits for it, and all later pictures, decode on the main thread.
fn failed(_: web_sys::Event) {
    tracing::info!("the picture decoder worker failed; decoding on the main thread");
    DECODER.with(|decoder| {
        if let Some(decoder) = decoder.borrow_mut().as_mut().and_then(Option::as_mut) {
            decoder.broken = true;
            decoder.waiting.clear();
        }
    });
}

/// The worker answered one picture.
fn answered(event: web_sys::MessageEvent) {
    let data = event.data();
    let get = |key: &str| js_sys::Reflect::get(&data, &key.into()).unwrap_or(JsValue::UNDEFINED);
    let Some(id) = get("id").as_f64().map(|id| id as u32) else {
        return;
    };
    let more = get("more").is_truthy();
    let Some(reply) = DECODER.with(|decoder| {
        let mut decoder = decoder.borrow_mut();
        let waiting = &mut decoder.as_mut()?.as_mut()?.waiting;
        if more {
            waiting.get(&id).cloned()
        } else {
            waiting.remove(&id)
        }
    }) else {
        return;
    };
    let pixels = get("pixels");
    let result = match get("error").as_string() {
        Some(error) => Err(error),
        // A GIF's last frame was the one before.
        None if pixels.is_undefined() => return,
        None => Ok(Decoded {
            width: get("width").as_f64().unwrap_or(0.) as u32,
            height: get("height").as_f64().unwrap_or(0.) as u32,
            delay: get("delay").as_f64().unwrap_or(0.) as u32,
            bgra: js_sys::Uint8Array::new(&pixels).to_vec(),
        }),
    };
    let _ = reply.try_send(result);
}
