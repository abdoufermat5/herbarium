<script lang="ts">
  import { onMount } from "svelte";
  import { api } from "../lib/api";
  import { confirmAction, confirmState } from "../lib/confirm.svelte";
  import { timeAgo, fmtDateTime } from "../lib/format";
  import { t } from "../lib/i18n.svelte";
  import { app, errorMessage } from "../lib/state.svelte";
  import type { HistoryEntry } from "../lib/types";
  import Icon from "../lib/Icon.svelte";
  import { folderPickerState } from "../lib/folder-picker.svelte";
  import { loadHtmlDiff } from "../lib/lazy";

  let {
    pageId,
    currentHtml,
    onRestore,
    onClose,
  }: {
    pageId: string;
    currentHtml: string;
    /** Restore `at`; resolves true when the reader reloaded the restored page. */
    onRestore: (at: number) => Promise<boolean>;
    onClose: () => void;
  } = $props();

  let versions = $state<HistoryEntry[]>([]);
  let selected = $state<HistoryEntry | null>(null);
  let selectedHtml = $state("");
  let loading = $state(true);
  let listError = $state<string | null>(null);
  let versionError = $state<string | null>(null);
  let restoring = $state(false);

  let closeBtn: HTMLButtonElement | undefined;

  let selectSeq = 0;

  function fmtBytes(bytes: number): string {
    if (bytes < 1024) return `${bytes} B`;
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
    return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
  }

  async function select(v: HistoryEntry | null) {
    const seq = ++selectSeq;
    selected = v;
    versionError = null;
    if (!v) {
      selectedHtml = "";
      return;
    }
    try {
      const result = await api.getHistory(pageId, v.at);
      if (seq !== selectSeq) return;
      selectedHtml = result.html;
    } catch (e) {
      if (seq !== selectSeq) return;
      selectedHtml = "";
      versionError = errorMessage(e);
    }
  }

  async function loadList() {
    loading = true;
    listError = null;
    try {
      const list = await api.listHistory(pageId);
      versions = list;
      const keep = selected && list.some((v) => v.at === selected!.at);
      if (!keep) await select(list[0] ?? null);
    } catch (e) {
      listError = errorMessage(e);
    } finally {
      loading = false;
    }
  }

  async function restore() {
    const chosen = selected;
    if (!chosen || restoring) return;
    const ok = await confirmAction({
      title: t("history.restoreConfirmTitle"),
      message: t("history.restoreConfirmMessage"),
      confirmLabel: t("history.restore"),
    });
    if (!ok) return;
    restoring = true;
    try {
      if (await onRestore(chosen.at)) {
        versions = await api.listHistory(pageId);
        await select(chosen);
      }
    } catch (e) {
      versionError = errorMessage(e);
    } finally {
      restoring = false;
    }
  }

  // Capture phase: the window-level shortcuts run first otherwise, and their
  // Escape would also close the reader or leave Settings.
  function onKeydown(e: KeyboardEvent) {
    if (e.key === "Escape" && !app.paletteOpen && !confirmState.pending && !folderPickerState.pending) {
      e.preventDefault();
      e.stopPropagation();
      onClose();
    }
  }

  onMount(() => {
    closeBtn?.focus();
    void loadList();
  });
</script>

<svelte:window onkeydowncapture={onKeydown} />

<div
  class="overlay"
  role="presentation"
  onmousedown={(e) => e.target === e.currentTarget && onClose()}
