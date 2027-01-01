//! How an integration's form is laid out: its sections, the grid of a
//! `checkbox_matrix`, and the buttons that send it (Mattermost 12).

use gpui_icons::LucideIcon;
use gpui_kit::{AnyElement, FocusHandle, StatefulInteractiveElement as _, relative};
use matty_api::models::Dialog;

use super::*;
use crate::style::{UI, metrics, muted_icon, scaled};
use crate::t;
use crate::ui::collapsible::{collapsible, collapsible_trigger};

/// Something the form shows.
pub(super) enum Part {
    /// One of [`Shown::fields`].
    Field(usize),
    /// A `collapsible`.
    Section {
        path: String,
        label: SharedString,
        help: String,
        parts: Vec<Part>,
    },
    /// An `action_button`, which opens another form over this one.
    Button(Box<DialogElement>, SharedString),
    /// Something newer than this Matty: what it is called, and its help.
    Unknown(SharedString, String),
}

/// Lays out a form.
pub(super) struct Laid<'a> {
    buttons: Option<&'a DialogElement>,
    /// What holds a value, with the sections it is in.
    pub(super) fields: Vec<(&'a DialogElement, Vec<String>)>,
    /// The names of the buttons that open another form.
    pub(super) openers: Vec<String>,
    open: &'a mut HashMap<String, bool>,
}

impl<'a> Laid<'a> {
    pub(super) fn new(dialog: &'a Dialog, open: &'a mut HashMap<String, bool>) -> Self {
        Self {
            buttons: dialogs::submit_buttons(dialog),
            fields: Vec::new(),
            openers: Vec::new(),
            open,
        }
    }

    /// The parts for `elements`, which are in the sections `within`.
    pub(super) fn parts(&mut self, elements: &'a [DialogElement], within: &[String]) -> Vec<Part> {
        let mut parts = Vec::new();
        for (index, element) in elements.iter().enumerate() {
            let label: SharedString = if element.display_name.is_empty() {
                element.name.clone().into()
            } else {
                element.display_name.clone().into()
            };
            if element.kind == "collapsible" {
                let name = if element.name.is_empty() {
                    index.to_string()
                } else {
                    element.name.clone()
                };
                let path = format!("{}/{name}", within.last().map_or("", String::as_str));
                // Without a name there is nothing to open it with.
                let start = !element.collapsible_config.collapsed || label.is_empty();
                self.open.entry(path.clone()).or_insert(start);
                let within: Vec<String> = within.iter().cloned().chain([path.clone()]).collect();
                parts.push(Part::Section {
                    path,
                    label,
                    help: dialogs::help(element),
                    parts: self.parts(&element.collapsible_config.elements, &within),
                });
            } else if dialogs::is_input(element) {
                let sends = (self.buttons).is_some_and(|buttons| std::ptr::eq(buttons, element));
                if !sends {
                    parts.push(Part::Field(self.fields.len()));
                }
                self.fields.push((element, within.to_vec()));
            } else if element.kind == "action_button" && !element.name.is_empty() {
                self.openers.push(element.name.clone());
                parts.push(Part::Button(Box::new(element.clone()), label));
            } else if !element.name.is_empty() {
                parts.push(Part::Unknown(label, dialogs::help(element)));
            }
        }
        parts
    }
}

/// Checkboxes as the control of a [`Field`]: what draws them, disabled or not.
pub(super) struct Boxes<F>(pub(super) F);

impl<E: IntoElement, F: FnOnce(bool) -> E + 'static> FieldControl for Boxes<F> {
    fn field_label_focus(&self, _: &App) -> Option<FocusHandle> {
        None
    }

    fn into_field_control(self, _: SharedString, disabled: bool, _: bool) -> AnyElement {
        (self.0)(disabled).into_any_element()
    }
}

