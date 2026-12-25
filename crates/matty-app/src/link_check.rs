//! Links whose text names one site and go to another (#1644), as
//! `[github.com/acme](https://elsewhere.example)`: clicking one asks first
//! and shows where it really goes, as Outlook and Slack do. A link whose
//! text is words, or names the same site, opens as before.

use gpui_kit::{App, Context, SharedString, WeakEntity, Window};

pub use matty_sync::links::Mismatch;

use crate::confirm::Confirm;
use crate::t;
use crate::ui::dialog::DialogHandle;

/// Whether the link to `url` in the Markdown `body` shows another site
/// in its text.
pub fn mismatch(body: &str, url: &str) -> Option<Mismatch> {
    matty_markdown::link_labels(&matty_markdown::parse(body))
        .into_iter()
        .filter(|(link, _)| link == url)
        .find_map(|(_, label)| matty_sync::links::mismatch(&label, url))
}

/// The question, held until answered, for a view that shows messages.
pub struct LinkCheck {
    handle: DialogHandle,
    held: Option<(SharedString, Mismatch)>,
}

impl Default for LinkCheck {
    fn default() -> Self {
        Self {
            handle: DialogHandle::new(false),
            held: None,
        }
    }
}

impl LinkCheck {
    /// Asks before opening `url`.
    pub fn ask(
        &mut self,
        url: SharedString,
        mismatch: Mismatch,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.held = Some((url, mismatch));
        self.handle.open(window, cx);
    }

    /// Whether the confirmation dialog is currently open.
    pub fn is_open(&self) -> bool {
        self.handle.is_open()
    }

    /// The dialog, which calls `open` with the link on Open anyway.
    pub fn dialog<V: 'static>(
        &self,
        prefix: &str,
        view: WeakEntity<V>,
        check: fn(&mut V) -> &mut LinkCheck,
        open: fn(&mut V, SharedString, &mut Context<V>),
        window: &mut Window,
        cx: &mut App,
    ) -> crate::ui::alert_dialog::AlertDialog {
        let (shown, real) = self
            .held
            .as_ref()
            .map(|(_, mismatch)| (mismatch.shown.clone(), mismatch.real.clone()))
            .unwrap_or_default();
        let texts = Confirm {
            id: prefix.to_string().into(),
            title: t!("link-check-title"),
            detail: t!("link-check-description", shown = shown, real = real),
            cancel: t!("link-check-back"),
            action: t!("link-check-open"),
            ..Default::default()
        };
        texts.show(&self.handle, window, cx).on_ok(move |_, _, cx| {
            view.update(cx, |this, cx| {
                if let Some((url, _)) = check(this).held.take() {
                    open(this, url, cx);
                }
            })
            .ok();
            true
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_label_naming_another_site_is_caught() {
        let body = "See [github.com/acme](https://elsewhere.example/login) now";
        assert_eq!(
            mismatch(body, "https://elsewhere.example/login"),
            Some(Mismatch {
                shown: "github.com".into(),
                real: "elsewhere.example".into()
            })
        );
    }

    #[test]
    fn honest_links_open_as_before() {
        for (body, url) in [
            (
                "[the docs](https://elsewhere.example)",
                "https://elsewhere.example",
            ),
            (
                "[www.GitHub.com](https://github.com/acme)",
                "https://github.com/acme",
            ),
            (
                "[github.com](https://docs.github.com/x)",
                "https://docs.github.com/x",
            ),
            ("https://example.org/a", "https://example.org/a"),
            (
                "[v1.2](https://example.org/releases)",
                "https://example.org/releases",
            ),
            (
                "[me@example.org](mailto:me@example.org)",
                "mailto:me@example.org",
            ),
        ] {
            assert_eq!(mismatch(body, url), None, "{body}");
        }
    }
}
