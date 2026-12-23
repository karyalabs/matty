//! Report a problem: opens Matty's issue form on GitHub with the details a
//! maintainer needs filled in, so the person only describes what happened.
//!
//! The tracker is public, so nothing here may name the person's workspace.
//! The log lines are already redacted for the log file (tokens, message
//! text, file names); [`scrub`] goes further for sharing and removes
//! addresses, hostnames, emails, @-names, paths in the home folder and the
//! values of fields that name a channel, team, user or server. The report
//! opens in the browser for the person to read before anything is sent.

use std::borrow::Cow;
use std::sync::LazyLock;

use gpui_kit::App;
use regex::Regex;

use crate::menu::ReportProblem;

/// Where a new issue on Matty's tracker starts.
const NEW_ISSUE: &str = "https://github.com/karyalabs/matty/issues/new?";

/// Matty's issue form for problems, `.github/ISSUE_TEMPLATE/bug.yml`.
const ISSUE_FORM: &str = "bug.yml";

/// GitHub refuses longer addresses; the log tail is cut to fit under this.
const MAX_URL: usize = 7000;

/// Installs the handler of [`ReportProblem`], on every platform: the
/// desktop menu bar and the account menu's Help both send it.
pub fn init(cx: &mut App) {
    cx.on_action(|_: &ReportProblem, cx| {
        let report = Report::collect(cx);
        cx.open_url(&report.issue_url());
    });
}

/// What a problem report says about this Matty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// Matty's version.
    pub version: String,
    /// The OS and its version, or the browser, and the CPU architecture.
    pub system: String,
    /// The signed-in server's version and edition, never its address.
    pub server: Option<String>,
    /// What went wrong, when Matty knows: a crash's message and place.
    pub crash: Option<String>,
    /// The last log lines, oldest first, scrubbed for sharing.
    pub log: Vec<String>,
}

impl Report {
    /// This Matty's details and the last log lines.
    pub fn collect(cx: &App) -> Self {
        let home = home_dir();
        Self {
            version: crate::VERSION.to_owned(),
            system: system(),
            server: cx.try_global::<crate::about::ServerAbout>().map(|about| {
                let edition = if about.enterprise {
                    "Enterprise Edition" // i18n-ignore: the report is in English for maintainers
                } else {
                    "Team Edition" // i18n-ignore: the report is in English for maintainers
                };
                format!("Mattermost {}, {edition}", about.version)
            }),
            crash: None,
            log: crate::logging::recent_lines()
                .iter()
                .map(|line| scrub(line, home.as_deref()).into_owned())
                .collect(),
        }
    }

    /// The issue form's address with the version and diagnostics filled in,
    /// dropping the oldest log lines until it fits [`MAX_URL`].
    pub fn issue_url(&self) -> String {
        let mut kept = self.log.len();
        loop {
            let url = self.url_with(kept);
            if url.len() <= MAX_URL || kept == 0 {
                return url;
            }
            // Drop about a tenth at a time; a long line goes on its own.
            kept -= (kept / 10).max(1);
        }
    }

    fn url_with(&self, kept: usize) -> String {
        let mut url = NEW_ISSUE.to_owned();
        let mut pairs = url::form_urlencoded::Serializer::for_suffix(&mut url, NEW_ISSUE.len());
        pairs.append_pair("template", ISSUE_FORM);
        pairs.append_pair("version", &self.version);
        pairs.append_pair("diagnostics", &self.diagnostics(kept));
        if let Some(crash) = &self.crash {
            pairs.append_pair("title", "Matty quit unexpectedly"); // i18n-ignore: the report is in English for maintainers
            pairs.append_pair(
                "what-happened",
                &format!(
                    "Matty quit unexpectedly.\n\n{fence}\n{crash}\n{fence}\n\nWhat I was doing:\n",
                    fence = matty_markdown::code_fence(crash)
                ),
            ); // i18n-ignore: the report is in English for maintainers
        }
        pairs.finish();
        url
    }

    /// The diagnostics box: versions, system and the newest `kept` lines.
    fn diagnostics(&self, kept: usize) -> String {
        let mut text = format!("Matty: {}\nSystem: {}\n", self.version, self.system); // i18n-ignore: the report is in English for maintainers
        if let Some(server) = &self.server {
            text.push_str(&format!("Server: {server}\n")); // i18n-ignore: the report is in English for maintainers
        }
        let lines = &self.log[self.log.len().saturating_sub(kept)..];
        if !lines.is_empty() {
            text.push_str(&format!("\nLast {} log lines:\n", lines.len())); // i18n-ignore: the report is in English for maintainers
            for line in lines {
                text.push_str(line);
                text.push('\n');
            }
        }
        text
    }
}

/// A web address with its scheme: the server, a link, a file's URL.
static URL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)\b[a-z][a-z0-9+.-]*://[^\s"'<>()\[\]]+"#).expect("valid url pattern")
});

