//! How long coloring a code block may take. Its language's rules are regular
//! expressions that Oniguruma runs over text anyone can post, on the main
//! thread, and some of them take minutes on a long line made for it, or on
//! one long word or number.
#![allow(unsafe_code)]

use std::ffi::c_ulong;
use std::sync::Once;

/// How often one search may back up and try another way before it counts as
/// finding nothing, which leaves that piece of code plain. Oniguruma's own
/// limit is ten million from each place in the line. How far it may read
/// forward, and how long a whole block may take, is in patches/onig_sys and
/// patches/syntect.
const MAX_RETRIES: c_ulong = 200_000;

/// Sets [`MAX_RETRIES`] for every search the app makes from now on.
pub(crate) fn limit_search() {
    static SET: Once = Once::new();
    SET.call_once(|| {
        // SAFETY: stores a number that later searches read; nothing has
        // searched yet when the app launches.
        unsafe { onig_sys::onig_set_retry_limit_in_search(MAX_RETRIES) };
    });
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use syntect::parsing::syntax_definition::Pattern;
    use syntect::parsing::{ParseState, Regex, ScopeStack};

    /// The `b` at the end matches, but only after 2^18 ways to read the `a`s
    /// before it have failed.
    #[test]
    fn a_search_that_keeps_backing_up_ends_without_a_match() {
        super::limit_search();
        let regex = Regex::new("(?:a|a)*c|b".into());
        let search = |code: &str| regex.search(code, 0, code.len(), None);
        assert!(search(&format!("{}b", "a".repeat(8))));
        assert!(!search(&format!("{}b", "a".repeat(18))));
    }

    /// The `c` at the end matches, but only after every `a` before it has read
    /// all those behind it. Without patches/onig_sys it is found.
    #[test]
    fn a_search_that_keeps_reading_the_same_line_ends_without_a_match() {
        super::limit_search();
        let regex = Regex::new("(?>a*)b|c".into());
        let search = |code: &str| regex.search(code, 0, code.len(), None);
        assert!(search(&format!("{}c", "a".repeat(1_000))));
        assert!(!search(&format!("{}c", "a".repeat(16_000))));
    }

    /// Each of these lines takes a while, and there are enough for minutes.
    #[test]
    fn code_that_takes_too_long_stays_plain_from_there_on() {
        super::limit_search();
        let grammars = two_face::syntax::extra_newlines();
        let ini = grammars.find_syntax_by_name("INI").expect("INI");
        let mut parser = ParseState::new(ini);
        assert!(parser.parse_line("name = value\n", &grammars).is_ok());
        let slow = format!("{}\n", " ".repeat(800));
        let line = (0..1_000).find(|_| parser.parse_line(&slow, &grammars).is_err());
        assert!(line.is_some(), "every line was parsed");
        assert!(parser.parse_line("name = value\n", &grammars).is_err());
    }

    /// GPUI Kit picks its grammars for fancy-regex, and syntect panics on a
    /// rule the engine it runs on refuses.
    #[test]
    fn oniguruma_takes_every_rule_of_the_grammars() {
        let grammars = two_face::syntax::extra_newlines().into_builder();
        let mut rules = 0;
        for syntax in grammars.syntaxes() {
            for pattern in syntax
                .contexts
                .values()
                .flat_map(|context| &context.patterns)
            {
                let Pattern::Match(rule) = pattern else {
                    continue;
                };
                rules += 1;
                if let Some(error) = Regex::try_compile(rule.regex.regex_str()) {
                    // These name a group of the rule before, whose text
                    // syntect puts in before it compiles them.
                    assert!(
                        rule.has_captures && error.to_string().contains("backref"),
                        "{}: {error}: {}",
                        syntax.name,
                        rule.regex.regex_str(),
                    );
                }
            }
        }
        assert!(rules > 20_000, "only {rules} rules");
    }

    /// Without patches/syntect this never returns.
    #[test]
    fn a_comment_that_ends_a_line_of_javascript_is_read_to_its_end() {
        let (done, parsed) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let grammars = two_face::syntax::extra_newlines();
            let javascript = grammars.find_syntax_by_token("js").expect("JavaScript");
            let mut scopes = ScopeStack::new();
            let mut comment = false;
            for (_, operation) in ParseState::new(javascript)
                .parse_line("x /* c */\n", &grammars)
                .expect("a parsed line")
            {
                scopes.apply(&operation).expect("a scope to leave");
                comment |= scopes.to_string().contains("comment.block");
            }
            done.send(comment)
        });
        let comment = parsed.recv_timeout(Duration::from_secs(60));
        assert_eq!(comment, Ok(true), "the comment is colored as one");
    }
}
