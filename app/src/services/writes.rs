//! Every change to a save goes the same way: a dry run, a dialog that shows exactly
//! what will change, then the real run, which backs up first and verifies after.

use std::path::PathBuf;

use gpui::{AppContext, AsyncWindowContext, SharedString};

use super::{cli, models::Changes};
use crate::{
    controls::{Notice, Severity},
    shell::{self, Body, Question},
};

/// What to know before a write into a store.
pub const BACKED_UP: &str = "The current saves are backed up first. Close the game before you continue.";

#[derive(Default)]
pub struct Written {
    pub done: bool,
    /// What to tell the user. Nothing when they cancelled.
    pub notice: Option<Notice>,
    /// Everything that the converter said about it.
    pub log: String,
    /// The new files, when they aren't in a game's own folder.
    pub folder: Option<PathBuf>,
}

impl Written {
    pub fn failed(title: &'static str, reason: impl ToString) -> Self {
        Self { notice: Some(Notice::error(title, reason)), ..Self::default() }
    }
}

pub async fn preview_and_run(
    args: Vec<String>,
    title: SharedString,
    confirm: &'static str,
    note: &'static str,
    cx: &mut AsyncWindowContext,
) -> Written {
    let run = async |dry: bool, cx: &AsyncWindowContext| -> anyhow::Result<Changes> {
        let mut args = args.clone();
        if dry {
            args.push("--dry-run".into());
        }
        cx.background_spawn(async move { cli::json(&args) }).await
    };
    let preview = match run(true, cx).await {
        Ok(preview) => preview,
        Err(e) => return Written::failed("Nothing was written", e),
    };
    let log = preview.log();
    let question = Question {
        title,
        body: Body::Changes(preview),
        note: note.into(),
        confirm: confirm.into(),
        cancel: "Cancel".into(),
    };
    if !shell::ask(question, cx).await {
        return Written { log, ..Written::default() };
    }
    match run(false, cx).await {
        Ok(done) => {
            let count = done.saves.len();
            let what = format!("{count} save{} written and checked.", if count == 1 { "" } else { "s" });
            let message = [&[what], &done.next[..]].concat().join("\n");
            let export = done.target.as_ref().filter(|target| target.is_export());
            Written {
                done: true,
                notice: Some(Notice::new(Severity::Success, "Done", message)),
                log: done.log(),
                folder: export.map(|target| target.path.clone().into()),
            }
        }
        Err(e) => Written { log, ..Written::failed("Something went wrong", e) },
    }
}
