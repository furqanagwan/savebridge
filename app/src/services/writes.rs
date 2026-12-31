//! Every change to a save goes the same way: a dry run, a dialog that shows exactly
//! what will change, then the real run, which backs up first and verifies after.

use gpui::{AppContext, AsyncWindowContext, SharedString};

use super::cli::{self, Run};
use crate::{
    controls::{Notice, Severity},
    shell::{self, Question},
};

pub struct Written {
    pub done: bool,
    /// What to tell the user. Nothing when they cancelled.
    pub notice: Option<Notice>,
    /// Everything the converter printed.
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
    let run = async |dry: bool, cx: &AsyncWindowContext| -> Run {
        let mut args = args.clone();
        if dry {
            args.push("--dry-run".into());
        }
        cx.background_spawn(async move { cli::run(&args) }).await
    };
    let preview = run(true, cx).await;
    if !preview.ok {
        return Written { log: preview.text(), ..Written::failed("Nothing was written", preview.reason()) };
    }
    let question = Question {
        title,
        text: preview.output.replace("Dry run: nothing written.", "").trim().to_string().into(),
        note: "The current saves are backed up first. Close the game before you continue.".into(),
        confirm: confirm.into(),
        cancel: "Cancel".into(),
    };
    if !shell::ask(question, cx).await {
        return Written { done: false, notice: None, log: preview.text() };
    }
    let done = run(false, cx).await;
    if !done.ok {
        return Written { log: done.text(), ..Written::failed("Something went wrong", done.reason()) };
    }
    let notice = Notice::new(Severity::Success, "Done", summary(&done.output));
    Written { done: true, notice: Some(notice), log: done.text() }
}

/// The lines of the converter's output that say what happened and what to do next.
fn summary(output: &str) -> String {
    const STARTS: [&str; 5] = ["Wrote", "Open the game", "If Steam", "This game's", "Not in the backup"];
    let lines = output.lines().map(str::trim).filter(|line| STARTS.iter().any(|start| line.starts_with(start)));
    lines.collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_summary_leaves_out_the_details() {
        let output = "Backup: C:\\x.zip\n  Wrote 2 saves.\nChecked 2 files\nOpen the game online.";
        assert_eq!(summary(output), "Wrote 2 saves. Open the game online.");
    }
}
