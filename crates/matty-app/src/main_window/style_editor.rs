//! Settings' theme editor (#705, #733, #855): the controls that change the
//! theme on screen (accent, background, sidebar, contrast and corners), its
//! preview in light and dark side by side, and what the contrast rules
//! found.

use gpui_kit::{
    App, AppContext as _, Div, Entity, Global, ParentElement as _, SharedString, Styled as _, div,
    prelude::FluentBuilder as _,
};

use super::settings_pages::choices;
use super::style_preview::{self, Look};
use crate::contrast::{self, Kind};
use crate::settings::{self, Settings};
use crate::style::col;
use crate::style::{
    Greys, Radius, StyleSpec, TypeStyleExt as _,
    palette::{self, Contrast, Sidebar},
};
use crate::t;
use crate::ui::{
    color_picker::{ColorPicker, ColorPickerEvent, ColorPickerState, ColorSwatch, Oklch},
    theme::{ThemeMode, UiTheme},
    toggle_group::ToggleGroup,
};

/// The accents offered as swatches: (name key, lightness, chroma, hue).
/// Each is what a built-in theme uses or a color that needs no adjusting
/// to carry a label on a white page.
const SWATCHES: [(&str, f32, f32, f32); 10] = [
    ("prefs-accent-ink", 0.25, 0.008, 260.),
    ("prefs-accent-lapis", 0.52, 0.13, 268.),
    ("prefs-accent-blue", 0.50, 0.17, 258.),
    ("prefs-accent-teal", 0.53, 0.10, 192.),
    ("prefs-accent-green", 0.55, 0.14, 150.),
    ("prefs-accent-amber", 0.66, 0.15, 75.),
    ("prefs-accent-orange", 0.66, 0.17, 48.),
    ("prefs-accent-clay", 0.56, 0.13, 42.),
    ("prefs-accent-rose", 0.57, 0.19, 10.),
    ("prefs-accent-violet", 0.52, 0.17, 295.),
];

/// The custom style now, or the one a person starts from: the preset they
/// had chosen.
pub(super) fn custom_or_seed(settings: &Settings) -> StyleSpec {
    settings
        .custom_style
        .unwrap_or_else(|| settings.theme_source.preset().unwrap_or_default().style())
}

/// The accent picker, one for the app, kept so a drag survives re-renders.
struct AccentPicker {
    state: Entity<ColorPickerState>,
    /// The accent on screen when it was made or last used. Any other means
    /// the style was changed elsewhere, and the picker is made again.
    accent: (f32, f32, f32),
}

impl Global for AccentPicker {}

fn accent_picker(cx: &mut App) -> Entity<ColorPickerState> {
    let accent = shown_accent(cx);
    if let Some(picker) = cx.try_global::<AccentPicker>()
        && picker.accent == accent
    {
        return picker.state.clone();
    }
    let (lightness, chroma, hue) = accent;
    let picker = cx.new(|cx| ColorPickerState::new(Oklch::new(lightness, chroma, hue), cx));
    cx.subscribe(&picker, move |_, event, cx| {
        let ColorPickerEvent::Change(color) = *event;
        if shown_accent(cx) == (color.lightness, color.chroma, color.hue) {
            return;
        }
        super::style_library::edit_style(
            |spec| spec.with_accent(color.lightness, color.chroma, color.hue),
            cx,
        );
        cx.global_mut::<AccentPicker>().accent = shown_accent(cx);
    })
    .detach();
    cx.set_global(AccentPicker {
        state: picker.clone(),
        accent,
    });
    picker
}

/// The accent of the style on screen.
fn shown_accent(cx: &App) -> (f32, f32, f32) {
    super::style_library::shown(settings::get(cx), cx)
        .0
        .accent()
}

/// The accent of the style on screen as a hex color, such as `#1f5fd0`.
pub(super) fn accent_hex(settings: &Settings, cx: &App) -> String {
    let (lightness, chroma, hue) = super::style_library::shown(settings, cx).0.accent();
    palette::css_hex(Oklch::new(lightness, chroma, hue).to_rgba())
}

