//! The computer's microphones and speakers: which there are, which a call
//! uses, and streams on them.

use std::{
    sync::{
        Arc, Weak,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{Receiver, Sender, TryRecvError, channel},
    },
    thread,
    time::{Duration, Instant},
};

use cpal::{
    BufferSize, DeviceId, ErrorKind, FromSample, I24, Sample, SampleFormat, SizedSample,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use rtrb::{Consumer, Producer, RingBuffer};

use super::{Audio, Device, DeviceError, Devices};

/// How often to look whether the devices a call should use are others: the
/// system's default changed, or the chosen ones were plugged in or out.
const LOOK: Duration = Duration::from_secs(3);

/// A stream that has moved no sound for this long is dead, even if the system
/// does not say so: PulseAudio's client says nothing when the server ends.
const DEAD: Duration = Duration::from_secs(5);

/// Before trying again a device that would not open.
const RETRY: Duration = Duration::from_secs(3);

/// A device that takes longer than this to open is as good as missing.
const LATE: Duration = Duration::from_secs(8);

/// How long the system may take over one step of opening a stream.
const PATIENCE: Duration = Duration::from_secs(5);

/// The system's sound.
#[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
fn host() -> cpal::Host {
    cpal::default_host()
}

/// The system's sound: one connection to its server for as long as that
/// runs, since the library leaves a thread behind for each it closes.
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
fn host() -> Arc<cpal::Host> {
    static HOST: std::sync::Mutex<Option<Arc<cpal::Host>>> = std::sync::Mutex::new(None);
    let known = || {
        HOST.lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    };
    let last = known().clone();
    if let Some(host) = last
        // ALSA stands in while there is no server.
        && host.id() != cpal::HostId::Alsa
        && host.devices().is_ok()
    {
        return host;
    }
    let host = Arc::new(cpal::default_host());
    *known() = Some(host.clone());
    host
}

/// Lists the devices without opening one.
pub(super) fn devices() -> Result<Devices, DeviceError> {
    let host = host();
    let all = host.devices().map_err(|error| {
        tracing::warn!(%error, "could not list the sound devices");
        DeviceError::Unavailable
    })?;
    let mut found = Devices::default();
    for device in all {
        let (Ok(id), Ok(description)) = (device.id(), device.description()) else {
            continue;
        };
        if passes_over(&id) {
            continue;
        }
        let named = Device {
            id: id.to_string(),
            name: description.name().to_owned(),
        };
        let add = |list: &mut Vec<Device>| {
            if !list.iter().any(|other| other.id == named.id) {
                list.push(named.clone());
            }
        };
        if device.supports_input() {
            add(&mut found.microphones);
        }
        if device.supports_output() {
            add(&mut found.speakers);
        }
    }
    Ok(found)
}

/// Whether a device is one nobody would pick. PulseAudio lists what each
/// speaker plays as a microphone. ALSA, used where there is no PulseAudio or
/// PipeWire, lists every way of opening a card: its default one is enough.
fn passes_over(id: &DeviceId) -> bool {
    match id.host().name() {
        "PulseAudio" => id.id().ends_with(".monitor"),
        "ALSA" => id.id() != "default" && !id.id().starts_with("sysdefault:"),
        _ => false,
    }
}

/// The devices a call should use now. `None` where there is none.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Wanted {
    pub(super) microphone: Option<DeviceId>,
    pub(super) speakers: Option<DeviceId>,
}

impl Wanted {
    /// What `audio` asks for, and the system's default for what is not
    /// chosen or not there.
    pub(super) fn find(audio: &Audio) -> Self {
        let host = host();
        let (microphone, speaker) = match audio {
            Audio::Chosen {
                microphone,
                speaker,
            } => (microphone.as_deref(), speaker.as_deref()),
            Audio::System | Audio::Synthetic => (None, None),
        };
        let chosen = |id: Option<&str>| {
            let id: DeviceId = id?.parse().ok()?;
            host.device_by_id(&id).map(|_| id)
        };
        let id = |device: Option<cpal::Device>| device?.id().ok();
        Self {
            microphone: chosen(microphone)
                .or_else(|| for_calls(true))
                .or_else(|| id(host.default_input_device())),
            speakers: chosen(speaker)
                .or_else(|| for_calls(false))
                .or_else(|| id(host.default_output_device())),
        }
    }
}

