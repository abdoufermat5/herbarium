// Ask Vault: RAG chat grounded in the user's vault pages, plus synthesis of
// answers into standalone Herbarium HTML pages with internal citations.

use std::collections::HashSet;
use std::sync::atomic::Ordering;

use herbarium_core::Caller;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::{Emitter, Manager};

use crate::AppState;

/// Event emitted on every streamed text chunk during `run_ask_vault`.
pub const ASK_VAULT_DELTA: &str = "ask-vault-delta";

/// Maximum total source context characters packed into the system prompt.
const MAX_CONTEXT_CHARS: usize = 90_000;
/// Maximum source context characters packed into a synthesis prompt.
const MAX_SYNTHESIS_SOURCE_CHARS: usize = 48_000;
/// Maximum number of source pages retrieved for a chat turn.
const MAX_SOURCES: usize = 8;
/// Minimum target source pages before falling back to recent pages.
const MIN_SOURCES: usize = 3;
/// Target page count when supplementing with recent pages.
const FALLBACK_TARGET: usize = 6;

/// One turn in an Ask Vault conversation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatTurn {
    pub role: String,
    pub content: String,
}

/// A vault page cited as context for an Ask Vault answer.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AskSource {
    pub id: String,
    pub title: String,
    pub folder: Option<String>,
    pub snippet: String,
}

/// Completed answer and the sources that grounded it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AskVaultResult {
    pub answer: String,
    pub sources: Vec<AskSource>,
}

struct Candidate {
    id: String,
    title: String,
    folder: Option<String>,
    snippet: Option<String>,
}

fn call_vault(app: &tauri::AppHandle, op: &str, args: Value) -> Result<Value, String> {
    let state = app.state::<AppState>();
    let host = state.host.lock().map_err(|e| e.to_string())?;
    host.call(Caller::Ui, op, args)
}

fn resolve_ai_config() -> (crate::config::Config, Option<String>, String) {
    let cfg = crate::config::load().unwrap_or_default();
    let key = crate::secrets::load().ai_key(&cfg.ai_provider);
    let model = if cfg.ai_model.trim().is_empty() {
        crate::ai::provider(&cfg.ai_provider)
            .map(|p| crate::ai::resolve_model(p, key.as_deref(), cfg.ai_base_url.as_deref()))
            .unwrap_or_default()
    } else {
        cfg.ai_model.clone()
    };
    (cfg, key, model)
}

fn clean_folder_filter(folder: Option<&str>) -> Option<String> {
    let f = folder?.trim().trim_matches('/');
    (!f.is_empty()).then(|| f.to_string())
}

fn matches_folder(page_folder: Option<&str>, want: Option<&str>) -> bool {
    let Some(prefix) = want else {
        return true;
    };
    let Some(pf) = page_folder else {
        return false;
    };
    pf == prefix || (pf.starts_with(prefix) && pf.as_bytes().get(prefix.len()) == Some(&b'/'))
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let mut out = String::new();
    for (i, ch) in text.chars().enumerate() {
        if i >= max_chars {
            break;
        }
        out.push(ch);
    }
    out
}

fn collapse_snippet(text: &str, max_chars: usize) -> String {
    let mut out = String::new();
    let mut prev_ws = true;
    let mut count = 0usize;
    for ch in text.chars() {
        if ch.is_whitespace() {
            if !prev_ws && count < max_chars {
                out.push(' ');
                count += 1;
            }
            prev_ws = true;
        } else {
            if count >= max_chars {
                out.push('…');
                break;
            }
            out.push(ch);
            count += 1;
            prev_ws = false;
        }
    }
    out.trim().to_string()
}

fn attr_escape(text: &str) -> String {
    text.replace('"', "'").replace(['\n', '\r'], " ")
}

