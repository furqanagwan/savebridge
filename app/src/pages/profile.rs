//! The signed-in Xbox user, their games and their achievements. Read only.

use gpui::{
    App, AppContext, ClickEvent, Context, Div, Entity, IntoElement, ObjectFit, ParentElement, Pixels, Role, SharedString,
    Styled, Window, div, prelude::*, px, rgb, size,
};

use super::{Loaded, Page, empty, frame};
use crate::{
    controls::{
        Button, Expander, Notice, NoticeBar, Scroller, TextInput, art, busy, caption, focus_target, heading, icon, progress, soft,
        strong, subheading,
    },
    services::xbox_live::{Achievement, Title, XboxLive},
    shell::page_left,
    theme::{self, icon},
};

pub const ABOUT_ACHIEVEMENTS: &str = "Title-managed achievements are awarded by the game itself. Many games check them \
again when a save loads, so some can unlock after you copy or import one.\n\nEvent-based achievements are counted by \
Xbox Live while you play, so a save can't carry them: you have to play those parts again. Halo: The Master Chief \
Collection and Forza Horizon 3 work this way.\n\nsavebridge only reads your achievements. It never changes them.";

pub struct ProfilePage {
    xbox: Entity<XboxLive>,
    /// Whose games these are.
    user: Option<String>,
    titles: Loaded<Vec<Title>>,
    chosen: Option<Title>,
    achievements: Loaded<Vec<Achievement>>,
    search: Entity<TextInput>,
    page: Scroller,
    titles_list: Scroller,
    achievements_list: Scroller,
}

