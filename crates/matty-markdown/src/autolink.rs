//! Bare URLs and email addresses as links, after GitHub's extended autolink
//! rules, which Mattermost follows.

use crate::{Inline, TextRules, text_rules};

/// Splits `text` into text and links for the URLs and emails in it.
pub(crate) fn autolink(text: &str, out: &mut Vec<Inline>) {
    let rules = text_rules();
    let mut plain_start = 0;
    while let Some(found) = next_link(&text[plain_start..], &rules) {
        let start = plain_start + found.start;
        let end = plain_start + found.end;
        if start > plain_start {
            push_text(out, &text[plain_start..start]);
        }
        let label = &text[start..end];
        out.push(Inline::Link {
            url: found.url,
            title: String::new(),
            children: vec![Inline::Text(shown(label).to_owned())],
        });
        plain_start = end;
    }
    if plain_start < text.len() {
        push_text(out, &text[plain_start..]);
    }
}

/// What a bare address shows: a phone number without its `tel:`, as in
/// Mattermost.
pub(crate) fn shown(address: &str) -> &str {
    address.strip_prefix(TEL).unwrap_or(address)
}

/// Whether the view links `address` without help: GFM's own autolinks. Any
/// other has to be written as a Markdown link for it.
pub(crate) fn is_gfm(address: &str) -> bool {
    let starts = |prefix: &str| {
        address
            .get(..prefix.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
    };
    let has_scheme = address.contains(":/") || address.starts_with(TEL);
    !has_scheme || ["http://", "https://", "www"].into_iter().any(starts)
}

const TEL: &str = "tel:";

/// The byte ranges of the URLs and emails in `text`.
pub(crate) fn link_spans(text: &str) -> Vec<std::ops::Range<usize>> {
    let mut spans = Vec::new();
    let rules = text_rules();
    let mut offset = 0;
    while let Some(found) = next_link(&text[offset..], &rules) {
        spans.push(offset + found.start..offset + found.end);
        offset += found.end;
    }
    spans
}

pub(crate) fn push_text(out: &mut Vec<Inline>, text: &str) {
    if let Some(Inline::Text(last)) = out.last_mut() {
        last.push_str(text);
    } else {
        out.push(Inline::Text(text.to_owned()));
    }
}

struct Found {
    start: usize,
    end: usize,
    url: String,
}

/// The first link in `text`: its byte range and target.
fn next_link(text: &str, rules: &TextRules) -> Option<Found> {
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let before = text[..i].chars().next_back();
        let boundary = before.is_none_or(|c| {
            // `Docs:https://…` too, as in Mattermost.
            is_boundary(c) || !c.is_ascii_alphabetic() && is_web(&text[i..])
        });
        if boundary && let Some(found) = url_at(text, i, rules) {
            return Some(found);
        }
        if bytes[i] == b'@'
            && let Some(found) = email_around(text, i)
        {
            return Some(found);
        }
        i += text[i..].chars().next()?.len_utf8();
    }
    None
}

/// Whether `text` starts with `http://` or `https://`.
fn is_web(text: &str) -> bool {
    ["http://", "https://"].iter().any(|scheme| {
        text.get(..scheme.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(scheme))
    })
}

/// Characters any link may follow.
fn is_boundary(c: char) -> bool {
    c.is_whitespace() || matches!(c, '*' | '_' | '~' | '(' | '"' | '\'')
}

