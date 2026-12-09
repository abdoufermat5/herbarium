<script lang="ts">
  import { onMount, onDestroy, tick } from "svelte";
  import {
    app,
    setLayout,
    toggleTheme,
    toggleSidebar,
    dueLabel,
    errorMessage,
    toast,
    rescanVault,
    openPage,
    openPathView,
    openPlantPath,
    goView,
    goAll,
    showFolder,
    showTag,
    requestCreate,
    startReviewSession,
    movePages,
    deletePages,
    duplicatePage,
    openAi,
    switchVault,
    readerActions,
  } from "../lib/state.svelte";
  import { topN } from "../lib/collate";
  import { t, otherLocale, toggleLocale, LOCALES } from "../lib/i18n.svelte";
  import { api } from "../lib/api";
  import { currentEditor, loadEditors } from "../lib/editors.svelte";
  import { fmtDuration, modKey, vaultLabels, vaultName } from "../lib/format";
  import { pathGrowth } from "../lib/grove";
  import Icon from "../lib/Icon.svelte";
  import PathTree from "./PathTree.svelte";
  import VitalityLeaf from "./VitalityLeaf.svelte";
  import type { IconName } from "../lib/icons";
  import type { PageMeta, ReviewGrade, SearchHit } from "../lib/types";

  interface Item {
    key: string;
    group: string;
    label: string;
    hint?: string;
    /** Keyboard shortcut, rendered as a key cap instead of prose. */
    kbd?: string;
    icon: IconName;
    /** Present on page results, drawn as a leaf showing how well it is remembered. */
    page?: PageMeta;
    /** Present on reading path commands, drawn as a mini tree. */
    tree?: { seed: string; read: number; total: number };
    run: () => void | Promise<unknown>;
  }

  /** Split `label` into plain runs and occurrences of the search needle, for <mark> highlighting. */
  function highlight(label: string, query: string): Array<{ text: string; hit: boolean }> {
    const needle = query.trim().toLowerCase();
    if (!needle) return [{ text: label, hit: false }];
    const lower = label.toLowerCase();
    const parts: Array<{ text: string; hit: boolean }> = [];
    let from = 0;
    for (;;) {
      const at = lower.indexOf(needle, from);
      if (at < 0) {
        if (from < label.length) parts.push({ text: label.slice(from), hit: false });
        return parts;
      }
      if (at > from) parts.push({ text: label.slice(from, at), hit: false });
      parts.push({ text: label.slice(at, at + needle.length), hit: true });
      from = at + needle.length;
    }
  }

  let q = $state("");
  let active = $state(0);
  let inputEl: HTMLInputElement | undefined;
  let prevFocus: HTMLElement | null = null;

  // Backend full-text results, tagged with the query they answer, so a slow
  // response can never overwrite a newer one and stale hits never render.
  let results = $state<{ query: string; hits: SearchHit[] }>({ query: "", hits: [] });
  let searchSeq = 0;
  let debounceTimer: ReturnType<typeof setTimeout> | undefined;
  const needle = $derived(q.trim());
  const searching = $derived(needle !== "" && results.query !== needle);

  $effect(() => {
    const query = needle;
    clearTimeout(debounceTimer);
    const seq = ++searchSeq;
    if (query === "") {
      results = { query: "", hits: [] };
      return;
    }
    debounceTimer = setTimeout(() => {
      void api
        .searchPages(query, 12)
        .then((hits) => {
          if (seq === searchSeq) results = { query, hits };
        })
        .catch((e) => {
          console.error(e);
          if (seq === searchSeq) results = { query, hits: [] };
        });
    }, 90);
  });

  const currentPage = $derived(
    app.readId
      ? (app.library.find((p) => p.id === app.readId) ??
        app.pages.find((p) => p.id === app.readId) ??
        null)
      : null,
  );
  const editor = $derived(currentEditor());

  async function revealPage(page: PageMeta) {
    try {
      await api.revealPage(page.id);
    } catch (e) {
      toast(t("list.revealFailed", { detail: errorMessage(e) }), "error");
    }
  }

  async function openExternally(page: PageMeta) {
    await loadEditors();
    const choice = currentEditor();
    if (!choice) {
      toast(t("sidebar.noEditor"), "error");
      return;
    }
    try {
      const name = await api.openInEditor(page.id, choice.id, choice.custom);
      toast(t("edit.openedIn", { editor: name }), "success");
    } catch (e) {
      toast(`${t("edit.openFailed")}: ${errorMessage(e)}`, "error");
    }
  }

  async function gradePage(page: PageMeta, grade: ReviewGrade) {
    try {
      const meta = await api.completeReview(page.id, grade);
      toast(t("toast.reviewed", { when: fmtDuration(meta.intervalMinutes ?? 1) }), "success");
    } catch (e) {
      console.error(e);
      toast(t("read.scheduleFailed"), "error");
    }
  }

  async function rescan() {
    try {
      const report = await rescanVault();
      toast(
        t("settings.rescanned", { indexed: report.indexed, removed: report.removed }),
        "success",
      );
    } catch (e) {
      console.error(e);
      toast(t("settings.rescanFailed"), "error");
    }
  }

  const actions = $derived.by<Item[]>(() => {
    const group = t("palette.actions");
    const list: Item[] = [
      {
        key: "new-page",
        group,
        label: t("palette.newPage"),
        icon: "file-plus",
        run: () => requestCreate("page", app.folderFilter ?? ""),
      },
      {
        key: "new-folder",
        group,
        label: t("palette.newFolder"),
        icon: "folder-plus",
        run: () => requestCreate("folder", app.folderFilter ?? ""),
      },
      {
        key: "plant-path",
        group,
        label: t("palette.plantPath"),
        kbd: "P",
        icon: "tree-structure",
        run: () => openPlantPath(),
      },
      {
        key: "import",
        group,
        label: t("palette.import"),
        hint: t("palette.importHint"),
        icon: "upload",
        run: () => {
          app.importOpen = true;
        },
      },
      {
        key: "ai",
        group,
        label: t("ai.palette"),
        kbd: modKey("J"),
        icon: "sparkle",
        run: () => openAi(),
      },
      {
        key: "organize",
        group,
        label: t("organize.palette"),
        hint: t("organize.paletteHint"),
        icon: "folders",
        run: () => openAi("organize"),
      },
      {
        key: "import-ai",
        group,
        label: t("aiImport.title"),
        hint: t("aiImport.paletteHint"),
        icon: "files",
        run: () => {
          app.aiImportOpen = true;
        },
      },
      {
        key: "rescan",
        group,
        label: t("palette.rescan"),
        icon: "refresh-cw",
        run: rescan,
      },
      {
        key: "review",
        group,
        label: t("palette.goReview"),
        hint: dueLabel(),
        icon: "calendar-clock",
        run: () => goView("review"),
      },
      {
        key: "review-session",
        group,
        label: t("palette.startReview"),
        icon: "circle-check",
        run: () => startReviewSession(),
      },
      {
        key: "all",
        group,
        label: t("palette.goAll"),
        icon: "files",
        run: () => goAll(),
      },
      {
        key: "trash",
        group,
        label: t("palette.goTrash"),
        icon: "trash-2",
        run: () => goView("trash"),
      },
      {
        key: "settings",
        group,
        label: t("palette.goSettings"),
        icon: "settings",
        run: () => goView("settings"),
      },
      {
        key: "sidebar",
        group,
        label: t("palette.toggleSidebar"),
        icon: "rows-3",
        run: toggleSidebar,
      },
      {
        key: "details",
        group,
        label: t("palette.toggleDetails"),
        icon: "layout-grid",
        run: () => {
          app.inspectorOpen = !app.inspectorOpen;
        },
      },
      {
        key: "lang",
        group,
        label: t("prefs.switchLang", { language: LOCALES[otherLocale()].name }),
        icon: "languages",
        run: toggleLocale,
      },
      {
        key: "theme",
        group,
        label: app.theme === "dark" ? t("prefs.themeLight") : t("prefs.themeDark"),
        icon: app.theme === "dark" ? "sun" : "moon",
        run: toggleTheme,
      },
      {
        key: "layout",
        group,
        label: app.layout === "grid" ? t("palette.toList") : t("palette.toGrid"),
        icon: app.layout === "grid" ? "rows-3" : "layout-grid",
        run: () => setLayout(app.layout === "grid" ? "list" : "grid"),
      },
    ];
    for (const path of app.paths) {
      const growth = pathGrowth(path.id);
      list.push({
        key: `path-${path.id}`,
        group,
        label: t("palette.openPath", { name: path.name }),
        icon: "tree-structure",
        tree: { seed: path.id, read: growth.read, total: growth.total },
        run: () => openPathView(path.id),
      });
    }
    if (app.folderFilter || app.tagFilter) {
      list.push({
        key: "clear-filters",
        group,
        label: t("palette.clearFilters"),
        icon: "x",
        run: () => goAll(),
      });
    }
    const page = currentPage;
    if (page) {
      const pg = t("palette.current");
      list.push(
        {
          key: "page-plant-path",
          group: pg,
          label: t("palette.plantPathFromPage"),
          icon: "tree-structure",
          run: () => openPlantPath({ pages: [page.id] }),
        },
        {
          key: "page-move",
          group: pg,
          label: t("palette.move", { title: page.title || t("common.untitled") }),
          icon: "folder",
          run: () => movePages([page.id]),
        },
        {
          key: "page-duplicate",
          group: pg,
          label: t("palette.duplicate"),
          icon: "files",
          run: () => duplicatePage(page.id),
        },
        {
          key: "page-reveal",
          group: pg,
          label: t("palette.reveal"),
          icon: "folder-open",
          run: () => revealPage(page),
        },
        {
          key: "page-editor",
          group: pg,
          label: editor
            ? t("sidebar.openIn", { editor: editor.name })
            : t("palette.editExternal"),
          icon: "external-link",
          run: () => openExternally(page),
        },
        {
          key: "page-history",
          group: pg,
          label: t("palette.pageHistory"),
          icon: "refresh-cw",
          run: () => {
            app.historyOpen = true;
          },
        },
        {
          key: "page-good",
          group: pg,
          label: t("palette.reviewGood"),
          icon: "circle-check",
          run: () => gradePage(page, "good"),
        },
        {
          key: "page-again",
          group: pg,
          label: t("palette.reviewAgain"),
          icon: "refresh-cw",
          run: () => gradePage(page, "again"),
        },
        {
          key: "page-trash",
          group: pg,
          label: t("palette.trashPage"),
          icon: "trash-2",
          run: () => deletePages([page.id]),
        },
      );
      if (app.readId === page.id && readerActions.openFind) {
        const find = readerActions.openFind;
        list.push({
          key: "page-find",
          group: pg,
          label: t("shortcuts.action.findInPage"),
          kbd: modKey("F"),
          icon: "search",
          run: () => find(),
        });
      }
      if (app.readId === page.id && app.readStorageKeys > 0 && readerActions.resetStorage) {
        const reset = readerActions.resetStorage;
        list.push({
          key: "page-reset-storage",
          group: pg,
          label: t("palette.resetStorage"),
          icon: "trash-2",
          run: () => void reset(),
        });
      }
    }
    return list;
  });

  const now = Date.now();

  const pageItems = $derived.by<Item[]>(() => {
    const query = needle;
    const source: PageMeta[] = query
      ? results.query === query
        ? results.hits
        : []
      : topN(app.library, 8, (a, b) => (b.updatedAt || b.createdAt) - (a.updatedAt || a.createdAt));
    return source.map((p) => ({
      key: `page-${p.id}`,
      group: t("palette.pages"),
      label: p.title || t("common.untitled"),
      icon: "file-text" as IconName,
      page: p,
      run: () => openPage(p.id),
    }));
  });

  const folderItems = $derived.by<Item[]>(() => {
    const query = needle.toLowerCase();
    if (!query) return [];
    return app.folders
      .filter((f) => f.toLowerCase().includes(query))
      .slice(0, 5)
      .map((f) => ({
        key: `folder-${f}`,
        group: t("palette.folders"),
        label: f,
        icon: "folder" as IconName,
        run: () => showFolder(f),
      }));
  });

  const tagItems = $derived.by<Item[]>(() => {
    const query = needle.toLowerCase();
    if (!query) return [];
    return app.tags
      .filter((tg) => tg.tag.toLowerCase().includes(query))
      .slice(0, 5)
      .map((tg) => ({
        key: `tag-${tg.tag}`,
        group: t("palette.tags"),
        label: `#${tg.tag}`,
        hint: String(tg.count),
        icon: "hash" as IconName,
        run: () => showTag(tg.tag),
      }));
  });

  /** The other recent vaults, to switch to. */
  const vaultItems = $derived.by<Item[]>(() => {
    const query = needle.toLowerCase();
    const others = (app.config?.recentVaults ?? []).filter((p) => p !== app.config?.vaultPath);
    const labels = vaultLabels(others);
    return others
      .map((path, i) => ({
        key: `vault-${path}`,
        group: t("sidebar.vaults"),
        label: t("palette.switchVault", { name: labels[i] }),
        hint: path,
        icon: "folder-open" as IconName,
        run: async () => {
          if (await switchVault(path)) toast(t("toast.vaultOpenedNamed", { name: vaultName(path) }), "success");
        },
      }))
      .filter((item) => !query || item.label.toLowerCase().includes(query));
  });

  const items = $derived.by<Item[]>(() => {
    const query = needle.toLowerCase();
    const acts = query ? actions.filter((a) => a.label.toLowerCase().includes(query)) : actions;
    return [...acts, ...pageItems, ...folderItems, ...tagItems, ...vaultItems];
  });

  $effect(() => {
    const len = items.length;
    if (active >= len) active = Math.max(0, len - 1);
  });

  $effect(() => {
    const id = `palette-item-${active}`;
    document.getElementById(id)?.scrollIntoView({ block: "nearest" });
  });

  onMount(() => {
    prevFocus = document.activeElement as HTMLElement;
    void loadEditors();
    queueMicrotask(() => inputEl?.focus());
  });

  function restoreFocus() {
    if (!prevFocus || !prevFocus.isConnected) return;
    prevFocus.focus();
  }

  onDestroy(() => {
    clearTimeout(debounceTimer);
    restoreFocus();
    // The layer beneath may still be inert until this flush completes.
    if (prevFocus?.isConnected && document.activeElement !== prevFocus) queueMicrotask(restoreFocus);
  });

  function onKeydown(e: KeyboardEvent) {
    if (e.key === "ArrowDown") {
      e.preventDefault();
      active = Math.min(active + 1, Math.max(0, items.length - 1));
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      active = Math.max(active - 1, 0);
    } else if (e.key === "Enter") {
      e.preventDefault();
      const item = items[active];
      if (item) void run(item);
    } else if (e.key === "Tab" || e.code === "Tab") {
      e.preventDefault();
    }
  }

  let running = false;

  // Unmount the palette (restoring focus beneath) before activating the destination.
  async function run(item: Item) {
    if (running) return;
    running = true;
    app.paletteOpen = false;
    await tick();
    try {
      await item.run();
    } catch (e) {
      console.error(e);
      toast(errorMessage(e), "error");
    } finally {
      running = false;
    }
  }
