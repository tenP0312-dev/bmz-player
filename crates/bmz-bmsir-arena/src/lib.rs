//! BMS-IR Arena client (stage B1: connection foundation).
//!
//! Arena is a persistent match service, so it is not an IR provider (those are
//! upload queues). This stage only connects, authenticates, keeps the link alive
//! and tells the server which screen the player is on.
//!
//! * [`protocol`]: message types and JSON conversion.
//! * [`session`]: the I/O-free state machine.
//! * [`connection`]: the dedicated thread and its window-thread handle.
//!
//! # Nothing runs until Arena is opened
//!
//! This crate has no global state, no statics, no background work and no
//! `Default` that starts anything. The only function that creates a thread, a
//! runtime or a socket is [`ArenaController::spawn`]; dropping the controller (or
//! [`ArenaController::shutdown`]) stops the thread and closes the socket. The
//! host app (bmz-player) decides when to call them. This crate knows nothing
//! about gameplay, scores, the IR queue or the BMS-IR login store.

pub mod connection;
pub mod protocol;
pub mod session;

use anyhow::{Context, Result};

pub use connection::{ArenaController, ArenaHandle};
pub use protocol::{Hello, RulesetProfile, ScreenState};
pub use session::{
    ArenaPanelState, ConnectionStatus, DisconnectReason, RefusalKind, short_build_hash,
};

use protocol::{ARENA_CLIENT_VERSION, ARENA_WS_PATH, CLIENT_FLAVOR, PROTOCOL_VERSION, passmd5};

const MAX_BUILD_HASH_LEN: usize = 128;

/// `wss://<bms-ir host>/new/arena/ws/client` for a BMS-IR base URL.
/// A local integration build maps `http` to `ws`.
pub fn arena_ws_url(base_url: &str) -> Result<String> {
    let mut url = reqwest::Url::parse(base_url.trim()).context("invalid BMS-IR base URL")?;
    let scheme = match url.scheme() {
        "https" => "wss",
        "http" => "ws",
        other => anyhow::bail!("unsupported BMS-IR URL scheme: {other}"),
    };
    url.set_scheme(scheme).map_err(|()| anyhow::anyhow!("invalid BMS-IR base URL"))?;
    url.set_path(ARENA_WS_PATH);
    url.set_query(None);
    url.set_fragment(None);
    Ok(url.to_string())
}

/// Why a login cannot be turned into a `hello`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoginError {
    /// The account ID is not the numeric BMS-IR player ID, or the token is empty.
    NoCredentials,
}

/// What the host app knows about the player. The token is hashed here and never sent.
#[derive(Debug, Clone, Copy)]
pub struct ArenaLogin<'a> {
    /// The numeric BMS-IR player ID.
    pub account_id: &'a str,
    /// The BMS-IR game token.
    pub game_token: &'a str,
    pub ruleset_profile: RulesetProfile,
    /// Commit of the build (`hello.build_hash`); cut to 128 bytes.
    pub build_hash: &'a str,
    /// Version of the app (`hello.body_version`).
    pub body_version: &'a str,
}

/// The `hello` for a stored BMS-IR login.
pub fn build_hello(login: ArenaLogin<'_>) -> Result<Hello, LoginError> {
    let player_id =
        login.account_id.trim().parse::<u64>().map_err(|_| LoginError::NoCredentials)?;
    if login.game_token.trim().is_empty() {
        return Err(LoginError::NoCredentials);
    }
    let mut build_hash = login.build_hash.to_owned();
    while build_hash.len() > MAX_BUILD_HASH_LEN {
        build_hash.pop();
    }
    Ok(Hello {
        protocol: PROTOCOL_VERSION,
        player_id,
        passmd5: passmd5(login.game_token),
        client_version: ARENA_CLIENT_VERSION.to_owned(),
        build_hash,
        body_version: login.body_version.to_owned(),
        client_flavor: CLIENT_FLAVOR.to_owned(),
        ruleset_profile: login.ruleset_profile,
        arena_enabled: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn login<'a>(account: &'a str, token: &'a str, profile: RulesetProfile) -> ArenaLogin<'a> {
        ArenaLogin {
            account_id: account,
            game_token: token,
            ruleset_profile: profile,
            build_hash: "abc123",
            body_version: "0.5.4",
        }
    }

    #[test]
    fn production_url_is_wss_on_the_bms_ir_host() {
        assert_eq!(
            arena_ws_url("https://www.bms-ir.org").unwrap(),
            "wss://www.bms-ir.org/new/arena/ws/client"
        );
        assert_eq!(
            arena_ws_url("https://www.bms-ir.org/").unwrap(),
            "wss://www.bms-ir.org/new/arena/ws/client"
        );
        assert_eq!(
            arena_ws_url("http://127.0.0.1:8080").unwrap(),
            "ws://127.0.0.1:8080/new/arena/ws/client"
        );
        assert!(arena_ws_url("ftp://www.bms-ir.org").is_err());
        assert!(arena_ws_url("nope").is_err());
    }

    #[test]
    fn hello_uses_the_documented_values_and_hides_the_token() {
        let hello = build_hello(login("123", "tok", RulesetProfile::Lr2)).unwrap();
        assert_eq!(hello.protocol, 8);
        assert_eq!(hello.player_id, 123);
        assert_eq!(hello.passmd5, passmd5("tok"));
        assert_ne!(hello.passmd5, "tok");
        assert_eq!(hello.client_flavor, "bmz-player");
        assert_eq!(hello.ruleset_profile, RulesetProfile::Lr2);
        assert_eq!(hello.body_version, "0.5.4");
        assert!(hello.client_version.len() <= 64);
        assert!(hello.arena_enabled);
        assert_eq!(
            build_hello(login("123", "tok", RulesetProfile::Oraja)).unwrap().ruleset_profile,
            RulesetProfile::Oraja
        );
        let long = "x".repeat(300);
        let mut with_long = login("1", "t", RulesetProfile::Lr2);
        with_long.build_hash = &long;
        assert!(build_hello(with_long).unwrap().build_hash.len() <= 128);
    }

    #[test]
    fn unusable_logins_are_reported_not_sent() {
        assert_eq!(
            build_hello(login("not-a-number", "tok", RulesetProfile::Lr2)),
            Err(LoginError::NoCredentials)
        );
        assert_eq!(
            build_hello(login("1", "  ", RulesetProfile::Lr2)),
            Err(LoginError::NoCredentials)
        );
    }
}
