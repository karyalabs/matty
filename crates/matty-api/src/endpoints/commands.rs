//! Slash commands (#210): listing a team's commands, the server's
//! suggestions while the user types one, and running one.

use super::paged;
use serde_json::json;

use crate::{
    Client, Result,
    client::encode,
    models::{
        Bot, CommandResponse, CommandSuggestion, CustomCommand, ExecuteCommand, IncomingWebhook,
        OAuthApp, OutgoingOAuthConnection, OutgoingWebhook, SlashCommand,
    },
};

endpoints! {
    /// `GET commands?team_id=&custom_only=true`: the team's custom
    /// commands with their URLs and tokens, for whoever may manage them.
    custom_commands(team_id: &str) -> Vec<CustomCommand>
        = query_list(
            "commands",
            &[
                ("team_id", team_id.to_owned()),
                ("custom_only", "true".to_owned()),
            ]
        );

    /// `POST commands`: a custom slash command in its team.
    create_command(command: &CustomCommand) -> CustomCommand = post("commands", command);

    /// `GET hooks/outgoing?team_id=`: the team's outgoing webhooks the
    /// user may manage.
    outgoing_webhooks(team_id: &str) -> Vec<OutgoingWebhook>
        = page_of("hooks/outgoing", &[("team_id", team_id)], 0, 200);

    /// `POST hooks/outgoing`.
    create_outgoing_webhook(hook: &OutgoingWebhook) -> OutgoingWebhook
        = post("hooks/outgoing", hook);

    /// `DELETE hooks/outgoing/{hook_id}`.
    delete_outgoing_webhook(hook_id: &str) -> () = delete_ok("hooks/outgoing/{hook_id}");

    /// `GET oauth/apps`: the OAuth 2.0 applications the user may manage.
    oauth_apps() -> Vec<OAuthApp> = query_list("oauth/apps", &paged(0, 200));

    /// `POST oauth/apps`; the answer carries the new secret.
    create_oauth_app(app: &OAuthApp) -> OAuthApp = post("oauth/apps", app);

    /// `DELETE oauth/apps/{id}`.
    delete_oauth_app(app_id: &str) -> () = delete_ok("oauth/apps/{app_id}");

    /// `POST oauth/apps/{id}/regen_secret`: a new secret; the old one stops
    /// working.
    regenerate_oauth_secret(app_id: &str) -> OAuthApp
        = post("oauth/apps/{app_id}/regen_secret", &json!({}));

    /// `GET oauth/outgoing_connections?team_id=`: the team's outgoing
    /// OAuth connections.
    outgoing_oauth_connections(team_id: &str) -> Vec<OutgoingOAuthConnection>
        = page_of("oauth/outgoing_connections", &[("team_id", team_id)], 0, 200);

    /// `POST oauth/outgoing_connections?team_id=`.
    create_outgoing_oauth_connection(
        team_id: &str,
        connection: &OutgoingOAuthConnection
    ) -> OutgoingOAuthConnection
        = post_body_query(
            "oauth/outgoing_connections",
            &[("team_id", team_id.to_owned())],
            connection
        );

    /// `DELETE oauth/outgoing_connections/{id}`.
    delete_outgoing_oauth_connection(connection_id: &str) -> ()
        = delete_ok("oauth/outgoing_connections/{connection_id}");

    /// `GET bots?include_deleted=true`: the bot accounts the user may see,
    /// disabled ones too.
    bots() -> Vec<Bot>
        = page_of("bots", &[("include_deleted", "true")], 0, 200);

    /// `POST bots`.
    create_bot(username: &str, display_name: &str, description: &str) -> Bot
        = post(
            "bots",
            &json!({
                "username": username,
                "display_name": display_name,
                "description": description,
            })
        );

    /// `DELETE commands/{command_id}`.
    delete_command(command_id: &str) -> () = delete_ok("commands/{command_id}");

    /// `GET hooks/incoming?team_id=`: the team's incoming webhooks the
    /// user may manage.
    incoming_webhooks(team_id: &str) -> Vec<IncomingWebhook>
        = page_of("hooks/incoming", &[("team_id", team_id)], 0, 200);

    /// `POST hooks/incoming`: a webhook that posts to `channel_id`.
    create_incoming_webhook(
        channel_id: &str,
        display_name: &str,
        description: &str
    ) -> IncomingWebhook
        = post(
            "hooks/incoming",
            &json!({
                "channel_id": channel_id,
                "display_name": display_name,
                "description": description,
            })
        );

    /// `DELETE hooks/incoming/{hook_id}`.
    delete_incoming_webhook(hook_id: &str) -> () = delete_ok("hooks/incoming/{hook_id}");

    /// `GET teams/{team_id}/commands/autocomplete`: the commands the user
    /// may run in the team that autocomplete offers, the server's own and
    /// plugins' among them.
    autocomplete_commands(team_id: &str) -> Vec<SlashCommand>
        = get_list("teams/{team_id}/commands/autocomplete");

    /// `GET commands?team_id=&custom_only=`: the team's commands; with
    /// `custom_only` off the server's own come too. Integrations' commands
    /// need the permission to manage them.
    list_commands(team_id: &str, custom_only: bool) -> Vec<SlashCommand>
        = query_list(
            "commands",
            &[
                ("team_id", team_id.to_owned()),
                ("custom_only", custom_only.to_string()),
            ]
        );

    /// `POST commands/execute`: runs a slash command. An unknown command
    /// or one the integration refused is an [`ApiError::Server`](crate::ApiError::Server) with the
    /// server's words.
    execute_command(command: &ExecuteCommand) -> CommandResponse
        = post("commands/execute", command);
}

