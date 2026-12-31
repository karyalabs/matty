//! Open at login (#215, #216): the Preferences switch registers Matty
//! with the system so it starts when the person signs in. On macOS it is a
//! LaunchAgent, on Linux an XDG autostart entry, and on Windows the
//! current user's Run key. Each one names this copy of Matty, so it is
//! written again at every launch while the switch is on, which follows
//! the app when it moves.

use std::path::Path;

/// The LaunchAgent label and file name on macOS.
const LABEL: &str = "dev.arya.matty";

/// The autostart file name and icon on Linux, the app id.
const LINUX_ID: &str = crate::APP_ID;

/// What the login item passes, so the launch knows it came at login and
/// may start minimized.
pub const AT_LOGIN: &str = "--at-login";

/// The LaunchAgent that starts `exe` at login.
pub fn launch_agent(exe: &Path) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>Label</key>
	<string>{LABEL}</string>
	<key>ProgramArguments</key>
	<array>
		<string>{}</string>
		<string>{AT_LOGIN}</string>
	</array>
	<key>RunAtLoad</key>
	<true/>
	<key>ProcessType</key>
	<string>Interactive</string>
</dict>
</plist>
"#,
        xml_escape(&exe.display().to_string())
    )
}

/// The XDG autostart entry that runs `exec` at login.
pub fn autostart_entry(exec: &str) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nName=Matty\nComment=Start Matty when you sign in\nExec={exec} {AT_LOGIN}\nIcon={LINUX_ID}\nTerminal=false\nX-GNOME-Autostart-enabled=true\n"
    )
}

/// The Linux command that starts this copy: the Flatpak, the AppImage
/// file (not its mount point), or the binary, quoted as the desktop entry
/// spec asks.
pub fn linux_exec(flatpak_id: Option<&str>, appimage: Option<&str>, exe: &Path) -> String {
    if let Some(id) = flatpak_id.filter(|id| !id.is_empty()) {
        return format!("flatpak run {id}");
    }
    let path = appimage
        .filter(|path| !path.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| exe.display().to_string());
    desktop_quote(&path)
}

/// [`linux_exec`] of the copy that runs now.
#[cfg(target_os = "linux")]
pub fn this_exec() -> std::io::Result<String> {
    Ok(linux_exec(
        std::env::var("FLATPAK_ID").ok().as_deref(),
        std::env::var("APPIMAGE").ok().as_deref(),
        &std::env::current_exe()?,
    ))
}

/// Whether Matty can register itself here. A Flatpak cannot: the desktop
/// does not read the autostart folder inside its sandbox.
pub fn is_supported() -> bool {
    std::env::var_os("FLATPAK_ID").is_none_or(|id| id.is_empty())
}

/// Whether `exe` runs from somewhere it won't be at the next login: a
/// mounted disk image or macOS's translocated copy of a quarantined app.
pub fn is_transient(exe: &Path) -> bool {
    let path = exe.display().to_string();
    path.starts_with("/Volumes/") || path.contains("/AppTranslocation/")
}

fn xml_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn desktop_quote(path: &str) -> String {
    let quoted = if path
        .chars()
        .any(|c| c.is_whitespace() || "\"'\\$`".contains(c))
    {
        let escaped = path
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('$', "\\$")
            .replace('`', "\\`");
        // The file's own escapes are read before the quotes, and take half
        // the backslashes.
        format!("\"{}\"", escaped.replace('\\', "\\\\"))
    } else {
        path.to_owned()
    };
    // A lone % starts a field code.
    quoted.replace('%', "%%")
}

