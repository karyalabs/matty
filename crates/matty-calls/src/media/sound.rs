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
        mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel},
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
    Audio, FRAME, FailsLoudly, MediaError, MediaEvent, PACKET, RATE,
    devices::{self, Slot, Speakers, Wanted},
    voices::Voices,
};
use crate::{call::Microphone, speech::Loudness};

/// Bits per second of the user's voice: Opus is clear for speech from 24.
const BITRATE: u32 = 32_000;
/// The longest Opus packet asked for.
const MAX_PACKET: usize = 1_000;
/// How long joining waits for the speakers.
const FIRST: Duration = Duration::from_secs(3);
/// How long the end of a call waits for the devices to close.
const CLOSING: Duration = Duration::from_secs(2);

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
    thread: thread::Thread,
    /// Closes when the thread has ended.
    ended: Receiver<()>,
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
        let (fails, fails_too) = (events.clone(), events.clone());
        let engine = move || Engine::new(voices, heard, packets, events);
        let shared = Arc::new(Mutex::new(audio.clone()));
        let alive = Arc::new(());
        let builder = thread::Builder::new().name("matty-call-sound".into());
        let (ending, ended) = channel::<()>();
        if *audio == Audio::Synthetic {
            let thread = builder.spawn(move || {
                let _ending = ending;
                let _fails = FailsLoudly(fails);
                engine().run_synthetic(&ordered);
            });
            return Ok(Self {
                orders: Some(orders),
                audio: shared,
                thread: thread.map_err(failed)?.thread().clone(),
                ended,
                watch: None,
                alive: Some(alive),
            });
        }
        let (found, wanted) = channel();
        let (opened, open) = channel();
        let first = audio.clone();
        let thread = builder
            .spawn(move || {
                // Declared first, so gone last: after the devices.
                let _ending = ending;
                let _fails = FailsLoudly(fails_too);
                let _urgent = urgent();
                let first = Wanted::find(&first);
                let mut engine = Running::new(engine(), first.clone());
                let usable = engine.first() || first.microphone.is_some();
                if first.microphone.is_none() {
                    engine.say(Microphone::Missing);
                }
                let _ = opened.send((first, usable));
                engine.run(&ordered, &wanted);
            })
            .map_err(failed)?;
        // Finding the devices can hang with the system's sound server.
        let (first, usable) = open
            .recv_timeout(FIRST * 2)
            .map_err(|_| MediaError("the sound devices do not answer".into()))?;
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
            thread: thread.thread().clone(),
            ended,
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
        self.thread.unpark();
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
        self.thread.unpark();
        if self.ended.recv_timeout(CLOSING) == Err(RecvTimeoutError::Timeout) {
            tracing::warn!("a call's sound device takes long to close");
        }
    }
}

/// Has the system run this thread before ordinary ones: a sound that comes
/// late is a gap.
#[cfg(any(windows, target_os = "macos"))]
fn urgent() -> impl Sized {
    audio_thread_priority::promote_current_thread_to_real_time(FRAME as u32, RATE)
        .map_err(|error| tracing::debug!(%error, "the sound thread runs as any other"))
}

