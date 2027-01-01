//! What the buttons on a game's page do.

use std::path::PathBuf;

use gpui::{AppContext, AsyncWindowContext, Context, PathPromptOptions, SharedString, Window};

use super::{GamePage, ask};
use crate::{
    controls::{Notice, Severity},
    services::{
        cli, desktop,
        models::{Backup, Download, Readiness, Store},
        writes::{BACKED_UP, Written, preview_and_run},
    },
    shell::{self, Body, Question},
};

/// A write into a store, after a look at what that store needs.
struct Plan {
    args: Vec<String>,
    target: Store,
    /// Where the saves come from, if that is the other store on this PC.
    source: Option<Store>,
    question: String,
}

impl GamePage {
    /// Which saves to write, and how.
    fn write_options(&self, cx: &Context<Self>) -> Vec<String> {
        let mut args = Vec::new();
        if !self.selected.is_empty() {
            let keys: Vec<&str> = self.selected.iter().map(SharedString::as_ref).collect();
            args.extend(["--only".into(), keys.join(",")]);
        } else if self.optional {
            args.push("--all".into());
        }
        let slots = self.slots.read(cx).text().trim();
        if !slots.is_empty() {
            args.extend(["--slot-map".into(), slots.to_string()]);
        }
        args.extend(self.account_args());
        args
    }

    pub(super) fn copy(&mut self, source: Store, window: &mut Window, cx: &mut Context<Self>) {
        let target = source.other();
        let direction = format!("{}-to-{}", source.id(), target.id());
        let mut args = vec!["convert".to_string(), self.id.to_string(), direction];
        args.extend(self.write_options(cx));
        let question = format!("Copy {} saves to {}?", source.name(), target.name());
        let plan = Plan { args, target, source: Some(source), question };
        self.work(window, cx, async move |page, cx| page.write(plan, cx).await);
    }

    pub(super) fn import(&mut self, target: Store, folder: bool, window: &mut Window, cx: &mut Context<Self>) {
        let options = self.write_options(cx);
        self.work(window, cx, async move |page, cx| {
            let path = pick(folder, cx).await?;
            let mut args = import_args(&page.id, path.display().to_string(), target);
            args.extend(options);
            let question = format!("Import this save into {}?", target.name());
            page.write(Plan { args, target, source: None, question }, cx).await
        });
    }

    /// Puts the saves of a store into a copy of the player's own PlayStation export.
    pub(super) fn to_playstation(&mut self, source: Store, folder: bool, window: &mut Window, cx: &mut Context<Self>) {
        const NOTE: &str = "Your export stays as it is. The copy goes into a new folder next to it.";
        let options = self.write_options(cx);
        self.work(window, cx, async move |page, cx| {
            let export = pick(folder, cx).await?.display().to_string();
            let words = ["export", &page.id, "--from", source.id(), "--into", &export];
            let args = words.into_iter().map(String::from).chain(options).collect();
            let question = format!("Copy {} saves to PlayStation?", source.name());
            Some(preview_and_run(args, question.into(), "Write", NOTE, cx).await)
        });
    }

    pub(super) fn import_shared(&mut self, save: String, target: Store, window: &mut Window, cx: &mut Context<Self>) {
        self.work(window, cx, async move |page, cx| {
            let download = match ask::<Download, _>(["community", "get", &save], &[], cx).await {
                Ok(download) => download,
                Err(e) => return Some(Written::failed("Couldn't download the save", e)),
            };
            let mut args = import_args(&page.id, download.path, target);
            args.extend(page.accounts.clone());
            let question = format!("Import this community save into {}?", target.name());
            page.write(Plan { args, target, source: None, question }, cx).await
        });
    }

