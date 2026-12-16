//! The app icon's badge (#141): it goes to the dock, the taskbar and the
//! tray icon, whose tooltip and the log say what makes up its count.

use gpui_kit::Context;
use matty_notify::Badge;

use super::MainWindow;

impl MainWindow {
    /// Updates the app icon badge (#141); signed out, the sidebar is
    /// loading and the badge clears.
    pub(super) fn update_badge(&mut self, cx: &mut Context<Self>) {
        let settings = self.settings.read(cx).get();
        let (count_wide, unread_dot) = (settings.badge_muted_channel_wide, settings.unread_badge);
        let rail = self.teams_model.read(cx);
        let sidebar = self.sidebar.read(cx).model();
        let badge = crate::badge::dock_badge(sidebar, rail.teams(), rail.current(), count_wide);
        let badge = crate::badge::with_servers(badge, rail.servers(), rail.current_server());
        let sources = crate::badge::sources(
            sidebar,
            rail.teams(),
            rail.current(),
            rail.servers(),
            rail.current_server(),
            count_wide,
        );
        let team = rail.current().and_then(|current| {
            rail.teams()
                .iter()
                .find(|team| team.id == *current)
                .map(|team| team.name.to_string())
        });
        let detail = crate::badge::detail(&sources, team.as_deref());
        let badge = crate::badge::shown(badge, unread_dot);
        // The first badge always goes out, clearing what an earlier run
        // left on the dock.
        let changed = self.badge != Some(badge);
        if changed {
            tracing::info!(
                ?badge,
                sources = %crate::badge::log_line(&sources),
                "app icon badge"
            );
            self.badge = Some(badge);
            self.notifier.set_badge(badge);
            #[cfg(target_os = "windows")]
            if let Some(taskbar) = &self.taskbar_badge {
                taskbar.set(badge != Badge::Clear);
            }
        }
        if changed || self.badge_detail != detail {
            self.badge_detail.clone_from(&detail);
            crate::badge_tray(badge, detail, cx);
        }
        #[cfg(target_family = "wasm")]
        self.set_page_title(cx);
    }

    /// Clears the app icon's badge as Matty quits, so the dock does not
    /// keep a count for an app that is gone.
    pub(super) fn clear_badge_on_quit(
        &mut self,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()>>> {
        self.badge = Some(Badge::Clear);
        self.notifier.clear_on_quit()
    }
}
