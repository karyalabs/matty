//! Editing a channel from its header menu (PLAN §3 M1 channel management):
//! rename, header and purpose share one small dialog, as does naming the
//! private channel a group message becomes. A licensed server's channel
//! banner has its own.

use gpui_kit::base::{h_flex, v_flex};
use gpui_kit::{
    App, AppContext as _, Context, Entity, EventEmitter, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
    div, prelude::FluentBuilder as _,
};

use crate::channel::{ChannelNotifications, NotifyLevel};
use crate::fields::{TextEntity as _, focus_once, save_on_enter};
use crate::style::{
    self, TypeStyleExt as _, actions_row, cancel, col, ghost, id, metrics, one_line, outline_sm,
    primary, row, scaled,
};
use crate::t;
use crate::ui::theme::locale::DirectionalStyled as _;
use crate::ui::{
    alert::{Alert, AlertVariant},
    collapsible::collapsible,
    color_picker::{ColorPicker, ColorPickerEvent, ColorPickerState, ColorSwatch, Oklch},
    dialog::DialogHandle,
    field::Field,
    input::{Input, InputEvent, InputState},
    input_group::{InputGroup, InputGroupAddon, InputGroupText},
    radio_group::{RadioGroup, RadioItem},
    select::{Select, SelectEvent, SelectItem, SelectState},
    switch::Switch,
    theme::UiTheme,
};

/// Which channel text the dialog edits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChannelField {
    Name,
    Header,
    Purpose,
    /// The sidebar category people find the channel in once they join.
    DefaultCategory,
    /// Names the private channel a group message becomes.
    ConvertGroup,
}

/// What the dialog says for one [`ChannelField`].
struct FieldWords {
    title: SharedString,
    description: SharedString,
    label: SharedString,
    placeholder: SharedString,
}

impl ChannelField {
    fn words(self) -> FieldWords {
        match self {
            Self::Name => FieldWords {
                title: t!("channel-edit-name-title"),
                description: t!("channel-edit-name-description"),
                label: t!("channel-edit-name-label"),
                placeholder: t!("channel-edit-name-placeholder"),
            },
            Self::Header => FieldWords {
                title: t!("channel-edit-header-title"),
                description: t!("channel-edit-header-description"),
                label: t!("channel-edit-header-label"),
                placeholder: t!("channel-edit-header-placeholder"),
            },
            Self::Purpose => FieldWords {
                title: t!("channel-edit-purpose-title"),
                description: t!("channel-edit-purpose-description"),
                label: t!("channel-edit-purpose-label"),
                placeholder: t!("channel-edit-purpose-placeholder"),
            },
            Self::DefaultCategory => FieldWords {
                title: t!("channel-default-category-title"),
                description: t!("channel-default-category-description"),
                label: t!("channel-default-category-label"),
                placeholder: t!("channel-default-category-placeholder"),
            },
            Self::ConvertGroup => FieldWords {
                title: t!("channel-convert-group-title"),
                description: t!("channel-convert-group-description"),
                label: t!("channel-convert-group-label"),
                placeholder: t!("channel-convert-group-placeholder"),
            },
        }
    }

    pub fn title(self) -> SharedString {
        self.words().title
    }

    fn needs_text(self) -> bool {
        matches!(self, Self::Name | Self::ConvertGroup)
    }

    /// Mattermost's limits.
    pub fn max_len(self) -> usize {
        match self {
            Self::Name | Self::ConvertGroup => 64,
            Self::Header => 1024,
            Self::Purpose => 250,
            Self::DefaultCategory => crate::categories::MAX_NAME,
        }
    }
}

/// The names of the categories a channel can go to by default: the ones
/// people made, since each person has Favorites and Channels of their own.
pub fn category_names<'a>(
    categories: impl Iterator<Item = (crate::sidebar::CategoryKind, &'a SharedString)>,
) -> Vec<SharedString> {
    let mut names: Vec<SharedString> = Vec::new();
    for (kind, name) in categories {
        if kind == crate::sidebar::CategoryKind::Custom && !names.contains(name) {
            names.push(name.clone());
        }
    }
    names
}

/// The user's own categories under the box for a default one: a press puts
/// the name in the box.
pub fn category_choice(
    names: &[SharedString],
    input: &Entity<InputState>,
    theme: &UiTheme,
) -> Option<gpui_kit::AnyElement> {
    if names.is_empty() {
        return None;
    }
    let buttons = names.iter().enumerate().map(|(index, name)| {
        let (input, value) = (input.clone(), name.clone());
        outline_sm(id!("channel.category.{index}"), name.clone())
            .on_click(move |_, window, cx| input.set_text(value.clone(), window, cx))
    });
    Some(
        col(theme, 1.5)
            .child(
                div()
                    .muted(theme)
                    .child(t!("channel-default-category-yours")),
            )
            .child(
                div()
                    .flex()
                    .mirror_row(theme.direction)
                    .flex_wrap()
                    .gap(theme.space(1.5))
                    .children(buttons),
            )
            .into_any_element(),
    )
}

/// What the dialog decided.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChannelEditEvent {
    Save {
        field: ChannelField,
        value: SharedString,
        /// For [`ChannelField::ConvertGroup`], the team it moves to.
        team: Option<SharedString>,
        /// For [`ChannelField::Name`], a new handle for the address.
        url: Option<SharedString>,
    },
}

/// The box for a channel's address, after the `prefix` it starts with.
pub(crate) fn url_group(
    id: &str,
    url: &Entity<InputState>,
    prefix: SharedString,
    theme: &UiTheme,
) -> InputGroup {
    InputGroup::new(id!("{id}.group"), Input::new(url)).addon(
        InputGroupAddon::new(id!("{id}.prefix")).child(
            InputGroupText::new()
                .min_w_0()
                .max_w(theme.space(64.))
                .overflow_hidden()
                .whitespace_nowrap()
                .child(div().truncate().child(prefix)),
        ),
    )
}

/// What is wrong with `handle` as the end of a channel's address, as
/// Mattermost's Rename channel checks it; `None` when it will do.
pub fn url_problem(handle: &str) -> Option<SharedString> {
    let len = handle.chars().count();
    if !(2..=64).contains(&len) {
        return Some(t!("channel-edit-url-length"));
    }
    if !handle
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
    {
        return Some(t!("channel-edit-url-characters"));
    }
    let alphanumeric = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphanumeric());
    if !alphanumeric(handle.chars().next()) || !alphanumeric(handle.chars().last()) {
        return Some(t!("channel-edit-url-ends"));
    }
    if handle.contains("__") {
        return Some(t!("channel-edit-url-underscores"));
    }
    None
}

