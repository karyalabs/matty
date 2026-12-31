//! Actions that need the server while Matty is offline (#163).
//!
//! Reading works from the cache, and sends and drafts wait on this
//! computer. Anything else the server has to do is refused where the user
//! asked for it, before the view changes, with one toast that says so: the
//! action stays where it was, so the user tries again once back online. A
//! command that the network dropped on its way comes back from sync as
//! [`matty_sync::CommandError::Offline`] and reads the same way. One the
//! server refused says the same first sentence, then why ([`refused`]).

use gpui_kit::{App, Entity, SharedString};

use crate::t;
use crate::ui::toast::Notice;

/// The toast's first sentence for a refused action, named as sync names
/// it (`CommandError::Offline::action`), or `None` for one the user did not
/// ask for: background writes such as marking a channel viewed or saving a
/// draft, and loads whose pane already says it is offline.
pub fn refusal(action: &str) -> Option<SharedString> {
    Some(match action {
        "move the thread" => t!("offline-move-thread"),
        "report the message" => t!("offline-report-message"),
        "reveal the message" => t!("offline-reveal-message"),
        "jump to a date" => t!("offline-jump-to-date"),
        "make channel admin" | "remove channel admin" => t!("offline-channel-admin"),
        "add people to the team" => t!("offline-add-to-team"),
        "send email invites" => t!("offline-invite-by-email"),
        "mark threads read" => t!("offline-mark-threads-read"),
        "create category" | "change category" => t!("offline-change-sidebar"),
        "reorder categories" | "delete category" => t!("offline-change-sidebar"),
        "save notification preferences" => t!("offline-notification-settings"),
        "sign out a session" => t!("offline-sign-out-session"),
        "deauthorize an app" => t!("offline-deauthorize-app"),
        "add emoji" => t!("offline-add-emoji"),
        "delete emoji" => t!("offline-delete-emoji"),
        "add bookmark" => t!("offline-add-bookmark"),
        "edit bookmark" | "move bookmark" => t!("offline-change-bookmark"),
        "delete bookmark" => t!("offline-delete-bookmark"),
        "add reaction" => t!("offline-add-reaction"),
        "remove reaction" => t!("offline-remove-reaction"),
        "edit" => t!("offline-edit"),
        "store message" => t!("offline-store-message"),
        "delete" | "delete the message" => t!("offline-delete"),
        "remove link preview" => t!("offline-remove-link-preview"),
        "save message" => t!("offline-save-message"),
        "unsave message" => t!("offline-unsave-message"),
        "pin message" => t!("offline-pin-message"),
        "unpin message" => t!("offline-unpin-message"),
        "mark unread" => t!("offline-mark-unread"),
        "set reminder" => t!("offline-set-reminder"),
        "acknowledge" => t!("offline-acknowledge"),
        "remove acknowledgement" => t!("offline-remove-acknowledgement"),
        "schedule message" => t!("offline-schedule-message"),
        "change scheduled message" => t!("offline-change-scheduled-message"),
        "send scheduled message now" => t!("offline-send-scheduled-now"),
        "delete scheduled message" => t!("offline-delete-scheduled-message"),
        "run action" => t!("offline-run-action"),
        "run command" => t!("offline-run-command"),
        "follow thread" => t!("offline-follow-thread"),
        "unfollow thread" => t!("offline-unfollow-thread"),
        "open direct message" => t!("offline-open-direct-message"),
        "join channel" => t!("offline-join-channel"),
        "leave channel" => t!("offline-leave-channel"),
        "join team" => t!("offline-join-team"),
        "create team" => t!("offline-create-team"),
        "create a group" => t!("offline-create-group"),
        "change a group" => t!("offline-change-group"),
        "convert the group message" => t!("offline-convert-group-message"),
        "send a test notification" => t!("offline-test-notification"),
        "leave team" => t!("offline-leave-team"),
        "archive channel" => t!("offline-archive-channel"),
        "unarchive channel" => t!("offline-unarchive-channel"),
        "change team settings" | "regenerate the invite link" => t!("offline-team-settings"),
        "change the team icon" | "remove the team icon" => t!("offline-team-settings"),
        "make team admin" | "remove team admin" | "remove from team" => t!("offline-team-members"),
        "create channel" => t!("offline-create-channel"),
        "change channel" => t!("offline-change-channel"),
        "change channel privacy" => t!("offline-change-channel-privacy"),
        "change notifications" => t!("offline-change-notifications"),
        "add members" => t!("offline-add-members"),
        "remove member" => t!("offline-remove-member"),
        "set status" | "set your status" | "clear your status" => t!("offline-set-status"),
        "save your profile" | "save your profile attributes" => t!("offline-save-your-profile"),
        "change your picture" => t!("offline-change-your-picture"),
        "remove your picture" => t!("offline-remove-your-picture"),
        "answer the terms of service" => t!("offline-answer-terms"),
        _ => return None,
    })
}

