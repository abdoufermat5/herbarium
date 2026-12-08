// Quick capture outside the window: a global shortcut (and the tray) saves
// the clipboard's HTML as a page; optional watchers offer to save HTML files
// that land in the Downloads folder and whole HTML pages that get copied.
// Everything lands in the Inbox with network access off, like the browser
// extension's saves.

use std::collections::HashSet;
use std::io::Read;
use std::net::{IpAddr, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

use herbarium_core::Caller;
use herbarium_core::content::{extract_title, looks_like_html};
use serde::Serialize;
use serde_json::json;
use tauri::{AppHandle, Emitter, Manager, Runtime};
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_notification::NotificationExt;

use crate::AppState;
use crate::native_host::INBOX;

/// Event telling the UI the vault changed outside it (reload the lists).
pub const VAULT_CHANGED: &str = "vault-changed";
/// Event offering a downloaded HTML file: `Offer`.
pub const DOWNLOAD_OFFER: &str = "download-offer";
/// Event offering a copied HTML page: `Offer` without a path.
pub const CLIPBOARD_OFFER: &str = "clipboard-offer";

/// Largest file or clipboard text saved.
const MAX_BYTES: u64 = 20 * 1024 * 1024;
/// Largest HTML body fetched from a remote URL (5 MiB).
const MAX_URL_BYTES: u64 = 5 * 1024 * 1024;
const URL_TIMEOUT: Duration = Duration::from_secs(20);
const MAX_URL_REDIRECTS: usize = 5;
const POLL: Duration = Duration::from_secs(3);

/// Which watchers run; flipped from settings without restarting threads.
#[derive(Default)]
pub struct Watchers {
    pub downloads: AtomicBool,
    pub clipboard: AtomicBool,
    /// The page the clipboard watcher last offered: saving the offer saves
    /// this, even if something else was copied since.
    pub offered: std::sync::Mutex<Option<String>>,
    /// Guards the watcher threads' park state; see [`Watchers::wake`].
    park: std::sync::Mutex<()>,
    wake: std::sync::Condvar,
}

impl Watchers {
    /// Wake the watcher threads so they re-check their flags. The settings
    /// command calls this after it flips a watcher on; threads park on `wake`
    /// while their flag is off instead of waking every [`POLL`].
    pub fn wake(&self) {
        let _guard = self.park.lock().unwrap_or_else(|e| e.into_inner());
        self.wake.notify_all();
    }
}

/// Park the current thread until `flag` is set, then return whether it had to
/// wait (i.e. the watcher was disabled and just turned on).
fn park_until(watchers: &Watchers, flag: &AtomicBool) -> bool {
    let guard = watchers.park.lock().unwrap_or_else(|e| e.into_inner());
    if flag.load(Ordering::Relaxed) {
        return false;
    }
    drop(
        watchers
            .wake
            .wait_while(guard, |_| !flag.load(Ordering::Relaxed))
            .unwrap_or_else(|e| e.into_inner()),
    );
    true
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Offer {
    pub title: String,
    pub bytes: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// The clipboard text as a page: a whole document as is, an HTML fragment
/// wrapped in one; plain text is not a page.
pub fn page_from_text(text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty()
        || text.len() as u64 > MAX_BYTES
        || !text.contains('<')
        || !looks_like_html(text)
    {
        return None;
    }
    let lower: String = text
        .chars()
        .take(256)
        .collect::<String>()
        .to_ascii_lowercase();
    if lower.starts_with("<!doctype html") || lower.contains("<html") {
        return Some(text.to_string());
    }
    Some(format!(
        "<!doctype html>\n<html><head><meta charset=\"utf-8\"><title>Clipping</title></head><body>\n{text}\n</body></html>"
    ))
}

/// A whole HTML page (not a fragment): what the clipboard watcher offers.
fn is_whole_page(text: &str) -> bool {
    let lower: String = text
        .trim_start()
        .chars()
        .take(256)
        .collect::<String>()
        .to_ascii_lowercase();
    (lower.starts_with("<!doctype html") || lower.starts_with("<html")) && looks_like_html(text)
}

/// Save `html` into the Inbox and tell the UI. Returns the new page's title.
fn save_page<R: Runtime>(
    app: &AppHandle<R>,
    html: &str,
    title: Option<&str>,
) -> Result<String, String> {
    let state = app.state::<AppState>();
    let meta = {
        let host = state.host.lock().map_err(|e| e.to_string())?;
        let mut args = json!({ "html": html, "folder": INBOX, "allowCdn": false });
        if let Some(t) = title.filter(|t| !t.trim().is_empty()) {
            args["title"] = json!(t);
        }
        host.call(Caller::Ui, "pages.create", args)?
    };
    let _ = app.emit(VAULT_CHANGED, ());
    Ok(meta["title"].as_str().unwrap_or_default().to_string())
}

fn notify<R: Runtime>(app: &AppHandle<R>, title: &str, body: &str) {
    let _ = app.notification().builder().title(title).body(body).show();
}

/// Save the clipboard's HTML (shortcut, tray, or the UI's "Save" on an offer).
pub fn save_clipboard<R: Runtime>(app: &AppHandle<R>) -> Result<String, String> {
    let text = app
        .clipboard()
        .read_text()
        .map_err(|_| "the clipboard holds no text".to_string())?;
    let html = page_from_text(&text).ok_or("the clipboard holds no HTML")?;
    save_page(app, &html, None)
}

/// Save the page the clipboard watcher offered (the UI's "Save" on that
/// offer), or the clipboard as it is now when there is no offer.
pub fn save_offered_clipboard<R: Runtime>(
    app: &AppHandle<R>,
    watchers: &Watchers,
) -> Result<String, String> {
    let offered = watchers
        .offered
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take();
    match offered.as_deref().and_then(page_from_text) {
        Some(html) => save_page(app, &html, None),
        None => save_clipboard(app),
    }
}

/// The shortcut and tray action: save, then say what happened.
pub fn capture_clipboard<R: Runtime>(app: &AppHandle<R>) {
    match save_clipboard(app) {
        Ok(title) => notify(
            app,
            "Saved to Herbarium",
            &format!("“{title}” is in your Inbox."),
        ),
        Err(e) => notify(
            app,
            "Nothing saved",
            &format!("Herbarium could not save the clipboard: {e}."),
        ),
    }
}

/// The Downloads folder, if this system has one.
pub fn downloads_dir() -> Option<PathBuf> {
    dirs::download_dir()
}

fn is_html_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("html") || e.eq_ignore_ascii_case("htm"))
}

/// HTML files in `dir` modified after `since` and not in `seen` (which is
/// updated), with what an offer needs.
pub fn new_html_files(dir: &Path, since: SystemTime, seen: &mut HashSet<PathBuf>) -> Vec<Offer> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !is_html_file(&path) || seen.contains(&path) {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_file() || meta.len() > MAX_BYTES || meta.modified().is_ok_and(|m| m <= since) {
            continue;
        }
        seen.insert(path.clone());
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        if !looks_like_html(&text) {
            continue;
        }
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let title = Some(extract_title(&text))
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| name.clone());
        out.push(Offer {
            title,
            bytes: text.len(),
            path: Some(path.to_string_lossy().into_owned()),
            name: Some(name),
        });
    }
    out
}