/// The rename / header / purpose dialog body.
pub struct ChannelEditView {
    field: ChannelField,
    input: Entity<InputState>,
    pub(crate) handle: DialogHandle,
    focus_input: bool,
    /// For [`ChannelField::ConvertGroup`]: the teams everyone is in as
    /// (id, name), `None` until the server says.
    teams: Option<Vec<(SharedString, SharedString)>>,
    team: Option<SharedString>,
    /// For [`ChannelField::DefaultCategory`]: the categories there are.
    categories: Vec<SharedString>,
    /// The end of the channel's address, editable while renaming.
    url: Entity<InputState>,
    /// The address up to `url`, when Rename channel knows it.
    url_prefix: Option<SharedString>,
    url_initial: String,
    /// Town Square's address never changes, as in Mattermost.
    url_locked: bool,
    _subscriptions: [gpui_kit::Subscription; 2],
}

impl EventEmitter<ChannelEditEvent> for ChannelEditView {}

impl ChannelEditView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx));
        let url = cx.new(|cx| InputState::new(window, cx));
        let subscriptions = [
            save_on_enter(&input, Self::save, window, cx),
            save_on_enter(&url, Self::save, window, cx),
        ];
        Self {
            field: ChannelField::Header,
            input,
            handle: DialogHandle::new(false),
            focus_input: false,
            teams: None,
            team: None,
            categories: Vec::new(),
            url,
            url_prefix: None,
            url_initial: String::new(),
            url_locked: false,
            _subscriptions: subscriptions,
        }
    }

    pub fn field(&self) -> ChannelField {
        self.field
    }

    /// Opens the dialog on `field` with its current value selected for
    /// typing over.
    pub fn open(
        &mut self,
        field: ChannelField,
        current: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.field = field;
        self.teams = None;
        self.team = None;
        self.url_prefix = None;
        self.input.update(cx, |input, cx| {
            input.set_value(current, window, cx);
            input.set_placeholder(field.words().placeholder, window, cx);
        });
        self.handle.open(window, cx);
        self.focus_input = true;
        cx.notify();
    }

    /// Offers the end of `link`, the channel's address, for editing
    /// beside the name.
    pub fn set_link(&mut self, link: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some((prefix, handle)) = link.rsplit_once('/') else {
            return;
        };
        self.url_prefix = Some(format!("{prefix}/").into());
        self.url_initial = handle.to_owned();
        self.url_locked = handle == matty_model::rights::DEFAULT_CHANNEL;
        self.url.set_text(handle, window, cx);
        cx.notify();
    }

    /// The user's categories, to pick from in place of typing one.
    pub fn set_categories(&mut self, categories: Vec<SharedString>) {
        self.categories = categories;
    }

    /// The new handle for the address, when the user changed it.
    fn changed_url(&self, cx: &App) -> Option<String> {
        self.url_prefix.as_ref()?;
        let url = self.url.typed(cx);
        (url != self.url_initial).then_some(url)
    }

    fn value(&self, cx: &App) -> String {
        self.input.typed(cx)
    }

    /// The teams a group message may move to, `current` picked when it
    /// is one of them.
    pub fn set_teams(
        &mut self,
        teams: Vec<(SharedString, SharedString)>,
        current: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        self.team = teams
            .iter()
            .find(|(id, _)| Some(id.as_ref()) == current)
            .or(teams.first())
            .map(|(id, _)| id.clone());
        self.teams = Some(teams);
        cx.notify();
    }

    fn can_save(&self, cx: &App) -> bool {
        let value = self.value(cx);
        let len = value.chars().count();
        len <= self.field.max_len()
            && (!self.field.needs_text() || len >= 2)
            && (self.field != ChannelField::ConvertGroup || self.team.is_some())
            && self
                .changed_url(cx)
                .is_none_or(|url| url_problem(&url).is_none())
    }

    /// The address box under the name while renaming, as Mattermost's.
    fn url_field(&self, theme: &UiTheme, cx: &App) -> Option<gpui_kit::AnyElement> {
        let prefix = self.url_prefix.clone()?;
        let problem = self.changed_url(cx).and_then(|url| url_problem(&url));
        let group =
            url_group("channel.edit.url", &self.url, prefix, theme).read_only(self.url_locked);
        let field =
            Field::from_control("channel.edit.url", group).label(t!("channel-edit-url-label"));
        Some(
            match problem {
                Some(problem) => field.error(problem),
                None if self.url_locked => field.description(t!("channel-edit-url-locked")),
                None => field.description(t!("channel-edit-url-hint")),
            }
            .into_any_element(),
        )
    }

    fn team_choice(&self, cx: &mut Context<Self>) -> Option<gpui_kit::AnyElement> {
        if self.field != ChannelField::ConvertGroup {
            return None;
        }
        let theme = UiTheme::read(cx).clone();
        let note = |text: SharedString| div().muted(&theme).child(text).into_any_element();
        let Some(teams) = self.teams.as_ref() else {
            return Some(note(t!("channel-convert-group-finding-teams")));
        };
        match teams.as_slice() {
            [] => Some(
                div()
                    .text(style::META, theme.colors.destructive, &theme)
                    .child(t!("channel-convert-group-no-team"))
                    .into_any_element(),
            ),
            [(_, name)] => Some(note(t!(
                "channel-convert-group-one-team",
                team = name.to_string()
            ))),
            teams => {
                let label = t!("channel-convert-group-team");
                let mut group = RadioGroup::new("channel.convert.team")
                    .aria_label(label.clone())
                    .value(self.team.clone().unwrap_or_default());
                for (id, name) in teams {
                    group = group.item(
                        RadioItem::new(id!("channel.convert.team.{id}"), id.clone())
                            .label(name.clone()),
                    );
                }
                Some(
                    col(&theme, 2.)
                        .child(
                            div()
                                .text(style::UI_STRONG, theme.colors.foreground, &theme)
                                .child(label),
                        )
                        .child(group.on_change(cx.listener(
                            move |this, next: &SharedString, _, cx| {
                                this.team = Some(next.clone());
                                cx.notify();
                            },
                        )))
                        .into_any_element(),
                )
            }
        }
    }

    /// The header as the channel will show it, under the box, as
    /// Mattermost's Preview shows it: headers are Markdown.
    fn header_preview(&self, theme: &UiTheme, cx: &App) -> Option<gpui_kit::AnyElement> {
        if self.field != ChannelField::Header {
            return None;
        }
        let value = self.value(cx);
        if value.is_empty() {
            return None;
        }
        Some(
            col(theme, 1.)
                .child(div().muted(theme).child(t!("channel-edit-preview")))
                .child(
                    div()
                        .max_h(theme.space(24.))
                        .overflow_hidden()
                        .rounded(theme.radius.md)
                        .border_1()
                        .border_color(theme.colors.border)
                        .px(theme.space(3.))
                        .py(theme.space(2.))
                        .text(style::UI, theme.colors.foreground, theme)
                        .child(crate::links::markdown_body(
                            "channel.edit.preview.body",
                            &value,
                            &[],
                            |url, _, cx| crate::browser::open(url, cx),
                            None,
                            cx,
                        )),
                )
                .into_any_element(),
        )
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_save(cx) {
            return;
        }
        let value: SharedString = self.value(cx).into();
        let url = self.changed_url(cx).map(SharedString::from);
        self.handle.close(window, cx);
        cx.emit(ChannelEditEvent::Save {
            field: self.field,
            value,
            team: self.team.clone(),
            url,
        });
    }
}

