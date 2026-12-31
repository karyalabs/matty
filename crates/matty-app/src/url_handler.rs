//! Who opens `mattermost://` links on this computer (#489). The server
//! hands the SSO token to whichever app holds the scheme and never checks
//! the client token, so when the official app holds it, Matty's browser
//! sign-in never comes back. The sign-in card asks here, says so, and
//! offers to make Matty the handler. Matty never takes the scheme back
//! without the person asking.

/// The scheme the server's SSO hand-off uses.
pub const SCHEME: &str = "mattermost";

/// The name of `handler` if it is an app other than Matty: an app bundle
/// path on macOS, a desktop file id on Linux, or an open command on
/// Windows. `ours` are the strings that name Matty there, compared without
/// case.
pub fn decide(handler: Option<&str>, ours: &[&str]) -> Option<String> {
    let handler = handler
        .map(str::trim)
        .filter(|handler| !handler.is_empty())?;
    let lower = handler.to_lowercase();
    if ours
        .iter()
        .filter(|ours| !ours.is_empty())
        .any(|ours| lower.contains(&ours.to_lowercase()))
    {
        return None;
    }
    Some(app_name(handler))
}

/// The name to show for `handler`: its file name without the folder,
/// the extension, or a command's arguments.
fn app_name(handler: &str) -> String {
    let path = match handler.strip_prefix('"') {
        Some(quoted) => quoted.split('"').next().unwrap_or(quoted),
        // A bundle's path on macOS, which comes without arguments.
        None if handler.starts_with('/') => handler,
        None => handler.split_whitespace().next().unwrap_or(handler),
    };
    let file = path
        .trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(path);
    let name = [".app", ".desktop", ".exe"]
        .iter()
        .find_map(|extension| {
            file.len()
                .checked_sub(extension.len())
                .filter(|&at| {
                    file.get(at..)
                        .is_some_and(|end| end.eq_ignore_ascii_case(extension))
                })
                .map(|at| &file[..at])
        })
        .unwrap_or(file);
    // Reverse-domain desktop ids, such as com.mattermost.Desktop, read by
    // their last part.
    let name = if handler.ends_with(".desktop") {
        name.rsplit('.').next().unwrap_or(name)
    } else {
        name
    };
    if name.is_empty() {
        handler.to_owned()
    } else {
        name.to_owned()
    }
}

/// Asks the system which app other than Matty holds the scheme; `None` when
/// none does or it would not say. It can start a process, so call it off
/// the main thread.
pub use platform::owner;

/// Makes Matty the handler: macOS asks with its own confirmation, Windows
/// opens Default apps for the person to choose, and Linux sets it for this
/// user. Errors are logged; the card checks again afterwards.
pub use platform::claim;

/// Makes Matty the handler of links nothing opens yet, before a sign-in
/// that comes back as one. A Matty no package installed, such as the
/// AppImage, first gets a desktop entry of its own.
#[cfg(target_os = "linux")]
pub use platform::take_free;

/// Points that desktop entry at this copy of Matty, if it has one.
#[cfg(target_os = "linux")]
pub use platform::follow_move;

/// The desktop entry that hands links to `exec`, for a copy of Matty no
/// package installed one for. The apps menu doesn't show it.
#[cfg(target_os = "linux")]
fn links_entry(exec: &str) -> String {
    let id = crate::APP_ID;
    format!(
        "[Desktop Entry]\nType=Application\nName=Matty\nComment=Opens links for a Matty that runs without a package\nExec={exec} %u\nIcon={id}\nTerminal=false\nNoDisplay=true\nMimeType=x-scheme-handler/matty;x-scheme-handler/{SCHEME};\nStartupWMClass={id}\n{OURS}\n"
    )
}

/// Marks an entry Matty wrote, so it never changes one the person made.
#[cfg(target_os = "linux")]
const OURS: &str = "X-Matty-Links=true";

#[cfg(target_os = "linux")]
fn is_ours(entry: &str) -> bool {
    entry.lines().any(|line| line == OURS)
}

