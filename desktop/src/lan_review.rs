// Local Wi-Fi mobile review server + pure-Rust ISO/IEC 18004 Byte-mode QR Code
// SVG generator (zero external crates). Lets a phone on the same LAN scan a QR
// code and review due Herbarium pages with FSRS grading that updates the
// desktop window live via `Host::call`.

use std::borrow::Cow;
use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use herbarium_core::Caller;
use percent_encoding::{AsciiSet, CONTROLS, percent_decode_str, utf8_percent_encode};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tauri::Manager;

use crate::commands::AppState;
use crate::protocol;

const RECALL_JS: &str = include_str!("recall.js");

const MAX_HEADER_BYTES: usize = 16 * 1024;
const MAX_BODY_BYTES: usize = 64 * 1024;
const MAX_CONCURRENT_CONNS: usize = 32;
const IO_TIMEOUT: Duration = Duration::from_secs(5);
const ACCEPT_POLL_MS: u64 = 80;

const PATH_SEGMENT_SET: &AsciiSet = &CONTROLS
    .add(b' ')
    .add(b'"')
    .add(b'<')
    .add(b'>')
    .add(b'`')
    .add(b'/')
    .add(b'\\')
    .add(b'?')
    .add(b'#')
    .add(b'%');

static TOKEN_COUNTER: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MobileReviewStatus {
    pub running: bool,
    pub url: Option<String>,
    pub token: Option<String>,
    pub qr_svg: Option<String>,
    pub due_count: usize,
}

struct RunningServer {
    url: String,
    token: String,
    qr_svg: String,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl Drop for RunningServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

pub struct LanReviewState(Mutex<Option<RunningServer>>);

impl LanReviewState {
    pub fn new() -> Self {
        Self(Mutex::new(None))
    }
}

impl Default for LanReviewState {
    fn default() -> Self {
        Self::new()
    }
}

fn current_due_count(app: &tauri::AppHandle) -> usize {
    let state = app.state::<AppState>();
    let Ok(host) = state.host.lock() else {
        return 0;
    };
    host.call(Caller::Ui, "review.due", json!({}))
        .ok()
        .and_then(|v| v.as_array().map(Vec::len))
        .unwrap_or(0)
}

pub fn status(app: &tauri::AppHandle) -> Result<MobileReviewStatus, String> {
    let due_count = current_due_count(app);
    let state = app.state::<AppState>();
    let guard = state.lan_review.0.lock().map_err(|e| e.to_string())?;
    if let Some(srv) = guard.as_ref() {
        Ok(MobileReviewStatus {
            running: true,
            url: Some(srv.url.clone()),
            token: Some(srv.token.clone()),
            qr_svg: Some(srv.qr_svg.clone()),
            due_count,
        })
    } else {
        Ok(MobileReviewStatus {
            running: false,
            url: None,
            token: None,
            qr_svg: None,
            due_count,
        })
    }
}

pub fn start(app: &tauri::AppHandle) -> Result<MobileReviewStatus, String> {
    let state = app.state::<AppState>();
    // Confirm a vault is open before binding a LAN socket.
    let due_count = {
        let host = state.host.lock().map_err(|e| e.to_string())?;
        if host.vault_path().is_none() {
            return Err("no vault open".into());
        }
        host.call(Caller::Ui, "review.due", json!({}))
            .ok()
            .and_then(|v| v.as_array().map(Vec::len))
            .unwrap_or(0)
    };

    let mut guard = state.lan_review.0.lock().map_err(|e| e.to_string())?;
    if let Some(srv) = guard.as_ref() {
        return Ok(MobileReviewStatus {
            running: true,
            url: Some(srv.url.clone()),
            token: Some(srv.token.clone()),
            qr_svg: Some(srv.qr_svg.clone()),
            due_count,
        });
    }

    let listener = TcpListener::bind("0.0.0.0:0")
        .map_err(|e| format!("could not start mobile review server: {e}"))?;
    listener
        .set_nonblocking(true)
        .map_err(|e| format!("could not configure mobile review socket: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("could not read server port: {e}"))?
        .port();

    let ip = detect_lan_ip();
    let token = generate_token();
    let url = format!("http://{ip}:{port}/?t={token}");
    let svg = qr_svg(&url)?;

    let stop = Arc::new(AtomicBool::new(false));
    let stop_flag = Arc::clone(&stop);
    let app_handle = app.clone();
    let expected_token = Arc::new(token.clone());

    let handle = thread::Builder::new()
        .name("herbarium-lan-review".into())
        .spawn(move || serve_loop(listener, app_handle, expected_token, stop_flag))
        .map_err(|e| format!("could not spawn mobile review thread: {e}"))?;

    tracing::info!("mobile review server started on http://{ip}:{port}/");

    *guard = Some(RunningServer {
        url: url.clone(),
        token: token.clone(),
        qr_svg: svg.clone(),
        stop,
        handle: Some(handle),
    });

    Ok(MobileReviewStatus {
        running: true,
        url: Some(url),
        token: Some(token),
        qr_svg: Some(svg),
        due_count,
    })
}

pub fn stop(app: &tauri::AppHandle) -> Result<MobileReviewStatus, String> {
    let running = {
        let state = app.state::<AppState>();
        let mut guard = state.lan_review.0.lock().map_err(|e| e.to_string())?;
        guard.take()
    };
    if let Some(mut srv) = running {
        srv.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = srv.handle.take() {
            let _ = handle.join();
        }
        tracing::info!("mobile review server stopped");
    }
    Ok(MobileReviewStatus {
        running: false,
        url: None,
        token: None,
        qr_svg: None,
        due_count: current_due_count(app),
    })
}

/// Detect the host's primary LAN IPv4 address using the OS routing table
/// (UDP `connect` selects an outbound interface without transmitting packets).
fn detect_lan_ip() -> String {
    if let Ok(sock) = UdpSocket::bind("0.0.0.0:0")
        && (sock.connect("192.0.2.1:80").is_ok() || sock.connect("8.8.8.8:80").is_ok())
        && let Ok(addr) = sock.local_addr()
    {
        let ip = addr.ip();
        if !ip.is_unspecified() {
            return ip.to_string();
        }
    }
    "127.0.0.1".to_string()
}

/// Generate a 24-character hex access token using OS-seeded `RandomState`,
/// wall-clock nanos, process id, and a monotonic counter.
fn generate_token() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let pid = std::process::id();
    let seq = TOKEN_COUNTER.fetch_add(1, Ordering::Relaxed);

    let mut out = String::with_capacity(24);
    for round in 0u64..3 {
        let mut h = RandomState::new().build_hasher();
        h.write_u128(nanos);
        h.write_u32(pid);
        h.write_u64(seq);
        h.write_u64(round);
        let word = h.finish();
        // Take 8 hex chars per independent RandomState -> 24 hex chars total.
        out.push_str(&format!("{:08x}", (word ^ (word >> 32)) as u32));
    }
    out
}

// ---------------------------------------------------------------------------
// Lightweight HTTP/1.1 Server
// ---------------------------------------------------------------------------

struct ActiveConnGuard(Arc<AtomicUsize>);

impl Drop for ActiveConnGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

fn serve_loop(
    listener: TcpListener,
    app: tauri::AppHandle,
    token: Arc<String>,
    stop: Arc<AtomicBool>,
) {
    let active = Arc::new(AtomicUsize::new(0));
    while !stop.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((stream, _peer)) => {
                if active.load(Ordering::Relaxed) >= MAX_CONCURRENT_CONNS {
                    let _ = send_response(
                        stream,
                        503,
                        "Service Unavailable",
                        &[("Content-Type", "text/plain; charset=utf-8")],
                        b"Server busy",
                    );
                    continue;
                }
                active.fetch_add(1, Ordering::Relaxed);
                let guard = ActiveConnGuard(Arc::clone(&active));
                let app = app.clone();
                let token = Arc::clone(&token);
                let _ = thread::spawn(move || {
                    let _guard = guard;
                    handle_connection(stream, &app, &token);
                });
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(ACCEPT_POLL_MS));
            }
            Err(e) => {
                if !stop.load(Ordering::Relaxed) {
                    tracing::warn!("mobile review accept error: {e}");
                }
                thread::sleep(Duration::from_millis(ACCEPT_POLL_MS));
            }
        }
    }
}

