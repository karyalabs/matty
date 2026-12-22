//! The channel composer's message priority and scheduling (#220); see
//! [`crate::priority`] and [`crate::scheduled`].

use gpui_icons::LucideIcon;
use gpui_kit::{AnyElement, AppContext as _, Context, Entity, SharedString, Window};

use super::{
    ChannelCommand, ChannelEvent, ChannelView, Post, PostKind, PostStatus, format_bar, jump_date,
};
use crate::attachments::{PostFile, SendGate};
use crate::menu_commands;
use crate::priority::{Choice, Features};
use crate::scheduled::{ScheduleDialog, ScheduleDialogEvent};
use crate::t;
use crate::ui::menu::MenuItem;

/// The schedule dialog for a channel composer, already wired to it.
pub(super) fn schedule_dialog(
    window: &mut Window,
    cx: &mut Context<ChannelView>,
) -> (Entity<ScheduleDialog>, gpui_kit::Subscription) {
    let dialog = cx.new(|cx| ScheduleDialog::new(window, cx).with_repeat(window, cx));
    let subscription = cx.subscribe_in(
        &dialog,
        window,
        |this: &mut ChannelView, _, event: &ScheduleDialogEvent, window, cx| {
            let ScheduleDialogEvent::Confirm { at, weeks, .. } = event;
            this.schedule_weekly(*at, *weeks, window, cx);
        },
    );
    (dialog, subscription)
}

/// The dialog behind "Remind me → Custom…" (#1021): its pick sets the
/// reminder for the post it was opened on.
pub(super) fn remind_dialog(
    window: &mut Window,
    cx: &mut Context<ChannelView>,
) -> (Entity<ScheduleDialog>, gpui_kit::Subscription) {
    let dialog = cx.new(|cx| ScheduleDialog::new(window, cx).for_reminder());
    let subscription = cx.subscribe(
        &dialog,
        |this: &mut ChannelView, _, event: &ScheduleDialogEvent, cx| {
            let ScheduleDialogEvent::Confirm { at, .. } = event;
            if let Some(post) = this.remind_post.take() {
                cx.emit(ChannelEvent::Remind {
                    post,
                    at: crate::channel::RemindAt::At(at / 1000),
                });
            }
        },
    );
    (dialog, subscription)
}

impl ChannelView {
    /// Opens the reminder dialog for `post`.
    pub(super) fn pick_reminder(
        &mut self,
        post: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.remind_post = Some(post);
        self.remind_dialog
            .update(cx, |dialog, cx| dialog.open(None, None, window, cx));
    }
}

/// Mattermost asks before a channel-wide mention in a channel with more
/// members than this (`Constants.NOTIFY_ALL_MEMBERS`).
const CHANNEL_WIDE_ASK_ABOVE: usize = 5;

/// Whether `text` says @all, @channel or @here outside code, as the web
/// app's `containsAtChannel` reads it.
pub(crate) fn mentions_channel_wide(text: &str) -> bool {
    outside_code(text).any(channel_wide_in)
}

/// The parts of `text` outside code fences and code spans.
fn outside_code(text: &str) -> impl Iterator<Item = &str> {
    let mut fences = matty_markdown::Fences::new();
    text.lines()
        .filter(move |line| !fences.code_line(line))
        .flat_map(|line| line.split('`').step_by(2))
}

/// The `@handles` in `text` outside code, lowercase and each once, as
/// group mentions are written: letters, digits, `.`, `-` and `_`, less a
/// sentence's closing dot.
fn mentioned_handles(text: &str) -> Vec<String> {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let handle = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_');
    let mut found: Vec<String> = Vec::new();
    for part in outside_code(text) {
        for (at, _) in part.match_indices('@') {
            // A word or path runs into it: mail@host, medium.com/@name.
            if part[..at]
                .chars()
                .next_back()
                .is_some_and(|c| word(c) || c == '/')
            {
                continue;
            }
            let rest = &part[at + 1..];
            let end = rest.find(|c: char| !handle(c)).unwrap_or(rest.len());
            let name = rest[..end].trim_end_matches('.').to_lowercase();
            if !name.is_empty() && !found.contains(&name) {
                found.push(name);
            }
        }
    }
    found
}

/// The groups `text` mentions, and how many people they have between
/// them, when that is more than Mattermost sends without asking.
fn groups_to_ask_about(
    text: &str,
    groups: &[matty_api::models::Group],
) -> Option<(Vec<String>, i64)> {
    let mentioned: Vec<&matty_api::models::Group> = mentioned_handles(text)
        .iter()
        .filter_map(|handle| {
            groups
                .iter()
                .find(|group| group.name.eq_ignore_ascii_case(handle))
        })
        .collect();
    let members: i64 = mentioned.iter().map(|group| group.member_count).sum();
    (members > CHANNEL_WIDE_ASK_ABOVE as i64).then(|| {
        (
            mentioned
                .iter()
                .map(|group| format!("@{}", group.name))
                .collect(),
            members,
        )
    })
}

/// Whom sending `text` reaches (#1531), for the line above the composer:
/// everyone for `@all` or `@channel`, those online for `@here`, a user
/// group with its size, and each person `person` knows by name. Handles
/// no one answers to, mentions moderation turned off, and the viewer's
/// own mention reach nobody and are left out.
pub(super) fn reach(
    text: &str,
    members: usize,
    rights: (bool, bool),
    person: impl Fn(&str) -> Option<String>,
    groups: &[matty_api::models::Group],
    me: &str,
) -> Vec<Reach> {
    let (no_channel_mentions, no_group_mentions) = rights;
    let mut reached: Vec<Reach> = Vec::new();
    let mut push = |item: Reach| {
        if !reached.contains(&item) {
            reached.push(item);
        }
    };
    for handle in mentioned_handles(text) {
        match handle.as_str() {
            "all" | "channel" if !no_channel_mentions => push(Reach::Everyone(members)),
            "here" if !no_channel_mentions => push(Reach::Online),
            "all" | "channel" | "here" => {}
            _ if handle.eq_ignore_ascii_case(me) => {}
            _ => {
                if let Some(group) = groups
                    .iter()
                    .find(|group| group.name.eq_ignore_ascii_case(&handle))
                {
                    if !no_group_mentions {
                        push(Reach::Group {
                            name: group.name.clone(),
                            members: usize::try_from(group.member_count).unwrap_or(0),
                        });
                    }
                    continue;
                }
                // A word no one answers to (a package scope, a typo)
                // notifies nobody, so it is not named.
                if let Some(name) = person(&handle) {
                    push(Reach::Person(name));
                }
            }
        }
    }
    // The widest reach leads: it is the one worth a second look.
    reached.sort_by_key(|item| match item {
        Reach::Everyone(_) => 0,
        Reach::Online => 1,
        Reach::Group { .. } => 2,
        Reach::Person(_) => 3,
    });
    reached
}

/// One kind of recipient in [`reach`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Reach {
    Everyone(usize),
    Online,
    Group { name: String, members: usize },
    Person(String),
}

impl Reach {
    /// A name in a list: a person, or a group with its size.
    fn name(&self) -> Option<String> {
        use crate::t;
        match self {
            Self::Group { name, members } => {
                Some(t!("chan-reach-group", name = name.clone(), count = *members).to_string())
            }
            Self::Person(name) => Some(name.clone()),
            Self::Everyone(_) | Self::Online => None,
        }
    }
}

/// The most recipients the line names before "and N more".
const REACH_NAMED: usize = 4;

/// "Notifies Ada Lovelace, @backend (14)", or `None` when the draft
/// notifies nobody. Everyone in the channel covers every other name.
pub(super) fn reach_line(reached: &[Reach]) -> Option<SharedString> {
    use crate::t;
    if let Some(Reach::Everyone(count)) = reached.first() {
        return Some(t!("chan-reach-everyone", count = *count));
    }
    let online = reached.first() == Some(&Reach::Online);
    let names: Vec<String> = reached.iter().filter_map(Reach::name).collect();
    let more = names.len().saturating_sub(REACH_NAMED);
    let names = names
        .into_iter()
        .take(REACH_NAMED)
        .collect::<Vec<_>>()
        .join(&t!("chan-reach-separator"));
    Some(match (online, names.is_empty(), more) {
        (true, true, _) => t!("chan-reach-online"),
        (true, false, 0) => t!("chan-reach-online-and", names = names),
        (true, false, more) => t!("chan-reach-online-and-more", names = names, count = more),
        (false, true, _) => return None,
        (false, false, 0) => t!("chan-reach", names = names),
        (false, false, more) => t!("chan-reach-more", names = names, count = more),
    })
}

/// What sending an urgent post with persistent notifications needs first,
/// as the web app checks it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum PersistentAsk {
    /// "Send persistent notifications?", naming the person in a DM.
    Confirm { person: Option<SharedString> },
    /// @all, @channel or @here can't be used: the mention as written.
    ChannelWide(String),
    /// Nobody is mentioned.
    TooFew,
    /// More people mentioned than the server allows.
    TooMany { max: u64, count: u64 },
}

/// Who `text` notifies persistently: each mentioned person once, a group
/// as its members.
fn persistent_recipients(text: &str, groups: &[matty_api::models::Group]) -> u64 {
    mentioned_handles(text)
        .iter()
        .filter(|handle| !["all", "channel", "here"].contains(&handle.as_str()))
        .map(|handle| {
            groups
                .iter()
                .find(|group| group.name.eq_ignore_ascii_case(handle))
                .map_or(1, |group| u64::try_from(group.member_count).unwrap_or(0))
        })
        .sum()
}

/// The check for persistent notifications on `text`: in a DM with
/// `person` only the confirmation, elsewhere the mentions decide.
pub(super) fn persistent_ask(
    text: &str,
    person: Option<SharedString>,
    max: u64,
    groups: &[matty_api::models::Group],
) -> PersistentAsk {
    if person.is_some() {
        return PersistentAsk::Confirm { person };
    }
    if let Some(mention) = first_channel_wide(text) {
        return PersistentAsk::ChannelWide(mention);
    }
    match persistent_recipients(text, groups) {
        0 => PersistentAsk::TooFew,
        count if count > max => PersistentAsk::TooMany { max, count },
        _ => PersistentAsk::Confirm { person: None },
    }
}

/// The first @all, @channel or @here in `text` outside code, as written.
fn first_channel_wide(text: &str) -> Option<String> {
    mentioned_handles(text)
        .into_iter()
        .find(|handle| ["all", "channel", "here"].contains(&handle.as_str()))
        .map(|handle| format!("@{handle}"))
}

fn channel_wide_in(text: &str) -> bool {
    // `\B@(all|channel|here)\b` in the web app.
    let word = |c: char| c.is_alphanumeric() || c == '_';
    text.match_indices('@').any(|(at, _)| {
        if text[..at].chars().next_back().is_some_and(word) {
            return false;
        }
        let rest = &text[at + 1..];
        ["all", "channel", "here"].iter().any(|name| {
            rest.get(..name.len())
                .is_some_and(|head| head.eq_ignore_ascii_case(name))
                && !rest[name.len()..].chars().next().is_some_and(word)
        })
    })
}

/// `s/old/new/` (#1501): the text to find and its replacement, when the
/// whole message is one such line with something to find. A path like
/// `s/foo/bar/baz` or a message with more in it is plain text.
pub(crate) fn substitution(text: &str) -> Option<(&str, &str)> {
    let text = text.trim();
    if text.contains('\n') {
        return None;
    }
    let inner = text.strip_prefix("s/")?.strip_suffix('/')?;
    let (old, new) = inner.split_once('/')?;
    (!old.is_empty() && !new.contains('/')).then_some((old, new))
}

/// `body` with the first `old` replaced by `new`, if it holds `old` and
/// something is left.
pub(crate) fn substituted(body: &str, old: &str, new: &str) -> Option<String> {
    let changed = body.replacen(old, new, 1);
    (body.contains(old) && !changed.trim().is_empty()).then_some(changed)
}

