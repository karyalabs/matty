//! Notification sounds (#142): the Mattermost sound names the user picks
//! from, read from their `desktop_notification_sound` prop, and how each
//! one plays. In the [`Style::System`] style macOS plays a system sound
//! through NSSound and the web build a chime through Web Audio; Linux and
//! Windows notifications ask the system to play its own new-message sound
//! instead, so there [`play`], the preview in Settings, does nothing. In the
//! [`Style::Mattermost`] style Linux and macOS play the Mattermost apps' own
//! sound files, which Matty ships (see NOTICE), and like the Mattermost
//! desktop app play at most one every three seconds. Windows keeps its own
//! sound ([`MATTERMOST_SOUNDS`]).

#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::time::{Duration, Instant};

/// One of the web app's notification sounds, by its `notify_props` name.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Sound {
    /// Mattermost's default.
    #[default]
    Bing,
    /// Crackle.
    Crackle,
    /// Down.
    Down,
    /// Hello.
    Hello,
    /// Ripple.
    Ripple,
    /// Upstairs.
    Upstairs,
}

impl Sound {
    /// Every sound, in the order the web app lists them.
    pub const ALL: [Sound; 6] = [
        Sound::Bing,
        Sound::Crackle,
        Sound::Down,
        Sound::Hello,
        Sound::Ripple,
        Sound::Upstairs,
    ];

    /// Reads `desktop_notification_sound`: a name the web app writes, in
    /// any case. Missing or unknown is the default, Bing.
    pub fn from_prop(value: Option<&str>) -> Self {
        let value = value.unwrap_or("").trim();
        Self::ALL
            .into_iter()
            .find(|sound| sound.prop().eq_ignore_ascii_case(value))
            .unwrap_or_default()
    }

    /// The value for `desktop_notification_sound`, which is also its label.
    pub fn prop(self) -> &'static str {
        match self {
            Sound::Bing => "Bing",
            Sound::Crackle => "Crackle",
            Sound::Down => "Down",
            Sound::Hello => "Hello",
            Sound::Ripple => "Ripple",
            Sound::Upstairs => "Upstairs",
        }
    }

    /// The macOS system sound (`/System/Library/Sounds`) that stands in for
    /// it with the system's sounds chosen: the closest in character.
    pub fn system_name(self) -> &'static str {
        match self {
            Sound::Bing => "Glass",
            Sound::Crackle => "Frog",
            Sound::Down => "Bottle",
            Sound::Hello => "Hero",
            Sound::Ripple => "Submarine",
            Sound::Upstairs => "Purr",
        }
    }
}

/// Whose sounds play: the computer's own, or the ones the Mattermost apps
/// play, for ears trained on them. A setting on this computer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Style {
    /// The system's new-message sound, or a system sound standing in for
    /// the Mattermost one on macOS.
    #[default]
    System,
    /// The Mattermost apps' own sound files.
    Mattermost,
}

/// Whether notifications here can play the Mattermost apps' sounds and
/// still keep to the system's Do not disturb and mute rules, so Settings
/// offers them. Not on Windows, where a toast from an app outside an MSIX
/// package plays only the system's sounds, and a file played beside it
/// would sound through Focus Assist; nor in the browser, which plays its
/// own chimes.
pub const MATTERMOST_SOUNDS: bool = cfg!(any(target_os = "linux", target_os = "macos"));

