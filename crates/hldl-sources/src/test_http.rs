//! A loopback HTTP/1.1 stub for tests: answers each connection with the next
//! canned response and records the requests it saw.

use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpListener},
    thread::JoinHandle,
    time::Duration,
};

/// One canned response: status line + headers (without `Content-Length` and
/// `Connection`, which are added) and body.
#[derive(Debug, Clone)]
pub(crate) struct Canned {
    pub(crate) status: &'static str,
    pub(crate) headers: Vec<String>,
    pub(crate) body: Vec<u8>,
    /// Overrides the real body length in `Content-Length`.
    pub(crate) content_length: Option<u64>,
}

impl Canned {
    pub(crate) fn ok(body: impl Into<Vec<u8>>) -> Self {
        Self {
            status: "200 OK",
            headers: vec!["Content-Type: application/json".into()],
            body: body.into(),
            content_length: None,
        }
    }
}

/// Serve `responses` in order, one per connection, then stop. The handle
/// yields the raw requests (headers and body).
pub(crate) fn serve(responses: Vec<Canned>) -> (SocketAddr, JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let addr = listener.local_addr().expect("addr");
    let h = std::thread::spawn(move || {
        let mut seen = Vec::new();
        for r in responses {
            let Ok((mut s, _)) = listener.accept() else {
                break;
            };
            s.set_read_timeout(Some(Duration::from_secs(5))).ok();
            seen.push(read_request(&mut s));
            let len = r.content_length.unwrap_or(r.body.len() as u64);
            let mut head = format!("HTTP/1.1 {}\r\n", r.status);
            for line in &r.headers {
                head.push_str(line);
                head.push_str("\r\n");
            }
            head.push_str(&format!(
                "Content-Length: {len}\r\nConnection: close\r\n\r\n"
            ));
            let _ = s.write_all(head.as_bytes());
            let _ = s.write_all(&r.body);
            let _ = s.flush();
        }
        seen
    });
    (addr, h)
}

fn read_request(s: &mut std::net::TcpStream) -> String {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    while let Ok(n) = s.read(&mut chunk) {
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
        let text = String::from_utf8_lossy(&buf);
        if let Some(end) = text.find("\r\n\r\n") {
            let body_len = text[..end]
                .lines()
                .find_map(|l| {
                    let (k, v) = l.split_once(':')?;
                    k.eq_ignore_ascii_case("content-length")
                        .then(|| v.trim().parse::<usize>().ok())
                        .flatten()
                })
                .unwrap_or(0);
            if buf.len() >= end + 4 + body_len {
                break;
            }
        }
    }
    String::from_utf8_lossy(&buf).into_owned()
}
