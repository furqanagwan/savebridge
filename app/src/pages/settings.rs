//! Preferences, where the app keeps things, and what it is.

use gpui::{
    AnyElement, ClickEvent, Context, Div, Entity, FontWeight, IntoElement, ParentElement, Role, SharedString, Styled, Window, div,
    prelude::*, px, rgb,
};

use super::Page;
use crate::{
    controls::{
        Button, Expander, Notice, NoticeBar, Scroller, Severity, Switch, body, caption, focus_target, icon, label, row,
        soft, strong, subheading, title,
    },
    gamepad, logo, motion,
    services::{cli, desktop, library::Library, metadata, settings, settings::Settings, updates::{self, Update}},
    shell,
    theme::{self, icon},
};

const PROJECT: &str = env!("CARGO_PKG_REPOSITORY");

#[derive(Clone, Copy, PartialEq, Eq)]
enum Category {
    Controller,
    Games,
    Storage,
    About,
}

impl Category {
    const ALL: [Self; 4] = [Self::Controller, Self::Games, Self::Storage, Self::About];

    fn name(self) -> &'static str {
        match self {
            Self::Controller => "Controller",
            Self::Games => "Game info",
            Self::Storage => "Storage",
            Self::About => "About",
        }
    }

    fn icon(self) -> char {
        match self {
            Self::Controller => icon::GAME,
            Self::Games => icon::PICTURE,
            Self::Storage => icon::FOLDER,
            Self::About => icon::INFO,
        }
    }
}

pub struct SettingsPage {
    library: Entity<Library>,
    category: Category,
    result: Option<Notice>,
    scroller: Scroller,
}

