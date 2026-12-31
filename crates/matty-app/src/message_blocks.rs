//! Mattermost Blocks (Mattermost 11.10): what an integration lays a message
//! out in, below its text. `matty_model::blocks` reads them; this draws them.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use gpui_icons::LucideIcon;
use gpui_kit::{
    AnyElement, App, Div, ElementId, InteractiveElement as _, IntoElement, ObjectFit,
    ParentElement as _, Pixels, RenderOnce, Rgba, SharedString, StatefulInteractiveElement as _,
    Styled as _, StyledImage as _, Window, div, img, prelude::FluentBuilder as _, px, relative,
};
use matty_api::models::{Post, PostImage};
use matty_model::blocks::{Action, Block, Column, Fact, Group, Side, blocks};

use crate::embeds::{EmbedImage, ImageHandler};
use crate::interactive::{ActionCard, ActionHandler, ActionMenu, MenuSource, Menus};
use crate::links::{ChannelMentions, OwnMentions};
use crate::style::{TypeStyleExt as _, col, id, muted_icon, row};
use crate::t;
use crate::text_buttons::TextButtons;
use crate::ui::attachment::Attachment;
use crate::ui::collapsible::{ShowMore, collapsible, collapsible_trigger};
use crate::ui::embed::MessageEmbed;
use crate::ui::separator::Separator;
use crate::ui::theme::locale::{Direction, DirectionalStyled as _};
use crate::ui::theme::{UiTheme, primitives::text};

/// A message's blocks, with what comes later: the pictures sync fetches, and
/// how its buttons and menus stand.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlocksCard {
    pub parts: Arc<[Block]>,
    /// Each picture the server measured.
    pub images: Vec<EmbedImage>,
    /// The buttons and menus, each with its place as its `slot`.
    pub actions: Vec<ActionCard>,
}

/// The place of the part `index` of those at `at`.
fn place(at: &str, index: usize) -> String {
    format!("{at}/{index}")
}

/// Where the heading of the fold at `at` is.
fn heading(at: &str) -> String {
    format!("{at}/heading")
}

/// Calls `visit` with every part and its place.
fn walk(parts: &[Block], at: &str, visit: &mut dyn FnMut(&Block, &str)) {
    for (index, part) in parts.iter().enumerate() {
        let at = place(at, index);
        visit(part, &at);
        match part {
            Block::Group(group) => walk(&group.parts, &at, visit),
            Block::Fold {
                heading: above,
                parts,
                ..
            } => {
                walk(above, &heading(&at), visit);
                walk(parts, &at, visit);
            }
            Block::Columns { columns, .. } => {
                for (index, column) in columns.iter().enumerate() {
                    walk(&column.parts, &place(&at, index), visit);
                }
            }
            _ => {}
        }
    }
}

/// What `parts` say. Of one that starts folded only the heading, since the
/// rest does not show.
fn read(parts: &[Block], texts: &mut Vec<SharedString>) {
    for part in parts {
        match part {
            Block::Text { text, .. } => texts.push(text.clone().into()),
            Block::Facts(facts) => texts.extend(facts.iter().map(|fact| {
                let both = [fact.label.as_str(), &fact.value].into_iter();
                let both = both.filter(|text| !text.is_empty());
                both.collect::<Vec<_>>().join(": ").into()
            })),
            Block::Picture { about, .. } => texts.push(about.clone().into()),
            Block::Group(group) => read(&group.parts, texts),
            Block::Fold {
                heading: above,
                parts,
                closed,
            } => {
                read(above, texts);
                if !closed {
                    read(parts, texts);
                }
            }
            Block::Columns { columns, .. } => {
                for column in columns {
                    read(&column.parts, texts);
                }
            }
            Block::Line | Block::Action(_) => {}
        }
    }
}

impl BlocksCard {
    /// What it says, in Markdown, for a screen reader.
    pub(crate) fn texts(&self) -> Vec<SharedString> {
        let mut texts = Vec::new();
        read(&self.parts, &mut texts);
        texts
    }

