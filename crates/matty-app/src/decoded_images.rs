//! Decoded images, kept within a memory budget.
//!
//! GPUI decodes an `ImageSource::Image` at full size, keeps the pixels in
//! its asset cache and the GPU atlas for as long as the app runs, and never
//! lets either go. A channel of photos then holds gigabytes: a 1920 by 1080
//! preview is 8 MB of pixels twice over, for a tile drawn 360 points wide.
//!
//! The pictures messages show (file tiles, link previews, inline Markdown
//! images and the lightbox) and those in a composer's tray come through
//! [`source`], or [`file_source`] for a file on this computer, instead. They
//! decode each one off the main thread, scaled down to the size its [`Fit`] draws it at,
//! and keeps the pixels here, where they can be let go:
//!
//! - over [`BUDGET`], the least recently drawn pictures go until the cache
//!   is back under [`LOW_WATER`];
//! - a picture not drawn for [`IDLE`] goes too, so memory comes back after
//!   scrolling away from a gallery.
//!
//! A picture drawn larger than it was decoded for (the app zoomed in, a
//! window moved to a denser screen, the lightbox zoomed in) decodes again
//! at the larger size, and the picture already here stays up until the
//! sharper one lands.
//!
//! A long GIF takes a second or more to decode, so its first frame shows
//! until all of them are here.
//!
//! Only pictures off screen go. A pass first redraws every window, so each
//! picture on screen, in any pane, says it is still wanted; what did not
//! is dropped from the cache and the GPU atlas. A picture scrolled back to
//! decodes again from its bytes.
//!
//! The encoded bytes of what sync fetched (file images, outside images) do
//! not stay with the app either (#789): [`hold`] keeps them in a cache of
//! [`ENCODED_BUDGET`], least recently used first out, lets go of those not
//! used for [`ENCODED_IDLE`] once their pixels are gone too, and hands back
//! a handle without bytes for the models and views to carry. When a picture
//! must decode again after its bytes left, it asks for them once more, and
//! sync reads them from its media cache on disk.
//!
//! Faces and custom emoji ([`Fit::Icon`]) are small, on every screen, and
//! come back into view all the time. They decode at the size they are drawn
//! and stay past [`IDLE`], so none blinks as it scrolls back, until together
//! they pass [`ICON_BUDGET`].

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::io::Cursor;
use std::path::Path;
use std::sync::{Arc, Weak};
use std::time::Duration;

use gpui_kit::{
    App, EntityId, Image, ImageCacheError, ImageFormat, ImageSource, RenderImage, Window, WindowId,
};
use image::{AnimationDecoder as _, DynamicImage, Frame, ImageDecoder as _, RgbaImage};
use web_time::Instant;

/// Decoded pixels kept before a pass lets the oldest go. The GPU atlas
/// holds a second copy of what is drawn, so this is about half the cost.
pub const BUDGET: usize = 128 << 20;
/// Where a pass over budget stops.
pub const LOW_WATER: usize = 80 << 20;
/// A picture not drawn for this long goes at the next idle pass.
pub const IDLE: Duration = Duration::from_secs(60);
/// Decoded faces and emoji kept however long ago they were drawn: about 300
/// on a 2x screen, or 1,300 on a 1x one.
const ICON_BUDGET: usize = 12 << 20;
/// Encoded bytes [`hold`] keeps, so a picture scrolled back to decodes
/// without asking sync for its bytes again.
pub const ENCODED_BUDGET: usize = 48 << 20;
/// Encoded bytes not used for this long go at the next idle check, once
/// their picture is no longer decoded.
pub const ENCODED_IDLE: Duration = Duration::from_secs(180);
/// The largest file [`file_source`] reads, as GPUI's own limit.
const MAX_FILE_BYTES: u64 = 128 << 20;
/// How often idle passes run while pictures or their bytes are kept.
const IDLE_PASS: Duration = Duration::from_secs(30);
/// How long bytes asked for again may take. After that they are asked for
/// once more: a fetch that failed, as while offline, says nothing.
const REFETCH_WAIT: Duration = Duration::from_secs(30);
/// A GIF still decoding after this long shows its first frame meanwhile. Most
/// emoji and small GIFs are done sooner.
const STILL_AFTER: Duration = Duration::from_millis(50);
/// A damaged GIF ends once this many frames in a row fail: past a cut or a
/// broken block its decoder gives the same error for ever.
const MAX_FAILED_FRAMES: usize = 16;
/// How long a pass waits after redrawing for the windows to draw.
const SETTLE: Duration = Duration::from_millis(250);

/// The size a picture is drawn at, which bounds its longest side in
/// pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Fit {
    /// A composer tray's thumbnail: a square of 64 points at zoom 1 that
    /// the picture fills, so 128 points long for one twice as wide. A longer
    /// one decodes longer, as [`filling`] says.
    Chip,
    /// A face or a custom emoji: at most 48 points at zoom 1, for an emoji
    /// shown large on hover.
    Icon,
    /// A file tile or a small icon: at most 360 by 240 points at zoom 1.
    Tile,
    /// A link preview's or an attachment card's image: at most 480 by 350
    /// points at zoom 1.
    Card,
    /// An inline Markdown image, as wide as the message column.
    Inline,
    /// The lightbox: the whole window, at the window's own size in
    /// pixels (#794), and at least [`FULL_MIN_SIDE`]. Zoomed in, it is
    /// decoded larger, as [`draw_at`] says, up to [`ZOOMED_MAX_SIDE`] and
    /// [`MAX_PIXELS`], so a huge original cannot take hundreds of
    /// megabytes.
    Full,
}

/// The lightbox decodes at least this many pixels on its longest side,
/// so a small window grown afterwards still shows a sharp picture.
const FULL_MIN_SIDE: u32 = 1536;
/// The lightbox's size in pixels is rounded up to a multiple of this.
const FULL_STEP: u32 = 256;
/// A chip's, a tile's and a card's.
const SIDE_STEP: u32 = 128;
/// The longest side a picture zoomed in the lightbox is decoded at. The
/// browser's memory is tighter, so it stops where the lightbox does.
#[cfg(not(target_family = "wasm"))]
const ZOOMED_MAX_SIDE: u32 = 8192;
#[cfg(target_family = "wasm")]
const ZOOMED_MAX_SIDE: u32 = 4096;
/// The most pixels one picture is decoded to: a 24 megapixel photo whole,
/// 96 MB.
const MAX_PIXELS: u64 = 24_000_000;
/// The most pixels a picture may say it has and still be decoded, checked
/// before any are allocated: a few hundred bytes can claim 65,535 by 65,535,
/// which is 16 GB. As RGBA these are 512 MB, more than any photo a server
/// takes.
const MAX_SOURCE_PIXELS: u64 = 128_000_000;
/// The most bytes a picture may decode to before it is scaled down, checked
/// as well: a pixel is up to 16 bytes.
const MAX_SOURCE_BYTES: u64 = MAX_SOURCE_PIXELS * 4;
/// The most an animated picture's frames take together once scaled. More
/// than [`BUDGET`], which only lets go of what is off the screen: with
/// less, the text in a screen recording is too small to read.
const MAX_ANIMATION_BYTES: u64 = 256 << 20;
/// The same for a picture drawn larger than a card, as in the lightbox,
/// which shows one, to look at closely.
const MAX_FULL_ANIMATION_BYTES: u64 = 512 << 20;
/// An animated picture with many frames is decoded smaller, so that all of
/// them fit in [`MAX_ANIMATION_BYTES`], but not below this side: under it
/// some of the frames are left out instead, all along it.
const MIN_ANIMATION_SIDE: u32 = 320;
/// The most pixels drawn over all of an animated picture's frames before
/// scaling, which bounds the time it takes: a frame of 20 bytes redraws the
/// whole canvas. 1,000 frames of 1920 by 1080; a longer one stops there.
const MAX_ANIMATION_WORK_PIXELS: u64 = 1 << 31;
/// A picture of more pixels than this decodes alone: a few such pictures
/// in view at once would each take hundreds of megabytes while they decode.
const BIG_PIXELS: u64 = 16_000_000;

impl Fit {
    /// The longest side, in pixels: for a chip, a tile and a card at zoom 1 on a
    /// 2x screen, for the others at most.
    pub fn max_side(self) -> u32 {
        match self {
            Fit::Chip => 256,
            Fit::Icon => 96,
            Fit::Tile => 768,
            Fit::Card => 1024,
            Fit::Inline => 2048,
            Fit::Full => 4096,
        }
    }

    /// The longest side to decode at for drawing in `window`: the
    /// lightbox's is the window's longest side in pixels, so a 1440 by
    /// 900 window at 2x decodes at 3,072 rather than 4,096 (about half
    /// the memory). A chip's, a tile's and a card's follow the app's zoom and
    /// the screen's scale.
    fn side_in(self, window: &Window, cx: &App) -> u32 {
        // The spacing unit is 4 points at zoom 1.
        let theme = crate::ui::theme::UiTheme::read(cx);
        let zoom = f32::from(theme.spacing.unit) / 4.;
        let points = match self {
            Fit::Icon => {
                // An emoji grows with the text, up to 38 points in a message
                // of nothing but emoji.
                let points = (48. * zoom).max(38. * theme.text_scale);
                return icon_side(points * window.scale_factor());
            }
            Fit::Full => {
                let size = window.viewport_size();
                let points = f32::from(size.width).max(f32::from(size.height));
                return full_side(points * window.scale_factor());
            }
            Fit::Inline => return self.max_side(),
            Fit::Chip => 128.,
            Fit::Tile => 360.,
            Fit::Card => 480.,
        };
        self.scaled_side(points * zoom * window.scale_factor())
    }

    /// A chip's, tile's or card's side when it is drawn `pixels` long.
    fn scaled_side(self, pixels: f32) -> u32 {
        (pixels.ceil() as u32)
            .div_ceil(SIDE_STEP)
            .saturating_mul(SIDE_STEP)
            .clamp(Fit::Chip.max_side(), Fit::Inline.max_side())
    }
}

/// [`Fit::Icon`]'s side when it is drawn `pixels` long: in small steps, as
/// the server's own pictures are only 128 pixels.
fn icon_side(pixels: f32) -> u32 {
    (pixels.ceil() as u32).min(256).next_multiple_of(16).max(48)
}

/// `side`, or for a [`Fit::Chip`] more than twice as long as it is wide,
/// such as a screenshot of a whole page, what still fills the square with as
/// many pixels: only a part of its length shows. The same goes for a tile or
/// a card, which some lists draw as a square or a column of at most 140
/// points, up to the size that is sharp at 2x.
fn filling(fit: Fit, side: u32, bytes: &[u8]) -> u32 {
    let (wide, longest) = match fit {
        Fit::Chip => (side / 2, Fit::Inline.max_side()),
        Fit::Tile | Fit::Card => (side * 2 / 5, fit.max_side().max(side)),
        Fit::Icon | Fit::Inline | Fit::Full => return side,
    };
    let size = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()
        .and_then(|picture| picture.into_dimensions().ok());
    let Some((width, height)) = size else {
        return side;
    };
    let short = u64::from(width.min(height)).max(1);
    let long = u64::from(wide) * u64::from(width.max(height)) / short;
    long.clamp(side.into(), longest.into()) as u32
}

/// [`Fit::Full`]'s side for a window `pixels` long on its longest side.
fn full_side(pixels: f32) -> u32 {
    // Saturates: a NaN or negative size is 0, a huge one the cap.
    let pixels = pixels.ceil() as u32;
    pixels
        .div_ceil(FULL_STEP)
        .saturating_mul(FULL_STEP)
        .clamp(FULL_MIN_SIDE, Fit::Full.max_side())
}

/// `image` for drawing at `fit`: decoded off the main thread, scaled down,
/// and let go when off screen. The same image and fit always give the same
/// source, so an animated picture keeps its frame clock across frames.
pub fn source(image: &Arc<Image>, fit: Fit) -> ImageSource {
    let key = (image.id, fit);
    STORE.with(|store| {
        let mut store = store.borrow_mut();
        let entry = store.entry(key, || Origin::Image(Arc::downgrade(image)));
        if matches!(&entry.origin, Origin::Image(image) if image.strong_count() == 0) {
            entry.origin = Origin::Image(Arc::downgrade(image));
            if matches!(entry.state, State::Failed) {
                entry.state = State::Idle;
            }
        }
        entry.loader.clone()
    })
}

/// [`source`] for a picture in a file on this computer: read when it
/// decodes, so only its scaled pixels are kept. Not for SVGs.
pub fn file_source(path: &Path, fit: Fit) -> ImageSource {
    let mut id = DefaultHasher::new();
    path.hash(&mut id);
    let key = (id.finish(), fit);
    STORE.with(|store| {
        store
            .borrow_mut()
            .entry(key, || Origin::File(path.into()))
            .loader
            .clone()
    })
}

/// Reads the picture in the file at `path` again when it is next drawn: it
/// may have changed since it was last attached, or been unfinished then.
/// What was read before stays up until the new one is decoded.
pub fn file_attached(path: &Path) {
    STORE.with(|store| {
        let mut store = store.borrow_mut();
        let attached =
            |entry: &&mut Entry| matches!(&entry.origin, Origin::File(file) if **file == *path);
        for entry in store.entries.values_mut().filter(attached) {
            entry.side = 0;
            entry.whole = false;
            if matches!(entry.state, State::Failed) {
                entry.state = State::Idle;
            }
        }
    });
}

/// How a picture's decode went, for a caller that says when it failed
/// instead of drawing a blank box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decoded {
    /// Decoded, on its way, or not tried yet.
    Fine,
    /// It would not decode, and its [`fallback`] was asked for.
    FallingBack,
    /// It would not decode, and there is nothing else to try.
    Failed,
}

/// How `image`'s decode at `fit` went.
pub fn decoded(image: &Arc<Image>, fit: Fit) -> Decoded {
    STORE.with(|store| {
        let store = store.borrow();
        let failed = store
            .entries
            .get(&(image.id, fit))
            .is_some_and(|entry| matches!(entry.state, State::Failed));
        if !failed {
            Decoded::Fine
        } else if store.fell_back.contains(&image.id) {
            Decoded::FallingBack
        } else {
            Decoded::Failed
        }
    })
}

/// What to ask for when `image` will not decode, such as the original file
/// for a server preview Matty cannot read; asked at most once.
pub fn fallback(image: &Arc<Image>, fallback: Refetch) {
    STORE.with(|store| store.borrow_mut().fallback.insert(image.id, fallback));
}

/// Asks for a held picture's bytes again; they come back through [`hold`].
pub type Refetch = std::rc::Rc<dyn Fn()>;

/// Keeps `image`'s encoded bytes here, within [`ENCODED_BUDGET`], and
/// returns a handle without them: the same id and format, for [`source`]
/// and anything that compares images. When the bytes have left and the
/// picture must decode again, `refetch` asks for them; passing them to
/// `hold` again brings them back. SVGs keep their bytes: GPUI draws them.
pub fn hold(image: Arc<Image>, refetch: Refetch) -> Arc<Image> {
    if image.format == ImageFormat::Svg || image.bytes.is_empty() {
        return image;
    }
    let (handle, woken) = STORE.with(|store| {
        let mut store = store.borrow_mut();
        // One handle for each picture, so its count says whether anyone
        // may still draw it.
        let handle = store
            .refetch
            .get(&image.id)
            .and_then(|(handle, _)| handle.upgrade())
            .unwrap_or_else(|| {
                Arc::new(Image {
                    format: image.format,
                    bytes: Vec::new(),
                    id: image.id,
                })
            });
        // A fallback that brought the very same bytes leaves nothing more
        // to try: the picture has failed for good.
        store.fell_back.remove(&image.id);
        store
            .refetch
            .insert(image.id, (Arc::downgrade(&handle), refetch));
        (handle, store.hold(image))
    });
    if let Some(woken) = woken {
        let _ = woken.try_send(());
    }
    handle
}

/// The encoded bytes behind `image`: its own, or held ones for a handle.
pub fn bytes(image: &Arc<Image>) -> Option<Arc<Image>> {
    if !image.bytes.is_empty() {
        return Some(image.clone());
    }
    STORE.with(|store| store.borrow_mut().held_bytes(image.id))
}

/// How many bytes of decoded pixels are kept now.
pub fn kept_bytes() -> usize {
    STORE.with(|store| store.borrow().kept)
}

type Key = (u64, Fit);

