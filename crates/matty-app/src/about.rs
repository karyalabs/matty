//! About Matty: this copy of Matty (version, build, system and toolkit),
//! as the Mattermost desktop app's About shows its own, then each
//! signed-in server's version and build, as the official client's "About
//! Mattermost" shows them, with a button that copies it all for a bug
//! report.

use gpui_kit::{
    App, Context, InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div,
};

use crate::style::{self, TypeStyleExt as _};
use crate::t;
use crate::ui::{
    button::{Button, ButtonVariant},
    dialog::{DialogHandle, dialog_description, dialog_title},
    theme::UiTheme,
};

gpui_kit::actions!(
    matty,
    [
        /// Show Matty's version and build, and each signed-in server's.
        /// (MM desktop)
        ShowAbout,
    ]
);

/// The commit this build comes from, its date, and the GPUI and gpuicn it
/// links, which `build.rs` records; empty when unknown.
const BUILD_COMMIT: &str = env!("MATTY_BUILD_COMMIT");
const BUILD_DATE: &str = env!("MATTY_BUILD_DATE");
const BUILD_GPUI: &str = env!("MATTY_BUILD_GPUI");
const BUILD_GPUICN: &str = env!("MATTY_BUILD_GPUICN");

/// What this copy of Matty is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AppAbout {
    pub version: SharedString,
    pub build_date: Option<SharedString>,
    pub commit: Option<SharedString>,
    /// The update channel picked in Settings; `None` on the web, which
    /// always loads the latest build.
    pub channel: Option<SharedString>,
    /// The OS, its version and the CPU architecture, or the browser.
    pub system: SharedString,
    pub gpui: Option<SharedString>,
    pub gpuicn: Option<SharedString>,
}

impl AppAbout {
    /// This build, on this system, following the channel in Settings.
    pub fn current(cx: &App) -> Self {
        let known = |value: &'static str| (!value.is_empty()).then(|| SharedString::from(value));
        let channel = match crate::settings::SettingsStore::global(cx)
            .read(cx)
            .get()
            .update_channel
        {
            crate::settings::UpdateChannel::Stable => t!("prefs-update-stable"),
            crate::settings::UpdateChannel::Beta => t!("prefs-update-beta"),
        };
        Self {
            version: crate::VERSION.into(),
            build_date: known(BUILD_DATE),
            commit: known(BUILD_COMMIT),
            channel: (!cfg!(target_family = "wasm")).then_some(channel),
            system: crate::report::system().into(),
            gpui: known(BUILD_GPUI),
            gpuicn: known(BUILD_GPUICN),
        }
    }

    /// Label and value pairs, in the order the dialog lists them.
    fn rows(&self) -> Vec<(SharedString, SharedString)> {
        let mut rows = vec![(t!("about-version"), self.version.clone())];
        for (label, value) in [
            (t!("about-build-date"), &self.build_date),
            (t!("about-commit"), &self.commit),
            (t!("about-channel"), &self.channel),
        ] {
            if let Some(value) = value {
                rows.push((label, value.clone()));
            }
        }
        rows.push((t!("about-system"), self.system.clone()));
        for (label, value) in [
            ("GPUI".into(), &self.gpui),     // i18n-ignore: a name
            ("gpuicn".into(), &self.gpuicn), // i18n-ignore: a name
        ] {
            if let Some(value) = value {
                rows.push((label, value.clone()));
            }
        }
        rows
    }
}

/// What the signed-in server says about its build.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerAbout {
    /// The site name the admin set, such as "Mattermost".
    pub site: SharedString,
    pub server: SharedString,
    pub version: SharedString,
    pub enterprise: bool,
    pub build_number: Option<SharedString>,
    pub build_date: Option<SharedString>,
    pub build_hash: Option<SharedString>,
    /// The license tier, such as `professional`, when licensed.
    pub plan: Option<SharedString>,
    /// Who the license is for.
    pub licensed_to: Option<SharedString>,
}

impl gpui_kit::Global for ServerAbout {}