/// Save a downloaded file the UI offered; only HTML files in Downloads.
pub fn save_download<R: Runtime>(app: &AppHandle<R>, path: &str) -> Result<String, String> {
    let dir = downloads_dir().ok_or("no Downloads folder")?;
    let path = PathBuf::from(path);
    let canonical = path.canonicalize().map_err(|e| e.to_string())?;
    let dir = dir.canonicalize().map_err(|e| e.to_string())?;
    if !canonical.starts_with(&dir) || !is_html_file(&canonical) {
        return Err("only HTML files in the Downloads folder can be saved this way".into());
    }
    if std::fs::metadata(&canonical)
        .map_err(|e| e.to_string())?
        .len()
        > MAX_BYTES
    {
        return Err("the file is larger than 20 MiB".into());
    }
    let html = std::fs::read_to_string(&canonical).map_err(|e| e.to_string())?;
    save_page(app, &html, None)
}

fn window_visible<R: Runtime>(app: &AppHandle<R>) -> bool {
    app.get_webview_window("main")
        .and_then(|w| w.is_visible().ok())
        .unwrap_or(false)
}

/// Start the watcher threads; they idle while their setting is off.
pub fn start_watchers<R: Runtime>(app: &AppHandle<R>, watchers: Arc<Watchers>) {
    let handle = app.clone();
    let flags = watchers.clone();
    std::thread::spawn(move || {
        let since = SystemTime::now();
        let mut seen = HashSet::new();
        loop {
            let _ = park_until(&flags, &flags.downloads);
            if let Some(dir) = downloads_dir() {
                for offer in new_html_files(&dir, since, &mut seen) {
                    if !window_visible(&handle) {
                        notify(
                            &handle,
                            "HTML page downloaded",
                            &format!("Open Herbarium to save “{}”.", offer.title),
                        );
                    }
                    let _ = handle.emit(DOWNLOAD_OFFER, offer);
                }
            }
            std::thread::sleep(POLL);
        }
    });

    let handle = app.clone();
    std::thread::spawn(move || {
        let mut last = String::new();
        let mut primed = false;
        loop {
            if park_until(&watchers, &watchers.clipboard) {
                // Watching just (re)started: what's on the clipboard now is
                // not "new".
                primed = false;
            }
            let text = handle.clipboard().read_text().unwrap_or_default();
            if !primed {
                last = text;
                primed = true;
            } else if text != last && text.len() as u64 <= MAX_BYTES && is_whole_page(&text) {
                last = text.clone();
                let title = Some(extract_title(&text))
                    .filter(|t| !t.is_empty())
                    .unwrap_or_else(|| "HTML page".into());
                if !window_visible(&handle) {
                    notify(
                        &handle,
                        "HTML page copied",
                        &format!("Press the capture shortcut to save “{title}”."),
                    );
                }
                *watchers.offered.lock().unwrap_or_else(|e| e.into_inner()) = Some(text.clone());
                let _ = handle.emit(
                    CLIPBOARD_OFFER,
                    Offer {
                        title,
                        bytes: text.len(),
                        path: None,
                        name: None,
                    },
                );
            }
            std::thread::sleep(POLL);
        }
    });
}