    /// Those of `post`, if it has any.
    pub fn of(post: &Post) -> Option<Self> {
        let parts = blocks(post);
        if parts.is_empty() {
            return None;
        }
        let measured: &HashMap<String, PostImage> = &post.metadata.images;
        let cookie = crate::text_buttons::State::of(post).cookie;
        let (mut images, mut actions) = (Vec::<EmbedImage>::new(), Vec::new());
        walk(&parts, "", &mut |part, at| match part {
            Block::Picture { url, .. } if !images.iter().any(|image| image.url == *url) => {
                images.extend(EmbedImage::new(url, measured, (0, 0)));
            }
            Block::Action(action) => actions.push(card(action, at, &cookie)),
            _ => {}
        });
        Some(Self {
            parts: parts.into(),
            images,
            actions,
        })
    }
}

fn card(action: &Action, at: &str, cookie: &SharedString) -> ActionCard {
    let menu = action.options.as_ref().map(|options| ActionMenu {
        source: MenuSource::of(&action.source),
        options: (options.iter())
            .map(|option| (option.value.clone().into(), option.text.clone().into()))
            .collect(),
        default: action.chosen.clone().into(),
    });
    ActionCard {
        id: action.id.clone().into(),
        slot: at.to_owned().into(),
        name: plain(&action.name),
        style: action.style.clone().into(),
        disabled: action.off,
        cookie: cookie.clone(),
        query: Some(action.query.clone()),
        menu,
        pending: false,
    }
}

/// `text` without its Markdown.
fn plain(text: &str) -> SharedString {
    matty_markdown::to_plain(&matty_markdown::parse(text)).into()
}

/// A link in `text`: the text, for a link that says it goes elsewhere, and
/// its address.
type FollowLink = Arc<dyn Fn(&SharedString, &SharedString, &mut Window, &mut App) + Send + Sync>;

/// How the words of a message read: its mentions, its buttons and its links.
#[derive(Clone, Default)]
pub struct Words {
    pub own: OwnMentions,
    pub channels: ChannelMentions,
    pub image_sizes: Vec<(SharedString, u32, u32)>,
    pub buttons: TextButtons,
    pub on_link: Option<FollowLink>,
}

/// What the parts of one message are drawn with.
pub(crate) struct Drawing<'a> {
    /// The message, for its buttons.
    pub post_id: &'a str,
    /// What the ids of its elements start with.
    pub element_id: ElementId,
    pub card: &'a BlocksCard,
    pub words: &'a Words,
    pub menus: &'a Menus,
    pub on_action: &'a ActionHandler,
    pub on_image: &'a ImageHandler,
}

/// What is around a part.
#[derive(Clone, Copy)]
struct Around {
    /// The color behind it.
    surface: Rgba,
    /// It takes the width it needs, and not all there is.
    snug: bool,
}

