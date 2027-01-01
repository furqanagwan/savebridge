//! The pages, and what several of them share.

pub mod backups;
pub mod community;
pub mod game;
mod games;
pub mod home;
pub mod library;
pub mod profile;
pub mod settings;

use std::sync::Arc;

use gpui::{
    App, AppContext, Context, Div, IntoElement, ParentElement, Pixels, Render, SharedString, Styled, Task, Window, div,
    linear_color_stop, linear_gradient, prelude::*, px, rgb,
};

use crate::{
    controls::{Scroller, body, heading, label},
    shell::{page_left, page_margin},
    theme,
};

pub trait Page: Render {
    /// F5, or Y on a controller.
    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>);
}

/// A page that scrolls between the title bar and the bottom of the window.
/// `top` is where its content starts in the window.
pub fn frame(scroller: &Scroller, top: Pixels, content: Div, cx: &App) -> Div {
    let content =
        content.flex().flex_col().pl(page_left(cx)).pr(page_margin(cx)).pt(top - theme::TITLE_BAR).pb(px(80.));
    // What scrolls up fades out before it reaches the title bar.
    let strength = (scroller.scrolled() / px(120.)).clamp(0., 1.);
    let fade = linear_gradient(
        180.,
        linear_color_stop(theme::background(1.), 0.),
        linear_color_stop(theme::background(0.), 1.),
    );
    div()
        .relative()
        .size_full()
        .pt(theme::TITLE_BAR)
        .child(scroller.show("page", content))
        .when(strength > 0., |page| {
            page.child(
                div().absolute().top(theme::TITLE_BAR).left_0().right(px(10.)).h(px(140.)).bg(fade).opacity(strength),
            )
        })
}

/// What a page is about, with what can be done there at the end.
#[track_caller]
fn intro(title: &'static str, text: &'static str, action: impl IntoElement) -> Div {
    div()
        .flex()
        .items_end()
        .justify_between()
        .gap_8()
        .child(div().flex().flex_col().gap_2().min_w_0().max_w(px(760.)).child(heading(title)).child(body(text)))
        .child(div().flex_none().child(action))
}

/// Text in the middle of an empty list, with what to do about it.
#[track_caller]
pub fn empty(text: impl Into<SharedString>) -> Div {
    label(text).py_12().text_size(px(16.)).line_height(px(24.)).text_center().text_color(rgb(theme::TEXT_SOFT))
}

// ---- things that take a while ---------------------------------------------------------

/// What the converter or Xbox Live was asked for. The last answer stays while a new one is on its way.
pub struct Loaded<T> {
    pub value: Option<Arc<T>>,
    pub error: Option<SharedString>,
    task: Option<Task<()>>,
}

impl<T> Default for Loaded<T> {
    fn default() -> Self {
        Self { value: None, error: None, task: None }
    }
}

impl<T: Send + Sync + 'static> Loaded<T> {
    pub fn busy(&self) -> bool {
        self.task.is_some()
    }

    /// Does `work` in the background and keeps the answer in the page's `field`.
    pub fn load<P: 'static>(
        page: &mut P,
        field: fn(&mut P) -> &mut Self,
        work: impl FnOnce() -> anyhow::Result<T> + Send + 'static,
        cx: &mut Context<P>,
    ) {
        let work = cx.background_spawn(async move { work() });
        let task = cx.spawn(async move |page, cx| {
            let result = work.await;
            page.update(cx, |page, cx| {
                let this = field(page);
                match result {
                    Ok(value) => this.value = Some(Arc::new(value)),
                    Err(e) => this.error = Some(format!("{e:#}").into()),
                }
                this.task = None;
                cx.notify();
            })
            .ok();
        });
        let this = field(page);
        this.error = None;
        // An older request is dropped with its task, so it can't answer last.
        this.task = Some(task);
        cx.notify();
    }
}