impl Render for ChannelEditView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = UiTheme::read(cx).clone();
        focus_once(&mut self.focus_input, &self.input, window, cx);
        let field = self.field;
        let words = field.words();
        let (hint, save) = if field == ChannelField::ConvertGroup {
            (
                t!("channel-convert-group-enter-hint"),
                t!("channel-convert-group-save"),
            )
        } else {
            (t!("channel-edit-enter-hint"), t!("word-save"))
        };
        let len = self.value(cx).chars().count();
        let over = len > field.max_len();
        let count = t!("channel-edit-count", len = len, max = field.max_len());
        let mut input = Field::new("channel.edit.input", &self.input).label(words.label);
        if over {
            input = input.error(t!("channel-edit-too-long", max = field.max_len()));
        } else {
            input = input.description(count);
        }
        col(&theme, 4.)
            .child(crate::style::heading(
                &theme,
                "channel.edit",
                words.title,
                words.description,
                cx,
            ))
            .child(input)
            .children(self.url_field(&theme, cx))
            .children(self.header_preview(&theme, cx))
            .children(self.team_choice(cx))
            .when(field == ChannelField::DefaultCategory, |dialog| {
                dialog.children(category_choice(&self.categories, &self.input, &theme))
            })
            .child(
                h_flex()
                    .justify_between()
                    .pt(theme.space(2.))
                    .child(div().muted(&theme).child(hint))
                    .child(
                        div()
                            .flex()
                            .gap(theme.space(2.))
                            .child(cancel("channel.edit.cancel", &self.handle))
                            .child(
                                primary("channel.edit.save", save)
                                    .disabled(!self.can_save(cx))
                                    .on_click(
                                        cx.listener(|this, _, window, cx| this.save(window, cx)),
                                    ),
                            ),
                    ),
            )
    }
}

/// What the banner dialog decided.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BannerEvent {
    Save(matty_api::models::ChannelBanner),
}

/// Mattermost's limit on a banner's text.
pub const BANNER_MAX_LEN: usize = 1024;

/// The color a banner starts with, as in the official client.
const BANNER_DEFAULT_COLOR: &str = "#dddddd";

/// Colors offered beside the sliders, by name: gray, then the hues a
/// banner usually carries.
const BANNER_SWATCHES: [(&str, &str); 6] = [
    ("channel-banner-swatch-gray", "#dddddd"),
    ("channel-banner-swatch-red", "#d24b4e"),
    ("channel-banner-swatch-orange", "#ec8832"),
    ("channel-banner-swatch-yellow", "#ffbc1f"),
    ("channel-banner-swatch-green", "#3db887"),
    ("channel-banner-swatch-blue", "#1c58d9"),
];

/// `typed` as `#rrggbb` when it is a whole hex color, with or without `#`.
fn banner_hex(typed: &str) -> Option<String> {
    let digits = typed.trim().trim_start_matches('#').to_ascii_lowercase();
    if digits.len() != 6 || !digits.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    Some(format!("#{digits}"))
}

fn oklch_of(hex: &str) -> Option<Oklch> {
    crate::mattermost_theme::parse_color(hex).map(Oklch::from_rgba)
}

/// The channel banner dialog (Mattermost's Channel Settings,
/// Configuration): on or off, its text and its color, with a preview.
pub struct BannerView {
    pub(crate) handle: DialogHandle,
    saved: matty_api::models::ChannelBanner,
    enabled: bool,
    text: Entity<InputState>,
    hex: Entity<InputState>,
    picker: Entity<ColorPickerState>,
    /// The color to save, `#rrggbb`: typed whole or picked.
    color: String,
    focus_text: bool,
    _subscriptions: [gpui_kit::Subscription; 3],
}

impl EventEmitter<BannerEvent> for BannerView {}

