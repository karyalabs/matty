//! Matty's design tokens on top of gpuicn's [`UiTheme`] (docs/DESIGN.md).
//!
//! A style ([`StyleSpec`]) is a few numbers: the colors [`palette`] derives
//! every token from, and the corner radius. The built-in presets are styles
//! too, and a person's own style (#698) goes through the same path, the
//! contrast guard included. This module turns a style into a [`UiTheme`] per
//! mode, sets the type families, adds the semantic colors shadcn has no name
//! for ([`Palette`]), and names the type scale and layout metrics every view
//! shares, so a size appears once here and nowhere else.

pub mod palette;
pub mod share;

use gpui_kit::{
    App, ClickEvent, Context, Div, ElementId, Entity, EventEmitter, FontWeight, Global, Hsla,
    InteractiveElement, IntoElement, MouseButton, ParentElement as _, Pixels, Rgba, SharedString,
    Styled, Svg, Window, div, prelude::FluentBuilder as _, px,
};

use gpui_icons::{LucideIcon, lucide};
use serde::{Deserialize, Serialize};

use crate::ui::avatar::Avatar;
use crate::ui::badge::Badge;
use crate::ui::button::{Button, ButtonSize, ButtonVariant, style_button};
use crate::ui::dialog::{DialogHandle, dialog_description, dialog_title};
use crate::ui::empty::{
    Empty, EmptyDescription, EmptyHeader, EmptyMedia, EmptyMediaVariant, EmptyTitle,
};
use crate::ui::menu::{Menu, MenuState};
use crate::ui::theme::locale::{Direction, DirectionalStyled as _};
use crate::ui::theme::{ThemeMode, UiTheme};
use crate::ui::tooltip::{AnchoredTooltip as _, text_tooltip};

/// The interface and reading face (DESIGN.md §3).
pub const SANS: &str = "IBM Plex Sans"; // i18n-ignore: a font
/// Code, inline and in blocks.
pub const MONO: &str = "IBM Plex Mono"; // i18n-ignore: a font

/// A built-in theme (DESIGN.md §2). Each is one identity that works in
/// light and in dark.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Preset {
    /// Ink on paper: near-neutral greys and an ink accent. The default.
    #[default]
    Graphite,
    /// Cool greys with a lapis accent.
    Porcelain,
    /// A deep blue sidebar beside a white page, the classic team chat.
    Harbor,
    /// Warm paper neutrals with a clay accent.
    Linen,
    /// A teal accent that washes the sidebar.
    Tide,
    /// Violet, with violet-tinted neutrals.
    Dusk,
    /// A charcoal sidebar and an orange accent.
    Ember,
}

impl Preset {
    /// Every built-in theme, in the order the gallery shows them.
    pub const ALL: [Self; 7] = [
        Self::Graphite,
        Self::Porcelain,
        Self::Harbor,
        Self::Linen,
        Self::Tide,
        Self::Dusk,
        Self::Ember,
    ];

    /// The theme's name in file names and settings, such as `graphite`.
    pub fn id(self) -> &'static str {
        match self {
            Self::Graphite => "graphite",
            Self::Porcelain => "porcelain",
            Self::Harbor => "harbor",
            Self::Linen => "linen",
            Self::Tide => "tide",
            Self::Dusk => "dusk",
            Self::Ember => "ember",
        }
    }

    /// One line on what the theme is, for the CSS files.
    pub fn summary(self) -> &'static str {
        match self {
            Self::Graphite => {
                "Graphite, the default: ink on paper, near-neutral greys and an ink accent" // i18n-ignore: for the CSS files
            }
            Self::Porcelain => "Porcelain: cool greys with a lapis accent", // i18n-ignore: for the CSS files
            Self::Harbor => "Harbor: a deep blue sidebar beside a white page", // i18n-ignore: for the CSS files
            Self::Linen => "Linen: warm paper neutrals with a clay accent", // i18n-ignore: for the CSS files
            Self::Tide => "Tide: a teal accent that washes the sidebar", // i18n-ignore: for the CSS files
            Self::Dusk => "Dusk: violet, with violet-tinted neutrals", // i18n-ignore: for the CSS files
            Self::Ember => "Ember: a charcoal sidebar and an orange accent", // i18n-ignore: for the CSS files
        }
    }

    /// The theme's numbers: the neutral hue and chroma, the accent's hue,
    /// chroma and lightness in light and in dark, and the sidebar.
    pub fn colors(self) -> palette::StyleColors {
        use palette::Sidebar;
        let (
            neutral_hue,
            neutral_chroma,
            accent_hue,
            accent_chroma,
            accent_light,
            accent_dark,
            sidebar,
        ) = match self {
            Self::Graphite => (260., 0.002, 260., 0.008, 0.25, 0.92, Sidebar::Soft),
            Self::Porcelain => (262., 0.007, 268., 0.13, 0.52, 0.57, Sidebar::Soft),
            Self::Harbor => (255., 0.007, 258., 0.17, 0.50, 0.555, Sidebar::Accent),
            Self::Linen => (75., 0.014, 42., 0.13, 0.56, 0.70, Sidebar::Soft),
            Self::Tide => (205., 0.008, 192., 0.10, 0.53, 0.74, Sidebar::Tinted),
            Self::Dusk => (295., 0.012, 295., 0.17, 0.52, 0.57, Sidebar::Tinted),
            Self::Ember => (55., 0.005, 48., 0.17, 0.66, 0.74, Sidebar::Dark),
        };
        palette::StyleColors {
            neutral_hue,
            neutral_chroma,
            accent_hue,
            accent_chroma,
            accent_light,
            accent_dark,
            sidebar,
            contrast: palette::Contrast::Standard,
        }
    }

    /// The preset as a whole style.
    pub fn style(self) -> StyleSpec {
        StyleSpec {
            colors: self.colors(),
            radius: Radius::default(),
        }
    }
}