/// Makes `typed` the accent when it is a whole hex color, such as
/// `#1f5fd0` or `1F5FD0`; anything else, such as a color half typed, is
/// left alone.
pub(super) fn set_accent_hex(typed: &str, cx: &mut App) {
    let digits = typed.trim().trim_start_matches('#').to_ascii_lowercase();
    if digits.len() != 6 {
        return;
    }
    let hex = format!("#{digits}");
    let Some(color) = crate::mattermost_theme::parse_color(&hex) else {
        return;
    };
    if accent_hex(settings::get(cx), cx) == hex {
        return;
    }
    let picked = Oklch::from_rgba(color);
    super::style_library::edit_style(
        |spec| spec.with_accent(picked.lightness, picked.chroma, picked.hue),
        cx,
    );
}

/// What the contrast rules found for a theme, over light and dark.
pub(super) struct Readability {
    /// How many color pairs were checked.
    pub(super) checked: usize,
    /// The pairs under their minimum, as "name (ratio:1)", worst first.
    pub(super) failing: Vec<SharedString>,
    /// The text pair nearest its minimum: its name and ratio.
    pub(super) closest: Option<(SharedString, f32)>,
    /// Whether a color a person chose was moved so a label reads.
    pub(super) adjusted: bool,
    /// Whether quiet text reaches 7:1 everywhere.
    pub(super) high: bool,
}

impl Readability {
    /// Checks every pair Matty draws with `spec`, in light and in dark.
    pub(super) fn of(spec: &StyleSpec) -> Self {
        let mut checked = 0;
        let mut failing: Vec<(f32, SharedString)> = Vec::new();
        let mut closest: Option<(SharedString, f32)> = None;
        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            let look = Look::of(spec, mode);
            for pair in contrast::pairs_of(&look.colors, &look.palette) {
                checked += 1;
                let ratio = pair.ratio();
                if !pair.passes() {
                    failing.push((ratio, format!("{} ({ratio:.1}:1)", pair.label()).into()));
                }
                if pair.kind == Kind::Text
                    && closest.as_ref().is_none_or(|(_, least)| ratio < *least)
                {
                    closest = Some((pair.label(), ratio));
                }
            }
        }
        failing.sort_by(|a, b| a.0.total_cmp(&b.0));
        let adjusted = [ThemeMode::Light, ThemeMode::Dark]
            .into_iter()
            .any(|mode| palette::tokens(&spec.colors, mode).adjusted);
        Self {
            checked,
            failing: failing.into_iter().map(|(_, name)| name).collect(),
            closest,
            adjusted,
            high: spec.colors.contrast == Contrast::High,
        }
    }

    /// One sentence on the result.
    pub(super) fn summary(&self) -> SharedString {
        if let Some(first) = self.failing.first() {
            return t!(
                "prefs-readability-failing",
                count = self.failing.len(),
                pair = first.to_string()
            );
        }
        let (pair, ratio) = self
            .closest
            .clone()
            .unwrap_or_else(|| (SharedString::default(), 0.));
        let ratio = format!("{ratio:.1}");
        if self.high {
            t!(
                "prefs-readability-high",
                count = self.checked,
                pair = pair.to_string(),
                ratio = ratio
            )
        } else {
            t!(
                "prefs-readability-passes",
                count = self.checked,
                pair = pair.to_string(),
                ratio = ratio
            )
        }
    }
}

/// The theme editor's controls for the style on screen.
pub(super) struct Editor {
    /// The theme in light and in dark, side by side.
    pub(super) preview: Div,
    /// The accent picker, with a line when a color was adjusted.
    pub(super) accent: Div,
    pub(super) background: ToggleGroup,
    pub(super) sidebar: ToggleGroup,
    pub(super) contrast: ToggleGroup,
    pub(super) corners: ToggleGroup,
    pub(super) readability: Readability,
}

/// Changes the style on screen with `set`, given what was picked.
fn editing<T: 'static>(set: fn(&mut StyleSpec, T)) -> impl Fn(T, &mut App) + use<T> {
    move |picked, cx| {
        let change = |mut spec| {
            set(&mut spec, picked);
            spec
        };
        super::style_library::edit_style(change, cx);
    }
}

