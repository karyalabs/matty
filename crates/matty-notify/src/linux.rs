//! Linux notifications through the freedesktop notification service, and
//! the launcher badge through the Unity LauncherEntry signal that GNOME
//! docks, KDE's task manager and others read (#216, PLAN §6.7).
//!
//! The service is on the session bus, which Flatpak's sandbox exposes for
//! `org.freedesktop.Notifications`. Everything runs on one thread with its
//! own executor, so a slow or missing service never holds up the app: the
//! app's calls only queue a command.
//!
//! With the Mattermost apps' sounds chosen, the sound file is written to the
//! cache folder for the service to play through the `sound-file` hint, as
//! GNOME's does, so its Do not disturb and mute rules decide. A service
//! that plays no sounds (it lacks the `sound` capability, as KDE's and most
//! others), or that cannot be asked, gets the theme's sound by name, as
//! with the system's sounds chosen: a player beside it would sound through
//! Do not disturb. Only the preview in Settings plays the file itself.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command as Process;
use std::rc::Rc;

use async_channel::{Receiver, Sender};
use notify_rust::{Hint, NotificationHandle, NotificationResponse};

use crate::{Badge, Clicked, Notification, Notifier, Sound, SoundStyle};

/// The desktop entry Matty installs, `packaging/linux/dev.karyalabs.Matty.desktop`,
/// named for the app id the windows carry.
pub const DESKTOP_ENTRY: &str = "dev.karyalabs.Matty";

/// The freedesktop sound theme's name for an incoming instant message,
/// which GNOME, KDE and the other notification services play.
const SOUND_NAME: &str = "message-new-instant";

/// Where the badge signal comes from. Docks match it to the app by the
/// desktop entry it names, not by this path.
const LAUNCHER_PATH: &str = "/com/canonical/unity/launcherentry/matty";

enum Command {
    Show(Notification),
    Withdraw(String),
    Badge(Badge),
    SoundStyle(SoundStyle),
    /// Runs once the commands before it are done.
    Flush(Box<dyn FnOnce() + Send>),
}

/// Posts to the freedesktop notification service.
pub struct Freedesktop {
    commands: Sender<Command>,
}

impl Freedesktop {
    /// Starts the notification thread. Clicks arrive on `clicked`.
    pub fn new(clicked: Sender<Clicked>) -> Option<Self> {
        let (commands, receiver) = async_channel::unbounded();
        std::thread::Builder::new()
            .name("notifications".into())
            .spawn(move || run(receiver, clicked))
            .map_err(|error| tracing::warn!(%error, "no notification thread"))
            .ok()?;
        Some(Self { commands })
    }

    fn send(&self, command: Command) {
        if self.commands.try_send(command).is_err() {
            tracing::debug!("the notification thread has stopped");
        }
    }
}

impl Notifier for Freedesktop {
    fn show(&self, notification: &Notification) {
        self.send(Command::Show(notification.clone()));
    }

    fn withdraw(&self, channel_id: &str) {
        self.send(Command::Withdraw(channel_id.to_owned()));
    }

    fn set_badge(&self, badge: Badge) {
        self.send(Command::Badge(badge));
    }

    fn set_sound_style(&self, style: SoundStyle) {
        self.send(Command::SoundStyle(style));
    }

    /// Docks keep the last LauncherEntry count of an app that quit, so the
    /// clear has to reach the bus before the process ends.
    fn clear_on_quit(&self) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()>>> {
        self.send(Command::Badge(Badge::Clear));
        let (done, flushed) = async_channel::bounded(1);
        self.send(Command::Flush(Box::new(move || {
            let _ = done.try_send(());
        })));
        Box::pin(async move {
            let _ = flushed.recv().await;
        })
    }
}

/// Closing the window can end the app without a quit to wait on: the
/// badge clears here too, waiting a moment for the bus.
impl Drop for Freedesktop {
    fn drop(&mut self) {
        self.send(Command::Badge(Badge::Clear));
        let (done, flushed) = std::sync::mpsc::sync_channel(1);
        self.send(Command::Flush(Box::new(move || {
            let _ = done.try_send(());
        })));
        let _ = flushed.recv_timeout(std::time::Duration::from_millis(250));
    }
}

/// The notifications on screen, by channel, so reading a channel can
/// close its own.
#[derive(Default)]
struct Shown {
    next: u64,
    by_channel: HashMap<String, Vec<(u64, Rc<NotificationHandle>)>>,
}

impl Shown {
    fn add(&mut self, channel_id: &str, handle: Rc<NotificationHandle>) -> u64 {
        self.next += 1;
        self.by_channel
            .entry(channel_id.to_owned())
            .or_default()
            .push((self.next, handle));
        self.next
    }

