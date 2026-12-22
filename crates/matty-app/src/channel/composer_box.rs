//! The message box under a channel or a thread, laid out as Mattermost's
//! (#219): the text, then the formatting bar with Aa, attach, emoji and
//! Send at its right end. Aa (Cmd/Ctrl+Alt+T) hides the bar, and the text
//! then shares its row with those buttons while it fits beside them.
//!
//! The bar shows Mattermost's everyday tools and keeps the rest in the menu
//! "More formatting options" at any width ([`Tool::in_menu`]).
//!
//! Every choice is made in the frame that draws it: the bar folds what does
//! not fit into that menu once layout has given it its width, and
//! the text's row is a wrapping flex row, so a thread opening beside the
//! channel never draws the old layout first.

use std::rc::Rc;
use std::time::Duration;

use web_time::Instant;

use gpui_icons::{LucideIcon, lucide};
use gpui_kit::base::ElementExt as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, ClickEvent, Context, Entity, Focusable as _, Global,
    InteractiveElement as _, IntoElement, ParentElement as _, Pixels, RenderOnce, SharedString,
    Styled as _, Subscription, Window, div, prelude::FluentBuilder as _, px, relative,
};

use crate::menu_commands;
use crate::settings::SettingsStore;
use crate::style::{self, metrics, scaled};
use crate::t;
use crate::ui::button::{ButtonSize, ButtonVariant, style_button};
use crate::ui::composer::{Composer, ComposerState};
use crate::ui::menu::{Menu, MenuEvent, MenuItem, MenuState};
use crate::ui::theme::UiTheme;

/// Builds a tool's button in the bar, or `None` while it does not apply.
type Build = Rc<dyn Fn(&mut Window, &mut App) -> Option<AnyElement>>;

/// Builds a tool's row in the menu, or `None` while it does not apply.
type Row = Rc<dyn Fn(&mut App) -> Option<MenuItem>>;

type Attach = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// The groups of "More formatting options", in their order.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Section {
    /// What the bar has no room for.
    Folded,
    /// What goes into the text.
    Insert,
    /// What concerns the whole message.
    Message,
    Help,
}

/// Where a tool is.
enum Place {
    /// In the bar while it fits, in `group` (dividers fall between groups).
    /// The highest `rank` folds into the menu first.
    Bar { group: u8, rank: u8, build: Build },
    /// In the menu, however wide the bar is.
    Menu(Section),
}

/// A control of the message box: a button in the formatting bar, a row in
/// "More formatting options", or the first until it no longer fits.
pub(crate) struct Tool {
    place: Place,
    row: Row,
}

impl Tool {
    /// A button in the bar, and its row in the menu once it folds.
    pub(crate) fn new(
        group: u8,
        rank: u8,
        build: impl Fn(&mut Window, &mut App) -> Option<AnyElement> + 'static,
        row: impl Fn(&mut App) -> Option<MenuItem> + 'static,
    ) -> Self {
        Self {
            place: Place::Bar {
                group,
                rank,
                build: Rc::new(build),
            },
            row: Rc::new(row),
        }
    }

    /// A row that is always in the menu.
    pub(crate) fn in_menu(
        section: Section,
        row: impl Fn(&mut App) -> Option<MenuItem> + 'static,
    ) -> Self {
        Self {
            place: Place::Menu(section),
            row: Rc::new(row),
        }
    }
}

/// The bar's group for what is not Mattermost's formatting.
pub(crate) const EXTRAS: u8 = 4;

/// Preview (Cmd/Ctrl+Alt+P), checked while it shows: the message as it will
/// post, above the box.
pub(crate) fn preview_tool(previewing: bool) -> Tool {
    Tool::in_menu(Section::Help, move |_| {
        Some(
            menu_commands::act_bound(
                "composer.preview",
                "Preview message", // i18n-ignore: a keymap row label
                |_, window, cx| window.dispatch_action(Box::new(crate::actions::TogglePreview), cx),
            )
            .icon(LucideIcon::Eye)
            .checked(previewing),
        )
    })
}

/// The messaging help, last in the menu; it had a row of its own under the
/// box (#2156).
pub(crate) fn help_tool() -> Tool {
    Tool::in_menu(Section::Help, |_| {
        Some(
            menu_commands::act("composer.help", t!("help-label"), |_, window, cx| {
                window.dispatch_action(Box::new(crate::messaging_help::ShowMessagingHelp), cx)
            })
            .icon(LucideIcon::CircleQuestionMark),
        )
    })
}

