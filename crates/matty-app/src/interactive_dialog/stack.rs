//! Forms on top of forms (Mattermost 12). A button in a form tells its
//! integration, which opens another form over it. The one on top is shown;
//! once it closes, the one under it is back, with what was filled in.

use matty_api::models::DialogPress;

use super::*;

/// How many forms can be open at once, as in the official web app.
const MOST: usize = 3;

/// A press on a button in a form, for its integration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ButtonPress {
    /// The form it is in.
    pub number: u64,
    pub url: String,
    /// What the integration wants to hear with it.
    pub context: HashMap<String, String>,
}

impl ButtonPress {
    /// The sync command, from the channel the user is in and its team.
    pub(super) fn command(&self, channel_id: String, team_id: String) -> matty_sync::Command {
        matty_sync::Request::PressDialogButton {
            number: self.number,
            press: DialogPress {
                url: self.url.clone(),
                context: self.context.clone(),
                channel_id,
                team_id,
            },
        }
        .into()
    }
}

impl DialogField {
    /// The field for `element` in a form that came again. What the user entered
    /// in `had`, the one it was before, stays: over what the integration has now
    /// when it `goes_first`, else only where the integration has nothing.
    pub(super) fn again(
        mut element: DialogElement,
        within: Vec<String>,
        (had, goes_first): (Option<Self>, bool),
        sources: &MenuSources,
        window: &mut Window,
        cx: &mut Context<InteractiveDialogView>,
    ) -> Self {
        let had = had
            .filter(|_| goes_first || element.default.is_empty())
            .filter(|had| had.start != Some(had.value(cx)));
        if let Some(had) = had {
            let same_source = had.element.data_source == element.data_source
                && had.element.data_source_url == element.data_source_url;
            if let Control::Lookup(_) = had.control {
                if same_source {
                    return Self {
                        element,
                        within,
                        ..had
                    };
                }
            } else if let Some(entered) = entered(&element, had.value(cx)) {
                element.default = entered;
                let mut field = Self::new(element, within, sources, window, cx);
                field.start = None;
                return field;
            }
        }
        Self::new(element, within, sources, window, cx)
    }
}

/// `value` as what `element` starts with, unless it is a choice that is gone.
fn entered(element: &DialogElement, value: FieldValue) -> Option<String> {
    let known = |value: &String| {
        element.options.is_empty() || element.options.iter().any(|option| option.value == *value)
    };
    match value {
        FieldValue::Text(text) => Some(text),
        FieldValue::Bool(checked) => Some(checked.to_string()),
        FieldValue::Choice(None) => Some(String::new()),
        FieldValue::Choice(Some(choice)) => known(&choice).then_some(choice),
        FieldValue::Choices(rows) if element.kind == "checkbox_matrix" => Some(rows.join(";")),
        FieldValue::Choices(choices) if choices.is_empty() => Some(String::new()),
        FieldValue::Choices(mut choices) => {
            choices.retain(known);
            if element.kind == "select" && !element.multiselect {
                return choices.pop().filter(|_| choices.is_empty());
            }
            (!choices.is_empty())
                .then(|| serde_json::to_string(&choices).ok())
                .flatten()
        }
    }
}

impl InteractiveDialogView {
    /// A form came from the server, `here` when this is the window the user is
    /// in.
    pub(super) fn came(
        &mut self,
        request: Arc<OpenDialogRequest>,
        here: bool,
        sources: impl FnOnce() -> MenuSources,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let trigger = &request.trigger_id;
        let at = (self.pressed.iter()).position(|(pressed, _)| pressed == trigger);
        if at.is_some_and(|at| self.shown_waits(self.pressed[at].1)) {
            // The user went on with the form it is for: that comes first.
            self.early.push((request, here));
        } else if let Some(at) = at {
            let (_, number) = self.pressed.swap_remove(at);
            self.open_over(number, request, &sources(), window, cx);
        } else if self.waits_for_a_press() {
            // The server has yet to say whether it is the answer.
            self.early.push((request, here));
        } else if here {
            self.open(request, &sources(), window, cx);
        }
    }

    /// Whether form `number` is on top and waits for its integration.
    fn shown_waits(&self, number: u64) -> bool {
        (self.shown.as_ref()).is_some_and(|shown| shown.number == number && shown.waits.is_some())
    }

    fn waits_for_a_press(&self) -> bool {
        (self.shown.as_ref()).is_some_and(|shown| matches!(shown.waits, Some(Waits::Pressed(_))))
    }

