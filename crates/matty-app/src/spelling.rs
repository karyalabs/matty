//! Spell checking in the composers (#224): misspelled words get gpuicn's
//! wavy underline a moment after typing stops, and right-clicking one
//! offers the checker's suggestions, "Add to Dictionary", which Matty
//! remembers, and "Ignore Spelling", until Matty quits.
//!
//! The checker is `matty-spell`'s: the platform's on macOS, the Hunspell
//! dictionary for the user's language on Linux. Without one, nothing is
//! underlined.

use std::{cell::RefCell, rc::Rc, time::Duration};

use gpui_kit::{App, AppContext as _, Entity, SharedString, Task, WeakEntity};
use matty_spell::Speller;

use crate::settings::SettingsStore;
use crate::t;
use crate::ui::composer::ComposerState;
use crate::ui::input::InputEvent;

/// How long typing has to pause before the draft is checked.
const PAUSE: Duration = Duration::from_millis(250);

/// How long after that the menu's suggestions are worked out, so that a word
/// still being typed costs nothing.
const AHEAD_PAUSE: Duration = Duration::from_secs(1);

/// With more misspelled words than this, the draft is more likely in another
/// language than the dictionary, and nothing is worked out ahead.
const AHEAD_WORDS: usize = 3;

/// How many suggestions the menu offers.
const SUGGESTIONS: usize = 5;

/// Stops underlining a word until Matty quits.
#[derive(Clone, PartialEq, Debug, gpui_kit::Action)]
#[action(namespace = matty, no_json)]
pub struct IgnoreSpelling {
    pub word: SharedString,
}

/// Never underlines `word` again, as the desktop app's "Add to
/// Dictionary" does; the settings keep it.
#[derive(Clone, PartialEq, Debug, gpui_kit::Action)]
#[action(namespace = matty, no_json)]
pub struct AddToDictionary {
    pub word: SharedString,
}

/// The checker, loaded on the first check, and the composers it watches.
#[derive(Default)]
struct Spelling {
    /// `None` until loaded; then `None` inside when there is no checker.
    speller: Option<Option<Rc<RefCell<Speller>>>>,
    loading: Option<Task<()>>,
    /// The words of "Ignore Spelling", for each checker loaded.
    ignored: Vec<SharedString>,
    composers: Vec<WeakEntity<ComposerState>>,
}

impl gpui_kit::Global for Spelling {}

/// The checker, or `None` until it is loaded: a dictionary takes up to a
/// tenth of a second to read. Every draft is checked once it is.
fn speller(cx: &mut App) -> Option<Rc<RefCell<Speller>>> {
    let spelling = cx.default_global::<Spelling>();
    if let Some(loaded) = &spelling.speller {
        return loaded.clone();
    }
    if spelling.loading.is_none() {
        let language = language(cx);
        let load = cx.background_spawn(async move {
            match language {
                Some(language) => Speller::for_language(&language),
                None => Speller::system(),
            }
        });
        let loading = cx.spawn(async move |cx| {
            let speller = load.await;
            cx.update(|cx| loaded(speller, cx));
        });
        cx.default_global::<Spelling>().loading = Some(loading);
    }
    None
}

fn loaded(mut speller: Option<Speller>, cx: &mut App) {
    let added = dictionary(cx);
    let spelling = cx.default_global::<Spelling>();
    match &mut speller {
        Some(speller) => {
            for word in &added {
                speller.ignore(word);
            }
            for word in &spelling.ignored {
                speller.ignore(word);
            }
        }
        None => tracing::info!("no spell checker for this language; drafts are not checked"),
    }
    spelling.speller = Some(speller.map(|speller| Rc::new(RefCell::new(speller))));
    if let Some(loading) = spelling.loading.take() {
        loading.detach();
    }
    underline_all(cx);
}

