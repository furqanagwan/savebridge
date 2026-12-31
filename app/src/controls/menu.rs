use std::rc::Rc;

use gpui::{
    Anchor, App, ClickEvent, ElementId, Entity, FocusHandle, FontWeight, IntoElement, ParentElement,
    RenderOnce, Role, SharedString, Styled, Window, anchored, deferred, div, prelude::*, px, rgb,
};

use super::{Pick, button::focus_target_with, icon, strong};
use crate::{
    focus,
    shell::Back,
    theme,
};

struct MenuState {
    open: bool,
    button: FocusHandle,
    panel: FocusHandle,
    items: Vec<FocusHandle>,
}

impl MenuState {
    fn get(id: &SharedString, count: usize, window: &mut Window, cx: &mut App) -> Entity<Self> {
        let state = window.use_keyed_state(ElementId::Name(format!("{id} menu").into()), cx, |_, cx| Self {
            open: false,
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
        state.open = false;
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
fn panel(name: SharedString, state: &Entity<MenuState>, entries: Vec<Entry>, cx: &App) -> impl IntoElement + use<> {
    let handles = state.read(cx);
    let (root, items) = (handles.panel.clone(), handles.items.clone());
    let choices = entries.iter().any(|entry| entry.checked.is_some());
    let (list_role, item_role) = if choices { (Role::ListBox, Role::ListBoxOption) } else { (Role::Menu, Role::MenuItem) };
    let mut list = div()
        .id("menu")
        .role(list_role)
        .aria_label(name)
        .track_focus(&root)
        .occlude()
        .flex()
        .flex_col()
        .gap(px(2.))
        .min_w(px(220.))
        .max_w(px(520.))
        .max_h(px(420.))
        .overflow_y_scroll()
        .p(px(6.))
        .rounded(px(12.))
        .bg(rgb(theme::ROW))
        .border_1()
        .border_color(theme::white(0.1))
        .shadow(theme::raised())
        .font(theme::text_font())
        .text_size(px(14.))
        .line_height(px(20.))
        .text_color(rgb(theme::TEXT))
        .child(focus::trap(&root))
        .on_action({
            let state = state.clone();
            move |_: &Back, window, cx| close(&state, window, cx)
        })
        .on_mouse_down_out({
            let state = state.clone();
            move |_, window, cx| close(&state, window, cx)
        });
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
            .px_3()
            .py_2()
            .rounded(px(7.))
            .children(entry.icon.map(icon))
            .child(div().flex_1().child(entry.label))
            .when(entry.checked == Some(true), |item| item.child(icon(icon::CHECK).text_size(px(14.))));
        list = list.child(if entry.disabled {
            item.opacity(0.4).into_any_element()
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
        state.open = !state.open;
        cx.notify();
        if state.open { start.and_then(|i| state.items.get(i)).unwrap_or(&state.panel).clone() } else { state.button.clone() }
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
        let (open, handle) = (state.read(cx).open, state.read(cx).button.clone());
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
            .when(open, |this| this.child(panel(self.name, &state, self.entries, cx)))
    }
}

// ---- a drop-down list --------------------------------------------------------------

#[derive(IntoElement)]
pub struct Select {
    id: SharedString,
    name: SharedString,
    /// Show the name above the field.
    header: bool,
    icon: Option<char>,
    pill: bool,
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
            pill: false,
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
        self.pill = true;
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
        let (open, handle) = (state.read(cx).open, state.read(cx).button.clone());
        let value = self.selected.and_then(|i| self.options.get(i).cloned());
        let selected = self.selected;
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
            .px_4()
            .border_1()
            .border_color(rgb(theme::CONTROL_BORDER))
            .bg(rgb(theme::CONTROL))
            .map(|field| if self.pill { field.rounded_full() } else { field.rounded(theme::RADIUS) })
            .children(self.icon.map(icon))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .when(self.pill, |text| text.font_weight(FontWeight::SEMIBOLD))
                    .when(value.is_none(), |text| text.text_color(rgb(theme::TEXT_MUTED)))
                    .child(value.unwrap_or(self.placeholder)),
            )
            .child(icon(icon::DOWN).text_size(px(12.)));
        let field = if self.disabled {
            field.opacity(0.55).into_any_element()
        } else {
            let state = state.clone();
            let field = field
                .cursor_pointer()
                .hover(|style| style.bg(rgb(theme::CONTROL_HOVER)))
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
            .when(!self.pill, |this| this.flex_1().min_w_0())
            .when(self.header, |this| {
                this.child(strong(self.name.clone()))
            })
            .child(div().relative().child(field).when(open, |this| this.child(panel(self.name, &state, entries, cx))))
    }
}
