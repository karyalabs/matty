//! Saving a post's file to the user's download folder (PLAN §4.6 Files).

#[cfg(not(target_family = "wasm"))]
use std::io::Write as _;
use std::path::{Path, PathBuf};

use matty_api::Client;
use tokio::sync::mpsc::UnboundedSender;

use crate::change::{ChangeSet, DownloadState};
use crate::load::Loaded;

/// Fetches `file_id` into `folder` as it arrives, reporting progress, then
/// gives it a name of its own and reports where as [`ChangeSet::Download`].
pub(crate) async fn download(
    client: Client,
    file_id: String,
    folder: PathBuf,
    name: String,
    results: UnboundedSender<Loaded>,
) {
    #[cfg(target_family = "wasm")]
    let state = {
        let _ = folder;
        match client.whole_file(&file_id).await {
            Ok(matty_api::Fetched::Fresh { bytes, .. }) => {
                match crate::web::save_download(&name, &bytes) {
                    Ok(()) => DownloadState::Done(PathBuf::from(name)),
                    Err(error) => DownloadState::Failed(error),
                }
            }
            Ok(matty_api::Fetched::NotModified) => {
                DownloadState::Failed("The server sent nothing.".into())
            }
            Err(error) => DownloadState::Failed(refused(error)),
        }
    };
    #[cfg(not(target_family = "wasm"))]
    let state = match save(&client, &file_id, &folder, &name, &results).await {
        Ok(path) => DownloadState::Done(path),
        Err(error) => DownloadState::Failed(error),
    };
    let _ = results.send(Loaded::change(ChangeSet::Download { file_id, state }));
}

/// Why a download failed, for the user; the whole error goes to the log.
fn refused(error: matty_api::ApiError) -> String {
    tracing::warn!(%error, "a download failed");
    error.user_reason()
}

/// The same for a folder or file that could not be written.
#[cfg(not(target_family = "wasm"))]
fn on_disk(error: std::io::Error) -> String {
    refused(matty_api::ApiError::Io(error.to_string()))
}

/// The partial files being written now. Any other was left by a run that
/// ended in the middle of its download, and is replaced.
#[cfg(not(target_family = "wasm"))]
static WRITING: std::sync::Mutex<std::collections::BTreeSet<PathBuf>> =
    std::sync::Mutex::new(std::collections::BTreeSet::new());

/// A partial file's place in [`WRITING`] until its download ends, however
/// it ends.
#[cfg(not(target_family = "wasm"))]
struct Writing(PathBuf);

#[cfg(not(target_family = "wasm"))]
impl Writing {
    fn start(partial: &Path) -> Option<Self> {
        let mut writing = WRITING.lock().unwrap_or_else(|error| error.into_inner());
        writing
            .insert(partial.to_owned())
            .then(|| Self(partial.to_owned()))
    }
}

#[cfg(not(target_family = "wasm"))]
impl Drop for Writing {
    fn drop(&mut self) {
        let mut writing = WRITING.lock().unwrap_or_else(|error| error.into_inner());
        writing.remove(&self.0);
    }
}

/// Writes the body beside its final name and renames once it is whole, so
/// a half-written file never sits under it; the partial file goes on
/// failure.
#[cfg(not(target_family = "wasm"))]
async fn save(
    client: &Client,
    file_id: &str,
    folder: &Path,
    name: &str,
    results: &UnboundedSender<Loaded>,
) -> Result<PathBuf, String> {
    std::fs::create_dir_all(folder).map_err(on_disk)?;
    let partial = folder.join(format!(".{file_id}.partial"));
    let _writing = Writing::start(&partial).ok_or("It is already downloading.")?;
    let _ = std::fs::remove_file(&partial);
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&partial)
        .map_err(on_disk)?;
    let mut reported = None;
    let fetched = client
        .download_file(file_id, |bytes, received, total| {
            // Local writes are small and quick next to the network's pace.
            file.write_all(bytes)?;
            let step = progress_step(received, total);
            if reported != Some(step) {
                reported = Some(step);
                let _ = results.send(Loaded::change(ChangeSet::Download {
                    file_id: file_id.to_owned(),
                    state: DownloadState::Progress { received, total },
                }));
            }
            Ok(())
        })
        .await
        .map_err(refused)
        .and_then(|_| file.sync_all().map_err(on_disk));
    drop(file);
    let finished = fetched.and_then(|()| {
        let path = unique_path(folder, name);
        std::fs::rename(&partial, &path).map_err(on_disk)?;
        Ok(path)
    });
    if finished.is_err() {
        let _ = std::fs::remove_file(&partial);
    }
    finished
}