impl ProfilePage {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let xbox = XboxLive::shared(cx);
        cx.observe(&xbox, |page, _, cx| page.user_changed(cx)).detach();
        let search = cx.new(|cx| TextInput::new("Search your games", "Search your games", cx).pill(icon::SEARCH));
        cx.subscribe(&search, |page, _, _, cx| {
            page.titles_list.to_top();
            cx.notify();
        })
        .detach();
        let mut page = Self {
            xbox,
            user: None,
            titles: Loaded::default(),
            chosen: None,
            achievements: Loaded::default(),
            search,
            page: Scroller::new(cx),
            titles_list: Scroller::new(cx),
            achievements_list: Scroller::new(cx),
        };
        page.user_changed(cx);
        page
    }

    fn user_changed(&mut self, cx: &mut Context<Self>) {
        let user = self.xbox.read(cx).profile().map(|profile| profile.xuid.clone());
        if self.user != user {
            self.user = user;
            self.titles = Loaded::default();
            self.chosen = None;
            self.achievements = Loaded::default();
            self.load_titles(cx);
        }
        cx.notify();
    }

    fn load_titles(&mut self, cx: &mut Context<Self>) {
        let Some(session) = self.xbox.read(cx).session() else { return };
        let work = move || {
            let mut titles = session.titles()?;
            titles.retain(|title| title.achievement.as_ref().is_some_and(|progress| progress.any()));
            Ok(titles)
        };
        Loaded::load(self, |page| &mut page.titles, work, cx);
    }

    fn choose(&mut self, title: Title, cx: &mut Context<Self>) {
        if self.chosen.as_ref().is_none_or(|chosen| chosen.title_id != title.title_id) {
            self.achievements = Loaded::default();
            self.achievements_list.to_top();
        }
        self.chosen = Some(title);
        self.load_achievements(cx);
    }

    fn load_achievements(&mut self, cx: &mut Context<Self>) {
        let (Some(session), Some(title)) = (self.xbox.read(cx).session(), &self.chosen) else { return };
        let title = title.title_id.clone();
        Loaded::load(self, |page| &mut page.achievements, move || session.achievements(&title), cx);
    }

    fn header(&self, cx: &mut Context<Self>) -> Div {
        let xbox = self.xbox.read(cx);
        let (profile, signing_in) = (xbox.profile().cloned(), xbox.busy);
        let name = profile.as_ref().map_or("Xbox profile".into(), |profile| profile.gamertag.clone());
        let text = match &profile {
            Some(profile) => format!("{} Gamerscore", thousands(profile.gamerscore)),
            None => "Sign in to see your games and achievements.".into(),
        };
        let picture = profile.as_ref().and_then(|profile| profile.picture.as_deref());
        let side = px(72.);
        let avatar = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(side)
            .rounded_full()
            .bg(rgb(theme::CONTROL))
            .map(|avatar| match art(picture, size(side, side), ObjectFit::Cover) {
                Some(art) => avatar.child(art.rounded_full()),
                None => avatar.child(icon(icon::CONTACT).text_size(px(28.)).line_height(px(32.))),
            });
        let button = match &profile {
            Some(_) => Button::new("sign out")
                .label("Sign out")
                .on_click(cx.listener(|page, _, _, cx| page.xbox.update(cx, |xbox, cx| xbox.sign_out(cx)))),
            None => Button::new("sign in").label("Sign in with Microsoft").primary().disabled(signing_in).on_click(
                cx.listener(|page, _, window, cx| page.xbox.update(cx, |xbox, cx| xbox.sign_in(window, cx))),
            ),
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap_5()
            .child(avatar)
            .child(div().flex().flex_col().flex_1().min_w_0().child(heading(name)).child(soft(text)))
            .when(signing_in, |header| header.child(busy("Signing in…")))
            .child(button)
    }

    fn signed_out(&self, error: Option<SharedString>, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let content = div()
            .gap_6()
            .child(self.header(cx))
            .children(error.map(|error| NoticeBar::new("sign-in error", Notice::error("Xbox sign-in", error))))
            .child(
                div().flex().flex_col().gap_4().max_w(px(760.)).child(soft(
                    "Signing in uses Microsoft's own page. savebridge then reads your gamertag, your games and your \
                     achievements, and nothing else. This Windows user stays signed in; signing out forgets it. You \
                     don't need it to copy saves.",
                )),
            )
            .child(div().max_w(px(760.)).child(Expander::new("Achievements and copied saves", soft(ABOUT_ACHIEVEMENTS))));
        frame(&self.page, content, cx)
    }

    fn signed_in(&self, error: Option<SharedString>, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let search = self.search.read(cx).text().trim().to_lowercase();
        let found: Vec<Title> = match &self.titles.value {
            Some(titles) => {
                titles.iter().filter(|title| title.name.to_lowercase().contains(&search)).cloned().collect()
            }
            None => Vec::new(),
        };
        let games = div()
            .flex()
            .flex_col()
            .flex_none()
            .gap_4()
            .w(px(380.))
            .child(self.search.clone())
            .map(|column| match (&self.titles.value, &self.titles.error) {
                (None, Some(error)) => {
                    column.child(NoticeBar::new("games error", Notice::error("Couldn't load your games", error)))
                }
                (None, None) => column.child(busy("Loading your games…")),
                _ if found.is_empty() => column.child(empty("No game with that name.")),
                _ => column.child(self.title_list(found, cx)),
            });
        let chosen = self.chosen.as_ref();
        let summary = match (chosen, &self.achievements.value) {
            (None, _) => "Its achievements appear here, with the ones a copied save can still unlock.".to_string(),
            (Some(title), Some(list)) => format!("{}. {}", title.progress_text(), kinds(list)),
            (Some(title), None) => title.progress_text(),
        };
        let details = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap_4()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(subheading(chosen.map_or("Pick a game".into(), |title| title.name.clone())))
                    .child(soft(summary)),
            )
            .map(|column| match (&self.achievements.value, &self.achievements.error) {
                (_, Some(error)) => column.child(NoticeBar::new(
                    "achievements error",
                    Notice::error("Couldn't load the achievements", error),
                )),
                (Some(list), _) if list.is_empty() => column.child(empty("This game has no achievements.")),
                (Some(_), _) => column.child(self.achievement_list(cx)),
                _ if self.achievements.busy() => column.child(busy("Loading achievements…")),
                _ => column,
            });
        div()
            .size_full()
            .pt(theme::TITLE_BAR + px(16.))
            .pl(page_left(cx))
            .pr(theme::PAGE_RIGHT)
            .flex()
            .flex_col()
            .gap_6()
            .child(self.header(cx))
            .children(error.map(|error| NoticeBar::new("sign-in error", Notice::error("Xbox sign-in", error))))
            .child(div().flex().flex_1().min_h_0().gap_8().child(games).child(details))
    }

    fn title_list(&self, titles: Vec<Title>, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let chosen = self.chosen.as_ref().map(|title| title.title_id.clone());
        let count = titles.len();
        let rows = cx.processor(move |_: &mut Self, range: std::ops::Range<usize>, window, cx| {
            let mut rows = Vec::new();
            for title in &titles[range] {
                let selected = chosen.as_deref() == Some(&title.title_id);
                rows.push(title_row(title, selected, window, cx));
            }
            rows
        });
        div().flex_1().min_h_0().child(self.titles_list.list("games", count, rows))
    }

    fn achievement_list(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let list = self.achievements.value.clone().unwrap_or_default();
        let rows = move |range: std::ops::Range<usize>, window: &mut Window, cx: &mut App| {
            range.map(|index| achievement_row(index, &list[index], window, cx)).collect::<Vec<_>>()
        };
        let count = self.achievements.value.as_ref().map_or(0, |list| list.len());
        let _ = cx;
        div().flex_1().min_h_0().child(self.achievements_list.list("achievements", count, rows))
    }
}

