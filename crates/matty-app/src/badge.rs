//! The app icon's badge (#141, PLAN §4.6): the user's mention count, a dot
//! when something is unread without a mention, nothing otherwise.

use gpui_kit::SharedString;
use matty_notify::Badge;

use crate::sidebar::{ChannelRow, SidebarModel};
use crate::teams::Team;

/// The badge for what the sidebar shows of the current team, plus the
/// other teams on the rail (the current one is in the sidebar already).
///
/// Mentions in muted channels count, as the sidebar shows them, except
/// those only `@channel`, `@all` or `@here` made, unless `count_wide`; a
/// muted channel's other unread posts do not. Mentions in followed
/// threads' unread replies count, as the webapp's badge counts them;
/// other unread replies count as unread.
pub fn dock_badge(
    sidebar: &SidebarModel,
    teams: &[Team],
    current: Option<&SharedString>,
    count_wide: bool,
) -> Badge {
    if sidebar.loading {
        return Badge::Clear;
    }
    // One row per channel: a channel under two categories counts once.
    let mut mentions = sidebar.thread_mentions;
    let mut unread = sidebar.unread_threads > 0;
    // A team the user muted for themself (#1855) counts its mentions alone.
    let muted = teams
        .iter()
        .any(|team| Some(&team.id) == current && team.muted);
    for row in sidebar.channels() {
        mentions += row_mentions(row, count_wide);
        unread |= row.unread && !row.muted && !muted;
    }
    for team in teams.iter().filter(|team| Some(&team.id) != current) {
        mentions += team.mentions;
        unread |= team.unread;
    }
    Badge::new(mentions, unread)
}

/// The mentions a sidebar row adds to the badge.
fn row_mentions(row: &ChannelRow, count_wide: bool) -> usize {
    if count_wide {
        row.mentions
    } else {
        row.mentions.saturating_sub(row.wide_mentions)
    }
}

/// One place the badge's mentions come from, so the tray icon's tooltip
/// and the log can say why it shows a count.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// A channel on the team shown, or a direct message.
    Channel {
        id: SharedString,
        name: SharedString,
        mentions: usize,
    },
    /// Followed threads' unread replies.
    Threads(usize),
    /// Another team on the rail.
    Team {
        id: SharedString,
        name: SharedString,
        mentions: usize,
    },
    /// Another saved server, by its place on the rail.
    Server {
        index: usize,
        name: SharedString,
        mentions: usize,
    },
}

/// What the badge's mentions are made of, as [`dock_badge`] and
/// [`with_servers`] count them, largest first within each kind.
pub fn sources(
    sidebar: &SidebarModel,
    teams: &[Team],
    current: Option<&SharedString>,
    servers: &[crate::teams::Server],
    current_server: Option<usize>,
    count_wide: bool,
) -> Vec<Source> {
    let mut sources = Vec::new();
    // While this server loads, only the others count, as in the badge.
    if !sidebar.loading {
        // A channel under two categories has two rows and one badge.
        let mut channels: Vec<Source> = sidebar
            .channels()
            .filter_map(|row| {
                let mentions = row_mentions(row, count_wide);
                (mentions > 0).then(|| Source::Channel {
                    id: row.id.clone(),
                    name: row.name.clone(),
                    mentions,
                })
            })
            .collect();
        channels.sort_by_key(|source| std::cmp::Reverse(source.mentions()));
        sources.extend(channels);
        if sidebar.thread_mentions > 0 {
            sources.push(Source::Threads(sidebar.thread_mentions));
        }
        sources.extend(
            teams
                .iter()
                .filter(|team| Some(&team.id) != current && team.mentions > 0)
                .map(|team| Source::Team {
                    id: team.id.clone(),
                    name: team.name.clone(),
                    mentions: team.mentions,
                }),
        );
    }
    sources.extend(
        servers
            .iter()
            .enumerate()
            .filter(|(index, server)| Some(*index) != current_server && server.mentions > 0)
            .map(|(index, server)| Source::Server {
                index,
                name: server.name.clone(),
                mentions: server.mentions,
            }),
    );
    sources
}

impl Source {
    pub fn mentions(&self) -> usize {
        match self {
            Self::Channel { mentions, .. }
            | Self::Team { mentions, .. }
            | Self::Server { mentions, .. } => *mentions,
            Self::Threads(mentions) => *mentions,
        }
    }