/// The device the system keeps for calls, on Windows: its "default
/// communication device", often a headset while music plays elsewhere.
#[cfg(windows)]
#[allow(unsafe_code)]
fn for_calls(records: bool) -> Option<DeviceId> {
    use windows::Win32::{
        Media::Audio::{
            IMMDeviceEnumerator, MMDeviceEnumerator, eCapture, eCommunications, eRender,
        },
        System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree},
    };
    let flow = if records { eCapture } else { eRender };
    // SAFETY: `cpal`'s host, which every caller has made, started COM on this
    // thread, and without it the first call fails. The id is freed once, after
    // it was copied.
    unsafe {
        let all: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let device = all.GetDefaultAudioEndpoint(flow, eCommunications).ok()?;
        let id = device.GetId().ok()?;
        let copy = id.to_string();
        CoTaskMemFree(Some(id.0.cast()));
        Some(DeviceId::new(cpal::HostId::Wasapi, copy.ok()?))
    }
}

/// The device the system keeps for calls: only Windows has one.
#[cfg(not(windows))]
const fn for_calls(_records: bool) -> Option<DeviceId> {
    None
}

/// Tells `found` each time the devices to use change, on a thread of its own
/// because the system can take a while to say. It ends with what `alive`
/// points at; unparked, it looks at once.
pub(super) fn watch(
    audio: Arc<std::sync::Mutex<Audio>>,
    mut known: Wanted,
    alive: Weak<()>,
    found: Sender<Wanted>,
    sound: thread::Thread,
) -> std::io::Result<thread::Thread> {
    let watching = thread::Builder::new()
        .name("matty-call-devices".into())
        .spawn(move || {
            loop {
                thread::park_timeout(LOOK);
                if alive.strong_count() == 0 {
                    return;
                }
                let audio = audio
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .clone();
                let now = Wanted::find(&audio);
                if now != known {
                    known.clone_from(&now);
                    if found.send(now).is_err() {
                        return;
                    }
                    sound.unpark();
                }
            }
        })?;
    Ok(watching.thread().clone())
}

/// The turns of a stream when they last changed.
struct Turns {
    seen: usize,
    at: Instant,
}

impl Turns {
    fn new() -> Self {
        Self {
            seen: 0,
            at: Instant::now(),
        }
    }

    /// Whether the stream has to be opened again.
    fn over(&mut self, shared: &Shared) -> bool {
        let turns = shared.turns.load(Ordering::Relaxed);
        if turns != self.seen {
            *self = Self {
                seen: turns,
                at: Instant::now(),
            };
        }
        shared.broken.load(Ordering::Relaxed) || self.at.elapsed() > DEAD
    }
}

/// What both directions of a stream share.
struct Shared {
    /// The device is gone or has to be opened again.
    broken: AtomicBool,
    /// The most samples the device has moved at once lately.
    most: AtomicUsize,
    /// How often it has moved some.
    turns: AtomicUsize,
    worker: thread::Thread,
}

impl Shared {
    /// `worker` is woken for each block of samples.
    fn new(worker: thread::Thread) -> Arc<Self> {
        Arc::new(Self {
            broken: AtomicBool::new(false),
            most: AtomicUsize::new(0),
            turns: AtomicUsize::new(0),
            worker,
        })
    }

    /// The device moved `samples`. One large block, as after a stall, is
    /// forgotten in a few seconds: what is kept ready for the next one is
    /// heard as delay.
    fn moved(&self, samples: usize) {
        let most = self.most.load(Ordering::Relaxed);
        let fading = most - most.div_ceil(128);
        self.most.store(samples.max(fading), Ordering::Relaxed);
        self.turns.fetch_add(1, Ordering::Relaxed);
        self.worker.unpark();
    }

    fn error(self: &Arc<Self>) -> impl FnMut(cpal::Error) + Send + 'static {
        let shared = self.clone();
        move |error| match error.kind() {
            ErrorKind::DeviceChanged | ErrorKind::RealtimeDenied | ErrorKind::Xrun => {
                tracing::debug!(%error, "a call's sound device");
            }
            _ => {
                tracing::warn!(%error, "a call's sound device stopped");
                shared.broken.store(true, Ordering::Relaxed);
                shared.worker.unpark();
            }
        }
    }
}