/// Checks `composer`'s draft as the user types.
pub(crate) fn check(composer: &Entity<ComposerState>, cx: &mut App) {
    let spelling = cx.default_global::<Spelling>();
    spelling
        .composers
        .retain(|composer| composer.upgrade().is_some());
    spelling.composers.push(composer.downgrade());
    if !cx.has_global::<IgnoreRegistered>() {
        cx.set_global(IgnoreRegistered);
        cx.on_action(|action: &IgnoreSpelling, cx| {
            let spelling = cx.default_global::<Spelling>();
            spelling.ignored.push(action.word.clone());
            ignore(&action.word, cx);
        });
        cx.on_action(|action: &AddToDictionary, cx| add_to_dictionary(&action.word, cx));
        // Turning checking off clears the underlines; on, checks again.
        // Another language loads its dictionary and checks again.
        // A word taken out of the dictionary in Settings (#1830) loads the
        // checker again, since it can't forget one word.
        if let Some(store) = SettingsStore::try_global(cx) {
            let mut was = (enabled(cx), language(cx));
            let mut words = dictionary(cx);
            cx.observe(&store, move |_, cx| {
                let now = (enabled(cx), language(cx));
                let now_words = dictionary(cx);
                let removed = words.iter().any(|word| !now_words.contains(word));
                words = now_words;
                if now != was || removed {
                    if now.1 != was.1 || removed {
                        let spelling = cx.default_global::<Spelling>();
                        spelling.speller = None;
                        spelling.loading = None;
                    }
                    was = now;
                    underline_all(cx);
                }
            })
            .detach();
        }
    }

    composer.update(cx, |state, cx| {
        state.set_on_misspelling_menu(
            |menu, _, cx| {
                let Some(speller) = speller(cx) else {
                    return;
                };
                let word = menu.word().clone();
                let suggestions = speller.borrow().suggestions(&word, SUGGESTIONS);
                for suggestion in suggestions {
                    menu.suggestion(suggestion);
                }
                menu.separator();
                menu.item(
                    t!("spelling-add"),
                    Box::new(AddToDictionary { word: word.clone() }),
                );
                menu.item(t!("spelling-ignore"), Box::new(IgnoreSpelling { word }));
            },
            cx,
        );
    });

    let input = composer.read(cx).input().clone();
    let weak = composer.downgrade();
    let pending: Rc<RefCell<Option<Task<()>>>> = Rc::default();
    let recheck = move |cx: &mut App| {
        let weak = weak.clone();
        let task = cx.spawn(async move |cx| {
            cx.background_executor().timer(PAUSE).await;
            cx.update(|cx| {
                if let Some(composer) = weak.upgrade() {
                    underline(&composer, cx);
                }
            });
            cx.background_executor().timer(AHEAD_PAUSE).await;
            let corrections = cx.update(|cx| {
                let composer = weak.upgrade()?;
                correct_ahead(&composer, cx)
            });
            if let Some(corrections) = corrections {
                corrections.await;
            }
        });
        // A newer edit restarts the wait.
        pending.replace(Some(task));
    };
    // Typing moves the underlines with the text (gpuicn follows each edit)
    // until the check runs again. Replacing the whole text, as sending or
    // restoring a draft does, says nothing of an edit, so the old marks
    // would stay where they were, or underline the placeholder: they go at
    // once, and the new text is checked after the pause.
    let edited = Rc::new(std::cell::Cell::new(false));
    let seen = Rc::new(RefCell::new(input.read(cx).value()));
    cx.subscribe(&input, {
        let edited = edited.clone();
        let recheck = recheck.clone();
        move |_, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                edited.set(true);
                recheck(cx);
            }
        }
    })
    .detach();
    let weak = composer.downgrade();
    cx.observe(&input, move |input, cx| {
        let value = input.read(cx).value();
        if *seen.borrow() == value {
            return;
        }
        seen.replace(value);
        if !edited.replace(false)
            && let Some(composer) = weak.upgrade()
        {
            composer.update(cx, |state, cx| state.set_misspellings(Vec::new(), cx));
            recheck(cx);
        }
    })
    .detach();
}

/// Marker that the ignore action has a handler.
struct IgnoreRegistered;

impl gpui_kit::Global for IgnoreRegistered {}

/// Whether Settings has spell checking on.
fn enabled(cx: &App) -> bool {
    crate::settings::get(cx).check_spelling
}

