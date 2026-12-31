//! The calls going on in a server's channels, as the Calls plugin tells
//! them. Joining one is `matty-calls`' work; this only watches.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
    time::Duration,
};

use matty_api::{
    ApiError, Client,
    models::{CallEvent, CallSession, CallState, CallsChannel, CallsConfig},
};
use tokio::sync::mpsc;

use crate::load::Loaded;

/// What the app asks of the engine about calls. Ignoring one is a
/// [`Request`](crate::Request).
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum CallsCommand {
    /// Watch the server's calls from now on, publishing
    /// [`ChangeSet::Calls`](crate::ChangeSet::Calls). An app that cannot
    /// join calls never asks, and then nothing is fetched.
    Follow,
    /// Hand over the session's client, to join a call with. Nothing is sent
    /// while signed out.
    Client(async_channel::Sender<Client>),
}

/// A channel's call and setting.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChannelCall {
    /// Whether calls are allowed, when someone chose for this channel.
    pub enabled: Option<bool>,
    /// The call going on, with at least one person in it.
    pub call: Option<Arc<CallState>>,
    /// The call began while the app watched, rather than before.
    pub began_here: bool,
    /// It is a direct or group message, whose calls ring.
    pub direct: bool,
}

/// A server's calls.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ServerCalls {
    /// The signed-in user.
    pub me: String,
    /// The plugin's settings; `None` when the server has no Calls, or one
    /// the app cannot join.
    pub config: Option<CallsConfig>,
    /// Channels with a call or a setting of their own.
    pub channels: BTreeMap<String, ChannelCall>,
}

impl ServerCalls {
    /// The call going on in a channel.
    pub fn call(&self, channel_id: &str) -> Option<&Arc<CallState>> {
        self.config.as_ref()?;
        self.channels.get(channel_id)?.call.as_ref()
    }

    /// Whether the user can start a call in a channel of this `kind`
    /// (`D` for a direct message). The server has the
    /// last word.
    pub fn can_start(&self, channel_id: &str, kind: &str, admin: bool) -> bool {
        let Some(config) = &self.config else {
            return false;
        };
        // Without a license, calls are between two people.
        if !config.group_calls_allowed && kind != "D" {
            return false;
        }
        let chosen = self.channels.get(channel_id).and_then(|c| c.enabled);
        // With calls off by default the plugin is being tried out, which is
        // for admins.
        chosen.unwrap_or(config.default_enabled || admin)
    }

    /// The channels whose call should ring for the user: someone else's, in
    /// a direct or group message, that the user is not in and did not
    /// ignore. How long it rings is the app's to say.
    pub fn ringing(&self) -> impl Iterator<Item = (&str, &ChannelCall, &Arc<CallState>)> {
        let on = self
            .config
            .as_ref()
            .is_some_and(|config| config.enable_ringing);
        self.channels
            .iter()
            .filter(move |_| on)
            .filter_map(|(channel_id, channel)| {
                let call = channel.call.as_ref()?;
                let answered = call.sessions.iter().any(|s| s.user_id == self.me);
                let ignored = call.dismissed_notification.get(&self.me) == Some(&true);
                (channel.direct && call.owner_id != self.me && !answered && !ignored).then_some((
                    channel_id.as_str(),
                    channel,
                    call,
                ))
            })
    }
}

/// When to ask for the calls, and to ask again when that failed: nothing
/// else would until the next reconnect.
const FETCH_AFTER: [Duration; 4] = [
    Duration::ZERO,
    Duration::from_secs(2),
    Duration::from_secs(8),
    Duration::from_secs(20),
];

/// What the server answered.
#[derive(Debug)]
pub(crate) struct Fetched {
    config: Option<CallsConfig>,
    channels: Vec<CallsChannel>,
}

/// The engine's side.
#[derive(Debug, Default)]
pub(crate) struct Watch {
    following: bool,
    now: ServerCalls,
    /// Something to publish.
    changed: bool,
    fetching: bool,
    /// Something happened while the server was answering, which its answer
    /// may not have.
    stale: bool,
    /// Goes up as the account changes: an answer for another is nobody's.
    account: u64,
    /// Channels with a call whose kind the store did not know yet.
    unsorted: BTreeSet<String>,
}

