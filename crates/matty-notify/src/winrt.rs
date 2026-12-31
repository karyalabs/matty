//! Windows notifications as WinRT toasts (#215, PLAN §6.7).
//!
//! Windows files a toast under the process's AppUserModelID, so the backend
//! sets Matty's before the first one. Toasts from an unpackaged build show
//! once the installer's Start Menu shortcut carries the same id; until then
//! Windows drops them and nothing breaks. Clicking a toast reports its post.
//!
//! Each toast is tagged with its post and grouped by its channel, so Matty can
//! take it back from the screen and from the notification center, also after a
//! restart. One thread shows and removes them, in the order they were asked
//! for: both can block on the notification platform.
// SetCurrentProcessExplicitAppUserModelID is a plain Win32 call taking a
// string the windows crate keeps alive for the call.
#![allow(unsafe_code)]

use std::collections::VecDeque;
use std::sync::mpsc;

use async_channel::Sender;
use windows::Data::Xml::Dom::{XmlDocument, XmlElement};
use windows::Foundation::TypedEventHandler;
use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};
use windows::core::{HSTRING, Result, h};

use crate::{Badge, Clicked, Notification, Notifier};

/// Matty's AppUserModelID, the same id as its bundle and desktop entry.
pub const APP_USER_MODEL_ID: &str = "dev.arya.matty";

/// How many shown toasts are kept to hear of a click on them.
const KEPT: usize = 100;

/// Posts WinRT toasts.
pub struct Toasts {
    /// To the thread that talks to Windows; `None` when it did not start.
    asks: Option<mpsc::Sender<Ask>>,
}

enum Ask {
    Show(Notification),
    WithdrawChannel(String),
    WithdrawPost(String),
}

impl Toasts {
    /// Names the process for Windows and starts posting. Clicks arrive on
    /// `clicked`.
    pub fn new(clicked: Sender<Clicked>) -> Self {
        let id = HSTRING::from(APP_USER_MODEL_ID);
        // SAFETY: `id` outlives the call, which copies it.
        if let Err(error) =
            unsafe { windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(&id) }
        {
            tracing::warn!(%error, "no AppUserModelID");
        }
        let (asks, asked) = mpsc::channel();
        let started = std::thread::Builder::new()
            .name("toasts".into())
            .spawn(move || {
                // Windows calls back for a toast only while it is held.
                let mut shown = VecDeque::new();
                for ask in asked {
                    let done = match ask {
                        Ask::Show(notification) => show(&id, &notification, &clicked).map(|one| {
                            shown.truncate(KEPT - 1);
                            shown.push_front(one);
                        }),
                        Ask::WithdrawChannel(channel_id) => withdraw_channel(&id, &channel_id),
                        Ask::WithdrawPost(post_id) => withdraw_post(&id, &post_id),
                    };
                    if let Err(error) = done {
                        tracing::debug!(%error, "toast");
                    }
                }
            });
        if let Err(error) = &started {
            tracing::warn!(%error, "no toast thread");
        }
        Self {
            asks: started.is_ok().then_some(asks),
        }
    }

    fn ask(&self, ask: Ask) {
        if let Some(asks) = &self.asks {
            // Fails only once the thread is gone.
            let _ = asks.send(ask);
        }
    }
}

impl Notifier for Toasts {
    fn show(&self, notification: &Notification) {
        self.ask(Ask::Show(notification.clone()));
    }

    fn withdraw(&self, channel_id: &str) {
        self.ask(Ask::WithdrawChannel(channel_id.to_owned()));
    }

    fn withdraw_post(&self, post_id: &str) {
        self.ask(Ask::WithdrawPost(post_id.to_owned()));
    }

    fn set_badge(&self, badge: Badge) {
        // The app owns the taskbar overlay, which needs its main window handle.
        tracing::debug!(?badge, "badge");
    }
}

/// Shows `notification` filed under `app`. The toast has to be kept for a
/// click on it to be heard.
fn show(
    app: &HSTRING,
    notification: &Notification,
    clicked: &Sender<Clicked>,
) -> Result<ToastNotification> {
    let toast = ToastNotification::CreateToastNotification(&content(notification)?)?;
    // Windows refuses an empty tag or group.
    if !notification.post_id.is_empty() {
        toast.SetTag(&HSTRING::from(&notification.post_id))?;
    }
    if !notification.channel_id.is_empty() {
        toast.SetGroup(&HSTRING::from(&notification.channel_id))?;
    }
    let clicked = clicked.clone();
    let target = Clicked::from(notification);
    toast.Activated(&TypedEventHandler::new(move |_, _| {
        let _ = clicked.try_send(target.clone());
        Ok(())
    }))?;
    ToastNotificationManager::CreateToastNotifierWithId(app)?.Show(&toast)?;
    Ok(toast)
}

/// Removes the toasts of a channel, wherever they show.
fn withdraw_channel(app: &HSTRING, channel_id: &str) -> Result<()> {
    if channel_id.is_empty() {
        return Ok(());
    }
    ToastNotificationManager::History()?.RemoveGroupWithId(&HSTRING::from(channel_id), app)
}

