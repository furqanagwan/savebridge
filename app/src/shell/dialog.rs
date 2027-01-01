//! The dialog that shows what is about to happen and asks to go on.

use futures::channel::oneshot;
use gpui::{
    AsyncWindowContext, Context, Div, FocusHandle, IntoElement, ParentElement, Pixels, Role, SharedString, Styled,
    Window, WindowControlArea, div, prelude::*, px, rgb,
};

use super::{Shell, later};
use crate::{
    controls::{Button, Scroller, chip, icon, label, mono, soft, strong, subheading},
    focus,
    services::models::{Change, Changes},
    theme::{self, icon},
};

/// Something to read and agree to before it happens.
pub struct Question {
    pub title: SharedString,
    pub body: Body,
    pub note: SharedString,
    pub confirm: SharedString,
    pub cancel: SharedString,
}

pub enum Body {
    /// Text from the converter, as it is.
    Report(SharedString),
    /// The saves that a write would add or replace.
    Changes(Changes),
}

pub(super) struct Asked {
    question: Question,
    answer: Option<oneshot::Sender<bool>>,
    scroller: Scroller,
    focus: FocusHandle,
    cancel: FocusHandle,
    /// Gets focus back when the dialog closes.
    before: Option<FocusHandle>,
}

/// Shows a dialog. False when the user cancels or closes it.
pub async fn ask(question: Question, cx: &mut AsyncWindowContext) -> bool {
    let (answer, result) = oneshot::channel();
    let shown = cx.update(|window, cx| {
        later(window, cx, move |shell, window, cx| shell.show(question, answer, window, cx));
    });
    shown.is_ok() && result.await.unwrap_or(false)
}

impl Shell {
    fn show(&mut self, question: Question, answer: oneshot::Sender<bool>, window: &mut Window, cx: &mut Context<Self>) {
        let asked = Asked {
            question,
            answer: Some(answer),
            scroller: Scroller::new(cx),
            focus: cx.focus_handle(),
            cancel: cx.focus_handle(),
            before: window.focused(cx),
        };
        window.focus(&asked.cancel, cx);
        self.asked = Some(asked);
        cx.notify();
    }

    pub(super) fn answer(&mut self, yes: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut asked) = self.asked.take() else { return };
        if let Some(answer) = asked.answer.take() {
            answer.send(yes).ok();
        }
        window.focus(&asked.before.unwrap_or(self.focus.clone()), cx);
        cx.notify();
    }

    pub(super) fn dialog(&self, asked: &Asked, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let question = &asked.question;
        let buttons = div()
            .flex()
            .flex_none()
            .justify_end()
            .gap_3()
            .px_8()
            .pb_6()
            .pt_4()
            .child(
                Button::new("dialog cancel")
                    .label(question.cancel.clone())
                    .track(&asked.cancel)
                    .on_click(cx.listener(|shell, _, window, cx| shell.answer(false, window, cx))),
            )
            .child(
                Button::new("dialog confirm")
                    .label(question.confirm.clone())
                    .primary()
                    .on_click(cx.listener(|shell, _, window, cx| shell.answer(true, window, cx))),
            );
        let body = match &question.body {
            Body::Report(text) => mono(text.clone()),
            Body::Changes(changes) => table(changes),
        };
        let mut notes: Vec<Div> = Vec::new();
        if let Body::Changes(changes) = &question.body {
            notes.extend(changes.warnings.iter().map(|warning| note(icon::WARNING, theme::WARNING, warning.clone())));
            notes.extend(changes.older().map(|text| note(icon::WARNING, theme::WARNING, text)));
            notes.extend(changes.next.iter().map(|text| note(icon::INFO, theme::INFO, text.clone())));
        }
        if !question.note.is_empty() {
            notes.push(note(icon::INFO, theme::INFO, question.note.clone()));
        }
        let panel = div()
            .id("dialog")
            .role(Role::Dialog)
            .aria_label(question.title.clone())
            .track_focus(&asked.focus)
            .flex()
            .flex_col()
            .w(px(920.))
            .max_w_full()
            .max_h_full()
            .rounded(theme::RADIUS_LARGE)
            .bg(rgb(theme::PANEL))
            .border_1()
            .border_color(theme::white(0.08))
            .shadow(theme::raised())
            .child(focus::trap(&asked.focus))
            .child(div().flex_none().px_8().pt_6().pb_3().child(subheading(question.title.clone())))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_auto()
                    .min_h_0()
                    .max_h(px(480.))
                    .child(asked.scroller.show("dialog text", div().px_8().pb_2().child(body))),
            )
            .child(div().flex().flex_col().flex_none().gap_2().px_8().pt_4().children(notes))
            .child(buttons);
        div()
            .absolute()
            .inset_0()
            .bg(theme::scrim())
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .p_8()
            .pt(theme::TITLE_BAR + px(16.))
            .child(div().absolute().top_0().left_0().right_0().h(theme::TITLE_BAR).window_control_area(WindowControlArea::Drag))
            .child(panel)
    }
}

fn note(glyph: char, color: u32, text: impl Into<SharedString>) -> Div {
    div().flex().gap_3().child(icon(glyph).text_color(rgb(color))).child(soft(text).flex_1().min_w_0())
}

/// Every save that a write touches: what comes in, and what is there now.
fn table(changes: &Changes) -> Div {
    const KEY: Pixels = px(250.);
    let line = || div().flex().gap_4().py(px(9.));
    let cell = || div().flex_1().min_w_0();
    let row = |change: &Change| {
        let now = match &change.replaces {
            None => cell().child(soft("—")),
            Some(text) if change.older => {
                cell().flex().items_start().gap_2().child(label(text.clone())).child(chip("Newer", theme::AMBER))
            }
            Some(text) => cell().child(soft(text.clone())),
        };
        line()
            .border_t_1()
            .border_color(theme::white(0.07))
            .child(mono(change.key.clone()).flex_none().w(KEY).truncate())
            .child(cell().child(label(change.text.clone())))
            .child(now)
    };
    div()
        .flex()
        .flex_col()
        .children(changes.target.as_ref().map(|target| soft(target.describe(changes.saves.len())).pb_3()))
        .child(
            line()
                .child(strong("Save").flex_none().w(KEY))
                .child(strong("Comes in").flex_1())
                .child(strong("There now").flex_1()),
        )
        .children(changes.saves.iter().map(row))
}
