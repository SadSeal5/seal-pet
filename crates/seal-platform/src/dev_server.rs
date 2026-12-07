use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use seal_core::dev::{is_loopback, sanitize_event, DevEvent, RepoState};
use serde_json::{json, Value};

pub const DEFAULT_HOST: &str = "127.0.0.1";
pub const DEFAULT_PORT: u16 = 47654;
pub const MAX_BODY: usize = 8 * 1024;
const MAX_HEADER_BYTES: usize = 16 * 1024;
const MAX_DRAIN_BYTES: usize = 64 * 1024;

#[derive(Debug)]
pub enum DevServerError {
    AddrInUse(u16),
    Io(io::Error),
}

impl std::fmt::Display for DevServerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::AddrInUse(port) => write!(f, "port {port} kullanımda"),
            Self::Io(err) => write!(f, "sunucu hatası: {err}"),
        }
    }
}

impl std::error::Error for DevServerError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::AddrInUse(_) => None,
            Self::Io(err) => Some(err),
        }
    }
}

impl From<io::Error> for DevServerError {
    fn from(err: io::Error) -> Self {
        Self::Io(err)
    }
}

pub type EventHandler = Arc<dyn Fn(DevEvent) + Send + Sync>;
pub type StatusProvider = Arc<dyn Fn() -> Option<RepoState> + Send + Sync>;
pub type TimeFn = Arc<dyn Fn() -> u64 + Send + Sync>;

pub struct DevServerOptions {
    pub host: String,
    pub port: u16,
    pub on_event: Option<EventHandler>,
    pub on_status: Option<StatusProvider>,
    pub now: Option<TimeFn>,
}

impl Default for DevServerOptions {
    fn default() -> Self {
        Self {
            host: DEFAULT_HOST.to_owned(),
            port: DEFAULT_PORT,
            on_event: None,
            on_status: None,
            now: None,
        }
    }
}

struct ServerContext {
    port: u16,
    started_at: u64,
    now: TimeFn,
    on_event: Option<EventHandler>,
    on_status: Option<StatusProvider>,
}

pub struct DevServer {
    addr: SocketAddr,
    shutdown: Arc<AtomicBool>,
    accept_thread: Option<JoinHandle<()>>,
}

fn system_now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

impl DevServer {
    pub fn start(options: DevServerOptions) -> Result<Self, DevServerError> {
        let listener = TcpListener::bind((options.host.as_str(), options.port)).map_err(|err| {
            if err.kind() == io::ErrorKind::AddrInUse {
                DevServerError::AddrInUse(options.port)
            } else {
                DevServerError::Io(err)
            }
        })?;
        listener.set_nonblocking(true)?;
        let addr = listener.local_addr()?;
        let now = options.now.unwrap_or_else(|| Arc::new(system_now_ms));
        let started_at = now();
        let ctx = Arc::new(ServerContext {
            port: addr.port(),
            started_at,
            now,
            on_event: options.on_event,
            on_status: options.on_status,
        });
        let shutdown = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::clone(&shutdown);

        let handle = thread::Builder::new()
            .name("seal-dev-server".to_owned())
            .spawn(move || accept_loop(listener, stop_flag, ctx))
            .map_err(DevServerError::Io)?;

        Ok(Self {
            addr,
            shutdown,
            accept_thread: Some(handle),
        })
    }