/// Register (or clear, with None) the global capture shortcut.
pub fn set_shortcut<R: Runtime>(app: &AppHandle<R>, shortcut: Option<&str>) -> Result<(), String> {
    use tauri_plugin_global_shortcut::GlobalShortcutExt;
    let gs = app.global_shortcut();
    gs.unregister_all().map_err(|e| e.to_string())?;
    if let Some(s) = shortcut.map(str::trim).filter(|s| !s.is_empty()) {
        gs.register(s)
            .map_err(|e| format!("cannot use “{s}” as a shortcut: {e}"))?;
    }
    Ok(())
}

/// Result of importing a remote web page into the vault.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportUrlResult {
    pub page: serde_json::Value,
    pub replaced: bool,
    pub url: String,
}

/// True for loopback, private, link-local, unspecified, broadcast, multicast,
/// and carrier-grade NAT addresses that must never be fetched via URL import.
fn is_blocked_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            let is_cgnat = o[0] == 100 && (o[1] & 0b1100_0000) == 64;
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_multicast()
                || is_cgnat
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_blocked_ip(IpAddr::V4(v4));
            }
            let seg0 = v6.segments()[0];
            let is_unique_local = (seg0 & 0xfe00) == 0xfc00;
            let is_link_local = (seg0 & 0xffc0) == 0xfe80;
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || is_unique_local
                || is_link_local
        }
    }
}

/// Enforce http(s) scheme and ensure the host resolves only to public IPs.
fn validate_public_url(url: &reqwest::Url) -> Result<(), String> {
    if !matches!(url.scheme(), "http" | "https") {
        return Err("only http:// and https:// URLs can be imported".into());
    }
    let host = url.host_str().ok_or("the URL has no host")?;
    let lower = host.to_ascii_lowercase();
    if lower == "localhost" || lower.ends_with(".localhost") {
        return Err("refused to fetch a local or private network address".into());
    }
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    if let Ok(ip) = bare.parse::<IpAddr>() {
        if is_blocked_ip(ip) {
            return Err("refused to fetch a local or private network address".into());
        }
        return Ok(());
    }
    let port = url.port_or_known_default().unwrap_or(80);
    let addrs = (bare, port)
        .to_socket_addrs()
        .map_err(|e| format!("could not resolve {bare}: {e}"))?;
    let mut any = false;
    for addr in addrs {
        any = true;
        if is_blocked_ip(addr.ip()) {
            return Err("refused to fetch a local or private network address".into());
        }
    }
    if !any {
        return Err(format!("could not resolve {bare}"));
    }
    Ok(())
}

