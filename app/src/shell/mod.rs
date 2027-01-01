//! The window: title bar, dock, the open pages, and what the keys do.

mod dialog;

use std::{collections::HashMap, rc::Rc, time::Instant};

use gpui::{
    AnyView, App, ClickEvent, Context, Div, ElementId, Entity, EntityId, FocusHandle, FontWeight, Global, IntoElement,
    KeyBinding, MouseButton, NavigationDirection, ObjectFit, ParentElement, Pixels, Role, SharedString, Stateful,
    Styled, Subscription, WeakEntity, Window, WindowControlArea, actions, anchored, deferred, div, img, prelude::*, px,
    rgb, size,
};

use crate::{
    controls::{self, Button, InputEvent, TextInput, art, dock_background, focus_target, icon, label, soft, tip},
    focus::{self, Direction},
    gamepad, logo,
    motion::{self, Slide, between},
    pages::{
        Page, backups::BackupsPage, community::CommunityPage, game::{GamePage, GameTab}, home::HomePage,
        library::LibraryPage, profile::ProfilePage, settings::SettingsPage,
    },
    services::{library::Library, settings::Settings, xbox_live::XboxLive},
    theme::{self, icon},
};

pub use dialog::{Body, Question, ask};
use dialog::Asked;

actions!(
    app,
    [
        MoveUp, MoveDown, MoveLeft, MoveRight, PageUp, PageDown, NextControl, PreviousControl, Back, Refresh, Search,
        OpenSettings, NextSection, PreviousSection
    ]
);

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("up", MoveUp, None),
        KeyBinding::new("down", MoveDown, None),
        KeyBinding::new("left", MoveLeft, None),
        KeyBinding::new("right", MoveRight, None),
        KeyBinding::new("pageup", PageUp, None),
        KeyBinding::new("pagedown", PageDown, None),
        KeyBinding::new("tab", NextControl, None),
        KeyBinding::new("shift-tab", PreviousControl, None),
        KeyBinding::new("escape", Back, None),
        KeyBinding::new("alt-left", Back, None),
        KeyBinding::new("f5", Refresh, None),
        KeyBinding::new("ctrl-f", Search, None),
        KeyBinding::new("ctrl-,", OpenSettings, None),
        KeyBinding::new("ctrl-pagedown", NextSection, None),
        KeyBinding::new("ctrl-pageup", PreviousSection, None),
    ]);
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Section {
    Home,
    Library,
    Community,
    Backups,
    Profile,
    Settings,
}

impl Section {
    /// In the order of the dock.
    const ALL: [Self; 6] = [Self::Home, Self::Library, Self::Community, Self::Backups, Self::Profile, Self::Settings];