impl InteractiveDialogView {
    /// The form, or what is in a section of it.
    pub(super) fn parts(
        &self,
        shown: &Shown,
        parts: &[Part],
        outermost: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Div {
        let theme = UiTheme::read(cx).clone();
        let parts: Vec<AnyElement> = parts
            .iter()
            .map(|part| match part {
                Part::Field(index) => {
                    let field = &shown.fields[*index];
                    let error = shown.errors.get(&field.element.name).cloned();
                    self.field(*index, field, error, shown.waits.is_some(), cx)
                }
                Part::Section {
                    path,
                    label,
                    help,
                    parts,
                } => self.section(shown, (path, label, help), parts, outermost, window, cx),
                Part::Button(element, label) => self.button(shown, element, label, cx),
                Part::Unknown(label, help) => field_content(cx)
                    .child(field_title(cx).child(label.clone()))
                    .child(note(crate::t!("dialog-unknown-part"), &theme))
                    .when(!help.is_empty(), |part| {
                        part.child(note(help.clone(), &theme))
                    })
                    .into_any_element(),
            })
            .collect();
        col(&theme, 5.).children(parts)
    }

    fn section(
        &self,
        shown: &Shown,
        (path, label, help): (&str, &SharedString, &str),
        parts: &[Part],
        outermost: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = UiTheme::read(cx).clone();
        let open = shown.open.get(path) == Some(&true);
        let trigger = (!label.is_empty()).then(|| {
            let path = path.to_owned();
            collapsible_trigger(id!("interactive-dialog.section{path}"), open, cx)
                .aria_label(label.clone())
                .w_full()
                .min_h(scaled(&theme, 36.))
                .flex()
                .mirror_row(theme.direction)
                .items_center()
                .justify_reading_start(&theme)
                .gap(theme.space(2.))
                .child(crate::ui::theme::disclosure_icon(
                    muted_icon(LucideIcon::ChevronDown, metrics::ICON_SMALL, &theme),
                    open,
                ))
                .child(
                    div()
                        .min_w_0()
                        .font_weight(gpui_kit::FontWeight::MEDIUM)
                        .child(label.clone()),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(shown) = &mut this.shown {
                        shown.open.insert(path.clone(), !open);
                        cx.notify();
                    }
                }))
        });
        let content =
            self.parts(shown, parts, false, window, cx)
                .when(!label.is_empty(), |content| {
                    content
                        .px(theme.space(2.5))
                        .pt(theme.space(2.))
                        .pb(theme.space(3.))
                });
        let region = collapsible(id!("interactive-dialog.region{path}"), open, window, cx).content(
            col(&theme, 3.)
                .w_full()
                .when(!help.is_empty(), |region| {
                    region.child(note(help.to_owned(), &theme).px(theme.space(2.5)))
                })
                .child(content),
        );
        selected(format!("interactive-dialog-section{path}"))
            .when(outermost && !label.is_empty(), |section| {
                section
                    .border_1()
                    .border_color(theme.colors.border)
                    .rounded(theme.radius.lg)
            })
            .children(trigger)
            .child(region)
            .into_any_element()
    }

    /// The grid of a `checkbox_matrix`. It scrolls sideways when its columns
    /// don't fit.
    pub(super) fn matrix(
        &self,
        index: usize,
        element: &DialogElement,
        label: &SharedString,
        checked: &[Vec<String>],
        cx: &mut Context<Self>,
    ) -> Boxes<impl FnOnce(bool) -> AnyElement + use<>> {
        let theme = UiTheme::read(cx).clone();
        let config = element.matrix_config.clone();
        let checked = checked.to_vec();
        let name = element.name.clone();
        let called = label.clone();
        let view = cx.weak_entity();
        Boxes(move |disabled| {
            let label = || {
                div()
                    .flex_1()
                    .min_w(theme.space(28.))
                    .type_style(UI, &theme)
            };
            let cell = || {
                div()
                    .flex_none()
                    .w(theme.space(16.))
                    .flex()
                    .justify_center()
                    .text_center()
            };
            let head = row(&theme, 2.).child(label()).children(
                (config.columns.iter())
                    .map(|column| cell().child(note(column.text.clone(), &theme))),
            );
            let rows = config.rows.iter().zip(checked).enumerate();
            let rows = rows.map(|(at, (name_of, checked))| {
                let boxes = config
                    .columns
                    .iter()
                    .enumerate()
                    .map(|(column_at, column)| {
                        let is = checked.contains(&column.value);
                        let (view, name, value) =
                            (view.clone(), name.clone(), column.value.clone());
                        let tick = Checkbox::new(id!(
                            "interactive-dialog.field.{index}.matrix.{at}.{column_at}"
                        ))
                        .checked(is)
                        .disabled(disabled)
                        // i18n-ignore
                        .aria_label(format!("{}, {}", name_of.text, column.text))
                        .on_change(move |&next, _, cx| {
                            view.update(cx, |this, cx| this.set_cell(&name, at, &value, next, cx))
                                .ok();
                        });
                        cell()
                            .debug_selector(move || {
                                format!("interactive-dialog-cell-{at}-{column_at}")
                            })
                            .child(tick)
                    });
                row(&theme, 2.)
                    .min_h(scaled(&theme, 32.))
                    .border_t_1()
                    .border_color(theme.colors.border)
                    .child(label().child(name_of.text.clone()))
                    .children(boxes)
            });
            div()
                .id(id!("interactive-dialog.field.{index}.matrix"))
                .role(gpui_kit::Role::Group)
                .aria_label(called)
                .w_full()
                .overflow_x_scroll()
                .child(
                    col(&theme, 0.)
                        .min_w(relative(1.))
                        .child(head)
                        .children(rows),
                )
                .into_any_element()
        })
    }

    /// Checks or clears a box in a grid. A row that takes one only loses the
    /// one it had.
    fn set_cell(
        &mut self,
        name: &str,
        row: usize,
        column: &str,
        checked: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(field) = self.field_named(name)
            && let Control::Matrix(rows) = &mut field.control
            && let Some(row) = rows.get_mut(row)
        {
            let single = field.element.matrix_config.row_selection == "single";
            row.retain(|value| value != column && !(checked && single));
            if checked {
                row.push(column.to_owned());
            }
            cx.notify();
        }
        self.field_changed(name, cx);
    }

    /// The form's Submit button, or its own ones.
    pub(super) fn submit_buttons(
        &self,
        shown: &Shown,
        submit_label: SharedString,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let theme = UiTheme::read(cx).clone();
        let sending = shown.waits == Some(Waits::Sent);
        let own = shown.fields.iter().find_map(|field| match &field.control {
            Control::Buttons(pressed) => Some((&field.element.options, pressed)),
            _ => None,
        });
        let button = |index: usize, label: SharedString, value: Option<String>, sends: bool| {
            selected(if index == 0 {
                "interactive-dialog-submit".into()
            } else {
                format!("interactive-dialog-submit-{index}")
            })
            .child(
                Button::new(id!("interactive-dialog.submit.{index}"))
                    .aria_label(if sends {
                        t!("text-button-sending", name = label.to_string())
                    } else {
                        label.clone()
                    })
                    .disabled(shown.waits.is_some())
                    .on_click(cx.listener(move |this, _, _, cx| this.submit(value.clone(), cx)))
                    .child(
                        row(&theme, 1.5)
                            .when(sends, |label| {
                                label.child(Spinner::new("interactive-dialog.spinner"))
                            })
                            .child(label),
                    ),
            )
            .into_any_element()
        };
        match own {
            None => vec![button(0, submit_label, None, sending)],
            Some((options, pressed)) => (options.iter().enumerate())
                .map(|(index, option)| {
                    let value = Some(option.value.clone());
                    let sends = sending && *pressed == value;
                    button(index, option.text.clone().into(), value, sends)
                })
                .collect(),
        }
    }
}

