// Readability article extraction and vault duplicate detection.
// Parses arbitrary web HTML with `scraper`, selects and sanitizes the primary
// editorial content, wraps it in a clean offline HTML document matching
// Herbarium's light/dark palette, and detects duplicate pages by normalized
// URL or title similarity.

use std::collections::HashSet;

use scraper::{ElementRef, Html, Node, Selector};
use serde::{Deserialize, Serialize};

use crate::markdown::escape_html;
use crate::models::PageMeta;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtractedArticle {
    pub title: String,
    pub byline: Option<String>,
    pub canonical_url: Option<String>,
    pub html: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DuplicateCandidate {
    pub id: String,
    pub title: String,
    pub folder: Option<String>,
    pub updated_at: i64,
    pub match_kind: String,
    pub score: f32,
}

/// Extract the main readable article from `raw_html`, sanitize it, resolve
/// relative links/images against `source_url`, and wrap it in a clean
/// self-contained offline HTML document.
pub fn extract_article(raw_html: &str, source_url: &str) -> ExtractedArticle {
    let doc = Html::parse_document(raw_html);
    let source_url = source_url.trim();

    let canonical_url = extract_canonical_url(&doc, source_url);
    let base_url = if source_url.is_empty() {
        canonical_url.as_deref().unwrap_or("")
    } else {
        source_url
    };
    let title = extract_title(&doc, base_url);
    let byline = extract_byline(&doc);

    let body_html = match pick_main_container(&doc) {
        Some(el) => sanitize_children(el, base_url),
        None => String::new(),
    };

    let display_url = canonical_url
        .as_deref()
        .or_else(|| (!source_url.is_empty()).then_some(source_url));
    let html = render_editorial_html(&title, byline.as_deref(), display_url, &body_html);

    ExtractedArticle {
        title,
        byline,
        canonical_url,
        html,
    }
}

/// Normalize a URL for duplicate detection: trim, lowercase scheme and host,
/// strip `#fragment`, strip tracking query parameters (`utm_*`, `fbclid`,
/// `gclid`, `ref`), and strip any trailing slash on the path.
pub fn normalize_url(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let without_frag = trimmed.split('#').next().unwrap_or(trimmed);
    let (before_query, query_opt) = match without_frag.split_once('?') {
        Some((b, q)) => (b, Some(q)),
        None => (without_frag, None),
    };

    let base = match before_query.find("://") {
        Some(i) => {
            let after = &before_query[i + 3..];
            let end = after.find('/').map_or(before_query.len(), |j| i + 3 + j);
            let scheme_host = before_query[..end].to_ascii_lowercase();
            let path = before_query[end..].trim_end_matches('/');
            format!("{scheme_host}{path}")
        }
        None => before_query.trim_end_matches('/').to_string(),
    };

    let Some(query) = query_opt else {
        return base;
    };

    let kept: Vec<&str> = query
        .split('&')
        .filter(|pair| {
            if pair.is_empty() {
                return false;
            }
            let key = pair.split('=').next().unwrap_or("").to_ascii_lowercase();
            !is_tracking_param(&key)
        })
        .collect();

    if kept.is_empty() {
        base
    } else {
        format!("{base}?{}", kept.join("&"))
    }
}

/// Find likely duplicate pages in the vault by normalized source URL or title
/// similarity. Sorted by descending score and capped at 5 results.
pub fn find_duplicate_candidates(
    pages: &[PageMeta],
    url: Option<&str>,
    title: Option<&str>,
) -> Vec<DuplicateCandidate> {
    let norm_url = url.map(normalize_url).filter(|u| !u.is_empty());
    let query_tokens = title.map(title_tokens).filter(|tokens| !tokens.is_empty());

    let mut candidates = Vec::new();

    for page in pages {
        if let Some(target_url) = &norm_url
            && let Some(page_url) = page_source_url(page)
            && normalize_url(page_url) == *target_url
        {
            candidates.push(DuplicateCandidate {
                id: page.id.clone(),
                title: page.title.clone(),
                folder: page.folder.clone(),
                updated_at: page.updated_at,
                match_kind: "url".into(),
                score: 1.0,
            });
            continue;
        }

        if let Some(q_tokens) = &query_tokens {
            let p_tokens = title_tokens(&page.title);
            let score = dice_similarity(q_tokens, &p_tokens);
            if score >= 0.78 {
                candidates.push(DuplicateCandidate {
                    id: page.id.clone(),
                    title: page.title.clone(),
                    folder: page.folder.clone(),
                    updated_at: page.updated_at,
                    match_kind: "title".into(),
                    score,
                });
            }
        }
    }

    candidates.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| (b.match_kind == "url").cmp(&(a.match_kind == "url")))
            .then_with(|| b.updated_at.cmp(&a.updated_at))
            .then_with(|| a.id.cmp(&b.id))
    });
    candidates.truncate(5);
    candidates
}