impl Drawing<'_> {
    pub fn draw(&self, cx: &App) -> AnyElement {
        let theme = UiTheme::read(cx);
        let around = Around {
            surface: theme.colors.background,
            snug: false,
        };
        text::sm(col(theme, 2.), theme)
            .debug_selector(|| "message-blocks".into())
            .id(self.element_id.clone())
            .pt(theme.space(1.))
            .w_full()
            .max_w(theme.scaled(WIDEST))
            .min_w_0()
            .when(theme.direction.is_rtl(), |card| card.ml_auto())
            .children(self.all(&self.card.parts, "", around, cx))
            .into_any_element()
    }

    fn all(&self, parts: &[Block], at: &str, around: Around, cx: &App) -> Vec<AnyElement> {
        (parts.iter().enumerate())
            .filter_map(|(index, part)| self.one(part, &place(at, index), around, cx))
            .collect()
    }

    fn id(&self, at: &str, what: &str) -> ElementId {
        id!("{}{at}.{what}", self.element_id)
    }

    fn one(&self, part: &Block, at: &str, around: Around, cx: &App) -> Option<AnyElement> {
        let theme = UiTheme::read(cx);
        Some(match part {
            Block::Text { text, quiet, small } => {
                let color = quiet.then_some(theme.colors.muted_foreground);
                self.markdown(self.id(at, "text"), text, color, *small, cx)
            }
            Block::Facts(facts) => self.facts(facts, at, cx),
            Block::Picture {
                url,
                about,
                most,
                person,
                side,
            } => {
                let picture = self.picture(url, about, *most, *person, at, cx)?;
                div()
                    .flex()
                    .mirror_row(theme.direction)
                    .min_w_0()
                    .when(!around.snug, |row| row.w_full())
                    .map(|row| match side {
                        Side::Start => row.justify_start(),
                        Side::Center => row.justify_center(),
                        Side::End => row.justify_end(),
                    })
                    .child(picture)
                    .into_any_element()
            }
            Block::Line => div()
                .py(theme.space(1.))
                .child(Separator::new(self.id(at, "line")).horizontal())
                .into_any_element(),
            Block::Action(_) => {
                let card = self.card.actions.iter().find(|card| card.slot == *at)?;
                let card = std::slice::from_ref(card);
                crate::interactive::actions(
                    &self.element_id,
                    self.post_id,
                    card,
                    self.menus,
                    self.on_action,
                    cx,
                )
                .pop()?
            }
            Block::Group(group) => self.group(group, at, around, cx),
            Block::Fold {
                heading: above,
                parts,
                closed,
            } => {
                let snug = Around {
                    snug: true,
                    ..around
                };
                let mut name = String::new();
                walk(above, "", &mut |part, _| {
                    if let Block::Text { text, .. } = part {
                        name.push_str(&plain(text));
                        name.push(' ');
                    }
                });
                Fold {
                    id: self.id(at, "fold"),
                    key: format!("{}{at}", self.post_id).into(),
                    name: name.trim().to_owned().into(),
                    closed: *closed,
                    heading: self.all(above, &heading(at), snug, cx),
                    parts: self.all(parts, at, around, cx),
                }
                .into_any_element()
            }
            Block::Columns { columns, gap } => self.columns(columns, *gap, at, around, cx),
        })
    }

    /// Columns next to each other, and below where there is no room.
    fn columns(
        &self,
        columns: &[Column],
        gap: u32,
        at: &str,
        around: Around,
        cx: &App,
    ) -> AnyElement {
        let theme = UiTheme::read(cx);
        // They all fit next to each other where the message is at its widest.
        let count = columns.len().max(1) as u32;
        let least = (WIDEST.saturating_sub(gap * (count - 1)) / count).min(NARROWEST);
        div()
            .flex()
            .mirror_row(theme.direction)
            .flex_wrap()
            .items_center()
            .gap(self::gap(gap, cx))
            .min_w_0()
            .when(!around.snug, |row| row.w_full())
            .children(columns.iter().enumerate().map(|(index, column)| {
                let drawn = self.column(column, &place(at, index), around, cx);
                if column.wide {
                    drawn.flex_1().min_w(theme.scaled(least))
                } else {
                    drawn.flex_initial().min_w_0().max_w_full()
                }
            }))
            .into_any_element()
    }

    fn column(&self, column: &Column, at: &str, around: Around, cx: &App) -> Div {
        let around = Around {
            snug: around.snug || !column.wide,
            ..around
        };
        div()
            .flex()
            .flex_col()
            .items_reading_start(UiTheme::read(cx))
            .gap(self::gap(column.gap, cx))
            .children(self.all(&column.parts, at, around, cx))
    }

    fn markdown(
        &self,
        id: ElementId,
        said: &str,
        color: Option<Rgba>,
        small: bool,
        cx: &App,
    ) -> AnyElement {
        let theme = UiTheme::read(cx);
        let body = SharedString::from(said.to_owned());
        let on_link = {
            let (body, on_link) = (body.clone(), self.words.on_link.clone());
            move |url: &SharedString, window: &mut Window, cx: &mut App| {
                if let Some(on_link) = &on_link {
                    on_link(&body, url, window, cx);
                }
            }
        };
        let mut view = crate::links::markdown_words(id, &body, self.words, on_link, cx);
        if let Some(color) = color {
            view = view.text_color(color);
        }
        if small {
            view = view.text_size(theme.text(12.));
        }
        div().min_w_0().max_w_full().child(view).into_any_element()
    }

    /// Labels over their values, the short ones two in a row.
    fn facts(&self, facts: &[Fact], at: &str, cx: &App) -> AnyElement {
        let theme = UiTheme::read(cx);
        let cell = |fact: &Fact, index: usize, half: bool| {
            let id = self.id(&place(at, index), "fact");
            let tone = crate::interactive::named_color(&fact.tone, theme);
            let value = match fact.url.as_deref() {
                Some(url) if matty_model::links::sent_to(url, "").is_some() => {
                    let name = matty_markdown::escape_inline(&plain(&fact.value));
                    let url = url.replace('<', "%3C").replace('>', "%3E");
                    self.markdown(id, &format!("[{name}](<{url}>)"), None, false, cx)
                }
                _ => self.markdown(id, &fact.value, tone, false, cx),
            };
            div()
                .map(|cell| {
                    if half {
                        cell.w(relative(0.5))
                    } else {
                        cell.w_full()
                    }
                })
                .min_w_0()
                .padding_end(theme.direction, theme.space(3.))
                .flex()
                .flex_col()
                .items_reading_start(theme)
                .gap(theme.space(0.5))
                .when(!fact.label.is_empty(), |cell| {
                    cell.child(
                        text::xs(div(), theme)
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                            .child(fact.label.clone()),
                    )
                })
                .child(value)
        };
        let mut rows = col(theme, 2.).w_full().min_w_0();
        let mut index = 0;
        while let Some(fact) = facts.get(index) {
            let next = facts.get(index + 1).filter(|next| fact.short && next.short);
            let mut line = div()
                .flex()
                .mirror_row(theme.direction)
                .items_start()
                .w_full();
            line = line.child(cell(fact, index, next.is_some()));
            if let Some(next) = next {
                line = line.child(cell(next, index + 1, true));
                index += 1;
            }
            rows = rows.child(line);
            index += 1;
        }
        rows.into_any_element()
    }

    fn picture(
        &self,
        url: &str,
        about: &str,
        most: (u32, u32),
        person: bool,
        at: &str,
        cx: &App,
    ) -> Option<AnyElement> {
        let theme = UiTheme::read(cx);
        let Some(image) = self.card.images.iter().find(|image| image.url == *url) else {
            // One that the server could not see: what it shows, in words.
            let words = text::xs(div(), theme).text_color(theme.colors.muted_foreground);
            return (!about.is_empty()).then(|| words.child(about.to_owned()).into_any_element());
        };
        let name = if about.is_empty() {
            crate::embeds::image_name(url)
        } else {
            about.to_owned().into()
        };
        let element_id = self.id(at, "picture");
        let (most_width, most_height) = (theme.scaled(most.0), theme.scaled(most.1));
        if let Some(waiting) = crate::embeds::placeholder(image, cx) {
            let card = MessageEmbed::new(element_id).image_placeholder(waiting);
            return Some(
                div()
                    .w(most_width)
                    .max_w_full()
                    .child(card)
                    .into_any_element(),
            );
        }
        let (source, width, height) = crate::embeds::shown(Some(image))?;
        if person {
            let fits = (most_width / px(width as f32))
                .min(most_height / px(height as f32))
                .min(1.);
            let (width, height) = (px(width as f32 * fits), px(height as f32 * fits));
            return Some(
                div()
                    .id(element_id)
                    .role(gpui_kit::Role::Image)
                    .aria_label(name)
                    .flex_none()
                    .child(
                        img(source)
                            .w(width)
                            .h(height)
                            .rounded_full()
                            .object_fit(ObjectFit::Cover),
                    )
                    .into_any_element(),
            );
        }
        let (address, on_image) = (image.url.clone(), self.on_image.clone());
        Some(
            div()
                .debug_selector(|| "blocks-picture".into())
                .max_w_full()
                .child(
                    Attachment::new(element_id, name)
                        .image(source)
                        .dimensions(width, height)
                        .max_size(most_width, most_height)
                        .on_click(move |_, window, cx| {
                            cx.stop_propagation();
                            on_image(address.clone(), window, cx)
                        }),
                )
                .into_any_element(),
        )
    }

    fn group(&self, group: &Group, at: &str, around: Around, cx: &App) -> AnyElement {
        let theme = UiTheme::read(cx);
        let inside = Around {
            surface: if group.gray {
                theme.colors.muted
            } else {
                around.surface
            },
            snug: around.snug || group.across,
        };
        let gap = gap(group.gap, cx);
        let mut parts = div().flex().gap(gap).min_w_0();
        if group.across {
            // Lines are for parts below each other.
            let shown = group.parts.iter().enumerate();
            let shown = shown.filter(|(_, part)| **part != Block::Line);
            let row = parts.mirror_row(theme.direction).flex_wrap();
            parts = row.items_center().children(
                shown.filter_map(|(index, part)| self.one(part, &place(at, index), inside, cx)),
            );
        } else {
            let all = self.all(&group.parts, at, inside, cx);
            parts = parts.flex_col().children(all);
        }
        let mut drawn = parts.into_any_element();
        if let Some(most) = group.most {
            drawn = ShowMore::new(self.id(at, "more"), drawn)
                .max_height(theme.scaled(most))
                .fade_color(inside.surface)
                .into_any_element();
        }
        if let Some(accent) = &group.accent {
            let color = crate::interactive::named_color(accent, theme);
            drawn = row(theme, 3.)
                .items_stretch()
                .min_w_0()
                .child(
                    div()
                        .debug_selector(|| "blocks-accent".into())
                        .w(px(3.))
                        .flex_none()
                        .rounded_full()
                        .bg(color.unwrap_or(theme.colors.border)),
                )
                .child(div().flex_1().min_w_0().child(drawn))
                .into_any_element();
        }
        div()
            .min_w_0()
            .max_w_full()
            .when(!around.snug, |frame| frame.w_full())
            .when(group.border || group.gray, |frame| {
                frame.p(theme.space(3.)).rounded(theme.radius.lg)
            })
            .when(group.gray, |frame| frame.bg(inside.surface))
            .when(group.border, |frame| {
                frame.border_1().border_color(theme.colors.border)
            })
            .child(drawn)
            .into_any_element()
    }
}