/// The bar's spacing: each tool's width, the gap between items, and a
/// divider's width with its margins.
#[derive(Clone, Copy)]
struct Spacing {
    tool: Pixels,
    gap: Pixels,
    divider: Pixels,
}

impl Spacing {
    fn of(theme: &UiTheme) -> Self {
        Self {
            tool: scaled(theme, 28.),
            gap: theme.space(0.5),
            divider: style::hairline() + theme.space(0.5) * 2.,
        }
    }

    /// The width of `shown` tools (by group, in order), with a divider
    /// between groups and, when `more`, one before "More formatting".
    fn width(&self, groups: &[u8], shown: &[bool], more: bool) -> Pixels {
        let visible: Vec<u8> = groups
            .iter()
            .zip(shown)
            .filter(|(_, shown)| **shown)
            .map(|(group, _)| *group)
            .collect();
        let tools = visible.len() + usize::from(more);
        let dividers = visible.windows(2).filter(|pair| pair[0] != pair[1]).count()
            + usize::from(more && !visible.is_empty());
        let items = tools + dividers;
        self.tool * tools as f32
            + self.divider * dividers as f32
            + self.gap * items.saturating_sub(1) as f32
    }
}

/// Which of the tools, given as (group, rank) in their order, show in
/// `width`, as a mask. A rank of `None` never does. When any is left out,
/// "More formatting" takes a slot, the highest ranks fold first, and the
/// dividers between the groups left count too.
fn fitting(tools: &[(u8, Option<u8>)], width: Pixels, spacing: Spacing) -> Vec<bool> {
    let groups: Vec<u8> = tools.iter().map(|(group, _)| *group).collect();
    let mut order: Vec<usize> = (0..tools.len())
        .filter(|&index| tools[index].1.is_some())
        .collect();
    order.sort_by_key(|&index| tools[index].1);
    for keep in (0..=order.len()).rev() {
        let mut shown = vec![false; tools.len()];
        for &index in order.iter().take(keep) {
            shown[index] = true;
        }
        if spacing.width(&groups, &shown, keep < tools.len()) <= width {
            return shown;
        }
    }
    vec![false; tools.len()]
}

/// When Aa last changed, and to which state, so every composer slides to
/// the new layout instead of jumping.
struct Toggled {
    at: Instant,
    shown: bool,
}

impl Global for Toggled {}

const SLIDE: Duration = Duration::from_millis(180);

/// Shows or hides the formatting bar of every composer, and slides them.
pub(crate) fn toggle_format_bar(cx: &mut App) {
    let hidden = SettingsStore::global(cx).read(cx).get().hide_formatting;
    cx.set_global(Toggled {
        at: cx.background_executor().now(),
        shown: hidden,
    });
    SettingsStore::global(cx).update(cx, |store, cx| {
        store.update(cx, |settings| settings.hide_formatting = !hidden)
    });
}

/// How far the slide to the current layout has come, from 0 to 1. It asks
/// for the next frame only while it runs, and it never runs with Reduce
/// motion on or when Settings changed the bar.
fn slide(shown: bool, window: &mut Window, cx: &App) -> f32 {
    let Some(toggled) = cx.try_global::<Toggled>() else {
        return 1.;
    };
    if toggled.shown != shown {
        return 1.;
    }
    progress(toggled.at, window, cx)
}

/// The eased progress of a slide that began `at`, asking for the next
/// frame while it runs.
fn progress(at: Instant, window: &mut Window, cx: &App) -> f32 {
    if UiTheme::read(cx).motion.reduced {
        return 1.;
    }
    let elapsed = cx.background_executor().now().saturating_duration_since(at);
    let delta = elapsed.as_secs_f32() / SLIDE.as_secs_f32();
    if delta >= 1. {
        return 1.;
    }
    window.request_animation_frame();
    1. - (1. - delta).powi(3)
}

