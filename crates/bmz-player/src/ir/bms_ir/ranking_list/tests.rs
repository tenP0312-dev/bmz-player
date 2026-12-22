use std::io::Write as _;
use std::net::TcpListener;
use std::sync::mpsc;

use bmz_gameplay::rule::RuleMode;

use super::super::test_server::read_request;
use super::*;
use crate::ir::types::IrRankingScope;
use crate::select_options::DoubleOptionScoreBucket;

const SUPPORTED: &str = r#"{"ok":true,"player_id":123,"capabilities":{"ranking_list":true}}"#;

/// Raw HTTP responses, served in order to one connection each.
fn serve(replies: Vec<Vec<u8>>) -> (String, mpsc::Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        for reply in replies {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = sender.send(read_request(&mut stream));
            // The client may hang up early (size limit).
            let _ = stream.write_all(&reply);
        }
    });
    (format!("http://{address}"), receiver)
}

fn reply(status: &str, extra_header: &str, body: &[u8]) -> Vec<u8> {
    let mut bytes = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
         Connection: close\r\n{extra_header}\r\n",
        body.len()
    )
    .into_bytes();
    bytes.extend_from_slice(body);
    bytes
}

fn ok(body: &str) -> Vec<u8> {
    reply("200 OK", "", body.as_bytes())
}

fn gzip(body: &str) -> Vec<u8> {
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    encoder.write_all(body.as_bytes()).unwrap();
    reply("200 OK", "Content-Encoding: gzip\r\n", &encoder.finish().unwrap())
}

fn list(total: u32, self_index: &str, columns: &str, rows: &str) -> String {
    format!(
        r#"{{"format":1,"chart":{{"sha256":"{}"}},"total":{total},"self_index":{self_index},"old_ir_truncated":false,"columns":{columns},"rows":{rows}}}"#,
        "a".repeat(64)
    )
}

fn simple(self_index: &str) -> String {
    list(
        3,
        self_index,
        r#"["rank","display_name","ex_score"]"#,
        r#"[[1,"same",2000],[2,"same",1500],[2,"third",1500]]"#,
    )
}

async fn fetch(url: &str, support: &RankingListSupport) -> Result<Option<PlayIrRanking>> {
    BmsIrClient::for_test(url)
        .unwrap()
        .try_ranking_list(
            &"a".repeat(64),
            Some(&"b".repeat(32)),
            &IrRankingRequest {
                scope: IrRankingScope::Global,
                ln_policy: "AutoLn".to_string(),
                double_option: DoubleOptionScoreBucket::Off,
                rule_mode: RuleMode::Beatoraja,
                limit: 0,
                offset: 0,
            },
            "123",
            "secret-token",
            support,
        )
        .await
}

fn paths(requests: &mpsc::Receiver<String>) -> Vec<String> {
    requests.try_iter().map(|request| request.split(' ').nth(1).unwrap().to_string()).collect()
}

fn own_names(list: &PlayIrRanking) -> Vec<(u32, &str)> {
    list.entries
        .iter()
        .filter(|entry| entry.is_self)
        .map(|entry| (entry.rank, entry.name.as_str()))
        .collect()
}

#[tokio::test]
async fn asks_the_capability_once_and_reads_the_gzip_list() {
    let (url, requests) = serve(vec![ok(SUPPORTED), gzip(&simple("2")), gzip(&simple("2"))]);
    let support = RankingListSupport::default();
    let first = fetch(&url, &support).await.unwrap().unwrap();
    assert_eq!(first.entries.len(), 3);
    assert_eq!((first.total, first.self_registered), (3, true));
    // The position says who the player is, not the name or the (tied) rank.
    assert_eq!(own_names(&first), [(2, "third")]);
    assert!(fetch(&url, &support).await.unwrap().is_some());

    let requests: Vec<String> = requests.try_iter().collect();
    assert_eq!(requests.len(), 3);
    assert!(requests[0].starts_with("POST /api/bmz-player/v1/login "));
    for request in &requests[1..] {
        assert!(request.starts_with("POST /api/bmz-player/v1/ranking-list "));
        assert!(request.to_ascii_lowercase().contains("accept-encoding: gzip"));
        let body: Value = serde_json::from_str(request.split("\r\n\r\n").nth(1).unwrap()).unwrap();
        assert_eq!(body["player_id"], 123);
        assert_eq!(body["game_token"], "secret-token");
        assert_eq!(body["chart_md5"], "b".repeat(32));
        assert_eq!(body["rule_mode"], "Beatoraja");
        assert!(body.get("limit").is_none() && body.get("offset").is_none());
    }
}