thread_local! {
    static STORE: RefCell<Store> = RefCell::new(Store::default());
}

#[derive(Default)]
struct Store {
    entries: HashMap<Key, Entry>,
    /// Encoded bytes by image id, with when each was last used.
    held: HashMap<u64, (Arc<Image>, Instant)>,
    /// Their size in bytes.
    held_size: usize,
    /// Each held picture's handle, and how to ask for its bytes again.
    refetch: HashMap<u64, (Weak<Image>, Refetch)>,
    /// What to ask for instead when a picture will not decode.
    fallback: HashMap<u64, Refetch>,
    /// The picture each one is a better version of.
    replaced: HashMap<u64, u64>,
    /// Pictures that would not decode and whose fallback was asked for.
    fell_back: HashSet<u64>,
    /// Pictures whose bytes were asked for again: their arrival wakes the
    /// task that decodes them.
    awaited: HashMap<u64, async_channel::Sender<()>>,
    /// Bytes of decoded pixels in `Ready` entries.
    kept: usize,
    /// A pass is on its way.
    passing: bool,
    /// Idle passes are scheduled.
    idling: bool,
    /// The system is short of memory: the next pass lets go of every
    /// picture off screen, whatever the budget.
    pressed: bool,
    /// Start of each window's latest frame, before it lays out images.
    drawn: HashMap<WindowId, Instant>,
}

/// A new frame can move a picture off screen, so resume checking (#795).
pub fn frame_drawn(window: &Window, cx: &mut App) {
    STORE.with(|store| {
        store
            .borrow_mut()
            .drawn
            .insert(window.window_handle().window_id(), Instant::now());
    });
    start_idling(cx);
}

pub fn window_closed(window: WindowId, cx: &mut App) {
    STORE.with(|store| store.borrow_mut().drawn.remove(&window));
    start_idling(cx);
}

impl Store {
    /// `key`'s entry, made from `origin` when it is new.
    fn entry(&mut self, key: Key, origin: impl FnOnce() -> Origin) -> &mut Entry {
        self.entries.entry(key).or_insert_with(|| Entry {
            loader: ImageSource::Custom(Arc::new(move |window, cx| load(key, window, cx))),
            origin: origin(),
            state: State::Idle,
            side: 0,
            whole: false,
            drawn_side: 0,
            sharpening: false,
            window: None,
            touched: Instant::now(),
            waiting: HashSet::new(),
            views: HashSet::new(),
        })
    }

    /// Keeps `image`'s bytes, letting the least recently used go past
    /// [`ENCODED_BUDGET`]. Returns who waits for them.
    fn hold(&mut self, image: Arc<Image>) -> Option<async_channel::Sender<()>> {
        let id = image.id;
        let size = image.bytes.len();
        if let Some((old, _)) = self.held.insert(id, (image, Instant::now())) {
            self.held_size -= old.bytes.len();
        }
        self.held_size += size;
        if self.held_size > ENCODED_BUDGET {
            let mut by_age: Vec<(Instant, u64)> = self
                .held
                .iter()
                .map(|(id, (_, used))| (*used, *id))
                .collect();
            by_age.sort_unstable();
            for (_, old) in by_age {
                if self.held_size <= ENCODED_BUDGET || old == id {
                    break;
                }
                if let Some((image, _)) = self.held.remove(&old) {
                    self.held_size -= image.bytes.len();
                }
            }
        }
        // Handles nobody holds any more need no way back.
        if self.refetch.len() > 4 * self.held.len().max(256) {
            self.refetch
                .retain(|_, (handle, _)| handle.strong_count() > 0);
            let live: HashSet<u64> = self.entries.keys().map(|(id, _)| *id).collect();
            let (held, refetch) = (&self.held, &self.refetch);
            let wanted =
                |id: &u64| held.contains_key(id) || live.contains(id) || refetch.contains_key(id);
            self.fallback.retain(|id, _| wanted(id));
            self.replaced.retain(|id, _| wanted(id));
            self.fell_back.retain(wanted);
        }
        self.awaited.remove(&id)
    }

    /// Lets go of encoded bytes not used for [`ENCODED_IDLE`] before `now`.
    /// Those of a picture still decoded stay: Copy image wants them.
    /// Returns whether others are left that will go later.
    fn drop_idle_bytes(&mut self, now: Instant) -> bool {
        let decoded: HashSet<u64> = self
            .entries
            .iter()
            .filter(|(_, entry)| matches!(entry.state, State::Ready(..)))
            .map(|((id, _), _)| *id)
            .collect();
        let mut waiting = false;
        let size = &mut self.held_size;
        self.held.retain(|id, (image, used)| {
            if decoded.contains(id) {
                return true;
            }
            let keep = now.saturating_duration_since(*used) < ENCODED_IDLE;
            if keep {
                waiting = true;
            } else {
                *size -= image.bytes.len();
            }
            keep
        });
        waiting
    }

    /// What to show while `key` decodes: the same picture at another fit,
    /// or the version it replaces, the sharpest there is.
    fn stand_in(&mut self, key: Key) -> Option<Arc<RenderImage>> {
        let old = self.replaced.get(&key.0).copied();
        let entry = self
            .entries
            .iter_mut()
            .filter(|((id, _), entry)| {
                (*id == key.0 || Some(*id) == old) && matches!(entry.state, State::Ready(..))
            })
            .max_by_key(|(_, entry)| entry.side)?
            .1;
        entry.touched = Instant::now();
        match &entry.state {
            State::Ready(image, _) => Some(image.clone()),
            _ => None,
        }
    }

    /// Marks the picture on screen as sharpening and finds its bytes.
    fn sharper(&mut self, key: Key) -> Option<Bytes> {
        let bytes = self.bytes_for(key)?;
        self.entries.get_mut(&key)?.sharpening = true;
        Some(bytes)
    }

    /// The picture's bytes, or how to ask for them. `None` when they are
    /// gone for good or already asked for.
    fn bytes_for(&mut self, key: Key) -> Option<Bytes> {
        let entry = self.entries.get(&key)?;
        let own = match entry.origin.encoded() {
            Some(Encoded::Image(image)) if image.bytes.is_empty() => None,
            own => own,
        };
        if let Some(encoded) = own.or_else(|| self.held_bytes(key.0).map(Encoded::Image)) {
            return Some(Bytes::Decode(encoded));
        }
        if self.awaited.contains_key(&key.0) {
            return None;
        }
        let (_, refetch) = self.refetch.get(&key.0).cloned()?;
        let (woken, wake) = async_channel::bounded(1);
        self.awaited.insert(key.0, woken);
        Some(Bytes::Fetch(refetch, wake))
    }

    /// Bytes of decoded faces and emoji kept.
    fn icon_bytes(&self) -> usize {
        self.entries
            .iter()
            .filter(|((_, fit), _)| *fit == Fit::Icon)
            .map(|(_, entry)| match entry.state {
                State::Ready(_, bytes) => bytes,
                _ => 0,
            })
            .sum()
    }

    /// Whether a pass lets go of faces and emoji at all.
    fn icons_go(&self) -> bool {
        self.pressed || self.icon_bytes() > ICON_BUDGET
    }

    fn held_bytes(&mut self, id: u64) -> Option<Arc<Image>> {
        let (image, used) = self.held.get_mut(&id)?;
        *used = Instant::now();
        Some(image.clone())
    }
}

/// Where a picture's encoded bytes come from.
enum Origin {
    /// An image, held by whoever showed the picture.
    Image(Weak<Image>),
    /// A file, read each time the picture decodes.
    File(Arc<Path>),
}

/// A picture on its way to be decoded.
enum Encoded {
    Image(Arc<Image>),
    File(Arc<Path>),
}

impl Origin {
    /// `None` once nobody holds the image.
    fn encoded(&self) -> Option<Encoded> {
        match self {
            Origin::Image(image) => image.upgrade().map(Encoded::Image),
            Origin::File(path) => Some(Encoded::File(path.clone())),
        }
    }

    /// Whether pixels let go now can come back. Not those of a file that was
    /// moved or deleted after it was attached, as temporary ones are.
    fn can_decode_again(&self) -> bool {
        match self {
            Origin::Image(_) => true,
            Origin::File(path) => path.exists(),
        }
    }
}

struct Entry {
    /// The source views draw; it asks [`load`] each layout.
    loader: ImageSource,
    origin: Origin,
    state: State,
    /// The longest side the picture was last decoded for.
    side: u32,
    /// Nothing sharper can come from the bytes: they were decoded at their
    /// own size, or as large as a picture may be.
    whole: bool,
    /// The longest side the lightbox draws the picture at, in pixels, as
    /// [`draw_at`] last said.
    drawn_side: u32,
    /// A sharper decode is on its way while the picture stays up.
    sharpening: bool,
    /// Where and when a window last laid the picture out.
    window: Option<WindowId>,
    touched: Instant,
    /// The views to redraw when the decode lands.
    waiting: HashSet<EntityId>,
    /// The views that have laid this picture out, so eviction passes notify
    /// only them instead of refreshing every window.
    views: HashSet<EntityId>,
}

enum State {
    /// Not decoded: never drawn yet, or let go.
    Idle,
    /// Its bytes were let go and are asked for again.
    Fetching,
    /// On its way, with a GIF's first frame to show once there is one.
    Decoding(Option<Arc<RenderImage>>),
    Ready(Arc<RenderImage>, usize),
    Failed,
}

/// What an image element asks each time it lays the picture out.
fn load(
    key: Key,
    window: &mut Window,
    cx: &mut App,
) -> Option<Result<Arc<RenderImage>, ImageCacheError>> {
    let view = window.current_view();
    let fit_side = key.1.side_in(window, cx);
    let start = STORE.with(|store| {
        let mut store = store.borrow_mut();
        let entry = store.entries.get_mut(&key)?;
        entry.window = Some(window.window_handle().window_id());
        entry.touched = Instant::now();
        entry.views.insert(view);
        let outgrown = (1..fit_side).contains(&entry.side);
        let side = entry.wanted_side(match key.1 {
            // Zooming in goes in small steps: one decode, sharp at 2x.
            fit @ (Fit::Tile | Fit::Card) if outgrown => fit_side.max(fit.max_side()),
            _ => fit_side,
        });
        match &entry.state {
            State::Ready(image, _) => {
                let shown = image.clone();
                if side <= entry.side || entry.whole || entry.sharpening {
                    return Some(Ok(Ok(shown)));
                }
                let Some(sharper) = store.sharper(key) else {
                    return Some(Ok(Ok(shown)));
                };
                return Some(Err((sharper, side, Some(shown))));
            }
            State::Failed => {
                return Some(Ok(Err(ImageCacheError::Asset(
                    "the image could not be decoded".into(), // i18n-ignore: a log message
                ))));
            }
            State::Decoding(still) => {
                entry.waiting.insert(view);
                // What stands in may be playing already.
                let still = still.clone();
                let shown = store.stand_in(key).or(still);
                return shown.map(|image| Ok(Ok(image)));
            }
            State::Fetching => {
                entry.waiting.insert(view);
                return store.stand_in(key).map(|image| Ok(Ok(image)));
            }
            State::Idle => {}
        }
        if entry.origin.encoded().is_none() {
            entry.state = State::Failed;
            return None;
        }
        entry.waiting.insert(view);
        let bytes = store.bytes_for(key);
        store.entries.get_mut(&key)?.state = match &bytes {
            Some(Bytes::Decode(_)) => State::Decoding(None),
            Some(Bytes::Fetch(..)) => State::Fetching,
            // Already asked for, to draw the picture at another size.
            None if store.awaited.contains_key(&key.0) => State::Fetching,
            None => State::Failed,
        };
        Some(Err((bytes?, side, None)))
    });
    match start? {
        Ok(result) => Some(result),
        // `shown` stays up while it decodes again at a larger side.
        Err((bytes, side, shown)) => {
            match bytes {
                Bytes::Decode(encoded) => decode_in_background(key, encoded, side, cx),
                Bytes::Fetch(refetch, wake) => fetch(key.0, refetch, wake, cx),
            }
            shown
                .or_else(|| STORE.with(|store| store.borrow_mut().stand_in(key)))
                .map(Ok)
        }
    }
}

/// Asks for a picture's bytes again and decodes once they are here.
fn fetch(id: u64, refetch: Refetch, wake: async_channel::Receiver<()>, cx: &mut App) {
    refetch();
    let answered = wake.clone();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(REFETCH_WAIT).await;
        if !answered.is_closed() {
            STORE.with(|store| store.borrow_mut().awaited.remove(&id));
            cx.update(|cx| fetched(id, cx));
        }
    })
    .detach();
    cx.spawn(async move |cx| {
        if wake.recv().await.is_ok() {
            cx.update(|cx| fetched(id, cx));
        }
    })
    .detach();
}

/// Where a decode gets a picture's bytes.
enum Bytes {
    Decode(Encoded),
    Fetch(Refetch, async_channel::Receiver<()>),
}

impl Entry {
    /// The longest side the picture should be decoded at, where its fit
    /// asks for `fit_side`.
    fn wanted_side(&self, fit_side: u32) -> u32 {
        if self.drawn_side <= fit_side {
            return fit_side;
        }
        // Zooming in passes through many sizes: at least doubling keeps it
        // to a decode or two.
        let next = if self.drawn_side > self.side {
            self.drawn_side.max(self.side.saturating_mul(2))
        } else {
            self.side
        };
        next.clamp(fit_side, ZOOMED_MAX_SIDE.max(fit_side))
    }
}

/// Says the lightbox draws the picture behind `source` `pixels` long on
/// its longest side, so it decodes sharp enough for that.
pub fn draw_at(source: &ImageSource, pixels: f32) {
    let ImageSource::Custom(loader) = source else {
        return;
    };
    STORE.with(|store| {
        let mut store = store.borrow_mut();
        let entry = store.entries.values_mut().find(
            |entry| matches!(&entry.loader, ImageSource::Custom(own) if Arc::ptr_eq(own, loader)),
        );
        if let Some(entry) = entry {
            // Saturates: a NaN or negative size is 0.
            entry.drawn_side = pixels.ceil() as u32;
        }
    });
}

/// Says `new` is `old` in a better version, such as a file's original for
/// its preview: `old` stays up until `new` is decoded.
pub fn replaces(new: &Arc<Image>, old: &Arc<Image>) {
    if new.id != old.id {
        STORE.with(|store| store.borrow_mut().replaced.insert(new.id, old.id));
    }
}

/// Bytes asked for again arrived, or did not in time: every fit of that
/// picture waiting for them may decode or ask again now, so the views that
/// drew it draw again.
fn fetched(id: u64, cx: &mut App) {
    let waiting: Vec<EntityId> = STORE.with(|store| {
        let mut store = store.borrow_mut();
        store
            .entries
            .iter_mut()
            .filter(|((key_id, _), _)| *key_id == id)
            .flat_map(|(_, entry)| {
                if matches!(entry.state, State::Fetching) {
                    entry.state = State::Idle;
                    entry.waiting.drain().collect::<Vec<_>>()
                } else if std::mem::take(&mut entry.sharpening) {
                    entry.views.iter().copied().collect()
                } else {
                    Vec::new()
                }
            })
            .collect()
    });
    for view in waiting {
        cx.notify(view);
    }
}

