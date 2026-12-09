<script lang="ts">
  import { onMount } from "svelte";
  import { api } from "../lib/api";
  import { fmtDateTime, timeAgo } from "../lib/format";
  import { t } from "../lib/i18n.svelte";
  import { app, errorMessage } from "../lib/state.svelte";
  import type { ProposalSummary } from "../lib/types";
  import Icon from "../lib/Icon.svelte";
  import { confirmState } from "../lib/confirm.svelte";
  import { folderPickerState } from "../lib/folder-picker.svelte";
  import { loadHtmlDiff } from "../lib/lazy";

  let {
    pageId,
    currentHtml,
    onAccept,
    onReject,
    onClose,
  }: {
    pageId: string;
    currentHtml: string;
    /** Apply the proposal; resolves true when it was applied. */
    onAccept: () => Promise<boolean>;
    /** Discard the proposal; resolves true when it was discarded. */
    onReject: () => Promise<boolean>;
    onClose: () => void;
  } = $props();

  let proposal = $state<ProposalSummary | null>(null);
  let proposedHtml = $state("");
  let loading = $state(true);
  let loadError = $state<string | null>(null);
  let working = $state(false);
  let closeBtn: HTMLButtonElement | undefined;

  function fmtBytes(bytes: number): string {
    if (bytes < 1024) return `${bytes} B`;
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
    return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
  }

  async function load() {
    loading = true;
    loadError = null;
    try {
      const result = await api.getProposal(pageId);
      proposal = result.proposal;
      proposedHtml = result.html;
    } catch (e) {
      loadError = errorMessage(e);
    } finally {
      loading = false;
    }
  }

  async function run(action: () => Promise<boolean>) {
    if (working) return;
    working = true;
    try {
      if (await action()) onClose();
    } finally {
      working = false;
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
    void load();
  });
</script>

<svelte:window onkeydowncapture={onKeydown} />

<div
  class="overlay"
  role="presentation"
  onmousedown={(e) => e.target === e.currentTarget && onClose()}
>
  <div
    class="panel"
    role="dialog"
    aria-modal="true"
    aria-label={proposal?.source === "remix" ? t("proposal.titleRemix") : t("proposal.title")}
  >
    <header class="head">
      <div class="head-title">
        <span class="head-icon" aria-hidden="true">
          {#if proposal?.source === "remix"}
            <Icon name="sparkle" size={14} />
          {:else}
            <Icon name="file-text" size={14} />
          {/if}
        </span>
        <span class="head-name">
          {proposal?.source === "remix" ? t("proposal.titleRemix") : t("proposal.title")}
        </span>
        {#if proposal}
          <span class="head-size mono-num">{fmtBytes(proposal.bytes)}</span>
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
      <div class="state"><span class="spinner"></span>{t("proposal.loading")}</div>
    {:else if loadError || !proposal}
      <div class="state error">{t("proposal.loadFailed")}: {loadError}</div>
    {:else}
      <div class="summary-bar">
        <span class="summary-text" title={fmtDateTime(proposal.at)}>
          {t(proposal.source === "remix" ? "proposal.summaryRemix" : "proposal.summary", { when: timeAgo(proposal.at) })}
        </span>
        <span class="summary-ts mono-num">{fmtDateTime(proposal.at)}</span>
      </div>

      {#if proposal.stale}
        <div class="stale-banner" role="alert">
          <Icon name="info" size={14} />
          <span>{t("proposal.stale")}</span>
        </div>
      {/if}

      <div class="diff-head">
        <div class="diff-col">
          <span class="diff-pill before">{t("history.current")}</span>
        </div>
        <div class="diff-col">
          <span class="diff-pill after">{t("proposal.proposed")}</span>
        </div>
      </div>

      <div class="diff-wrap">
        {#await loadHtmlDiff() then HtmlDiff}
          <HtmlDiff before={currentHtml} after={proposedHtml} label={t("proposal.diffLabel")} />
        {/await}
      </div>

      <footer class="actions">
        <span class="hint">{t("proposal.historyHint")}</span>
        <button class="btn btn-sm" onclick={() => run(onReject)} disabled={working}>
          <Icon name="x" size={13} />
          {t("proposal.reject")}
        </button>
        <button class="btn btn-sm btn-primary" onclick={() => run(onAccept)} disabled={working}>
          {#if working}<span class="spinner"></span>{:else}<Icon name="check" size={13} />{/if}
          {working ? t("proposal.applying") : t("proposal.accept")}
        </button>
      </footer>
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

  @keyframes fade-in {
    from {
      opacity: 0;
    }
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

  .head-size {
    font-size: 11px;
    color: var(--muted);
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
  }

  .state.error {
    color: var(--danger);
  }

  .summary-bar {
    flex: none;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 7px 16px;
    background: var(--bg);
    border-bottom: 1px solid var(--border);
    font-size: var(--fs-xs);
    color: var(--text-soft);
  }

  .summary-ts {
    color: var(--muted);
    font-size: 11px;
  }

  .stale-banner {
    flex: none;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 7px 16px;
    background: var(--warn-soft);
    border-bottom: 1px solid var(--warn-border);
    color: var(--warn);
    font-size: var(--fs-xs);
    font-weight: 500;
  }

  .diff-head {
    flex: none;
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 12px;
    padding: 7px 14px;
    background: var(--raised);
    border-bottom: 1px solid var(--border);
  }

  .diff-col {
    display: flex;
    align-items: center;
    gap: 8px;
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

  .diff-wrap {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    background: var(--bg);
  }

  .actions {
    flex: none;
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 8px;
    padding: 9px 14px;
    background: var(--raised);
    border-top: 1px solid var(--border);
  }

  .hint {
    flex: 1;
    font-size: var(--fs-xs);
    color: var(--muted);
  }
</style>