impl SettingsPage {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let library = Library::shared(cx);
        cx.observe(&library, |_, _, cx| cx.notify()).detach();
        cx.observe_global::<gamepad::Pads>(|_, cx| cx.notify()).detach();
        cx.observe_global::<Update>(|_, cx| cx.notify()).detach();
        Self { library, category: Category::Controller, result: None, scroller: Scroller::new(cx) }
    }

    fn load_game_info(&mut self, clear: bool, cx: &mut Context<Self>) {
        if clear {
            metadata::clear();
        }
        self.library.update(cx, |library, cx| library.load(true, cx));
        self.result = Some(Notice::new(
            Severity::Info,
            if clear { "Cleared" } else { "Refreshing" },
            "Covers and descriptions are being downloaded again.",
        ));
        cx.notify();
    }

    fn categories(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let mut list = div()
            .id("categories")
            .role(Role::TabList)
            .aria_label("Settings")
            .flex()
            .flex_col()
            .flex_none()
            .gap_2()
            .w(px(272.))
            .h_full()
            .p_4()
            .bg(theme::white(0.02))
            .child(div().px_3().pt_2().pb_4().child(title("Settings".into(), 1).text_size(px(26.)).line_height(px(34.))));
        for category in Category::ALL {
            let selected = category == self.category;
            let name = category.name();
            let item = div()
                .id(name)
                .role(Role::Tab)
                .aria_label(name)
                .aria_selected(selected)
                .flex()
                .items_center()
                .gap_3()
                .h(px(40.))
                .px_3()
                .rounded(theme::RADIUS)
                .cursor_pointer()
                .text_size(px(16.))
                .line_height(px(24.))
                .map(|item| match selected {
                    true => item.bg(theme::white(0.08)).font_weight(FontWeight::SEMIBOLD),
                    false => item.text_color(rgb(theme::TEXT_SOFT)).hover(|style| style.bg(theme::white(0.04))),
                })
                .child(icon(category.icon()))
                .child(name)
                .on_click(cx.listener(move |page, _: &ClickEvent, _, cx| {
                    page.category = category;
                    page.result = None;
                    page.scroller.to_top();
                    cx.notify();
                }));
            list = list.child(focus_target(item, name, window, cx));
        }
        list
    }

    fn controller(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let status = match cx.global::<gamepad::Pads>().connected {
            true => "While you use a controller. One is connected.",
            false => "No controller connected. Xbox controllers work directly, others through Steam Input.",
        };
        let hints = Switch::new(
            "hints",
            "Show controller button hints",
            cx.global::<Settings>().controller_hints,
            |on, _, cx| {
                let mut settings = cx.global::<Settings>().clone();
                settings.controller_hints = on;
                settings.save();
                cx.set_global(settings);
            },
        );
        const BUTTONS: [(&str, &str); 9] = [
            ("D-pad, left stick", "Move between items"),
            ("A", "Select"),
            ("B", "Back, or close a dialog"),
            ("Y", "Refresh"),
            ("LB, RB", "Previous and next section"),
            ("LT, RT", "Page up and down"),
            ("Right stick", "Scroll"),
            ("View", "Search"),
            ("Menu", "Settings"),
        ];
        let guide = BUTTONS.map(|(button, action)| {
            div().flex().gap_4().child(strong(button).flex_none().w(px(160.))).child(soft(action))
        });
        vec![
            setting(icon::GAME, "Show button hints", status).child(hints).into_any_element(),
            Expander::new("Controller buttons", div().flex().flex_col().gap_2().children(guide)).on_panel().into_any_element(),
        ]
    }

    fn games(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let loading = self.library.read(cx).loading;
        let refresh = Button::new("refresh game info")
            .label("Refresh")
            .disabled(loading)
            .on_click(cx.listener(|page, _, _, cx| page.load_game_info(false, cx)));
        let clear = Button::new("clear game info")
            .label("Clear")
            .disabled(loading)
            .on_click(cx.listener(|page, _, _, cx| page.load_game_info(true, cx)));
        let text = "From the public stores of Microsoft and Steam. The copy on this PC is used for a week, and offline.";
        vec![
            setting(icon::PICTURE, "Covers, artwork and descriptions", text)
                .child(refresh)
                .child(clear)
                .into_any_element(),
        ]
    }

    fn storage(&self) -> Vec<AnyElement> {
        let folder = Button::new("data folder")
            .label("Open folder")
            .on_click(|_, _, cx| desktop::open_folder(&settings::folder(), cx));
        let copy = Button::new("copy converter")
            .icon(icon::COPY)
            .name("Copy the command")
            .on_click(|_, _, cx| desktop::copy(cli::describe(), cx));
        vec![
            setting(icon::HISTORY, "Backups and app data", settings::folder().display().to_string())
                .child(folder)
                .into_any_element(),
            setting(icon::COMMAND, "Converter", cli::describe()).child(copy).into_any_element(),
        ]
    }

    fn about(&self, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let name = div()
            .flex()
            .items_center()
            .gap_5()
            .pb_4()
            .child(logo::green(px(64.), window))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(title("Savebridge".into(), 3).text_size(px(20.)).line_height(px(28.)))
                    .child(caption(concat!("Version ", env!("CARGO_PKG_VERSION")))),
            )
            .children(cx.global::<Update>().0.clone().map(|version| {
                Button::new("update")
                    .label(format!("Download {version}"))
                    .trailing(icon::LINK)
                    .on_click(|_, _, cx| cx.open_url(updates::DOWNLOAD))
            }));
        let section = |title: &'static str, text: &'static str| {
            div().flex().flex_col().gap_1().pt_4().child(strong(title)).child(soft(text)).into_any_element()
        };
        let link = |id: &'static str, name: &'static str, address: String| {
            Button::new(id).label(name).trailing(icon::LINK).on_click(move |_, _, cx| cx.open_url(&address))
        };
        vec![
            name.into_any_element(),
            body("Moves game saves between Steam, Xbox PC and PlayStation, and between accounts.").pb_2().into_any_element(),
            NoticeBar::new(
                "disclaimer",
                Notice::new(
                    Severity::Warning,
                    "Use it at your own risk",
                    "Savebridge is a fan project, not affiliated with Microsoft, Valve, Sony or any game publisher. It \
                     backs up everything it changes and checks what it writes, but it does edit save files. Only use \
                     saves you have the right to use, and don't use it to cheat in online modes.",
                ),
            )
            .into_any_element(),
            section(
                "How it works",
                "This app is a front end for the Savebridge converter, which you can also use from the command line. \
                 Xbox saves are written as new versions, which upload the next time the game runs online. Capcom games \
                 encrypt saves per account, so the Xbox version must have saved once before you copy a save into it.",
            ),
            section(
                "Privacy",
                "Your saves stay on this PC. The app goes online for artwork and descriptions from the Microsoft Store \
                 and Steam, for community saves and news of updates from GitHub, and for your own Xbox profile if you \
                 sign in.",
            ),
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .pt_6()
                .child(link("source", "Source code", PROJECT.into()))
                .child(link("report", "Report a problem", format!("{PROJECT}/issues")))
                .child(link("research", "How saves work", format!("{PROJECT}/blob/main/research.md")))
                .child(link("license", "Licences", format!("{PROJECT}/blob/main/THIRD_PARTY_NOTICES.md")))
                .into_any_element(),
        ]
    }
}

/// A setting with its icon, name and explanation. What changes it goes at the end.
fn setting(glyph: char, name: &'static str, text: impl Into<SharedString>) -> Div {
    let name = label(name).text_size(px(16.)).line_height(px(24.));
    row().bg(rgb(theme::ROW)).child(icon(glyph)).child(div().flex().flex_col().flex_1().min_w_0().child(name).child(caption(text)))
}

impl Page for SettingsPage {
    fn refresh(&mut self, _: &mut Window, _: &mut Context<Self>) {}
}

impl Render for SettingsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let settings = match self.category {
            Category::Controller => self.controller(cx),
            Category::Games => self.games(cx),
            Category::Storage => self.storage(),
            Category::About => self.about(window, cx),
        };
        let content = div()
            .flex()
            .flex_col()
            .gap_2()
            .px_8()
            .pt_6()
            .pb_8()
            .child(div().pb_4().child(subheading(self.category.name())))
            .children(settings)
            .children(self.result.clone().map(|notice| NoticeBar::new("settings result", notice)));
        let content = motion::fade_in(content, self.category.name(), motion::PICTURE);
        let close = Button::new("close settings")
            .icon(icon::CLOSE)
            .name("Close")
            .height(36.)
            .quiet()
            .on_click(|_, window, cx| shell::close_settings(window, cx));
        div()
            .relative()
            .size_full()
            .flex()
            .child(self.categories(window, cx))
            .child(div().flex_1().min_w_0().h_full().child(self.scroller.show("settings", content)))
            .child(div().absolute().top_4().right_4().child(close))
    }
}
