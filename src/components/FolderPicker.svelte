<script lang="ts">
  import { onMount, tick, untrack } from "svelte";
  import { api } from "../lib/api";
  import Icon from "../lib/Icon.svelte";
  import { t } from "../lib/i18n.svelte";
  import { isExcluded, settleFolder, type PickFolderOptions } from "../lib/folder-picker.svelte";
  import { app, errorMessage, refreshAll } from "../lib/state.svelte";

  let { options }: { options: PickFolderOptions } = $props();

  // One dialog instance per request: the options are fixed for its lifetime.
  const fixed = untrack(() => options);
  const exclude = fixed.exclude;
  const prevFocus = document.activeElement as HTMLElement | null;

  let dialogEl: HTMLDivElement | undefined = $state();
  let searchEl: HTMLInputElement | undefined = $state();
  let nameEl: HTMLInputElement | undefined = $state();
  let listEl: HTMLDivElement | undefined = $state();

  let query = $state("");
  let selected = $state<string | null>(
    fixed.initial && !isExcluded(fixed.initial, exclude) ? fixed.initial : null,
  );
  let creating = $state(false);
  let draft = $state("");
  let createError = $state("");
  let busy = $state(false);

  const needle = $derived(query.trim().toLowerCase());
  const folders = $derived([...app.folders].sort((a, b) => a.localeCompare(b)));
  const rows = $derived(
    folders
      .filter((path) => !needle || path.toLowerCase().includes(needle))
      .map((path) => ({
        path,
        depth: path.split("/").length - 1,
        name: path.slice(path.lastIndexOf("/") + 1),
        disabled: isExcluded(path, exclude),
      })),
  );
  const showRoot = $derived(!needle || t("folderPicker.root").toLowerCase().includes(needle));
  const hasExcluded = $derived(!!exclude && folders.some((p) => isExcluded(p, exclude)));

  function cancel() {
    settleFolder(undefined);
  }

  function choose() {
    if (busy) return;
    settleFolder(selected);
  }

  function options_(): HTMLButtonElement[] {
    return Array.from(listEl?.querySelectorAll<HTMLButtonElement>('[role="option"]:not(:disabled)') ?? []);
  }

  function onListKey(e: KeyboardEvent) {
    const items = options_();
    if (items.length === 0) return;
    const i = items.indexOf(document.activeElement as HTMLButtonElement);
    let next = -1;
    if (e.key === "ArrowDown") next = Math.min(items.length - 1, i + 1);
    else if (e.key === "ArrowUp") next = Math.max(0, i - 1);
    else if (e.key === "Home") next = 0;
    else if (e.key === "End") next = items.length - 1;
    if (next < 0) return;
    e.preventDefault();
    items[next].focus();
  }

  function onSearchKey(e: KeyboardEvent) {
    if (e.key === "ArrowDown") {
      e.preventDefault();
      options_()[0]?.focus();
    } else if (e.key === "Enter") {
      e.preventDefault();
      choose();
    }
  }

  // Capture phase: the dialog owns Escape/Tab before App's shortcuts see them.
  function onKey(e: KeyboardEvent) {
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      if (creating) creating = false;
      else cancel();
      return;
    }
    if (e.key !== "Tab" || !dialogEl) return;
    const focusable = Array.from(
      dialogEl.querySelectorAll<HTMLElement>("button:not(:disabled), input:not(:disabled)"),
    ).filter((el) => el.tabIndex >= 0);
    if (focusable.length === 0) return;
    const first = focusable[0];
    const last = focusable[focusable.length - 1];
    const active = document.activeElement;
    if (e.shiftKey && (active === first || !dialogEl.contains(active))) {
      e.preventDefault();
      last.focus();
    } else if (!e.shiftKey && (active === last || !dialogEl.contains(active))) {
      e.preventDefault();
      first.focus();
    }
  }

  async function startCreate() {
    creating = true;
    createError = "";
    draft = "";
    await tick();
    nameEl?.focus();
  }

  async function commitCreate() {
    const name = draft.trim().replace(/^\/+|\/+$/g, "");
    if (!name || busy) return;
    busy = true;
    createError = "";
    try {
      const path = await api.createFolder(selected ? `${selected}/${name}` : name);
      await refreshAll();
      selected = path;
      creating = false;
      await tick();
      listEl?.querySelector<HTMLElement>('[aria-selected="true"]')?.scrollIntoView({ block: "nearest" });
    } catch (e) {
      createError = t("folderPicker.createFailed", { detail: errorMessage(e) });
    } finally {
      busy = false;
    }
  }

  function onNameKey(e: KeyboardEvent) {
    if (e.key === "Enter") {
      e.preventDefault();
      void commitCreate();
    }
  }

  onMount(() => {
    searchEl?.focus();
    window.addEventListener("keydown", onKey, true);
    void tick().then(() =>
      listEl?.querySelector<HTMLElement>('[aria-selected="true"]')?.scrollIntoView({ block: "nearest" }),
    );
    return () => {
      window.removeEventListener("keydown", onKey, true);
      if (prevFocus?.isConnected) prevFocus.focus();
    };
  });
