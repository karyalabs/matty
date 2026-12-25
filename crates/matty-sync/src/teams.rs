//! What a team's name, address and other settings can be.

/// The fewest characters in a team's name.
pub const NAME_MIN: usize = 2;

/// The most characters in a team's name.
pub const NAME_MAX: usize = 64;

/// The most characters in what a team is for.
pub const DESCRIPTION_MAX: usize = 255;

/// A team's URL name for `display_name`, as the web app makes it:
/// lowercase letters, digits and dashes, starting with a letter, at most
/// 64 characters.
pub fn team_handle(display_name: &str) -> String {
    let mut handle = String::new();
    for c in display_name.trim().chars() {
        let c = c.to_ascii_lowercase();
        if c.is_ascii_lowercase() || (c.is_ascii_digit() && !handle.is_empty()) {
            handle.push(c);
        } else if !handle.is_empty() && !handle.ends_with('-') {
            handle.push('-');
        }
    }
    handle.truncate(64);
    handle.trim_end_matches('-').to_owned()
}

/// `domains` as Mattermost keeps a team's allowed domains: each one
/// lowercase and without a leading `@`, joined by ", ".
pub fn normalize_domains(domains: &str) -> String {
    domains
        .split(|c: char| c == ',' || c.is_whitespace())
        .map(|domain| domain.trim().trim_start_matches('@').to_lowercase())
        .filter(|domain| !domain.is_empty())
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn team_urls_start_with_a_letter() {
        assert_eq!(team_handle("Design Guild"), "design-guild");
        assert_eq!(team_handle("  2026 Offsite!  "), "offsite");
        assert_eq!(team_handle("R&D_team"), "r-d-team");
    }
}
