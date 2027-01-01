//! Looks once per start whether there is a newer release on GitHub. It only tells the
//! user: nothing is downloaded or installed.

use gpui::{App, AppContext, Global, SharedString};
use serde_json::Value;

use super::http;

pub const DOWNLOAD: &str = "https://github.com/furqanagwan/savebridge/releases/latest";
const LATEST: &str = "https://api.github.com/repos/furqanagwan/savebridge/releases/latest";

/// The version of a newer release, if there is one.
#[derive(Default)]
pub struct Update(pub Option<SharedString>);

impl Global for Update {}

pub fn check(cx: &mut App) {
    cx.set_global(Update::default());
    cx.spawn(async move |cx| {
        // Offline or refused: the next start asks again.
        let answer = cx.background_spawn(async { http::get_bytes(LATEST) }).await;
        let found = answer.ok().and_then(|text| newer(&text, env!("CARGO_PKG_VERSION")));
        if found.is_some() {
            cx.update(|cx| cx.set_global(Update(found.map(Into::into))));
        }
    })
    .detach();
}

fn newer(answer: &[u8], current: &str) -> Option<String> {
    let answer: Value = serde_json::from_slice(answer).ok()?;
    let version = answer["tag_name"].as_str()?.strip_prefix('v')?;
    (numbers(version)? > numbers(current)?).then(|| version.to_string())
}

fn numbers(version: &str) -> Option<[u32; 3]> {
    let parts: Option<Vec<u32>> = version.split('.').map(|part| part.parse().ok()).collect();
    parts?.try_into().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_higher_version_is_an_update() {
        let found = |tag: &str| newer(format!(r#"{{"tag_name":"{tag}"}}"#).as_bytes(), "0.9.1");
        assert_eq!(found("v0.10.0").as_deref(), Some("0.10.0"));
        assert_eq!(found("v0.9.2").as_deref(), Some("0.9.2"));
        for tag in ["v0.9.1", "v0.9.0", "v0.10.0-beta", "latest", ""] {
            assert_eq!(found(tag), None, "{tag}");
        }
        assert_eq!(newer(b"not JSON", "0.9.1"), None);
    }
}
