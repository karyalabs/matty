//! Which files can go with a message. The rules are `matty_model::attachments`.

use matty_model::attachments::{MAX_FILE_COUNT, Refusal, admit, format_size};

use super::{Session, lock};
use crate::api::attachments::{Admitted, FileLimits, NewFile};

impl Session {
    pub fn file_limits(&self) -> FileLimits {
        FileLimits {
            count: MAX_FILE_COUNT as i32,
            size: i64::try_from(lock(&self.state).max_file_size).unwrap_or(i64::MAX),
        }
    }

    pub fn admit_files(&self, files: &[NewFile], held: i32) -> Admitted {
        let state = lock(&self.state);
        if !state.me.takes_files && !files.is_empty() {
            return Admitted {
                taken: vec![false; files.len()],
                note: Some("This server doesn't allow files in messages.".into()),
            };
        }
        let sizes = files.iter().map(|file| file.size.max(0) as u64);
        let verdicts = admit(sizes, held.max(0) as usize, state.max_file_size);
        Admitted {
            note: note(files, &verdicts, state.max_file_size),
            taken: verdicts.iter().map(Result::is_ok).collect(),
        }
    }
}

/// Why files were left out, in the desktop app's words.
fn note(files: &[NewFile], verdicts: &[Result<(), Refusal>], max_size: u64) -> Option<String> {
    let refused = |why| {
        let mut out = files
            .iter()
            .zip(verdicts)
            .filter(|(_, verdict)| **verdict == Err(why));
        let first = out.next().map(|(file, _)| file);
        first.map(|file| (file, 1 + out.count()))
    };
    let limit = format_size(max_size);
    let size = refused(Refusal::TooBig).map(|(file, count)| match count {
        1 => format!(
            "{} is {}. Files must be under {limit}.",
            file.name,
            format_size(file.size.max(0) as u64)
        ),
        _ => format!("{count} files were not added. Files must be under {limit}."),
    });
    let count = refused(Refusal::TooMany).map(|(file, count)| match count {
        1 => format!(
            "{} was not added: a message can carry {MAX_FILE_COUNT} files.",
            file.name
        ),
        _ => format!("{count} files were not added: a message can carry {MAX_FILE_COUNT} files."),
    });
    let notes: Vec<String> = size.into_iter().chain(count).collect();
    (!notes.is_empty()).then(|| notes.join(" "))
}