fn url_at(text: &str, start: usize, rules: &TextRules) -> Option<Found> {
    let rest = &text[start..];
    let lower = |prefix: &str| {
        rest.get(..prefix.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
    };
    if lower("mailto:") {
        let address = &rest[7..];
        // The address starts here, so its `@` ends the name: looking for
        // one further on would read the rest of the message for every
        // `mailto:` in it.
        let at = address.find(|c: char| !local_ok(c))?;
        if !address[at..].starts_with('@') {
            return None;
        }
        let found = email_around(address, at)?;
        return (found.start == 0).then(|| Found {
            start,
            end: start + 7 + found.end,
            url: rest[..7 + found.end].to_owned(),
        });
    }
    // `www.`, or `www` and up to three digits, as marked allows.
    let www_len = if lower("www") {
        let digits = rest[3..]
            .chars()
            .take(4)
            .take_while(char::is_ascii_digit)
            .count();
        (digits <= 3 && rest[3 + digits..].starts_with('.')).then_some(4 + digits)
    } else {
        None
    };
    let (scheme_len, www) = if lower("https://") {
        (8, false)
    } else if lower("http://") {
        (7, false)
    } else if lower("ftp://") {
        (6, false)
    } else if lower("mattermost://") {
        // A page of a server, as the web app links it too (#2446).
        (13, false)
    } else if let Some(number) = rest.strip_prefix(TEL) {
        // `tel:+1-555-0100`, and not `tel: 5` or `tel:me`.
        let digits = number.strip_prefix('+').unwrap_or(number);
        digits
            .starts_with(|c: char| c.is_ascii_digit())
            .then_some((TEL.len(), false))?
    } else if let Some(scheme) = custom_scheme(rest, &rules.schemes) {
        (scheme, false)
    } else {
        (www_len?, true)
    };
    // `www.` needs a dotted name after it: `www.example.com`, not `www.word`.
    // Checked before the rest is read, which runs to the next space: a
    // message of `"www.a/` over and over would be read once for each.
    if www
        && !rest[scheme_len..]
            .split(|c: char| c.is_whitespace() || matches!(c, '<' | '/' | '?' | '#'))
            .next()
            .is_some_and(|host| host.contains('.'))
    {
        return None;
    }
    let run = rest
        .find(|c: char| c.is_whitespace() || c == '<')
        .unwrap_or(rest.len());
    let len = trim_trailing(&rest[..run]);
    // A host, with at least one character after the scheme or `www.`. Any
    // character but a space counts: IPv6 literals and Unicode names are hosts.
    if len <= scheme_len {
        return None;
    }
    let shown = &rest[..len];
    // The dot may have been the full stop that ends the sentence.
    if www
        && !shown[scheme_len..]
            .split(['/', '?', '#'])
            .next()
            .is_some_and(|host| host.contains('.'))
    {
        return None;
    }
    let url = if www {
        format!("http://{shown}")
    } else {
        shown.to_owned()
    };
    Some(Found {
        start,
        end: start + len,
        url,
    })
}

/// How long one of the admin's schemes at the start of `rest` is with its
/// `:/`. Their case counts, as in Mattermost.
fn custom_scheme(rest: &str, schemes: &[String]) -> Option<usize> {
    schemes.iter().find_map(|scheme| {
        rest.strip_prefix(scheme.as_str())?
            .strip_prefix(":/")
            .map(|_| scheme.len() + 2)
    })
}

/// How much of a URL candidate is the URL: trailing punctuation and an
/// unbalanced closing parenthesis are not part of it.
fn trim_trailing(candidate: &str) -> usize {
    let mut end = candidate.len();
    // Counted once, and kept as closing ones go: counting again for each
    // took seconds for an address followed by thousands of `)`.
    let open = candidate.matches('(').count();
    let mut close = candidate.matches(')').count();
    loop {
        let Some(last) = candidate[..end].chars().next_back() else {
            return end;
        };
        if matches!(
            last,
            '?' | '!' | '.' | ',' | ':' | '*' | '_' | '~' | '\'' | '"'
        ) {
            end -= last.len_utf8();
        } else if last == ')' {
            if close > open {
                end -= 1;
                close -= 1;
            } else {
                return end;
            }
        } else if last == ';' {
            // An entity reference such as `&amp;` at the end is not part of it.
            let head = &candidate[..end - 1];
            match head.rfind('&') {
                Some(amp)
                    if head[amp + 1..].chars().all(|c| c.is_ascii_alphanumeric())
                        && amp + 1 < head.len() =>
                {
                    end = amp;
                }
                _ => return end,
            }
        } else {
            return end;
        }
    }
}

/// Characters of the name before an address's `@`.
fn local_ok(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+')
}

fn email_around(text: &str, at: usize) -> Option<Found> {
    let start = text[..at]
        .char_indices()
        .rev()
        .take_while(|&(_, c)| local_ok(c))
        .last()
        .map(|(i, _)| i)?;
    // An address may also follow another `@`: `a@b@c.d` links `b@c.d`.
    if start > 0
        && !text[..start]
            .chars()
            .next_back()
            .is_some_and(|c| is_boundary(c) || c == '@')
    {
        return None;
    }
    if text[start..at].starts_with('.') || text[start..at].ends_with('.') {
        return None;
    }
    let domain_ok = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_');
    let domain_len = text[at + 1..]
        .find(|c: char| !domain_ok(c))
        .unwrap_or(text.len() - at - 1);
    let mut end = at + 1 + domain_len;
    // A trailing dot ends the sentence, not the address.
    while text[..end].ends_with('.') {
        end -= 1;
    }
    let domain = &text[at + 1..end];
    // A dotted name whose last label has a letter, so not an IP address.
    let tld = domain.rsplit('.').next().unwrap_or("");
    if !domain.contains('.')
        || domain.ends_with(['-', '_'])
        || domain.starts_with('.')
        || !tld.chars().any(|c| c.is_ascii_alphabetic())
    {
        return None;
    }
    let address = &text[start..end];
    Some(Found {
        start,
        end,
        url: format!("mailto:{address}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn links(text: &str) -> Vec<(String, String)> {
        let mut out = Vec::new();
        autolink(text, &mut out);
        out.into_iter()
            .filter_map(|inline| match inline {
                Inline::Link { url, children, .. } => match children.as_slice() {
                    [Inline::Text(label)] => Some((url, label.clone())),
                    _ => None,
                },
                _ => None,
            })
            .collect()
    }

    fn one(url: &str, label: &str) -> Vec<(String, String)> {
        vec![(url.to_owned(), label.to_owned())]
    }

    #[test]
    fn bare_urls_become_links_without_trailing_punctuation() {
        assert_eq!(
            links("see https://example.com/a?b=1."),
            one("https://example.com/a?b=1", "https://example.com/a?b=1")
        );
        assert_eq!(
            links("(at www.example.com)"),
            one("http://www.example.com", "www.example.com")
        );
        assert_eq!(
            links("https://en.wikipedia.org/wiki/Rust_(programming_language)"),
            one(
                "https://en.wikipedia.org/wiki/Rust_(programming_language)",
                "https://en.wikipedia.org/wiki/Rust_(programming_language)"
            )
        );
        assert_eq!(links("ftp://files.example.com/x, ok").len(), 1);
        let app = "mattermost://chat.example.com/core/pl/abc";
        assert_eq!(
            links(&format!("See {app}.")),
            [(app.to_owned(), app.to_owned())]
        );
        assert_eq!(
            links("(tel:+1-555-0100)."),
            one("tel:+1-555-0100", "+1-555-0100")
        );
        assert!(links("tel: 5, tel:me, hotel:5").is_empty());
        assert!(links("zoommtg://zoom.us/j/1").is_empty());
        let rules = TextRules {
            schemes: vec!["zoommtg".into()],
            ..TextRules::default()
        };
        let found = next_link("Join zoommtg://zoom.us/j/1, now", &rules).unwrap();
        assert_eq!(found.url, "zoommtg://zoom.us/j/1");
        assert!(next_link("zoommtg:x ZOOMMTG://x", &rules).is_none());
        assert!(links("nothttps://example.com").is_empty());
        assert!(links("http:// nothing").is_empty());
        assert!(links("www.nodot").is_empty());
    }

    /// What the faster reading of closing parentheses, `www.` names and
    /// `mailto:` must still say (see the worst cases in `tests/suite/hostile.rs`).
    #[test]
    fn unbalanced_parentheses_dotless_names_and_other_text_stay_out() {
        assert_eq!(links("http://a.b)))) end"), one("http://a.b", "http://a.b"));
        assert_eq!(
            links("(see http://a.b/c_(d)) http://a.b/(c)))"),
            [
                ("http://a.b/c_(d)".to_owned(), "http://a.b/c_(d)".to_owned()),
                ("http://a.b/(c)".to_owned(), "http://a.b/(c)".to_owned()),
            ]
        );
        assert_eq!(
            links("\"www.a/ \"www.a.b/\"www.c/ www.d.?"),
            one("http://www.a.b/\"www.c/", "www.a.b/\"www.c/")
        );
        assert_eq!(
            links("www.a.? and www.a.b.?"),
            one("http://www.a.b", "www.a.b")
        );
        assert_eq!(
            links("mailto:x ana@example.com mailto:_@b.co mailto:a.b \"mailto:a\"mailto:b@c.de"),
            [
                (
                    "mailto:ana@example.com".to_owned(),
                    "ana@example.com".to_owned()
                ),
                ("mailto:_@b.co".to_owned(), "mailto:_@b.co".to_owned()),
                ("mailto:b@c.de".to_owned(), "mailto:b@c.de".to_owned()),
            ]
        );
    }

    #[test]
    fn emails_become_mailto_links() {
        assert_eq!(
            links("mail ana@example.com."),
            one("mailto:ana@example.com", "ana@example.com")
        );
        assert!(links("@ana and ana@localhost").is_empty());
    }
}