    pub fn port(&self) -> u16 {
        self.addr.port()
    }

    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    pub fn stop(&mut self) {
        self.shutdown.store(true, Ordering::Release);
        if let Some(handle) = self.accept_thread.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for DevServer {
    fn drop(&mut self) {
        self.stop();
    }
}

fn accept_loop(listener: TcpListener, shutdown: Arc<AtomicBool>, ctx: Arc<ServerContext>) {
    while !shutdown.load(Ordering::Acquire) {
        match listener.accept() {
            Ok((stream, peer)) => {
                let ctx = Arc::clone(&ctx);
                thread::spawn(move || handle_connection(stream, peer, &ctx));
            }
            Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(10));
            }
            Err(_) => {
                if shutdown.load(Ordering::Acquire) {
                    break;
                }
                thread::sleep(Duration::from_millis(20));
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub body: Vec<u8>,
    pub allow: Option<&'static str>,
}

impl HttpResponse {
    fn json(status: u16, payload: Value) -> Self {
        Self {
            status,
            body: serde_json::to_vec(&payload).unwrap_or_else(|_| b"{}".to_vec()),
            allow: None,
        }
    }

    fn no_content_options() -> Self {
        Self {
            status: 204,
            body: Vec::new(),
            allow: Some("GET, POST, OPTIONS"),
        }
    }
}

fn reason_phrase(status: u16) -> &'static str {
    match status {
        200 => "OK",
        202 => "Accepted",
        204 => "No Content",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        413 => "Payload Too Large",
        _ => "Internal Server Error",
    }
}

fn write_response(stream: &mut TcpStream, resp: &HttpResponse) {
    let mut head = format!(
        "HTTP/1.1 {} {}\r\nConnection: close\r\n",
        resp.status,
        reason_phrase(resp.status)
    );
    if let Some(allow) = resp.allow {
        head.push_str(&format!("Allow: {allow}\r\n"));
    } else {
        head.push_str(&format!(
            "Content-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\n",
            resp.body.len()
        ));
    }
    head.push_str("\r\n");

    let _ = stream.write_all(head.as_bytes());
    if !resp.body.is_empty() {
        let _ = stream.write_all(&resp.body);
    }
    let _ = stream.flush();
    let _ = stream.shutdown(Shutdown::Write);
}

fn extract_pathname(target: &str) -> &str {
    let path_and_query = if let Some(rest) = target
        .strip_prefix("http://")
        .or_else(|| target.strip_prefix("https://"))
    {
        match rest.find('/') {
            Some(idx) => &rest[idx..],
            None => "/",
        }
    } else {
        target
    };
    path_and_query.split(['?', '#']).next().unwrap_or("/")
}

struct ParsedHeaders {
    method: String,
    pathname: String,
    content_length: Option<usize>,
    chunked: bool,
    expect_continue: bool,
}

fn read_headers<R: BufRead>(reader: &mut R) -> Result<Option<ParsedHeaders>, HttpResponse> {
    let mut lines = Vec::new();
    let mut total = 0usize;

    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line).map_err(|_| {
            HttpResponse::json(400, json!({ "ok": false, "error": "istek okunamadı" }))
        })?;
        if n == 0 {
            if lines.is_empty() {
                return Ok(None);
            }
            break;
        }
        total += n;
        if total > MAX_HEADER_BYTES {
            return Err(HttpResponse::json(
                400,
                json!({ "ok": false, "error": "geçersiz istek" }),
            ));
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        lines.push(trimmed.to_owned());
    }

    let Some(request_line) = lines.first() else {
        return Ok(None);
    };
    let mut req_parts = request_line.split_whitespace();
    let Some(method) = req_parts.next() else {
        return Err(HttpResponse::json(
            400,
            json!({ "ok": false, "error": "geçersiz istek" }),
        ));
    };
    let Some(target) = req_parts.next() else {
        return Err(HttpResponse::json(
            400,
            json!({ "ok": false, "error": "geçersiz istek" }),
        ));
    };

    let mut content_length = None;
    let mut chunked = false;
    let mut expect_continue = false;

    for header in lines.iter().skip(1) {
        let Some((name, val)) = header.split_once(':') else {
            continue;
        };
        let name = name.trim();
        let val = val.trim();
        if name.eq_ignore_ascii_case("content-length") {
            let parsed = val.parse::<usize>().map_err(|_| {
                HttpResponse::json(400, json!({ "ok": false, "error": "geçersiz istek" }))
            })?;
            content_length = Some(parsed);
        } else if name.eq_ignore_ascii_case("transfer-encoding")
            && val.to_ascii_lowercase().contains("chunked")
        {
            chunked = true;
        } else if name.eq_ignore_ascii_case("expect")
            && val.to_ascii_lowercase().contains("100-continue")
        {
            expect_continue = true;
        }
    }

    Ok(Some(ParsedHeaders {
        method: method.to_ascii_uppercase(),
        pathname: extract_pathname(target).to_owned(),
        content_length,
        chunked,
        expect_continue,
    }))
}

fn drain_bytes<R: Read>(reader: &mut R, count: usize) {
    let mut remaining = count.min(MAX_DRAIN_BYTES);
    let mut buf = [0_u8; 2048];
    while remaining > 0 {
        let want = remaining.min(buf.len());
        match reader.read(&mut buf[..want]) {
            Ok(0) | Err(_) => break,
            Ok(n) => remaining -= n,
        }
    }
}

fn read_chunked_body<R: BufRead>(reader: &mut R) -> Result<Vec<u8>, HttpResponse> {
    let mut out = Vec::new();
    loop {
        let mut size_line = String::new();
        let n = reader.read_line(&mut size_line).map_err(|_| {
            HttpResponse::json(400, json!({ "ok": false, "error": "istek okunamadı" }))
        })?;
        if n == 0 {
            return Err(HttpResponse::json(
                400,
                json!({ "ok": false, "error": "istek okunamadı" }),
            ));
        }
        let hex = size_line
            .trim_end_matches(['\r', '\n'])
            .split(';')
            .next()
            .unwrap_or("")
            .trim();
        let chunk_len = usize::from_str_radix(hex, 16).map_err(|_| {
            HttpResponse::json(400, json!({ "ok": false, "error": "geçersiz JSON" }))
        })?;
        if chunk_len == 0 {
            let mut trailer = String::new();
            let _ = reader.read_line(&mut trailer);
            break;
        }
        if out.len().saturating_add(chunk_len) > MAX_BODY {
            drain_bytes(reader, chunk_len);
            return Err(HttpResponse::json(
                413,
                json!({ "ok": false, "error": "gövde çok büyük" }),
            ));
        }
        let old_len = out.len();
        out.resize(old_len + chunk_len, 0);
        reader.read_exact(&mut out[old_len..]).map_err(|_| {
            HttpResponse::json(400, json!({ "ok": false, "error": "istek okunamadı" }))
        })?;
        let mut crlf = [0_u8; 2];
        let _ = reader.read_exact(&mut crlf);
    }
    Ok(out)
}

fn read_event_body(
    reader: &mut BufReader<TcpStream>,
    headers: &ParsedHeaders,
) -> Result<Vec<u8>, HttpResponse> {
    if headers.chunked {
        if headers.expect_continue {
            let _ = reader.get_mut().write_all(b"HTTP/1.1 100 Continue\r\n\r\n");
            let _ = reader.get_mut().flush();
        }
        return read_chunked_body(reader);
    }

    let Some(len) = headers.content_length else {
        return Ok(Vec::new());
    };

    if len > MAX_BODY {
        if !headers.expect_continue {
            let _ = reader
                .get_mut()
                .set_read_timeout(Some(Duration::from_millis(200)));
            drain_bytes(reader, len);
        }
        return Err(HttpResponse::json(
            413,
            json!({ "ok": false, "error": "gövde çok büyük" }),
        ));
    }

    if headers.expect_continue {
        let _ = reader.get_mut().write_all(b"HTTP/1.1 100 Continue\r\n\r\n");
        let _ = reader.get_mut().flush();
    }

    let mut body = vec![0_u8; len];
    reader
        .read_exact(&mut body)
        .map_err(|_| HttpResponse::json(400, json!({ "ok": false, "error": "istek okunamadı" })))?;
    Ok(body)
}

fn handle_connection(stream: TcpStream, peer: SocketAddr, ctx: &ServerContext) {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));

    let mut reader = BufReader::new(stream);
    let resp = match read_headers(&mut reader) {
        Ok(Some(headers)) => {
            let remote_ip = peer.ip().to_string();
            dispatch_request(&remote_ip, &headers, &mut reader, ctx)
        }
        Ok(None) => return,
        Err(err_resp) => err_resp,
    };

    let mut stream = reader.into_inner();
    write_response(&mut stream, &resp);
}