/// Credentials people paste by mistake (#1504): private keys and the
/// token shapes of AWS, GitHub, Slack, Stripe, Google and JWTs. Unlike the
/// attachment check this looks inside code too, where keys get pasted.
static SECRET: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
    regex::Regex::new(
        r"(?x)
        -----BEGIN\ [A-Z\ ]*PRIVATE\ KEY(?:\ BLOCK)?-----
        | \b(?:AKIA|ASIA)[0-9A-Z]{16}\b
        | \bgh[pousr]_[A-Za-z0-9]{36,}\b
        | \bgithub_pat_[A-Za-z0-9_]{22,}
        | \bxox[abprs]-[A-Za-z0-9-]{10,}
        | \b[sr]k_live_[A-Za-z0-9]{16,}
        | \bAIza[0-9A-Za-z_-]{35}
        | \beyJ[A-Za-z0-9_-]{10,}\.eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}
        ",
    )
    .expect("valid secret pattern") // i18n-ignore: a bug, never shown
});

/// Whether `text` looks like it holds a secret (#1504).
pub(crate) fn mentions_secret(text: &str) -> bool {
    SECRET.is_match(text)
}

/// A question asked before a message goes (#1492, #1504): its title,
/// what it says, and its two buttons.
pub(crate) struct CheckTexts {
    pub title: SharedString,
    pub description: SharedString,
    pub back: SharedString,
    pub send: SharedString,
}

impl CheckTexts {
    pub(crate) fn no_file() -> Self {
        use crate::t;
        Self {
            title: t!("chan-no-file-title"),
            description: t!("chan-no-file-description"),
            back: t!("chan-no-file-back"),
            send: t!("chan-no-file-send"),
        }
    }

    pub(crate) fn duplicate() -> Self {
        use crate::t;
        Self {
            title: t!("chan-duplicate-title"),
            description: t!("chan-duplicate-description"),
            back: t!("chan-no-file-back"),
            send: t!("chan-duplicate-send"),
        }
    }

    pub(crate) fn secret() -> Self {
        use crate::t;
        Self {
            title: t!("chan-secret-title"),
            description: t!("chan-secret-description"),
            back: t!("chan-no-file-back"),
            send: t!("chan-no-file-send"),
        }
    }
}

/// How long a message counts as just sent, for the duplicate check.
const REPEAT_WINDOW_MS: i64 = 30_000;

/// Whether `text` repeats one of the user's own messages among `posts`
/// sent in the last half minute, or still sending (#1537). Short answers
/// such as "ok" or "+1" are often sent twice on purpose.
pub(crate) fn repeats_recent<'a>(
    posts: impl IntoIterator<Item = &'a Post>,
    text: &str,
    now_ms: i64,
) -> bool {
    let text = text.trim();
    if text.chars().count() < 4 {
        return false;
    }
    posts.into_iter().any(|post| {
        post.mine
            && post.body.trim() == text
            && match post.status {
                PostStatus::Pending => true,
                PostStatus::Sent => {
                    post.created_ms > 0 && now_ms - post.created_ms < REPEAT_WINDOW_MS
                }
                // A failed one never arrived: Retry is the way to send it.
                PostStatus::Failed | PostStatus::Ephemeral => false,
            }
    })
}

/// The `@handle`s typed in `text`, outside code, with their byte ranges
/// (without the `@`). A handle ends where Mattermost's does; a trailing
/// dot is punctuation.
fn typed_handles(text: &str) -> Vec<(std::ops::Range<usize>, &str)> {
    let mut found = Vec::new();
    let mut fences = matty_markdown::Fences::new();
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        let start = offset;
        offset += line.len();
        if fences.code_line(line) {
            continue;
        }
        let mut code = false;
        let mut chars = line.char_indices().peekable();
        let mut previous: Option<char> = None;
        while let Some((at, character)) = chars.next() {
            if character == '`' {
                code = !code;
            } else if character == '@'
                && !code
                && !previous.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '.')
            {
                let from = at + 1;
                let mut to = from;
                while let Some(&(next_at, next)) = chars.peek() {
                    if next.is_ascii_alphanumeric() || matches!(next, '.' | '_' | '-') {
                        to = next_at + next.len_utf8();
                        chars.next();
                    } else {
                        break;
                    }
                }
                let handle = line[from..to].trim_end_matches('.');
                if !handle.is_empty() {
                    let from = start + from;
                    found.push((from..from + handle.len(), &text[from..from + handle.len()]));
                }
                previous = None;
                continue;
            }
            previous = Some(character);
        }
    }
    found
}

/// Letters to change to turn `a` into `b`, up to `limit` (more is
/// `limit + 1`).
fn edit_distance(a: &str, b: &str, limit: usize) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    if a.len().abs_diff(b.len()) > limit {
        return limit + 1;
    }
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, left) in a.iter().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, right) in b.iter().enumerate() {
            let above = row[j + 1];
            row[j + 1] = if left == right {
                diagonal
            } else {
                1 + diagonal.min(above).min(row[j])
            };
            diagonal = above;
        }
    }
    row[b.len()].min(limit + 1)
}

/// A mention in `text` that names nobody in `names` (the channel's
/// members' usernames) or `others` (groups and other real handles), but is a slip away from one member
/// (#1853): the handle as typed and the one meant. Only a near miss with
/// one clear answer counts; `@here`, `@channel` and `@all` are never
/// mistyped.
pub(crate) fn mistyped_mention(
    text: &str,
    names: &[&str],
    others: &[&str],
) -> Option<(String, String)> {
    const SPECIAL: [&str; 3] = ["here", "channel", "all"];
    for (_, typed) in typed_handles(text) {
        let lower = typed.to_lowercase();
        if SPECIAL.contains(&lower.as_str())
            || names
                .iter()
                .chain(others)
                .any(|name| name.eq_ignore_ascii_case(&lower))
        {
            continue;
        }
        let limit = if lower.chars().count() <= 5 { 1 } else { 2 };
        let mut best: Option<(usize, &str)> = None;
        let mut tied = false;
        for name in names {
            let distance = edit_distance(&lower, &name.to_lowercase(), limit);
            if distance > limit {
                continue;
            }
            match best {
                Some((closest, _)) if distance > closest => {}
                Some((closest, _)) if distance == closest => tied = true,
                _ => {
                    best = Some((distance, name));
                    tied = false;
                }
            }
        }
        if let Some((_, meant)) = best
            && !tied
        {
            return Some((typed.to_owned(), meant.to_owned()));
        }
    }
    None
}

/// `text` with each `@typed` mention changed to `@meant` (#1853).
pub(crate) fn fix_mention(text: &str, typed: &str, meant: &str) -> String {
    let mut fixed = String::with_capacity(text.len());
    let mut kept = 0;
    for (range, handle) in typed_handles(text) {
        if handle == typed {
            fixed.push_str(&text[kept..range.start]);
            fixed.push_str(meant);
            kept = range.end;
        }
    }
    fixed.push_str(&text[kept..]);
    fixed
}

/// The dialog for a question asked before a message goes; the caller
/// says what OK does. `prefix` scopes its element ids.
pub(crate) fn check_dialog(
    prefix: &str,
    handle: &crate::ui::dialog::DialogHandle,
    texts: CheckTexts,
    window: &mut Window,
    cx: &mut gpui_kit::App,
) -> crate::ui::alert_dialog::AlertDialog {
    use crate::ui::{
        alert_dialog::{alert_dialog, alert_dialog_action, alert_dialog_cancel},
        button::ButtonVariant,
        dialog::{dialog_description, dialog_popup, dialog_title},
        theme::UiTheme,
    };
    use gpui_kit::{ElementId, ParentElement as _, Styled as _, div};
    if !handle.is_open() {
        return alert_dialog(
            ElementId::Name(prefix.to_string().into()),
            handle,
            div(),
            window,
            cx,
        );
    }
    let id = |part: &str| ElementId::Name(format!("{prefix}.{part}").into());
    let theme = UiTheme::read(cx).clone();
    let popup = dialog_popup(id("popup"), texts.title.clone(), cx)
        .child(dialog_title(id("title"), cx).child(texts.title))
        .child(dialog_description(id("description"), cx).child(texts.description))
        .child(
            div()
                .flex()
                .justify_end()
                .gap(theme.space(2.))
                .pt(theme.space(2.))
                .child(
                    alert_dialog_cancel(id("cancel"))
                        .variant(ButtonVariant::Outline)
                        .label(texts.back),
                )
                .child(alert_dialog_action(id("confirm")).label(texts.send)),
        );
    alert_dialog(
        ElementId::Name(prefix.to_string().into()),
        handle,
        popup,
        window,
        cx,
    )
}

/// Whether `text` says a file is attached (#1492), as Gmail's check
/// does: "attached", "attachment(s)" or "attaching" outside quotes and
/// code. English only.
pub(crate) fn mentions_attachment(text: &str) -> bool {
    let mut fences = matty_markdown::Fences::new();
    text.lines().any(|line| {
        let trimmed = line.trim_start();
        if fences.code_line(line) {
            return false;
        }
        if trimmed.starts_with('>') || line.starts_with("    ") {
            return false;
        }
        // Inline code spans: every other piece between backticks. Links
        // name their own paths (".../attachments/1").
        line.split('`').step_by(2).any(|prose| {
            prose
                .split_whitespace()
                .filter(|token| !token.contains("://") && !token.starts_with("www."))
                .flat_map(|token| token.split(|c: char| !c.is_alphanumeric()))
                .any(|word| {
                    ["attached", "attachment", "attachments", "attaching"]
                        .iter()
                        .any(|keyword| word.eq_ignore_ascii_case(keyword))
                })
        })
    })
}

impl ChannelView {
    /// Whether sending `text` here first asks "Notify everyone?" (#960),
    /// or, as the web app does, before a mention of groups with more than
    /// five people between them.
    pub(super) fn asks_channel_wide(&self, text: &str, cx: &Context<Self>) -> bool {
        if !Features::read(cx).confirm_channel_wide {
            return false;
        }
        let rights = self
            .model
            .as_ref()
            .map(|channel| channel.rights)
            .unwrap_or_default();
        // Mentions moderation took away notify nobody, so there is nothing
        // to confirm, as in the official client.
        if mentions_channel_wide(text) && !rights.no_channel_mentions {
            return self
                .model
                .as_ref()
                .is_some_and(|channel| channel.members > CHANNEL_WIDE_ASK_ABOVE);
        }
        !rights.no_group_mentions
            && groups_to_ask_about(text, crate::user_groups::UserGroups::read(cx)).is_some()
    }

    /// Whether the post about to go asks for persistent notifications:
    /// then [`persistent_ask`] decides what to say first.
    pub(super) fn asks_persistent(&self, text: &str, cx: &Context<Self>) -> Option<PersistentAsk> {
        let features = Features::read(cx);
        let persistent = self
            .priority
            .to_api(features)
            .is_some_and(|priority| priority.persistent_notifications);
        if !persistent {
            return None;
        }
        let person = self.model.as_ref().and_then(|channel| {
            matches!(channel.kind, super::ChannelKind::Direct { .. }).then(|| channel.name.clone())
        });
        Some(persistent_ask(
            text,
            person,
            features.max_recipients,
            crate::user_groups::UserGroups::read(cx),
        ))
    }

