//! What to look twice at in a message before it goes: a secret (#1504), a file
//! it says is there and is not (#1492), and a mention that is a slip away from
//! a member's name (#1853). The desktop and the phone app both ask.

use crate::mentions::CHANNEL_WIDE;

/// Credentials people paste by mistake (#1504): private keys and the
/// token shapes of AWS, GitHub, Slack, Stripe, Google and JWTs. Unlike the
/// attachment check this looks inside code too, where keys get pasted.
static SECRET: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
    regex::Regex::new(
        r"(?x)
        -----BEGIN\ [A-Z\ ]*PRIVATE\ KEY(?:\ BLOCK)?-----
        | \b(?:AKIA|ASIA)[0-9A-Z]{16}\b
        | \bgh[pousr]_[A-Za-z0-9]{36,}\b
        | \bgithub_pat_[A-Za-z0-9_]{22,}
        | \bxox[abprs]-[A-Za-z0-9-]{10,}
        | \b[sr]k_live_[A-Za-z0-9]{16,}
        | \bAIza[0-9A-Za-z_-]{35}
        | \beyJ[A-Za-z0-9_-]{10,}\.eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}
        ",
    )
    .expect("valid secret pattern")
});

/// Whether `text` looks like it holds a secret (#1504).
pub fn mentions_secret(text: &str) -> bool {
    SECRET.is_match(text)
}

/// How long a message counts as just sent, for the duplicate check (#1537).
pub const REPEAT_WINDOW_MS: i64 = 30_000;

/// The `@handle`s typed in `text`, outside code, with their byte ranges
/// (without the `@`). A handle ends where Mattermost's does; a trailing
/// dot is punctuation.
fn typed_handles(text: &str) -> Vec<(std::ops::Range<usize>, &str)> {
    let mut found = Vec::new();
    let mut fences = matty_markdown::Fences::new();
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        let start = offset;
        offset += line.len();
        if fences.code_line(line) {
            continue;
        }
        let mut code = false;
        let mut chars = line.char_indices().peekable();
        let mut previous: Option<char> = None;
        while let Some((at, character)) = chars.next() {
            if character == '`' {
                code = !code;
            } else if character == '@'
                && !code
                // A word or path runs into it: mail@host, medium.com/@name.
                && !previous.is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '/'))
            {
                let from = at + 1;
                let mut to = from;
                while let Some(&(next_at, next)) = chars.peek() {
                    if next.is_ascii_alphanumeric() || matches!(next, '.' | '_' | '-') {
                        to = next_at + next.len_utf8();
                        chars.next();
                    } else {
                        break;
                    }
                }
                let handle = line[from..to].trim_end_matches('.');
                if !handle.is_empty() {
                    let from = start + from;
                    found.push((from..from + handle.len(), &text[from..from + handle.len()]));
                }
                previous = None;
                continue;
            }
            previous = Some(character);
        }
    }
    found
}

/// Letters to change to turn `a` into `b`, up to `limit` (more is
/// `limit + 1`).
fn edit_distance(a: &str, b: &str, limit: usize) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    if a.len().abs_diff(b.len()) > limit {
        return limit + 1;
    }
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, left) in a.iter().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, right) in b.iter().enumerate() {
            let above = row[j + 1];
            row[j + 1] = if left == right {
                diagonal
            } else {
                1 + diagonal.min(above).min(row[j])
            };
            diagonal = above;
        }
    }
    row[b.len()].min(limit + 1)
}

/// A mention in `text` that names nobody in `names` (the channel's
/// members' usernames) or `others` (groups and other real handles), but is a slip away from one member
/// (#1853): the handle as typed and the one meant. Only a near miss with
/// one clear answer counts; `@here`, `@channel` and `@all` are never
/// mistyped.
pub fn mistyped_mention(text: &str, names: &[&str], others: &[&str]) -> Option<(String, String)> {
    for (_, typed) in typed_handles(text) {
        let lower = typed.to_lowercase();
        if CHANNEL_WIDE.contains(&lower.as_str())
            || names
                .iter()
                .chain(others)
                .any(|name| name.eq_ignore_ascii_case(&lower))
        {
            continue;
        }
        let limit = if lower.chars().count() <= 5 { 1 } else { 2 };
        let mut near: Vec<(usize, &str)> = names
            .iter()
            .map(|name| (edit_distance(&lower, &name.to_lowercase(), limit), *name))
            .filter(|(distance, _)| *distance <= limit)
            .collect();
        near.sort_by_key(|(distance, _)| *distance);
        match near[..] {
            [] => {}
            [(closest, _), (next, _), ..] if closest == next => {}
            [(_, meant), ..] => return Some((typed.to_owned(), meant.to_owned())),
        }
    }
    None
}