    /// The integration heard of a press on a button in form `number`.
    pub(super) fn heard(
        &mut self,
        number: u64,
        trigger_id: String,
        sources: impl FnOnce() -> MenuSources,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(shown) = self.shown.as_mut().filter(|shown| shown.number == number) else {
            return;
        };
        shown.waits = None;
        cx.notify();
        let early = (self.early.iter()).position(|(early, _)| early.trigger_id == trigger_id);
        match early.map(|at| self.early.swap_remove(at)) {
            Some((request, _)) => self.open_over(number, request, &sources(), window, cx),
            None => {
                if !trigger_id.is_empty() {
                    self.pressed.push((trigger_id, number));
                }
                self.open_early(sources, window, cx);
            }
        }
    }

    /// Opens what came while the form waited: one that its button asked for
    /// over it, else the last one of all for this window.
    pub(super) fn open_early(
        &mut self,
        sources: impl FnOnce() -> MenuSources,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut early = std::mem::take(&mut self.early);
        let asked = (early.iter().enumerate()).find_map(|(at, (request, _))| {
            let mut pressed = self.pressed.iter();
            Some((at, pressed.position(|(id, _)| *id == request.trigger_id)?))
        });
        if let Some((at, pressed)) = asked {
            let (_, number) = self.pressed.swap_remove(pressed);
            self.open_over(number, early.swap_remove(at).0, &sources(), window, cx);
        } else if let Some((request, _)) = early.into_iter().rfind(|(_, here)| *here) {
            self.open(request, &sources(), window, cx);
        }
    }

    /// Opens `request` over form `number`, whose button asked for it. That one
    /// may be gone by now, and nobody waits for the answer then.
    fn open_over(
        &mut self,
        number: u64,
        request: Arc<OpenDialogRequest>,
        sources: &MenuSources,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.below.len() + 1 >= MOST {
            return;
        }
        let Some(mut shown) = self.shown.take_if(|shown| shown.number == number) else {
            return;
        };
        shown.opener = shown.pressed.take();
        self.below.push(shown);
        self.show(request, Before::default(), sources, window, cx);
        cx.notify();
    }

    /// The form that was `number` came again, as the one that shows now.
    pub(super) fn renumbered(&mut self, number: u64) {
        if let Some(shown) = &self.shown {
            for (_, pressed) in &mut self.pressed {
                if *pressed == number {
                    *pressed = shown.number;
                }
            }
        }
    }

    /// Shows the form under the one that closed, and asks its integration for
    /// it again when it wants that. Answers whether there is one.
    pub(super) fn go_back(&mut self, cx: &mut Context<Self>) -> bool {
        self.early.clear();
        let Some(shown) = self.below.pop() else {
            self.pressed.clear();
            return false;
        };
        let shown = self.shown.insert(shown);
        let dialog = &shown.request.dialog;
        if dialog.refresh_on_return && !dialog.source_url.is_empty() && shown.waits.is_none() {
            let mut submission = shown.carried.clone();
            submission.extend(
                (shown.fields.iter())
                    .map(|field| (field.element.name.clone(), field.submitted(cx))),
            );
            let submit = DialogSubmit {
                number: shown.number,
                url: dialog.source_url.clone(),
                callback_id: dialog.callback_id.clone(),
                state: dialog.state.clone(),
                submission,
                cancelled: false,
                refresh: true,
            };
            shown.waits = Some(Waits::Returned);
            cx.emit(InteractiveDialogEvent::Submit(submit));
        }
        self.focus_first = true;
        cx.notify();
        true
    }

    /// The user closed them all.
    pub(super) fn cancel_all(&mut self, cx: &mut Context<Self>) {
        while self.shown.is_some() {
            self.cancelled(cx);
            self.shown = self.below.pop();
        }
        self.pressed.clear();
        self.early.clear();
    }