impl Client {
    /// `PUT commands/{id}`: the command as changed; its id says which.
    pub async fn update_command(&self, command: &CustomCommand) -> Result<CustomCommand> {
        self.put(&format!("commands/{}", command.id), command).await
    }

    /// `PUT hooks/incoming/{id}`: the webhook as changed.
    pub async fn update_incoming_webhook(&self, hook: &IncomingWebhook) -> Result<IncomingWebhook> {
        self.put(&format!("hooks/incoming/{}", hook.id), hook).await
    }

    /// `PUT hooks/outgoing/{id}`: the webhook as changed.
    pub async fn update_outgoing_webhook(&self, hook: &OutgoingWebhook) -> Result<OutgoingWebhook> {
        self.put(&format!("hooks/outgoing/{}", hook.id), hook).await
    }

    /// `PUT oauth/apps/{id}`.
    pub async fn update_oauth_app(&self, app: &OAuthApp) -> Result<OAuthApp> {
        self.put(&format!("oauth/apps/{}", app.id), app).await
    }

    /// `PUT oauth/outgoing_connections/{id}?team_id=`.
    pub async fn update_outgoing_oauth_connection(
        &self,
        team_id: &str,
        connection: &OutgoingOAuthConnection,
    ) -> Result<OutgoingOAuthConnection> {
        self.put_body_query(
            &format!("oauth/outgoing_connections/{}", connection.id),
            &[("team_id", team_id.to_owned())],
            connection,
        )
        .await
    }

    /// `POST oauth/outgoing_connections/validate?team_id=`: whether the
    /// token service hands out a token for these credentials. For a saved
    /// connection with blank secrets, the server uses the saved ones.
    pub async fn validate_outgoing_oauth_connection(
        &self,
        team_id: &str,
        connection: &OutgoingOAuthConnection,
    ) -> Result<()> {
        // The answer has no body to read.
        self.send(
            reqwest::Method::POST,
            "oauth/outgoing_connections/validate",
            &[("team_id", team_id.to_owned())],
            Some(encode(connection)?),
        )
        .await?;
        Ok(())
    }

    /// `PUT bots/{user_id}`: a new `@name`, name or description.
    pub async fn patch_bot(&self, bot: &Bot) -> Result<Bot> {
        self.put(
            &format!("bots/{}", bot.user_id),
            &json!({
                "username": bot.username,
                "display_name": bot.display_name,
                "description": bot.description,
            }),
        )
        .await
    }

    /// `POST bots/{user_id}/enable` or `/disable`.
    pub async fn set_bot_active(&self, user_id: &str, active: bool) -> Result<Bot> {
        let verb = if active { "enable" } else { "disable" };
        self.post(&format!("bots/{user_id}/{verb}"), &json!({}))
            .await
    }

    /// `GET teams/{team_id}/commands/autocomplete_suggestions`: what may
    /// come next in `user_input` (the line so far, from its `/`): command
    /// names, subcommands, or a plugin's dynamic argument values.
    pub async fn command_suggestions(
        &self,
        team_id: &str,
        user_input: &str,
        channel_id: &str,
        root_id: &str,
    ) -> Result<Vec<CommandSuggestion>> {
        let mut query = vec![
            ("user_input", user_input.to_owned()),
            ("channel_id", channel_id.to_owned()),
        ];
        if !root_id.is_empty() {
            query.push(("root_id", root_id.to_owned()));
        }
        let suggestions: Option<Vec<CommandSuggestion>> = self
            .get_query(
                &format!("teams/{team_id}/commands/autocomplete_suggestions"),
                &query,
            )
            .await?;
        Ok(suggestions.unwrap_or_default())
    }
}