pub(super) fn editor(cx: &mut App) -> Editor {
    let theme = UiTheme::read(cx).clone();
    let spec = super::style_library::shown(settings::get(cx), cx).0;
    let picker = accent_picker(cx);
    let swatches = SWATCHES.map(|(key, lightness, chroma, hue)| {
        ColorSwatch::new(
            crate::i18n::text(key, &[]),
            Oklch::new(lightness, chroma, hue),
        )
    });
    let background = choices(
        "preferences.greys",
        t!("prefs-greys"),
        &[
            (Greys::Neutral, "neutral", t!("prefs-greys-neutral")),
            (Greys::Cool, "cool", t!("prefs-greys-cool")),
            (Greys::Warm, "warm", t!("prefs-greys-warm")),
            (Greys::Tinted, "tinted", t!("prefs-greys-tinted")),
        ],
        &spec.greys(),
        editing(|spec, greys| *spec = spec.with_greys(greys)),
    );
    let sidebar = choices(
        "preferences.sidebar-fill",
        t!("prefs-sidebar-fill"),
        &[
            (Sidebar::Soft, "soft", t!("prefs-sidebar-fill-soft")),
            (Sidebar::Tinted, "tinted", t!("prefs-sidebar-fill-tinted")),
            (Sidebar::Dark, "dark", t!("prefs-sidebar-fill-dark")),
            (Sidebar::Accent, "accent", t!("prefs-sidebar-fill-accent")),
        ],
        &spec.colors.sidebar,
        editing(|spec, sidebar| spec.colors.sidebar = sidebar),
    );
    let contrast = choices(
        "preferences.contrast",
        t!("prefs-contrast"),
        &[
            (
                Contrast::Standard,
                "standard",
                t!("prefs-contrast-standard"),
            ),
            (Contrast::High, "high", t!("prefs-contrast-high")),
        ],
        &spec.colors.contrast,
        editing(|spec, contrast| spec.colors.contrast = contrast),
    );
    let corners = choices(
        "preferences.corners",
        t!("prefs-corners"),
        &[
            (Radius::Square, "square", t!("prefs-corners-square")),
            (Radius::Soft, "soft", t!("prefs-corners-soft")),
            (Radius::Round, "round", t!("prefs-corners-round")),
        ],
        &spec.radius,
        editing(|spec, radius| spec.radius = radius),
    );
    let readability = Readability::of(&spec);
    let accent = col(&theme, 2.)
        .w_full()
        .child(ColorPicker::new(&picker).swatches(swatches))
        .when(readability.adjusted, |accent| {
            accent.child(div().muted(&theme).child(t!("prefs-accent-adjusted")))
        });
    let preview = div()
        .w_full()
        .flex()
        .gap(theme.space(3.))
        .child(style_preview::scene(
            &Look::of(&spec, ThemeMode::Light),
            t!("prefs-theme-light"),
            &theme,
        ))
        .child(style_preview::scene(
            &Look::of(&spec, ThemeMode::Dark),
            t!("prefs-theme-dark"),
            &theme,
        ));
    Editor {
        preview,
        accent,
        background,
        sidebar,
        contrast,
        corners,
        readability,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sliders start from the accent on screen, however it got there.
    #[gpui_kit::test]
    fn the_sliders_follow_the_accent_on_screen(cx: &mut gpui_kit::TestAppContext) {
        cx.update(crate::test_support::init);
        let on_screen = |cx: &mut App| shown_accent(cx);
        let sliders = |cx: &mut App| {
            let color = accent_picker(cx).read(cx).value(cx);
            (color.lightness, color.chroma, color.hue)
        };
        cx.update(|cx| {
            let before = on_screen(cx);
            set_accent_hex("#b91c1c", cx);
            assert_eq!(sliders(cx), on_screen(cx));
            assert_ne!(on_screen(cx), before);
            settings::change(cx, super::super::settings_pages::reset_appearance);
            assert_eq!(on_screen(cx), before);
            assert_eq!(sliders(cx), before);
        });
        // Moving a slider keeps the picker, so the drag goes on.
        let picker = cx.update(accent_picker);
        cx.update(|cx| {
            picker.update(cx, |_, cx| {
                cx.emit(ColorPickerEvent::Change(Oklch::new(0.5, 0.1, 30.)))
            })
        });
        cx.update(|cx| {
            assert_eq!(on_screen(cx), (0.5, 0.1, 30.));
            assert_eq!(accent_picker(cx), picker);
        });
    }
}
