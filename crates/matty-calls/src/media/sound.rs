//! What happens to the sound between the devices and the network: echo and
//! noise taken out, everyone mixed, the user's voice encoded.
//!
//! One thread does all of it in steps of 10 ms. The devices' callbacks only
//! copy samples into or out of a ring buffer and wake it: they run on a
//! thread that must never wait.

use std::{
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, Sender, TryRecvError, channel},
    },
    thread,
    time::{Duration, Instant},
};

use cpal::ErrorKind;
use sonora::{
    AudioProcessing, StreamConfig,
    config::{AdaptiveDigital, EchoCanceller, GainController2, HighPassFilter, NoiseSuppression},
};
use tokio::sync::mpsc::UnboundedSender;

use super::{
    Audio, FRAME, MediaError, MediaEvent, PACKET, RATE,
    devices::{self, Speakers, Wanted},
    voices::Voices,
};
use crate::{call::Microphone, speech::Loudness};

/// Bits per second of the user's voice: Opus is clear for speech from 24.
const BITRATE: u32 = 32_000;
/// The longest Opus packet asked for.
const MAX_PACKET: usize = 1_000;
/// Before trying again a device that would not open.
const RETRY: Duration = Duration::from_secs(3);

/// 20 ms of the user's voice, encoded.
pub(super) struct Packet {
    pub(super) opus: Vec<u8>,
    /// How loud it is, in decibels below the loudest: -127 to 0.
    pub(super) level: i8,
}

/// What the sound thread shares with the rest of the call.
#[derive(Default)]
pub(super) struct Heard {
    pub(super) loudness: Mutex<Loudness>,
    /// The microphone gave something other than pure silence.
    pub(super) sound: AtomicBool,
}

enum Order {
    /// Whether the user is muted, and whether to hear them all the same.
    Talk { muted: bool, listening: bool },
}

/// The running sound thread. Dropping it closes the devices.
pub(super) struct Sound {
    orders: Option<Sender<Order>>,
    audio: Arc<Mutex<Audio>>,
    thread: Option<thread::JoinHandle<()>>,
    /// Looks for other devices when unparked; none for the test tone.
    watch: Option<thread::Thread>,
    /// The watch goes on as long as this lives.
    alive: Option<Arc<()>>,
}

impl Sound {
    /// Opens the speakers and plays `voices`. The microphone stays closed
    /// until [`Sound::talk`]. Fails when there is nothing to play on and
    /// nothing to record with.
    pub(super) fn start(
        audio: &Audio,
        voices: Arc<Mutex<Voices>>,
        heard: Arc<Heard>,
        packets: UnboundedSender<Packet>,
        events: UnboundedSender<MediaEvent>,
    ) -> Result<Self, MediaError> {
        let failed = |error: std::io::Error| MediaError(error.to_string());
        let (orders, ordered) = channel();
        let engine = move || Engine::new(voices, heard, packets, events);
        let shared = Arc::new(Mutex::new(audio.clone()));
        let alive = Arc::new(());
        let builder = thread::Builder::new().name("matty-call-sound".into());
        if *audio == Audio::Synthetic {
            let thread = builder.spawn(move || engine().run_synthetic(&ordered));
            return Ok(Self {
                orders: Some(orders),
                audio: shared,
                thread: Some(thread.map_err(failed)?),
                watch: None,
                alive: Some(alive),
            });
        }
        let (found, wanted) = channel();
        let (opened, open) = channel();
        let first = audio.clone();
        let thread = builder
            .spawn(move || {
                let host = cpal::default_host();
                let first = Wanted::find(&host, &first);
                let mut engine = Running::new(engine(), host, first.clone());
                engine.speakers();
                let microphone = first.microphone.is_some();
                let _ = opened.send((first, engine.speakers.is_some() || microphone));
                if !microphone {
                    engine.say(Microphone::Missing);
                }
                engine.run(&ordered, &wanted);
            })
            .map_err(failed)?;
        let (first, usable) = open
            .recv()
            .map_err(|_| MediaError("the sound thread ended".into()))?;
        if !usable {
            return Err(MediaError("no sound device could be opened".into()));
        }
        let watch = devices::watch(
            shared.clone(),
            first,
            Arc::downgrade(&alive),
            found,
            thread.thread().clone(),
        );
        Ok(Self {
            orders: Some(orders),
            audio: shared,
            thread: Some(thread),
            watch: Some(watch.map_err(failed)?),
            alive: Some(alive),
        })
    }