struct HttpRequest {
    method: String,
    path: String,
    query: Option<String>,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl HttpRequest {
    fn header(&self, name_lower: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k == name_lower)
            .map(|(_, v)| v.as_str())
    }
}

fn read_http_request(stream: &mut TcpStream) -> Option<HttpRequest> {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(IO_TIMEOUT));

    let mut buf = Vec::with_capacity(2048);
    let mut chunk = [0u8; 2048];
    let header_end = loop {
        if let Some(pos) = find_crlfcrlf(&buf) {
            break pos;
        }
        if buf.len() >= MAX_HEADER_BYTES {
            return None;
        }
        match stream.read(&mut chunk) {
            Ok(0) => return None,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
            Err(_) => return None,
        }
    };

    let head_str = std::str::from_utf8(&buf[..header_end]).ok()?;
    let mut lines = head_str.split("\r\n");
    let req_line = lines.next()?;
    let mut parts = req_line.split_whitespace();
    let method = parts.next()?.to_string();
    let target = parts.next()?;
    let _version = parts.next()?;

    let (raw_path, query) = match target.split_once('?') {
        Some((p, q)) => (p.to_string(), Some(q.to_string())),
        None => (target.to_string(), None),
    };

    let mut headers = Vec::new();
    let mut content_length: usize = 0;
    for line in lines {
        if line.is_empty() {
            continue;
        }
        if let Some((name, val)) = line.split_once(':') {
            let key = name.trim().to_ascii_lowercase();
            let value = val.trim().to_string();
            if key == "content-length" {
                content_length = value.parse::<usize>().ok()?;
                if content_length > MAX_BODY_BYTES {
                    return None;
                }
            }
            headers.push((key, value));
        }
    }

    let body_start = header_end + 4;
    let mut body = Vec::with_capacity(content_length);
    if buf.len() > body_start {
        body.extend_from_slice(&buf[body_start..]);
    }
    while body.len() < content_length {
        let remaining = content_length - body.len();
        let to_read = remaining.min(chunk.len());
        match stream.read(&mut chunk[..to_read]) {
            Ok(0) => break,
            Ok(n) => body.extend_from_slice(&chunk[..n]),
            Err(_) => return None,
        }
    }
    body.truncate(content_length);

    Some(HttpRequest {
        method,
        path: raw_path,
        query,
        headers,
        body,
    })
}

fn find_crlfcrlf(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

fn send_response(
    mut stream: TcpStream,
    status: u16,
    reason: &str,
    headers: &[(&str, &str)],
    body: &[u8],
) -> std::io::Result<()> {
    let mut head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    for (k, v) in headers {
        head.push_str(k);
        head.push_str(": ");
        head.push_str(v);
        head.push_str("\r\n");
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes())?;
    stream.write_all(body)?;
    stream.flush()
}

fn send_json(stream: TcpStream, status: u16, reason: &str, value: &serde_json::Value) {
    let body = serde_json::to_vec(value).unwrap_or_else(|_| b"{}".to_vec());
    let _ = send_response(
        stream,
        status,
        reason,
        &[
            ("Content-Type", "application/json; charset=utf-8"),
            ("Cache-Control", "no-store"),
            ("X-Content-Type-Options", "nosniff"),
        ],
        &body,
    );
}

fn send_tauri_response(stream: TcpStream, resp: tauri::http::Response<Cow<'static, [u8]>>) {
    let status = resp.status().as_u16();
    let reason = resp.status().canonical_reason().unwrap_or("OK");
    let owned_headers: Vec<(String, String)> = resp
        .headers()
        .iter()
        .filter_map(|(k, v)| {
            let name = k.as_str();
            if name.eq_ignore_ascii_case("content-length")
                || name.eq_ignore_ascii_case("connection")
            {
                return None;
            }
            v.to_str().ok().map(|vs| (name.to_string(), vs.to_string()))
        })
        .collect();
    let header_refs: Vec<(&str, &str)> = owned_headers
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let _ = send_response(stream, status, reason, &header_refs, resp.body().as_ref());
}

fn parse_query_param<'a>(query: &'a str, key: &str) -> Option<&'a str> {
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=')
            && k == key
        {
            return Some(v);
        }
    }
    None
}

fn extract_cookie<'a>(cookie_header: &'a str, name: &str) -> Option<&'a str> {
    for part in cookie_header.split(';') {
        if let Some((k, v)) = part.trim().split_once('=')
            && k.trim() == name
        {
            return Some(v.trim());
        }
    }
    None
}