/// A quiet line of text.
pub(super) fn note(text: impl Into<SharedString>, theme: &UiTheme) -> gpui_kit::Div {
    div()
        .type_style(UI, theme)
        .text_color(theme.colors.muted_foreground)
        .child(text.into())
}

#[cfg(test)]
mod tests {
    use gpui_kit::VisualTestContext;

    use super::super::tests::open;
    use super::*;

    fn form() -> Arc<OpenDialogRequest> {
        let dialog = serde_json::from_value(serde_json::json!({
            "callback_id": "plan", "submit_buttons": "when",
            "elements": [
                {"type": "select", "name": "when", "options": [
                    {"text": "Now", "value": "now"}, {"text": "Tonight", "value": "night"}]},
                {"type": "checkbox_group", "name": "places", "default": "web,gone",
                 "options": [{"text": "Phone", "value": "phone"}, {"text": "Web", "value": "web"}]},
                {"type": "collapsible", "display_name": "More", "name": "more",
                 "collapsible_config": {"collapsed": true, "elements": [
                    {"type": "text", "name": "note"},
                    {"type": "checkbox_matrix", "name": "shifts", "optional": true,
                     "default": "ada:mon",
                     "matrix_config": {"row_selection": "single",
                        "rows": [{"text": "Ada", "value": "ada"}, {"text": "Alan", "value": "alan"}],
                        "columns": [{"text": "Mon", "value": "mon"},
                                    {"text": "Tue", "value": "tue"}]}}]}},
                {"type": "hologram", "name": "new"},
            ],
        }))
        .unwrap();
        Arc::new(OpenDialogRequest {
            dialog,
            ..OpenDialogRequest::default()
        })
    }