fn title_row(title: &Title, selected: bool, window: &mut Window, cx: &mut Context<ProfilePage>) -> Div {
    let side = px(48.);
    let id = SharedString::from(format!("title {}", title.title_id));
    let entry = div()
        .id(gpui::ElementId::Name(id.clone()))
        .role(Role::ListBoxOption)
        .aria_label(format!("{}, {}", title.name, title.progress_text()))
        .aria_selected(selected)
        .flex()
        .items_center()
        .gap_3()
        .h(px(72.))
        .px_3()
        .rounded(theme::RADIUS)
        .cursor_pointer()
        .bg(rgb(if selected { theme::CONTROL } else { theme::ROW }))
        .hover(|style| style.bg(rgb(theme::CONTROL)))
        .child(square(title.display_image.as_deref(), side))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap_1()
                .child(strong(title.name.clone()).truncate())
                .child(caption(title.progress_text()).truncate())
                .child(progress(title.achievement.as_ref().map_or(0., |progress| progress.fraction()))),
        )
        .on_click({
            let title = title.clone();
            cx.listener(move |page, _: &ClickEvent, _, cx| page.choose(title.clone(), cx))
        });
    div().w_full().pb_2().pr_4().child(focus_target(entry, gpui::ElementId::Name(id), window, cx))
}

/// One achievement. The rows are focus targets so that a controller can walk down the list.
pub fn achievement_row(index: usize, achievement: &Achievement, window: &mut Window, cx: &mut App) -> Div {
    let entry = div()
        .id(("achievement", index))
        .role(Role::ListItem)
        .aria_label(format!(
            "{}, {}, {}, {} G. {}",
            achievement.name,
            achievement.state,
            achievement.kind(),
            achievement.gamerscore,
            achievement.text
        ))
        .flex()
        .items_center()
        .gap_4()
        .h(px(88.))
        .px_4()
        .rounded(theme::RADIUS)
        .bg(rgb(theme::ROW))
        .child(square(achievement.picture.as_deref(), px(56.)).when(!achievement.unlocked, |art| art.opacity(0.45)))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .child(strong(achievement.name.clone()).truncate())
                .child(caption(achievement.text.clone()).line_clamp(2))
                .child(caption(format!("{} · {}", achievement.state, achievement.kind()))),
        )
        .when(achievement.gamerscore > 0, |row| row.child(strong(format!("{} G", achievement.gamerscore)).flex_none()));
    div().w_full().pb_2().pr_4().child(focus_target(entry, ("achievement", index), window, cx))
}

fn square(url: Option<&str>, side: Pixels) -> Div {
    div()
        .flex_none()
        .size(side)
        .rounded(px(6.))
        .bg(rgb(theme::TILE))
        .children(art(url, size(side, side), ObjectFit::Cover).map(|art| art.rounded(px(6.))))
}

/// Which achievements an imported save can still unlock.
pub fn kinds(list: &[Achievement]) -> String {
    let events = list.iter().filter(|achievement| !achievement.by_game).count();
    match (events, list.len()) {
        (_, 0) => String::new(),
        (0, _) => "All are title-managed: the game awards them itself, so a copied save can unlock some.".into(),
        (events, all) if events == all => {
            "All are event-based: Xbox Live counts them from play, so a copied save can't unlock them.".into()
        }
        (events, all) => format!(
            "{events} are event-based, which a copied save can't unlock; {} are title-managed, which it can.",
            all - events
        ),
    }
}

fn thousands(number: u64) -> String {
    let digits = number.to_string();
    let groups: Vec<&str> = digits.as_bytes().rchunks(3).rev().map(|group| std::str::from_utf8(group).unwrap()).collect();
    groups.join(",")
}

impl Page for ProfilePage {
    fn refresh(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.load_titles(cx);
        self.load_achievements(cx);
    }
}

impl Render for ProfilePage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let error = self.xbox.read(cx).error.clone();
        match self.user {
            Some(_) => self.signed_in(error, cx).into_any_element(),
            None => self.signed_out(error, cx).into_any_element(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_get_separators() {
        assert_eq!(thousands(0), "0");
        assert_eq!(thousands(999), "999");
        assert_eq!(thousands(1_234_567), "1,234,567");
    }
}