impl BannerView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let text = cx.new(|cx| {
            let mut input = InputState::new(window, cx);
            input.set_placeholder(t!("channel-banner-text-placeholder"), window, cx);
            input
        });
        let hex = cx.new(|cx| InputState::new(window, cx));
        let start = oklch_of(BANNER_DEFAULT_COLOR).unwrap_or(Oklch::new(0.9, 0., 0.));
        let picker = cx.new(|cx| ColorPickerState::new(start, cx));
        let subscriptions = [
            save_on_enter(&text, Self::save, window, cx),
            cx.subscribe_in(&hex, window, |this, _, event: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.save(window, cx);
                    return;
                }
                let typed = this.hex.read(cx).value().to_string();
                if let Some(hex) = banner_hex(&typed)
                    && hex != this.color
                {
                    this.color = hex;
                    if let Some(color) = oklch_of(&this.color) {
                        this.picker
                            .update(cx, |picker, cx| picker.set_value(color, window, cx));
                    }
                }
                cx.notify();
            }),
            cx.subscribe_in(
                &picker,
                window,
                |this, _, event: &ColorPickerEvent, window, cx| {
                    let ColorPickerEvent::Change(picked) = *event;
                    // Setting the sliders from a typed color comes back
                    // here a hair off; the typed color stands.
                    if oklch_of(&this.color).is_some_and(|color| near(color, picked)) {
                        return;
                    }
                    this.color = crate::style::palette::css_hex(picked.to_rgba());
                    let color = this.color.clone();
                    this.hex.set_text(color, window, cx);
                    cx.notify();
                },
            ),
        ];
        Self {
            handle: DialogHandle::new(false),
            saved: matty_api::models::ChannelBanner::default(),
            enabled: false,
            text,
            hex,
            picker,
            color: BANNER_DEFAULT_COLOR.to_owned(),
            focus_text: false,
            _subscriptions: subscriptions,
        }
    }

    /// Opens the dialog on the channel's saved `banner`.
    pub fn open(
        &mut self,
        banner: matty_api::models::ChannelBanner,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.enabled = banner.enabled;
        self.color =
            banner_hex(&banner.background_color).unwrap_or_else(|| BANNER_DEFAULT_COLOR.to_owned());
        let text = banner.text.clone();
        self.text.set_text(text, window, cx);
        let color = self.color.clone();
        self.hex.set_text(color.clone(), window, cx);
        if let Some(picked) = oklch_of(&color) {
            self.picker
                .update(cx, |picker, cx| picker.set_value(picked, window, cx));
        }
        self.saved = banner;
        self.handle.open(window, cx);
        self.focus_text = self.enabled;
        cx.notify();
    }

    /// The banner the dialog would save.
    fn banner(&self, cx: &App) -> matty_api::models::ChannelBanner {
        matty_api::models::ChannelBanner {
            enabled: self.enabled,
            text: self.text.read(cx).value().trim().to_owned(),
            background_color: self.color.clone(),
        }
    }

    /// What stops a save: an on banner needs its text, within the limit.
    fn problem(&self, cx: &App) -> Option<SharedString> {
        let len = self.text.read(cx).value().trim().chars().count();
        if len > BANNER_MAX_LEN {
            return Some(t!("channel-edit-too-long", max = BANNER_MAX_LEN));
        }
        (self.enabled && len == 0).then(|| t!("channel-banner-text-required"))
    }

    fn can_save(&self, cx: &App) -> bool {
        self.problem(cx).is_none() && self.banner(cx) != self.saved
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_save(cx) {
            return;
        }
        let banner = self.banner(cx);
        self.handle.close(window, cx);
        cx.emit(BannerEvent::Save(banner));
    }

    fn preview(&self, theme: &UiTheme, cx: &App) -> Option<gpui_kit::AnyElement> {
        let text = self.text.typed(cx);
        if !self.enabled || text.is_empty() {
            return None;
        }
        let (background, foreground) = crate::channel::banner_colors(&self.color)?;
        let (plain, _) = crate::main_window::announcement_text(&text);
        Some(
            col(theme, 1.)
                .child(
                    div()
                        .text(style::UI_STRONG, theme.colors.foreground, theme)
                        .child(t!("channel-edit-preview")),
                )
                .child(
                    div()
                        .px(theme.space(3.))
                        .py(theme.space(1.5))
                        .rounded(theme.radius.md)
                        .flex()
                        .justify_center()
                        .bg(background)
                        .text_color(foreground)
                        .type_style(style::UI_STRONG, theme)
                        .child(one_line(plain)),
                )
                .into_any_element(),
        )
    }
}

/// Two colors a slider step or less apart.
fn near(a: Oklch, b: Oklch) -> bool {
    let hue = (a.hue - b.hue).rem_euclid(360.);
    (a.lightness - b.lightness).abs() < 0.02
        && (a.chroma - b.chroma).abs() < 0.01
        && (hue.min(360. - hue) < 2. || a.chroma < 0.01)
}

impl Render for BannerView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = UiTheme::read(cx).clone();
        focus_once(&mut self.focus_text, &self.text, window, cx);
        let len = self.text.read(cx).value().trim().chars().count();
        let mut text = Field::new("channel.banner-edit.text", &self.text)
            .label(t!("channel-banner-text-label"));
        text = match self.problem(cx) {
            Some(problem) => text.error(problem),
            _ => text.description(t!("channel-edit-count", len = len, max = BANNER_MAX_LEN)),
        };
        let swatches = BANNER_SWATCHES.iter().filter_map(|(key, hex)| {
            Some(ColorSwatch::new(
                crate::i18n::text(key, &[]),
                oklch_of(hex)?,
            ))
        });
        let switch_title = t!("channel-banner-enable");
        col(&theme, 4.)
            .child(crate::style::heading(
                &theme,
                "channel.banner-edit",
                t!("channel-banner-title"),
                t!("channel-banner-description"),
                cx,
            ))
            .child(
                row(&theme, 4.)
                    .justify_between()
                    .child(
                        div()
                            .text(style::UI, theme.colors.foreground, &theme)
                            .child(switch_title.clone()),
                    )
                    .child(
                        Switch::new("channel.banner-edit.enabled")
                            .checked(self.enabled)
                            .aria_label(switch_title)
                            .on_change(cx.listener(move |this, &next, _, cx| {
                                this.enabled = next;
                                this.focus_text = next;
                                cx.notify();
                            })),
                    ),
            )
            .when(self.enabled, |body| {
                body.child(text).child(
                    col(&theme, 2.)
                        .child(
                            Field::new("channel.banner-edit.color", &self.hex)
                                .label(t!("channel-banner-color-label")),
                        )
                        .child(ColorPicker::new(&self.picker).swatches(swatches)),
                )
            })
            .children(self.preview(&theme, cx))
            .child(
                actions_row(&theme)
                    .child(cancel("channel.banner-edit.cancel", &self.handle))
                    .child(
                        primary("channel.banner-edit.save", t!("word-save"))
                            .disabled(!self.can_save(cx))
                            .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
                    ),
            )
    }
}

/// What the notification dialog decided.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotificationsEvent {
    Save {
        muted: bool,
        notifications: ChannelNotifications,
    },
}

/// The account settings a channel's "Use my default" stands for, kept
/// current by the main window from the user's `notify_props`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotifyDefaults {
    pub desktop: NotifyLevel,
    pub mobile: NotifyLevel,
    pub desktop_threads: bool,
    pub mobile_threads: bool,
    /// Collapsed reply threads are on; without them nobody follows threads.
    pub threads_on: bool,
    pub sound: bool,
    pub sound_name: matty_notify::Sound,
}

