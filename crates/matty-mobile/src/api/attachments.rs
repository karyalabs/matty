//! Which files can go with a message.

use flutter_rust_bridge::frb;

use crate::session::session;

/// A file on the phone that is to go with a message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewFile {
    /// Its name.
    pub name: String,
    /// How many bytes it has.
    pub size: i64,
}

/// The most that goes with one message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileLimits {
    /// How many files.
    pub count: i32,
    /// How many bytes each can have.
    pub size: i64,
}

/// What came of adding files to a message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Admitted {
    /// Whether each one goes, in their order.
    pub taken: Vec<bool>,
    /// Why the others do not.
    pub note: Option<String>,
}

/// What the server takes, or Mattermost's own limits until it says.
#[frb(sync)]
pub fn file_limits() -> FileLimits {
    session().file_limits()
}

/// Which files can go with a message that has `held` files already.
#[frb(sync)]
pub fn admit_files(files: Vec<NewFile>, held: i32) -> Admitted {
    session().admit_files(&files, held)
}