/// Where the hidden bar's text and buttons were at the last paint, so a
/// switch between sharing one row and taking two slides as Aa does.
#[derive(Default)]
struct RowState {
    /// The room left of the buttons, while known for the current width.
    room: Option<Pixels>,
    /// Whether the text had a row of its own.
    wrapped: bool,
    /// The last switch: when it began and whether it wrapped.
    moved: Option<(Instant, bool)>,
}

/// The width the text takes on one line, in the composer's type.
fn line_width(text: &str, theme: &UiTheme, window: &Window) -> Pixels {
    if text.is_empty() {
        return px(0.);
    }
    let run = gpui_kit::TextRun {
        len: text.len(),
        font: gpui_kit::font(theme.fonts.body.clone()),
        color: theme.colors.foreground.into(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let size = theme.text_style(theme.typography.sm).size;
    window
        .text_system()
        .shape_line(SharedString::from(text.to_string()), size, &[run], None)
        .width
}

/// The longest line measured for the one-row layout; anything longer
/// takes the whole row anyway.
const MEASURED: usize = 240;

/// The longest draft whose lines are measured; anything longer takes the
/// whole row.
const LONGEST: usize = 4000;

/// The text box, the formatting bar and the buttons on its right, for the
/// channel's composer and the thread's reply box alike.
#[derive(IntoElement)]
pub(crate) struct ComposerBox {
    id: SharedString,
    composer: Entity<ComposerState>,
    cap: Pixels,
    tools: Vec<Tool>,
    attach: Option<Attach>,
    trailing: Vec<AnyElement>,
    header: Vec<AnyElement>,
}

impl ComposerBox {
    /// `id` scopes the box's own controls ("composer", "right-pane", a
    /// message's edit box); the text grows up to `cap` tall.
    pub(crate) fn new(
        id: impl Into<SharedString>,
        composer: &Entity<ComposerState>,
        cap: Pixels,
    ) -> Self {
        Self {
            id: id.into(),
            composer: composer.clone(),
            cap,
            tools: Vec::new(),
            attach: None,
            trailing: Vec::new(),
            header: Vec::new(),
        }
    }

    /// What the draft will go with, such as its priority, as chips at the
    /// top of the box: they belong to this message, not to the channel
    /// (#2157).
    pub(crate) fn header(mut self, element: Option<impl IntoElement>) -> Self {
        self.header
            .extend(element.map(IntoElement::into_any_element));
        self
    }

    /// The formatting bar's controls, in their order.
    pub(crate) fn tools(mut self, tools: impl IntoIterator<Item = Tool>) -> Self {
        self.tools.extend(tools);
        self
    }

    /// The paperclip, unless the server takes no files.
    pub(crate) fn attach(
        mut self,
        attach: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.attach = Some(Rc::new(attach));
        self
    }

    /// After the paperclip: emoji, scheduling and Send.
    pub(crate) fn trailing(mut self, element: Option<impl IntoElement>) -> Self {
        self.trailing
            .extend(element.map(IntoElement::into_any_element));
        self
    }
}

impl RenderOnce for ComposerBox {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = UiTheme::read(cx).clone();
        // A phone never shows the bar or its toggle: the keyboard needs the
        // room.
        let mobile = gpui_kit::is_mobile();
        let shown = !SettingsStore::global(cx).read(cx).get().hide_formatting && !mobile;
        let slide = slide(shown, window, cx);
        // The ring stays while focus is anywhere in the box, as the web
        // app's :focus-within does, so a press on Bold does not flash it
        // off before the text takes focus back.
        let focus = window
            .use_keyed_state(
                SharedString::from(format!("{}.box.focus", self.id)),
                cx,
                |_, cx| cx.focus_handle().tab_stop(false),
            )
            .read(cx)
            .clone();
        let ringed = focus.contains_focused(window, cx);
        // The placeholder recedes behind typed text, as Mattermost's does,
        // as far as it can while it still reads at 4.5:1.
        let hint = crate::contrast::composer_placeholder(&theme.colors);
        self.composer.update(cx, |composer, cx| {
            composer.set_placeholder_color(Some(hint), cx)
        });
        let tool = scaled(&theme, 28.);
        let inset = theme.space(2.);
        // Room above the text, on top of the editor's own inset, and above
        // the bar's buttons, in the web app's proportions.
        let breath = theme.space(1.5);
        let lead = theme.space(1.);
        let line = theme.text_style(theme.typography.sm).line_height;
        // The room under the buttons: in both layouts, so Aa only adds or
        // takes away the bar's row. Sharing the row with the text, that is
        // what centers its line on them, with as much room under the line
        // as over it.
        let lift = ((line + inset * 2. + breath * 2. - tool) / 2.).max(px(0.));
        // The bar's row, as Aa adds or takes it away: the box grows or
        // shrinks by this much.
        let bar = lead + tool + lift - breath;

        let editor = Composer::new(&self.composer)
            .max_height(self.cap)
            .border_0()
            .rounded(theme.radius.lg);
        let toggle_label = if shown {
            t!("chan-hide-formatting")
        } else {
            t!("chan-show-formatting")
        };
        let toggle = style::tipped(
            SharedString::from(format!("{}.formatting.tip", self.id)),
            crate::actions::tooltip_text(&toggle_label, "Formatting bar"), // i18n-ignore: keymap action name
            crate::ui::button::Button::new(SharedString::from(format!("{}.formatting", self.id)))
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Sm)
                .aria_label(toggle_label)
                // Mattermost's toggle reads "Aa": a capital and a two-storey
                // lowercase a, light, in the interface font. Lucide's case
                // icons draw a single-storey a in heavy strokes.
                .child(
                    div()
                        .font_family(theme.fonts.body.clone())
                        .font_weight(gpui_kit::FontWeight::NORMAL)
                        .text_size(theme.text(14.))
                        .text_color(theme.colors.muted_foreground)
                        .child("Aa"), // i18n-ignore: a glyph, like an icon
                )
                .child(
                    lucide(if shown {
                        LucideIcon::ChevronUp
                    } else {
                        LucideIcon::ChevronDown
                    })
                    .size(scaled(&theme, 12.))
                    .text_color(theme.colors.muted_foreground),
                )
                .on_click(|_, _, cx| toggle_format_bar(cx)),
        );
        let attach = self
            .attach
            .filter(|_| !crate::priority::Features::read(cx).no_attachments)
            .map(|attach| {
                style::tipped(
                    SharedString::from(format!("{}.attach.tip", self.id)),
                    crate::actions::tooltip_text(&t!("chan-attach"), "Upload files"), // i18n-ignore: keymap action name
                    super::format_bar::tool(
                        "composer.attach",
                        t!("chan-attach"),
                        LucideIcon::Paperclip,
                        &theme,
                    )
                    .on_click(move |event, window, cx| attach(event, window, cx)),
                )
            });
        let right = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(theme.space(0.5))
            .when(!mobile, |right| right.child(toggle).child(divider(&theme)))
            .children(attach)
            .children(self.trailing);

        let frame = div();
        let frame = super::format_bar::on_format_actions(frame, &self.composer)
            .id(SharedString::from(format!("{}.box", self.id)))
            .track_focus(&focus)
            .w_full()
            .flex()
            .rounded(theme.radius.lg)
            .border_1()
            // Focus brightens the grey border a step, as the web app's
            // does, instead of coloring it.
            .border_color(if ringed {
                theme.colors.foreground.opacity(0.45)
            } else {
                theme.colors.input
            })
            .bg(theme.colors.background)
            .debug_selector({
                let id = self.id.clone();
                move || format!("{id}.box")
            })
            .when(ringed, |frame| {
                let id = self.id.clone();
                frame.child(
                    div()
                        .absolute()
                        .debug_selector(move || format!("{id}.box.focused")),
                )
            })
            // A press on the box's own padding puts the caret in the text;
            // one on a control is the control's.
            .on_mouse_down(gpui_kit::MouseButton::Left, {
                let composer = self.composer.clone();
                move |_, window, cx| {
                    if !window.default_prevented() {
                        window.prevent_default();
                        composer.update(cx, |composer, cx| composer.focus(window, cx));
                    }
                }
            });

        // The draft's chips take a row of their own at the top of the box,
        // in both layouts.
        let frame = frame.when(!self.header.is_empty(), |frame| {
            frame.child(
                div()
                    .w_full()
                    .flex()
                    .flex_wrap()
                    .gap(theme.space(1.5))
                    .px(inset)
                    .pt(inset)
                    .children(self.header),
            )
        });
        let rows = window.use_keyed_state(
            SharedString::from(format!("{}.box.rows", self.id)),
            cx,
            |_, _| RowState::default(),
        );
        if shown {
            // Opening slides the buttons down from beside the text, unless
            // they already had a row of their own.
            let beside = !rows.read(cx).wrapped;
            // The width may change before the bar hides again.
            rows.update(cx, |rows, _| rows.room = None);
            let tools = self.tools;
            let id = self.id.clone();
            let composer = self.composer.clone();
            frame
                .flex_col()
                .child(div().pt(breath).child(editor))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(theme.space(1.))
                        .px(inset)
                        .pt(lead)
                        .pb(lift)
                        .when(slide < 1. && beside, |row| row.mt(-bar * (1. - slide)))
                        .child(div().flex_1().min_w_0().h(tool).opacity(slide).child(
                            gpui_kit::container_query(move |size, window, cx| {
                                format_row(&id, &composer, tools, size.width, window, cx)
                            }),
                        ))
                        .child(right),
                )
        } else {
            // The text shares its row with the buttons while every line of
            // it fits left of them, and takes a row of its own once one
            // would reach them. Unlike Mattermost, a new line alone keeps
            // the shared row: the box grows up with the buttons at its foot.
            let value = self.composer.read(cx).value(cx);
            let insets = theme.space(3.) * 2. + tool;
            // An empty box measures its placeholder, which must fit too.
            let measured = if value.is_empty() {
                self.composer
                    .read(cx)
                    .input()
                    .read(cx)
                    .presentation()
                    .placeholder()
                    .clone()
            } else {
                value.clone()
            };
            let widest = (measured.len() <= LONGEST).then(|| {
                measured
                    .split('\n')
                    .map(|line| (line.len() <= MEASURED).then(|| line_width(line, &theme, window)))
                    .try_fold(px(0.), |widest, width| width.map(|width| widest.max(width)))
            });
            let basis = widest.flatten().map(|width| width + insets);
            let buttons = tool + lift;

            // The layout flex-wrap will pick this frame, known exactly
            // while the width is the last paint's: a switch starts its
            // slide in the frame it happens.
            let state = rows.read(cx);
            let wrapped = match (basis, state.room) {
                (None, _) => true,
                (Some(basis), Some(room)) => basis > room,
                (Some(_), None) => state.wrapped,
            };
            if state.room.is_some()
                && wrapped != state.wrapped
                && state.moved.is_none_or(|(_, to)| to != wrapped)
            {
                let now = cx.background_executor().now();
                rows.update(cx, |rows, _| rows.moved = Some((now, wrapped)));
            }
            let moved = rows
                .read(cx)
                .moved
                .filter(|(_, to)| *to == wrapped)
                .map_or(1., |(at, _)| progress(at, window, cx));
            // How far the buttons still have to travel, from where the last
            // layout had them.
            let lines = value.split('\n').count() as f32;
            let text = (line * lines + inset * 2.).min(self.cap) + breath * 2.;
            // The buttons' row is the line's tallest item while they move,
            // so the box's height follows them from the last layout's to
            // this one's, and the text at its top travels with it.
            let rest = (text - buttons).max(px(0.));
            let offset = if slide < 1. && !wrapped {
                // Hiding: up from the bar's row to beside the text.
                rest + bar * (1. - slide)
            } else if moved < 1. {
                if wrapped {
                    // Down from beside the text to a row of their own.
                    -buttons * (1. - moved)
                } else {
                    // Up from their own row to beside the text.
                    rest + buttons * (1. - moved)
                }
            } else {
                px(0.)
            };

            let text_bounds = Rc::new(std::cell::Cell::new(None));
            frame
                .flex_row()
                .flex_wrap()
                .items_end()
                .child(
                    div()
                        .flex_1()
                        .flex_basis(match basis {
                            Some(basis) => gpui_kit::Length::from(basis),
                            None => relative(1.).into(),
                        })
                        .min_w_0()
                        .pt(breath)
                        .when(!wrapped, |text| text.pb(breath))
                        // At the top, so the text stays put while the box
                        // grows or shrinks under it.
                        .self_start()
                        .on_prepaint({
                            let text_bounds = text_bounds.clone();
                            move |bounds, _, _| text_bounds.set(Some(bounds))
                        })
                        .child(editor),
                )
                .child(
                    div()
                        .ml_auto()
                        .flex_none()
                        .pr(inset)
                        .pb(lift)
                        .mt(offset)
                        .on_prepaint(move |bounds, _, cx| {
                            let Some(text) = text_bounds.get() else {
                                return;
                            };
                            // Sharing the row, the text grows into all of
                            // it left of the buttons; on its own, it spans
                            // the box.
                            let wrapped = text.right() > bounds.left() + px(1.);
                            let width = if wrapped {
                                text.size.width
                            } else {
                                text.size.width + bounds.size.width
                            };
                            rows.update(cx, |rows, _| {
                                rows.room = Some(width - bounds.size.width);
                                rows.wrapped = wrapped;
                            });
                        })
                        .child(right),
                )
        }
    }
}

