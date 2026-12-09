<script lang="ts">
  import { onDestroy, onMount, tick } from "svelte";
  import { api } from "../lib/api";
  import { formatAnkiTsv, formatHighlightsMarkdown, saveTextFile } from "../lib/exports";
  import { fmtDate } from "../lib/format";
  import { t } from "../lib/i18n.svelte";
  import Icon from "../lib/Icon.svelte";
  import { app, errorMessage, onPageEvents, openPage, toast } from "../lib/state.svelte";
  import type { HighlightColor, VaultHighlight } from "../lib/types";

  const HIGHLIGHT_COLORS: HighlightColor[] = ["yellow", "green", "blue", "pink"];

  let items = $state<VaultHighlight[]>([]);
  let loaded = $state(false);
  let loadError = $state<string | null>(null);
  let query = $state("");
  let colorFilter = $state<HighlightColor | null>(null);
  let clozeOnly = $state(false);
  let busyKeys = $state<Set<string>>(new Set());
  let editingKey = $state<string | null>(null);
  let noteDraft = $state("");
  let noteEl = $state<HTMLTextAreaElement | undefined>(undefined);
  let loadToken = 0;

  function itemKey(item: VaultHighlight): string {
    return `${item.pageId}:${item.highlight.id}`;
  }

  async function load() {
    const token = ++loadToken;
    loadError = null;
    try {
      const rows = await api.allHighlights();
      if (token !== loadToken) return;
      items = [...rows].sort((a, b) => b.highlight.at - a.highlight.at);
      loaded = true;
    } catch (e) {
      if (token !== loadToken) return;
      loadError = errorMessage(e);
      loaded = true;
    }
  }

  $effect(() => {
    void app.vaultRevision;
    void load();
  });

  onMount(() => {
    return onPageEvents(() => {
      void load();
    });
  });

  onDestroy(() => {
    loadToken++;
  });

  const normalizedQuery = $derived(query.trim().toLowerCase());

  const filtered = $derived.by(() => {
    const q = normalizedQuery;
    return items.filter((item) => {
      if (colorFilter && item.highlight.color !== colorFilter) return false;
      if (clozeOnly && !item.highlight.recall) return false;
      if (!q) return true;
      if (item.highlight.quote.toLowerCase().includes(q)) return true;
      if ((item.highlight.note ?? "").toLowerCase().includes(q)) return true;
      if (item.pageTitle.toLowerCase().includes(q)) return true;
      if ((item.folder ?? "").toLowerCase().includes(q)) return true;
      if (item.tags.some((tag) => tag.toLowerCase().includes(q))) return true;
      return false;
    });
  });

  const hasActiveFilters = $derived(!!normalizedQuery || colorFilter !== null || clozeOnly);

  function clearFilters() {
    query = "";
    colorFilter = null;
    clozeOnly = false;
  }

  function setBusy(key: string, busy: boolean) {
    const next = new Set(busyKeys);
    if (busy) next.add(key);
    else next.delete(key);
    busyKeys = next;
  }

  async function toggleCloze(item: VaultHighlight) {
    const key = itemKey(item);
    if (busyKeys.has(key)) return;
    const nextRecall = !item.highlight.recall;
    setBusy(key, true);
    try {
      await api.updateHighlight(item.pageId, item.highlight.id, { recall: nextRecall });
      items = items.map((entry) =>
        itemKey(entry) === key
          ? { ...entry, highlight: { ...entry.highlight, recall: nextRecall } }
          : entry,
      );
    } catch (e) {
      toast(errorMessage(e), "error");
    } finally {
      setBusy(key, false);
    }
  }

  async function changeColor(item: VaultHighlight, color: HighlightColor) {
    const key = itemKey(item);
    if (busyKeys.has(key) || item.highlight.color === color) return;
    setBusy(key, true);
    try {
      await api.updateHighlight(item.pageId, item.highlight.id, { color });
      items = items.map((entry) =>
        itemKey(entry) === key
          ? { ...entry, highlight: { ...entry.highlight, color } }
          : entry,
      );
    } catch (e) {
      toast(errorMessage(e), "error");
    } finally {
      setBusy(key, false);
    }
  }

  async function startEditNote(item: VaultHighlight) {
    const key = itemKey(item);
    if (busyKeys.has(key)) return;
    editingKey = key;
    noteDraft = item.highlight.note ?? "";
    await tick();
    noteEl?.focus();
    noteEl?.setSelectionRange(noteDraft.length, noteDraft.length);
  }

  function cancelEditNote() {
    editingKey = null;
    noteDraft = "";
  }

  async function saveNote(item: VaultHighlight) {
    const key = itemKey(item);
    if (busyKeys.has(key)) return;
    const trimmed = noteDraft.trim();
    if (trimmed === (item.highlight.note ?? "").trim()) {
      editingKey = null;
      return;
    }
    setBusy(key, true);
    try {
      await api.updateHighlight(item.pageId, item.highlight.id, { note: trimmed });
      items = items.map((entry) =>
        itemKey(entry) === key
          ? { ...entry, highlight: { ...entry.highlight, note: trimmed || undefined } }
          : entry,
      );
      editingKey = null;
      noteDraft = "";
    } catch (e) {
      toast(errorMessage(e), "error");
    } finally {
      setBusy(key, false);
    }
  }

  function onNoteKeydown(e: KeyboardEvent, item: VaultHighlight) {
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      cancelEditNote();
    } else if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) {
      e.preventDefault();
      void saveNote(item);
    }
  }

  async function removeItem(item: VaultHighlight) {
    const key = itemKey(item);
    if (busyKeys.has(key)) return;
    setBusy(key, true);
    try {
      await api.removeHighlight(item.pageId, item.highlight.id);
      if (editingKey === key) editingKey = null;
      items = items.filter((entry) => itemKey(entry) !== key);
    } catch (e) {
      toast(errorMessage(e), "error");
    } finally {
      setBusy(key, false);
    }
  }

  function exportMarkdown() {
    void saveTextFile(
      "herbarium-highlights.md",
      formatHighlightsMarkdown(filtered),
      "text/markdown",
      t("highlights.exportMd"),
      "md",
    );
  }

  function exportAnki() {
    void saveTextFile(
      "herbarium-anki.tsv",
      formatAnkiTsv(filtered),
      "text/tab-separated-values",
      t("highlights.exportAnki"),
      "tsv",
    );
  }