    /// One line for the tray icon's tooltip, naming the place.
    pub fn line(&self, team: Option<&str>) -> String {
        let count = self.mentions();
        match (self, team) {
            (Self::Channel { name, .. }, Some(team)) => crate::t!(
                "badge-source-channel-team",
                count = count,
                channel = name.as_ref(),
                team = team
            )
            .to_string(),
            (Self::Channel { name, .. }, None) => crate::t!(
                "badge-source-channel",
                count = count,
                channel = name.as_ref()
            )
            .to_string(),
            (Self::Threads(_), _) => crate::t!("badge-source-threads", count = count).to_string(),
            (Self::Team { name, .. } | Self::Server { name, .. }, _) => {
                crate::t!("badge-source-place", count = count, place = name.as_ref()).to_string()
            }
        }
    }

    /// The same for the log, by id only: no channel, team or server names.
    fn log(&self) -> String {
        let count = self.mentions();
        match self {
            Self::Channel { id, .. } => format!("channel_id:{id}={count}"),
            Self::Threads(_) => format!("threads={count}"),
            Self::Team { id, .. } => format!("team_id:{id}={count}"),
            Self::Server { index, .. } => format!("server#{index}={count}"),
        }
    }
}

/// The tray tooltip's lines under its title: at most `MAX` places, then
/// how many more.
pub fn detail(sources: &[Source], team: Option<&str>) -> String {
    const MAX: usize = 4;
    let mut lines: Vec<String> = sources
        .iter()
        .take(MAX)
        .map(|source| source.line(team))
        .collect();
    if sources.len() > MAX {
        lines.push(crate::t!("badge-source-more", count = sources.len() - MAX).to_string());
    }
    lines.join("\n")
}

/// The sources as one log field.
pub fn log_line(sources: &[Source]) -> String {
    sources
        .iter()
        .map(Source::log)
        .collect::<Vec<_>>()
        .join(" ")
}

/// `badge` with the other saved servers' mentions and unreads added
/// (#206); the shown server, `current`, is in `badge` already.
pub fn with_servers(
    badge: Badge,
    servers: &[crate::teams::Server],
    current: Option<usize>,
) -> Badge {
    let (mut mentions, mut unread) = match badge {
        Badge::Clear => (0, false),
        Badge::Unread => (0, true),
        Badge::Mentions(count) => (count, true),
    };
    for (_, server) in servers
        .iter()
        .enumerate()
        .filter(|(index, _)| Some(*index) != current)
    {
        mentions += server.mentions;
        unread |= server.unread;
    }
    Badge::new(mentions, unread)
}

/// `badge` as the app icon shows it: with `unread` off, mentions only.
pub fn shown(badge: Badge, unread: bool) -> Badge {
    match badge {
        Badge::Unread if !unread => Badge::Clear,
        badge => badge,
    }
}

/// The browser tab's title, as the web app writes it: the mention count
/// and an unread mark first, then the open channel and team, so a
/// background tab shows what waits in it.
pub fn page_title(badge: Badge, channel: Option<&str>, team: Option<&str>) -> String {
    let mark = match badge {
        Badge::Clear => String::new(),
        Badge::Unread => "* ".to_owned(),
        Badge::Mentions(count) => format!("({count}) * "),
    };
    let place = match (channel, team) {
        (Some(channel), Some(team)) => format!("{channel} - {team} · "),
        (Some(name), None) | (None, Some(name)) => format!("{name} · "),
        (None, None) => String::new(),
    };
    format!("{mark}{place}Matty") // i18n-ignore: the app's name
}

