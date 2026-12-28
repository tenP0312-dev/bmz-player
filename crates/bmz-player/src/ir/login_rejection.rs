//! BMS-IR がログイン情報を断った（401）ことを、このプロセスの間だけ覚える。
//!
//! 覚えるのは接続先・プレイヤー ID・ゲーム用トークンのハッシュだけ。ログインし直して
//! 値が変われば、前の記録は当たらなくなる。通信エラー・混雑・回数の上限では覚えない。

use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;
use std::sync::{LazyLock, Mutex, MutexGuard};

use crate::config::profile_config::IrConfig;

static REJECTED: LazyLock<Mutex<HashSet<u64>>> = LazyLock::new(Mutex::default);

fn rejected() -> MutexGuard<'static, HashSet<u64>> {
    REJECTED.lock().unwrap_or_else(|error| error.into_inner())
}

pub(crate) fn key(base_url: &str, player_id: &str, game_token: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    (base_url.trim().trim_end_matches('/'), player_id.trim(), game_token).hash(&mut hasher);
    hasher.finish()
}

/// 認証情報を付けた要求の応答を反映する。401 で覚え、成功で忘れる。
pub(crate) fn note(base_url: &str, player_id: &str, game_token: &str, status: u16) {
    match status {
        401 => {
            rejected().insert(key(base_url, player_id, game_token));
        }
        200..=299 => {
            rejected().remove(&key(base_url, player_id, game_token));
        }
        _ => {}
    }
}

pub(crate) fn is_rejected(key: u64) -> bool {
    rejected().contains(&key)
}

/// 保存してある BMS-IR のログイン情報が断られているか。何も断られていなければ
/// ファイルは読まない。
pub(crate) fn profile_rejected(ir: &IrConfig, profile_root: &Path) -> bool {
    if rejected().is_empty() {
        return false;
    }
    let Some(provider) =
        ir.providers.iter().find(|provider| crate::ir::bms_ir::is_bms_ir_config(provider))
    else {
        return false;
    };
    let Some(provider_key) = crate::ir::provider_key::configured_provider_key(provider) else {
        return false;
    };
    match crate::ir::credentials::load_credentials(profile_root, provider_key, &provider.base_url) {
        Ok(Some(credentials)) => {
            is_rejected(key(&provider.base_url, &credentials.account_id, &credentials.access_token))
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_401_is_remembered_and_a_new_token_is_not_affected() {
        let base = "https://rejection-unit.invalid";
        for status in [403, 429, 500, 503] {
            note(base, "1", "token", status);
        }
        assert!(!is_rejected(key(base, "1", "token")));

        note(&format!("{base}/"), "1", "token", 401);
        assert!(is_rejected(key(base, "1", "token")));
        assert!(!is_rejected(key(base, "1", "new-token")));

        note(base, "1", "token", 200);
        assert!(!is_rejected(key(base, "1", "token")));
    }
}
