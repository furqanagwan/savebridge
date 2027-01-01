//! Read-only access to the signed-in user's own Xbox profile, games and achievements.
//!
//! The way in is Microsoft's normal sign-in page (OAuth with the Xbox app's public
//! client ID), then Xbox Live's own authorization, as XboxAuthNet (MIT) does it.
//! Nothing is read from other programs, and nothing is ever written to Xbox Live.

use std::{
    path::PathBuf,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

use anyhow::{Context as _, bail};
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use gpui::{App, AppContext, Context, Entity, Global, SharedString, Task, Window};
use p256::{
    ecdsa::{Signature, SigningKey, signature::Signer},
    elliptic_curve::Generate,
};
use serde::Deserialize;
use serde_json::{Value, json};
use url::Url;
use uuid::Uuid;

use super::{http::AGENT, protect, settings, sign_in};

const CLIENT: &str = "000000004424da1f";
const SCOPE: &str = "service::user.auth.xboxlive.com::MBI_SSL";
const REDIRECT: &str = "https://login.live.com/oauth20_desktop.srf";

// ---- who is signed in -----------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct Profile {
    pub xuid: String,
    pub gamertag: SharedString,
    pub gamerscore: u64,
    pub picture: Option<String>,
}

/// A signed-in user. The requests wait for the answer, so make them off the main thread.
pub struct Session {
    auth: String,
    pub profile: Profile,
}

#[derive(Default)]
pub struct XboxLive {
    session: Option<Arc<Session>>,
    /// Signing in, or trying the remembered sign-in.
    pub busy: bool,
    pub error: Option<SharedString>,
    task: Option<Task<()>>,
}

struct Shared(Entity<XboxLive>);
impl Global for Shared {}

impl XboxLive {
    pub fn init(cx: &mut App) {
        let live = cx.new(|cx| {
            let mut live = Self::default();
            if token_file().is_file() {
                live.start(cx, |_| async { sign_in_again() }, true);
            }
            live
        });
        cx.set_global(Shared(live));
    }

    pub fn shared(cx: &App) -> Entity<Self> {
        cx.global::<Shared>().0.clone()
    }

    pub fn session(&self) -> Option<Arc<Session>> {
        self.session.clone()
    }

    pub fn profile(&self) -> Option<&Profile> {
        self.session.as_ref().map(|session| &session.profile)
    }

    /// Opens Microsoft's sign-in page in a window of its own.
    pub fn sign_in(&mut self, window: &Window, cx: &mut Context<Self>) {
        let title = SharedString::from("Sign in to Xbox");
        let scale = window.scale_factor();
        self.start(
            cx,
            move |_| async move {
                let page = authorize_page();
                match sign_in::show(&title, page.as_str(), REDIRECT, scale)? {
                    Some(address) => finish(exchange(&code_from(&address)?)?).map(Some),
                    None => Ok(None),
                }
            },
            false,
        );
    }

    pub fn sign_out(&mut self, cx: &mut Context<Self>) {
        std::fs::remove_file(token_file()).ok();
        *self = Self::default();
        cx.notify();
    }

    fn start<F>(&mut self, cx: &mut Context<Self>, work: impl FnOnce(()) -> F, quiet: bool)
    where
        F: Future<Output = anyhow::Result<Option<Session>>> + Send + 'static,
    {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        cx.notify();
        let work = cx.background_spawn(work(()));
        self.task = Some(cx.spawn(async move |this, cx| {
            let result = work.await;
            this.update(cx, |this, cx| {
                this.busy = false;
                match result {
                    Ok(Some(session)) => this.session = Some(Arc::new(session)),
                    Ok(None) => {}
                    Err(_) if quiet => {}
                    Err(e) => this.error = Some(format!("{e:#}").into()),
                }
                cx.notify();
            })
            .ok();
        }));
    }
}

// ---- signing in ------------------------------------------------------------------------

fn authorize_page() -> Url {
    let parameters = [
        ("client_id", CLIENT),
        ("scope", SCOPE),
        ("response_type", "code"),
        ("response_mode", "query"),
        ("redirect_uri", REDIRECT),
        ("prompt", "select_account"),
    ];
    Url::parse_with_params("https://login.live.com/oauth20_authorize.srf", parameters).expect("a fixed address")
}

fn code_from(address: &str) -> anyhow::Result<String> {
    let address = Url::parse(address)?;
    let value = |name: &str| address.query_pairs().find(|(key, _)| key == name).map(|(_, value)| value.into_owned());
    match value("code") {
        Some(code) => Ok(code),
        None => bail!(value("error_description").or(value("error")).unwrap_or("Microsoft returned no sign-in code.".into())),
    }
}

#[derive(Deserialize)]
struct Tokens {
    access_token: String,
    refresh_token: Option<String>,
}