    /// Opens the microphone for a user who is not muted, or who wants to be
    /// told of talking while they are; otherwise it is closed, and the
    /// system shows it unused.
    pub(super) fn talk(&self, muted: bool, listening: bool) {
        if let Some(orders) = &self.orders {
            let _ = orders.send(Order::Talk { muted, listening });
        }
        if let Some(thread) = &self.thread {
            thread.thread().unpark();
        }
    }

    /// Moves to other devices.
    pub(super) fn set_audio(&self, audio: &Audio) {
        if let Some(watch) = &self.watch
            && *audio != Audio::Synthetic
        {
            *self.audio.lock().unwrap_or_else(PoisonError::into_inner) = audio.clone();
            watch.unpark();
        }
    }
}

impl Drop for Sound {
    fn drop(&mut self) {
        // The thread ends when it sees the channel closed. Waiting for it
        // means no device is open once the call says it is over.
        self.orders = None;
        self.alive = None;
        if let Some(watch) = &self.watch {
            watch.unpark();
        }
        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
            let _ = thread.join();
        }
    }
}

/// Adds up the energy of a sound the way WebRTC's statistics do, which
/// `speech` is made for: the peak of every tenth of a second, that falls by
/// 12 dB a tenth.
#[derive(Default)]
struct Meter {
    peak: f32,
    level: f32,
    frames: u32,
}

impl Meter {
    /// Takes 10 ms and returns their energy.
    fn hear(&mut self, samples: &[f32]) -> f64 {
        self.peak = samples
            .iter()
            .fold(self.peak, |peak, sample| peak.max(sample.abs()));
        self.frames += 1;
        if self.frames == 10 {
            self.frames = 0;
            self.level = self.peak;
            self.peak /= 4.0;
        }
        let level = f64::from(self.level.min(1.0));
        level * level * 0.01
    }
}

struct Engine {
    voices: Arc<Mutex<Voices>>,
    heard: Arc<Heard>,
    packets: UnboundedSender<Packet>,
    events: UnboundedSender<MediaEvent>,
    processing: AudioProcessing,
    encoder: Option<ropus::Encoder>,
    /// Cleaned samples waiting to fill a packet.
    pending: Vec<f32>,
    muted: bool,
    /// Hears the user also while they are muted.
    listening: bool,
    microphone: Meter,
    others: Meter,
}

impl Engine {
    fn new(
        voices: Arc<Mutex<Voices>>,
        heard: Arc<Heard>,
        packets: UnboundedSender<Packet>,
        events: UnboundedSender<MediaEvent>,
    ) -> Self {
        let config = sonora::Config {
            high_pass_filter: Some(HighPassFilter::default()),
            echo_canceller: Some(EchoCanceller::default()),
            noise_suppression: Some(NoiseSuppression::default()),
            gain_controller2: Some(GainController2 {
                adaptive_digital: Some(AdaptiveDigital::default()),
                ..GainController2::default()
            }),
            ..sonora::Config::default()
        };
        let stream = StreamConfig::new(RATE, 1);
        Self {
            voices,
            heard,
            packets,
            events,
            processing: AudioProcessing::builder()
                .config(config)
                .capture_config(stream)
                .render_config(stream)
                .build(),
            encoder: encoder(),
            pending: Vec::with_capacity(PACKET),
            muted: true,
            listening: false,
            microphone: Meter::default(),
            others: Meter::default(),
        }
    }

    /// Whether the microphone has to be open.
    fn hears(&self) -> bool {
        !self.muted || self.listening
    }

    fn take(&mut self, order: Order) {
        let Order::Talk { muted, listening } = order;
        self.muted = muted;
        self.listening = listening;
        if muted {
            self.pending.clear();
        }
    }

    /// The next 10 ms for speakers running at `rate`, which the echo
    /// canceller remembers.
    fn play(&mut self, rate: u32, speakers: &mut Vec<f32>) {
        let mut mixed = [0.0; FRAME];
        self.voices
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .mix(&mut mixed, Instant::now());
        let energy = self.others.hear(&mixed);
        self.loudness().others += energy;
        speakers.resize(rate as usize / 100, 0.0);
        let to = StreamConfig::new(rate, 1);
        let from = StreamConfig::new(RATE, 1);
        if let Err(error) = self.processing.process_render_f32_with_config(
            &[&mixed],
            &from,
            &to,
            &mut [speakers.as_mut_slice()],
        ) {
            tracing::debug!(?error, "the speakers' sound was not processed");
        }
    }