impl gpui_kit::Global for NotifyDefaults {}

impl Default for NotifyDefaults {
    fn default() -> Self {
        Self::of(&std::collections::HashMap::new(), true)
    }
}

impl NotifyDefaults {
    /// The switch that lets the phone go with `desktop`, and what it does.
    /// "Use my default" on both is not the same on both where the account's
    /// phone has a default of its own.
    fn phone_words(&self, desktop: NotifyLevel) -> (SharedString, SharedString) {
        if desktop == NotifyLevel::Default && self.mobile != self.desktop {
            (
                t!("channel-notifications-mobile-default"),
                t!(
                    "channel-notifications-mobile-default-detail",
                    level = self.mobile.label().to_string()
                ),
            )
        } else {
            (
                t!("channel-notifications-mobile-same"),
                t!("channel-notifications-mobile-same-detail"),
            )
        }
    }

    /// Reads the user's `notify_props`, with Mattermost's defaults.
    pub fn of(props: &std::collections::HashMap<String, String>, threads_on: bool) -> Self {
        let level = |key: &str| match props.get(key).map(String::as_str) {
            Some("all") => NotifyLevel::All,
            Some("none") => NotifyLevel::None,
            _ => NotifyLevel::Mentions,
        };
        let threads = |key: &str| props.get(key).is_none_or(|value| value == "all");
        Self {
            desktop: level("desktop"),
            mobile: level("push"),
            desktop_threads: threads("desktop_threads"),
            mobile_threads: threads("push_threads"),
            threads_on,
            sound: props
                .get("desktop_sound")
                .is_none_or(|value| value != "false"),
            sound_name: matty_notify::Sound::from_prop(
                props.get("desktop_notification_sound").map(String::as_str),
            ),
        }
    }

    /// Whether the thread replies switch applies: Mattermost asks about
    /// followed threads only where a channel notifies for mentions alone.
    fn asks_threads(self, level: NotifyLevel, account: NotifyLevel) -> bool {
        let level = if level == NotifyLevel::Default {
            account
        } else {
            level
        };
        self.threads_on && level == NotifyLevel::Mentions
    }
}

/// The per-channel notification preferences dialog body.
pub struct NotificationsView {
    channel: SharedString,
    channel_id: SharedString,
    /// The user's keywords don't notify here (#1672): kept on this
    /// computer, not with the server's preferences.
    keywords_ignored: bool,
    /// At most one notification in a while (#1711), device-local.
    spaced: bool,
    /// What notifies here still does during Do not disturb (#1767),
    /// synced as the people who get through are.
    through_dnd: bool,
    /// Words that notify here only (#1769), made when the dialog first
    /// opens.
    words: Option<Entity<InputState>>,
    muted: bool,
    prefs: ChannelNotifications,
    /// Mobile follows the desktop choices, as Mattermost's "Use the same
    /// notification settings as desktop"; on while they already match.
    mobile_same: bool,
    /// "More options" is open; it opens by itself when something behind it
    /// differs from the default.
    more: bool,
    pub(crate) handle: DialogHandle,
    /// The sound picker, made the first time the dialog opens.
    sounds: Option<(Entity<SelectState>, gpui_kit::Subscription)>,
}

impl EventEmitter<NotificationsEvent> for NotificationsView {}

impl Default for NotificationsView {
    fn default() -> Self {
        Self::new()
    }
}

impl NotificationsView {
    pub fn new() -> Self {
        Self {
            channel: SharedString::default(),
            channel_id: SharedString::default(),
            keywords_ignored: false,
            spaced: false,
            through_dnd: false,
            words: None,
            muted: false,
            prefs: ChannelNotifications::default(),
            mobile_same: true,
            more: false,
            handle: DialogHandle::new(false),
            sounds: None,
        }
    }

    pub fn open(
        &mut self,
        channel: SharedString,
        channel_id: SharedString,
        muted: bool,
        prefs: ChannelNotifications,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.keywords_ignored = crate::settings::get(cx)
            .keywords_ignored
            .iter()
            .any(|id| *id == *channel_id);
        self.spaced = crate::settings::get(cx)
            .notify_spaced
            .iter()
            .any(|id| *id == *channel_id);
        self.through_dnd = crate::people_lists::DndAllowed::has(&channel_id, cx);
        let words = crate::settings::get(cx)
            .channel_words(&channel_id)
            .join(", ");
        let field = self
            .words
            .get_or_insert_with(|| {
                cx.new(|cx| {
                    let mut input = InputState::new(window, cx);
                    input.set_placeholder(t!("channel-notifications-words-hint"), window, cx);
                    input
                })
            })
            .clone();
        field.set_text(words, window, cx);
        self.channel = channel;
        self.channel_id = channel_id;
        self.muted = muted;
        self.prefs = prefs;
        self.mobile_same = Self::mobile_matches(prefs);
        self.more = self.changed_behind_more(cx) > 0;
        let sounds = self.sounds(window, cx);
        let name = SharedString::from(self.sound_name(cx).prop());
        sounds.update(cx, |state, cx| state.set_value(Some(name), window, cx));
        self.handle.open(window, cx);
        cx.notify();
    }

    /// How many choices behind "More options" differ from their defaults.
    fn changed_behind_more(&self, cx: &App) -> usize {
        let usual = ChannelNotifications::default();
        let words = self
            .words
            .as_ref()
            .is_some_and(|field| !field.read(cx).value().trim().is_empty());
        [
            !self.mobile_same,
            self.prefs.ignore_channel_mentions != usual.ignore_channel_mentions,
            self.keywords_ignored,
            words,
            self.spaced,
            self.through_dnd && crate::people_lists::DndAllowed::editable(cx),
            self.prefs.mark_unread_mentions_only != usual.mark_unread_mentions_only,
            self.prefs.auto_follow_threads != usual.auto_follow_threads,
        ]
        .into_iter()
        .filter(|changed| *changed)
        .count()
    }

    /// The sound this channel plays, its own or the account's.
    fn sound_name(&self, cx: &App) -> matty_notify::Sound {
        self.prefs.sound_name.unwrap_or_else(|| {
            cx.try_global::<NotifyDefaults>()
                .copied()
                .unwrap_or_default()
                .sound_name
        })
    }

