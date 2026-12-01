//! Downloads over HTTP(S), from the configured mirror.
//!
//! TLS trusts the operating system's certificate store, so mirrors behind a
//! corporate proxy with a private CA work without extra setup. Mirrors that
//! need credentials take `HARNESS_MIRROR_TOKEN` (bearer), and the standard
//! proxy variables (`HTTPS_PROXY`, `NO_PROXY`, ...) are honored.

use std::io::Read;
use std::sync::LazyLock;
use std::time::Duration;

use ureq::tls::{RootCerts, TlsConfig};

/// Fails anything bigger than the largest upstream archive seen in practice.
pub const MAX_BYTES: usize = 64 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(180);

/// One agent for the whole process: connection pooling and the platform TLS
/// verifier.
static AGENT: LazyLock<ureq::Agent> = LazyLock::new(|| {
    ureq::Agent::config_builder()
        .timeout_global(Some(TIMEOUT))
        .tls_config(
            TlsConfig::builder()
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .build()
        .new_agent()
});

/// The bytes of a mirror archive, or why the download failed.
pub trait Downloader: Send + Sync {
    fn get(&self, url: &str) -> Result<Vec<u8>, String>;
}

#[derive(Debug, Clone, Default)]
pub struct Http;

impl Downloader for Http {
    fn get(&self, url: &str) -> Result<Vec<u8>, String> {
        let mut request = AGENT.get(url).header("User-Agent", "harness-tui");
        if let Ok(token) = std::env::var("HARNESS_MIRROR_TOKEN") {
            let token = token.trim();
            if !token.is_empty() {
                request = request.header("Authorization", &format!("Bearer {token}"));
            }
        }
        let mut response = request.call().map_err(|error| describe(url, &error))?;
        if let Some(length) = response.body().content_length()
            && length as usize > MAX_BYTES
        {
            return Err(format!(
                "{url}: {length} bytes exceeds the {MAX_BYTES} limit"
            ));
        }
        let mut bytes = Vec::new();
        response
            .body_mut()
            .as_reader()
            .read_to_end(&mut bytes)
            .map_err(|error| format!("{url}: {error}"))?;
        if bytes.len() > MAX_BYTES {
            return Err(format!("{url}: exceeds the {MAX_BYTES} byte limit"));
        }
        Ok(bytes)
    }
}

/// Turns ureq's error enum into one message that says what to do.
fn describe(url: &str, error: &ureq::Error) -> String {
    match error {
        ureq::Error::StatusCode(401 | 403) => {
            format!("{url}: HTTP 401/403; the mirror may need credentials (HARNESS_MIRROR_TOKEN)")
        }
        ureq::Error::StatusCode(404) => {
            format!("{url}: 404; does the ref exist upstream?")
        }
        ureq::Error::StatusCode(code) => format!("{url}: HTTP {code}"),
        ureq::Error::Timeout(_) => format!("{url}: timed out after {}s", TIMEOUT.as_secs()),
        ureq::Error::Io(error) => format!("{url}: {error}"),
        other => format!("{url}: {other}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn http_errors_name_the_remedy() {
        assert!(describe("https://m/a.zip", &ureq::Error::StatusCode(404)).contains("ref exist"));
        assert!(
            describe("https://m/a.zip", &ureq::Error::StatusCode(401))
                .contains("HARNESS_MIRROR_TOKEN")
        );
        assert!(describe("https://m/a.zip", &ureq::Error::StatusCode(503)).contains("HTTP 503"));
    }
}
