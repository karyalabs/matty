//! What the others say: one jitter buffer per person, mixed into one signal.

use std::collections::{BTreeMap, HashMap};
use std::time::{Duration, Instant};

use neteq::{AudioFrame, Config, NetEq, RtpHeader, RtpPacketInfo, SdpAudioFormat};

use super::{FRAME, RATE};

/// How long a voice that sends nothing keeps its buffer. Someone who mutes
/// sends nothing at all, and every buffer costs work each 10 ms.
const QUIET: Duration = Duration::from_secs(2);

/// The loudest that everyone together gets, just below full volume.
const LOUD: f32 = 0.98;

struct Voice {
    buffer: NetEq,
    heard: Instant,
}

/// The voices of a call.
pub(super) struct Voices {
    by_stream: HashMap<u32, Voice>,
    frame: AudioFrame,
    /// Lower while several loud voices together are more than full volume.
    gain: f32,
    started: Instant,
}

impl Default for Voices {
    fn default() -> Self {
        Self {
            by_stream: HashMap::new(),
            frame: AudioFrame::new(),
            gain: 1.0,
            started: Instant::now(),
        }
    }
}

impl Voices {
    /// Takes in one packet.
    pub(super) fn insert(&mut self, header: RtpHeader, payload: &[u8], now: Instant) {
        let voice = self.by_stream.entry(header.ssrc).or_insert_with(|| {
            let config = Config {
                sample_rate_hz: RATE as i32,
                enable_muted_state: true,
                ..Config::default()
            };
            let mut buffer = NetEq::builder(config).build();
            let opus = SdpAudioFormat::new("opus", RATE as i32, 2);
            buffer.set_codecs(&BTreeMap::from([(header.payload_type.into(), opus)]));
            Voice { buffer, heard: now }
        });
        voice.heard = now;
        let received = now.saturating_duration_since(self.started).as_micros() as i64;
        let info = RtpPacketInfo::new(&header, Some(received));
        if let Err(error) = voice.buffer.insert_packet(&header, payload, info) {
            tracing::debug!(%error, "dropped a voice packet");
        }
    }

    /// The next 10 ms of everyone together. False when nobody spoke lately,
    /// and `out` is silence.
    pub(super) fn mix(&mut self, out: &mut [f32; FRAME], now: Instant) -> bool {
        out.fill(0.0);
        self.by_stream
            .retain(|_, voice| now.saturating_duration_since(voice.heard) < QUIET);
        for voice in self.by_stream.values_mut() {
            let Ok(got) = voice.buffer.get_audio(&mut self.frame, None) else {
                continue;
            };
            let channels = self.frame.num_channels.max(1);
            if got.muted || self.frame.samples_per_channel != FRAME {
                continue;
            }
            for (sum, sample) in out.iter_mut().zip(self.frame.data().chunks(channels)) {
                *sum += f32::from(sample[0]) / 32_768.0;
            }
        }
        self.limit(out);
        !self.by_stream.is_empty()
    }