/// Linux gives this to nobody who does not ask over D-Bus.
#[cfg(not(any(windows, target_os = "macos")))]
const fn urgent() -> Option<()> {
    None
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
    /// Fits the sound to the speakers while the microphone is closed: the echo
    /// canceller has nothing to do then, and would keep what it cannot use.
    fitting: AudioProcessing,
    /// The microphone is open.
    recording: bool,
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
        Self {
            voices,
            heard,
            packets,
            events,
            processing: processing(),
            fitting: AudioProcessing::builder()
                .render_config(StreamConfig::new(RATE, 1))
                .build(),
            recording: false,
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

    /// The microphone was opened or closed. What was learned of the last one's
    /// echo and noise says nothing of this one's.
    fn record(&mut self, recording: bool) {
        if recording && !self.recording {
            self.processing = processing();
            self.pending.clear();
        }
        self.recording = recording;
    }

    /// The next 10 ms of everyone.
    fn mix(&mut self) -> [f32; FRAME] {
        let mut mixed = [0.0; FRAME];
        self.voices
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .mix(&mut mixed, Instant::now());
        let energy = self.others.hear(&mixed);
        self.loudness().others += energy;
        mixed
    }

    /// The next 10 ms for speakers running at `rate`, which the echo
    /// canceller remembers.
    fn play(&mut self, rate: u32, speakers: &mut Vec<f32>) {
        let mixed = self.mix();
        speakers.resize(rate as usize / 100, 0.0);
        let to = StreamConfig::new(rate, 1);
        let from = StreamConfig::new(RATE, 1);
        let processing = if self.recording {
            &mut self.processing
        } else {
            &mut self.fitting
        };
        if let Err(error) = processing.process_render_f32_with_config(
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
            self.record(self.hears());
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
    wanted: Wanted,
    speakers: Slot<Speakers>,
    microphone: Slot<devices::Microphone>,
    /// What the call was last told of the microphone.
    said: Microphone,
    /// When the next 10 ms are due with no speakers to ask for them.
    unheard: Instant,
}

impl Running {
    fn new(engine: Engine, wanted: Wanted) -> Self {
        Self {
            engine,
            wanted,
            speakers: Slot::default(),
            microphone: Slot::default(),
            said: Microphone::Ready,
            unheard: Instant::now(),
        }
    }

    /// Opens the speakers for the first time; whether they are, or may yet
    /// be.
    fn first(&mut self) -> bool {
        let until = Instant::now() + FIRST;
        loop {
            let _ = self.speakers.tend(self.wanted.speakers.as_ref());
            if !self.speakers.opening() || Instant::now() > until {
                return self.speakers.opening() || self.speakers.stream.is_some();
            }
            thread::park_timeout(Duration::from_millis(20));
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
            self.speakers.clear();
        }
        if wanted.microphone != self.wanted.microphone {
            self.microphone.clear();
            self.say(if wanted.microphone.is_some() {
                Microphone::Ready
            } else {
                Microphone::Missing
            });
        }
        self.wanted = wanted;
    }

    /// Opens the microphone if it is needed, and closes it if not.
    fn microphone(&mut self) {
        if !self.engine.hears() {
            self.microphone.clear();
        } else if let Some(opened) = self.microphone.tend(self.wanted.microphone.as_ref()) {
            self.say(match opened {
                Ok(()) => Microphone::Ready,
                Err(ErrorKind::DeviceNotAvailable) => Microphone::Missing,
                Err(_) => Microphone::Blocked,
            });
        }
        self.engine.record(self.microphone.stream.is_some());
    }

    /// Takes the voices out of their buffers while there are no speakers, so
    /// that they do not come late once there are.
    fn unheard(&mut self) {
        let now = Instant::now();
        if self.speakers.stream.is_some() || now.duration_since(self.unheard).as_secs() > 0 {
            self.unheard = now;
        }
        while self.speakers.stream.is_none() && self.unheard <= now {
            self.engine.mix();
            self.unheard += Duration::from_millis(10);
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
            let _ = self.speakers.tend(self.wanted.speakers.as_ref());
            self.microphone();
            self.unheard();
            if let Some(speakers) = &mut self.speakers.stream {
                while speakers.wants_more() {
                    self.engine.play(speakers.rate, &mut buffer);
                    speakers.push(&buffer);
                }
            }
            if let Some(microphone) = &mut self.microphone.stream {
                buffer.resize(microphone.rate as usize / 100, 0.0);
                while microphone.pop(&mut buffer) {
                    self.engine.hear(microphone.rate, &buffer);
                }
            }
            // The devices wake it when there is work; the wait only bounds
            // how long a lost wake lasts. Without speakers nothing wakes it.
            let quiet = self.speakers.stream.is_none();
            thread::park_timeout(Duration::from_millis(if quiet { 10 } else { 50 }));
        }
    }
}

/// What the user's voice goes through.
fn processing() -> AudioProcessing {
    let stream = StreamConfig::new(RATE, 1);
    AudioProcessing::builder()
        .config(sonora::Config {
            high_pass_filter: Some(HighPassFilter::default()),
            echo_canceller: Some(EchoCanceller::default()),
            noise_suppression: Some(NoiseSuppression::default()),
            gain_controller2: Some(GainController2 {
                adaptive_digital: Some(AdaptiveDigital::default()),
                ..GainController2::default()
            }),
            ..sonora::Config::default()
        })
        .capture_config(stream)
        .render_config(stream)
        .build()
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

    /// A sound thread that dies says so: the call ends or joins again
    /// rather than going on without sound.
    #[test]
    fn a_thread_that_panics_says_the_media_failed() {
        let (events, mut said) = tokio::sync::mpsc::unbounded_channel();
        let died = thread::spawn(move || {
            let _fails = FailsLoudly(events);
            panic!("a decoder gave up");
        });
        assert!(died.join().is_err());
        assert_eq!(said.try_recv().ok(), Some(MediaEvent::Failed));
        // One that ends as it should says nothing.
        let (events, mut said) = tokio::sync::mpsc::unbounded_channel();
        thread::spawn(move || drop(FailsLoudly(events)))
            .join()
            .unwrap();
        assert!(said.try_recv().is_err());
    }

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

    /// A voice of sorts: noise that comes and goes four times a second.
    fn voice(seed: u32) -> impl FnMut() -> f32 {
        let (mut state, mut low, mut at) = (seed, 0.0, 0_u32);
        move || {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            low += 0.2 * (state as f32 / u32::MAX as f32 - 0.5 - low);
            at = at.wrapping_add(1);
            let syllable = std::f32::consts::TAU * 4.0 * at as f32 / RATE as f32;
            low * syllable.sin().max(0.0)
        }
    }

    /// The speakers' sound gets into the microphone, fainter and later, as
    /// on a laptop: the others must not hear themselves, and still hear the
    /// user.
    #[test]
    fn the_others_do_not_hear_themselves() {
        for delay in [40, 120, 250] {
            let mut processing = processing();
            let config = StreamConfig::new(RATE, 1);
            let (mut others, mut user) = (voice(1), voice(7));
            let late = RATE as usize / 1000 * delay;
            let mut room = std::collections::VecDeque::from(vec![0.0; late]);
            // The energy sent in the last two seconds: of echo alone, then
            // with the user talking.
            let (mut echo, mut left, mut said) = (0.0, 0.0, 0.0);
            for frame in 0..1_000 {
                let played: [f32; FRAME] = std::array::from_fn(|_| others());
                let mut out = [0.0; FRAME];
                processing
                    .process_render_f32_with_config(&[&played], &config, &config, &mut [&mut out])
                    .unwrap();
                room.extend(out.map(|sample| sample * 0.3));
                let talks = frame >= 800;
                let heard: [f32; FRAME] = std::array::from_fn(|_| {
                    room.pop_front().unwrap() + if talks { user() } else { 0.0 }
                });
                processing
                    .process_capture_f32_with_config(&[&heard], &config, &config, &mut [&mut out])
                    .unwrap();
                let energy = |samples: &[f32]| samples.iter().map(|s| s * s).sum::<f32>();
                if talks {
                    said += energy(&out);
                } else if frame >= 600 {
                    echo += energy(&heard);
                    left += energy(&out);
                }
            }
            let below = |quiet: f32, loud: f32| 10.0 * (loud / quiet.max(1e-9)).log10();
            assert!(
                below(left, echo) > 25.0,
                "{delay} ms: {}",
                below(left, echo)
            );
            assert!(
                below(left, said) > 25.0,
                "{delay} ms: {}",
                below(left, said)
            );
        }
    }
}