    pub(super) fn persistent_dialog(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl gpui_kit::IntoElement + use<> {
        use crate::t;
        use crate::ui::{
            alert_dialog::{alert_dialog, alert_dialog_action, alert_dialog_cancel},
            button::ButtonVariant,
            dialog::{dialog_description, dialog_popup, dialog_title},
            theme::UiTheme,
        };
        use gpui_kit::{ParentElement as _, Styled as _, div, prelude::FluentBuilder as _};
        let theme = UiTheme::read(cx).clone();
        let interval = Features::read(cx).interval_minutes;
        let ask = self.persistent_ask.clone().unwrap_or(PersistentAsk::TooFew);
        let (title, description, sends) = match &ask {
            PersistentAsk::Confirm {
                person: Some(person),
            } => (
                t!("persistent-confirm-title"),
                t!(
                    "persistent-confirm-person",
                    person = person.to_string(),
                    count = interval
                ),
                true,
            ),
            PersistentAsk::Confirm { person: None } => (
                t!("persistent-confirm-title"),
                t!("persistent-confirm-description", count = interval),
                true,
            ),
            PersistentAsk::ChannelWide(mention) => (
                t!("persistent-channel-wide", mention = mention.clone()),
                SharedString::default(),
                false,
            ),
            PersistentAsk::TooFew => (
                t!("persistent-too-few-title"),
                t!("persistent-too-few-description"),
                false,
            ),
            PersistentAsk::TooMany { max, count } => (
                t!("persistent-too-many-title"),
                t!(
                    "persistent-too-many-description",
                    max = *max,
                    count = *count
                ),
                false,
            ),
        };
        let mut buttons = div()
            .flex()
            .justify_end()
            .gap(theme.space(2.))
            .pt(theme.space(2.));
        if sends {
            buttons = buttons
                .child(
                    alert_dialog_cancel("channel.persistent.cancel")
                        .variant(ButtonVariant::Outline)
                        .label(t!("chan-cancel")),
                )
                .child(
                    alert_dialog_action("channel.persistent.confirm").label(t!("persistent-send")),
                );
        } else {
            buttons = buttons.child(
                alert_dialog_action("channel.persistent.confirm").label(t!("persistent-got-it")),
            );
        }
        let popup = dialog_popup("channel.persistent.popup", t!("priority-persistent"), cx)
            .child(dialog_title("channel.persistent.title", cx).child(title))
            .when(!description.is_empty(), |popup| {
                popup.child(
                    dialog_description("channel.persistent.description", cx).child(description),
                )
            })
            .child(buttons);
        let view = cx.entity().downgrade();
        alert_dialog("channel.persistent", &self.persistent, popup, window, cx).on_ok(
            move |_, window, cx| {
                view.update(cx, |this, cx| {
                    let ask = this.persistent_ask.take();
                    let text = this.held_send.take();
                    if let (Some(PersistentAsk::Confirm { .. }), Some(text)) = (ask, text) {
                        this.send_confirmed(text, window, cx);
                    }
                })
                .ok();
                true
            },
        )
    }

    pub(super) fn channel_wide_dialog(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl gpui_kit::IntoElement + use<> {
        use crate::t;
        use crate::ui::{
            alert_dialog::{alert_dialog, alert_dialog_action, alert_dialog_cancel},
            button::ButtonVariant,
            dialog::{dialog_description, dialog_popup, dialog_title},
            theme::UiTheme,
        };
        use gpui_kit::{ParentElement as _, Styled as _, div};
        let theme = UiTheme::read(cx).clone();
        let members = self.model.as_ref().map_or(0, |channel| channel.members);
        let timezones = self.model.as_ref().map_or(0, |channel| channel.timezones);
        let groups = self
            .held_send
            .as_ref()
            .filter(|text| !mentions_channel_wide(text))
            .and_then(|text| groups_to_ask_about(text, crate::user_groups::UserGroups::read(cx)));
        let asks_groups = groups.is_some();
        let (title, description) = match groups {
            Some((names, people)) => (
                t!(
                    "chan-groups-title",
                    count = names.len(),
                    mention = names.first().cloned().unwrap_or_default()
                ),
                t!(
                    "chan-groups-description",
                    mentions = names.join(", "),
                    count = people
                ),
            ),
            // The web app also says how many time zones they are in, so
            // nobody pings a team that is asleep without knowing.
            None if timezones > 0 => (
                t!("chan-wide-title"),
                t!(
                    "chan-wide-description-zones",
                    count = members,
                    zones = timezones
                ),
            ),
            None => (
                t!("chan-wide-title"),
                t!("chan-wide-description", count = members),
            ),
        };
        // Who won't see it soon (#1808): counted among loaded members.
        let away = self
            .model
            .as_ref()
            .filter(|_| !asks_groups)
            .and_then(|channel| {
                let out = channel
                    .profiles
                    .iter()
                    .filter(|profile| {
                        !profile.own && profile.presence == crate::sidebar::Presence::OutOfOffice
                    })
                    .count();
                (out > 0).then(|| {
                    if channel.profiles.len() < channel.members {
                        t!("chan-wide-ooo-at-least", count = out)
                    } else {
                        t!("chan-wide-ooo", count = out)
                    }
                })
            });
        let popup = dialog_popup("channel.wide.popup", t!("chan-wide-label"), cx)
            .child(dialog_title("channel.wide.title", cx).child(title))
            .child(dialog_description("channel.wide.description", cx).child(description))
            .children(away.map(|away| dialog_description("channel.wide.away", cx).child(away)))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(theme.space(2.))
                    .pt(theme.space(2.))
                    .child(
                        alert_dialog_cancel("channel.wide.cancel")
                            .variant(ButtonVariant::Outline)
                            .label(t!("chan-cancel")),
                    )
                    .child(alert_dialog_action("channel.wide.confirm").label(t!("chan-wide-send"))),
            );
        let view = cx.entity().downgrade();
        alert_dialog("channel.wide", &self.channel_wide, popup, window, cx).on_ok(
            move |_, window, cx| {
                view.update(cx, |this, cx| {
                    if let Some(text) = this.held_send.take() {
                        this.send_confirmed(text, window, cx);
                    }
                })
                .ok();
                true
            },
        )
    }
    /// "Send without a file?" (#1492): the message mentions an
    /// attachment and the tray is empty.
    pub(super) fn no_attachment_dialog(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl gpui_kit::IntoElement + use<> {
        let view = cx.entity().downgrade();
        check_dialog(
            "channel.no-file",
            &self.no_attachment,
            CheckTexts::no_file(),
            window,
            cx,
        )
        .on_ok(move |_, window, cx| {
            view.update(cx, |this, cx| {
                if let Some(text) = this.held_send.take() {
                    this.send_checked(text, window, cx);
                }
            })
            .ok();
            true
        })
    }

    /// "You just sent this" (#1537): sends past it to the other
    /// questions.
    pub(super) fn duplicate_dialog(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl gpui_kit::IntoElement + use<> {
        let view = cx.entity().downgrade();
        check_dialog(
            "channel.duplicate",
            &self.duplicate,
            CheckTexts::duplicate(),
            window,
            cx,
        )
        .on_ok(move |_, window, cx| {
            view.update(cx, |this, cx| {
                if let Some(text) = this.held_send.take() {
                    this.send_past_duplicate(text, window, cx);
                }
            })
            .ok();
            true
        })
    }

    /// "Share a link to a private message?" (#2035): Send anyway goes
    /// on to the other questions, Go back keeps the draft.
    pub(super) fn private_link_dialog(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl gpui_kit::IntoElement + use<> {
        use crate::t;
        let view = cx.entity().downgrade();
        let place = self.private_link.clone().unwrap_or_default();
        check_dialog(
            "channel.private-link",
            &self.private_link_check,
            CheckTexts {
                title: t!("chan-private-link-title"),
                description: t!("chan-private-link-description", place = place.to_string()),
                back: t!("chan-no-file-back"),
                send: t!("chan-private-link-send"),
            },
            window,
            cx,
        )
        .on_ok(move |_, window, cx| {
            view.update(cx, |this, cx| {
                this.private_link = None;
                if let Some(text) = this.held_send.take() {
                    this.send_past_private_link(text, window, cx);
                }
            })
            .ok();
            true
        })
    }

    /// "Did you mean @…?" (#1853): Use @… sends the message with the
    /// mention fixed, Send as written sends it as it is, Go back keeps
    /// it in the composer.
    pub(super) fn mistyped_dialog(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl gpui_kit::IntoElement + use<> {
        use crate::t;
        use crate::ui::{
            alert_dialog::{alert_dialog, alert_dialog_action, alert_dialog_cancel},
            button::{Button, ButtonVariant},
            dialog::{dialog_description, dialog_popup, dialog_title},
            theme::UiTheme,
        };
        use gpui_kit::{ParentElement as _, Styled as _, div};
        let (typed, meant) = self.mistyped.clone().unwrap_or_default();
        let theme = UiTheme::read(cx).clone();
        let title = t!("chan-mistyped-title", name = meant.clone());
        let view = cx.entity().downgrade();
        let popup = dialog_popup("channel.mistyped.popup", title.clone(), cx)
            .child(dialog_title("channel.mistyped.title", cx).child(title))
            .child(
                dialog_description("channel.mistyped.description", cx)
                    .child(t!("chan-mistyped-description", typed = typed.clone())),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(theme.space(2.))
                    .pt(theme.space(2.))
                    .child(
                        alert_dialog_cancel("channel.mistyped.cancel")
                            .label(t!("chan-no-file-back")),
                    )
                    .child(
                        Button::new("channel.mistyped.as-written")
                            .variant(ButtonVariant::Outline)
                            .label(t!("chan-mistyped-as-written"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.mistyped_check.close(window, cx);
                                this.mistyped = None;
                                if let Some(text) = this.held_send.take() {
                                    this.send_past_mistyped(text, window, cx);
                                }
                            })),
                    )
                    .child(
                        alert_dialog_action("channel.mistyped.fix")
                            .label(t!("chan-mistyped-fix", name = meant)),
                    ),
            );
        alert_dialog("channel.mistyped", &self.mistyped_check, popup, window, cx).on_ok(
            move |_, window, cx| {
                view.update(cx, |this, cx| {
                    let fix = this.mistyped.take();
                    if let (Some(text), Some((typed, meant))) = (this.held_send.take(), fix) {
                        let fixed: SharedString = fix_mention(&text, &typed, &meant).into();
                        this.send_past_mistyped(fixed, window, cx);
                    }
                })
                .ok();
                true
            },
        )
    }

    /// "Send to this channel?" (#1669): names the channel by its own
    /// name, not one the user gave it, then sends past it to the secret
    /// check, or schedules the message held for it.
    pub(super) fn guard_dialog(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl gpui_kit::IntoElement + use<> {
        use crate::t;
        let view = cx.entity().downgrade();
        let name = self
            .model
            .as_ref()
            .map(|model| model.name.to_string())
            .unwrap_or_default();
        // Asked by the rule for channels others read (#1812): say why.
        let by_rule = self.model.as_ref().and_then(|model| {
            let settings = crate::settings::SettingsStore::global(cx).read(cx).get();
            (!settings.guards(&model.id)).then_some(model)
        });
        let description = match by_rule {
            Some(model) if model.shared => t!("chan-guard-shared", channel = name.clone()),
            Some(model) => t!(
                "chan-guard-guests",
                channel = name.clone(),
                count = model.guests
            ),
            None => t!("chan-guard-description", channel = name.clone()),
        };
        let texts = CheckTexts {
            title: t!("chan-guard-title", channel = name.clone()),
            description,
            back: t!("chan-no-file-back"),
            send: t!("chan-guard-send"),
        };
        check_dialog("channel.guard", &self.send_guard, texts, window, cx).on_ok(
            move |_, window, cx| {
                view.update(cx, |this, cx| match this.held_schedule.take() {
                    Some(at) => this.schedule_past_guard(at, window, cx),
                    None => {
                        if let Some(text) = this.held_send.take() {
                            this.send_past_guard(text, window, cx);
                        }
                    }
                })
                .ok();
                true
            },
        )
    }

    /// "This looks like a secret" (#1504): sends past it to the
    /// attachment check, or schedules the message held for it.
    pub(super) fn secret_dialog(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl gpui_kit::IntoElement + use<> {
        let view = cx.entity().downgrade();
        check_dialog(
            "channel.secret",
            &self.secret_check,
            CheckTexts::secret(),
            window,
            cx,
        )
        .on_ok(move |_, window, cx| {
            view.update(cx, |this, cx| match this.held_schedule.take() {
                Some(at) => this.schedule_unchecked(at, window, cx),
                None => {
                    if let Some(text) = this.held_send.take() {
                        this.send_past_secret(text, window, cx);
                    }
                }
            })
            .ok();
            true
        })
    }

    /// The priority the next post goes with, as sync sends it.
    pub(super) fn take_priority(
        &mut self,
        cx: &Context<Self>,
    ) -> Option<matty_api::models::PostPriority> {
        let priority = self.priority.to_api(Features::read(cx));
        self.priority = Choice::default();
        priority
    }

    /// The optimistic row's label, until sync's copy replaces it.
    pub(super) fn shown_priority(
        priority: Option<&matty_api::models::PostPriority>,
    ) -> Option<crate::priority::Shown> {
        let metadata = matty_api::models::PostMetadata {
            priority: priority.cloned(),
            ..Default::default()
        };
        crate::priority::Shown::of(&metadata, "", |_| String::new())
    }

    /// The composer's priority button.
    pub(super) fn priority_button(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let view = cx.entity().downgrade();
        crate::priority::composer_button(
            "composer.priority",
            self.priority,
            move |at, window, cx| {
                view.update(cx, |this, cx| {
                    let items = this.priority_items(cx);
                    this.open_menu("composer.priority", items, at, window, cx)
                })
                .ok();
            },
            cx,
        )
    }

    pub(super) fn priority_items(&self, cx: &mut Context<Self>) -> Vec<MenuItem> {
        let view = cx.entity().downgrade();
        crate::priority::menu_items(
            self.priority,
            Features::read(cx),
            std::rc::Rc::new(move |choice, _, cx| {
                view.update(cx, |this, cx| {
                    this.priority = choice;
                    cx.notify();
                })
                .ok();
            }),
        )
    }

    /// What the composer's own controls do, for the command palette: the
    /// formatting bar's, a date, the priority, saved replies and
    /// burn-on-read, so all of them work with the bar hidden. An open edit
    /// box with focus takes the text ones.
    pub fn composer_commands(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<(SharedString, Vec<ChannelCommand>)> {
        // Nothing can be written where nothing can be quoted.
        if !self.place().write {
            return None;
        }
        let editing = self.editing.as_ref().map(|editing| &editing.composer);
        let editing = editing.filter(|editor| {
            gpui_kit::Focusable::focus_handle(editor.read(cx), cx).contains_focused(window, cx)
        });
        let composer = editing.unwrap_or(&self.composer);
        let mut commands = format_bar::commands(composer, cx);
        commands.push(jump_date::insert_command(&self.jump_date, composer));
        if editing.is_none() {
            if Features::read(cx).labels {
                commands.extend(menu_commands::record(|| self.priority_items(cx)));
            }
            if crate::saved_replies::editable(cx) {
                commands.extend(menu_commands::record(|| self.saved_replies_items(cx)));
            }
            if self.may_burn(cx) {
                let view = cx.weak_entity();
                commands.push(ChannelCommand {
                    id: "composer.burn".into(),
                    label: if self.burn {
                        t!("palette-burn-off")
                    } else {
                        t!("palette-burn-on")
                    },
                    run: std::rc::Rc::new(move |_, cx| {
                        view.update(cx, |this, cx| {
                            this.burn = !this.burn;
                            cx.notify();
                        })
                        .ok();
                    }),
                });
            }
        }
        Some((t!("palette-group-composer"), commands))
    }

    /// Whether the next message here may be burn-on-read: the server has
    /// them, and this is not a message to oneself or to a bot, which the
    /// server refuses.
    pub(super) fn may_burn(&self, cx: &Context<Self>) -> bool {
        Features::read(cx).burn_on_read.is_some()
            && self.model.as_ref().is_some_and(|model| {
                model.person.as_ref().is_none_or(|person| {
                    !person.own && person.tag != Some(crate::profile::AuthorTag::Bot)
                })
            })
    }

    /// The priority menu's place in "More formatting options", where the
    /// bar has no room for its button.
    pub(super) fn priority_row(&self, cx: &mut Context<Self>) -> Option<MenuItem> {
        Features::read(cx).labels.then(|| {
            MenuItem::submenu(
                "composer.priority",
                t!("priority-heading"),
                self.priority_items(cx),
            )
            .icon(LucideIcon::CircleExclamationPoint)
        })
    }

    /// Burn-on-read in the composer's menu, checked while it is on.
    pub(super) fn burn_row(&self, cx: &mut Context<Self>) -> Option<MenuItem> {
        let secs = Features::read(cx).burn_on_read?;
        if !self.may_burn(cx) {
            return None;
        }
        let view = cx.entity().downgrade();
        Some(crate::burn::menu_item(
            "composer.burn",
            self.burn,
            secs,
            move |_, cx| {
                view.update(cx, |this, cx| {
                    this.burn = !this.burn;
                    cx.notify();
                })
                .ok();
            },
        ))
    }

    /// "BURN ON READ (5m)" above the composer while it is on.
    pub(super) fn burn_tag(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let secs = Features::read(cx).burn_on_read?;
        if !self.burn || !self.may_burn(cx) {
            return None;
        }
        let view = cx.entity().downgrade();
        Some(crate::burn::composer_tag(
            "composer.burn.chosen",
            secs,
            move |_, cx| {
                view.update(cx, |this, cx| {
                    this.burn = false;
                    cx.notify();
                })
                .ok();
            },
            cx,
        ))
    }

    /// The chosen priority above the composer, with its remove button.
    pub(super) fn priority_tag(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let view = cx.entity().downgrade();
        crate::priority::choice_tag(
            "composer.priority.chosen",
            self.priority,
            move |_, cx| {
                view.update(cx, |this, cx| {
                    this.priority = Choice::default();
                    cx.notify();
                })
                .ok();
            },
            cx,
        )
    }

    /// "Schedule message" beside Send: the presets and "Custom time…".
    pub(super) fn schedule_button(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        // A scheduled post goes as a regular one.
        if self.burn {
            return None;
        }
        let view = cx.entity().downgrade();
        let teammate = self.model.as_ref().and_then(|model| model.person.clone());
        // Without the server's scheduling, the message waits here (#1890).
        let local = !crate::priority::Features::read(cx).scheduled;
        crate::scheduled::composer_button(
            "composer.schedule",
            self.can_send() && self.draft_len > 0 && !(local && !self.tray.is_empty()),
            true,
            move |at, window, cx| {
                let pick = view.clone();
                let items = crate::scheduled::menu_items(
                    move |time, window, cx| {
                        pick.update(cx, |this, cx| match time {
                            Some(time) => this.schedule(time, window, cx),
                            None => this
                                .schedule_dialog
                                .update(cx, |dialog, cx| dialog.open(None, None, window, cx)),
                        })
                        .ok();
                    },
                    teammate.as_deref(),
                    cx,
                );
                view.update(cx, |this, cx| {
                    let mut items = items;
                    if local {
                        items.insert(
                            1,
                            crate::ui::menu::MenuItem::label(
                                "schedule.local",
                                crate::t!("chan-send-later-local"),
                            ),
                        );
                    }
                    items.push(crate::ui::menu::MenuItem::separator());
                    items.push(
                        crate::ui::menu::MenuItem::submenu(
                            "composer.send-remind",
                            crate::t!("nudge-send-and-remind"),
                            this.send_and_remind_items(false, cx),
                        )
                        .icon(gpui_icons::LucideIcon::Clock),
                    );
                    items.extend(this.send_online_item(cx));
                    items.extend(this.also_send_item(cx));
                    items.extend(this.set_aside_item(cx));
                    this.open_menu("composer.schedule", items, at, window, cx)
                })
                .ok();
            },
            cx,
        )
    }

    /// The composer's saved replies button: its menu puts a reply at the
    /// cursor or saves what the composer holds as one.
    pub(super) fn saved_replies_row(&self, cx: &mut Context<Self>) -> Option<MenuItem> {
        crate::saved_replies::composer_menu(|| self.saved_replies_items(cx), cx)
    }

    fn saved_replies_items(&self, cx: &gpui_kit::App) -> Vec<MenuItem> {
        let draft = self.composer.read(cx).value(cx);
        let composer = self.composer.downgrade();
        let editor = self.reply_editor.downgrade();
        let place = self
            .model
            .as_ref()
            .map(|model| crate::saved_replies::Place {
                channel: model.id.to_string(),
                channel_name: model.name.to_string(),
                person: model
                    .person
                    .as_ref()
                    .map(|person| person.display_name.to_string()),
            })
            .unwrap_or_default();
        crate::saved_replies::menu_items(
            &draft,
            &place,
            move |text, window, cx| {
                composer
                    .update(cx, |composer, cx| {
                        composer.insert(&text, window, cx);
                        composer.focus(window, cx);
                    })
                    .ok();
            },
            move |slot, window, cx| {
                editor
                    .update(cx, |editor, cx| editor.open(slot, window, cx))
                    .ok();
            },
            cx,
        )
    }

    /// "Message scheduled for …" or "2 scheduled messages in this channel"
    /// above the composer, with See all.
    /// Who sending the draft notifies, above the composer of a channel
    /// (#1531).
    pub(super) fn reach_hint(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        use crate::style::{self, TypeStyleExt as _, metrics, scaled};
        use gpui_icons::{LucideIcon, lucide};
        use gpui_kit::{IntoElement as _, ParentElement as _, Styled as _, div};
        let channel = self.model.as_ref()?;
        if !matches!(
            channel.kind,
            super::ChannelKind::Public | super::ChannelKind::Private
        ) || self.draft_len == 0
        {
            return None;
        }
        let text = self.composer.read(cx).value(cx);
        if !text.contains('@') {
            return None;
        }
        // The viewer's own profile is among the channel's; a post's
        // mention marks name them too.
        let me = channel
            .profiles
            .iter()
            .find(|profile| profile.own)
            .map(|profile| profile.username.to_string())
            .or_else(|| {
                channel
                    .posts
                    .iter()
                    .map(|post| post.own_mentions.username.to_string())
                    .find(|name| !name.is_empty())
            })
            .unwrap_or_default();
        let person = |handle: &str| {
            channel
                .profiles
                .iter()
                .find(|profile| profile.username.eq_ignore_ascii_case(handle))
                .map(|profile| profile.display_name.to_string())
                .or_else(|| self.known_people.get(handle).map(ToString::to_string))
        };
        let reached = reach(
            &text,
            channel.members,
            (
                channel.rights.no_channel_mentions,
                channel.rights.no_group_mentions,
            ),
            person,
            crate::user_groups::UserGroups::read(cx),
            &me,
        );
        let line = reach_line(&reached)?;
        let theme = crate::ui::UiTheme::read(cx);
        Some(
            div()
                .pb(theme.space(1.5))
                .flex()
                .items_center()
                .gap(theme.space(1.5))
                .type_style(style::META, theme)
                .text_color(theme.colors.muted_foreground)
                .child(
                    lucide(LucideIcon::Bell)
                        .size(scaled(theme, metrics::ICON_TINY))
                        .text_color(theme.colors.muted_foreground),
                )
                .child(div().min_w_0().truncate().child(line))
                .into_any_element(),
        )
    }

    /// In a direct message with someone in another time zone, the first
    /// time the draft names ("3pm", "15:30") as their time, with Add,
    /// which writes it after the time: "15:30 (10:00 for Grace)".
    pub(super) fn time_hint(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        use crate::style::{self, TypeStyleExt as _, metrics, scaled};
        use crate::ui::button::{Button, ButtonSize, ButtonVariant};
        use gpui_icons::{LucideIcon, lucide};
        use gpui_kit::{IntoElement as _, ParentElement as _, Styled as _, div};
        let channel = self.model.as_ref()?;
        if !matches!(channel.kind, super::ChannelKind::Direct { .. }) || self.draft_len == 0 {
            return None;
        }
        let person = channel.person.as_deref().filter(|person| !person.own)?;
        let their_zone = jiff::tz::TimeZone::get(person.time_zone.as_deref()?).ok()?;
        let text = self.composer.read(cx).value(cx);
        let (range, minutes) = find_time(&text)?;
        let now = crate::clock::now();
        let (theirs, days) = their_time(&now, minutes, &their_zone)?;
        let clock = crate::settings::ClockFormat::current(cx);
        let name = person.display_name.to_string();
        let their_text = match days {
            0 => clock.format(theirs).to_string(),
            1 => crate::t!(
                "chan-time-next-day",
                time = clock.format(theirs).to_string()
            )
            .to_string(),
            _ => crate::t!(
                "chan-time-day-before",
                time = clock.format(theirs).to_string()
            )
            .to_string(),
        };
        let added = crate::t!(
            "chan-time-added",
            time = their_text.clone(),
            name = name.clone()
        );
        let line = crate::t!(
            "chan-time-hint",
            mine = clock.format(minutes).to_string(),
            theirs = their_text,
            name = name
        );
        let theme = crate::ui::UiTheme::read(cx);
        let composer = self.composer.clone();
        let at = range.end;
        Some(
            div()
                .pb(theme.space(1.5))
                .flex()
                .items_center()
                .gap(theme.space(1.5))
                .type_style(style::META, theme)
                .text_color(theme.colors.muted_foreground)
                .child(
                    lucide(LucideIcon::Clock)
                        .size(scaled(theme, metrics::ICON_TINY))
                        .text_color(theme.colors.muted_foreground),
                )
                .child(div().min_w_0().truncate().child(line))
                .child(
                    Button::new("composer.time-hint.add")
                        .variant(ButtonVariant::Link)
                        .size(ButtonSize::Xs)
                        .label(crate::t!("chan-time-add"))
                        .on_click(move |_, window, cx| {
                            let added = format!(" ({added})"); // i18n-ignore
                            composer.update(cx, |composer, cx| {
                                composer.input().update(cx, |input, cx| {
                                    input.set_selected_range(at..at, cx);
                                    input.replace(added.clone(), window, cx);
                                    let end = at + added.len();
                                    input.set_selected_range(end..end, cx);
                                });
                            });
                        }),
                )
                .into_any_element(),
        )
    }

    /// The person a direct message would wait for (#1641): its other
    /// person, while they are not online.
    fn awaited_reader(&self) -> Option<&crate::profile::UserProfile> {
        let model = self.model.as_ref()?;
        if !matches!(model.kind, crate::sidebar::ChannelKind::Direct { .. }) {
            return None;
        }
        model
            .person
            .as_deref()
            .filter(|person| person.presence != crate::sidebar::Presence::Online)
    }

    /// "Send when Grace is online" in the send menus (#1641), while the
    /// composer holds text alone.
    pub(super) fn send_online_item(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<crate::ui::menu::MenuItem> {
        let person = self.awaited_reader()?;
        if !self.tray.is_empty() || self.burn {
            return None;
        }
        let view = cx.entity().downgrade();
        Some(
            crate::ui::menu::MenuItem::new(
                "composer.send-online",
                crate::t!(
                    "chan-send-when-online",
                    name = person.display_name.to_string()
                ),
            )
            .icon(gpui_icons::LucideIcon::UserCheck)
            .on_click(move |_, window, cx| {
                view.update(cx, |this, cx| this.hold_for_online(window, cx))
                    .ok();
            }),
        )
    }

    /// "Set draft aside" (#1886) for the send menus: the text waits in
    /// Drafts and the composer is free. Files stay with their composer.
    pub(super) fn set_aside_item(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<crate::ui::menu::MenuItem> {
        if !self.tray.is_empty() || self.burn {
            return None;
        }
        let view = cx.entity().downgrade();
        Some(
            crate::ui::menu::MenuItem::new("composer.set-aside", crate::t!("chan-set-draft-aside"))
                .icon(gpui_icons::LucideIcon::FilePenLine)
                .on_click(move |_, window, cx| {
                    view.update(cx, |this, cx| this.set_draft_aside(window, cx))
                        .ok();
                }),
        )
    }

    /// Moves the composer's text into a draft of its own (#1886) and
    /// clears the composer, as a send does.
    pub(crate) fn set_draft_aside(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.composer.read(cx).value(cx);
        if text.trim().is_empty() {
            return;
        }
        self._draft_task = None;
        if let Some(cleared) = self.draft.sent(cx) {
            cx.emit(ChannelEvent::SaveDraft(cleared));
        }
        self.composer
            .update(cx, |composer, cx| composer.set_value("", window, cx));
        self.draft_len = 0;
        cx.emit(ChannelEvent::SetDraftAside(text.to_string().into()));
        cx.notify();
    }

    /// "Send here and to…" (#1737) for the send menus.
    pub(super) fn also_send_item(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<crate::ui::menu::MenuItem> {
        if self.burn {
            return None;
        }
        let pick = cx.entity().downgrade();
        Some(
            crate::ui::menu::MenuItem::new("composer.also-send", crate::t!("chan-also-send"))
                .icon(gpui_icons::LucideIcon::Share2)
                .on_click(move |_, _, cx| {
                    pick.update(cx, |_, cx| cx.emit(ChannelEvent::PickAlsoSend))
                        .ok();
                }),
        )
    }

    /// Holds the composer's message until the other person comes online
    /// (#1641) and clears it, as a send does. A command, blank text or
    /// text over the limit stays in the composer.
    pub(crate) fn hold_for_online(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.composer.read(cx).value(cx);
        let body = text.trim();
        if body.is_empty() || body.starts_with('/') || body.chars().count() > self.max_post_size() {
            return;
        }
        let body: SharedString = body.to_string().into();
        self._draft_task = None;
        if let Some(cleared) = self.draft.sent(cx) {
            cx.emit(ChannelEvent::SaveDraft(cleared));
        }
        self.composer
            .update(cx, |composer, cx| composer.set_value("", window, cx));
        self.draft_len = 0;
        cx.emit(ChannelEvent::HoldForOnline(body));
        cx.notify();
    }

    /// Above the composer while messages here wait for their reader to
    /// come online (#1641): how many, Send now, and Cancel, which takes
    /// the newest back into the composer, as Undo send does.
    pub(super) fn held_hint(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        use crate::style::{TypeStyleExt as _, metrics, scaled};
        use gpui_icons::{LucideIcon, lucide};
        use gpui_kit::{
            InteractiveElement as _, IntoElement as _, ParentElement as _,
            StatefulInteractiveElement as _, Styled as _,
        };
        let model = self.model.as_ref()?;
        let held = crate::send_online::in_channel(&model.id, cx);
        if held.is_empty() {
            return None;
        }
        let name = model
            .person
            .as_ref()
            .map(|person| person.display_name.to_string())
            .unwrap_or_default();
        let theme = crate::ui::theme::UiTheme::read(cx).clone();
        let link = |id: &'static str, label: SharedString| {
            gpui_kit::div()
                .id(id)
                .text_color(theme.colors.link())
                .cursor_pointer()
                .hover(|link| link.underline())
                .child(label)
        };
        Some(
            gpui_kit::div()
                .pb(theme.space(1.5))
                .flex()
                .items_center()
                .gap(theme.space(1.5))
                .type_style(crate::style::META, &theme)
                .text_color(theme.colors.muted_foreground)
                .child(
                    lucide(LucideIcon::Clock)
                        .size(scaled(&theme, metrics::ICON_TINY))
                        .text_color(theme.colors.muted_foreground),
                )
                .child(match held.iter().filter_map(|held| held.due_ms).min() {
                    // Sent at a time (#1890), soonest first.
                    Some(due) => crate::t!(
                        "chan-held-until",
                        count = held.len(),
                        time = crate::scheduled::when_label(
                            due,
                            &crate::clock::now(),
                            crate::settings::ClockFormat::current(cx)
                        )
                        .to_string()
                    ),
                    None => crate::t!("chan-held-for-online", count = held.len(), name = name),
                })
                .child(
                    link("composer.held.send-now", crate::t!("chan-held-send-now"))
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(ChannelEvent::SendHeldNow))),
                )
                .child(
                    link("composer.held.cancel", crate::t!("chan-held-cancel")).on_click(
                        cx.listener(move |this, _, window, cx| {
                            if let Some(last) = held.last() {
                                this.put_back(&last.message, window, cx);
                                this.draft_len = this.composer.read(cx).value(cx).chars().count();
                            }
                            cx.emit(ChannelEvent::CancelHeld);
                        }),
                    ),
                )
                .into_any_element(),
        )
    }

    /// "Draft from 3 days ago" over a draft untouched for a day or more
    /// (#1668), with Discard, so last week's half sentence isn't sent
    /// along with today's. The first edit makes the draft current and the
    /// line goes.
    pub(super) fn old_draft_hint(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        use crate::style::{TypeStyleExt as _, metrics, scaled};
        use gpui_icons::{LucideIcon, lucide};
        use gpui_kit::{
            InteractiveElement as _, IntoElement as _, ParentElement as _,
            StatefulInteractiveElement as _, Styled as _,
        };
        let key = self.draft.key()?;
        let kept = crate::composer_draft::DraftBook::get(cx, key)?;
        let text = self.composer.read(cx).value(cx);
        if kept.text.trim().is_empty() || kept.text != text {
            return None;
        }
        let now = crate::clock::now();
        if now.timestamp().as_millisecond() - kept.update_at < OLD_DRAFT_MS {
            return None;
        }
        let ago = crate::threads::ago(kept.update_at, &now)?;
        let theme = crate::ui::theme::UiTheme::read(cx).clone();
        Some(
            gpui_kit::div()
                .pb(theme.space(1.5))
                .flex()
                .items_center()
                .gap(theme.space(1.5))
                .type_style(crate::style::META, &theme)
                .text_color(theme.colors.muted_foreground)
                .child(
                    lucide(LucideIcon::Clock)
                        .size(scaled(&theme, metrics::ICON_TINY))
                        .text_color(theme.colors.muted_foreground),
                )
                .child(crate::t!("chan-old-draft", ago = ago.to_string()))
                .child(
                    gpui_kit::div()
                        .id("composer.old-draft.discard")
                        .text_color(theme.colors.link())
                        .cursor_pointer()
                        .hover(|link| link.underline())
                        .child(crate::t!("chan-old-draft-discard"))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.composer.update(cx, |composer, cx| {
                                composer.set_value("", window, cx);
                                composer.focus(window, cx);
                            });
                            this.draft_len = 0;
                            cx.notify();
                        })),
                )
                .into_any_element(),
        )
    }

    /// How many messages others posted here since the user began writing
    /// that they haven't had in view (#1894).
    pub(super) fn written_meanwhile_count(&self) -> usize {
        if self.draft_len == 0 {
            return 0;
        }
        match (self.model.as_ref(), self.writing_seen.as_ref()) {
            (Some(model), Some(seen)) if seen.channel == model.id => seen.unseen,
            _ => 0,
        }
    }

    /// Whether the user can read the channel's newest posts right now: its
    /// window is active, the window shows the channel uncovered (as it
    /// decides before marking the channel read), and the list is at the end.
    pub(super) fn reading_here(&self, cx: &gpui_kit::App) -> bool {
        self.window_active && self.in_view && self.at_newest(cx)
    }

    /// The user has the channel's newest posts in view while writing: what
    /// is there is seen.
    pub(super) fn seen_while_writing(&mut self, cx: &mut Context<Self>) {
        let Some(model) = self.model.as_ref() else {
            return;
        };
        let shown = self.written_meanwhile_count() > 0;
        self.writing_seen = Some(WritingSeen {
            channel: model.id.clone(),
            seen_ms: newest_post_ms(&model.posts),
            unseen: 0,
        });
        if shown {
            cx.notify();
        }
    }

    /// The channel's posts changed while the user writes: seen when they
    /// landed in view (`reading`), counted otherwise. Only a change in the
    /// posts calls this, never a keystroke. The count is taken again rather
    /// than told apart by length: a full history window drops its oldest
    /// post as a new one comes (#2006).
    pub(super) fn follow_meanwhile(&mut self, reading: bool, cx: &mut Context<Self>) {
        let Some(model) = self.model.as_ref() else {
            return;
        };
        let Some(seen) = self.writing_seen.as_mut() else {
            return;
        };
        if seen.channel != model.id {
            return;
        }
        if reading {
            return self.seen_while_writing(cx);
        }
        let unseen = written_meanwhile(&model.posts, seen.seen_ms);
        if unseen != seen.unseen {
            seen.unseen = unseen;
            cx.notify();
        }
    }

    /// "3 new messages since you started writing · Show" (#1894): what
    /// others posted here while the box held text and the user wasn't
    /// looking (another window was active, or the list was scrolled up),
    /// so an answer doesn't land out of date. It sits in the typing line's
    /// reserved space under the composer, so nothing moves when it shows.
    pub(super) fn written_meanwhile_hint(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        use crate::style::{metrics, scaled};
        use gpui_icons::{LucideIcon, lucide};
        use gpui_kit::{
            InteractiveElement as _, IntoElement as _, ParentElement as _,
            StatefulInteractiveElement as _, Styled as _,
        };
        let count = self.written_meanwhile_count();
        if count == 0 {
            return None;
        }
        let theme = crate::ui::theme::UiTheme::read(cx).clone();
        Some(
            gpui_kit::div()
                .id("composer.written-meanwhile")
                .ml_auto()
                .flex()
                .items_center()
                .gap(theme.space(1.5))
                .child(
                    lucide(LucideIcon::MessagesSquare)
                        .size(scaled(&theme, metrics::ICON_TINY))
                        .text_color(theme.colors.muted_foreground),
                )
                .child(crate::t!("chan-written-meanwhile", count = count))
                .child(
                    gpui_kit::div()
                        .id("composer.written-meanwhile.show")
                        .text_color(theme.colors.link())
                        .cursor_pointer()
                        .hover(|link| link.underline())
                        .child(crate::t!("chan-written-meanwhile-show"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            if this.history.at_end {
                                this.list.update(cx, |list, cx| list.scroll_to_end(cx));
                            } else {
                                this.jump_latest(cx);
                            }
                            this.seen_while_writing(cx);
                            cx.notify();
                        })),
                )
                .into_any_element(),
        )
    }

    /// The first line of the user's private note on this channel, when
    /// they asked for it above the message box (#1732), so the reminder
    /// is there while writing. The whole note shows on hover, and a click
    /// edits it. Screen sharing hides it with the other notes.
    pub(super) fn note_hint(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        use crate::style::{TypeStyleExt as _, metrics, scaled};
        use crate::ui::tooltip::AnchoredTooltip as _;
        use gpui_icons::{LucideIcon, lucide};
        use gpui_kit::{
            InteractiveElement as _, IntoElement as _, ParentElement as _,
            StatefulInteractiveElement as _, Styled as _,
        };
        let model = self.model.as_ref()?;
        let on = crate::settings::SettingsStore::try_global(cx).is_some_and(|store| {
            store
                .read(cx)
                .get()
                .notes_on_composer
                .iter()
                .any(|id| *id == *model.id)
        });
        if !on {
            return None;
        }
        let key = crate::user_notes::channel_key(&model.id);
        let note = crate::user_notes::note(&key, cx)?;
        let first = note
            .lines()
            .find(|line| !line.trim().is_empty())?
            .trim()
            .to_string();
        let name = model.name.clone();
        let theme = crate::ui::theme::UiTheme::read(cx).clone();
        Some(
            gpui_kit::div()
                .id("composer.note")
                .pb(theme.space(1.5))
                .flex()
                .items_center()
                .gap(theme.space(1.5))
                .min_w_0()
                .cursor_pointer()
                .type_style(crate::style::META, &theme)
                .text_color(theme.colors.muted_foreground)
                .child(
                    lucide(LucideIcon::StickyNote)
                        .size(scaled(&theme, metrics::ICON_TINY))
                        .flex_shrink_0()
                        .text_color(theme.colors.muted_foreground),
                )
                .child(gpui_kit::div().min_w_0().truncate().child(first))
                .anchored_tooltip(move |_, cx| {
                    crate::ui::tooltip::text_tooltip(note.clone().into(), cx)
                })
                .on_click(move |_, window, cx| {
                    crate::user_notes::edit(key.clone().into(), name.clone(), window, cx)
                })
                .into_any_element(),
        )
    }

    pub(super) fn scheduled_hint(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let channel_id = self.model.as_ref()?.id.clone();
        let view = cx.entity().downgrade();
        crate::scheduled::composer_hint(
            "composer.scheduled.all",
            &channel_id,
            "",
            move |_, cx| {
                view.update(cx, |_, cx| cx.emit(ChannelEvent::OpenScheduled))
                    .ok();
            },
            cx,
        )
    }

    /// Acknowledges `post`, or takes the acknowledgement back.
    pub(super) fn acknowledge(
        &mut self,
        post: SharedString,
        acknowledged: bool,
        cx: &mut Context<Self>,
    ) {
        cx.emit(ChannelEvent::Acknowledge { post, acknowledged });
    }

    /// Schedules what the composer holds for `at` (ms) and clears it, as a
    /// send does. Blank text, text over the limit, or files still
    /// uploading stay in the composer.
    pub(crate) fn schedule(&mut self, at: i64, window: &mut Window, cx: &mut Context<Self>) {
        self.schedule_weekly(at, 1, window, cx);
    }

    /// Schedules the composer's message for `at` and the same time in
    /// each of the next weeks, `weeks` in all (#1784).
    pub(super) fn schedule_weekly(
        &mut self,
        at: i64,
        weeks: u8,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.schedule_weeks = weeks;
        if self.guarded(cx) {
            self.held_send = None;
            self.held_schedule = Some(at);
            self.send_guard.open(window, cx);
            return;
        }
        self.schedule_past_guard(at, window, cx);
    }

    /// Schedules past "Send to this channel?": the secret check, then the
    /// message.
    pub(super) fn schedule_past_guard(
        &mut self,
        at: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = self.composer.read(cx).value(cx);
        if crate::settings::SettingsStore::global(cx)
            .read(cx)
            .get()
            .secret_check
            && mentions_secret(&text)
        {
            self.held_schedule = Some(at);
            self.secret_check.open(window, cx);
            return;
        }
        self.schedule_unchecked(at, window, cx);
    }

    /// Schedules the composer's message past the secret check (#1504).
    pub(super) fn schedule_unchecked(
        &mut self,
        at: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let action = "schedule message"; // i18n-ignore: an action id
        if self.refused_offline(action, cx) {
            return;
        }
        let text = self.composer.read(cx).value(cx);
        let body: SharedString = text.trim().to_string().into();
        if body.is_empty() || body.chars().count() > self.max_post_size() {
            return;
        }
        // The server can't schedule: the text waits on this computer
        // (#1890); files stay, as they belong to an upload here.
        if !crate::priority::Features::read(cx).scheduled {
            if !self.tray.is_empty() {
                return;
            }
            self._draft_task = None;
            if let Some(cleared) = self.draft.sent(cx) {
                cx.emit(ChannelEvent::SaveDraft(cleared));
            }
            self.composer
                .update(cx, |composer, cx| composer.set_value("", window, cx));
            self.draft_len = 0;
            self.schedule_weeks = 1;
            cx.emit(ChannelEvent::HoldUntil { text: body, at });
            cx.notify();
            return;
        }
        if self.tray.request_send(true) != SendGate::Now {
            cx.notify();
            return;
        }
        let files: Vec<SharedString> = self
            .tray
            .take()
            .into_iter()
            .map(PostFile::from_upload)
            .map(|file| file.id)
            .collect();
        self._draft_task = None;
        if let Some(cleared) = self.draft.sent(cx) {
            cx.emit(ChannelEvent::SaveDraft(cleared));
        }
        self.composer
            .update(cx, |composer, cx| composer.set_value("", window, cx));
        self.draft_len = 0;
        let priority = self.take_priority(cx);
        cx.emit(ChannelEvent::Schedule {
            text: body,
            files,
            at,
            priority,
            weeks: std::mem::replace(&mut self.schedule_weeks, 1),
        });
        cx.notify();
    }
}

/// What the user has seen of the channel they are writing in (#1894).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct WritingSeen {
    pub(super) channel: SharedString,
    /// The server time of the newest post there they have had in view.
    seen_ms: i64,
    /// Others' messages since `seen_ms`, for "N new messages since you
    /// started writing".
    unseen: usize,
}

impl WritingSeen {
    /// Whether some of what arrived hasn't been seen.
    pub(super) fn missed(&self) -> bool {
        self.unseen > 0
    }
}

/// The server time of the newest sent post in `posts`, for what the user
/// has seen while writing (#1894). The server's clock, not this
/// computer's: a clock running behind would count a post that arrived just
/// before the user began as new.
pub(super) fn newest_post_ms(posts: &[Post]) -> i64 {
    posts
        .iter()
        .filter(|post| post.status == PostStatus::Sent)
        .map(|post| post.created_ms)
        .max()
        .unwrap_or(0)
}

/// How many messages others posted in `posts` after `since` (ms) (#1894).
pub(super) fn written_meanwhile(posts: &[Post], since: i64) -> usize {
    posts
        .iter()
        .filter(|post| {
            !post.mine
                && post.kind == PostKind::Regular
                && post.status == PostStatus::Sent
                && post.created_ms > since
        })
        .count()
}

/// The first time of day `text` names, as minutes after midnight, and
/// where it is: "15:30", "9:05 am", "3pm", "3 PM". A time already followed
/// by a bracket (one Add wrote) is skipped, as are times inside numbers
/// such as "12:30:45" or "v1:20".
pub(super) fn find_time(text: &str) -> Option<(std::ops::Range<usize>, u16)> {
    let bytes = text.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        let start = at;
        let boundary = start == 0
            || !(bytes[start - 1].is_ascii_alphanumeric()
                || bytes[start - 1] == b':'
                || bytes[start - 1] == b'.');
        if !boundary || !bytes[start].is_ascii_digit() {
            at += 1;
            continue;
        }
        let digits = |from: usize| {
            bytes[from..]
                .iter()
                .take_while(|b| b.is_ascii_digit())
                .count()
        };
        let hour_len = digits(start);
        let mut end = start + hour_len;
        let hour: u16 = text[start..end].parse().ok()?;
        let mut minute = None;
        if hour_len <= 2 && bytes.get(end) == Some(&b':') && digits(end + 1) == 2 {
            minute = text[end + 1..end + 3].parse::<u16>().ok();
            end += 3;
        }
        let after_number = end;
        let mut probe = end;
        if bytes.get(probe) == Some(&b' ') {
            probe += 1;
        }
        let meridiem = text
            .get(probe..probe + 2)
            .map(str::to_ascii_lowercase)
            .filter(|word| word == "am" || word == "pm")
            .filter(|_| {
                bytes
                    .get(probe + 2)
                    .is_none_or(|next| !next.is_ascii_alphanumeric())
            });
        if meridiem.is_some() {
            end = probe + 2;
        }
        let clean_end = bytes
            .get(after_number)
            .is_none_or(|next| !(next.is_ascii_digit() || *next == b':'));
        let valid = hour_len <= 2
            && clean_end
            && match (&meridiem, minute) {
                (Some(_), minute) => (1..=12).contains(&hour) && minute.is_none_or(|m| m < 60),
                (None, Some(m)) => hour < 24 && m < 60,
                (None, None) => false,
            };
        if valid {
            let rest = text[end..].trim_start_matches(' ');
            if rest.starts_with('(') {
                // Already given in their time: skip the bracket too.
                let close = text.len() - rest.len() + rest.find(')').unwrap_or(rest.len());
                at = close.max(end);
                continue;
            }
            {
                let mut hour = hour % 24;
                match meridiem.as_deref() {
                    Some("pm") if hour < 12 => hour += 12,
                    Some("am") if hour == 12 => hour = 0,
                    _ => {}
                }
                return Some((start..end, hour * 60 + minute.unwrap_or(0)));
            }
        }
        at = end.max(start + 1);
    }
    None
}

/// `minutes` after midnight today where `now` is, as the time in `zone`,
/// and whether that falls on their next day (1), the day before (-1) or
/// the same day (0). `None` when the zones agree.
pub(super) fn their_time(
    now: &jiff::Zoned,
    minutes: u16,
    zone: &jiff::tz::TimeZone,
) -> Option<(u16, i8)> {
    let mine = now
        .date()
        .at((minutes / 60) as i8, (minutes % 60) as i8, 0, 0)
        .to_zoned(now.time_zone().clone())
        .ok()?;
    let theirs = mine.with_time_zone(zone.clone());
    if theirs.offset() == mine.offset() {
        return None;
    }
    let days = match theirs.date().cmp(&mine.date()) {
        std::cmp::Ordering::Greater => 1,
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
    };
    Some((theirs.hour() as u16 * 60 + theirs.minute() as u16, days))
}

/// Whether `text` ends in a question (#2039): its last line with words,
/// outside code blocks, ends with a question mark.
pub(super) fn asks_question(text: &str) -> bool {
    let mut fences = matty_markdown::Fences::new();
    let mut last = "";
    for line in text.lines() {
        let trimmed = line.trim();
        if !fences.code_line(line) && !trimmed.is_empty() {
            last = trimmed;
        }
    }
    last.ends_with('?') && !last.ends_with("`?")
}

/// The first time in `text` written with its zone (#2037), such as
/// "15:00 UTC", "9am PST" or "10:30 UTC+5:30": the words as written,
/// minutes after midnight, and the zone's offset from UTC in seconds.
/// Abbreviations that name more than one zone, such as IST or CST, don't
/// count.
pub(super) fn find_zoned_time(text: &str) -> Option<(String, u16, i32)> {
    let mut from = 0;
    while let Some((range, minutes)) = text.get(from..).and_then(find_time) {
        let (start, end) = (from + range.start, from + range.end);
        if let Some((len, offset)) = zone_after(&text[end..]) {
            return Some((text[start..end + len].to_string(), minutes, offset));
        }
        from = end;
    }
    None
}

/// A zone right after a time: its length in `rest`, with the space
/// before it, and its offset in seconds.
fn zone_after(rest: &str) -> Option<(usize, i32)> {
    let word = rest.strip_prefix(' ').unwrap_or(rest);
    let skipped = rest.len() - word.len();
    let len = word
        .find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | ':')))
        .unwrap_or(word.len());
    let word = word[..len].trim_end_matches(':').to_ascii_uppercase();
    const NAMED: [(&str, i32); 18] = [
        ("UTC", 0),
        ("GMT", 0),
        ("PST", -8 * 60),
        ("PDT", -7 * 60),
        ("MST", -7 * 60),
        ("MDT", -6 * 60),
        ("EST", -5 * 60),
        ("EDT", -4 * 60),
        ("CET", 60),
        ("CEST", 2 * 60),
        ("BST", 60),
        ("EET", 2 * 60),
        ("EEST", 3 * 60),
        ("JST", 9 * 60),
        ("AEST", 10 * 60),
        ("AEDT", 11 * 60),
        ("NZST", 12 * 60),
        ("NZDT", 13 * 60),
    ];
    let minutes = match NAMED.iter().find(|(name, _)| *name == word) {
        Some((_, minutes)) => *minutes,
        None => {
            let shift = word
                .strip_prefix("UTC")
                .or_else(|| word.strip_prefix("GMT"))?;
            let (sign, amount) = match shift.split_at_checked(1)? {
                ("+", amount) => (1, amount),
                ("-", amount) => (-1, amount),
                _ => return None,
            };
            let (hours, extra) = amount.split_once(':').unwrap_or((amount, "0"));
            if hours.is_empty() || hours.len() > 2 || (extra != "0" && extra.len() != 2) {
                return None;
            }
            let (hours, extra) = (hours.parse::<i32>().ok()?, extra.parse::<i32>().ok()?);
            if hours > 14 || extra >= 60 {
                return None;
            }
            sign * (hours * 60 + extra)
        }
    };
    Some((skipped + word.len(), minutes * 60))
}