/// A hairline between groups of buttons.
fn divider(theme: &UiTheme) -> gpui_kit::Div {
    div()
        .flex_none()
        .w(style::hairline())
        .h(theme.space(5.))
        .mx(theme.space(0.5))
        // The input border, a step stronger than `border`, so a group
        // break reads in both themes.
        .bg(theme.colors.input)
}

/// The formatting bar in `width`: the everyday tools that fit, then "More
/// formatting options" with the rest.
fn format_row(
    id: &str,
    composer: &Entity<ComposerState>,
    tools: Vec<Tool>,
    width: Pixels,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = UiTheme::read(cx).clone();
    let spacing = Spacing::of(&theme);
    let mut ranked = Vec::new();
    let mut buttons = Vec::new();
    let mut rows = Vec::new();
    for tool in tools {
        match tool.place {
            Place::Bar { group, rank, build } => {
                if let Some(button) = build(window, cx) {
                    ranked.push((group, Some(rank)));
                    buttons.push((group, button, tool.row));
                }
            }
            Place::Menu(section) => rows.push((section, tool.row)),
        }
    }
    // What is only in the menu gives "More" its slot.
    ranked.extend(rows.first().map(|_| (EXTRAS, None)));
    let shown = fitting(&ranked, width, spacing);
    let mut bar = div()
        .size_full()
        .flex()
        .items_center()
        .gap(spacing.gap)
        .overflow_hidden();
    let mut last = None;
    for ((group, button, row), shown) in buttons.into_iter().zip(shown) {
        if !shown {
            rows.push((Section::Folded, row));
            continue;
        }
        if last.is_some_and(|last| last != group) {
            bar = bar.child(divider(&theme));
        }
        last = Some(group);
        bar = bar.child(button);
    }
    if !rows.is_empty() {
        if last.is_some() {
            bar = bar.child(divider(&theme));
        }
        // Stable: each group keeps the tools' order.
        rows.sort_by_key(|(section, _)| *section);
        bar = bar.child(more_formatting(id, composer, rows, &theme, window, cx));
    }
    bar.into_any_element()
}