    fn sounds(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<SelectState> {
        if let Some((state, _)) = &self.sounds {
            return state.clone();
        }
        let items = matty_notify::Sound::ALL
            .iter()
            .map(|sound| SelectItem::new(sound.prop(), sound.prop()));
        let state = cx.new(|cx| SelectState::new(items, window, cx));
        let subscription = cx.subscribe(&state, |this, _, event: &SelectEvent, cx| {
            let SelectEvent::Change(Some(value)) = event else {
                return;
            };
            let sound = matty_notify::Sound::from_prop(Some(value.as_ref()));
            // Opening the dialog sets the current sound; only a pick plays.
            if sound == this.sound_name(cx) {
                return;
            }
            crate::main_window::sounds::play(sound, cx);
            this.prefs.sound_name = Some(sound);
            cx.notify();
        });
        self.sounds = Some((state.clone(), subscription));
        state
    }

    /// The notification levels, thread replies and sound back to the
    /// account's, as Mattermost's "Reset to default"; mute and the other
    /// switches stay.
    fn reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.prefs = Self::reset_prefs(self.prefs);
        self.mobile_same = true;
        let name = SharedString::from(self.sound_name(cx).prop());
        if let Some((sounds, _)) = &self.sounds {
            sounds.update(cx, |state, cx| state.set_value(Some(name), window, cx));
        }
        cx.notify();
    }

    fn mobile_matches(prefs: ChannelNotifications) -> bool {
        prefs.mobile == prefs.desktop && prefs.mobile_threads == prefs.desktop_threads
    }

    /// What Save stores: with the same-as-desktop switch on, mobile takes
    /// the desktop choices.
    fn saved_prefs(&self) -> ChannelNotifications {
        let mut prefs = self.prefs;
        if self.mobile_same {
            prefs.mobile = prefs.desktop;
            prefs.mobile_threads = prefs.desktop_threads;
        }
        prefs
    }

    fn reset_prefs(prefs: ChannelNotifications) -> ChannelNotifications {
        let default = ChannelNotifications::default();
        ChannelNotifications {
            desktop: default.desktop,
            mobile: default.mobile,
            desktop_threads: default.desktop_threads,
            mobile_threads: default.mobile_threads,
            sound: default.sound,
            sound_name: default.sound_name,
            ..prefs
        }
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.handle.close(window, cx);
        let (channel_id, ignore, spaced) =
            (self.channel_id.clone(), self.keywords_ignored, self.spaced);
        let words = self.words.as_ref().map(|field| field.read(cx).value());
        crate::settings::change(cx, |settings| {
            crate::settings::list(&mut settings.keywords_ignored, &channel_id, ignore);
            crate::settings::list(&mut settings.notify_spaced, &channel_id, spaced);
            settings.set_channel_words(&channel_id, &words.unwrap_or_default());
        });
        if self.through_dnd != crate::people_lists::DndAllowed::has(&channel_id, cx) {
            crate::people_lists::DndAllowed::set(&channel_id, self.through_dnd, cx);
        }
        cx.emit(NotificationsEvent::Save {
            muted: self.muted,
            notifications: self.saved_prefs(),
        });
    }

    /// What few people change for one channel, behind "More options".
    fn more_rows(&self, defaults: NotifyDefaults, cx: &mut Context<Self>) -> gpui_kit::Div {
        let theme = UiTheme::read(cx).clone();
        let (prefs, muted) = (self.prefs, self.muted);
        let (same, same_detail) = defaults.phone_words(prefs.desktop);
        col(&theme, 5.)
            .pt(theme.space(3.))
            .child(self.switch_row(
                "channel.notifications.mobile-same",
                same,
                same_detail,
                self.mobile_same,
                muted,
                |this, next| this.mobile_same = next,
                cx,
            ))
            .when(!self.mobile_same, |this| {
                this.child(self.level_group(
                    "channel.notifications.mobile",
                    t!("channel-notifications-mobile"),
                    prefs.mobile,
                    defaults.mobile,
                    |prefs, level| prefs.mobile = level,
                    cx,
                ))
            })
            .when(
                !self.mobile_same && defaults.asks_threads(prefs.mobile, defaults.mobile),
                |this| {
                    this.child(self.switch_row(
                        "channel.notifications.mobile-threads",
                        t!("channel-notifications-threads"),
                        t!("channel-notifications-threads-detail"),
                        prefs.mobile_threads.unwrap_or(defaults.mobile_threads),
                        muted,
                        |this, next| this.prefs.mobile_threads = Some(next),
                        cx,
                    ))
                },
            )
            .child(self.switch_row(
                "channel.notifications.ignore-channel-mentions",
                t!("channel-notifications-ignore-everyone"),
                t!("channel-notifications-ignore-everyone-detail"),
                prefs.ignore_channel_mentions,
                muted,
                |this, next| this.prefs.ignore_channel_mentions = next,
                cx,
            ))
            .child(self.switch_row(
                "channel.notifications.ignore-keywords",
                t!("channel-notifications-ignore-keywords"),
                t!("channel-notifications-ignore-keywords-detail"),
                self.keywords_ignored,
                muted,
                |this, next| this.keywords_ignored = next,
                cx,
            ))
            .children(self.words.clone().map(|field| {
                col(&theme, 1.)
                    .child(
                        div()
                            .text(style::UI, theme.colors.foreground, &theme)
                            .child(t!("channel-notifications-words")),
                    )
                    .child(
                        div()
                            .muted(&theme)
                            .child(t!("channel-notifications-words-detail")),
                    )
                    .child(
                        Input::new(&field)
                            .disabled(muted)
                            .aria_label(t!("channel-notifications-words")),
                    )
            }))
            .child(self.switch_row(
                "channel.notifications.spaced",
                t!("channel-notifications-spaced"),
                t!(
                    "channel-notifications-spaced-detail",
                    minutes = crate::main_window::NOTIFY_SPACING_MINUTES
                ),
                self.spaced,
                muted,
                |this, next| this.spaced = next,
                cx,
            ))
            .when(crate::people_lists::DndAllowed::editable(cx), |body| {
                body.child(self.switch_row(
                    "channel.notifications.through-dnd",
                    t!("channel-notifications-through-dnd"),
                    t!("channel-notifications-through-dnd-detail"),
                    self.through_dnd,
                    muted,
                    |this, next| this.through_dnd = next,
                    cx,
                ))
            })
            .child(self.switch_row(
                "channel.notifications.mentions-only",
                t!("channel-notifications-mentions-only"),
                t!("channel-notifications-mentions-only-detail"),
                prefs.mark_unread_mentions_only,
                muted,
                |this, next| this.prefs.mark_unread_mentions_only = next,
                cx,
            ))
            .child(self.switch_row(
                "channel.notifications.auto-follow",
                t!("channel-notifications-auto-follow"),
                t!("channel-notifications-auto-follow-detail"),
                prefs.auto_follow_threads,
                muted,
                |this, next| this.prefs.auto_follow_threads = next,
                cx,
            ))
    }

