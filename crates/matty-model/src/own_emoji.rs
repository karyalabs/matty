//! What the server takes as a custom emoji's name and picture.

/// The server's limit on an emoji picture, in bytes.
const MAX_BYTES: usize = 512 * 1024;
/// The server's limit on a name, in characters.
pub const MAX_NAME: usize = 64;

/// Why a name can't be a new emoji's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameProblem {
    /// There is none.
    Empty,
    /// It has more than [`MAX_NAME`] characters.
    Long,
    /// It has a character that names can't have.
    Characters,
}

/// Why a file can't be an emoji's picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PictureProblem {
    /// Not PNG, JPEG or GIF.
    Kind,
    /// Over 512 KB.
    Large,
}

fn allowed(c: char) -> bool {
    c.is_ascii_lowercase() || c.is_ascii_digit() || "-_+".contains(c)
}

/// Why `name` can't be a new emoji's, or `None` when it can as far as its
/// letters go: another emoji may have it.
pub fn name_problem(name: &str) -> Option<NameProblem> {
    if name.is_empty() {
        return Some(NameProblem::Empty);
    }
    if name.chars().count() > MAX_NAME {
        return Some(NameProblem::Long);
    }
    (!name.chars().all(allowed)).then_some(NameProblem::Characters)
}

/// Why `bytes` can't be an emoji's picture, or `None` when they can.
pub fn picture_problem(bytes: &[u8]) -> Option<PictureProblem> {
    let known: [&[u8]; 3] = [b"\x89PNG", b"\xFF\xD8\xFF", b"GIF8"];
    if !known.iter().any(|start| bytes.starts_with(start)) {
        return Some(PictureProblem::Kind);
    }
    (bytes.len() > MAX_BYTES).then_some(PictureProblem::Large)
}

/// A name to start with, from the picture's file name without its ending.
pub fn suggested_name(stem: &str) -> String {
    stem.to_lowercase()
        .chars()
        .map(|c| if c == ' ' || c == '.' { '-' } else { c })
        .filter(|c| allowed(*c))
        .take(MAX_NAME)
        .collect()
}