/// The toast for a refused action: "You're offline", then what did not
/// happen and when it can work again.
pub fn notice(action: &str) -> Option<(SharedString, SharedString)> {
    let refused = refusal(action)?;
    Some((
        t!("offline-title"),
        t!("offline-notice", refused = refused.to_string()),
    ))
}

/// The toast for an action the server refused: what did not happen, then
/// `reason`, a sentence from sync. `None` for one the user did not ask for.
pub fn refused(action: &str, reason: &str) -> Option<SharedString> {
    let reason = self::reason(reason);
    let reason = reason.as_ref();
    Some(match action {
        "create a group" => t!("group-create-failed", error = reason),
        "change a group" => t!("group-change-failed", error = reason),
        "join team" => t!("teams-join-failed", error = reason),
        "create team" => t!("teams-create-failed", error = reason),
        "leave team" => t!("teams-leave-failed", error = reason),
        "make team admin" | "remove team admin" => t!("team-members-failed", error = reason),
        "remove from team" => t!("team-members-failed", error = reason),
        "change team settings" => t!("team-settings-failed", error = reason),
        "regenerate the invite link" => t!("team-settings-regenerate-failed", error = reason),
        "get a public link" => t!("chan-public-link-failed", error = reason),
        "send a test notification" => t!("prefs-test-notification-failed", error = reason),
        "change channel" => t!("chan-change-failed", error = reason),
        "change channel privacy" => t!("chan-privacy-failed", error = reason),
        "convert the group message" => t!("chan-convert-group-failed", error = reason),
        "unarchive channel" => t!("chan-unarchive-failed", error = reason),
        // Such as a wrong password for a new email (#212).
        "save your profile" => t!("profile-save-failed", error = reason),
        _ => t!(
            "refused-notice",
            refused = refusal(action)?.to_string(),
            reason = reason
        ),
    })
}

/// The toast for [`refused`]. What failed and why takes longer to read than
/// a confirmation, and a refused edit offers what the user wrote.
pub fn refused_toast(text: SharedString, unsaved: Option<SharedString>) -> Notice {
    let notice = Notice::new(text).timeout(std::time::Duration::from_secs(8));
    match unsaved {
        Some(unsaved) => notice.timeout(std::time::Duration::from_secs(20)).action(
            t!("refused-copy-text"),
            move |_, cx| {
                cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(unsaved.to_string()));
            },
        ),
        None => notice.cancel(t!("refused-dismiss")),
    }
}

/// Moving a thread, reporting a message and adding someone to a channel
/// say they are done before the server answers; a refusal takes that toast
/// back.
pub fn take_back(
    change: &matty_sync::ChangeSet,
    toasts: &Entity<crate::ui::toast::ToastState>,
    cx: &mut App,
) {
    let matty_sync::ChangeSet::Failed(failure) = change else {
        return;
    };
    let id = match failure.action().unwrap_or_default() {
        "move the thread" => "move-thread", // i18n-ignore: an action key
        "report the message" => "flag",     // i18n-ignore: an action key
        "add members" => "add-to-channel",  // i18n-ignore: an action key
        _ => return,
    };
    toasts.update(cx, |toasts, cx| toasts.dismiss(&id.into(), cx));
}

/// Why something failed, in the user's language when `sentence` is one that
/// sync or the API client says (`reasons.ftl`), else as it is: the server's
/// own words.
pub fn reason(sentence: &str) -> SharedString {
    crate::i18n::same_as(sentence, &REASONS).unwrap_or_else(|| sentence.to_owned().into())
}

const REASONS: [&str; 26] = [
    "reason-archived",
    "reason-message-too-long",
    "reason-not-allowed",
    "reason-gone",
    "reason-file-too-big",
    "reason-busy",
    "reason-server-problem",
    "reason-refused",
    "reason-connection",
    "reason-no-posting",
    "reason-no-bookmarks",
    "reason-sent-nothing",
    "reason-already-downloading",
    "reason-app-nothing-to-do",
    "reason-app-more-calls",
    "reason-app-could-not",
    "reason-app-form",
    "reason-app-unreadable",
    "reason-app-refused",
    "reason-unreadable-answer",
    "reason-code",
    "reason-secret",
    "reason-address",
    "reason-disk",
    "reason-disk-full",
    "reason-unreadable-file",
];

