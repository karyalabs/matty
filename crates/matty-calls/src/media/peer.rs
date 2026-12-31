//! The WebRTC connection to the server: one microphone track up, one track
//! per other person down, all Opus. It does no input or output of its own.

use std::{
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

use neteq::RtpHeader;
use str0m::{
    Candidate, Event, IceConnectionState, Input, Output, Rtc, RtcConfig, RtcError,
    change::{SdpAnswer, SdpOffer, SdpPendingOffer},
    channel::ChannelId,
    media::{Direction, MediaKind, Mid},
    net::{Receive, Transmit},
    rtp::{ExtensionValues, RtpWrite, SeqNo},
};

use super::{PACKET, RATE, sound::Packet, voices::Voices};
use crate::signal::DATA_CHANNEL;

/// The type of a ping on the data channel, a msgpack `uint8`.
const PING: [u8; 2] = [0xcc, 1];

/// What the connection wants done.
pub(super) enum Step {
    /// Send this over the network.
    Send(Transmit),
    /// Sound can go both ways, for the first time or again.
    Connected,
    /// The server stopped answering. It may come back.
    Interrupted,
    /// The server closed the connection for good.
    Closed,
    /// Nothing until then.
    Wait(Instant),
}

pub(super) struct Peer {
    rtc: Rtc,
    pending: Option<SdpPendingOffer>,
    /// The microphone's track.
    mid: Option<Mid>,
    channel: Option<ChannelId>,
    voices: Arc<Mutex<Voices>>,
    connected: bool,
    seq: u64,
    time: u32,
    spoke: Option<Instant>,
}

impl Peer {
    pub(super) fn new(voices: Arc<Mutex<Voices>>, now: Instant) -> Self {
        let rtc = RtcConfig::new()
            .set_crypto_provider(Arc::new(str0m::crypto::from_feature_flags()))
            .clear_codecs()
            .enable_opus(true, false)
            .set_rtp_mode(true)
            .build(now);
        Self {
            rtc,
            pending: None,
            mid: None,
            channel: None,
            voices,
            connected: false,
            seq: 0,
            time: 0,
            spoke: None,
        }
    }

    /// The offer that opens the connection. The microphone's track is in it:
    /// the server only knows of it once it carries sound, and Matty then
    /// never has to offer again, which could cross with an offer from the
    /// server.
    pub(super) fn offer(&mut self) -> Result<String, RtcError> {
        let mut changes = self.rtc.sdp_api();
        // The server treats a client as ready once this channel is open.
        changes.add_channel(DATA_CHANNEL.into());
        self.mid = Some(changes.add_media(MediaKind::Audio, Direction::SendRecv, None, None, None));
        let (offer, pending) = changes
            .apply()
            .ok_or(RtcError::RemoteSdp("nothing to offer".into()))?;
        self.pending = Some(pending);
        Ok(offer.to_sdp_string())
    }

    /// Takes the server's answer to [`Peer::offer`].
    pub(super) fn accept(&mut self, sdp: &str) -> Result<(), RtcError> {
        let answer = SdpAnswer::from_sdp_string(sdp)?;
        match self.pending.take() {
            Some(pending) => self.rtc.sdp_api().accept_answer(pending, answer),
            None => Ok(()),
        }
    }

    /// Answers an offer from the server, which makes one whenever a voice
    /// comes or goes.
    pub(super) fn answer(&mut self, sdp: &str) -> Result<String, RtcError> {
        let offer = SdpOffer::from_sdp_string(sdp)?;
        Ok(self.rtc.sdp_api().accept_offer(offer)?.to_sdp_string())
    }

    pub(super) fn add_local(&mut self, candidate: Candidate) -> bool {
        self.rtc.add_local_candidate(candidate).is_some()
    }

    pub(super) fn add_remote(&mut self, candidate: Candidate) {
        self.rtc.add_remote_candidate(candidate);
    }

    /// Keeps the data channel in use, once it is open.
    pub(super) fn ping(&mut self) {
        if let Some(mut channel) = self.channel.and_then(|id| self.rtc.channel(id)) {
            let _ = channel.write(true, &PING);
        }
    }

    /// Takes a packet from the network; `false` for one that is not this
    /// connection's, which anyone can send to an open port.
    pub(super) fn receive(&mut self, now: Instant, packet: Receive) -> Result<bool, RtcError> {
        let input = Input::Receive(now, packet);
        if !self.rtc.accepts(&input) {
            return Ok(false);
        }
        self.rtc.handle_input(input).map(|()| true)
    }

    /// Sends 20 ms of the user's voice.
    pub(super) fn speak(&mut self, packet: Packet, now: Instant) {
        let Some(mid) = self.mid.filter(|_| self.connected) else {
            return;
        };
        let Some(pt) = self
            .rtc
            .codec_config()
            .params()
            .first()
            .map(|params| params.pt())
        else {
            return;
        };
        // While muted nothing was sent, but time went on for the listeners.
        let quiet = self
            .spoke
            .map_or(Duration::ZERO, |spoke| now.saturating_duration_since(spoke));
        let resumes = self.spoke.is_none() || quiet > Duration::from_millis(200);
        let step = if resumes {
            (quiet.as_millis() as u32).wrapping_mul(RATE / 1_000)
        } else {
            PACKET as u32
        };
        self.time = self.time.wrapping_add(step);
        self.seq += 1;
        self.spoke = Some(now);
        let mut direct = self.rtc.direct_api();
        let Some(stream) = direct.stream_tx_by_mid(mid, None) else {
            return;
        };
        let extensions = ExtensionValues {
            audio_level: Some(packet.level),
            voice_activity: Some(packet.level > -60),
            ..ExtensionValues::default()
        };
        stream.write_rtp(
            RtpWrite::new(pt, SeqNo::from(self.seq), self.time, now, packet.opus)
                .marker(resumes)
                .ext_vals(extensions),
        );
    }

    /// What to do next. Ask until it says [`Step::Wait`].
    pub(super) fn step(&mut self) -> Result<Step, RtcError> {
        loop {
            match self.rtc.poll_output()? {
                Output::Timeout(at) => return Ok(Step::Wait(at)),
                Output::Transmit(transmit) => return Ok(Step::Send(transmit)),
                Output::Event(event) => {
                    if let Some(step) = self.on_event(event) {
                        return Ok(step);
                    }
                }
            }
        }
    }

    fn on_event(&mut self, event: Event) -> Option<Step> {
        match event {
            // Padding, which carries no sound.
            Event::RtpPacket(packet) if packet.payload.is_empty() => None,
            Event::RtpPacket(packet) => {
                let header = RtpHeader {
                    marker_bit: packet.header.marker,
                    payload_type: *packet.header.payload_type,
                    sequence_number: packet.header.sequence_number,
                    timestamp: packet.header.timestamp,
                    ssrc: *packet.header.ssrc,
                };
                self.voices
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .insert(header, &packet.payload, packet.timestamp);
                None
            }
            Event::Connected => {
                self.connected = true;
                Some(Step::Connected)
            }
            Event::IceConnectionStateChange(IceConnectionState::Disconnected) => {
                Some(Step::Interrupted)
            }
            Event::IceConnectionStateChange(state) if state.is_connected() && self.connected => {
                Some(Step::Connected)
            }
            Event::Closed => Some(Step::Closed),
            Event::MediaAdded(added) => {
                self.mid.get_or_insert(added.mid);
                None
            }
            Event::ChannelOpen(id, _) => {
                self.channel = Some(id);
                None
            }
            event => {
                tracing::debug!(?event, "call connection");
                None
            }
        }
    }

    /// Lets time pass up to `now`.
    pub(super) fn wake(&mut self, now: Instant) -> Result<(), RtcError> {
        self.rtc.handle_input(Input::Timeout(now))
    }
}