/// `minutes` after midnight at `offset` seconds from UTC, on the day the
/// message was written there, as the time in `zone`, and whether that is
/// a day later (1), earlier (-1) or the same (0). `None` when the zone
/// keeps the same offset then.
pub(super) fn zoned_in(
    written_ms: i64,
    minutes: u16,
    offset: i32,
    zone: &jiff::tz::TimeZone,
) -> Option<(u16, i8)> {
    let there = jiff::tz::TimeZone::fixed(jiff::tz::Offset::from_seconds(offset).ok()?);
    let day = jiff::Timestamp::from_millisecond(written_ms)
        .ok()?
        .to_zoned(there.clone())
        .date();
    let stated = day
        .at((minutes / 60) as i8, (minutes % 60) as i8, 0, 0)
        .to_zoned(there)
        .ok()?;
    let mine = stated.with_time_zone(zone.clone());
    if mine.offset() == stated.offset() {
        return None;
    }
    let days = match mine.date().cmp(&stated.date()) {
        std::cmp::Ordering::Greater => 1,
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
    };
    Some((mine.hour() as u16 * 60 + mine.minute() as u16, days))
}

/// How long a draft sits untouched before the composer says how old it
/// is (#1668).
const OLD_DRAFT_MS: i64 = 24 * 60 * 60 * 1000;