/// Why a send failed, for its "Not sent" row. Sync stores a sentence;
/// a send that failed under Matty 1.0 stored the raw error, which is left out.
pub fn not_sent_reason(error: &str) -> Option<SharedString> {
    error.ends_with(['.', '!', '?']).then(|| reason(error))
}

/// "Not sent", and why when that is known.
pub fn not_sent(reason: Option<&SharedString>) -> SharedString {
    match reason {
        Some(reason) => t!("chan-not-sent-why", reason = reason.to_string()),
        None => t!("chan-not-sent"),
    }
}

/// The right pane's empty state while offline, by what it lists: a
/// listing that may hold more than this computer saved says so rather than
/// "nothing here".
pub fn pane_empty(listing: &str) -> (SharedString, SharedString) {
    let text = match listing {
        "search" => t!("offline-empty-search"),
        "mentions" => t!("offline-empty-mentions"),
        "unreads" => t!("offline-empty-unreads"),
        "saved" => t!("offline-empty-saved"),
        "files" => t!("offline-empty-files"),
        "pinned" => t!("offline-empty-pinned"),
        _ => t!("offline-empty-thread"),
    };
    (t!("offline-title"), text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_user_asked_for_is_refused_by_name() {
        let (title, text) = notice("add reaction").unwrap();
        assert_eq!(title, "You're offline");
        assert_eq!(
            text,
            "Couldn't add the reaction. Try again when you're back online."
        );
        for action in [
            "remove reaction",
            "edit",
            "delete",
            "save message",
            "unsave message",
            "pin message",
            "unpin message",
            "mark unread",
            "set reminder",
            "follow thread",
            "unfollow thread",
        ] {
            let (_, text) = notice(action).unwrap();
            assert!(
                text.starts_with("Couldn't ")
                    && text.ends_with("Try again when you're back online."),
                "{action}"
            );
        }
    }

    #[test]
    fn a_message_not_sent_says_why() {
        assert_eq!(not_sent(None), "Not sent");
        let reason = not_sent_reason("This channel is archived.");
        assert_eq!(
            not_sent(reason.as_ref()),
            "Not sent. This channel is archived."
        );
        assert_eq!(not_sent_reason("Forbidden (api.x, HTTP 403)"), None);
    }

    #[test]
    fn background_writes_and_loads_stay_quiet() {
        // Marking a channel viewed, drafts and preferences are not something
        // the user just did, and a pane that loads says so itself.
        for action in [
            "view",
            "save draft",
            "delete draft",
            "save preferences",
            "mark thread read",
            "suggest people",
            "open link",
            "search",
            "load recent mentions",
            "load saved messages",
            "send",
        ] {
            assert_eq!(notice(action), None, "{action}");
        }
    }

    #[test]
    fn panes_say_what_waits_for_the_server() {
        assert!(
            pane_empty("search")
                .1
                .starts_with("Search runs on the server")
        );
        assert!(pane_empty("thread").1.contains("hasn't saved this thread"));
        assert!(pane_empty("saved").1.contains("saved messages"));
        assert!(pane_empty("pinned").1.contains("pinned messages"));
    }

    #[test]
    fn teams_groups_and_the_test_notification_are_refused_by_name() {
        for action in [
            "create team",
            "create a group",
            "change a group",
            "convert the group message",
            "send a test notification",
        ] {
            assert!(notice(action).is_some(), "{action}");
        }
    }

    /// [`reason`] finds a sentence by its English, so the two must agree.
    #[test]
    fn every_reason_is_one_that_is_said() {
        // i18n-ignore: file names
        let said = [
            include_str!("../../matty-api/src/error.rs"),
            include_str!("../../matty-sync/src/apps.rs"),
            include_str!("../../matty-sync/src/bookmarks.rs"),
            include_str!("../../matty-sync/src/download.rs"),
            include_str!("../../matty-sync/src/engine.rs"),
            include_str!("../../matty-sync/src/outbox.rs"),
        ]
        .concat();
        let english: Vec<_> = REASONS
            .iter()
            .map(|id| crate::i18n::text(id, &[]))
            .collect();
        for sentence in &english {
            assert!(
                said.contains(&format!("{:?}", sentence.as_ref())),
                "{sentence}"
            );
        }
        crate::i18n::use_here(crate::i18n::negotiate(Some("en-XA")));
        for sentence in &english {
            assert_ne!(reason(sentence), *sentence);
        }
        assert_eq!(reason("Ask your admin."), "Ask your admin.");
    }
}
