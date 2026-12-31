//! Runs the savebridge converter. The app has no conversion logic of its own:
//! everything goes through the command line that the README documents.

use std::{
    ffi::OsStr,
    io::ErrorKind,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::LazyLock,
};

use anyhow::{Context, bail};
use serde::de::DeserializeOwned;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// In UTF-8, whatever the code page of this PC. The Python in a release ignores
/// environment variables, so this can't be one.
const CONVERTER: &[&str] = &["-X", "utf8", "-m", "savebridge"];
/// What Windows' stand-in for a missing Python exits with.
const NOT_INSTALLED: i32 = 9009;

struct Launcher {
    program: PathBuf,
    prefix: &'static [&'static str],
    folder: Option<PathBuf>,
}

static LAUNCHER: LazyLock<Launcher> = LazyLock::new(|| {
    let given = std::env::var_os("SAVEBRIDGE_CLI").map(PathBuf::from);
    if let Some(program) = given.filter(|path| path.is_file()) {
        return Launcher { program, prefix: &[], folder: None };
    }
    let exe = std::env::current_exe().unwrap_or_default();
    let here = exe.parent().unwrap_or(Path::new("."));
    // A release brings its own Python.
    let bundled = here.join("converter").join("python.exe");
    if bundled.is_file() {
        return Launcher { program: bundled, prefix: CONVERTER, folder: None };
    }
    // Development: run the package from the repository that this app was built in.
    let repository = here.ancestors().find(|folder| folder.join("savebridge").join("__main__.py").is_file());
    Launcher { program: "python".into(), prefix: CONVERTER, folder: repository.map(Path::to_path_buf) }
});

/// The command that starts the converter, for the Settings and About pages.
pub fn describe() -> String {
    let mut words = vec![LAUNCHER.program.display().to_string()];
    words.extend(LAUNCHER.prefix.iter().map(|word| word.to_string()));
    words.join(" ")
}

#[derive(Clone, Debug, Default)]
pub struct Run {
    pub ok: bool,
    pub output: String,
    pub error: String,
}

impl Run {
    /// Why it failed: what follows "error:", or else the last line, as in a Python traceback.
    pub fn reason(&self) -> String {
        let text = if self.error.is_empty() { &self.output } else { &self.error };
        if let Some((_, reason)) = format!("\n{text}").split_once("\nerror: ") {
            return reason.trim().to_string();
        }
        let last = text.lines().rev().map(str::trim).find(|line| !line.is_empty());
        last.unwrap_or("Unknown error").to_string()
    }
}

/// Runs the converter and waits for it, so call this off the main thread.
pub fn run<S: AsRef<OsStr>>(args: &[S]) -> Run {
    let mut command = Command::new(&LAUNCHER.program);
    command
        .args(LAUNCHER.prefix)
        .args(args)
        .stdin(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW);
    if let Some(folder) = &LAUNCHER.folder {
        command.current_dir(folder);
    }
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).replace("\r\n", "\n").trim_end().to_string();
    let failed = |error: String| Run { ok: false, output: String::new(), error };
    match command.output() {
        Ok(done) if done.status.code() == Some(NOT_INSTALLED) => failed(NO_PYTHON.into()),
        Ok(done) => Run { ok: done.status.success(), output: text(&done.stdout), error: text(&done.stderr) },
        Err(e) if e.kind() == ErrorKind::NotFound => failed(NO_PYTHON.into()),
        Err(e) => failed(format!("Could not start the converter ({}): {e}", describe())),
    }
}

const NO_PYTHON: &str = "The converter needs Python 3.10 or newer, and this PC doesn't have it. \
                         Install Python, or use a release of savebridge, which brings its own.";

/// Runs a command with `--json` and reads what it prints.
pub fn json<T: DeserializeOwned, S: AsRef<OsStr>>(args: &[S]) -> anyhow::Result<T> {
    let mut args: Vec<&OsStr> = args.iter().map(AsRef::as_ref).collect();
    args.push(OsStr::new("--json"));
    let run = run(&args);
    if !run.ok {
        bail!(run.reason());
    }
    serde_json::from_str(&run.output).context("The converter returned something the app can't read")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reason_is_what_the_converter_says_went_wrong() {
        let failed = |error: &str| Run { error: error.into(), ..Run::default() }.reason();
        assert_eq!(failed("a warning\nerror: No saves found.\n\n"), "No saves found.");
        assert_eq!(failed("error: Pick one:\n  this\n  that"), "Pick one:\n  this\n  that");
        assert_eq!(failed("Traceback:\n  a line\nValueError: bad"), "ValueError: bad");
        assert_eq!(Run { output: "Only this".into(), ..Run::default() }.reason(), "Only this");
        assert_eq!(Run::default().reason(), "Unknown error");
    }
}
