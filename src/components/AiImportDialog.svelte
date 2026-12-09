<script lang="ts">
  import { onMount } from "svelte";
  import { open } from "@tauri-apps/plugin-dialog";
  import { api } from "../lib/api";
  import { app, errorMessage, reloadPages, toast } from "../lib/state.svelte";
  import { fmtDate } from "../lib/format";
  import { t } from "../lib/i18n.svelte";
  import type { AiExportListing } from "../lib/types";
  import Icon from "../lib/Icon.svelte";
  import { confirmState } from "../lib/confirm.svelte";
  import { folderPickerState } from "../lib/folder-picker.svelte";

  type Step = "pick" | "scanning" | "choose" | "importing";

  let step = $state<Step>("pick");
  let listing = $state<AiExportListing | null>(null);
  let selected = $state<Set<string>>(new Set());
  let filter = $state("");
  let folder = $state("Imported");
  let error = $state("");
  let closeBtn: HTMLButtonElement | undefined = $state();

  const fresh = $derived(listing?.candidates.filter((c) => !c.alreadyImported) ?? []);
  const shown = $derived.by(() => {
    const q = filter.trim().toLowerCase();
    const all = listing?.candidates ?? [];
    if (!q) return all;
    return all.filter(
      (c) =>
        c.title.toLowerCase().includes(q) ||
        c.conversation.toLowerCase().includes(q) ||
        c.prompt.toLowerCase().includes(q),
    );
  });
  const allShownSelected = $derived(
    shown.some((c) => !c.alreadyImported) && shown.every((c) => c.alreadyImported || selected.has(c.key)),
  );

  function close() {
    if (step === "scanning" || step === "importing") return;
    app.aiImportOpen = false;
  }

  async function pickFile() {
    error = "";
    const path = await open({
      title: t("aiImport.pickTitle"),
      filters: [{ name: t("aiImport.filterName"), extensions: ["zip", "json"] }],
    });
    if (typeof path !== "string") return;
    step = "scanning";
    try {
      listing = await api.scanAiExport(path);
      selected = new Set(listing.candidates.filter((c) => !c.alreadyImported).map((c) => c.key));
      step = "choose";
    } catch (e) {
      error = errorMessage(e);
      step = "pick";
    }
  }

  function toggle(key: string) {
    const next = new Set(selected);
    if (next.has(key)) next.delete(key);
    else next.add(key);
    selected = next;
  }

  function toggleAllShown() {
    const next = new Set(selected);
    const keys = shown.filter((c) => !c.alreadyImported).map((c) => c.key);
    if (allShownSelected) keys.forEach((k) => next.delete(k));
    else keys.forEach((k) => next.add(k));
    selected = next;
  }

  async function runImport() {
    if (selected.size === 0) return;
    step = "importing";
    try {
      const report = await api.importAiExport([...selected], folder.trim() || null);
      await reloadPages(true);
      toast(t("aiImport.done", { imported: report.imported, skipped: report.skipped }), "success");
      if (report.errors.length > 0) {
        toast(`${t("aiImport.someFailed", { count: report.errors.length })}: ${report.errors[0]}`, "error");
      }
      app.aiImportOpen = false;
    } catch (e) {
      error = errorMessage(e);
      step = "choose";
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

  onMount(() => closeBtn?.focus());
</script>

<svelte:window onkeydowncapture={onKey} />

<div class="overlay" role="presentation" onmousedown={(e) => e.target === e.currentTarget && close()}>
  <div class="dialog card" role="dialog" aria-modal="true" aria-labelledby="ai-import-title">
    <header class="dlg-head">
      <div class="head-title">
        <span class="head-badge" aria-hidden="true"><Icon name="sparkle" size={15} /></span>
        <h2 id="ai-import-title" class="display">{t("aiImport.title")}</h2>
      </div>
      <button
        bind:this={closeBtn}
        class="btn btn-ghost btn-icon btn-sm"
        aria-label={t("common.close")}
        disabled={step === "scanning" || step === "importing"}
        onclick={close}
      >
        <Icon name="x" size={16} />
      </button>
    </header>

    {#if step === "pick" || step === "scanning"}
      <div class="dlg-body">
        <p class="lead">{t("aiImport.lead")}</p>
        <ol class="how">
          <li>
            <span class="how-badge">Claude</span>
            <span>{t("aiImport.howClaude")}</span>
          </li>
          <li>
            <span class="how-badge">ChatGPT</span>
            <span>{t("aiImport.howChatgpt")}</span>
          </li>
        </ol>
        {#if error}<p class="err" role="alert">{error}</p>{/if}
      </div>
      <footer class="foot">
        {#if step === "scanning"}
          <span class="spinner" role="status" aria-label={t("aiImport.scanning")}></span>
          <span class="muted mono-num">{t("aiImport.scanning")}</span>
        {/if}
        <button class="btn btn-primary" onclick={pickFile} disabled={step === "scanning"}>
          <Icon name="upload" size={13} />{t("aiImport.pick")}
        </button>
      </footer>
    {:else if listing}
      <div class="dlg-body">
        <p class="summary">
          {t("aiImport.found", {
            count: listing.candidates.length,
            conversations: listing.conversations,
            fresh: fresh.length,
          })}
          {#if listing.unsupported > 0}<span class="muted">· {t("aiImport.unsupported", { count: listing.unsupported })}</span>{/if}
        </p>

        {#if listing.candidates.length === 0}
          <p class="muted">{t("aiImport.none")}</p>
        {:else}
          <div class="controls">
            <input type="search" bind:value={filter} placeholder={t("aiImport.filter")} aria-label={t("aiImport.filter")} />
            <button class="btn btn-sm" onclick={toggleAllShown} disabled={!shown.some((c) => !c.alreadyImported)}>
              {allShownSelected ? t("aiImport.selectNone") : t("aiImport.selectAll")}
            </button>
          </div>
          <ul class="list" aria-label={t("aiImport.listLabel")}>
            {#each shown as c (c.key)}
              <li class:done={c.alreadyImported}>
                <label>
                  <input
                    type="checkbox"
                    checked={c.alreadyImported || selected.has(c.key)}
                    disabled={c.alreadyImported}
                    onchange={() => toggle(c.key)}
                  />
                  <span class="main">
                    <span class="title ellipsis">{c.title}</span>
                    <span class="sub ellipsis mono-num">
                      {c.tool} · {fmtDate(c.createdAt)}{#if c.conversation}{" · "}{c.conversation}{/if}
                      {#if c.alreadyImported}{" · "}{t("aiImport.already")}{/if}
                    </span>
                  </span>
                </label>
              </li>
            {/each}
          </ul>
          <label class="folder">
            <span>{t("aiImport.folder")}</span>
            <input type="text" bind:value={folder} placeholder={t("import.rootFolder")} />
          </label>
        {/if}
        {#if error}<p class="err" role="alert">{error}</p>{/if}
      </div>
      <footer class="foot">
        {#if step === "importing"}
          <span class="spinner" role="status" aria-label={t("aiImport.importing")}></span>
        {/if}
        <button class="btn" onclick={() => (step = "pick")} disabled={step === "importing"}>{t("common.back")}</button>
        <button class="btn btn-primary" onclick={runImport} disabled={selected.size === 0 || step === "importing"}>
          {t("aiImport.import", { count: selected.size })}
        </button>
      </footer>
    {/if}
  </div>
</div>

<style>
  .overlay {
    position: fixed;
    inset: 0;
    z-index: var(--z-modal);
    display: flex;
    align-items: flex-start;
    justify-content: center;
    padding: 9vh 24px 24px;
    background: var(--scrim);
    animation: ai-imp-fade var(--t-fast) var(--ease-out);
  }
  .dialog {
    width: min(600px, 100%);
    max-height: 82vh;
    display: flex;
    flex-direction: column;
    background: var(--surface);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-md);
    box-shadow: var(--shadow-lg);
    overflow: hidden;
    animation: ai-imp-pop var(--t-fast) var(--ease-out);
  }
  .dlg-head {
    flex: none;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 14px 16px 13px 20px;
    border-bottom: 1px solid var(--border);
  }
  .head-title {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .head-badge {
    display: grid;
    place-items: center;
    width: 28px;
    height: 28px;
    border-radius: var(--radius-sm);
    background: var(--sunken);
    border: 1px solid var(--border);
    color: var(--text-soft);
  }
  h2 {
    font-size: var(--fs-lg);
  }
  .dlg-body {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 14px;
    padding: 16px 20px;
  }
  .lead,
  .summary {
    margin: 0;
    color: var(--text-soft);
    font-size: var(--fs-sm);
    line-height: 1.55;
  }
  .how {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .how li {
    display: flex;
    align-items: baseline;
    gap: 10px;
    padding: 10px 12px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--raised);
    font-size: var(--fs-sm);
    color: var(--text-soft);
  }
  .how-badge {
    flex: none;
    padding: 1px 7px;
    border-radius: var(--radius-xs);
    background: var(--sunken);
    border: 1px solid var(--border-strong);
    color: var(--text-soft);
    font-family: var(--mono);
    font-variation-settings: var(--font-mono-settings);
    font-size: var(--fs-2xs);
    font-weight: 500;
  }
  .muted {
    color: var(--muted);
  }
  .err {
    margin: 0;
    padding: 9px 12px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--danger-border);
    background: var(--danger-soft);
    color: var(--danger);
    font-size: var(--fs-xs);
  }
  .controls {
    display: flex;
    gap: 8px;
    align-items: center;
  }
  .controls input {
    flex: 1;
  }
  .list {
    list-style: none;
    margin: 0;
    padding: 0;
    overflow-y: auto;
    max-height: 38vh;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg);
  }
  .list li + li {
    border-top: 1px solid var(--border-subtle);
  }
  .list label {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 12px;
    cursor: pointer;
    transition: background var(--t-instant) var(--ease-out);
  }
  .list label:hover {
    background: var(--surface-hover);
  }
  .list input[type="checkbox"] {
    accent-color: var(--accent);
    width: 14px;
    height: 14px;
    margin: 0;
    flex: none;
  }
  .list li.done {
    opacity: 0.55;
  }
  .main {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }
  .title {
    font-size: var(--fs-sm);
    font-weight: 500;
    color: var(--text);
  }
  .sub {
    font-size: var(--fs-2xs);
    color: var(--muted);
  }
  .folder {
    display: flex;
    align-items: center;
    gap: 10px;
    font-size: var(--fs-xs);
    font-weight: 500;
    color: var(--muted-strong);
  }
  .folder input {
    flex: 1;
  }
  .foot {
    flex: none;
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 10px;
    padding: 12px 22px;
    border-top: 1px solid var(--border);
    background: var(--raised);
  }
  @keyframes ai-imp-fade {
    from { opacity: 0; }
  }
  @keyframes ai-imp-pop {
    from {
      opacity: 0;
      transform: translateY(6px) scale(0.985);
    }
  }
</style>