    /// Keeps the sum of the voices within full volume: down at once, and up
    /// again over a third of a second or so, as cutting off the peaks sounds
    /// harsh.
    fn limit(&mut self, out: &mut [f32; FRAME]) {
        let peak = out.iter().fold(LOUD, |peak, s| peak.max(s.abs()));
        let from = self.gain;
        let wanted = LOUD / peak;
        self.gain = if wanted < from {
            wanted
        } else {
            from + (wanted - from) * 0.1
        };
        // Falling, it is there after 1 ms, before most of the peak.
        let steps = if self.gain < from { FRAME / 10 } else { FRAME };
        let step = (self.gain - from) / steps as f32;
        for (i, sample) in out.iter_mut().enumerate() {
            let gain = from + step * (i + 1).min(steps) as f32;
            *sample = (*sample * gain).clamp(-1.0, 1.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::PACKET;

    /// How much of `samples` is a note of `hz`.
    fn level(samples: &[f32], hz: f32) -> f32 {
        let turn = std::f32::consts::TAU * hz / RATE as f32;
        let (sin, cos) = samples.iter().enumerate().fold((0., 0.), |(s, c), (i, x)| {
            let (sin, cos) = (turn * i as f32).sin_cos();
            (s + x * sin, c + x * cos)
        });
        2. * sin.hypot(cos) / samples.len() as f32
    }

    /// Two people at once, one of whom loses packets: both are heard, and
    /// neither keeps a buffer once they stop.
    #[test]
    fn mixes_voices_through_lost_packets() {
        let start = Instant::now();
        let mut voices = Voices::default();
        let mut speakers = [(1_u32, 400_f32), (2, 900.)].map(|(ssrc, hz)| {
            let encoder =
                ropus::Encoder::builder(RATE, ropus::Channels::Mono, ropus::Application::Audio)
                    .build()
                    .unwrap();
            (ssrc, hz, encoder)
        });
        let mut heard = Vec::new();
        let mut frame = [0.; FRAME];
        for packet in 0..100_usize {
            let now = start + Duration::from_millis(20 * packet as u64);
            for (ssrc, hz, encoder) in &mut speakers {
                let samples: Vec<f32> = (0..PACKET)
                    .map(|i| (packet * PACKET + i) as f32 / RATE as f32)
                    .map(|at| 0.3 * (std::f32::consts::TAU * *hz * at).sin())
                    .collect();
                let mut out = [0; 400];
                let len = encoder.encode_float(&samples, &mut out).unwrap();
                if *ssrc == 2 && packet % 20 == 7 {
                    continue;
                }
                let timestamp = (packet * PACKET) as u32;
                let header = RtpHeader {
                    marker_bit: false,
                    payload_type: 111,
                    sequence_number: packet as u16,
                    timestamp,
                    ssrc: *ssrc,
                };
                voices.insert(header, &out[..len], now);
            }
            for _ in 0..PACKET / FRAME {
                assert!(voices.mix(&mut frame, now));
                heard.extend(frame);
            }
        }
        let last = &heard[heard.len() - RATE as usize / 2..];
        assert!(level(last, 400.) > 0.2, "{}", level(last, 400.));
        assert!(level(last, 900.) > 0.2, "{}", level(last, 900.));
        assert!(level(last, 650.) < 0.05, "{}", level(last, 650.));
        assert!(!voices.mix(&mut frame, start + Duration::from_secs(9)));
        assert!(frame.iter().all(|sample| *sample == 0.));
    }

    /// What other people send reaches the decoder as it came: the server
    /// passes it on unread. Broken packets, of any length and in any order,
    /// are dropped or played as noise, and never end the sound thread.
    #[test]
    fn broken_packets_never_end_the_sound() {
        let start = Instant::now();
        let mut voices = Voices::default();
        let mut state = 0x2545_f491_u32;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state
        };
        let mut encoder =
            ropus::Encoder::builder(RATE, ropus::Channels::Mono, ropus::Application::Audio)
                .build()
                .unwrap();
        let mut frame = [0.; FRAME];
        for packet in 0..6_000_u32 {
            let now = start + Duration::from_millis(u64::from(packet) * 5);
            let mut real = [0; 400];
            let length = encoder.encode_float(&[0.1; PACKET], &mut real).unwrap();
            let payload: Vec<u8> = match next() % 6 {
                // Nothing, or a byte or two.
                0 => (0..next() % 3).map(|_| next() as u8).collect(),
                // Noise of any length up to more than a packet holds.
                1 => (0..next() % 1_500).map(|_| next() as u8).collect(),
                // A real packet cut short.
                2 => real[..next() as usize % (length + 1)].to_vec(),
                // A real packet with some bytes changed.
                3 => {
                    let mut bytes = real[..length].to_vec();
                    for _ in 0..1 + next() % 4 {
                        let at = next() as usize % bytes.len();
                        bytes[at] = next() as u8;
                    }
                    bytes
                }
                // Every way a packet can start, then noise.
                4 => std::iter::once(packet as u8)
                    .chain((0..next() % 300).map(|_| next() as u8))
                    .collect(),
                _ => real[..length].to_vec(),
            };
            let header = RtpHeader {
                marker_bit: next() % 50 == 0,
                payload_type: if next() % 40 == 0 {
                    next() as u8 & 127
                } else {
                    111
                },
                // Mostly in order, with jumps both ways and around the end.
                sequence_number: if next() % 20 == 0 {
                    next() as u16
                } else {
                    packet as u16
                },
                timestamp: if next() % 20 == 0 {
                    next()
                } else {
                    packet.wrapping_mul(PACKET as u32)
                },
                ssrc: 1 + next() % 3,
            };
            voices.insert(header, &payload, now);
            if packet % 2 == 0 {
                voices.mix(&mut frame, now);
                assert!(frame.iter().all(|sample| sample.abs() <= 1.0));
            }
        }
    }

    /// Three people shouting at once are quieter, not cut off at the peaks.
    #[test]
    fn loud_voices_together_are_not_clipped() {
        let mut voices = Voices::default();
        let mut cut = 0;
        for frame in 0..100_usize {
            let mut out = std::array::from_fn(|i| {
                let at = (frame * FRAME + i) as f32 / RATE as f32;
                2.4 * (std::f32::consts::TAU * 200. * at).sin()
            });
            voices.limit(&mut out);
            cut += out.iter().filter(|sample| sample.abs() >= 1.0).count();
        }
        assert!(cut < 50, "{cut}");
        assert!(voices.gain < 0.5);
        // Alone again, a voice is as loud as before.
        for _ in 0..100 {
            voices.limit(&mut [0.1; FRAME]);
        }
        assert!(voices.gain > 0.99);
    }
}
