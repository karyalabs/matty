//! Undo delete (#1542): with the setting on, a deleted message stays
//! where it is, dimmed, with "Deleting…", Undo and Delete now, until sync
//! deletes it. Sync keeps the hold on disk, so a quit still deletes it;
//! this global only mirrors which posts wait and how to answer.

use std::collections::HashSet;
use std::rc::Rc;

use gpui_kit::{App, Global};

/// Sends a command to the signed-in window's sync.
pub type Send = Rc<dyn Fn(matty_sync::Command, &mut App)>;

/// The posts whose delete is held, and how to undo or hurry one.
#[derive(Clone, Default)]
pub struct HeldDeletes {
    ids: Rc<HashSet<String>>,
    send: Option<Send>,
}

impl Global for HeldDeletes {}

/// Where the signed-in window's sync takes the answers.
pub fn install(send: Send, cx: &mut App) {
    cx.set_global(HeldDeletes {
        ids: Rc::default(),
        send: Some(send),
    });
}

/// Sync's list of held deletes. Returns whether it changed.
pub fn set(ids: &[String], cx: &mut App) -> bool {
    let ids: HashSet<String> = ids.iter().cloned().collect();
    let mut held = cx.try_global::<HeldDeletes>().cloned().unwrap_or_default();
    if *held.ids == ids {
        return false;
    }
    held.ids = Rc::new(ids);
    cx.set_global(held);
    true
}

/// Whether `post`'s delete is held.
pub fn held(post: &str, cx: &App) -> bool {
    cx.try_global::<HeldDeletes>()
        .is_some_and(|held| held.ids.contains(post))
}

fn send(command: matty_sync::Command, cx: &mut App) {
    if let Some(send) = cx
        .try_global::<HeldDeletes>()
        .and_then(|held| held.send.clone())
    {
        send(command, cx);
    }
}

/// Undo: the message stays.
pub fn keep(post: &str, cx: &mut App) {
    send(
        matty_sync::Command::KeepPost {
            post_id: post.to_string(),
        },
        cx,
    );
}

/// Delete now: the hold ends at once, and stays on disk until the
/// server has it, as any held delete does.
pub fn delete_now(post: &str, cx: &mut App) {
    send(
        matty_sync::Command::HoldDelete {
            post_id: post.to_string(),
            seconds: 0,
        },
        cx,
    );
}

/// How a delete the user confirmed goes: held for Undo when the setting
/// asks for it and the post is the user's own, else at once. An admin
/// removing someone else's post wants it gone now.
pub fn delete_command(post: &str, mine: bool, cx: &App) -> matty_sync::Command {
    let seconds = crate::settings::SettingsStore::global(cx)
        .read(cx)
        .get()
        .undo_delete;
    if !waits(mine, cx) {
        matty_sync::Command::DeletePost {
            post_id: post.to_string(),
        }
    } else {
        matty_sync::Command::HoldDelete {
            post_id: post.to_string(),
            seconds: u64::from(seconds),
        }
    }
}

/// Whether deleting the user's own sent post waits for Undo, so the view
/// keeps it on screen until sync lets it go.
pub fn waits(mine: bool, cx: &App) -> bool {
    mine && crate::settings::SettingsStore::global(cx)
        .read(cx)
        .get()
        .undo_delete
        > 0
}
