//! How long coloring a code block may take. Its language's rules are regular
//! expressions that Oniguruma runs over text anyone can post, on the main
//! thread, and some of them take minutes on a long line made for it, or on
//! one long word or number.
#![allow(unsafe_code)]

use std::ffi::c_ulong;
use std::sync::Once;

/// How often one search may back up and try another way before it counts as
/// finding nothing, which leaves that piece of code plain. Oniguruma's own
/// limit is ten million from each place in the line.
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
    use syntect::parsing::Regex;
    use syntect::parsing::syntax_definition::Pattern;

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
}
