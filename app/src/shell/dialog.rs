//! The dialog that shows what is about to happen and asks to go on.

use futures::channel::oneshot;
use gpui::{
    AsyncWindowContext, Context, Div, FocusHandle, ParentElement, Pixels, Role, SharedString, Styled, Window,
    WindowControlArea, div, prelude::*, px, rgb,
};

use super::{Shell, later};
use crate::{
    controls::{Button, Scroller, chip, icon, label, mono, soft, strong, subheading},
    focus,
    motion::{self, Slide},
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
    slide: Slide,
    answer: Option<oneshot::Sender<bool>>,
    scroller: Scroller,
    focus: FocusHandle,
    cancel: FocusHandle,
    /// Gets focus back when the dialog closes.
    before: Option<FocusHandle>,
}

impl Asked {
    /// How much of it is to be seen: less than 1 while it appears or goes.
    pub(super) fn strength(&self, window: &Window) -> f32 {
        self.slide.draw(window)
    }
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
        let mut slide = Slide::closed(motion::PANEL);
        slide.set(true, cx);
        let asked = Asked {
            question,
            slide,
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

    /// Whether a dialog waits for an answer.
    pub(super) fn asking(&self) -> bool {
        self.asked.as_ref().is_some_and(|asked| asked.slide.is_open())
    }

    pub(super) fn answer(&mut self, yes: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(asked) = self.asked.as_mut() else { return };
        // The answer is given once, also if the button is pressed again while the dialog goes.
        let Some(answer) = asked.answer.take() else { return };
        answer.send(yes).ok();
        asked.slide.set(false, cx);
        window.focus(&asked.before.take().unwrap_or(self.focus.clone()), cx);
        cx.notify();
    }

    pub(super) fn dialog(&self, asked: &Asked, shown: f32, cx: &mut Context<Self>) -> Div {
        let question = &asked.question;
        let open = asked.slide.is_open();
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
            .when(open, |panel| panel.child(focus::trap(&asked.focus)))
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
        let over = div()
            .absolute()
            .inset_0()
            .opacity(shown)
            .bg(theme::scrim())
            .flex()
            .items_center()
            .justify_center()
            .p_8()
            .pt(theme::TITLE_BAR + px(16.));
        match open {
            true => over
                .occlude()
                .child(div().absolute().top_0().left_0().right_0().h(theme::TITLE_BAR).window_control_area(WindowControlArea::Drag))
                .child(panel),
            false => over.child(focus::silent(panel)),
        }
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
            Some(_) if change.same => cell().child(soft("The same save")),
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