fn exchange(code: &str) -> anyhow::Result<Tokens> {
    tokens([("grant_type", "authorization_code"), ("code", code), ("redirect_uri", REDIRECT)])
}

fn tokens<const N: usize>(form: [(&str, &str); N]) -> anyhow::Result<Tokens> {
    let form = [("client_id", CLIENT), ("scope", SCOPE)].into_iter().chain(form);
    let mut answer = AGENT.post("https://login.live.com/oauth20_token.srf").send_form(form)?;
    if !answer.status().is_success() {
        bail!("Microsoft refused the sign-in ({}).", answer.status());
    }
    Ok(serde_json::from_slice(&answer.body_mut().read_to_vec()?)?)
}

/// Signs in with what the last sign-in left behind. `None` if it no longer counts.
fn sign_in_again() -> anyhow::Result<Option<Session>> {
    let kept = std::fs::read(token_file()).ok().and_then(|kept| protect::open(&kept).ok());
    let Some(refresh) = kept.and_then(|kept| String::from_utf8(kept).ok()) else { return Ok(None) };
    // Without a connection this fails and the token stays for the next start.
    let answer = tokens([("grant_type", "refresh_token"), ("refresh_token", &refresh)])?;
    finish(answer).map(Some)
}

fn token_file() -> PathBuf {
    settings::folder().join("xbox-signin.bin")
}

fn finish(tokens: Tokens) -> anyhow::Result<Session> {
    let key = ProofKey::new();
    let device = device(&key)?;
    let answer = key.post(
        "https://sisu.xboxlive.com/authorize",
        &json!({
            "AccessToken": format!("t={}", tokens.access_token),
            "AppId": CLIENT,
            "DeviceToken": device["Token"],
            "Sandbox": "RETAIL",
            "UseModernGamertag": true,
            "SiteName": "user.auth.xboxlive.com",
            "RelyingParty": "http://xboxlive.com",
            "ProofKey": key.public(),
        }),
    )?;
    let token = &answer["AuthorizationToken"];
    let user = &token["DisplayClaims"]["xui"][0];
    let (Some(hash), Some(secret)) = (user["uhs"].as_str(), token["Token"].as_str()) else {
        bail!("Xbox Live refused the sign-in.");
    };
    let auth = format!("XBL3.0 x={hash};{secret}");
    let profile = profile(&auth)?;
    if let Some(refresh) = &tokens.refresh_token {
        std::fs::create_dir_all(settings::folder())?;
        std::fs::write(token_file(), protect::seal(refresh.as_bytes())?)?;
    }
    Ok(Session { auth, profile })
}

/// Introduces this app as a device. It says nothing about the user or the PC.
fn device(key: &ProofKey) -> anyhow::Result<Value> {
    key.post(
        "https://device.auth.xboxlive.com/device/authenticate",
        &json!({
            "Properties": {
                "AuthMethod": "ProofOfPossession",
                "Id": format!("{{{}}}", Uuid::new_v4()),
                "DeviceType": "Win32",
                "SerialNumber": format!("{{{}}}", Uuid::new_v4()),
                "Version": "0.0.0",
                "ProofKey": key.public(),
            },
            "RelyingParty": "http://auth.xboxlive.com",
            "TokenType": "JWT",
        }),
    )
}

/// Xbox Live wants its sign-in requests signed with a key that is made up for each session.
struct ProofKey(SigningKey);

impl ProofKey {
    fn new() -> Self {
        Self(SigningKey::generate())
    }

    fn public(&self) -> Value {
        let point = self.0.verifying_key().to_sec1_point(false);
        let point = point.as_bytes(); // 0x04, then x and y
        let part = |range| URL_SAFE_NO_PAD.encode(&point[range]);
        json!({ "kty": "EC", "crv": "P-256", "alg": "ES256", "use": "sig", "x": part(1..33), "y": part(33..65) })
    }

    fn post(&self, address: &str, body: &Value) -> anyhow::Result<Value> {
        let body = body.to_string();
        let seconds = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
        let mut answer = AGENT
            .post(address)
            .header("Signature", self.sign(Url::parse(address)?.path(), &body, windows_time(seconds)))
            .header("Content-Type", "application/json; charset=utf-8")
            .header("Accept", "application/json")
            .header("Cache-Control", "no-store, must-revalidate, no-cache")
            .send(&body)?;
        if !answer.status().is_success() {
            bail!("Xbox Live refused the sign-in ({}).", answer.status());
        }
        Ok(serde_json::from_slice(&answer.body_mut().read_to_vec()?)?)
    }

    fn sign(&self, path: &str, body: &str, time: u64) -> String {
        const VERSION: [u8; 4] = [0, 0, 0, 1];
        let time = time.to_be_bytes();
        let mut signed = [&VERSION[..], &[0], &time, &[0]].concat();
        for part in ["POST", path, "", body] {
            signed.extend(part.as_bytes());
            signed.push(0);
        }
        let signature: Signature = self.0.sign(&signed);
        STANDARD.encode([&VERSION[..], &time, &signature.to_bytes()].concat())
    }
}