</script>

<div class="overlay" role="presentation" onmousedown={(e) => e.target === e.currentTarget && cancel()}>
  <div
    class="dialog card"
    role="dialog"
    aria-modal="true"
    aria-labelledby="picker-title"
    tabindex="-1"
    bind:this={dialogEl}
  >
    <header class="dlg-head">
      <h2 id="picker-title" class="display">{options.title ?? t("folderPicker.title")}</h2>
      <button class="btn btn-ghost btn-icon btn-sm" onclick={cancel} aria-label={t("common.close")} title={t("common.close")}>
        <Icon name="x" size={15} />
      </button>
    </header>

    <div class="dlg-body">
      <div class="search">
        <span class="search-icon" aria-hidden="true"><Icon name="search" size={14} /></span>
        <input
          bind:this={searchEl}
          bind:value={query}
          type="search"
          placeholder={t("folderPicker.search")}
          aria-label={t("folderPicker.search")}
          autocomplete="off"
          spellcheck="false"
          onkeydown={onSearchKey}
        />
      </div>

      <div
        class="list"
        role="listbox"
        aria-label={t("folderPicker.list")}
        tabindex="-1"
        bind:this={listEl}
        onkeydown={onListKey}
      >
        {#if showRoot}
          <button
            class="row"
            role="option"
            aria-selected={selected === null}
            class:selected={selected === null}
            onclick={() => (selected = null)}
            ondblclick={choose}
          >
            <span class="row-icon" aria-hidden="true"><Icon name="folder-open" size={14} /></span>
            <span class="ellipsis">{t("folderPicker.root")}</span>
            {#if selected === null}<span class="row-check" aria-hidden="true"><Icon name="check" size={13} /></span>{/if}
          </button>
        {/if}
        {#each rows as row (row.path)}
          <button
            class="row"
            role="option"
            aria-selected={selected === row.path}
            aria-disabled={row.disabled}
            class:selected={selected === row.path}
            disabled={row.disabled}
            style:padding-left={needle ? undefined : `${10 + row.depth * 16}px`}
            title={row.disabled ? t("folderPicker.excluded") : row.path}
            onclick={() => (selected = row.path)}
            ondblclick={choose}
          >
            <span class="row-icon" aria-hidden="true"><Icon name="folder" size={14} /></span>
            <span class="ellipsis">{needle ? row.path : row.name}</span>
            {#if selected === row.path}<span class="row-check" aria-hidden="true"><Icon name="check" size={13} /></span>{/if}
          </button>
        {/each}
        {#if !showRoot && rows.length === 0}
          <p class="empty">{t("folderPicker.empty")}</p>
        {/if}
      </div>

      {#if hasExcluded}<p class="hint">{t("folderPicker.excluded")}</p>{/if}

      {#if creating}
        <div class="create">
          <input
            bind:this={nameEl}
            bind:value={draft}
            type="text"
            placeholder={t("folderPicker.newName")}
            aria-label={t("folderPicker.newName")}
            autocomplete="off"
            spellcheck="false"
            disabled={busy}
            onkeydown={onNameKey}
          />
          <button class="btn btn-primary" onclick={commitCreate} disabled={busy || !draft.trim()}>
            {t("folderPicker.create")}
          </button>
        </div>
        {#if createError}<p class="error" role="alert">{createError}</p>{/if}
      {/if}
    </div>

    <footer class="actions">
      {#if !creating}
        <button class="btn btn-ghost btn-sm new" onclick={startCreate}>
          <Icon name="folder-plus" size={14} />
          {t("folderPicker.new")}
        </button>
      {/if}
      <span class="spacer"></span>
      <button class="btn" onclick={cancel}>{t("common.cancel")}</button>
      <button class="btn btn-primary" onclick={choose} disabled={busy}>{t("folderPicker.choose")}</button>
    </footer>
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
    padding: 12vh 24px 24px;
    background: var(--scrim);
    animation: picker-fade var(--t-fast) var(--ease-out);
  }
  .dialog {
    width: min(460px, 100%);
    display: flex;
    flex-direction: column;
    background: var(--surface);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-md);
    box-shadow: var(--shadow-lg);
    overflow: hidden;
    outline: none;
    animation: picker-pop var(--t-fast) var(--ease-out);
  }
  .dlg-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 14px 16px 13px 20px;
    border-bottom: 1px solid var(--border);
  }
  h2 {
    font-size: var(--fs-md);
  }
  .dlg-body {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 16px 20px;
  }
  .search {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 0 10px;
    border: 1px solid var(--border-input);
    border-radius: var(--radius-sm);
    background: var(--bg);
    color: var(--muted);
    transition:
      border-color var(--t-fast) var(--ease-out),
      box-shadow var(--t-fast) var(--ease-out),
      background var(--t-fast) var(--ease-out);
  }
  .search-icon {
    flex: none;
    display: grid;
    place-items: center;
  }
  .search input {
    flex: 1;
    min-width: 0;
    min-height: 0;
    padding: 7px 0;
    border: none;
    outline: none;
    box-shadow: none;
    background: transparent;
    font-size: var(--fs-sm);
  }
  .search:focus-within {
    background: var(--surface);
    border-color: var(--accent);
    box-shadow: 0 0 0 2px var(--accent-ring);
  }
  .search:focus-within .search-icon {
    color: var(--text-soft);
  }
  .list {
    display: flex;
    flex-direction: column;
    gap: 1px;
    max-height: 280px;
    overflow-y: auto;
    padding: 4px;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--raised);
  }
  .row {
    position: relative;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 7px 10px;
    border-radius: var(--radius-xs);
    background: transparent;
    color: var(--text-soft);
    font-size: var(--fs-sm);
    text-align: left;
    transition:
      background var(--t-instant) var(--ease-out),
      color var(--t-instant) var(--ease-out);
  }
  .row-icon {
    flex: none;
    display: grid;
    place-items: center;
    color: var(--muted);
  }
  .row-check {
    flex: none;
    display: grid;
    place-items: center;
    color: var(--accent);
  }
  .row .ellipsis {
    flex: 1;
    min-width: 0;
  }
  .row:hover:not(:disabled) {
    background: var(--surface-hover);
    color: var(--text);
  }
  .row.selected {
    background: var(--surface-active);
    color: var(--text);
    font-weight: 500;
  }
  .row.selected .row-icon {
    color: var(--text);
  }
  .row:disabled {
    opacity: 0.42;
  }
  .row:focus-visible {
    outline: 1.5px solid var(--focus-ring);
    outline-offset: -1.5px;
  }
  .empty,
  .hint {
    font-size: var(--fs-xs);
    color: var(--muted);
    padding: 8px 10px;
  }
  .hint {
    padding: 0;
  }
  .create {
    display: flex;
    gap: 8px;
  }
  .create input {
    flex: 1;
    min-width: 0;
  }
  .error {
    font-size: var(--fs-xs);
    color: var(--danger);
    overflow-wrap: anywhere;
  }
  .actions {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 12px 20px;
    border-top: 1px solid var(--border);
    background: var(--raised);
  }
  .spacer {
    flex: 1;
  }
  @keyframes picker-fade {
    from {
      opacity: 0;
    }
  }
  @keyframes picker-pop {
    from {
      opacity: 0;
      transform: translateY(6px) scale(0.985);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .overlay,
    .dialog {
      animation: none;
    }
  }
</style>