fn decode_in_background(key: Key, encoded: Encoded, side: u32, cx: &mut App) {
    // In the browser "background" is the page's only thread: the browser's
    // own decoder, on a worker, keeps scrolling smooth.
    #[cfg(target_family = "wasm")]
    if let Encoded::Image(image) = &encoded
        && image.format == ImageFormat::Gif
    {
        let image = image.clone();
        cx.spawn(async move |cx| {
            let decoded = decode_gif(key, &image, side, cx).await;
            cx.update(|cx| landed(key, decoded, side, cx));
        })
        .detach();
        return;
    }
    #[cfg(target_family = "wasm")]
    if let Encoded::Image(image) = &encoded
        && crate::browser_decode::handles(image.format)
        // The browser hands back one frame of an emoji that plays.
        && !(key.1 == Fit::Icon && plays(image))
        && let Some(answer) = crate::browser_decode::decode(
            &image.bytes,
            image.format,
            filling(key.1, side, &image.bytes),
        )
    {
        let image = image.clone();
        cx.spawn(async move |cx| {
            let decoded = match answer.recv().await {
                // The worker never started: decode here.
                Err(_) => decode(&image, filling(key.1, side, &image.bytes), None),
                Ok(Ok(picture)) => {
                    browser_frame(picture).map(|frame| RenderImage::new(vec![frame]))
                }
                Ok(Err(error)) => Err(error),
            };
            cx.update(|cx| landed(key, decoded, side, cx));
        })
        .detach();
        return;
    }
    let (still, first_frame) = async_channel::bounded(1);
    let renderer = cx.svg_renderer();
    let decoding = cx.background_executor().spawn(async move {
        // Reading its size is reading what a stranger sent, too.
        let big = contained(|| Ok(is_big(&encoded))).unwrap_or(false);
        let _turn = match big {
            true => Some(big_turn().await),
            false => None,
        };
        contained(move || match encoded {
            Encoded::Image(image) if image.format == ImageFormat::Svg => {
                decode_svg(&image, |image| image.to_image_data(renderer).map_err(err))
            }
            // Only a face or an emoji plays; elsewhere it is a still.
            Encoded::Image(image) if key.1 == Fit::Icon && plays(&image) => {
                decode_playing_webp(&image.bytes, side)
            }
            Encoded::Image(image) => {
                decode(&image, filling(key.1, side, &image.bytes), Some(still))
            }
            Encoded::File(path) => decode_file(&path, key.1, side, Some(still)),
        })
    });
    cx.spawn(async move |cx| {
        if let Ok(still) = first_frame.recv().await {
            cx.update(|cx| still_landed(key, still, cx));
        }
        let decoded = decoding.await;
        cx.update(|cx| landed(key, decoded, side, cx));
    })
    .detach();
}

/// A picture the browser decoded, as GPUI wants it.
#[cfg(target_family = "wasm")]
fn browser_frame(picture: crate::browser_decode::Decoded) -> Result<Frame, String> {
    let delay = image::Delay::from_numer_denom_ms(picture.delay, 1);
    RgbaImage::from_raw(picture.width, picture.height, picture.bgra)
        .map(|buffer| Frame::from_parts(buffer, 0, 0, delay))
        .ok_or_else(|| "the decoder sent back too few pixels".to_string()) // i18n-ignore: a log message
}

/// Decodes a GIF without holding up the page: on the browser's worker, or
/// here one frame at a time where the browser has no decoder for it (Safari).
/// Its first frame shows as soon as it is there.
#[cfg(target_family = "wasm")]
async fn decode_gif(
    key: Key,
    image: &Image,
    side: u32,
    cx: &mut gpui_kit::AsyncApp,
) -> Result<RenderImage, String> {
    let max_side = filling(key.1, side, &image.bytes).min(Fit::Full.max_side());
    let plan = gif_shape(&image.bytes).map(|shape| shape.plan(max_side));
    let mut frames: Vec<Frame> = Vec::new();
    let mut keep = |frame: Frame, cx: &mut gpui_kit::AsyncApp| {
        if frames.is_empty() {
            let still = RenderImage::new(vec![frame.clone()]);
            cx.update(|cx| still_landed(key, still, cx));
        }
        frames.push(frame);
    };
    let mut here = true;
    let side = plan.map_or(max_side, |plan| plan.side);
    if let Some(answers) = crate::browser_decode::decode(&image.bytes, image.format, side) {
        let (most, every) = plan.map_or((1, 1), |plan| (plan.read, plan.every));
        let mut read = 0;
        while read < most
            && let Ok(Ok(mut picture)) = answers.recv().await
        {
            here = false;
            read += 1;
            for _ in 1..every.min(most - read + 1) {
                let Ok(Ok(skipped)) = answers.recv().await else {
                    break;
                };
                picture.delay = picture.delay.saturating_add(skipped.delay);
                read += 1;
            }
            keep(browser_frame(picture)?, cx);
        }
    }
    if here {
        for frame in gif_frames(&image.bytes, max_side)? {
            let started = Instant::now();
            keep(frame?, cx);
            // As much time for the page as the frame took.
            cx.background_executor().timer(started.elapsed()).await;
        }
    }
    if frames.is_empty() {
        return Err("the GIF has no frames".into()); // i18n-ignore: a log message
    }
    Ok(RenderImage::new(frames))
}

/// A GIF's frames, each composited onto the whole canvas and scaled to fit
/// `max_side`, or less when it has so many that they would not all fit in
/// memory otherwise ([`Shape::plan`]). Damaged ones are left out, and many in
/// a row end it.
fn gif_frames(
    bytes: &[u8],
    max_side: u32,
) -> Result<impl Iterator<Item = Result<Frame, String>>, String> {
    let mut decoder = image::codecs::gif::GifDecoder::new(Cursor::new(bytes)).map_err(err)?;
    let (width, height) = decoder.dimensions();
    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err(TOO_LARGE.into());
    }
    // The canvas, a frame and the two drawn together. Without this a frame
    // may be larger than the canvas, up to 16 GB.
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(3 * 4 * MAX_PIXELS);
    decoder.set_limits(limits).map_err(err)?;
    let frames = gif_shape(bytes).map_or(usize::MAX, |shape| shape.frames);
    let shape = Shape {
        width,
        height,
        frames,
        within: true,
    };
    let plan = shape.plan(max_side);
    let mut failed = 0;
    let whole = decoder
        .into_frames()
        .take(plan.read)
        .map_while(move |frame| {
            failed = if frame.is_ok() { 0 } else { failed + 1 };
            (failed < MAX_FAILED_FRAMES).then_some(frame.ok())
        });
    Ok(thinned(whole.flatten(), plan.every).map(move |frame| {
        let delay = frame.delay();
        let buffer = bgra(shrunk(frame.into_buffer().into(), plan.side)?);
        Ok(Frame::from_parts(buffer, 0, 0, delay))
    }))
}

/// Every `every`th of `frames`, each shown for as long as those after it that
/// are left out too, so that the animation takes as long as it did.
fn thinned(mut frames: impl Iterator<Item = Frame>, every: usize) -> impl Iterator<Item = Frame> {
    std::iter::from_fn(move || {
        let first = frames.next()?;
        if every <= 1 {
            return Some(first);
        }
        let delay = |frame: &Frame| std::time::Duration::from(frame.delay());
        let shown = frames
            .by_ref()
            .take(every - 1)
            .fold(delay(&first), |sum, frame| {
                sum.saturating_add(delay(&frame))
            });
        let shown = image::Delay::from_saturating_duration(shown);
        Some(Frame::from_parts(first.into_buffer(), 0, 0, shown))
    })
}

/// How to decode an animated picture so that it fits in memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Plan {
    /// The longest side of a frame.
    side: u32,
    /// How many frames to read.
    read: usize,
    /// One in how many of those to keep ([`thinned`]).
    every: usize,
}

/// What an animated picture's file says of it before any of it is decoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Shape {
    /// The canvas every frame is drawn on.
    width: u32,
    height: u32,
    /// How many frames it has: none for a picture that does not play.
    frames: usize,
    /// Whether every frame lies within the canvas.
    within: bool,
}

impl Shape {
    /// How to decode it for drawing within `max_side`. All of its frames, decoded smaller when they would pass
    /// [`MAX_ANIMATION_BYTES`] at `max_side`: a screen recording of 300
    /// frames plays whole at half its size rather than a third of its
    /// length at full size. Below [`MIN_ANIMATION_SIDE`] it gets no smaller,
    /// and keeps every second frame, or third, so that it still plays to its
    /// end. Only past [`MAX_ANIMATION_WORK_PIXELS`] does it stop early: a file
    /// of a few kilobytes can claim any number of frames.
    fn plan(self, max_side: u32) -> Plan {
        let (width, height) = (self.width.max(1), self.height.max(1));
        let long = width.max(height);
        let frames = self.frames.max(1) as u64;
        let kept = |side: u32| {
            let (width, height) = scaled_size(width, height, side);
            u64::from(width) * u64::from(height) * 4
        };
        let most = match max_side > Fit::Card.max_side() {
            true => MAX_FULL_ANIMATION_BYTES,
            false => MAX_ANIMATION_BYTES,
        };
        let side = max_side.clamp(1, long);
        let floor = MIN_ANIMATION_SIDE.min(side);
        // The side at which every frame fits.
        let pixels = frames as f64 * f64::from(width) * f64::from(height) * 4.;
        let fitting = (f64::from(long) * (most as f64 / pixels).sqrt()) as u32;
        let mut side = side.min(fitting).max(floor);
        while side > floor && frames.saturating_mul(kept(side)) > most {
            side -= 1;
        }
        let fit = most / kept(side);
        let drawn = MAX_ANIMATION_WORK_PIXELS / (u64::from(width) * u64::from(height));
        // No smaller side than was asked for when nothing is gained by it.
        let side = if side >= long { max_side } else { side };
        let read = drawn.clamp(1, frames);
        Plan {
            side,
            read: read as usize,
            every: read.div_ceil(fit.max(1)) as usize,
        }
    }

    /// The bytes all its frames take undecoded at their own size.
    fn whole_bytes(self) -> u64 {
        (u64::from(self.width) * u64::from(self.height) * 4)
            .saturating_mul(self.frames.max(1) as u64)
    }
}

/// A GIF's canvas and how many frames it has, from a walk over its blocks
/// that decodes none of them. One that is cut short has the frames before
/// the cut. `None` for what is no GIF.
fn gif_shape(bytes: &[u8]) -> Option<Shape> {
    let short = |at: usize| Some(u16::from_le_bytes([*bytes.get(at)?, *bytes.get(at + 1)?]));
    if !bytes.starts_with(b"GIF8") {
        return None;
    }
    let (width, height) = (short(6)?, short(8)?);
    let colors = |packed: u8| match packed & 0x80 {
        0 => 0,
        _ => 3usize << ((packed & 7) + 1),
    };
    let mut shape = Shape {
        width: width.into(),
        height: height.into(),
        frames: 0,
        within: true,
    };
    // The end of the data blocks that start at `at`.
    let blocks = |mut at: usize| loop {
        let length = usize::from(*bytes.get(at)?);
        at += 1 + length;
        if length == 0 {
            return Some(at);
        }
    };
    let mut at = 13 + colors(*bytes.get(10)?);
    let mut walk = || {
        loop {
            match *bytes.get(at)? {
                // An extension: its label, then its blocks.
                0x21 => at = blocks(at + 2)?,
                0x2C => {
                    let (left, top) = (short(at + 1)?, short(at + 3)?);
                    let (wide, high) = (short(at + 5)?, short(at + 7)?);
                    let packed = *bytes.get(at + 9)?;
                    shape.frames += 1;
                    shape.within &= u32::from(left) + u32::from(wide) <= shape.width
                        && u32::from(top) + u32::from(high) <= shape.height;
                    // Its colors, the code size, then its blocks.
                    at = blocks(at + 10 + colors(packed) + 1)?;
                }
                _ => return None::<()>,
            }
        }
    };
    walk();
    Some(shape)
}

/// A WebP's canvas and how many frames it has, from a walk over its chunks:
/// none for a picture that does not play. `None` for what is no WebP.
fn webp_shape(bytes: &[u8]) -> Option<Shape> {
    if !(bytes.starts_with(b"RIFF") && bytes.get(8..12)? == b"WEBP") {
        return None;
    }
    let mut shape = Shape {
        width: 0,
        height: 0,
        frames: 0,
        within: true,
    };
    let mut at = 12;
    while let Some(header) = bytes.get(at..at + 8) {
        let length = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
        let body = at + 8;
        match &header[..4] {
            b"VP8X" => {
                let size = bytes.get(body + 4..body + 10)?;
                let side = |bytes: &[u8]| 1 + u32::from_le_bytes([bytes[0], bytes[1], bytes[2], 0]);
                (shape.width, shape.height) = (side(&size[..3]), side(&size[3..]));
            }
            b"ANMF" => shape.frames += 1,
            _ => {}
        }
        // Chunks are padded to an even length.
        at = body.checked_add(length)?.checked_add(length & 1)?;
    }
    Some(shape)
}

/// Whether `image` is a WebP that plays.
fn plays(image: &Image) -> bool {
    image.format == ImageFormat::Webp
        && webp_shape(&image.bytes).is_some_and(|shape| shape.frames > 0)
}

/// The frames of a WebP that plays, for an emoji or a face, within what a
/// GIF's may take.
fn decode_playing_webp(bytes: &[u8], max_side: u32) -> Result<RenderImage, String> {
    let mut decoder = image::codecs::webp::WebPDecoder::new(Cursor::new(bytes)).map_err(err)?;
    let (width, height) = decoder.dimensions();
    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err(TOO_LARGE.into());
    }
    let frames = webp_shape(bytes).map_or(1, |shape| shape.frames);
    let shape = Shape {
        width,
        height,
        frames,
        within: true,
    };
    let plan = shape.plan(max_side);
    // Clear behind the first frame, as it is drawn over the message.
    let _ = decoder.set_background_color(image::Rgba([0, 0, 0, 0]));
    let mut frames = Vec::new();
    // A damaged frame ends it: the ones before it play.
    let whole = decoder.into_frames().take(plan.read).map_while(Result::ok);
    for frame in thinned(whole, plan.every) {
        let delay = frame.delay();
        let buffer = bgra(shrunk(frame.into_buffer().into(), plan.side)?);
        frames.push(Frame::from_parts(buffer, 0, 0, delay));
    }
    if frames.is_empty() {
        return Err("the WebP has no frames".into()); // i18n-ignore: a log message
    }
    Ok(RenderImage::new(frames))
}

/// The width and height an SVG's first tag gives it, in pixels, from a look
/// at that tag alone. `None` when it does not say, or says it in a way this
/// does not read (an entity, a font's size): the renderer finds out.
fn svg_size(bytes: &[u8]) -> Option<(f64, f64)> {
    let text = String::from_utf8_lossy(&bytes[..bytes.len().min(16 << 10)]);
    let mut rest = text.trim_start_matches('\u{feff}').trim_start();
    // What may come before it: a declaration, comments, a doctype.
    loop {
        rest = if let Some(after) = rest.strip_prefix("<?") {
            after.split_once("?>")?.1
        } else if let Some(after) = rest.strip_prefix("<!--") {
            after.split_once("-->")?.1
        } else if rest.starts_with("<!") {
            let (doctype, after) = rest.split_once('>')?;
            // One with definitions of its own may define the sizes.
            if doctype.contains('[') {
                return None;
            }
            after
        } else {
            break;
        }
        .trim_start();
    }
    let tag = rest.strip_prefix('<')?;
    let (name, mut rest) =
        tag.split_at(tag.find(|c: char| c.is_whitespace() || c == '>' || c == '/')?);
    if name != "svg" && !name.ends_with(":svg") {
        return None;
    }
    let (mut width, mut height, mut view) = (None, None, None);
    loop {
        rest = rest.trim_start();
        if rest.starts_with('>') || rest.starts_with("/>") {
            break;
        }
        let (key, after) = rest.split_once('=')?;
        let after = after.trim_start();
        let quote = after.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        let (value, after) = after[1..].split_once(quote)?;
        match key.trim() {
            "width" => width = Some(value),
            "height" => height = Some(value),
            "viewBox" => view = Some(value),
            _ => {}
        }
        rest = after;
    }
    // A length in pixels, or as a share of the view box.
    let length = |value: &str| {
        let value = value.trim();
        let digits = value.trim_end_matches(|c: char| c.is_ascii_alphabetic() || c == '%');
        let number: f64 = digits.trim().parse().ok()?;
        let pixels = match &value[digits.len()..] {
            "" | "px" => 1.,
            "pt" => 96. / 72.,
            "pc" => 16.,
            "mm" => 96. / 25.4,
            "cm" => 96. / 2.54,
            "in" => 96.,
            "%" => return Some(Err(number / 100.)),
            _ => return None,
        };
        Some(Ok(number * pixels))
    };
    let view = view.and_then(|view| {
        let mut numbers = view
            .split(|c: char| c.is_whitespace() || c == ',')
            .filter(|number| !number.is_empty())
            .map(|number| number.parse::<f64>().ok());
        let (_, _, width, height) = (
            numbers.next()??,
            numbers.next()??,
            numbers.next()??,
            numbers.next()??,
        );
        Some((width, height))
    });
    let side = |given: Option<&str>, viewed: Option<f64>| match given.map(length) {
        Some(given) => match given? {
            Ok(pixels) => Some(pixels),
            Err(share) => Some(viewed? * share),
        },
        None => viewed,
    };
    let size = (
        side(width, view.map(|view| view.0))?,
        side(height, view.map(|view| view.1))?,
    );
    (size.0.is_finite() && size.1.is_finite() && size.0 > 0. && size.1 > 0.).then_some(size)
}

