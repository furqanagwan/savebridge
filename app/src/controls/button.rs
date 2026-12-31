use gpui::{
    AccessibleAction, App, ClickEvent, Div, ElementId, FocusHandle, FontWeight, IntoElement, ParentElement, RenderOnce, Role,
    SharedString, Stateful, Styled, Window, div, prelude::*, px, rgb,
};

use super::{icon, tip};
use crate::{focus, theme};

/// Makes a control reachable by keyboard and controller, with a ring while it is focused.
pub fn focus_target(
    control: Stateful<Div>,
    id: impl Into<ElementId>,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let handle = focus::handle(id, window, cx);
    focus_target_with(control, &handle)
}

pub fn focus_target_with(control: Stateful<Div>, handle: &FocusHandle) -> Stateful<Div> {
    // Screen readers expand and collapse what can be opened, and click everything else.
    let presses = [AccessibleAction::Click, AccessibleAction::Expand, AccessibleAction::Collapse];
    let control = presses.into_iter().fold(control, |control, action| {
        let handle = handle.clone();
        control.on_a11y_action(action, move |_, window, cx| focus::press(&handle, window, cx))
    });
    control
        .relative()
        .track_focus(handle)
        .focus_visible(|style| style.shadow(theme::focus_ring()))
        .child(focus::marker(handle))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Normal,
    Primary,
    Quiet,
}

type OnClick = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Button {
    id: SharedString,
    label: Option<SharedString>,
    /// What a screen reader says, and the tooltip of a button without a label.
    name: Option<SharedString>,
    icon: Option<char>,
    trailing: Option<char>,
    kind: Kind,
    height: f32,
    round: bool,
    disabled: bool,
    handle: Option<FocusHandle>,
    on_click: Option<OnClick>,
}

impl Button {
    pub fn new(id: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: None,
            name: None,
            icon: None,
            trailing: None,
            kind: Kind::Normal,
            height: 40.,
            round: false,
            disabled: false,
            handle: None,
            on_click: None,
        }
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn name(mut self, name: impl Into<SharedString>) -> Self {
        self.name = Some(name.into());
        self
    }

    pub fn icon(mut self, glyph: char) -> Self {
        self.icon = Some(glyph);
        self
    }

    /// An icon after the label, such as the arrow of a menu.
    pub fn trailing(mut self, glyph: char) -> Self {
        self.trailing = Some(glyph);
        self
    }

    /// The green one: the page's main action.
    pub fn primary(mut self) -> Self {
        self.kind = Kind::Primary;
        self
    }

    /// No background until the pointer is over it.
    pub fn quiet(mut self) -> Self {
        self.kind = Kind::Quiet;
        self
    }

    pub fn large(mut self) -> Self {
        self.height = 56.;
        self
    }

    pub fn small(mut self) -> Self {
        self.height = 28.;
        self
    }

    pub fn round(mut self) -> Self {
        self.round = true;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Use this focus handle, so that a page can put focus on the button.
    pub fn track(mut self, handle: &FocusHandle) -> Self {
        self.handle = Some(handle.clone());
        self
    }

    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for Button {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let name = self.name.clone().or(self.label.clone()).unwrap_or_default();
        let icon_only = self.label.is_none();
        let (fill, hover, pressed, border) = match self.kind {
            Kind::Primary => (
                rgb(theme::GREEN).into(),
                rgb(theme::GREEN_HOVER).into(),
                rgb(theme::GREEN_PRESSED).into(),
                rgb(theme::GREEN_BORDER).into(),
            ),
            Kind::Normal => (theme::white(0.1), theme::white(0.15), theme::white(0.07), theme::white(0.09)),
            Kind::Quiet => (theme::white(0.), theme::white(0.08), theme::white(0.05), theme::white(0.)),
        };
        let mut button = div()
            .id(ElementId::Name(self.id.clone()))
            .role(Role::Button)
            .aria_label(name.clone())
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .gap_2()
            .h(px(self.height))
            .map(|button| if icon_only { button.w(px(self.height)) } else { button.px_5() })
            .map(|button| if self.round { button.rounded_full() } else { button.rounded(theme::RADIUS) })
            .bg(fill)
            .border_1()
            .border_color(border)
            .font_weight(FontWeight::SEMIBOLD)
            .whitespace_nowrap();
        if let Some(glyph) = self.icon {
            button = button.child(icon(glyph));
        }
        if let Some(label) = self.label {
            button = button.child(label);
        }
        if let Some(glyph) = self.trailing {
            button = button.child(icon(glyph).text_size(px(12.)));
        }
        if icon_only {
            button = button.tooltip(tip(name));
        }
        if self.disabled {
            return button.opacity(0.4).into_any_element();
        }
        button = button.cursor_pointer().hover(|style| style.bg(hover)).active(|style| style.bg(pressed));
        if let Some(on_click) = self.on_click {
            button = button.on_click(on_click);
        }
        let handle = self.handle.unwrap_or_else(|| focus::handle(self.id, window, cx));
        focus_target_with(button, &handle).into_any_element()
    }
}
