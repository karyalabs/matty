//! `system/ping`, `config/client` and `license/client`.

use crate::{
    ApiError, Client, Result,
    capabilities::{OldFormat, Ping, ServerCapabilities},
};

/// Where [`Client::probe`] stopped.
#[derive(Debug)]
pub enum ProbeError {
    /// `system/ping` failed. A server error or a body that is not the
    /// ping's JSON means something other than Mattermost answered.
    Ping(ApiError),
    /// `system/ping` answered with a status other than `OK`.
    Unhealthy(String),
    /// Ping was fine but the client config or license did not come back.
    Config(ApiError),
    /// Nothing answers over https, but a Mattermost server does at this
    /// `http://` address. What is sent there can be read on the way, so the
    /// person has to choose it.
    Plain(String),
}

/// A server [`Client::find_server`] found.
pub struct Found {
    /// Its address, which may not be the one asked for.
    pub url: String,
    /// A client for it.
    pub client: Client,
    /// What it offers.
    pub capabilities: ServerCapabilities,
}

/// The most folders above a pasted page's address that are asked.
const MAX_ABOVE: usize = 5;

/// The addresses above `url`: `https://chat.example.com/mm` and then
/// `https://chat.example.com` for `https://chat.example.com/mm/login`.
fn above(url: &str) -> impl Iterator<Item = &str> {
    let host = url.find("://").map_or(0, |at| at + 3);
    std::iter::successors(Some(url.trim_end_matches('/')), move |url| {
        let slash = url.rfind('/').filter(|at| *at >= host)?;
        Some(&url[..slash])
    })
    .skip(1)
    .take(MAX_ABOVE)
}

/// Whether `url` is this computer itself, where no network can listen in.
fn is_this_computer(url: &str) -> bool {
    match url::Url::parse(url).ok().as_ref().and_then(url::Url::host) {
        Some(url::Host::Domain(name)) => name == "localhost" || name.ends_with(".localhost"),
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    }
}

fn old() -> [(&'static str, String); 1] {
    [("format", "old".to_string())]
}

endpoints! {
    /// `POST roles/names`: the roles named, with their permissions, for
    /// gating actions the way the server will (#208).
    roles(names: &[String]) -> Vec<crate::models::Role> = post("roles/names", names);

    /// `GET system/ping`: whether a Mattermost server answers at this URL.
    ping() -> Ping = get("system/ping");

    /// `GET config/client?format=old`.
    client_config() -> OldFormat = get_query("config/client", &old());

    /// `GET license/client?format=old`.
    client_license() -> OldFormat = get_query("license/client", &old());
}

impl Client {
    /// Checks that a Mattermost server answers here, then reads what it
    /// offers: `system/ping` first, so an address that is not Mattermost
    /// is told apart from a Mattermost server whose config failed.
    pub async fn probe(&self) -> Result<ServerCapabilities, ProbeError> {
        let ping = self.ping().await.map_err(ProbeError::Ping)?;
        if !ping.is_ok() {
            return Err(ProbeError::Unhealthy(ping.status));
        }
        self.capabilities().await.map_err(ProbeError::Config)
    }

    /// Looks for a Mattermost server from the address someone gave.
    ///
    /// A page of the web app, such as `/login` in the address bar of someone
    /// signed out, leads to the server above it. Where https gets no answer,
    /// a server on plain http is used on this computer, and otherwise
    /// reported as [`ProbeError::Plain`]. One whose certificate is wrong is
    /// never asked over http.
    pub async fn find_server(url: &str, secret: Option<&str>) -> Result<Found, ProbeError> {
        let error = match Self::find_at(url, secret).await {
            Ok(found) => return Ok(found),
            Err(error) => error,
        };
        // A browser blocks http on a page that came over https, but for this
        // computer's own servers.
        let may_be_plain = !cfg!(target_family = "wasm") || is_this_computer(url);
        if may_be_plain
            && let ProbeError::Ping(ApiError::NoTls | ApiError::Network(_)) = &error
            && let Some(rest) = url.strip_prefix("https://")
            // The secret is not sent before the person has chosen http.
            && let Ok(found) = Self::find_at(&format!("http://{rest}"), None).await
        {
            return if is_this_computer(&found.url) {
                Ok(found)
            } else {
                Err(ProbeError::Plain(found.url))
            };
        }
        Err(error)
    }

    /// The server at `url`, or else above it if a web page answers there.
    async fn find_at(url: &str, secret: Option<&str>) -> Result<Found, ProbeError> {
        let error = match Self::find_exactly(url, secret).await {
            Ok(found) => return Ok(found),
            Err(error) => error,
        };
        if let ProbeError::Ping(ApiError::Decode(_) | ApiError::Server { status: ..500, .. }) =
            &error
        {
            for above in above(url) {
                if let Ok(found) = Self::find_exactly(above, secret).await {
                    return Ok(found);
                }
            }
        }
        Err(error)
    }

    async fn find_exactly(url: &str, secret: Option<&str>) -> Result<Found, ProbeError> {
        let client = Client::new(url).map_err(ProbeError::Ping)?;
        #[cfg(not(target_family = "wasm"))]
        let client = client.with_preauth_secret(secret.unwrap_or_default());
        // A browser can't send it.
        #[cfg(target_family = "wasm")]
        let _ = secret;
        let capabilities = client.probe().await?;
        Ok(Found {
            url: url.to_owned(),
            client,
            capabilities,
        })
    }

    /// Reads the client config and license and derives the feature gates.
    pub async fn capabilities(&self) -> Result<ServerCapabilities> {
        let (config, license) = tokio::try_join!(self.client_config(), self.client_license())?;
        ServerCapabilities::from_old_format(&config, &license).map_err(ApiError::Decode)
    }
}