/// How many pixels GPUI's renderer draws an SVG of this size with: twice
/// its size, for sharpness, and at most [`SVG_MAX_SIDE`] a side.
fn svg_pixels((width, height): (f64, f64)) -> f64 {
    let (width, height) = (width * SVG_SCALE, height * SVG_SCALE);
    let scale = (SVG_MAX_SIDE / width).min(SVG_MAX_SIDE / height).min(1.);
    width * scale * height * scale
}

/// GPUI's `SMOOTH_SVG_SCALE_FACTOR`.
const SVG_SCALE: f64 = 2.;
/// The longest side GPUI's renderer draws an SVG at.
const SVG_MAX_SIDE: f64 = 8192.;

/// Draws an SVG with `render`, GPUI's renderer, at its own size, as an
/// image element given the SVG itself would: but off the main thread's
/// cache, so its pixels count toward [`BUDGET`] and go when it is off
/// screen, and not at all when it would be drawn with more than
/// [`MAX_PIXELS`]. 150 bytes can ask for 256 MB.
fn decode_svg(
    image: &Image,
    render: impl FnOnce(&Image) -> Result<Arc<RenderImage>, String>,
) -> Result<RenderImage, String> {
    if svg_size(&image.bytes).is_some_and(|size| svg_pixels(size) > MAX_PIXELS as f64) {
        return Err(TOO_LARGE.into());
    }
    let drawn = Arc::into_inner(render(image)?).ok_or("the drawn SVG is held elsewhere")?; // i18n-ignore: a log message
    // What the look at its first tag could not tell.
    if bytes_of(&drawn) as u64 > MAX_PIXELS * 4 {
        return Err(TOO_LARGE.into());
    }
    Ok(drawn)
}

/// Whether GPUI may decode `image` itself, whole and for as long as the app
/// runs, as [`gpui_kit::ImageSource::Image`] does: only a picture whose
/// file says it is within what [`source`] would decode it to. For the one
/// place that draws a picture at its own size, the sign-in page's brand
/// image; everything else comes through [`source`].
pub fn decodes_whole(image: &Image) -> bool {
    let fits = |shape: Shape| {
        shape.within
            && u64::from(shape.width) * u64::from(shape.height) <= MAX_PIXELS
            && shape.whole_bytes() <= MAX_ANIMATION_BYTES
    };
    match image.format {
        ImageFormat::Svg => {
            svg_size(&image.bytes).is_none_or(|size| svg_pixels(size) <= MAX_PIXELS as f64)
        }
        ImageFormat::Gif => gif_shape(&image.bytes).is_some_and(fits),
        ImageFormat::Webp => {
            webp_shape(&image.bytes).is_some_and(|shape| {
                // One that does not play says its size in its first chunk.
                shape.frames == 0 || fits(shape)
            }) && header_pixels(&image.bytes).is_some_and(|pixels| pixels <= MAX_PIXELS)
        }
        _ => header_pixels(&image.bytes).is_some_and(|pixels| pixels <= MAX_PIXELS),
    }
}

/// How many pixels a picture's header says it has.
fn header_pixels(bytes: &[u8]) -> Option<u64> {
    let (width, height) = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?
        .into_dimensions()
        .ok()?;
    Some(u64::from(width) * u64::from(height))
}

/// Whether a picture is large enough to decode alone ([`BIG_PIXELS`]).
fn is_big(encoded: &Encoded) -> bool {
    let pixels = match encoded {
        Encoded::Image(image) if image.format == ImageFormat::Svg => None,
        Encoded::Image(image) => header_pixels(&image.bytes),
        // Opening a named pipe can block for ever, so look first.
        Encoded::File(path) => std::fs::metadata(path)
            .ok()
            .filter(std::fs::Metadata::is_file)
            .and_then(|_| image::image_dimensions(path).ok())
            .map(|(width, height)| u64::from(width) * u64::from(height)),
    };
    pixels.is_some_and(|pixels| pixels > BIG_PIXELS)
}

/// The one turn large pictures take to decode.
static BIG_TURN: std::sync::LazyLock<(async_channel::Sender<()>, async_channel::Receiver<()>)> =
    std::sync::LazyLock::new(|| {
        let turn = async_channel::bounded(1);
        let _ = turn.0.try_send(());
        turn
    });

/// A large picture's turn to decode, which the next one gets when this is
/// let go, however its decode ends.
struct Turn;

impl Drop for Turn {
    fn drop(&mut self) {
        let _ = BIG_TURN.0.try_send(());
    }
}

/// Waits, without holding up a thread, until no other large picture decodes.
async fn big_turn() -> Turn {
    let _ = BIG_TURN.1.recv().await;
    Turn
}

/// Takes a GIF's first frame while the others decode.
type Still = async_channel::Sender<RenderImage>;

/// A GIF's first frame is here: it shows until [`landed`] has them all, but
/// not over a picture that is already up.
fn still_landed(key: Key, still: RenderImage, cx: &mut App) {
    let waiting: Vec<_> = STORE.with(|store| {
        let mut store = store.borrow_mut();
        match store.entries.get_mut(&key) {
            Some(Entry {
                state: State::Decoding(shown @ None),
                waiting,
                ..
            }) => {
                *shown = Some(Arc::new(still));
                waiting.drain().collect()
            }
            _ => Vec::new(),
        }
    });
    for view in waiting {
        cx.notify(view);
    }
}

/// A decode finished: keep it, redraw who asked, and start a pass when the
/// cache went over budget.
fn landed(key: Key, decoded: Result<RenderImage, String>, side: u32, cx: &mut App) {
    let (waiting, over, fallback, replaced) = STORE.with(|store| {
        let mut store = store.borrow_mut();
        let Some(entry) = store.entries.get_mut(&key) else {
            return (Vec::new(), false, None, None);
        };
        let mut added = 0;
        let mut failed = false;
        let mut waiting: Vec<_> = entry.waiting.drain().collect();
        let sharpened = std::mem::take(&mut entry.sharpening);
        // The picture this one takes over from, when it was on screen.
        let mut shown = None;
        if let State::Ready(image, bytes) = &entry.state {
            // A file attached again is no longer the picture shown.
            if let Err(error) = &decoded
                && entry.side > 0
            {
                // The picture shown stays, and no other is tried.
                tracing::warn!(%error, "could not decode an image larger");
                entry.whole = true;
                return (waiting, false, None, None);
            }
            shown = Some((image.clone(), *bytes));
            waiting.extend(entry.views.iter().copied());
        } else if sharpened {
            // Let go meanwhile: it decodes afresh when next drawn.
            return (waiting, false, None, None);
        } else if let State::Decoding(Some(still)) = &entry.state {
            shown = Some((still.clone(), 0));
            waiting.extend(entry.views.iter().copied());
        }
        entry.state = match decoded {
            Ok(image) => {
                added = bytes_of(&image);
                entry.side = side;
                let size = image.size(0);
                // Smaller than asked: its own size, or the most allowed.
                entry.whole = (size.width.0.max(size.height.0) as u32) < side;
                State::Ready(Arc::new(image), added)
            }
            Err(error) => {
                tracing::warn!(%error, "could not decode an image");
                failed = true;
                State::Failed
            }
        };
        store.kept += added;
        let replaced = shown.map(|(image, bytes)| {
            store.kept -= bytes;
            image
        });
        let fallback = failed
            .then(|| store.fallback.remove(&key.0))
            .flatten()
            .inspect(|_| {
                store.fell_back.insert(key.0);
            });
        (waiting, store.kept > BUDGET, fallback, replaced)
    });
    if let Some(fallback) = fallback {
        fallback();
    }
    if let Some(image) = replaced {
        cx.drop_image(image, None);
    }
    for view in waiting {
        cx.notify(view);
    }
    if over {
        start_pass(cx);
    }
    start_idling(cx);
}

/// The system is short of memory (#794): lets go of the held encoded
/// bytes, which sync can read from disk again, and starts a pass that
/// lets go of every decoded picture off screen.
pub fn relieve(cx: &mut App) {
    STORE.with(|store| {
        let mut store = store.borrow_mut();
        store.pressed = true;
        store.held.clear();
        store.held_size = 0;
    });
    start_pass(cx);
}

/// Redraws every window so each picture on screen marks itself drawn, then
/// lets go of what did not: the oldest while over [`LOW_WATER`], and any
/// not drawn for [`IDLE`].
fn start_pass(cx: &mut App) {
    let Some(views) = STORE.with(|store| {
        let mut store = store.borrow_mut();
        if std::mem::replace(&mut store.passing, true) {
            return None;
        }
        let icons_go = store.icons_go();
        Some(
            store
                .entries
                .iter()
                .filter(|((_, fit), entry)| {
                    matches!(entry.state, State::Ready(..)) && (*fit != Fit::Icon || icons_go)
                })
                .flat_map(|(_, entry)| entry.views.iter().copied())
                .collect::<HashSet<_>>(),
        )
    }) else {
        return;
    };
    let mark = Instant::now();
    for view in views {
        cx.notify(view);
    }
    let settle = cx.background_executor().timer(SETTLE);
    cx.spawn(async move |cx| {
        settle.await;
        cx.update(|cx| finish_pass(mark, cx));
    })
    .detach();
}

fn finish_pass(mark: Instant, cx: &mut App) {
    let (dropped, evicted_views) = STORE.with(|store| {
        let mut store = store.borrow_mut();
        store.passing = false;
        let now = Instant::now();
        let evicted = evict(&mut store, mark, now);
        store.pressed = false;
        evicted
    });
    if dropped.is_empty() {
        return;
    }
    tracing::debug!(
        count = dropped.len(),
        kept_bytes = kept_bytes(),
        "let decoded images go"
    );
    for image in dropped {
        cx.drop_image(image, None);
    }
    for view in evicted_views {
        cx.notify(view);
    }
}

/// Takes from `store` what goes: of the pictures not drawn since `mark`,
/// the oldest first while over [`LOW_WATER`] (all of them under memory
/// pressure), and any not drawn for [`IDLE`] before `now`, but faces and
/// emoji only while over [`ICON_BUDGET`]. Forgets entries whose bytes are
/// gone.
fn evict(
    store: &mut Store,
    mark: Instant,
    now: Instant,
) -> (Vec<Arc<RenderImage>>, HashSet<EntityId>) {
    let mut stale: Vec<(Instant, Key)> = store
        .entries
        .iter()
        .filter(|(_, entry)| matches!(entry.state, State::Ready(..)) && entry.touched < mark)
        .map(|(key, entry)| (entry.touched, *key))
        .collect();
    stale.sort_by_key(|(touched, _)| *touched);
    let mut dropped = Vec::new();
    let mut evicted_views = HashSet::new();
    let floor = if store.pressed { 0 } else { LOW_WATER };
    let mut icon_bytes = store.icon_bytes();
    for (touched, key) in stale {
        let Some(entry) = store.entries.get_mut(&key) else {
            continue;
        };
        let idle =
            now.saturating_duration_since(touched) >= IDLE && entry.origin.can_decode_again();
        let is_icon = key.1 == Fit::Icon;
        let goes = if is_icon {
            store.pressed || (idle && icon_bytes > ICON_BUDGET)
        } else {
            idle || store.kept > floor
        };
        if !goes {
            continue;
        }
        if let State::Ready(image, bytes) = std::mem::replace(&mut entry.state, State::Idle) {
            entry.side = 0;
            entry.whole = false;
            store.kept -= bytes;
            if is_icon {
                icon_bytes -= bytes;
            }
            evicted_views.extend(entry.views.drain());
            dropped.push(image);
        }
    }
    store.entries.retain(|_, entry| {
        let in_use = match (&entry.origin, &entry.loader) {
            (Origin::Image(image), _) => image.strong_count() > 0,
            // Nothing owns a file's picture but the sources handed out.
            (Origin::File(_), ImageSource::Custom(loader)) => Arc::strong_count(loader) > 1,
            _ => false,
        };
        in_use || !matches!(entry.state, State::Idle | State::Failed)
    });
    (dropped, evicted_views)
}

/// An image used in its window's latest frame cannot have scrolled away.
/// A different window may still show a candidate, so only the full pass
/// can evict it. A closed window has no frame and its images qualify too.
fn oldest_candidate(store: &Store) -> Option<Instant> {
    let icons_go = store.icons_go();
    store
        .entries
        .iter()
        .filter(|((_, fit), entry)| {
            matches!(entry.state, State::Ready(..))
                && (*fit != Fit::Icon || icons_go)
                && entry
                    .window
                    .and_then(|id| store.drawn.get(&id))
                    .is_none_or(|frame| entry.touched < *frame)
                && entry.origin.can_decode_again()
        })
        .map(|(_, entry)| entry.touched)
        .min()
}

/// Sleep between checks only while some image could be off screen, or
/// encoded bytes wait to go.
fn start_idling(cx: &mut App) {
    let start = STORE.with(|store| {
        let mut store = store.borrow_mut();
        (store.kept > 0 || store.held_size > 0) && !std::mem::replace(&mut store.idling, true)
    });
    if !start {
        return;
    }
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(IDLE_PASS).await;
            let (oldest, idling) = STORE.with(|store| {
                let mut store = store.borrow_mut();
                let bytes_waiting = store.drop_idle_bytes(Instant::now());
                let oldest = oldest_candidate(&store);
                store.idling = oldest.is_some() || bytes_waiting;
                (oldest, store.idling)
            });
            if oldest.is_some_and(|oldest| oldest.elapsed() >= IDLE) {
                cx.update(start_pass);
            }
            if !idling {
                break;
            }
        }
    })
    .detach();
}

fn bytes_of(image: &RenderImage) -> usize {
    (0..image.frame_count())
        .filter_map(|frame| image.as_bytes(frame))
        .map(<[u8]>::len)
        .sum()
}

/// `max_side`, or less where a `width` by `height` picture would then pass
/// [`MAX_PIXELS`].
fn capped_side(width: u32, height: u32, max_side: u32) -> u32 {
    let (long, short) = (u64::from(width.max(height)), u64::from(width.min(height)));
    if long == 0 || short == 0 {
        return max_side;
    }
    // At a longest side of `side` the picture has side² × short / long pixels.
    let side = (MAX_PIXELS as f64 * long as f64 / short as f64).sqrt() as u32;
    max_side.min(side)
}

/// Decodes `image`, scaled so its longest side is at most `max_side`, into
/// GPUI's BGRA frames.
fn decode(image: &Image, max_side: u32, still: Option<Still>) -> Result<RenderImage, String> {
    #[cfg(test)]
    if FAILING.with(|failing| failing.get() == Some(image.id)) {
        panic!("a decoder's bug in `what Ada sent`");
    }
    let format = match image.format {
        ImageFormat::Png => image::ImageFormat::Png,
        ImageFormat::Jpeg => image::ImageFormat::Jpeg,
        ImageFormat::Webp => image::ImageFormat::WebP,
        ImageFormat::Gif => image::ImageFormat::Gif,
        ImageFormat::Bmp => image::ImageFormat::Bmp,
        ImageFormat::Tiff => image::ImageFormat::Tiff,
        ImageFormat::Ico => image::ImageFormat::Ico,
        ImageFormat::Pnm => image::ImageFormat::Pnm,
        ImageFormat::Svg => return Err("SVGs are not decoded here".into()), // i18n-ignore: a log message
    };
    decode_bytes(&image.bytes, format, max_side, still)
}

/// [`decode`] for a file, whose format its content says, not its name.
fn decode_file(
    path: &Path,
    fit: Fit,
    side: u32,
    still: Option<Still>,
) -> Result<RenderImage, String> {
    // Opening a named pipe can block for ever, so look first.
    let file = std::fs::metadata(path).map_err(err)?;
    if !file.is_file() || file.len() > MAX_FILE_BYTES {
        return Err("not a file, or too large a one".into()); // i18n-ignore: a log message
    }
    let bytes = std::fs::read(path).map_err(err)?;
    let format = image::guess_format(&bytes).map_err(err)?;
    decode_bytes(&bytes, format, filling(fit, side, &bytes), still)
}