/// Windows counts time in tenths of a microsecond from the year 1601.
fn windows_time(unix_seconds: u64) -> u64 {
    (unix_seconds + 11_644_473_600) * 10_000_000
}

// ---- what can be read --------------------------------------------------------------------

fn get(auth: &str, address: &str) -> anyhow::Result<Value> {
    let mut answer = AGENT
        .get(address)
        .header("Authorization", auth)
        .header("x-xbl-contract-version", "2")
        .header("Accept-Language", "en-US")
        .call()?;
    if !answer.status().is_success() {
        bail!("Xbox Live answered {}.", answer.status());
    }
    Ok(serde_json::from_slice(&answer.body_mut().with_config().limit(64 << 20).read_to_vec()?)?)
}

fn profile(auth: &str) -> anyhow::Result<Profile> {
    let answer = get(
        auth,
        "https://profile.xboxlive.com/users/me/profile/settings?settings=Gamertag,Gamerscore,GameDisplayPicRaw",
    )?;
    let user = &answer["profileUsers"][0];
    let setting = |name: &str| {
        let settings = user["settings"].as_array().into_iter().flatten();
        settings.into_iter().find(|setting| setting["id"] == name).and_then(|setting| setting["value"].as_str())
    };
    Ok(Profile {
        xuid: user["id"].as_str().context("Xbox Live returned no user.")?.to_string(),
        gamertag: setting("Gamertag").unwrap_or_default().to_string().into(),
        gamerscore: setting("Gamerscore").and_then(|score| score.parse().ok()).unwrap_or(0),
        picture: setting("GameDisplayPicRaw").map(|address| picture(address, 128)),
    })
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Title {
    pub title_id: String,
    #[serde(default)]
    pub name: SharedString,
    pub pfn: Option<String>,
    pub display_image: Option<String>,
    pub achievement: Option<Progress>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Progress {
    pub current_achievements: u32,
    pub total_achievements: u32,
    pub current_gamerscore: u32,
    pub total_gamerscore: u32,
}

impl Progress {
    /// False for apps, which have no achievements.
    pub fn any(&self) -> bool {
        self.total_achievements > 0 || self.total_gamerscore > 0
    }

    /// By gamerscore, because old games don't report how many achievements they have.
    pub fn fraction(&self) -> f32 {
        if self.total_gamerscore == 0 { 0. } else { self.current_gamerscore as f32 / self.total_gamerscore as f32 }
    }
}

impl Title {
    /// Whether this is the PC game of a package family, given in lower case.
    pub fn is_from(&self, family: &str) -> bool {
        self.pfn.as_ref().is_some_and(|pfn| pfn.to_lowercase().starts_with(family))
    }

    pub fn progress_text(&self) -> String {
        let Some(progress) = &self.achievement else { return "No achievements".into() };
        let count = match progress.total_achievements {
            0 => progress.current_achievements.to_string(),
            all => format!("{}/{all}", progress.current_achievements),
        };
        format!("{count} achievements · {}/{} G", progress.current_gamerscore, progress.total_gamerscore)
    }
}

impl Session {
    /// The games this user played, newest first.
    pub fn titles(&self) -> anyhow::Result<Vec<Title>> {
        let user = &self.profile.xuid;
        let mut answer = get(
            &self.auth,
            &format!("https://titlehub.xboxlive.com/users/xuid({user})/titles/titleHistory/decoration/Achievement,detail,scid?maxItems=10000"),
        )?;
        let mut titles: Vec<Title> = serde_json::from_value(answer["titles"].take())?;
        for title in &mut titles {
            title.display_image = title.display_image.take().map(|address| picture(&address, 128));
        }
        Ok(titles)
    }

    /// Locked ones first, because those are the ones to look for.
    pub fn achievements(&self, title: &str) -> anyhow::Result<Vec<Achievement>> {
        let user = &self.profile.xuid;
        let answer = get(
            &self.auth,
            &format!("https://achievements.xboxlive.com/users/xuid({user})/achievements?titleId={title}&maxItems=1000"),
        )?;
        let mut list: Vec<Achievement> =
            answer["achievements"].as_array().into_iter().flatten().map(Achievement::read).collect();
        list.sort_by_cached_key(|achievement| (achievement.unlocked, achievement.name.to_lowercase()));
        Ok(list)
    }
}

#[derive(Clone, Debug)]
pub struct Achievement {
    pub name: SharedString,
    pub text: SharedString,
    pub state: &'static str,
    pub unlocked: bool,
    /// Awarded by the game itself, and not by Xbox Live counting what happens in play.
    pub by_game: bool,
    pub gamerscore: u32,
    pub picture: Option<String>,
}

impl Achievement {
    fn read(data: &Value) -> Self {
        const NO_EVENT: &str = "00000000-0000-0000-0000-000000000000";
        let text = |key: &str| data[key].as_str().filter(|text| !text.is_empty());
        let unlocked = data["progressState"] == "Achieved";
        let description = match (unlocked, data["isSecret"] == true) {
            (true, _) => text("description"),
            (false, true) => Some("Secret achievement"),
            (false, false) => text("lockedDescription").or(text("description")),
        };
        let list = |key: &str| data[key].as_array().into_iter().flatten();
        let score = list("rewards").filter(|reward| reward["type"] == "Gamerscore");
        let icon = list("mediaAssets").find(|asset| asset["type"] == "Icon").and_then(|asset| asset["url"].as_str());
        Self {
            name: text("name").unwrap_or_default().to_string().into(),
            text: description.unwrap_or_default().to_string().into(),
            state: match data["progressState"].as_str() {
                Some("Achieved") => "Unlocked",
                Some("InProgress") => "In progress",
                _ => "Locked",
            },
            unlocked,
            by_game: data["progression"]["requirements"][0]["id"].as_str().is_none_or(|id| id == NO_EVENT),
            gamerscore: score.filter_map(|reward| reward["value"].as_str()?.parse::<u32>().ok()).sum(),
            picture: icon.map(|address| picture(address, 192)),
        }
    }

    pub fn kind(&self) -> &'static str {
        if self.by_game { "Title-managed" } else { "Event-based" }
    }
}

/// Asks Microsoft's image servers for a picture of the size that is shown, over HTTPS.
fn picture(address: &str, pixels: u32) -> String {
    let address = address.replacen("http://", "https://", 1);
    if address.contains("images-eds") && !address.contains("&w=") {
        format!("{address}&format=png&w={pixels}&h={pixels}")
    } else if address.contains("store-images") && !address.contains('?') {
        format!("{address}?w={pixels}&h={pixels}")
    } else {
        address
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use p256::ecdsa::signature::Verifier;

    #[test]
    fn the_signature_covers_the_request() {
        let key = ProofKey::new();
        let header = STANDARD.decode(key.sign("/authorize", "{}", windows_time(0))).unwrap();
        assert_eq!(header.len(), 4 + 8 + 64);
        assert_eq!(header[..12], [0, 0, 0, 1, 0x01, 0x9d, 0xb1, 0xde, 0xd5, 0x3e, 0x80, 0x00]);
        let signed = [&header[..4], &[0], &header[4..12], b"\0POST\0/authorize\0\0{}\0"].concat();
        let signature = Signature::from_slice(&header[12..]).unwrap();
        assert!(key.0.verifying_key().verify(&signed, &signature).is_ok());
        let public = key.public();
        assert_eq!(URL_SAFE_NO_PAD.decode(public["x"].as_str().unwrap()).unwrap().len(), 32);
    }

    /// Xbox Live only answers if the signature is right. This needs no account.
    #[test]
    #[ignore = "asks Xbox Live"]
    fn xbox_live_accepts_the_signature() {
        let device = device(&ProofKey::new()).unwrap();
        assert!(device["Token"].is_string());
    }

    #[test]
    fn reads_the_code_or_the_reason() {
        assert_eq!(code_from("https://login.live.com/oauth20_desktop.srf?code=M.C5%24x&lc=1033").unwrap(), "M.C5$x");
        let refused = code_from("https://login.live.com/oauth20_desktop.srf?error=access_denied&error_description=The+user+said+no");
        assert_eq!(refused.unwrap_err().to_string(), "The user said no");
        let page = authorize_page();
        assert!(page.as_str().contains("scope=service%3A%3Auser.auth.xboxlive.com%3A%3AMBI_SSL"), "{page}");
    }

    #[test]
    fn achievements_say_who_awards_them() {
        let event = Achievement::read(&json!({
            "name": "Win", "progressState": "InProgress", "isSecret": true, "description": "Do it",
            "progression": { "requirements": [{ "id": "3f0c0c3e-0000-0000-0000-000000000001" }] },
            "rewards": [{ "type": "Gamerscore", "value": "20" }, { "type": "Art", "value": "x" }],
            "mediaAssets": [{ "type": "Icon", "url": "http://images-eds.xboxlive.com/image?url=a" }],
        }));
        assert!(!event.by_game && !event.unlocked);
        assert_eq!((event.state, event.gamerscore, event.text.as_ref()), ("In progress", 20, "Secret achievement"));
        assert_eq!(event.picture.unwrap(), "https://images-eds.xboxlive.com/image?url=a&format=png&w=192&h=192");
        assert!(Achievement::read(&json!({ "progressState": "Achieved" })).by_game);
    }
}