    fn loudness(&self) -> std::sync::MutexGuard<'_, Loudness> {
        self.heard
            .loudness
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Takes 10 ms from a microphone running at `rate`. While the user is
    /// muted only how loud it is is kept.
    fn hear(&mut self, rate: u32, microphone: &[f32]) {
        if microphone.iter().any(|sample| *sample != 0.0) {
            self.heard.sound.store(true, Ordering::Relaxed);
        }
        let mut clean = [0.0; FRAME];
        if let Err(error) = self.processing.process_capture_f32_with_config(
            &[microphone],
            &StreamConfig::new(rate, 1),
            &StreamConfig::new(RATE, 1),
            &mut [&mut clean],
        ) {
            tracing::debug!(?error, "the microphone's sound was not processed");
            return;
        }
        let energy = self.microphone.hear(&clean);
        {
            let mut loudness = self.loudness();
            loudness.microphone += energy;
            loudness.seconds += 0.01;
        }
        if self.muted {
            return;
        }
        self.pending.extend(clean);
        if self.pending.len() < PACKET {
            return;
        }
        let level = level(&self.pending);
        let mut opus = vec![0; MAX_PACKET];
        let encoded = self
            .encoder
            .as_mut()
            .map(|encoder| encoder.encode_float(&self.pending, &mut opus));
        self.pending.clear();
        match encoded {
            Some(Ok(length)) => {
                opus.truncate(length);
                let _ = self.packets.send(Packet { opus, level });
            }
            Some(Err(error)) => tracing::warn!(?error, "could not encode the microphone's sound"),
            None => {}
        }
    }

    /// Runs without devices: the microphone picks up the test tone and
    /// nobody hears the speakers.
    fn run_synthetic(mut self, orders: &Receiver<Order>) {
        let step = Duration::from_millis(10);
        let mut next = Instant::now();
        let mut buffer = Vec::new();
        let mut at = 0;
        loop {
            match orders.try_recv() {
                Ok(order) => self.take(order),
                Err(TryRecvError::Disconnected) => return,
                Err(TryRecvError::Empty) => {}
            }
            self.play(RATE, &mut buffer);
            if self.hears() {
                tone(&mut buffer, &mut at);
                self.hear(RATE, &buffer);
            }
            next += step;
            thread::sleep(next.saturating_duration_since(Instant::now()));
        }
    }
}

/// The engine on the system's devices.
struct Running {
    engine: Engine,
    /// Made anew when a device does not open, since the system's sound server
    /// may have started again.
    host: cpal::Host,
    wanted: Wanted,
    speakers: Option<Speakers>,
    microphone: Option<devices::Microphone>,
    /// Not before these: the device would not open a moment ago.
    speakers_from: Option<Instant>,
    microphone_from: Option<Instant>,
    /// What the call was last told of the microphone.
    said: Microphone,
}

impl Running {
    fn new(engine: Engine, host: cpal::Host, wanted: Wanted) -> Self {
        Self {
            engine,
            host,
            wanted,
            speakers: None,
            microphone: None,
            speakers_from: None,
            microphone_from: None,
            said: Microphone::Ready,
        }
    }

    fn say(&mut self, state: Microphone) {
        if std::mem::replace(&mut self.said, state) != state {
            let _ = self.engine.events.send(MediaEvent::Microphone(state));
        }
    }

    /// Takes the devices to use now, and closes those that changed.
    fn want(&mut self, wanted: Wanted) {
        if wanted.speakers != self.wanted.speakers {
            self.speakers = None;
            self.speakers_from = None;
        }
        if wanted.microphone != self.wanted.microphone {
            self.microphone = None;
            self.microphone_from = None;
            self.say(if wanted.microphone.is_some() {
                Microphone::Ready
            } else {
                Microphone::Missing
            });
        }
        self.wanted = wanted;
    }

    /// Opens the speakers if they are not open.
    fn speakers(&mut self) {
        if self.speakers.as_mut().is_some_and(Speakers::broken) {
            self.speakers = None;
            self.speakers_from = Some(Instant::now() + RETRY / 10);
        }
        let Some(id) = &self.wanted.speakers else {
            return;
        };
        if self.speakers.is_some() || self.speakers_from.is_some_and(|at| at > Instant::now()) {
            return;
        }
        match Speakers::open(&self.host, id) {
            Ok(speakers) => self.speakers = Some(speakers),
            Err(error) => {
                tracing::warn!(%error, "could not open the speakers");
                self.host = cpal::default_host();
                self.speakers_from = Some(Instant::now() + RETRY);
            }
        }
    }