/// Registers or removes the login item. It writes files or starts `reg`,
/// so call it off the main thread. Failures are logged.
pub fn apply(enabled: bool) {
    let result = platform::apply(enabled);
    match result {
        Ok(()) => tracing::info!(enabled, "open at login updated"),
        Err(error) => tracing::warn!(enabled, %error, "could not update open at login"),
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use std::io;

    use super::{LABEL, is_transient, launch_agent};

    pub fn apply(enabled: bool) -> io::Result<()> {
        let home = dirs::home_dir().ok_or_else(|| io::Error::other("no home folder"))?;
        let dir = home.join("Library/LaunchAgents");
        let plist = dir.join(format!("{LABEL}.plist"));
        if !enabled {
            return remove(&plist);
        }
        let exe = std::env::current_exe()?;
        if is_transient(&exe) {
            return Err(io::Error::other(
                "Matty is running from a disk image; move it to Applications first",
            ));
        }
        std::fs::create_dir_all(&dir)?;
        std::fs::write(&plist, launch_agent(&exe))
    }

    fn remove(path: &std::path::Path) -> io::Result<()> {
        match std::fs::remove_file(path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            other => other,
        }
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use std::io;

    use super::{LINUX_ID, autostart_entry, this_exec};

    /// The autostart file releases before the Linux app id changed wrote.
    const OLD_LINUX_ID: &str = "dev.arya.matty";

    pub fn apply(enabled: bool) -> io::Result<()> {
        let dir = dirs::config_dir()
            .ok_or_else(|| io::Error::other("no config folder"))?
            .join("autostart");
        // An entry under the old id would start a second copy at login.
        remove(&dir.join(format!("{OLD_LINUX_ID}.desktop")))?;
        let entry = dir.join(format!("{LINUX_ID}.desktop"));
        if !enabled {
            return remove(&entry);
        }
        let exec = this_exec()?;
        std::fs::create_dir_all(&dir)?;
        std::fs::write(&entry, autostart_entry(&exec))
    }

    fn remove(path: &std::path::Path) -> io::Result<()> {
        match std::fs::remove_file(path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            other => other,
        }
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use std::io;
    use std::os::windows::process::CommandExt as _;
    use std::process::Command;

    use windows::Win32::System::Threading::CREATE_NO_WINDOW;

    const RUN: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    const VALUE: &str = "Matty";

    pub fn apply(enabled: bool) -> io::Result<()> {
        let mut reg = Command::new("reg");
        reg.creation_flags(CREATE_NO_WINDOW.0);
        if enabled {
            let exe = std::env::current_exe()?;
            reg.args(["add", RUN, "/v", VALUE, "/t", "REG_SZ", "/f", "/d"])
                .arg(format!("\"{}\" {}", exe.display(), super::AT_LOGIN));
        } else {
            reg.args(["delete", RUN, "/v", VALUE, "/f"]);
        }
        let status = reg.output()?.status;
        // Deleting a value that was never written fails too, which is fine.
        if status.success() || !enabled {
            Ok(())
        } else {
            Err(io::Error::other(format!("reg exited with {status}")))
        }
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
mod platform {
    pub fn apply(_enabled: bool) -> std::io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn the_launch_agent_runs_this_copy_at_load() {
        let plist = launch_agent(Path::new(
            "/Applications/Matty & Co.app/Contents/MacOS/matty",
        ));
        assert!(plist.contains("<string>dev.arya.matty</string>"));
        assert!(
            plist
                .contains("<string>/Applications/Matty &amp; Co.app/Contents/MacOS/matty</string>")
        );
        assert!(plist.contains("<string>--at-login</string>"));
        assert!(plist.contains("<key>RunAtLoad</key>\n\t<true/>"));
    }

    #[test]
    fn the_autostart_entry_names_the_command() {
        let entry = autostart_entry("/usr/bin/matty");
        assert!(entry.starts_with("[Desktop Entry]\n"));
        assert!(entry.contains("\nExec=/usr/bin/matty --at-login\n"));
        assert!(entry.contains("\nX-GNOME-Autostart-enabled=true\n"));
    }

    #[test]
    fn linux_starts_the_flatpak_then_the_appimage_then_the_binary() {
        let exe = Path::new("/tmp/.mount_Matty/usr/bin/matty");
        assert_eq!(
            linux_exec(Some("dev.karyalabs.Matty"), Some("/x.AppImage"), exe),
            "flatpak run dev.karyalabs.Matty"
        );
        assert_eq!(
            linux_exec(None, Some("/home/ada/Apps/Matty.AppImage"), exe),
            "/home/ada/Apps/Matty.AppImage"
        );
        assert_eq!(
            linux_exec(Some(""), None, Path::new("/usr/bin/matty")),
            "/usr/bin/matty"
        );
    }

    #[test]
    fn linux_quotes_a_path_with_spaces() {
        assert_eq!(
            linux_exec(
                None,
                Some("/home/ada/My Apps/Matty $1.AppImage"),
                Path::new("/x")
            ),
            r#""/home/ada/My Apps/Matty \\$1.AppImage""#
        );
        assert_eq!(
            linux_exec(None, Some(r"/home/ada/a\b/50%.AppImage"), Path::new("/x")),
            r#""/home/ada/a\\\\b/50%%.AppImage""#
        );
    }

    #[test]
    fn a_disk_image_or_translocated_copy_is_not_registered() {
        assert!(is_transient(Path::new(
            "/Volumes/Matty/Matty.app/Contents/MacOS/matty"
        )));
        assert!(is_transient(Path::new(
            "/private/var/folders/x/AppTranslocation/ABC/d/Matty.app/Contents/MacOS/matty"
        )));
        assert!(!is_transient(Path::new(
            "/Applications/Matty.app/Contents/MacOS/matty"
        )));
    }
}
