//! The idle time on Linux. Under X11, the MIT-SCREEN-SAVER extension
//! knows. Under Wayland, X11 only sees input to X apps, so the desktop
//! answers: GNOME's Mutter idle monitor, then the compositor's
//! `ext-idle-notify-v1` (KDE Plasma, Sway and other wlroots desktops), then
//! the freedesktop screen saver where it gives the idle time at all (KDE's
//! answers NotSupported under Wayland).

use std::sync::OnceLock;
use std::time::Duration;

mod idle_notify;

pub(super) async fn idle() -> Option<Duration> {
    let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some();
    if !wayland && let Some(idle) = x11() {
        return Some(idle);
    }
    if let Some(idle) = mutter().await {
        return Some(idle);
    }
    if wayland && let Some(idle) = idle_notify::idle() {
        return Some(idle);
    }
    screen_saver().await
}

fn x11() -> Option<Duration> {
    use x11rb::connection::Connection as _;
    use x11rb::protocol::screensaver::ConnectionExt as _;

    // One connection for the life of the app; an idle check every 30
    // seconds needn't dial the X server each time.
    static CONNECTION: OnceLock<Option<(x11rb::rust_connection::RustConnection, u32)>> =
        OnceLock::new();
    let (connection, root) = CONNECTION
        .get_or_init(|| {
            let (connection, screen) = x11rb::connect(None).ok()?;
            let root = connection.setup().roots.get(screen)?.root;
            Some((connection, root))
        })
        .as_ref()?;
    let info = connection
        .screensaver_query_info(*root)
        .ok()?
        .reply()
        .ok()?;
    Some(Duration::from_millis(u64::from(info.ms_since_user_input)))
}

async fn mutter() -> Option<Duration> {
    let path = "/org/gnome/Mutter/IdleMonitor/Core";
    let idle = ask("org.gnome.Mutter.IdleMonitor", path, "GetIdletime").await?;
    idle.body().deserialize().ok().map(Duration::from_millis)
}

async fn screen_saver() -> Option<Duration> {
    let path = "/org/freedesktop/ScreenSaver";
    let idle = ask("org.freedesktop.ScreenSaver", path, "GetSessionIdleTime").await?;
    let milliseconds: u32 = idle.body().deserialize().ok()?;
    Some(Duration::from_millis(u64::from(milliseconds)))
}

/// What `method` of the session's `service` answers.
async fn ask(service: &str, path: &str, method: &str) -> Option<zbus::Message> {
    let bus = session_bus().await?;
    bus.call_method(Some(service), path, Some(service), method, &())
        .await
        .ok()
}

async fn session_bus() -> Option<zbus::Connection> {
    static BUS: OnceLock<zbus::Connection> = OnceLock::new();
    if let Some(bus) = BUS.get() {
        return Some(bus.clone());
    }
    let bus = zbus::Connection::session().await.ok()?;
    Some(BUS.get_or_init(|| bus).clone())
}