/// The dictionary Settings picked, if any.
fn language(cx: &App) -> Option<String> {
    crate::settings::get(cx).spelling_language.clone()
}

/// The installed dictionaries Settings offers, found once.
pub(crate) fn installed_languages() -> &'static [String] {
    static INSTALLED: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    INSTALLED.get_or_init(matty_spell::installed_languages)
}

/// Underlines the draft's misspelled words, or none with checking off.
fn underline(composer: &Entity<ComposerState>, cx: &mut App) {
    if !enabled(cx) {
        composer.update(cx, |state, cx| state.set_misspellings(Vec::new(), cx));
        return;
    }
    let Some(speller) = speller(cx) else {
        composer.update(cx, |state, cx| state.set_misspellings(Vec::new(), cx));
        return;
    };
    let text = composer.read(cx).value(cx);
    let ranges = speller.borrow().misspelled(&text);
    composer.update(cx, |state, cx| state.set_misspellings(ranges, cx));
}

/// Works out the suggestions for the draft's misspelled words, so that the
/// menu has them when it opens.
fn correct_ahead(composer: &Entity<ComposerState>, cx: &mut App) -> Option<Task<()>> {
    let speller = speller(cx)?;
    let composer = composer.read(cx);
    let text = composer.value(cx);
    let ranges = composer.misspellings().read(cx).ranges();
    if ranges.len() > AHEAD_WORDS {
        return None;
    }
    let words: Vec<_> = ranges
        .iter()
        .filter_map(|range| text.get(range.clone()))
        .filter_map(|word| Some((word.to_owned(), speller.borrow().corrector_for(word)?)))
        .collect();
    if words.is_empty() {
        return None;
    }
    let corrections = cx.background_spawn(async move {
        words
            .into_iter()
            .map(|(word, corrector)| {
                let corrections = corrector.corrections(&word);
                (word, corrections)
            })
            .collect::<Vec<_>>()
    });
    Some(cx.spawn(async move |_| {
        for (word, corrections) in corrections.await {
            speller.borrow().remember_corrections(word, corrections);
        }
    }))
}

/// Checks every open draft again.
fn underline_all(cx: &mut App) {
    let composers: Vec<_> = cx
        .default_global::<Spelling>()
        .composers
        .iter()
        .filter_map(WeakEntity::upgrade)
        .collect();
    for composer in composers {
        underline(&composer, cx);
    }
}

/// Ignores `word` and checks every draft again without it.
fn ignore(word: &str, cx: &mut App) {
    // One still loading reads the ignored words once it has.
    let Some(speller) = speller(cx) else {
        return;
    };
    speller.borrow_mut().ignore(word);
    underline_all(cx);
}

fn dictionary(cx: &App) -> Vec<String> {
    crate::settings::get(cx).dictionary.clone()
}