    fn click(selector: &'static str, cx: &mut VisualTestContext) {
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let bounds = (cx.debug_bounds(selector)).unwrap_or_else(|| panic!("{selector} shows"));
        cx.simulate_click(bounds.center(), Default::default());
    }

    #[gpui_kit::test]
    fn a_folded_section_opens_for_what_is_wrong_in_it(cx: &mut gpui_kit::TestAppContext) {
        let (dialog, sent, mut cx) = open(form(), cx);
        cx.update(|_, cx| crate::style::set_reduced_motion(true, cx));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(cx.debug_bounds("interactive-dialog-field-note").is_none());
        click("interactive-dialog-submit-1", &mut cx);
        assert!(sent.borrow().is_empty(), "the note is missing");
        dialog.read_with(&cx, |dialog, _| {
            let shown = dialog.shown.as_ref().unwrap();
            assert!(shown.open["/more"]);
            let focus = focus_target(shown, false, true).unwrap();
            assert_eq!(focus.element.name, "note");
        });
        let note = dialog.read_with(&cx, |dialog, _| {
            let fields = &dialog.shown.as_ref().unwrap().fields;
            fields
                .iter()
                .find_map(|field| match &field.control {
                    Control::Text(state) => Some(state.clone()),
                    _ => None,
                })
                .unwrap()
        });
        cx.update(|window, cx| {
            note.update(cx, |note, cx| note.set_value("ship it", window, cx));
        });
        // A row takes one: Tuesday goes in Monday's place.
        click("interactive-dialog-cell-0-1", &mut cx);
        click("interactive-dialog-cell-1-0", &mut cx);
        click("interactive-dialog-submit-1", &mut cx);
        let sent = sent.borrow();
        assert_eq!(sent.len(), 1);
        assert_eq!(
            serde_json::to_value(&sent[0].submission).unwrap(),
            serde_json::json!({"when": "night", "places": ["web"], "note": "ship it",
                "shifts": ["ada:tue", "alan:mon"]})
        );
    }

    #[gpui_kit::test]
    fn a_section_folds_and_checks_keep_the_forms_order(cx: &mut gpui_kit::TestAppContext) {
        let (dialog, _, mut cx) = open(form(), cx);
        let open = |cx: &VisualTestContext| {
            dialog.read_with(cx, |dialog, _| dialog.shown.as_ref().unwrap().open["/more"])
        };
        click("interactive-dialog-section/more", &mut cx);
        assert!(open(&cx));
        dialog.update(&mut cx, |dialog, cx| {
            dialog.set_checks("places", &["web".into(), "phone".into()], cx);
            let shown = dialog.shown.as_ref().unwrap();
            let places = shown
                .fields
                .iter()
                .find(|field| field.element.name == "places");
            let value = places.unwrap().value(cx);
            assert_eq!(
                value,
                FieldValue::Choices(vec!["phone".into(), "web".into()])
            );
        });
    }
}