/// The browser tab's icon, as the web app swaps it: the mark with a red
/// dot for mentions and a blue one for other unread messages, as a data
/// URL; `None` for the page's own icon.
pub fn favicon(badge: Badge) -> Option<String> {
    let dot = match badge {
        Badge::Clear => return None,
        Badge::Unread => "%233D5AFE",
        Badge::Mentions(_) => "%23E5383B",
    };
    // favicon.svg, with the dot over its top right corner and a ring in
    // the page colour so it reads on the mark.
    Some(format!(
        "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='12 14 76 76'%3E\
         %3Cg transform='translate(0 2)'%3E\
         %3Cpath d='M16 72V50a22 22 0 0 1 44 0v22z' fill='%233D5AFE'/%3E\
         %3Cpath d='M40 72V50a22 22 0 0 1 44 0v22z' fill='%23FF4F7B'/%3E\
         %3Cpath d='M40 72V50A22 22 0 0 1 50 31.56A22 22 0 0 1 60 50V72z' fill='%233D1C7A'/%3E\
         %3C/g%3E\
         %3Ccircle cx='70' cy='32' r='17' fill='white'/%3E\
         %3Ccircle cx='70' cy='32' r='13' fill='{dot}'/%3E\
         %3C/svg%3E"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sidebar::{Category, ChannelKind};

    fn sidebar(rows: Vec<ChannelRow>) -> SidebarModel {
        SidebarModel {
            categories: vec![Category::new("channels", "Channels", rows)],
            ..SidebarModel::default()
        }
    }

    fn row(id: &str) -> ChannelRow {
        ChannelRow::new(id, id, ChannelKind::Public)
    }

    #[test]
    fn with_the_unread_dot_off_only_mentions_show() {
        assert_eq!(shown(Badge::Unread, false), Badge::Clear);
        assert_eq!(shown(Badge::Mentions(2), false), Badge::Mentions(2));
        assert_eq!(shown(Badge::Unread, true), Badge::Unread);
    }

    #[test]
    fn the_tab_icon_shows_a_dot_while_something_waits() {
        assert_eq!(favicon(Badge::Clear), None);
        let unread = favicon(Badge::Unread).unwrap_or_default();
        let mentions = favicon(Badge::Mentions(2)).unwrap_or_default();
        assert!(
            unread.starts_with("data:image/svg+xml,") && unread.contains("%233D5AFE'/%3E%3C/svg")
        );
        assert!(mentions.contains("%23E5383B"));
        assert!(!mentions.contains('#'), "a # would end the data URL");
    }

    #[test]
    fn the_page_title_leads_with_what_is_waiting() {
        assert_eq!(
            page_title(Badge::Mentions(2), Some("Town Square"), Some("Book Club")),
            "(2) * Town Square - Book Club · Matty"
        );
        assert_eq!(
            page_title(Badge::Unread, Some("Off-Topic"), None),
            "* Off-Topic · Matty"
        );
        assert_eq!(page_title(Badge::Clear, None, None), "Matty");
    }

    #[test]
    fn other_servers_add_to_the_badge() {
        use crate::teams::Server;
        let servers = [
            Server::new("Acme").mentions(2),
            Server::new("Quiet").unread(true),
        ];
        assert_eq!(
            with_servers(Badge::Mentions(3), &servers, None),
            Badge::Mentions(5)
        );
        // The shown server's counts are the sidebar's.
        assert_eq!(with_servers(Badge::Clear, &servers, Some(0)), Badge::Unread);
        assert_eq!(
            with_servers(Badge::Clear, &[Server::new("Calm")], None),
            Badge::Clear
        );
    }

    #[test]
    fn mentions_add_up_across_channels_and_other_teams() {
        let model = sidebar(vec![row("a").mentions(2), row("b").mentions(1).muted()]);
        let current: SharedString = "t1".into();
        let teams = [
            Team::new("t1", "One").mentions(3),
            Team::new("t2", "Two").mentions(4),
        ];
        assert_eq!(
            dock_badge(&model, &teams, Some(&current), false),
            Badge::Mentions(7)
        );
    }

    /// Mentions of the user by name punch through a mute; `@channel`,
    /// `@all` and `@here` there count only when the user asks.
    #[test]
    fn channel_wide_mentions_in_muted_channels_count_only_when_asked() {
        let mut muted = row("b").mentions(3).muted();
        muted.wide_mentions = 2;
        let model = sidebar(vec![muted]);
        assert_eq!(dock_badge(&model, &[], None, false), Badge::Mentions(1));
        assert_eq!(dock_badge(&model, &[], None, true), Badge::Mentions(3));
        let mut only_wide = row("c").mentions(1).muted();
        only_wide.wide_mentions = 1;
        assert_eq!(
            dock_badge(&sidebar(vec![only_wide]), &[], None, false),
            Badge::Clear
        );
    }

    /// The tray tooltip and the log say what makes up the count, so a
    /// count with nothing visibly unread explains itself.
    #[test]
    fn the_sources_add_up_to_the_badge() {
        use crate::teams::Server;
        let mut muted = row("quiet").mentions(2).muted();
        muted.wide_mentions = 1;
        let model = SidebarModel {
            thread_mentions: 1,
            ..sidebar(vec![row("a").mentions(1), muted, row("read")])
        };
        let current: SharedString = "t1".into();
        let teams = [
            Team::new("t1", "One").mentions(9),
            Team::new("t2", "Two").mentions(2),
        ];
        let servers = [Server::new("Here"), Server::new("Acme").mentions(3)];
        let found = sources(&model, &teams, Some(&current), &servers, Some(0), false);
        let total: usize = found.iter().map(Source::mentions).sum();
        let badge = with_servers(
            dock_badge(&model, &teams, Some(&current), false),
            &servers,
            Some(0),
        );
        assert_eq!(badge, Badge::Mentions(total));
        assert_eq!(
            log_line(&found),
            "channel_id:a=1 channel_id:quiet=1 threads=1 team_id:t2=2 server#1=3"
        );
        assert_eq!(
            found[0].line(Some("One")),
            "1 mention in a (One)",
            "the tooltip names the place"
        );
        assert!(sources(&SidebarModel::loading(), &[], None, &[], None, false).is_empty());
        // While this server loads, the others still count.
        assert_eq!(
            log_line(&sources(
                &SidebarModel::loading(),
                &teams,
                Some(&current),
                &servers,
                Some(0),
                false
            )),
            "server#1=3"
        );
    }

    /// A channel under two categories has two rows; its mentions count once.
    #[test]
    fn a_channel_in_two_categories_counts_its_mentions_once() {
        let twice = SidebarModel {
            categories: vec![
                Category::new("one", "One", vec![row("a").mentions(2)]),
                Category::new("two", "Two", vec![row("a").mentions(2)]),
            ],
            ..SidebarModel::default()
        };
        let found = sources(&twice, &[], None, &[], None, false);
        assert_eq!(found.iter().map(Source::mentions).sum::<usize>(), 2);
        assert_eq!(dock_badge(&twice, &[], None, false), Badge::Mentions(2));
    }

    #[test]
    fn unread_without_mentions_is_a_dot_unless_muted() {
        assert_eq!(
            dock_badge(&sidebar(vec![row("a")]), &[], None, false),
            Badge::Clear
        );
        assert_eq!(
            dock_badge(&sidebar(vec![row("a").unread()]), &[], None, false),
            Badge::Unread
        );
        assert_eq!(
            dock_badge(&sidebar(vec![row("a").unread().muted()]), &[], None, false),
            Badge::Clear
        );
        let threads = SidebarModel {
            unread_threads: 1,
            ..sidebar(vec![])
        };
        assert_eq!(dock_badge(&threads, &[], None, false), Badge::Unread);
        let other = [Team::new("t2", "Two").unread()];
        assert_eq!(
            dock_badge(&sidebar(vec![]), &other, None, false),
            Badge::Unread
        );
    }

    #[test]
    fn a_team_muted_for_me_shows_mentions_but_no_dot() {
        let mut other = Team::new("t2", "Two").unread();
        other.set_muted(true);
        assert!(!other.unread);
        assert_eq!(
            dock_badge(&sidebar(vec![]), std::slice::from_ref(&other), None, false),
            Badge::Clear
        );
        let mut mentioned = Team::new("t2", "Two").unread().mentions(2);
        mentioned.set_muted(true);
        assert_eq!(
            dock_badge(&sidebar(vec![]), &[mentioned], None, false),
            Badge::Mentions(2)
        );
        other.set_muted(false);
        assert!(other.unread);
        // The muted team on screen: its unread channels leave no dot.
        let current: SharedString = "t1".into();
        let mut shown = Team::new("t1", "One");
        shown.set_muted(true);
        assert_eq!(
            dock_badge(
                &sidebar(vec![row("a").unread()]),
                &[shown],
                Some(&current),
                false
            ),
            Badge::Clear
        );
    }

    /// #141: mentions in followed threads' unread replies count, as the
    /// webapp's badge counts them.
    #[test]
    fn thread_mentions_count_toward_the_badge() {
        let model = SidebarModel {
            unread_threads: 2,
            thread_mentions: 3,
            ..sidebar(vec![row("a").mentions(1)])
        };
        assert_eq!(dock_badge(&model, &[], None, false), Badge::Mentions(4));
        let quiet = SidebarModel {
            thread_mentions: 0,
            ..model
        };
        assert_eq!(dock_badge(&quiet, &[], None, false), Badge::Mentions(1));
    }

    #[test]
    fn nothing_shows_while_loading_or_signed_out() {
        assert_eq!(
            dock_badge(&SidebarModel::loading(), &[], None, false),
            Badge::Clear
        );
    }
}
