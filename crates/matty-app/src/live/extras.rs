//! The open channel's bookmarks and App bindings (#226), and the App
//! calls and bookmark changes this view made, so only the window that
//! asked hears how they went.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use matty_api::models::{AppBinding, AppContext, ChannelBookmark};
use matty_sync::{AppAnswer, AppCommand, ChangeSet, Command};

use super::{Live, Update};
use crate::apps::{AppAsk, ChannelApps};
use crate::bookmarks::{BookmarkAsk, BookmarksModel};

/// What a view keeps about bookmarks and Apps.
#[derive(Default)]
pub(crate) struct Extras {
    /// The open channel's bookmarks, once sync has them; `None` hides the
    /// bar.
    bookmarks: Option<Arc<[ChannelBookmark]>>,
    /// The open channel's App bindings.
    bindings: Option<Arc<[AppBinding]>>,
    /// The bindings of each channel this view or a pop-out opened, by
    /// channel: a post's menu offers them in any window.
    known_bindings: Rc<RefCell<HashMap<String, Arc<[AppBinding]>>>>,
    /// App calls this view made, by id.
    calls: RefCell<HashSet<String>>,
    /// Counts the calls of this view and its pop-outs.
    next_call: Rc<Cell<u64>>,
}

impl Extras {
    /// What a pop-out starts with.
    pub(super) fn fork(&self) -> Self {
        Self {
            known_bindings: self.known_bindings.clone(),
            next_call: self.next_call.clone(),
            ..Self::default()
        }
    }
}

impl Live {
    /// Sends a bookmark change the user made.
    pub fn bookmark(&self, ask: &BookmarkAsk) {
        self.send(Command::Bookmark(ask.clone()));
    }

    /// Runs the App binding the user chose.
    pub fn run_app(&self, ask: &AppAsk) {
        let known = self.view.extras.known_bindings.borrow();
        let Some((binding, app_id)) = known
            .get(ask.channel_id.as_ref())
            .and_then(|bindings| crate::apps::find(bindings, &ask.location))
        else {
            return;
        };
        let next = self.view.extras.next_call.get() + 1;
        self.view.extras.next_call.set(next);
        let call_id = format!("{}:{next}", self.me.0);
        self.view.extras.calls.borrow_mut().insert(call_id.clone());
        let context = AppContext {
            app_id,
            location: ask.location.to_string(),
            user_agent: matty_api::APPS_USER_AGENT.into(),
            team_id: self.team.clone().unwrap_or_default(),
            channel_id: ask.channel_id.to_string(),
            post_id: ask
                .post_id
                .as_ref()
                .map(ToString::to_string)
                .unwrap_or_default(),
            root_id: ask
                .root_id
                .as_ref()
                .map(ToString::to_string)
                .unwrap_or_default(),
        };
        self.send(Command::App(AppCommand::Run {
            call_id,
            binding: Box::new(binding.clone()),
            context: Box::new(context),
        }));
    }

    /// Asks for the App bindings of the channel just opened.
    pub(super) fn ask_bindings(&mut self, channel_id: &str) {
        self.view.extras.bookmarks = None;
        self.view.extras.bindings = None;
        self.send(Command::App(AppCommand::Bindings {
            channel_id: channel_id.to_owned(),
            team_id: self.team.clone().unwrap_or_default(),
        }));
    }

    /// The bar for the open channel, where the server has bookmarks.
    pub(super) fn bookmarks_model(&self) -> Option<BookmarksModel> {
        let open = self.view.open.as_ref()?;
        let list = self.view.extras.bookmarks.as_deref()?;
        Some(crate::bookmarks::model(&open.id, list, self.can_bookmark()))
    }

    /// Whether the user may change the open channel's bookmarks: anyone
    /// but a guest, in a channel that is not archived, as Mattermost's
    /// default roles allow. The server has the last word.
    fn can_bookmark(&self) -> bool {
        let archived = self.view.channel.as_ref().is_some_and(|c| c.delete_at != 0);
        let guest = self.my_roles().any(|role| role == "system_guest");
        !archived && !guest
    }

    /// The open channel's App bindings for the views.
    pub(super) fn channel_apps(&self) -> ChannelApps {
        match (&self.view.open, self.view.extras.bindings.as_deref()) {
            (Some(open), Some(bindings)) => crate::apps::channel_apps(&open.id, bindings),
            (Some(open), None) => ChannelApps {
                channel_id: open.id.clone(),
                ..ChannelApps::default()
            },
            _ => ChannelApps::default(),
        }
    }

    /// The open channel's details now, before or after its first posts.
    fn current_details(&self) -> super::Details {
        self.shown_details().unwrap_or_else(|| self.details(0))
    }