    pub(super) fn restore(&mut self, backup: &Backup, window: &mut Window, cx: &mut Context<Self>) {
        let args = vec!["restore".to_string(), self.id.to_string(), backup.name.clone()];
        let question = format!("Restore the {} saves from {}?", backup.store().name(), backup.time);
        self.work(window, cx, async move |_, cx| {
            Some(preview_and_run(args, question.into(), "Restore", BACKED_UP, cx).await)
        });
    }

    /// Shows what the converter makes of a file, without writing anything.
    pub(super) fn inspect(&mut self, folder: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.work(window, cx, async move |page, cx| {
            let path = pick(folder, cx).await?.display().to_string();
            let args = ["inspect".to_string(), path, "--game".into(), page.id];
            let report = cx.background_spawn(async move { cli::run(&args) }).await;
            if !report.ok {
                return Some(Written::failed("Couldn't inspect the save", report.reason()));
            }
            let question = Question {
                title: "What this save is".into(),
                body: Body::Report(report.output.clone().into()),
                note: "The report has no personal details, so you can add it to a problem report.".into(),
                confirm: "Copy report".into(),
                cancel: "Close".into(),
            };
            if shell::ask(question, cx).await {
                cx.update(|_, cx| desktop::copy(report.output, cx)).ok();
            }
            None
        });
    }

    /// Runs one job at a time, and shows how it ended. `None` means there is nothing to say.
    fn work<F>(&mut self, window: &mut Window, cx: &mut Context<Self>, job: F)
    where
        F: AsyncFnOnce(Job, &mut AsyncWindowContext) -> Option<Written> + 'static,
    {
        if self.working.is_some() {
            return;
        }
        let this = Job { id: self.id.to_string(), accounts: self.account_args() };
        self.result = None;
        self.working = Some(cx.spawn_in(window, async move |page, cx| {
            let ended = job(this, cx).await;
            page.update(cx, |page, cx| {
                page.working = None;
                if let Some(written) = ended {
                    page.show(written, cx);
                }
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    fn show(&mut self, written: Written, cx: &mut Context<Self>) {
        if !written.log.is_empty() {
            self.details = written.log.into();
        }
        if written.done {
            let id = self.id.clone();
            self.library.update(cx, |library, cx| library.refresh_location(&id, cx));
            self.selected.clear();
            self.read_saves(false, cx);
            self.open_tab(self.tab, cx);
        }
        self.result = written.notice;
        self.made = written.folder;
        self.page.to_top();
    }
}

/// What a job needs to know of the page that started it.
struct Job {
    id: String,
    accounts: Vec<String>,
}

impl Job {
    /// Looks at what the target needs, then previews the change, asks, and writes.
    async fn write(self, plan: Plan, cx: &mut AsyncWindowContext) -> Option<Written> {
        let mut words = vec!["check", &self.id, "--to", plan.target.id()];
        if let Some(source) = plan.source {
            words.extend(["--from", source.id()]);
        }
        let args: Vec<String> = words.into_iter().map(String::from).chain(self.accounts).collect();
        let check = cx.background_spawn(async move { cli::json::<Readiness, _>(&args) }).await;
        Some(match check {
            Err(e) => Written::failed("Couldn't check what this needs", e),
            Ok(readiness) if !readiness.ready => Written {
                notice: Some(Notice::new(Severity::Warning, "This needs something first", readiness.steps())),
                ..Written::default()
            },
            Ok(_) => preview_and_run(plan.args, plan.question.into(), "Write", BACKED_UP, cx).await,
        })
    }
}

fn import_args(game: &str, path: String, target: Store) -> Vec<String> {
    vec!["import".into(), game.into(), path, "--to".into(), target.id().into()]
}

/// Asks for a folder or a file. `None` when the user closes the dialog.
async fn pick(folder: bool, cx: &mut AsyncWindowContext) -> Option<PathBuf> {
    let options = PathPromptOptions { files: !folder, directories: folder, multiple: false, prompt: None };
    let picked = cx.update(|_, cx| cx.prompt_for_paths(options)).ok()?;
    picked.await.ok()?.ok()??.pop()
}