/// A stream that a [`Slot`] keeps open.
pub(super) trait Opens: Sized + Send + 'static {
    /// Opens the device, which wakes `worker`.
    fn open(id: &DeviceId, worker: thread::Thread) -> Result<Self, cpal::Error>;
    /// Whether it has to be opened again.
    fn broken(&mut self) -> bool;
}

/// A device that is open, being opened, or tried again in a while.
///
/// Opening and closing one can take seconds, with a Bluetooth headset, or
/// never end, with a sound server that hangs. So each happens on a thread of
/// its own, and the sound thread goes on with the other device meanwhile.
pub(super) struct Slot<T> {
    pub(super) stream: Option<T>,
    opening: Option<Opening<T>>,
    /// Not before this: it did not open a moment ago.
    from: Option<Instant>,
    /// How many times in a row it took too long, each still waiting on a
    /// thread.
    late: u32,
    /// The threads still opening a device, wanted or not.
    waiting: Arc<AtomicUsize>,
}

/// So many threads wait for a device that hangs; the last is waited for
/// until it opens.
const STUCK: u32 = 3;

struct Opening<T> {
    done: Receiver<Result<T, cpal::Error>>,
    since: Instant,
    /// It was said that this takes too long.
    late: bool,
}

impl<T> Default for Slot<T> {
    fn default() -> Self {
        Self {
            stream: None,
            opening: None,
            from: None,
            late: 0,
            waiting: Arc::default(),
        }
    }
}

impl<T: Opens> Slot<T> {
    /// Whether it may still open.
    pub(super) const fn opening(&self) -> bool {
        self.opening.is_some()
    }

    /// Closes the device, and forgets one that is being opened: it closes
    /// as soon as it is open.
    pub(super) fn clear(&mut self) {
        self.opening = None;
        self.from = None;
        if let Some(stream) = self.stream.take() {
            let closing = thread::Builder::new().name("matty-call-close".into());
            let _ = closing.spawn(move || drop(stream));
        }
    }

    /// Opens `wanted` unless it is open. Says when it opened, and when it
    /// failed or takes long, after which it goes on trying.
    pub(super) fn tend(&mut self, wanted: Option<&DeviceId>) -> Option<Result<(), ErrorKind>> {
        if self.stream.as_mut().is_some_and(T::broken) {
            self.clear();
            self.from = Some(Instant::now() + RETRY / 10);
        }
        if let Some(opening) = &mut self.opening {
            let done = match opening.done.try_recv() {
                Ok(done) => done,
                Err(TryRecvError::Disconnected) => Err(ErrorKind::BackendError.into()),
                Err(TryRecvError::Empty) => {
                    if opening.late || opening.since.elapsed() <= LATE {
                        return None;
                    }
                    opening.late = true;
                    tracing::warn!("a call's sound device takes long to open");
                    self.late += 1;
                    if self.late < STUCK {
                        // What it asks may be gone, while another try works.
                        self.opening = None;
                        self.from = Some(Instant::now() + RETRY);
                    }
                    return Some(Err(ErrorKind::BackendError));
                }
            };
            self.opening = None;
            return Some(match done {
                Ok(stream) => {
                    self.stream = Some(stream);
                    self.late = 0;
                    Ok(())
                }
                Err(error) => {
                    tracing::warn!(%error, "could not open a call's sound device");
                    self.from = Some(Instant::now() + RETRY);
                    Err(error.kind())
                }
            });
        }
        if self.stream.is_none() && self.from.is_none_or(|from| from <= Instant::now()) {
            let id = wanted?.clone();
            // Forgetting one that hangs leaves its thread waiting. Muting and
            // unmuting must not add another each time.
            if self.waiting.load(Ordering::Relaxed) >= STUCK as usize {
                return None;
            }
            self.waiting.fetch_add(1, Ordering::Relaxed);
            let waiting = self.waiting.clone();
            let worker = thread::current();
            let (opened, done) = channel();
            self.opening = Some(Opening {
                done,
                since: Instant::now(),
                late: false,
            });
            let opening = thread::Builder::new().name("matty-call-open".into());
            let _ = opening.spawn(move || {
                let stream = T::open(&id, worker.clone());
                waiting.fetch_sub(1, Ordering::Relaxed);
                // Nobody waits any more: it closes here.
                let _ = opened.send(stream);
                worker.unpark();
            });
        }
        None
    }
}