    /// Opens the microphone if it is needed, and closes it if not.
    fn microphone(&mut self) {
        if !self.engine.hears() {
            self.microphone = None;
            return;
        }
        if self
            .microphone
            .as_mut()
            .is_some_and(devices::Microphone::broken)
        {
            self.microphone = None;
            self.microphone_from = Some(Instant::now() + RETRY / 10);
        }
        let Some(id) = &self.wanted.microphone else {
            return;
        };
        if self.microphone.is_some() || self.microphone_from.is_some_and(|at| at > Instant::now()) {
            return;
        }
        match devices::Microphone::open(&self.host, id) {
            Ok(microphone) => {
                self.microphone = Some(microphone);
                self.say(Microphone::Ready);
            }
            Err(error) => {
                tracing::warn!(%error, "could not open the microphone");
                self.host = cpal::default_host();
                self.microphone_from = Some(Instant::now() + RETRY);
                self.say(match error.kind() {
                    ErrorKind::DeviceNotAvailable => Microphone::Missing,
                    _ => Microphone::Blocked,
                });
            }
        }
    }

    fn run(mut self, orders: &Receiver<Order>, found: &Receiver<Wanted>) {
        let mut buffer = Vec::new();
        loop {
            loop {
                match orders.try_recv() {
                    Ok(order) => self.engine.take(order),
                    Err(TryRecvError::Disconnected) => return,
                    Err(TryRecvError::Empty) => break,
                }
            }
            if let Ok(wanted) = found.try_recv() {
                self.want(wanted);
            }
            self.speakers();
            self.microphone();
            if let Some(speakers) = &mut self.speakers {
                while speakers.wants_more() {
                    self.engine.play(speakers.rate, &mut buffer);
                    speakers.push(&buffer);
                }
            }
            if let Some(microphone) = &mut self.microphone {
                buffer.resize(microphone.rate as usize / 100, 0.0);
                while microphone.pop(&mut buffer) {
                    self.engine.hear(microphone.rate, &buffer);
                }
            }
            // The devices wake it when there is work; the wait only bounds
            // how long a lost wake lasts.
            thread::park_timeout(Duration::from_millis(50));
        }
    }
}

/// The encoder for the user's voice, or nothing to send if it refuses.
fn encoder() -> Option<ropus::Encoder> {
    ropus::Encoder::builder(RATE, ropus::Channels::Mono, ropus::Application::Voip)
        .bitrate(ropus::Bitrate::try_bits(BITRATE).ok()?)
        .inband_fec(ropus::InbandFec::Enabled)
        .packet_loss_perc(5)
        .build()
        .map_err(|error| tracing::error!(?error, "no Opus encoder"))
        .ok()
}

/// The loudness of `samples` as RFC 6464 has it: -127 (silence) to 0.
fn level(samples: &[f32]) -> i8 {
    let power = samples.iter().map(|s| s * s).sum::<f32>() / samples.len().max(1) as f32;
    (10.0 * power.max(1e-13).log10()).clamp(-127.0, 0.0) as i8
}

/// A 440 Hz tone, 400 ms on and 300 ms off: the server hears talking in how
/// a voice's level changes, which a steady tone's does not.
fn tone(out: &mut [f32], at: &mut u32) {
    for sample in out {
        let in_burst = *at % (RATE * 7 / 10);
        let phase = std::f32::consts::TAU * 440.0 * in_burst as f32 / RATE as f32;
        *sample = if in_burst < RATE * 4 / 10 {
            phase.sin() * 0.25
        } else {
            0.0
        };
        *at = at.wrapping_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ten looks of 10 ms make a tenth of a second, which counts from then
    /// on; the next tenths are 12 dB fainter each.
    #[test]
    fn a_click_fades_as_webrtcs_statistics_have_it() {
        let mut meter = Meter::default();
        let mut tenth = |sample: f32| -> f64 {
            (0..10)
                .map(|_| meter.hear(&[sample; FRAME]))
                .sum::<f64>()
                .max(1e-12)
        };
        tenth(0.8);
        let (first, second, third) = (tenth(0.0), tenth(0.0), tenth(0.0));
        assert!((10.0 * (first / second).log10() - 12.0).abs() < 1.5);
        assert!((10.0 * (second / third).log10() - 12.0).abs() < 1.5);
    }
}
