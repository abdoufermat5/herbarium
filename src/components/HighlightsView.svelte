<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import { api } from "../lib/api";
  import { formatAnkiTsv, formatHighlightsMarkdown, saveTextFile } from "../lib/exports";
  import { fmtDate } from "../lib/format";
  import { t } from "../lib/i18n.svelte";
  import Icon from "../lib/Icon.svelte";
  import Illustration from "../lib/Illustration.svelte";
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

  async function removeItem(item: VaultHighlight) {
    const key = itemKey(item);
    if (busyKeys.has(key)) return;
    setBusy(key, true);
    try {
      await api.removeHighlight(item.pageId, item.highlight.id);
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

<div class="pane">
  <div class="inner">
    <header class="head">
      <div class="head-text">
        <span class="eyebrow">{t("highlights.eyebrow")}</span>
        <div class="title-row">
          <h1 class="display">{t("highlights.title")}</h1>
          {#if loaded}
            <span class="count-pill">{t("highlights.count", { count: filtered.length })}</span>
          {/if}
        </div>
      </div>
      <div class="head-actions">
        <button
          type="button"
          class="btn btn-sm"
          disabled={filtered.length === 0}
          onclick={exportMarkdown}
        >
          <Icon name="download-simple" size={14} />
          {t("highlights.exportMd")}
        </button>
        <button
          type="button"
          class="btn btn-sm"
          disabled={filtered.length === 0}
          onclick={exportAnki}
        >
          <Icon name="download-simple" size={14} />
          {t("highlights.exportAnki")}
        </button>
      </div>
    </header>

    <div class="toolbar">
      <div class="search-box">
        <span class="search-icon" aria-hidden="true"><Icon name="search" size={14} /></span>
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
            <Icon name="x" size={12} />
          </button>
        {/if}
      </div>

      <div class="filters">
        <div class="color-group" role="group" aria-label={t("highlights.allColors")}>
          <button
            type="button"
            class="pill"
            class:on={colorFilter === null}
            aria-pressed={colorFilter === null}
            onclick={() => (colorFilter = null)}
          >
            {t("highlights.allColors")}
          </button>
          {#each HIGHLIGHT_COLORS as c (c)}
            <button
              type="button"
              class="swatch-pill"
              data-hl={c}
              class:on={colorFilter === c}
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
          class="pill cloze-filter"
          class:on={clozeOnly}
          aria-pressed={clozeOnly}
          onclick={() => (clozeOnly = !clozeOnly)}
        >
          <Icon name="eye-slash" size={13} />
          {t("highlights.clozeOnly")}
        </button>
      </div>
    </div>

    {#if loadError}
      <div class="notice notice-error" role="alert">
        <span>{loadError}</span>
        <button type="button" class="btn btn-sm" onclick={() => void load()}>{t("boot.retry")}</button>
      </div>
    {:else if !loaded}
      <div class="cards" aria-busy="true">
        {#each [0, 1, 2] as i (i)}
          <div class="skel-card" aria-hidden="true"></div>
        {/each}
      </div>
    {:else if items.length === 0}
      <div class="empty-state">
        <Illustration name="sprouting-book" />
        <h2 class="empty-title">{t("highlights.emptyTitle")}</h2>
        <p class="empty-hint">{t("highlights.emptyHint")}</p>
      </div>
    {:else if filtered.length === 0}
      <div class="empty-state">
        <Illustration name="magnifier-leaf" />
        <p class="empty-hint">{t("highlights.noMatches")}</p>
        {#if hasActiveFilters}
          <button type="button" class="btn btn-sm" onclick={clearFilters}>{t("common.clear")}</button>
        {/if}
      </div>
    {:else}
      <div class="cards">
        {#each filtered as item (itemKey(item))}
          {@const key = itemKey(item)}
          {@const busy = busyKeys.has(key)}
          <article class="hl-card" data-hl={item.highlight.color}>
            <div class="card-accent" aria-hidden="true"></div>
            <div class="card-body">
              <div class="card-head">
                <div class="card-meta">
                  <button
                    type="button"
                    class="page-title"
                    onclick={() => void openPage(item.pageId)}
                  >
                    <Icon name="file-text" size={13} />
                    <span class="ellipsis">{item.pageTitle || t("common.untitled")}</span>
                  </button>
                  {#if item.folder}
                    <span class="meta-chip folder-chip">
                      <Icon name="folder" size={11} />
                      <span class="ellipsis">{item.folder}</span>
                    </span>
                  {/if}
                  {#each item.tags as tag (tag)}
                    <span class="meta-chip tag-chip">
                      <Icon name="hash" size={10} />
                      {tag}
                    </span>
                  {/each}
                </div>
                {#if item.highlight.at}
                  <span class="card-date">{fmtDate(item.highlight.at)}</span>
                {/if}
              </div>

              <blockquote class="hl-quote">“{item.highlight.quote}”</blockquote>

              {#if item.highlight.note?.trim()}
                <p class="hl-note">{item.highlight.note.trim()}</p>
              {/if}

              <footer class="card-foot">
                <button
                  type="button"
                  class="cloze-pill"
                  class:on={!!item.highlight.recall}
                  aria-pressed={!!item.highlight.recall}
                  title={item.highlight.recall ? t("read.hl.clozeOn") : t("read.hl.clozeOff")}
                  disabled={busy}
                  onclick={() => void toggleCloze(item)}
                >
                  <Icon name="eye-slash" size={12} />
                  {t("read.hl.cloze")}
                </button>

                <span class="foot-grow"></span>

                <button
                  type="button"
                  class="btn btn-xs btn-ghost"
                  onclick={() => void openPage(item.pageId)}
                >
                  <Icon name="external-link" size={12} />
                  {t("highlights.openPage")}
                </button>
                <button
                  type="button"
                  class="btn btn-xs btn-ghost remove-btn"
                  aria-label={t("common.delete")}
                  title={t("common.delete")}
                  disabled={busy}
                  onclick={() => void removeItem(item)}
                >
                  <Icon name="trash-2" size={12} />
                </button>
              </footer>
            </div>
          </article>
        {/each}
      </div>
    {/if}
  </div>
</div>

<style>
  .pane {
    height: 100%;
    overflow-y: auto;
  }

  .inner {
    max-width: var(--content-w);
    margin: 0 auto;
    padding: 48px 40px 72px;
    display: flex;
    flex-direction: column;
    gap: 22px;
  }

  .head {
    display: flex;
    align-items: flex-end;
    justify-content: space-between;
    gap: 20px;
    flex-wrap: wrap;
  }

  .head-text {
    display: flex;
    flex-direction: column;
    gap: 8px;
    min-width: 0;
  }

  .title-row {
    display: flex;
    align-items: baseline;
    gap: 12px;
    flex-wrap: wrap;
  }

  h1 {
    font-size: var(--fs-3xl);
  }

  .count-pill {
    display: inline-flex;
    align-items: center;
    padding: 2px 10px;
    border-radius: 9999px;
    background: var(--sunken);
    color: var(--muted);
    font-family: var(--mono);
    font-variation-settings: var(--font-mono-settings);
    font-size: var(--fs-xs);
    font-variant-numeric: tabular-nums;
  }

  .head-actions {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  /* ---------------------------------------------------------------- toolbar */

  .toolbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
    padding-bottom: 16px;
    border-bottom: 1px solid var(--border);
  }

  .search-box {
    position: relative;
    flex: 1 1 240px;
    max-width: 420px;
    display: flex;
    align-items: center;
  }

  .search-icon {
    position: absolute;
    left: 10px;
    display: inline-flex;
    color: var(--muted);
    pointer-events: none;
  }

  .search-box input {
    width: 100%;
    height: 32px;
    padding: 0 30px 0 32px;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-sm);
    background: var(--surface);
    color: var(--text);
    font-size: var(--fs-sm);
  }

  .search-box input:focus {
    outline: none;
    border-color: var(--border-input-hover);
    box-shadow: 0 0 0 3px var(--accent-ring);
  }

  .search-clear {
    position: absolute;
    right: 6px;
    display: grid;
    place-items: center;
    width: 20px;
    height: 20px;
    border: none;
    border-radius: var(--radius-xs);
    background: transparent;
    color: var(--muted);
    cursor: pointer;
  }

  .search-clear:hover {
    background: var(--sunken);
    color: var(--text);
  }

  .filters {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
  }

  .color-group {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px;
    border: 1px solid var(--border);
    border-radius: 9999px;
    background: var(--raised);
  }

  .pill {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 28px;
    padding: 0 11px;
    border: 1px solid var(--border-strong);
    border-radius: 9999px;
    background: var(--surface);
    color: var(--text-soft);
    font-size: var(--fs-xs);
    font-weight: 500;
    cursor: pointer;
    transition:
      background var(--t-fast) var(--ease-out),
      border-color var(--t-fast) var(--ease-out),
      color var(--t-fast) var(--ease-out);
  }

  .color-group .pill {
    height: 26px;
    border-color: transparent;
    background: transparent;
  }

  .pill:hover {
    color: var(--text);
    background: var(--sunken);
  }

  .pill.on {
    border-color: var(--leaf);
    background: var(--leaf-soft);
    color: var(--leaf);
  }

  .color-group .pill.on {
    background: var(--surface);
    border-color: var(--border-strong);
    color: var(--text);
    box-shadow: var(--shadow-sm);
  }

  [data-hl="yellow"] {
    --hl-dot: rgba(250, 204, 21, 0.85);
    --hl-bar: #eab308;
    --hl-wash: rgba(250, 204, 21, 0.12);
  }
  [data-hl="green"] {
    --hl-dot: rgba(74, 222, 128, 0.8);
    --hl-bar: #22c55e;
    --hl-wash: rgba(74, 222, 128, 0.12);
  }
  [data-hl="blue"] {
    --hl-dot: rgba(96, 165, 250, 0.85);
    --hl-bar: #3b82f6;
    --hl-wash: rgba(96, 165, 250, 0.12);
  }
  [data-hl="pink"] {
    --hl-dot: rgba(244, 114, 182, 0.85);
    --hl-bar: #ec4899;
    --hl-wash: rgba(244, 114, 182, 0.12);
  }

  .swatch-pill {
    display: grid;
    place-items: center;
    width: 26px;
    height: 26px;
    padding: 0;
    border: 1px solid transparent;
    border-radius: 9999px;
    background: transparent;
    cursor: pointer;
    transition:
      background var(--t-fast) var(--ease-out),
      border-color var(--t-fast) var(--ease-out);
  }

  .swatch-pill:hover {
    background: var(--sunken);
  }

  .swatch-pill.on {
    background: var(--surface);
    border-color: var(--border-strong);
    box-shadow: var(--shadow-sm);
  }

  .swatch-dot {
    width: 12px;
    height: 12px;
    border-radius: 50%;
    background: var(--hl-dot);
    border: 1px solid rgba(0, 0, 0, 0.12);
  }

  .swatch-pill.on .swatch-dot {
    box-shadow: 0 0 0 2px var(--surface), 0 0 0 3.5px var(--text);
  }

  /* ------------------------------------------------------------------ cards */

  .cards {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .hl-card {
    display: flex;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface);
    overflow: hidden;
    box-shadow: var(--shadow-sm);
    transition:
      border-color var(--t-fast) var(--ease-out),
      box-shadow var(--t-fast) var(--ease-out);
  }

  .hl-card:hover {
    border-color: var(--border-hover);
    box-shadow: var(--shadow);
  }

  .card-accent {
    flex: none;
    width: 4px;
    background: var(--hl-bar);
  }

  .card-body {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 14px 16px 12px;
  }

  .card-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
  }

  .card-meta {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
    min-width: 0;
  }

  .page-title {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    max-width: 100%;
    padding: 0;
    border: none;
    background: transparent;
    color: var(--text);
    font-size: var(--fs-sm);
    font-weight: 600;
    text-align: left;
    cursor: pointer;
  }

  .page-title:hover {
    color: var(--leaf);
    text-decoration: underline;
    text-underline-offset: 2px;
  }

  .meta-chip {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    max-width: 180px;
    padding: 1px 7px;
    border-radius: 9999px;
    background: var(--raised);
    color: var(--muted);
    font-size: var(--fs-2xs);
    line-height: 1.6;
  }

  .tag-chip {
    background: var(--sunken);
    color: var(--text-soft);
  }

  .card-date {
    flex: none;
    color: var(--muted);
    font-size: var(--fs-2xs);
    font-variant-numeric: tabular-nums;
  }

  .hl-quote {
    margin: 0;
    padding: 8px 12px;
    border-radius: var(--radius-sm);
    background: var(--hl-wash);
    color: var(--text);
    font-family: var(--font-display);
    font-variation-settings: var(--font-display-settings);
    font-size: calc(var(--fs-md) * var(--display-size-adjust));
    line-height: 1.55;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .hl-note {
    margin: 0;
    padding-left: 2px;
    color: var(--text-soft);
    font-size: var(--fs-sm);
    line-height: 1.5;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .card-foot {
    display: flex;
    align-items: center;
    gap: 6px;
    padding-top: 4px;
    border-top: 1px solid var(--border);
  }

  .foot-grow {
    flex: 1;
  }

  .cloze-pill {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 24px;
    padding: 0 9px;
    border: 1px solid var(--border);
    border-radius: 9999px;
    background: transparent;
    color: var(--muted);
    font-size: var(--fs-2xs);
    font-weight: 500;
    cursor: pointer;
    transition:
      background var(--t-fast) var(--ease-out),
      border-color var(--t-fast) var(--ease-out),
      color var(--t-fast) var(--ease-out);
  }

  .cloze-pill:hover:not(:disabled) {
    background: var(--sunken);
    color: var(--text);
  }

  .cloze-pill.on {
    border-color: var(--leaf);
    background: var(--leaf-soft);
    color: var(--leaf);
  }

  .remove-btn:hover:not(:disabled) {
    color: var(--danger);
    background: var(--danger-soft);
  }

  /* --------------------------------------------------- states & skeletons */

  .notice {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 10px 14px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    font-size: var(--fs-sm);
  }

  .notice-error {
    border-color: var(--danger-border);
    background: var(--danger-soft);
    color: var(--danger);
  }

  .skel-card {
    height: 128px;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--raised);
    opacity: 0.6;
  }

  .empty-state {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 10px;
    padding: 56px 24px;
    text-align: center;
  }

  .empty-title {
    margin: 0;
    font-family: var(--font-display);
    font-variation-settings: var(--font-display-settings);
    font-size: calc(var(--fs-lg) * var(--display-size-adjust));
    font-weight: 500;
    color: var(--text);
  }

  .empty-hint {
    margin: 0;
    max-width: 420px;
    color: var(--muted);
    font-size: var(--fs-sm);
    line-height: 1.5;
  }

  @media (max-width: 720px) {
    .inner {
      padding: 28px 20px 56px;
    }
  }
</style>
