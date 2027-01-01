//! Web requests. They wait for the answer, so make them off the main thread.

use std::{sync::LazyLock, time::Duration};

use anyhow::bail;
use ureq::{
    Agent,
    tls::{RootCerts, TlsConfig, TlsProvider},
};

pub static AGENT: LazyLock<Agent> = LazyLock::new(|| {
    let tls = TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build();
    Agent::config_builder()
        .tls_config(tls)
        .user_agent("savebridge")
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(20)))
        .build()
        .into()
});

const LARGEST: u64 = 32 << 20;

pub fn get_bytes(url: &str) -> anyhow::Result<Vec<u8>> {
    let mut answer = AGENT.get(url).call()?;
    if !answer.status().is_success() {
        bail!("{} from {url}", answer.status());
    }
    Ok(answer.body_mut().with_config().limit(LARGEST).read_to_vec()?)
}
