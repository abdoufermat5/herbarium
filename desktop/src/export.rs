// Exports that leave the app: one page as a self-contained HTML file, and a
// set of pages as a static website. Local assets (images, scripts, styles,
// media next to the page) are inlined as `data:` URIs so a file works on its
// own; links between exported pages point at each other's files.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use herbarium_core::Highlight;
use herbarium_core::assets::inline_for_export;
use herbarium_core::content::PAGE_LINK_PREFIX;
use herbarium_core::rewrite::rewrite_attrs;
use herbarium_core::vault;
use serde::Serialize;

/// One page to export, read while the vault was locked.
pub struct ExportPage {
    pub id: String,
    pub title: String,
    pub folder: Option<String>,
    pub tags: Vec<String>,
    pub html: String,
}

/// The page's HTML with its local and reserved assets inlined for export (see
/// [`herbarium_core::assets::inline_for_export`]).
pub fn standalone(vault_dir: &Path, page: &ExportPage) -> String {
    crate::render::prefetch(vault_dir, &page.html);
    inline_for_export(vault_dir, &page.id, page.folder.as_deref(), &page.html)
}

/// Point `herbarium-app://open/<id>` links at `<id>.html` for exported pages.
fn link_exported(html: &str, exported: &HashSet<String>) -> String {
    rewrite_attrs(html, |tag, attr, value| {
        if tag != "a" || attr != "href" {
            return None;
        }
        let rest = value
            .get(..PAGE_LINK_PREFIX.len())
            .filter(|p| p.eq_ignore_ascii_case(PAGE_LINK_PREFIX))
            .map(|_| &value[PAGE_LINK_PREFIX.len()..])?;
        let end = rest.find(['?', '#', '/']).unwrap_or(rest.len());
        let (id, tail) = rest.split_at(end);
        let fragment = tail.find('#').map(|i| &tail[i..]).unwrap_or("");
        exported
            .contains(id)
            .then(|| format!("{id}.html{fragment}"))
    })
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// The site's front page: every page by folder, with its tags.
pub fn index_html(title: &str, pages: &[ExportPage]) -> String {
    let mut by_folder: BTreeMap<String, Vec<&ExportPage>> = BTreeMap::new();
    for page in pages {
        by_folder
            .entry(page.folder.clone().unwrap_or_default())
            .or_default()
            .push(page);
    }
    let mut body = String::new();
    for (folder, mut list) in by_folder {
        list.sort_by_key(|p| p.title.to_lowercase());
        if !folder.is_empty() {
            body.push_str(&format!("<h2>{}</h2>\n", escape(&folder)));
        }
        body.push_str("<ul>\n");
        for page in list {
            let tags: String = page
                .tags
                .iter()
                .map(|t| format!(" <span class=\"tag\">{}</span>", escape(t)))
                .collect();
            body.push_str(&format!(
                "<li><a href=\"{}.html\">{}</a>{tags}</li>\n",
                escape(&page.id),
                escape(&page.title)
            ));
        }
        body.push_str("</ul>\n");
    }
    format!(
        "<!doctype html>
<html lang=\"en\">
<head>
<meta charset=\"utf-8\">
<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">
<title>{title}</title>
<style>
:root {{ color-scheme: light dark; --text: #2f3437; --muted: #6b6a68; --bg: #fff; --accent: #346538; --chip: #f1f0ec; }}
@media (prefers-color-scheme: dark) {{ :root {{ --text: #e6e5e3; --muted: #9b9a97; --bg: #202020; --accent: #8cbf91; --chip: #2a2a29; }} }}
body {{ margin: 0 auto; max-width: 720px; padding: 48px 16px; font: 16px/1.6 system-ui, sans-serif; color: var(--text); background: var(--bg); }}
h1 {{ font-size: 28px; margin: 0 0 4px; }}
.count {{ color: var(--muted); margin: 0 0 32px; }}
h2 {{ font-size: 14px; text-transform: uppercase; letter-spacing: .06em; color: var(--muted); margin: 32px 0 8px; }}
ul {{ list-style: none; padding: 0; margin: 0; }}
li {{ padding: 6px 0; }}
a {{ color: var(--accent); }}
.tag {{ font-size: 12px; background: var(--chip); color: var(--muted); border-radius: 4px; padding: 1px 6px; margin-left: 4px; }}
</style>
</head>
<body>
<h1>{title}</h1>
<p class=\"count\">{count} pages</p>
{body}</body>
</html>
",
        title = escape(title),
        count = pages.len(),
    )
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SiteReport {
    pub pages: usize,
    pub index: String,
}

/// Write `pages` as a static site into `dest`, which must be missing or an
/// empty directory (nothing of the user's is ever overwritten).
pub fn write_site(
    vault_dir: &Path,
    title: &str,
    pages: &[ExportPage],
    dest: &Path,
) -> Result<SiteReport, String> {
    if dest.exists() {
        let mut entries =
            std::fs::read_dir(dest).map_err(|e| format!("cannot read {}: {e}", dest.display()))?;
        if entries.next().is_some() {
            return Err(format!(
                "{} is not empty; choose a new or empty folder",
                dest.display()
            ));
        }
    } else {
        std::fs::create_dir_all(dest)
            .map_err(|e| format!("cannot create {}: {e}", dest.display()))?;
    }
    let exported: HashSet<String> = pages.iter().map(|p| p.id.clone()).collect();
    for page in pages {
        let html = link_exported(&standalone(vault_dir, page), &exported);
        vault::write_atomic(&dest.join(format!("{}.html", page.id)), html.as_bytes())?;
    }
    let index: PathBuf = dest.join("index.html");
    // A page with the id `index` keeps its file; the front page moves aside.
    let index = if exported.contains("index") {
        dest.join("contents.html")
    } else {
        index
    };
    vault::write_atomic(&index, index_html(title, pages).as_bytes())?;
    Ok(SiteReport {
        pages: pages.len(),
        index: index.to_string_lossy().into_owned(),
    })
}

fn print_css(show_recall: bool) -> String {
    let recall_rule = if show_recall {
        "\n[data-herbarium-recall] { visibility: visible !important; opacity: 1 !important; filter: none !important; color: inherit !important; }"
    } else {
        ""
    };
    format!(
        "<style id=\"herbarium-print-css\">\n\
@page {{ margin: 16mm 14mm; }}\n\
@media print {{\n\
  :root, html, body {{ color-scheme: light; }}\n\
  body {{ -webkit-print-color-adjust: exact; print-color-adjust: exact; }}\n\
  pre, blockquote, figure, table, svg, img {{ break-inside: avoid; page-break-inside: avoid; }}\n\
  h1, h2, h3, h4 {{ break-after: avoid; page-break-after: avoid; }}\n\
  .herbarium-print-bar {{ display: none !important; }}\n\
}}\n\
.herbarium-print-highlights {{\n\
  margin-top: 2.5rem;\n\
  padding-top: 1.25rem;\n\
  border-top: 1px solid #d4d3ce;\n\
  font-family: system-ui, -apple-system, sans-serif;\n\
  color: #2f3437;\n\
}}\n\
.herbarium-print-highlights h2 {{\n\
  font-size: 1.1rem;\n\
  margin: 0 0 0.9rem;\n\
  break-after: avoid;\n\
}}\n\
.herbarium-print-hl {{\n\
  margin: 0 0 0.85rem;\n\
  padding: 0.6rem 0.9rem;\n\
  border-left: 3px solid #d4b04c;\n\
  background: #faf9f5;\n\
  border-radius: 0 6px 6px 0;\n\
  break-inside: avoid;\n\
  page-break-inside: avoid;\n\
}}\n\
.herbarium-print-hl[data-color=\"green\"] {{ border-left-color: #4f8a5b; }}\n\
.herbarium-print-hl[data-color=\"blue\"] {{ border-left-color: #4a78a8; }}\n\
.herbarium-print-hl[data-color=\"pink\"] {{ border-left-color: #b85c7e; }}\n\
.herbarium-print-hl blockquote {{\n\
  margin: 0;\n\
  font-style: italic;\n\
  line-height: 1.55;\n\
}}\n\
.herbarium-print-hl .hl-note {{\n\
  margin: 0.4rem 0 0;\n\
  font-size: 0.92rem;\n\
  color: #575652;\n\
}}\n\
.herbarium-print-hl .hl-recall {{\n\
  display: inline-block;\n\
  margin-left: 0.45rem;\n\
  padding: 0.08rem 0.45rem;\n\
  font-size: 0.72rem;\n\
  font-style: normal;\n\
  font-weight: 600;\n\
  letter-spacing: 0.03em;\n\
  border-radius: 999px;\n\
  background: #e6f0e7;\n\
  color: #2c5b31;\n\
  vertical-align: middle;\n\
}}{recall_rule}\n\
</style>"
    )
}

fn render_highlights_section(highlights: &[Highlight]) -> String {
    if highlights.is_empty() {
        return String::new();
    }
    let mut out = String::from(
        "\n<section class=\"herbarium-print-highlights\">\n<h2>Highlights &amp; Notes</h2>\n",
    );
    for h in highlights {
        out.push_str(&format!(
            "<div class=\"herbarium-print-hl\" data-color=\"{}\">\n<blockquote>{}</blockquote>",
            escape(&h.color),
            escape(&h.quote),
        ));
        if h.recall {
            out.push_str(" <span class=\"hl-recall\">Recall</span>");
        }
        if !h.note.trim().is_empty() {
            out.push_str(&format!(
                "\n<p class=\"hl-note\">{}</p>",
                escape(h.note.trim())
            ));
        }
        out.push_str("\n</div>\n");
    }
    out.push_str("</section>\n");
    out
}

fn inject_into_head(html: &str, snippet: &str) -> String {
    let lower = html.to_ascii_lowercase();
    if let Some(pos) = lower.rfind("</head>") {
        let mut out = String::with_capacity(html.len() + snippet.len() + 2);
        out.push_str(&html[..pos]);
        out.push('\n');
        out.push_str(snippet);
        out.push('\n');
        out.push_str(&html[pos..]);
        return out;
    }
    if let Some(pos) = lower.find("<body") {
        let mut out = String::with_capacity(html.len() + snippet.len() + 2);
        out.push_str(&html[..pos]);
        out.push_str(snippet);
        out.push('\n');
        out.push_str(&html[pos..]);
        return out;
    }
    format!("{snippet}\n{html}")
}

fn inject_before_body_end(html: &str, snippet: &str) -> String {
    if snippet.is_empty() {
        return html.to_string();
    }
    let lower = html.to_ascii_lowercase();
    if let Some(pos) = lower.rfind("</body>") {
        let mut out = String::with_capacity(html.len() + snippet.len() + 2);
        out.push_str(&html[..pos]);
        out.push_str(snippet);
        out.push_str(&html[pos..]);
        return out;
    }
    format!("{html}\n{snippet}")
}

/// Export one page as a self-contained printable HTML document with print
/// stylesheet rules and an optional Highlights & Notes appendix.
pub fn printable_page(
    vault_dir: &Path,
    page: &ExportPage,
    highlights: &[Highlight],
    show_recall: bool,
) -> String {
    let html = standalone(vault_dir, page);
    let with_css = inject_into_head(&html, &print_css(show_recall));
    if highlights.is_empty() {
        with_css
    } else {
        inject_before_body_end(&with_css, &render_highlights_section(highlights))
    }
}

/// Rewrite `herbarium-app://open/<id>` links pointing to chapters in the same
/// reading-path booklet into `#chapter-<idx>` anchors.
fn link_booklet_chapters(html: &str, chapters: &BTreeMap<&str, usize>) -> String {
    rewrite_attrs(html, |tag, attr, value| {
        if tag != "a" || attr != "href" {
            return None;
        }
        let rest = value
            .get(..PAGE_LINK_PREFIX.len())
            .filter(|p| p.eq_ignore_ascii_case(PAGE_LINK_PREFIX))
            .map(|_| &value[PAGE_LINK_PREFIX.len()..])?;
        let end = rest.find(['?', '#', '/']).unwrap_or(rest.len());
        let (id, _) = rest.split_at(end);
        chapters.get(id).map(|idx| format!("#chapter-{idx}"))
    })
}

/// Extract all `<style>...</style>` elements and the inner `<body>` HTML from
/// an inlined document so chapters can be combined into one booklet.
fn extract_styles_and_body(html: &str) -> (String, String) {
    let lower = html.to_ascii_lowercase();
    let mut styles = String::new();
    let mut cursor = 0usize;
    while let Some(rel_start) = lower[cursor..].find("<style") {
        let start = cursor + rel_start;
        let Some(rel_open_end) = lower[start..].find('>') else {
            break;
        };
        let content_start = start + rel_open_end + 1;
        let Some(rel_close) = lower[content_start..].find("</style>") else {
            break;
        };
        let end = content_start + rel_close + "</style>".len();
        styles.push_str(&html[start..end]);
        styles.push('\n');
        cursor = end;
    }

    let raw_body = if let Some(body_open) = lower.find("<body") {
        if let Some(rel_gt) = lower[body_open..].find('>') {
            let content_start = body_open + rel_gt + 1;
            let content_end = lower[content_start..]
                .rfind("</body>")
                .map(|i| content_start + i)
                .unwrap_or(html.len());
            &html[content_start..content_end]
        } else {
            html
        }
    } else if let Some(head_close) = lower.rfind("</head>") {
        let after_head = head_close + "</head>".len();
        let end = lower[after_head..]
            .rfind("</html>")
            .map(|i| after_head + i)
            .unwrap_or(html.len());
        &html[after_head..end]
    } else {
        html
    };

    // Strip inline `<style>` tags from the chapter body so styles are not duplicated.
    let body_lower = raw_body.to_ascii_lowercase();
    let mut body = String::with_capacity(raw_body.len());
    let mut pos = 0usize;
    while let Some(rel_start) = body_lower[pos..].find("<style") {
        let start = pos + rel_start;
        body.push_str(&raw_body[pos..start]);
        let Some(rel_close) = body_lower[start..].find("</style>") else {
            pos = raw_body.len();
            break;
        };
        pos = start + rel_close + "</style>".len();
    }
    if pos < raw_body.len() {
        body.push_str(&raw_body[pos..]);
    }

    (styles, body.trim().to_string())
}

/// Export a Reading Path as a single self-contained printable HTML booklet
/// with cover, numbered table of contents, inter-chapter links, highlights,
/// and a screen-only Print / Save as PDF toolbar.
pub fn printable_path(
    vault_dir: &Path,
    path_name: &str,
    path_desc: &str,
    pages: &[(ExportPage, Vec<Highlight>)],
    show_recall: bool,
) -> String {
    let chapters: BTreeMap<&str, usize> = pages
        .iter()
        .enumerate()
        .map(|(i, (page, _))| (page.id.as_str(), i + 1))
        .collect();

    let mut toc = String::new();
    let mut chapter_styles = String::new();
    let mut chapters_html = String::new();

    for (idx0, (page, highlights)) in pages.iter().enumerate() {
        let idx = idx0 + 1;
        let folder_badge = page
            .folder
            .as_deref()
            .filter(|f| !f.trim().is_empty())
            .map(|f| format!(" <span class=\"herbarium-toc-folder\">{}</span>", escape(f)))
            .unwrap_or_default();
        toc.push_str(&format!(
            "<li><a href=\"#chapter-{idx}\">{}</a>{folder_badge}</li>\n",
            escape(&page.title)
        ));

        let inlined = standalone(vault_dir, page);
        let linked = link_booklet_chapters(&inlined, &chapters);
        let (styles, body) = extract_styles_and_body(&linked);
        if !styles.is_empty() {
            chapter_styles.push_str(&styles);
        }

        let hl_section = render_highlights_section(highlights);
        chapters_html.push_str(&format!(
            "<section id=\"chapter-{idx}\" class=\"herbarium-chapter\">\n\
<header class=\"herbarium-chapter-header\">\n\
<span class=\"herbarium-chapter-num\">Chapter {idx}</span>\n\
<h2 class=\"herbarium-chapter-title\">{}</h2>\n\
</header>\n\
<div class=\"herbarium-chapter-body\">\n\
{body}\n\
</div>\n\
{hl_section}\
</section>\n",
            escape(&page.title),
        ));
    }

    let desc_html = if path_desc.trim().is_empty() {
        String::new()
    } else {
        format!(
            "<p class=\"herbarium-cover-desc\">{}</p>\n",
            escape(path_desc.trim())
        )
    };
    let page_word = if pages.len() == 1 { "page" } else { "pages" };
    let recall_rule = if show_recall {
        "\n[data-herbarium-recall] { visibility: visible !important; opacity: 1 !important; filter: none !important; color: inherit !important; }"
    } else {
        ""
    };

    format!(
        "<!doctype html>\n\
<html lang=\"en\">\n\
<head>\n\
<meta charset=\"utf-8\">\n\
<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
<title>{title}</title>\n\
{chapter_styles}\
<style id=\"herbarium-booklet-css\">\n\
@page {{ margin: 16mm 14mm; }}\n\
:root {{ color-scheme: light; }}\n\
body {{\n\
  margin: 0 auto;\n\
  max-width: 820px;\n\
  padding: 0 20px 64px;\n\
  font: 16px/1.65 system-ui, -apple-system, sans-serif;\n\
  color: #2f3437;\n\
  background: #fff;\n\
}}\n\
.herbarium-print-bar {{\n\
  position: sticky;\n\
  top: 0;\n\
  z-index: 100;\n\
  display: flex;\n\
  align-items: center;\n\
  justify-content: space-between;\n\
  gap: 12px;\n\
  margin: 0 -20px 28px;\n\
  padding: 12px 20px;\n\
  background: rgba(255, 255, 255, 0.94);\n\
  border-bottom: 1px solid #e5e4df;\n\
  backdrop-filter: blur(8px);\n\
}}\n\
.herbarium-print-bar-title {{\n\
  font-size: 14px;\n\
  font-weight: 600;\n\
  color: #575652;\n\
  overflow: hidden;\n\
  text-overflow: ellipsis;\n\
  white-space: nowrap;\n\
}}\n\
.herbarium-print-bar button {{\n\
  border: none;\n\
  border-radius: 6px;\n\
  padding: 7px 14px;\n\
  font: 600 13px/1.2 system-ui, -apple-system, sans-serif;\n\
  background: #346538;\n\
  color: #fff;\n\
  cursor: pointer;\n\
}}\n\
.herbarium-print-bar button:hover {{ background: #29522d; }}\n\
.herbarium-cover {{\n\
  padding: 36px 0 24px;\n\
  border-bottom: 2px solid #e5e4df;\n\
  margin-bottom: 28px;\n\
}}\n\
.herbarium-cover h1 {{\n\
  font-size: 2.1rem;\n\
  line-height: 1.2;\n\
  margin: 0 0 10px;\n\
}}\n\
.herbarium-cover-desc {{\n\
  font-size: 1.05rem;\n\
  color: #575652;\n\
  margin: 0 0 12px;\n\
}}\n\
.herbarium-cover-meta {{\n\
  font-size: 0.88rem;\n\
  color: #787774;\n\
  margin: 0;\n\
}}\n\
.herbarium-toc {{\n\
  margin: 0 0 36px;\n\
  padding: 18px 22px;\n\
  background: #faf9f5;\n\
  border: 1px solid #e8e6df;\n\
  border-radius: 8px;\n\
}}\n\
.herbarium-toc h2 {{\n\
  font-size: 0.85rem;\n\
  text-transform: uppercase;\n\
  letter-spacing: 0.08em;\n\
  color: #6b6a68;\n\
  margin: 0 0 12px;\n\
}}\n\
.herbarium-toc ol {{ margin: 0; padding-left: 1.35rem; }}\n\
.herbarium-toc li {{ padding: 4px 0; }}\n\
.herbarium-toc a {{ color: #346538; text-decoration: none; }}\n\
.herbarium-toc a:hover {{ text-decoration: underline; }}\n\
.herbarium-toc-folder {{\n\
  font-size: 0.78rem;\n\
  color: #787774;\n\
  margin-left: 6px;\n\
}}\n\
.herbarium-chapter {{\n\
  margin-top: 48px;\n\
  padding-top: 28px;\n\
  border-top: 1px solid #e5e4df;\n\
}}\n\
.herbarium-chapter-header {{\n\
  margin-bottom: 18px;\n\
  break-after: avoid;\n\
  page-break-after: avoid;\n\
}}\n\
.herbarium-chapter-num {{\n\
  display: block;\n\
  font-size: 0.78rem;\n\
  text-transform: uppercase;\n\
  letter-spacing: 0.08em;\n\
  color: #346538;\n\
  font-weight: 600;\n\
  margin-bottom: 4px;\n\
}}\n\
.herbarium-chapter-title {{\n\
  font-size: 1.65rem;\n\
  line-height: 1.25;\n\
  margin: 0;\n\
}}\n\
.herbarium-print-highlights {{\n\
  margin-top: 2rem;\n\
  padding-top: 1rem;\n\
  border-top: 1px solid #d4d3ce;\n\
}}\n\
.herbarium-print-highlights h2 {{ font-size: 1.05rem; margin: 0 0 0.75rem; }}\n\
.herbarium-print-hl {{\n\
  margin: 0 0 0.75rem;\n\
  padding: 0.55rem 0.85rem;\n\
  border-left: 3px solid #d4b04c;\n\
  background: #faf9f5;\n\
  border-radius: 0 6px 6px 0;\n\
  break-inside: avoid;\n\
  page-break-inside: avoid;\n\
}}\n\
.herbarium-print-hl[data-color=\"green\"] {{ border-left-color: #4f8a5b; }}\n\
.herbarium-print-hl[data-color=\"blue\"] {{ border-left-color: #4a78a8; }}\n\
.herbarium-print-hl[data-color=\"pink\"] {{ border-left-color: #b85c7e; }}\n\
.herbarium-print-hl blockquote {{ margin: 0; font-style: italic; }}\n\
.herbarium-print-hl .hl-note {{ margin: 0.35rem 0 0; font-size: 0.9rem; color: #575652; }}\n\
.herbarium-print-hl .hl-recall {{\n\
  display: inline-block;\n\
  margin-left: 0.45rem;\n\
  padding: 0.08rem 0.45rem;\n\
  font-size: 0.72rem;\n\
  font-weight: 600;\n\
  border-radius: 999px;\n\
  background: #e6f0e7;\n\
  color: #2c5b31;\n\
}}\n\
@media print {{\n\
  :root, html, body {{ color-scheme: light; background: #fff !important; color: #1f2326 !important; }}\n\
  body {{ max-width: none; padding: 0; -webkit-print-color-adjust: exact; print-color-adjust: exact; }}\n\
  .herbarium-print-bar {{ display: none !important; }}\n\
  .herbarium-cover {{ padding-top: 0; }}\n\
  .herbarium-toc {{ break-after: page; page-break-after: always; }}\n\
  .herbarium-chapter + .herbarium-chapter {{\n\
    break-before: page;\n\
    page-break-before: always;\n\
    border-top: none;\n\
    margin-top: 0;\n\
    padding-top: 0;\n\
  }}\n\
  pre, blockquote, figure, table, svg, img {{ break-inside: avoid; page-break-inside: avoid; }}\n\
  h1, h2, h3, h4 {{ break-after: avoid; page-break-after: avoid; }}\n\
}}{recall_rule}\n\
</style>\n\
</head>\n\
<body>\n\
<div class=\"herbarium-print-bar\">\n\
  <span class=\"herbarium-print-bar-title\">{title}</span>\n\
  <button type=\"button\" onclick=\"window.print()\">Print / Save as PDF</button>\n\
</div>\n\
<header class=\"herbarium-cover\">\n\
<h1>{title}</h1>\n\
{desc_html}\
<p class=\"herbarium-cover-meta\">{count} {page_word}</p>\n\
</header>\n\
<nav class=\"herbarium-toc\" aria-label=\"Table of contents\">\n\
<h2>Contents</h2>\n\
<ol>\n\
{toc}</ol>\n\
</nav>\n\
<main class=\"herbarium-chapters\">\n\
{chapters_html}\
</main>\n\
</body>\n\
</html>\n",
        title = escape(path_name),
        count = pages.len(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("herbarium-export-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn page(id: &str, folder: Option<&str>, html: &str) -> ExportPage {
        ExportPage {
            id: id.into(),
            title: format!("Title <{id}>"),
            folder: folder.map(str::to_string),
            tags: vec!["t&t".into()],
            html: html.into(),
        }
    }

    #[test]
    fn standalone_inlines_local_assets_only() {
        let vault = temp("inline");
        std::fs::create_dir_all(vault.join("notes/img")).unwrap();
        std::fs::write(vault.join("notes/img/dot.png"), b"PNG").unwrap();
        std::fs::write(vault.join("notes/app.js"), b"go()").unwrap();
        std::fs::write(vault.join("secret.txt"), b"no").unwrap();
        let p = page(
            "p",
            Some("notes"),
            r#"<img src="img/dot.png"><script src="./app.js"></script><img src="../secret.txt"><img src="https://x/y.png"><img src="missing.png">"#,
        );
        let out = standalone(&vault, &p);
        assert!(
            out.contains(r#"<img src="data:image/png;base64,UE5H">"#),
            "{out}"
        );
        assert!(
            out.contains(r#"<script src="data:text/javascript;charset=utf-8;base64,Z28oKQ==">"#),
            "{out}"
        );
        assert!(
            out.contains(r#"src="../secret.txt""#),
            "nothing outside the page folder"
        );
        assert!(out.contains(r#"src="https://x/y.png""#) && out.contains(r#"src="missing.png""#));
        let _ = std::fs::remove_dir_all(&vault);
    }

    #[test]
    fn site_links_pages_and_refuses_a_non_empty_folder() {
        let vault = temp("site-vault");
        let dest = temp("site-dest").join("out");
        let pages = vec![
            page(
                "a",
                None,
                r##"<a href="herbarium-app://open/b#part">b</a><a href="herbarium-app://open/gone">x</a>"##,
            ),
            page("b", Some("f"), "<p>b</p>"),
        ];
        let report = write_site(&vault, "My <site>", &pages, &dest).unwrap();
        assert_eq!(report.pages, 2);
        let a = std::fs::read_to_string(dest.join("a.html")).unwrap();
        assert!(a.contains(r##"href="b.html#part""##), "{a}");
        assert!(
            a.contains("herbarium-app://open/gone"),
            "links to pages left out stay as they were"
        );
        let index = std::fs::read_to_string(dest.join("index.html")).unwrap();
        assert!(
            index.contains(r#"<a href="b.html">Title &lt;b&gt;</a>"#),
            "{index}"
        );
        assert!(index.contains("My &lt;site&gt;") && index.contains("t&amp;t"));

        let err = write_site(&vault, "again", &pages, &dest).unwrap_err();
        assert!(err.contains("not empty"), "{err}");
        let _ = std::fs::remove_dir_all(&vault);
        let _ = std::fs::remove_dir_all(dest.parent().unwrap());
    }

    #[test]
    fn printable_page_injects_print_css_recall_and_highlights() {
        let vault = temp("print-page");
        let p = page(
            "demo",
            None,
            "<!doctype html><html><head><title>Demo</title></head><body><p>Hello</p></body></html>",
        );
        let hl = vec![Highlight {
            id: "h1".into(),
            quote: "Key <quote>".into(),
            prefix: String::new(),
            suffix: String::new(),
            color: "green".into(),
            note: "Important note".into(),
            at: 1_700_000_000_000,
            recall: true,
        }];
        let out = printable_page(&vault, &p, &hl, true);
        assert!(out.contains("@media print"));
        assert!(out.contains("[data-herbarium-recall] { visibility: visible !important;"));
        assert!(out.contains("Highlights &amp; Notes"));
        assert!(out.contains("Key &lt;quote&gt;"));
        assert!(out.contains("Important note"));
        assert!(out.contains("Recall"));
        let _ = std::fs::remove_dir_all(&vault);
    }

    #[test]
    fn printable_path_builds_booklet_with_toc_and_rewritten_chapter_links() {
        let vault = temp("print-path");
        let pages = vec![
            (
                page(
                    "intro",
                    Some("rust"),
                    r#"<!doctype html><html><head><style>.k{color:red;}</style></head><body><p>See <a href="herbarium-app://open/deep">deep</a></p></body></html>"#,
                ),
                vec![],
            ),
            (
                page(
                    "deep",
                    Some("rust"),
                    "<!doctype html><html><body><p>Details</p></body></html>",
                ),
                vec![Highlight {
                    id: "h2".into(),
                    quote: "Core insight".into(),
                    prefix: String::new(),
                    suffix: String::new(),
                    color: "yellow".into(),
                    note: String::new(),
                    at: 1_700_000_000_001,
                    recall: false,
                }],
            ),
        ];
        let booklet = printable_path(&vault, "Rust & <Memory>", "Core guide", &pages, false);
        assert!(booklet.contains("Rust &amp; &lt;Memory&gt;"));
        assert!(booklet.contains("Core guide"));
        assert!(booklet.contains("2 pages"));
        assert!(booklet.contains(r##"href="#chapter-1""##));
        assert!(booklet.contains(r##"href="#chapter-2""##));
        assert!(booklet.contains(r##"<section id="chapter-1" class="herbarium-chapter">"##));
        assert!(booklet.contains(r##"<section id="chapter-2" class="herbarium-chapter">"##));
        assert!(booklet.contains(r##"<a href="#chapter-2">deep</a>"##));
        assert!(booklet.contains(".k{color:red;}"));
        assert!(booklet.contains("Core insight"));
        assert!(booklet.contains("Print / Save as PDF"));
        assert!(!booklet.contains("[data-herbarium-recall]"));
        let _ = std::fs::remove_dir_all(&vault);
    }
}