/// Which report a download at `received` of `total` bytes belongs to: one
/// per percent, or per megabyte when the size is unknown, so the screen is
/// not redrawn for every packet.
#[cfg(not(target_family = "wasm"))]
fn progress_step(received: u64, total: Option<u64>) -> u64 {
    match total {
        Some(total) if total > 0 => received.saturating_mul(100) / total,
        _ => received / (1024 * 1024),
    }
}

/// `folder/name`, or `name (1).ext` and up when that is taken. Only the
/// name's last component counts, so a server name never leaves `folder`.
#[cfg_attr(target_family = "wasm", allow(dead_code))]
pub(crate) fn unique_path(folder: &Path, name: &str) -> PathBuf {
    let name = Path::new(name)
        .file_name()
        .map(|name| storable(&name.to_string_lossy()))
        .filter(|name| !name.is_empty() && !name.starts_with('.'))
        .unwrap_or_else(|| "file".to_owned());
    let path = folder.join(&name);
    if !path.exists() {
        return path;
    }
    let file = Path::new(&name);
    let stem = file
        .file_stem()
        .map_or_else(|| name.clone(), |stem| stem.to_string_lossy().into_owned());
    let extension = file
        .extension()
        .map(|extension| format!(".{}", extension.to_string_lossy()))
        .unwrap_or_default();
    (1..)
        .map(|n| folder.join(format!("{stem} ({n}){extension}")))
        .find(|path| !path.exists())
        .unwrap_or(path)
}

/// The longest name a saved file gets, in bytes: most disks take 255, and
/// a number may still follow.
#[cfg_attr(target_family = "wasm", allow(dead_code))]
const MAX_NAME: usize = 240;

/// `name` as a disk takes it: without control characters, which no name may
/// hold or which break a line where it is listed, and cut to [`MAX_NAME`]
/// before its extension. Without this the whole file arrived and could not
/// be given its name.
#[cfg_attr(target_family = "wasm", allow(dead_code))]
fn storable(name: &str) -> String {
    let name: String = name.chars().filter(|c| !c.is_control()).collect();
    #[cfg(windows)]
    let name = windows_name(&name);
    if name.len() <= MAX_NAME {
        return name;
    }
    // An extension is short; anything longer is part of the name.
    let extension = match name.rfind('.') {
        Some(dot) if dot > 0 && name.len() - dot <= 16 => &name[dot..],
        _ => "",
    };
    let mut end = MAX_NAME - extension.len();
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}{extension}", &name[..end])
}

