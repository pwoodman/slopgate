//! One request per connection. POST streams notifications through the final response.
use super::{
    session::{lock_or_recover, Pools, SendMsg, Session},
    *,
};
use std::{
    collections::HashMap,
    net::{SocketAddr, TcpListener, TcpStream},
    sync::{atomic::AtomicUsize, mpsc},
    time::{Duration, Instant},
};
struct Server {
    root: PathBuf,
    addr: SocketAddr,
    token: Option<String>,
    pools: Pools,
    sessions: Mutex<HashMap<String, (Instant, Arc<Session>)>>,
    active: AtomicUsize,
}
fn status(stream: &mut TcpStream, code: &str) -> io::Result<()> {
    write!(
        stream,
        "HTTP/1.1 {code}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n"
    )
}
impl Server {
    fn handle(&self, mut stream: TcpStream) -> io::Result<()> {
        stream.set_read_timeout(Some(Duration::from_secs(10)))?;
        stream.set_write_timeout(Some(Duration::from_secs(10)))?;
        let mut data = [0u8; 16384];
        let mut bytes = 0;
        let mut headers = [httparse::EMPTY_HEADER; 48];
        let mut req = httparse::Request::new(&mut headers);
        let end = loop {
            if bytes == data.len() {
                return status(&mut stream, "431 Headers Too Large");
            }
            let n = stream.read(&mut data[bytes..])?;
            if n == 0 {
                return Ok(());
            }
            bytes += n;
            if data[..bytes].windows(4).any(|w| w == b"\r\n\r\n") {
                match req.parse(&data[..bytes]) {
                    Ok(httparse::Status::Complete(n)) => break n,
                    _ => return status(&mut stream, "400 Bad Request"),
                }
            }
        };
        let mut fields = HashMap::new();
        for h in req.headers.iter() {
            let Ok(v) = std::str::from_utf8(h.value) else {
                return status(&mut stream, "400 Bad Request");
            };
            if fields
                .insert(h.name.to_ascii_lowercase(), v.trim())
                .is_some()
            {
                return status(&mut stream, "400 Bad Request");
            }
        }
        let field = |k: &str| fields.get(k).copied().unwrap_or("");
        if req.path != Some("/mcp") {
            return status(&mut stream, "404 Not Found");
        }
        if fields.contains_key("transfer-encoding") || field("host").is_empty() {
            return status(&mut stream, "400 Bad Request");
        }
        let addr = self.addr.to_string();
        let localhost = format!("localhost:{}", self.addr.port());
        if self.addr.ip().is_loopback() && field("host") != addr && field("host") != localhost {
            return status(&mut stream, "403 Forbidden");
        }
        if fields.contains_key("origin") {
            let o = field("origin");
            let configured = std::env::var("SLOPGATE_HTTP_ORIGIN").ok();
            if !(o == format!("http://{addr}")
                || self.addr.ip().is_loopback() && o == format!("http://{localhost}")
                || configured.as_deref() == Some(o) && o.starts_with("https://"))
            {
                return status(&mut stream, "403 Forbidden");
            }
        }
        if self.token.as_ref().is_some_and(|token| {
            !crate::util::ct_eq(&format!("Bearer {token}"), field("authorization"))
        }) {
            return status(&mut stream, "401 Unauthorized");
        }
        let sid = field("mcp-session-id");
        if req.method == Some("DELETE") {
            return status(
                &mut stream,
                if lock_or_recover(&self.sessions).remove(sid).is_some() {
                    "204 No Content"
                } else {
                    "404 Not Found"
                },
            );
        }
        if req.method != Some("POST") {
            return status(&mut stream, "405 Method Not Allowed");
        }
        if !field("content-type")
            .split(';')
            .next()
            .is_some_and(|m| m.eq_ignore_ascii_case("application/json"))
        {
            return status(&mut stream, "415 Unsupported Media Type");
        }
        if fields.contains_key("mcp-protocol-version")
            && !VERSIONS.contains(&field("mcp-protocol-version"))
        {
            return status(&mut stream, "400 Bad Request");
        }
        let Ok(size) = field("content-length").parse::<usize>() else {
            return status(&mut stream, "411 Length Required");
        };
        if size > 2_500_000 {
            return status(&mut stream, "413 Payload Too Large");
        }
        let mut body = vec![0; size];
        let received = bytes - end;
        if received > size {
            return status(&mut stream, "400 Bad Request");
        }
        body[..received].copy_from_slice(&data[end..bytes]);
        stream.read_exact(&mut body[received..])?;
        let Ok(msg) = serde_json::from_slice::<Value>(&body) else {
            return status(&mut stream, "400 Bad Request");
        };
        let mut sessions = lock_or_recover(&self.sessions);
        sessions.retain(|_, (time, s)| {
            time.elapsed() < Duration::from_secs(1800) || Arc::strong_count(s) > 1
        });
        let (id, session) =
            if msg["method"] == "initialize" && msg.get("id").is_some() && sid.is_empty() {
                if sessions.len() >= 32 {
                    return status(&mut stream, "503 Service Unavailable");
                }
                let mut random = [0; 32];
                getrandom::fill(&mut random)
                    .map_err(|_| io::Error::other("session entropy unavailable"))?;
                let id = crate::util::sha256_hex(&random);
                let e =
                    Engine::open(self.root.clone()).map_err(|e| io::Error::other(e.to_string()))?;
                let session = Session::new(e);
                sessions.insert(id.clone(), (Instant::now(), session.clone()));
                (id, session)
            } else if let Some((time, s)) = sessions.get_mut(sid) {
                *time = Instant::now();
                (sid.to_owned(), s.clone())
            } else {
                return status(
                    &mut stream,
                    if sid.is_empty() {
                        "400 Bad Request"
                    } else {
                        "404 Not Found"
                    },
                );
            };
        drop(sessions);
        let notify = msg.get("id").is_none();
        let sse = field("accept").contains("text/event-stream") && !notify;
        let (tx, rx) = mpsc::sync_channel(16);
        let send: SendMsg = Arc::new(move |v| {
            let _ = tx.send(v);
        });
        session.accept(msg, &self.pools, send);
        if notify {
            return status(&mut stream, "202 Accepted");
        }
        if sse {
            write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nMcp-Session-Id: {id}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n")?;
        }
        for value in rx {
            if sse {
                write!(stream, "event: message\ndata: {value}\n\n")?;
                stream.flush()?;
            } else if value.get("id").is_some() {
                let body = value.to_string();
                write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nMcp-Session-Id: {id}\r\nCache-Control: no-store\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",body.len())?;
            }
        }
        Ok(())
    }
}
pub fn serve_http(root: PathBuf, addr: SocketAddr) -> i32 {
    let token = std::env::var("SLOPGATE_HTTP_TOKEN")
        .ok()
        .filter(|t| !t.trim().is_empty());
    if !addr.ip().is_loopback() && token.is_none() {
        eprintln!("Set SLOPGATE_HTTP_TOKEN for non-loopback HTTP.");
        return 3;
    }
    let listener = match TcpListener::bind(addr) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("{e}");
            return 3;
        }
    };
    let addr = listener.local_addr().unwrap_or(addr);
    eprintln!("SlopGate listening on http://{addr}/mcp");
    let server = Arc::new(Server {
        root,
        addr,
        token,
        pools: Pools::new(),
        sessions: Default::default(),
        active: AtomicUsize::new(0),
    });
    for stream in listener.incoming().flatten() {
        if server.active.fetch_add(1, Ordering::AcqRel) >= 48 {
            server.active.fetch_sub(1, Ordering::Release);
            continue;
        }
        let s = server.clone();
        if std::thread::Builder::new()
            .spawn(move || {
                struct Active<'a>(&'a AtomicUsize);
                impl Drop for Active<'_> {
                    fn drop(&mut self) {
                        self.0.fetch_sub(1, Ordering::Release);
                    }
                }
                let _active = Active(&s.active);
                let _ = s.handle(stream);
            })
            .is_err()
        {
            server.active.fetch_sub(1, Ordering::Release);
        }
    }
    0
}