/// Ignores `word` from now on, and keeps it in the settings so it stays
/// ignored after Matty restarts.
fn add_to_dictionary(word: &str, cx: &mut App) {
    crate::settings::change(cx, |settings| {
        if !settings.dictionary.iter().any(|known| known == word) {
            settings.dictionary.push(word.to_owned());
        }
    });
    ignore(word, cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// matty-spell's test dictionary, so the result does not depend on the
    /// machine's.
    fn use_test_dictionary(cx: &mut App) {
        let speller = Speller::from_hunspell(
            include_str!("../../matty-spell/tests/fixtures/en_test.aff"),
            include_str!("../../matty-spell/tests/fixtures/en_test.dic"),
        )
        .expect("the test dictionary reads");
        cx.default_global::<Spelling>().speller = Some(Some(Rc::new(RefCell::new(speller))));
    }

    #[gpui_kit::test]
    fn drafts_are_underlined_once_typing_pauses(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            crate::init_for_tests(cx);
            use_test_dictionary(cx);
        });
        let (composer, cx) = cx.add_window_view(|window, cx| ComposerState::new(4, window, cx));
        cx.update(|_, cx| check(&composer, cx));
        let underlined = |cx: &mut gpui_kit::VisualTestContext| {
            cx.update(|_, cx| {
                let composer = composer.read(cx);
                let text = composer.value(cx);
                composer
                    .misspellings()
                    .read(cx)
                    .ranges()
                    .iter()
                    .map(|range| text[range.clone()].to_string())
                    .collect::<Vec<_>>()
            })
        };
        cx.update(|window, cx| {
            use gpui_kit::Focusable as _;
            let input = composer.read(cx).input().clone();
            input.read(cx).focus_handle(cx).focus(window, cx);
        });
        cx.simulate_input("the qick brown, `qick` hello");
        // Not before the pause.
        cx.run_until_parked();
        assert!(underlined(cx).is_empty());
        cx.executor().advance_clock(PAUSE);
        cx.run_until_parked();
        assert_eq!(underlined(cx), ["qick"]);

        cx.update(|window, cx| {
            window.dispatch_action(
                Box::new(IgnoreSpelling {
                    word: "qick".into(),
                }),
                cx,
            )
        });
        cx.run_until_parked();
        assert!(
            underlined(cx).is_empty(),
            "ignored words are not underlined"
        );

        cx.simulate_input(" wrold");
        cx.executor().advance_clock(PAUSE);
        cx.run_until_parked();
        assert_eq!(underlined(cx), ["wrold"]);

        // Sending clears the text: its marks go with it, at once, and never
        // underline the placeholder.
        cx.update(|window, cx| {
            composer.update(cx, |composer, cx| composer.set_value("", window, cx))
        });
        cx.run_until_parked();
        assert!(underlined(cx).is_empty(), "a cleared draft has no marks");
        cx.update(|window, cx| {
            composer.update(cx, |composer, cx| {
                composer.set_value("sme wrold", window, cx)
            })
        });
        cx.run_until_parked();
        assert!(
            underlined(cx).is_empty(),
            "a restored draft drops the old marks before it is checked"
        );
        cx.executor().advance_clock(PAUSE);
        cx.run_until_parked();
        assert_eq!(underlined(cx), ["sme", "wrold"]);
        cx.update(|window, cx| {
            composer.update(cx, |composer, cx| {
                composer.set_value(" hello wrold", window, cx)
            })
        });
        cx.executor().advance_clock(PAUSE);
        cx.run_until_parked();
        assert_eq!(underlined(cx), ["wrold"]);

        // A longer pause works out the menu's suggestions.
        let known = |cx: &mut gpui_kit::VisualTestContext| {
            cx.update(|_, cx| {
                let speller = speller(cx).expect("the test dictionary is loaded");
                let known = speller.borrow().corrector_for("wrold").is_none();
                known
            })
        };
        assert!(!known(cx), "not while the user may still be typing");
        cx.executor().advance_clock(AHEAD_PAUSE);
        cx.run_until_parked();
        assert!(known(cx), "the menu has its suggestions ready");

        let set_checking = |on: bool, cx: &mut gpui_kit::VisualTestContext| {
            cx.update(|_, cx| {
                crate::settings::change(cx, |s| s.check_spelling = on);
            });
            cx.run_until_parked();
        };
        set_checking(false, cx);
        assert!(underlined(cx).is_empty(), "turning it off clears them");
        cx.simulate_input(" agian");
        cx.executor().advance_clock(PAUSE);
        cx.run_until_parked();
        assert!(underlined(cx).is_empty(), "nothing is checked while off");
        set_checking(true, cx);
        assert_eq!(underlined(cx), ["wrold", "agian"]);

        cx.update(|window, cx| {
            window.dispatch_action(
                Box::new(AddToDictionary {
                    word: "agian".into(),
                }),
                cx,
            )
        });
        cx.run_until_parked();
        assert_eq!(underlined(cx), ["wrold"], "added words are not underlined");
        let kept = cx.update(|_, cx| crate::settings::get(cx).dictionary.clone());
        assert_eq!(kept, ["agian"], "the settings keep added words");

        // A language with no dictionary checks nothing and marks nothing.
        cx.update(|_, cx| {
            cx.default_global::<Spelling>().speller = Some(None);
            underline_all(cx);
        });
        assert!(underlined(cx).is_empty(), "old marks go with the checker");
    }
}