fn escape_attr(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Insert `<base href="...">` inside `<head>` if the document does not already
/// define one, so relative references resolve against the fetched URL.
fn inject_base_href(html: &str, base_url: &str) -> String {
    let lower = html.to_ascii_lowercase();
    if lower.contains("<base ") || lower.contains("<base\t") || lower.contains("<base\n") {
        return html.to_string();
    }
    let tag = format!("<base href=\"{}\">", escape_attr(base_url));
    if let Some(head_start) = lower.find("<head")
        && let Some(rel_end) = html[head_start..].find('>')
    {
        let insert_at = head_start + rel_end + 1;
        let mut out = String::with_capacity(html.len() + tag.len() + 1);
        out.push_str(&html[..insert_at]);
        out.push('\n');
        out.push_str(&tag);
        out.push_str(&html[insert_at..]);
        return out;
    }
    html.to_string()
}

/// Fetch a public web page (with SSRF, redirect, content-type, and 5 MiB caps),
/// optionally extract clean article HTML, and save or update it in the vault.
pub fn import_url(
    app: &tauri::AppHandle,
    url: &str,
    folder: Option<&str>,
    clean: bool,
    allow_cdn: bool,
    replace_id: Option<&str>,
) -> Result<ImportUrlResult, String> {
    let parsed = reqwest::Url::parse(url.trim())
        .map_err(|_| format!("“{}” is not a valid URL", url.trim()))?;
    validate_public_url(&parsed)?;

    let _ = rustls::crypto::ring::default_provider().install_default();
    let client = reqwest::blocking::Client::builder()
        .timeout(URL_TIMEOUT)
        .connect_timeout(Duration::from_secs(10))
        .user_agent(concat!("Herbarium/", env!("CARGO_PKG_VERSION")))
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() >= MAX_URL_REDIRECTS {
                attempt.error("too many redirects")
            } else if let Err(msg) = validate_public_url(attempt.url()) {
                attempt.error(msg)
            } else {
                attempt.follow()
            }
        }))
        .build()
        .map_err(|e| format!("could not create HTTP client: {e}"))?;

    let resp = client
        .get(parsed)
        .header(
            reqwest::header::ACCEPT,
            "text/html,application/xhtml+xml;q=0.9,*/*;q=0.1",
        )
        .send()
        .map_err(|e| format!("could not fetch URL: {e}"))?;

    let status = resp.status();
    if !status.is_success() {
        return Err(format!("the server answered HTTP {status}"));
    }

    if let Some(ct) = resp.headers().get(reqwest::header::CONTENT_TYPE) {
        let ct_str = ct.to_str().unwrap_or_default();
        let mime = ct_str
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        if !mime.is_empty() && mime != "text/html" && mime != "application/xhtml+xml" {
            return Err(format!("expected an HTML page, got {mime}"));
        }
    }

    let final_url = resp.url().to_string();
    let mut buf = Vec::new();
    resp.take(MAX_URL_BYTES + 1)
        .read_to_end(&mut buf)
        .map_err(|e| format!("could not read page body: {e}"))?;
    if buf.len() as u64 > MAX_URL_BYTES {
        return Err("the page is larger than 5 MiB".into());
    }
    let body = String::from_utf8_lossy(&buf).into_owned();
    if !looks_like_html(&body) {
        return Err("the response did not contain HTML".into());
    }

    let (html, title, canonical_or_final) = if clean {
        let article = herbarium_core::readability::extract_article(&body, &final_url);
        let cleaned_html = if looks_like_html(&article.html) {
            article.html
        } else {
            inject_base_href(&body, &final_url)
        };
        let title = (!article.title.trim().is_empty()).then_some(article.title);
        let source_url = article
            .canonical_url
            .map(|u| u.trim().to_string())
            .filter(|u| {
                let l = u.to_ascii_lowercase();
                l.starts_with("http://") || l.starts_with("https://")
            })
            .unwrap_or_else(|| final_url.clone());
        (cleaned_html, title, source_url)
    } else {
        let raw_html = inject_base_href(&body, &final_url);
        let extracted = extract_title(&body);
        let title = (!extracted.trim().is_empty()).then_some(extracted);
        (raw_html, title, final_url.clone())
    };

    if let Some(id) = replace_id.map(str::trim).filter(|s| !s.is_empty()) {
        let page = {
            let state = app.state::<AppState>();
            let host = state.host.lock().map_err(|e| e.to_string())?;
            host.call(
                Caller::Ui,
                "pages.set_html",
                json!({ "id": id, "html": html }),
            )?
        };
        let _ = app.emit(VAULT_CHANGED, ());
        return Ok(ImportUrlResult {
            page,
            replaced: true,
            url: final_url,
        });
    }

    let mut args = json!({
        "html": html,
        "allowCdn": allow_cdn,
        "source": {
            "url": canonical_or_final,
            "tool": "Web Clipper",
        }
    });
    if let Some(f) = folder.map(str::trim).filter(|f| !f.is_empty()) {
        args["folder"] = json!(f);
    }
    if let Some(t) = title.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
        args["title"] = json!(t);
    }
    let page = {
        let state = app.state::<AppState>();
        let host = state.host.lock().map_err(|e| e.to_string())?;
        host.call(Caller::Ui, "pages.create", args)?
    };
    let _ = app.emit(VAULT_CHANGED, ());
    Ok(ImportUrlResult {
        page,
        replaced: false,
        url: final_url,
    })
}