/// `config` with a short buffer where the default is one for music.
fn quick(device: &cpal::Device, config: &cpal::SupportedStreamConfig) -> cpal::StreamConfig {
    let mut quick = config.config();
    #[cfg(any(
        target_os = "linux",
        target_os = "dragonfly",
        target_os = "freebsd",
        target_os = "netbsd"
    ))]
    if device
        .id()
        .is_ok_and(|id| id.host() == cpal::HostId::PulseAudio)
    {
        quick.buffer_size = BufferSize::Fixed(config.sample_rate() / 50);
    }
    let _ = (device, &mut quick, BufferSize::Default);
    quick
}

/// Calls `$on.stream::<T>` with the sample type a device has.
macro_rules! typed {
    ($format:expr, $on:expr, $device:expr, $config:expr) => {
        match $format {
            SampleFormat::F32 => $on.stream::<f32>($device, $config),
            SampleFormat::I16 => $on.stream::<i16>($device, $config),
            SampleFormat::I24 => $on.stream::<I24>($device, $config),
            SampleFormat::I32 => $on.stream::<i32>($device, $config),
            SampleFormat::U8 => $on.stream::<u8>($device, $config),
            SampleFormat::U16 => $on.stream::<u16>($device, $config),
            SampleFormat::I8 => $on.stream::<i8>($device, $config),
            SampleFormat::F64 => $on.stream::<f64>($device, $config),
            _ => Err(ErrorKind::UnsupportedConfig.into()),
        }
    };
}

/// Open speakers. They unpark the thread that opened them when they took
/// samples.
pub(super) struct Speakers {
    ring: Producer<f32>,
    /// Samples per second.
    pub(super) rate: u32,
    shared: Arc<Shared>,
    turns: Turns,
    _stream: cpal::Stream,
}

impl Opens for Speakers {
    fn open(id: &DeviceId, worker: thread::Thread) -> Result<Self, cpal::Error> {
        let host = host();
        let device = host
            .device_by_id(id)
            .or_else(|| host.default_output_device())
            .ok_or(ErrorKind::DeviceNotAvailable)?;
        let config = device.default_output_config()?;
        let rate = config.sample_rate();
        let (ring, samples) = RingBuffer::new(rate as usize);
        let shared = Shared::new(worker);
        let play = Play {
            samples,
            shared: shared.clone(),
            channels: usize::from(config.channels()).max(1),
        };
        let format = config.sample_format();
        let stream = typed!(format, play, &device, quick(&device, &config))?;
        stream.play()?;
        Ok(Self {
            ring,
            rate,
            shared,
            turns: Turns::new(),
            _stream: stream,
        })
    }

    fn broken(&mut self) -> bool {
        self.turns.over(&self.shared)
    }
}

impl Speakers {
    /// Whether the device could ask for more than is ready: what it takes
    /// at once and 20 ms on top, for the time the sound thread needs and may
    /// have to wait for a busy processor.
    pub(super) fn wants_more(&self) -> bool {
        let capacity = self.ring.buffer().capacity();
        let ready = capacity - self.ring.slots();
        let step = self.rate as usize / 100;
        let wanted = self.shared.most.load(Ordering::Relaxed) + 2 * step;
        ready < wanted.min(capacity.saturating_sub(step))
    }

    pub(super) fn push(&mut self, samples: &[f32]) {
        let _ = self.ring.push_partial_slice(samples);
    }
}

/// What the speakers' callback holds. It may not wait or allocate.
struct Play {
    samples: Consumer<f32>,
    shared: Arc<Shared>,
    channels: usize,
}

impl Play {
    fn stream<T: SizedSample + FromSample<f32>>(
        mut self,
        device: &cpal::Device,
        config: cpal::StreamConfig,
    ) -> Result<cpal::Stream, cpal::Error> {
        let error = self.shared.error();
        device.build_output_stream(
            config,
            move |out: &mut [T], _| {
                let asked = out.len() / self.channels;
                for frame in out.chunks_mut(self.channels) {
                    frame.fill(T::from_sample(self.samples.pop().unwrap_or(0.0)));
                }
                self.shared.moved(asked);
            },
            error,
            Some(PATIENCE),
        )
    }
}

/// An open microphone. It unparks the thread that opened it when it heard
/// something.
pub(super) struct Microphone {
    ring: Consumer<f32>,
    /// Samples per second.
    pub(super) rate: u32,
    shared: Arc<Shared>,
    turns: Turns,
    _stream: cpal::Stream,
}

