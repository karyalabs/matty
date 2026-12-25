//! "Copy my open items" (#1747): one Markdown note of what is waiting on
//! the user, for a hand-over before leave or at the end of a shift:
//! messages waiting for a reply, saved messages with a do-by date,
//! scheduled messages, drafts by channel and this computer's reminders.
//! Drafts are listed by channel only, as their text is not sent yet.

use crate::window_host::WindowHost as _;
use gpui_kit::{Context, SharedString};

use super::MainWindow;

impl MainWindow {
    /// The channel's own name, never the user's name for it.
    fn open_item_place(&self, channel_id: &str) -> Option<String> {
        let row = self.live.as_ref()?.row(channel_id)?;
        let name = row.real_name.unwrap_or(row.name).to_string();
        Some(match row.kind {
            crate::sidebar::ChannelKind::Public | crate::sidebar::ChannelKind::Private => {
                format!("~{}", row.handle.map_or(name, |handle| handle.to_string()))
            }
            _ => name,
        })
    }

    /// `text` as a link to `post` when its permalink is known.
    fn open_item_link(&self, post: &str, text: &str) -> String {
        match self.permalink(post) {
            Some(link) => crate::channel::titled_link(text, &link),
            None => text.to_string(),
        }
    }

    pub(super) fn copy_open_items(&mut self, cx: &mut Context<Self>) {
        let now = crate::clock::now();
        let clock = crate::settings::ClockFormat::current(cx);
        let when = |at: i64| crate::scheduled::when_label(at, &now, clock).to_string();
        let short = |text: &str| {
            let line = text.lines().next().unwrap_or_default().trim();
            if line.chars().count() > 60 {
                format!("{}…", line.chars().take(59).collect::<String>())
            } else {
                line.to_string()
            }
        };
        let place = |this: &Self, channel: &str| {
            this.open_item_place(channel)
                .map(|place| format!(" in {place}")) // i18n-ignore: Markdown note
                .unwrap_or_default()
        };
        let settings = crate::settings::get(cx).clone();
        let account = settings
            .account
            .as_ref()
            .map(|account| account.data_key())
            .unwrap_or_default();
        let mut sections: Vec<(SharedString, Vec<String>)> = Vec::new();

        let waiting: Vec<String> = settings
            .nudges
            .iter()
            .filter(|nudge| nudge.account.is_empty() || nudge.account == account)
            .map(|nudge| {
                format!(
                    "- {}{} · {}",
                    self.open_item_link(&nudge.post_id, &short(&nudge.excerpt)),
                    place(self, &nudge.channel_id),
                    when(nudge.due_ms)
                )
            })
            .collect();
        sections.push((crate::t!("open-items-waiting"), waiting));

        let today = now.date();
        let mut dated: Vec<(jiff::civil::Date, String)> = crate::user_notes::due_dates(cx)
            .into_iter()
            .filter(|(post, _)| !crate::saved_done::done(post, cx))
            .map(|(post, date)| {
                let late = if date < today { " ⚠" } else { "" }; // i18n-ignore: a mark
                let line = format!(
                    "- {}{late} · {}",
                    self.open_item_link(&post, &crate::t!("open-items-saved-message")),
                    date.strftime("%a %b %-d")
                );
                (date, line)
            })
            .collect();
        dated.sort();
        sections.push((
            crate::t!("open-items-saved"),
            dated.into_iter().map(|(_, line)| line).collect(),
        ));

        let scheduled: Vec<String> = crate::scheduled::Scheduled::read(cx)
            .iter()
            .map(|post| {
                format!(
                    "- \"{}\"{} · {}",
                    short(&post.message),
                    place(self, &post.channel_id),
                    when(post.scheduled_at)
                )
            })
            .collect();
        sections.push((crate::t!("open-items-scheduled"), scheduled));

        // From the book, as the sidebar leaves out the channel on screen
        // and drafts in threads.
        let mut drafts: Vec<String> = crate::composer_draft::DraftBook::all(cx)
            .iter()
            .filter_map(|(key, _)| self.open_item_place(&key.channel_id))
            .map(|place| format!("- {place}"))
            .collect();
        drafts.sort();
        drafts.dedup();
        sections.push((crate::t!("open-items-drafts"), drafts));

        let memos: Vec<String> = settings
            .memos
            .iter()
            .map(|memo| format!("- {} · {}", short(&memo.text), when(memo.due_ms)))
            .collect();
        sections.push((crate::t!("open-items-reminders"), memos));

        let count: usize = sections.iter().map(|(_, lines)| lines.len()).sum();
        let mut note = vec![format!(
            "**{}**",
            crate::t!(
                "open-items-title",
                date = today.strftime("%a %b %-d").to_string()
            )
        )];
        for (heading, lines) in sections.into_iter().filter(|(_, lines)| !lines.is_empty()) {
            note.push(String::new());
            note.push(format!("**{heading}**"));
            note.extend(lines);
        }
        if count == 0 {
            note.push(String::new());
            note.push(crate::t!("open-items-none").to_string());
        }
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(note.join("\n")));
        self.toast(
            "open-items",
            crate::t!("open-items-copied", count = count),
            5,
            cx,
        );
    }
}

#[cfg(test)]
mod tests {
    use crate::composer_draft::{DraftBook, DraftKey, Kept};

    /// A message half written in the channel on screen and a reply in a
    /// thread are as unsent as any other draft.
    #[gpui_kit::test]
    fn the_note_lists_every_channel_with_a_draft(cx: &mut gpui_kit::TestAppContext) {
        let (main, sender, cx) = super::super::switch_tests::launch(cx);
        std::mem::forget(sender);
        main.update_in(cx, |this, window, cx| {
            this.open_channel("town".into(), window, cx);
            for key in [
                DraftKey::channel("town"),
                DraftKey::thread("general", "root"),
                DraftKey::thread("general", "other"),
            ] {
                let text = "Half a".into();
                let kept = Kept {
                    text,
                    ..Kept::default()
                };
                DraftBook::put(key, kept, cx);
            }
        });
        cx.run_until_parked();
        main.update(cx, |this, cx| {
            this.refresh_drafts(cx);
            this.copy_open_items(cx);
        });
        let note = cx.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()));
        let note = note.unwrap();
        assert!(note.ends_with("- ~general\n- ~town"), "{note}");
    }
}
