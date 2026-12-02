//! LaTeX in messages, as the web app shows it on servers that turn it on:
//! a ```` ```latex ```` (or `tex`, or `$$`) block as typeset math with
//! `EnableLatex`, and `$x^2$` within text too with `EnableInlineLatex`.
//! A formula that does not compile shows its source and says so.

use std::{cell::RefCell, collections::HashMap, sync::Arc};

use gpui_kit::{
    App, Image, ImageFormat, IntoElement, ParentElement as _, Pixels, Rgba, Styled as _, Window,
    div, img, px,
};

use crate::{t, ui::theme::UiTheme};
use gpui_kit::component::text::{
    InlineElement, InlineRenderContext, MarkdownNode, MarkdownParseContext, MarkdownPlugin,
    markdown_ast::Node,
};

/// Longer sources are left as written: they would take too long to lay
/// out on every new message.
const MAX_SOURCE: usize = 4000;

/// How many rendered formulas stay cached.
const CACHE_LIMIT: usize = 512;

/// Formulas are drawn at twice their size, so they stay sharp on a
/// high-density screen; GPUI draws an SVG at its own pixel size.
const OVERSAMPLE: f32 = 2.;

/// Math is set a little larger than the text around it, as the web app's
/// KaTeX does (1.21em).
const MATH_SCALE: f32 = 1.21;

/// A typeset formula, in logical pixels.
#[derive(Clone)]
struct Typeset {
    image: Arc<Image>,
    width: f32,
    height: f32,
    baseline: f32,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct Key {
    source: String,
    display: bool,
    color: u32,
    /// The em size to draw at, in whole pixels: exact fractions of a
    /// pixel make the layout's rationals overflow on some formulas.
    size: u32,
}

thread_local! {
    static FONT: Option<latex_rust::MathFont> = latex_rust::MathFont::stix_two_math().ok();
    static TYPESET: RefCell<HashMap<Key, Option<Typeset>>> = RefCell::default();
}

fn rgb(color: Rgba) -> u32 {
    let Rgba { r, g, b, .. } = color;
    let channel = |value: f32| (value.clamp(0., 1.) * 255.).round() as u32;
    (channel(r) << 16) | (channel(g) << 8) | channel(b)
}

fn pixels(dim: &latex_rust::Dim) -> f32 {
    dim.to_dec_string().parse().unwrap_or(0.)
}

/// `source` typeset at `font_size` in `color`, or `None` when it does
/// not compile. Worked out once per formula, size and color.
fn typeset(source: &str, display: bool, color: Rgba, font_size: Pixels) -> Option<Typeset> {
    let source = source.trim();
    if source.is_empty() || source.len() > MAX_SOURCE {
        return None;
    }
    let key = Key {
        source: source.to_owned(),
        display,
        color: rgb(color),
        size: (f32::from(font_size) * MATH_SCALE * OVERSAMPLE).round() as u32,
    };
    if let Some(done) = TYPESET.with_borrow(|cache| cache.get(&key).cloned()) {
        return done;
    }
    let done = render(&key);
    TYPESET.with_borrow_mut(|cache| {
        if cache.len() >= CACHE_LIMIT {
            cache.clear();
        }
        cache.insert(key, done.clone());
    });
    done
}

fn render(key: &Key) -> Option<Typeset> {
    FONT.with(|font| {
        let font = font.as_ref()?;
        let options = latex_rust::SvgOptions {
            // One point per pixel: the SVG's sizes are then the pixels to
            // draw, once its `pt` units are dropped below.
            font_size_pt: latex_rust::Dim::from_i64(i64::from(key.size)),
            color: latex_rust::Color::rgb(
                (key.color >> 16) as u8,
                (key.color >> 8) as u8,
                key.color as u8,
            ),
            display: key.display,
        };
        let style = if key.display {
            latex_rust::MathStyle::Display
        } else {
            latex_rust::MathStyle::Text
        };
        // A layout bug on some odd input must not take the window down.
        let typeset = std::panic::catch_unwind(|| {
            let ast = latex_rust::parse(&key.source).ok()?;
            let tree = latex_rust::layout_with_em_size_pt(&ast, font, style, &options.font_size_pt)
                .ok()?;
            latex_rust::render_svg_with_metrics(&tree, font, &options).ok()
        })
        .ok()
        .flatten()?;
        let svg = in_pixels(&typeset.svg)?;
        Some(Typeset {
            image: Arc::new(Image::from_bytes(ImageFormat::Svg, svg.into_bytes())),
            width: pixels(&typeset.width_pt) / OVERSAMPLE,
            height: pixels(&typeset.height_pt) / OVERSAMPLE,
            baseline: pixels(&typeset.baseline_pt) / OVERSAMPLE,
        })
    })
}

/// `svg` with its root `width` and `height` in pixels rather than points,
/// so it rasterizes at exactly the size asked for.
fn in_pixels(svg: &str) -> Option<String> {
    let start = svg.find("<svg")?;
    let end = start + svg[start..].find('>')?;
    let tag = svg[start..end].replace("pt\"", "\"");
    Some(format!("{}{tag}{}", &svg[..start], &svg[end..]))
}

/// The source of a block that is LaTeX: a `latex` or `tex` fence, or `$$`.
fn block_source(node: &Node) -> Option<&str> {
    match node {
        Node::Math(math) => Some(&math.value),
        Node::Code(code)
            if code.lang.as_deref().is_some_and(|lang| {
                lang.eq_ignore_ascii_case("latex") || lang.eq_ignore_ascii_case("tex")
            }) =>
        {
            Some(&code.value)
        }
        _ => None,
    }
}

/// Whether `$value$` within text is meant as math rather than prices:
/// "spent $5 and $10" makes `5 and ` math to the parser, which stays as
/// typed (pandoc's rule: no space just inside the dollars, no digit first).
fn looks_like_math(value: &str) -> bool {
    let trimmed = value.trim();
    !trimmed.is_empty()
        && trimmed.len() == value.len()
        && !value.starts_with(|c: char| c.is_ascii_digit())
}

/// LaTeX blocks as math (`EnableLatex`).
pub struct LatexBlocks;

const BLOCK: &str = "latex";
const INLINE: &str = "inline-latex";

impl MarkdownPlugin for LatexBlocks {
    fn is_block(&self) -> bool {
        true
    }