const STOP_WORDS: &[&str] = &[
    "the",
    "and",
    "for",
    "with",
    "that",
    "this",
    "from",
    "are",
    "was",
    "were",
    "have",
    "has",
    "had",
    "not",
    "but",
    "what",
    "when",
    "where",
    "which",
    "who",
    "whom",
    "why",
    "how",
    "can",
    "could",
    "would",
    "should",
    "will",
    "shall",
    "may",
    "might",
    "about",
    "into",
    "over",
    "under",
    "between",
    "through",
    "does",
    "did",
    "doing",
    "done",
    "their",
    "there",
    "these",
    "those",
    "they",
    "them",
    "your",
    "you",
    "our",
    "mine",
    "more",
    "most",
    "some",
    "any",
    "all",
    "each",
    "every",
    "other",
    "than",
    "then",
    "also",
    "just",
    "only",
    "very",
    "such",
    "like",
    "explain",
    "summarize",
    "compare",
    "tell",
    "list",
    "show",
    "give",
    "find",
];

fn extract_keywords(query: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut words = Vec::new();
    for raw in query.split(|c: char| !c.is_alphanumeric() && c != '-' && c != '_') {
        let w = raw.trim_matches(|c: char| c == '-' || c == '_');
        let lower = w.to_lowercase();
        if lower.chars().count() < 3 || STOP_WORDS.contains(&lower.as_str()) {
            continue;
        }
        if seen.insert(lower.clone()) {
            words.push(lower);
            if words.len() >= 6 {
                break;
            }
        }
    }
    words
}