/// The menu behind "…", kept while the bar shows. Its items are built when
/// it opens, however it is opened, and not again until the next time.
struct MoreMenu {
    menu: Entity<MenuState>,
    composer: Entity<ComposerState>,
    /// What the menu would hold if it opened now.
    rows: Vec<(Section, Row)>,
    open: bool,
    _subscriptions: [Subscription; 3],
}

impl MoreMenu {
    fn new(composer: &Entity<ComposerState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let menu = cx.new(|cx| {
            // An empty menu would not open; this item is replaced before
            // it is ever drawn.
            MenuState::new([MenuItem::separator()], cx)
                .compact()
                .consume_dismissing_press()
        });
        let subscriptions = [
            cx.observe_in(&menu, window, |this, menu, _, cx| {
                let opened = menu.read(cx).is_open();
                if opened && !std::mem::replace(&mut this.open, opened) {
                    let items = this.items(cx);
                    menu.update(cx, |menu, cx| menu.set_items(items, cx));
                }
                this.open = opened;
            }),
            // A choice leaves the caret in the text. This comes before the
            // choice runs, so a dialog it opens gives focus back there too.
            cx.subscribe_in(&menu, window, |this, _, _: &MenuEvent, window, cx| {
                this.focus_text(window, cx)
            }),
            // The box's shortcuts still work under the menu; one that ran
            // is a choice as well.
            cx.observe_keystrokes(|this, event, window, cx| {
                let menu = this.menu.read(cx);
                if event.action.is_some()
                    && menu.is_open()
                    && menu.focus_handle(cx).contains_focused(window, cx)
                {
                    this.menu
                        .update(cx, |menu, cx| menu.close(false, window, cx));
                    this.focus_text(window, cx);
                }
            }),
        ];
        Self {
            menu,
            composer: composer.clone(),
            rows: Vec::new(),
            open: false,
            _subscriptions: subscriptions,
        }
    }