/// How round corners are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Radius {
    /// Nearly square.
    Square,
    /// The default.
    #[default]
    Soft,
    Round,
}

impl Radius {
    /// The base radius in px, from which gpuicn derives its scale.
    pub fn px(self) -> f32 {
        match self {
            Self::Square => 3.,
            Self::Soft => 8.,
            Self::Round => 12.,
        }
    }
}

/// A whole style: what a built-in preset is, and what a person's own style
/// saves.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct StyleSpec {
    pub colors: palette::StyleColors,
    #[serde(default)]
    pub radius: Radius,
}

/// How the greys of a custom style are tinted (#705).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Greys {
    /// Almost pure grey.
    Neutral,
    /// A cool, blue-grey tint.
    Cool,
    /// A warm, paper-like tint.
    Warm,
    /// Tinted toward the accent.
    Tinted,
}

impl Greys {
    /// Every choice, in the order Settings offers them.
    pub const ALL: [Self; 4] = [Self::Neutral, Self::Cool, Self::Warm, Self::Tinted];

    /// The neutral hue and chroma for an accent of `accent_hue`.
    fn tint(self, accent_hue: f32) -> (f32, f32) {
        match self {
            Self::Neutral => (accent_hue, 0.002),
            Self::Cool => (255., 0.008),
            Self::Warm => (75., 0.012),
            Self::Tinted => (accent_hue, 0.012),
        }
    }
}

impl StyleSpec {
    /// The accent as one color: its hue, chroma and light-mode lightness.
    pub fn accent(&self) -> (f32, f32, f32) {
        let c = &self.colors;
        (c.accent_light, c.accent_chroma, c.accent_hue)
    }

    /// This style with the accent `lightness`, `chroma` and `hue` (light
    /// mode). Dark mode takes its accent from it, as the presets do; tinted
    /// greys follow the hue. The contrast rules do the rest.
    pub fn with_accent(mut self, lightness: f32, chroma: f32, hue: f32) -> Self {
        let greys = self.greys();
        let c = &mut self.colors;
        c.accent_light = lightness.clamp(0.05, 0.98);
        c.accent_dark = dark_accent(lightness, chroma);
        c.accent_chroma = chroma.max(0.);
        c.accent_hue = hue.rem_euclid(360.);
        self.with_greys(greys)
    }

    /// How this style's greys are tinted, the nearest choice.
    pub fn greys(&self) -> Greys {
        let c = &self.colors;
        Greys::ALL
            .into_iter()
            .min_by(|a, b| {
                let distance = |greys: Greys| {
                    let (hue, chroma) = greys.tint(c.accent_hue);
                    let hue_gap = ((hue - c.neutral_hue + 540.).rem_euclid(360.) - 180.).abs();
                    (chroma - c.neutral_chroma).abs() * 100. + hue_gap / 360.
                };
                distance(*a).total_cmp(&distance(*b))
            })
            .unwrap_or(Greys::Neutral)
    }

    /// This style with its greys tinted `greys`.
    pub fn with_greys(mut self, greys: Greys) -> Self {
        let (hue, chroma) = greys.tint(self.colors.accent_hue);
        self.colors.neutral_hue = hue;
        self.colors.neutral_chroma = chroma;
        self
    }
}

/// The dark-mode lightness of an accent. An ink flips to a pale ink. A
/// color stays the color: a mid-tone that carries a white label, or the
/// pale tone chosen.
fn dark_accent(lightness: f32, chroma: f32) -> f32 {
    if chroma <= 0.05 {
        (1.17 - lightness).clamp(0.6, 0.93)
    } else {
        lightness.clamp(0.57, 0.80)
    }
}

/// Builds the default preset's theme for `mode`; see [`theme_from`].
pub fn theme(mode: ThemeMode) -> UiTheme {
    theme_from(&Preset::default().style(), mode)
}

/// Builds `style`'s theme for `mode`, with the contrast guard applied.
///
/// The CSS is Matty's own, so a parse failure is a bug; the app still
/// opens, on gpuicn's Neutral palette, rather than panicking.
pub fn theme_from(style: &StyleSpec, mode: ThemeMode) -> UiTheme {
    let css = palette::css(&style.colors, style.radius.px());
    let mut theme = match UiTheme::from_shadcn_css(&css, mode) {
        Ok(theme) => theme,
        Err(error) => {
            tracing::error!(
                ?error,
                "style colors did not parse; using the Neutral palette"
            );
            match mode {
                ThemeMode::Light => UiTheme::neutral_light(),
                ThemeMode::Dark => UiTheme::neutral_dark(),
            }
        }
    };
    theme.fonts.body = SANS.into();
    theme.fonts.heading = SANS.into();
    theme.fonts.mono = MONO.into();
    theme
}

/// Colors with a meaning gpuicn's tokens do not cover (DESIGN.md §2):
/// presence, and what the sidebar needs when it is not the page's mode.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    /// Presence dot: online.
    pub online: Rgba,
    /// Presence dot: away.
    pub away: Rgba,
    /// Presence dot: do not disturb.
    pub dnd: Rgba,
    /// The three presence dots as they show on the sidebar, which may be
    /// dark beside a light page.
    pub sidebar_online: Rgba,
    pub sidebar_away: Rgba,
    pub sidebar_dnd: Rgba,
    /// A muted channel's name on the sidebar: quieter than quiet text, and
    /// still 3:1.
    pub sidebar_faint: Rgba,
    /// The fill behind a field or a chip on the sidebar, such as Jump to.
    pub sidebar_field: Rgba,
    /// The selected row's fill on the sidebar, a step past a hovered row's.
    pub sidebar_selected: Rgba,
    /// Whether the sidebar is dark beside a light page, or light beside a
    /// dark one, so controls on it must use the sidebar's colors.
    pub sidebar_contrasts: bool,
}