static EMAIL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b[a-z0-9._%+-]+@[a-z0-9-]+(?:\.[a-z0-9-]+)+\b").expect("valid email pattern")
});

/// `name=value` pairs whose name says the value names a place or a person.
/// A field ending in `id` or `ids` holds opaque ids and stays.
static NAMING_FIELD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?i)\b(\w*(?:channel|team|user|name|server|host|url|link|path|email|title|header|purpose|query|search|display|nickname|site)\w*)=("(?:[^"\\]|\\.)*"|[^\s,}]+)"#,
    )
    .expect("valid field pattern")
});

/// A hostname without a scheme, such as `chat.example.com:8065`.
static HOST: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:[a-z0-9-]+\.)+[a-z]{2,}(?::\d+)?\b").expect("valid host pattern")
});

/// An @-name, as a mention or a username in an error.
static MENTION: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"@[A-Za-z0-9_][A-Za-z0-9._-]*").expect("valid mention pattern"));

/// Removes what could name the person's workspace from a redacted log line.
pub fn scrub<'a>(line: &'a str, home: Option<&str>) -> Cow<'a, str> {
    let mut text = Cow::Borrowed(line);
    if let Some(home) = home.filter(|home| home.len() > 1 && text.contains(home)) {
        text = Cow::Owned(text.replace(home, "~"));
    }
    let replace = |text: Cow<'a, str>, pattern: &Regex, with: &str| -> Cow<'a, str> {
        match pattern.replace_all(&text, with) {
            Cow::Borrowed(_) => text,
            Cow::Owned(owned) => Cow::Owned(owned),
        }
    };
    text = replace(text, &URL, "[url]");
    text = replace(text, &EMAIL, "[email]");
    text = match NAMING_FIELD.replace_all(&text, |caps: &regex::Captures<'_>| {
        let name = &caps[1];
        let lower = name.to_ascii_lowercase();
        if lower.ends_with("id") || lower.ends_with("ids") || caps[2].starts_with('[') {
            caps[0].to_owned()
        } else {
            format!("{name}={}", crate::logging::REDACTED)
        }
    }) {
        Cow::Borrowed(_) => text,
        Cow::Owned(owned) => Cow::Owned(owned),
    };
    text = replace(text, &HOST, "[host]");
    replace(text, &MENTION, "@[user]")
}

pub(crate) fn home_dir() -> Option<String> {
    #[cfg(target_family = "wasm")]
    return None;
    #[cfg(not(target_family = "wasm"))]
    return dirs::home_dir().map(|home| home.to_string_lossy().into_owned());
}

/// The OS, its version where it is cheap to learn, and the architecture.
#[cfg(not(target_family = "wasm"))]
pub(crate) fn system() -> String {
    let arch = std::env::consts::ARCH;
    let os = os_name().unwrap_or_else(|| std::env::consts::OS.to_owned());
    format!("{os} ({arch})")
}

#[cfg(target_os = "macos")]
fn os_name() -> Option<String> {
    let output = std::process::Command::new("sw_vers")
        .arg("-productVersion")
        .output()
        .ok()?;
    let version = String::from_utf8(output.stdout).ok()?;
    Some(format!("macOS {}", version.trim()))
}

#[cfg(target_os = "linux")]
fn os_name() -> Option<String> {
    let release = std::fs::read_to_string("/etc/os-release").ok()?;
    let name = release.lines().find_map(|line| {
        line.strip_prefix("PRETTY_NAME=")
            .map(|name| name.trim_matches('"').to_owned())
    })?;
    let session = std::env::var("XDG_SESSION_TYPE").unwrap_or_default();
    Some(if session.is_empty() {
        name
    } else {
        format!("{name}, {session}")
    })
}

/// Windows and its build, as `ver` prints it: Windows 11 still says 10.0,
/// so the build number tells the two apart.
#[cfg(target_os = "windows")]
fn os_name() -> Option<String> {
    use std::os::windows::process::CommandExt as _;
    /// Keeps `cmd` from flashing a console window.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let output = std::process::Command::new("cmd")
        .args(["/c", "ver"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    windows_name(&String::from_utf8_lossy(&output.stdout))
}

/// `Windows 11 (10.0.22631.4602)` from `ver`'s
/// `Microsoft Windows [Version 10.0.22631.4602]`.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn windows_name(ver: &str) -> Option<String> {
    let version = ver.split("Version ").nth(1)?.split(']').next()?.trim();
    let build: u32 = version.split('.').nth(2)?.parse().ok()?;
    let name = match version.starts_with("10.0.") {
        true if build >= 22000 => "Windows 11", // i18n-ignore: the OS's name
        true => "Windows 10",                   // i18n-ignore: the OS's name
        false => "Windows",                     // i18n-ignore: the OS's name
    };
    Some(format!("{name} ({version})"))
}

#[cfg(not(any(
    target_os = "macos",
    target_os = "linux",
    target_os = "windows",
    target_family = "wasm"
)))]
fn os_name() -> Option<String> {
    None
}

