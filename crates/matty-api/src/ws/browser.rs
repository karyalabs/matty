//! The browser's `WebSocket`, seen as tungstenite frames so the protocol
//! code in `ws` runs unchanged on the web.
//!
//! The browser answers pings and does the closing handshake itself, so only
//! text and binary frames cross this boundary, plus the close the server
//! sent, which arrives as [`Message::Close`] like on the desktop.

use std::pin::Pin;

use futures_util::{Sink, SinkExt, StreamExt, future, stream};
use gloo_net::websocket::{Message as BrowserMessage, State, WebSocketError, futures::WebSocket};
use tokio_tungstenite::tungstenite::{
    self, Message,
    protocol::{CloseFrame, frame::coding::CloseCode},
};

use super::Socket;
use crate::ApiError;

/// Opens `url` and resolves once the browser says the socket is open.
/// `token` is the session the socket is for, or `None` for the browser's
/// own session, whose cookie the browser sends by itself.
pub(super) async fn open(url: &url::Url, token: Option<&str>) -> Result<impl Socket, ApiError> {
    // One socket at a time opens to this page's own host: while one is
    // opening, its cookie is there for any other socket to be sent with,
    // and that socket would carry the wrong session's events.
    let _turn = if to_this_host(url) {
        Some(OPENING.lock().await)
    } else {
        None
    };
    let _cookie = token.and_then(|token| SessionCookie::set(url, token));
    let mut socket =
        WebSocket::open(url.as_str()).map_err(|error| ApiError::InvalidUrl(error.to_string()))?;
    // `poll_ready` waits until the browser is done opening, and says yes
    // when it could not too. Taken for a connection, a server that is down
    // would be dialed again at once, for ever, and never read as offline.
    future::poll_fn(|cx| Sink::<BrowserMessage>::poll_ready(Pin::new(&mut socket), cx))
        .await
        .map_err(|error| ApiError::Network(error.to_string()))?;
    if !matches!(socket.state(), State::Open) {
        return Err(ApiError::Network("the WebSocket did not open".into()));
    }
    Ok(socket
        .sink_map_err(io_error)
        .with_flat_map(|frame: Message| stream::iter(outgoing(frame).map(Ok)))
        .map(incoming))
}

/// Held while a socket to this page's own host opens.
static OPENING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Whether `url` is on this page's own host, where the browser's cookies go.
fn to_this_host(url: &url::Url) -> bool {
    let here = web_sys::window().and_then(|window| window.location().hostname().ok());
    here.is_some() && url.host_str() == here.as_deref()
}

/// Matty's session as a cookie for the WebSocket's path alone, while the
/// socket opens.
///
/// A page can't keep cookies off a WebSocket. When Matty is hosted at
/// Mattermost's own address, the browser sends the session cookie of
/// Mattermost's web app with it, and the server then ignores the
/// `authentication_challenge`: the socket would carry that session's
/// events, whoever it belongs to. The server reads the first cookie of the
/// name, and browsers send the one with the longest path first, so this
/// one wins. It goes away as soon as the socket is open, so Mattermost's
/// web app never sends it.
struct SessionCookie {
    path: String,
}

impl SessionCookie {
    /// Sets the cookie, when the socket goes to this page's own host.
    fn set(url: &url::Url, token: &str) -> Option<Self> {
        if !to_this_host(url) {
            return None;
        }
        let cookie = Self {
            path: url.path().to_owned(),
        };
        // It expires by itself if the page is closed before it is removed.
        cookie.write(token, 15);
        Some(cookie)
    }

    fn write(&self, value: &str, max_age: u32) {
        use wasm_bindgen::JsCast as _;
        let Some(document) = web_sys::window().and_then(|window| window.document()) else {
            return;
        };
        // Browsers keep a Secure cookie on https and on localhost only,
        // and Matty runs nowhere else.
        let _ = document
            .unchecked_into::<web_sys::HtmlDocument>()
            .set_cookie(&format!(
                "MMAUTHTOKEN={value}; path={}; max-age={max_age}; secure; samesite=strict",
                self.path
            ));
    }
}

impl Drop for SessionCookie {
    fn drop(&mut self) {
        self.write("", 0);
    }
}

/// A frame for the browser to send, or nothing for the control frames it
/// handles itself.
fn outgoing(frame: Message) -> Option<BrowserMessage> {
    match frame {
        Message::Text(text) => Some(BrowserMessage::Text(text.to_string())),
        Message::Binary(bytes) => Some(BrowserMessage::Bytes(bytes.to_vec())),
        Message::Ping(_) | Message::Pong(_) | Message::Close(_) | Message::Frame(_) => None,
    }
}

/// The browser's next event as a tungstenite frame. The close event
/// becomes [`Message::Close`] with its code and reason.
fn incoming(event: Result<BrowserMessage, WebSocketError>) -> Result<Message, tungstenite::Error> {
    match event {
        Ok(BrowserMessage::Text(text)) => Ok(Message::text(text)),
        Ok(BrowserMessage::Bytes(bytes)) => Ok(Message::binary(bytes)),
        Err(WebSocketError::ConnectionClose(close)) => Ok(Message::Close(Some(CloseFrame {
            code: CloseCode::from(close.code),
            reason: close.reason.into(),
        }))),
        Err(error) => Err(io_error(error)),
    }
}

fn io_error(error: WebSocketError) -> tungstenite::Error {
    tungstenite::Error::Io(std::io::Error::other(error.to_string()))
}
