//! Putting a downloaded update in place and starting it.
//!
//! On macOS the archive is a zip of `Matty.app`. [`stage`] unpacks it with
//! `ditto` next to the download and checks its code signature;
//! [`install_and_relaunch`] swaps it for the running bundle and starts it
//! once this process has quit.
//!
//! On Windows the archive is the MSI, whose SHA-256 the signed manifest
//! names. [`install_and_relaunch`] starts a hidden PowerShell that waits for
//! this process to quit, runs the MSI with `msiexec /passive` (a progress bar
//! and no questions) and starts the installed `matty.exe` again. Only an MSI
//! install updates itself: the portable zip has nothing to upgrade.
//!
//! Linux packages update through their package managers, so both refuse
//! there.

use std::path::{Path, PathBuf};

use crate::UpdateError;

/// The environment variable that tells the Matty started after a failed
/// install on Windows the installer's exit code.
pub const FAILED: &str = "MATTY_UPDATE_FAILED";

/// What an update replaces: on macOS the `.app` bundle this process runs
/// from, on Windows `matty.exe` where the MSI installed it. `None` for a
/// binary anywhere else (a `cargo run` build, the portable zip), which has
/// nothing to replace.
pub fn current_bundle() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    if cfg!(target_os = "macos") {
        bundle_of(&exe.canonicalize().ok()?)
    } else if cfg!(target_os = "windows") {
        let programs = dirs::data_local_dir()?.join("Programs");
        msi_installed(&exe, &programs).then_some(exe)
    } else {
        None
    }
}

/// Whether `exe` is the MSI's `Programs\Matty\matty.exe` under `programs`
/// (`%LOCALAPPDATA%\Programs`). Windows paths compare without case.
fn msi_installed(exe: &Path, programs: &Path) -> bool {
    let normal = |path: &Path| path.to_string_lossy().replace('/', "\\");
    let expected = normal(&programs.join("Matty").join("matty.exe"));
    normal(exe).eq_ignore_ascii_case(&expected)
}

/// The bundle that holds `exe` at `Name.app/Contents/MacOS/exe`.
fn bundle_of(exe: &Path) -> Option<PathBuf> {
    let macos = exe.parent()?;
    let contents = macos.parent()?;
    let bundle = contents.parent()?;
    (macos.file_name()? == "MacOS"
        && contents.file_name()? == "Contents"
        && bundle.extension()? == "app")
        .then(|| bundle.to_path_buf())
}

/// Unpacks `archive` into a fresh folder beside it and returns the
/// `Matty.app` inside, once `codesign` accepts it.
#[cfg(target_os = "macos")]
pub fn stage(archive: &Path) -> Result<PathBuf, UpdateError> {
    use std::process::Command;

    let dir = archive.with_extension("staged");
    if dir.exists() {
        std::fs::remove_dir_all(&dir)?;
    }
    std::fs::create_dir_all(&dir)?;
    run(Command::new("/usr/bin/ditto")
        .args(["-x", "-k"])
        .arg(archive)
        .arg(&dir))?;
    let app = dir.join("Matty.app");
    if !app.join("Contents/MacOS/matty").is_file() {
        return Err(UpdateError::Malformed(
            "the archive holds no Matty.app".into(),
        ));
    }
    run(Command::new("/usr/bin/codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(&app))?;
    Ok(app)
}

/// The MSI installs as it is: the manifest's checksum already vouched for
/// it, so staging only checks that it is one.
#[cfg(target_os = "windows")]
pub fn stage(archive: &Path) -> Result<PathBuf, UpdateError> {
    use std::io::Read as _;

    // Every MSI is an OLE compound file, which starts with these bytes.
    const COMPOUND_FILE: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
    let mut magic = [0u8; 8];
    std::fs::File::open(archive)?.read_exact(&mut magic)?;
    if magic != COMPOUND_FILE {
        return Err(UpdateError::Malformed("the download is not an MSI".into()));
    }
    Ok(archive.to_path_buf())
}

/// Not on this platform.
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub fn stage(_archive: &Path) -> Result<PathBuf, UpdateError> {
    Err(UpdateError::Unsupported(
        "updates install on macOS and Windows only",
    ))
}

/// Deletes the updates before this one from `dir`, the updates folder. It
/// leaves `staged` and the archive it was unpacked from, which the next start
/// needs if this one ends without a restart to update.
pub fn keep_only(staged: &Path, dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for path in entries.flatten().map(|entry| entry.path()) {
        if staged.starts_with(&path) || staged.starts_with(path.with_extension("staged")) {
            continue;
        }
        let removed = if path.is_dir() {
            std::fs::remove_dir_all(&path)
        } else {
            std::fs::remove_file(&path)
        };
        if let Err(error) = removed {
            tracing::warn!(%error, "an old update could not be deleted");
        }
    }
}

/// Deletes `dir`, the updates folder, once nothing in it is newer than this
/// build, such as after the update it held.
pub fn clear(dir: &Path) {
    if let Err(error) = std::fs::remove_dir_all(dir)
        && error.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!(%error, "an old update could not be deleted");
    }
}

/// Moves `staged` over `bundle`, keeping the old bundle until the new one is
/// in place, then starts a shell that opens the new bundle once this
/// process exits. The caller quits the app next.
#[cfg(target_os = "macos")]
pub fn install_and_relaunch(staged: &Path, bundle: &Path) -> Result<(), UpdateError> {
    use std::process::Command;

    let parent = bundle
        .parent()
        .ok_or(UpdateError::Unsupported("the app has no parent folder"))?;
    let old = parent.join(format!(".Matty-old-{}.app", std::process::id()));
    // The running process keeps its open files when its bundle moves.
    std::fs::rename(bundle, &old)?;
    let moved = std::fs::rename(staged, bundle).or_else(|_| {
        // Another volume: copy instead.
        run(Command::new("/usr/bin/ditto").arg(staged).arg(bundle))
            .map_err(|error| std::io::Error::other(error.to_string()))
    });
    if let Err(error) = moved {
        let _ = std::fs::remove_dir_all(bundle);
        let _ = std::fs::rename(&old, bundle);
        return Err(error.into());
    }
    let _ = std::fs::remove_dir_all(&old);
    if let Some(unpacked) = staged.parent() {
        let _ = std::fs::remove_file(unpacked.with_extension("zip"));
    }
    Command::new("/bin/sh")
        .arg("-c")
        .arg(r#"while kill -0 "$1" 2>/dev/null; do sleep 0.2; done; exec /usr/bin/open "$2""#)
        .arg("matty-relaunch")
        .arg(std::process::id().to_string())
        .arg(bundle)
        .spawn()?;
    Ok(())
}

/// Starts a hidden PowerShell that waits for this process to exit, runs the
/// MSI at `staged` over the install and starts `exe` again, with the MSI's
/// exit code in [`FAILED`] when it did not install. The caller quits the app
/// next. The paths travel in environment variables, so no quoting can break
/// them.
#[cfg(target_os = "windows")]
pub fn install_and_relaunch(staged: &Path, exe: &Path) -> Result<(), UpdateError> {
    use std::os::windows::process::CommandExt as _;
    use std::process::Command;

    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let script = concat!(
        "Wait-Process -Id $env:MATTY_UPDATE_PID -ErrorAction SilentlyContinue; ",
        "$msi = Start-Process -FilePath msiexec.exe -Wait -PassThru -ArgumentList ",
        "('/i \"' + $env:MATTY_UPDATE_MSI + '\" /passive /norestart'); ",
        // Emptied first: this process may carry an earlier failure's.
        "$env:MATTY_UPDATE_FAILED = ''; ",
        "if ($msi.ExitCode -ne 0 -and $msi.ExitCode -ne 3010) { ",
        "$env:MATTY_UPDATE_FAILED = $msi.ExitCode }; ",
        "Start-Process -FilePath $env:MATTY_UPDATE_EXE",
    );
    Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-WindowStyle",
            "Hidden",
            "-Command",
            script,
        ])
        .env("MATTY_UPDATE_PID", std::process::id().to_string())
        .env("MATTY_UPDATE_MSI", staged)
        .env("MATTY_UPDATE_EXE", exe)
        .creation_flags(CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW)
        .spawn()?;
    Ok(())
}