#[cfg(test)]
mod tests {

    #[test]
    fn find_time_reads_the_common_ways_of_writing_a_time() {
        let minutes = |text: &str| find_time(text).map(|(_, minutes)| minutes);
        assert_eq!(minutes("call at 15:30?"), Some(15 * 60 + 30));
        assert_eq!(minutes("3pm works"), Some(15 * 60));
        assert_eq!(minutes("how about 9:05 AM"), Some(9 * 60 + 5));
        assert_eq!(minutes("12 am sharp"), Some(0));
        assert_eq!(minutes("12pm lunch"), Some(12 * 60));
        assert_eq!(minutes("v1:20 and 12:30:45 and 25:00 and 3 apples"), None);
        assert_eq!(minutes("15:30 (10:00 for Grace)"), None);
        let (range, _) = find_time("meet 3 pm then").unwrap();
        assert_eq!(&"meet 3 pm then"[range], "3 pm");
    }

    #[test]
    fn a_question_is_a_last_line_ending_in_a_question_mark() {
        assert!(asks_question("can you review this?"));
        assert!(asks_question("Context first.\n\nThoughts? "));
        assert!(!asks_question("Why? Because it was late."));
        assert!(!asks_question("try this:\n```\nmatch x?\n```"));
        assert!(!asks_question("try this:\n````\n```\nmatch x?\n```\n````"));
        assert!(asks_question("````\n```\nx\n```\n````\nlike that?"));
        assert!(!asks_question("all done"));
    }