/// The browser, as its user agent names it and the OS under it.
#[cfg(target_family = "wasm")]
pub(crate) fn system() -> String {
    let agent = web_sys::window()
        .and_then(|window| window.navigator().user_agent().ok())
        .unwrap_or_default();
    format!("Web, {agent}") // i18n-ignore: the report is in English for maintainers
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(log: Vec<String>) -> Report {
        Report {
            version: "0.1.0-beta.35".into(),
            system: "macOS 15.2 (aarch64)".into(),
            server: Some("Mattermost 10.11.2, Team Edition".into()),
            crash: None,
            log,
        }
    }

    fn query(url: &str) -> Vec<(String, String)> {
        url::Url::parse(url)
            .unwrap()
            .query_pairs()
            .map(|(key, value)| (key.into_owned(), value.into_owned()))
            .collect()
    }

    #[test]
    fn scrubs_addresses_names_and_paths() {
        let line = r#"2026-12-08T10:00:00Z  WARN matty_sync: a send failed channel="town-square" channel_id="abc123" error=request to https://chat.example.com/api/v4/posts failed for ada@example.com at chat.example.com:8065 by @ada.lovelace path=/home/ada/.cache/matty/x.db"#;
        let scrubbed = scrub(line, Some("/home/ada"));
        for private in [
            "town-square",
            "chat.example.com",
            "ada@example.com",
            "ada.lovelace",
            "/home/ada",
        ] {
            assert!(!scrubbed.contains(private), "{private} leaked: {scrubbed}");
        }
        assert!(scrubbed.contains(r#"channel_id="abc123""#), "{scrubbed}");
        assert!(scrubbed.contains("channel=[redacted]"), "{scrubbed}");
        assert!(scrubbed.contains("[url]"), "{scrubbed}");
        assert!(scrubbed.contains("a send failed"), "{scrubbed}");
    }

    #[test]
    fn keeps_plain_lines_and_versions() {
        let line = "2026-12-08T10:00:00Z  INFO matty_app: matty starting version=0.1.0-beta.35";
        assert_eq!(scrub(line, Some("/home/ada")), line);
    }

    #[test]
    fn fills_in_the_form_fields() {
        let url = report(vec!["INFO matty_app: matty starting".into()]).issue_url();
        assert!(url.starts_with(NEW_ISSUE), "{url}");
        let pairs = query(&url);
        assert!(pairs.contains(&("template".into(), "bug.yml".into())));
        assert!(pairs.contains(&("version".into(), "0.1.0-beta.35".into())));
        let (_, diagnostics) = pairs.iter().find(|(key, _)| key == "diagnostics").unwrap();
        assert!(
            diagnostics.contains("Matty: 0.1.0-beta.35"),
            "{diagnostics}"
        );
        assert!(
            diagnostics.contains("Server: Mattermost 10.11.2"),
            "{diagnostics}"
        );
        assert!(diagnostics.contains("Last 1 log lines:"), "{diagnostics}");
        assert!(diagnostics.contains("matty starting"), "{diagnostics}");
    }

    #[test]
    fn a_long_log_keeps_its_newest_lines_within_the_limit() {
        let log: Vec<String> = (0..300)
            .map(|number| format!("INFO matty_sync: line {number:03} {}", "x".repeat(80)))
            .collect();
        let url = report(log).issue_url();
        assert!(url.len() <= MAX_URL, "{}", url.len());
        let pairs = query(&url);
        let (_, diagnostics) = pairs.iter().find(|(key, _)| key == "diagnostics").unwrap();
        assert!(diagnostics.contains("line 299"), "{diagnostics}");
        assert!(!diagnostics.contains("line 000"), "{diagnostics}");
    }

    #[test]
    fn a_crash_fills_in_the_title_and_what_happened() {
        let mut report = report(Vec::new());
        report.crash = Some("panicked at src/sidebar.rs:10:5: index out of bounds".into());
        let pairs = query(&report.issue_url());
        assert!(pairs.contains(&("title".into(), "Matty quit unexpectedly".into())));
        let (_, what) = pairs
            .iter()
            .find(|(key, _)| key == "what-happened")
            .unwrap();
        assert!(what.contains("src/sidebar.rs:10:5"), "{what}");
    }

    #[test]
    fn windows_is_named_by_its_build() {
        assert_eq!(
            windows_name("\r\nMicrosoft Windows [Version 10.0.22631.4602]\r\n").as_deref(),
            Some("Windows 11 (10.0.22631.4602)")
        );
        assert_eq!(
            windows_name("Microsoft Windows [Version 10.0.19045.5247]").as_deref(),
            Some("Windows 10 (10.0.19045.5247)")
        );
        assert_eq!(windows_name("unexpected"), None);
    }
}