/// One of the Mattermost desktop app's sound files, in the format this
/// platform's players read: Ogg Vorbis for the freedesktop sound players on
/// Linux, PCM WAV for NSSound.
#[cfg(target_os = "linux")]
macro_rules! mattermost_file {
    ($name:literal) => {
        include_bytes!(concat!("../assets/sounds/", $name, ".ogg"))
    };
}
#[cfg(target_os = "macos")]
macro_rules! mattermost_file {
    ($name:literal) => {
        include_bytes!(concat!("../assets/sounds/", $name, ".wav"))
    };
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
impl Sound {
    /// The file's extension on this platform.
    #[cfg(target_os = "linux")]
    pub(crate) const EXTENSION: &str = "ogg";
    #[cfg(target_os = "macos")]
    pub(crate) const EXTENSION: &str = "wav";

    /// The Mattermost apps' own sound file for it.
    pub(crate) fn mattermost_file(self) -> &'static [u8] {
        match self {
            Sound::Bing => mattermost_file!("bing"),
            Sound::Crackle => mattermost_file!("crackle"),
            Sound::Down => mattermost_file!("down"),
            Sound::Hello => mattermost_file!("hello"),
            Sound::Ripple => mattermost_file!("ripple"),
            Sound::Upstairs => mattermost_file!("upstairs"),
        }
    }

    /// The file's name, as the Mattermost apps name it.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub(crate) fn file_name(self) -> String {
        format!("{}.{}", self.prop().to_ascii_lowercase(), Self::EXTENSION)
    }
}

/// One tone of a chime: its pitch in hertz, and when it starts and how long
/// it lasts, in seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Tone {
    pub frequency: f32,
    pub at: f64,
    pub length: f64,
}

impl Sound {
    /// The chime the web build plays for it with Web Audio, a shape of its
    /// own for each, since the web build does not ship the audio files.
    #[cfg_attr(not(target_family = "wasm"), allow(dead_code))]
    pub(crate) fn chime(self) -> &'static [Tone] {
        match self {
            Sound::Bing => &[Tone {
                frequency: 1318.5,
                at: 0.0,
                length: 0.35,
            }],
            Sound::Crackle => &[
                Tone {
                    frequency: 880.0,
                    at: 0.0,
                    length: 0.05,
                },
                Tone {
                    frequency: 1046.5,
                    at: 0.07,
                    length: 0.05,
                },
                Tone {
                    frequency: 880.0,
                    at: 0.14,
                    length: 0.05,
                },
            ],
            Sound::Down => &[
                Tone {
                    frequency: 987.8,
                    at: 0.0,
                    length: 0.14,
                },
                Tone {
                    frequency: 659.3,
                    at: 0.14,
                    length: 0.25,
                },
            ],
            Sound::Hello => &[
                Tone {
                    frequency: 783.99,
                    at: 0.0,
                    length: 0.12,
                },
                Tone {
                    frequency: 1046.5,
                    at: 0.12,
                    length: 0.3,
                },
            ],
            Sound::Ripple => &[
                Tone {
                    frequency: 1046.5,
                    at: 0.0,
                    length: 0.12,
                },
                Tone {
                    frequency: 1174.7,
                    at: 0.08,
                    length: 0.12,
                },
                Tone {
                    frequency: 1318.5,
                    at: 0.16,
                    length: 0.25,
                },
            ],
            Sound::Upstairs => &[
                Tone {
                    frequency: 523.25,
                    at: 0.0,
                    length: 0.1,
                },
                Tone {
                    frequency: 659.3,
                    at: 0.1,
                    length: 0.1,
                },
                Tone {
                    frequency: 783.99,
                    at: 0.2,
                    length: 0.25,
                },
            ],
        }
    }
}

/// The Mattermost desktop app plays a notification sound at most once
/// every three seconds (a leading-edge throttle in its
/// notificationSounds.ts), so a burst of messages rings once.
#[cfg(any(target_os = "linux", target_os = "macos"))]
const MATTERMOST_GAP: Duration = Duration::from_secs(3);

/// A notification's `sound` in `style`: none when a Mattermost sound played
/// under [`MATTERMOST_GAP`] ago, as in the Mattermost desktop app. The
/// system's sounds, and the previews in Settings, play every time.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) fn throttled(sound: Option<Sound>, style: Style) -> Option<Sound> {
    static LAST: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);
    sound.filter(|_| {
        style != Style::Mattermost || {
            let mut last = LAST.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            takes_turn(&mut last, Instant::now())
        }
    })
}