    #[test]
    fn a_time_with_its_zone_is_read_and_shown_in_mine() {
        assert_eq!(
            find_zoned_time("release at 15:00 UTC, ok?"),
            Some(("15:00 UTC".into(), 15 * 60, 0))
        );
        assert_eq!(
            find_zoned_time("call 9am pst"),
            Some(("9am pst".into(), 9 * 60, -8 * 3600))
        );
        assert_eq!(
            find_zoned_time("at 3pm, or 10:30 UTC+5:30."),
            Some(("10:30 UTC+5:30".into(), 10 * 60 + 30, 5 * 3600 + 1800))
        );
        assert_eq!(find_zoned_time("standup 10:00 IST"), None);
        assert_eq!(find_zoned_time("at 15:00 UTC+15"), None);
        assert_eq!(find_zoned_time("at 15:00 sharp"), None);
        let kolkata = jiff::tz::TimeZone::get("Asia/Kolkata").unwrap();
        let written = jiff::civil::date(2026, 12, 9)
            .at(12, 0, 0, 0)
            .to_zoned(jiff::tz::TimeZone::UTC)
            .unwrap()
            .timestamp()
            .as_millisecond();
        // 15:00 UTC is 20:30 in Kolkata; 21:00 UTC is 02:30 the next day.
        assert_eq!(
            zoned_in(written, 15 * 60, 0, &kolkata),
            Some((20 * 60 + 30, 0))
        );
        assert_eq!(
            zoned_in(written, 21 * 60, 0, &kolkata),
            Some((2 * 60 + 30, 1))
        );
        assert_eq!(zoned_in(written, 9 * 60, 5 * 3600 + 1800, &kolkata), None);
    }

