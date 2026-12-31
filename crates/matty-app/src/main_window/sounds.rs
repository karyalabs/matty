//! Preferences' notification sound (#142): gpuicn's select over the web
//! app's sound names, saved to the user's `desktop_notification_sound` so
//! the web app and Matty agree. Choosing one plays it, in the style that
//! notifications play it here. Preferences' Notifications section shows it
//! under the Sound switch.

use std::collections::HashMap;

use gpui_kit::{Context, SharedString};
use matty_notify::Sound;

use super::MainWindow;

/// The prop that names the sound.
const PROP: &str = "desktop_notification_sound";

/// The sound `props` names, as the select's value.
pub(super) fn chosen(props: Option<&HashMap<String, String>>) -> SharedString {
    let value = props.and_then(|props| props.get(PROP)).map(String::as_str);
    Sound::from_prop(value).prop().into()
}

/// The sounds, as select options: Mattermost's names.
pub(super) fn options() -> Vec<(&'static str, SharedString)> {
    Sound::ALL
        .iter()
        .map(|sound| (sound.prop(), SharedString::from(sound.prop())))
        .collect()
}

/// "Same as usual" then the sounds, for the direct message and marked
/// people sounds (#1791); the empty value plays the usual one.
pub(super) fn local_options() -> Vec<(&'static str, SharedString)> {
    std::iter::once(("", crate::t!("prefs-sound-usual")))
        .chain(options())
        .collect()
}

/// Fills the notification rules' direct message and marked people sounds
/// from this computer's settings (#1791).
pub(super) fn with_local_sounds(
    app: matty_notify::AppState,
    cx: &gpui_kit::App,
) -> matty_notify::AppState {
    let settings = crate::settings::get(cx);
    let sound = |name: &Option<String>| name.as_deref().map(|name| Sound::from_prop(Some(name)));
    matty_notify::AppState {
        direct_sound: sound(&settings.direct_sound),
        vip_sound: sound(&settings.vip_sound),
        vips: crate::people_lists::Vips::people(cx),
        ..app
    }
}

/// Plays `sound` the way notifications play it on this computer: the
/// preview of a choice in Settings. The preview fixtures, in screenshots
/// and tests, stay quiet.
pub(crate) fn play(sound: Sound, cx: &gpui_kit::App) {
    if crate::preview::enabled() {
        return;
    }
    let style = crate::settings::get(cx).sound_style();
    matty_notify::play_sound(sound, style);
}

/// A call rings. Linux has no system sound to play, so there it is the
/// Mattermost apps' in either style.
#[cfg(not(target_family = "wasm"))]
pub(super) fn ring(cx: &gpui_kit::App) {
    if crate::preview::enabled() || cx.has_global::<crate::test_support::TestWindow>() {
        return;
    }
    let style = if cfg!(target_os = "linux") {
        matty_notify::SoundStyle::Mattermost
    } else {
        crate::settings::get(cx).sound_style()
    };
    matty_notify::play_sound(Sound::default(), style);
}

impl MainWindow {
    /// Turns the Mattermost apps' sounds on or off, and plays the chosen
    /// sound the new way, as choosing a sound does.
    pub(super) fn choose_sound_style(&mut self, mattermost: bool, cx: &mut Context<Self>) {
        crate::settings::change(cx, |s| s.mattermost_sounds = mattermost);
        play(
            Sound::from_prop(Some(&chosen(self.notify_props.as_ref()))),
            cx,
        );
    }

    /// Saves and plays a direct message or marked people sound (#1791).
    pub(super) fn choose_local_sound(
        &mut self,
        value: &str,
        set: fn(&mut crate::settings::Settings, Option<String>),
        cx: &mut Context<Self>,
    ) {
        let value = (!value.is_empty()).then(|| value.to_owned());
        if let Some(value) = &value {
            play(Sound::from_prop(Some(value)), cx);
        }
        crate::settings::change(cx, |s| set(s, value));
    }

    /// Saves and plays the sound picked in Settings.
    pub(super) fn choose_sound(&mut self, value: &str, cx: &mut Context<Self>) {
        // The server's own value coming back is not a choice.
        if chosen(self.notify_props.as_ref()) == value {
            return;
        }
        let sound = Sound::from_prop(Some(value));
        play(sound, cx);
        self.set_notify_prop(PROP, sound.prop(), cx);
    }
}
