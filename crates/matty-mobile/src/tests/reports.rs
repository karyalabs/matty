//! What the app shows after the engine reports something the demo workspace,
//! without a server, never has.

use std::sync::Arc;
use std::time::Duration;

use matty_api::models::{Channel, ChannelStats, Draft, Post};
use matty_store::sidebar::{SidebarChannel, SidebarSection, TeamWithUnreads, Unreads};
use matty_sync::{ChangeSet, Connection, Listing};

use super::{App, plain};
use crate::api::actions;
use crate::api::rows::{ActivityKind, ActivityRow, ChannelRow, CoreEvent, PostRow};
use crate::session::session;

/// The demo once it has nothing more to say, and one of its channels.
fn settled() -> (App, String) {
    let app = App::open();
    let channel = app.channels().remove(0).id;
    quiet(&app);
    (app, channel)
}

/// What the app was told until nothing more came.
fn quiet(app: &App) -> Vec<CoreEvent> {
    std::iter::from_fn(|| app.events.recv_timeout(Duration::from_millis(300)).ok()).collect()
}

#[test]
fn mentions_from_while_the_phone_was_away_are_looked_for() {
    let (app, _) = settled();
    session().apply(ChangeSet::Connection(Connection::Resynced));
    let asked = quiet(&app);
    assert!(
        asked
            .iter()
            .any(|event| matches!(event, CoreEvent::Activity { .. }))
    );
}
