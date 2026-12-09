<script lang="ts">
  import { onMount } from "svelte";
  import { api } from "../lib/api";
  import { app, errorMessage, openPage, openSettings, toast } from "../lib/state.svelte";
  import { t } from "../lib/i18n.svelte";
  import type { HealthIssue } from "../lib/types";
  import Icon from "../lib/Icon.svelte";
  import { confirmState } from "../lib/confirm.svelte";
  import { folderPickerState } from "../lib/folder-picker.svelte";

  type HealthPage = { id: string; title: string; folder: string | null; issues: HealthIssue[] };
  type LevelFilter = "all" | "error" | "warn" | "info";

  /** Every page that may not work, and why. */
  let pages = $state<HealthPage[] | null>(null);
  let error = $state<string | null>(null);
  let closeBtn: HTMLButtonElement | undefined = $state();
  let filter = $state<LevelFilter>("all");
  let expanded = $state<Record<string, boolean>>({});
  let fixingKey = $state<string | null>(null);

  const counts = $derived.by(() => {
    const c = { error: 0, warn: 0, info: 0 };
    if (!pages) return c;
    for (const p of pages) {
      for (const issue of p.issues) c[issue.level]++;
    }
    return c;
  });

  const filteredPages = $derived.by(() => {
    if (!pages) return [] as HealthPage[];
    if (filter === "all") return pages;
    return pages
      .map((p) => ({ ...p, issues: p.issues.filter((i) => i.level === filter) }))
      .filter((p) => p.issues.length > 0);
  });

  function close() {
    app.healthOpen = false;
  }

  async function open(id: string) {
    close();
    await openPage(id);
  }

  function isExpanded(id: string): boolean {
    if (expanded[id] !== undefined) return expanded[id];
    return (pages?.length ?? 0) <= 6;
  }

  function toggleExpand(id: string) {
    expanded = { ...expanded, [id]: !isExpanded(id) };
  }

  function pageWorstLevel(issues: HealthIssue[]): "error" | "warn" | "info" {
    if (issues.some((i) => i.level === "error")) return "error";
    if (issues.some((i) => i.level === "warn")) return "warn";
    return "info";
  }

  function issueText(issue: HealthIssue): string {
    const items = (issue.items ?? []).slice(0, 4).join(", ") + ((issue.items?.length ?? 0) > 4 ? "…" : "");
    return t(`health.${issue.kind}`, { items, count: issue.items?.length ?? 0 });
  }

  async function refreshHealth() {
    try {
      pages = (await api.vaultHealth()).pages;
      error = null;
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function runFix(pageId: string, issue: HealthIssue) {
    if (!issue.fix || fixingKey) return;
    if (issue.fix === "configure-render") {
      close();
      void openSettings("vault");
      return;
    }
    const key = `${pageId}:${issue.kind}`;
    fixingKey = key;
    try {
      if (issue.fix === "enable-network") {
        await api.setNetwork(pageId, true);
      } else if (issue.fix === "inline-assets") {
        await api.inlineAssets(pageId);
        toast(t("health.inlined"), "success");
      } else if (issue.fix === "vendor-deps") {
        const report = await api.vendorDeps(pageId);
        const copied = report.vendored.length;
        const bundled = report.bundled.length;
        const failed = report.failed.length;
        if (failed === 0) {
          toast(t("health.vendorSuccess", { copied, bundled }), "success");
        } else {
          toast(t("health.vendorPartial", { copied, bundled, failed }), "info");
        }
      }
      await refreshHealth();
    } catch (e) {
      toast(`${t("health.fixFailed")}: ${errorMessage(e)}`, "error");
    } finally {
      fixingKey = null;
    }
  }

  // Capture phase: the window-level shortcuts run first otherwise, and their
  // Escape would also close the reader or leave Settings.
  function onKey(e: KeyboardEvent) {
    if (e.key === "Escape" && !app.paletteOpen && !confirmState.pending && !folderPickerState.pending) {
      e.preventDefault();
      e.stopPropagation();
      close();
    }
  }

  onMount(async () => {
    closeBtn?.focus();
    await refreshHealth();
  });
</script>

<svelte:window onkeydowncapture={onKey} />

<div class="modal-backdrop" role="presentation" onmousedown={(e) => e.target === e.currentTarget && close()}>
  <div class="modal-card health-modal" role="dialog" aria-modal="true" aria-labelledby="health-title">
    <header class="modal-head">
      <div class="head-left">
        <span class="head-icon" aria-hidden="true"><Icon name="circle-check" size={16} /></span>
        <div>
          <h2 id="health-title" class="display">{t("health.dialogTitle")}</h2>
          {#if pages && pages.length > 0}
            <p class="head-sub">{t("health.found", { count: pages.length })}</p>
          {/if}
        </div>
      </div>
      <button bind:this={closeBtn} class="btn btn-ghost btn-icon btn-sm" aria-label={t("common.close")} onclick={close}>
        <Icon name="x" size={15} />
      </button>
    </header>

    {#if pages && pages.length > 0}
      <div class="telemetry-bar">
        <div class="seg" role="group" aria-label={t("health.title")}>
          <button
            type="button"
            class="seg-btn"
            class:active={filter === "all"}
            onclick={() => (filter = "all")}
          >
            <span class="mono-num">{counts.error + counts.warn + counts.info}</span>
          </button>
          <button
            type="button"
            class="seg-btn"
            class:active={filter === "error"}
            disabled={counts.error === 0}
            onclick={() => (filter = "error")}
          >
            <span class="sev-dot error"></span>
            <span class="mono-num">{counts.error}</span>
          </button>
          <button
            type="button"
            class="seg-btn"
            class:active={filter === "warn"}
            disabled={counts.warn === 0}
            onclick={() => (filter = "warn")}
          >
            <span class="sev-dot warn"></span>
            <span class="mono-num">{counts.warn}</span>
          </button>
          <button
            type="button"
            class="seg-btn"
            class:active={filter === "info"}
            disabled={counts.info === 0}
            onclick={() => (filter = "info")}
          >
            <span class="sev-dot info"></span>
            <span class="mono-num">{counts.info}</span>
          </button>
        </div>

        <div class="telemetry-pills">
          {#if counts.error > 0}
            <span class="chip chip-danger mono-num">{counts.error} err</span>
          {/if}
          {#if counts.warn > 0}
            <span class="chip chip-warn mono-num">{counts.warn} warn</span>
          {/if}
          {#if counts.info > 0}
            <span class="chip chip-muted mono-num">{counts.info} info</span>
          {/if}
        </div>
      </div>
    {/if}

    <div class="modal-body">
      {#if error}
        <div class="state-box err">
          <Icon name="info" size={16} />
          <span>{error}</span>
        </div>
      {:else if pages === null}
        <div class="state-box">
          <span class="spinner" aria-hidden="true"></span>
          <span>{t("health.checking")}</span>
        </div>
      {:else if pages.length === 0}
        <div class="ok-box">
          <span class="ok-icon"><Icon name="circle-check" size={22} /></span>
          <strong class="display">{t("health.allGood")}</strong>
        </div>
      {:else}
        <div class="diag-list">
          {#each filteredPages as p (p.id)}
            {@const worst = pageWorstLevel(p.issues)}
            {@const openCard = isExpanded(p.id)}
            <article class="diag-card" data-level={worst}>
              <div class="diag-head">
                <button
                  type="button"
                  class="diag-toggle"
                  aria-expanded={openCard}
                  onclick={() => toggleExpand(p.id)}
                >
                  <span class="chev" class:open={openCard}><Icon name="chevron-right" size={13} /></span>
                  <span class="sev-dot {worst}" aria-hidden="true"></span>
                  <span class="diag-title ellipsis">{p.title}</span>
                  {#if p.folder}
                    <span class="chip chip-muted diag-folder">
                      <Icon name="folder" size={10} />
                      <span class="ellipsis">{p.folder}</span>
                    </span>
                  {/if}
                  <span class="badge mono-num">{p.issues.length}</span>
                </button>
                <button
                  type="button"
                  class="btn btn-ghost btn-xs diag-open"
                  onclick={() => void open(p.id)}
                  title={t("graph.open")}
                >
                  <Icon name="external-link" size={12} />
                </button>
              </div>

              {#if openCard}
                <ul class="issue-list">
                  {#each p.issues as issue (issue.kind)}
                    {@const key = `${p.id}:${issue.kind}`}
                    {@const busy = fixingKey === key}
                    <li class="issue-row">
                      <div class="issue-main">
                        <div class="issue-top">
                          <span
                            class="chip"
                            class:chip-danger={issue.level === "error"}
                            class:chip-warn={issue.level === "warn"}
                            class:chip-muted={issue.level === "info"}
                          >
                            {t(`health.short.${issue.kind}`)}
                          </span>
                          <span class="issue-desc">{issueText(issue)}</span>
                        </div>
                        {#if issue.items && issue.items.length > 0}
                          <div class="affected-items">
                            {#each issue.items.slice(0, 6) as item (item)}
                              <code class="affected-pill">{item}</code>
                            {/each}
                            {#if issue.items.length > 6}
                              <span class="affected-more mono-num">+{issue.items.length - 6}</span>
                            {/if}
                          </div>
                        {/if}
                      </div>

                      {#if issue.fix}
                        <div class="issue-fix">
                          <button
                            type="button"
                            class="btn btn-sm"
                            disabled={fixingKey !== null}
                            onclick={() => void runFix(p.id, issue)}
                          >
                            {#if busy}
                              <span class="spinner" aria-hidden="true"></span>
                            {:else}
                              <Icon name="wrench" size={12} />
                            {/if}
                            {#if issue.fix === "enable-network"}
                              {t("health.enableNetwork")}
                            {:else if issue.fix === "inline-assets"}
                              {t("health.inline")}
                            {:else if issue.fix === "vendor-deps"}
                              {busy ? t("health.savingCopies") : t("health.saveCopies")}
                            {:else}
                              {t("health.configureRender")}
                            {/if}
                          </button>
                        </div>
                      {/if}
                    </li>
                  {/each}
                </ul>
              {/if}
            </article>
          {/each}
        </div>
      {/if}
    </div>
  </div>
</div>

<style>
  .health-modal {
    width: min(680px, 100%);
    max-height: min(84vh, 740px);
  }
  .modal-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 14px 18px;
    border-bottom: 1px solid var(--border);
  }
  .head-left {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
  }
  .head-icon {
    flex: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--muted-strong);
  }
  h2 {
    font-size: var(--fs-md);
  }
  .head-sub {
    font-size: var(--fs-xs);
    color: var(--muted);
    margin-top: 1px;
  }

  .telemetry-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
    padding: 8px 18px;
    background: var(--bg);
    border-bottom: 1px solid var(--border);
  }
  .telemetry-bar .seg-btn {
    gap: 5px;
    padding: 0 9px;
  }
  .telemetry-bar .seg-btn:disabled {
    opacity: 0.35;
  }
  .telemetry-pills {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }
  .sev-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    flex: none;
  }
  .sev-dot.error {
    background: var(--danger);
  }
  .sev-dot.warn {
    background: var(--warn);
  }
  .sev-dot.info {
    background: var(--muted);
  }

  .modal-body {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    background: var(--bg);
  }

  .state-box {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 10px;
    padding: 44px 18px;
    color: var(--muted);
    font-size: var(--fs-sm);
  }
  .state-box.err {
    color: var(--danger);
  }
  .ok-box {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 8px;
    padding: 48px 18px;
    text-align: center;
  }
  .ok-icon {
    display: grid;
    place-items: center;
    width: 38px;
    height: 38px;
    border-radius: var(--radius);
    background: var(--ok-soft);
    border: 1px solid var(--ok-border);
    color: var(--ok);
  }
  .ok-box strong {
    font-size: var(--fs-md);
  }

  .diag-list {
    display: flex;
    flex-direction: column;
  }
  .diag-card {
    border-bottom: 1px solid var(--border);
    background: var(--bg);
  }
  .diag-card:last-child {
    border-bottom: 0;
  }
  .diag-head {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 8px 12px 8px 16px;
    transition: background var(--t-fast) var(--ease-out);
  }
  .diag-head:hover {
    background: var(--surface-hover);
  }
  .diag-toggle {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 2px 0;
    text-align: left;
    color: var(--text);
  }
  .chev {
    flex: none;
    display: inline-flex;
    color: var(--muted);
    transition: transform var(--t-fast) var(--ease-out);
  }
  .chev.open {
    transform: rotate(90deg);
  }
  .diag-title {
    font-size: var(--fs-sm);
    font-weight: 500;
    min-width: 0;
  }
  .diag-folder {
    max-width: 160px;
    font-size: var(--fs-2xs);
  }
  .diag-open {
    flex: none;
    color: var(--muted);
  }
  .diag-open:hover {
    color: var(--text);
  }

  .issue-list {
    list-style: none;
    margin: 0;
    padding: 0;
    border-top: 1px solid var(--border-subtle);
  }
  .issue-row {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 12px;
    padding: 10px 18px 10px 36px;
  }
  .issue-row + .issue-row {
    border-top: 1px solid var(--border-subtle);
  }
  .issue-main {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .issue-top {
    display: flex;
    align-items: baseline;
    gap: 8px;
    flex-wrap: wrap;
  }
  .issue-desc {
    font-size: var(--fs-xs);
    color: var(--text-soft);
    line-height: 1.45;
  }
  .affected-items {
    display: flex;
    flex-wrap: wrap;
    gap: 5px;
    align-items: center;
  }
  .affected-pill {
    max-width: 240px;
    padding: 1px 6px;
    border-radius: var(--radius-xs);
    background: var(--sunken);
    border: 1px solid var(--border);
    color: var(--muted-strong);
    font-size: var(--fs-2xs);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .affected-more {
    font-size: var(--fs-2xs);
    color: var(--muted);
  }
  .issue-fix {
    flex: none;
    display: flex;
    align-items: center;
  }
</style>