impl Watch {
    pub(crate) fn follow(&mut self) {
        self.following = true;
    }

    /// The account changed or signed out: its calls are gone.
    pub(crate) fn clear(&mut self) {
        self.changed |= self.now != ServerCalls::default();
        self.now = ServerCalls::default();
        self.fetching = false;
        self.stale = false;
        self.unsorted.clear();
        self.account += 1;
    }

    /// Asks the server for everything, once the account has loaded and
    /// after each time events may have been missed.
    pub(crate) fn fetch(&mut self, client: &Client, loaded: &mpsc::UnboundedSender<Loaded>) {
        if !self.following {
            return;
        }
        if self.fetching {
            self.stale = true;
            return;
        }
        self.fetching = true;
        self.stale = false;
        let (client, loaded, account) = (client.clone(), loaded.clone(), self.account);
        matty_api::rt::spawn(async move {
            let mut fetched = None;
            for wait in FETCH_AFTER {
                matty_api::rt::sleep(wait).await;
                match fetch(&client).await {
                    Ok(answer) => {
                        fetched = Some(answer);
                        break;
                    }
                    Err(error) => tracing::warn!(%error, "could not ask for the calls"),
                }
            }
            let _ = loaded.send(Loaded::Calls { account, fetched });
        });
    }

    /// Takes [`Watch::fetch`]'s answer; `true` to fetch again. A failure
    /// leaves what was known.
    pub(crate) fn fetched(
        &mut self,
        account: u64,
        fetched: Option<Fetched>,
        me: &str,
        is_direct: impl Fn(&str) -> bool,
    ) -> bool {
        if account != self.account {
            return false;
        }
        self.fetching = false;
        let again = std::mem::take(&mut self.stale);
        let Some(fetched) = fetched else {
            return again;
        };
        let channels = fetched
            .channels
            .into_iter()
            .map(|channel| {
                let known = self.now.channels.get(&channel.channel_id);
                let call = channel.call.filter(|call| !call.sessions.is_empty());
                let began_here = known.is_some_and(|known| {
                    known.began_here
                        && known.call.as_ref().map(|c| &c.id) == call.as_ref().map(|c| &c.id)
                });
                let entry = ChannelCall {
                    enabled: channel.enabled,
                    call: call.map(Arc::new),
                    began_here,
                    direct: is_direct(&channel.channel_id),
                };
                (channel.channel_id, entry)
            })
            .collect();
        let now = ServerCalls {
            me: me.to_owned(),
            config: fetched.config,
            channels,
        };
        self.changed |= now != self.now;
        self.now = now;
        self.unsorted = (self.now.channels.iter())
            .filter(|(_, channel)| channel.call.is_some() && !channel.direct)
            .map(|(id, _)| id.clone())
            .collect();
        again && self.now.config.is_some()
    }

