//! The app's own controls, in the style of the Xbox app for Windows.

mod art;
mod button;
mod menu;
mod scroller;
mod text_input;

pub use art::art;
pub use button::{Button, focus_target};
pub use menu::{MenuButton, Select};
pub use scroller::Scroller;
pub use text_input::{InputEvent, TextInput, bind_keys as bind_input_keys};

use std::{collections::HashMap, panic::Location, rc::Rc, time::Duration};

use gpui::{
    Animation, AnimationExt, AnyElement, AnyView, App, ClickEvent, Context, Div, ElementId, FontWeight, Global,
    GlobalElementId, IntoElement, ParentElement, RenderOnce, Role, SharedString, Stateful, Styled, Text, Toggled, Window, div,
    linear_color_stop, linear_gradient, prelude::*, pulsating_between, px, relative, rgb,
};

use crate::theme::{self, icon};

type Pick<T> = Rc<dyn Fn(T, &mut Window, &mut App)>;

// ---- text --------------------------------------------------------------------------

/// Text that screen readers can read, which plain strings in GPUI are not.
#[track_caller]
pub fn label(content: impl Into<SharedString>) -> Div {
    div().child(Words { place: Location::caller(), content: content.into() })
}

/// The text of a label. Screen readers know it by an ID that nothing else may have:
/// where it is written in the code, what it says, and which one it is of those that
/// are the same in both, such as the two dates in a row of saves.
#[derive(IntoElement)]
struct Words {
    place: &'static Location<'static>,
    content: SharedString,
}

/// How often each label was used since the frame began.
#[derive(Default)]
struct Used(HashMap<GlobalElementId, usize>);

impl Global for Used {}

/// Call this before anything in a frame is drawn.
pub fn begin_frame(cx: &mut App) {
    cx.default_global::<Used>().0.clear();
}

impl RenderOnce for Words {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        if self.content.is_empty() {
            return Text::new_inaccessible(self.content);
        }
        let id = ElementId::from((ElementId::CodeLocation(*self.place), self.content.clone()));
        let number = window.with_global_id(id.clone(), |id, _| {
            let used = cx.default_global::<Used>().0.entry(id.clone()).or_default();
            *used += 1;
            *used
        });
        Text::new((id, SharedString::from(number.to_string())).into(), self.content)
    }
}

/// Smaller and quieter than body text.
#[track_caller]
pub fn caption(content: impl Into<SharedString>) -> Div {
    label(content).text_size(px(12.)).line_height(px(17.)).text_color(rgb(theme::TEXT_MUTED))
}

#[track_caller]
pub fn soft(content: impl Into<SharedString>) -> Div {
    label(content).text_color(rgb(theme::TEXT_SOFT))
}

#[track_caller]
pub fn strong(content: impl Into<SharedString>) -> Div {
    label(content).font_weight(FontWeight::SEMIBOLD)
}

/// File names, paths and the converter's own output.
#[track_caller]
pub fn mono(content: impl Into<SharedString>) -> Div {
    label(content).font(theme::mono_font()).text_size(px(12.)).line_height(px(18.))
}

fn title(content: SharedString, level: usize) -> Stateful<Div> {
    div()
        .id(ElementId::Name(format!("title {content}").into()))
        .role(Role::Heading)
        .aria_level(level)
        .aria_label(content.clone())
        .font(theme::display_font())
        .child(content)
}

pub fn heading(content: impl Into<SharedString>) -> Stateful<Div> {
    title(content.into(), 1).text_size(px(28.)).line_height(px(36.))
}

pub fn subheading(content: impl Into<SharedString>) -> Stateful<Div> {
    title(content.into(), 2).text_size(px(20.)).line_height(px(28.))
}

pub fn icon(glyph: char) -> Div {
    div().flex_none().font(theme::icon_font()).text_size(px(16.)).line_height(px(20.)).child(glyph.to_string())
}

// ---- surfaces ----------------------------------------------------------------------

/// A raised panel, such as a card with details.
pub fn panel() -> Div {
    div()
        .flex()
        .flex_col()
        .rounded(theme::RADIUS_LARGE)
        .bg(rgb(theme::PANEL))
        .border_1()
        .border_color(theme::white(0.05))
}

/// One line in a list, like a setting or a backup.
pub fn row() -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap_4()
        .px_5()
        .py_3()
        .min_h(px(70.))
        .rounded(theme::RADIUS)
        .bg(rgb(theme::ROW))
}

#[track_caller]
pub fn chip(content: impl Into<SharedString>, color: u32) -> Div {
    label(content)
        .flex_none()
        .px_2()
        .py(px(1.))
        .rounded(px(5.))
        .bg(rgb(color))
        .text_size(px(11.))
        .line_height(px(16.))
        .font_weight(FontWeight::SEMIBOLD)
}