fn decode_bytes(
    bytes: &[u8],
    format: image::ImageFormat,
    max_side: u32,
    mut still: Option<Still>,
) -> Result<RenderImage, String> {
    let frames = if format == image::ImageFormat::Gif {
        // Every frame is kept, so zooming in does not grow them all.
        let max_side = max_side.min(Fit::Full.max_side());
        let started = Instant::now();
        let mut frames: Vec<Frame> = Vec::new();
        for frame in gif_frames(bytes, max_side)? {
            frames.push(frame?);
            if started.elapsed() > STILL_AFTER
                && let Some(still) = still.take()
            {
                let _ = still.try_send(RenderImage::new(vec![frames[0].clone()]));
            }
        }
        if frames.is_empty() {
            return Err("the GIF has no frames".into()); // i18n-ignore: a log message
        }
        frames
    } else {
        let mut decoder = image::ImageReader::with_format(Cursor::new(bytes), format)
            .into_decoder()
            .map_err(err)?;
        // Nothing is allocated for the pixels until here.
        let (width, height) = decoder.dimensions();
        if u64::from(width) * u64::from(height) > MAX_SOURCE_PIXELS
            || decoder.total_bytes() > MAX_SOURCE_BYTES
        {
            return Err(TOO_LARGE.into());
        }
        let orientation = decoder.orientation().map_err(err)?;
        let picture = DynamicImage::from_decoder(decoder).map_err(err)?;
        let max_side = capped_side(picture.width(), picture.height(), max_side);
        // Before it is turned, which copies it.
        let mut picture = reduced(picture, max_side);
        picture.apply_orientation(orientation);
        vec![Frame::new(bgra(shrunk(picture, max_side)?))]
    };
    Ok(RenderImage::new(frames))
}

/// The size of a `width` by `height` picture scaled down to fit within
/// `max_side`.
fn scaled_size(width: u32, height: u32, max_side: u32) -> (u32, u32) {
    let long = width.max(height);
    if long <= max_side {
        return (width, height);
    }
    let scale = f64::from(max_side) / f64::from(long);
    let scaled = |side: u32| ((f64::from(side) * scale).round() as u32).max(1);
    (scaled(width), scaled(height))
}

/// A picture of more than [`BIG_PIXELS`] without opacity, made smaller by
/// a whole factor, each pixel the mean of a square of the original, while
/// that leaves it at least twice `max_side`: [`shrunk`] does the rest from
/// there as from the original. Scaling it in one go first copies it whole
/// with an opacity it does not have, which for a 108 megapixel photo is
/// 432 MB beside the 324 MB it decoded to. Any other picture is left as it
/// is.
fn reduced(picture: DynamicImage, max_side: u32) -> DynamicImage {
    let (width, height) = (picture.width(), picture.height());
    let by = (width.max(height) / max_side.max(1) / 2) as usize;
    if u64::from(width) * u64::from(height) <= BIG_PIXELS || by < 2 {
        return picture;
    }
    let (channels, pixels): (usize, &[u8]) = match &picture {
        DynamicImage::ImageRgb8(pixels) => (3, pixels),
        DynamicImage::ImageLuma8(pixels) => (1, pixels),
        _ => return picture,
    };
    // What is left over at the right and the bottom, less than one pixel
    // of the result, is left out.
    let (wide, high) = (width as usize / by, height as usize / by);
    let row = width as usize * channels;
    let mut small = Vec::with_capacity(wide * high * channels);
    let mut sums = vec![0u32; wide * channels];
    for rows in pixels.chunks_exact(row * by).take(high) {
        sums.fill(0);
        for row in rows.chunks_exact(row) {
            for (sum, square) in sums
                .chunks_exact_mut(channels)
                .zip(row.chunks_exact(by * channels))
            {
                for pixel in square.chunks_exact(channels) {
                    for (sum, value) in sum.iter_mut().zip(pixel) {
                        *sum += u32::from(*value);
                    }
                }
            }
        }
        let count = (by * by) as u32;
        small.extend(sums.iter().map(|sum| ((sum + count / 2) / count) as u8));
    }
    let (wide, high) = (wide as u32, high as u32);
    let small = match channels {
        3 => image::RgbImage::from_raw(wide, high, small).map(DynamicImage::ImageRgb8),
        _ => image::GrayImage::from_raw(wide, high, small).map(DynamicImage::ImageLuma8),
    };
    small.unwrap_or(picture)
}

/// `picture` scaled down to fit within `max_side`.
fn shrunk(picture: DynamicImage, max_side: u32) -> Result<RgbaImage, String> {
    if picture.width().max(picture.height()) <= max_side {
        return Ok(picture.into_rgba8());
    }
    #[cfg(target_family = "wasm")]
    return Ok(scaled_plainly(picture, max_side));
    #[cfg(not(target_family = "wasm"))]
    scaled_fast(picture, max_side)
}

/// `picture` scaled to `max_side`, with the processor's vector instructions.
#[cfg(not(target_family = "wasm"))]
fn scaled_fast(picture: DynamicImage, max_side: u32) -> Result<RgbaImage, String> {
    use fast_image_resize::{FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer, images};

    let see_through = picture.color().has_alpha();
    let pixels = picture.into_rgba8();
    let (width, height) = pixels.dimensions();
    let (wide, high) = scaled_size(width, height, max_side);
    let mut small = RgbaImage::new(wide, high);

    let from = images::ImageRef::new(width, height, &pixels, PixelType::U8x4).map_err(err)?;
    let (width, height) = small.dimensions();
    let mut to =
        images::Image::from_slice_u8(width, height, &mut small, PixelType::U8x4).map_err(err)?;
    let options = ResizeOptions::new()
        .resize_alg(ResizeAlg::Convolution(FilterType::Bilinear))
        // Weighed by its opacity, or the color behind a clear pixel would
        // bleed into the edge beside it.
        .use_alpha(see_through);
    Resizer::new()
        .resize(&from, &mut to, &options)
        .map_err(err)?;
    Ok(small)
}

/// [`scaled_fast`] without another crate in the web app's download: the
/// browser scales most pictures itself (`browser_decode`).
#[cfg(any(target_family = "wasm", test))]
fn scaled_plainly(picture: DynamicImage, max_side: u32) -> RgbaImage {
    let see_through = picture.color().has_alpha();
    let picture = if see_through {
        // Weighed by its opacity, or the color behind a clear pixel would
        // bleed into the edge beside it.
        let mut pixels = picture.into_rgba8();
        for pixel in pixels.as_chunks_mut::<4>().0 {
            let alpha = u16::from(pixel[3]);
            for channel in &mut pixel[..3] {
                *channel = (u16::from(*channel) * alpha / 255) as u8;
            }
        }
        pixels.into()
    } else {
        picture
    };
    let mut small = picture
        .resize(max_side, max_side, image::imageops::FilterType::Triangle)
        .into_rgba8();
    if see_through {
        for pixel in small.as_chunks_mut::<4>().0 {
            let alpha = u16::from(pixel[3]).max(1);
            for channel in &mut pixel[..3] {
                *channel = (u16::from(*channel) * 255 / alpha).min(255) as u8;
            }
        }
    }
    small
}

/// GPUI draws BGRA.
fn bgra(mut buffer: RgbaImage) -> RgbaImage {
    for pixel in buffer.as_chunks_mut::<4>().0 {
        *pixel = [pixel[2], pixel[1], pixel[0], pixel[3]];
    }
    buffer
}

fn err(error: impl std::fmt::Display) -> String {
    error.to_string()
}

/// Why a picture that claims more pixels than Matty decodes is refused.
const TOO_LARGE: &str = "the picture has too many pixels"; // i18n-ignore: a log message

/// Runs `decode`, on a background thread. A panic inside a decoder library
/// is an error like any other: left alone it would end the thread, which
/// decodes every later picture too, and then the app as the picture's task
/// is awaited. It is no crash to report either ([`crate::crash::contained`]).
fn contained<T>(decode: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    crate::crash::contained(decode).unwrap_or_else(|_| Err("the decoder panicked".into())) // i18n-ignore: a log message
}

#[cfg(test)]
thread_local! {
    /// The picture whose decode panics, as a decoder's bug would.
    static FAILING: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
}

/// Pictures a server may send to do harm, for tests here and where a
/// picture is drawn.
#[cfg(test)]
pub(crate) mod hostile {
    /// A PNG chunk's checksum.
    fn crc(bytes: &[u8]) -> u32 {
        !bytes.iter().fold(!0u32, |crc, byte| {
            (0..8).fold(crc ^ u32::from(*byte), |crc, _| {
                (crc >> 1) ^ (0xEDB8_8320 & 0u32.wrapping_sub(crc & 1))
            })
        })
    }