/// Removes a post's toast. Windows wants its group too, which it knows.
fn withdraw_post(app: &HSTRING, post_id: &str) -> Result<()> {
    let history = ToastNotificationManager::History()?;
    let tag = HSTRING::from(post_id);
    for toast in history.GetHistoryWithId(app)? {
        if toast.Tag()? == tag {
            history.RemoveGroupedTagWithId(&tag, &toast.Group()?, app)?;
        }
    }
    Ok(())
}

/// What a toast shows, as Windows reads it.
fn content(notification: &Notification) -> Result<XmlDocument> {
    let document = XmlDocument::new()?;
    let element = |name: &HSTRING, attributes: &[(&HSTRING, &HSTRING)]| -> Result<XmlElement> {
        let element = document.CreateElement(name)?;
        for (name, value) in attributes {
            element.SetAttribute(name, value)?;
        }
        Ok(element)
    };
    let binding = element(h!("binding"), &[(h!("template"), h!("ToastGeneric"))])?;
    // The author's picture, cropped round, stands in for the app's logo.
    if let Some(image) = &notification.image {
        let source = HSTRING::from(format!("file:///{}", image.display()));
        binding.AppendChild(&element(
            h!("image"),
            &[
                (h!("src"), &source),
                (h!("placement"), h!("appLogoOverride")),
                (h!("hint-crop"), h!("circle")),
            ],
        )?)?;
    }
    for line in [&notification.title, &notification.body] {
        let text = element(h!("text"), &[])?;
        text.SetInnerText(&HSTRING::from(line))?;
        binding.AppendChild(&text)?;
    }
    let visual = element(h!("visual"), &[])?;
    visual.AppendChild(&binding)?;
    let toast = element(h!("toast"), &[])?;
    toast.AppendChild(&visual)?;
    // Windows plays its instant-message sound; the user's Mattermost sound has
    // no Windows counterpart to pick.
    let audio = match notification.sound {
        Some(_) => (h!("src"), h!("ms-winsoundevent:Notification.IM")),
        None => (h!("silent"), h!("true")),
    };
    toast.AppendChild(&element(h!("audio"), &[audio])?)?;
    document.AppendChild(&toast)?;
    Ok(document)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notification(channel_id: &str, post_id: &str) -> Notification {
        Notification {
            title: "Ada <Lovelace> & co".into(),
            body: "The \"build\" is green".into(),
            channel_id: channel_id.into(),
            post_id: post_id.into(),
            ..Notification::default()
        }
    }

    #[test]
    fn a_toast_says_who_wrote_what() {
        let mut one = notification("c1", "p1");
        let xml = |one: &Notification| content(one).unwrap().GetXml().unwrap().to_string_lossy();
        assert_eq!(
            xml(&one),
            "<toast><visual><binding template=\"ToastGeneric\">\
             <text>Ada &lt;Lovelace&gt; &amp; co</text><text>The \"build\" is green</text>\
             </binding></visual><audio silent=\"true\"/></toast>"
        );
        one.sound = Some(crate::Sound::default());
        one.image = Some("C:/pictures/ada.png".into());
        let xml = xml(&one);
        assert!(
            xml.contains("<audio src=\"ms-winsoundevent:Notification.IM\"/>"),
            "{xml}"
        );
        assert!(xml.contains("src=\"file:///C:/pictures/ada.png\""), "{xml}");
    }

    /// Filed under PowerShell, which every Windows knows, so that Windows
    /// keeps them. Each step waits for the one before to be seen.
    #[test]
    fn a_toast_is_taken_back_by_its_post_and_by_its_channel() {
        let app = HSTRING::from(
            "{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\\WindowsPowerShell\\v1.0\\powershell.exe",
        );
        let (clicked, _clicks) = async_channel::unbounded();
        let tags = || {
            let history = ToastNotificationManager::History().unwrap();
            let all = history.GetHistoryWithId(&app).unwrap();
            let mut tags: Vec<String> = all
                .into_iter()
                .map(|toast| toast.Tag().unwrap().to_string_lossy())
                .filter(|tag| tag.starts_with("matty-test-"))
                .collect();
            tags.sort();
            tags
        };
        let becomes = |wanted: &[&str]| {
            for _ in 0..100 {
                if tags() == wanted {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            assert_eq!(tags(), wanted);
        };
        for (channel, post) in [
            ("matty-c1", "matty-test-1"),
            ("matty-c1", "matty-test-2"),
            ("matty-c2", "matty-test-3"),
            ("matty-c2", "matty-test-4"),
        ] {
            show(&app, &notification(channel, post), &clicked).unwrap();
        }
        becomes(&[
            "matty-test-1",
            "matty-test-2",
            "matty-test-3",
            "matty-test-4",
        ]);
        withdraw_post(&app, "matty-test-3").unwrap();
        becomes(&["matty-test-1", "matty-test-2", "matty-test-4"]);
        withdraw_channel(&app, "matty-c1").unwrap();
        becomes(&["matty-test-4"]);
        withdraw_channel(&app, "matty-c2").unwrap();
        becomes(&[]);
        // Nothing left to take back is no fault.
        withdraw_post(&app, "matty-test-3").unwrap();
    }
}