impl Global for Palette {}

impl Palette {
    /// The default theme's semantic colors for `mode`.
    pub fn for_mode(mode: ThemeMode) -> Self {
        Self::of(&Preset::default().style(), mode)
    }

    pub fn of(style: &StyleSpec, mode: ThemeMode) -> Self {
        palette::tokens(&style.colors, mode).palette
    }

    /// The palette for the current theme mode. Falls back to light before
    /// [`install_style`] has run.
    pub fn read(cx: &App) -> Self {
        cx.try_global::<Self>()
            .copied()
            .unwrap_or_else(|| Self::for_mode(ThemeMode::Light))
    }
}

/// Installs `style` for `mode`, keeping the text scale, spacing unit and
/// motion settings the app already applied. Does nothing when the installed
/// theme is already this one, so views are not repainted.
pub fn install_style(style: &StyleSpec, mode: ThemeMode, cx: &mut App) {
    install_theme(theme_from(style, mode), Palette::of(style, mode), cx);
}

/// Installs `next` and its `palette`, such as an imported Mattermost theme
/// (#214), keeping the text scale, spacing unit, fonts (#706) and motion
/// settings the app already applied. Does nothing when both are already
/// installed.
pub fn install_theme(mut next: UiTheme, palette: Palette, cx: &mut App) {
    if cx.has_global::<UiTheme>() {
        let current = UiTheme::read(cx);
        next.text_scale = current.text_scale;
        next.fonts = current.fonts.clone();
        next.spacing = current.spacing;
        next.motion = current.motion;
        if *current == next && cx.try_global::<Palette>() == Some(&palette) {
            return;
        }
    }
    cx.set_global(palette);
    UiTheme::set(cx, next);
}

/// Applies the "Reduce motion" preference to the installed theme, so every
/// gpuicn transition snaps to its target, and to GPUI, so animated images
/// (a custom emoji's GIF) hold their first frame; a no-op when nothing
/// changes.
pub fn set_reduced_motion(reduced: bool, cx: &mut App) {
    cx.set_reduce_motion(reduced);
    let theme = UiTheme::read(cx);
    if theme.motion.reduced != reduced {
        let mut next = theme.clone();
        next.motion.reduced = reduced;
        UiTheme::set(cx, next);
    }
}

/// A role in the type scale (DESIGN.md §3): size and line height in px at
/// text scale 1, and the weight.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TypeStyle {
    /// Font size at text scale 1.
    pub size: f32,
    /// Line height at text scale 1.
    pub line: f32,
    pub weight: FontWeight,
}

/// The flex shrink factor of secondary text in a header row, such as a
/// channel's purpose beside its name: so much more than the default 1 that it
/// shrinks away entirely before the title beside it starts to truncate.
pub const YIELD_FIRST: f32 = 1000.;

/// Channel names in headers and dialog titles. A clear step above
/// everything else, so the page has one loudest line.
pub const TITLE: TypeStyle = TypeStyle {
    size: 17.,
    line: 24.,
    weight: FontWeight::SEMIBOLD,
};
/// A Settings page's title: one step above `TITLE`, since the page has no
/// other heading (#732).
pub const PAGE_TITLE: TypeStyle = TypeStyle {
    size: 20.,
    line: 28.,
    weight: FontWeight::SEMIBOLD,
};
/// A Settings group's label, in sentence case.
pub const GROUP_LABEL: TypeStyle = TypeStyle {
    size: 13.,
    line: 18.,
    weight: FontWeight::SEMIBOLD,
};
/// Post text and the composer, set for reading.
pub const BODY: TypeStyle = TypeStyle {
    size: 15.,
    line: 22.,
    weight: FontWeight::NORMAL,
};
/// Sidebar rows, buttons, menus and the title bar.
pub const UI: TypeStyle = TypeStyle {
    size: 14.,
    line: 20.,
    weight: FontWeight::NORMAL,
};
/// Unread rows, author names and labels. The only bold step; keep it rare.
pub const UI_STRONG: TypeStyle = TypeStyle {
    size: 14.,
    line: 20.,
    weight: FontWeight::SEMIBOLD,
};
/// Timestamps, counts and descriptions.
pub const META: TypeStyle = TypeStyle {
    size: 12.,
    line: 16.,
    weight: FontWeight::NORMAL,
};
/// Small labels and headings over a part of a pane, card or menu.
pub const LABEL: TypeStyle = TypeStyle {
    size: 12.,
    line: 16.,
    weight: FontWeight::MEDIUM,
};

/// Applies a [`TypeStyle`] to any styled element, scaled by the theme.
pub trait TypeStyleExt: Styled + Sized {
    /// Sets font size, line height and weight from `style`.
    fn type_style(self, style: TypeStyle, theme: &UiTheme) -> Self {
        self.text_size(theme.text(style.size))
            .line_height(theme.text(style.line))
            .font_weight(style.weight)
    }

    fn text(self, style: TypeStyle, color: impl Into<Hsla>, theme: &UiTheme) -> Self {
        self.type_style(style, theme).text_color(color)
    }

    /// Small quiet text: [`META`] in the muted color.
    fn muted(self, theme: &UiTheme) -> Self {
        self.text(META, theme.colors.muted_foreground, theme)
    }

    /// Takes the width its row has left, and shrinks below its content's.
    fn fill_w(self) -> Self {
        self.flex_1().min_w_0()
    }

    /// Takes the height its column has left, and shrinks below its content's.
    fn fill_h(self) -> Self {
        self.flex_1().min_h_0()
    }