/// Whether `list`, a `mimeapps.list`, makes the desktop file `id` the
/// default for `scheme` links. Read here because `xdg-mime query` leaves out
/// a default whose desktop file is gone.
#[cfg(target_os = "linux")]
fn defaults_to(list: &str, scheme: &str, id: &str) -> bool {
    let key = format!("x-scheme-handler/{scheme}");
    list.lines()
        .map(str::trim)
        .skip_while(|line| *line != "[Default Applications]")
        .skip(1)
        .take_while(|line| !line.starts_with('['))
        .filter_map(|line| line.split_once('='))
        .find(|(name, _)| name.trim() == key)
        .and_then(|(_, ids)| ids.split(';').next())
        .is_some_and(|first| first.trim() == id)
}

/// Whether `own` is to be written, next to the entry in the user's folder
/// and whether a package installed one. Matty's own entry is written again
/// when this copy moved, as a new AppImage has a new name.
#[cfg(target_os = "linux")]
fn needs_entry(users: Option<&str>, packaged: bool, own: &str) -> bool {
    match users {
        Some(entry) => is_ours(entry) && entry != own,
        None => !packaged,
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use objc2_app_kit::NSWorkspace;
    use objc2_foundation::{NSBundle, NSError, NSString, NSURL};

    use super::{SCHEME, decide};

    fn probe() -> Option<objc2::rc::Retained<NSURL>> {
        NSURL::URLWithString(&NSString::from_str(&format!("{SCHEME}://")))
    }

    pub fn owner() -> Option<String> {
        let probe = probe()?;
        let handler = NSWorkspace::sharedWorkspace()
            .URLForApplicationToOpenURL(&probe)
            .and_then(|app| app.path())
            .map(|path| path.to_string());
        let ours = NSBundle::mainBundle()
            .bundleURL()
            .path()
            .map(|path| path.to_string())
            .unwrap_or_default();
        decide(handler.as_deref(), &[&ours])
    }

    pub fn claim() {
        let app = NSBundle::mainBundle().bundleURL();
        let handler = block2::RcBlock::new(|error: *mut NSError| {
            if error.is_null() {
                tracing::info!("Matty now opens {SCHEME}:// links");
            } else {
                tracing::warn!("macOS did not make Matty the {SCHEME}:// handler");
            }
        });
        NSWorkspace::sharedWorkspace()
            .setDefaultApplicationAtURL_toOpenURLsWithScheme_completionHandler(
                &app,
                &NSString::from_str(SCHEME),
                Some(&handler),
            );
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use std::path::{Path, PathBuf};
    use std::process::Command;

    use super::{SCHEME, decide, defaults_to, is_ours, links_entry, needs_entry};

    /// The desktop file `packaging/linux` installs.
    const DESKTOP_ID: &str = "dev.karyalabs.Matty.desktop";

    /// The desktop file up to 1.7.0, before the Linux app id changed.
    /// Packages no longer install it, so a default naming it opens nothing.
    const OLD_DESKTOP_ID: &str = "dev.arya.matty.desktop";

    fn mime(scheme: &str) -> String {
        format!("x-scheme-handler/{scheme}")
    }

    /// The desktop file that opens `scheme` links, if any does.
    fn handler(scheme: &str) -> Option<String> {
        Command::new("xdg-mime")
            .args(["query", "default", &mime(scheme)])
            .output()
            .ok()
            .filter(|out| out.status.success())
            .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
            .filter(|handler| !handler.is_empty())
    }

    pub fn owner() -> Option<String> {
        decide(handler(SCHEME).as_deref(), &[DESKTOP_ID])
    }

    fn users_entry() -> Option<PathBuf> {
        Some(dirs::data_dir()?.join("applications").join(DESKTOP_ID))
    }

    fn packaged(id: &str) -> bool {
        std::env::var("XDG_DATA_DIRS")
            .ok()
            .filter(|dirs| !dirs.is_empty())
            .unwrap_or_else(|| "/usr/local/share:/usr/share".to_owned())
            .split(':')
            .any(|dir| Path::new(dir).join("applications").join(id).exists())
    }

    /// Writes this copy's entry where Matty has none, as for an AppImage.
    fn install() -> std::io::Result<()> {
        // A debug build must not take links from the Matty in use.
        if cfg!(debug_assertions) || !crate::login_item::is_supported() {
            return Ok(());
        }
        let Some(path) = users_entry() else {
            return Ok(());
        };
        let own = links_entry(&crate::login_item::this_exec()?);
        let packaged = packaged(DESKTOP_ID);
        let users = match std::fs::read_to_string(&path) {
            Ok(entry) => Some(entry),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(error),
        };
        if packaged && users.as_deref().is_some_and(is_ours) {
            // A package brought an entry since, which this one would hide.
            std::fs::remove_file(&path)?;
        } else if needs_entry(users.as_deref(), packaged, &own) {
            if let Some(folder) = path.parent() {
                std::fs::create_dir_all(folder)?;
            }
            std::fs::write(&path, own)?;
            tracing::info!(path = %path.display(), "added a desktop entry for links");
        }
        Ok(())
    }

    fn installed() {
        if let Err(error) = install() {
            tracing::warn!(%error, "could not add a desktop entry for links");
        }
    }

    pub fn follow_move() {
        // A debug build must not take links from the Matty in use.
        if !cfg!(debug_assertions) {
            follow_rename();
        }
        if users_entry().is_some_and(|path| path.exists()) {
            installed();
        }
    }

    /// Moves what an earlier Matty set under its old app id to the new one:
    /// the desktop entry it wrote, and being the default for links.
    fn follow_rename() {
        let (Some(old), Some(new)) = (
            dirs::data_dir().map(|dir| dir.join("applications").join(OLD_DESKTOP_ID)),
            users_entry(),
        ) else {
            return;
        };
        let ours = std::fs::read_to_string(&old).is_ok_and(|entry| is_ours(&entry));
        if ours {
            installed();
        }
        if !new.exists() && !packaged(DESKTOP_ID) {
            return;
        }
        if ours && let Err(error) = std::fs::remove_file(&old) {
            tracing::warn!(%error, "could not remove the old desktop entry for links");
        }
        // An entry the person wrote, or an older Matty's package, still works.
        if old.exists() || packaged(OLD_DESKTOP_ID) {
            return;
        }
        let list = dirs::config_dir()
            .and_then(|dir| std::fs::read_to_string(dir.join("mimeapps.list")).ok())
            .unwrap_or_default();
        for scheme in [SCHEME, "matty"] {
            if defaults_to(&list, scheme, OLD_DESKTOP_ID) {
                set(scheme);
            }
        }
    }

    pub fn take_free() {
        if cfg!(debug_assertions) {
            return;
        }
        // Asked before the entry is there: xdg-mime finds it by itself, but
        // GNOME goes by what is set.
        let free: Vec<_> = [SCHEME, "matty"]
            .into_iter()
            .filter(|scheme| handler(scheme).is_none())
            .collect();
        installed();
        for scheme in free {
            set(scheme);
        }
    }

    pub fn claim() {
        installed();
        set(SCHEME);
    }

    fn set(scheme: &str) {
        match Command::new("xdg-mime")
            .args(["default", DESKTOP_ID, &mime(scheme)])
            .status()
        {
            Ok(status) if status.success() => tracing::info!("Matty now opens {scheme}:// links"),
            other => tracing::warn!(
                ?other,
                "xdg-mime did not make Matty the {scheme}:// handler"
            ),
        }
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use std::os::windows::process::CommandExt as _;
    use std::process::Command;

    use windows::Win32::System::Threading::CREATE_NO_WINDOW;

    use super::{SCHEME, decide};

    /// The open command registered for the scheme; HKCR merges the user's
    /// registration over the machine's.
    pub fn owner() -> Option<String> {
        let key = format!(r"HKCR\{SCHEME}\shell\open\command");
        let handler = Command::new("reg")
            .creation_flags(CREATE_NO_WINDOW.0)
            .args(["query", &key, "/ve"])
            .output()
            .ok()
            .filter(|out| out.status.success())
            .and_then(|out| {
                String::from_utf8_lossy(&out.stdout)
                    .lines()
                    .find_map(|line| {
                        line.split_once("REG_SZ")
                            .map(|(_, value)| value.trim().to_owned())
                    })
            });
        let ours = std::env::current_exe()
            .map(|exe| exe.display().to_string())
            .unwrap_or_default();
        decide(handler.as_deref(), &[&ours])
    }

    /// Windows lets only the person change a protocol's default, so this
    /// opens Default apps.
    pub fn claim() {
        if let Err(error) = Command::new("explorer")
            .arg("ms-settings:defaultapps")
            .spawn()
        {
            tracing::warn!(%error, "could not open Default apps");
        }
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
mod platform {
    pub fn owner() -> Option<String> {
        None
    }

    pub fn claim() {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_handler_is_nobody() {
        assert_eq!(decide(None, &["dev.karyalabs.Matty.desktop"]), None);
        assert_eq!(decide(Some("  \n"), &["dev.karyalabs.Matty.desktop"]), None);
    }

    #[test]
    fn matty_holding_the_scheme_needs_no_notice() {
        assert_eq!(
            decide(
                Some("dev.karyalabs.Matty.desktop\n"),
                &["dev.karyalabs.Matty.desktop"]
            ),
            None
        );
        assert_eq!(
            decide(
                Some("/Applications/Matty.app"),
                &["/Applications/Matty.app"]
            ),
            None
        );
        assert_eq!(
            decide(
                Some(r#""C:\Users\ada\AppData\Local\Matty\matty.exe" "%1""#),
                &[r"c:\users\ada\appdata\local\matty\matty.exe"],
            ),
            None
        );
    }

    #[test]
    fn another_app_is_named_from_its_path() {
        assert_eq!(
            decide(
                Some("/Applications/Mattermost.app"),
                &["/Applications/Matty.app"]
            ),
            Some("Mattermost".into())
        );
        assert_eq!(
            decide(
                Some("Mattermost.desktop\n"),
                &["dev.karyalabs.Matty.desktop"]
            ),
            Some("Mattermost".into())
        );
        assert_eq!(
            decide(
                Some("com.mattermost.Desktop.desktop"),
                &["dev.karyalabs.Matty.desktop"]
            ),
            Some("Desktop".into())
        );
        assert_eq!(
            decide(
                Some(r#""C:\Program Files\Mattermost\Mattermost.exe" -- "%1""#),
                &[r"C:\Matty\matty.exe"],
            ),
            Some("Mattermost".into())
        );
    }

    #[test]
    fn an_app_with_spaces_in_its_path_keeps_its_name() {
        for (handler, name) in [
            ("/Users/ada/My Apps/Mattermost.app", "Mattermost"),
            ("/Applications/Mattermost Beta.app", "Mattermost Beta"),
        ] {
            assert_eq!(
                decide(Some(handler), &["/Applications/Matty.app"]),
                Some(name.into())
            );
        }
    }

    #[test]
    fn a_file_name_in_another_script_is_read_whole() {
        assert_eq!(
            decide(
                Some(r#""C:\Apps\チャット.exe" "%1""#),
                &[r"C:\Matty\matty.exe"]
            ),
            Some("チャット".into())
        );
    }

    #[test]
    fn an_unknown_matty_path_does_not_match_everything() {
        // A failed lookup of Matty's own path must not make every handler
        // look like Matty.
        assert_eq!(
            decide(Some("/Applications/Mattermost.app"), &[""]),
            Some("Mattermost".into())
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn only_a_matty_without_a_package_writes_its_own_entry() {
        let own = links_entry("/apps/Matty-2.AppImage");
        assert!(own.contains("Exec=/apps/Matty-2.AppImage %u\n"));
        assert!(needs_entry(None, false, &own));
        assert!(!needs_entry(None, true, &own));
        // Its own is kept up to date; one the person wrote is left alone.
        assert!(!needs_entry(Some(&own), false, &own));
        let older = links_entry("/apps/Matty-1.AppImage");
        assert!(needs_entry(Some(&older), false, &own));
        assert!(!needs_entry(
            Some("[Desktop Entry]\nExec=matty %u\n"),
            false,
            &own
        ));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn only_a_default_under_the_old_app_id_is_moved() {
        let old = "dev.arya.matty.desktop";
        let list = |value: &str| {
            format!(
                "[Added Associations]\nx-scheme-handler/mattermost={old};\n\n[Default Applications]\ntext/html=firefox.desktop\nx-scheme-handler/mattermost={value}\n"
            )
        };
        assert!(defaults_to(&list(old), SCHEME, old));
        assert!(defaults_to(
            &list(&format!("{old};other.desktop;")),
            SCHEME,
            old
        ));
        assert!(!defaults_to(&list("Mattermost.desktop"), SCHEME, old));
        assert!(!defaults_to(
            &list(&format!("Mattermost.desktop;{old}")),
            SCHEME,
            old
        ));
        assert!(!defaults_to(&list(old), "matty", old));
        assert!(!defaults_to("", SCHEME, old));
    }
}
