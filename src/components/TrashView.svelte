<script lang="ts">
  import { onMount } from "svelte";
  import { slide, fade } from "svelte/transition";
  import { flip } from "svelte/animate";
  import { cubicOut } from "svelte/easing";
  import { api } from "../lib/api";
  import { toast, errorMessage } from "../lib/state.svelte";
  import { confirmAction } from "../lib/confirm.svelte";
  import type { TrashEntry } from "../lib/types";
  import { t } from "../lib/i18n.svelte";
  import { timeAgo, plural } from "../lib/format";
  import { reveal } from "../lib/reveal";
  import Icon from "../lib/Icon.svelte";

  let entries = $state<TrashEntry[]>([]);
  let loading = $state(true);
  let loadError = $state("");
  let busyId = $state<string | null>(null);
  let emptying = $state(false);

  const titleOf = (e: TrashEntry) => e.title || t("common.untitled");
  const folderOf = (e: TrashEntry) => e.folder ?? t("confirm.vaultRoot");

  async function load() {
    loading = true;
    loadError = "";
    try {
      entries = await api.listTrash();
    } catch (e) {
      loadError = errorMessage(e);
    } finally {
      loading = false;
    }
  }

  onMount(() => void load());

  /** Restore one page to its original folder (or the vault root); the page event updates the library. */
  async function restore(entry: TrashEntry) {
    if (busyId) return;
    busyId = entry.id;
    try {
      await api.restorePage(entry.id);
      entries = entries.filter((e) => e.id !== entry.id);
      toast(t("trash.restored", { title: titleOf(entry) }), "success");
    } catch (e) {
      console.error(e);
      toast(t("trash.restoreFailed", { title: titleOf(entry), detail: errorMessage(e) }), "error");
    } finally {
      busyId = null;
    }
  }

  /** Permanently delete one trashed page, after a destructive confirmation. */
  async function purge(entry: TrashEntry) {
    if (busyId) return;
    const confirmed = await confirmAction({
      title: t("trash.purgeConfirm", { count: 1 }),
      message: t("trash.purgeMessage"),
      confirmLabel: t("trash.purge"),
      danger: true,
      subject: { icon: "trash-2", label: titleOf(entry), meta: folderOf(entry) },
    });
    if (!confirmed) return;
    busyId = entry.id;
    try {
      await api.purgePages(entry.id);
      entries = entries.filter((e) => e.id !== entry.id);
      toast(t("trash.purged", { count: 1 }), "success");
    } catch (e) {
      console.error(e);
      toast(t("trash.purgeFailed", { detail: errorMessage(e) }), "error");
    } finally {
      busyId = null;
    }
  }

  /** Delete every trashed page at once, after a destructive confirmation. */
  async function emptyTrash() {
    if (emptying || entries.length === 0) return;
    const confirmed = await confirmAction({
      title: t("trash.emptyConfirmTitle"),
      message: t("trash.emptyMessage", { count: entries.length }),
      confirmLabel: t("trash.emptyAction"),
      danger: true,
    });
    if (!confirmed) return;
    emptying = true;
    try {
      const { removed } = await api.purgePages();
      entries = [];
      toast(t("trash.emptied", { count: removed }), "success");
    } catch (e) {
      console.error(e);
      toast(t("trash.purgeFailed", { detail: errorMessage(e) }), "error");
    } finally {
      emptying = false;
    }
  }
</script>