    /// A hairline on the side reading starts from: left, or right in
    /// right-to-left layouts.
    fn rule_start(mut self, theme: &UiTheme) -> Self {
        let borders = &mut self.style().border_widths;
        match theme.direction {
            Direction::Ltr => borders.left = Some(hairline().into()),
            Direction::Rtl => borders.right = Some(hairline().into()),
        }
        self
    }

    /// The same on the side reading goes to.
    fn rule_end(mut self, theme: &UiTheme) -> Self {
        let borders = &mut self.style().border_widths;
        match theme.direction {
            Direction::Ltr => borders.right = Some(hairline().into()),
            Direction::Rtl => borders.left = Some(hairline().into()),
        }
        self
    }

    /// Pushes itself to where its row ends.
    fn at_end(self, theme: &UiTheme) -> Self {
        match theme.direction {
            Direction::Ltr => self.ml_auto(),
            Direction::Rtl => self.mr_auto(),
        }
    }

    /// Packs a row against the edge reading starts from.
    fn justify_reading_start(self, theme: &UiTheme) -> Self {
        match theme.direction {
            Direction::Ltr => self.justify_start(),
            Direction::Rtl => self.justify_end(),
        }
    }

    /// Puts what is below each other against the edge reading starts from.
    fn items_reading_start(self, theme: &UiTheme) -> Self {
        match theme.direction {
            Direction::Ltr => self.items_start(),
            Direction::Rtl => self.items_end(),
        }
    }

    /// Puts its children in the middle, both ways.
    fn centered(self) -> Self {
        self.flex().items_center().justify_center()
    }

    /// A row or card that takes a click: rounded, tinted under the pointer.
    fn pressable(self, theme: &UiTheme) -> Self
    where
        Self: InteractiveElement,
    {
        let hovered = theme.colors.accent;
        self.rounded(theme.radius.md)
            .cursor_pointer()
            .hover(move |style| style.bg(hovered))
    }

    /// Draws emoji the body font lacks, such as ✅, ❤ or ⚠, from the
    /// platform's color emoji font, as Mattermost shows them. Without this
    /// the system's own fallback order can pick a black and white symbol
    /// font first: on Linux, DejaVu Sans and FreeSans come before Noto
    /// Color Emoji.
    fn color_emoji(mut self) -> Self {
        self.text_style().font_fallbacks = Some(emoji_fallbacks());
        self
    }
}

impl<T: Styled> TypeStyleExt for T {}

/// Children side by side, centered on the row, `gap` spacing units apart.
#[track_caller]
pub fn row(theme: &UiTheme, gap: f32) -> Div {
    div()
        .flex()
        .mirror_row(theme.direction)
        .items_center()
        .gap(theme.space(gap))
}

/// Children one under the other, `gap` spacing units apart.
#[track_caller]
pub fn col(theme: &UiTheme, gap: f32) -> Div {
    div().flex().flex_col().gap(theme.space(gap))
}

/// The buttons at the end of a dialog.
#[track_caller]
pub fn actions_row(theme: &UiTheme) -> Div {
    div()
        .flex()
        .mirror_row(theme.direction)
        .justify_end()
        .gap(theme.space(2.))
        .pt(theme.space(2.))
}

/// What a dialog's Cancel or Close does when clicked.
pub(crate) fn closes(
    dialog: &DialogHandle,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static + use<> {
    let dialog = dialog.clone();
    move |_, window, cx| dialog.close(window, cx)
}

/// The Cancel button of `dialog`.
#[track_caller]
pub(crate) fn cancel(id: &'static str, dialog: &DialogHandle) -> Button {
    outline(id, crate::t!("word-cancel")).on_click(closes(dialog))
}

/// A middle click, as one that opens a link in a new tab in a browser.
pub(crate) trait MiddleClick: InteractiveElement {
    /// Emits `event` for a middle press and release on the same element, the
    /// one with `id`; `down` is where the view keeps which was pressed.
    fn on_middle_click<V: EventEmitter<E>, E: Clone + 'static>(
        self,
        id: SharedString,
        down: fn(&mut V) -> &mut Option<SharedString>,
        event: E,
        cx: &mut Context<V>,
    ) -> Self {
        let pressed = id.clone();
        // Stopping it keeps Linux from also pasting the primary selection.
        self.on_mouse_down(
            MouseButton::Middle,
            cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                *down(this) = Some(pressed.clone());
            }),
        )
        .on_mouse_up(
            MouseButton::Middle,
            cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                if down(this).take().as_ref() == Some(&id) {
                    cx.emit(event.clone());
                }
            }),
        )
    }
}

impl<T: InteractiveElement> MiddleClick for T {}

/// Text on one line that ends in an ellipsis where it doesn't fit.
#[track_caller]
pub fn one_line(text: impl IntoElement) -> Div {
    div().min_w_0().truncate().child(text)
}

/// A dialog's title over the line that explains it, `{dialog}.title` and
/// `{dialog}.description` by id.
#[track_caller]
pub fn heading(
    theme: &UiTheme,
    dialog: &str,
    title: impl IntoElement,
    description: impl IntoElement,
    cx: &App,
) -> Div {
    col(theme, 1.)
        .child(dialog_title(id!("{dialog}.title"), cx).child(title))
        .child(dialog_description(id!("{dialog}.description"), cx).child(description))
}

/// The line a list shows in place of rows when it has none.
pub fn empty_list(text: impl IntoElement, theme: &UiTheme) -> Div {
    div()
        .w_full()
        .py(theme.space(6.))
        .text_center()
        .text(UI, theme.colors.muted_foreground, theme)
        .child(text)
}

/// `icon` in `color`, `size` px wide at zoom 1.
pub fn glyph(icon: LucideIcon, size: f32, color: impl Into<Hsla>, theme: &UiTheme) -> Svg {
    lucide(icon).size(scaled(theme, size)).text_color(color)
}

