//! Hostile and broken text against the rules both apps share: nothing a
//! server sends or a user types may crash them or take seconds.
//!
//! `ROUNDS=2000000 cargo test --release -p matty-model --test hostile
//! generated` for a long run; `SEED` starts where a failure was.

use std::ops::Range;
use std::path::Path;

use matty_api::models::{Post, User};
use matty_model::{
    acknowledgements, bookmarks, choices, colors, deeplink, dialogs, emoji, file_kinds, file_text,
    finding, forward, groups, integrations, invites, links, meetings, mentions, notices, outgoing,
    own_emoji, people, previews, replies, search_terms, sidebar, slash, system, teams, usernames,
    writing,
};

#[allow(dead_code, clippy::unwrap_used)]
#[path = "../../matty-markdown/tests/suite/broken_text.rs"]
mod broken_text;

use broken_text::{LONGEST_POST, Rng, generate, in_line_with_length, thorough};

const SERVER: &str = "https://chat.example.com/sub";

/// The offsets a cursor can be at in `text`: between characters.
fn boundary(text: &str, rng: &mut Rng) -> usize {
    let at = rng.below(text.len() + 1);
    (0..=at)
        .rev()
        .find(|&at| text.is_char_boundary(at))
        .unwrap_or(0)
}

fn in_bounds(text: &str, range: &Range<usize>) {
    assert!(text.get(range.clone()).is_some(), "{range:?} of {text:?}");
}