fn push_hits(
    raw: Value,
    folder_filter: Option<&str>,
    seen: &mut HashSet<String>,
    out: &mut Vec<Candidate>,
    max_total: usize,
) {
    let Some(items) = raw.as_array() else {
        return;
    };
    for item in items {
        if out.len() >= max_total {
            break;
        }
        let Some(id) = item["id"].as_str().filter(|s| !s.is_empty()) else {
            continue;
        };
        let page_folder = item["folder"].as_str().map(str::to_string);
        if !matches_folder(page_folder.as_deref(), folder_filter) {
            continue;
        }
        if !seen.insert(id.to_string()) {
            continue;
        }
        let title = item["title"].as_str().unwrap_or(id).to_string();
        let snippet = item["snippet"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        out.push(Candidate {
            id: id.to_string(),
            title,
            folder: page_folder,
            snippet,
        });
    }
}

fn retrieve_candidates(
    app: &tauri::AppHandle,
    query: &str,
    folder_filter: Option<&str>,
) -> Result<Vec<Candidate>, String> {
    let mut seen = HashSet::new();
    let mut candidates = Vec::new();

    // Primary search with the full user query.
    if let Ok(hits) = call_vault(
        app,
        "pages.search",
        json!({ "query": query, "limit": MAX_SOURCES }),
    ) {
        push_hits(hits, folder_filter, &mut seen, &mut candidates, MAX_SOURCES);
    }

    // Natural-language questions often miss strict all-word FTS queries:
    // retry with individual keywords when primary search finds fewer than 3 hits.
    if candidates.len() < MIN_SOURCES {
        for kw in extract_keywords(query) {
            if candidates.len() >= MAX_SOURCES {
                break;
            }
            if let Ok(hits) = call_vault(app, "pages.search", json!({ "query": kw, "limit": 4 })) {
                push_hits(hits, folder_filter, &mut seen, &mut candidates, MAX_SOURCES);
            }
        }
    }

    // Supplement with recent pages when fewer than 3 hits were found.
    if candidates.len() < MIN_SOURCES {
        let mut list_args = json!({});
        if let Some(f) = folder_filter {
            list_args["folder"] = json!(f);
        }
        let listed = call_vault(app, "pages.list", list_args)?;
        if let Some(mut items) = listed.as_array().cloned() {
            items.sort_by(|a, b| {
                let b_at = b["updatedAt"].as_i64().unwrap_or(0);
                let a_at = a["updatedAt"].as_i64().unwrap_or(0);
                b_at.cmp(&a_at)
            });
            push_hits(
                Value::Array(items),
                folder_filter,
                &mut seen,
                &mut candidates,
                FALLBACK_TARGET,
            );
        }
    }

    Ok(candidates)
}

fn build_context(app: &tauri::AppHandle, candidates: &[Candidate]) -> (String, Vec<AskSource>) {
    let mut context = String::new();
    let mut sources = Vec::new();
    let mut used_chars = 0usize;

    for (idx, cand) in candidates.iter().enumerate() {
        let remaining_total = MAX_CONTEXT_CHARS.saturating_sub(used_chars);
        if remaining_total < 200 {
            break;
        }
        let remaining_pages = (candidates.len() - idx).max(1);
        let page_budget = (remaining_total / remaining_pages)
            .max(4_000)
            .min(remaining_total);

        let Ok(page) = call_vault(app, "pages.get", json!({ "id": cand.id, "format": "text" }))
        else {
            continue;
        };
        let highlights = call_vault(app, "highlights.list", json!({ "page": cand.id }))
            .ok()
            .and_then(|v| v.as_array().cloned())
            .unwrap_or_default();

        let title = page["meta"]["title"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or(&cand.title)
            .to_string();
        let folder = page["meta"]["folder"]
            .as_str()
            .map(str::to_string)
            .or_else(|| cand.folder.clone());
        let note = page["meta"]["note"].as_str().unwrap_or_default().trim();
        let text = page["text"].as_str().unwrap_or_default();

        let mut block = String::new();
        block.push_str("<source id=\"");
        block.push_str(&attr_escape(&cand.id));
        block.push_str("\" title=\"");
        block.push_str(&attr_escape(&title));
        if let Some(ref f) = folder {
            block.push_str("\" folder=\"");
            block.push_str(&attr_escape(f));
        }
        block.push_str("\">\n");

        if !note.is_empty() {
            block.push_str("<note>");
            block.push_str(&truncate_chars(note, 1_500));
            block.push_str("</note>\n");
        }

        if !highlights.is_empty() {
            block.push_str("<highlights>\n");
            let mut hl_chars = 0usize;
            for h in &highlights {
                if hl_chars >= 4_000 {
                    break;
                }
                let quote = h["quote"].as_str().unwrap_or_default().trim();
                if quote.is_empty() {
                    continue;
                }
                let h_note = h["note"].as_str().unwrap_or_default().trim();
                let is_recall = h["recall"].as_bool().unwrap_or(false);
                let mut line = format!("- \"{}\"", truncate_chars(quote, 500));
                if !h_note.is_empty() {
                    line.push_str(&format!(" (note: {})", truncate_chars(h_note, 300)));
                }
                if is_recall {
                    line.push_str(" [recall]");
                }
                line.push('\n');
                hl_chars += line.chars().count();
                block.push_str(&line);
            }
            block.push_str("</highlights>\n");
        }

        let header_chars = block.chars().count();
        let text_budget = page_budget.saturating_sub(header_chars + 16);
        if text_budget > 0 && !text.trim().is_empty() {
            let trimmed = text.trim();
            let snippet_body = truncate_chars(trimmed, text_budget);
            block.push_str(&snippet_body);
            if trimmed.chars().count() > text_budget {
                block.push_str("\n…[truncated]");
            }
            block.push('\n');
        }
        block.push_str("</source>\n\n");

        used_chars += block.chars().count();
        context.push_str(&block);

        let snippet = cand
            .snippet
            .clone()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                if !text.trim().is_empty() {
                    collapse_snippet(text, 200)
                } else if !note.is_empty() {
                    collapse_snippet(note, 200)
                } else {
                    String::new()
                }
            });

        sources.push(AskSource {
            id: cand.id.clone(),
            title,
            folder,
            snippet,
        });
    }

    (context, sources)
}

fn build_ask_system_prompt(context: &str, folder_filter: Option<&str>) -> String {
    let mut sys = String::from(
        "You are Herbarium's assistant for the user's personal knowledge library (vault). \
Answer the user's questions in the same language they use, grounded in the <source> pages provided below.\n\
\n\
Rules:\n\
- Cite source pages inline using markdown links of the exact form [Page Title](herbarium-app://open/<id>) whenever you draw on a source.\n\
- Be honest when the provided vault pages do not contain enough information to answer part of a question, rather than inventing facts.\n\
- Use clear, concise structure (headings, bullet points, or short code snippets when helpful).\n",
    );
    if let Some(f) = folder_filter {
        sys.push_str(&format!(
            "- The user scoped this question to folder `{f}`.\n"
        ));
    }
    sys.push('\n');
    if context.is_empty() {
        sys.push_str("<sources>\n(No matching pages were found in the vault.)\n</sources>");
    } else {
        sys.push_str("<sources>\n");
        sys.push_str(context);
        sys.push_str("</sources>");
    }
    sys
}

