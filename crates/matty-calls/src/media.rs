//! One WebRTC peer connection with the user's voice on it, and the audio
//! devices.
//!
//! All Rust, with no C++ library. `engine` ties it together; `peer` is the
//! connection (str0m), `sound` takes out echo and noise (sonora) and encodes
//! (ropus), `voices` evens out what the others send (neteq), and `devices`
//! records and plays (cpal). The crypto is aws-lc-rs, which Matty has anyway.

use std::fmt;

use futures_util::future::LocalBoxFuture;
use matty_api::models::CallsIceServer;
use tokio::sync::mpsc::UnboundedReceiver;

use crate::{call::Microphone, signal::Candidate, speech::Loudness};

mod devices;
mod engine;
mod peer;
mod sound;
mod voices;

/// Samples per second everywhere but at the devices: what Opus runs at.
const RATE: u32 = 48_000;
/// Samples in the 10 ms that the echo canceller and jitter buffer work on.
const FRAME: usize = RATE as usize / 100;
/// Samples in one packet, 20 ms.
const PACKET: usize = FRAME * 2;

/// Where a call's audio comes from and goes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Audio {
    /// The system's devices.
    #[default]
    System,
    /// Chosen devices, by [`Device::id`]. A device that is not there is
    /// replaced by the system's default; `None` is that default.
    Chosen {
        /// The microphone.
        microphone: Option<String>,
        /// The speakers.
        speaker: Option<String>,
    },
    /// A tone in bursts goes out, and what arrives is heard by nobody: for
    /// tests, which must never open a real device.
    Synthetic,
}

/// An audio device.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Device {
    /// What to remember it by.
    pub id: String,
    /// What to call it.
    pub name: String,
}

/// The computer's audio devices.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Devices {
    /// What records.
    pub microphones: Vec<Device>,
    /// What plays.
    pub speakers: Vec<Device>,
}

/// Why the devices could not be listed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceError {
    /// The system's audio could not be reached.
    Unavailable,
}

/// Lists the audio devices. It blocks for as long as the system takes, so
/// call it away from the UI, and it opens none of them.
pub fn devices() -> Result<Devices, DeviceError> {
    devices::devices()
}

/// What went wrong in the media engine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MediaError(pub(crate) String);

impl fmt::Display for MediaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for MediaError {}

/// What a peer connection says while it runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum MediaEvent {
    /// An ICE candidate for the server.
    Candidate(Candidate),
    /// Audio can flow.
    Connected,
    /// The connection stopped answering. It may recover by itself.
    Interrupted,
    /// The connection is gone for good.
    Failed,
    /// The microphone's state changed.
    Microphone(Microphone),
}

/// One peer connection.
pub(crate) trait Media {
    /// Makes and applies the first offer.
    fn offer(&self) -> LocalBoxFuture<'_, Result<String, MediaError>>;
    /// Applies the server's answer to [`Media::offer`].
    fn accept(&self, answer: String) -> LocalBoxFuture<'_, Result<(), MediaError>>;
    /// Applies an offer from the server and answers it.
    fn answer(&self, offer: String) -> LocalBoxFuture<'_, Result<String, MediaError>>;
    /// Adds a candidate of the server's.
    fn add_candidate(&self, candidate: Candidate) -> LocalBoxFuture<'_, Result<(), MediaError>>;
    /// Switches the microphone. Muted, no audio of the user's is sent.
    fn set_muted(&self, muted: bool);
    /// Whether to hear the microphone also while muted, for
    /// [`Media::loudness`]. Off, it is closed while muted.
    fn set_listening(&self, listening: bool);
    /// Moves to other devices.
    fn set_audio(&self, audio: &Audio);
    /// Called every few seconds in a call: keeps the data channel alive and
    /// looks at whether the microphone works.
    fn tend(&self) -> LocalBoxFuture<'_, ()>;
    /// How loud the call was so far, the microphone also while muted
    /// if [`Media::set_listening`] is on.
    fn loudness(&self) -> LocalBoxFuture<'_, Option<Loudness>>;
}

/// Opens peer connections. The media ends, and the devices close, when the
/// [`Media`] is dropped.
pub(crate) trait MediaFactory: Send {
    /// A new peer connection with the microphone on it, muted.
    fn open(
        &self,
        ice_servers: &[CallsIceServer],
        audio: &Audio,
    ) -> Result<(Box<dyn Media>, UnboundedReceiver<MediaEvent>), MediaError>;
}

/// The media engine.
pub(crate) fn engine() -> Box<dyn MediaFactory> {
    Box::new(engine::Engine)
}

/// Says that the media failed when the thread or task holding it panics.
/// A sound thread or connection that dies this way says nothing itself, and
/// the call would go on, silent, as connected.
pub(crate) struct FailsLoudly(pub(crate) tokio::sync::mpsc::UnboundedSender<MediaEvent>);

impl Drop for FailsLoudly {
    fn drop(&mut self) {
        if std::thread::panicking() {
            let _ = self.0.send(MediaEvent::Failed);
        }
    }
}