#[tokio::test]
async fn null_or_out_of_range_self_index_means_no_own_row() {
    for self_index in ["null", "3", "-1"] {
        let (url, _requests) = serve(vec![ok(SUPPORTED), ok(&simple(self_index))]);
        let list = fetch(&url, &Default::default()).await.unwrap().unwrap();
        assert!(own_names(&list).is_empty(), "{self_index}");
        assert!(!list.self_registered);
        assert_eq!(list.participants(), 4);
    }
}

#[tokio::test]
async fn columns_are_found_by_name() {
    let body =
        list(1, "0", r#"["ex_score","extra","rank","display_name"]"#, r#"[[1234,null,7,"name"]]"#);
    let (url, _requests) = serve(vec![ok(SUPPORTED), ok(&body)]);
    let list = fetch(&url, &Default::default()).await.unwrap().unwrap();
    let row = &list.entries[0];
    assert_eq!((row.rank, row.name.as_str(), row.ex_score, row.is_self), (7, "name", 1234, true));
}

#[tokio::test]
async fn a_hundred_thousand_rows_are_all_kept() {
    let rows: Vec<String> = (1..=100_000u32)
        .map(|rank| format!(r#"[{rank},"player {rank}",{}]"#, 200_000 - rank))
        .collect();
    let body = list(
        100_000,
        "99999",
        r#"["rank","display_name","ex_score"]"#,
        &format!("[{}]", rows.join(",")),
    );
    let (url, _requests) = serve(vec![ok(SUPPORTED), gzip(&body)]);
    let list = fetch(&url, &Default::default()).await.unwrap().unwrap();
    assert_eq!(list.entries.len(), 100_000);
    assert_eq!(own_names(&list), [(100_000, "player 100000")]);
    assert_eq!(list.participants(), 100_000);
    assert_eq!(list.estimated_rank(150_000, 1000, 1000), 50_000);
}

#[tokio::test]
async fn a_server_without_the_capability_is_not_asked_for_the_list() {
    for login in [
        r#"{"ok":true,"player_id":123}"#,
        r#"{"ok":true,"player_id":123,"capabilities":{"ranking_list":false}}"#,
        r#"{"ok":true,"player_id":123,"capabilities":[]}"#,
    ] {
        let (url, requests) = serve(vec![ok(login)]);
        let support = RankingListSupport::default();
        assert!(fetch(&url, &support).await.unwrap().is_none(), "{login}");
        assert!(fetch(&url, &support).await.unwrap().is_none());
        assert_eq!(paths(&requests), ["/api/bmz-player/v1/login"]);
    }
}

#[tokio::test]
async fn a_missing_endpoint_falls_back_and_is_remembered() {
    for status in ["404 Not Found", "405 Method Not Allowed"] {
        let (url, requests) = serve(vec![ok(SUPPORTED), reply(status, "", b"{}")]);
        let support = RankingListSupport::default();
        assert!(fetch(&url, &support).await.unwrap().is_none(), "{status}");
        assert!(fetch(&url, &support).await.unwrap().is_none());
        assert_eq!(paths(&requests).len(), 2);
    }
}

#[tokio::test]
async fn failures_and_unexpected_answers_fall_back_without_a_retry() {
    let truncated = |mut bytes: Vec<u8>| {
        bytes.truncate(bytes.len() - 20);
        bytes
    };
    let mut cut_gzip = Vec::new();
    {
        let mut encoder =
            flate2::write::GzEncoder::new(&mut cut_gzip, flate2::Compression::default());
        encoder.write_all(simple("0").as_bytes()).unwrap();
    }
    cut_gzip.truncate(cut_gzip.len() - 12);
    let columns = r#"["rank","display_name","ex_score"]"#;
    let cases = [
        reply("500 Internal Server Error", "", b"{}"),
        reply("400 Bad Request", "", b"{}"),
        truncated(ok(&simple("0"))),
        ok(&simple("0")[..40]),
        reply("200 OK", "Content-Encoding: gzip\r\n", &cut_gzip),
        reply("200 OK", "Content-Encoding: br\r\n", b"??"),
        ok(&simple("0").replace("\"format\":1", "\"format\":2")),
        ok(&list(1, "0", r#"["rank","name","ex_score"]"#, r#"[[1,"a",1]]"#)),
        ok(&list(1, "0", columns, r#"[[1,"a"]]"#)),
        ok(&list(1, "0", columns, r#"[[1,2,3]]"#)),
        ok(&list(1, "0", columns, r#"[[1,"a",-3]]"#)),
    ];
    for (index, case) in cases.into_iter().enumerate() {
        let (url, requests) = serve(vec![ok(SUPPORTED), case]);
        assert!(fetch(&url, &Default::default()).await.unwrap().is_none(), "case {index}");
        assert_eq!(paths(&requests).len(), 2, "case {index}");
    }
}

#[tokio::test]
async fn refusals_do_not_fall_back() {
    for status in
        ["401 Unauthorized", "403 Forbidden", "429 Too Many Requests", "503 Service Unavailable"]
    {
        let refused = || reply(status, "Retry-After: 30\r\n", br#"{"error":"db_busy"}"#);
        let (url, requests) = serve(vec![ok(SUPPORTED), refused()]);
        assert!(fetch(&url, &Default::default()).await.is_err(), "{status}");
        assert_eq!(paths(&requests).len(), 2);
        // The same while asking for the capability.
        let (url, requests) = serve(vec![refused()]);
        assert!(fetch(&url, &Default::default()).await.is_err(), "{status}");
        assert_eq!(paths(&requests).len(), 1);
    }
}

#[tokio::test]
async fn a_response_over_the_size_limit_is_refused() {
    let body = simple("0");
    for case in [ok(&body), gzip(&format!("{body}{}", " ".repeat(10_000)))] {
        let (url, _requests) = serve(vec![case]);
        let client = BmsIrClient::for_test(&url).unwrap();
        let error = client.request_ranking_list(&serde_json::json!({}), 200).await.unwrap_err();
        assert!(format!("{error:#}").contains("too large"), "{error:#}");
    }
}

/// Synthetic 100,000-row cost of the client side, without the network. Run with
/// `cargo test -p bmz-player --release --lib --locked measure_hundred_thousand -- --ignored --nocapture`.
#[test]
#[ignore = "measurement only"]
fn measure_hundred_thousand_rows() {
    use std::hint::black_box;
    use std::time::Instant;

    let rows: Vec<String> = (1..=100_000u32)
        .map(|rank| format!(r#"[{rank},"player {rank:06}",{}]"#, 200_000 - rank))
        .collect();
    let body = list(
        100_000,
        "50000",
        r#"["rank","display_name","ex_score"]"#,
        &format!("[{}]", rows.join(",")),
    );
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    encoder.write_all(body.as_bytes()).unwrap();
    let packed = encoder.finish().unwrap();
    println!("body {} bytes, gzip {} bytes", body.len(), packed.len());
    drop((rows, body));

    let kib = |key: &str| {
        std::fs::read_to_string("/proc/self/status")
            .ok()
            .and_then(|status| {
                let line = status.lines().find(|line| line.starts_with(key))?;
                line.split_whitespace().nth(1)?.parse::<u64>().ok()
            })
            .unwrap_or(0)
    };
    let before = kib("VmRSS:");
    let started = Instant::now();
    let decompressed = decompress(packed, Some("gzip"), MAX_RESPONSE_BYTES).unwrap();
    println!("decompress {:?}", started.elapsed());
    let started = Instant::now();
    let list = decode(&decompressed).unwrap();
    println!("decode and build {:?}", started.elapsed());
    println!("peak RSS growth {} KiB", kib("VmHWM:").saturating_sub(before));
    let retained = list.entries.capacity() * size_of::<PlayIrRankingEntry>()
        + list.entries.iter().map(|entry| entry.name.capacity()).sum::<usize>()
        + list.entries.len() * size_of::<u32>();
    println!("kept list about {} KiB", retained / 1024);

    const CALLS: u32 = 100_000;
    let started = Instant::now();
    for past in 0..CALLS {
        black_box(list.estimated_rank(black_box(past), past, CALLS));
        black_box(list.participants());
    }
    println!("rank and participants per call {:?}", started.elapsed() / CALLS);
}