    fn name(self) -> &'static str {
        match self {
            Self::Home => "Home",
            Self::Library => "Library",
            Self::Community => "Community saves",
            Self::Backups => "Backups",
            Self::Profile => "Xbox profile",
            Self::Settings => "Settings",
        }
    }

    fn icon(self, selected: bool) -> char {
        match self {
            Self::Home if selected => icon::HOME_FILLED,
            Self::Home => icon::HOME,
            Self::Library if selected => icon::LIBRARY_FILLED,
            Self::Library => icon::LIBRARY,
            Self::Community => icon::PEOPLE,
            Self::Backups => icon::HISTORY,
            Self::Profile if selected => icon::CONTACT_FILLED,
            Self::Profile => icon::CONTACT,
            Self::Settings => icon::SETTINGS,
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
enum Route {
    Section(Section),
    Game(SharedString),
}

/// A page in the history, with the control that had focus when another page covered it.
#[derive(Clone)]
struct Open {
    route: Route,
    view: AnyView,
    refresh: Rc<dyn Fn(&mut Window, &mut App)>,
    focus: Option<FocusHandle>,
}

impl Open {
    fn new<P: Page>(route: Route, page: &Entity<P>) -> Self {
        let target = page.clone();
        let refresh = Rc::new(move |window: &mut Window, cx: &mut App| {
            target.update(cx, |page, cx| page.refresh(window, cx));
        });
        Self { route, view: page.clone().into(), refresh, focus: None }
    }
}

/// The dock shows names beside its icons while it is open. Pages start next to it and move along.
struct Dock {
    slide: Slide,
    /// How far it is open in the frame that is being drawn.
    open: f32,
}
impl Global for Dock {}

fn with_dock(cx: &App, closed: Pixels, open: Pixels) -> Pixels {
    px(between(closed.into(), open.into(), cx.try_global::<Dock>().map_or(0., |dock| dock.open)))
}

/// On both sides of a page's content.
pub fn page_margin(cx: &App) -> Pixels {
    with_dock(cx, theme::PAGE_MARGIN, theme::PAGE_MARGIN_OPEN)
}

/// The left edge of a page's content.
pub fn page_left(cx: &App) -> Pixels {
    theme::DOCK_LEFT + with_dock(cx, theme::DOCK_WIDTH, theme::DOCK_WIDTH_OPEN) + page_margin(cx)
}

pub fn content_width(window: &Window, cx: &App) -> Pixels {
    window.viewport_size().width - page_left(cx) - page_margin(cx)
}

/// The page that is fading out, and how much of it still shows.
#[derive(Default)]
struct Fading(Option<(EntityId, f32)>);
impl Global for Fading {}

/// How much of the page shows that is being drawn.
pub fn page_opacity(window: &Window, cx: &App) -> f32 {
    let fading = cx.try_global::<Fading>().and_then(|fading| fading.0);
    fading.filter(|(page, _)| *page == window.current_view()).map_or(1., |(_, shown)| shown)
}

struct Current(WeakEntity<Shell>);
impl Global for Current {}

fn later(window: &Window, cx: &mut App, f: impl FnOnce(&mut Shell, &mut Window, &mut Context<Shell>) + 'static) {
    let shell = cx.global::<Current>().0.clone();
    window.defer(cx, move |window, cx| {
        shell.update(cx, |shell, cx| f(shell, window, cx)).ok();
    });
}

/// Opens a page from inside another one.
pub fn open(section: Section, window: &Window, cx: &mut App) {
    later(window, cx, move |shell, window, cx| shell.go_to(section, window, cx));
}

pub fn open_game(id: SharedString, tab: GameTab, window: &Window, cx: &mut App) {
    later(window, cx, move |shell, window, cx| shell.go_to_game(id, tab, window, cx));
}

/// Opens the library with the newest saves first.
pub fn open_recent(window: &Window, cx: &mut App) {
    later(window, cx, |shell, window, cx| {
        shell.library_page.update(cx, LibraryPage::show_recent);
        shell.go_to(Section::Library, window, cx);
    });
}

pub fn close_settings(window: &Window, cx: &mut App) {
    later(window, cx, Shell::close_settings);
}

/// The settings open over the page that is on screen.
struct Overlay {
    page: Entity<SettingsPage>,
    slide: Slide,
    focus: FocusHandle,
    /// Gets focus back when they close.
    before: Option<FocusHandle>,
}

pub struct Shell {
    focus: FocusHandle,
    library: Entity<Library>,
    xbox: Entity<XboxLive>,
    library_page: Entity<LibraryPage>,
    /// The pages of the dock keep their state while other pages are open.
    sections: HashMap<Section, Open>,
    /// The last one is on screen.
    history: Vec<Open>,
    /// The page that fades out while another one appears, and since when.
    leaving: Option<(Open, Instant)>,
    settings: Overlay,
    /// Put focus on the page's first control as soon as there is one.
    settling: bool,
    search: Entity<TextInput>,
    search_area: FocusHandle,
    asked: Option<Asked>,
    _subscriptions: Vec<Subscription>,
}

impl Shell {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.set_global(Current(cx.weak_entity()));
        cx.set_global(Dock { slide: Slide::closed(motion::DOCK), open: 0. });
        motion::follow_windows(cx);
        let (library, xbox) = (Library::shared(cx), XboxLive::shared(cx));
        let search = cx.new(|cx| TextInput::new("Search games", "Search games", cx).pill(icon::SEARCH));
        let subscriptions = vec![
            cx.observe(&library, |_, _, cx| cx.notify()),
            cx.observe(&xbox, |_, _, cx| cx.notify()),
            cx.observe_global::<Settings>(|_, cx| cx.notify()),
            cx.observe_window_activation(window, |_, _, cx| motion::follow_windows(cx)),
            cx.subscribe_in(&search, window, |shell, _, event, window, cx| shell.search_event(event, window, cx)),
        ];
        let settings = Overlay {
            page: cx.new(SettingsPage::new),
            slide: Slide::closed(motion::PANEL),
            focus: cx.focus_handle(),
            before: None,
        };
        let mut shell = Self {
            focus: cx.focus_handle(),
            library,
            xbox,
            library_page: cx.new(LibraryPage::new),
            sections: HashMap::new(),
            history: Vec::new(),
            leaving: None,
            settings,
            settling: false,
            search,
            search_area: cx.focus_handle(),
            asked: None,
            _subscriptions: subscriptions,
        };
        shell.go_to(Section::Home, window, cx);
        shell
    }

    // ---- pages -------------------------------------------------------------------------

    fn section(&mut self, section: Section, cx: &mut Context<Self>) -> Open {
        if let Some(open) = self.sections.get(&section) {
            return open.clone();
        }
        let route = Route::Section(section);
        let open = match section {
            Section::Home => Open::new(route, &cx.new(HomePage::new)),
            Section::Library => Open::new(route, &self.library_page),
            Section::Community => Open::new(route, &cx.new(CommunityPage::new)),
            Section::Backups => Open::new(route, &cx.new(BackupsPage::new)),
            Section::Profile => Open::new(route, &cx.new(ProfilePage::new)),
            Section::Settings => Open::new(route, &self.settings.page),
        };
        self.sections.insert(section, open.clone());
        open
    }

    fn go_to(&mut self, section: Section, window: &mut Window, cx: &mut Context<Self>) {
        if section == Section::Settings {
            self.open_settings(window, cx);
        } else {
            let page = self.section(section, cx);
            self.push(page, window, cx);
        }
    }

    fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.settings.slide.is_open() {
            self.settings.slide.set(true, cx);
            self.settings.before = window.focused(cx);
            window.focus(&self.settings.focus, cx);
            self.settling = true;
            cx.notify();
        }
    }

    fn close_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings.slide.is_open() {
            self.settings.slide.set(false, cx);
            window.focus(&self.settings.before.take().unwrap_or(self.focus.clone()), cx);
            cx.notify();
        }
    }

    fn go_to_game(&mut self, id: SharedString, tab: GameTab, window: &mut Window, cx: &mut Context<Self>) {
        let page = cx.new(|cx| GamePage::new(id.clone(), tab, cx));
        self.push(Open::new(Route::Game(id), &page), window, cx);
    }

    fn push(&mut self, page: Open, window: &mut Window, cx: &mut Context<Self>) {
        const LONGEST: usize = 30;
        self.close_settings(window, cx);
        if let Some(current) = self.history.last_mut() {
            if current.route == page.route {
                return;
            }
            current.focus = window.focused(cx).filter(|focused| self.focus.contains(focused, window));
            let current = current.clone();
            self.leave(current, cx);
        }
        self.history.push(page);
        if self.history.len() > LONGEST {
            let oldest = self.history.remove(0);
            self.closed(oldest, cx);
        }
        window.focus(&self.focus, cx);
        self.settling = true;
        cx.notify();
    }

    fn go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.history.len() < 2 {
            return;
        }
        if let Some(page) = self.history.pop() {
            self.leave(page, cx);
        }
        let focus = self.history.last_mut().and_then(|page| page.focus.take());
        self.settling = focus.is_none();
        window.focus(&focus.unwrap_or(self.focus.clone()), cx);
        cx.notify();
    }

    /// Lets a page fade out. One that was still doing so is gone at once.
    fn leave(&mut self, page: Open, cx: &mut Context<Self>) {
        let before = self.leaving.replace((page, Instant::now()));
        self.left(before.map(|(page, _)| page), cx);
    }

    /// After a page has faded out.
    fn left(&mut self, page: Option<Open>, cx: &mut Context<Self>) {
        if let Some(page) = page.filter(|page| !self.history.iter().any(|open| open.view == page.view)) {
            self.closed(page, cx);
        }
    }

    fn closed(&mut self, page: Open, cx: &mut Context<Self>) {
        if let Route::Game(_) = page.route {
            focus::forget(page.view.entity_id(), cx);
        }
    }

    /// The section that the dock marks: a game belongs to the page it was opened from.
    fn current_section(&self) -> Section {
        if self.settings.slide.is_open() {
            return Section::Settings;
        }
        let sections = self.history.iter().rev().filter_map(|page| match page.route {
            Route::Section(section) => Some(section),
            Route::Game(_) => None,
        });
        sections.into_iter().next().unwrap_or(Section::Home)
    }

    fn switch_section(&mut self, step: usize, window: &mut Window, cx: &mut Context<Self>) {
        let index = Section::ALL.iter().position(|section| *section == self.current_section()).unwrap_or(0);
        self.go_to(Section::ALL[(index + step) % Section::ALL.len()], window, cx);
    }

    /// A controller needs a control to start from. Lists come later than their page, so wait for one.
    fn settle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.settling || self.asking() {
            return;
        }
        if focus::has_start(window, cx) {
            self.settling = false;
        } else if let Some(target) = focus::first(window, cx) {
            self.settling = false;
            window.focus(&target, cx);
        }
    }

    // ---- keys --------------------------------------------------------------------------

    fn step(&mut self, direction: Direction, window: &mut Window, cx: &mut Context<Self>) {
        self.settling = false;
        if !focus::has_start(window, cx) {
            if let Some(target) = focus::first(window, cx) {
                focus::focus(&target, window, cx);
            }
            return;
        }
        if focus::step(direction, window, cx) {
            return;
        }
        // Nothing further that way: scroll, so that text without controls can be read.
        match direction {
            Direction::Up => focus::scroll_by(px(-120.), window, cx),
            Direction::Down => focus::scroll_by(px(120.), window, cx),
            Direction::Left | Direction::Right => {}
        }
    }

    /// Like on a console: closes the dialog or the settings, leaves the search field, or goes back a page.
    fn back(&mut self, _: &Back, window: &mut Window, cx: &mut Context<Self>) {
        if self.asking() {
            self.answer(false, window, cx);
        } else if self.settings.slide.is_open() {
            self.close_settings(window, cx);
        } else if self.search_area.contains_focused(window, cx) {
            window.focus(&self.focus, cx);
            self.settling = true;
            cx.notify();
        } else {
            self.go_back(window, cx);
        }
    }

    fn refresh(&mut self, _: &Refresh, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(page) = self.history.last() {
            let refresh = page.refresh.clone();
            window.defer(cx, move |window, cx| refresh(window, cx));
        }
    }

    // ---- search ----------------------------------------------------------------------------

    fn search_event(&mut self, event: &InputEvent, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.search.read(cx).text().trim().to_string();
        self.library_page.update(cx, |page, cx| page.search(text, cx));
        if let InputEvent::Submitted = event {
            self.go_to(Section::Library, window, cx);
            window.focus(&self.focus, cx);
            self.settling = true;
        }
        cx.notify();
    }

    fn suggestions(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        const MOST: usize = 8;
        let text = self.search.read(cx).text().trim().to_lowercase();
        if text.is_empty() || !self.search_area.contains_focused(window, cx) {
            return None;
        }
        let found: Vec<(SharedString, SharedString, Option<String>)> = self
            .library
            .read(cx)
            .games
            .iter()
            .filter(|game| game.info.name.to_lowercase().contains(&text))
            .take(MOST)
            .map(|game| (game.info.id.clone(), game.info.name.clone(), game.meta.square().map(str::to_string)))
            .collect();
        let mut list = div()
            .id("suggestions")
            .role(Role::ListBox)
            .aria_label("Games")
            .occlude()
            .flex()
            .flex_col()
            .w(px(400.))
            .p_2()
            .rounded(theme::RADIUS)
            .bg(rgb(theme::POPUP))
            .border_1()
            .border_color(theme::white(0.06))
            .shadow(theme::raised());
        if found.is_empty() {
            list = list.child(soft("No game with that name").px_2().py_2());
        }
        for (index, (id, name, cover)) in found.into_iter().enumerate() {
            let side = px(40.);
            let picture = div().flex_none().size(side).rounded(px(4.)).bg(rgb(theme::TILE));
            let item = div()
                .id(("suggestion", index))
                .role(Role::ListBoxOption)
                .aria_label(name.clone())
                .flex()
                .items_center()
                .gap_3()
                .p_2()
                .rounded(px(4.))
                .cursor_pointer()
                .hover(|style| style.bg(theme::white(0.08)))
                .child(picture.children(art(cover.as_deref(), size(side, side)).map(|art| art.rounded(px(4.)))))
                .child(name)
                .on_click(cx.listener(move |shell, _: &ClickEvent, window, cx| {
                    shell.search.update(cx, |search, cx| search.clear(window, cx));
                    shell.library_page.update(cx, |page, cx| page.search(String::new(), cx));
                    shell.go_to_game(id.clone(), GameTab::Saves, window, cx);
                }));
            list = list.child(focus_target(item, ("suggestion", index), window, cx));
        }
        Some(
            div().absolute().left_0().top_full().child(
                deferred(
                    anchored()
                        .snap_to_window_with_margin(px(8.))
                        .child(div().pt(px(6.)).child(motion::fade_in(list, "suggestions", motion::PANEL))),
                )
                .with_priority(1),
            ),
        )
    }

    // ---- title bar ---------------------------------------------------------------------------

    fn title_bar(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let dock_open = cx.global::<Dock>().slide.is_open();
        let profile = self.xbox.read(cx).profile();
        let name = profile.map_or("Sign in to Xbox".into(), |profile| profile.gamertag.clone());
        let picture = profile.and_then(|profile| profile.picture.clone());
        let avatar = div()
            .id("avatar")
            .role(Role::Button)
            .aria_label(name.clone())
            .tooltip(tip(name))
            .flex()
            .items_center()
            .justify_center()
            .size(px(32.))
            .rounded_full()
            .bg(rgb(theme::CONTROL))
            .cursor_pointer()
            .occlude()
            .map(|avatar| match art(picture.as_deref(), size(px(32.), px(32.))) {
                Some(art) => avatar.child(art.rounded_full()),
                None => avatar.child(icon(icon::CONTACT)),
            })
            .on_click(cx.listener(|shell, _: &ClickEvent, window, cx| shell.go_to(Section::Profile, window, cx)));
        let back = Button::new("back")
            .icon(icon::BACK)
            .name("Back")
            .height(36.)
            .icon_size(20.)
            .quiet()
            .disabled(self.history.len() < 2)
            .on_click(cx.listener(|shell, _, window, cx| shell.go_back(window, cx)));
        let pane = Button::new("dock size")
            .icon(if dock_open { icon::CLOSE_PANE } else { icon::OPEN_PANE })
            .name(if dock_open { "Hide names" } else { "Show names" })
            .height(34.)
            .icon_size(20.)
            .soft()
            .on_click(cx.listener(move |_, _, _, cx| {
                let mut slide = cx.global::<Dock>().slide;
                slide.set(!dock_open, cx);
                cx.global_mut::<Dock>().slide = slide;
                cx.notify();
            }));
        let mark = div()
            .flex()
            .items_center()
            .justify_center()
            .size(px(34.))
            .child(logo::white(px(20.33), window));
        let side = || div().flex().flex_1().items_center();
        div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(theme::TITLE_BAR)
            .flex()
            .items_center()
            .child(div().absolute().inset_0().window_control_area(WindowControlArea::Drag))
            // Both sides must be equally wide, or the middle isn't in the middle: no padding here.
            .child(side().child(div().w(px(32.))).child(mark).child(div().w(px(8.))).child(div().occlude().child(pane)))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_3()
                    .occlude()
                    .child(back)
                    .child(
                        div()
                            .track_focus(&self.search_area)
                            .relative()
                            .w(px(320.))
                            .child(self.search.clone())
                            .children(self.suggestions(window, cx)),
                    ),
            )
            .child(
                side()
                    .justify_end()
                    .child(focus_target(avatar, "avatar", window, cx))
                    .child(div().w_px().h(px(20.)).mx(px(23.)).bg(theme::white(0.1)))
                    .child(div().w(CAPTION_BUTTON * 3.)),
            )
    }

    // ---- dock ----------------------------------------------------------------------------------

    fn dock_item(&self, section: Section, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let open = cx.global::<Dock>().open;
        // On a game's page none of them is, and every one leads back to its own.
        let selected = match self.settings.slide.is_open() {
            true => section == Section::Settings,
            false => self.history.last().is_some_and(|page| page.route == Route::Section(section)),
        };
        let name = section.name();
        let item = div()
            .id(ElementId::Name(name.into()))
            .role(Role::Tab)
            .aria_label(name)
            .aria_selected(selected)
            .flex()
            .flex_none()
            .items_center()
            .h(px(56.))
            .rounded(theme::RADIUS)
            .cursor_pointer()
            .map(|item| match selected {
                true => item.bg(rgb(theme::SELECTED)),
                false => item.hover(|style| style.bg(theme::white(0.04))),
            })
            .child(
                div()
                    .flex()
                    .flex_none()
                    .w(px(54.))
                    .justify_center()
                    .child(icon(section.icon(selected)).text_size(px(18.))),
            )
            .map(|item| match open > 0. {
                true => item.overflow_hidden().child(
                    div()
                        .opacity(open)
                        .whitespace_nowrap()
                        .text_size(px(16.))
                        .line_height(px(24.))
                        .when(selected, |name| name.font_weight(FontWeight::SEMIBOLD))
                        .child(name),
                ),
                false => item.tooltip(tip(name)),
            })
            .on_click(cx.listener(move |shell, _: &ClickEvent, window, cx| shell.go_to(section, window, cx)));
        focus_target(item, name, window, cx)
    }

    fn dock(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let group = || {
            div()
                .flex()
                .flex_col()
                .gap_2()
                .px(px(6.))
                .py(px(7.))
                .rounded(theme::RADIUS_LARGE)
                .bg(dock_background())
                .border_1()
                .border_color(rgb(theme::DOCK_BORDER))
                .shadow(theme::raised())
        };
        let (top, bottom) = Section::ALL.split_at(Section::ALL.len() - 1);
        let mut items = |sections: &[Section]| -> Vec<_> {
            sections.iter().map(|section| self.dock_item(*section, window, cx)).collect()
        };
        let (top, bottom) = (items(top), items(bottom));
        div()
            .id("dock")
            .role(Role::TabList)
            .aria_label("Sections")
            .absolute()
            .left(theme::DOCK_LEFT)
            .top(theme::TITLE_BAR + px(16.))
            .bottom(px(16.))
            .w(with_dock(cx, theme::DOCK_WIDTH, theme::DOCK_WIDTH_OPEN))
            .flex()
            .flex_col()
            .justify_between()
            .child(group().children(top))
            .child(group().children(bottom))
    }

    // ---- what is over the page -----------------------------------------------------------------

    /// The settings in the middle of the window, over the page that dims behind them.
    fn settings_panel(&self, shown: f32, window: &Window) -> Div {
        let room = window.viewport_size();
        let open = self.settings.slide.is_open();
        let panel = div()
            .id("settings")
            .role(Role::Dialog)
            .aria_label("Settings")
            .track_focus(&self.settings.focus)
            .w((room.width - px(80.)).min(px(1200.)))
            .h((room.height - px(120.)).min(px(760.)))
            .rounded(theme::RADIUS_LARGE)
            .overflow_hidden()
            .bg(rgb(theme::PANEL))
            .border_1()
            .border_color(theme::white(0.08))
            .shadow(theme::raised())
            .when(open, |panel| panel.child(focus::trap(&self.settings.focus)))
            .child(self.settings.page.clone());
        let over = div()
            .absolute()
            .inset_0()
            .opacity(shown)
            .bg(theme::scrim())
            .flex()
            .items_center()
            .justify_center()
            .pt(px(10.));
        match open {
            true => over
                .occlude()
                .child(div().absolute().top_0().left_0().right_0().h(theme::TITLE_BAR).window_control_area(WindowControlArea::Drag))
                .child(panel),
            false => over.child(focus::silent(panel)),
        }
    }

    /// What the controller's buttons do, while it is used.
    fn hints(&self, cx: &App) -> impl IntoElement + use<> {
        let hint = |key: Div, text: &'static str| div().flex().items_center().gap_2().child(key).child(label(text));
        let round = |letter: &'static str, color: u32| {
            div()
                .flex()
                .items_center()
                .justify_center()
                .size(px(20.))
                .rounded_full()
                .bg(rgb(color))
                .text_size(px(11.))
                .font_weight(FontWeight::BOLD)
                .child(letter)
        };
        let bumper = |text: &'static str| {
            div()
                .flex()
                .items_center()
                .h(px(20.))
                .px(px(6.))
                .rounded(px(5.))
                .border_1()
                .border_color(theme::white(0.4))
                .text_size(px(11.))
                .font_weight(FontWeight::BOLD)
                .child(text)
        };
        div()
            .absolute()
            .bottom(px(16.))
            .right(page_margin(cx))
            .flex()
            .items_center()
            .gap_5()
            .h(px(40.))
            .px_5()
            .rounded_full()
            .bg(rgb(theme::DOCK_TOP))
            .border_1()
            .border_color(rgb(theme::DOCK_BORDER))
            .shadow(theme::raised())
            .child(hint(round("A", 0x107c10), "Select"))
            .child(hint(round("B", 0xc42b1c), "Back"))
            .child(hint(round("Y", 0x9d6b00), "Refresh"))
            .child(hint(div().flex().gap_1().child(bumper("LB")).child(bumper("RB")), "Switch section"))
            .child(hint(div().child(icon(icon::VIEW_BUTTON)), "Search"))
    }
}