/// A thin bar that fills up, for achievements.
pub fn progress(fraction: f32) -> Div {
    let done = div().h_full().rounded_full().bg(rgb(theme::GREEN_BORDER)).w(relative(fraction.clamp(0., 1.)));
    div().h(px(4.)).w_full().rounded_full().bg(theme::white(0.12)).child(done)
}

/// Shows that something is being loaded or done.
#[track_caller]
pub fn busy(content: impl Into<SharedString>) -> impl IntoElement {
    soft(content).with_animation(
        "busy",
        Animation::new(Duration::from_millis(1400)).repeat().with_easing(pulsating_between(0.4, 1.)),
        |element, amount| element.opacity(amount),
    )
}

pub fn dock_background() -> gpui::Background {
    linear_gradient(180., linear_color_stop(rgb(theme::DOCK_TOP), 0.), linear_color_stop(rgb(theme::DOCK_BOTTOM), 1.))
}

struct Tip(SharedString);

impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let bubble = div()
            .px_3()
            .py_2()
            .max_w(px(360.))
            .rounded(px(6.))
            .bg(rgb(0x1b1d20))
            .border_1()
            .border_color(theme::white(0.06))
            .font(theme::text_font())
            .text_size(px(14.))
            .line_height(px(20.))
            .text_color(rgb(theme::TEXT));
        div().pl_2().pt_2().child(bubble.child(self.0.clone()))
    }
}

pub fn tip(content: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let content = content.into();
    move |_, cx| cx.new(|_| Tip(content.clone())).into()
}

// ---- tabs --------------------------------------------------------------------------

/// A pill with tabs in it, as on the Xbox app's Library page.
#[derive(IntoElement)]
pub struct Tabs {
    /// What the tabs choose between, for screen readers. It's also their ID.
    name: SharedString,
    items: Vec<SharedString>,
    selected: usize,
    on_select: Pick<usize>,
}

impl Tabs {
    pub fn new(
        name: impl Into<SharedString>,
        items: impl IntoIterator<Item = impl Into<SharedString>>,
        selected: usize,
        on_select: impl Fn(usize, &mut Window, &mut App) + 'static,
    ) -> Self {
        let items = items.into_iter().map(Into::into).collect();
        Self { name: name.into(), items, selected, on_select: Rc::new(on_select) }
    }
}

impl RenderOnce for Tabs {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let mut strip = div()
            .id(ElementId::Name(self.name.clone()))
            .role(Role::TabList)
            .aria_label(self.name.clone())
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .h(px(48.))
            .px(px(7.))
            .rounded_full()
            .bg(theme::white(0.05))
            .border_1()
            .border_color(theme::white(0.05));
        for (index, item) in self.items.into_iter().enumerate() {
            let selected = index == self.selected;
            let on_select = self.on_select.clone();
            let tab = div()
                .id(ElementId::NamedInteger(self.name.clone(), index as u64))
                .role(Role::Tab)
                .aria_label(item.clone())
                .aria_selected(selected)
                .flex()
                .items_center()
                .h(px(34.))
                .px_4()
                .rounded_full()
                .cursor_pointer()
                .whitespace_nowrap()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(if selected { theme::TEXT } else { theme::TEXT_SOFT }))
                .map(|tab| match selected {
                    true => tab.bg(theme::white(0.1)),
                    false => tab.hover(|style| style.bg(theme::white(0.05)).text_color(rgb(theme::TEXT))),
                })
                .child(item)
                .on_click(move |_: &ClickEvent, window, cx| on_select(index, window, cx));
            strip = strip.child(focus_target(tab, (self.name.clone(), index), window, cx));
        }
        strip
    }
}

// ---- switches ----------------------------------------------------------------------

#[derive(IntoElement)]
pub struct Switch {
    id: SharedString,
    name: SharedString,
    on: bool,
    on_change: Pick<bool>,
}

impl Switch {
    pub fn new(
        id: impl Into<SharedString>,
        name: impl Into<SharedString>,
        on: bool,
        on_change: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self { id: id.into(), name: name.into(), on, on_change: Rc::new(on_change) }
    }
}

impl RenderOnce for Switch {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let on = self.on;
        let on_change = self.on_change;
        let track = div()
            .id(ElementId::Name(self.id.clone()))
            .role(Role::Switch)
            .aria_label(self.name)
            .aria_toggled(if on { Toggled::True } else { Toggled::False })
            .flex()
            .flex_none()
            .items_center()
            .w(px(44.))
            .h(px(24.))
            .p(px(3.))
            .rounded_full()
            .cursor_pointer()
            .border_1()
            .border_color(if on { rgb(theme::GREEN_BORDER).into() } else { theme::white(0.4) })
            .when(on, |track| track.bg(rgb(theme::GREEN)).justify_end())
            .child(div().size(px(16.)).rounded_full().bg(theme::white(if on { 1. } else { 0.75 })))
            .on_click(move |_: &ClickEvent, window, cx| on_change(!on, window, cx));
        focus_target(track, self.id, window, cx)
    }
}

