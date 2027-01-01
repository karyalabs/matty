//! The dialog that asks before an action: a title, one line, Cancel and the
//! action.

use gpui_kit::base::AlertDialog;
use gpui_kit::{AnyElement, App, Context, ElementId, ParentElement as _, SharedString, Window};

use crate::style::{actions_row, id};
use crate::t;
use crate::ui::{
    alert_dialog::{alert_dialog_action, alert_dialog_cancel, alert_dialog_with},
    button::ButtonVariant,
    dialog::{DialogHandle, dialog_description, dialog_popup, dialog_title},
    theme::UiTheme,
};

/// What a confirmation says.
#[derive(Default)]
pub(crate) struct Confirm {
    /// Scopes the ids of its parts: `{id}.popup`, `.title`, `.description`,
    /// `.cancel` and `.confirm`.
    pub id: SharedString,
    /// The dialog's own id, where it is not `id`.
    pub host: Option<SharedString>,
    /// Its accessible name, where that is not the title.
    pub name: Option<SharedString>,
    pub title: SharedString,
    pub detail: SharedString,
    /// The way out's label, where it is not "Cancel". An empty one leaves
    /// only the action.
    pub cancel: Option<SharedString>,
    pub action: SharedString,
    /// The action's id, where it is not `{id}.confirm`.
    pub action_id: Option<&'static str>,
    pub destructive: bool,
    /// Drawn between the detail and the buttons.
    pub body: Option<AnyElement>,
    /// A button between Cancel and the action.
    pub other: Option<AnyElement>,
}

impl Confirm {
    /// The dialog, built only while `handle` is open. Keep it mounted while
    /// closed, and say what the action does with `on_ok`.
    pub fn show(self, handle: &DialogHandle, window: &mut Window, cx: &mut App) -> AlertDialog {
        let host = self.host.clone().unwrap_or_else(|| self.id.clone());
        let build = move |_: &mut Window, cx: &mut App| {
            let part = |part: &str| id!("{}.{part}", self.id);
            let variant = if self.destructive {
                ButtonVariant::Destructive
            } else {
                ButtonVariant::Default
            };
            let action_id = self
                .action_id
                .map_or_else(|| part("confirm"), ElementId::from);
            let cancel = self.cancel.unwrap_or_else(|| t!("word-cancel"));
            let name = self.name.unwrap_or_else(|| self.title.clone());
            dialog_popup(part("popup"), name, cx)
                .child(dialog_title(part("title"), cx).child(self.title))
                .children(
                    (!self.detail.is_empty())
                        .then(|| dialog_description(part("description"), cx).child(self.detail)),
                )
                .children(self.body)
                .child(
                    actions_row(UiTheme::read(cx))
                        .children(
                            (!cancel.is_empty())
                                .then(|| alert_dialog_cancel(part("cancel")).label(cancel)),
                        )
                        .children(self.other)
                        .child(
                            alert_dialog_action(action_id)
                                .variant(variant)
                                .label(self.action),
                        ),
                )
        };
        alert_dialog_with(ElementId::Name(host), handle, build, window, cx)
    }

    /// [`Self::show`] whose action runs `act` on the view that draws it.
    pub fn ask<V: 'static>(
        self,
        handle: &DialogHandle,
        window: &mut Window,
        cx: &mut Context<V>,
        act: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static,
    ) -> AlertDialog {
        let view = cx.weak_entity();
        self.show(handle, window, cx).on_ok(move |_, window, cx| {
            view.update(cx, |this, cx| act(this, window, cx)).ok();
            true
        })
    }
}
