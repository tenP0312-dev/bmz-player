//! ライバルに抜かれたお知らせの取得。`capabilities.notices` があるサーバーだけで使う。

use serde_json::{Value, json};

use super::BmsIrClient;
use super::site_settings::SiteSettingsError;

const PATH: &str = "/api/bmz-player/v1/notices";
/// `has_more` が続くときに、1回の確認で聞く回数の上限。
pub(crate) const MAX_PAGES: usize = 4;
const RIVAL_NAME_MAX_CHARS: usize = 16;
const TITLE_MAX_CHARS: usize = 32;
const LAMP_MAX_CHARS: usize = 16;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum NoticeValues {
    /// EX スコア。
    Score {
        mine: i64,
        theirs: i64,
    },
    Bp {
        mine: i64,
        theirs: i64,
    },
    Lamp {
        mine: String,
        theirs: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Notice {
    /// 同じお知らせを2回出さないための印。無ければ空。
    pub(crate) id: String,
    pub(crate) rival_name: String,
    pub(crate) title: String,
    pub(crate) values: NoticeValues,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum NoticeError {
    /// `after` が使えない。捨てて初回からやり直す。
    InvalidCursor,
    Request(SiteSettingsError),
}

/// 1回の確認の結果。途中で失敗しても、そこまでの分は残す。
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct NoticeFetch {
    pub(crate) notices: Vec<Notice>,
    /// 次の `after`。中身は解釈しない。`None` は更新なし。
    pub(crate) cursor: Option<Value>,
    pub(crate) poll_after_seconds: Option<u64>,
    pub(crate) error: Option<NoticeError>,
}

impl BmsIrClient {
    pub(crate) async fn fetch_notices(
        &self,
        player_id: &str,
        game_token: &str,
        after: Option<Value>,
    ) -> NoticeFetch {
        let mut fetched = NoticeFetch::default();
        let mut after = after;
        for _ in 0..MAX_PAGES {
            let payload = after.as_ref().map(|after| json!({ "after": after }));
            let response = match self.post_raw(PATH, player_id, game_token, payload).await {
                Ok(response) => response,
                Err(error) => {
                    fetched.error = Some(NoticeError::Request(error));
                    break;
                }
            };
            if !response.is_success() {
                fetched.error = Some(match response.status {
                    400 if error_code(&response.json) == Some("invalid_cursor") => {
                        NoticeError::InvalidCursor
                    }
                    401 => NoticeError::Request(SiteSettingsError::SignIn),
                    429 => NoticeError::Request(SiteSettingsError::RateLimited {
                        retry_after_seconds: response.retry_after_seconds,
                    }),
                    503 => NoticeError::Request(SiteSettingsError::Busy),
                    status => NoticeError::Request(SiteSettingsError::Server { status }),
                });
                break;
            }
            let body = response.json;
            fetched.notices.extend(
                body.get("notices")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(parse_notice),
            );
            fetched.poll_after_seconds = body.get("poll_after_sec").and_then(Value::as_u64);
            let cursor = body.get("cursor").filter(|cursor| !cursor.is_null()).cloned();
            let advanced = cursor.is_some() && cursor != after;
            if let Some(cursor) = cursor {
                after = Some(cursor.clone());
                fetched.cursor = Some(cursor);
            }
            if !advanced || body.get("has_more") != Some(&Value::Bool(true)) {
                break;
            }
        }
        fetched
    }
}

fn error_code(body: &Value) -> Option<&str> {
    ["/error", "/code", "/data/error"].iter().find_map(|path| body.pointer(path)?.as_str())
}

/// 知らない `kind` や、値の形が違うものは読み飛ばす。
fn parse_notice(value: &Value) -> Option<Notice> {
    let number = |key: &str| value.get(key).and_then(Value::as_i64);
    let lamp = |key: &str| {
        let lamp = clean(value.get(key)?.as_str()?, LAMP_MAX_CHARS);
        (!lamp.is_empty()).then_some(lamp)
    };
    let values = match value.get("kind").and_then(Value::as_str)? {
        "score" => NoticeValues::Score { mine: number("mine")?, theirs: number("theirs")? },
        "bp" => NoticeValues::Bp { mine: number("mine")?, theirs: number("theirs")? },
        "lamp" => NoticeValues::Lamp { mine: lamp("mine")?, theirs: lamp("theirs")? },
        _ => return None,
    };
    let text = |pointer: &str, max: usize| {
        value.pointer(pointer).and_then(Value::as_str).map(|s| clean(s, max)).unwrap_or_default()
    };
    let id = match value.get("id") {
        Some(Value::String(id)) => id.clone(),
        Some(Value::Number(id)) => id.to_string(),
        _ => String::new(),
    };
    Some(Notice {
        id,
        rival_name: text("/rival/name", RIVAL_NAME_MAX_CHARS),
        title: text("/chart/title", TITLE_MAX_CHARS),
        values,
    })
}

/// 外から来た名前を1行にして、長さを切る。
fn clean(text: &str, max_chars: usize) -> String {
    let spaced: String = text
        .chars()
        .map(|c| {
            // 改行・制御文字と、表示の向きや幅を変える見えない文字。
            let hidden = c.is_control()
                || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
                    | '\u{2066}'..='\u{2069}' | '\u{feff}');
            if hidden { ' ' } else { c }
        })
        .collect();
    let line = spaced.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= max_chars {
        return line;
    }
    let mut cut: String = line.chars().take(max_chars.saturating_sub(1)).collect();
    cut.push('…');
    cut
}

#[cfg(test)]
mod tests {
    use super::super::test_server::{Reply, spawn_server};
    use super::*;

    fn reply(body: &'static str) -> Reply {
        Reply { status: "200 OK", headers: &[], body }
    }

    fn request_body(request: &str) -> Value {
        serde_json::from_str(request.split_once("\r\n\r\n").unwrap().1).unwrap()
    }

    #[tokio::test]
    async fn pages_are_followed_four_times_with_the_returned_cursor() {
        let (url, requests) = spawn_server(vec![
            reply(r#"{"ok":true,"notices":[],"cursor":"c1","has_more":true}"#),
            reply(r#"{"ok":true,"notices":[],"cursor":{"n":2},"has_more":true}"#),
            reply(r#"{"ok":true,"notices":[],"cursor":"c3","has_more":true}"#),
            reply(r#"{"ok":true,"notices":[],"cursor":"c4","has_more":true,"poll_after_sec":300}"#),
            reply(r#"{"ok":true,"notices":[],"cursor":"c5","has_more":false}"#),
        ]);
        let client = BmsIrClient::for_test(&url).unwrap();

        let fetched = client.fetch_notices("42", "token", None).await;

        assert_eq!(fetched.cursor, Some(json!("c4")));
        assert_eq!(fetched.poll_after_seconds, Some(300));
        assert_eq!(fetched.error, None);
        let first = requests.recv().unwrap();
        assert!(first.starts_with("POST /api/bmz-player/v1/notices "));
        // 初回は `after` を付けない。
        assert_eq!(request_body(&first), json!({"player_id": 42, "game_token": "token"}));
        assert_eq!(request_body(&requests.recv().unwrap())["after"], json!("c1"));
        assert_eq!(request_body(&requests.recv().unwrap())["after"], json!({"n": 2}));
        requests.recv().unwrap();
        assert!(requests.try_recv().is_err());
    }

    #[tokio::test]
    async fn unknown_kinds_are_skipped_and_names_are_cleaned() {
        let (url, _requests) = spawn_server(vec![reply(
            r#"{"ok":true,"cursor":"c","has_more":false,"notices":[
                {"id":1,"kind":"score","rival":{"player_id":7,"name":"a\nb\u0007c\u202ed"},
                 "chart":{"sha256":"","md5":"","title":"0123456789012345678901234567890123456789"},
                 "mine":100,"theirs":120},
                {"id":"2","kind":"future","mine":1,"theirs":2},
                {"id":3,"kind":"lamp","rival":{"name":"r"},"chart":{"title":"t"},"mine":"EASY","theirs":"HARD"},
                {"id":4,"kind":"bp","mine":"x","theirs":2}
            ]}"#,
        )]);
        let client = BmsIrClient::for_test(&url).unwrap();

        let fetched = client.fetch_notices("42", "token", Some(json!("b"))).await;

        assert_eq!(fetched.notices.len(), 2);
        assert_eq!(fetched.notices[0].rival_name, "a b c d");
        assert_eq!(fetched.notices[0].title, "0123456789012345678901234567890…");
        assert_eq!(fetched.notices[0].values, NoticeValues::Score { mine: 100, theirs: 120 });
        assert_eq!(
            fetched.notices[1].values,
            NoticeValues::Lamp { mine: "EASY".into(), theirs: "HARD".into() }
        );
    }

    #[tokio::test]
    async fn failures_are_classified() {
        let cases = [
            (
                Reply {
                    status: "400 Bad Request",
                    headers: &[],
                    body: r#"{"error":"invalid_cursor"}"#,
                },
                NoticeError::InvalidCursor,
            ),
            (
                Reply { status: "401 Unauthorized", headers: &[], body: "{}" },
                NoticeError::Request(SiteSettingsError::SignIn),
            ),
            (
                Reply {
                    status: "429 Too Many Requests",
                    headers: &[("Retry-After", "700")],
                    body: "{}",
                },
                NoticeError::Request(SiteSettingsError::RateLimited {
                    retry_after_seconds: Some(700),
                }),
            ),
            (
                Reply {
                    status: "503 Service Unavailable",
                    headers: &[],
                    body: r#"{"error":"db_busy"}"#,
                },
                NoticeError::Request(SiteSettingsError::Busy),
            ),
        ];
        for (response, expected) in cases {
            let (url, requests) = spawn_server(vec![response]);
            let client = BmsIrClient::for_test(&url).unwrap();
            let fetched = client.fetch_notices("42", "token", None).await;
            assert_eq!(fetched.error, Some(expected));
            requests.recv().unwrap();
            assert!(requests.try_recv().is_err());
        }
    }
}