    /// Applies a change about bookmarks or Apps; `false` when it is none.
    pub(super) fn apply_extra(&mut self, change: &ChangeSet, update: &mut Update) -> bool {
        match change {
            ChangeSet::Bookmarks {
                channel_id,
                bookmarks,
            } => {
                if self.is_open(channel_id) {
                    self.view.extras.bookmarks = Some(bookmarks.clone());
                    update.details = Some(self.current_details());
                }
            }
            ChangeSet::AppBindings {
                channel_id,
                bindings,
            } => {
                if self.is_open(channel_id) {
                    self.view.extras.bindings = Some(bindings.clone());
                    let mut known = self.view.extras.known_bindings.borrow_mut();
                    known.insert(channel_id.clone(), bindings.clone());
                    drop(known);
                    update.details = Some(self.current_details());
                }
            }
            ChangeSet::AppAnswered { call_id, answer } => {
                if !self.view.extras.calls.borrow_mut().remove(call_id) {
                    return true;
                }
                match answer {
                    AppAnswer::Failed(text) => update.refused = Some(text.clone().into()),
                    AppAnswer::Navigate { url, external } => {
                        update.navigate = Some((url.clone().into(), *external));
                    }
                    // A form carries the call on; its answer comes later.
                    AppAnswer::Form => {
                        self.view.extras.calls.borrow_mut().insert(call_id.clone());
                    }
                    AppAnswer::Done => {}
                }
            }
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use matty_api::models::AppCall;
    use serde_json::json;

    fn bookmark(id: &str, order: i64) -> ChannelBookmark {
        serde_json::from_value(json!({
            "id": id, "channel_id": "c", "display_name": id, "sort_order": order,
            "type": "link", "link_url": "https://example.com"
        }))
        .unwrap()
    }

    #[test]
    fn bookmarks_reach_the_open_channels_details() {
        let mut live = Live::with_channel_for_tests();
        let _ = live.open(live.row("c").unwrap());
        let update = live.apply(&ChangeSet::Bookmarks {
            channel_id: "c".into(),
            bookmarks: Arc::from([bookmark("a", 0)]),
        });
        let bar = update.details.unwrap().bookmarks.unwrap();
        assert_eq!(bar.bookmarks[0].id.as_ref(), "a");
        assert!(bar.can_edit);
        // Another channel's bookmarks are not this one's.
        let update = live.apply(&ChangeSet::Bookmarks {
            channel_id: "other".into(),
            bookmarks: Arc::from([]),
        });
        assert!(update.details.is_none());
    }

    fn wave() -> ChangeSet {
        ChangeSet::AppBindings {
            channel_id: "c".into(),
            bindings: Arc::from(vec![AppBinding {
                location: "/post_menu".into(),
                bindings: vec![AppBinding {
                    app_id: "hello".into(),
                    label: "Wave".into(),
                    submit: Some(AppCall::default()),
                    ..AppBinding::default()
                }],
                ..AppBinding::default()
            }]),
        }
    }

    /// Runs the App action [`wave`] adds, and says under which call ids
    /// `live` ran any so far.
    fn run_wave(live: &Live) -> Vec<String> {
        live.run_app(&AppAsk {
            channel_id: "c".into(),
            location: "/post_menu/Wave".into(),
            post_id: Some("p".into()),
            root_id: None,
        });
        let sent = live.sent.borrow();
        sent.iter()
            .filter_map(|command| match command {
                Command::App(AppCommand::Run { call_id, .. }) => Some(call_id.clone()),
                _ => None,
            })
            .collect()
    }

    /// A thread's pop-out has no channel open, but its posts' menus offer
    /// the channel's App actions.
    #[test]
    fn a_thread_pop_out_runs_its_channels_apps() {
        let mut live = Live::with_channel_for_tests();
        let _ = live.open(live.row("c").unwrap());
        let (fork, _) = live.fork();
        live.apply(&wave());
        assert_eq!(run_wave(&fork).len(), 1);
    }

    /// An App's reply is kept under its call's id, so no two windows use
    /// the same one.
    #[test]
    fn every_windows_app_calls_have_their_own_ids() {
        let mut live = Live::with_channel_for_tests();
        let (mut fork, _) = live.fork();
        for view in [&mut live, &mut fork] {
            let _ = view.open(view.row("c").unwrap());
            view.apply(&wave());
        }
        assert_ne!(run_wave(&live), run_wave(&fork));
    }

    #[test]
    fn only_the_view_that_asked_hears_how_a_call_went() {
        let mut live = Live::with_channel_for_tests();
        let _ = live.open(live.row("c").unwrap());
        let bindings: Arc<[AppBinding]> = Arc::from(vec![AppBinding {
            location: "/channel_header".into(),
            bindings: vec![AppBinding {
                app_id: "hello".into(),
                label: "Wave".into(),
                submit: Some(AppCall::default()),
                ..AppBinding::default()
            }],
            ..AppBinding::default()
        }]);
        let update = live.apply(&ChangeSet::AppBindings {
            channel_id: "c".into(),
            bindings,
        });
        let apps = update.details.unwrap().apps;
        assert_eq!(apps.channel_header[0].label.as_ref(), "Wave");
        live.run_app(&AppAsk {
            channel_id: "c".into(),
            location: "/channel_header/Wave".into(),
            post_id: None,
            root_id: None,
        });
        let call_id = live
            .view
            .extras
            .calls
            .borrow()
            .iter()
            .next()
            .unwrap()
            .clone();
        let (mut fork, _) = live.fork();
        let failed = ChangeSet::AppAnswered {
            call_id,
            answer: AppAnswer::Failed("Nope".into()),
        };
        assert_eq!(fork.apply(&failed).refused, None);
        assert_eq!(live.apply(&failed).refused.as_deref(), Some("Nope"));
        // Once only.
        assert_eq!(live.apply(&failed).refused, None);
    }
}
