//! Notifications on a phone, passed on by Matty's own server plugin.
//! `docs/notifications.md` says how they get there.

use reqwest::Method;
use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};

use crate::{Client, Result};

/// The plugin's API, under `plugins/`.
const PLUGIN: &str = "dev.karyalabs.matty/api/v1";

/// A phone that takes the user's notifications while their session lasts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PushDevice {
    /// Where Apple finds the app on that phone.
    pub token: String,
    /// Whether `token` is for Apple's test service, as in development builds.
    pub sandbox: bool,
    /// Comes back with each notification: the app's own name for the account.
    pub account: String,
}

/// What the plugin says of itself.
#[derive(Deserialize)]
struct Status {
    /// Whether it can reach Apple.
    ready: bool,
}

impl Client {
    /// `GET plugins/dev.karyalabs.matty/api/v1/status`: whether this server
    /// passes notifications on to phones. One without the plugin answers 404
    /// ([`ApiError::is_not_found`](crate::ApiError::is_not_found)).
    pub async fn push_ready(&self) -> Result<bool> {
        let url = self.plugin_url(&format!("{PLUGIN}/status"))?;
        let status: Status = self
            .json_at(Method::GET, url, &[], None::<&()>, &[])
            .await?;
        Ok(status.ready)
    }

    /// `PUT plugins/dev.karyalabs.matty/api/v1/device`: sends the session's
    /// notifications to `device`, in place of the one it had.
    pub async fn set_push_device(&self, device: &PushDevice) -> Result<()> {
        let url = self.plugin_url(&format!("{PLUGIN}/device"))?;
        self.json_at::<_, IgnoredAny>(Method::PUT, url, &[], Some(device), &[])
            .await
            .map(drop)
    }
}