    #[test]
    fn their_time_converts_today_and_names_the_day() {
        let kolkata = jiff::tz::TimeZone::get("Asia/Kolkata").unwrap();
        let new_york = jiff::tz::TimeZone::get("America/New_York").unwrap();
        let now = jiff::civil::date(2026, 12, 9)
            .at(9, 0, 0, 0)
            .to_zoned(kolkata.clone())
            .unwrap();
        // 15:30 in Kolkata is 05:00 in New York (UTC-5 in December).
        assert_eq!(their_time(&now, 15 * 60 + 30, &new_york), Some((5 * 60, 0)));
        // 08:00 in Kolkata is 21:30 the day before in New York.
        assert_eq!(
            their_time(&now, 8 * 60, &new_york),
            Some((21 * 60 + 30, -1))
        );
        assert_eq!(their_time(&now, 8 * 60, &kolkata), None);
    }

    #[test]
    fn secrets_are_caught_in_code_too() {
        let fake = |head: &str, len: usize| {
            format!(
                "{head}{}",
                "A1b2".repeat(len).get(..len).unwrap_or_default()
            )
        };
        assert!(mentions_secret(
            "```\n-----BEGIN OPENSSH PRIVATE KEY-----\nabc\n```"
        ));
        assert!(mentions_secret("-----BEGIN RSA PRIVATE KEY-----"));
        assert!(mentions_secret("key `AKIAIOSFODNN7EXAMPLE` here"));
        assert!(mentions_secret(&fake("ghp_", 36)));
        assert!(mentions_secret(&fake("github_pat_", 30)));
        assert!(mentions_secret(&fake("xoxb-", 24)));
        assert!(mentions_secret(&fake("sk_live_", 24)));
        assert!(mentions_secret(&fake("AIza", 35)));
        assert!(mentions_secret(
            "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U"
        ));
        assert!(!mentions_secret("-----BEGIN PUBLIC KEY-----"));
        assert!(!mentions_secret("the ghp_ prefix marks GitHub tokens"));
        assert!(!mentions_secret("AKIA is how AWS keys start"));
        assert!(!mentions_secret("sk_test_1234567890abcdefghij"));
    }

    #[test]
    fn substitution_takes_one_whole_line_only() {
        assert_eq!(substitution("s/teh/the/"), Some(("teh", "the")));
        assert_eq!(substitution(" s/ teh/ the/ "), Some((" teh", " the")));
        assert_eq!(substitution("s/typo//"), Some(("typo", "")));
        assert_eq!(substitution("s//x/"), None);
        assert_eq!(substitution("s/foo/bar/baz"), None);
        assert_eq!(substitution("s/a/b/c/"), None);
        assert_eq!(substitution("see s/a/b/"), None);
        assert_eq!(substitution("s/a/b/\nmore"), None);
        assert_eq!(
            substituted("teh cat teh", "teh", "the").as_deref(),
            Some("the cat teh")
        );
        assert_eq!(substituted("hello", "bye", "x"), None);
        assert_eq!(substituted("hello", "hello", ""), None);
    }

    #[test]
    fn channel_wide_mentions_outside_code_only() {
        assert!(mentions_channel_wide("@channel lunch is here"));
        // Code that shows fences, in a longer fence, mentions no one.
        assert!(!mentions_channel_wide(
            "````\n```\n@channel\n```\n@all\n````"
        ));
        assert!(mentions_channel_wide("````\n```\n````\n@here"));
        assert!(!mentions_channel_wide(
            "- a\n  - b\n    ```\n    @channel\n    ```"
        ));
        assert!(mentions_channel_wide("heads up @HERE."));
        assert!(mentions_channel_wide("ping @all, thanks"));
        assert!(!mentions_channel_wide("@channels and @hereford"));
        assert!(!mentions_channel_wide("mail ada@all.example"));
        assert!(!mentions_channel_wide("run `@channel` here"));
        assert!(!mentions_channel_wide("```\n@all\n```"));
    }

    #[test]
    fn reach_names_whom_the_draft_notifies() {
        let ada = crate::profile::UserProfile {
            attributes: None,
            user_id: "u1".into(),
            username: "ada".into(),
            display_name: "Ada Lovelace".into(),
            position: None,
            presence: crate::sidebar::Presence::Offline,
            status: None,
            time_zone: None,
            tag: None,
            email: None,
            last_active: None,
            full_name: None,
            role: None,
            own: false,
        };
        let backend = matty_api::models::Group {
            name: "backend".into(),
            member_count: 14,
            allow_reference: true,
            ..Default::default()
        };
        let people = [ada];
        let groups = [backend];
        let person = |handle: &str| {
            people
                .iter()
                .find(|person| person.username.eq_ignore_ascii_case(handle))
                .map(|person| person.display_name.to_string())
        };
        let reached = |text: &str, rights| reach(text, 24, rights, person, &groups, "me");
        assert_eq!(
            reached(
                "@ada and @Backend, @sam. @me `@here` @ada see x.com/@ada",
                (false, false)
            ),
            vec![
                Reach::Group {
                    name: "backend".into(),
                    members: 14
                },
                Reach::Person("Ada Lovelace".into()),
            ]
        );
        assert_eq!(
            reached("@channel @all @here", (false, false)),
            vec![Reach::Everyone(24), Reach::Online]
        );
        assert_eq!(reached("@channel @backend", (true, true)), vec![]);
        assert_eq!(reach_line(&[]), None);
        let many: Vec<Reach> = (0..6).map(|i| Reach::Person(format!("p{i}"))).collect();
        assert_eq!(
            reach_line(&many).as_deref(),
            Some("Notifies p0, p1, p2, p3 and 2 more")
        );
        assert_eq!(
            reach_line(&[Reach::Everyone(24), Reach::Person("Ada".into())]).as_deref(),
            Some("Notifies everyone in the channel (24)")
        );
        assert_eq!(
            reach_line(&[Reach::Online, Reach::Person("Ada".into())]).as_deref(),
            Some("Notifies everyone online in the channel, and Ada")
        );
    }

