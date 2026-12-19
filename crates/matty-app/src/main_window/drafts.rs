//! Drafts between the composers, sync, the sidebar and the Drafts view
//! (#114): composers save into the [`DraftBook`] and through sync; what
//! sync stores (this device, another one, the server's list) comes back
//! into the book and the composer showing it.

use std::collections::HashSet;
use std::sync::Arc;

use gpui_kit::{App, Context, SharedString, Window};

use super::MainWindow;
use crate::ui::toast::Notice;

/// How long "Draft deleted · Undo" stays.
const UNDO_DRAFTS: std::time::Duration = std::time::Duration::from_secs(8);
use crate::composer_draft::{DraftBook, DraftKey, DraftSave, Kept};
use crate::drafts::{Draft, DraftsModel};

/// The book drops empty drafts, so even an entry with only files is newer work.
fn restore_deleted_draft(key: DraftKey, kept: Kept, cx: &mut App) -> Option<DraftSave> {
    if DraftBook::get(cx, &key).is_some() {
        return None;
    }
    let save = DraftSave {
        key: key.clone(),
        text: kept.text.clone(),
        files: kept
            .uploads
            .iter()
            .map(|upload| upload.id.clone())
            .collect(),
    };
    DraftBook::put(key, kept, cx);
    Some(save)
}

impl MainWindow {
    /// A composer's draft changed: sync stores it and the sidebar follows.
    pub(super) fn save_draft(&mut self, save: &DraftSave, cx: &mut Context<Self>) {
        if let Some(live) = &self.live {
            live.send(matty_sync::Command::SaveDraft {
                channel_id: save.key.channel_id.to_string(),
                root_id: save.key.root_id.to_string(),
                message: save.text.to_string(),
                file_ids: live.file_ids(&save.files),
            });
        }
        self.refresh_drafts(cx);
    }

    /// Sync's copy of a draft changed: the book takes it unless it already
    /// holds the same, and a composer showing it follows. A draft another
    /// device deleted, as when the user sent the message there, goes
    /// quietly, as in Mattermost.
    pub(super) fn draft_stored(
        &mut self,
        key: DraftKey,
        draft: Option<Arc<matty_api::models::Draft>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = DraftBook::get(cx, &key);
        let kept = match draft {
            None if current.is_none() => return,
            None => Kept::default(),
            Some(draft) => {
                let Some(live) = self.live.as_mut() else {
                    return;
                };
                let current = current.unwrap_or_default();
                let tray: Vec<SharedString> = current
                    .uploads
                    .iter()
                    .map(|upload| upload.id.clone())
                    .collect();
                let file_ids = live.file_ids(&tray);
                if current.text.as_ref() == draft.message && file_ids == draft.file_ids {
                    return;
                }
                // Files already in the tray keep their chips; the rest come
                // as finished uploads.
                let uploads = draft
                    .file_ids
                    .iter()
                    .map(|file_id| {
                        current
                            .uploads
                            .iter()
                            .find(|upload| {
                                live.file_ids(std::slice::from_ref(&upload.id))
                                    .first()
                                    .is_some_and(|id| id == file_id)
                            })
                            .cloned()
                            .unwrap_or_else(|| live.draft_upload(&draft.channel_id, file_id))
                    })
                    .collect();
                Kept {
                    text: draft.message.clone().into(),
                    uploads,
                    update_at: draft.update_at,
                }
            }
        };
        DraftBook::put(key.clone(), kept, cx);
        if key.is_thread() {
            let detail = self.threads.read(cx).detail().clone();
            for pane in [self.right_pane.clone(), detail] {
                pane.update(cx, |pane, cx| pane.refresh_draft(window, cx));
            }
        } else {
            self.channel
                .update(cx, |view, cx| view.refresh_draft(window, cx));
        }
        self.refresh_drafts(cx);
    }