/// Not on this platform.
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub fn install_and_relaunch(_staged: &Path, _bundle: &Path) -> Result<(), UpdateError> {
    Err(UpdateError::Unsupported(
        "updates install on macOS and Windows only",
    ))
}

#[cfg(target_os = "macos")]
fn run(command: &mut std::process::Command) -> Result<(), UpdateError> {
    let output = command.output()?;
    if output.status.success() {
        Ok(())
    } else {
        Err(UpdateError::Malformed(format!(
            "{:?} failed: {}",
            command.get_program(),
            String::from_utf8_lossy(&output.stderr).trim()
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bundle_is_three_folders_up_from_the_binary() {
        assert_eq!(
            bundle_of(Path::new("/Applications/Matty.app/Contents/MacOS/matty")),
            Some(PathBuf::from("/Applications/Matty.app"))
        );
        assert_eq!(
            bundle_of(Path::new("/home/me/matty/target/debug/matty")),
            None
        );
        assert_eq!(bundle_of(Path::new("/matty")), None);
    }

    #[test]
    fn only_the_msi_install_updates_itself_on_windows() {
        let programs = Path::new(r"C:\Users\ada\AppData\Local\Programs");
        assert!(msi_installed(
            Path::new(r"C:\Users\ada\AppData\Local\Programs\Matty\matty.exe"),
            programs
        ));
        assert!(msi_installed(
            Path::new(r"C:\Users\ada\AppData\Local\Programs\Matty\MATTY.EXE"),
            programs
        ));
        assert!(!msi_installed(
            Path::new(r"C:\Users\ada\Downloads\matty.exe"),
            programs
        ));
    }

    #[test]
    fn only_the_staged_update_stays_in_the_updates_folder() {
        let dir = tempfile::tempdir().unwrap();
        let updates = dir.path();
        let left = || {
            let mut names: Vec<_> = std::fs::read_dir(updates)
                .unwrap()
                .map(|entry| entry.unwrap().file_name().into_string().unwrap())
                .collect();
            names.sort();
            names
        };
        // macOS: the unpacked bundle and the zip it came from.
        let app = updates.join("Matty-1.2.0.staged/Matty.app");
        std::fs::create_dir_all(&app).unwrap();
        std::fs::create_dir_all(updates.join("Matty-1.1.0.staged/Matty.app")).unwrap();
        for name in ["Matty-1.1.0.zip", "Matty-1.2.0.zip", "Matty-1.2.0.zip.part"] {
            std::fs::write(updates.join(name), b"zip").unwrap();
        }
        keep_only(&app, updates);
        assert_eq!(left(), ["Matty-1.2.0.staged", "Matty-1.2.0.zip"]);
        assert!(app.is_dir());
        // Windows: the MSI installs as it is.
        let msi = updates.join("Matty-1.3.0.msi");
        std::fs::write(&msi, b"msi").unwrap();
        keep_only(&msi, updates);
        assert_eq!(left(), ["Matty-1.3.0.msi"]);
        // Installed: nothing is left, and clearing again is fine.
        clear(updates);
        assert!(!updates.exists());
        clear(updates);
    }
}