fn dispatch_request(
    remote_ip: &str,
    headers: &ParsedHeaders,
    reader: &mut BufReader<TcpStream>,
    ctx: &ServerContext,
) -> HttpResponse {
    if !is_loopback(remote_ip) {
        return HttpResponse::json(
            403,
            json!({ "ok": false, "error": "yalnızca yerel bağlantı" }),
        );
    }

    match (headers.method.as_str(), headers.pathname.as_str()) {
        ("GET", "/health") => {
            let uptime_ms = (ctx.now)().saturating_sub(ctx.started_at);
            HttpResponse::json(
                200,
                json!({
                    "ok": true,
                    "app": "fok-dev",
                    "port": ctx.port,
                    "uptimeMs": uptime_ms,
                }),
            )
        }
        ("GET", "/status") => {
            let state = ctx.on_status.as_ref().and_then(|f| f());
            HttpResponse::json(200, json!({ "ok": true, "state": state }))
        }
        ("POST", "/event") => match read_event_body(reader, headers) {
            Ok(body) => process_event_payload(&body, ctx.on_event.as_deref()),
            Err(err_resp) => err_resp,
        },
        ("OPTIONS", _) => HttpResponse::no_content_options(),
        _ => HttpResponse::json(404, json!({ "ok": false, "error": "bulunamadı" })),
    }
}

pub fn process_event_payload(
    body: &[u8],
    on_event: Option<&(dyn Fn(DevEvent) + Send + Sync)>,
) -> HttpResponse {
    if body.len() > MAX_BODY {
        return HttpResponse::json(413, json!({ "ok": false, "error": "gövde çok büyük" }));
    }
    let Ok(payload) = serde_json::from_slice::<Value>(body) else {
        return HttpResponse::json(400, json!({ "ok": false, "error": "geçersiz JSON" }));
    };
    let Some(event) = sanitize_event(&payload) else {
        return HttpResponse::json(
            400,
            json!({ "ok": false, "error": "geçersiz olay (type: build|test|deploy|note)" }),
        );
    };
    if let Some(cb) = on_event {
        cb(event.clone());
    }
    HttpResponse::json(202, json!({ "ok": true, "event": event }))
}

pub fn route_loopback_guard(remote_ip: &str) -> Option<HttpResponse> {
    if is_loopback(remote_ip) {
        None
    } else {
        Some(HttpResponse::json(
            403,
            json!({ "ok": false, "error": "yalnızca yerel bağlantı" }),
        ))
    }
}