const CAPTION_BUTTON: Pixels = px(46.);

/// Minimise, maximise and close. Windows itself handles the clicks.
fn caption_buttons(window: &Window) -> impl IntoElement + use<> {
    let button = |id: &'static str, name: &'static str, glyph: char, area: WindowControlArea, hover: gpui::Hsla| {
        div()
            .id(id)
            .role(Role::Button)
            .aria_label(name)
            .flex()
            .items_center()
            .justify_center()
            .w(CAPTION_BUTTON)
            .h(theme::TITLE_BAR)
            .hover(move |style| style.bg(hover))
            .occlude()
            .window_control_area(area)
            .child(icon(glyph).text_size(px(10.)))
    };
    let (zoom, zoom_icon) =
        if window.is_maximized() { ("Restore", icon::RESTORE) } else { ("Maximize", icon::MAXIMIZE) };
    div()
        .absolute()
        .top_0()
        .right_0()
        .flex()
        .child(button("minimize", "Minimize", icon::MINIMIZE, WindowControlArea::Min, theme::white(0.08)))
        .child(button("maximize", zoom, zoom_icon, WindowControlArea::Max, theme::white(0.08)))
        .child(button("close", "Close", icon::CLOSE_WINDOW, WindowControlArea::Close, rgb(0xc42b1c).into()))
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        focus::begin_frame(cx);
        controls::begin_frame(cx);
        if self.settling {
            cx.on_next_frame(window, |shell, window, cx| shell.settle(window, cx));
        }
        cx.global_mut::<Dock>().open = cx.global::<Dock>().slide.draw(window);
        let arrived = match &self.leaving {
            Some((_, since)) if !cx.reduce_motion() => motion::PAGE.since(*since),
            _ => 1.,
        };
        if arrived >= 1. {
            let left = self.leaving.take();
            self.left(left.map(|(page, _)| page), cx);
        } else {
            window.request_animation_frame();
        }
        cx.default_global::<Fading>().0 = self.leaving.as_ref().map(|(page, _)| (page.view.entity_id(), 1. - arrived));
        let leaving = self.leaving.as_ref().map(|(page, _)| {
            focus::silent(div().absolute().inset_0().opacity(1. - arrived).child(page.view.clone()))
        });
        let settings = self.settings.slide.draw(window);
        let question = self.asked.as_ref().map_or(0., |asked| asked.strength(window));
        if question == 0. && !self.asking() {
            self.asked = None;
        }
        let page = self.history.last().map(|page| page.view.clone());
        let hints = cx.global::<gamepad::Pads>().used && cx.global::<Settings>().controller_hints;
        div()
            .id("app")
            .key_context("App")
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(rgb(theme::BACKGROUND))
            .font(theme::text_font())
            .text_size(px(14.))
            .line_height(px(20.))
            .text_color(rgb(theme::TEXT))
            .on_action(cx.listener(|shell, _: &MoveUp, window, cx| shell.step(Direction::Up, window, cx)))
            .on_action(cx.listener(|shell, _: &MoveDown, window, cx| shell.step(Direction::Down, window, cx)))
            .on_action(cx.listener(|shell, _: &MoveLeft, window, cx| shell.step(Direction::Left, window, cx)))
            .on_action(cx.listener(|shell, _: &MoveRight, window, cx| shell.step(Direction::Right, window, cx)))
            .on_action(cx.listener(|_, _: &PageUp, window, cx| focus::scroll_page(false, window, cx)))
            .on_action(cx.listener(|_, _: &PageDown, window, cx| focus::scroll_page(true, window, cx)))
            .on_action(cx.listener(|_, _: &NextControl, window, cx| focus::next(true, window, cx)))
            .on_action(cx.listener(|_, _: &PreviousControl, window, cx| focus::next(false, window, cx)))
            .on_action(cx.listener(Self::back))
            .on_action(cx.listener(Self::refresh))
            .on_action(cx.listener(|shell, _: &Search, window, cx| {
                if !shell.asking() {
                    shell.close_settings(window, cx);
                    window.focus(&shell.search.read(cx).handle().clone(), cx);
                }
            }))
            .on_action(cx.listener(|shell, _: &OpenSettings, window, cx| {
                if !shell.asking() {
                    shell.go_to(Section::Settings, window, cx);
                }
            }))
            .on_action(cx.listener(|shell, _: &NextSection, window, cx| {
                if !shell.asking() {
                    shell.switch_section(1, window, cx);
                }
            }))
            .on_action(cx.listener(|shell, _: &PreviousSection, window, cx| {
                if !shell.asking() {
                    shell.switch_section(Section::ALL.len() - 1, window, cx);
                }
            }))
            .on_mouse_move(|event, window, cx| gamepad::pointer_at(event.position, window, cx))
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Back),
                cx.listener(|shell, _, window, cx| shell.back(&Back, window, cx)),
            )
            .child(
                img(theme::GLOW_IMAGE.clone())
                    .absolute()
                    .top(theme::TITLE_BAR)
                    .left_0()
                    .w_full()
                    .h_full()
                    .object_fit(ObjectFit::Fill),
            )
            .children(leaving)
            .children(page.map(|page| div().absolute().inset_0().occlude().opacity(arrived).child(page)))
            .child(self.dock(window, cx))
            .child(self.title_bar(window, cx))
            .when(hints, |app| app.child(self.hints(cx)))
            .when(settings > 0. || self.settings.slide.is_open(), |app| app.child(self.settings_panel(settings, window)))
            .children(self.asked.as_ref().map(|asked| self.dialog(asked, question, cx)))
            .child(caption_buttons(window))
    }
}