</script>

<div class="view-shell">
  <header class="view-bar hl-bar">
    <div class="bar-title">
      <span class="bar-icon"><Icon name="highlighter" size={14} /></span>
      <h1 class="display">{t("highlights.title")}</h1>
      {#if loaded}
        <span class="bar-count mono-num">{filtered.length}</span>
      {/if}
    </div>

    <div class="search-box">
      <span class="search-icon" aria-hidden="true"><Icon name="search" size={13} /></span>
      <input
        type="search"
        bind:value={query}
        placeholder={t("highlights.searchPlaceholder")}
        aria-label={t("highlights.searchPlaceholder")}
      />
      {#if query}
        <button
          type="button"
          class="search-clear"
          aria-label={t("common.clear")}
          title={t("common.clear")}
          onclick={() => (query = "")}
        >
          <Icon name="x" size={11} />
        </button>
      {/if}
    </div>

    <div class="bar-tools">
      <div class="seg color-seg" role="group" aria-label={t("highlights.allColors")}>
        <button
          type="button"
          class="seg-btn all-btn"
          class:active={colorFilter === null}
          aria-pressed={colorFilter === null}
          onclick={() => (colorFilter = null)}
        >
          {t("highlights.allColors")}
        </button>
        {#each HIGHLIGHT_COLORS as c (c)}
          <button
            type="button"
            class="seg-btn swatch-btn"
            data-hl={c}
            class:active={colorFilter === c}
            aria-label={t(`hl.color.${c}`)}
            title={t(`hl.color.${c}`)}
            aria-pressed={colorFilter === c}
            onclick={() => (colorFilter = colorFilter === c ? null : c)}
          >
            <span class="swatch-dot" aria-hidden="true"></span>
          </button>
        {/each}
      </div>

      <button
        type="button"
        class="btn btn-sm cloze-toggle"
        class:on={clozeOnly}
        aria-pressed={clozeOnly}
        onclick={() => (clozeOnly = !clozeOnly)}
      >
        <Icon name="eye-slash" size={13} />
        <span>{t("highlights.clozeOnly")}</span>
      </button>

      <div class="export-group">
        <button
          type="button"
          class="btn btn-sm"
          disabled={filtered.length === 0}
          onclick={exportMarkdown}
        >
          <Icon name="download-simple" size={13} />
          <span>{t("highlights.exportMd")}</span>
        </button>
        <button
          type="button"
          class="btn btn-sm"
          disabled={filtered.length === 0}
          onclick={exportAnki}
        >
          <Icon name="download-simple" size={13} />
          <span>{t("highlights.exportAnki")}</span>
        </button>
      </div>
    </div>
  </header>

  <div class="view-scroll">
    <div class="stream">
      {#if loadError}
        <div class="notice notice-error" role="alert">
          <Icon name="info" size={15} />
          <span class="notice-text">{loadError}</span>
          <button type="button" class="btn btn-sm" onclick={() => void load()}>{t("boot.retry")}</button>
        </div>
      {:else if !loaded}
        <div class="entries" aria-busy="true">
          {#each [0, 1, 2, 3] as i (i)}
            <div class="skel-entry" aria-hidden="true">
              <span class="sk-meta"></span>
              <span class="sk-quote"></span>
              <span class="sk-quote short"></span>
            </div>
          {/each}
        </div>
      {:else if items.length === 0}
        <div class="empty">
          <span class="empty-icon"><Icon name="highlighter" size={18} /></span>
          <strong>{t("highlights.emptyTitle")}</strong>
          <p class="empty-hint">{t("highlights.emptyHint")}</p>
        </div>
      {:else if filtered.length === 0}
        <div class="empty">
          <span class="empty-icon"><Icon name="search" size={18} /></span>
          <strong>{t("highlights.noMatches")}</strong>
          {#if hasActiveFilters}
            <button type="button" class="btn btn-sm" onclick={clearFilters}>{t("common.clear")}</button>
          {/if}
        </div>
      {:else}
        <div class="entries">
          {#each filtered as item (itemKey(item))}
            {@const key = itemKey(item)}
            {@const busy = busyKeys.has(key)}
            {@const editing = editingKey === key}
            <article class="hl-entry" data-hl={item.highlight.color}>
              <header class="entry-head">
                <div class="entry-meta">
                  <button
                    type="button"
                    class="source-link"
                    onclick={() => void openPage(item.pageId)}
                  >
                    <Icon name="file-text" size={13} />
                    <span class="ellipsis">{item.pageTitle || t("common.untitled")}</span>
                  </button>
                  {#if item.folder}
                    <span class="meta-item">
                      <Icon name="folder" size={10} />
                      <span class="ellipsis">{item.folder}</span>
                    </span>
                  {/if}
                  {#each item.tags as tag (tag)}
                    <span class="meta-item">#{tag}</span>
                  {/each}
                </div>
                {#if item.highlight.at}
                  <span class="entry-date mono-num">{fmtDate(item.highlight.at)}</span>
                {/if}
              </header>

              <blockquote class="hl-quote">{item.highlight.quote}</blockquote>

              {#if editing}
                <div class="note-editor">
                  <textarea
                    bind:this={noteEl}
                    bind:value={noteDraft}
                    rows="2"
                    placeholder={t("hl.notePlaceholder")}
                    aria-label={t("hl.addNote")}
                    disabled={busy}
                    onkeydown={(e) => onNoteKeydown(e, item)}
                  ></textarea>
                  <div class="note-editor-actions">
                    <button type="button" class="btn btn-xs btn-ghost" disabled={busy} onclick={cancelEditNote}>
                      {t("common.cancel")}
                    </button>
                    <button type="button" class="btn btn-xs btn-primary" disabled={busy} onclick={() => void saveNote(item)}>
                      {t("insp.save")}
                    </button>
                  </div>
                </div>
              {:else if item.highlight.note?.trim()}
                <button
                  type="button"
                  class="hl-note"
                  title={t("hl.addNote")}
                  onclick={() => void startEditNote(item)}
                >
                  <Icon name="chat-text" size={12} />
                  <span>{item.highlight.note.trim()}</span>
                </button>
              {/if}

              <footer class="entry-foot">
                <div class="color-picker" role="group" aria-label={t("look.color")}>
                  {#each HIGHLIGHT_COLORS as c (c)}
                    <button
                      type="button"
                      class="dot-pick"
                      data-hl={c}
                      class:on={item.highlight.color === c}
                      aria-label={t(`hl.color.${c}`)}
                      title={t(`hl.color.${c}`)}
                      aria-pressed={item.highlight.color === c}
                      disabled={busy}
                      onclick={() => void changeColor(item, c)}
                    >
                      <span class="swatch-dot" aria-hidden="true"></span>
                    </button>
                  {/each}
                </div>

                <span class="foot-sep" aria-hidden="true"></span>

                <button
                  type="button"
                  class="cloze-btn"
                  class:on={!!item.highlight.recall}
                  aria-pressed={!!item.highlight.recall}
                  title={item.highlight.recall ? t("read.hl.clozeOn") : t("read.hl.clozeOff")}
                  disabled={busy}
                  onclick={() => void toggleCloze(item)}
                >
                  <Icon name="eye-slash" size={11} />
                  <span>{t("read.hl.cloze")}</span>
                </button>

                {#if !editing}
                  <button
                    type="button"
                    class="btn btn-xs btn-ghost"
                    disabled={busy}
                    onclick={() => void startEditNote(item)}
                  >
                    <Icon name="chat-text" size={11} />
                    <span>{t("hl.addNote")}</span>
                  </button>
                {/if}

                <span class="foot-grow"></span>

                <button
                  type="button"
                  class="btn btn-xs btn-ghost"
                  onclick={() => void openPage(item.pageId)}
                >
                  <Icon name="external-link" size={11} />
                  <span>{t("highlights.openPage")}</span>
                </button>
                <button
                  type="button"
                  class="btn btn-xs btn-ghost remove-btn"
                  aria-label={t("common.delete")}
                  title={t("common.delete")}
                  disabled={busy}
                  onclick={() => void removeItem(item)}
                >
                  <Icon name="trash-2" size={11} />
                </button>
              </footer>
            </article>
          {/each}
        </div>
      {/if}
    </div>
  </div>
</div>

<style>
  /* ---- Flat Sticky Toolbar ---- */
  .hl-bar {
    flex-wrap: wrap;
    padding-top: 6px;
    padding-bottom: 6px;
    gap: 10px 14px;
  }

  .bar-title {
    display: flex;
    align-items: center;
    gap: 8px;
    flex: none;
  }

  .bar-icon {
    display: inline-flex;
    align-items: center;
    color: var(--muted);
  }

  .bar-title h1 {
    font-size: var(--fs-md);
    font-weight: 560;
  }

  .bar-count {
    font-size: var(--fs-xs);
    color: var(--muted);
  }

  .search-box {
    position: relative;
    flex: 1 1 200px;
    max-width: 340px;
    display: flex;
    align-items: center;
  }

  .search-icon {
    position: absolute;
    left: 9px;
    display: inline-flex;
    color: var(--muted);
    pointer-events: none;
  }

  .search-box input {
    width: 100%;
    height: 28px;
    min-height: 28px;
    padding: 0 28px 0 28px;
    background: var(--sunken);
    border-color: var(--border);
    font-size: var(--fs-xs);
  }
  .search-box input:hover {
    border-color: var(--border-strong);
  }
  .search-box input:focus {
    background: var(--bg);
    border-color: var(--accent);
  }

  .search-clear {
    position: absolute;
    right: 4px;
    display: grid;
    place-items: center;
    width: 20px;
    height: 20px;
    border-radius: var(--radius-xs);
    color: var(--muted);
  }
  .search-clear:hover {
    background: var(--surface-hover);
    color: var(--text);
  }

  .bar-tools {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-left: auto;
    flex-wrap: wrap;
  }

  .color-seg {
    min-height: 26px;
  }
  .all-btn {
    padding: 0 8px;
    font-size: var(--fs-2xs);
  }
  .swatch-btn {
    width: 24px;
    min-width: 24px;
    padding: 0;
  }

  .cloze-toggle.on {
    background: var(--surface-active);
    border-color: var(--border-hover);
    color: var(--text);
  }

  .export-group {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  /* ---- Restrained Highlight Color Swatches ---- */
  [data-hl="yellow"] {
    --hl-dot: #c99a2e;
    --hl-bar: #c99a2e;
  }
  [data-hl="green"] {
    --hl-dot: #3a9c6e;
    --hl-bar: #3a9c6e;
  }
  [data-hl="blue"] {
    --hl-dot: #5b7fd4;
    --hl-bar: #5b7fd4;
  }
  [data-hl="pink"] {
    --hl-dot: #c46385;
    --hl-bar: #c46385;
  }

  .swatch-dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--hl-dot);
  }

  /* ---- Hairline-Divided Highlight Stream Directly on var(--bg) ---- */
  .stream {
    width: 100%;
    max-width: 820px;
    margin: 0 auto;
    padding: 8px 32px 64px;
  }

  .entries {
    display: flex;
    flex-direction: column;
  }

  .hl-entry {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 20px 0 16px;
    border-bottom: 1px solid var(--border);
  }

  .entry-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
  }

  .entry-meta {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
    min-width: 0;
  }

  .source-link {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    max-width: 100%;
    color: var(--text);
    font-size: var(--fs-sm);
    font-weight: 500;
    text-align: left;
    transition: color var(--t-fast) var(--ease-out);
  }
  .source-link :global(svg) {
    flex: none;
    color: var(--muted);
  }
  .source-link:hover {
    color: var(--accent);
  }

  .meta-item {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    max-width: 160px;
    color: var(--muted);
    font-size: var(--fs-2xs);
  }

  .entry-date {
    flex: none;
    color: var(--muted);
    font-size: var(--fs-2xs);
  }

  .hl-quote {
    margin: 0;
    padding: 2px 0 2px 14px;
    border-left: 2px solid var(--hl-bar);
    color: var(--text);
    font-family: var(--font);
    font-size: var(--fs-md);
    line-height: 1.64;
    letter-spacing: -0.006em;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .hl-note {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    padding: 6px 10px;
    margin-left: 16px;
    border-radius: var(--radius-xs);
    background: var(--raised);
    color: var(--text-soft);
    font-size: var(--fs-sm);
    line-height: 1.5;
    text-align: left;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    transition: background var(--t-fast) var(--ease-out);
  }
  .hl-note :global(svg) {
    flex: none;
    margin-top: 3px;
    color: var(--muted);
  }
  .hl-note:hover {
    background: var(--surface-hover);
  }

  .note-editor {
    display: flex;
    flex-direction: column;
    gap: 8px;
    margin-left: 16px;
  }
  .note-editor textarea {
    min-height: 58px;
    background: var(--bg);
    font-size: var(--fs-sm);
  }
  .note-editor-actions {
    display: flex;
    justify-content: flex-end;
    gap: 6px;
  }

  /* ---- Entry Footer Controls ---- */
  .entry-foot {
    display: flex;
    align-items: center;
    gap: 6px;
    padding-left: 16px;
    flex-wrap: wrap;
  }

  .color-picker {
    display: inline-flex;
    align-items: center;
    gap: 2px;
  }

  .dot-pick {
    width: 20px;
    height: 20px;
    display: grid;
    place-items: center;
    border-radius: var(--radius-xs);
    border: 1px solid transparent;
    transition: background var(--t-fast) var(--ease-out), border-color var(--t-fast) var(--ease-out);
  }
  .dot-pick:hover:not(:disabled) {
    background: var(--surface-hover);
  }
  .dot-pick.on {
    background: var(--sunken);
    border-color: var(--border-strong);
  }

  .foot-sep {
    width: 1px;
    height: 12px;
    background: var(--border);
    margin: 0 2px;
  }

  .cloze-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 22px;
    padding: 0 7px;
    border: 1px solid transparent;
    border-radius: var(--radius-xs);
    background: transparent;
    color: var(--muted);
    font-family: var(--mono);
    font-size: var(--fs-2xs);
    font-weight: 500;
    transition:
      background var(--t-fast) var(--ease-out),
      border-color var(--t-fast) var(--ease-out),
      color var(--t-fast) var(--ease-out);
  }
  .cloze-btn:hover:not(:disabled) {
    background: var(--surface-hover);
    color: var(--text);
  }
  .cloze-btn.on {
    background: var(--surface-active);
    border-color: var(--border-strong);
    color: var(--text);
  }

  .foot-grow {
    flex: 1;
  }

  .remove-btn:hover:not(:disabled) {
    color: var(--danger);
    background: var(--danger-soft);
  }

  /* ---- States ---- */
  .notice {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 12px 0;
    border-bottom: 1px solid var(--border);
    font-size: var(--fs-sm);
  }
  .notice-error {
    color: var(--danger);
  }
  .notice-text {
    flex: 1;
    min-width: 0;
  }

  .skel-entry {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 20px 0;
    border-bottom: 1px solid var(--border);
    animation: pulse 1.5s ease-in-out infinite;
  }
  .sk-meta {
    width: 30%;
    height: 10px;
    border-radius: 2px;
    background: var(--sunken);
  }
  .sk-quote {
    width: 88%;
    height: 12px;
    border-radius: 2px;
    background: var(--sunken);
  }
  .sk-quote.short {
    width: 56%;
  }
  @keyframes pulse {
    50% {
      opacity: 0.45;
    }
  }

  .empty-hint {
    max-width: 44ch;
    color: var(--muted);
    line-height: 1.55;
  }
</style>