/// `name` as Windows takes it. There a name may not hold `<>:"/\|?*` (a
/// colon would write to a stream beside another file), end in a dot or a
/// space, or be a device's, such as `CON` or `NUL.txt`: the whole file
/// arrived and could not be given its name. Other systems take all of these.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
fn windows_name(name: &str) -> String {
    const DEVICES: [&str; 4] = ["CON", "PRN", "AUX", "NUL"];
    let name: String = name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c => c,
        })
        .collect();
    let name = name.trim_end_matches(['.', ' ']);
    // A device is one with any extension, and with spaces before it.
    let stem = name.split('.').next().unwrap_or(name).trim_end();
    let numbered = |device: &str| {
        stem.len() == 4
            && stem
                .get(..3)
                .is_some_and(|start| start.eq_ignore_ascii_case(device))
            && stem.ends_with(|c: char| c.is_ascii_digit() || "¹²³".contains(c))
    };
    let device = DEVICES
        .iter()
        .any(|device| stem.eq_ignore_ascii_case(device))
        || numbered("COM")
        || numbered("LPT");
    if device {
        format!("_{name}")
    } else {
        name.to_owned()
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn a_taken_name_gets_a_number() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            unique_path(dir.path(), "menu.png"),
            dir.path().join("menu.png")
        );
        std::fs::write(dir.path().join("menu.png"), b"").unwrap();
        assert_eq!(
            unique_path(dir.path(), "menu.png"),
            dir.path().join("menu (1).png")
        );
        std::fs::write(dir.path().join("menu (1).png"), b"").unwrap();
        assert_eq!(
            unique_path(dir.path(), "menu.png"),
            dir.path().join("menu (2).png")
        );
        std::fs::write(dir.path().join("README"), b"").unwrap();
        assert_eq!(
            unique_path(dir.path(), "README"),
            dir.path().join("README (1)")
        );
    }

    #[test]
    fn a_name_the_disk_would_refuse_is_cut_or_cleaned() {
        let dir = tempfile::tempdir().unwrap();
        // 800 bytes of name, more than a disk takes.
        let long = format!("{}.tar.gz", "é".repeat(400));
        for number in ["", " (1)", " (2)"] {
            let path = unique_path(dir.path(), &long);
            let name = path.file_name().unwrap().to_str().unwrap().to_owned();
            assert!(name.len() <= 255, "{} bytes", name.len());
            assert!(name.starts_with("ééé") && name.ends_with(&format!("{number}.gz")));
            std::fs::write(&path, b"").expect("the disk takes the name");
        }
        // No name holds a NUL, and a line break splits it in a list.
        let path = unique_path(dir.path(), "notes\0 for\r\n Ada\u{7}.txt");
        assert_eq!(path, dir.path().join("notes for Ada.txt"));
        std::fs::write(&path, b"").expect("the disk takes the name");
        assert_eq!(unique_path(dir.path(), "\0\n"), dir.path().join("file"));
        assert_eq!(
            unique_path(dir.path(), "\0.bashrc"),
            dir.path().join("file")
        );
    }

    #[test]
    fn a_name_windows_would_refuse_is_one_it_takes() {
        for (sent, saved) in [
            ("CON", "_CON"),
            ("nul.txt", "_nul.txt"),
            ("NUL .tar.gz", "_NUL .tar.gz"),
            ("com1.log", "_com1.log"),
            ("LPT9", "_LPT9"),
            (r#"what? <a>:"b"|*.png"#, "what_ _a___b___.png"),
            (r"a\b/c.txt", "a_b_c.txt"),
            ("notes. ", "notes"),
            ("notes...", "notes"),
            // Not devices, and nothing to change.
            ("console.txt", "console.txt"),
            ("COM10.txt", "COM10.txt"),
            ("com.txt", "com.txt"),
            ("null", "null"),
            ("Ada's notes (2).txt", "Ada's notes (2).txt"),
            ("résumé.pdf", "résumé.pdf"),
        ] {
            assert_eq!(windows_name(sent), saved, "{sent}");
        }
        // Elsewhere the same names are a file's own, and stay.
        if !cfg!(windows) {
            assert_eq!(storable(r#"what? <a>:"b"|*.png"#), r#"what? <a>:"b"|*.png"#);
            assert_eq!(storable("CON"), "CON");
            assert_eq!(storable("notes. "), "notes. ");
        }
    }

    #[test]
    fn a_name_never_leaves_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            unique_path(dir.path(), "../../.bashrc"),
            dir.path().join("file")
        );
        assert_eq!(
            unique_path(dir.path(), "/etc/passwd"),
            dir.path().join("passwd")
        );
        assert_eq!(unique_path(dir.path(), ".."), dir.path().join("file"));
    }
}
