//! Every backup that was made before a write, and how to put one back.

use gpui::{
    Context, Entity, IntoElement, ParentElement, SharedString, Styled, Task, Window, div, prelude::*, px,
};

use super::{Loaded, Page, empty, frame, thumbnail};
use crate::{
    controls::{Button, Notice, NoticeBar, Scroller, busy, caption, heading, row, soft, strong},
    services::{
        cli, desktop,
        library::Library,
        models::{Backup, size_text},
        settings,
        writes::{BACKED_UP, preview_and_run},
    },
    theme::icon,
};

pub struct BackupsPage {
    library: Entity<Library>,
    backups: Loaded<Vec<Backup>>,
    result: Option<Notice>,
    restoring: Option<Task<()>>,
    scroller: Scroller,
}

impl BackupsPage {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let library = Library::shared(cx);
        // A write on a game's page makes a backup and then looks at the game again.
        cx.observe(&library, |page: &mut Self, library, cx| {
            if !library.read(cx).loading {
                page.load(cx);
            }
        })
        .detach();
        let mut page = Self {
            library,
            backups: Loaded::default(),
            result: None,
            restoring: None,
            scroller: Scroller::new(cx),
        };
        page.load(cx);
        page
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        Loaded::load(self, |page| &mut page.backups, || cli::json(&["backups"]), cx);
    }

    fn restore(&mut self, backup: &Backup, name: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        let args = vec!["restore".to_string(), backup.game.to_string(), backup.name.clone()];
        let question = format!("Restore {name} ({}) from {}?", backup.store().name(), backup.time);
        let game = backup.game.clone();
        self.result = None;
        self.restoring = Some(cx.spawn_in(window, async move |this, cx| {
            let written = preview_and_run(args, question.into(), "Restore", BACKED_UP, cx).await;
            this.update(cx, |page, cx| {
                page.restoring = None;
                page.result = written.notice;
                if written.done {
                    page.library.update(cx, |library, cx| library.refresh_location(&game, cx));
                }
                page.scroller.to_top();
                page.load(cx);
            })
            .ok();
        }));
        cx.notify();
    }
}

impl Page for BackupsPage {
    fn refresh(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.load(cx);
    }
}

impl Render for BackupsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let games = self.library.read(cx).games.clone();
        let mut list = div().flex().flex_col().gap_2();
        if let Some(backups) = self.backups.value.clone() {
            if backups.is_empty() {
                list = list.child(empty("No backups yet. The first one is made before your first copy."));
            }
            for (index, backup) in backups.iter().enumerate() {
                let game = games.iter().find(|game| game.info.id == backup.game);
                let name = game.map_or(backup.game.clone(), |game| game.info.name.clone());
                let detail = format!("{} saves · {} · {}", backup.store().name(), backup.time, size_text(backup.size));
                let restore = Button::new(format!("restore {}", backup.name))
                    .label("Restore")
                    .name(format!("Restore {name}, {detail}"))
                    .disabled(self.restoring.is_some())
                    .on_click({
                        let (backup, name) = (backup.clone(), name.clone());
                        cx.listener(move |page, _, window, cx| page.restore(&backup, name.clone(), window, cx))
                    });
                list = list.child(
                    row()
                        .id(("backup", index))
                        .child(thumbnail(game.and_then(|game| game.meta.header.as_deref())))
                        .child(div().flex().flex_col().flex_1().min_w_0().child(strong(name)).child(caption(detail)))
                        .child(restore),
                );
            }
        }
        let folder = Button::new("backups folder")
            .label("Open folder")
            .icon(icon::OPEN_FOLDER)
            .on_click(|_, _, cx| desktop::open_folder(&settings::backups_folder(), cx));
        let content = div()
            .gap_5()
            .child(
                div()
                    .flex()
                    .items_end()
                    .justify_between()
                    .gap_8()
                    .child(div().flex().flex_col().gap_2().max_w(px(760.)).child(heading("Backups")).child(soft(
                        "Before every write, savebridge zips up the saves it is about to change. Restoring puts a \
                         backup back, and backs up the current saves first, so you can undo that too.",
                    )))
                    .child(folder),
            )
            .children(self.result.clone().map(|notice| {
                NoticeBar::new("restore result", notice).on_close(cx.listener(|page, _, _, cx| {
                    page.result = None;
                    cx.notify();
                }))
            }))
            .children(
                self.backups.error.clone().map(|error| {
                    NoticeBar::new("backups error", Notice::error("Couldn't list backups", error))
                }),
            )
            .when(self.backups.busy() && self.backups.value.is_none(), |content| content.child(busy("Loading…")))
            .child(list);
        frame(&self.scroller, content, cx)
    }
}
