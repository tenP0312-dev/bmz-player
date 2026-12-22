//! Playのスキンへ渡す、IR一覧の取得状態。

use std::sync::Arc;

use bmz_core::time::TimeUs;
use bmz_render::snapshot::{PlayIrError, PlayIrState, PlayIrStatus};
use reqwest::StatusCode;

use crate::i18n::{AppLocale, Localizer};

/// 状態と、その表示言語の短い文。取得中と失敗のときだけ文がある。
/// 画面側のスレッドで状態が変わるときに作る。
pub(crate) fn play_ir_status(
    state: PlayIrState,
    error: PlayIrError,
    resolved_at: Option<TimeUs>,
    locale: AppLocale,
) -> PlayIrStatus {
    let key = match state {
        PlayIrState::Loading => Some("play-ir-loading"),
        PlayIrState::Failed => Some("play-ir-failed"),
        PlayIrState::Off | PlayIrState::Ready => None,
    };
    let message = key.map(|key| Arc::from(Localizer::new(locale).text(key)));
    PlayIrStatus { state, error, message, resolved_at }
}

/// 失敗の理由の分類。`None` はIR無効のフォルダ（失敗ではなく「IRを使わない」）。
pub(crate) fn play_ir_failure(error: &anyhow::Error) -> Option<PlayIrError> {
    use crate::ir::http_error;

    if error.is::<crate::ir::folder_privacy::FolderIrDisabled>() {
        return None;
    }
    if error.chain().any(|cause| cause.is::<http_error::IrSignInRequired>()) {
        return Some(PlayIrError::Auth);
    }
    let request = error.chain().find_map(|cause| cause.downcast_ref::<reqwest::Error>());
    let status = http_error::status_code_from_error(error)
        .or_else(|| {
            error.chain().find_map(|cause| {
                cause.downcast_ref::<http_error::IrStatusMessage>().map(|error| error.status)
            })
        })
        .or_else(|| request.and_then(reqwest::Error::status));
    Some(match status {
        Some(StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) => PlayIrError::Auth,
        Some(StatusCode::TOO_MANY_REQUESTS | StatusCode::SERVICE_UNAVAILABLE) => PlayIrError::Busy,
        Some(StatusCode::REQUEST_TIMEOUT | StatusCode::GATEWAY_TIMEOUT) => PlayIrError::Network,
        Some(_) => PlayIrError::Other,
        None if request.is_some_and(|error| !error.is_decode() && !error.is_builder()) => {
            PlayIrError::Network
        }
        None => PlayIrError::Other,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failures_are_classified_without_keeping_their_text() {
        use crate::ir::http_error::{IrSignInRequired, IrStatusMessage, http_response_error};

        let http = |status| http_response_error("ranking", status, "{}", None);
        for (error, expected) in [
            (http(StatusCode::UNAUTHORIZED), Some(PlayIrError::Auth)),
            (http(StatusCode::TOO_MANY_REQUESTS), Some(PlayIrError::Busy)),
            (http(StatusCode::GATEWAY_TIMEOUT).context("page"), Some(PlayIrError::Network)),
            (http(StatusCode::INTERNAL_SERVER_ERROR), Some(PlayIrError::Other)),
            (
                anyhow::Error::new(IrStatusMessage {
                    status: StatusCode::SERVICE_UNAVAILABLE,
                    message: "rianIR".to_string(),
                }),
                Some(PlayIrError::Busy),
            ),
            (anyhow::Error::new(IrSignInRequired("x".to_string())), Some(PlayIrError::Auth)),
            (anyhow::anyhow!("bad body"), Some(PlayIrError::Other)),
            (anyhow::Error::new(crate::ir::folder_privacy::FolderIrDisabled), None),
        ] {
            assert_eq!(play_ir_failure(&error), expected, "{error:#}");
        }
    }

    #[tokio::test]
    async fn an_unreachable_server_is_a_network_failure() {
        // Port 0 cannot be connected to; nothing leaves the machine.
        let error = reqwest::Client::new().get("http://127.0.0.1:0/").send().await.unwrap_err();
        assert_eq!(play_ir_failure(&error.into()), Some(PlayIrError::Network));
    }
}