/// A quiet [`glyph`].
pub fn muted_icon(icon: LucideIcon, size: f32, theme: &UiTheme) -> Svg {
    glyph(icon, size, theme.colors.muted_foreground, theme)
}

/// A small button that asks before it acts: the first press turns it red.
pub(crate) fn ask_twice(id: impl Into<ElementId>, asking: bool) -> Button {
    let variant = if asking {
        ButtonVariant::Destructive
    } else {
        ButtonVariant::Ghost
    };
    Button::new(id).variant(variant).size(ButtonSize::Sm)
}

/// The ⋯ button that opens `menu`, its icon `size` wide.
pub fn options_menu(
    menu: &Entity<MenuState>,
    label: SharedString,
    size: f32,
    theme: &UiTheme,
) -> Menu {
    let button_theme = theme.clone();
    Menu::new(menu, label)
        .trigger(muted_icon(LucideIcon::Ellipsis, size, theme))
        .trigger_style_with(move |button| {
            style_button(
                button,
                false,
                ButtonVariant::Ghost,
                ButtonSize::IconSm,
                &button_theme,
            )
        })
}

macro_rules! labeled_buttons {
    ($($(#[$doc:meta])* $name:ident: $variant:ident, $size:ident;)+) => {$(
        $(#[$doc])*
        pub fn $name(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Button {
            Button::new(id)
                .variant(ButtonVariant::$variant)
                .size(ButtonSize::$size)
                .label(label)
        }
    )+};
}

labeled_buttons! {
    /// A view's or dialog's main action.
    primary: Default, Default;
    /// A small main button, in a row or a header.
    primary_sm: Default, Sm;
    /// A plain outlined button, such as a dialog's Cancel.
    outline: Outline, Default;
    /// A small outlined button.
    outline_sm: Outline, Sm;
    /// A button without a frame.
    ghost: Ghost, Default;
    /// A small button without a frame.
    ghost_sm: Ghost, Sm;
    /// A small button that reads as a link.
    link_sm: Link, Sm;
    /// A link in a line of small text.
    link_xs: Link, Xs;
}

/// A count beside a channel or thread, 4.5 units high.
pub fn count_pill(badge: Badge, theme: &UiTheme) -> Badge {
    badge
        .h(theme.space(4.5))
        .min_w(theme.space(4.5))
        .px(theme.space(1.5))
        .text_size(theme.text(11.))
        .line_height(theme.text(11.))
}

/// A small icon button without a frame; `label` names it for a screen reader.
pub fn ghost_icon(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Button {
    Button::new(id)
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::IconSm)
        .aria_label(label)
}

/// An element id from a format string, as `id!("post.{id}.reply")`.
macro_rules! id {
    ($($arg:tt)+) => {
        ::gpui_kit::ElementId::Name(format!($($arg)+).into())
    };
}
pub(crate) use id;

/// The color emoji fonts each platform ships, best first. Families that
/// are not installed are skipped when the font loads.
fn emoji_fallbacks() -> gpui_kit::FontFallbacks {
    static FALLBACKS: std::sync::OnceLock<gpui_kit::FontFallbacks> = std::sync::OnceLock::new();
    FALLBACKS
        .get_or_init(|| {
            let families: &[&str] = if cfg!(target_os = "macos") {
                &["Apple Color Emoji"] // i18n-ignore: a font
            } else if cfg!(target_os = "windows") {
                &["Segoe UI Emoji"] // i18n-ignore: a font
            } else {
                &[
                    "Noto Color Emoji",  // i18n-ignore: a font
                    "Twemoji",           // i18n-ignore: a font
                    "JoyPixels",         // i18n-ignore: a font
                    "Apple Color Emoji", // i18n-ignore: a font
                ]
            };
            gpui_kit::FontFallbacks::from_fonts(
                families.iter().map(|family| family.to_string()).collect(),
            )
        })
        .clone()
}

/// Layout metrics from DESIGN.md §4, in px at zoom 1. Callers multiply by
/// the theme's spacing unit through [`scaled`] so zoom applies.
pub mod metrics {
    /// Sidebar, channel and right-pane headers.
    pub const HEADER_HEIGHT: f32 = 46.;
    /// A sidebar row.
    pub const ROW_HEIGHT: f32 = 28.;
    /// Horizontal padding inside the channel view.
    pub const GUTTER: f32 = 20.;
    /// The message column in "Centered" channel display, as the web app's.
    pub const CENTERED_WIDTH: f32 = 1000.;
    /// The title bar, taller than gpuicn's 34 px so its controls breathe
    /// (#625). [`super::title_bar_window_options`] centres the macOS
    /// traffic lights in it.
    pub const TITLE_BAR_HEIGHT: f32 = 40.;
    /// The quick switcher pill's widest size in the title bar.
    pub const SWITCHER_MAX_WIDTH: f32 = 560.;
    /// Chrome icons.
    pub const ICON: f32 = 16.;
    /// Icons in empty states.
    pub const ICON_LARGE: f32 = 20.;
    /// Icons inside chips, badges, menu rows and the channel header's
    /// secondary controls (DESIGN.md §5).
    pub const ICON_SMALL: f32 = 14.;
    /// Chevrons and kind glyphs beside text.
    pub const ICON_TINY: f32 = 12.;
    /// The square an icon or initial sits in on a sidebar row.
    pub const ROW_SLOT: f32 = 20.;
    /// The "… is typing" line under the transcript.
    pub const TYPING_LINE: f32 = 20.;
    /// The widest an empty state's text runs.
    pub const EMPTY_MAX_WIDTH: f32 = 420.;
    /// Default and minimum widths of the Threads view's list column.
    pub const THREADS_LIST_WIDTH: f32 = 360.;
    pub const THREADS_LIST_MIN: f32 = 280.;
    /// The widest a Drafts card runs.
    pub const DRAFTS_MAX_WIDTH: f32 = 760.;
    /// A short field such as a time picker.
    pub const FIELD_NARROW_WIDTH: f32 = 140.;
    /// Post avatars in the channel view and threads.
    pub const AVATAR: f32 = 32.;
}

/// Scales a px metric by the theme's spacing unit (4px at zoom 1).
pub fn scaled(theme: &UiTheme, pixels: f32) -> Pixels {
    theme.spacing.unit * (pixels / 4.)
}

/// One pixel, for hairlines, whatever the zoom.
pub const fn hairline() -> Pixels {
    px(1.)
}

/// An empty state the way DESIGN.md §3 draws every one: a 40px icon in a
/// tinted circle, a `title` line and one `meta` sentence, all centered.
/// Callers add at most one outline button through [`Empty::content`].
pub fn empty_state(
    glyph: LucideIcon,
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    cx: &App,
) -> Empty {
    let theme = UiTheme::read(cx);
    Empty::new().header(
        EmptyHeader::new()
            .media(
                EmptyMedia::new()
                    .with_variant(EmptyMediaVariant::Icon)
                    .size(theme.space(10.))
                    .rounded_full()
                    .child(muted_icon(glyph, metrics::ICON_LARGE, theme)),
            )
            .title(
                EmptyTitle::new()
                    .type_style(TITLE, theme)
                    .text_center()
                    .child(title.into()),
            )
            .description(
                EmptyDescription::new()
                    .type_style(META, theme)
                    .text_center()
                    .child(description.into()),
            ),
    )
}

/// [`empty_state`] centered in the space it fills, for a pane with nothing
/// else to show.
pub fn centered_empty(
    glyph: LucideIcon,
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    cx: &App,
) -> gpui_kit::Div {
    let theme = UiTheme::read(cx);
    div()
        .fill_h()
        .centered()
        .p(theme.space(6.))
        .child(empty_state(glyph, title, description, cx))
}

/// The row at the end of a list that says more is loading, or that it
/// could not be loaded.
pub fn more_row(theme: &UiTheme) -> gpui_kit::Div {
    div()
        .centered()
        .gap(theme.space(2.))
        .py(theme.space(3.))
        .text_size(theme.text(12.))
        .text_color(theme.colors.muted_foreground)
}

/// A name at most `width` wide, which keeps its room when what follows gives way.
pub fn kept_name(name: impl Into<SharedString>, width: f32, theme: &UiTheme) -> gpui_kit::Div {
    div()
        .flex_shrink_0()
        .max_w(scaled(theme, width))
        .truncate()
        .text(UI, theme.colors.foreground, theme)
        .child(name.into())
}

/// Wraps `child` so hovering it shows `tip` (DESIGN.md §5: every icon-only
/// button has a tooltip, with its shortcut when there is one). The wrapper
/// sizes to its child.
pub fn tipped(tip: impl Into<SharedString>, child: impl IntoElement) -> gpui_kit::Div {
    tipped_when(true, tip, child)
}

/// [`tipped`] whose tooltip is attached only while `show` is true. Pass
/// `false` while a menu or popover opened from the control is showing, so
/// the tooltip does not linger over it.
pub fn tipped_when(
    show: bool,
    tip: impl Into<SharedString>,
    child: impl IntoElement,
) -> gpui_kit::Div {
    let tip: SharedString = tip.into();
    div()
        .flex()
        .flex_shrink_0()
        .when(show, |this| {
            this.anchored_tooltip(move |_, cx| text_tooltip(tip.clone(), cx))
        })
        .child(child)
}

/// The row that opens and closes the rarely changed settings of `card`,
/// saying how many of them differ from their defaults. Its click handler
/// keeps whether it is open.
pub(crate) fn more_options_trigger(
    id: impl Into<ElementId>,
    card: &SharedString,
    open: bool,
    changed: usize,
    cx: &App,
) -> gpui_kit::base::Button {
    use gpui_kit::StatefulInteractiveElement as _;
    let theme = UiTheme::read(cx);
    let changed = (changed > 0).then(|| crate::t!("prefs-more-changed", count = changed));
    let mut spoken = crate::t!("prefs-more-options-for", card = card.to_string()).to_string();
    if let Some(changed) = &changed {
        spoken = format!("{spoken}, {changed}"); // i18n-ignore
    }
    crate::ui::collapsible::collapsible_trigger(id, open, cx)
        .aria_label(spoken)
        .w_full()
        .min_h(scaled(theme, 40.))
        .flex()
        .mirror_row(theme.direction)
        .items_center()
        .justify_reading_start(theme)
        .gap(theme.space(2.))
        .type_style(UI, theme)
        .text_color(theme.colors.muted_foreground)
        .child(crate::ui::theme::disclosure_icon(
            muted_icon(LucideIcon::ChevronDown, metrics::ICON_SMALL, theme),
            open,
        ))
        .child(crate::t!("prefs-more-options"))
        .children(changed.map(|changed| {
            div()
                .type_style(META, theme)
                .text_color(theme.colors.foreground)
                .child(changed)
        }))
}

/// Search and Threads keep the filter count in sight when the choices close.
pub(crate) fn filters(
    id: &'static str,
    open: bool,
    active: usize,
    theme: &UiTheme,
) -> crate::ui::toggle::Toggle {
    use crate::ui::toggle::{Toggle, ToggleSize};
    let label = if active == 0 {
        crate::t!("list-filters")
    } else {
        crate::t!("list-filters-active", count = active)
    };
    Toggle::new(id)
        .size(ToggleSize::Sm)
        .pressed(open)
        .aria_label(label.clone())
        .h(scaled(theme, 30.))
        .when(open || active > 0, |t| t.bg(theme.colors.accent))
        .child(
            row(theme, 1.5)
                .child(glyph(
                    LucideIcon::ListFilter,
                    metrics::ICON_SMALL,
                    theme.colors.foreground,
                    theme,
                ))
                .child(label),
        )
}

/// Editor and preview share the writing area. Bound both before either
/// can push the toolbar below a short window or the on-screen keyboard.
pub fn composer_cap(window: &gpui_kit::Window, preview: bool) -> gpui_kit::Pixels {
    let height = window.viewport_size().height;
    let budget = (height * 0.4).min((height - px(240.)).max(px(56.)));
    if preview { budget * 0.5 } else { budget }
}

/// An avatar's accessible label with the presence its dot shows, such as
/// "Ana Lopez, away".
pub fn presence_name(name: &str, presence: crate::sidebar::Presence) -> SharedString {
    let state = crate::account::presence_label(presence).to_lowercase();
    format!("{name}, {state}").into()
}

/// `avatar`, `width` design px wide, with its person's presence over the
/// bottom-right corner (DESIGN.md §3, #135): gpuicn's avatar status, filled
/// with Matty's presence colors for online, away and Do not disturb and a
/// hollow ring for offline, and on a filled one the check, clock or minus
/// the official client draws, so it reads without its color. `surface` is
/// the fill under the avatar, which the badge reads as cut out of. Without
/// a `presence` ([`shown_presence`]) the avatar stays plain.
pub fn with_presence(
    avatar: Avatar,
    width: f32,
    presence: Option<crate::sidebar::Presence>,
    surface: Rgba,
    cx: &App,
) -> gpui_kit::Div {
    let p = Palette::read(cx);
    let status = presence.map(|presence| presence_status(presence, [p.online, p.away, p.dnd]));
    badged(avatar, width, presence.zip(status), surface, cx)
}

/// While the app is offline (#2158), what it shows of others' presence is
/// as old as the connection: their badges fade, and the user's own reads
/// Offline.
#[derive(Clone, Copy, Default)]
pub struct PresenceStale(pub bool);

impl gpui_kit::Global for PresenceStale {}

impl PresenceStale {
    pub fn read(cx: &App) -> bool {
        cx.try_global::<Self>().is_some_and(|stale| stale.0)
    }
}

/// [`with_presence`] for an avatar on the sidebar, whose badges are solved
/// against the sidebar's fill rather than the page's.
pub fn with_sidebar_presence(
    avatar: Avatar,
    width: f32,
    presence: Option<crate::sidebar::Presence>,
    surface: Rgba,
    cx: &App,
) -> gpui_kit::Div {
    let p = Palette::read(cx);
    let colors = [p.sidebar_online, p.sidebar_away, p.sidebar_dnd];
    let status = presence.map(|presence| presence_status(presence, colors));
    badged(avatar, width, presence.zip(status), surface, cx)
}

/// The presence to show for a person tagged `tag`: none for a bot, which is
/// neither around nor away, as in the official client.
pub fn shown_presence(
    presence: crate::sidebar::Presence,
    tag: Option<crate::profile::AuthorTag>,
) -> Option<crate::sidebar::Presence> {
    (tag != Some(crate::profile::AuthorTag::Bot)).then_some(presence)
}

/// The presence to show beside a message: none for offline, or when the
/// user turned it off. In a busy transcript a hollow ring on most faces is
/// noise; Direct Messages, Members and the profile still show it.
pub fn transcript_presence(
    presence: Option<crate::sidebar::Presence>,
    cx: &App,
) -> Option<crate::sidebar::Presence> {
    presence.filter(|presence| {
        *presence != crate::sidebar::Presence::Offline && crate::settings::get(cx).avatar_status
    })
}

/// A presence badge's width, ring included, and its ring's on an avatar
/// `avatar` design px wide. The ring is gpuicn's for that width. Small
/// enough to leave two-letter initials whole (#2152).
fn badge_size(avatar: f32) -> (f32, f32) {
    if avatar < 32. {
        (10., 1.)
    } else if avatar < 40. {
        (11., 1.5)
    } else {
        (14., 2.)
    }
}

/// How much of a presence color shows while it is stale.
const STALE_PRESENCE: f32 = 0.4;

fn badged(
    avatar: Avatar,
    width: f32,
    status: Option<(crate::sidebar::Presence, crate::ui::avatar::AvatarStatus)>,
    surface: Rgba,
    cx: &App,
) -> gpui_kit::Div {
    use crate::sidebar::Presence;
    let frame = div().relative().flex_shrink_0();
    let Some((presence, status)) = status else {
        return frame.child(avatar);
    };
    let theme = UiTheme::read(cx);
    // Stale presence fades toward the surface (#2158).
    let status = match status {
        crate::ui::avatar::AvatarStatus::Custom { color, label } if PresenceStale::read(cx) => {
            crate::ui::avatar::AvatarStatus::Custom {
                color: crate::contrast::over(
                    gpui_kit::Rgba {
                        a: STALE_PRESENCE,
                        ..color
                    },
                    surface,
                ),
                label,
            }
        }
        status => status,
    };
    let (outer, ring) = badge_size(width);
    let outer = scaled(theme, outer);
    let mark = match presence {
        Presence::Online => Some(LucideIcon::CircleCheck),
        Presence::Away => Some(LucideIcon::Clock),
        Presence::Dnd => Some(LucideIcon::CircleMinus),
        Presence::Offline | Presence::OutOfOffice => None,
    };
    frame
        .child(avatar.status(status).status_size(outer).ring_color(surface))
        .children(mark.map(|mark| {
            // The icon's own circle is 18 of its 24 units wide inside the
            // line. Sized so that is the dot, the circle falls on the ring,
            // in its color, and leaves only the mark.
            let dot = outer - px(ring * 2.);
            let offset = crate::ui::avatar::status_offset(outer);
            div()
                .absolute()
                .inset_end(theme.direction, offset)
                .bottom(offset)
                .size(outer)
                .centered()
                .child(
                    lucide(mark)
                        .flex_shrink_0()
                        .size(dot * (24. / 18.))
                        .text_color(surface),
                )
        }))
}

fn presence_status(
    presence: crate::sidebar::Presence,
    [online, away, dnd]: [Rgba; 3],
) -> crate::ui::avatar::AvatarStatus {
    use crate::sidebar::Presence;
    use crate::ui::avatar::AvatarStatus;
    let color = match presence {
        Presence::Online => online,
        Presence::Away => away,
        Presence::Dnd => dnd,
        Presence::Offline | Presence::OutOfOffice => return AvatarStatus::Offline,
    };
    AvatarStatus::Custom {
        color,
        label: crate::account::presence_label(presence)
            .to_lowercase()
            .into(),
    }
}

/// Matty's mark, "Overlap" (`packaging/icons`), at `size`: the two arches
/// that stand for the app on the sign-in card.
pub fn mark(size: Pixels) -> gpui_kit::Img {
    static MARK: std::sync::LazyLock<std::sync::Arc<gpui_kit::Image>> =
        std::sync::LazyLock::new(|| {
            std::sync::Arc::new(gpui_kit::Image::from_bytes(
                gpui_kit::ImageFormat::Png,
                include_bytes!("../assets/brand/mark-128.png").to_vec(),
            ))
        });
    gpui_kit::img(gpui_kit::ImageSource::Image(MARK.clone())).size(size)
}

/// Window options for a window that draws Matty's [`metrics::TITLE_BAR_HEIGHT`]
/// title bar: gpuicn's, with the macOS traffic lights moved down to its
/// middle.
pub fn title_bar_window_options() -> gpui_kit::WindowOptions {
    let options = crate::ui::title_bar::title_bar_window_options();
    // The lights are 16 px tall; gpuicn puts them 9 px down a 34 px bar.
    let top = (metrics::TITLE_BAR_HEIGHT - 16.) / 2.;
    gpui_kit::WindowOptions {
        titlebar: options.titlebar.map(|titlebar| gpui_kit::TitlebarOptions {
            traffic_light_position: titlebar
                .traffic_light_position
                .map(|at| gpui_kit::point(at.x, px(top))),
            ..titlebar
        }),
        ..options
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_custom_accent_keeps_its_greys_and_lightens_for_dark() {
        let style = Preset::Graphite
            .style()
            .with_greys(Greys::Warm)
            .with_accent(0.55, 0.19, 262.);
        assert_eq!(style.greys(), Greys::Warm);
        assert_eq!(style.accent(), (0.55, 0.19, 262.));
        assert!(style.colors.accent_dark > style.colors.accent_light);
        let tinted = style.with_greys(Greys::Tinted).with_accent(0.6, 0.15, 30.);
        assert_eq!(tinted.colors.neutral_hue, 30.);
        assert_eq!(tinted.greys(), Greys::Tinted);
        assert_eq!(Preset::Graphite.style().greys(), Greys::Neutral);
        assert_eq!(Preset::Porcelain.style().greys(), Greys::Cool);
    }

    #[test]
    fn a_theme_takes_its_style_radius() {
        let mut style = Preset::Porcelain.style();
        style.radius = Radius::Round;
        assert_eq!(theme_from(&style, ThemeMode::Light).radius.base, px(12.));
    }

    #[test]
    fn presets_differ_and_use_plex() {
        let graphite = theme_from(&Preset::Graphite.style(), ThemeMode::Light);
        let porcelain = theme_from(&Preset::Porcelain.style(), ThemeMode::Light);
        assert_ne!(graphite.colors.primary, porcelain.colors.primary);
        assert_eq!(graphite.fonts.body, SANS);
        assert_eq!(porcelain.fonts.mono, MONO);
    }

    #[test]
    fn theme_is_not_the_neutral_fallback() {
        assert_ne!(
            theme(ThemeMode::Light).colors.primary,
            UiTheme::neutral_light().colors.primary
        );
        assert_ne!(
            theme(ThemeMode::Dark).colors.sidebar,
            UiTheme::neutral_dark().colors.sidebar
        );
        assert_eq!(theme(ThemeMode::Light).radius.base, px(8.));
    }

    #[test]
    fn scaled_follows_the_spacing_unit() {
        let mut t = theme(ThemeMode::Light);
        assert_eq!(scaled(&t, metrics::HEADER_HEIGHT), px(46.));
        t.spacing.unit = px(5.);
        assert_eq!(scaled(&t, metrics::HEADER_HEIGHT), px(57.5));
    }

    #[test]
    fn a_bot_shows_no_presence() {
        use crate::{profile::AuthorTag, sidebar::Presence};
        let shown = |tag| shown_presence(Presence::Offline, tag);
        assert_eq!(shown(Some(AuthorTag::Bot)), None);
        assert_eq!(shown(Some(AuthorTag::Guest)), Some(Presence::Offline));
        assert_eq!(shown(None), Some(Presence::Offline));
    }

    #[test]
    fn avatar_statuses_name_the_presence() {
        use crate::sidebar::Presence;
        let p = Palette::for_mode(ThemeMode::Light);
        let status = |presence| presence_status(presence, [p.online, p.away, p.dnd]);
        let label = |presence| status(presence).label();
        assert_eq!(label(Presence::Online), "online");
        assert_eq!(label(Presence::Away), "away");
        assert_eq!(label(Presence::Dnd), "do not disturb");
        assert_eq!(label(Presence::Offline), "offline");
        assert_eq!(
            status(Presence::Offline),
            crate::ui::avatar::AvatarStatus::Offline
        );
        assert_eq!(
            presence_name("Ana Lopez", Presence::Away),
            "Ana Lopez, away"
        );
    }
}
