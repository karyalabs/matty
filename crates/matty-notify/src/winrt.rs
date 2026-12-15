//! Windows notifications as WinRT toasts (#215, PLAN §6.7).
//!
//! Windows files a toast under the process's AppUserModelID, so the backend
//! sets Matty's before the first one. Toasts from an unpackaged build show
//! once the installer's Start Menu shortcut carries the same id; until then
//! Windows drops them and nothing breaks. Clicking a toast reports its post.
//! Each toast is shown on its own short-lived thread, since showing one can
//! block on the notification platform.
//!
//! A toast from an app outside an MSIX package can only play the system's
//! sounds, so with the Mattermost apps' sounds chosen the toast stays quiet
//! and PlaySound plays the file from memory.
// SetCurrentProcessExplicitAppUserModelID and PlaySoundW are plain Win32
// calls taking a string, or a sound file, that outlives the call.
#![allow(unsafe_code)]

use std::sync::atomic::{AtomicBool, Ordering};

use async_channel::Sender;
use tauri_winrt_notification::{IconCrop, Toast};

use crate::{Badge, Clicked, Notification, Notifier, Sound, SoundStyle};

/// Matty's AppUserModelID, the same id as its bundle and desktop entry.
pub const APP_USER_MODEL_ID: &str = "dev.arya.matty";

/// Posts WinRT toasts.
pub struct Toasts {
    clicked: Sender<Clicked>,
    /// The Mattermost apps' sounds play instead of the system's.
    mattermost_sounds: AtomicBool,
}

impl Toasts {
    /// Names the process for Windows and starts posting. Clicks arrive on
    /// `clicked`.
    pub fn new(clicked: Sender<Clicked>) -> Self {
        let id = windows::core::HSTRING::from(APP_USER_MODEL_ID);
        // SAFETY: `id` outlives the call, which copies it.
        if let Err(error) =
            unsafe { windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(&id) }
        {
            tracing::warn!(%error, "no AppUserModelID");
        }
        Self {
            clicked,
            mattermost_sounds: AtomicBool::new(false),
        }
    }
}

impl Notifier for Toasts {
    fn show(&self, notification: &Notification) {
        let clicked = self.clicked.clone();
        let target = Clicked {
            channel_id: notification.channel_id.clone(),
            post_id: notification.post_id.clone(),
            root_id: notification.root_id.clone(),
        };
        let title = notification.title.clone();
        let body = notification.body.clone();
        let image = notification.image.clone();
        let mattermost = self.mattermost_sounds.load(Ordering::Relaxed);
        let style = if mattermost {
            SoundStyle::Mattermost
        } else {
            SoundStyle::System
        };
        let (sound, file) = sounds(
            crate::sound::throttled(notification.sound, style),
            mattermost,
        );
        if let Some(file) = file {
            play(file);
        }
        let shown = std::thread::Builder::new()
            .name("toast".into())
            .spawn(move || {
                // The author's picture, cropped round, stands in for the
                // app's logo.
                let mut toast = Toast::new(APP_USER_MODEL_ID).title(&title).text1(&body);
                if let Some(image) = &image {
                    toast = toast.icon(image, IconCrop::Circular, "");
                }
                let toast = toast.sound(sound).on_activated(move |_| {
                    let _ = clicked.try_send(target.clone());
                    Ok(())
                });
                if let Err(error) = toast.show() {
                    tracing::debug!(%error, "toast");
                }
            });
        if let Err(error) = shown {
            tracing::warn!(%error, "no toast thread");
        }
    }

    fn withdraw(&self, channel_id: &str) {
        // Removing a channel's toasts from Action Center needs them tagged
        // by channel, which the toast crate does not expose yet.
        tracing::debug!(channel = %channel_id, "toasts stay in Action Center");
    }

    fn set_badge(&self, badge: Badge) {
        // The app owns the taskbar overlay, which needs its main window handle.
        tracing::debug!(?badge, "badge");
    }

    fn set_sound_style(&self, style: SoundStyle) {
        self.mattermost_sounds
            .store(style == SoundStyle::Mattermost, Ordering::Relaxed);
    }
}

/// The toast's sound for a notification's `sound`, and the Mattermost file
/// to play beside it. Windows plays its instant-message sound; the user's
/// Mattermost sound has no Windows counterpart to pick, so with the
/// Mattermost sounds chosen the file plays and the toast stays quiet.
fn sounds(
    sound: Option<Sound>,
    mattermost_sounds: bool,
) -> (Option<tauri_winrt_notification::Sound>, Option<Sound>) {
    match sound {
        Some(sound) if mattermost_sounds => (None, Some(sound)),
        Some(_) => (Some(tauri_winrt_notification::Sound::IM), None),
        None => (None, None),
    }
}

/// Plays the Mattermost file for `sound` without waiting, stopping the one
/// playing. PlaySound reads WAV files straight from memory.
pub(crate) fn play(sound: Sound) {
    use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
    let file = sound.mattermost_file();
    // SAFETY: with SND_MEMORY the "name" is the WAV file in memory, which is
    // static, so it outlives the asynchronous playback.
    let played = unsafe {
        PlaySoundW(
            windows::core::PCWSTR(file.as_ptr().cast()),
            None,
            SND_MEMORY | SND_ASYNC | SND_NODEFAULT,
        )
    };
    if !played.as_bool() {
        tracing::debug!(?sound, "PlaySound failed");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Mattermost sound plays beside a quiet toast; nothing is played
    /// here.
    #[test]
    fn a_mattermost_sound_plays_beside_a_quiet_toast() {
        let im = Some(tauri_winrt_notification::Sound::IM);
        assert_eq!(sounds(Some(Sound::Down), false), (im, None));
        assert_eq!(sounds(Some(Sound::Down), true), (None, Some(Sound::Down)));
        assert_eq!(sounds(None, true), (None, None));
        assert_eq!(sounds(None, false), (None, None));
    }
}
