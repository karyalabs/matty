//! Links whose text names one site and go to another (#1644), as
//! `[github.com/acme](https://elsewhere.example)`: clicking one asks first
//! and shows where it really goes, as Outlook and Slack do. A link whose
//! text is words, or names the same site, opens as before.

use gpui_kit::{App, Context, SharedString, WeakEntity, Window};

use crate::channel::outgoing::{CheckTexts, check_dialog};
use crate::t;
use crate::ui::dialog::DialogHandle;

/// The site a link's text names and the one it goes to, when they differ.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mismatch {
    pub shown: String,
    pub real: String,
}

/// Whether the link to `url` in the Markdown `body` shows another site
/// in its text.
pub fn mismatch(body: &str, url: &str) -> Option<Mismatch> {
    let real = web_host(url)?;
    matty_markdown::link_labels(&matty_markdown::parse(body))
        .into_iter()
        .filter(|(link, _)| link == url)
        .find_map(|(_, label)| {
            let shown = label_host(&label)?;
            (!same_site(&shown, &real)).then(|| Mismatch {
                shown,
                real: real.clone(),
            })
        })
}

/// The host of an `http(s)` address, lowercased, without `www.`.
fn web_host(url: &str) -> Option<String> {
    let url = url::Url::parse(url).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    Some(bare(url.host_str()?))
}

/// The host a link's text reads as, when the text is one web address or
/// domain such as `github.com/acme` or `https://example.org`.
fn label_host(label: &str) -> Option<String> {
    let label = label.trim();
    if label.is_empty() || label.contains(char::is_whitespace) {
        return None;
    }
    let rest = label
        .strip_prefix("https://")
        .or_else(|| label.strip_prefix("http://"))
        .unwrap_or(label);
    let host = rest.split(['/', '?', '#', ':']).next()?;
    let labels: Vec<&str> = host.split('.').collect();
    let top = labels.last()?;
    let looks_like_domain = labels.len() >= 2
        && labels
            .iter()
            .all(|part| !part.is_empty() && part.chars().all(|c| c.is_alphanumeric() || c == '-'))
        && top.len() >= 2
        && top.chars().all(char::is_alphabetic);
    looks_like_domain.then(|| bare(host))
}

fn bare(host: &str) -> String {
    let host = host.to_lowercase();
    host.strip_prefix("www.")
        .map(str::to_string)
        .unwrap_or(host)
}

/// One host is the other or a subdomain of it: `docs.github.com` is
/// `github.com`'s.
fn same_site(a: &str, b: &str) -> bool {
    a == b || a.ends_with(&format!(".{b}")) || b.ends_with(&format!(".{a}"))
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
        if !self.handle.is_open() {
            return check_dialog(
                prefix,
                &self.handle,
                CheckTexts {
                    title: SharedString::default(),
                    description: SharedString::default(),
                    back: SharedString::default(),
                    send: SharedString::default(),
                },
                window,
                cx,
            );
        }
        let (shown, real) = self
            .held
            .as_ref()
            .map(|(_, mismatch)| (mismatch.shown.clone(), mismatch.real.clone()))
            .unwrap_or_default();
        let texts = CheckTexts {
            title: t!("link-check-title"),
            description: t!("link-check-description", shown = shown, real = real),
            back: t!("link-check-back"),
            send: t!("link-check-open"),
        };
        check_dialog(prefix, &self.handle, texts, window, cx).on_ok(move |_, _, cx| {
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