    /// Sync's copy of a draft changed on its own: on another device, or in
    /// the server's list. A delete from elsewhere never empties a composer
    /// showing the draft (#1913): sending any message from another device
    /// deletes the channel's draft, and what the user is writing here would
    /// go with no way back. The text stays, in the book too, and goes to
    /// sync again with the next edit; clearing it is the user's to do.
    pub(super) fn draft_arrived(
        &mut self,
        key: DraftKey,
        draft: Option<Arc<matty_api::models::Draft>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if draft.is_none() && self.composer_shows(&key, cx) {
            return;
        }
        self.draft_stored(key, draft, window, cx);
    }

    /// Whether a composer on screen holds `key`'s draft with something in it.
    fn composer_shows(&self, key: &DraftKey, cx: &App) -> bool {
        if key.is_thread() {
            let detail = self.threads.read(cx).detail().clone();
            [&self.right_pane, &detail]
                .into_iter()
                .any(|pane| pane.read(cx).shows_draft(key, cx))
        } else {
            self.channel.read(cx).shows_draft(key, cx)
                || self
                    .split
                    .pane
                    .as_ref()
                    .and_then(|pane| pane.read(cx).channel_view())
                    .is_some_and(|view| view.read(cx).shows_draft(key, cx))
        }
    }

    /// A draft the Drafts view deleted or sent: gone from the book, sync
    /// and any composer showing it.
    pub(super) fn drop_draft(
        &mut self,
        draft: &Draft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = match &draft.thread_root {
            Some(root) => DraftKey::thread(draft.channel_id.clone(), root.clone()),
            None => DraftKey::channel(draft.channel_id.clone()),
        };
        let kept = DraftBook::get(cx, &key).unwrap_or_else(|| Kept {
            text: draft.body.clone(),
            ..Kept::default()
        });
        self.draft_stored(key.clone(), None, window, cx);
        self.save_draft(
            &DraftSave {
                key: key.clone(),
                text: SharedString::default(),
                files: Vec::new(),
            },
            cx,
        );
        self.offer_undo_drafts(key, kept, window, cx);
    }