    /// Applies an event; `true` when only asking the server again tells
    /// what it means.
    pub(crate) fn apply(&mut self, event: CallEvent, is_direct: impl Fn(&str) -> bool) -> bool {
        if !self.following {
            return false;
        }
        // Who talks, who is muted and the like change nothing here, and come
        // many times a second: counting them would ask the server again
        // for as long as anyone speaks.
        let tells = matches!(
            event,
            CallEvent::Started { .. }
                | CallEvent::State { .. }
                | CallEvent::Ended { .. }
                | CallEvent::Joined { .. }
                | CallEvent::Left { .. }
                | CallEvent::Host { .. }
                | CallEvent::Dismissed { .. }
                | CallEvent::Enabled { .. }
        );
        if self.fetching && tells {
            self.stale = true;
        }
        if self.now.config.is_none() {
            // Not loaded, or a plugin turned on since: its first call says.
            return matches!(event, CallEvent::Started { .. }) && !self.fetching;
        }
        let channels = &mut self.now.channels;
        match event {
            CallEvent::Started { channel_id, call } => {
                let direct = is_direct(&channel_id);
                if !direct {
                    self.unsorted.insert(channel_id.clone());
                }
                let entry = channels.entry(channel_id).or_default();
                entry.direct = direct;
                entry.began_here = true;
                entry.call = Some(Arc::new(*call));
                self.changed = true;
            }
            // A call with nobody in it is over, as it is in the server's
            // answer: the plugin never says so in another way.
            CallEvent::State { channel_id, call } if call.sessions.is_empty() => {
                self.end(&channel_id);
            }
            CallEvent::State { channel_id, call } => {
                let entry = channels.entry(channel_id.clone()).or_default();
                entry.call = Some(Arc::new(*call));
                if !entry.direct {
                    self.unsorted.insert(channel_id);
                }
                self.changed = true;
            }
            CallEvent::Ended { channel_id } => self.end(&channel_id),
            CallEvent::Joined {
                channel_id,
                session_id,
                user_id,
            } => {
                let Some(call) = self.call_in(&channel_id) else {
                    // A call that began unseen.
                    return true;
                };
                if !call.sessions.iter().any(|s| s.session_id == session_id) {
                    call.sessions.push(CallSession {
                        session_id,
                        user_id,
                        ..CallSession::default()
                    });
                    self.changed = true;
                }
            }
            CallEvent::Left {
                channel_id,
                session_id,
                ..
            } => {
                if let Some(call) = self.call_in(&channel_id) {
                    call.sessions.retain(|s| s.session_id != session_id);
                    // The plugin says nothing more when the last one leaves.
                    let over = call.sessions.is_empty();
                    self.changed = true;
                    if over {
                        self.end(&channel_id);
                    }
                }
            }
            CallEvent::Host {
                channel_id,
                host_id,
            } => {
                if let Some(call) = self.call_in(&channel_id) {
                    call.host_id = host_id;
                    self.changed = true;
                }
            }
            CallEvent::Dismissed { user_id, call_id } => {
                let calls = channels.values_mut().filter_map(|c| c.call.as_mut());
                if let Some(call) = calls.into_iter().find(|call| call.id == call_id) {
                    let ignored = &mut Arc::make_mut(call).dismissed_notification;
                    ignored.insert(user_id, true);
                    self.changed = true;
                }
            }
            CallEvent::Enabled {
                channel_id,
                enabled,
            } => {
                channels.entry(channel_id).or_default().enabled = Some(enabled);
                self.changed = true;
            }
            // Who talks and who is muted matters inside a call, which hears
            // it on its own connection.
            _ => {}
        }
        false
    }

    fn end(&mut self, channel_id: &str) {
        if let Some(channel) = self.now.channels.get_mut(channel_id) {
            channel.call = None;
            channel.began_here = false;
            self.changed = true;
        }
    }

    fn call_in(&mut self, channel_id: &str) -> Option<&mut CallState> {
        let call = self.now.channels.get_mut(channel_id)?.call.as_mut()?;
        Some(Arc::make_mut(call))
    }

    /// Looks again which channels are direct messages: someone's first call
    /// can come before their conversation does, and should ring.
    ///
    /// `is_direct` is `None` for a channel the store does not have yet.
    /// Each channel is asked about until it is known and never after, since
    /// this runs every time the engine publishes.
    pub(crate) fn sort_out(&mut self, is_direct: impl Fn(&str) -> Option<bool>) {
        let (channels, changed) = (&mut self.now.channels, &mut self.changed);
        self.unsorted.retain(|id| {
            let Some(channel) = channels.get_mut(id) else {
                return false;
            };
            if channel.call.is_none() || channel.direct {
                return false;
            }
            match is_direct(id) {
                Some(true) => {
                    channel.direct = true;
                    *changed = true;
                    false
                }
                Some(false) => false,
                None => true,
            }
        });
    }

    /// The calls, when they changed since the last time.
    pub(crate) fn take_change(&mut self) -> Option<Arc<ServerCalls>> {
        std::mem::take(&mut self.changed).then(|| Arc::new(self.now.clone()))
    }

    /// The calls, for a new subscriber.
    pub(crate) fn show_again(&mut self) {
        self.changed |= self.now != ServerCalls::default();
    }
}