/// Run a streaming RAG chat turn against the open Herbarium vault.
pub fn run_ask_vault(
    app: &tauri::AppHandle,
    chat_id: &str,
    messages: &[ChatTurn],
    folder: Option<&str>,
) -> Result<AskVaultResult, String> {
    let query = messages
        .iter()
        .rev()
        .find(|m| m.role == "user" && !m.content.trim().is_empty())
        .map(|m| m.content.trim())
        .ok_or_else(|| "ask a question first".to_string())?;

    let running = crate::remix::start(&format!("ask:{chat_id}"))?;
    let stop = running.flag();

    let folder_filter = clean_folder_filter(folder);
    let candidates = retrieve_candidates(app, query, folder_filter.as_deref())?;
    let (context, sources) = build_context(app, &candidates);
    let system = build_ask_system_prompt(&context, folder_filter.as_deref());

    if stop.load(Ordering::Relaxed) {
        return Err("cancelled".into());
    }

    let (cfg, key, model) = resolve_ai_config();
    let job = crate::remix::Job {
        provider: &cfg.ai_provider,
        model: &model,
        key: key.as_deref(),
        base_url: cfg.ai_base_url.as_deref(),
        claude_path: cfg.claude_code_path.as_deref(),
        prompt: String::new(),
    };
    let chat_messages: Vec<crate::ai::ChatMessage> = messages
        .iter()
        .map(|m| crate::ai::ChatMessage {
            role: m.role.clone(),
            content: m.content.clone(),
        })
        .collect();

    let chat_id_owned = chat_id.to_string();
    let answer = crate::remix::run_chat_stream(&job, &system, &chat_messages, |delta, chars| {
        if stop.load(Ordering::Relaxed) {
            return false;
        }
        if !delta.is_empty() {
            let _ = app.emit(
                ASK_VAULT_DELTA,
                json!({
                    "id": chat_id_owned,
                    "delta": delta,
                    "chars": chars,
                }),
            );
        }
        !stop.load(Ordering::Relaxed)
    })?;

    drop(running);
    Ok(AskVaultResult { answer, sources })
}

/// Cancel an in-progress `run_ask_vault` chat stream.
pub fn cancel_ask_vault(chat_id: &str) {
    crate::remix::cancel(&format!("ask:{chat_id}"));
}

const SYNTHESIZE_SYSTEM: &str = "\
You synthesize knowledge from the user's Herbarium vault into a polished, complete, self-contained HTML5 page. \
Answer with the complete HTML document in a single ```html fenced code block, with nothing after the block.\n\
\n\
Requirements:\n\
- Complete, valid HTML5 document (`<!doctype html>`) with a meaningful `<title>`.\n\
- Clean, modern, responsive typography and layout with both light and dark mode support (`@media (prefers-color-scheme: dark)` and CSS custom properties).\n\
- Completely offline: do NOT load external scripts, stylesheets, or fonts from the internet. When diagrams, math, code highlighting, or charts genuinely help, you may use Herbarium's bundled offline libraries under `_herbarium/lib/` (`mermaid.js`, `katex.js` + `katex.css` + `katex-auto-render.js`, `highlight.js` + `highlight.css`, `chart.js`).\n\
- Link back to the cited source pages inline using `<a href=\"herbarium-app://open/<id>\">Page Title</a>` and include a Sources section at the bottom.\n\
- Keep the same language as the user's question and draft answer.";

