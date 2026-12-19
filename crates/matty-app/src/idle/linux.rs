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
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        if let Some(idle) = mutter().await {
            return Some(idle);
        }
        if let Some(idle) = idle_notify::idle() {
            return Some(idle);
        }
        return screen_saver().await;
    }
    if let Some(idle) = x11() {
        return Some(idle);
    }
    match mutter().await {
        Some(idle) => Some(idle),
        None => screen_saver().await,
    }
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
    session_bus()
        .await?
        .call_method(
            Some("org.gnome.Mutter.IdleMonitor"),
            "/org/gnome/Mutter/IdleMonitor/Core",
            Some("org.gnome.Mutter.IdleMonitor"),
            "GetIdletime",
            &(),
        )
        .await
        .ok()
        .and_then(|reply| reply.body().deserialize::<u64>().ok())
        .map(Duration::from_millis)
}

async fn screen_saver() -> Option<Duration> {
    session_bus()
        .await?
        .call_method(
            Some("org.freedesktop.ScreenSaver"),
            "/org/freedesktop/ScreenSaver",
            Some("org.freedesktop.ScreenSaver"),
            "GetSessionIdleTime",
            &(),
        )
        .await
        .ok()
        .and_then(|reply| reply.body().deserialize::<u32>().ok())
        .map(|milliseconds| Duration::from_millis(u64::from(milliseconds)))
}

async fn session_bus() -> Option<zbus::Connection> {
    static BUS: OnceLock<zbus::Connection> = OnceLock::new();
    if let Some(bus) = BUS.get() {
        return Some(bus.clone());
    }
    let bus = zbus::Connection::session().await.ok()?;
    Some(BUS.get_or_init(|| bus).clone())
}