    #[test]
    fn group_mentions_ask_past_five_people() {
        let group = |name: &str, member_count| matty_api::models::Group {
            name: name.into(),
            member_count,
            allow_reference: true,
            ..Default::default()
        };
        let groups = [group("design-team", 4), group("qa.leads", 3)];
        assert_eq!(groups_to_ask_about("hi @design-team", &groups), None);
        assert_eq!(
            groups_to_ask_about("@Design-Team and @qa.leads.", &groups),
            Some((vec!["@design-team".into(), "@qa.leads".into()], 7))
        );
        assert_eq!(
            groups_to_ask_about("`@design-team` @qa.leads @qa.leads", &groups),
            None
        );
        assert_eq!(
            groups_to_ask_about("ada@design-team.example", &groups),
            None
        );
    }
    use super::*;

    #[test]
    fn a_mention_a_letter_off_a_member_is_caught_and_fixed() {
        let names = ["ada.lovelace", "grace.hopper", "bob", "rob"];
        let groups = ["developers"];
        let check = |text| mistyped_mention(text, &names, &groups);
        assert_eq!(
            check("thanks @ada.lovlace, looks good"),
            Some(("ada.lovlace".into(), "ada.lovelace".into()))
        );
        assert_eq!(
            check("@Grace.hoper."),
            Some(("Grace.hoper".into(), "grace.hopper".into()))
        );
        // Right names, groups, specials, code and emails pass.
        assert_eq!(check("@ada.lovelace @developers @here"), None);
        assert_eq!(check("`@ada.lovlace` and mail ada@ada.lovlace"), None);
        assert_eq!(check("```\n@ada.lovlace\n```"), None);
        // Two members as close: no single answer.
        assert_eq!(check("@cob"), None);
        // Too far from anyone.
        assert_eq!(check("@someone.else"), None);
        assert_eq!(
            fix_mention(
                "@ada.lovlace and @ada.lovlace.",
                "ada.lovlace",
                "ada.lovelace"
            ),
            "@ada.lovelace and @ada.lovelace."
        );
    }

    #[test]
    fn a_mention_of_an_attachment_is_caught_outside_quotes_and_code() {
        assert!(mentions_attachment("Notes attached."));
        assert!(mentions_attachment("See the Attachment, thanks"));
        assert!(mentions_attachment("Hi\nI'm attaching the log"));
        assert!(!mentions_attachment("> attached below"));
        assert!(!mentions_attachment("run `ls attached`"));
        assert!(!mentions_attachment("```\nattached\n```"));
        assert!(!mentions_attachment("unattached reattached"));
        assert!(!mentions_attachment("No files here"));
        assert!(!mentions_attachment(
            "See https://x.test/files/attached.png"
        ));
        assert!(!mentions_attachment("~~~\nattached\n~~~"));
        assert!(!mentions_attachment("    attached = true"));
        assert!(mentions_attachment("```x```\nlog attached"));
        // ``` lines inside a long fence close nothing.
        assert!(!mentions_attachment(
            "````\n```\nattached\n```\nattached\n````"
        ));
        assert!(mentions_attachment("````\n```\n````\nattached"));
    }
    use crate::priority::Level;
    use std::{cell::RefCell, rc::Rc};

    fn channel_view(
        features: Features,
        cx: &mut gpui_kit::TestAppContext,
    ) -> (
        Entity<ChannelView>,
        &mut gpui_kit::VisualTestContext,
        Rc<RefCell<Vec<ChannelEvent>>>,
    ) {
        cx.update(|cx| {
            crate::ui::theme::init(cx);
            crate::settings::SettingsStore::init(None, cx);
            cx.set_global(features);
        });
        let general = crate::preview::channel("general").unwrap();
        let (view, cx) = cx.add_window_view(|window, cx| {
            ChannelView::new(Some(general.clone()), "me", window, cx)
        });
        let events = Rc::new(RefCell::new(Vec::new()));
        cx.update(|_, cx| {
            let events = events.clone();
            cx.subscribe(&view, move |_, event: &ChannelEvent, _| match event {
                ChannelEvent::Send { .. }
                | ChannelEvent::Schedule { .. }
                | ChannelEvent::Acknowledge { .. } => events.borrow_mut().push(event.clone()),
                _ => {}
            })
            .detach();
        });
        (view, cx, events)
    }

    fn type_and(
        view: &Entity<ChannelView>,
        cx: &mut gpui_kit::VisualTestContext,
        text: &str,
        then: impl FnOnce(&mut ChannelView, &mut Window, &mut Context<ChannelView>),
    ) {
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.composer
                    .update(cx, |composer, cx| composer.set_value(text, window, cx));
                view.draft_len = text.len();
                then(view, window, cx);
            })
        });
        cx.run_until_parked();
    }

    /// An urgent post asking for acknowledgements goes out with its
    /// priority, and the composer is back to Standard after.
    #[gpui_kit::test]
    fn an_urgent_post_asking_for_acknowledgement_is_sent_with_its_priority(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        let (view, cx, events) = channel_view(Features::all(), cx);
        cx.update(|_, cx| {
            view.update(cx, |view, cx| {
                assert!(view.priority_button(cx).is_some());
                view.priority = Choice {
                    level: Level::Urgent,
                    ack: true,
                    persistent: false,
                };
                assert!(view.priority_tag(cx).is_some(), "the choice shows");
            })
        });
        type_and(&view, cx, "the build is red", |view, window, cx| {
            let text = view.composer.read(cx).value(cx);
            view.send(text, window, cx);
        });
        let sent = events.borrow().clone();
        let [ChannelEvent::Send { priority, .. }] = sent.as_slice() else {
            panic!("one send, got {sent:?}");
        };
        let priority = priority.clone().expect("sent with a priority");
        assert_eq!(priority.priority, matty_api::models::PostPriority::URGENT);
        assert!(priority.requested_ack);
        assert!(!priority.persistent_notifications);
        cx.update(|_, cx| {
            view.update(cx, |view, cx| {
                assert_eq!(view.priority, Choice::default());
                assert!(view.priority_tag(cx).is_none());
            })
        });
    }

    /// Pressing Acknowledge asks sync to acknowledge that post.
    #[gpui_kit::test]
    fn acknowledging_a_post_asks_sync(cx: &mut gpui_kit::TestAppContext) {
        let (view, cx, events) = channel_view(Features::all(), cx);
        let shown = crate::priority::Shown {
            level: Level::Urgent,
            requested_ack: true,
            ..Default::default()
        };
        cx.update(|_, cx| {
            let bar = crate::priority::ack_bar("p1", Some(&shown), true, Rc::new(|_, _, _| {}), cx);
            assert!(bar.is_some(), "the Acknowledge bar shows");
            view.update(cx, |view, cx| view.acknowledge("p1".into(), true, cx));
        });
        assert_eq!(
            events.borrow().as_slice(),
            [ChannelEvent::Acknowledge {
                post: "p1".into(),
                acknowledged: true
            }]
        );
    }

    /// Scheduling clears the composer and asks sync to schedule; deleting
    /// it from the Scheduled tab cancels it.
    #[gpui_kit::test]
    fn a_scheduled_message_can_be_cancelled(cx: &mut gpui_kit::TestAppContext) {
        let (view, cx, events) = channel_view(Features::all(), cx);
        let at = 1_793_869_200_000;
        cx.update(|_, cx| {
            view.update(cx, |view, cx| {
                view.priority = Choice {
                    level: Level::Important,
                    ..Default::default()
                };
                assert!(view.schedule_button(cx).is_some());
            })
        });
        type_and(&view, cx, "standup notes", |view, window, cx| {
            view.schedule(at, window, cx);
        });
        let scheduled = events.borrow().clone();
        let [
            ChannelEvent::Schedule {
                text,
                at: when,
                priority,
                ..
            },
        ] = scheduled.as_slice()
        else {
            panic!("one schedule, got {scheduled:?}");
        };
        assert_eq!(text.as_ref(), "standup notes");
        assert_eq!(*when, at);
        assert_eq!(
            priority.as_ref().map(|p| p.priority.as_str()),
            Some(matty_api::models::PostPriority::IMPORTANT)
        );
        cx.update(|_, cx| assert_eq!(view.read(cx).composer.read(cx).value(cx).as_ref(), ""));

        // The row stays until the server confirms cancellation.
        let post = matty_api::models::ScheduledPost {
            id: "s1".into(),
            channel_id: "general".into(),
            message: text.to_string(),
            scheduled_at: at,
            ..Default::default()
        };
        let list =
            cx.update(|window, cx| cx.new(|cx| crate::scheduled::ScheduledView::new(window, cx)));
        let deleted = Rc::new(RefCell::new(Vec::new()));
        cx.update(|_, cx| {
            let deleted = deleted.clone();
            cx.subscribe(
                &list,
                move |_, event: &crate::scheduled::ScheduledEvent, _| {
                    deleted.borrow_mut().push(event.clone())
                },
            )
            .detach();
            list.update(cx, |list, cx| {
                list.set_rows(
                    vec![crate::scheduled::Row {
                        post,
                        place: "general".into(),
                        direct: false,
                    }],
                    cx,
                );
                list.delete("s1", cx);
                assert_eq!(list.rows().len(), 1);
                list.set_rows(Vec::new(), cx);
                assert!(list.rows().is_empty());
            });
        });
        assert_eq!(
            deleted.borrow().as_slice(),
            [crate::scheduled::ScheduledEvent::Delete("s1".into())]
        );
    }

    /// With the server's gates off, none of it shows and nothing is sent.
    #[gpui_kit::test]
    fn the_gates_hide_priority_acknowledgements_and_scheduling(cx: &mut gpui_kit::TestAppContext) {
        let (view, cx, events) = channel_view(Features::default(), cx);
        let shown = crate::priority::Shown {
            level: Level::Urgent,
            requested_ack: true,
            ..Default::default()
        };
        cx.update(|_, cx| {
            cx.set_global(crate::scheduled::Scheduled(std::sync::Arc::from([
                matty_api::models::ScheduledPost {
                    id: "s1".into(),
                    channel_id: "general".into(),
                    ..Default::default()
                },
            ])));
            assert!(crate::priority::label(Some(&shown), cx).is_none());
            assert!(
                crate::priority::ack_bar("p1", Some(&shown), true, Rc::new(|_, _, _| {}), cx)
                    .is_none()
            );
            view.update(cx, |view, cx| {
                assert!(view.priority_button(cx).is_none());
                assert!(view.scheduled_hint(cx).is_none());
                // A choice left over from before the gate closed is dropped.
                view.priority = Choice {
                    level: Level::Urgent,
                    ack: true,
                    persistent: true,
                };
            });
        });
        type_and(&view, cx, "hello", |view, window, cx| {
            // Scheduling then waits on this computer instead (#1890).
            assert!(view.schedule_button(cx).is_some());
            let text = view.composer.read(cx).value(cx);
            view.send(text, window, cx);
        });
        assert!(matches!(
            events.borrow().as_slice(),
            [ChannelEvent::Send { priority: None, .. }]
        ));
    }

    #[test]
    fn persistent_notifications_need_named_recipients_within_the_limit() {
        let team = matty_api::models::Group {
            name: "team".into(),
            member_count: 8,
            ..Default::default()
        };
        let groups = [team];
        let ask = |text: &str| persistent_ask(text, None, 5, &groups);
        assert_eq!(ask("ping"), PersistentAsk::TooFew);
        assert_eq!(ask("`@ada` in code"), PersistentAsk::TooFew);
        assert_eq!(
            ask("@ada and @Channel"),
            PersistentAsk::ChannelWide("@channel".into())
        );
        assert_eq!(ask("@ada @ken"), PersistentAsk::Confirm { person: None });
        assert_eq!(
            ask("@ada and @team"),
            PersistentAsk::TooMany { max: 5, count: 9 }
        );
        // A DM only confirms, naming the other person.
        assert_eq!(
            persistent_ask("hi", Some("ada".into()), 5, &groups),
            PersistentAsk::Confirm {
                person: Some("ada".into())
            }
        );
    }
}
