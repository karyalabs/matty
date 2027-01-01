//! Localization (#225): the UI's words come from Fluent files under
//! `locales/<tag>/`, one per area, looked up by id with [`t!`](crate::t).
//! English (`locales/en`) is the source; another language may leave ids
//! out and English stands in for them, one by one.
//!
//! The locale is the `MATTY_LOCALE` environment variable when set, else the
//! system's. Two pseudo-locales show what no language has to be written for:
//! `en-XA` is English with every letter accented and each string bracketed,
//! so text that skipped [`t!`](crate::t) stands out on screen, and `ar-XB`
//! is the same from right to left. A test also fails on hard-coded strings
//! in any file, but for the few it names that show none.

use std::cell::RefCell;
use std::sync::OnceLock;

use fluent_bundle::{FluentArgs, FluentBundle, FluentResource, FluentValue};
use gpui_kit::SharedString;
use gpuicn::locale::{Direction, UiText};
use unic_langid::{CharacterDirection, LanguageIdentifier};

/// Every language in `locales/`, by tag: `build.rs` joins `locales/<tag>/*.ftl`.
const LANGUAGES: &[(&str, &str)] = include!(concat!(env!("OUT_DIR"), "/locales.rs"));

const ENGLISH: Locale = Locale {
    tag: "en",
    pseudo: false,
};

/// Accented English, and the same from right to left.
const PSEUDO: [Locale; 2] = [
    Locale {
        tag: "en-XA",
        pseudo: true,
    },
    Locale {
        tag: "ar-XB",
        pseudo: true,
    },
];

/// A language Matty can show itself in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Locale {
    /// Its folder's name under `locales/`, such as `en`.
    pub tag: &'static str,
    /// English with marks on it, for tests and screenshots.
    pseudo: bool,
}

impl Locale {
    /// Which way its windows read.
    pub fn direction(self) -> Direction {
        let language: LanguageIdentifier = self.tag.parse().unwrap_or_default();
        match language.character_direction() {
            CharacterDirection::RTL => Direction::Rtl,
            _ => Direction::Ltr,
        }
    }
}

/// The locale [`init`] picked, for the threads that write text too: the sync
/// thread names days and channels.
static CHOSEN: OnceLock<Locale> = OnceLock::new();

struct Strings {
    locale: Locale,
    /// The locale's own strings, unless they are English's.
    own: Option<FluentBundle<FluentResource>>,
    english: FluentBundle<FluentResource>,
    plain_cache: std::collections::HashMap<String, SharedString>,
}

thread_local! {
    static STRINGS: RefCell<Option<Strings>> = const { RefCell::new(None) };
}

fn bundle(tag: &str, source: &str, direction: Direction) -> FluentBundle<FluentResource> {
    let lang: LanguageIdentifier = tag.parse().unwrap_or_default();
    let mut bundle = FluentBundle::new(vec![lang]);
    // An English name inside right-to-left text keeps its own order, and
    // leaves the words around it theirs.
    bundle.set_use_isolating(direction.is_rtl());
    let resource = match FluentResource::try_new(source.to_owned()) {
        Ok(resource) => resource,
        Err((resource, errors)) => {
            tracing::error!(?errors, tag, "locale file has errors");
            resource
        }
    };
    if let Err(errors) = bundle.add_resource(resource) {
        tracing::error!(?errors, tag, "locale file repeats ids");
    }
    bundle
}

impl Strings {
    fn new(locale: Locale) -> Self {
        let source = |tag| {
            let found = LANGUAGES.iter().find(|(listed, _)| *listed == tag);
            found.map(|(_, source)| *source)
        };
        let own = source(locale.tag).filter(|_| locale != ENGLISH);
        Self::from_sources(locale, own, source(ENGLISH.tag).unwrap_or_default())
    }

    fn from_sources(locale: Locale, own: Option<&str>, english: &str) -> Self {
        let direction = locale.direction();
        Self {
            locale,
            own: own.map(|source| bundle(locale.tag, source, direction)),
            english: bundle(ENGLISH.tag, english, direction),
            plain_cache: std::collections::HashMap::new(),
        }
    }