    fn remove(&mut self, channel_id: &str, key: u64) {
        if let Some(handles) = self.by_channel.get_mut(channel_id) {
            handles.retain(|(shown, _)| *shown != key);
            if handles.is_empty() {
                self.by_channel.remove(channel_id);
            }
        }
    }

    fn take(&mut self, channel_id: &str) -> Vec<Rc<NotificationHandle>> {
        self.by_channel
            .remove(channel_id)
            .unwrap_or_default()
            .into_iter()
            .map(|(_, handle)| handle)
            .collect()
    }
}

fn run(commands: Receiver<Command>, clicked: Sender<Clicked>) {
    let executor = Rc::new(async_executor::LocalExecutor::new());
    let shown = Rc::new(RefCell::new(Shown::default()));
    let main = {
        let executor = executor.clone();
        async move {
            let mut session: Option<zbus::Connection> = None;
            let mut style = SoundStyle::System;
            // Whether the service plays sounds, asked until it answers.
            let mut service_sounds: Option<bool> = None;
            while let Ok(command) = commands.recv().await {
                match command {
                    Command::Show(mut notification) => {
                        notification.sound = crate::sound::throttled(notification.sound, style);
                        let mut file = None;
                        if let (SoundStyle::Mattermost, Some(sound)) = (style, notification.sound) {
                            if service_sounds.is_none()
                                && let Some(session) = connect(&mut session).await
                            {
                                service_sounds = plays_sounds(session).await;
                            }
                            if service_sounds == Some(true) {
                                file = written(sound);
                            }
                        }
                        let Some(handle) = show(&notification, file.as_deref()).await else {
                            continue;
                        };
                        let handle = Rc::new(handle);
                        let channel_id = notification.channel_id.clone();
                        let key = shown.borrow_mut().add(&channel_id, handle.clone());
                        let shown = shown.clone();
                        let clicked = clicked.clone();
                        let target = Clicked {
                            channel_id: notification.channel_id,
                            post_id: notification.post_id,
                            root_id: notification.root_id,
                        };
                        executor
                            .spawn(async move {
                                let mut opened = false;
                                handle
                                    .wait_for_action_async(|response| {
                                        opened = is_open(response);
                                    })
                                    .await;
                                shown.borrow_mut().remove(&channel_id, key);
                                if opened {
                                    let _ = clicked.send(target).await;
                                }
                            })
                            .detach();
                    }
                    Command::Withdraw(channel_id) => {
                        let handles = shown.borrow_mut().take(&channel_id);
                        for handle in handles {
                            handle.close_async().await;
                        }
                    }
                    Command::Badge(badge) => {
                        if let Some(session) = connect(&mut session).await {
                            set_badge(session, badge).await;
                        }
                    }
                    Command::SoundStyle(chosen) => style = chosen,
                    Command::Flush(done) => done(),
                }
            }
        }
    };
    futures_lite::future::block_on(executor.run(main));
}

/// Whether `response` means the person opened the notification: its body,
/// or the Open button on desktops that show actions as buttons.
fn is_open(response: &NotificationResponse) -> bool {
    match response {
        NotificationResponse::Default => true,
        NotificationResponse::Action(action) => action == "default",
        _ => false,
    }
}

/// The session bus, connected the first time it is needed.
async fn connect(session: &mut Option<zbus::Connection>) -> Option<&zbus::Connection> {
    if session.is_none() {
        *session = zbus::Connection::session()
            .await
            .map_err(|error| tracing::debug!(%error, "no session bus"))
            .ok();
    }
    session.as_ref()
}

/// Whether the notification service plays the sounds notifications ask
/// for: the spec's `sound` capability. `None` when it cannot be asked.
async fn plays_sounds(session: &zbus::Connection) -> Option<bool> {
    session
        .call_method(
            Some("org.freedesktop.Notifications"),
            "/org/freedesktop/Notifications",
            Some("org.freedesktop.Notifications"),
            "GetCapabilities",
            &(),
        )
        .await
        .map_err(|error| tracing::debug!(%error, "no capabilities"))
        .ok()
        .and_then(|reply| reply.body().deserialize::<Vec<String>>().ok())
        .map(|capabilities| capabilities.iter().any(|name| name == "sound"))
}

async fn show(notification: &Notification, file: Option<&Path>) -> Option<NotificationHandle> {
    build(notification, file)
        .show_async()
        .await
        .map_err(|error| tracing::debug!(%error, "no notification service"))
        .ok()
}