/// Every rule that reads text, over `text` and a second text `other`.
fn exercise(text: &str, other: &str, rng: &mut Rng) {
    // What a message says and whom it reaches.
    let handles = mentions::mentioned_handles(text);
    for handle in &handles {
        assert!(
            !handle.is_empty() && *handle == handle.to_lowercase(),
            "{handle:?}"
        );
    }
    let _ = acknowledgements::mentioned_usernames(text);
    let _ = mentions::mentions_channel_wide(text);
    let _ = mentions::groups_to_ask_about(text, &[]);
    let _ = mentions::persistent_ask(text, false, 5, &[]);
    let _ = outgoing::mentions_secret(text);
    let _ = outgoing::mentions_attachment(text);
    let names = ["ana", "ada.lovelace", other];
    if let Some((typed, meant)) = outgoing::mistyped_mention(text, &names, &["devs"]) {
        let fixed = outgoing::fix_mention(text, &typed, &meant);
        assert!(fixed.contains(&meant), "{fixed:?} lacks {meant:?}");
    }
    let _ = outgoing::fix_mention(text, other, "ana");
    let shown = notices::preview(text, 2);
    assert!(
        shown.lines().all(|line| !line.trim().is_empty()),
        "{shown:?}"
    );
    let glyphs = emoji::with_glyphs(text);
    assert_eq!(
        emoji::with_glyphs(&text.replace(':', "")),
        text.replace(':', "")
    );
    let _ = (
        emoji::glyph(text),
        emoji::name_of(text),
        emoji::untoned(text),
        glyphs,
    );
    let _ = meetings::in_message(text);
    let _ = forward::message(text, other);
    let _ = replies::title(None, text);
    let title = replies::title(Some(text), other);
    assert!(title.chars().count() <= 49, "{title:?}");
    let _ = replies::fill(text, other, Some(other), "today");
    let _ = replies::named(text);
    let _ = replies::encode(text, other);

    // Links.
    for url in [
        text,
        other,
        &format!("https://{text}"),
        &format!("{SERVER}/{text}"),
    ] {
        let _ = links::route(url, Some(SERVER), &["matty", other]);
        let _ = links::route(url, Some(other), &[]);
        let _ = links::route(url, None, &[]);
        let _ = links::opens_on(url, SERVER);
        let _ = links::web_host(url);
        let _ = links::mismatch(other, url);
        let _ = links::mismatch(url, "https://example.com/a");
        if links::opens_directly(url) {
            // As a browser reads an address: controls and spaces around
            // it go, and tabs and line ends anywhere in it.
            let scheme: String = url
                .trim_matches(|c: char| c <= ' ')
                .chars()
                .filter(|c| !matches!(c, '\t' | '\n' | '\r'))
                .take_while(|c| *c != ':')
                .collect::<String>()
                .to_ascii_lowercase();
            assert!(
                matches!(scheme.as_str(), "http" | "https" | "mailto" | "tel"),
                "{url:?} opens without asking"
            );
        }
        let _ = previews::is_web_page(url);
        let _ = meetings::provider(url);
        let _ = bookmarks::bookmark_link(url);
        let _ = choices::link_label(url);
        let _ = integrations::is_callable(url);
        let _ = invites::invite_link(url, SERVER, Some(other));
        let _ = invites::is_invite(url, SERVER, None);
        let _ = deeplink::DeepLink::parse(url);
        let _ = deeplink::DeepLink::parse(&format!("matty://{url}"));
        let _ = deeplink::DeepLink::parse(&format!("mattermost://{url}"));
        let _ = deeplink::app_link(url);
        let _ = deeplink::page_url(url, other, SERVER);
        let _ = deeplink::page_url("chat.example.com", url, SERVER);
        let _ = deeplink::page_server(url, other, Some(SERVER), &[other, SERVER]);
    }

    // What a user types into a box.
    let cursor = boundary(text, rng);
    let (before, after) = text.split_at(cursor);
    if let Some(word) = mentions::Word::at_end(before) {
        assert!(before.ends_with(word.query), "{word:?}");
    }
    let (left, right) = mentions::complete(before, after, other);
    assert!(left.ends_with(' ') && left.len() + right.len() <= text.len() + other.len() + 1);
    let _ = mentions::person_match(other, text, [text, other], text);
    let _ = mentions::channel_matches(other, text, Some(text));
    let _ = finding::fit(text, other);
    let _ = people::name_typed(text);
    let _ = search_terms::is_day(text);
    let _ = search_terms::with_date(text, "on:2026-01-01");
    if let Some(typed) = search_terms::typed(text) {
        assert!(text.ends_with(typed.name), "{typed:?}");
        let _ = typed.suggests(other, text);
    }
    let _ = search_terms::tidy(text, |name| (name.len() % 2 == 0).then(|| other.to_owned()));
    for place in [slash::Place::Channel, slash::Place::Thread] {
        let _ = slash::parse(text, place);
    }
    let mut commands = slash::Slash::default();
    let _ = commands.typing(text, true);
    let _ = commands.line_typing(text, true);
    let _ = commands.text_changed(other);
    let _ = commands.typed(text, false);
    let _ = commands.suggestions(text, |_| None);
    let _ = (commands.line_suggestions(), commands.text());
    commands.started(text);
    let _ = commands.edited(other);

    let end = boundary(text, rng).max(cursor);
    let selection = cursor..end;
    let lines = writing::line_range(text, &selection);
    in_bounds(text, &lines);
    assert!(lines.start <= cursor && lines.end >= end);
    for format in [
        writing::LineFormat::Quote,
        writing::LineFormat::Bullets,
        writing::LineFormat::Numbers,
        writing::LineFormat::Tasks,
    ] {
        let (range, new, after) = writing::format_lines(text, selection.clone(), format);
        in_bounds(text, &range);
        let mut edited = text.to_owned();
        edited.replace_range(range, &new);
        in_bounds(&edited, &after);
    }
    if let Some((range, new)) = writing::continue_list(text, cursor) {
        in_bounds(text, &range);
        let mut edited = text.to_owned();
        edited.replace_range(range, &new);
    }
    let _ = (
        writing::numbered_mark(text),
        writing::list_marker(text).is_some(),
    );
    for mark in ["**", "`", "~~", "_", "```\n"] {
        let (edited, after) = writing::toggle_mark(text, selection.clone(), mark);
        in_bounds(&edited, &after);
        // Twice is as it was, when the first made it marked.
        let _ = writing::toggle_mark(&edited, after, mark);
        if let Some((wrapped, inner)) =
            writing::unwrap_selection(text, selection.clone(), mark, mark)
        {
            in_bounds(text, &wrapped);
            assert!(inner.start <= inner.end);
        }
    }

    // Names, lists and settings.
    let _ = choices::one_line(text);
    let _ = choices::parse_links(text);
    let words = choices::parse_words(text);
    let _ = choices::holds_word(other, &words);
    let _ = choices::holds_word(text, &[other.to_owned()]);
    let _ = colors::parse(text);
    let _ = dialogs::default_choices(text);
    let _ = dialogs::resolve(text, jiff::civil::date(2026, 12, 31));
    let _ = file_kinds::FileKind::of(text);
    let _ = (
        file_text::language(Path::new(text)),
        file_text::table_delimiter(Path::new(text)),
    );
    for delimiter in [',', '\t', ';'] {
        if let Some(table) = file_text::table(text, delimiter) {
            let _ = matty_markdown::parse(&table.markdown);
        }
    }
    let _ = file_text::pretty_json(text);
    let (block, _) = file_text::fenced(text, "rust");
    if !text.contains('\r') {
        assert!(!matty_markdown::Fences::open_at_end(&block), "{block:?}");
    }
    let _ = file_text::renamed(text, other);
    let _ = groups::handle_for(text);
    let _ = groups::handle_problem(text, None, &[]);
    let _ = integrations::trigger_problem(text);
    let _ = integrations::split_list(text);
    let _ = invites::email_list(text);
    let _ = invites::link_for(SERVER, text);
    let _ = (
        own_emoji::name_problem(text),
        own_emoji::suggested_name(text),
    );
    let _ = own_emoji::picture_problem(text.as_bytes());
    let _ = (teams::team_handle(text), teams::normalize_domains(text));
    let _ = usernames::username_problem(text);
    let _ = sidebar::group_name(text, other, |name| {
        (name.len() % 2 == 0).then(|| other.to_owned())
    });
    let _ = system::name_list(&[text.to_owned(), other.to_owned()]);

    // A post whose every text is this one.
    for kind in [
        "",
        "system_add_to_channel",
        "system_header_change",
        "system_join_channel",
        other,
    ] {
        let post: Post = serde_json::from_value(serde_json::json!({
            "id": "p1", "user_id": other, "channel_id": "c1", "message": text, "type": kind,
            "hashtags": text,
            "props": {
                "username": text, "addedUsername": text, "old_header": text, "new_header": other,
                "override_username": text, "override_icon_url": text, "from_webhook": "true",
                "attachments": [{"text": text, "fallback": other, "title": text, "title_link": text,
                    "fields": [{"title": text, "value": other, "short": true}]}],
                "add_channel_member": {"not_in_channel_user_ids": [text], "not_in_channel_usernames": [other]},
            },
            "metadata": {"embeds": [{"type": "opengraph", "url": text, "data": {"title": text, "description": other}}]},
        }))
        .unwrap_or_default();
        let users = std::collections::HashMap::new();
        let people = system::People {
            me: other,
            users: &users,
            name: &|_| text.to_owned(),
        };
        let _ = system::system_text(&post, &people);
        let _ = system::Activity::of(&post, &people);
        let _ = previews::link_preview(&post);
        let _ = mentions::not_in_channel(&post);
        let _ = notices::says_added(&post, other);
        let _ = (
            matty_model::authors::webhook_name(&post),
            matty_model::authors::webhook_icon(&post),
        );
        let _ = matty_model::authors::ai_generated(&post);
        let _ = matty_model::messages::Burn::of(&post, other);
        let _ = acknowledgements::acknowledged(&post).count();
    }
}

