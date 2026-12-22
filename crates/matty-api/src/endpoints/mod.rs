//! Typed endpoint wrappers, grouped by area.

pub(crate) mod apps;
mod bookmarks;
pub(crate) mod browse;
mod commands;
pub(crate) mod files;
mod initial_load;
pub(crate) mod posts;
pub(crate) mod system;
pub(crate) mod teams;
pub(crate) mod users;

/// The query for one page of a list, counted from 0.
fn paged(page: impl ToString, per_page: impl ToString) -> [(&'static str, String); 2] {
    [
        ("page", page.to_string()),
        ("per_page", per_page.to_string()),
    ]
}