async fn fetch(client: &Client) -> Result<Fetched, ApiError> {
    let none = Fetched {
        config: None,
        channels: Vec::new(),
    };
    let version = match client.calls_version().await {
        Ok(version) => version,
        // No Calls: nothing more to ask.
        // 501 is how Mattermost answers for any plugin while plugins are off.
        Err(error) if error.is_not_found() => return Ok(none),
        Err(ApiError::Server { status: 501, .. }) => return Ok(none),
        Err(error) => return Err(error),
    };
    if version.uses_livekit() {
        tracing::info!(version = %version.version, "this Calls version is not supported");
        return Ok(none);
    }
    let (config, channels) = tokio::join!(client.calls_config(), client.calls_channels());
    Ok(Fetched {
        config: Some(config?),
        channels: channels?,
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn call(id: &str, owner: &str, people: &[&str]) -> CallState {
        CallState {
            id: id.into(),
            owner_id: owner.into(),
            host_id: owner.into(),
            sessions: people
                .iter()
                .map(|user| CallSession {
                    session_id: format!("s-{user}"),
                    user_id: (*user).into(),
                    ..CallSession::default()
                })
                .collect(),
            ..CallState::default()
        }
    }

    fn watch() -> Watch {
        let mut watch = Watch::default();
        watch.follow();
        let fetched = Fetched {
            config: Some(CallsConfig {
                enable_ringing: true,
                default_enabled: true,
                ..CallsConfig::default()
            }),
            channels: Vec::new(),
        };
        assert!(!watch.fetched(0, Some(fetched), "me", |_| true));
        watch
    }

    fn started(watch: &mut Watch, channel: &str, owner: &str) {
        watch.apply(
            CallEvent::Started {
                channel_id: channel.into(),
                call: Box::new(call("call1", owner, &[])),
            },
            |id| id != "town",
        );
        joined(watch, channel, owner);
    }

    fn joined(watch: &mut Watch, channel: &str, user: &str) -> bool {
        let event = CallEvent::Joined {
            channel_id: channel.into(),
            session_id: format!("s-{user}"),
            user_id: user.into(),
        };
        watch.apply(event, |_| true)
    }

    fn left(watch: &mut Watch, channel: &str, user: &str) {
        let event = CallEvent::Left {
            channel_id: channel.into(),
            session_id: format!("s-{user}"),
            user_id: user.into(),
        };
        watch.apply(event, |_| true);
    }

    fn rings(watch: &Watch) -> Vec<&str> {
        watch.now.ringing().map(|(channel, ..)| channel).collect()
    }

    #[test]
    fn a_direct_call_rings_until_answered_ignored_or_over() {
        let mut watch = watch();
        started(&mut watch, "dm", "ben");
        assert_eq!(rings(&watch), ["dm"]);
        // Answered on another device.
        joined(&mut watch, "dm", "me");
        assert!(rings(&watch).is_empty());

        started(&mut watch, "dm", "ben");
        let ignored = CallEvent::Dismissed {
            user_id: "me".into(),
            call_id: "call1".into(),
        };
        watch.apply(ignored, |_| true);
        assert!(rings(&watch).is_empty());

        started(&mut watch, "dm", "ben");
        // The plugin does not say a call is over when the last one leaves.
        left(&mut watch, "dm", "ben");
        assert!(rings(&watch).is_empty());
        assert!(watch.now.call("dm").is_none());
    }

    #[test]
    fn channels_and_ones_own_calls_do_not_ring() {
        let mut watch = watch();
        started(&mut watch, "town", "ben");
        started(&mut watch, "dm", "me");
        assert!(rings(&watch).is_empty());
        assert!(watch.now.call("town").is_some());
        started(&mut watch, "dm", "ben");
        watch.now.config.as_mut().unwrap().enable_ringing = false;
        assert!(rings(&watch).is_empty(), "the server has ringing off");
    }

    #[test]
    fn who_can_start_follows_the_server() {
        let mut watch = watch();
        let direct = "D";
        let open = "O";
        assert!(watch.now.can_start("dm", direct, false));
        assert!(!watch.now.can_start("town", open, true), "no license");
        watch.now.config.as_mut().unwrap().group_calls_allowed = true;
        assert!(watch.now.can_start("town", open, false));
        let off = CallEvent::Enabled {
            channel_id: "town".into(),
            enabled: false,
        };
        watch.apply(off, |_| false);
        assert!(!watch.now.can_start("town", open, true));
        watch.now.config.as_mut().unwrap().default_enabled = false;
        assert!(!watch.now.can_start("dm", direct, false));
        assert!(watch.now.can_start("dm", direct, true), "trying it out");
        assert!(!ServerCalls::default().can_start("dm", direct, true));
    }

    #[test]
    fn an_answer_older_than_an_event_is_asked_for_again() {
        let mut watch = watch();
        watch.fetching = true;
        started(&mut watch, "dm", "ben");
        let empty = Fetched {
            config: watch.now.config.clone(),
            channels: Vec::new(),
        };
        assert!(watch.fetched(0, Some(empty), "me", |_| true));
        // Someone joining an unknown call asks too.
        assert!(joined(&mut watch, "dm", "ben"));
    }

    #[test]
    fn an_answer_for_another_account_is_nobodys() {
        let mut watch = watch();
        watch.clear();
        watch.fetching = true;
        assert!(!watch.fetched(0, None, "me", |_| true));
        assert!(watch.fetching, "the new account's is still to come");
        watch.stale = true;
        assert!(watch.fetched(1, None, "me", |_| true), "asked meanwhile");
    }

    #[test]
    fn a_first_call_rings_once_its_conversation_is_known() {
        let mut watch = watch();
        started(&mut watch, "town", "ben");
        assert!(rings(&watch).is_empty());
        watch.sort_out(|_| Some(true));
        assert_eq!(rings(&watch), ["town"]);
    }

    #[test]
    fn a_channels_kind_is_looked_up_until_known_and_never_after() {
        use std::cell::Cell;
        let mut watch = watch();
        started(&mut watch, "town", "ben");
        let asked = Cell::new(0);
        let unknown = |_: &str| {
            asked.set(asked.get() + 1);
            None
        };
        watch.sort_out(unknown);
        watch.sort_out(unknown);
        assert_eq!(asked.get(), 2, "not in the store yet: asked each time");
        let open = |_: &str| {
            asked.set(asked.get() + 1);
            Some(false)
        };
        watch.sort_out(open);
        watch.sort_out(open);
        watch.sort_out(open);
        assert_eq!(asked.get(), 3, "known to be a channel: asked once");
        assert!(rings(&watch).is_empty());
    }

    #[test]
    fn talk_during_a_fetch_does_not_ask_the_server_again() {
        let mut watch = watch();
        started(&mut watch, "dm", "ben");
        watch.fetching = true;
        for event in [
            CallEvent::Voice {
                session_id: "s-ben".into(),
                talking: true,
            },
            CallEvent::Muted {
                session_id: "s-ben".into(),
                muted: true,
            },
        ] {
            assert!(!watch.apply(event, |_| true));
        }
        assert!(!watch.stale);
        let same = Fetched {
            config: watch.now.config.clone(),
            channels: Vec::new(),
        };
        assert!(!watch.fetched(0, Some(same), "me", |_| true));
        // What does change the calls still asks.
        watch.fetching = true;
        left(&mut watch, "dm", "ben");
        assert!(watch.stale);
    }

    #[test]
    fn a_state_with_nobody_in_it_ends_the_call() {
        let mut watch = watch();
        started(&mut watch, "dm", "ben");
        assert_eq!(rings(&watch), ["dm"]);
        let empty = CallEvent::State {
            channel_id: "dm".into(),
            call: Box::new(call("call1", "ben", &[])),
        };
        watch.apply(empty, |_| true);
        assert!(watch.now.call("dm").is_none());
        assert!(rings(&watch).is_empty());
    }

    #[test]
    fn nothing_is_kept_unless_followed() {
        let mut watch = Watch::default();
        started(&mut watch, "dm", "ben");
        assert_eq!(watch.now, ServerCalls::default());
        assert!(watch.take_change().is_none());
    }
}