/// The box at the start of a row that can be picked. The row itself takes the click.
pub fn check_box(checked: bool) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(20.))
        .rounded(px(4.))
        .border_1()
        .border_color(if checked { rgb(theme::GREEN_BORDER).into() } else { theme::white(0.45) })
        .when(checked, |mark| mark.bg(rgb(theme::GREEN)).child(icon(icon::CHECK).text_size(px(12.))))
}

// ---- messages ----------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Severity {
    Info,
    Success,
    Warning,
    Error,
}

/// A message about something that happened or needs attention.
#[derive(Clone, Debug)]
pub struct Notice {
    pub severity: Severity,
    pub title: SharedString,
    pub message: SharedString,
}

impl Notice {
    pub fn new(severity: Severity, title: impl Into<SharedString>, message: impl Into<SharedString>) -> Self {
        Self { severity, title: title.into(), message: message.into() }
    }

    pub fn error(title: impl Into<SharedString>, message: impl ToString) -> Self {
        Self::new(Severity::Error, title, message.to_string())
    }
}

#[derive(IntoElement)]
pub struct NoticeBar {
    id: SharedString,
    notice: Notice,
    action: Option<Button>,
    on_close: Option<Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>>,
}

impl NoticeBar {
    pub fn new(id: impl Into<SharedString>, notice: Notice) -> Self {
        Self { id: id.into(), notice, action: None, on_close: None }
    }

    /// A button for what the user probably wants to do next.
    pub fn action(
        mut self,
        label: impl Into<SharedString>,
        act: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.action = Some(Button::new(format!("{} action", self.id)).label(label).small().on_click(act));
        self
    }

    pub fn on_close(mut self, close: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Box::new(close));
        self
    }
}

impl RenderOnce for NoticeBar {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (glyph, color) = match self.notice.severity {
            Severity::Info => (icon::INFO, theme::INFO),
            Severity::Success => (icon::CHECK, theme::GREEN_TEXT),
            Severity::Warning => (icon::WARNING, theme::WARNING),
            Severity::Error => (icon::ERROR, theme::ERROR),
        };
        let Notice { title, message, .. } = self.notice;
        div()
            .id(ElementId::Name(self.id.clone()))
            .role(Role::Status)
            .flex()
            .flex_none()
            .items_start()
            .gap_3()
            .px_4()
            .py_3()
            .rounded(theme::RADIUS)
            .bg(rgb(theme::ROW))
            .border_1()
            .border_color(theme::white(0.05))
            .child(icon(glyph).text_color(rgb(color)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .when(!title.is_empty(), |body| body.child(strong(title)))
                    .when(!message.is_empty(), |body| body.child(soft(message))),
            )
            .children(self.action)
            .children(self.on_close.map(|close| {
                Button::new(format!("{} close", self.id)).icon(icon::CLOSE).name("Dismiss").quiet().small().on_click(close)
            }))
    }
}

// ---- expanders ---------------------------------------------------------------------

/// A header that shows or hides what is under it.
#[derive(IntoElement)]
pub struct Expander {
    title: SharedString,
    body: AnyElement,
}

impl Expander {
    pub fn new(title: impl Into<SharedString>, body: impl IntoElement) -> Self {
        Self { title: title.into(), body: body.into_any_element() }
    }
}

impl RenderOnce for Expander {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = ElementId::Name(format!("expander {}", self.title).into());
        let open = window.use_keyed_state(id.clone(), cx, |_, _| false);
        let is_open = *open.read(cx);
        let header = div()
            .id(id.clone())
            .role(Role::Button)
            .aria_label(self.title.clone())
            .aria_expanded(is_open)
            .flex()
            .items_center()
            .justify_between()
            .h(px(52.))
            .px_5()
            .rounded(theme::RADIUS)
            .cursor_pointer()
            .hover(|style| style.bg(theme::white(0.03)))
            .font_weight(FontWeight::SEMIBOLD)
            .child(self.title)
            .child(icon(if is_open { icon::UP } else { icon::DOWN }).text_size(px(12.)))
            .on_click(move |_: &ClickEvent, _, cx| {
                open.update(cx, |open, cx| {
                    *open = !*open;
                    cx.notify();
                })
            });
        div()
            .flex()
            .flex_col()
            .flex_none()
            .rounded(theme::RADIUS)
            .bg(rgb(theme::ROW))
            .child(focus_target(header, id, window, cx))
            .when(is_open, |this| this.child(div().px_5().pb_5().pt_1().child(self.body)))
    }
}
