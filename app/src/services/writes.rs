//! Every change to a save goes the same way: a dry run, a dialog that shows exactly
//! what will change, then the real run, which backs up first and verifies after.

use gpui::{AppContext, AsyncWindowContext, SharedString};

use super::{cli, models::Changes};
use crate::{
    controls::{Notice, Severity},
    shell::{self, Body, Question},
};

pub struct Written {
    pub done: bool,
    /// What to tell the user. Nothing when they cancelled.
    pub notice: Option<Notice>,
    /// Everything that the converter said about it.
    pub log: String,
}

impl Written {
    pub fn failed(title: &'static str, reason: impl ToString) -> Self {
        Self { done: false, notice: Some(Notice::error(title, reason)), log: String::new() }
    }
}

pub async fn preview_and_run(
    args: Vec<String>,
    title: SharedString,
    confirm: &'static str,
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
        note: "The current saves are backed up first. Close the game before you continue.".into(),
        confirm: confirm.into(),
        cancel: "Cancel".into(),
    };
    if !shell::ask(question, cx).await {
        return Written { done: false, notice: None, log };
    }
    match run(false, cx).await {
        Ok(done) => {
            let count = done.saves.len();
            let what = format!("{count} save{} written and checked.", if count == 1 { "" } else { "s" });
            let message = [&[what], &done.next[..]].concat().join(" ");
            Written { done: true, notice: Some(Notice::new(Severity::Success, "Done", message)), log: done.log() }
        }
        Err(e) => Written { log, ..Written::failed("Something went wrong", e) },
    }
}