    fn name(&self) -> &str {
        BLOCK
    }

    fn parse(&self, node: &Node, _cx: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        let source = block_source(node)?;
        Some(
            MarkdownNode::new(BLOCK, source.to_owned())
                .text(source.to_owned())
                .markdown(format!("```latex\n{source}\n```")),
        )
    }

    fn render(&self, node: &MarkdownNode, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = UiTheme::read(cx).clone();
        let source = node.data::<String>().cloned().unwrap_or_default();
        let font_size = window.text_style().font_size.to_pixels(window.rem_size());
        match typeset(&source, true, theme.colors.foreground, font_size) {
            Some(math) => div()
                .py(theme.space(1.))
                .max_w_full()
                .overflow_hidden()
                .child(img(math.image).w(px(math.width)).h(px(math.height)))
                .into_any_element(),
            None => div()
                .flex()
                .flex_col()
                .gap(theme.space(1.))
                .child(
                    div()
                        .p(theme.space(2.))
                        .rounded(theme.radius.md)
                        .bg(theme.colors.muted)
                        .font_family(theme.fonts.mono.clone())
                        .child(source),
                )
                .child(
                    div()
                        .text_color(theme.colors.destructive)
                        .text_sm()
                        .child(t!("latex-error")),
                )
                .into_any_element(),
        }
    }
}

/// `$math$` within text as math (`EnableInlineLatex`).
pub struct LatexInline;

impl MarkdownPlugin for LatexInline {
    fn name(&self) -> &str {
        INLINE
    }

    fn parse(&self, node: &Node, _cx: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        let Node::InlineMath(math) = node else {
            return None;
        };
        if !looks_like_math(&math.value) {
            return None;
        }
        Some(
            MarkdownNode::new(INLINE, math.value.clone())
                .text(format!("${}$", math.value))
                .markdown(format!("${}$", math.value)),
        )
    }

    fn render(&self, node: &MarkdownNode, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        node.as_text().to_string()
    }

    fn render_inline(
        &self,
        node: &MarkdownNode,
        context: &InlineRenderContext,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Option<InlineElement> {
        let source = node.data::<String>()?;
        let Some(math) = typeset(
            source,
            false,
            context.text_style().color.into(),
            context.font_size(),
        ) else {
            // As the web app: a formula that does not compile stays as typed.
            return Some(InlineElement::new(node.as_text().to_string()));
        };
        Some(
            InlineElement::new(img(math.image).w(px(math.width)).h(px(math.height)))
                .with_baseline(px(math.baseline)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_formula_typesets_once_and_a_broken_one_does_not() {
        let black: Rgba = gpui_kit::black().into();
        let math = typeset(r"\frac{1}{2}", true, black, px(14.)).expect("typesets");
        assert!(math.width > 0. && math.height > math.baseline && math.baseline > 0.);
        let again = typeset(r"\frac{1}{2}", true, black, px(14.)).expect("cached");
        assert_eq!(math.image.id, again.image.id);
        assert!(typeset(r"\frac{1}{", true, black, px(14.)).is_none());
        assert!(typeset("", false, black, px(14.)).is_none());
        // At any text size, not only whole multiples.
        for size in [13., 14., 15.5, 17.] {
            assert!(
                typeset(r"\pi r^2", false, black, px(size)).is_some(),
                "{size}"
            );
        }
    }

    #[test]
    fn prices_are_not_math() {
        assert!(looks_like_math(r"\pi r^2"));
        assert!(looks_like_math("x"));
        assert!(!looks_like_math("5 and "));
        assert!(!looks_like_math(" x"));
        assert!(!looks_like_math("10"));
    }

    #[test]
    fn the_svg_is_sized_in_pixels() {
        let svg =
            r#"<?xml?><svg width="5.5pt" height="2pt" viewBox="0 0 5.5 2"><path d="M0 0"/></svg>"#;
        assert_eq!(
            in_pixels(svg).as_deref(),
            Some(
                r#"<?xml?><svg width="5.5" height="2" viewBox="0 0 5.5 2"><path d="M0 0"/></svg>"#
            )
        );
    }
}