    fn focus_text(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.composer
            .update(cx, |composer, cx| composer.focus(window, cx));
    }

    /// The rows that apply now, with a separator between their groups.
    fn items(&self, cx: &mut App) -> Vec<MenuItem> {
        let mut items = Vec::new();
        let mut last = None;
        for (section, row) in &self.rows {
            let Some(item) = row(cx) else {
                continue;
            };
            if last.is_some_and(|last| last != *section) {
                items.push(MenuItem::separator());
            }
            last = Some(*section);
            items.push(item);
        }
        items
    }
}

/// "More formatting options": the tools the bar does not show, by name, in
/// a menu over the button.
fn more_formatting(
    id: &str,
    composer: &Entity<ComposerState>,
    rows: Vec<(Section, Row)>,
    theme: &UiTheme,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let more = window.use_keyed_state(
        SharedString::from(format!("{id}.format.more")),
        cx,
        |window, cx| MoreMenu::new(composer, window, cx),
    );
    let menu = more.update(cx, |more, _| {
        more.rows = rows;
        more.composer = composer.clone();
        more.menu.clone()
    });
    let label = t!("format-more");
    let button_theme = theme.clone();
    // The tooltip steps aside while the menu shows.
    style::tipped_when(
        !menu.read(cx).is_open(),
        SharedString::from(format!("{id}.format.more.tip")),
        label.clone(),
        Menu::new(&menu, label)
            .trigger(
                lucide(LucideIcon::Ellipsis)
                    .size(scaled(theme, metrics::ICON_SMALL))
                    .text_color(theme.colors.muted_foreground),
            )
            .trigger_style_with(move |button| {
                style_button(
                    button,
                    false,
                    ButtonVariant::Ghost,
                    ButtonSize::IconSm,
                    &button_theme,
                )
            }),
    )
}