/// Whether a sound may play at `now`, after the last one played at `last`;
/// one that may becomes the last.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn takes_turn(last: &mut Option<Instant>, now: Instant) -> bool {
    if last.is_some_and(|last| now.saturating_duration_since(last) < MATTERMOST_GAP) {
        return false;
    }
    *last = Some(now);
    true
}

/// Plays `sound` in `style` now: a notification's sound, or a preview from
/// the preferences. macOS and the web build have a player for either
/// style; Linux plays only the Mattermost files and Windows nothing, since
/// their system sound belongs to the notification.
pub fn play(sound: Sound, style: Style) {
    #[cfg(target_os = "macos")]
    crate::macos::play(sound, style);
    #[cfg(target_family = "wasm")]
    {
        // The browser plays its chimes for either style.
        let _ = style;
        crate::web::play(sound);
    }
    #[cfg(target_os = "linux")]
    match style {
        Style::Mattermost => crate::linux::play(sound),
        Style::System => tracing::debug!(?sound, "the system sound plays with notifications"),
    }
    #[cfg(target_os = "windows")]
    {
        // Windows' own sound plays with the toast in either style
        // (MATTERMOST_SOUNDS).
        let _ = style;
        tracing::debug!(?sound, "the system sound plays with notifications");
    }
    #[cfg(not(any(
        target_os = "linux",
        target_os = "macos",
        target_os = "windows",
        target_family = "wasm"
    )))]
    tracing::debug!(?sound, ?style, "no system sound API on this platform");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_web_apps_names_with_bing_by_default() {
        assert_eq!(Sound::from_prop(None), Sound::Bing);
        assert_eq!(Sound::from_prop(Some("")), Sound::Bing);
        assert_eq!(Sound::from_prop(Some("Ripple")), Sound::Ripple);
        assert_eq!(Sound::from_prop(Some("upstairs")), Sound::Upstairs);
        assert_eq!(Sound::from_prop(Some(" Hello ")), Sound::Hello);
        assert_eq!(Sound::from_prop(Some("Klaxon")), Sound::Bing);
    }

    fn all_differ<T: PartialEq>(all: &[T]) -> bool {
        (1..all.len()).all(|n| !all[..n].contains(&all[n]))
    }

    #[test]
    fn every_sound_has_its_own_chime_that_fits_in_half_a_second() {
        let chimes: Vec<_> = Sound::ALL.iter().map(|sound| sound.chime()).collect();
        for chime in &chimes {
            assert!(!chime.is_empty());
            for tone in *chime {
                assert!(tone.at + tone.length <= 0.5, "{tone:?}");
                assert!((200.0..2000.0).contains(&tone.frequency), "{tone:?}");
            }
        }
        assert!(all_differ(&chimes));
    }

    /// The Mattermost files are the format the platform's players read,
    /// one of each, and small.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn every_sound_has_its_own_mattermost_file() {
        let files: Vec<_> = Sound::ALL.iter().map(|s| s.mattermost_file()).collect();
        for file in &files {
            if cfg!(target_os = "linux") {
                assert!(file.starts_with(b"OggS"));
            } else {
                assert!(file.starts_with(b"RIFF") && &file[8..12] == b"WAVE");
            }
            assert!(file.len() < 128 * 1024, "{}", file.len());
        }
        assert!(all_differ(&files));
        assert_eq!(
            Sound::Bing.file_name(),
            format!("bing.{}", Sound::EXTENSION)
        );
    }

    /// A burst of notifications rings once: the first sound plays, the ones
    /// under three seconds after it stay quiet without pushing the next one
    /// back, as Mattermost's leading-edge throttle does.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn mattermost_sounds_play_at_most_once_every_three_seconds() {
        let start = Instant::now();
        let mut last = None;
        assert!(takes_turn(&mut last, start));
        assert!(!takes_turn(&mut last, start + Duration::from_millis(1500)));
        assert!(!takes_turn(&mut last, start + Duration::from_millis(2999)));
        assert!(takes_turn(&mut last, start + Duration::from_secs(3)));
        assert!(!takes_turn(&mut last, start + Duration::from_secs(4)));
        // The system's sounds are the system's to limit.
        for _ in 0..3 {
            assert_eq!(
                throttled(Some(Sound::Bing), Style::System),
                Some(Sound::Bing)
            );
        }
        assert_eq!(throttled(None, Style::Mattermost), None);
    }

    /// The WAV files play as loud as Mattermost's MP3s: each file's mean
    /// and peak level, in dBFS, within 0.3 dB of its source's as ffmpeg's
    /// volumedetect measures it (scripts/import-mattermost-sounds.sh
    /// --check measures the Ogg files the same way).
    #[test]
    fn mattermost_wav_files_are_as_loud_as_the_originals() {
        let files: [(&str, &[u8], f64, f64); 6] = [
            (
                "bing",
                include_bytes!("../assets/sounds/bing.wav"),
                -28.9,
                -9.1,
            ),
            (
                "crackle",
                include_bytes!("../assets/sounds/crackle.wav"),
                -33.3,
                -7.9,
            ),
            (
                "down",
                include_bytes!("../assets/sounds/down.wav"),
                -27.1,
                -8.1,
            ),
            (
                "hello",
                include_bytes!("../assets/sounds/hello.wav"),
                -27.5,
                -12.4,
            ),
            (
                "ripple",
                include_bytes!("../assets/sounds/ripple.wav"),
                -31.0,
                -6.2,
            ),
            (
                "upstairs",
                include_bytes!("../assets/sounds/upstairs.wav"),
                -26.9,
                -9.1,
            ),
        ];
        for (name, file, source_mean, source_peak) in files {
            let (mean, peak) = wav_levels(file);
            assert!(
                (mean - source_mean).abs() <= 0.3,
                "{name}: mean {mean:.1} dB"
            );
            assert!(
                (peak - source_peak).abs() <= 0.3,
                "{name}: peak {peak:.1} dB"
            );
        }
    }

    /// A mono 16-bit PCM WAV file's mean and peak level in dBFS.
    fn wav_levels(file: &[u8]) -> (f64, f64) {
        let u16_at = |at: usize| u16::from_le_bytes([file[at], file[at + 1]]);
        let u32_at =
            |at: usize| u32::from_le_bytes([file[at], file[at + 1], file[at + 2], file[at + 3]]);
        let mut at = 12;
        let mut format_checked = false;
        while at + 8 <= file.len() {
            let (id, len) = (&file[at..at + 4], u32_at(at + 4) as usize);
            let body = at + 8;
            if id == b"fmt " {
                assert_eq!(
                    (u16_at(body), u16_at(body + 2), u16_at(body + 14)),
                    (1, 1, 16)
                );
                format_checked = true;
            } else if id == b"data" {
                assert!(format_checked);
                let samples: Vec<f64> = file[body..body + len]
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|pair| f64::from(i16::from_le_bytes(*pair)) / 32768.0)
                    .collect();
                let power = samples.iter().map(|s| s * s).sum::<f64>() / samples.len() as f64;
                let peak = samples.iter().fold(0.0_f64, |peak, s| peak.max(s.abs()));
                return (10.0 * power.log10(), 20.0 * peak.log10());
            }
            at = body + len + len % 2;
        }
        panic!("no data chunk");
    }

    #[test]
    fn every_sound_round_trips_and_has_its_own_system_sound() {
        for sound in Sound::ALL {
            assert_eq!(Sound::from_prop(Some(sound.prop())), sound);
        }
        let mut names: Vec<_> = Sound::ALL.iter().map(|s| s.system_name()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), Sound::ALL.len());
    }
}
