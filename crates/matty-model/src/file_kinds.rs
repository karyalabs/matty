//! The kinds of file a list can be narrowed to, with Mattermost's lists of
//! extensions per kind.

use std::path::Path;

/// One of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    /// Text to read.
    Document,
    /// A table.
    Spreadsheet,
    /// Slides.
    Presentation,
    /// A picture.
    Image,
    /// Sound.
    Audio,
    /// A film.
    Video,
    /// Text for a computer.
    Code,
}

impl FileKind {
    const ALL: [Self; 7] = [
        Self::Document,
        Self::Spreadsheet,
        Self::Presentation,
        Self::Image,
        Self::Audio,
        Self::Video,
        Self::Code,
    ];

    /// What a file named `name` is before anything else: an SVG is a picture,
    /// though [`Self::holds`] finds it among code too.
    pub fn of(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.holds(name))
    }

    /// Whether a file named `name` is of this kind, by its extension.
    pub fn holds(self, name: &str) -> bool {
        let path = Path::new(name);
        let listed: &[&str] = match self {
            Self::Document => &["doc", "docx", "odt", "pdf", "txt", "rtf", "md"],
            Self::Spreadsheet => &["xls", "xlsx", "ods", "csv"],
            Self::Presentation => &["ppt", "pptx", "odp", "key"],
            Self::Image => &[
                "png", "jpg", "jpeg", "gif", "bmp", "webp", "svg", "heic", "tif", "tiff",
            ],
            Self::Audio => &["mp3", "m4a", "wav", "ogg", "flac", "aac"],
            Self::Video => &["mp4", "mov", "webm", "avi", "mkv", "m4v"],
            Self::Code => {
                return crate::file_text::language(path)
                    .is_some_and(|language| !language.is_empty() && language != "markdown");
            }
        };
        let extension = path.extension().and_then(|extension| extension.to_str());
        extension.is_some_and(|extension| {
            listed
                .iter()
                .any(|listed| extension.eq_ignore_ascii_case(listed))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_what_its_extension_says() {
        assert_eq!(FileKind::of("notes.MD"), Some(FileKind::Document));
        assert_eq!(FileKind::of("logo.svg"), Some(FileKind::Image));
        assert!(FileKind::Code.holds("logo.svg"));
        assert_eq!(FileKind::of("main.rs"), Some(FileKind::Code));
        assert_eq!(FileKind::of("trace.log"), None);
        assert_eq!(FileKind::of("README"), None);
    }
}