fn rounds(default: u64) -> u64 {
    std::env::var("ROUNDS")
        .ok()
        .and_then(|rounds| rounds.parse().ok())
        .unwrap_or(default)
}

#[test]
fn generated_text_breaks_no_rule() {
    let first: u64 = std::env::var("SEED")
        .ok()
        .and_then(|seed| seed.parse().ok())
        .unwrap_or(1);
    for seed in first..first + rounds(400) {
        let mut rng = Rng::new(seed);
        let text = generate(&mut rng, 40);
        let other = generate(&mut rng, 6);
        let result = std::panic::catch_unwind(|| exercise(&text, &other, &mut Rng::new(seed)));
        if let Err(panic) = result {
            eprintln!("SEED={seed} breaks on {text:?} with {other:?}");
            std::panic::resume_unwind(panic);
        }
    }
}

/// Texts that could cost a rule more than their length, `len` bytes each.
fn worst(len: usize) -> Vec<(&'static str, String)> {
    let repeat = |unit: &str| unit.repeat(len / unit.len());
    let numbered = |unit: &dyn Fn(usize) -> String| {
        let mut text = String::with_capacity(len + 16);
        let mut number = 0;
        while text.len() < len {
            text.push_str(&unit(number));
            number += 1;
        }
        text
    };
    vec![
        ("ats", repeat("@")),
        ("mentions of one", repeat("@ana ")),
        ("mentions of many", numbered(&|n| format!("@u{n} "))),
        ("mentions with dots", repeat("@a.")),
        ("near mentions", numbered(&|n| format!("@an{} ", n % 7))),
        ("channel wide", repeat("@here @all.@channel_")),
        ("colons", repeat(":")),
        ("emoji codes", repeat(":tada:")),
        ("unknown codes", repeat(":a")),
        ("backticks", repeat("`")),
        ("code and mentions", repeat("`@a` @b ")),
        ("fences", repeat("```\n@a\n")),
        ("quotes", repeat("\"")),
        ("search terms", repeat("from:@a in:~b \"c ")),
        ("slashes", repeat("/")),
        ("spaces", repeat(" ")),
        ("line ends", repeat("\n")),
        ("list lines", repeat("- [ ] a\n")),
        ("numbered lines", repeat("1. a\n")),
        ("stars", repeat("**")),
        ("braces", repeat("{name}")),
        ("commas", repeat(",")),
        ("cells", repeat("a,\"b\"\"\",c\n")),
        ("open quote cell", repeat("\"a,")),
        (
            "json arrays",
            format!("{}{}", "[".repeat(60), "]".repeat(60)).repeat(len / 120),
        ),
        ("json flat", format!("[{}0]", repeat("0,"))),
        ("json strings", format!("[{}\"\"]", repeat("\"\\\\\","))),
        ("urls", repeat("https://zoom.us/j/1 ")),
        ("url of dots", format!("https://{}", repeat("a."))),
        (
            "url of labels",
            format!("https://{}example.com", repeat("a-b.")),
        ),
        ("url path", format!("{SERVER}/{}", repeat("a/"))),
        ("url users", format!("https://{}example.com", repeat("a@"))),
        ("url ports", format!("https://example.com{}", repeat(":1"))),
        (
            "url percent",
            format!("https://example.com/{}", repeat("%")),
        ),
        ("invisible marks", repeat("\u{200b}")),
        ("secrets nearly", repeat("-----BEGIN A")),
        ("tokens nearly", repeat("ghp_a xoxb- eyJa.eyJ ")),
        ("attached", repeat("attached > ")),
        ("emoji glyphs", repeat("👍🏽")),
        ("words", repeat("word ")),
    ]
}