impl Opens for Microphone {
    fn open(id: &DeviceId, worker: thread::Thread) -> Result<Self, cpal::Error> {
        let host = host();
        let device = host
            .device_by_id(id)
            .or_else(|| host.default_input_device())
            .ok_or(ErrorKind::DeviceNotAvailable)?;
        let config = device.default_input_config()?;
        let rate = config.sample_rate();
        let (samples, ring) = RingBuffer::new(rate as usize);
        let shared = Shared::new(worker);
        let record = Record {
            samples,
            shared: shared.clone(),
            channels: usize::from(config.channels()).max(1),
        };
        let format = config.sample_format();
        let stream = typed!(format, record, &device, quick(&device, &config))?;
        stream.play()?;
        Ok(Self {
            ring,
            rate,
            shared,
            turns: Turns::new(),
            _stream: stream,
        })
    }

    fn broken(&mut self) -> bool {
        self.turns.over(&self.shared)
    }
}

impl Microphone {
    /// Fills `out` with the next samples, or returns false when there are
    /// not that many yet.
    pub(super) fn pop(&mut self, out: &mut [f32]) -> bool {
        self.ring.pop_entire_slice(out).is_ok()
    }
}

/// What the microphone's callback holds. It may not wait or allocate.
struct Record {
    samples: Producer<f32>,
    shared: Arc<Shared>,
    channels: usize,
}

impl Record {
    fn stream<T: SizedSample>(
        mut self,
        device: &cpal::Device,
        config: cpal::StreamConfig,
    ) -> Result<cpal::Stream, cpal::Error>
    where
        f32: FromSample<T>,
    {
        let error = self.shared.error();
        device.build_input_stream(
            config,
            move |heard: &[T], _| {
                for frame in heard.chunks(self.channels) {
                    // Of a studio's many inputs, the others are only noise.
                    let used = &frame[..frame.len().min(2)];
                    let sum: f32 = used.iter().map(|sample| f32::from_sample(*sample)).sum();
                    // Full only when the sound thread is a second behind.
                    let _ = self.samples.push(sum / used.len() as f32);
                }
                self.shared.moved(heard.len() / self.channels);
            },
            error,
            Some(PATIENCE),
        )
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    /// A device named after what it does.
    struct Fake;

    impl Opens for Fake {
        fn open(id: &DeviceId, _worker: thread::Thread) -> Result<Self, cpal::Error> {
            match id.id() {
                "hangs" => loop {
                    thread::park();
                },
                "gone" => Err(ErrorKind::DeviceNotAvailable.into()),
                _ => Ok(Self),
            }
        }
        fn broken(&mut self) -> bool {
            false
        }
    }

    fn told(slot: &mut Slot<Fake>, id: &str) -> Option<Result<(), ErrorKind>> {
        let id = DeviceId::new(cpal::default_host().id(), id);
        let until = Instant::now() + Duration::from_secs(1);
        loop {
            let told = slot.tend(Some(&id));
            if told.is_some() || Instant::now() > until {
                return told;
            }
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_device_that_hangs_holds_nothing_up() {
        let mut slot = Slot::<Fake>::default();
        assert_eq!(told(&mut slot, "hangs"), None);
        assert!(slot.opening());
        // Another is chosen instead.
        slot.clear();
        assert_eq!(told(&mut slot, "works"), Some(Ok(())));
        assert!(slot.stream.is_some());
        slot.clear();
        let gone = Some(Err(ErrorKind::DeviceNotAvailable));
        assert_eq!(told(&mut slot, "gone"), gone);
        assert_eq!(told(&mut slot, "works"), None, "not again at once");
    }

    /// Muting closes the microphone and unmuting opens it: with a sound
    /// server that hangs, each time must not leave one more thread behind.
    #[test]
    fn a_device_that_hangs_is_waited_for_by_few_threads() {
        let mut slot = Slot::<Fake>::default();
        for _ in 0..10 {
            assert_eq!(told(&mut slot, "hangs"), None);
            slot.clear();
        }
        assert_eq!(slot.waiting.load(Ordering::Relaxed), STUCK as usize);
    }

    #[test]
    fn one_large_block_does_not_delay_the_rest_of_the_call() {
        let shared = Shared::new(thread::current());
        shared.moved(4_800);
        for _ in 0..500 {
            shared.moved(480);
        }
        assert_eq!(shared.most.load(Ordering::Relaxed), 480);
    }
}