/* ----------------------------------------------------- Metadata Extraction */

fn clean_text(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn meta_attr(doc: &Html, selector: &str, attr: &str) -> Option<String> {
    let sel = Selector::parse(selector).ok()?;
    for el in doc.select(&sel) {
        if let Some(val) = el.value().attr(attr) {
            let cleaned = clean_text(val);
            if !cleaned.is_empty() {
                return Some(cleaned);
            }
        }
    }
    None
}

fn first_text(doc: &Html, selector: &str) -> Option<String> {
    let sel = Selector::parse(selector).ok()?;
    for el in doc.select(&sel) {
        let text = clean_text(&el.text().collect::<String>());
        if !text.is_empty() {
            return Some(text);
        }
    }
    None
}

fn extract_title(doc: &Html, fallback_url: &str) -> String {
    if let Some(t) = meta_attr(doc, r#"meta[property="og:title"]"#, "content") {
        return t;
    }
    if let Some(t) = meta_attr(doc, r#"meta[name="twitter:title"]"#, "content") {
        return t;
    }
    if let Some(t) = first_text(doc, "title") {
        return t;
    }
    if let Some(t) = first_text(doc, "h1") {
        return t;
    }
    if let Some(host) = display_host(fallback_url) {
        return host.to_string();
    }
    "Untitled".to_string()
}

fn extract_byline(doc: &Html) -> Option<String> {
    const MAX_BYLINE: usize = 160;
    let candidate = meta_attr(doc, r#"meta[name="author"]"#, "content")
        .or_else(|| meta_attr(doc, r#"meta[property="article:author"]"#, "content"))
        .or_else(|| first_text(doc, r#"[rel="author"]"#))
        .or_else(|| first_text(doc, r#"[itemprop="author"]"#))
        .or_else(|| first_text(doc, ".byline, .author"));

    candidate.filter(|b| {
        let lower = b.to_ascii_lowercase();
        !lower.starts_with("http://")
            && !lower.starts_with("https://")
            && b.chars().count() <= MAX_BYLINE
    })
}

fn extract_canonical_url(doc: &Html, source_url: &str) -> Option<String> {
    let raw = meta_attr(doc, r#"link[rel="canonical"]"#, "href")
        .or_else(|| meta_attr(doc, r#"meta[property="og:url"]"#, "content"))?;
    let resolved = sanitize_and_resolve_url(source_url, &raw, false)?;
    let lower = resolved.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        Some(resolved)
    } else {
        None
    }
}

/* ------------------------------------------------ Container Content Scoring */

fn is_rejected_container(name: &str) -> bool {
    matches!(
        name,
        "nav" | "footer" | "aside" | "header" | "form" | "script" | "style" | "noscript"
    )
}

fn has_rejected_ancestor(el: ElementRef<'_>) -> bool {
    el.ancestors()
        .any(|node| matches!(node.value(), Node::Element(e) if is_rejected_container(e.name())))
}

struct ContainerStats {
    p_text_len: usize,
    prose_text_len: usize,
    total_text_len: usize,
    link_text_len: usize,
    p_count: usize,
}

fn collapsed_len(s: &str) -> usize {
    let mut len = 0usize;
    let mut prev_ws = true;
    for ch in s.chars() {
        if ch.is_whitespace() {
            if !prev_ws {
                len += 1;
                prev_ws = true;
            }
        } else {
            len += 1;
            prev_ws = false;
        }
    }
    len
}

fn collect_stats(
    el: ElementRef<'_>,
    in_p: bool,
    in_prose: bool,
    in_link: bool,
    stats: &mut ContainerStats,
) -> usize {
    let mut local_text = 0usize;
    for child in el.children() {
        match child.value() {
            Node::Text(text) => {
                let len = collapsed_len(text);
                local_text += len;
                stats.total_text_len += len;
                if in_p {
                    stats.p_text_len += len;
                }
                if in_prose {
                    stats.prose_text_len += len;
                }
                if in_link {
                    stats.link_text_len += len;
                }
            }
            Node::Element(elem) => {
                let name = elem.name();
                if is_rejected_container(name) {
                    continue;
                }
                if let Some(child_el) = ElementRef::wrap(child) {
                    let is_p = name == "p";
                    let next_p = in_p || is_p;
                    let next_prose = in_prose
                        || matches!(
                            name,
                            "blockquote" | "li" | "pre" | "h2" | "h3" | "h4" | "td"
                        );
                    let next_link = in_link || name == "a";
                    let sub_len = collect_stats(child_el, next_p, next_prose, next_link, stats);
                    local_text += sub_len;
                    if is_p && sub_len >= 25 {
                        stats.p_count += 1;
                    }
                }
            }
            _ => {}
        }
    }
    local_text
}

fn score_element(el: ElementRef<'_>) -> f64 {
    let name = el.value().name();
    if is_rejected_container(name) || has_rejected_ancestor(el) {
        return 0.0;
    }

    let mut stats = ContainerStats {
        p_text_len: 0,
        prose_text_len: 0,
        total_text_len: 0,
        link_text_len: 0,
        p_count: 0,
    };
    collect_stats(el, false, false, false, &mut stats);

    if stats.total_text_len == 0 {
        return 0.0;
    }

    let link_density = (stats.link_text_len as f64) / (stats.total_text_len as f64);
    if link_density > 0.85 && stats.p_text_len < 120 {
        return 0.0;
    }

    let content_signal = (stats.p_text_len as f64)
        + (stats.prose_text_len as f64) * 0.45
        + (stats.total_text_len as f64) * 0.2
        + (stats.p_count as f64) * 45.0;

    let mut score = content_signal * (1.0 - link_density.min(0.95));

    // Semantic tag bonus
    if name == "article" {
        score *= 1.35;
    } else if name == "main" || el.value().attr("role") == Some("main") {
        score *= 1.25;
    }

    // Class / id hint adjustments
    let mut hint = String::new();
    if let Some(id) = el.value().id() {
        hint.push_str(&id.to_ascii_lowercase());
        hint.push(' ');
    }
    if let Some(cls) = el.value().attr("class") {
        hint.push_str(&cls.to_ascii_lowercase());
    }
    if !hint.is_empty() {
        const POSITIVE: &[&str] = &[
            "article", "content", "entry", "post", "story", "prose", "markdown", "main",
        ];
        const NEGATIVE: &[&str] = &[
            "nav", "sidebar", "footer", "header", "menu", "comment", "related", "share", "social",
            "cookie", "banner", "promo", "advert", "widget", "popup", "modal",
        ];
        if POSITIVE.iter().any(|k| hint.contains(k)) {
            score *= 1.15;
        }
        if name != "article" && name != "main" && NEGATIVE.iter().any(|k| hint.contains(k)) {
            score *= 0.35;
        }
    }

    // Mild specificity tie-breaker so a tight <article> beats a full-page wrapper <div>.
    let depth = el.ancestors().count().min(12) as f64;
    score + depth * 1.5
}

fn pick_main_container(doc: &Html) -> Option<ElementRef<'_>> {
    let sel =
        Selector::parse(r#"article, main, [role="main"], section, div"#).expect("static selector");

    let mut best: Option<(f64, ElementRef<'_>)> = None;
    for el in doc.select(&sel) {
        let score = score_element(el);
        if score <= 0.0 {
            continue;
        }
        match best {
            Some((best_score, _)) if score <= best_score => {}
            _ => best = Some((score, el)),
        }
    }

    if let Some((_, el)) = best {
        return Some(el);
    }

    let body_sel = Selector::parse("body").expect("static selector");
    doc.select(&body_sel)
        .next()
        .or_else(|| Some(doc.root_element()))
}

/* ---------------------------------------- HTML Sanitization & URL Resolving */

fn is_stripped_tag(tag: &str) -> bool {
    matches!(
        tag,
        "script"
            | "style"
            | "noscript"
            | "iframe"
            | "object"
            | "embed"
            | "form"
            | "nav"
            | "footer"
            | "aside"
            | "template"
    )
}

fn is_void_element(tag: &str) -> bool {
    matches!(
        tag,
        "area"
            | "base"
            | "br"
            | "col"
            | "embed"
            | "hr"
            | "img"
            | "input"
            | "link"
            | "meta"
            | "param"
            | "source"
            | "track"
            | "wbr"
    )
}

fn sanitize_children(el: ElementRef<'_>, base_url: &str) -> String {
    let mut out = String::new();
    serialize_children(el, base_url, &mut out);
    out
}

fn serialize_children(el: ElementRef<'_>, base_url: &str, out: &mut String) {
    for child in el.children() {
        match child.value() {
            Node::Text(text) => {
                out.push_str(&escape_html(text));
            }
            Node::Element(_) => {
                if let Some(child_el) = ElementRef::wrap(child) {
                    serialize_element(child_el, base_url, out);
                }
            }
            _ => {}
        }
    }
}

fn serialize_element(el: ElementRef<'_>, base_url: &str, out: &mut String) {
    let tag = el.value().name();
    if is_stripped_tag(tag) {
        return;
    }
    out.push('<');
    out.push_str(tag);

    for (attr_name, attr_val) in el.value().attrs() {
        let lower = attr_name.to_ascii_lowercase();
        if lower.starts_with("on")
            || matches!(lower.as_str(), "srcdoc" | "formaction" | "style" | "srcset")
        {
            continue;
        }
        if matches!(
            lower.as_str(),
            "href" | "src" | "poster" | "cite" | "xlink:href"
        ) {
            let allow_data_img = lower == "src";
            if let Some(resolved) = sanitize_and_resolve_url(base_url, attr_val, allow_data_img) {
                out.push(' ');
                out.push_str(&lower);
                out.push_str("=\"");
                out.push_str(&escape_html(&resolved));
                out.push('"');
            }
            continue;
        }
        out.push(' ');
        out.push_str(&lower);
        out.push_str("=\"");
        out.push_str(&escape_html(attr_val));
        out.push('"');
    }

    out.push('>');
    if !is_void_element(tag) {
        serialize_children(el, base_url, out);
        out.push_str("</");
        out.push_str(tag);
        out.push('>');
    }
}

fn sanitize_and_resolve_url(base_url: &str, raw: &str, allow_data_image: bool) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with('#') {
        return Some(trimmed.to_string());
    }

    let scheme_check: String = trimmed
        .chars()
        .filter(|c| !c.is_ascii_control() && !c.is_ascii_whitespace())
        .take(24)
        .collect::<String>()
        .to_ascii_lowercase();

    if scheme_check.starts_with("javascript:") || scheme_check.starts_with("vbscript:") {
        return None;
    }
    if scheme_check.starts_with("data:") {
        if allow_data_image && scheme_check.starts_with("data:image/") {
            return Some(trimmed.to_string());
        }
        return None;
    }
    if scheme_check.starts_with("http://")
        || scheme_check.starts_with("https://")
        || scheme_check.starts_with("mailto:")
    {
        return Some(trimmed.to_string());
    }

    Some(resolve_relative_url(base_url, trimmed))
}

fn resolve_relative_url(base: &str, rel: &str) -> String {
    let base = base.trim();
    let Some(scheme_idx) = base.find("://") else {
        return rel.to_string();
    };
    let scheme = base[..scheme_idx].to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return rel.to_string();
    }

    if rel.starts_with("//") {
        return format!("{scheme}:{rel}");
    }

    let after_scheme = &base[scheme_idx + 3..];
    let (authority, base_rest) = match after_scheme.find(['/', '?', '#']) {
        Some(idx) => (&after_scheme[..idx], &after_scheme[idx..]),
        None => (after_scheme, ""),
    };
    let base_path = base_rest.split(['?', '#']).next().unwrap_or("");

    if rel.starts_with('/') {
        return format!("{scheme}://{authority}{rel}");
    }
    if rel.starts_with('?') {
        let path_part = if base_path.is_empty() { "/" } else { base_path };
        return format!("{scheme}://{authority}{path_part}{rel}");
    }

    // Split `rel` into path and suffix (`?query#frag`)
    let (rel_path, rel_suffix) = match rel.find(['?', '#']) {
        Some(idx) => (&rel[..idx], &rel[idx..]),
        None => (rel, ""),
    };

    let base_dir = match base_path.rfind('/') {
        Some(idx) => &base_path[..=idx],
        None => "/",
    };

    let combined = format!("{base_dir}{rel_path}");
    let normalized = normalize_path_segments(&combined);
    format!("{scheme}://{authority}{normalized}{rel_suffix}")
}

fn normalize_path_segments(path: &str) -> String {
    let trailing_slash = path.ends_with('/') && path.len() > 1;
    let mut stack: Vec<&str> = Vec::new();
    for seg in path.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                stack.pop();
            }
            other => stack.push(other),
        }
    }
    let mut out = String::from("/");
    out.push_str(&stack.join("/"));
    if trailing_slash && !out.ends_with('/') {
        out.push('/');
    }
    out
}

fn display_host(url: &str) -> Option<&str> {
    let trimmed = url.trim();
    let idx = trimmed.find("://")?;
    let after = &trimmed[idx + 3..];
    let host = after.split(['/', '?', '#']).next()?;
    let host = host.strip_prefix("www.").unwrap_or(host);
    (!host.is_empty()).then_some(host)
}

/* ------------------------------------------- Editorial Offline HTML Wrapper */

fn render_editorial_html(
    title: &str,
    byline: Option<&str>,
    source_url: Option<&str>,
    body_html: &str,
) -> String {
    let escaped_title = escape_html(title);
    let mut meta_parts = Vec::new();
    if let Some(author) = byline {
        meta_parts.push(format!(
            "<span class=\"reader-byline\">{}</span>",
            escape_html(author)
        ));
    }
    if let Some(url) = source_url {
        let label = display_host(url).unwrap_or(url);
        meta_parts.push(format!(
            "<a class=\"reader-source\" href=\"{}\" rel=\"noopener noreferrer\">{}</a>",
            escape_html(url),
            escape_html(label)
        ));
    }

    let meta_html = if meta_parts.is_empty() {
        String::new()
    } else {
        format!(
            "<div class=\"reader-meta\">{}</div>\n",
            meta_parts.join(" <span class=\"reader-sep\" aria-hidden=\"true\">&middot;</span> ")
        )
    };

    let mut out = String::with_capacity(body_html.len() + EDITORIAL_CSS.len() + 512);
    out.push_str("<!doctype html>\n<html>\n<head>\n");
    out.push_str("<meta charset=\"utf-8\">\n");
    out.push_str("<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n");
    out.push_str("<meta name=\"color-scheme\" content=\"light dark\">\n");
    out.push_str("<title>");
    out.push_str(&escaped_title);
    out.push_str("</title>\n");
    out.push_str("<style>\n");
    out.push_str(EDITORIAL_CSS);
    out.push_str("\n</style>\n");
    out.push_str("</head>\n<body>\n");
    out.push_str("<article class=\"reader-article\">\n");
    out.push_str("<header class=\"reader-header\">\n");
    out.push_str("<h1 class=\"reader-title\">");
    out.push_str(&escaped_title);
    out.push_str("</h1>\n");
    out.push_str(&meta_html);
    out.push_str("</header>\n");
    out.push_str("<div class=\"reader-body\">\n");
    out.push_str(body_html);
    out.push_str("\n</div>\n");
    out.push_str("</article>\n");
    out.push_str("</body>\n</html>");
    out
}

const EDITORIAL_CSS: &str = r##":root {
  --bg: #faf8f5;
  --fg: #1f2328;
  --muted: #656d76;
  --border: #d8d4cc;
  --code-bg: #f1eee8;
  --link: #0969da;
}
@media (prefers-color-scheme: dark) {
  :root {
    --bg: #141514;
    --fg: #e6e4de;
    --muted: #93928a;
    --border: #2e302c;
    --code-bg: #1e201d;
    --link: #58a6ff;
  }
}
html { color-scheme: light dark; }
body {
  box-sizing: border-box;
  margin: 0;
  padding: 2.5rem 1.25rem 4rem;
  background: var(--bg);
  color: var(--fg);
  font-family: Charter, Georgia, "Iowan Old Style", "Times New Roman", serif;
  font-size: 1.0625rem;
  line-height: 1.72;
  -webkit-font-smoothing: antialiased;
}
.reader-article {
  max-width: 68ch;
  margin: 0 auto;
  word-break: break-word;
}
.reader-header {
  margin-bottom: 2rem;
  padding-bottom: 1.25rem;
  border-bottom: 1px solid var(--border);
}
.reader-title {
  margin: 0 0 0.65rem;
  font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, Helvetica, Arial, sans-serif;
  font-size: 1.95rem;
  font-weight: 700;
  line-height: 1.2;
  letter-spacing: -0.02em;
}
.reader-meta {
  font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, Helvetica, Arial, sans-serif;
  font-size: 0.875rem;
  color: var(--muted);
}
.reader-sep { margin: 0 0.4em; }
h1, h2, h3, h4, h5, h6 {
  font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, Helvetica, Arial, sans-serif;
  line-height: 1.28;
  margin-top: 1.75em;
  margin-bottom: 0.55em;
  font-weight: 600;
}
p, ul, ol, dl, table, blockquote, pre, figure {
  margin-top: 0;
  margin-bottom: 1.15em;
}
a { color: var(--link); text-decoration: none; }
a:hover { text-decoration: underline; }
img, figure img {
  max-width: 100%;
  height: auto;
  border-radius: 6px;
}
figure { margin: 1.5em 0; }
figcaption {
  margin-top: 0.45em;
  font-size: 0.875rem;
  color: var(--muted);
}
blockquote {
  margin: 1.25em 0;
  padding: 0.15em 0 0.15em 1.15em;
  color: var(--muted);
  border-left: 3px solid var(--border);
}
code, pre {
  font-family: ui-monospace, SFMono-Regular, "SF Mono", Menlo, Consolas, monospace;
  font-size: 0.88em;
}
code {
  background: var(--code-bg);
  padding: 0.15em 0.35em;
  border-radius: 4px;
}
pre {
  background: var(--code-bg);
  padding: 1em;
  border-radius: 6px;
  overflow-x: auto;
  line-height: 1.5;
}
pre code { background: transparent; padding: 0; }
table {
  border-collapse: collapse;
  width: 100%;
  margin: 1.25em 0;
  display: block;
  overflow-x: auto;
}
th, td {
  border: 1px solid var(--border);
  padding: 0.45rem 0.75rem;
}
th { background: var(--code-bg); font-weight: 600; }
hr {
  height: 1px;
  border: 0;
  background: var(--border);
  margin: 2rem 0;
}"##;

/* ------------------------------------------- Duplicate Detection Helpers */

fn is_tracking_param(key: &str) -> bool {
    key.starts_with("utm_") || matches!(key, "fbclid" | "gclid" | "ref")
}

fn page_source_url(page: &PageMeta) -> Option<&str> {
    page.ext
        .get("source")
        .and_then(|s| s.get("url"))
        .and_then(serde_json::Value::as_str)
}

fn strip_site_suffix(title: &str) -> &str {
    let trimmed = title.trim();
    for sep in [" | ", " - ", " — ", " – "] {
        if let Some((head, _)) = trimmed.rsplit_once(sep) {
            let head = head.trim();
            if !head.is_empty() {
                return head;
            }
        }
    }
    trimmed
}

fn title_tokens(title: &str) -> HashSet<String> {
    strip_site_suffix(title)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|tok| !tok.is_empty())
        .map(str::to_lowercase)
        .collect()
}

fn dice_similarity(a: &HashSet<String>, b: &HashSet<String>) -> f32 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    if a.len() == 1 && b.len() == 1 {
        return if a == b { 1.0 } else { 0.0 };
    }
    if a.len() < 2 || b.len() < 2 {
        return 0.0;
    }
    let overlap = a.intersection(b).count();
    (2.0 * overlap as f32) / ((a.len() + b.len()) as f32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn extract_article_selects_main_prose_strips_chrome_and_sanitizes() {
        let raw = r#"
<!doctype html>
<html>
<head>
  <title>Site Title</title>
  <meta property="og:title" content="Deep Dive into Rust Lifetimes">
  <meta name="author" content="Ada Lovelace">
  <link rel="canonical" href="/articles/rust-lifetimes/">
</head>
<body>
  <header><nav><a href="/home">Home</a><a href="/about">About</a><a href="/pricing">Pricing</a></nav></header>
  <aside class="sidebar"><a href="/ad1">Buy now</a><a href="/ad2">Subscribe</a></aside>
  <main>
    <article class="post-content">
      <p>Rust lifetimes allow the borrow checker to guarantee memory safety without a garbage collector.</p>
      <p>By tracking how long references remain valid, the compiler prevents dangling pointers at compile time.</p>
      <p onclick="alert(1)">See <a href="../guide/borrowing.html">borrowing guide</a> or <a href="javascript:evil()">bad link</a>.</p>
      <img src="/images/lifetimes.png" onerror="steal()" alt="diagram">
      <script>window.pwned = true;</script>
      <iframe src="https://evil.example/embed"></iframe>
      <form action="/submit"><input type="text"></form>
    </article>
  </main>
  <footer>Copyright 2026</footer>
</body>
</html>
"#;

        let extracted = extract_article(raw, "https://blog.example.com/posts/2026/lifetimes");
        assert_eq!(extracted.title, "Deep Dive into Rust Lifetimes");
        assert_eq!(extracted.byline.as_deref(), Some("Ada Lovelace"));
        assert_eq!(
            extracted.canonical_url.as_deref(),
            Some("https://blog.example.com/articles/rust-lifetimes/")
        );

        assert!(extracted.html.starts_with("<!doctype html>"));
        assert!(extracted.html.contains("Deep Dive into Rust Lifetimes"));
        assert!(extracted.html.contains("Ada Lovelace"));
        assert!(extracted.html.contains("guarantee memory safety"));
        assert!(
            extracted
                .html
                .contains("https://blog.example.com/posts/guide/borrowing.html")
        );
        assert!(
            extracted
                .html
                .contains("https://blog.example.com/images/lifetimes.png")
        );

        // Sanitization checks
        assert!(!extracted.html.contains("<script"));
        assert!(!extracted.html.contains("<iframe"));
        assert!(!extracted.html.contains("<form"));
        assert!(!extracted.html.contains("onclick"));
        assert!(!extracted.html.contains("onerror"));
        assert!(!extracted.html.contains("javascript:"));
        assert!(!extracted.html.contains("Copyright 2026"));
        assert!(!extracted.html.contains("Buy now"));
    }

    #[test]
    fn normalize_url_strips_fragment_tracking_params_and_trailing_slash() {
        assert_eq!(
            normalize_url("  HTTPS://Example.COM/blog/post/?utm_source=hn&id=42&fbclid=abc#top  "),
            "https://example.com/blog/post?id=42"
        );
        assert_eq!(
            normalize_url("https://example.com/article/?utm_medium=email&ref=twitter&gclid=99"),
            "https://example.com/article"
        );
        assert_eq!(normalize_url("https://Example.com/"), "https://example.com");
        assert_eq!(normalize_url(""), "");
    }

    #[test]
    fn find_duplicate_candidates_matches_url_and_title_and_caps_at_five() {
        let make_page = |id: &str, title: &str, url: Option<&str>, updated_at: i64| {
            let mut m = PageMeta::new(id.into());
            m.title = title.into();
            m.updated_at = updated_at;
            if let Some(u) = url {
                m.ext.insert("source".into(), json!({ "url": u }));
            }
            m
        };

        let pages = vec![
            make_page(
                "p-url",
                "Completely Different Title",
                Some("https://example.com/notes/fsrs/"),
                100,
            ),
            make_page(
                "p-title-exact",
                "Spaced Repetition With FSRS - Blog",
                None,
                200,
            ),
            make_page(
                "p-title-near",
                "Spaced Repetition With FSRS Guide",
                None,
                150,
            ),
            make_page("p-single", "Rust", None, 50),
            make_page("p-unrelated", "Baking Sourdough Bread", None, 300),
            make_page("p-dup-1", "Spaced Repetition With FSRS | Docs", None, 10),
            make_page("p-dup-2", "Spaced Repetition With FSRS", None, 20),
            make_page("p-dup-3", "Spaced Repetition With FSRS | Wiki", None, 30),
        ];

        let hits = find_duplicate_candidates(
            &pages,
            Some("https://EXAMPLE.com/notes/fsrs?utm_source=rss#intro"),
            Some("Spaced Repetition With FSRS | Medium"),
        );

        assert_eq!(hits.len(), 5, "capped at 5 candidates");
        assert_eq!(hits[0].id, "p-url");
        assert_eq!(hits[0].match_kind, "url");
        assert_eq!(hits[0].score, 1.0);
        assert!(
            hits.iter()
                .all(|h| h.id != "p-unrelated" && h.id != "p-single")
        );

        // Exact single-token match works, while single-token vs multi-token does not.
        let single_hit = find_duplicate_candidates(&pages, None, Some("rust | Official"));
        assert_eq!(single_hit.len(), 1);
        assert_eq!(single_hit[0].id, "p-single");
        assert_eq!(single_hit[0].match_kind, "title");
        assert_eq!(single_hit[0].score, 1.0);
    }
}
