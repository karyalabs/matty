//! Undo for the edit just saved: an Undo beside the message's Edited
//! marker for a few seconds, where the edit happened, instead of a toast
//! over the composer. It goes when the time is up, when it is used, and
//! when the user moves on: another edit, a message sent, another channel.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::{
    AnyElement, App, ElementId, Global, InteractiveElement as _, IntoElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, div,
};

/// How long Undo stays beside an edited message.
pub const SHOWN_FOR: Duration = Duration::from_secs(10);

/// Puts the message back as the server had it before the edit; it runs
/// once.
type Restore = Rc<RefCell<Option<Box<dyn FnOnce(&mut App)>>>>;

/// The edit Undo is offered for: its post, and which offer it is, so an
/// old offer's timer leaves a newer one alone.
#[derive(Clone, Default)]
pub struct EditUndo {
    offer: Option<(SharedString, u64, Restore)>,
    serial: u64,
}

impl Global for EditUndo {}

/// Offers Undo beside `post` for [`SHOWN_FOR`], in place of any earlier
/// offer; `restore` puts the old text back.
pub fn offer(post: SharedString, restore: impl FnOnce(&mut App) + 'static, cx: &mut App) {
    let mut undo = cx.try_global::<EditUndo>().cloned().unwrap_or_default();
    undo.serial += 1;
    let serial = undo.serial;
    let restore: Restore = Rc::new(RefCell::new(Some(Box::new(restore))));
    undo.offer = Some((post, serial, restore));
    cx.set_global(undo);
    cx.spawn(async move |cx| {
        cx.background_executor().timer(SHOWN_FOR).await;
        cx.update(|cx| {
            let current = cx
                .try_global::<EditUndo>()
                .and_then(|undo| undo.offer.as_ref())
                .map(|(_, offer, _)| *offer);
            if current == Some(serial) {
                dismiss(cx);
            }
        });
    })
    .detach();
}

/// The post Undo is offered beside, if any.
pub fn offered_post(cx: &App) -> Option<SharedString> {
    cx.try_global::<EditUndo>()
        .and_then(|undo| undo.offer.as_ref())
        .map(|(post, _, _)| post.clone())
}

/// Whether Undo is offered beside `post`.
pub fn offered(post: &str, cx: &App) -> bool {
    offered_post(cx).is_some_and(|offered| offered == post)
}

/// Undoes the edit of `post`, when Undo is still offered for it.
pub fn undo(post: &str, cx: &mut App) {
    if !offered(post, cx) {
        return;
    }
    let restore = cx
        .try_global::<EditUndo>()
        .and_then(|undo| undo.offer.as_ref())
        .and_then(|(_, _, restore)| restore.borrow_mut().take());
    dismiss(cx);
    if let Some(restore) = restore {
        restore(cx);
    }
}

/// Whether `keystroke` is the Undo edit key, Cmd+Z on macOS and Ctrl+Z
/// elsewhere (`actions::UndoEdit`). The composer reads it itself, since
/// its text field binds the key deeper.
pub fn is_key(keystroke: &gpui_kit::Keystroke) -> bool {
    let mods = &keystroke.modifiers;
    let primary = match crate::actions::Platform::current() {
        crate::actions::Platform::MacOs => mods.platform && !mods.control,
        crate::actions::Platform::Other => mods.control && !mods.platform,
    };
    keystroke.key == "z" && primary && !mods.shift && !mods.alt && !mods.function
}

/// Tells a screen reader that the edit can be undone and with which key,
/// as the toast it replaced did: a status the composer of the pane that
/// shows the message carries while Undo is offered. It takes no space.
pub fn status(id: impl Into<ElementId>) -> AnyElement {
    let keys = crate::actions::shortcut_for("Undo edit").unwrap_or_default();
    div()
        .id(id)
        .role(gpui_kit::Role::Status)
        .aria_label(crate::t!("chan-edit-undo-status", keys = keys.to_string()))
        .test_support()
        .absolute()
        .size_0()
        .into_any_element()
}