    fn level_group(
        &self,
        id: &'static str,
        label: SharedString,
        value: NotifyLevel,
        account: NotifyLevel,
        write: fn(&mut ChannelNotifications, NotifyLevel),
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let mut group = RadioGroup::new(id)
            .aria_label(label.clone())
            .disabled(self.muted)
            .value(value.id());
        for level in NotifyLevel::ALL {
            group = group.item(
                RadioItem::new(id!("{id}.{}", level.id()), level.id())
                    // The default says what it comes to.
                    .label(if level == NotifyLevel::Default {
                        t!(
                            "notify-level-default-is",
                            level = account.label().to_string()
                        )
                    } else {
                        level.label()
                    }),
            );
        }
        col(&theme, 2.)
            .child(
                div()
                    .text(style::UI_STRONG, theme.colors.foreground, &theme)
                    .child(label),
            )
            .child(
                group.on_change(cx.listener(move |this, next: &SharedString, _, cx| {
                    write(
                        &mut this.prefs,
                        NotifyLevel::of_id(next).unwrap_or_default(),
                    );
                    cx.notify();
                })),
            )
    }

    #[allow(clippy::too_many_arguments)]
    fn switch_row(
        &self,
        id: &'static str,
        title: SharedString,
        detail: SharedString,
        checked: bool,
        disabled: bool,
        write: fn(&mut Self, bool),
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        row(&theme, 4.)
            .justify_between()
            .child(
                col(&theme, 0.5)
                    .fill_w()
                    .child(
                        div()
                            .text(style::UI, theme.colors.foreground, &theme)
                            .child(title.clone()),
                    )
                    .child(div().muted(&theme).child(detail)),
            )
            .child(
                Switch::new(id)
                    .checked(checked)
                    .disabled(disabled)
                    .aria_label(title)
                    .on_change(cx.listener(move |this, &next, _, cx| {
                        write(this, next);
                        cx.notify();
                    })),
            )
    }
}