fn gap(gap: u32, cx: &App) -> Pixels {
    UiTheme::read(cx).scaled(gap)
}

trait Scaled {
    /// `pixels` at the size the user reads at.
    fn scaled(&self, pixels: u32) -> Pixels;
}

impl Scaled for UiTheme {
    fn scaled(&self, pixels: u32) -> Pixels {
        crate::style::scaled(self, pixels as f32)
    }
}

/// How wide a message's blocks are at the most.
const WIDEST: u32 = 480;

/// Narrower than that hardly a word fits next to another.
const NARROWEST: u32 = 96;

/// How many folds [`Kept`] remembers before it starts over.
const MOST_KEPT: usize = 4096;

/// What the user opened and closed, by post and place, for a message that
/// leaves the screen and comes back.
#[derive(Clone, Default)]
struct Kept(Rc<RefCell<HashMap<SharedString, bool>>>);

impl gpui_kit::Global for Kept {}

impl Kept {
    fn get(key: &SharedString, cx: &App) -> Option<bool> {
        cx.try_global::<Self>()?.0.borrow().get(key).copied()
    }

    fn set(key: SharedString, value: bool, cx: &mut App) {
        let mut kept = cx.default_global::<Self>().0.borrow_mut();
        if kept.len() >= MOST_KEPT {
            kept.clear();
        }
        kept.insert(key, value);
    }
}

