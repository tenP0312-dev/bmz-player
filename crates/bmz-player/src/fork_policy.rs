//! BMS-IR fork: outbound-connection policy.
//!
//! Builds from this fork talk to BMS-IR only. Every IR client constructor checks
//! [`ensure_ir_origin_allowed`], and the upstream online features that send player
//! data or contact the upstream distribution channel are switched off at compile
//! time. These are constants, not settings: a profile or app config cannot turn
//! them back on. See `docs/bmsir/BMSIR_ONLY.md` for the full list.

use anyhow::{Result, bail};

/// Upstream release check / update download (GitHub `hyrorre/bmz-player`).
pub const ONLINE_UPDATES_ENABLED: bool = false;

/// Discord Rich Presence (publishes the song being played to Discord).
pub const DISCORD_PRESENCE_ENABLED: bool = false;

/// Whether `base_url` has the origin of the compiled-in BMS-IR endpoint.
pub fn is_bms_ir_origin(base_url: &str) -> bool {
    let (Ok(url), Ok(fixed)) = (
        reqwest::Url::parse(base_url.trim()),
        reqwest::Url::parse(crate::ir::bms_ir::BMS_IR_DEFAULT_BASE_URL),
    ) else {
        return false;
    };
    url.origin() == fixed.origin()
}

/// Loopback and reserved test hosts. Only reachable in unit tests, where mock
/// servers stand in for the IR; release builds never accept them.
#[cfg(test)]
fn is_test_host(base_url: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(base_url.trim()) else {
        return false;
    };
    match url.host_str() {
        Some(host) => {
            host == "localhost"
                || host == "127.0.0.1"
                || host == "[::1]"
                || host.ends_with(".test")
                || host.ends_with(".example")
        }
        None => false,
    }
}

#[cfg(not(test))]
fn is_test_host(_base_url: &str) -> bool {
    false
}

/// Fails unless `base_url` is the BMS-IR origin. Called before any IR HTTP client
/// is built so that no request for another IR can be constructed.
pub fn ensure_ir_origin_allowed(base_url: &str, service: &str) -> Result<()> {
    if is_bms_ir_origin(base_url) || is_test_host(base_url) {
        return Ok(());
    }
    bail!("{service} is not available in this build; only BMS-IR can be used")
}

/// Fails unless `ws_url` is the BMS-IR origin with a WebSocket scheme
/// (`wss` for `https`, `ws` for `http`). Arena may connect nowhere else.
#[cfg(feature = "arena")]
pub fn ensure_arena_url_allowed(ws_url: &str) -> Result<()> {
    let url = reqwest::Url::parse(ws_url.trim())
        .map_err(|_| anyhow::anyhow!("BMS-IR Arena URL is invalid"))?;
    let http_scheme = match url.scheme() {
        "wss" => "https",
        "ws" => "http",
        _ => bail!("BMS-IR Arena needs a WebSocket URL"),
    };
    let mut as_http = url.clone();
    as_http.set_scheme(http_scheme).map_err(|()| anyhow::anyhow!("BMS-IR Arena URL is invalid"))?;
    ensure_ir_origin_allowed(as_http.as_str(), "BMS-IR Arena")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_bms_ir_origin_is_allowed() {
        assert!(is_bms_ir_origin(crate::ir::bms_ir::BMS_IR_DEFAULT_BASE_URL));
        assert!(!is_bms_ir_origin("https://rianir.link/"));
        assert!(!is_bms_ir_origin("https://ir.bmz.example/"));
        assert!(!is_bms_ir_origin("not a url"));
        assert!(!is_bms_ir_origin(""));
    }

    #[test]
    fn other_services_are_refused_with_a_clear_error() {
        let error = ensure_ir_origin_allowed("https://rianir.link/", "rianIR").unwrap_err();
        assert!(error.to_string().contains("only BMS-IR"));
        assert!(
            ensure_ir_origin_allowed(crate::ir::bms_ir::BMS_IR_DEFAULT_BASE_URL, "BMS-IR").is_ok()
        );
    }

    #[cfg(feature = "arena")]
    #[test]
    fn arena_may_only_reach_the_bms_ir_origin() {
        let base = crate::ir::bms_ir::BMS_IR_DEFAULT_BASE_URL;
        let ws = base.replacen("http", "ws", 1) + "/new/arena/ws/client";
        assert!(ensure_arena_url_allowed(&ws).is_ok(), "{ws}");
        assert!(ensure_arena_url_allowed("wss://rianir.link/new/arena/ws/client").is_err());
        assert!(
            ensure_arena_url_allowed("wss://www.bms-ir.org.evil.test.attacker.com/ws").is_err()
        );
        assert!(ensure_arena_url_allowed("https://www.bms-ir.org/new/arena/ws/client").is_err());
        assert!(ensure_arena_url_allowed("not a url").is_err());
        // A plain `ws` to the production host is a different origin than its https endpoint.
        if base.starts_with("https://") {
            let plain = base.replacen("https://", "ws://", 1) + "/new/arena/ws/client";
            assert!(ensure_arena_url_allowed(&plain).is_err(), "{plain}");
        }
    }

    #[test]
    fn online_features_are_compiled_out() {
        const { assert!(!ONLINE_UPDATES_ENABLED) };
        const { assert!(!DISCORD_PRESENCE_ENABLED) };
    }
}