    /// "Draft deleted · Undo" (#1570): Mattermost's Delete is final, and
    /// Delete all (#1564) takes every draft at once. Deletes in the same
    /// few seconds share one toast, which brings them all back.
    fn offer_undo_drafts(
        &mut self,
        key: DraftKey,
        kept: Kept,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if kept.text.trim().is_empty() && kept.uploads.is_empty() {
            return;
        }
        self.deleted_drafts.retain(|(deleted, _)| deleted != &key);
        self.deleted_drafts.push((key, kept));
        let count = self.deleted_drafts.len();
        let deleted = self.deleted_drafts.clone();
        let view = cx.weak_entity();
        self.toasts.update(cx, |toasts, cx| {
            toasts.push(
                "undo-drafts",
                Notice::new(crate::t!("drafts-deleted", count = count))
                    // Its own copy: a hovered toast outlives the batch's
                    // timer.
                    .action(crate::t!("drafts-deleted-undo"), move |window, cx| {
                        let deleted = deleted.clone();
                        view.update(cx, |this, cx| this.undo_drafts(deleted, window, cx))
                            .ok();
                    })
                    .timeout(UNDO_DRAFTS),
                cx,
            );
        });
        // The list goes with the toast.
        self._deleted_drafts_task = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(UNDO_DRAFTS).await;
            this.update(cx, |this, _| this.deleted_drafts.clear()).ok();
        }));
    }

    /// Undo on "Draft deleted" restores each draft that hasn't been replaced.
    fn undo_drafts(
        &mut self,
        deleted: Vec<(DraftKey, Kept)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self._deleted_drafts_task = None;
        self.deleted_drafts.clear();
        for (key, kept) in deleted {
            let Some(save) = restore_deleted_draft(key, kept, cx) else {
                continue;
            };
            if save.key.is_thread() {
                let detail = self.threads.read(cx).detail().clone();
                for pane in [self.right_pane.clone(), detail] {
                    pane.update(cx, |pane, cx| pane.refresh_draft(window, cx));
                }
            } else {
                self.channel
                    .update(cx, |view, cx| view.refresh_draft(window, cx));
            }
            self.save_draft(&save, cx);
        }
    }

    /// The Drafts view's Move… (#1588): the draft's text leaves `from` for
    /// `to`, after any draft already there. Uploads belong to the channel
    /// they went to, so a draft with files stays.
    pub(super) fn move_draft(
        &mut self,
        from: SharedString,
        to: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (source, target) = (DraftKey::channel(from), DraftKey::channel(to.clone()));
        let Some(moving) = DraftBook::get(cx, &source) else {
            return;
        };
        if !moving.uploads.is_empty() {
            self.toasts.update(cx, |toasts, cx| {
                toasts.push(
                    "move-draft",
                    Notice::new(crate::t!("drafts-move-files"))
                        .timeout(std::time::Duration::from_secs(6)),
                    cx,
                );
            });
            return;
        }
        let there = DraftBook::get(cx, &target).unwrap_or_default();
        let text: SharedString = match there.text.trim() {
            "" => moving.text.clone(),
            _ => format!("{}\n\n{}", there.text.trim_end(), moving.text).into(),
        };
        let files = there
            .uploads
            .iter()
            .map(|upload| upload.id.clone())
            .collect();
        DraftBook::put(
            target.clone(),
            Kept {
                text: text.clone(),
                update_at: moving.update_at.max(there.update_at),
                ..there
            },
            cx,
        );
        self.save_draft(
            &DraftSave {
                key: target,
                text,
                files,
            },
            cx,
        );
        self.draft_stored(source.clone(), None, window, cx);
        self.save_draft(
            &DraftSave {
                key: source,
                text: SharedString::default(),
                files: Vec::new(),
            },
            cx,
        );
        self.channel
            .update(cx, |view, cx| view.refresh_draft(window, cx));
        // The split's channel too, should it show either place.
        if let Some(second) = self
            .split
            .pane
            .as_ref()
            .and_then(|pane| pane.read(cx).channel_view().cloned())
        {
            second.update(cx, |view, cx| view.refresh_draft(window, cx));
        }
        let name = self
            .sidebar
            .read(cx)
            .model()
            .categories
            .iter()
            .flat_map(|category| category.rows.iter())
            .find(|row| row.id == to)
            .map(|row| row.name.to_string())
            .unwrap_or_default();
        let view = cx.weak_entity();
        self.toasts.update(cx, |toasts, cx| {
            toasts.push(
                "move-draft",
                Notice::new(crate::t!("drafts-moved", channel = name))
                    .action(crate::t!("drafts-open"), move |window, cx| {
                        let to = to.clone();
                        view.update(cx, |this, cx| this.open_channel(to, window, cx))
                            .ok();
                    })
                    .timeout(std::time::Duration::from_secs(6)),
                cx,
            );
        });
    }

    /// Check every attachment before consuming any upload jobs. Only a normal
    /// send can carry local files in the outbox until the connection returns.
    fn draft_files(
        &mut self,
        draft: &Draft,
        scheduling: bool,
        cx: &mut Context<Self>,
    ) -> Option<(DraftKey, Vec<SharedString>)> {
        let key = match &draft.thread_root {
            Some(root) => DraftKey::thread(draft.channel_id.clone(), root.clone()),
            None => DraftKey::channel(draft.channel_id.clone()),
        };
        let files: Vec<SharedString> = DraftBook::get(cx, &key)
            .map(|kept| {
                kept.uploads
                    .iter()
                    .map(|upload| upload.id.clone())
                    .collect()
            })
            .unwrap_or_default();
        let matches = if key.is_thread() {
            let detail = self.threads.read(cx).detail();
            self.right_pane.read(cx).draft_files_match(&key, &files)
                && detail.read(cx).draft_files_match(&key, &files)
        } else {
            self.channel.read(cx).draft_files_match(&key, &files)
        };
        if !matches
            || self
                .live
                .as_ref()
                .is_some_and(|live| !live.can_take_files(&files, scheduling))
        {
            self.toasts.update(cx, |toasts, cx| {
                toasts.push(
                    "draft-files",
                    Notice::new(crate::t!("chan-draft-files-pending"))
                        .timeout(std::time::Duration::from_secs(6)),
                    cx,
                );
            });
            return None;
        }
        Some((key, files))
    }

    /// The Drafts view's Send: the draft goes as a post, then away.
    pub(super) fn send_draft(
        &mut self,
        draft: &Draft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((key, files)) = self.draft_files(draft, false, cx) else {
            return;
        };
        if let Some(live) = self.live.as_mut() {
            let (file_ids, local_files) = live.take_files(&files);
            live.send(matty_sync::Command::SendPost {
                pending_post_id: String::new(),
                channel_id: draft.channel_id.to_string(),
                root_id: key.root_id.to_string(),
                message: draft.body.to_string(),
                file_ids,
                local_files,
                props: crate::embeds::send_props(true),
                kind: String::new(),
                priority: None,
            });
        }
        self.drop_draft(draft, window, cx);
    }

    /// The Drafts view's Schedule: the draft becomes a scheduled message
    /// for `at`, then goes away.
    pub(super) fn schedule_draft(
        &mut self,
        draft: &Draft,
        at: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.scheduling_unavailable("schedule message", cx) {
            return;
        }
        let Some((key, files)) = self.draft_files(draft, true, cx) else {
            return;
        };
        self.schedule_message(
            draft.channel_id.to_string(),
            key.root_id.to_string(),
            (&draft.body, &files, at),
            None,
            cx,
        );
        self.drop_draft(draft, window, cx);
    }

    /// The composer's "Set draft aside" (#1886): its text waits in Drafts.
    pub(super) fn set_draft_aside(&mut self, text: &SharedString, cx: &mut Context<Self>) {
        // The text is the composer's on screen, whose channel a held switch
        // can leave behind the selected one.
        let (Some(channel), Some(account)) = (self.shown_channel(cx), self.nudge_account(cx))
        else {
            return;
        };
        self.put_aside(account, channel.to_string(), text.to_string(), cx);
        self.toasts.update(cx, |toasts, cx| {
            toasts.push(
                "draft-aside",
                Notice::new(crate::t!("drafts-aside-done"))
                    .timeout(std::time::Duration::from_secs(4)),
                cx,
            );
        });
        self.refresh_drafts(cx);
    }

    fn put_aside(
        &mut self,
        account: String,
        channel_id: String,
        message: String,
        cx: &mut Context<Self>,
    ) {
        // Two set aside in the same millisecond still get their own ids.
        let latest = self
            .settings
            .read(cx)
            .get()
            .drafts_aside
            .iter()
            .map(|draft| draft.at)
            .max();
        let at = crate::clock::now()
            .timestamp()
            .as_millisecond()
            .max(latest.map_or(0, |latest| latest + 1));
        crate::settings::SettingsStore::global(cx).update(cx, |store, cx| {
            store.update(cx, |settings| {
                crate::drafts::set_aside(
                    &mut settings.drafts_aside,
                    crate::drafts::AsideDraft {
                        account,
                        channel_id,
                        message,
                        at,
                    },
                )
            })
        });
    }

    /// Open on a draft set aside (#1886): its channel opens with the text
    /// back in the composer, and whatever the composer held by then is set
    /// aside in its place.
    pub(super) fn restore_aside(
        &mut self,
        draft: &Draft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(at) = draft.aside else {
            return;
        };
        // An aside stores only text. Refuse the swap before touching either
        // draft if the current one would lose an attachment.
        let key = DraftKey::channel(draft.channel_id.clone());
        if !self.channel.read(cx).draft_files_match(&key, &[])
            || DraftBook::get(cx, &key).is_some_and(|kept| !kept.uploads.is_empty())
        {
            self.toasts.update(cx, |toasts, cx| {
                toasts.push(
                    "restore-aside",
                    Notice::new(crate::t!("chan-restore-aside-files"))
                        .timeout(std::time::Duration::from_secs(6)),
                    cx,
                );
            });
            return;
        }
        let mut taken = None;
        crate::settings::SettingsStore::global(cx).update(cx, |store, cx| {
            store.update(cx, |settings| {
                taken = crate::drafts::take_aside(&mut settings.drafts_aside, at)
            })
        });
        let Some(taken) = taken else {
            self.refresh_drafts(cx);
            return;
        };
        self.open_channel(draft.channel_id.clone(), window, cx);
        if let Some(current) = DraftBook::get(cx, &key)
            && !current.text.trim().is_empty()
        {
            self.put_aside(
                taken.account.clone(),
                taken.channel_id.clone(),
                current.text.to_string(),
                cx,
            );
        }
        DraftBook::put(
            key.clone(),
            Kept {
                text: taken.message.clone().into(),
                update_at: crate::clock::now().timestamp().as_millisecond(),
                ..Kept::default()
            },
            cx,
        );
        self.channel
            .update(cx, |view, cx| view.refresh_draft(window, cx));
        self.save_draft(
            &DraftSave {
                key,
                text: taken.message.into(),
                files: Vec::new(),
            },
            cx,
        );
    }

    /// Send or Delete on a draft set aside (#1886).
    pub(super) fn drop_aside(&mut self, draft: &Draft, send: bool, cx: &mut Context<Self>) {
        let Some(at) = draft.aside else {
            return;
        };
        let mut taken = None;
        crate::settings::SettingsStore::global(cx).update(cx, |store, cx| {
            store.update(cx, |settings| {
                taken = crate::drafts::take_aside(&mut settings.drafts_aside, at)
            })
        });
        if send && let Some(taken) = taken {
            self.send_text(&taken.channel_id, &taken.message);
        }
        self.refresh_drafts(cx);
    }

    /// The drafts in a composer on screen in this frame's layout: the
    /// channel in each pane drawn (both side by side, only the focused one
    /// when the split folds), the thread in the right pane, and the one
    /// Threads shows. `split` says the panes fit side by side.
    pub(super) fn shown_drafts(&self, split: bool, cx: &App) -> HashSet<DraftKey> {
        let mut shown = HashSet::new();
        // An expanded right pane, Threads, Drafts or sign-in takes the
        // channels' place.
        let channels = !self.right_pane_expanded()
            && !self.threads_open
            && !self.drafts_open
            && self.login.is_none();
        if channels {
            let second = self.shown_split();
            let folded = second.is_some() && !split;
            if !folded || !self.second_focused() {
                shown.extend(self.channel.read(cx).draft_key());
            }
            if let Some(pane) = second
                && (!folded || self.second_focused())
            {
                shown.extend(pane.read(cx).draft_key(cx));
            }
        }
        if self.right_pane_open && !self.threads_open && !self.drafts_open {
            shown.extend(self.right_pane.read(cx).draft_key());
        }
        if self.threads_open {
            shown.extend(self.threads.read(cx).detail().read(cx).draft_key());
        }
        shown
    }

    /// The sidebar's pencils and Drafts count, and the Drafts view's list,
    /// from the book. A draft whose composer is on screen is listed but
    /// neither marked nor counted until the user moves away, so typing
    /// does not flag the channel being typed in.
    pub(super) fn refresh_drafts(&mut self, cx: &mut Context<Self>) {
        let all = DraftBook::all(cx);
        let mut drafted = DraftBook::channels(cx);
        drafted.retain(|id| !self.shown_drafts.contains(&DraftKey::channel(id.clone())));
        let mut away = 0;
        let sidebar = self.sidebar.read(cx).model();
        let clock = crate::settings::ClockFormat::current(cx);
        let zone = crate::clock::zone();
        let now = crate::clock::now();
        let today = now.date();
        let now_ms = now.timestamp().as_millisecond();
        let drafts = all
            .into_iter()
            .filter_map(|(key, kept)| {
                let row = match &self.live {
                    Some(live) => live.row(&key.channel_id)?,
                    None => sidebar.row(&key.channel_id)?.clone(),
                };
                let direct = matches!(
                    row.kind,
                    crate::sidebar::ChannelKind::Direct { .. }
                        | crate::sidebar::ChannelKind::Group { .. }
                );
                let (minutes, day, _) = crate::transcript::when(kept.update_at, &zone, today);
                let stale =
                    kept.uploads.is_empty() && crate::drafts::is_stale(kept.update_at, now_ms);
                if !self.shown_drafts.contains(&key) {
                    away += 1;
                }
                let thread_root = key.is_thread().then_some(key.root_id);
                Some(Draft {
                    channel_id: key.channel_id,
                    channel_name: row.name,
                    direct,
                    thread_root,
                    body: kept.text,
                    // As Mattermost's Drafts says it: "6 days ago".
                    updated: crate::threads::ago(kept.update_at, &now)
                        .unwrap_or_else(|| format!("{day} {}", clock.format(minutes)).into()),
                    stale,
                    aside: None,
                })
            })
            .collect::<Vec<_>>();
        let booked = drafts.len();
        let mut drafts = drafts;
        // Then the ones set aside on this computer (#1886), newest first.
        if let Some(live) = &self.live
            && let Some(account) = self.nudge_account(cx)
        {
            let aside = self.settings.read(cx).get().drafts_aside.clone();
            drafts.extend(
                aside
                    .into_iter()
                    .rev()
                    .filter(|aside| aside.account == account)
                    .filter_map(|aside| {
                        let row = live.row(&aside.channel_id)?;
                        let direct = matches!(
                            row.kind,
                            crate::sidebar::ChannelKind::Direct { .. }
                                | crate::sidebar::ChannelKind::Group { .. }
                        );
                        let (minutes, day, _) = crate::transcript::when(aside.at, &zone, today);
                        Some(Draft {
                            channel_id: aside.channel_id.into(),
                            channel_name: row.name,
                            direct,
                            thread_root: None,
                            body: aside.message.into(),
                            updated: crate::threads::ago(aside.at, &now).unwrap_or_else(|| {
                                format!("{day} {}", clock.format(minutes)).into()
                            }),
                            stale: false,
                            aside: Some(aside.at),
                        })
                    }),
            );
        }
        // As in Mattermost, Drafts counts the team's own, which the list
        // shows: its channels and the direct messages every team has.
        self.set_draft_marks(drafted, away + drafts.len() - booked, cx);
        let model = DraftsModel { drafts };
        self.drafts.update(cx, |view, cx| {
            if view.model() != &model {
                view.set_model(model, cx);
            }
        });
    }

    fn set_draft_marks(
        &mut self,
        drafted: std::collections::HashSet<SharedString>,
        count: usize,
        cx: &mut Context<Self>,
    ) {
        self.sidebar.update(cx, |sidebar, cx| {
            let model = sidebar.model();
            if model.drafted != drafted || model.drafts != count {
                let mut model = model.clone();
                model.drafted = drafted;
                model.drafts = count;
                sidebar.set_model(model, cx);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #1913 and the review of #2002: text written here and saved, then a
    /// delete from another device (as sending any message there makes):
    /// the composer keeps the text, the draft stays listed, and the next
    /// edit saves it again. A delete in the Drafts view still clears it.
    #[gpui_kit::test]
    fn a_delete_from_another_device_keeps_the_text_being_written(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        use crate::composer_draft::SAVE_PAUSE;
        use gpui_kit::Focusable as _;
        cx.update(crate::test_support::init);
        let (main, cx) = cx.add_window_view(MainWindow::new);
        cx.run_until_parked();
        // The fixture's channel goes straight into the view, past sign-in:
        // preview mode is process-wide and would change what other tests in
        // this binary see.
        let channel = cx.update(|_, cx| main.read(cx).channel.clone());
        cx.update(|window, cx| {
            main.update(cx, |main, cx| {
                main.login = None;
                main.selected_channel = Some("general".into());
                cx.notify();
            });
            channel.update(cx, |view, cx| {
                view.set_model(crate::preview::channel("general"), window, cx)
            });
            window.draw(cx).clear(cx);
        });
        let key = DraftKey::channel("general");
        let composer = cx.update(|_, cx| channel.read(cx).composer_for_tests().clone());
        cx.update(|window, cx| {
            composer.update(cx, |composer, cx| composer.set_value("", window, cx));
            let input = composer.read(cx).input().clone();
            input.read(cx).focus_handle(cx).focus(window, cx);
        });
        let text = |cx: &mut gpui_kit::VisualTestContext| {
            cx.update(|_, cx| composer.read(cx).value(cx).to_string())
        };
        let listed = |cx: &mut gpui_kit::VisualTestContext| {
            cx.update(|_, cx| DraftBook::get(cx, &key).map(|kept| kept.text.to_string()))
        };

        // Written here and saved.
        cx.simulate_input("A longer answer");
        cx.executor().advance_clock(SAVE_PAUSE);
        cx.run_until_parked();
        assert_eq!(listed(cx).as_deref(), Some("A longer answer"));

        // Another device sends in the channel; the server drops the draft.
        cx.update(|window, cx| {
            main.update(cx, |main, cx| {
                main.draft_arrived(key.clone(), None, window, cx)
            })
        });
        cx.run_until_parked();
        assert_eq!(text(cx), "A longer answer");
        assert_eq!(listed(cx).as_deref(), Some("A longer answer"));

        // Writing on saves it again.
        cx.simulate_input(" goes on");
        cx.executor().advance_clock(SAVE_PAUSE);
        cx.run_until_parked();
        assert_eq!(listed(cx).as_deref(), Some("A longer answer goes on"));

        // A delete in the Drafts view is the user's own: the box empties.
        let shown = Draft {
            channel_id: key.channel_id.clone(),
            channel_name: SharedString::default(),
            direct: false,
            thread_root: None,
            body: "A longer answer goes on".into(),
            updated: SharedString::default(),
            stale: false,
            aside: None,
        };
        cx.update(|window, cx| main.update(cx, |main, cx| main.drop_draft(&shown, window, cx)));
        cx.run_until_parked();
        assert_eq!(text(cx), "");
        assert_eq!(listed(cx), None);
    }

    #[gpui_kit::test]
    fn undo_preserves_a_newer_file_only_draft(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            let key = DraftKey::channel("town-square");
            let deleted = Kept {
                text: "old message".into(),
                ..Kept::default()
            };
            let file = crate::preview::bookmark_file();
            DraftBook::put(
                key.clone(),
                Kept {
                    uploads: vec![file.clone()],
                    ..Kept::default()
                },
                cx,
            );

            assert!(restore_deleted_draft(key.clone(), deleted.clone(), cx).is_none());
            let current = DraftBook::get(cx, &key).unwrap();
            assert!(current.text.is_empty());
            assert_eq!(current.uploads[0].id, file.id);

            let other = DraftKey::thread("town-square", "root");
            let save = restore_deleted_draft(other, deleted, cx).unwrap();
            assert_eq!(save.text.as_ref(), "old message");
        });
    }
}
