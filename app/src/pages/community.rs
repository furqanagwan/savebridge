//! Saves that other players shared.

use gpui::{
    AnyElement, ClickEvent, Context, ElementId, Entity, IntoElement, ParentElement, Role, Styled, Window, div, prelude::*, px, rgb,
};

use super::{Loaded, Page, empty, frame, game::GameTab, thumbnail};
use crate::{
    controls::{Button, Notice, NoticeBar, Scroller, Tabs, busy, caption, chip, focus_target, heading, icon, row, soft, strong},
    services::{
        cli,
        library::Library,
        models::{CommunitySave, PLATFORMS, size_text},
    },
    shell,
    theme::{self, icon},
};

pub const HOW_TO_SHARE: &str = "https://github.com/furqanagwan/savebridge/blob/main/saves/README.md";

pub struct CommunityPage {
    library: Entity<Library>,
    saves: Loaded<Vec<CommunitySave>>,
    /// An index into `PLATFORMS`, after "All".
    platform: usize,
    scroller: Scroller,
}

impl CommunityPage {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let library = Library::shared(cx);
        cx.observe(&library, |_, _, cx| cx.notify()).detach();
        let mut page = Self { library, saves: Loaded::default(), platform: 0, scroller: Scroller::new(cx) };
        page.load(cx);
        page
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        Loaded::load(self, |page| &mut page.saves, || cli::json(&["community", "list"]), cx);
    }

    fn save(&self, save: &CommunitySave, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let picture = self.library.read(cx).find(&save.game).and_then(|game| game.meta.header.clone());
        let id = ElementId::Name(format!("save {}", save.id).into());
        let game = save.game.clone();
        let entry = row()
            .id(id.clone())
            .role(Role::Link)
            .aria_label(format!("{}: {}", save.game_name, save.title))
            .cursor_pointer()
            .hover(|style| style.bg(rgb(theme::ROW_HOVER)))
            .child(thumbnail(picture.as_deref()))
            .child(description(save, true).flex_1().min_w_0())
            .child(icon(icon::NEXT).text_size(px(12.)))
            .on_click(move |_: &ClickEvent, window, cx| shell::open_game(game.clone(), GameTab::Community, window, cx));
        focus_target(entry, id, window, cx)
    }
}

/// What a shared save is, who made it and where it was tested.
pub fn description(save: &CommunitySave, name_game: bool) -> gpui::Div {
    let title = if name_game { format!("{}: {}", save.game_name, save.title) } else { save.title.to_string() };
    let tested = !save.tested.is_empty();
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(chip(save.badge(), theme::CONTROL_HOVER))
                .child(strong(title).min_w_0()),
        )
        .child(caption(save.byline()))
        .when(!save.description.is_empty(), |text| text.child(soft(save.description.clone())))
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .when(tested, |line| line.child(icon(icon::CHECK).text_size(px(12.)).text_color(rgb(theme::GREEN_TEXT))))
                .child(caption(format!("{} · {}", save.tested_text(), size_text(save.size)))),
        )
}

pub fn share_button(id: &'static str) -> Button {
    Button::new(id).label("Share a save").trailing(icon::LINK).on_click(|_, _, cx| cx.open_url(HOW_TO_SHARE))
}

impl Page for CommunityPage {
    fn refresh(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.load(cx);
    }
}

impl Render for CommunityPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let platforms = Tabs::new(
            "Platform",
            std::iter::once("All").chain(PLATFORMS.map(|(_, name, _)| name)),
            self.platform,
            cx.processor(|page: &mut Self, index: usize, _, cx| {
                page.platform = index;
                page.scroller.to_top();
                cx.notify();
            }),
        );
        let wanted = self.platform.checked_sub(1).map(|index| PLATFORMS[index].0);
        let mut list: Vec<AnyElement> = Vec::new();
        if let Some(saves) = self.saves.value.clone() {
            for save in saves.iter().filter(|save| wanted.is_none_or(|wanted| save.platform == wanted)) {
                list.push(self.save(save, window, cx).into_any_element());
            }
            if list.is_empty() {
                list.push(
                    empty(match saves.is_empty() {
                        true => "Nobody has shared a save yet. Yours could be the first.",
                        false => "No saves from this platform yet.",
                    })
                    .into_any_element(),
                );
            }
        }
        let content = div()
            .gap_5()
            .child(
                div()
                    .flex()
                    .items_end()
                    .justify_between()
                    .gap_8()
                    .child(
                        div().flex().flex_col().gap_2().max_w(px(760.)).child(heading("Community saves")).child(soft(
                            "Saves that players shared, with who made them, the game version and where they were \
                             tested. Pick one to import it.",
                        )),
                    )
                    .child(share_button("share a save")),
            )
            .child(div().flex().child(platforms))
            .children(self.saves.error.clone().map(|error| {
                NoticeBar::new("community error", Notice::error("Couldn't load community saves", error))
            }))
            .when(self.saves.busy() && self.saves.value.is_none(), |content| content.child(busy("Loading…")))
            .child(div().flex().flex_col().gap_2().children(list));
        frame(&self.scroller, content, cx)
    }
}