/// Find existing vault pages that appear to duplicate `url` or `title`.
pub fn check_url_duplicates(
    app: &tauri::AppHandle,
    url: Option<&str>,
    title: Option<&str>,
) -> Result<Vec<herbarium_core::readability::DuplicateCandidate>, String> {
    let raw = {
        let state = app.state::<AppState>();
        let host = state.host.lock().map_err(|e| e.to_string())?;
        host.call(Caller::Ui, "pages.list", json!({}))?
    };
    let pages: Vec<herbarium_core::models::PageMeta> =
        serde_json::from_value(raw).map_err(|e| format!("could not read page list: {e}"))?;
    Ok(herbarium_core::readability::find_duplicate_candidates(
        &pages, url, title,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clipboard_text_becomes_a_page_only_when_it_is_html() {
        assert!(page_from_text("just words").is_none());
        assert!(page_from_text("2 < 3 and 4 > 1").is_none());
        let doc = "<!DOCTYPE html><html><head><title>T</title></head><body><p>x</p></body></html>";
        assert_eq!(page_from_text(doc).as_deref(), Some(doc));
        let wrapped = page_from_text("<h2>Note</h2><p>fragment</p>").unwrap();
        assert!(wrapped.starts_with("<!doctype html>") && wrapped.contains("<p>fragment</p>"));
        assert!(is_whole_page(doc));
        assert!(!is_whole_page("<p>fragment</p>"));
    }

    #[test]
    fn downloads_offer_new_html_files_once() {
        let dir = std::env::temp_dir().join(format!("herbarium-downloads-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("old.html"), "<title>Old</title><p>o</p>").unwrap();
        let since = SystemTime::now();
        std::thread::sleep(Duration::from_millis(20));
        std::fs::write(
            dir.join("artifact.html"),
            "<!doctype html><title>Solar</title><p>s</p>",
        )
        .unwrap();
        std::fs::write(dir.join("notes.txt"), "<p>not html file</p>").unwrap();
        std::fs::write(dir.join("fake.html"), "plain text").unwrap();

        let mut seen = HashSet::new();
        let offers = new_html_files(&dir, since, &mut seen);
        assert_eq!(offers.len(), 1, "{offers:?}");
        assert_eq!(offers[0].title, "Solar");
        assert_eq!(offers[0].name.as_deref(), Some("artifact.html"));
        assert!(
            new_html_files(&dir, since, &mut seen).is_empty(),
            "offered once"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ssrf_guard_blocks_private_and_local_addresses() {
        for bad in [
            "127.0.0.1",
            "10.0.0.1",
            "172.16.5.1",
            "192.168.1.10",
            "169.254.169.254",
            "0.0.0.0",
            "100.64.0.1",
            "::1",
            "::",
            "fc00::1",
            "fd12::1",
            "fe80::1",
            "::ffff:127.0.0.1",
        ] {
            let ip: IpAddr = bad.parse().unwrap();
            assert!(is_blocked_ip(ip), "{bad} should be blocked");
        }
        for ok in ["1.1.1.1", "8.8.8.8", "93.184.216.34", "2606:2800:220:1::1"] {
            let ip: IpAddr = ok.parse().unwrap();
            assert!(!is_blocked_ip(ip), "{ok} should be allowed");
        }
        assert!(validate_public_url(&reqwest::Url::parse("file:///etc/passwd").unwrap()).is_err());
        assert!(
            validate_public_url(&reqwest::Url::parse("http://localhost:8080/").unwrap()).is_err()
        );
        assert!(validate_public_url(&reqwest::Url::parse("http://127.0.0.1/").unwrap()).is_err());
        assert!(validate_public_url(&reqwest::Url::parse("http://[::1]/").unwrap()).is_err());
        assert!(
            validate_public_url(&reqwest::Url::parse("https://93.184.216.34/a").unwrap()).is_ok()
        );
    }

    #[test]
    fn base_href_is_injected_once() {
        let raw = "<!doctype html><html><head><title>T</title></head><body><img src=\"a.png\"></body></html>";
        let out = inject_base_href(raw, "https://example.com/posts/1");
        assert!(out.contains(r#"<base href="https://example.com/posts/1">"#));
        let again = inject_base_href(&out, "https://other.example/");
        assert_eq!(again, out);
    }
}
