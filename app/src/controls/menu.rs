use std::rc::Rc;

use gpui::{
    Anchor, App, ClickEvent, ElementId, Entity, FocusHandle, IntoElement, ParentElement,
    RenderOnce, Role, SharedString, Styled, Window, anchored, deferred, div, prelude::*, px, rgb,
};

use super::{Pick, button::focus_target_with, icon, label, strong, tip};
use crate::{
    focus,
    motion::{self, Slide},
    shell::Back,
    theme,
};

struct MenuState {
    slide: Slide,
    button: FocusHandle,
    panel: FocusHandle,
    items: Vec<FocusHandle>,
}

impl MenuState {
    fn get(id: &SharedString, count: usize, window: &mut Window, cx: &mut App) -> Entity<Self> {
        let state = window.use_keyed_state(ElementId::Name(format!("{id} menu").into()), cx, |_, cx| Self {
            slide: Slide::closed(motion::PANEL),
            button: cx.focus_handle(),
            panel: cx.focus_handle(),
            items: Vec::new(),
        });
        state.update(cx, |state, cx| {
            while state.items.len() < count {
                state.items.push(cx.focus_handle());
            }
        });
        state
    }
}

fn close(state: &Entity<MenuState>, window: &mut Window, cx: &mut App) {
    let button = state.update(cx, |state, cx| {
        state.slide.set(false, cx);
        cx.notify();
        state.button.clone()
    });
    window.focus(&button, cx);
}

struct Entry {
    label: SharedString,
    icon: Option<char>,
    /// Whether it is the current choice of a drop-down list. A menu has none.
    checked: Option<bool>,
    disabled: bool,
    on_pick: Rc<dyn Fn(&mut Window, &mut App)>,
}

/// The list that opens below the button. It closes on a pick, Escape, B or a click elsewhere.
/// `strength` is less than 1 while it appears or goes.
fn panel(
    name: SharedString,
    title: bool,
    strength: f32,
    state: &Entity<MenuState>,
    entries: Vec<Entry>,
    cx: &App,
) -> impl IntoElement + use<> {
    let handles = state.read(cx);
    let (root, items, open) = (handles.panel.clone(), handles.items.clone(), handles.slide.is_open());
    let choices = entries.iter().any(|entry| entry.checked.is_some());
    let (list_role, item_role) = if choices { (Role::ListBox, Role::ListBoxOption) } else { (Role::Menu, Role::MenuItem) };
    let mut list = div()
        .id("menu")
        .role(list_role)
        .aria_label(name.clone())
        .track_focus(&root)
        .opacity(strength)
        .flex()
        .flex_col()
        .gap_2()
        .min_w(px(280.))
        .max_w(px(520.))
        .max_h(px(440.))
        .overflow_y_scroll()
        .p_4()
        .rounded(theme::RADIUS)
        .bg(rgb(theme::POPUP))
        .border_1()
        .border_color(theme::white(0.06))
        .shadow(theme::raised())
        .font(theme::text_font())
        .text_size(px(14.))
        .line_height(px(20.))
        .text_color(rgb(theme::TEXT))
        .when(open, |list| {
            let (back, away) = (state.clone(), state.clone());
            list.occlude()
                .child(focus::trap(&root))
                .on_action(move |_: &Back, window, cx| close(&back, window, cx))
                .on_mouse_down_out(move |_, window, cx| close(&away, window, cx))
        })
        .when(title, |list| list.child(strong(name).flex_none().px_2().pb_2().text_size(px(16.)).line_height(px(22.))));
    for (index, entry) in entries.into_iter().enumerate() {
        let state = state.clone();
        let on_pick = entry.on_pick;
        let item = div()
            .id(("menu item", index))
            .role(item_role)
            .aria_label(entry.label.clone())
            .when_some(entry.checked, |item, checked| item.aria_selected(checked))
            .flex()
            .flex_none()
            .items_center()
            .gap_3()
            .px_2()
            .h(px(32.))
            .rounded(px(4.))
            .children(entry.icon.map(icon))
            .child(div().flex_1().whitespace_nowrap().child(entry.label))
            .when(entry.checked == Some(true), |item| item.child(icon(icon::CHECK).text_size(px(14.))));
        list = list.child(if entry.disabled {
            item.opacity(0.4).into_any_element()
        } else if !open {
            item.into_any_element()
        } else {
            let item = item.cursor_pointer().hover(|style| style.bg(theme::white(0.08))).on_click(
                move |_: &ClickEvent, window, cx| {
                    close(&state, window, cx);
                    on_pick(window, cx);
                },
            );
            focus_target_with(item, &items[index]).into_any_element()
        });
    }
    div().absolute().left_0().top_full().child(
        deferred(
            anchored()
                .anchor(Anchor::TopLeft)
                .snap_to_window_with_margin(px(8.))
                .child(div().pt(px(6.)).child(list)),
        )
        .with_priority(2),
    )
}