/// Synthesize a Q&A answer and its vault sources into a new self-contained
/// interactive HTML page saved to the vault.
pub fn synthesize_page(
    app: &tauri::AppHandle,
    title: &str,
    question: &str,
    answer: &str,
    source_ids: &[String],
    folder: Option<&str>,
) -> Result<Value, String> {
    let mut seen = HashSet::new();
    let mut source_blocks = String::new();
    let mut used_chars = 0usize;

    let unique_ids: Vec<&str> = source_ids
        .iter()
        .map(String::as_str)
        .filter(|id| !id.trim().is_empty() && seen.insert((*id).to_string()))
        .take(6)
        .collect();

    for (idx, id) in unique_ids.iter().enumerate() {
        let remaining_total = MAX_SYNTHESIS_SOURCE_CHARS.saturating_sub(used_chars);
        if remaining_total < 200 {
            break;
        }
        let remaining_pages = (unique_ids.len() - idx).max(1);
        let budget = (remaining_total / remaining_pages)
            .max(3_000)
            .min(remaining_total);

        let Ok(page) = call_vault(app, "pages.get", json!({ "id": id, "format": "text" })) else {
            continue;
        };
        let page_title = page["meta"]["title"].as_str().unwrap_or(id);
        let page_folder = page["meta"]["folder"].as_str();
        let text = page["text"].as_str().unwrap_or_default().trim();

        let mut block = String::new();
        block.push_str("<source id=\"");
        block.push_str(&attr_escape(id));
        block.push_str("\" title=\"");
        block.push_str(&attr_escape(page_title));
        if let Some(f) = page_folder {
            block.push_str("\" folder=\"");
            block.push_str(&attr_escape(f));
        }
        block.push_str("\">\n");
        block.push_str(&truncate_chars(text, budget));
        block.push_str("\n</source>\n\n");

        used_chars += block.chars().count();
        source_blocks.push_str(&block);
    }

    let mut prompt = String::new();
    if !title.trim().is_empty() {
        prompt.push_str("<requested_title>\n");
        prompt.push_str(title.trim());
        prompt.push_str("\n</requested_title>\n\n");
    }
    prompt.push_str("<question>\n");
    prompt.push_str(question.trim());
    prompt.push_str("\n</question>\n\n");
    prompt.push_str("<draft_answer>\n");
    prompt.push_str(answer.trim());
    prompt.push_str("\n</draft_answer>\n\n");
    if !source_blocks.is_empty() {
        prompt.push_str("<sources>\n");
        prompt.push_str(&source_blocks);
        prompt.push_str("</sources>");
    }

    let (cfg, key, model) = resolve_ai_config();
    let job = crate::remix::Job {
        provider: &cfg.ai_provider,
        model: &model,
        key: key.as_deref(),
        base_url: cfg.ai_base_url.as_deref(),
        claude_path: cfg.claude_code_path.as_deref(),
        prompt,
    };
    let raw = crate::remix::run_text(job, SYNTHESIZE_SYSTEM, |_| true)?;
    let html = crate::remix::extract_html(&raw).ok_or("the answer held no HTML page")?;
    if !herbarium_core::content::looks_like_html(&html) {
        return Err("the answer held no HTML page".into());
    }

    let mut args = json!({
        "html": html,
        "allowCdn": false,
        "source": {
            "tool": "Herbarium Ask",
            "prompt": truncate_chars(question.trim(), 19_000),
        }
    });
    if !title.trim().is_empty() {
        args["title"] = json!(title.trim());
    }
    if let Some(f) = clean_folder_filter(folder) {
        args["folder"] = json!(f);
    }
    let meta = call_vault(app, "pages.create", args)?;
    let _ = app.emit(crate::capture::VAULT_CHANGED, ());
    Ok(meta)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_matching_includes_subfolders_only_on_slash_boundary() {
        assert!(matches_folder(Some("rust"), None));
        assert!(matches_folder(Some("rust"), Some("rust")));
        assert!(matches_folder(Some("rust/async"), Some("rust")));
        assert!(!matches_folder(Some("rustacean"), Some("rust")));
        assert!(!matches_folder(None, Some("rust")));
    }

    #[test]
    fn keyword_extraction_drops_stop_words_and_deduplicates() {
        let kws = extract_keywords("How does FSRS scheduling work with Rust and FSRS?");
        assert_eq!(kws, vec!["fsrs", "scheduling", "work", "rust"]);
    }

    #[test]
    fn collapse_snippet_normalizes_whitespace_and_truncates() {
        assert_eq!(
            collapse_snippet("  hello\n\t world   from  herbarium  ", 12),
            "hello world …"
        );
    }
}