fn token_eq(a: &str, b: &str) -> bool {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    if ab.len() != bb.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in ab.iter().zip(bb.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn decode_single_segment(raw: &str) -> Option<String> {
    let decoded = percent_decode_str(raw).decode_utf8().ok()?;
    if decoded.is_empty()
        || decoded == "."
        || decoded == ".."
        || decoded.contains(['/', '\\', '\0'])
    {
        return None;
    }
    Some(decoded.into_owned())
}

fn inject_recall_script(html: &str) -> String {
    let script = format!("<script>{RECALL_JS}</script>");
    if let Some(base_at) = html.find("<base ")
        && let Some(rel) = html[base_at..].find('>')
    {
        let at = base_at + rel + 1;
        let mut out = String::with_capacity(html.len() + script.len() + 1);
        out.push_str(&html[..at]);
        out.push('\n');
        out.push_str(&script);
        out.push_str(&html[at..]);
        return out;
    }
    format!("{script}\n{html}")
}

fn vault_path_of(app: &tauri::AppHandle) -> Option<PathBuf> {
    let state = app.state::<AppState>();
    let host = state.host.lock().ok()?;
    host.vault_path().map(PathBuf::from)
}

#[derive(Deserialize)]
struct CompletePayload {
    id: String,
    #[serde(default)]
    grade: Option<String>,
}

fn handle_connection(mut stream: TcpStream, app: &tauri::AppHandle, expected_token: &str) {
    let Some(req) = read_http_request(&mut stream) else {
        return;
    };

    // Auth check: ?t=<token>, Cookie: h_tok=<token>, or X-Herbarium-Token: <token>.
    let query_tok = req
        .query
        .as_deref()
        .and_then(|q| parse_query_param(q, "t"))
        .and_then(|v| percent_decode_str(v).decode_utf8().ok());
    let query_authed = query_tok
        .as_deref()
        .is_some_and(|t| token_eq(t, expected_token));
    let cookie_authed = req
        .header("cookie")
        .and_then(|c| extract_cookie(c, "h_tok"))
        .is_some_and(|t| token_eq(t, expected_token));
    let header_authed = req
        .header("x-herbarium-token")
        .is_some_and(|t| token_eq(t, expected_token));

    if !(query_authed || cookie_authed || header_authed) {
        if req.path.starts_with("/api/") {
            send_json(
                stream,
                401,
                "Unauthorized",
                &json!({ "error": "Unauthorized — scan the QR code from Herbarium." }),
            );
        } else {
            let _ = send_response(
                stream,
                401,
                "Unauthorized",
                &[
                    ("Content-Type", "text/html; charset=utf-8"),
                    ("Cache-Control", "no-store"),
                ],
                b"<!doctype html><meta charset=utf-8><meta name=viewport content='width=device-width,initial-scale=1'><body style='font:16px/1.5 system-ui;padding:32px;text-align:center'><h2>Unauthorized</h2><p>Scan the QR code in Herbarium on your desktop to start reviewing.</p></body>",
            );
        }
        return;
    }

    let method = req.method.as_str();
    let path = req.path.as_str();

    // GET /
    if method == "GET" && (path == "/" || path == "/index.html") {
        let mut headers: Vec<(&str, String)> = vec![
            ("Content-Type", "text/html; charset=utf-8".into()),
            ("Cache-Control", "no-store".into()),
            ("X-Content-Type-Options", "nosniff".into()),
        ];
        if query_authed {
            headers.push((
                "Set-Cookie",
                format!("h_tok={expected_token}; HttpOnly; SameSite=Lax; Path=/"),
            ));
        }
        let refs: Vec<(&str, &str)> = headers.iter().map(|(k, v)| (*k, v.as_str())).collect();
        let _ = send_response(stream, 200, "OK", &refs, MOBILE_APP_HTML.as_bytes());
        return;
    }

    // GET /api/due
    if method == "GET" && path == "/api/due" {
        let res = {
            let state = app.state::<AppState>();
            match state.host.lock() {
                Ok(host) => host.call(Caller::Ui, "review.due", json!({})),
                Err(e) => Err(e.to_string()),
            }
        };
        match res {
            Ok(val) => send_json(stream, 200, "OK", &val),
            Err(err) => send_json(
                stream,
                500,
                "Internal Server Error",
                &json!({ "error": err }),
            ),
        }
        return;
    }

    // GET /api/preview/<id>
    if method == "GET"
        && let Some(raw_id) = path.strip_prefix("/api/preview/")
    {
        let Some(id) = decode_single_segment(raw_id) else {
            send_json(
                stream,
                400,
                "Bad Request",
                &json!({ "error": "invalid page id" }),
            );
            return;
        };
        let res = {
            let state = app.state::<AppState>();
            match state.host.lock() {
                Ok(host) => host.call(Caller::Ui, "review.preview", json!({ "id": id })),
                Err(e) => Err(e.to_string()),
            }
        };
        match res {
            Ok(val) => send_json(stream, 200, "OK", &val),
            Err(err) => send_json(stream, 404, "Not Found", &json!({ "error": err })),
        }
        return;
    }

    // POST /api/complete
    if method == "POST" && path == "/api/complete" {
        let payload: CompletePayload = match serde_json::from_slice(&req.body) {
            Ok(p) => p,
            Err(e) => {
                send_json(
                    stream,
                    400,
                    "Bad Request",
                    &json!({ "error": format!("invalid JSON: {e}") }),
                );
                return;
            }
        };
        let grade = payload.grade.as_deref().unwrap_or("good");
        if !matches!(grade, "again" | "hard" | "good" | "easy") {
            send_json(
                stream,
                400,
                "Bad Request",
                &json!({ "error": "grade must be again, hard, good, or easy" }),
            );
            return;
        }
        let res = {
            let state = app.state::<AppState>();
            match state.host.lock() {
                Ok(host) => host.call(
                    Caller::Ui,
                    "review.complete",
                    json!({ "id": payload.id, "grade": grade }),
                ),
                Err(e) => Err(e.to_string()),
            }
        };
        match res {
            Ok(val) => send_json(stream, 200, "OK", &val),
            Err(err) => send_json(stream, 400, "Bad Request", &json!({ "error": err })),
        }
        return;
    }

    // GET /_herbarium/<rest>
    if method == "GET"
        && let Some(raw_rest) = path.strip_prefix("/_herbarium/")
    {
        let Some(vault) = vault_path_of(app) else {
            let _ = send_response(stream, 404, "Not Found", &[], b"No vault open");
            return;
        };
        let Some(validated) = protocol::validate_relative_path(raw_rest) else {
            let _ = send_response(stream, 400, "Bad Request", &[], b"Invalid path");
            return;
        };
        let rel = format!("_herbarium/{validated}");
        if let Some(resp) = protocol::reserved_response(&vault, &rel) {
            send_tauri_response(stream, resp);
        } else {
            let _ = send_response(stream, 404, "Not Found", &[], b"Not found");
        }
        return;
    }

    // GET /page/<id> and GET /page/<id>/<asset...>
    if method == "GET"
        && let Some(rest) = path.strip_prefix("/page/")
    {
        let (first_seg, asset_rest) = match rest.split_once('/') {
            Some((id, tail)) if !tail.is_empty() => (id, Some(tail)),
            Some((id, _)) => (id, None),
            None => (rest, None),
        };
        let Some(page_id) = decode_single_segment(first_seg) else {
            let _ = send_response(stream, 400, "Bad Request", &[], b"Invalid page id");
            return;
        };

        if let Some(raw_rel) = asset_rest {
            serve_page_asset(stream, app, &page_id, raw_rel);
        } else {
            let recall = req
                .query
                .as_deref()
                .is_some_and(|q| q.split('&').any(|pair| pair == "recall=1"));
            serve_page_html(stream, app, &page_id, recall);
        }
        return;
    }

    if method != "GET" && method != "POST" {
        let _ = send_response(
            stream,
            405,
            "Method Not Allowed",
            &[],
            b"Method not allowed",
        );
    } else {
        let _ = send_response(stream, 404, "Not Found", &[], b"Not found");
    }
}

fn serve_page_html(stream: TcpStream, app: &tauri::AppHandle, page_id: &str, recall: bool) {
    let page = {
        let state = app.state::<AppState>();
        match state.host.lock() {
            Ok(host) => host.call(
                Caller::Ui,
                "pages.get",
                json!({ "id": page_id, "format": "html" }),
            ),
            Err(e) => Err(e.to_string()),
        }
    };
    let Ok(page) = page else {
        let _ = send_response(
            stream,
            404,
            "Not Found",
            &[("Content-Type", "text/html; charset=utf-8")],
            b"<p>Page not found.</p>",
        );
        return;
    };

    let raw_html = page["html"].as_str().unwrap_or_default();
    let allow_cdn = page["meta"]["allowCdn"].as_bool().unwrap_or(false);
    let encoded_id = utf8_percent_encode(page_id, PATH_SEGMENT_SET).to_string();
    let base_href = format!("/page/{encoded_id}/");
    let mut html = protocol::inject_base_tag(raw_html, &base_href);
    if recall {
        html = inject_recall_script(&html);
    }

    let csp = if allow_cdn {
        protocol::CSP_ALLOW
    } else {
        protocol::CSP_BLOCK
    };

    let _ = send_response(
        stream,
        200,
        "OK",
        &[
            ("Content-Type", "text/html; charset=utf-8"),
            ("Content-Security-Policy", csp),
            ("Cache-Control", "no-store"),
            ("X-Content-Type-Options", "nosniff"),
        ],
        html.as_bytes(),
    );
}

fn serve_page_asset(stream: TcpStream, app: &tauri::AppHandle, page_id: &str, raw_rel: &str) {
    let Some(rel) = protocol::validate_relative_path(raw_rel) else {
        let _ = send_response(stream, 400, "Bad Request", &[], b"Invalid asset path");
        return;
    };
    let Some(vault) = vault_path_of(app) else {
        let _ = send_response(stream, 404, "Not Found", &[], b"No vault open");
        return;
    };

    // Reserved paths (`_herbarium/lib/*`, `_herbarium/deps/*`, `_herbarium/render/*`).
    if let Some(resp) = protocol::reserved_response(&vault, &rel) {
        send_tauri_response(stream, resp);
        return;
    }

    let folder: Option<String> = {
        let state = app.state::<AppState>();
        let Ok(host) = state.host.lock() else {
            let _ = send_response(stream, 500, "Internal Server Error", &[], b"Lock error");
            return;
        };
        let Ok(page) = host.call(Caller::Ui, "pages.get", json!({ "id": page_id })) else {
            let _ = send_response(stream, 404, "Not Found", &[], b"Page not found");
            return;
        };
        page["meta"]["folder"].as_str().map(str::to_owned)
    };

    let html_path = herbarium_core::vault::html_path(&vault, page_id, folder.as_deref());
    let page_folder = html_path.parent().unwrap_or(&vault);
    let Some(file_path) = protocol::resolve_safe_asset_path(&vault, page_folder, &rel) else {
        let _ = send_response(stream, 404, "Not Found", &[], b"Not found");
        return;
    };
    let Ok(bytes) = std::fs::read(&file_path) else {
        let _ = send_response(stream, 404, "Not Found", &[], b"Not found");
        return;
    };
    let mime = protocol::mime_for_path(&file_path);
    let _ = send_response(
        stream,
        200,
        "OK",
        &[
            ("Content-Type", mime),
            ("X-Content-Type-Options", "nosniff"),
        ],
        &bytes,
    );
}

// ---------------------------------------------------------------------------
// Pure-Rust QR Code SVG Generator (ISO/IEC 18004, Byte Mode, Level L, V2–V6)
// ---------------------------------------------------------------------------

struct QrVersionSpec {
    version: usize,
    size: usize,
    alignment: usize,
    num_blocks: usize,
    data_per_block: usize,
    ecc_per_block: usize,
    byte_capacity: usize,
}

const QR_SPECS_L: [QrVersionSpec; 5] = [
    QrVersionSpec {
        version: 2,
        size: 25,
        alignment: 18,
        num_blocks: 1,
        data_per_block: 34,
        ecc_per_block: 10,
        byte_capacity: 32,
    },
    QrVersionSpec {
        version: 3,
        size: 29,
        alignment: 22,
        num_blocks: 1,
        data_per_block: 55,
        ecc_per_block: 15,
        byte_capacity: 53,
    },
    QrVersionSpec {
        version: 4,
        size: 33,
        alignment: 26,
        num_blocks: 1,
        data_per_block: 80,
        ecc_per_block: 20,
        byte_capacity: 78,
    },
    QrVersionSpec {
        version: 5,
        size: 37,
        alignment: 30,
        num_blocks: 1,
        data_per_block: 108,
        ecc_per_block: 26,
        byte_capacity: 106,
    },
    QrVersionSpec {
        version: 6,
        size: 41,
        alignment: 34,
        num_blocks: 2,
        data_per_block: 68,
        ecc_per_block: 18,
        byte_capacity: 134,
    },
];

fn gf_mul(mut a: u8, mut b: u8) -> u8 {
    let mut prod = 0u8;
    for _ in 0..8 {
        if (b & 1) != 0 {
            prod ^= a;
        }
        let hi = (a & 0x80) != 0;
        a <<= 1;
        if hi {
            a ^= 0x1D; // Primitive polynomial x^8 + x^4 + x^3 + x^2 + 1 (0x11D)
        }
        b >>= 1;
    }
    prod
}

fn rs_generator_poly(degree: usize) -> Vec<u8> {
    let mut poly = vec![1u8];
    let mut root = 1u8;
    for _ in 0..degree {
        let mut next = vec![0u8; poly.len() + 1];
        next[0] = poly[0];
        for i in 1..poly.len() {
            next[i] = poly[i] ^ gf_mul(poly[i - 1], root);
        }
        next[poly.len()] = gf_mul(poly[poly.len() - 1], root);
        poly = next;
        root = gf_mul(root, 2);
    }
    poly
}

fn rs_ecc(data: &[u8], ec_len: usize) -> Vec<u8> {
    let gen_poly = rs_generator_poly(ec_len);
    let mut rem = vec![0u8; ec_len];
    for &byte in data {
        let factor = byte ^ rem[0];
        rem.copy_within(1.., 0);
        rem[ec_len - 1] = 0;
        for j in 0..ec_len {
            rem[j] ^= gf_mul(gen_poly[j + 1], factor);
        }
    }
    rem
}

/// 15-bit BCH(15,5) format information for Error Correction Level L (`01`) and
/// mask `0..=7`, XORed with ISO/IEC 18004 mask `0x5412`.
fn qr_format_bits(mask: u8) -> u16 {
    let data: u16 = (0b01 << 3) | u16::from(mask & 7);
    let mut rem = data << 10;
    for i in (0..5).rev() {
        if (rem & (1 << (i + 10))) != 0 {
            rem ^= 0x537 << i;
        }
    }
    ((data << 10) | rem) ^ 0x5412
}

fn mask_bit(mask: u8, r: usize, c: usize) -> bool {
    match mask {
        0 => (r + c).is_multiple_of(2),
        1 => r.is_multiple_of(2),
        2 => c.is_multiple_of(3),
        3 => (r + c).is_multiple_of(3),
        4 => (r / 2 + c / 3).is_multiple_of(2),
        5 => (r * c) % 2 + (r * c) % 3 == 0,
        6 => ((r * c) % 2 + (r * c) % 3).is_multiple_of(2),
        _ => ((r + c) % 2 + (r * c) % 3).is_multiple_of(2),
    }
}

fn place_finder(modules: &mut [Vec<bool>], is_func: &mut [Vec<bool>], top: usize, left: usize) {
    let n = modules.len() as isize;
    for dr in -1..=7 {
        for dc in -1..=7 {
            let r = top as isize + dr;
            let c = left as isize + dc;
            if r < 0 || r >= n || c < 0 || c >= n {
                continue;
            }
            let dark = (0..=6).contains(&dr)
                && (0..=6).contains(&dc)
                && (dr == 0
                    || dr == 6
                    || dc == 0
                    || dc == 6
                    || ((2..=4).contains(&dr) && (2..=4).contains(&dc)));
            modules[r as usize][c as usize] = dark;
            is_func[r as usize][c as usize] = true;
        }
    }
}

fn place_alignment(modules: &mut [Vec<bool>], is_func: &mut [Vec<bool>], center: usize) {
    for dr in -2isize..=2 {
        for dc in -2isize..=2 {
            let r = (center as isize + dr) as usize;
            let c = (center as isize + dc) as usize;
            modules[r][c] = dr.abs().max(dc.abs()) != 1;
            is_func[r][c] = true;
        }
    }
}

fn write_format_bits(modules: &mut [Vec<bool>], bits: u16) {
    let n = modules.len();
    let bit = |idx: u32| ((bits >> idx) & 1) != 0;

    // Copy 1: around top-left finder pattern.
    let copy1 = [
        (8, 0),
        (8, 1),
        (8, 2),
        (8, 3),
        (8, 4),
        (8, 5),
        (8, 7),
        (8, 8),
        (7, 8),
        (5, 8),
        (4, 8),
        (3, 8),
        (2, 8),
        (1, 8),
        (0, 8),
    ];
    for (i, &(r, c)) in copy1.iter().enumerate() {
        modules[r][c] = bit((14 - i) as u32);
    }

    // Copy 2: bottom-left column (bits 14..=8) + top-right row (bits 7..=0).
    for i in 0..7 {
        modules[n - 1 - i][8] = bit((14 - i) as u32);
    }
    for i in 0..8 {
        modules[8][n - 8 + i] = bit((7 - i) as u32);
    }
}

fn qr_penalty(modules: &[Vec<bool>]) -> usize {
    let n = modules.len();
    let mut score = 0usize;

    // Rule 1: runs of >= 5 same-color modules in rows and columns.
    for row in modules {
        let mut run = 1usize;
        for c in 1..n {
            if row[c] == row[c - 1] {
                run += 1;
            } else {
                if run >= 5 {
                    score += 3 + (run - 5);
                }
                run = 1;
            }
        }
        if run >= 5 {
            score += 3 + (run - 5);
        }
    }
    for c in 0..n {
        let mut run = 1usize;
        for r in 1..n {
            if modules[r][c] == modules[r - 1][c] {
                run += 1;
            } else {
                if run >= 5 {
                    score += 3 + (run - 5);
                }
                run = 1;
            }
        }
        if run >= 5 {
            score += 3 + (run - 5);
        }
    }

    // Rule 2: 2x2 uniform blocks.
    for r in 0..n - 1 {
        for c in 0..n - 1 {
            let v = modules[r][c];
            if modules[r][c + 1] == v && modules[r + 1][c] == v && modules[r + 1][c + 1] == v {
                score += 3;
            }
        }
    }

    // Rule 4: dark-module ratio deviation from 50%.
    let dark: usize = modules
        .iter()
        .map(|row| row.iter().filter(|&&b| b).count())
        .sum();
    let total = n * n;
    let pct = (dark * 100) / total;
    score += (pct.abs_diff(50) / 5) * 10;

    score
}

fn encode_qr_matrix(payload: &[u8]) -> Result<Vec<Vec<bool>>, String> {
    let spec = QR_SPECS_L
        .iter()
        .find(|s| payload.len() <= s.byte_capacity)
        .ok_or_else(|| {
            format!(
                "URL is too long for QR code ({} bytes, max 134)",
                payload.len()
            )
        })?;

    let total_data = spec.num_blocks * spec.data_per_block;
    let total_bits = total_data * 8;

    // 1. Build Byte-mode bit stream: mode (0100) + 8-bit length + payload bytes.
    let mut bits = Vec::with_capacity(total_bits);
    let push_bits = |bits: &mut Vec<bool>, val: u32, count: u32| {
        for i in (0..count).rev() {
            bits.push(((val >> i) & 1) != 0);
        }
    };
    push_bits(&mut bits, 0b0100, 4);
    push_bits(&mut bits, payload.len() as u32, 8);
    for &b in payload {
        push_bits(&mut bits, u32::from(b), 8);
    }
    // Terminator (up to 4 zero bits).
    let term = (total_bits - bits.len()).min(4);
    bits.extend(std::iter::repeat_n(false, term));
    // Byte-align with 0 bits.
    while !bits.len().is_multiple_of(8) {
        bits.push(false);
    }

    let mut data_cw = Vec::with_capacity(total_data);
    for chunk in bits.as_chunks::<8>().0 {
        let mut byte = 0u8;
        for &bit in chunk {
            byte = (byte << 1) | u8::from(bit);
        }
        data_cw.push(byte);
    }
    // Pad alternating 0xEC, 0x11.
    let mut pad_toggle = false;
    while data_cw.len() < total_data {
        data_cw.push(if pad_toggle { 0x11 } else { 0xEC });
        pad_toggle = !pad_toggle;
    }

    // 2. Reed-Solomon ECC per block and interleave codewords.
    let data_blocks: Vec<&[u8]> = data_cw.chunks_exact(spec.data_per_block).collect();
    let ecc_blocks: Vec<Vec<u8>> = data_blocks
        .iter()
        .map(|blk| rs_ecc(blk, spec.ecc_per_block))
        .collect();

    let mut final_cw =
        Vec::with_capacity(spec.num_blocks * (spec.data_per_block + spec.ecc_per_block));
    for i in 0..spec.data_per_block {
        for blk in &data_blocks {
            final_cw.push(blk[i]);
        }
    }
    for i in 0..spec.ecc_per_block {
        for blk in &ecc_blocks {
            final_cw.push(blk[i]);
        }
    }

    // 3. Place function patterns.
    let n = spec.size;
    let mut modules = vec![vec![false; n]; n];
    let mut is_func = vec![vec![false; n]; n];

    place_finder(&mut modules, &mut is_func, 0, 0);
    place_finder(&mut modules, &mut is_func, 0, n - 7);
    place_finder(&mut modules, &mut is_func, n - 7, 0);

    // Timing patterns.
    for i in 8..n - 8 {
        let dark = i % 2 == 0;
        modules[6][i] = dark;
        is_func[6][i] = true;
        modules[i][6] = dark;
        is_func[i][6] = true;
    }

    // Alignment pattern (V2..V6 each have one at (alignment, alignment)).
    place_alignment(&mut modules, &mut is_func, spec.alignment);

    // Reserve format information areas and set dark module at (4*V + 9, 8).
    for i in 0..=8 {
        is_func[8][i] = true;
        is_func[i][8] = true;
    }
    for i in n - 8..n {
        is_func[i][8] = true;
        is_func[8][i] = true;
    }
    modules[4 * spec.version + 9][8] = true;
    is_func[4 * spec.version + 9][8] = true;

    // 4. Data placement zigzag.
    let mut bit_idx = 0usize;
    let total_cw_bits = final_cw.len() * 8;
    let mut upward = true;
    let mut right = n as isize - 1;
    while right >= 1 {
        if right == 6 {
            right -= 1;
        }
        for step in 0..n {
            let r = if upward { n - 1 - step } else { step };
            for dx in 0..2 {
                let c = (right - dx) as usize;
                if !is_func[r][c] {
                    let dark = if bit_idx < total_cw_bits {
                        let byte = final_cw[bit_idx / 8];
                        ((byte >> (7 - (bit_idx % 8))) & 1) != 0
                    } else {
                        false
                    };
                    modules[r][c] = dark;
                    bit_idx += 1;
                }
            }
        }
        upward = !upward;
        right -= 2;
    }

    // 5. Evaluate all 8 masks and keep the lowest-penalty matrix.
    let mut best_modules = modules.clone();
    let mut best_score = usize::MAX;
    for mask in 0u8..8 {
        let mut cand = modules.clone();
        for r in 0..n {
            for c in 0..n {
                if !is_func[r][c] && mask_bit(mask, r, c) {
                    cand[r][c] = !cand[r][c];
                }
            }
        }
        write_format_bits(&mut cand, qr_format_bits(mask));
        let score = qr_penalty(&cand);
        if score < best_score {
            best_score = score;
            best_modules = cand;
        }
    }

    Ok(best_modules)
}

/// Render `text` as a minimal, crisp ISO/IEC 18004 QR Code SVG with a 4-module
/// quiet zone.
pub fn qr_svg(text: &str) -> Result<String, String> {
    let matrix = encode_qr_matrix(text.as_bytes())?;
    let n = matrix.len();
    let quiet = 4usize;
    let total = n + quiet * 2;

    let mut path = String::with_capacity(n * n * 4);
    for (r, row) in matrix.iter().enumerate() {
        let y = r + quiet;
        let mut c = 0;
        while c < n {
            if row[c] {
                let start = c;
                while c < n && row[c] {
                    c += 1;
                }
                let run = c - start;
                path.push_str(&format!("M{},{}h{}v1h-{}z", start + quiet, y, run, run));
            } else {
                c += 1;
            }
        }
    }

    Ok(format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {total} {total}" shape-rendering="crispEdges"><rect width="{total}" height="{total}" fill="#ffffff"/><path fill="#111111" d="{path}"/></svg>"##
    ))
}

// ---------------------------------------------------------------------------
// Mobile-first HTML5 Review App
// ---------------------------------------------------------------------------

const MOBILE_APP_HTML: &str = r##"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover">
<title>Herbarium · Mobile Review</title>
<style>
:root {
  color-scheme: light dark;
  --bg: #f8f7f4;
  --surface: #ffffff;
  --border: #e2e0d8;
  --text: #222526;
  --muted: #6c6a65;
  --accent: #346538;
  --again: #c0392b;
  --hard: #b9770e;
  --good: #2d6a4f;
  --easy: #1f618d;
}
@media (prefers-color-scheme: dark) {
  :root {
    --bg: #161716;
    --surface: #202120;
    --border: #323331;
    --text: #ecebe8;
    --muted: #9b9994;
    --accent: #8cbf91;
    --again: #e06c60;
    --hard: #e0a84b;
    --good: #6ec48c;
    --easy: #6aa9dc;
  }
}
* { box-sizing: border-box; -webkit-tap-highlight-color: transparent; }
html, body { height: 100%; margin: 0; background: var(--bg); color: var(--text); font: 15px/1.4 system-ui, -apple-system, 'Segoe UI', sans-serif; }
body { display: flex; flex-direction: column; overflow: hidden; }
header {
  display: flex; align-items: center; gap: 10px;
  padding: max(10px, env(safe-area-inset-top)) 12px 10px;
  background: var(--surface); border-bottom: 1px solid var(--border);
  flex-shrink: 0;
}
.title { flex: 1; min-width: 0; font-weight: 600; font-size: 15px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.pill {
  font-size: 12px; font-weight: 600; padding: 3px 8px; border-radius: 999px;
  background: var(--bg); border: 1px solid var(--border); color: var(--muted); flex-shrink: 0;
}
.icon-btn {
  appearance: none; border: 1px solid var(--border); background: var(--bg); color: var(--text);
  border-radius: 8px; padding: 6px 10px; font-size: 12px; font-weight: 600; cursor: pointer; flex-shrink: 0;
}
.icon-btn.active { border-color: var(--accent); color: var(--accent); }
main { flex: 1; position: relative; min-height: 0; background: var(--surface); }
iframe { width: 100%; height: 100%; border: 0; display: block; background: #fff; }
.empty {
  display: none; flex-direction: column; align-items: center; justify-content: center;
  text-align: center; height: 100%; padding: 32px; gap: 12px;
}
.empty.show { display: flex; }
.empty h2 { margin: 0; font-size: 22px; }
.empty p { margin: 0; color: var(--muted); max-width: 320px; }
.primary-btn {
  margin-top: 8px; appearance: none; border: 0; border-radius: 10px;
  background: var(--accent); color: #fff; font-weight: 600; font-size: 15px;
  padding: 12px 20px; cursor: pointer;
}
footer {
  display: grid; grid-template-columns: repeat(4, 1fr); gap: 8px;
  padding: 10px 10px max(12px, env(safe-area-inset-bottom));
  background: var(--surface); border-top: 1px solid var(--border); flex-shrink: 0;
}
footer.hidden { display: none; }
.grade-btn {
  appearance: none; border: 1px solid var(--border); background: var(--bg);
  border-radius: 12px; padding: 10px 4px; cursor: pointer;
  display: flex; flex-direction: column; align-items: center; gap: 2px;
  min-height: 56px; justify-content: center; transition: transform .08s ease, opacity .15s ease;
}
.grade-btn:active { transform: scale(0.97); }
.grade-btn:disabled { opacity: 0.45; cursor: default; }
.grade-name { font-weight: 700; font-size: 14px; }
.grade-int { font-size: 11px; color: var(--muted); font-variant-numeric: tabular-nums; }
.grade-btn[data-grade="again"] .grade-name { color: var(--again); }
.grade-btn[data-grade="hard"] .grade-name { color: var(--hard); }
.grade-btn[data-grade="good"] .grade-name { color: var(--good); }
.grade-btn[data-grade="easy"] .grade-name { color: var(--easy); }
.toast {
  position: fixed; top: 64px; left: 50%; transform: translateX(-50%);
  background: #222; color: #fff; padding: 8px 14px; border-radius: 999px;
  font-size: 13px; opacity: 0; pointer-events: none; transition: opacity .2s ease; z-index: 20;
}
.toast.show { opacity: 0.94; }
</style>
</head>
<body>
<header>
  <div id="pageTitle" class="title">Loading queue…</div>
  <span id="counter" class="pill">0</span>
  <button id="recallBtn" class="icon-btn active" type="button" title="Toggle Recall Quiz">Quiz</button>
  <button id="reloadBtn" class="icon-btn" type="button" title="Refresh">↻</button>
</header>
<main>
  <iframe id="reader" sandbox="allow-scripts allow-same-origin allow-forms"></iframe>
  <div id="emptyState" class="empty">
    <div style="font-size:44px" aria-hidden="true">🌿</div>
    <h2 id="emptyTitle">All caught up!</h2>
    <p id="emptyDesc">No pages are due for review right now. Great work.</p>
    <button id="refreshQueueBtn" class="primary-btn" type="button">Refresh queue</button>
  </div>
</main>
<footer id="gradeBar" class="hidden">
  <button class="grade-btn" data-grade="again" type="button"><span class="grade-name">Again</span><span class="grade-int" id="int-again">…</span></button>
  <button class="grade-btn" data-grade="hard" type="button"><span class="grade-name">Hard</span><span class="grade-int" id="int-hard">…</span></button>
  <button class="grade-btn" data-grade="good" type="button"><span class="grade-name">Good</span><span class="grade-int" id="int-good">…</span></button>
  <button class="grade-btn" data-grade="easy" type="button"><span class="grade-name">Easy</span><span class="grade-int" id="int-easy">…</span></button>
</footer>
<div id="toast" class="toast"></div>
<script>
(function () {
  var queue = [];
  var reviewed = 0;
  var totalInitial = 0;
  var recallMode = true;
  var busy = false;

  var titleEl = document.getElementById("pageTitle");
  var counterEl = document.getElementById("counter");
  var reader = document.getElementById("reader");
  var emptyState = document.getElementById("emptyState");
  var emptyTitle = document.getElementById("emptyTitle");
  var emptyDesc = document.getElementById("emptyDesc");
  var gradeBar = document.getElementById("gradeBar");
  var recallBtn = document.getElementById("recallBtn");
  var reloadBtn = document.getElementById("reloadBtn");
  var refreshQueueBtn = document.getElementById("refreshQueueBtn");
  var toastEl = document.getElementById("toast");
  var gradeBtns = Array.prototype.slice.call(document.querySelectorAll(".grade-btn"));

  function toast(msg) {
    toastEl.textContent = msg;
    toastEl.classList.add("show");
    clearTimeout(toast._t);
    toast._t = setTimeout(function () { toastEl.classList.remove("show"); }, 2200);
  }

  function fmtMinutes(m) {
    if (typeof m !== "number" || !isFinite(m)) return "—";
    if (m < 60) return m + "m";
    if (m < 1440) {
      var h = Math.round(m / 60);
      return h + "h";
    }
    var d = Math.round(m / 1440);
    if (d < 30) return d + "d";
    if (d < 365) return Math.round(d / 30) + "mo";
    return (d / 365).toFixed(1).replace(/\.0$/, "") + "y";
  }

  function setButtonsDisabled(disabled) {
    gradeBtns.forEach(function (b) { b.disabled = disabled; });
  }

  function showCurrent() {
    if (!queue.length) {
      reader.style.display = "none";
      reader.src = "about:blank";
      gradeBar.classList.add("hidden");
      emptyState.classList.add("show");
      titleEl.textContent = "Herbarium Review";
      counterEl.textContent = "Done";
      emptyTitle.textContent = reviewed > 0 ? "Session complete!" : "All caught up!";
      emptyDesc.textContent = reviewed > 0
        ? "You reviewed " + reviewed + " page" + (reviewed === 1 ? "" : "s") + ". Your desktop vault is updated."
        : "No pages are due for review right now.";
      return;
    }
    var item = queue[0];
    emptyState.classList.remove("show");
    reader.style.display = "block";
    gradeBar.classList.remove("hidden");
    titleEl.textContent = item.title || item.id;
    var pos = reviewed + 1;
    var total = Math.max(totalInitial, reviewed + queue.length);
    counterEl.textContent = pos + " / " + total;
    reader.src = "/page/" + encodeURIComponent(item.id) + (recallMode ? "?recall=1" : "");

    ["again", "hard", "good", "easy"].forEach(function (g) {
      document.getElementById("int-" + g).textContent = "…";
    });
    fetch("/api/preview/" + encodeURIComponent(item.id), { credentials: "same-origin" })
      .then(function (r) { return r.ok ? r.json() : null; })
      .then(function (p) {
        if (!p || !queue.length || queue[0].id !== item.id) return;
        ["again", "hard", "good", "easy"].forEach(function (g) {
          document.getElementById("int-" + g).textContent = fmtMinutes(p[g]);
        });
      })
      .catch(function () {});
  }

  function loadQueue() {
    busy = true;
    setButtonsDisabled(true);
    fetch("/api/due", { credentials: "same-origin" })
      .then(function (r) {
        if (!r.ok) throw new Error("HTTP " + r.status);
        return r.json();
      })
      .then(function (items) {
        queue = Array.isArray(items) ? items : [];
        if (totalInitial === 0) totalInitial = queue.length;
        showCurrent();
      })
      .catch(function (err) {
        toast("Could not load queue: " + err.message);
      })
      .finally(function () {
        busy = false;
        setButtonsDisabled(false);
      });
  }

  function submitGrade(grade) {
    if (busy || !queue.length) return;
    var item = queue[0];
    busy = true;
    setButtonsDisabled(true);
    fetch("/api/complete", {
      method: "POST",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ id: item.id, grade: grade })
    })
      .then(function (r) {
        if (!r.ok) throw new Error("HTTP " + r.status);
        return r.json();
      })
      .then(function () {
        queue.shift();
        reviewed += 1;
        showCurrent();
      })
      .catch(function (err) {
        toast("Could not save grade: " + err.message);
      })
      .finally(function () {
        busy = false;
        setButtonsDisabled(false);
      });
  }

  gradeBtns.forEach(function (btn) {
    btn.addEventListener("click", function () { submitGrade(btn.getAttribute("data-grade")); });
  });

  recallBtn.addEventListener("click", function () {
    recallMode = !recallMode;
    recallBtn.classList.toggle("active", recallMode);
    if (queue.length) showCurrent();
  });

  reloadBtn.addEventListener("click", loadQueue);
  refreshQueueBtn.addEventListener("click", function () {
    reviewed = 0;
    totalInitial = 0;
    loadQueue();
  });

  loadQueue();
})();
</script>
</body>
</html>
"##;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qr_format_bits_match_iso_table() {
        // ISO/IEC 18004 Table C.1: Error Correction Level L (01) + Mask 0 (000) -> 0x77C4.
        assert_eq!(qr_format_bits(0), 0x77C4);
    }

    #[test]
    fn qr_svg_handles_short_and_long_lan_urls() {
        let short = qr_svg("http://10.0.0.2:8080/?t=abcd").expect("V2 QR");
        assert!(
            short.starts_with(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 33 33""#)
        );
        assert!(short.contains("<rect ") && short.contains(r##"<path fill="#111111" d="M"##));

        // 53 bytes fits in Version 3 (29x29 + 8 quiet = 37).
        let typical_v3 =
            qr_svg("http://192.168.1.42:54321/?t=a1b2c3d4e5f6a1b2c3d4e5f6").expect("V3 QR");
        assert!(
            typical_v3
                .starts_with(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 37 37""#)
        );
        assert!(typical_v3.contains(r##"<path fill="#111111" d="M"##));

        // 55 bytes promotes to Version 4 (33x33 + 8 quiet = 41).
        let typical_v4 =
            qr_svg("http://192.168.100.42:54321/?t=a1b2c3d4e5f6a1b2c3d4e5f6").expect("V4 QR");
        assert!(
            typical_v4
                .starts_with(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 41 41""#)
        );
        assert!(typical_v4.contains(r##"<path fill="#111111" d="M"##));

        // 130 bytes exercises Version 6 (41x41 + 8 quiet = 49, 2-block RS interleaving).
        let long_url = format!("http://192.168.100.200:54321/?t={}", "a".repeat(98));
        assert!(long_url.len() > 106 && long_url.len() <= 134);
        let long_svg = qr_svg(&long_url).expect("V6 QR");
        assert!(
            long_svg.starts_with(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 49 49""#)
        );
        assert!(long_svg.contains(r##"<path fill="#111111" d="M"##));

        // Over 134 bytes returns a clean error instead of panicking.
        assert!(qr_svg(&"x".repeat(135)).is_err());
    }

    #[test]
    fn auth_helpers_parse_tokens_safely() {
        assert_eq!(
            parse_query_param("a=1&t=secret123&b=2", "t"),
            Some("secret123")
        );
        assert_eq!(parse_query_param("foo=bar", "t"), None);
        assert_eq!(
            extract_cookie("other=1; h_tok=abc999; x=2", "h_tok"),
            Some("abc999")
        );
        assert!(token_eq("abc123", "abc123"));
        assert!(!token_eq("abc123", "abc124"));
        assert!(!token_eq("abc", "abcd"));
    }
}