/// The freedesktop notification for `notification`. With a sound, the
/// service plays `file`, or else the sound theme's new-message sound;
/// without one it stays quiet.
fn build(notification: &Notification, file: Option<&Path>) -> notify_rust::Notification {
    let mut built = notify_rust::Notification::new();
    built
        .appname("Matty")
        .summary(&notification.title)
        .body(&escape(&notification.body))
        .icon(DESKTOP_ENTRY)
        .action("default", "Open")
        .hint(Hint::DesktopEntry(DESKTOP_ENTRY.into()))
        .hint(Hint::Category("im.received".into()));
    match (notification.sound, file.and_then(Path::to_str)) {
        (Some(_), Some(file)) => built.hint(Hint::SoundFile(file.to_owned())),
        (Some(_), None) => built.hint(Hint::SoundName(SOUND_NAME.into())),
        (None, _) => built.hint(Hint::SuppressSound(true)),
    };
    // The author's picture beside the text, as GNOME, KDE and others draw
    // `image-path`; the app icon stays the notification's own icon.
    if let Some(image) = notification.image.as_ref().and_then(|path| path.to_str()) {
        built.hint(Hint::ImagePath(image.to_owned()));
    }
    built
}

/// Plays the Mattermost file for `sound` with a sound player, off the
/// caller's thread: the preview in Settings.
pub(crate) fn play(sound: Sound) {
    if let Err(error) = std::thread::Builder::new()
        .name("sound".into())
        .spawn(move || {
            if let Some(path) = written(sound) {
                run_player(&path);
            }
        })
    {
        tracing::debug!(%error, "no sound thread");
    }
}

/// Runs the first sound player installed on `path` until it ends. A player
/// that runs and fails (event sounds turned off, say) is the answer: the
/// next one would play over the person's choice.
fn run_player(path: &Path) {
    for mut player in players(path) {
        match player.status() {
            Ok(_) => return,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                tracing::debug!(%error, "the sound player failed");
                return;
            }
        }
    }
    tracing::debug!("no sound player is installed");
}

/// The sound players to try on `path`, in order: libcanberra's, which
/// keeps to the desktop's event sound settings, then PipeWire's and
/// PulseAudio's, as notification sounds.
fn players(path: &Path) -> [Process; 3] {
    let mut canberra = Process::new("canberra-gtk-play");
    canberra
        .arg("--description=Notification")
        .arg("--file")
        .arg(path);
    let mut pipewire = Process::new("pw-play");
    pipewire.args(["--media-role", "Notification"]).arg(path);
    let mut pulse = Process::new("paplay");
    pulse.arg("--property=media.role=event").arg(path);
    [canberra, pipewire, pulse]
}

/// The Mattermost file for `sound`, written to the cache folder once: the
/// notification service plays it from there, which also works from inside
/// Flatpak, whose cache folder is in the home folder.
fn written(sound: Sound) -> Option<PathBuf> {
    let dir = dirs::cache_dir()?.join("Matty").join("sounds"); // i18n-ignore: a folder
    write_once(&dir, sound)
}

fn write_once(dir: &Path, sound: Sound) -> Option<PathBuf> {
    let path = dir.join(sound.file_name());
    let bytes = sound.mattermost_file();
    let current = std::fs::metadata(&path)
        .ok()
        .is_some_and(|meta| meta.len() == bytes.len() as u64);
    if !current {
        let written = std::fs::create_dir_all(dir).and_then(|()| std::fs::write(&path, bytes));
        if let Err(error) = written {
            tracing::debug!(%error, "the sound file could not be written");
            return None;
        }
    }
    Some(path)
}

/// The body as plain text: services that support markup read `<`, `>` and
/// `&` in a message as tags.
fn escape(body: &str) -> String {
    let mut escaped = String::with_capacity(body.len());
    for character in body.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            other => escaped.push(other),
        }
    }
    escaped
}

/// The Unity LauncherEntry properties for `badge`. Docks show a number, so
/// an unread channel without mentions shows nothing.
fn launcher_properties(badge: Badge) -> (i64, bool) {
    match badge {
        Badge::Mentions(count) => (i64::try_from(count).unwrap_or(i64::MAX), true),
        Badge::Unread | Badge::Clear => (0, false),
    }
}