>
  <div class="panel" role="dialog" aria-modal="true" aria-label={t("history.title")}>
    <header class="head">
      <div class="head-title">
        <span class="head-icon" aria-hidden="true">
          <Icon name="refresh-cw" size={14} />
        </span>
        <span class="head-name">{t("history.title")}</span>
        {#if !loading && versions.length > 0}
          <span class="badge mono-num">{versions.length}</span>
        {/if}
      </div>
      <div class="head-right">
        <kbd class="kbd">Esc</kbd>
        <button
          bind:this={closeBtn}
          class="btn btn-ghost btn-icon btn-sm"
          onclick={onClose}
          title={t("common.close")}
          aria-label={t("common.close")}
        >
          <Icon name="x" size={14} />
        </button>
      </div>
    </header>

    {#if loading}
      <div class="state"><span class="spinner"></span>{t("history.loading")}</div>
    {:else if listError}
      <div class="state error">{t("history.loadFailed")}: {listError}</div>
    {:else if versions.length === 0}
      <div class="state empty-state">
        <span class="empty-icon"><Icon name="refresh-cw" size={18} /></span>
        <p>{t("history.empty")}</p>
      </div>
    {:else}
      <div class="body">
        <ul class="versions" aria-label={t("history.title")}>
          {#each versions as v, idx (v.at)}
            {@const isActive = selected?.at === v.at}
            <li class="timeline-item" class:last={idx === versions.length - 1}>
              <button
                type="button"
                class="version"
                class:active={isActive}
                aria-pressed={isActive}
                title={fmtDateTime(v.at)}
                onclick={() => select(v)}
              >
                <span class="tl-rail" aria-hidden="true">
                  <span class="tl-dot" class:active={isActive}></span>
                </span>
                <span class="v-content">
                  <span class="v-top">
                    <span class="when">{timeAgo(v.at)}</span>
                    <span class="v-caller" class:agent={v.caller === "agent"}>
                      {v.caller === "agent" ? t("history.agent") : t("history.you")}
                    </span>
                  </span>
                  <span class="v-meta mono-num">
                    <span class="ellipsis">{fmtDateTime(v.at)}</span>
                    <span class="v-size">{fmtBytes(v.bytes)}</span>
                  </span>
                </span>
              </button>
            </li>
          {/each}
        </ul>

        <div class="diff">
          {#if versionError}
            <div class="state error">{t("history.versionFailed")}: {versionError}</div>
          {:else}
            <div class="diff-head">
              <div class="diff-col">
                <span class="diff-pill before">{t("history.version")}</span>
                {#if selected}
                  <span class="diff-ts mono-num">{fmtDateTime(selected.at)}</span>
                  <span class="diff-bytes mono-num">{fmtBytes(selected.bytes)}</span>
                {/if}
              </div>
              <div class="diff-col">
                <span class="diff-pill after">{t("history.current")}</span>
              </div>
            </div>
            {#if selectedHtml}
              {#await loadHtmlDiff() then HtmlDiff}
                <HtmlDiff before={selectedHtml} after={currentHtml} label={t("history.diffLabel")} />
              {/await}
            {/if}
          {/if}
          <footer class="actions">
            {#if selected}
              <span class="action-meta mono-num">
                {selected.caller === "agent" ? t("history.agent") : t("history.you")} · {fmtDateTime(selected.at)}
              </span>
            {/if}
            <button
              class="btn btn-sm btn-primary"
              onclick={restore}
              disabled={restoring || !selected}
            >
              {#if restoring}<span class="spinner"></span>{:else}<Icon name="refresh-cw" size={13} />{/if}
              {restoring ? t("history.restoring") : t("history.restore")}
            </button>
          </footer>
        </div>
      </div>
    {/if}
  </div>
</div>

<style>
  .overlay {
    position: fixed;
    inset: 0;
    z-index: var(--z-palette);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 3.5vh 24px;
    background: var(--scrim);
    animation: fade-in var(--t-fast) var(--ease-out);
  }

  .panel {
    width: 1080px;
    max-width: 100%;
    height: 88vh;
    display: flex;
    flex-direction: column;
    background: var(--raised);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-md);
    box-shadow: var(--shadow-lg);
    overflow: hidden;
    animation: panel-in var(--t-med) var(--ease-out);
  }

  @keyframes panel-in {
    from {
      opacity: 0;
      transform: translateY(6px);
    }
  }

  .head {
    flex: none;
    height: 44px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 0 10px 0 16px;
    background: var(--raised);
    border-bottom: 1px solid var(--border);
  }

  .head-title {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }

  .head-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--muted-strong);
    flex: none;
  }

  .head-name {
    font-size: var(--fs-sm);
    font-weight: 560;
    color: var(--text);
    letter-spacing: -0.015em;
  }

  .head-right {
    display: flex;
    align-items: center;
    gap: 8px;
    flex: none;
  }

  .state {
    flex: 1;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 10px;
    padding: 32px;
    color: var(--muted);
    font-size: var(--fs-sm);
    text-align: center;
  }

  .empty-state {
    flex-direction: column;
    max-width: 400px;
    margin: 0 auto;
    line-height: 1.5;
  }

  .empty-icon {
    display: grid;
    place-items: center;
    color: var(--muted);
    margin-bottom: 2px;
  }

  .state.error {
    color: var(--danger);
  }

  .body {
    flex: 1;
    display: grid;
    grid-template-columns: 260px 1fr;
    min-height: 0;
  }

  .versions {
    list-style: none;
    margin: 0;
    padding: 6px;
    overflow-y: auto;
    border-right: 1px solid var(--border);
    background: var(--bg-shell);
    display: flex;
    flex-direction: column;
    gap: 1px;
  }

  .timeline-item {
    position: relative;
  }

  .timeline-item:not(.last)::after {
    content: "";
    position: absolute;
    left: 14px;
    top: 22px;
    bottom: -10px;
    width: 1px;
    background: var(--border);
    pointer-events: none;
    z-index: 0;
  }

  .version {
    position: relative;
    z-index: 1;
    display: flex;
    align-items: flex-start;
    gap: 10px;
    width: 100%;
    padding: 8px 10px;
    border: none;
    border-radius: var(--radius-xs);
    background: transparent;
    color: var(--text-soft);
    text-align: left;
    cursor: pointer;
    transition:
      background var(--t-fast) var(--ease-out),
      color var(--t-fast) var(--ease-out);
  }

  .version:hover {
    background: var(--surface-hover);
    color: var(--text);
  }

  .version.active {
    background: var(--surface-active);
    color: var(--text);
  }

  .tl-rail {
    flex: none;
    width: 9px;
    padding-top: 5px;
    display: flex;
    justify-content: center;
  }

  .tl-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--border-hover);
    border: 1.5px solid var(--bg-shell);
    transition: background var(--t-fast) var(--ease-out);
  }

  .tl-dot.active {
    background: var(--accent);
    border-color: var(--surface-active);
  }

  .v-content {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .v-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
  }

  .when {
    font-size: var(--fs-xs);
    font-weight: 500;
    color: var(--text);
  }

  .v-caller {
    flex: none;
    color: var(--muted);
    font-size: 11px;
    font-weight: 500;
  }

  .v-caller.agent {
    color: var(--text-soft);
  }

  .v-meta {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
    font-size: 11px;
    color: var(--muted);
  }

  .v-size {
    flex: none;
    color: var(--muted);
  }

  .diff {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    background: var(--bg);
  }

  .diff-head {
    flex: none;
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 12px;
    padding: 7px 14px;
    background: var(--raised);
    border-bottom: 1px solid var(--border);
    font-size: var(--fs-2xs);
    color: var(--muted);
  }

  .diff-col {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }

  .diff-pill {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: var(--fs-2xs);
    font-weight: 500;
    color: var(--text-soft);
  }

  .diff-pill::before {
    content: "";
    width: 6px;
    height: 6px;
    border-radius: 50%;
    flex: none;
  }

  .diff-pill.before::before {
    background: var(--danger);
  }

  .diff-pill.after::before {
    background: var(--ok);
  }

  .diff-ts {
    color: var(--muted-strong);
    font-size: 11px;
  }

  .diff-bytes {
    margin-left: auto;
    color: var(--muted);
    font-size: 11px;
  }

  .actions {
    flex: none;
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 12px;
    padding: 9px 14px;
    background: var(--raised);
    border-top: 1px solid var(--border);
  }

  .action-meta {
    margin-right: auto;
    font-size: var(--fs-xs);
    color: var(--muted);
  }

  @keyframes fade-in {
    from {
      opacity: 0;
    }
  }
</style>