    /// The start of a PNG that says it is `width` by `height` of 8-bit
    /// RGBA, and the first bytes of its pixels: 59 bytes.
    pub(crate) fn png_claiming(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut header = b"IHDR".to_vec();
        header.extend(width.to_be_bytes());
        header.extend(height.to_be_bytes());
        header.extend([8, 6, 0, 0, 0]);
        let pixels = b"IDAT\x78\x9c\x63\x00".to_vec();
        for chunk in [header, pixels] {
            bytes.extend((chunk.len() as u32 - 4).to_be_bytes());
            bytes.extend(&chunk);
            bytes.extend(crc(&chunk).to_be_bytes());
        }
        bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hostile::png_claiming;

    fn png(width: u32, height: u32) -> Arc<Image> {
        let picture = RgbaImage::from_pixel(width, height, image::Rgba([255, 0, 0, 255]));
        let mut bytes = Vec::new();
        DynamicImage::ImageRgba8(picture)
            .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
            .unwrap();
        Arc::new(Image::from_bytes(ImageFormat::Png, bytes))
    }

    fn decode(image: &Image, max_side: u32) -> Result<RenderImage, String> {
        super::decode(image, max_side, None)
    }

    fn decode_file(path: &Path, fit: Fit, side: u32) -> Result<RenderImage, String> {
        super::decode_file(path, fit, side, None)
    }

    #[test]
    fn the_lightbox_decodes_at_the_windows_size_within_bounds() {
        // A 1440 point window at 2x.
        assert_eq!(super::full_side(2880.0), 3072);
        assert_eq!(super::full_side(2816.0), 2816);
        assert_eq!(super::full_side(800.0), super::FULL_MIN_SIDE);
        assert_eq!(super::full_side(12_000.0), Fit::Full.max_side());
        assert_eq!(super::full_side(f32::NAN), super::FULL_MIN_SIDE);
    }

    #[test]
    fn large_pictures_decode_scaled_down() {
        let image = png(1000, 500);
        let decoded = decode(&image, Fit::Tile.max_side()).unwrap();
        let size = decoded.size(0);
        assert_eq!((size.width.0, size.height.0), (768, 384));
        assert_eq!(bytes_of(&decoded), 768 * 384 * 4);
    }

    #[test]
    fn small_pictures_keep_their_size() {
        let image = png(200, 100);
        let decoded = decode(&image, Fit::Tile.max_side()).unwrap();
        let size = decoded.size(0);
        assert_eq!((size.width.0, size.height.0), (200, 100));
        // Red in RGBA is blue's slot in BGRA.
        assert_eq!(&decoded.as_bytes(0).unwrap()[..4], &[0, 0, 255, 255]);
    }

    #[test]
    fn a_tile_decodes_for_the_screen_it_is_on() {
        assert_eq!(Fit::Tile.scaled_side(360.), 384);
        assert_eq!(Fit::Card.scaled_side(480.), 512);
        assert_eq!(Fit::Chip.scaled_side(128.), 256);
        // A 1.5x screen.
        assert_eq!(Fit::Tile.scaled_side(540.), 640);
        assert_eq!(Fit::Tile.scaled_side(720.), 768);
        // Zoomed to 200% on a 2x screen.
        assert_eq!(Fit::Tile.scaled_side(1440.), 1536);
        assert_eq!(Fit::Card.scaled_side(960.), 1024);
        assert_eq!(Fit::Card.scaled_side(9000.), 2048);
        assert_eq!(Fit::Tile.scaled_side(f32::NAN), 256);
    }

    /// A clear GIF whose `frames` frames each add one red pixel, side by side.
    fn gif(width: u16, height: u16, frames: u16) -> Arc<Image> {
        let [w, h] = [width, height].map(u16::to_le_bytes);
        let mut bytes = b"GIF89a".to_vec();
        bytes.extend([w[0], w[1], h[0], h[1], 0x80, 0, 0]);
        bytes.extend([0, 0, 0, 255, 0, 0]);
        for left in 0..frames {
            let left = left.to_le_bytes();
            bytes.extend([0x21, 0xf9, 4, 0, 10, 0, 0, 0]);
            bytes.extend([0x2c, left[0], left[1], 0, 0, 1, 0, 1, 0, 0]);
            // Its compressed pixel.
            bytes.extend([2, 2, 0x4c, 1, 0]);
        }
        bytes.push(0x3b);
        Arc::new(Image::from_bytes(ImageFormat::Gif, bytes))
    }

    /// Draws `source` in a window, noting the frames and width of what it
    /// draws each time.
    struct Drawn(ImageSource, std::rc::Rc<RefCell<Vec<(usize, i32)>>>);

    impl gpui_kit::Render for Drawn {
        #[allow(clippy::arc_with_non_send_sync)] // GPUI asks for an Arc.
        fn render(
            &mut self,
            _: &mut Window,
            _: &mut gpui_kit::Context<Self>,
        ) -> impl gpui_kit::IntoElement {
            let (ImageSource::Custom(load), seen) = (self.0.clone(), self.1.clone()) else {
                panic!("expected a custom source");
            };
            gpui_kit::img(ImageSource::Custom(Arc::new(move |window, cx| {
                let shown = load(window, cx);
                seen.borrow_mut().push(match &shown {
                    Some(Ok(image)) => (image.frame_count(), image.size(0).width.0),
                    _ => (0, 0),
                });
                shown
            })))
        }
    }

    #[gpui_kit::test]
    fn a_gif_shows_its_first_frame_until_the_others_are_here(cx: &mut gpui_kit::TestAppContext) {
        cx.update(crate::ui::theme::init);
        let image = gif(40, 30, 3);
        let key = (image.id, Fit::Tile);
        let picture = source(&image, Fit::Tile);
        let decoding = |still| {
            STORE.with(|store| {
                store.borrow_mut().entries.get_mut(&key).unwrap().state = State::Decoding(still)
            })
        };
        decoding(None);
        let seen = std::rc::Rc::new(RefCell::new(Vec::new()));
        let (_, cx) = cx.add_window_view(|_, _| Drawn(picture, seen.clone()));
        cx.run_until_parked();
        // Layout and paint each ask, so a frame may note a picture twice.
        let drawn = || {
            let mut drawn = seen.take();
            drawn.dedup();
            drawn
        };
        assert_eq!(drawn(), [(0, 0)]);

        let still = decode(&gif(40, 30, 1), 384).unwrap();
        cx.update(|_, cx| still_landed(key, still, cx));
        cx.run_until_parked();
        assert_eq!(drawn(), [(1, 40)]);
        let still = STORE.with(|store| match &store.borrow().entries[&key].state {
            State::Decoding(Some(still)) => Arc::downgrade(still),
            _ => panic!("still decoding"),
        });
        // Neither memory pressure nor time off screen starts it over.
        STORE.with(|store| {
            let mut store = store.borrow_mut();
            store.pressed = true;
            let later = Instant::now() + IDLE * 2;
            assert!(evict(&mut store, later, later).0.is_empty());
            assert!(matches!(
                store.entries[&key].state,
                State::Decoding(Some(_))
            ));
            store.pressed = false;
        });

        cx.update(|_, cx| landed(key, decode(&image, 384), 384, cx));
        cx.run_until_parked();
        assert_eq!(drawn(), [(3, 40)]);
        assert_eq!(still.strong_count(), 0, "the first frame is let go");
        assert_eq!(kept_bytes(), 3 * 40 * 30 * 4);

        // One playing is not stopped by the first frame of a larger decode.
        let late = decode(&gif(40, 30, 1), 384).unwrap();
        cx.update(|window, cx| {
            still_landed(key, late, cx);
            window.refresh();
        });
        cx.run_until_parked();
        assert_eq!(drawn(), [(3, 40)]);
    }

    #[gpui_kit::test]
    fn a_window_moved_to_a_denser_screen_draws_sharp_again(cx: &mut gpui_kit::TestAppContext) {
        cx.update(crate::ui::theme::init);
        let image = png(1000, 500);
        let seen = std::rc::Rc::new(RefCell::new(Vec::new()));
        let picture = source(&image, Fit::Tile);
        let (_, cx) = cx.add_window_view(|window, _| {
            window.set_scale_factor(1.);
            Drawn(picture, seen.clone())
        });
        cx.run_until_parked();
        assert_eq!(seen.take().last(), Some(&(1, 384)));
        // Through a step between, as zooming in does.
        for scale in [1.1, 1.5, 2.] {
            cx.update(|window, _| window.set_scale_factor(scale));
            cx.run_until_parked();
        }
        let mut drawn = seen.take();
        drawn.dedup();
        assert_eq!(drawn, [(1, 384), (1, 768)], "never blank, decoded once");
        // Back again, it stays as it is.
        cx.update(|window, _| window.set_scale_factor(1.));
        cx.run_until_parked();
        assert_eq!(seen.take().last(), Some(&(1, 768)));
    }

    #[test]
    fn a_gif_cut_short_keeps_the_frames_before_the_cut() {
        let mut cut = gif(200, 100, 9).bytes[..120].to_vec();
        let decoded = |bytes: Vec<u8>| decode(&Image::from_bytes(ImageFormat::Gif, bytes), 256);
        assert_eq!(decoded(cut.clone()).unwrap().frame_count(), 4);
        cut.truncate(20);
        assert!(decoded(cut).is_err(), "not one frame");
    }

    #[test]
    fn a_long_gif_hands_over_its_first_frame_early() {
        let decoded = |image: &Arc<Image>| {
            let (still, first) = async_channel::bounded(1);
            let all = super::decode(image, 256, Some(still)).unwrap();
            (first.try_recv().ok(), all)
        };
        // One frame alone takes a test build longer than STILL_AFTER.
        let (still, all) = decoded(&gif(800, 600, 5));
        let still = still.expect("sent before the last frame");
        assert_eq!((still.frame_count(), all.frame_count()), (1, 5));
        assert_eq!(still.as_bytes(0), all.as_bytes(0));
        assert!(decoded(&png(1000, 500)).0.is_none());
    }

    #[test]
    fn both_ways_of_scaling_down_draw_the_same() {
        // Colors and opacity that vary, and an edge.
        let picture = RgbaImage::from_fn(700, 333, |x, y| {
            let edge = if (x / 40 + y / 40) % 2 == 0 { 255 } else { 0 };
            image::Rgba([(x / 3) as u8, (y / 2) as u8, edge, (x + y).min(255) as u8])
        });
        for picture in [
            DynamicImage::from(picture.clone()),
            DynamicImage::from(picture).into_rgb8().into(),
        ] {
            for side in [384, 256, 97] {
                let fast = scaled_fast(picture.clone(), side).unwrap();
                let plain = scaled_plainly(picture.clone(), side);
                assert_eq!(fast.dimensions(), plain.dimensions());
                // As drawn: a color counts as far as it is opaque.
                let on_black = |pixel: &image::Rgba<u8>| {
                    let [r, g, b, a] = pixel.0.map(i32::from);
                    [r * a / 255, g * a / 255, b * a / 255, a]
                };
                let apart = fast
                    .pixels()
                    .zip(plain.pixels())
                    .flat_map(|(a, b)| {
                        let (a, b) = (on_black(a), on_black(b));
                        (0..4).map(move |channel| (a[channel] - b[channel]).abs())
                    })
                    .max();
                assert!(apart <= Some(3), "{apart:?} levels apart at {side}");
            }
        }
    }

    /// A GIF of `frames` on a `canvas`, each given as left, top, width and
    /// height, with colors of its own and one data block that draws a
    /// single pixel.
    fn bare_gif(canvas: (u16, u16), frames: &[[u16; 4]]) -> Vec<u8> {
        let mut bytes = b"GIF89a".to_vec();
        for side in [canvas.0, canvas.1] {
            bytes.extend(side.to_le_bytes());
        }
        bytes.extend([0, 0, 0]);
        for frame in frames {
            bytes.push(0x2C);
            for number in frame {
                bytes.extend(number.to_le_bytes());
            }
            // Two colors of its own, then LZW: clear, color 0, end.
            bytes.extend([0x80, 0, 0, 0, 255, 255, 255, 2, 2, 0x44, 1, 0]);
        }
        bytes.push(0x3B);
        bytes
    }

    fn decoded_gif(bytes: Vec<u8>, side: u32) -> Result<RenderImage, String> {
        decode(&Image::from_bytes(ImageFormat::Gif, bytes), side)
    }

    #[test]
    fn a_picture_that_claims_too_many_pixels_is_refused_before_any_are_kept() {
        // 16 GB of pixels in 59 bytes: allocating them ends the app where
        // the system refuses, and fills its memory where it does not.
        let bomb = Image::from_bytes(ImageFormat::Png, png_claiming(65_535, 65_535));
        assert_eq!(decode(&bomb, 768).unwrap_err(), TOO_LARGE);
        let just_over = Image::from_bytes(ImageFormat::Png, png_claiming(16_000, 8001));
        assert_eq!(decode(&just_over, 768).unwrap_err(), TOO_LARGE);
        // One within the limit gets as far as its pixels, which are cut off.
        let cut = Image::from_bytes(ImageFormat::Png, png_claiming(1600, 800));
        assert_ne!(decode(&cut, 768).unwrap_err(), TOO_LARGE);
    }

    #[test]
    fn a_gif_that_claims_a_huge_canvas_or_frame_is_refused() {
        // The canvas is drawn whole for every frame, whatever the frame's size.
        let canvas = bare_gif((65_535, 65_535), &[[0, 0, 1, 1]]);
        assert_eq!(decoded_gif(canvas, 768).err().unwrap(), TOO_LARGE);
        let canvas = bare_gif((6000, 4001), &[[0, 0, 1, 1]]);
        assert_eq!(decoded_gif(canvas, 768).err().unwrap(), TOO_LARGE);
        // A frame may claim more than its canvas: it is left out.
        let frame = bare_gif((8, 8), &[[0, 0, 1, 1], [0, 0, 65_535, 65_535]]);
        assert_eq!(decoded_gif(frame, 768).unwrap().frame_count(), 1);
        let only = bare_gif((8, 8), &[[0, 0, 65_535, 65_535]]);
        assert!(decoded_gif(only, 768).is_err());
    }

    #[test]
    fn a_long_recording_plays_every_frame_smaller() {
        let plan = |width, height, frames, side| {
            let shape = Shape {
                width,
                height,
                frames,
                within: true,
            };
            let Plan { side, read, every } = shape.plan(side);
            let kept = read.div_ceil(every);
            let (wide, high) = scaled_size(width, height, side);
            let bytes = u64::from(wide) * u64::from(high) * 4 * kept as u64;
            assert!(bytes <= MAX_FULL_ANIMATION_BYTES, "{bytes} bytes");
            (side, kept, read)
        };
        // Screen recordings, in a message and in the lightbox: all of them,
        // at the size that fits.
        assert_eq!(plan(1280, 720, 300, 1024), (630, 300, 300));
        assert_eq!(plan(1280, 720, 300, 3072), (891, 300, 300));
        assert_eq!(plan(1920, 1080, 150, 3072), (1261, 150, 150));
        // What fits as it is stays as it is.
        assert_eq!(plan(480, 270, 120, 768), (768, 120, 120));
        assert_eq!(plan(1280, 720, 30, 1024), (1024, 30, 30));
        assert_eq!(plan(128, 128, 400, 96), (96, 400, 400));
        // At the smallest side it keeps one in two or three, to its end: 80
        // and 50 seconds at 30 a second.
        assert_eq!(plan(1280, 720, 2329, 1024), (320, 1165, 2329));
        assert_eq!(plan(320, 180, 1500, 768), (768, 750, 1500));
        assert_eq!(plan(1920, 1080, 600, 768), (445, 600, 600));
        // A file that claims frames without end, each redrawing its canvas.
        assert_eq!(plan(2000, 2000, 600, 768), (334, 536, 536));
        assert_eq!(plan(4096, 4096, 100_000, 48), (48, 128, 128));
        assert_eq!(plan(65_535, 1, usize::MAX, 48), (48, 32768, 32768));
        assert_eq!(plan(0, 0, 0, 0), (0, 1, 1));
    }

    #[test]
    fn a_thinned_animation_takes_as_long_as_it_did() {
        let frames = [10, 20, 30, 40, 50].map(|ms| {
            let delay = image::Delay::from_numer_denom_ms(ms, 1);
            Frame::from_parts(RgbaImage::new(ms, 1), 0, 0, delay)
        });
        let shown = |every| -> Vec<(u32, u32)> {
            thinned(frames.clone().into_iter(), every)
                .map(|frame| {
                    let (ms, per) = frame.delay().numer_denom_ms();
                    (frame.buffer().width(), ms / per)
                })
                .collect()
        };
        assert_eq!(shown(2), [(10, 30), (30, 70), (50, 50)]);
        assert_eq!(shown(1).len(), 5);
        assert_eq!(shown(usize::MAX), [(10, 150)]);
    }

    #[test]
    fn a_gif_of_endless_frames_stops_within_its_memory() {
        // 20 bytes a frame, each drawn as the whole canvas.
        let flood = bare_gif((400, 400), &vec![[0, 0, 1, 1]; 2000]);
        assert!(flood.len() < 50_000);
        let shape = gif_shape(&flood).unwrap();
        assert_eq!((shape.width, shape.height, shape.frames), (400, 400, 2000));
        let decoded = decoded_gif(flood.clone(), 768).unwrap();
        // One in four: with one in three, 667, they would not fit.
        assert_eq!(decoded.frame_count(), 500);
        assert_eq!(decoded.size(0).width.0, 320);
        assert!(bytes_of(&decoded) as u64 <= MAX_ANIMATION_BYTES);
        // A few frames more than fit: all of them, a little smaller.
        let some = bare_gif((1024, 1024), &vec![[0, 0, 1, 1]; 80]);
        let decoded = decoded_gif(some, 1024).unwrap();
        assert_eq!(decoded.frame_count(), 80);
        assert!(decoded.size(0).width.0 > 800);
        assert!(bytes_of(&decoded) as u64 <= MAX_ANIMATION_BYTES);
    }

    #[test]
    fn a_gifs_frames_are_counted_without_decoding_them() {
        let counted = |bytes: &[u8]| gif_shape(bytes).map(|shape| (shape.frames, shape.within));
        assert_eq!(counted(&gif(40, 30, 7).bytes), Some((7, true)));
        let bare = bare_gif((8, 8), &[[0, 0, 8, 8], [4, 4, 4, 4], [7, 7, 2, 1]]);
        assert_eq!(counted(&bare), Some((3, false)));
        // Cut anywhere, it has the frames before the cut and does not fail.
        for end in 0..bare.len() {
            let frames = counted(&bare[..end]).map_or(0, |(frames, _)| frames);
            assert!(frames <= 3, "{end}");
        }
        assert_eq!(counted(&bare[..40]), Some((1, true)));
        assert_eq!(counted(b"\x89PNG\r\n\x1a\n"), None);
    }

    /// A WebP that plays `frames` frames of 4 by 4 on a `canvas`.
    fn playing_webp(canvas: (u32, u32), frames: usize) -> Vec<u8> {
        let mut still = Vec::new();
        DynamicImage::ImageRgba8(RgbaImage::from_pixel(4, 4, image::Rgba([255, 0, 0, 255])))
            .write_to(&mut Cursor::new(&mut still), image::ImageFormat::WebP)
            .unwrap();
        let three = |number: u32| number.to_le_bytes()[..3].to_vec();
        let mut body = b"WEBP".to_vec();
        let mut chunk = |name: &[u8; 4], data: &[u8]| {
            body.extend(name);
            body.extend((data.len() as u32).to_le_bytes());
            body.extend(data);
            body.extend(&[0][..data.len() % 2]);
        };
        // It plays and has opacity.
        let size = [three(canvas.0 - 1), three(canvas.1 - 1)].concat();
        chunk(b"VP8X", &[&[0x12, 0, 0, 0][..], &size].concat());
        chunk(b"ANIM", &[0; 6]);
        for _ in 0..frames {
            let place = [three(0), three(0), three(3), three(3), three(40)].concat();
            // The still's own chunk is the frame.
            chunk(b"ANMF", &[&place[..], &[0], &still[12..]].concat());
        }
        let mut bytes = b"RIFF".to_vec();
        bytes.extend((body.len() as u32).to_le_bytes());
        bytes.extend(body);
        bytes
    }

    /// What a window draws of `image` at `fit` once it has decoded: its
    /// frames and its width.
    fn drawn(cx: &mut gpui_kit::TestAppContext, image: &Arc<Image>, fit: Fit) -> (usize, i32) {
        cx.update(crate::ui::theme::init);
        let seen = std::rc::Rc::new(RefCell::new(Vec::new()));
        let picture = source(image, fit);
        let (_, cx) = cx.add_window_view(|_, _| Drawn(picture, seen.clone()));
        cx.run_until_parked();
        seen.take().last().copied().unwrap_or_default()
    }

    #[gpui_kit::test]
    fn an_emoji_that_plays_is_decoded_here_within_limits(cx: &mut gpui_kit::TestAppContext) {
        let webp = |bytes| Arc::new(Image::from_bytes(ImageFormat::Webp, bytes));
        let emoji = webp(playing_webp((64, 64), 5));
        assert_eq!(webp_shape(&emoji.bytes).map(|shape| shape.frames), Some(5));
        // It plays where a face or an emoji is drawn, and is a still elsewhere.
        assert_eq!(drawn(cx, &emoji, Fit::Icon), (5, 64));
        assert_eq!(drawn(cx, &emoji, Fit::Tile), (1, 64));
        // One that does not play is drawn as any picture is.
        let mut still = Vec::new();
        DynamicImage::ImageRgba8(RgbaImage::new(40, 30))
            .write_to(&mut Cursor::new(&mut still), image::ImageFormat::WebP)
            .unwrap();
        assert_eq!(drawn(cx, &webp(still), Fit::Icon), (1, 40));

        // 300 bytes that claim a canvas of 144 megapixels for every frame.
        let bomb = webp(playing_webp((12_000, 12_000), 2));
        assert!(bomb.bytes.len() < 400, "{}", bomb.bytes.len());
        assert_eq!(drawn(cx, &bomb, Fit::Icon), (0, 0));
        assert_eq!(decoded(&bomb, Fit::Icon), Decoded::Failed);
        // Frames without end: one in as many as it takes for them to fit.
        let flood = playing_webp((512, 512), 2000);
        let plan = |side| {
            let Plan { side, read, every } = webp_shape(&flood).unwrap().plan(side);
            (side, read, every)
        };
        assert_eq!(plan(96), (96, 2000, 1));
        assert_eq!(plan(768), (320, 2000, 4));
        let played = decode_playing_webp(&playing_webp((512, 512), 300), 768).unwrap();
        assert_eq!((played.frame_count(), played.size(0).width.0), (300, 472));
    }

    #[test]
    fn an_svg_says_its_size_in_its_first_tag() {
        let size = |svg: &str| svg_size(svg.as_bytes());
        let svg = |attributes: &str| {
            size(&format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" {attributes}><rect width="9999"/></svg>"#
            ))
        };
        assert_eq!(svg(r#"width="640" height="480""#), Some((640., 480.)));
        assert_eq!(svg(r#"width='24px' height='12.5px'"#), Some((24., 12.5)));
        // Units.
        assert_eq!(svg(r#"width="1in" height="72pt""#), Some((96., 96.)));
        assert_eq!(svg(r#"width="25.4mm" height="2.54cm""#), Some((96., 96.)));
        assert_eq!(svg(r#"width="2pc" height="3""#), Some((32., 3.)));
        // The view box alone, or shares of it.
        assert_eq!(svg(r#"viewBox="0 0 24 24""#), Some((24., 24.)));
        assert_eq!(svg(r#"viewBox="0,0,300,150""#), Some((300., 150.)));
        let shares = r#"width="100%" height="50%" viewBox="0 0 300 150""#;
        assert_eq!(svg(shares), Some((300., 75.)));
        assert_eq!(
            svg(r#"width="64" viewBox="0 0 300 150""#),
            Some((64., 150.))
        );
        // What comes before the tag.
        let prolog = "\u{feff}<?xml version=\"1.0\"?>\n<!-- Made by hand -->\n<!DOCTYPE svg PUBLIC \"-//W3C//DTD SVG 1.1//EN\" \"http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd\">\n<svg:svg width=\"10\" height=\"20\"/>";
        assert_eq!(size(prolog), Some((10., 20.)));
        // What it does not say, or this does not read, the renderer finds out.
        for unknown in [
            svg(""),
            svg(r#"width="100%" height="100%""#),
            svg(r#"width="10em" height="10em""#),
            svg(r#"width="&w;" height="10""#),
            svg(r#"width="0" height="10""#),
            svg(r#"width="-5" height="10""#),
            svg(r#"width="1e999" height="10""#),
            size("<!DOCTYPE svg [<!ENTITY w \"65535\">]><svg width=\"&w;\" height=\"1\"/>"),
            size("<svg width=\"10\" height=\"10\""),
            size("<html><svg width=\"10\" height=\"10\"/></html>"),
            size(""),
        ] {
            assert_eq!(unknown, None);
        }
        // Drawn at twice its size, and no side past 8,192.
        assert_eq!(svg_pixels((100., 50.)), 200. * 100.);
        assert_eq!(svg_pixels((65_535., 65_535.)), 8192. * 8192.);
        assert_eq!(svg_pixels((65_535., 8.)).round(), 8192.);
    }

    fn svg(attributes: &str) -> Arc<Image> {
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" {attributes}><rect width="10" height="10"/></svg>"#
        );
        Arc::new(Image::from_bytes(ImageFormat::Svg, svg.into_bytes()))
    }

    #[gpui_kit::test]
    fn an_svg_is_drawn_within_the_budget_or_not_at_all(cx: &mut gpui_kit::TestAppContext) {
        // As GPUI draws it: at twice its size.
        let logo = svg(r#"width="100" height="50""#);
        assert_eq!(drawn(cx, &logo, Fit::Tile), (1, 200));
        let kept = STORE.with(|store| store.borrow().kept);
        assert_eq!(kept, 200 * 100 * 4, "it counts toward the budget");
        let poster = svg(r#"width="210mm" height="297mm" viewBox="0 0 210 297""#);
        assert_eq!(drawn(cx, &poster, Fit::Tile), (1, 1587));

        // 150 bytes that ask for 8,192 by 8,192 pixels, 256 MB.
        let bomb = svg(r#"width="65535" height="65535""#);
        assert!(bomb.bytes.len() < 160);
        assert_eq!(drawn(cx, &bomb, Fit::Tile), (0, 0));
        assert_eq!(decoded(&bomb, Fit::Tile), Decoded::Failed);
        let rendered = std::cell::Cell::new(false);
        let refused = decode_svg(&bomb, |_| {
            rendered.set(true);
            Err("drawn".into())
        });
        assert_eq!(refused.err().as_deref(), Some(TOO_LARGE));
        assert!(!rendered.get(), "refused before it is drawn");
        // One that hides its size is refused once it is drawn.
        let hidden = decode_svg(&svg(""), |_| {
            let frame = Frame::new(RgbaImage::new(5000, 5000));
            Ok(Arc::new(RenderImage::new(vec![frame])))
        });
        assert_eq!(hidden.err().as_deref(), Some(TOO_LARGE));
    }

    #[test]
    fn only_a_picture_within_limits_is_left_to_gpui() {
        let image = |format, bytes| Image::from_bytes(format, bytes);
        assert!(decodes_whole(&png(3000, 200)));
        assert!(decodes_whole(&gif(40, 30, 3)));
        assert!(decodes_whole(&svg(r#"width="100" height="50""#)));
        assert!(decodes_whole(&image(
            ImageFormat::Webp,
            playing_webp((64, 64), 5)
        )));
        // What claims more than it may take, in each format.
        let bombs = [
            image(ImageFormat::Png, png_claiming(65_535, 65_535)),
            image(ImageFormat::Png, png_claiming(6000, 4001)),
            image(
                ImageFormat::Gif,
                bare_gif((65_535, 65_535), &[[0, 0, 1, 1]]),
            ),
            image(
                ImageFormat::Gif,
                bare_gif((8, 8), &[[0, 0, 65_535, 65_535]]),
            ),
            image(
                ImageFormat::Gif,
                bare_gif((1024, 1024), &vec![[0, 0, 1, 1]; 65]),
            ),
            image(ImageFormat::Webp, playing_webp((12_000, 12_000), 2)),
            image(ImageFormat::Webp, playing_webp((512, 512), 2000)),
            image(ImageFormat::Png, b"<html>".to_vec()),
        ];
        for bomb in &bombs {
            assert!(
                !decodes_whole(bomb),
                "{:?} {}",
                bomb.format,
                bomb.bytes.len()
            );
        }
        assert!(!decodes_whole(&svg(r#"width="65535" height="65535""#)));
    }

    #[test]
    fn a_large_photo_is_made_smaller_before_it_is_copied() {
        // 18 megapixels without opacity.
        let photo = image::RgbImage::from_fn(6000, 3000, |x, y| {
            image::Rgb([(x / 24) as u8, (y / 12) as u8, ((x + y) / 40) as u8])
        });
        let photo = DynamicImage::ImageRgb8(photo);
        let small = reduced(photo.clone(), 768);
        // By a whole factor, to no less than twice what is asked for.
        assert_eq!((small.width(), small.height()), (2000, 1000));
        let (fast, plain) = (
            shrunk(small, 768).unwrap(),
            shrunk(photo.clone(), 768).unwrap(),
        );
        assert_eq!(fast.dimensions(), (768, 384));
        assert_eq!(fast.dimensions(), plain.dimensions());
        let apart = (fast.iter().zip(plain.iter()))
            .map(|(a, b)| a.abs_diff(*b))
            .max();
        assert!(apart <= Some(2), "{apart:?} levels apart");
        // A gray one too, and nothing else: not a small picture, one with
        // opacity, or one asked for nearly whole.
        let gray = DynamicImage::ImageLuma8(image::GrayImage::new(4100, 4100));
        assert_eq!(reduced(gray, 768).width(), 4100 / 2);
        assert_eq!(reduced(photo.clone(), 2048).width(), 6000);
        let small = DynamicImage::ImageRgb8(image::RgbImage::new(4000, 3000));
        assert_eq!(reduced(small, 96).width(), 4000);
        let clear = DynamicImage::ImageRgba8(RgbaImage::new(4100, 4100));
        assert_eq!(reduced(clear, 96).width(), 4100);
    }

    /// The state of `image`'s decode at `fit`.
    fn decoding(image: &Arc<Image>, fit: Fit) -> &'static str {
        STORE.with(
            |store| match &store.borrow().entries[&(image.id, fit)].state {
                State::Idle => "idle",
                State::Fetching => "fetching",
                State::Decoding(_) => "decoding",
                State::Ready(..) => "ready",
                State::Failed => "failed",
            },
        )
    }

    #[gpui_kit::test]
    fn large_pictures_decode_one_at_a_time(cx: &mut gpui_kit::TestAppContext) {
        cx.update(crate::ui::theme::init);
        // 16.8 megapixels each.
        let large = |shade: u8| {
            let picture = image::GrayImage::from_pixel(4100, 4100, image::Luma([shade]));
            let mut bytes = Vec::new();
            DynamicImage::ImageLuma8(picture)
                .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
                .unwrap();
            Arc::new(Image::from_bytes(ImageFormat::Png, bytes))
        };
        let (first, small) = (large(1), png(40, 30));
        assert!(is_big(&Encoded::Image(first.clone())));
        assert!(!is_big(&Encoded::Image(small.clone())));
        // Another large picture is decoding.
        BIG_TURN.1.try_recv().expect("nothing large decodes yet");
        let turn = Turn;
        let seen = std::rc::Rc::new(RefCell::new(Vec::new()));
        let (sizable, little) = (source(&first, Fit::Tile), source(&small, Fit::Tile));
        let drawn = seen.clone();
        cx.add_window(|_, _| Drawn(sizable, drawn));
        let (_, cx) = cx.add_window_view(|_, _| Drawn(little, seen.clone()));
        cx.run_until_parked();
        assert_eq!(decoding(&first, Fit::Tile), "decoding", "it waits its turn");
        assert_eq!(decoding(&small, Fit::Tile), "ready", "a small one does not");
        drop(turn);
        cx.run_until_parked();
        assert_eq!(decoding(&first, Fit::Tile), "ready");

        // One whose decoder panics gives its turn up all the same.
        let broken = large(2);
        FAILING.set(Some(broken.id));
        let picture = source(&broken, Fit::Tile);
        let (_, cx) = cx.add_window_view(|_, _| Drawn(picture, seen.clone()));
        cx.run_until_parked();
        FAILING.set(None);
        assert_eq!(decoding(&broken, Fit::Tile), "failed");
        BIG_TURN.1.try_recv().expect("the turn is free again");
        drop(Turn);
    }

    // A panic in a decoder, on its way through the window that draws the
    // picture: the picture fails, the app goes on, and no crash is kept to
    // report. The second run, in a process of its own, has the app's panic
    // hook and its log folder.
    #[gpui_kit::test]
    fn a_decoder_that_panics_fails_its_picture_and_is_no_crash(cx: &mut gpui_kit::TestAppContext) {
        const INJECT: &str = "MATTY_TEST_DECODER_PANIC";
        let child = std::env::var_os(INJECT).is_some();
        let _logs = child.then(|| {
            let logs = crate::logging::default_dir();
            let logs = crate::logging::init(logs.as_deref(), Default::default());
            crate::crash::install();
            logs
        });
        let broken = png(40, 30);
        FAILING.set(Some(broken.id));
        assert_eq!(drawn(cx, &broken, Fit::Tile), (0, 0));
        FAILING.set(None);
        assert_eq!(decoded(&broken, Fit::Tile), Decoded::Failed);
        // The next picture decodes as ever.
        assert_eq!(drawn(cx, &png(20, 10), Fit::Tile), (1, 20));
        if child || !cfg!(target_os = "linux") {
            return;
        }
        let state = tempfile::tempdir().unwrap();
        let name = "decoded_images::tests::a_decoder_that_panics_fails_its_picture_and_is_no_crash";
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name])
            .env(INJECT, "1")
            .env("XDG_STATE_HOME", state.path())
            .output()
            .unwrap();
        assert!(child.status.success(), "{child:?}");
        let logs = state.path().join("matty/logs");
        let files: Vec<String> = std::fs::read_dir(&logs)
            .unwrap()
            .flatten()
            .map(|file| file.file_name().to_string_lossy().into_owned())
            .collect();
        assert!(!files.is_empty(), "the app's log is there");
        assert!(
            !files.iter().any(|file| file.starts_with("crash-")),
            "{files:?}"
        );
        for file in &files {
            let logged = std::fs::read_to_string(logs.join(file)).unwrap_or_default();
            assert!(!logged.contains("what Ada sent"), "{logged}");
        }
    }

    #[test]
    fn a_decoder_that_panics_fails_one_picture_only() {
        let thread = std::thread::spawn(|| {
            let failed: Result<(), String> = contained(|| panic!("a decoder's bug"));
            (failed, contained(|| decode(&png(4, 4), 96)).map(|_| ()))
        });
        let (failed, next) = thread.join().expect("the thread goes on");
        assert!(failed.is_err());
        assert_eq!(next, Ok(()));
    }

    /// One picture in every format Matty decodes and can write.
    fn samples() -> Vec<(image::ImageFormat, Vec<u8>)> {
        use image::ImageFormat::*;
        let picture = DynamicImage::ImageRgba8(RgbaImage::from_fn(24, 16, |x, y| {
            image::Rgba([(x * 10) as u8, (y * 15) as u8, (x * y) as u8, 255])
        }));
        let mut samples = Vec::new();
        for format in [Png, Jpeg, WebP, Gif, Bmp, Tiff, Ico, Pnm] {
            let mut bytes = Vec::new();
            let picture = match format {
                Jpeg | Pnm => DynamicImage::ImageRgb8(picture.to_rgb8()),
                _ => picture.clone(),
            };
            if picture
                .write_to(&mut Cursor::new(&mut bytes), format)
                .is_ok()
            {
                samples.push((format, bytes));
            }
        }
        samples
    }

    #[test]
    fn damaged_pictures_fail_to_decode_and_nothing_more() {
        let samples = samples();
        assert!(samples.len() >= 4, "{samples:?}");
        let mut seed = 0x9E37_79B9_7F4A_7C15u64;
        let mut random = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for (format, whole) in &samples {
            assert!(
                decode_bytes(whole, *format, 256, None).is_ok(),
                "{format:?}"
            );
            // Cut anywhere: with its pixels missing it fails, and with only
            // its end missing it may still draw.
            for end in 0..whole.len() {
                let cut = decode_bytes(&whole[..end], *format, 256, None);
                assert!(cut.is_err() || end > 16, "{format:?} cut at {end}");
            }
            // A few bytes changed, the sizes in its header among them: it
            // decodes to something or fails, and does not panic.
            for _ in 0..1500 {
                let mut damaged = whole.clone();
                for _ in 0..1 + random() % 3 {
                    let at = random() as usize % damaged.len().min(64 + random() as usize % 2048);
                    damaged[at] = random() as u8;
                }
                let _ = decode_bytes(&damaged, *format, 256, None);
                // What reads only its size guesses the format itself.
                let _ = filling(Fit::Tile, 384, &damaged);
            }
            // A file that is not what its name or the server says it is.
            for (other, bytes) in &samples {
                if other != format {
                    let _ = decode_bytes(bytes, *format, 256, None);
                }
            }
            let page = b"<!DOCTYPE html><html><body>Not a picture</body></html>";
            assert!(
                decode_bytes(page, *format, 256, None).is_err(),
                "{format:?}"
            );
            assert!(decode_bytes(&[], *format, 256, None).is_err(), "{format:?}");
        }
    }

    #[test]
    fn one_picture_stays_within_its_pixels() {
        // A 24 megapixel photo decodes whole.
        assert_eq!(capped_side(6000, 4000, 8192), 6000);
        // A larger one is scaled down to as many pixels.
        assert_eq!(capped_side(12_000, 8000, 8192), 6000);
        // A long screenshot has few pixels to begin with.
        assert_eq!(capped_side(1200, 8000, 8192), 8192);
        assert_eq!(capped_side(0, 0, 768), 768);
    }

    #[gpui_kit::test]
    fn a_picture_zoomed_in_stays_up_until_a_sharper_one_lands(cx: &mut gpui_kit::TestAppContext) {
        // Wide and low: only its width counts here, and it decodes fast.
        let image = png(4000, 40);
        let shown = source(&image, Fit::Full);
        let key = (image.id, Fit::Full);
        let wanted = || STORE.with(|store| store.borrow().entries[&key].wanted_side(1536));
        let size = || {
            STORE.with(|store| match &store.borrow().entries[&key].state {
                State::Ready(image, bytes) => (image.size(0).width.0, *bytes),
                _ => panic!("the picture left the screen"),
            })
        };
        assert_eq!(wanted(), 1536);
        cx.update(|cx| landed(key, decode(&image, 1536), 1536, cx));
        let (kept, first) = (kept_bytes(), size().1);

        // Zoomed in a little, it at least doubles; far in, it stops.
        draw_at(&shown, 1700.);
        assert_eq!(wanted(), 3072);
        draw_at(&shown, 90_000.);
        assert_eq!(wanted(), ZOOMED_MAX_SIDE);
        let sharper = STORE.with(|store| store.borrow_mut().sharper(key));
        assert!(matches!(sharper, Some(Bytes::Decode(_))));
        assert_eq!(size().0, 1536, "shown while the sharper one decodes");

        cx.update(|cx| landed(key, decode(&image, ZOOMED_MAX_SIDE), ZOOMED_MAX_SIDE, cx));
        let (width, bytes) = size();
        assert_eq!(width, 4000);
        assert_eq!(kept_bytes(), kept - first + bytes);
        STORE.with(|store| {
            let store = store.borrow();
            let entry = &store.entries[&key];
            assert!(entry.whole && !entry.sharpening);
        });

        // A failed attempt leaves what is shown alone.
        cx.update(|cx| landed(key, Err("broken".into()), ZOOMED_MAX_SIDE, cx));
        assert_eq!(size().0, 4000);
        assert_eq!(decoded(&image, Fit::Full), Decoded::Fine);
    }

    #[gpui_kit::test]
    fn the_version_a_picture_replaces_stands_in_for_it(cx: &mut gpui_kit::TestAppContext) {
        let (preview, original) = (png(60, 30), png(120, 60));
        let _ = source(&preview, Fit::Full);
        let _ = source(&original, Fit::Full);
        let key = (original.id, Fit::Full);
        let stand_in = || {
            STORE.with(|store| {
                let image = store.borrow_mut().stand_in(key)?;
                Some(image.size(0).width.0)
            })
        };
        cx.update(|cx| landed((preview.id, Fit::Full), decode(&preview, 1536), 1536, cx));
        assert_eq!(stand_in(), None);
        replaces(&original, &preview);
        assert_eq!(stand_in(), Some(60));
    }

    #[gpui_kit::test]
    fn a_picture_that_will_not_decode_asks_for_its_fallback_once(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        let broken = Arc::new(Image::from_bytes(ImageFormat::Png, b"not a png".to_vec()));
        let asked = std::rc::Rc::new(std::cell::Cell::new(0));
        let counter = asked.clone();
        fallback(
            &broken,
            std::rc::Rc::new(move || counter.set(counter.get() + 1)),
        );
        let _ = source(&broken, Fit::Tile);
        let key = (broken.id, Fit::Tile);
        assert_eq!(decoded(&broken, Fit::Tile), Decoded::Fine);
        cx.update(|cx| landed(key, decode(&broken, Fit::Tile.max_side()), 768, cx));
        assert_eq!(asked.get(), 1);
        assert_eq!(decoded(&broken, Fit::Tile), Decoded::FallingBack);
        // A second failure has nothing more to ask for.
        cx.update(|cx| landed(key, decode(&broken, Fit::Tile.max_side()), 768, cx));
        assert_eq!(asked.get(), 1);
        // Without a fallback, a failure is final.
        let other = Arc::new(Image::from_bytes(ImageFormat::Png, b"nor this".to_vec()));
        let _ = source(&other, Fit::Tile);
        cx.update(|cx| landed((other.id, Fit::Tile), Err("broken".into()), 768, cx));
        assert_eq!(decoded(&other, Fit::Tile), Decoded::Failed);
    }

    #[test]
    fn the_same_image_and_fit_give_the_same_source() {
        let image = png(10, 10);
        let id = |source: ImageSource| match source {
            ImageSource::Custom(load) => Arc::as_ptr(&load) as *const () as usize,
            _ => panic!("expected a custom source"),
        };
        assert_eq!(id(source(&image, Fit::Tile)), id(source(&image, Fit::Tile)));
        assert_ne!(id(source(&image, Fit::Tile)), id(source(&image, Fit::Full)));
    }

    fn ready(store: &mut Store, id: u64, bytes: usize, touched: Instant, image: &Arc<Image>) {
        let key = (id, Fit::Tile);
        store.entries.insert(
            key,
            Entry {
                loader: ImageSource::Render(Arc::new(RenderImage::new(Vec::new()))),
                origin: Origin::Image(Arc::downgrade(image)),
                state: State::Ready(Arc::new(RenderImage::new(Vec::new())), bytes),
                side: 768,
                whole: false,
                drawn_side: 0,
                sharpening: false,
                window: None,
                touched,
                waiting: HashSet::new(),
                views: HashSet::new(),
            },
        );
        store.kept += bytes;
    }

    #[test]
    fn over_budget_the_oldest_unseen_go_first() {
        let image = png(1, 1);
        let mut store = Store::default();
        let start = Instant::now();
        let mb = 1 << 20;
        ready(&mut store, 1, 50 * mb, start, &image);
        ready(
            &mut store,
            2,
            50 * mb,
            start + Duration::from_secs(1),
            &image,
        );
        ready(
            &mut store,
            3,
            50 * mb,
            start + Duration::from_secs(2),
            &image,
        );
        // Drawn after the pass began: on screen, so it stays.
        ready(
            &mut store,
            4,
            50 * mb,
            start + Duration::from_secs(4),
            &image,
        );
        let mark = start + Duration::from_secs(3);
        let (dropped, _) = evict(&mut store, mark, mark);
        assert_eq!(dropped.len(), 3, "down to the low water mark");
        assert_eq!(store.kept, 50 * mb);
        assert!(matches!(
            store.entries[&(4, Fit::Tile)].state,
            State::Ready(..)
        ));
        assert!(matches!(store.entries[&(1, Fit::Tile)].state, State::Idle));
    }

    #[test]
    fn under_budget_only_idle_pictures_go() {
        let image = png(1, 1);
        let mut store = Store::default();
        let start = Instant::now();
        ready(&mut store, 1, 1 << 20, start, &image);
        ready(&mut store, 2, 1 << 20, start + IDLE, &image);
        let now = start + IDLE + Duration::from_secs(1);
        let (dropped, _) = evict(&mut store, now, now);
        assert_eq!(dropped.len(), 1);
        assert!(matches!(store.entries[&(1, Fit::Tile)].state, State::Idle));
        assert!(matches!(
            store.entries[&(2, Fit::Tile)].state,
            State::Ready(..)
        ));
    }

    #[test]
    fn faces_and_emoji_stay_when_idle_until_over_their_budget() {
        let image = png(1, 1);
        let mut store = Store::default();
        let start = Instant::now();
        let icon = |store: &mut Store, id: u64, touched| {
            ready(store, id, ICON_BUDGET / 2, touched, &image);
            let entry = store.entries.remove(&(id, Fit::Tile)).unwrap();
            store.entries.insert((id, Fit::Icon), entry);
        };
        icon(&mut store, 1, start);
        icon(&mut store, 2, start + Duration::from_secs(1));
        let now = start + IDLE * 2;
        assert_eq!(oldest_candidate(&store), None, "nothing to check for");
        assert!(evict(&mut store, now, now).0.is_empty());

        // A third is too many: only the one drawn longest ago goes.
        icon(&mut store, 3, start + Duration::from_secs(2));
        assert_eq!(oldest_candidate(&store), Some(start));
        assert_eq!(evict(&mut store, now, now).0.len(), 1);
        assert!(matches!(store.entries[&(1, Fit::Icon)].state, State::Idle));

        store.pressed = true;
        assert_eq!(evict(&mut store, now, now).0.len(), 2);
        assert_eq!(store.kept, 0);
    }

    #[test]
    fn scaling_down_keeps_the_color_behind_clear_pixels_out() {
        // A white disc's edge on clear black, as emoji are drawn.
        let picture = RgbaImage::from_fn(128, 128, |x, _| {
            image::Rgba(if x < 62 { [255; 4] } else { [0; 4] })
        });
        let small = shrunk(picture.into(), 80).unwrap();
        let edge = small.pixels().filter(|p| (1..255).contains(&p[3]));
        assert!(edge.clone().count() > 0);
        assert!(edge.clone().all(|p| p[0] >= 250), "no dark fringe");
    }

    #[test]
    fn under_memory_pressure_every_picture_off_screen_goes() {
        let image = png(1, 1);
        let mut store = Store::default();
        let start = Instant::now();
        ready(&mut store, 1, 1 << 20, start, &image);
        ready(
            &mut store,
            2,
            1 << 20,
            start + Duration::from_secs(2),
            &image,
        );
        store.pressed = true;
        // Picture 2 was drawn after the pass began: it is on screen.
        let mark = start + Duration::from_secs(1);
        let (dropped, _) = evict(&mut store, mark, mark);
        assert_eq!(dropped.len(), 1);
        assert!(matches!(store.entries[&(1, Fit::Tile)].state, State::Idle));
        assert!(matches!(
            store.entries[&(2, Fit::Tile)].state,
            State::Ready(..)
        ));
    }

    #[test]
    fn held_pictures_hand_out_handles_without_bytes() {
        let image = png(20, 20);
        let handle = hold(image.clone(), std::rc::Rc::new(|| {}));
        assert!(handle.bytes.is_empty());
        assert_eq!((handle.id, handle.format), (image.id, image.format));
        assert_eq!(bytes(&handle).unwrap().bytes, image.bytes);
    }

    #[test]
    fn held_bytes_stay_within_their_budget_oldest_out_first() {
        let mut store = Store::default();
        let big = |n: u8| {
            Arc::new(Image::from_bytes(
                ImageFormat::Png,
                vec![n; ENCODED_BUDGET / 3 + 1],
            ))
        };
        let (a, b, c) = (big(1), big(2), big(3));
        store.hold(a.clone());
        store.hold(b.clone());
        // Using `a` makes `b` the oldest.
        assert!(store.held_bytes(a.id).is_some());
        store.hold(c.clone());
        assert!(store.held_size <= ENCODED_BUDGET);
        assert!(store.held_bytes(b.id).is_none());
        assert!(store.held_bytes(a.id).is_some());
        assert!(store.held_bytes(c.id).is_some());
    }

    #[test]
    fn a_picture_never_drawn_can_ask_for_bytes_let_go_when_idle() {
        let again = || -> Refetch { std::rc::Rc::new(|| {}) };
        let picture = |n: u32| {
            let bytes = n.to_le_bytes().to_vec();
            Arc::new(Image::from_bytes(ImageFormat::Png, bytes))
        };
        let first = hold(picture(0), again());
        assert!(Arc::ptr_eq(&first, &hold(picture(0), again())));
        STORE.with(|store| {
            let mut store = store.borrow_mut();
            let now = Instant::now();
            let later = now + ENCODED_IDLE * 2;
            assert!(store.drop_idle_bytes(now), "just used");
            ready(&mut store, first.id, 1, now, &first);
            assert!(!store.drop_idle_bytes(later), "nothing to wake up for");
            assert!(store.held.contains_key(&first.id), "still decoded");
            store.entries.clear();
            store.drop_idle_bytes(later);
            assert!(store.held.is_empty());
            assert_eq!(store.held_size, 0);
        });
        // Many more come and go; only what a post still holds stays known.
        for n in 1..=2000 {
            hold(picture(n), again());
            STORE.with(|store| {
                let later = Instant::now() + ENCODED_IDLE;
                store.borrow_mut().drop_idle_bytes(later);
            });
        }
        STORE.with(|store| {
            let store = store.borrow();
            assert!(store.refetch.contains_key(&first.id));
            assert!(store.refetch.len() <= 1025);
        });
    }

    #[test]
    fn bytes_asked_for_again_wake_who_waits() {
        let mut store = Store::default();
        let image = png(2, 2);
        let (woken, wake) = async_channel::bounded(1);
        store.awaited.insert(image.id, woken);
        store.hold(image).unwrap().try_send(()).unwrap();
        assert!(wake.try_recv().is_ok());
        assert!(store.awaited.is_empty());
    }

    #[gpui_kit::test]
    fn bytes_that_do_not_come_are_asked_for_again(cx: &mut gpui_kit::TestAppContext) {
        let image = png(2, 2);
        let key = (image.id, Fit::Tile);
        let _ = source(&image, Fit::Tile);
        let (woken, wake) = async_channel::bounded(1);
        STORE.with(|store| {
            let mut store = store.borrow_mut();
            store.entries.get_mut(&key).unwrap().state = State::Fetching;
            store.awaited.insert(image.id, woken);
        });
        let waits = || {
            STORE.with(|store| {
                let store = store.borrow();
                matches!(store.entries[&key].state, State::Fetching)
                    && store.awaited.contains_key(&image.id)
            })
        };
        cx.update(|cx| fetch(image.id, std::rc::Rc::new(|| {}), wake, cx));
        cx.run_until_parked();
        assert!(waits());
        cx.executor().advance_clock(Duration::from_secs(60));
        cx.run_until_parked();
        assert!(!waits());
    }

    #[test]
    fn pictures_long_gone_leave_nothing_behind() {
        let mut store = Store::default();
        for id in 0..2000 {
            store
                .refetch
                .insert(id, (Weak::new(), std::rc::Rc::new(|| {})));
            store.fallback.insert(id, std::rc::Rc::new(|| {}));
            store.replaced.insert(id, id + 1);
            store.fell_back.insert(id);
        }
        store.hold(png(2, 2));
        assert!(store.fallback.is_empty());
        assert!(store.replaced.is_empty());
        assert!(store.fell_back.is_empty());
    }

    #[test]
    fn entries_whose_bytes_are_gone_are_forgotten_once_let_go() {
        let mut store = Store::default();
        let start = Instant::now();
        {
            let image = png(1, 1);
            ready(&mut store, 1, 1 << 20, start, &image);
        }
        let now = start + IDLE;
        evict(&mut store, now, now);
        assert!(store.entries.is_empty());
    }

    #[gpui_kit::test]
    fn a_file_on_this_computer_decodes_small_and_is_let_go(cx: &mut gpui_kit::TestAppContext) {
        let folder = tempfile::tempdir().unwrap();
        // The content says the format, whatever the name.
        let path = folder.path().join("photo.jpg");
        std::fs::write(&path, &png(1200, 900).bytes).unwrap();
        let shown = file_source(&path, Fit::Chip);
        let entries = || STORE.with(|store| store.borrow().entries.len());
        let key = STORE.with(|store| *store.borrow().entries.keys().next().unwrap());

        let picture = decode_file(&path, Fit::Chip, Fit::Chip.max_side());
        cx.update(|cx| landed(key, picture, Fit::Chip.max_side(), cx));
        assert_eq!(kept_bytes(), 256 * 192 * 4);

        let let_go = || {
            let later = Instant::now() + IDLE;
            STORE.with(|store| evict(&mut store.borrow_mut(), later, later).0.len())
        };
        assert_eq!(let_go(), 1);
        assert_eq!(kept_bytes(), 0);
        assert_eq!(entries(), 1, "a view may still draw it");

        let decode_again = |cx: &mut gpui_kit::TestAppContext| {
            let picture = decode_file(&path, Fit::Chip, Fit::Chip.max_side());
            cx.update(|cx| landed(key, picture, Fit::Chip.max_side(), cx));
        };
        decode_again(cx);
        file_attached(&path);
        let state = || {
            STORE.with(|store| {
                let entry = &store.borrow().entries[&key];
                (matches!(entry.state, State::Ready(..)), entry.side)
            })
        };
        assert_eq!(
            state(),
            (true, 0),
            "attached again, it is read again and shown meanwhile"
        );
        std::fs::write(&path, b"no longer a picture").unwrap();
        decode_again(cx);
        assert_eq!(state(), (false, 0), "what the file was is not shown");
        assert_eq!(kept_bytes(), 0);

        std::fs::write(&path, &png(1200, 900).bytes).unwrap();
        file_attached(&path);
        decode_again(cx);
        assert!(state().0);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(let_go(), 0, "it could not come back");
        std::fs::write(&path, b"back").unwrap();
        drop(shown);
        let_go();
        assert_eq!(entries(), 0);

        assert!(
            decode_file(folder.path(), Fit::Chip, 256).is_err(),
            "not a file"
        );
    }

    #[test]
    fn a_long_picture_fills_its_thumbnail_sharply() {
        let decoded = |width, height| {
            let side = Fit::Chip.max_side();
            let image = png(width, height);
            let size = decode(&image, filling(Fit::Chip, side, &image.bytes))
                .unwrap()
                .size(0);
            (size.width.0, size.height.0)
        };
        assert_eq!(decoded(1200, 900), (256, 192));
        // Drawn 64 points wide, which is 128 pixels on a 2x screen.
        assert_eq!(decoded(1000, 8000), (128, 1024));
        assert_eq!(decoded(8000, 1000), (1024, 128));
        // Too long to be worth it.
        assert_eq!(decoded(10, 8000).1, Fit::Inline.max_side() as i32);

        // A tile that a list draws as a square of 64 points on a 1x screen.
        let tile = |width, height| filling(Fit::Tile, 384, &png(width, height).bytes);
        assert_eq!(tile(1600, 900), 384);
        assert_eq!(tile(1000, 4000), 612);
        assert_eq!(tile(1000, 8000), 768, "as on a 2x screen");
        let long = png(1000, 8000);
        assert_eq!(filling(Fit::Tile, 1536, &long.bytes), 1536);
    }

    #[test]
    fn idle_checks_sleep_until_a_picture_leaves_its_window() {
        let mut store = Store::default();
        let image = png(1, 1);
        let start = Instant::now();
        let main = WindowId::from(1);
        let popout = WindowId::from(2);
        ready(&mut store, 1, 100, start, &image);
        store.entries.get_mut(&(1, Fit::Tile)).unwrap().window = Some(main);
        store.drawn.insert(main, start);
        store.drawn.insert(popout, start + IDLE);
        assert_eq!(oldest_candidate(&store), None, "another window redrew");
        store.drawn.insert(main, start + IDLE);
        assert_eq!(oldest_candidate(&store), Some(start), "scrolled away");
        store.drawn.remove(&main);
        assert_eq!(oldest_candidate(&store), Some(start), "window closed");
    }
}
