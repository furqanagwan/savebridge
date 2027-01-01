//! Every supported game.

use gpui::{
    Context, Entity, IntoElement, ParentElement, SharedString, Styled, Subscription, Window, div, prelude::*, px,
};

use super::{
    Page, empty, frame,
    games::{tiles, tiles_to_come},
    home::saved,
};
use crate::{
    controls::{Button, Notice, NoticeBar, Scroller, Select, Tabs, body},
    services::{
        library::{Game, Library},
        local_time::year_of,
        models::Status,
    },
    theme::icon,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Shelf {
    All,
    Installed,
    Saves,
}

impl Shelf {
    const ALL: [Self; 3] = [Self::All, Self::Installed, Self::Saves];

    fn name(self) -> &'static str {
        match self {
            Self::All => "All games",
            Self::Installed => "Installed",
            Self::Saves => "With saves",
        }
    }

    fn keeps(self, game: &Game) -> bool {
        match self {
            Self::All => true,
            Self::Installed => game.on_steam() || game.on_xbox(),
            Self::Saves => game.has_saves(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Filter {
    None,
    Verified,
    PlayStation,
}

impl Filter {
    const ALL: [Self; 3] = [Self::None, Self::Verified, Self::PlayStation];

    fn name(self) -> &'static str {
        match self {
            Self::None => "Show everything",
            Self::Verified => "Verified in game",
            Self::PlayStation => "Also for PlayStation saves",
        }
    }

    fn keeps(self, game: &Game) -> bool {
        match self {
            Self::None => true,
            Self::Verified => game.info.status() == Status::Verified,
            Self::PlayStation => game.info.consoles().is_some(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Sort {
    Name,
    Saved,
    Released,
}

impl Sort {
    const ALL: [Self; 3] = [Self::Name, Self::Saved, Self::Released];

    fn name(self) -> &'static str {
        match self {
            Self::Name => "Name",
            Self::Saved => "Last saved",
            Self::Released => "Release date",
        }
    }

    /// Games come sorted by name, and a stable sort keeps that among equals.
    fn apply(self, games: &mut [&Game]) {
        match self {
            Self::Name => {}
            Self::Saved => games.sort_by_key(|game| std::cmp::Reverse(game.last_saved())),
            Self::Released => games.sort_by_key(|game| std::cmp::Reverse(game.meta.released)),
        }
    }

    /// What a tile says last: whatever the games are sorted by.
    fn detail(self, game: &Game) -> SharedString {
        match self {
            Self::Name => game.info.status().text().into(),
            Self::Saved => saved(game),
            Self::Released => {
                game.meta.released.and_then(year_of).map_or(SharedString::default(), |year| year.to_string().into())
            }
        }
    }
}

pub struct LibraryPage {
    library: Entity<Library>,
    shelf: Shelf,
    filter: Filter,
    sort: Sort,
    search: String,
    scroller: Scroller,
    _library_changed: Subscription,
}

impl LibraryPage {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let library = Library::shared(cx);
        let changed = cx.observe(&library, |_, _, cx| cx.notify());
        Self {
            library,
            shelf: Shelf::All,
            filter: Filter::None,
            sort: Sort::Name,
            search: String::new(),
            scroller: Scroller::new(cx),
            _library_changed: changed,
        }
    }

    /// Follows the search field in the title bar.
    pub fn search(&mut self, text: String, cx: &mut Context<Self>) {
        let text = text.to_lowercase();
        if self.search != text {
            self.search = text;
            self.scroller.to_top();
            cx.notify();
        }
    }

    /// The games with saves, newest first.
    pub fn show_recent(&mut self, cx: &mut Context<Self>) {
        (self.shelf, self.filter, self.sort) = (Shelf::Saves, Filter::None, Sort::Saved);
        self.scroller.to_top();
        cx.notify();
    }

    fn finds(&self, game: &Game) -> bool {
        game.info.name.to_lowercase().contains(&self.search) || game.info.id.contains(&self.search)
    }

    fn keeps(&self, game: &Game) -> bool {
        self.shelf.keeps(game) && self.filter.keeps(game) && self.finds(game)
    }
}

impl Page for LibraryPage {
    fn refresh(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.library.update(cx, |library, cx| library.load(true, cx));
    }
}

impl Render for LibraryPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let library = self.library.read(cx);
        let (games, loading, error) = (library.games.clone(), library.loading, library.error.clone());
        let mut shown: Vec<&Game> = games.iter().filter(|game| self.keeps(game)).collect();
        self.sort.apply(&mut shown);
        let count = match (shown.len(), games.len()) {
            (_, 0) => String::new(),
            (some, all) if some == all => format!("{all} games"),
            (some, all) => format!("{some} of {all} games"),
        };

        let shelf = Shelf::ALL.iter().position(|shelf| *shelf == self.shelf).unwrap_or(0);
        let shelves = Tabs::new(
            "Games to show",
            Shelf::ALL.map(Shelf::name),
            shelf,
            cx.processor(|page: &mut Self, index: usize, _, cx| {
                page.shelf = Shelf::ALL[index];
                page.scroller.to_top();
                cx.notify();
            }),
        );
        let filters = Select::new(
            "filter",
            "Filter",
            Filter::ALL.map(Filter::name),
            Filter::ALL.iter().position(|filter| *filter == self.filter),
            cx.processor(|page: &mut Self, index: usize, _, cx| {
                page.filter = Filter::ALL[index];
                page.scroller.to_top();
                cx.notify();
            }),
        );
        let sort = Sort::ALL.iter().position(|sort| *sort == self.sort);
        let sorts = Select::new(
            "sort",
            "Sort by",
            Sort::ALL.map(Sort::name),
            sort,
            cx.processor(|page: &mut Self, index: usize, _, cx| {
                page.sort = Sort::ALL[index];
                page.scroller.to_top();
                cx.notify();
            }),
        );
        let refresh = Button::new("refresh")
            .icon(icon::REFRESH)
            .name("Refresh")
            .height(50.)
            .round()
            .disabled(loading)
            .on_click(cx.listener(|page, _, window, cx| page.refresh(window, cx)));
        let tools = div()
            .flex()
            .items_center()
            .gap_2()
            .child(filters.round(icon::FILTER))
            .child(sorts.pill(icon::SORT))
            .child(div().flex_1())
            .child(body(count));
        let content = div()
            .child(div().flex().items_center().gap_4().child(shelves.bar()).child(refresh))
            .child(tools.pt_6().pb_8())
            .children(error.map(|error| {
                div().pb_6().child(NoticeBar::new("library error", Notice::error("Something went wrong", error)))
            }))
            .map(|content| match (games.is_empty(), shown.is_empty()) {
                (true, _) if loading => content.child(tiles_to_come(12, window, cx)),
                (false, true) => content
                    .child(empty(if self.search.is_empty() { "No games here yet." } else { "No game with that name." })),
                _ => {
                    let sort = self.sort;
                    content.child(tiles(shown.into_iter().map(|game| (game, sort.detail(game))), window, cx))
                }
            });
        frame(&self.scroller, px(96.), content, cx)
    }
}