/// A newer edit of `post`, made where the offer's window doesn't see it (a
/// pop-out, a split pane), takes Undo away, so the text before the
/// offered edit can't go back over the newer one.
pub fn superseded(post: &str, cx: &mut App) {
    if offered(post, cx) {
        dismiss(cx);
    }
}

/// A post's text and file ids, as the server keeps them.
pub type Revision = (String, Vec<String>);

/// Whether Undo may put `before` back while the server holds `current`:
/// when it has what the edit saved, or hasn't echoed the edit yet and still
/// has `before` (sync sends a post's edits one after another, so the
/// restore reaches the server only once the edit has been answered). Text or files that are neither are a newer edit
/// from another window or client, which Undo doesn't go back over.
pub fn may_restore(current: Option<&Revision>, before: &Revision, saved: &Revision) -> bool {
    current.is_none_or(|current| current == saved || current == before)
}

/// Takes the offer away: the user moved on.
pub fn dismiss(cx: &mut App) {
    let Some(mut undo) = cx.try_global::<EditUndo>().cloned() else {
        return;
    };
    if undo.offer.take().is_some() {
        cx.set_global(undo);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui_kit::test]
    fn undo_runs_once_and_only_for_the_offered_post(cx: &mut gpui_kit::TestAppContext) {
        let runs = Rc::new(std::cell::Cell::new(0));
        cx.update(|cx| {
            let counted = runs.clone();
            offer("p1".into(), move |_| counted.set(counted.get() + 1), cx);
            assert!(offered("p1", cx));
            assert!(!offered("p2", cx));
            undo("p2", cx);
            assert_eq!(runs.get(), 0, "another post's Undo does nothing");
            undo("p1", cx);
            undo("p1", cx);
            assert_eq!(runs.get(), 1);
            assert!(!offered("p1", cx));
        });
    }

    #[gpui_kit::test]
    fn a_newer_edit_elsewhere_takes_undo_away(cx: &mut gpui_kit::TestAppContext) {
        let runs = Rc::new(std::cell::Cell::new(0));
        cx.update(|cx| {
            let counted = runs.clone();
            offer("p1".into(), move |_| counted.set(counted.get() + 1), cx);
            // Another post's edit in a pop-out leaves it.
            superseded("p2", cx);
            assert!(offered("p1", cx));
            // The same post's, B to C there after A to B here, takes it.
            superseded("p1", cx);
            assert!(!offered("p1", cx));
            undo("p1", cx);
        });
        assert_eq!(runs.get(), 0, "A never goes back over C");
    }

    #[test]
    fn undo_restores_before_and_after_the_echo_but_not_over_a_newer_edit() {
        let revision = |text: &str, files: &[&str]| -> Revision {
            (
                text.to_owned(),
                files.iter().map(|file| (*file).to_owned()).collect(),
            )
        };
        let before = revision("A", &["f1"]);
        let saved = revision("B", &["f1", "f2"]);
        // Undo right after Enter: the row shows B, the server copy is
        // still A until the edit comes back.
        assert!(may_restore(Some(&before), &before, &saved));
        // After the echo.
        assert!(may_restore(Some(&saved), &before, &saved));
        // A post no longer loaded: the restore still goes.
        assert!(may_restore(None, &before, &saved));
        // B to C elsewhere.
        assert!(!may_restore(
            Some(&revision("C", &["f1", "f2"])),
            &before,
            &saved
        ));
        // The same text, but a file taken off elsewhere.
        assert!(!may_restore(Some(&revision("B", &["f1"])), &before, &saved));
    }

    #[gpui_kit::test]
    fn the_offer_goes_after_a_while_or_when_replaced(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| offer("p1".into(), |_| {}, cx));
        cx.executor().advance_clock(SHOWN_FOR / 2);
        cx.update(|cx| offer("p2".into(), |_| {}, cx));
        cx.update(|cx| assert!(!offered("p1", cx) && offered("p2", cx)));
        // The first offer's timer leaves the second alone.
        cx.executor().advance_clock(SHOWN_FOR / 2);
        cx.run_until_parked();
        cx.update(|cx| assert!(offered("p2", cx)));
        cx.executor().advance_clock(SHOWN_FOR);
        cx.run_until_parked();
        cx.update(|cx| assert!(!offered("p2", cx)));
    }
}