<section class="view-shell" aria-label={t("trash.title")}>
  <header class="view-bar">
    <div class="bar-left">
      <span class="bar-icon" aria-hidden="true"><Icon name="trash-2" size={15} /></span>
      <h1 class="display bar-title">{t("trash.title")}</h1>
      {#if !loading && !loadError}
        <span class="badge mono-num">{plural(entries.length, "page")}</span>
      {/if}
    </div>
    <div class="bar-right">
      {#if !loading && !loadError && entries.length > 0}
        <button class="btn btn-danger btn-sm" disabled={emptying || busyId !== null} onclick={emptyTrash}>
          <Icon name="trash-2" size={13} />
          {emptying ? t("trash.emptying") : t("trash.emptyAction")}
        </button>
      {/if}
    </div>
  </header>

  <div class="view-scroll">
    <div class="view-container trash-container">
      {#if loading}
        <div class="empty">
          <span class="spinner" aria-hidden="true"></span>
          <span>{t("trash.loading")}</span>
        </div>
      {:else if loadError}
        <div class="empty">
          <span class="empty-icon danger-icon"><Icon name="trash-2" size={20} /></span>
          <strong>{t("trash.loadFailed")}</strong>
          <span class="error-text">{loadError}</span>
          <button class="btn btn-sm" onclick={() => void load()}>{t("trash.retry")}</button>
        </div>
      {:else if entries.length === 0}
        <div class="empty">
          <span class="empty-icon"><Icon name="trash-2" size={20} /></span>
          <strong>{t("trash.empty")}</strong>
          <span class="empty-hint">{t("trash.emptyHint")}</span>
        </div>
      {:else}
        <p class="sub">{t("trash.sub")}</p>
        <ul class="rows">
          {#each entries as entry (entry.id)}
            <li
              class="entry"
              use:reveal
              animate:flip={{ duration: 180, easing: cubicOut }}
              out:slide={{ duration: 180, easing: cubicOut }}
            >
              <div class="row" out:fade={{ duration: 140 }}>
                <span class="row-icon" aria-hidden="true"><Icon name="file-text" size={14} /></span>
                <div class="body">
                  <span class="title ellipsis">{titleOf(entry)}</span>
                  <div class="meta">
                    <span class="loc" title={folderOf(entry)}>
                      <Icon name="folder" size={11} />
                      <span class="ellipsis">{folderOf(entry)}</span>
                    </span>
                    <span class="meta-sep" aria-hidden="true">·</span>
                    <span class="when mono-num">{t("trash.deleted", { when: timeAgo(entry.deletedAt) })}</span>
                  </div>
                </div>
                <div class="actions">
                  <button
                    class="btn btn-sm"
                    disabled={busyId !== null || emptying}
                    onclick={() => restore(entry)}
                  >
                    <Icon name="refresh-cw" size={12} />
                    {busyId === entry.id ? t("trash.restoring") : t("trash.restore")}
                  </button>
                  <button
                    class="btn btn-ghost btn-sm btn-purge"
                    disabled={busyId !== null || emptying}
                    onclick={() => purge(entry)}
                  >
                    <Icon name="trash-2" size={12} />
                    {t("trash.purge")}
                  </button>
                </div>
              </div>
            </li>
          {/each}
        </ul>
      {/if}
    </div>
  </div>
</section>

<style>
  .bar-left {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }
  .bar-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--muted);
    flex: none;
  }
  .bar-title {
    font-size: var(--fs-md);
  }
  .bar-right {
    margin-left: auto;
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .trash-container {
    max-width: 820px;
    display: flex;
    flex-direction: column;
    gap: 16px;
    container: trash / inline-size;
  }
  .sub {
    color: var(--muted);
    font-size: var(--fs-sm);
  }
  .empty-hint {
    max-width: 380px;
    line-height: 1.5;
  }
  .danger-icon {
    color: var(--danger);
    border-color: var(--danger-border);
    background: var(--danger-soft);
  }
  .error-text {
    max-width: 460px;
    color: var(--danger);
    font-size: var(--fs-xs);
    overflow-wrap: anywhere;
  }

  .rows {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    border-top: 1px solid var(--border);
    border-bottom: 1px solid var(--border);
  }
  .entry {
    overflow: hidden;
  }
  .entry + .entry {
    border-top: 1px solid var(--border-subtle);
  }
  .row {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 12px 8px;
    transition: background var(--t-fast) var(--ease-out);
  }
  .row:hover {
    background: var(--surface-hover);
  }
  .row-icon {
    flex: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--muted);
  }
  .body {
    min-width: 0;
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: 3px;
  }
  .title {
    font-size: var(--fs-sm);
    font-weight: 500;
    color: var(--text);
  }
  .meta {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
    color: var(--muted);
    font-size: var(--fs-2xs);
  }
  .loc {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    max-width: 240px;
    color: var(--muted);
  }
  .loc :global(svg) {
    flex: none;
  }
  .meta-sep {
    opacity: 0.5;
  }
  .when {
    color: var(--muted);
  }
  .actions {
    flex: none;
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .btn-purge {
    color: var(--muted);
  }
  .btn-purge:hover:not(:disabled),
  .btn-purge:focus-visible:not(:disabled) {
    color: var(--danger);
    background: var(--danger-soft);
    border-color: var(--danger-border);
  }

  @container trash (max-width: 560px) {
    .row {
      flex-wrap: wrap;
      align-items: flex-start;
    }
    .actions {
      width: 100%;
      padding-left: 26px;
    }
  }
</style>