/// Opens the list with focus on `start`, or on the first item that can be picked.
fn toggle(state: &Entity<MenuState>, start: Option<usize>, window: &mut Window, cx: &mut App) {
    let target = state.update(cx, |state, cx| {
        let open = !state.slide.is_open();
        state.slide.set(open, cx);
        cx.notify();
        if open { start.and_then(|i| state.items.get(i)).unwrap_or(&state.panel).clone() } else { state.button.clone() }
    });
    window.focus(&target, cx);
}

// ---- a button with a menu ----------------------------------------------------------

#[derive(IntoElement)]
pub struct MenuButton {
    id: SharedString,
    label: Option<SharedString>,
    name: SharedString,
    icon: Option<char>,
    large: bool,
    disabled: bool,
    entries: Vec<Entry>,
}

impl MenuButton {
    pub fn new(id: impl Into<SharedString>, name: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: None,
            name: name.into(),
            icon: None,
            large: false,
            disabled: false,
            entries: Vec::new(),
        }
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn icon(mut self, glyph: char) -> Self {
        self.icon = Some(glyph);
        self
    }

    pub fn large(mut self) -> Self {
        self.large = true;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn item(
        mut self,
        label: impl Into<SharedString>,
        glyph: char,
        enabled: bool,
        on_pick: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        self.entries.push(Entry {
            label: label.into(),
            icon: Some(glyph),
            checked: None,
            disabled: !enabled,
            on_pick: Rc::new(on_pick),
        });
        self
    }
}

impl RenderOnce for MenuButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = MenuState::get(&self.id, self.entries.len(), window, cx);
        let (strength, handle) = (state.read(cx).slide.draw(window), state.read(cx).button.clone());
        let shown = strength > 0. || state.read(cx).slide.is_open();
        let start = self.entries.iter().position(|entry| !entry.disabled);
        let icon_only = self.label.is_none();
        let mut button = super::Button::new(self.id.clone()).name(self.name.clone()).track(&handle).disabled(self.disabled);
        if let Some(label) = self.label {
            button = button.label(label);
        }
        if let Some(glyph) = self.icon {
            button = button.icon(glyph);
        }
        if !icon_only {
            button = button.trailing(icon::DOWN);
        }
        if self.large {
            button = button.large();
        }
        let toggle_state = state.clone();
        div()
            .relative()
            .flex_none()
            .child(button.on_click(move |_, window, cx| toggle(&toggle_state, start, window, cx)))
            .when(shown, |this| this.child(panel(self.name, false, strength, &state, self.entries, cx)))
    }
}

// ---- a drop-down list --------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    Field,
    /// As wide as its text.
    Pill,
    /// A round button with only an icon.
    Round,
}

#[derive(IntoElement)]
pub struct Select {
    id: SharedString,
    name: SharedString,
    /// Show the name above the field.
    header: bool,
    icon: Option<char>,
    shape: Shape,
    options: Vec<SharedString>,
    selected: Option<usize>,
    placeholder: SharedString,
    disabled: bool,
    on_select: Pick<usize>,
}

impl Select {
    pub fn new(
        id: impl Into<SharedString>,
        name: impl Into<SharedString>,
        options: impl IntoIterator<Item = impl Into<SharedString>>,
        selected: Option<usize>,
        on_select: impl Fn(usize, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            header: false,
            icon: None,
            shape: Shape::Field,
            options: options.into_iter().map(Into::into).collect(),
            selected,
            placeholder: SharedString::default(),
            disabled: false,
            on_select: Rc::new(on_select),
        }
    }