impl Render for NotificationsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = UiTheme::read(cx).clone();
        let prefs = self.prefs;
        let defaults = cx
            .try_global::<NotifyDefaults>()
            .copied()
            .unwrap_or_default();
        let muted = self.muted;
        let saved = self.saved_prefs();
        // Sounds go with desktop notifications, so not where none show.
        let desktop = if prefs.desktop == NotifyLevel::Default {
            defaults.desktop
        } else {
            prefs.desktop
        };
        let sound_off = muted || desktop == NotifyLevel::None;
        let sound_on = prefs.sound.unwrap_or(defaults.sound);
        let sounds = self.sounds.as_ref().map(|(state, _)| state.clone());
        // Where everything or nothing notifies, replies do as the rest.
        let asks_threads = defaults.asks_threads(prefs.desktop, defaults.desktop);
        let threads = match desktop {
            NotifyLevel::All => true,
            NotifyLevel::None => false,
            _ => prefs.desktop_threads.unwrap_or(defaults.desktop_threads),
        };
        let label = t!("channel-notifications-title");
        let changed = self.changed_behind_more(cx);
        let more = self.more;
        let rest = more.then(|| self.more_rows(defaults, cx));
        let more = v_flex()
            .child(
                style::more_options_trigger(
                    "channel.notifications.more",
                    &label,
                    more,
                    changed,
                    cx,
                )
                .px(gpui_kit::px(0.))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.more = !this.more;
                    cx.notify();
                })),
            )
            .child(
                collapsible("channel.notifications.more.region", more, window, cx).children(rest),
            );
        col(&theme, 5.)
            .fill_h()
            .child(crate::style::heading(
                &theme,
                "channel.notifications",
                t!("channel-notifications-title"),
                t!(
                    "channel-notifications-description",
                    channel = self.channel.to_string()
                ),
                cx,
            ))
            .child(
                col(&theme, 5.)
                    .id("channel.notifications.body")
                    .fill_h()
                    .overflow_y_scroll()
                    .child(self.level_group(
                        "channel.notifications.desktop",
                        t!("channel-notifications-desktop"),
                        prefs.desktop,
                        defaults.desktop,
                        |prefs, level| prefs.desktop = level,
                        cx,
                    ))
                    .child(self.switch_row(
                        "channel.notifications.mute",
                        t!("channel-notifications-mute"),
                        t!("channel-notifications-mute-detail"),
                        self.muted,
                        false,
                        |this, next| {
                            this.muted = next;
                            // The server keeps both as one setting.
                            this.prefs.mark_unread_mentions_only &= next;
                        },
                        cx,
                    ))
                    .when(muted, |this| {
                        this.child(
                            Alert::new("channel.notifications.muted")
                                .variant(AlertVariant::Info)
                                .icon(gpui_icons::LucideIcon::BellOff)
                                .title(t!("channel-notifications-muted"))
                                .description(t!("channel-notifications-muted-detail")),
                        )
                    })
                    // Nobody follows threads with collapsed threads off.
                    .when(defaults.threads_on, |this| {
                        this.child(self.switch_row(
                            "channel.notifications.desktop-threads",
                            t!("channel-notifications-threads"),
                            t!("channel-notifications-threads-detail"),
                            threads,
                            muted || !asks_threads,
                            |this, next| this.prefs.desktop_threads = Some(next),
                            cx,
                        ))
                    })
                    .child(
                        col(&theme, 2.)
                            .child(self.switch_row(
                                "channel.notifications.sound",
                                t!("channel-notifications-sound"),
                                t!("channel-notifications-sound-detail"),
                                sound_on && desktop != NotifyLevel::None,
                                sound_off,
                                |this, next| this.prefs.sound = Some(next),
                                cx,
                            ))
                            .when_some(
                                sounds.filter(|_| sound_on && !sound_off),
                                |this, sounds| {
                                    this.child(
                                        div()
                                            .w(scaled(&theme, metrics::FIELD_NARROW_WIDTH))
                                            .child(Select::new(&sounds).aria_label(t!(
                                                "channel-notifications-sound-name"
                                            ))),
                                    )
                                },
                            ),
                    )
                    .child(more),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(theme.space(2.))
                    .pt(theme.space(1.))
                    .when(!muted && Self::reset_prefs(saved) != saved, |row| {
                        row.child(
                            ghost(
                                "channel.notifications.reset",
                                t!("channel-notifications-reset"),
                            )
                            .on_click(cx.listener(|this, _, window, cx| this.reset(window, cx))),
                        )
                        .child(div().flex_1())
                    })
                    .child(cancel("channel.notifications.cancel", &self.handle))
                    .child(
                        primary("channel.notifications.save", t!("word-save"))
                            .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{BANNER_SWATCHES, NotifyDefaults, banner_hex, near, oklch_of, url_problem};
    use crate::channel::NotifyLevel;

    #[test]
    fn thread_replies_are_asked_about_where_only_mentions_notify() {
        let props = std::collections::HashMap::from([
            ("push".to_string(), "all".to_string()),
            ("desktop_threads".to_string(), "mention".to_string()),
        ]);
        let defaults = NotifyDefaults::of(&props, true);
        assert_eq!(defaults.desktop, NotifyLevel::Mentions);
        assert!(!defaults.desktop_threads && defaults.mobile_threads);
        assert!(defaults.asks_threads(NotifyLevel::Default, defaults.desktop));
        assert!(!defaults.asks_threads(NotifyLevel::Default, defaults.mobile));
        assert!(defaults.asks_threads(NotifyLevel::Mentions, defaults.mobile));
        assert!(!defaults.asks_threads(NotifyLevel::None, defaults.desktop));
        let off = NotifyDefaults::of(&props, false);
        assert!(!off.asks_threads(NotifyLevel::Mentions, off.desktop));
    }

    /// "Use my default" on both says what the phone does, unless it is the
    /// same as here.
    #[test]
    fn the_phone_default_is_named_where_it_differs() {
        let props = std::collections::HashMap::from([
            ("desktop".to_string(), "all".to_string()),
            ("push".to_string(), "mention".to_string()),
        ]);
        let defaults = NotifyDefaults::of(&props, true);
        let (title, detail) = defaults.phone_words(NotifyLevel::Default);
        assert_eq!(title.as_ref(), "Use my default on my phone");
        assert!(detail.contains("Mentions and direct messages"), "{detail}");
        let same = "Same on my phone";
        assert_eq!(defaults.phone_words(NotifyLevel::All).0.as_ref(), same);
        let alike = NotifyDefaults::default();
        assert_eq!(alike.phone_words(NotifyLevel::Default).0.as_ref(), same);
    }

    /// "More options" is closed for a channel nobody touched, or where only
    /// the controls in sight were, and open where something behind it was.
    #[gpui_kit::test]
    fn more_options_opens_where_something_in_it_was_changed(cx: &mut gpui_kit::TestAppContext) {
        use crate::channel::ChannelNotifications;
        cx.update(crate::test_support::init);
        let window = cx.add_window(|_, _| super::NotificationsView::new());
        let mut opens = |prefs: ChannelNotifications| {
            window
                .update(cx, |view, window, cx| {
                    view.open("design".into(), "c1".into(), false, prefs, window, cx);
                    view.more
                })
                .unwrap()
        };
        let usual = ChannelNotifications::default();
        assert!(!opens(usual));
        assert!(!opens(ChannelNotifications {
            sound: Some(false),
            ..usual
        }));
        assert!(opens(ChannelNotifications {
            ignore_channel_mentions: true,
            ..usual
        }));
        assert!(opens(ChannelNotifications {
            mobile: NotifyLevel::None,
            ..usual
        }));
    }

    #[test]
    fn mobile_can_follow_desktop() {
        let mut view = super::NotificationsView::new();
        view.prefs.desktop = NotifyLevel::All;
        view.prefs.desktop_threads = Some(true);
        view.prefs.mobile = NotifyLevel::None;
        view.mobile_same = true;
        let saved = view.saved_prefs();
        assert_eq!(saved.mobile, NotifyLevel::All);
        assert_eq!(saved.mobile_threads, Some(true));
        view.mobile_same = false;
        assert_eq!(view.saved_prefs().mobile, NotifyLevel::None);
        assert!(super::NotificationsView::mobile_matches(saved));
    }

    #[test]
    fn addresses_follow_mattermosts_rules() {
        assert_eq!(url_problem("release-2"), None);
        assert_eq!(url_problem("ops_team"), None);
        for bad in ["a", "Ops", "ops team", "-ops", "ops_", "ops__team"] {
            assert!(url_problem(bad).is_some(), "{bad} should be refused");
        }
        assert!(url_problem(&"a".repeat(65)).is_some());
    }

    #[test]
    fn a_banner_color_is_a_whole_hex_color() {
        assert_eq!(banner_hex("#1C58D9").as_deref(), Some("#1c58d9"));
        assert_eq!(banner_hex(" 3db887 ").as_deref(), Some("#3db887"));
        assert_eq!(banner_hex("#1c58d").as_deref(), None);
        assert_eq!(banner_hex("#1c58dz").as_deref(), None);
        assert_eq!(banner_hex("red"), None);
    }

    #[test]
    fn every_banner_swatch_round_trips_through_the_picker() {
        for (_, hex) in BANNER_SWATCHES {
            let color = oklch_of(hex).expect("a swatch parses");
            assert_eq!(crate::style::palette::css_hex(color.to_rgba()), hex);
        }
    }

    /// The sliders return a typed color a hair off, which must not replace it.
    #[test]
    fn a_color_is_near_one_a_hair_off() {
        let near = |a: &str, b: &str| near(oklch_of(a).unwrap(), oklch_of(b).unwrap());
        assert!(near("#1c58d9", "#1d59da"));
        assert!(near("#dddddd", "#dedddd"), "a grey has no hue to compare");
        assert!(!near("#1c58d9", "#d24b4e"));
        assert!(!near("#1c58d9", "#2c68e9"), "lighter");
    }
}
