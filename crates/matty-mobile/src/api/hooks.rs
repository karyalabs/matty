//! Managing a team's integrations: webhooks, slash commands, bot accounts and
//! what signs in with OAuth. Everything asked here is answered with
//! `CoreEvent::Integrations`, or `CoreEvent::Failed`. What goes to a server
//! names the `account` it is for, and is not sent when another one is open. A
//! change has a `number`, which its answer or `IntegrationNotChanged` names.

use flutter_rust_bridge::frb;

use super::integrations::{Filled, FormField, FormProblem};
use crate::session::{self, session, session_of};

/// A kind of integration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IntegrationKind {
    /// Posts from another app into a channel.
    Incoming,
    /// Posts that go to another app.
    Outgoing,
    /// Slash commands that another app answers.
    Commands,
    /// Accounts that integrations sign in as.
    Bots,
    /// OAuth 2.0 apps, which sign people in with their Mattermost account.
    Apps,
    /// Where webhooks and commands get a token for the services they call.
    Connections,
}

/// The integrations of one kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IntegrationList {
    /// The kind.
    pub kind: IntegrationKind,
    /// The integrations.
    pub rows: Vec<IntegrationRow>,
}

/// An integration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IntegrationRow {
    /// Its id. A bot's is its user id.
    pub id: String,
    /// What it is called.
    pub title: String,
    /// What it does.
    pub detail: String,
    /// A bot that is turned off.
    pub off: bool,
}

/// What a change made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IntegrationMade {
    /// The id of what is new, or empty for a new secret or token.
    pub id: String,
    /// What the other app needs: a webhook's address, a token or a secret.
    /// Empty for a bot, which gets its token next.
    pub secret: String,
}

/// Asks for a team's integrations.
pub fn load_integrations(team_id: String) {
    session::send(matty_sync::Request::Integrations { team_id });
}

/// What to fill in for an integration, which is new without an `id`. After a
/// change in a field that `refreshes`, `filled` holds what there is so far.
#[frb(sync)]
pub fn integration_fields(
    team_id: String,
    kind: IntegrationKind,
    id: Option<String>,
    filled: Vec<Filled>,
) -> Vec<FormField> {
    session().integration_fields(&team_id, kind, id.as_deref(), &filled)
}

/// Makes an integration or changes the one with `id`, unless something is
/// wrong that the phone can tell. With `check` it only asks whether a
/// connection gets a token.
#[frb(sync)]
pub fn save_integration(
    account: String,
    team_id: String,
    kind: IntegrationKind,
    id: Option<String>,
    filled: Vec<Filled>,
    check: bool,
    number: u32,
) -> Vec<FormProblem> {
    session_of(&account).map_or_else(Vec::new, |session| {
        session.save_integration(&team_id, kind, id.as_deref(), &filled, check, number)
    })
}

/// Deletes an integration. A bot is turned off instead.
#[frb(sync)]
pub fn delete_integration(account: String, team_id: String, kind: IntegrationKind, id: String) {
    if let Some(session) = session_of(&account) {
        session.delete_integration(team_id, kind, id);
    }
}

/// Turns a bot on again.
#[frb(sync)]
pub fn enable_bot(account: String, team_id: String, user_id: String) {
    if let Some(session) = session_of(&account) {
        session.enable_bot(team_id, user_id);
    }
}

/// Makes a token that a bot signs in with, or a new secret for an OAuth app,
/// whose old one stops working at once.
#[frb(sync)]
pub fn new_integration_secret(
    account: String,
    team_id: String,
    kind: IntegrationKind,
    id: String,
    number: u32,
) {
    if let Some(session) = session_of(&account) {
        session.new_integration_secret(team_id, kind, id, number);
    }
}