/// A rule over a text, by name.
type Pass = (&'static str, fn(&str));

/// The rules that read a whole message or address, for timing.
const PASSES: &[Pass] = &[
    ("mentions", |text| {
        std::hint::black_box((
            mentions::mentioned_handles(text),
            mentions::mentions_channel_wide(text),
            mentions::persistent_ask(text, false, 5, &[]),
            acknowledgements::mentioned_usernames(text),
        ));
    }),
    ("before sending", |text| {
        std::hint::black_box((
            outgoing::mentions_secret(text),
            outgoing::mentions_attachment(text),
            outgoing::mistyped_mention(text, &["ana", "ada.lovelace", "anna"], &["devs"]),
            outgoing::fix_mention(text, "an1", "ana"),
        ));
    }),
    ("notice", |text| {
        std::hint::black_box((notices::preview(text, 0), meetings::in_message(text)));
    }),
    ("emoji", |text| {
        std::hint::black_box(emoji::with_glyphs(text));
    }),
    ("links", |text| {
        std::hint::black_box((
            links::route(text, Some(SERVER), &["matty"]),
            links::mismatch(text, "https://example.com"),
            links::mismatch("example.org", text),
            links::opens_directly(text),
            deeplink::DeepLink::parse(text),
            invites::invite_link(text, SERVER, None),
            previews::is_web_page(text),
        ));
    }),
    ("typing", |text| {
        std::hint::black_box((
            mentions::Word::at_end(text).is_some(),
            mentions::complete(text, "", "ana"),
            writing::continue_list(text, text.len()).is_some(),
            writing::format_lines(text, 0..text.len(), writing::LineFormat::Numbers),
            writing::toggle_mark(text, 0..text.len(), "**"),
            slash::parse(text, slash::Place::Channel),
            search_terms::typed(text).is_some(),
            search_terms::tidy(text, |_| None),
        ));
    }),
    ("files", |text| {
        std::hint::black_box((
            file_text::table(text, ',').is_some(),
            file_text::pretty_json(text),
            file_text::fenced(text, ""),
        ));
    }),
    ("names", |text| {
        std::hint::black_box((
            replies::title(None, text),
            replies::fill(text, "a", Some("b"), "c"),
            choices::parse_words(text),
            choices::parse_links(text),
            invites::email_list(text),
            integrations::split_list(text),
            teams::normalize_domains(text),
            sidebar::group_name(text, "a", |_| None),
        ));
    }),
];

/// A message that names a person of their own every few bytes.
fn many_names(len: usize) -> String {
    let mut text = String::with_capacity(len + 16);
    let mut number = 0;
    while text.len() < len {
        text.push_str(&format!("@u{number} "));
        number += 1;
    }
    text
}

/// Each rule that looked a name up among all the names before it reads a
/// message once now: sixteen times the text takes about sixteen times the
/// processor time, where the code before the fix took over a hundred
/// (`Growth::squares`). The lengths are where that showed in a debug
/// build. Nothing bounds the time itself. `HOSTILE_REPORT=1` prints it.
#[test]
fn fixed_rules_read_a_message_once() {
    type Guard<'a> = (&'a str, &'a dyn Fn(&str), usize);
    let guards: [Guard<'_>; 3] = [
        (
            "acknowledgements: the usernames a message mentions",
            &|text| {
                std::hint::black_box(acknowledgements::mentioned_usernames(text));
            },
            4096,
        ),
        (
            "mentions: the handles a message mentions",
            &|text| {
                std::hint::black_box(mentions::mentioned_handles(text));
            },
            4096,
        ),
        // Every person of the server was looked up among the names.
        (
            "acknowledgements: who has yet to acknowledge",
            &|text| {
                let post = Post {
                    message: text.to_owned(),
                    ..Post::default()
                };
                let users: Vec<User> = acknowledgements::mentioned_usernames(text)
                    .into_iter()
                    .rev()
                    .map(|username| User {
                        id: username.clone(),
                        username,
                        ..User::default()
                    })
                    .collect();
                std::hint::black_box(acknowledgements::not_acknowledged(&post, &users).len());
            },
            4096,
        ),
    ];
    let mut failures = Vec::new();
    for (name, pass, small) in guards {
        let (small, large) = (many_names(small), many_names(small * 16));
        failures.extend(in_line_with_length(name, pass, &small, &large).err());
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Each worst case at 4 KB and at the longest post a server allows, 64
/// KB, through every rule: none may grow with the square of the length.
/// It runs in a release build (`cargo test --release -p matty-model --test
/// hostile worst`) or with `HOSTILE_LONG=1`; the guards above are what
/// every run checks.
#[test]
fn worst_cases_take_time_in_line_with_their_length() {
    if !thorough() {
        return;
    }
    let mut failures = Vec::new();
    for ((name, small), (_, large)) in worst(LONGEST_POST / 16)
        .into_iter()
        .zip(worst(LONGEST_POST))
    {
        for (pass_name, pass) in PASSES {
            let name = format!("{pass_name:<14} {name}");
            failures.extend(in_line_with_length(&name, pass, &small, &large).err());
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