/// Parts under a heading that opens and closes them.
#[derive(IntoElement)]
struct Fold {
    id: ElementId,
    key: SharedString,
    name: SharedString,
    closed: bool,
    heading: Vec<AnyElement>,
    parts: Vec<AnyElement>,
}

impl RenderOnce for Fold {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = UiTheme::read(cx).clone();
        let open = Kept::get(&self.key, cx).unwrap_or(!self.closed);
        let view = window.current_view();
        let key = self.key;
        let name = if self.name.is_empty() {
            t!("blocks-fold")
        } else {
            self.name
        };
        let chevron = match theme.direction {
            _ if open => LucideIcon::ChevronDown,
            Direction::Ltr => LucideIcon::ChevronRight,
            Direction::Rtl => LucideIcon::ChevronLeft,
        };
        let trigger = collapsible_trigger((self.id.clone(), "trigger"), open, cx)
            .aria_label(name)
            .w_full()
            .px(theme.space(3.))
            .py(theme.space(1.5))
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                Kept::set(key.clone(), !open, cx);
                cx.notify(view);
            })
            .child(
                row(&theme, 2.)
                    .w_full()
                    .min_w_0()
                    .child(col(&theme, 0.).flex_1().min_w_0().children(self.heading))
                    .child(muted_icon(chevron, crate::style::metrics::ICON, &theme)),
            );
        let region = collapsible((self.id.clone(), "region"), open, window, cx).content(
            col(&theme, 0.)
                .w_full()
                .px(theme.space(3.))
                .pt(theme.space(1.))
                .pb(theme.space(3.))
                .children(self.parts),
        );
        div()
            .debug_selector(|| "blocks-fold".into())
            .w_full()
            .min_w_0()
            .rounded(theme.radius.lg)
            .border_1()
            .border_color(theme.colors.border)
            .child(trigger)
            .child(region)
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{Render, TestAppContext, VisualTestContext, test::TestQueryExt as _};
    use serde_json::{Value, json};

    use super::*;
    use crate::interactive::ActionChoice;

    fn card_of(parts: Value) -> BlocksCard {
        let post: Post = serde_json::from_value(json!({
            "id": "p1",
            "props": {"mm_blocks": parts, "mm_blocks_actions": "k1"},
            "metadata": {"images": {"https://example.com/a.png": {"width": 400, "height": 200}}}
        }))
        .unwrap();
        BlocksCard::of(&post).expect("blocks")
    }

    struct Probe {
        card: BlocksCard,
        width: f32,
        menus: Menus,
        chosen: Rc<RefCell<Vec<ActionChoice>>>,
        opened: Rc<RefCell<Vec<SharedString>>>,
    }

    impl Render for Probe {
        fn render(
            &mut self,
            window: &mut Window,
            cx: &mut gpui_kit::Context<Self>,
        ) -> impl IntoElement {
            let posts = [crate::channel::Post {
                id: "p1".into(),
                embeds: vec![crate::embeds::Embed::Blocks(self.card.clone())],
                ..Default::default()
            }];
            (self.menus).sync(&posts, window, cx, |probe, choice, _| {
                probe.chosen.borrow_mut().push(choice);
            });
            let (chosen, opened) = (self.chosen.clone(), self.opened.clone());
            div().w(px(self.width)).child(
                Drawing {
                    post_id: "p1",
                    element_id: "p1".into(),
                    card: &self.card,
                    words: &Words::default(),
                    menus: &self.menus,
                    on_action: &(Rc::new(move |choice, _: &mut Window, _: &mut App| {
                        chosen.borrow_mut().push(choice);
                    }) as ActionHandler),
                    on_image: &(Rc::new(move |url, _: &mut Window, _: &mut App| {
                        opened.borrow_mut().push(url);
                    }) as ImageHandler),
                }
                .draw(cx),
            )
        }
    }

    fn draw(cx: &mut VisualTestContext) {
        for _ in 0..3 {
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
    }

    fn probe(
        parts: Value,
        width: f32,
        cx: &mut TestAppContext,
    ) -> (gpui_kit::Entity<Probe>, &mut VisualTestContext) {
        cx.update(|cx| {
            crate::init_for_tests(cx);
            crate::style::set_reduced_motion(true, cx);
        });
        let (view, cx) = cx.add_window_view(move |_, _| Probe {
            card: card_of(parts),
            width,
            menus: Menus::default(),
            chosen: Rc::default(),
            opened: Rc::default(),
        });
        draw(cx);
        (view, cx)
    }

    fn click(label: &str, cx: &mut VisualTestContext) {
        let bounds = cx.update(|window, _| window.find_by_label(label).bounds());
        cx.simulate_click(bounds.center(), Default::default());
        draw(cx);
    }

    /// From right to left, what is next to each other starts at the right.
    #[gpui_kit::test]
    fn right_to_left_starts_at_the_right(cx: &mut TestAppContext) {
        let button = |name: &str| json!({"type": "button", "text": name, "action_id": "a"});
        let column = |name: &str| json!({"type": "column", "items": [button(name)]});
        let parts = json!([
            {"type": "container", "flow": "horizontal", "content": [button("One"), button("Two")]},
            {"type": "column_set", "columns": [column("Three"), column("Four")]}
        ]);
        let (_, cx) = probe(parts, 480., cx);
        cx.update(|window, cx| {
            crate::test_support::set_locale("ar-XB", cx);
            window.refresh();
        });
        draw(cx);
        let mut at = |label: &str| cx.update(|window, _| window.find_by_label(label).bounds());
        assert!(at("Two").right() <= at("One").left());
        assert!(at("Four").right() <= at("Three").left());
        assert_eq!(at("Three").right(), at("One").right());
    }

    /// Two buttons with one id differ by what they send, wherever they are.
    #[gpui_kit::test]
    fn a_press_sends_what_its_button_adds(cx: &mut TestAppContext) {
        let button = |name: &str, ticket: &str| {
            json!({"type": "button", "text": name, "action_id": "take",
                   "query": {"ticket": ticket}})
        };
        let parts = json!([
            {"type": "container", "flow": "horizontal", "content": [button("**One**", "1")]},
            {"type": "collapsible",
             "header": [{"type": "text", "text": "More"}, button("Two", "2")],
             "content": [
                {"type": "column_set", "columns": [
                    {"type": "column", "items": [{"type": "divider"}, button("Three", "3")]}
                ]}
            ]}
        ]);
        let (view, cx) = probe(parts, 600., cx);
        for name in ["One", "Two", "Three"] {
            click(name, cx);
        }
        let sent: Vec<_> = view.read_with(cx, |probe, _| {
            (probe.chosen.borrow().iter())
                .map(|choice| {
                    assert_eq!(choice.action_id, "take");
                    assert_eq!(choice.cookie, "k1");
                    choice.query.as_ref().expect("a query")["ticket"].clone()
                })
                .collect()
        });
        // Pressing Two did not close the fold it is the heading of.
        assert_eq!(sent, ["1", "2", "3"]);
    }

    #[test]
    fn menus_keep_apart_and_send_their_own() {
        let menu = |day: &str| {
            json!({"type": "static_select", "placeholder": "When", "action_id": "when",
                   "query": {"day": day}, "initial_option": "am",
                   "options": [{"text": "Morning", "value": "am"}]})
        };
        let card = card_of(json!([menu("mon"), menu("tue")]));
        let [monday, tuesday] = card.actions.as_slice() else {
            panic!("{:?}", card.actions);
        };
        assert_ne!(monday.slot, tuesday.slot);
        assert_eq!(monday.query.as_ref().unwrap()["day"], "mon");
        let menu = monday.menu.as_ref().unwrap();
        assert_eq!(menu.options, [("am".into(), "Morning".into())]);
        assert_eq!(menu.default, "am");
    }

    /// A click on the heading's words opens and closes what is under it.
    #[gpui_kit::test]
    fn a_heading_opens_and_closes_its_parts(cx: &mut TestAppContext) {
        let parts = json!([{
            "type": "collapsible", "collapsed": true,
            "header": [{"type": "text", "text": "**Details**"}],
            "content": [{"type": "button", "text": "Inside", "action_id": "in"}]
        }]);
        let (view, cx) = probe(parts, 600., cx);
        let inside = |cx: &mut VisualTestContext| cx.debug_bounds("post-action-in").is_some();
        assert!(!inside(cx), "it starts closed");
        let fold = cx.debug_bounds("blocks-fold").expect("drawn");
        // On its first letters, not on the empty space after them.
        let words = fold.origin + gpui_kit::point(px(24.), px(18.));
        cx.simulate_click(words, Default::default());
        draw(cx);
        assert!(inside(cx));
        // The message leaves the screen and comes back as it was.
        view.update(cx, |_, cx| cx.notify());
        draw(cx);
        assert!(inside(cx));
        click("Details", cx);
        assert!(!inside(cx));
    }

    #[gpui_kit::test]
    fn columns_go_below_each_other_without_room(cx: &mut TestAppContext) {
        let parts = json!([{"type": "column_set", "columns": [
            {"type": "column", "width": "stretch", "items": [
                {"type": "button", "text": "Left", "action_id": "left"}]},
            {"type": "column", "width": "stretch", "items": [
                {"type": "button", "text": "Right", "action_id": "right"}]}
        ]}]);
        let (view, cx) = probe(parts, 400., cx);
        let places = |cx: &mut VisualTestContext| {
            let left = cx.debug_bounds("post-action-left").expect("drawn");
            let right = cx.debug_bounds("post-action-right").expect("drawn");
            (left.origin, right.origin)
        };
        let (left, right) = places(cx);
        assert!(left.y == right.y && left.x < right.x, "{left:?} {right:?}");
        view.update(cx, |probe, cx| {
            probe.width = 180.;
            cx.notify();
        });
        draw(cx);
        let (left, right) = places(cx);
        assert!(left.x == right.x && left.y < right.y, "{left:?} {right:?}");
    }

    /// A picture opens large; one the server could not see is its words.
    #[gpui_kit::test]
    fn a_picture_opens_or_is_said_in_words(cx: &mut TestAppContext) {
        let parts = json!([
            {"type": "image", "url": "https://example.com/a.png", "alt_text": "Latency"},
            {"type": "image", "url": "https://example.com/gone.png", "alt_text": "Errors"}
        ]);
        let card = card_of(parts.clone());
        assert_eq!(card.images.len(), 1);
        let (view, cx) = probe(parts, 600., cx);
        let picture = cx.debug_bounds("blocks-picture").expect("drawn");
        cx.simulate_click(picture.center(), Default::default());
        view.read_with(cx, |probe, _| {
            assert_eq!(*probe.opened.borrow(), ["https://example.com/a.png"]);
        });
    }

    /// After its message is edited, a menu sends what it is now and shows
    /// what the integration chose.
    #[gpui_kit::test]
    fn a_menu_follows_an_edited_message(cx: &mut TestAppContext) {
        let menu = |id: &str, chosen: &str| {
            json!([{"type": "static_select", "placeholder": "Who", "action_id": id,
                    "initial_option": chosen,
                    "options": [{"text": "Ada", "value": "ada"}, {"text": "Alan", "value": "alan"}]}])
        };
        let (view, cx) = probe(menu("assignee", "ada"), 600., cx);
        let edit = |parts: Value, cx: &mut VisualTestContext| {
            view.update(cx, |probe, cx| {
                probe.card = card_of(parts);
                cx.notify();
            });
            draw(cx);
            let state = view.read_with(cx, |probe, _| {
                probe.menus.get(&"p1".into(), &"/0".into()).cloned()
            });
            state.expect("a menu")
        };
        let state = edit(menu("assignee", "alan"), cx);
        let shown = state.read_with(cx, |state, _| state.value().cloned());
        assert_eq!(shown.as_deref(), Some("alan"));
        assert!(view.read_with(cx, |probe, _| probe.chosen.borrow().is_empty()));

        let state = edit(menu("reviewer", "alan"), cx);
        state.update(cx, |_, cx| {
            cx.emit(crate::ui::select::SelectEvent::Change(Some("ada".into())));
        });
        view.read_with(cx, |probe, _| {
            assert_eq!(probe.chosen.borrow()[0].action_id, "reviewer");
        });
    }

    /// Short columns stay in a row, however many there are, also inside a
    /// column; a long button stays in the message.
    #[gpui_kit::test]
    fn columns_and_buttons_take_the_room_there_is(cx: &mut TestAppContext) {
        let column = |name: &str| {
            json!({"type": "column", "items": [
                {"type": "button", "text": name, "action_id": name}]})
        };
        let long = "A label that is much longer than any message is wide, by quite a bit";
        let six = ["a", "b", "c", "d", "e", "f"].map(column);
        let mut own = column("own");
        own["items"][0]["text"] = long.into();
        let parts = json!([
            {"type": "column_set", "columns":
                six},
            {"type": "column_set", "columns": [
                {"type": "column", "items": [
                    {"type": "column_set", "columns": [column("g"), column("h")]}]},
                {"type": "column", "width": "stretch", "items": [{"type": "text", "text": "x"}]}
            ]},
            own["items"][0],
        ]);
        let (_, cx) = probe(parts, 300., cx);
        let mut place = |selector| cx.debug_bounds(selector).expect("drawn");
        assert_eq!(place("post-action-a").top(), place("post-action-f").top());
        assert_eq!(place("post-action-g").top(), place("post-action-h").top());
        assert!(place("post-action-own").right() <= place("message-blocks").right());
    }
}
