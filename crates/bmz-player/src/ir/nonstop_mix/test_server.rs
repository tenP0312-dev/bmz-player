//! NONSTOP MIX API の偽のサーバー（テスト用）。受け取った内容を `Receiver` へ返す。

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc;
use std::time::Duration;

use serde_json::Value;

pub(crate) struct Reply {
    pub status: &'static str,
    pub headers: &'static [(&'static str, &'static str)],
    pub body: String,
}

pub(crate) fn reply(body: &str) -> Reply {
    Reply { status: "200 OK", headers: &[], body: body.to_string() }
}

pub(crate) fn reply_status(status: &'static str, body: &str) -> Reply {
    Reply { status, headers: &[], body: body.to_string() }
}

pub(crate) struct Seen {
    pub request_line: String,
    pub headers: String,
    pub body: Value,
}

fn read_request(stream: &mut TcpStream) -> Seen {
    stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    let mut bytes = Vec::new();
    let mut buffer = [0_u8; 4096];
    loop {
        let read = stream.read(&mut buffer).unwrap();
        if read == 0 {
            break;
        }
        bytes.extend_from_slice(&buffer[..read]);
        let Some(end) = bytes.windows(4).position(|w| w == b"\r\n\r\n") else { continue };
        let head = String::from_utf8_lossy(&bytes[..end]);
        let length = head
            .lines()
            .find_map(|line| {
                let (name, value) = line.split_once(':')?;
                name.eq_ignore_ascii_case("content-length").then(|| value.trim().parse().ok())?
            })
            .unwrap_or(0usize);
        if bytes.len() >= end + 4 + length {
            break;
        }
    }
    let text = String::from_utf8(bytes).unwrap();
    let (head, body) = text.split_once("\r\n\r\n").unwrap();
    let (request_line, headers) = head.split_once("\r\n").unwrap_or((head, ""));
    Seen {
        request_line: request_line.to_string(),
        headers: headers.to_string(),
        body: serde_json::from_str(body).unwrap_or(Value::Null),
    }
}

/// 返事を順に返す偽のサーバー。受け取った内容を `Receiver` で返す。
pub(crate) fn fake_server(replies: Vec<Reply>) -> (String, mpsc::Receiver<Seen>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        for reply in replies {
            let Ok((mut stream, _)) = listener.accept() else { return };
            let seen = read_request(&mut stream);
            let _ = sender.send(seen);
            let extra: String =
                reply.headers.iter().map(|(n, v)| format!("{n}: {v}\r\n")).collect();
            let _ = write!(
                stream,
                "HTTP/1.1 {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n{}\r\n{}",
                reply.status,
                reply.body.len(),
                extra,
                reply.body
            );
        }
    });
    (format!("http://{address}"), receiver)
}