async fn set_badge(session: &zbus::Connection, badge: Badge) {
    use zbus::zvariant::Value;
    let (count, visible) = launcher_properties(badge);
    let properties: HashMap<&str, Value<'_>> = HashMap::from([
        ("count", Value::from(count)),
        ("count-visible", Value::from(visible)),
    ]);
    let app_uri = format!("application://{DESKTOP_ENTRY}.desktop");
    if let Err(error) = session
        .emit_signal(
            None::<()>,
            LAUNCHER_PATH,
            "com.canonical.Unity.LauncherEntry",
            "Update",
            &(app_uri, properties),
        )
        .await
    {
        tracing::debug!(%error, "badge");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_body_is_escaped_for_services_that_read_markup() {
        assert_eq!(escape("a <b> & c"), "a &lt;b&gt; &amp; c");
        assert_eq!(escape("plain"), "plain");
    }

    #[test]
    fn the_launcher_shows_mentions_only() {
        assert_eq!(launcher_properties(Badge::Mentions(4)), (4, true));
        assert_eq!(launcher_properties(Badge::Unread), (0, false));
        assert_eq!(launcher_properties(Badge::Clear), (0, false));
    }

    #[test]
    fn opening_is_the_default_action_and_nothing_else() {
        assert!(is_open(&NotificationResponse::Default));
        assert!(is_open(&NotificationResponse::Action("default".into())));
        assert!(!is_open(&NotificationResponse::Action("other".into())));
    }

    #[test]
    fn a_notification_names_matty_and_its_desktop_entry() {
        let notification = Notification {
            title: "town-square".into(),
            body: "Ada: <hi>".into(),
            image: None,
            channel_id: "c1".into(),
            post_id: "p1".into(),
            root_id: String::new(),
            mention: true,
            sound: None,
        };
        let built = build(&notification, None);
        assert_eq!(built.appname, "Matty");
        assert_eq!(built.summary, "town-square");
        assert_eq!(built.body, "Ada: &lt;hi&gt;");
        assert_eq!(built.actions, ["default", "Open"]);
        assert!(built.hints.contains(&Hint::SuppressSound(true)));
        assert!(!built.hints.contains(&Hint::SoundName(SOUND_NAME.into())));
        // A file for a notification without a sound stays unplayed.
        let built = build(&notification, Some(Path::new("/cache/bing.ogg")));
        assert!(built.hints.contains(&Hint::SuppressSound(true)));
        assert!(
            !built
                .hints
                .iter()
                .any(|hint| matches!(hint, Hint::SoundFile(_)))
        );
    }

    fn ripple() -> Notification {
        Notification {
            title: "town-square".into(),
            body: "Ada: hi".into(),
            channel_id: "c1".into(),
            post_id: "p1".into(),
            sound: Some(crate::Sound::Ripple),
            ..Notification::default()
        }
    }

    #[test]
    fn a_notification_with_a_sound_asks_the_service_to_play_it() {
        let built = build(&ripple(), None);
        assert!(built.hints.contains(&Hint::SoundName(SOUND_NAME.into())));
        assert!(!built.hints.contains(&Hint::SuppressSound(true)));
    }

    /// With the Mattermost apps' sounds chosen, the service plays the
    /// file instead of its theme's sound.
    #[test]
    fn a_mattermost_sound_goes_to_the_service_as_its_file() {
        let built = build(&ripple(), Some(Path::new("/cache/Matty/sounds/ripple.ogg")));
        assert!(
            built
                .hints
                .contains(&Hint::SoundFile("/cache/Matty/sounds/ripple.ogg".into()))
        );
        assert!(!built.hints.contains(&Hint::SoundName(SOUND_NAME.into())));
        assert!(!built.hints.contains(&Hint::SuppressSound(true)));
    }

    /// The file is written once, and again only when it changed.
    #[test]
    fn a_mattermost_sound_is_written_to_the_cache_once() {
        let dir = std::env::temp_dir().join(format!("matty-sounds-{}", std::process::id()));
        let path = write_once(&dir, crate::Sound::Ripple).unwrap();
        assert_eq!(path, dir.join("ripple.ogg"));
        assert_eq!(
            std::fs::read(&path).unwrap(),
            crate::Sound::Ripple.mattermost_file()
        );
        std::fs::write(&path, b"stale").unwrap();
        write_once(&dir, crate::Sound::Ripple).unwrap();
        assert_eq!(
            std::fs::read(&path).unwrap(),
            crate::Sound::Ripple.mattermost_file()
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The players are asked to play the file as an event sound; nothing
    /// is run here.
    #[test]
    fn the_players_play_the_file_as_a_notification_sound() {
        let path = Path::new("/cache/Matty/sounds/bing.ogg");
        let commands: Vec<(String, Vec<String>)> = players(path)
            .iter()
            .map(|player| {
                (
                    player.get_program().to_string_lossy().into_owned(),
                    player
                        .get_args()
                        .map(|arg| arg.to_string_lossy().into_owned())
                        .collect(),
                )
            })
            .collect();
        let file = path.to_string_lossy().into_owned();
        assert_eq!(
            commands,
            [
                (
                    "canberra-gtk-play".to_owned(),
                    vec![
                        "--description=Notification".to_owned(),
                        "--file".to_owned(),
                        file.clone(),
                    ]
                ),
                (
                    "pw-play".to_owned(),
                    vec![
                        "--media-role".to_owned(),
                        "Notification".to_owned(),
                        file.clone()
                    ]
                ),
                (
                    "paplay".to_owned(),
                    vec!["--property=media.role=event".to_owned(), file]
                ),
            ]
        );
    }
}