    /// A button that opens another form over this one.
    pub(super) fn button(
        &self,
        shown: &Shown,
        element: &DialogElement,
        label: &SharedString,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let theme = UiTheme::read(cx).clone();
        let name = element.name.clone();
        let help = dialogs::help(element);
        let waits = shown.waits == Some(Waits::Pressed(name.clone()));
        let action = element.action_button.clone();
        let selector = format!("interactive-dialog-button-{name}");
        let focus = shown.buttons.get(&name).cloned();
        let button = outline(id!("interactive-dialog.button.{name}"), label.clone())
            .style_with(move |button| match &focus {
                Some(focus) => button.track_focus(focus),
                None => button,
            })
            .when(waits, |button| {
                button.child(Spinner::new("interactive-dialog.button-spinner"))
            })
            .disabled(shown.waits.is_some())
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(shown) = this.shown.as_mut().filter(|shown| shown.waits.is_none()) {
                    shown.waits = Some(Waits::Pressed(name.clone()));
                    shown.pressed = Some(name.clone());
                    shown.error = None;
                    cx.emit(InteractiveDialogEvent::Press(ButtonPress {
                        number: shown.number,
                        url: action.url.clone(),
                        context: action.context.clone(),
                    }));
                    cx.notify();
                }
            }));
        col(&theme, 1.5)
            .items_reading_start(&theme)
            .child(selected(selector).child(button))
            .when(!help.is_empty(), |part| {
                part.child(parts::note(help, &theme))
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::tests::open;
    use super::*;

    fn dialog(sent: Value) -> matty_api::models::Dialog {
        serde_json::from_value(sent).unwrap()
    }

    fn form(people: &[&str]) -> matty_api::models::Dialog {
        let options: Vec<Value> = (people.iter())
            .map(|person| json!({"text": person, "value": person}))
            .collect();
        dialog(json!({
            "callback_id": "plan", "title": "Plan", "source_url": "https://ci.example.com/form",
            "refresh_on_return": true, "notify_on_cancel": true,
            "elements": [
                {"type": "text", "name": "note", "default": "none"},
                {"type": "text", "name": "place", "default": "here"},
                {"type": "checkbox_group", "name": "who", "optional": true, "options": options},
                {"type": "date", "name": "day", "optional": true},
                {"type": "datetime", "name": "at", "optional": true},
                {"type": "action_button", "name": "add",
                 "action_button": {"url": "https://ci.example.com/add", "context": {"a": "b"}}},
            ],
        }))
    }

    fn request(trigger: &str, dialog: matty_api::models::Dialog) -> Arc<OpenDialogRequest> {
        Arc::new(OpenDialogRequest {
            trigger_id: trigger.into(),
            url: "https://ci.example.com/submit".into(),
            dialog,
        })
    }

    struct Test {
        view: Entity<InteractiveDialogView>,
        cx: gpui_kit::VisualTestContext,
    }

    impl Test {
        fn apply(&mut self, change: DialogChange) {
            let view = self.view.clone();
            self.cx.update(|window, cx| {
                view.update(cx, |view, cx| {
                    view.apply(change, true, MenuSources::default, window, cx)
                });
                window.draw(cx).clear(cx);
            });
        }

        fn click(&mut self, selector: &'static str) {
            self.cx.update(|window, cx| window.draw(cx).clear(cx));
            let bounds = self.cx.debug_bounds(selector).expect(selector);
            self.cx.simulate_click(bounds.center(), Default::default());
        }

        fn shown<R>(&self, read: impl FnOnce(&Shown, &App) -> R) -> R {
            self.view
                .read_with(&self.cx, |view, cx| read(view.shown.as_ref().unwrap(), cx))
        }

        fn title(&self) -> String {
            self.shown(|shown, _| shown.request.dialog.title.clone())
        }
    }

    #[gpui_kit::test]
    fn a_form_opens_over_another_which_is_back_as_it_was(cx: &mut gpui_kit::TestAppContext) {
        let (view, sent, cx) = open(request("", form(&["Ada"])), cx);
        let mut test = Test { view, cx };
        test.view.update(&mut test.cx, |view, cx| {
            view.set_checks("who", &["Ada".into()], cx)
        });
        let view = test.view.clone();
        test.cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                for field in &view.shown.as_ref().unwrap().fields {
                    if let Control::Text(state) = &field.control
                        && field.element.name == "note"
                    {
                        state.update(cx, |state, cx| state.set_value("ours", window, cx));
                    }
                }
            })
        });
        test.click("interactive-dialog-button-add");
        let number = test.shown(|shown, _| {
            assert_eq!(shown.waits, Some(Waits::Pressed("add".into())));
            shown.number
        });
        // The form can come before the server says it was the answer.
        let person =
            || dialog(json!({"title": "Person", "elements": [{"type": "bool", "name": "x"}]}));
        test.apply(DialogChange::Open(request("t1", person())));
        assert_eq!(test.title(), "Plan");
        test.apply(DialogChange::Pressed {
            number,
            trigger_id: "t1".into(),
        });
        assert_eq!(test.title(), "Person");

        // Escape goes back, and asks for the form under it again.
        test.cx.update(|window, cx| window.simulate_next_frame(cx));
        test.cx.simulate_keystrokes("escape");
        assert_eq!(test.title(), "Plan");
        {
            let sent = sent.borrow();
            assert_eq!(sent.len(), 1);
            assert!(sent[0].refresh && !sent[0].cancelled);
            assert_eq!(sent[0].submission["note"], json!("ours"));
        }
        let mut again = form(&["Alan", "Ada"]);
        again.elements[0].default = "theirs".into();
        again.elements[1].default = "there".into();
        test.apply(DialogChange::Answered {
            number,
            cancelled: false,
            answer: SubmitDialogResponse {
                kind: "form".into(),
                form: Some(Box::new(again)),
                ..SubmitDialogResponse::default()
            },
        });
        // The button that opened the other one has the focus again.
        test.cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            window.simulate_next_frame(cx);
        });
        let add = test.shown(|shown, _| shown.buttons["add"].clone());
        assert!(test.cx.update(|window, _| add.is_focused(window)));
        test.shown(|shown, cx| {
            let value = |name: &str| {
                let mut fields = shown.fields.iter();
                fields
                    .find(|f| f.element.name == name)
                    .unwrap()
                    .submitted(cx)
            };
            assert_eq!(value("note"), json!("ours"), "the user entered it");
            assert_eq!(value("place"), json!("there"), "nobody touched it");
            assert_eq!(value("who"), json!(["Ada"]));
        });

        // The answer to a press can come after the form came again.
        test.click("interactive-dialog-button-add");
        let number = test.shown(|shown, _| shown.number);
        test.apply(DialogChange::Pressed {
            number,
            trigger_id: "t2".into(),
        });
        test.apply(DialogChange::Open(request("t2", person())));
        assert_eq!(test.title(), "Person");
        // Another one takes the place of both, and the one under it hears.
        test.apply(DialogChange::Open(request(
            "t3",
            dialog(json!({"title": "New"})),
        )));
        assert_eq!(test.title(), "New");
        test.view
            .read_with(&test.cx, |view, _| assert!(view.below.is_empty()));
        assert!(sent.borrow().last().unwrap().cancelled);
    }

    #[gpui_kit::test]
    fn a_form_that_starts_with_a_people_menu_takes_the_keyboard(cx: &mut gpui_kit::TestAppContext) {
        let person = dialog(json!({"elements": [
            {"type": "select", "name": "who", "data_source": "users"}]}));
        let (view, _, mut cx) = open(request("", person), cx);
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.simulate_input("ada");
        view.read_with(&cx, |view, cx| {
            let Control::Select(state, true) = &view.shown.as_ref().unwrap().fields[0].control
            else {
                panic!("a menu to search");
            };
            assert_eq!(state.read(cx).input().read(cx).value(), "ada");
        });
    }

    #[gpui_kit::test]
    fn what_was_entered_can_start_a_field_again(cx: &mut gpui_kit::TestAppContext) {
        let mut plan = form(&["Ada", "Alan"]);
        plan.elements[2].default = "Ada,Alan".into();
        plan.elements[3].default = "2026-12-02".into();
        plan.elements[4].default = "2026-12-02T09:30:00Z".into();
        let (view, _, mut cx) = open(request("", plan.clone()), cx);
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                let fields = std::mem::take(&mut view.shown.as_mut().unwrap().fields);
                for (mut had, name) in fields
                    .into_iter()
                    .zip(["note", "place", "who", "day", "at"])
                {
                    let before = had.submitted(cx);
                    had.start = None;
                    let mut element = had.element.clone();
                    assert_eq!(element.name, name);
                    element.default = String::new();
                    let had = (Some(had), true);
                    let sources = MenuSources::default();
                    let field = DialogField::again(element, Vec::new(), had, &sources, window, cx);
                    assert_eq!(field.submitted(cx), before, "{name}");
                    assert!(!before.is_null());
                }
            })
        });
    }

    #[test]
    fn a_choice_that_is_gone_does_not_stay() {
        let form = form(&["Ada"]);
        let gone = |value| entered(&form.elements[2], value);
        let choices =
            |all: &[&str]| FieldValue::Choices(all.iter().map(|v| v.to_string()).collect());
        assert_eq!(gone(choices(&["Alan"])), None);
        assert_eq!(
            gone(choices(&["Alan", "Ada"])).as_deref(),
            Some("[\"Ada\"]")
        );
        assert_eq!(gone(choices(&[])).as_deref(), Some(""));
        assert_eq!(gone(FieldValue::Choice(Some("Alan".into()))), None);
    }

    /// A form that its button asked for waits while the user sends the one the
    /// button is in, and one meant for another window stays away.
    #[gpui_kit::test]
    fn a_form_waits_for_the_one_it_goes_over(cx: &mut gpui_kit::TestAppContext) {
        let mut plan = form(&["Ada"]);
        plan.refresh_on_return = false;
        let (view, _, cx) = open(request("", plan), cx);
        let mut test = Test { view, cx };
        test.click("interactive-dialog-button-add");
        let number = test.shown(|shown, _| shown.number);
        let view = test.view.clone();
        test.cx.update(|window, cx| {
            let other = DialogChange::Open(request("other", dialog(json!({"title": "Other"}))));
            view.update(cx, |view, cx| {
                view.apply(other, false, MenuSources::default, window, cx)
            });
        });
        test.apply(DialogChange::Pressed {
            number,
            trigger_id: "t1".into(),
        });
        assert_eq!(test.title(), "Plan");

        test.click("interactive-dialog-submit");
        test.apply(DialogChange::Open(request(
            "t1",
            dialog(json!({"title": "Person"})),
        )));
        assert_eq!(test.title(), "Plan");
        test.apply(DialogChange::Answered {
            number,
            cancelled: false,
            answer: SubmitDialogResponse {
                errors: [("note".to_owned(), "Too short".to_owned())].into(),
                ..Default::default()
            },
        });
        assert_eq!(test.title(), "Person");
        test.cx.update(|window, cx| window.simulate_next_frame(cx));
        test.cx.simulate_keystrokes("escape");
        assert_eq!(test.title(), "Plan");
        test.shown(|shown, _| {
            assert_eq!(shown.waits, None);
            assert_eq!(shown.errors["note"], "Too short");
        });
    }

    /// The choices of a menu can come while another form is over it.
    #[gpui_kit::test]
    fn a_menu_under_a_form_gets_its_choices(cx: &mut gpui_kit::TestAppContext) {
        let plan = dialog(json!({"title": "Plan", "elements": [
            {"type": "select", "name": "who", "data_source": "dynamic",
             "data_source_url": "https://ci.example.com/people"},
            {"type": "action_button", "name": "add",
             "action_button": {"url": "https://ci.example.com/add"}},
        ]}));
        let (view, _, cx) = open(request("", plan), cx);
        let mut test = Test { view, cx };
        test.click("interactive-dialog-button-add");
        let number = test.shown(|shown, _| shown.number);
        test.apply(DialogChange::Pressed {
            number,
            trigger_id: "t1".into(),
        });
        test.apply(DialogChange::Open(request(
            "t1",
            dialog(json!({"title": "Person"})),
        )));
        test.apply(DialogChange::Options {
            number,
            field: "who".into(),
            query: String::new(),
            options: vec![("a".into(), "Ada".into())],
        });
        test.cx.update(|window, cx| window.simulate_next_frame(cx));
        test.cx.simulate_keystrokes("escape");
        assert_eq!(test.title(), "Plan");
        test.shown(|shown, cx| {
            let Control::Lookup(lookup) = &shown.fields[0].control else {
                panic!("a dynamic menu");
            };
            assert_eq!(lookup.state.read(cx).items().len(), 1);
        });
    }

    /// A form that comes again leaves the focus where the user is.
    #[gpui_kit::test]
    fn the_focus_stays_as_a_form_comes_again(cx: &mut gpui_kit::TestAppContext) {
        let plan = || {
            dialog(
                json!({"title": "Plan", "source_url": "https://ci.example.com/form",
                "elements": [
                    {"type": "text", "name": "first"},
                    {"type": "select", "name": "kind", "refresh": true,
                     "options": [{"text": "A", "value": "a"}, {"text": "B", "value": "b"}]},
                    {"type": "text", "name": "last"},
                ]}),
            )
        };
        let (view, sent, cx) = open(request("", plan()), cx);
        let mut test = Test { view, cx };
        let frame = |test: &mut Test| {
            test.cx.update(|window, cx| {
                window.draw(cx).clear(cx);
                window.simulate_next_frame(cx);
            });
        };
        frame(&mut test);
        test.cx.simulate_input("one");
        for key in ["tab", "enter", "down", "enter"] {
            test.cx.simulate_keystrokes(key);
            frame(&mut test);
        }
        assert_eq!(sent.borrow().len(), 1);
        let number = test.shown(|shown, _| shown.number);
        test.apply(DialogChange::Answered {
            number,
            cancelled: false,
            answer: SubmitDialogResponse {
                kind: "form".into(),
                form: Some(Box::new(plan())),
                ..Default::default()
            },
        });
        frame(&mut test);
        test.cx.simulate_keystrokes("tab");
        frame(&mut test);
        test.cx.simulate_input("X");
        test.shown(|shown, cx| {
            assert_eq!(shown.fields[0].submitted(cx), json!("one"));
            assert_eq!(shown.fields[2].submitted(cx), json!("X"));
        });
    }
}