    pub fn header(mut self) -> Self {
        self.header = true;
        self
    }

    pub fn pill(mut self, glyph: char) -> Self {
        self.shape = Shape::Pill;
        self.icon = Some(glyph);
        self
    }

    pub fn round(mut self, glyph: char) -> Self {
        self.shape = Shape::Round;
        self.icon = Some(glyph);
        self
    }

    pub fn placeholder(mut self, text: impl Into<SharedString>) -> Self {
        self.placeholder = text.into();
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl RenderOnce for Select {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = MenuState::get(&self.id, self.options.len(), window, cx);
        let (slide, handle) = (state.read(cx).slide, state.read(cx).button.clone());
        let (open, shape) = (slide.is_open(), self.shape);
        // A list of values is there at once; only the panel of a round button fades.
        let strength = match shape {
            Shape::Round => slide.draw(window),
            _ => if open { 1. } else { 0. },
        };
        let value = self.selected.and_then(|i| self.options.get(i).cloned());
        let selected = self.selected;
        let (fill, hover, text) = match open {
            true => (theme::CONTROL_OPEN, theme::CONTROL_OPEN, theme::TEXT_DARK),
            false => (theme::CONTROL, theme::CONTROL_HOVER, theme::TEXT),
        };
        let quiet = if open { theme::TEXT_DARK } else { theme::TEXT_MUTED };
        let field = div()
            .id(ElementId::Name(self.id.clone()))
            .role(Role::ComboBox)
            .aria_label(self.name.clone())
            .aria_value(value.clone().unwrap_or(self.placeholder.clone()))
            .aria_expanded(open)
            .flex()
            .items_center()
            .gap_2()
            .h(px(40.))
            .border_1()
            .border_color(rgb(theme::CONTROL_BORDER))
            .bg(rgb(fill))
            .text_color(rgb(text))
            .map(|field| match shape {
                Shape::Field => field.px_4().rounded(theme::RADIUS),
                Shape::Pill => field.px_3().min_w(px(150.)).rounded_full(),
                Shape::Round => field.w(px(40.)).justify_center().rounded_full(),
            })
            .children(self.icon.map(icon))
            .when(shape != Shape::Round, |field| {
                let text = div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .when(value.is_none(), |text| text.text_color(rgb(quiet)))
                    .child(value.unwrap_or(self.placeholder));
                field.child(text).child(icon(if open { icon::UP } else { icon::DOWN }))
            })
            .when(shape == Shape::Round, |field| {
                // A dot says that something else than the first choice is in effect.
                let dot = div().absolute().top_0().right_0().size(px(10.)).rounded_full().bg(rgb(theme::GREEN_BORDER));
                field.when(selected != Some(0), |field| field.child(dot)).when(!open, |field| field.tooltip(tip(self.name.clone())))
            });
        let field = if self.disabled {
            field.opacity(0.55).into_any_element()
        } else {
            let state = state.clone();
            let field = field
                .cursor_pointer()
                .hover(move |style| style.bg(rgb(hover)))
                .on_click(move |_: &ClickEvent, window, cx| toggle(&state, selected.or(Some(0)), window, cx));
            focus_target_with(field, &handle).into_any_element()
        };
        let on_select = self.on_select;
        let entries = self
            .options
            .into_iter()
            .enumerate()
            .map(|(index, label)| {
                let on_select = on_select.clone();
                Entry {
                    label,
                    icon: None,
                    checked: Some(Some(index) == selected),
                    disabled: false,
                    on_pick: Rc::new(move |window, cx| on_select(index, window, cx)),
                }
            })
            .collect();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .when(shape == Shape::Field, |this| this.flex_1().min_w_0())
            .when(self.header, |this| this.child(label(self.name.clone()).text_size(px(16.)).line_height(px(24.))))
            .child(div().relative().child(field).when(strength > 0. || open, |this| {
                this.child(panel(self.name, shape != Shape::Field, strength, &state, entries, cx))
            }))
    }
}