</script>

<div
  class="overlay"
  role="presentation"
  onmousedown={(e) => e.target === e.currentTarget && (app.paletteOpen = false)}
>
  <div class="palette" role="dialog" aria-modal="true" aria-label={t("palette.label")}>
    <div class="p-search">
      <span class="p-search-icon" aria-hidden="true"><Icon name="search" size={16} /></span>
      <input
        bind:this={inputEl}
        bind:value={q}
        oninput={() => (active = 0)}
        onkeydown={onKeydown}
        placeholder={t("palette.placeholder")}
        aria-label={t("palette.placeholder")}
        role="combobox"
        aria-expanded="true"
        aria-controls="palette-list"
        aria-activedescendant={items.length ? `palette-item-${active}` : undefined}
        aria-autocomplete="list"
        spellcheck="false"
        autocomplete="off"
      />
      {#if searching}
        <span class="spinner p-spin" aria-hidden="true"></span>
      {/if}
      {#if q}
        <button
          type="button"
          class="p-clear"
          aria-label={t("common.clear")}
          title={t("common.clear")}
          onmousedown={(e) => e.preventDefault()}
          onclick={() => {
            q = "";
            active = 0;
            inputEl?.focus();
          }}
        >
          <Icon name="x" size={13} />
        </button>
      {/if}
      <button
        type="button"
        class="p-esc"
        aria-label={t("common.close")}
        title={t("common.close")}
        onmousedown={(e) => e.preventDefault()}
        onclick={() => (app.paletteOpen = false)}
      >
        <kbd class="kbd">ESC</kbd>
      </button>
    </div>

    <div class="p-list" id="palette-list" role="listbox" aria-label={t("palette.results")}>
      {#each items as item, i (item.key)}
        {#if i === 0 || items[i - 1].group !== item.group}
          <div class="p-group" class:first={i === 0} role="presentation">{item.group}</div>
        {/if}
        <div
          id={`palette-item-${i}`}
          class="p-item"
          class:active={i === active}
          role="option"
          tabindex={-1}
          aria-selected={i === active}
          onmousemove={() => (active = i)}
          onmousedown={(e) => {
            e.preventDefault();
            void run(item);
          }}
        >
          <span class="p-icon">
            {#if item.tree}
              <PathTree
                seed={item.tree.seed}
                read={item.tree.read}
                total={item.tree.total}
                size={16}
                detail="mini"
                animate={false}
              />
            {:else if item.page}
              <VitalityLeaf meta={item.page} size={14} />
            {:else}
              <Icon name={item.icon} size={14} />
            {/if}
          </span>
          <span class="p-label ellipsis">
            {#each highlight(item.label, needle) as part, j (j)}
              {#if part.hit}<mark>{part.text}</mark>{:else}{part.text}{/if}
            {/each}
          </span>
          {#if item.page}
            <span class="p-meta">
              {#if item.page.nextReview && item.page.nextReview <= now}
                <span class="chip chip-warn p-due">{t("due.now")}</span>
              {/if}
              {#if item.page.folder}
                <span class="p-folder ellipsis">
                  <Icon name="folder" size={11} />
                  <span class="ellipsis">{item.page.folder}</span>
                </span>
              {/if}
              {#each item.page.tags.slice(0, 2) as tag (tag)}
                <span class="p-tag ellipsis">#{tag}</span>
              {/each}
            </span>
          {:else if item.kbd}
            <kbd class="kbd p-kbd">{item.kbd}</kbd>
          {:else if item.hint}
            <span class="p-hint ellipsis">{item.hint}</span>
          {/if}
        </div>
      {/each}
      {#if items.length === 0}
        <div class="p-empty">
          {searching ? t("palette.searching") : t("palette.noMatches", { query: q })}
        </div>
      {/if}
    </div>

    <div class="p-foot">
      <div class="p-legend">
        <span><kbd class="kbd">↑</kbd><kbd class="kbd">↓</kbd> {t("palette.navigate")}</span>
        <span class="p-dot" aria-hidden="true">·</span>
        <span><kbd class="kbd">↵</kbd> {t("palette.openKey")}</span>
        <span class="p-dot" aria-hidden="true">·</span>
        <span><kbd class="kbd">Esc</kbd> {t("palette.closeKey")}</span>
      </div>
      {#if items.length > 0}
        <span class="p-count mono-num">{items.length}</span>
      {/if}
    </div>
  </div>
</div>

<style>
  .overlay {
    position: fixed;
    inset: 0;
    z-index: var(--z-palette);
    display: flex;
    align-items: flex-start;
    justify-content: center;
    padding: 11vh 20px 24px;
    background: var(--scrim);
    animation: palette-scrim var(--t-fast) var(--ease-out);
  }
  .palette {
    position: relative;
    width: min(600px, 92vw);
    max-height: min(490px, 76vh);
    display: flex;
    flex-direction: column;
    background: var(--surface);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-md);
    box-shadow: var(--shadow-lg);
    overflow: hidden;
    animation: palette-in 130ms var(--ease-out);
  }

  .p-search {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 12px 14px 12px 16px;
    border-bottom: 1px solid var(--border);
    background: var(--surface);
  }
  .p-search-icon {
    flex: none;
    display: grid;
    place-items: center;
    color: var(--muted);
  }
  .p-search input {
    flex: 1;
    min-width: 0;
    min-height: 0;
    border: none;
    background: transparent;
    padding: 2px 0;
    font-size: var(--fs-md);
    color: var(--text);
    outline: none;
    box-shadow: none;
  }
  .p-spin {
    color: var(--muted-strong);
  }
  .p-clear {
    flex: none;
    display: grid;
    place-items: center;
    width: 24px;
    height: 24px;
    border-radius: var(--radius-xs);
    color: var(--muted);
    transition:
      background-color var(--t-fast) var(--ease-out),
      color var(--t-fast) var(--ease-out);
  }
  .p-clear:hover {
    background: var(--surface-hover);
    color: var(--text);
  }
  .p-esc {
    flex: none;
    display: inline-flex;
    align-items: center;
    opacity: 0.85;
    transition: opacity var(--t-fast) var(--ease-out);
  }
  .p-esc:hover {
    opacity: 1;
  }

  .p-list {
    flex: 1;
    overflow-y: auto;
    overscroll-behavior: contain;
    padding: 6px;
  }
  .p-group {
    padding: 9px 10px 4px;
    margin-top: 4px;
    border-top: 1px solid var(--border-subtle);
    font-size: 11.5px;
    font-weight: 500;
    color: var(--muted);
  }
  .p-group.first {
    margin-top: 0;
    padding-top: 5px;
    border-top: none;
  }
  .p-item {
    position: relative;
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 34px;
    padding: 6px 10px;
    border-radius: var(--radius-sm);
    cursor: pointer;
    color: var(--text-soft);
    transition:
      background-color var(--t-instant) var(--ease-out),
      color var(--t-instant) var(--ease-out);
  }
  .p-item.active {
    background: var(--surface-active);
    color: var(--text);
  }
  .p-icon {
    flex: none;
    display: grid;
    place-items: center;
    width: 18px;
    color: var(--muted);
    transition: color var(--t-instant) var(--ease-out);
  }
  .p-item.active .p-icon {
    color: var(--text);
  }
  .p-label {
    flex: 1;
    min-width: 0;
    font-size: var(--fs-sm);
    font-weight: 500;
  }
  .p-label mark {
    background: var(--accent-soft);
    color: var(--text);
    border-radius: 2px;
    padding: 0 2px;
    font-weight: 600;
  }
  .p-kbd {
    flex: none;
  }
  .p-meta {
    flex: none;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    max-width: 52%;
    min-width: 0;
  }
  .p-due {
    flex: none;
    padding: 1px 6px;
    font-size: 10px;
  }
  .p-folder {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    max-width: 140px;
    padding: 1px 6px;
    border-radius: var(--radius-xs);
    background: var(--sunken);
    color: var(--muted-strong);
    font-size: var(--fs-2xs);
  }
  .p-tag {
    max-width: 90px;
    padding: 1px 5px;
    border-radius: var(--radius-xs);
    background: var(--raised);
    border: 1px solid var(--border);
    color: var(--muted);
    font-family: var(--mono);
    font-variation-settings: var(--font-mono-settings);
    font-size: 10.5px;
  }
  .p-item.active .p-folder {
    background: var(--surface);
    color: var(--text-soft);
  }
  .p-item.active .p-tag {
    background: var(--surface);
    border-color: var(--border-strong);
    color: var(--text-soft);
  }
  .p-hint {
    flex: none;
    max-width: 44%;
    font-size: var(--fs-xs);
    color: var(--muted);
  }
  .p-item.active .p-hint {
    color: var(--text-soft);
  }
  .p-empty {
    padding: 28px 16px;
    text-align: center;
    font-size: var(--fs-sm);
    color: var(--muted);
  }

  .p-foot {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 8px 14px;
    border-top: 1px solid var(--border);
    background: var(--raised);
    font-size: var(--fs-2xs);
    color: var(--muted);
  }
  .p-legend {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
  }
  .p-legend span {
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }
  .p-dot {
    opacity: 0.45;
  }
  .p-count {
    font-size: var(--fs-2xs);
    color: var(--muted);
  }

  @keyframes palette-scrim {
    from {
      opacity: 0;
    }
  }
  @keyframes palette-in {
    from {
      opacity: 0;
      transform: scale(0.98) translateY(-5px);
    }
  }
</style>
