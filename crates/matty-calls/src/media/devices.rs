//! The computer's microphones and speakers: which there are, which a call
//! uses, and streams on them.

use std::{
    sync::{
        Arc, Weak,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::Sender,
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

/// Lists the devices without opening one.
pub(super) fn devices() -> Result<Devices, DeviceError> {
    let host = cpal::default_host();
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
    pub(super) fn find(host: &cpal::Host, audio: &Audio) -> Self {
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
            microphone: chosen(microphone).or_else(|| id(host.default_input_device())),
            speakers: chosen(speaker).or_else(|| id(host.default_output_device())),
        }
    }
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
            let mut host = cpal::default_host();
            loop {
                thread::park_timeout(LOOK);
                if alive.strong_count() == 0 {
                    return;
                }
                let audio = audio
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .clone();
                let mut now = Wanted::find(&host, &audio);
                // Nothing there can mean that the sound server stopped, and
                // ALSA that there was none: look afresh.
                if now == Wanted::default() || host.id().name() == "ALSA" {
                    host = cpal::default_host();
                    now = Wanted::find(&host, &audio);
                }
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
    /// The most samples the device has moved at once.
    most: AtomicUsize,
    /// How often it has moved some.
    turns: AtomicUsize,
    worker: thread::Thread,
}

impl Shared {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            broken: AtomicBool::new(false),
            most: AtomicUsize::new(0),
            turns: AtomicUsize::new(0),
            worker: thread::current(),
        })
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

impl Speakers {
    pub(super) fn open(host: &cpal::Host, id: &DeviceId) -> Result<Self, cpal::Error> {
        let device = host
            .device_by_id(id)
            .or_else(|| host.default_output_device())
            .ok_or(ErrorKind::DeviceNotAvailable)?;
        let config = device.default_output_config()?;
        let rate = config.sample_rate();
        let (ring, samples) = RingBuffer::new(rate as usize);
        let shared = Shared::new();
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

    pub(super) fn broken(&mut self) -> bool {
        self.turns.over(&self.shared)
    }

    /// Whether the device could ask for more than is ready: what it takes
    /// at once and 10 ms on top, for the time the sound thread needs.
    pub(super) fn wants_more(&self) -> bool {
        let capacity = self.ring.buffer().capacity();
        let ready = capacity - self.ring.slots();
        let step = self.rate as usize / 100;
        let wanted = self.shared.most.load(Ordering::Relaxed) + step;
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
                self.shared.most.fetch_max(asked, Ordering::Relaxed);
                for frame in out.chunks_mut(self.channels) {
                    frame.fill(T::from_sample(self.samples.pop().unwrap_or(0.0)));
                }
                self.shared.turns.fetch_add(1, Ordering::Relaxed);
                self.shared.worker.unpark();
            },
            error,
            None,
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

impl Microphone {
    pub(super) fn open(host: &cpal::Host, id: &DeviceId) -> Result<Self, cpal::Error> {
        let device = host
            .device_by_id(id)
            .or_else(|| host.default_input_device())
            .ok_or(ErrorKind::DeviceNotAvailable)?;
        let config = device.default_input_config()?;
        let rate = config.sample_rate();
        let (samples, ring) = RingBuffer::new(rate as usize);
        let shared = Shared::new();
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

    pub(super) fn broken(&mut self) -> bool {
        self.turns.over(&self.shared)
    }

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
                    let sum: f32 = frame.iter().map(|sample| f32::from_sample(*sample)).sum();
                    // Full only when the sound thread is a second behind.
                    let _ = self.samples.push(sum / frame.len() as f32);
                }
                self.shared.turns.fetch_add(1, Ordering::Relaxed);
                self.shared.worker.unpark();
            },
            error,
            None,
        )
    }
}