/// `text` with each `@typed` mention changed to `@meant` (#1853).
pub fn fix_mention(text: &str, typed: &str, meant: &str) -> String {
    let mut fixed = String::with_capacity(text.len());
    let mut kept = 0;
    for (range, handle) in typed_handles(text) {
        if handle == typed {
            fixed.push_str(&text[kept..range.start]);
            fixed.push_str(meant);
            kept = range.end;
        }
    }
    fixed.push_str(&text[kept..]);
    fixed
}

/// Whether `text` says a file is attached (#1492), as Gmail's check
/// does: "attached", "attachment(s)" or "attaching" outside quotes and
/// code. English only.
pub fn mentions_attachment(text: &str) -> bool {
    let mut fences = matty_markdown::Fences::new();
    text.lines().any(|line| {
        let trimmed = line.trim_start();
        if fences.code_line(line) {
            return false;
        }
        if trimmed.starts_with('>') || line.starts_with("    ") {
            return false;
        }
        // Inline code spans: every other piece between backticks. Links
        // name their own paths (".../attachments/1").
        line.split('`').step_by(2).any(|prose| {
            prose
                .split_whitespace()
                .filter(|token| !token.contains("://") && !token.starts_with("www."))
                .flat_map(|token| token.split(|c: char| !c.is_alphanumeric()))
                .any(|word| {
                    ["attached", "attachment", "attachments", "attaching"]
                        .iter()
                        .any(|keyword| word.eq_ignore_ascii_case(keyword))
                })
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_are_caught_in_code_too() {
        let fake = |head: &str, len: usize| {
            format!(
                "{head}{}",
                "A1b2".repeat(len).get(..len).unwrap_or_default()
            )
        };
        assert!(mentions_secret(
            "```\n-----BEGIN OPENSSH PRIVATE KEY-----\nabc\n```"
        ));
        assert!(mentions_secret("-----BEGIN RSA PRIVATE KEY-----"));
        assert!(mentions_secret("key `AKIAIOSFODNN7EXAMPLE` here"));
        assert!(mentions_secret(&fake("ghp_", 36)));
        assert!(mentions_secret(&fake("github_pat_", 30)));
        assert!(mentions_secret(&fake("xoxb-", 24)));
        assert!(mentions_secret(&fake("sk_live_", 24)));
        assert!(mentions_secret(&fake("AIza", 35)));
        assert!(mentions_secret(
            "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U"
        ));
        assert!(!mentions_secret("-----BEGIN PUBLIC KEY-----"));
        assert!(!mentions_secret("the ghp_ prefix marks GitHub tokens"));
        assert!(!mentions_secret("AKIA is how AWS keys start"));
        assert!(!mentions_secret("sk_test_1234567890abcdefghij"));
    }

    #[test]
    fn a_mention_a_letter_off_a_member_is_caught_and_fixed() {
        let names = ["ada.lovelace", "grace.hopper", "bob", "rob"];
        let groups = ["developers"];
        let check = |text| mistyped_mention(text, &names, &groups);
        assert_eq!(
            check("thanks @ada.lovlace, looks good"),
            Some(("ada.lovlace".into(), "ada.lovelace".into()))
        );
        assert_eq!(
            check("@Grace.hoper."),
            Some(("Grace.hoper".into(), "grace.hopper".into()))
        );
        // Right names, groups, specials, code and emails pass.
        assert_eq!(check("@ada.lovelace @developers @here"), None);
        assert_eq!(check("`@ada.lovlace` and mail ada@ada.lovlace"), None);
        assert_eq!(check("```\n@ada.lovlace\n```"), None);
        assert_eq!(check("https://medium.com/@ada.lovlace"), None);
        // Two members as close: no single answer.
        assert_eq!(check("@cob"), None);
        // Too far from anyone.
        assert_eq!(check("@someone.else"), None);
        assert_eq!(
            fix_mention(
                "@ada.lovlace and @ada.lovlace.",
                "ada.lovlace",
                "ada.lovelace"
            ),
            "@ada.lovelace and @ada.lovelace."
        );
    }

    #[test]
    fn a_mention_of_an_attachment_is_caught_outside_quotes_and_code() {
        assert!(mentions_attachment("Notes attached."));
        assert!(mentions_attachment("See the Attachment, thanks"));
        assert!(mentions_attachment("Hi\nI'm attaching the log"));
        assert!(!mentions_attachment("> attached below"));
        assert!(!mentions_attachment("run `ls attached`"));
        assert!(!mentions_attachment("```\nattached\n```"));
        assert!(!mentions_attachment("unattached reattached"));
        assert!(!mentions_attachment("No files here"));
        assert!(!mentions_attachment(
            "See https://x.test/files/attached.png"
        ));
        assert!(!mentions_attachment("~~~\nattached\n~~~"));
        assert!(!mentions_attachment("    attached = true"));
        assert!(mentions_attachment("```x```\nlog attached"));
        // ``` lines inside a long fence close nothing.
        assert!(!mentions_attachment(
            "````\n```\nattached\n```\nattached\n````"
        ));
        assert!(mentions_attachment("````\n```\n````\nattached"));
    }
}