    /// The string for `id`, in English when the locale has none.
    fn text(&mut self, id: &str, args: &[(&str, FluentValue<'_>)]) -> SharedString {
        let plain = args.is_empty();
        if plain && let Some(cached) = self.plain_cache.get(id) {
            return cached.clone();
        }
        let own = self.own.as_ref();
        let Some(text) = own
            .and_then(|own| format(own, id, args))
            .or_else(|| format(&self.english, id, args))
        else {
            tracing::warn!(id, "no string for this id");
            return SharedString::from(id.to_owned());
        };
        let text = SharedString::from(match self.locale.pseudo {
            true => pseudo(&text),
            false => text,
        });
        if plain {
            self.plain_cache.insert(id.to_owned(), text.clone());
        }
        text
    }
}

/// The string `bundle` has for `id`, with `args` in it.
fn format(
    bundle: &FluentBundle<FluentResource>,
    id: &str,
    args: &[(&str, FluentValue<'_>)],
) -> Option<String> {
    let pattern = bundle.get_message(id)?.value()?;
    let args = (!args.is_empty()).then(|| {
        let mut fluent = FluentArgs::new();
        for (name, value) in args {
            fluent.set(*name, value.clone());
        }
        fluent
    });
    let mut errors = Vec::new();
    let text = bundle.format_pattern(pattern, args.as_ref(), &mut errors);
    if !errors.is_empty() {
        tracing::warn!(id, ?errors, "string did not format cleanly");
    }
    Some(text.into_owned())
}

/// The locale asked for: `MATTY_LOCALE`, else the system's.
pub(crate) fn requested() -> Option<String> {
    if let Ok(tag) = std::env::var("MATTY_LOCALE")
        && !tag.is_empty()
    {
        return Some(tag);
    }
    #[cfg(not(target_family = "wasm"))]
    {
        sys_locale::get_locale()
    }
    #[cfg(target_family = "wasm")]
    {
        web_sys::window().and_then(|window| window.navigator().language())
    }
}

/// The locale Matty shows for `requested`: that one, else another of the same
/// language (`fa` and `fa-IR`), else English.
pub fn negotiate(requested: Option<&str>) -> Locale {
    let tags = LANGUAGES.iter().map(|(tag, _)| *tag);
    let requested = requested.unwrap_or_default();
    pick(requested, tags)
}

fn pick(requested: &str, tags: impl Iterator<Item = &'static str> + Clone) -> Locale {
    // A Unix locale: `fa_IR.UTF-8`.
    let tag = requested.split(['.', '@']).next().unwrap_or_default();
    let Ok(wanted) = tag.parse::<LanguageIdentifier>() else {
        return ENGLISH;
    };
    if let Some(pseudo) = PSEUDO.into_iter().find(|pseudo| wanted == pseudo.tag) {
        return pseudo;
    }
    let same_language = |tag: &&str| {
        tag.parse::<LanguageIdentifier>()
            .is_ok_and(|listed| listed.language == wanted.language)
    };
    let tag = tags
        .clone()
        .find(|tag| wanted == *tag)
        .or_else(|| tags.clone().find(same_language));
    tag.map_or(ENGLISH, |tag| Locale { tag, pseudo: false })
}

/// Picks the locale at launch, before any window opens.
pub fn init() -> Locale {
    let requested = requested();
    let locale = *CHOSEN.get_or_init(|| negotiate(requested.as_deref()));
    tracing::info!(requested = ?requested, locale = locale.tag, "locale");
    use_here(locale);
    locale
}

/// Shows `locale` on this thread alone, as a test does.
pub(crate) fn use_here(locale: Locale) {
    crate::clock::forget_long_dates();
    STRINGS.with(|cell| *cell.borrow_mut() = Some(Strings::new(locale)));
}

fn with_strings<T>(f: impl FnOnce(&mut Strings) -> T) -> T {
    STRINGS.with(|cell| {
        let mut cell = cell.borrow_mut();
        let chosen = || Strings::new(CHOSEN.get().copied().unwrap_or(ENGLISH));
        f(cell.get_or_insert_with(chosen))
    })
}

/// Hands gpuicn's built-in strings ("Close", "Search emoji"…) and its layout
/// direction to the current locale. `locales/en/components.ftl` is their
/// source for a translation; English itself keeps gpuicn's own words, except
/// that a message that failed reads "Not sent." as everywhere else in Matty,
/// with the reason under it (`post_row`).
pub fn install_builtin(cx: &mut gpui_kit::App) {
    let locale = with_strings(|strings| strings.locale);
    gpuicn::locale::set_direction(cx, locale.direction());
    if locale.pseudo {
        gpuicn::locale::set_strings(cx, |text| Some(pseudo(&text.english()).into()));
    } else {
        gpuicn::locale::set_strings(cx, |text| {
            if matches!(text, UiText::MessageFailed) {
                return Some(crate::t!("chan-not-sent-row"));
            }
            component_text(text)
        });
    }
}

/// The current language's own string for a word gpuicn draws, by its key;
/// `None` in English.
fn component_text(text: &UiText) -> Option<SharedString> {
    with_strings(|strings| strings.own.is_some().then_some(()))?;
    // Not inside `with_strings`: the names of days and months are texts too.
    let args = component_args(text);
    with_strings(|strings| component(strings.own.as_ref()?, text, &args))
}

fn component(
    bundle: &FluentBundle<FluentResource>,
    text: &UiText,
    args: &[(&str, FluentValue<'_>)],
) -> Option<SharedString> {
    format(bundle, &format!("ui-{}", text.key()), args).map(Into::into)
}

/// The values a word gpuicn draws carries, by the names a translation has
/// for them.
fn component_args(text: &UiText) -> Vec<(&'static str, FluentValue<'static>)> {
    let word = |text: &SharedString| FluentValue::from(text.to_string());
    let day = |weekday: &u8| FluentValue::from(crate::clock::weekday(*weekday).to_string());
    let long = |month: &u8| FluentValue::from(crate::clock::month(*month).to_string());
    match text {
        UiText::Required(name)
        | UiText::InvalidSelection(name)
        | UiText::Remove(name)
        | UiText::RetryUpload(name)
        | UiText::ImageViewer(name)
        | UiText::LoadImageFrom(name)
        | UiText::JumpToMessageFrom(name)
        | UiText::OriginallyPostedIn(name)
        | UiText::QuotedMessageFrom(name) => vec![("name", word(name))],
        UiText::TimeField(time) => vec![("time", word(time))],
        UiText::Uploading(percent)
        | UiText::Zoom(percent)
        | UiText::ZoomActualSize(percent)
        | UiText::ZoomFitWidth(percent)
        | UiText::ZoomFitWindow(percent) => vec![("percent", (*percent).into())],
        UiText::NewMessages(count) => vec![("count", (*count).into())],
        UiText::SkinToneName(tone) => vec![("tone", (*tone).into())],
        UiText::Weekday(weekday) => vec![("weekday", day(weekday))],
        UiText::WeekdayShort(weekday) => vec![(
            "weekday",
            crate::clock::weekday_min(*weekday).to_string().into(),
        )],
        UiText::Month(month) => vec![("month", long(month))],
        UiText::MonthYear { month, year } => vec![("month", long(month)), ("year", (*year).into())],
        UiText::LongDate {
            weekday,
            month,
            day: date,
            year,
        } => vec![
            ("weekday", day(weekday)),
            ("month", long(month)),
            ("day", (*date).into()),
            ("year", (*year).into()),
        ],
        UiText::ShortDate { month, day, year } => vec![
            (
                "month",
                crate::clock::month_short(*month).to_string().into(),
            ),
            ("day", (*day).into()),
            ("year", (*year).into()),
        ],
        UiText::Position { index, count } => {
            vec![("index", (*index).into()), ("count", (*count).into())]
        }
        UiText::Names(names) => {
            let (last, rest) = match names.split_last() {
                Some((last, rest)) => (last.to_string(), rest.join(", ")),
                None => Default::default(),
            };
            vec![
                ("count", names.len().into()),
                ("rest", rest.into()),
                ("last", last.into()),
            ]
        }
        UiText::SortInstructions { previous, next } => {
            vec![("previous", word(previous)), ("next", word(next))]
        }
        UiText::SortGroup {
            label,
            previous,
            next,
        } => vec![
            ("name", word(label)),
            ("previous", word(previous)),
            ("next", word(next)),
        ],
        UiText::Moved {
            label,
            position,
            count,
            group,
        } => vec![
            ("name", word(label)),
            ("position", (*position).into()),
            ("count", (*count).into()),
            ("group", group.as_ref().map_or("none".into(), word)),
        ],
        _ => Vec::new(),
    }
}

/// The text for `id` with `args`, in the current locale. A missing id
/// shows as itself, so it is easy to spot.
pub fn text(id: &str, args: &[(&str, FluentValue<'_>)]) -> SharedString {
    with_strings(|strings| strings.text(id, args))
}

/// The text of the one of `ids` whose English is `english`, in the current
/// locale: for sentences the crates below the app write.
pub(crate) fn same_as(english: &str, ids: &[&'static str]) -> Option<SharedString> {
    with_strings(|strings| {
        let same = |id: &&&str| format(&strings.english, id, &[]).as_deref() == Some(english);
        let id = ids.iter().find(same)?;
        Some(strings.text(id, &[]))
    })
}

/// `text` in the pseudo-locale: accented letters, a third longer, in
/// brackets, so clipping and untranslated text both show.
pub fn pseudo(text: &str) -> String {
    let accented: String = text
        .chars()
        .map(|c| match c {
            'a' => 'á',
            'e' => 'é',
            'i' => 'í',
            'o' => 'ö',
            'u' => 'ü',
            'c' => 'ç',
            'n' => 'ñ',
            'y' => 'ý',
            'A' => 'Å',
            'E' => 'É',
            'I' => 'Î',
            'O' => 'Ö',
            'U' => 'Û',
            'C' => 'Ç',
            'N' => 'Ñ',
            other => other,
        })
        .collect();
    let padding = "·".repeat(text.chars().count() / 3);
    format!("[{accented}{padding}]")
}

/// The UI text for a Fluent id, in the current locale:
/// `t!("word-done")`, or with named values,
/// `t!("emoji-manager-listed", count = 3)`.
#[macro_export]
macro_rules! t {
    ($id:literal) => {
        $crate::i18n::text($id, &[])
    };
    ($id:literal, $($name:ident = $value:expr),+ $(,)?) => {
        $crate::i18n::text($id, &[$((stringify!($name), ::std::convert::Into::into($value))),+])
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    fn english_source() -> &'static str {
        LANGUAGES.iter().find(|(tag, _)| *tag == "en").unwrap().1
    }

    #[test]
    fn english_formats_values_and_pseudo_marks_everything() {
        assert_eq!(t!("word-done"), "Done");
        assert_eq!(t!("emoji-manager-listed", count = 3), "On this server (3)");
        assert_eq!(
            t!("emoji-manager-name-taken", name = "shipit"),
            "There's already an emoji called :shipit:."
        );
        assert_eq!(text("no-such-id", &[]), "no-such-id");
        assert_eq!(pseudo("Done"), "[Döñé·]");
    }

    #[test]
    fn a_locale_is_the_one_asked_for_or_its_language_or_english() {
        let pick = |wanted| pick(wanted, ["en", "fa-IR", "pt-BR", "pt-PT"].into_iter()).tag;
        for (wanted, tag) in [
            ("fa-IR", "fa-IR"),
            ("fa", "fa-IR"),
            ("fa_AF.UTF-8", "fa-IR"),
            ("pt-pt", "pt-PT"),
            ("pt", "pt-BR"),
            ("en-GB", "en"),
            ("de-DE", "en"),
            ("C.UTF-8", "en"),
            ("", "en"),
            ("en-xa", "en-XA"),
            ("ar-XB", "ar-XB"),
            ("ar", "en"),
        ] {
            assert_eq!(pick(wanted), tag, "for {wanted:?}");
        }
        assert_eq!(negotiate(None), ENGLISH);
        for (tag, direction) in [
            ("en", Direction::Ltr),
            ("en-XA", Direction::Ltr),
            ("ar-XB", Direction::Rtl),
            ("fa-IR", Direction::Rtl),
            ("he", Direction::Rtl),
        ] {
            let locale = Locale { tag, pseudo: false };
            assert_eq!(locale.direction(), direction, "{tag}");
        }
    }

    /// A language says what it has, and English the rest, with its values.
    #[test]
    fn english_stands_in_for_what_a_language_leaves_out() {
        let persian = Locale {
            tag: "fa-IR",
            pseudo: false,
        };
        let mut strings = Strings::from_sources(
            persian,
            Some("done = تمام\nhello = سلام { $name }"),
            "done = Done\nhello = Hi { $name }\nleft = { $count } left",
        );
        assert_eq!(strings.text("done", &[]), "تمام");
        // A name keeps its own order inside a line that reads the other way.
        assert_eq!(
            strings.text("hello", &[("name", "Ada".into())]),
            "سلام \u{2068}Ada\u{2069}"
        );
        assert_eq!(
            strings.text("left", &[("count", 3.into())]),
            "\u{2068}3\u{2069} left"
        );
        assert_eq!(strings.text("nowhere", &[]), "nowhere");
    }

    /// `components.ftl` says what gpuicn does, so that a translator reads
    /// the words that show.
    #[test]
    fn components_have_gpuicns_own_words() {
        let english = english_source();
        let bundle = bundle("en", english, Direction::Ltr);
        let word = || SharedString::from("Ada");
        let mut covered = std::collections::BTreeSet::new();
        for text in components(&word) {
            covered.insert(format!("ui-{}", text.key()));
            assert_eq!(
                component(&bundle, &text, &component_args(&text)),
                Some(text.english()),
                "ui-{}",
                text.key()
            );
        }
        let listed = regex::Regex::new(r"(?m)^(ui-[a-z0-9-]+) =").unwrap();
        for id in listed.captures_iter(english) {
            assert!(covered.contains(&id[1]), "gpuicn has no {}", &id[1]);
        }
    }

    /// gpuicn's words in a language of their own, also those that hold the
    /// name of a day or month, which is a text itself.
    #[test]
    fn components_read_in_a_translation() {
        let german = Locale {
            tag: "de",
            pseudo: false,
        };
        let english = english_source();
        assert_eq!(component_text(&UiText::Close), None);
        let strings = Strings::from_sources(german, Some(english), english);
        STRINGS.with(|cell| *cell.borrow_mut() = Some(strings));
        for text in components(&|| "Ada".into()) {
            assert_eq!(component_text(&text), Some(text.english()));
        }
        STRINGS.with(|cell| *cell.borrow_mut() = None);
    }

    /// One of each word gpuicn draws, and more where its form depends on a
    /// value.
    fn components(word: &dyn Fn() -> SharedString) -> Vec<UiText> {
        use UiText::*;
        let mut all = vec![
            Close,
            CloseNotification,
            Loading,
            ReadOnly,
            OneTimeCode,
            InvalidValue,
            Unavailable,
            NoResults,
            NoItems,
            ListInstructions,
            MultiSelectInstructions,
            Selection,
            SelectPlaceholder,
            Navigation,
            ToggleSidebar,
            CurrentDestination,
            Expanded,
            Collapsed,
            Cut,
            Copy,
            Paste,
            SelectAll,
            DecreaseValue,
            IncreaseValue,
            Minimize,
            Maximize,
            Restore,
            UploadFailed,
            PreviousMonth,
            NextMonth,
            Today,
            PickDate,
            PickDateTime,
            Hour,
            Am,
            Pm,
            DayPeriod,
            Minute,
            Done,
            Carousel,
            PreviousSlide,
            NextSlide,
            SearchCommands,
            Commands,
            CommandPalette,
            Message,
            People,
            Channels,
            Emoji,
            Suggestions,
            LoadImage,
            ExpandPreview,
            CollapsePreview,
            RemovePreview,
            Attachment,
            Jump,
            ShowMore,
            ShowLess,
            CopyCode,
            Copied,
            SearchEmoji,
            SearchResults,
            FrequentlyUsed,
            RecentlyUsed,
            CustomEmoji,
            EmojiCategories,
            NoEmoji,
            SkinTone,
            SearchGifs,
            Gifs,
            NoGifs,
            PreviousImage,
            NextImage,
            Image,
            ZoomOut,
            ZoomIn,
            ActualSize,
            FitWidth,
            FitWindow,
            MessageFailed,
            Retry,
            Delete,
            AddReaction,
            JumpToLatest,
            StatusOnline,
            StatusAway,
            StatusDnd,
            StatusOffline,
            ClearSelection,
            ShowOptions,
            ColorHue,
            ColorChroma,
            ColorLightness,
            Required(word()),
            InvalidSelection(word()),
            Uploading(40),
            Remove(word()),
            RetryUpload(word()),
            Weekday(3),
            Month(12),
            WeekdayShort(3),
            MonthYear {
                month: 2,
                year: 2027,
            },
            LongDate {
                weekday: 3,
                month: 12,
                day: 16,
                year: 2026,
            },
            ShortDate {
                month: 12,
                day: 6,
                year: 2026,
            },
            TimeField(word()),
            LoadImageFrom(word()),
            JumpToMessageFrom(word()),
            OriginallyPostedIn(word()),
            QuotedMessageFrom(word()),
            ImageViewer(word()),
            Position { index: 2, count: 5 },
            Zoom(50),
            ZoomActualSize(50),
            ZoomFitWidth(50),
            ZoomFitWindow(50),
            NewMessages(1),
            NewMessages(7),
            Names(vec![]),
            Names(vec![word()]),
            Names(vec![word(), "Bo".into()]),
            Names(vec![word(), "Bo".into(), "Cy".into()]),
            SortInstructions {
                previous: word(),
                next: "Down".into(),
            },
            SortGroup {
                label: word(),
                previous: "Up".into(),
                next: "Down".into(),
            },
            Moved {
                label: word(),
                position: 1,
                count: 2,
                group: None,
            },
            Moved {
                label: word(),
                position: 1,
                count: 2,
                group: Some("Main".into()),
            },
        ];
        all.extend((0..6).map(SkinToneName));
        all
    }

    /// Every month and weekday has its names.
    #[test]
    fn dates_have_every_name() {
        for month in 1..=12 {
            assert!(!crate::clock::month(month).contains('-'));
            assert!(!crate::clock::month_short(month).contains('-'));
        }
        for weekday in 0..7 {
            assert!(!crate::clock::weekday(weekday).contains('-'));
            assert!(!crate::clock::weekday_short(weekday).contains('-'));
            assert!(!crate::clock::weekday_min(weekday).contains('-'));
        }
    }

    /// Every `t!` id in the source has an English string, and the English
    /// file parses with no errors.
    #[test]
    fn every_id_has_english() {
        let resource = FluentResource::try_new(english_source().to_owned())
            .unwrap_or_else(|(_, errors)| panic!("locales/en: {errors:?}"));
        let mut english = FluentBundle::new(vec![LanguageIdentifier::default()]);
        english.add_resource(resource).expect("no repeated ids");
        let id = regex::Regex::new(r#"(?:^|[^\w])t!\(\s*"([a-z0-9-]+)""#).unwrap();
        // A setting's words are named after it (`Row::named`).
        let setting =
            regex::Regex::new(r#"(?:Row::named|local_row|synced_row)\(\s*"([a-z0-9-]+)""#).unwrap();
        let mut settings = 0;
        for (file, source) in sources() {
            let ids = id.captures_iter(&source).map(|found| found[1].to_owned());
            let named = setting.captures_iter(&source).flat_map(|found| {
                settings += 1;
                [String::new(), "-detail".into()].map(|end| format!("prefs-{}{end}", &found[1]))
            });
            for id in ids.chain(named) {
                assert!(
                    english.has_message(&id),
                    "{file}: no English string for {id}"
                );
            }
        }
        assert!(settings > 50, "the settings are still found: {settings}");
    }

    /// Files that put no words of their own on screen, each with what its
    /// English is. Everything else is read for words that skip `t!`.
    const NOT_SHOWN: [(&str, &str); 17] = [
        ("preview.rs", "made-up data"),
        ("actions.rs", "keys of the keymap, which `name_of` words"),
        ("contrast.rs", "the table in docs/accessibility/contrast.md"),
        ("web_keys.rs", "the browser's names for keys"),
        (
            "report.rs",
            "a bug report, in English, and the system's name in About",
        ),
        ("logging.rs", "the log"),
        ("fd_limit.rs", "the log"),
        ("instance.rs", "the log, and a folder"),
        ("instance/windows.rs", "the log"),
        ("browser.rs", "the log"),
        ("lockfile.rs", "Cargo.lock"),
        ("login_item.rs", "files for the system"),
        ("url_handler.rs", "files for the system"),
        ("secrets.rs", "names in the keychain"),
        ("idle/linux.rs", "D-Bus names"),
        ("web_storage.rs", "the log"),
        ("web_clipboard.rs", "the browser's names"),
    ];

    /// No file has UI text outside `t!`: a string literal with a word in
    /// it, outside tests, logs and element ids.
    #[test]
    fn no_file_has_hard_coded_strings() {
        // To its closing quote, or to the backslash that carries it on.
        let literal = regex::Regex::new(r#""((?:[^"\\]|\\.)*)(?:"|\\$)"#).unwrap();
        let lookup = regex::Regex::new(r"(?:^|[^\w])t!\(").unwrap();
        let wordy = regex::Regex::new(r"[A-Za-z]{2,}[ ,!?…]| \(?[A-Za-z]{2,}|^[A-Z][a-z]").unwrap();
        // A test module with its body; rustfmt closes it in the first column.
        let tests = regex::Regex::new(
            r"(?ms)^#\[cfg\((?:all\()?test\b[^\n]*\n(?:#\[[^\n]*\n)*(?:pub(?:\(crate\))? )?mod \w+ \{.*?^\}$",
        )
        .unwrap();
        // A log call, which may run over several lines: its text, and what
        // its parentheses hold up to three deep.
        let inside = (0..3).fold(String::new(), |deeper, _| {
            format!(r#"(?:[^"()]|"(?:[^"\\]|\\.)*"|\({deeper}\))*"#)
        });
        let logged = regex::Regex::new(&format!(r"tracing::\w+!\({inside}\)")).unwrap();
        let blank = |cut: &regex::Captures| "\n".repeat(cut[0].matches('\n').count());
        // The pattern of a match arm, which compares and shows nothing.
        let pattern =
            regex::Regex::new(r#"^\s*(?:\| )?(?:Some\()?"[^"]*"\)?(?: \| "[^"]*")*(?: =>| if |$)"#)
                .unwrap();
        // A name for a machine: `NameOwnerChanged`.
        let identifier = regex::Regex::new(r"^[A-Z]\w*[a-z][A-Z]\w*$").unwrap();
        // A key of an action or a keymap row, a log line, or what a bug says
        // when it stops Matty: the literal with the call that takes it.
        let keyed = regex::Regex::new(
            r#"(?:shortcut_for|refused_offline|say_offline|scheduling_unavailable|LinkOutcome::Dropped|\.expect|panic!|Error::other)\("[^"]*"|failure\.action\(\) [!=]= Some\("[^"]*"|action: "[a-z ]*"(?: \| "[a-z ]*")*"#,
        )
        .unwrap();
        let mut found = Vec::new();
        for (file, source) in sources() {
            if file.ends_with("_tests.rs") || NOT_SHOWN.iter().any(|(name, _)| *name == file) {
                continue;
            }
            let code = tests.replace_all(&source, blank);
            let code = logged.replace_all(&code, blank);
            let code = keyed.replace_all(&code, blank);
            for (number, line) in code.lines().enumerate() {
                let trimmed = line.trim_start();
                // Names, keys and log text are not UI text; a line that
                // shows a name as is says so with `i18n-ignore`.
                let skipped = trimmed.starts_with("//")
                    || trimmed.starts_with("#[")
                    || lookup.is_match(line)
                    || line.contains("i18n-ignore")
                    || line.contains("debug_struct(")
                    || trimmed.starts_with(".field(");
                if skipped {
                    continue;
                }
                let compared = pattern.find(line).map_or(0, |arm| {
                    // A literal alone on its line is a value.
                    let alone = line.len() == arm.end() && !trimmed.starts_with('|');
                    if alone { 0 } else { arm.end() }
                });
                for text in literal.captures_iter(&line[compared..]) {
                    let name = &text[1] == "Matty"
                        || text[1].starts_with("data:")
                        || identifier.is_match(&text[1]);
                    if wordy.is_match(&text[1]) && !name {
                        found.push(format!("{file}:{}: {}", number + 1, &text[1]));
                    }
                }
            }
        }
        assert!(
            found.is_empty(),
            "hard-coded UI strings:\n{}",
            found.join("\n")
        );
    }

    /// Each source file by its path under `src/`.
    fn sources() -> Vec<(String, String)> {
        let mut files = Vec::new();
        let src = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src"));
        let mut dirs = vec![src.to_owned()];
        while let Some(dir) = dirs.pop() {
            for entry in std::fs::read_dir(&dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    dirs.push(path);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    let name = path.strip_prefix(src).unwrap().to_string_lossy();
                    let name = name.replace('\\', "/");
                    files.push((name, std::fs::read_to_string(&path).unwrap()));
                }
            }
        }
        files
    }
}