#[cfg(test)]
mod tests {
    use super::{Spacing, fitting};
    use gpui_kit::px;

    #[test]
    fn the_bar_folds_its_highest_ranks_first_and_keeps_their_order() {
        let spacing = Spacing {
            tool: px(28.),
            gap: px(2.),
            divider: px(5.),
        };
        // Two groups: (0, 1) and (4, 2, 3) by rank.
        let tools = [
            (0, Some(0)),
            (0, Some(1)),
            (1, Some(4)),
            (1, Some(2)),
            (1, Some(3)),
        ];
        // 5 tools, 4 gaps, a divider and its gap: 140 + 8 + 5 + 2.
        assert_eq!(fitting(&tools, px(155.), spacing), vec![true; 5]);
        // Short of that, "More" and its divider take room too: rank 4
        // alone would leave 162 px, so ranks 3 and 4 fold.
        assert_eq!(
            fitting(&tools, px(150.), spacing),
            vec![true, true, false, true, false]
        );
        // Bold and italic, a divider, then "More": 84 + 5 + 6.
        assert_eq!(
            fitting(&tools, px(95.), spacing),
            vec![true, true, false, false, false]
        );
        assert_eq!(fitting(&tools, px(20.), spacing), vec![false; 5]);
    }

    #[test]
    fn a_tool_kept_in_more_never_takes_room_in_the_bar() {
        let spacing = Spacing {
            tool: px(28.),
            gap: px(2.),
            divider: px(5.),
        };
        let tools = [(0, Some(0)), (0, None), (1, Some(1))];
        assert_eq!(
            fitting(&tools, px(1000.), spacing),
            vec![true, false, true],
            "however wide the bar is"
        );
        // Two tools and "More", two dividers, four gaps: 84 + 10 + 8. One
        // pixel less and the higher rank joins the hidden one.
        assert_eq!(fitting(&tools, px(102.), spacing), vec![true, false, true]);
        assert_eq!(fitting(&tools, px(101.), spacing), vec![true, false, false]);
    }
}