impl ServerAbout {
    pub fn of(server: &str, capabilities: &matty_api::ServerCapabilities) -> Self {
        let text = |value: &Option<String>| {
            value
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(|value| SharedString::from(value.to_owned()))
        };
        Self {
            site: text(&capabilities.site_name).unwrap_or_else(|| "Mattermost".into()), // i18n-ignore: the product name
            server: server.trim_end_matches('/').to_owned().into(),
            version: capabilities.version.to_string().into(),
            enterprise: capabilities.enterprise_ready,
            build_number: text(&capabilities.build_number),
            build_date: text(&capabilities.build_date),
            build_hash: text(&capabilities.build_hash),
            plan: text(&capabilities.sku),
            licensed_to: text(&capabilities.licensed_to),
        }
    }

    /// Label and value pairs, in the order the dialog lists them.
    fn rows(&self) -> Vec<(SharedString, SharedString)> {
        let mut rows = vec![
            (t!("about-server"), self.server.clone()),
            (t!("about-server-version"), self.version.clone()),
            (
                t!("about-edition"),
                if self.enterprise {
                    t!("about-edition-enterprise")
                } else {
                    t!("about-edition-team")
                },
            ),
        ];
        if let Some(plan) = &self.plan {
            rows.push((t!("about-plan"), plan_name(plan)));
        }
        if let Some(company) = &self.licensed_to {
            rows.push((t!("about-licensed-to"), company.clone()));
        }
        for (label, value) in [
            (t!("about-build-number"), &self.build_number),
            (t!("about-build-date"), &self.build_date),
            (t!("about-build-hash"), &self.build_hash),
        ] {
            if let Some(value) = value {
                rows.push((label, value.clone()));
            }
        }
        rows
    }
}

/// Forgets what the shown server said about its build, once its session
/// ends or another server is shown, so neither About Matty nor a problem
/// report names a server the user left.
pub fn forget_server(cx: &mut App) {
    if cx.has_global::<ServerAbout>() {
        cx.remove_global::<ServerAbout>();
    }
}

/// The servers About Matty lists: each signed-in server whose engine has
/// said what it runs (`saved`), then the shown server's own word
/// (`shown`), should its engine not have said yet, but only while that
/// server is still the signed-in one (`current`, its address). Each
/// server once.
pub fn servers_shown(
    saved: impl IntoIterator<Item = ServerAbout>,
    shown: Option<&ServerAbout>,
    current: Option<&str>,
) -> Vec<ServerAbout> {
    let current = current.map(|server| server.trim_end_matches('/'));
    let shown = shown.filter(|shown| current == Some(shown.server.as_ref()));
    let mut servers: Vec<ServerAbout> = Vec::new();
    for about in saved.into_iter().chain(shown.cloned()) {
        // Two accounts on one server show it once.
        if !servers.iter().any(|known| known.server == about.server) {
            servers.push(about);
        }
    }
    servers
}

/// The dialog's sections: Matty, then each server under its site name.
fn sections(
    app: &AppAbout,
    servers: &[ServerAbout],
) -> Vec<(SharedString, Vec<(SharedString, SharedString)>)> {
    let mut sections = vec![(SharedString::from(APP_NAME), app.rows())];
    sections.extend(
        servers
            .iter()
            .map(|server| (server.site.clone(), server.rows())),
    );
    sections
}

