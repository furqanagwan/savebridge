//! Every supported game.

use gpui::{
    Context, Entity, IntoElement, ParentElement, SharedString, Styled, Subscription, Window, div, prelude::*, px,
};

use super::{Page, empty, frame, home::saved, tiles};
use crate::{
    controls::{Button, Notice, NoticeBar, Scroller, Select, Tabs, busy, soft},
    services::{
        library::{Game, Library},
        local_time::year_of,
        models::Status,
    },
    theme::icon,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Filter {
    All,
    Installed,
    Saves,
    Verified,
}

impl Filter {
    const ALL: [Self; 4] = [Self::All, Self::Installed, Self::Saves, Self::Verified];

    fn name(self) -> &'static str {
        match self {
            Self::All => "All games",
            Self::Installed => "Installed",
            Self::Saves => "Have saves",
            Self::Verified => "Verified",
        }
    }

    fn keeps(self, game: &Game) -> bool {
        match self {
            Self::All => true,
            Self::Installed => game.on_steam() || game.on_xbox(),
            Self::Saves => game.has_saves(),
            Self::Verified => game.info.status() == Status::Verified,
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
            filter: Filter::All,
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

    fn finds(&self, game: &Game) -> bool {
        game.info.name.to_lowercase().contains(&self.search) || game.info.id.contains(&self.search)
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
        let mut shown: Vec<&Game> = games.iter().filter(|game| self.filter.keeps(game) && self.finds(game)).collect();
        self.sort.apply(&mut shown);
        let count = match (shown.len(), games.len()) {
            (_, 0) => String::new(),
            (some, all) if some == all => format!("{all} games"),
            (some, all) => format!("{some} of {all} games"),
        };

        let filter = Filter::ALL.iter().position(|filter| *filter == self.filter).unwrap_or(0);
        let filters = Tabs::new(
            "Games to show",
            Filter::ALL.map(Filter::name),
            filter,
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
            .round()
            .disabled(loading)
            .on_click(cx.listener(|page, _, window, cx| page.refresh(window, cx)));
        let bar = |left: gpui::AnyElement, right: gpui::AnyElement| {
            div().flex().items_center().justify_between().gap_4().child(left).child(right)
        };
        let status = if loading { busy("Loading…").into_any_element() } else { soft(count).into_any_element() };
        let content = div()
            .gap(px(20.))
            .child(bar(filters.into_any_element(), refresh.into_any_element()))
            .child(bar(sorts.pill(icon::SORT).into_any_element(), status))
            .children(error.map(|error| NoticeBar::new("library error", Notice::error("Something went wrong", error))))
            .map(|content| {
                if shown.is_empty() && !games.is_empty() {
                    content.child(empty(if self.search.is_empty() { "No games here yet." } else { "No game with that name." }))
                } else {
                    let sort = self.sort;
                    content.child(tiles(shown.into_iter().map(|game| (game, sort.detail(game))), window, cx))
                }
            });
        frame(&self.scroller, content, cx)
    }
}