/// The dialog as plain text, a heading and its lines per section, for a
/// bug report.
pub fn details(app: &AppAbout, servers: &[ServerAbout]) -> String {
    sections(app, servers)
        .into_iter()
        .map(|(heading, rows)| {
            let mut text = heading.to_string();
            for (label, value) in rows {
                text.push_str(&format!("\n{label}: {value}"));
            }
            text
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// The first section's heading, the app's name in every language.
const APP_NAME: &str = "Matty"; // i18n-ignore: a name

/// A license tier as Mattermost names it to people.
fn plan_name(sku: &str) -> SharedString {
    match sku {
        "starter" => "Starter".into(),              // i18n-ignore: plan name
        "professional" => "Professional".into(),    // i18n-ignore: plan name
        "enterprise" => "Enterprise".into(),        // i18n-ignore: plan name
        "advanced" => "Enterprise Advanced".into(), // i18n-ignore: plan name
        "entry" => "Entry".into(),                  // i18n-ignore: plan name
        other => other.to_owned().into(),
    }
}

pub struct AboutView {
    handle: DialogHandle,
    app: AppAbout,
    servers: Vec<ServerAbout>,
    copied: bool,
}

impl Default for AboutView {
    fn default() -> Self {
        Self::new()
    }
}

impl AboutView {
    pub fn new() -> Self {
        Self {
            handle: DialogHandle::new(false),
            app: AppAbout::default(),
            servers: Vec::new(),
            copied: false,
        }
    }

    pub fn handle(&self) -> &DialogHandle {
        &self.handle
    }

    /// The servers the dialog lists.
    pub fn servers(&self) -> &[ServerAbout] {
        &self.servers
    }

    /// Lists `servers` from now on: a server whose session ends leaves an
    /// open dialog at once, so Copy details never copies it.
    pub fn set_servers(&mut self, servers: Vec<ServerAbout>, cx: &mut Context<Self>) {
        if self.servers != servers {
            self.servers = servers;
            self.copied = false;
            cx.notify();
        }
    }

    /// Opens on `app` and the signed-in `servers`, in rail order.
    pub fn open(
        &mut self,
        app: AppAbout,
        servers: Vec<ServerAbout>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.app = app;
        self.servers = servers;
        self.copied = false;
        self.handle.open(window, cx);
        cx.notify();
    }
}

impl Render for AboutView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = UiTheme::read(cx).clone();
        let details = details(&self.app, &self.servers);
        let label_width = theme.space(32.);
        let section = |heading: SharedString, rows: Vec<(SharedString, SharedString)>| {
            div()
                .flex()
                .flex_col()
                .gap(theme.space(2.))
                .child(div().type_style(style::UI_STRONG, &theme).child(heading))
                .children(rows.into_iter().map(|(label, value)| {
                    div()
                        .flex()
                        .gap(theme.space(3.))
                        .child(
                            div()
                                .w(label_width)
                                .flex_none()
                                .text_color(theme.colors.muted_foreground)
                                .child(label),
                        )
                        .child(div().flex_1().min_w_0().child(value))
                }))
        };
        div()
            .flex()
            .flex_col()
            .gap(theme.space(4.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(theme.space(1.))
                    .child(dialog_title("about.title", cx).child(t!("about-title")))
                    .child(dialog_description("about.description", cx).child(t!("about-detail"))),
            )
            .child(
                div()
                    .id("about.body")
                    .max_h(theme.space(110.))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(theme.space(5.))
                    .type_style(style::UI, &theme)
                    .children(
                        sections(&self.app, &self.servers)
                            .into_iter()
                            .map(|(heading, rows)| section(heading, rows)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(theme.space(2.))
                    .child(
                        Button::new("about.copy")
                            .variant(ButtonVariant::Outline)
                            .label(if self.copied {
                                t!("about-copied")
                            } else {
                                t!("about-copy")
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(
                                    details.clone(),
                                ));
                                this.copied = true;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("about.close")
                            .variant(ButtonVariant::Default)
                            .label(t!("about-close"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.handle.close(window, cx);
                            })),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> AppAbout {
        AppAbout {
            version: "1.2.0".into(),
            build_date: Some("2026-12-14".into()),
            commit: Some("0a1b2c3d4e".into()),
            channel: Some("Stable".into()),
            system: "Ubuntu 24.04 LTS, wayland (x86_64)".into(),
            gpui: Some("0.3.16 (ccda7dc2)".into()),
            gpuicn: Some("0.14.3".into()),
        }
    }

    #[test]
    fn details_read_like_the_dialog() {
        let about = ServerAbout {
            site: "Example Chat".into(),
            server: "https://chat.example.com".into(),
            version: "10.5.14".into(),
            enterprise: true,
            build_number: Some("1234".into()),
            build_date: None,
            build_hash: Some("0a4b2d5".into()),
            plan: None,
            licensed_to: None,
        };
        assert_eq!(
            details(&app(), std::slice::from_ref(&about)),
            "Matty\nVersion: 1.2.0\nBuild date: 2026-12-14\nCommit: 0a1b2c3d4e\n\
             Update channel: Stable\nSystem: Ubuntu 24.04 LTS, wayland (x86_64)\n\
             GPUI: 0.3.16 (ccda7dc2)\ngpuicn: 0.14.3\n\n\
             Example Chat\nServer: https://chat.example.com\nMattermost version: 10.5.14\n\
             Edition: Enterprise Edition\nBuild number: 1234\nBuild hash: 0a4b2d5"
        );
        let licensed = ServerAbout {
            plan: Some("advanced".into()),
            licensed_to: Some("Example Inc.".into()),
            ..about
        };
        assert!(details(&app(), &[licensed]).contains(
            "Edition: Enterprise Edition\nPlan: Enterprise Advanced\nLicensed to: Example Inc.\n"
        ));
    }

    fn server(site: &str, address: &str) -> ServerAbout {
        ServerAbout {
            site: site.to_owned().into(),
            server: address.to_owned().into(),
            version: "10.11.4".into(),
            ..ServerAbout::default()
        }
    }

    #[test]
    fn only_the_signed_in_servers_are_listed() {
        let a = server("Alpha", "https://alpha.example.com");
        let b = server("Beta", "https://beta.example.com");
        let sites = |servers: Vec<ServerAbout>| -> Vec<String> {
            servers.iter().map(|about| about.site.to_string()).collect()
        };
        // Signed in to A, whose engine has not said yet: its session's word.
        assert_eq!(
            sites(servers_shown(
                [],
                Some(&a),
                Some("https://alpha.example.com/")
            )),
            ["Alpha"]
        );
        // Signed out of A, before another server answers: nothing of A.
        assert!(servers_shown([], Some(&a), None).is_empty());
        // Signed out of A with B signed in: B alone, never A's leftover.
        assert!(servers_shown([], Some(&a), Some("https://beta.example.com")).is_empty());
        assert_eq!(
            sites(servers_shown(
                [b.clone()],
                Some(&a),
                Some("https://beta.example.com")
            )),
            ["Beta"]
        );
        // The shown server's engine and session say it once.
        assert_eq!(
            sites(servers_shown(
                [a.clone(), b],
                Some(&a),
                Some("https://alpha.example.com")
            )),
            ["Alpha", "Beta"]
        );
    }

    /// About lists the GPUI and gpuicn this workspace locks, the official
    /// `gpui` crate included.
    #[test]
    fn this_build_names_its_gpui_and_gpuicn() {
        let lock = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../Cargo.lock"));
        let gpui = crate::lockfile::locked(lock, "gpui")
            .or_else(|| crate::lockfile::locked(lock, "gpui-pre"))
            .unwrap();
        assert_eq!(BUILD_GPUI, gpui);
        assert_eq!(
            BUILD_GPUICN,
            crate::lockfile::locked(lock, "gpuicn").unwrap()
        );
        let app = AppAbout {
            gpui: Some(BUILD_GPUI.into()),
            gpuicn: Some(BUILD_GPUICN.into()),
            ..app()
        };
        assert!(details(&app, &[]).contains(&format!("\nGPUI: {gpui}\n")));
    }

    #[test]
    fn what_a_build_does_not_know_is_left_out() {
        let bare = AppAbout {
            build_date: None,
            commit: None,
            channel: None,
            gpui: None,
            gpuicn: None,
            ..app()
        };
        assert_eq!(
            details(&bare, &[]),
            "Matty\nVersion: 1.2.0\nSystem: Ubuntu 24.04 LTS, wayland (x86_64)"
        );
    }
}
