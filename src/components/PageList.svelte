<script lang="ts" module>
  /** The cascading entrance plays once per session; coming back to the list just shows it. */
  let entered = false;
</script>

<script lang="ts">
  import { onDestroy, tick, untrack } from "svelte";
  import { fade, fly } from "svelte/transition";
  import { backOut, cubicIn, cubicOut } from "svelte/easing";
  import { Tween } from "svelte/motion";
  import {
    app,
    visiblePages,
    reloadPages,
    searchLibrary,
    runSearch,
    toast,
    clearFilters,
    setLayout,
    setSort,
    openPage,
    showFolder,
    showTag,
    movePages,
    deletePages,
    duplicatePage,
    errorMessage,
    saveSearch,
    openPlantPath,
    type SortKey,
  } from "../lib/state.svelte";
  import { api } from "../lib/api";
  import type { BulkError, PageMeta } from "../lib/types";
  import Icon from "../lib/Icon.svelte";
  import { reducedMotion } from "../lib/motion";
  import VitalityLeaf from "./VitalityLeaf.svelte";
  import PageIcon from "./PageIcon.svelte";
  import { folderLook, tagColor } from "../lib/appearance";
  import Miniature from "./Miniature.svelte";
  import Select from "./Select.svelte";
  import ContextMenu from "./ContextMenu.svelte";
  import type { DropdownMenuItem } from "./DropdownMenu.svelte";
  import { dueInfo, fmtDate, fmtDuration, startOfToday } from "../lib/format";
  import { t } from "../lib/i18n.svelte";
  import { buildOffsets, rowAt, rowRange, stepIndex } from "../lib/windowing";

  /** Search hits carry an optional `[match]`-marked snippet on top of the page meta. */
  type Row = PageMeta & { snippet?: string };

  let searchInput = $state(app.search);
  let timer: ReturnType<typeof setTimeout> | undefined;
  /** Last value the input itself pushed into `app.search`; external changes resync the field. */
  let lastSearch = app.search;

  let selected = $state<Set<string>>(new Set());
  let anchorId = $state<string | null>(null);
  let selectAllEl: HTMLInputElement | undefined = $state();
  let tagDraft = $state("");
  let scheduleMinutes = $state(1440);
  let menu = $state<{ x: number; y: number; items: DropdownMenuItem[] } | null>(null);

  const pages = $derived(visiblePages(app.pages) as Row[]);

  /* Windowed rendering: only the rows near the viewport are in the DOM, in both
     layouts, however large the vault. Rows differ in height (wrapping tags,
     clamped notes), so each row's height is measured once it has been on
     screen; a constant estimate stands in for the rest. Spacers above and below
     (the grid's padding) keep the scrollbar honest. */
  const OVERSCAN = 600;
  const CARD_MIN = 236;
  const GRID_GAP = 14;
  let paneEl: HTMLElement | undefined = $state();
  let stageEl: HTMLElement | undefined = $state();
  let gridEl: HTMLElement | undefined = $state();
  let stageWidth = $state(0);
  let viewH = $state(typeof window === "undefined" ? 800 : window.innerHeight);
  let scrollY = $state(0);
  /** Distance from the scroll container's top edge to the grid's top edge, scroll included. */
  let gridTop = $state(0);
  /** Measured row heights; bumping `measured` tells the offsets to rebuild. */
  let heights: number[] = [];
  let measured = $state(0);
  let estimate = $state(0);
  let estimateLocked = false;

  const cols = $derived(
    app.layout === "list" ? 1 : Math.max(1, Math.floor((stageWidth + GRID_GAP) / (CARD_MIN + GRID_GAP))),
  );
  const gap = $derived(app.layout === "list" ? 0 : GRID_GAP);
  const rowCount = $derived(Math.ceil(pages.length / cols));
  const offsets = $derived.by(() => {
    void measured;
    return buildOffsets(rowCount, heights, estimate || (app.layout === "list" ? 48 : 246), gap);
  });
  const range = $derived(
    rowRange(offsets, scrollY - gridTop - OVERSCAN, scrollY - gridTop + viewH + OVERSCAN),
  );
  const shown = $derived(pages.slice(range.first * cols, (range.last + 1) * cols));
  const padTop = $derived(offsets[range.first] ?? 0);
  const padBottom = $derived(Math.max(0, (offsets[rowCount] ?? 0) - (offsets[range.last + 1] ?? 0)));

  function forgetHeights() {
    heights = [];
    estimate = 0;
    estimateLocked = false;
    measured++;
  }

  // A new search, filter, sort, layout or card width starts from fresh measurements.
  $effect(() => {
    void app.search;
    void app.folderFilter;
    void app.tagFilter;
    void app.sort;
    void app.layout;
    void cols;
    untrack(forgetHeights);
  });

  function readViewport() {
    if (!paneEl) return;
    scrollY = paneEl.scrollTop;
    viewH = paneEl.clientHeight;
    if (gridEl) gridTop = gridEl.getBoundingClientRect().top - paneEl.getBoundingClientRect().top + paneEl.scrollTop;
  }

  let scrollFrame = 0;
  function onPaneScroll() {
    if (scrollFrame) return;
    scrollFrame = requestAnimationFrame(() => {
      scrollFrame = 0;
      readViewport();
    });
  }

  $effect(() => {
    const pane = paneEl;
    if (!pane) return;
    const io = new ResizeObserver(readViewport);
    io.observe(pane);
    return () => io.disconnect();
  });

  $effect(() => {
    const stage = stageEl;
    if (!stage) return;
    const io = new ResizeObserver((entries) => {
      stageWidth = entries[0]?.contentRect.width ?? stage.clientWidth;
      readViewport();
    });
    io.observe(stage);
    return () => io.disconnect();
  });

  // After each render, record the real height of the rows on screen.
  $effect(() => {
    void shown;
    const grid = gridEl;
    const pane = paneEl;
    if (!grid || !pane) return;
    untrack(() => {
      readViewport();
      const anchorRow = rowAt(offsets, scrollY - gridTop);
      let delta = 0;
      let changed = false;
      for (let r = range.first; r <= range.last; r++) {
        const card = grid.children[(r - range.first) * cols] as HTMLElement | undefined;
        const h = card ? Math.round(card.getBoundingClientRect().height) : 0;
        if (h <= 0) continue;
        if (!estimateLocked) {
          estimate = h;
          estimateLocked = true;
          changed = true;
        }
        const before = heights[r] || estimate;
        if (heights[r] === h) continue;
        heights[r] = h;
        changed = true;
        if (r < anchorRow) delta += h - before;
      }
      if (!changed) return;
      measured++;
      if (delta !== 0) {
        void tick().then(() => {
          pane.scrollTop += delta;
          readViewport();
        });
      }
    });
  });

  const selectedIds = $derived([...selected]);
  const searching = $derived(!!app.search.trim());
  const filtersActive = $derived(!!(app.folderFilter || app.tagFilter));
  const allSelected = $derived(pages.length > 0 && pages.every((p) => selected.has(p.id)));
  const someSelected = $derived(selected.size > 0 && !allSelected);

  const heading = $derived(
    app.folderFilter ?? (app.tagFilter ? app.tagFilter : t("sidebar.all")),
  );
  const scopeFolderColor = $derived(app.folderFilter ? folderLook(app.folderFilter).color : undefined);
  const scopeTagColor = $derived(app.tagFilter ? tagColor(app.tagFilter) : undefined);

  // Relevance only means something against the backend's ranked search hits.
  const sortOptions = $derived<Array<{ value: SortKey; label: string }>>([
    ...(searching ? [{ value: "relevance" as SortKey, label: t("list.sortRelevance") }] : []),
    { value: "recent", label: t("list.sortRecent") },
    { value: "title", label: t("list.sortTitle") },
    { value: "review", label: t("list.sortReview") },
  ]);
  const sortValue = $derived<SortKey>(app.sort === "relevance" && !searching ? "recent" : app.sort);
  const scheduleOptions = $derived(
    app.review.presets.map((m) => ({ value: m, label: fmtDuration(m) })),
  );

  // Keep the field in step when a route change (goAll, sidebar, palette) resets app.search.
  $effect(() => {
    const s = app.search;
    if (s === lastSearch) return;
    lastSearch = s;
    clearTimeout(timer);
    if (searchInput !== s) searchInput = s;
  });

  // Keep the bulk selection to what is actually on screen.
  $effect(() => {
    const visible = new Set(pages.map((p) => p.id));
    if (selectedIds.some((id) => !visible.has(id))) {
      selected = new Set(selectedIds.filter((id) => visible.has(id)));
      if (anchorId && !visible.has(anchorId)) anchorId = null;
    }
  });

  // The header checkbox is "mixed" while some, but not all, visible pages are picked.
  $effect(() => {
    if (selectAllEl) selectAllEl.indeterminate = someSelected;
  });

  $effect(() => {
    const presets = app.review.presets;
    if (presets.length > 0 && !presets.includes(scheduleMinutes)) scheduleMinutes = presets[0];
  });

  onDestroy(() => {
    clearTimeout(timer);
  });

  /* ------------------------------------------------------------ choreography */

  let entryMode: "stagger" | "fresh" = entered ? "fresh" : "stagger";
  let quiet = false;
  let entryTimer: ReturnType<typeof setTimeout> | undefined;
  let quietTimer: ReturnType<typeof setTimeout> | undefined;

  function armCascade() {
    entryMode = "stagger";
    clearTimeout(entryTimer);
    entryTimer = setTimeout(() => {
      entryMode = "fresh";
      entered = true;
    }, 900);
  }

  $effect(() => {
    if (!entered && pages.length > 0) armCascade();
  });

  let filterKey: string | null = null;
  $effect.pre(() => {
    const key = `${app.folderFilter ?? ""}\u0000${app.tagFilter ?? ""}`;
    if (filterKey !== null && key !== filterKey) armCascade();
    filterKey = key;
  });

  let layoutSeen = app.layout;
  $effect.pre(() => {
    const layout = app.layout;
    if (layout === layoutSeen) return;
    layoutSeen = layout;
    quiet = true;
    clearTimeout(quietTimer);
    quietTimer = setTimeout(() => (quiet = false), 400);
  });

  function enter(node: HTMLElement, index: number) {
    if (quiet || scrollY > 8) return;
    if (entryMode === "stagger") {
      node.style.setProperty("--i", String(Math.min(index, 10)));
      node.classList.add("enter");
    } else {
      node.classList.add("fresh");
    }
  }

  function swap(_node: Element, { duration = 150 }: { duration?: number } = {}) {
    return {
      duration: reducedMotion() ? 0 : duration,
      css: (t: number) => `opacity: ${t}; pointer-events: none`,
    };
  }

  const barIn = () => ({ y: 24, duration: reducedMotion() ? 0 : 240, easing: backOut });
  const barOut = () => ({ y: 18, duration: reducedMotion() ? 0 : 140, easing: cubicIn });

  const countTween = new Tween(0, { easing: cubicOut });
  $effect(() => {
    const n = pages.length;
    const from = untrack(() => countTween.current);
    void countTween.set(n, { duration: from === 0 || reducedMotion() ? 0 : 200 });
  });

  onDestroy(() => {
    clearTimeout(entryTimer);
    clearTimeout(quietTimer);
  });

  /* ------------------------------------------------------------ search marks */

  const termRe = $derived.by(() => {
    const terms = [...app.search.matchAll(/"([^"]+)"|(\S+)/g)]
      .map((m) => m[1] ?? m[2])
      .filter((w) => w && !w.startsWith("-") && !/^[a-z]+:/i.test(w))
      .map((w) => w.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"));
    if (terms.length === 0) return null;
    terms.sort((a, b) => b.length - a.length);
    return new RegExp(`(${terms.join("|")})`, "gi");
  });

  function markParts(text: string): Array<{ text: string; mark: boolean }> {
    if (!searching || !termRe) return [{ text, mark: false }];
    return text
      .split(termRe)
      .map((s, i) => ({ text: s, mark: i % 2 === 1 }))
      .filter((part) => part.text);
  }

  function onSearch() {
    clearTimeout(timer);
    timer = setTimeout(() => {
      app.search = searchInput.trim();
      lastSearch = app.search;
      void searchLibrary();
    }, 120);
  }

  let saveName = $state<string | null>(null);
  const searchSaved = $derived(app.savedSearches.some((s) => s.query === app.search.trim()));

  async function commitSaveSearch() {
    const name = saveName?.trim();
    const query = app.search.trim();
    if (!name || !query) return;
    if (await saveSearch(name, query)) saveName = null;
  }

  function onSaveNameKey(e: KeyboardEvent) {
    if (e.key === "Enter") {
      e.preventDefault();
      void commitSaveSearch();
    } else if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      saveName = null;
    }
  }

  function clearSearch() {
    clearTimeout(timer);
    searchInput = "";
    app.search = "";
    lastSearch = "";
    void searchLibrary();
  }

  function toggleSavedSearch(query: string) {
    if (app.search.trim() === query.trim()) {
      clearSearch();
    } else {
      void runSearch(query);
    }
  }

  /* ------------------------------------------------------------- selection */

  function toggleSelect(id: string, shift: boolean) {
    const ids = pages.map((p) => p.id);
    const from = anchorId ? ids.indexOf(anchorId) : -1;
    const to = ids.indexOf(id);
    if (shift && from >= 0 && to >= 0) {
      const next = new Set(selected);
      for (let i = Math.min(from, to); i <= Math.max(from, to); i++) next.add(ids[i]);
      selected = next;
      return;
    }
    const next = new Set(selected);
    if (next.has(id)) next.delete(id);
    else next.add(id);
    selected = next;
    anchorId = id;
  }

  function toggleAll() {
    if (allSelected) {
      selected = new Set();
      anchorId = null;
    } else {
      selected = new Set(pages.map((p) => p.id));
    }
  }

  function clearSelection() {
    selected = new Set();
    anchorId = null;
  }

  function plantSelected() {
    openPlantPath({ pages: pages.filter((p) => selected.has(p.id)).map((p) => p.id) });
    clearSelection();
  }

  /* ----------------------------------------------------------- page actions */

  function titleOf(id: string): string {
    const meta = app.library.find((p) => p.id === id) ?? app.pages.find((p) => p.id === id);
    return meta?.title || t("common.untitled");
  }

  function failureDetail(errors: BulkError[]): string {
    const first = errors[0];
    if (!first) return "";
    const rest = errors.length > 1 ? ` (+${errors.length - 1})` : "";
    return `${titleOf(first.id)}: ${first.error}${rest}`;
  }

  async function revealPage(p: PageMeta) {
    try {
      await api.revealPage(p.id);
    } catch (e) {
      console.error(e);
      toast(t("list.revealFailed", { detail: errorMessage(e) }), "error");
    }
  }

  function onOpenPage(e: MouseEvent, id: string) {
    if (e.ctrlKey || e.metaKey || e.shiftKey) {
      e.preventDefault();
      toggleSelect(id, e.shiftKey);
      return;
    }
    void openPage(id);
  }

  function parseTags(): string[] {
    return [...new Set(tagDraft.split(/[,\n]/).map((s) => s.trim()).filter(Boolean))];
  }

  async function bulkTags(mode: "add" | "remove") {
    const tags = parseTags();
    if (tags.length === 0) {
      toast(t("list.tagsNone"), "error");
      return;
    }
    const ids = selectedIds;
    try {
      const result = await api.bulkUpdate(ids, mode === "add" ? { addTags: tags } : { removeTags: tags });
      if (result.errors.length > 0) {
        toast(
          t("list.tagsPartial", {
            done: result.updated.length,
            failed: result.errors.length,
            detail: failureDetail(result.errors),
          }),
          "error",
        );
      } else {
        toast(t("list.tagsDone", { count: result.updated.length }), "success");
      }
      tagDraft = "";
    } catch (e) {
      console.error(e);
      toast(t("list.tagsFailed", { detail: errorMessage(e) }), "error");
    }
  }

  async function bulkSchedule() {
    const ids = selectedIds;
    if (ids.length === 0) return;
    let done = 0;
    const errors: BulkError[] = [];
    for (const id of ids) {
      try {
        await api.scheduleReview(id, scheduleMinutes);
        done++;
      } catch (e) {
        console.error(e);
        errors.push({ id, error: errorMessage(e) });
      }
    }
    if (errors.length > 0) {
      toast(
        t("list.schedulePartial", { done, failed: errors.length, detail: failureDetail(errors) }),
        "error",
      );
    } else {
      toast(t("list.scheduled", { count: done }), "success");
    }
  }

  /* ---------------------------------------------------------------- context */

  function anchor(e: MouseEvent): { x: number; y: number } {
    e.preventDefault();
    e.stopPropagation();
    if (e.clientX === 0 && e.clientY === 0 && e.currentTarget instanceof HTMLElement) {
      const rect = e.currentTarget.getBoundingClientRect();
      return { x: rect.left + 24, y: rect.bottom };
    }
    return { x: e.clientX, y: e.clientY };
  }

  function openPageMenu(e: MouseEvent, p: Row) {
    const at = anchor(e);
    menu = {
      ...at,
      items: [
        { id: "open", label: t("common.open"), icon: "file-text", onclick: () => void openPage(p.id) },
        { id: "move", label: t("list.move"), icon: "folder", onclick: () => void movePages([p.id]) },
        { id: "duplicate", label: t("list.duplicate"), icon: "file-plus", onclick: () => void duplicatePage(p.id) },
        { id: "reveal", label: t("list.reveal"), icon: "folder-open", onclick: () => void revealPage(p) },
        { divider: true },
        { id: "trash", label: t("list.trash"), icon: "trash-2", danger: true, onclick: () => void deletePages([p.id]) },
      ],
    };
  }

  /* ------------------------------------------------------------------- drag */

  function onDragStart(e: DragEvent, p: Row) {
    if (!e.dataTransfer) return;
    const ids = selected.has(p.id) ? selectedIds : [p.id];
    e.dataTransfer.setData("application/x-herbarium-page-ids", JSON.stringify(ids));
    e.dataTransfer.setData("text/plain", ids.map((id) => titleOf(id)).join(", "));
    e.dataTransfer.effectAllowed = "move";
  }

  function snippetParts(snippet: string): Array<{ text: string; mark: boolean }> {
    const parts: Array<{ text: string; mark: boolean }> = [];
    let buffer = "";
    let mark = false;
    const flush = () => {
      if (buffer) parts.push({ text: buffer, mark });
      buffer = "";
    };
    for (const ch of snippet) {
      if (ch === "[") {
        flush();
        mark = true;
      } else if (ch === "]") {
        flush();
        mark = false;
      } else {
        buffer += ch;
      }
    }
    flush();
    return parts;
  }

  /* ------------------------------------------------------- quick actions, keys */

  const label = (p: PageMeta) => p.title || t("common.untitled");

  function dueTone(next: number | null | undefined): "rose" | "amber" | "muted" {
    if (next == null) return "muted";
    const today = startOfToday();
    if (next < today) return "rose";
    return next < today + 86_400_000 ? "amber" : "muted";
  }

  async function scheduleOne(id: string, minutes: number) {
    try {
      await api.scheduleReview(id, minutes);
      toast(t("list.scheduled", { count: 1 }), "success");
    } catch (e) {
      console.error(e);
      toast(t("list.scheduleFailed", { detail: errorMessage(e) }), "error");
    }
  }

  function openScheduleMenu(at: { x: number; y: number }, p: Row) {
    if (app.review.presets.length === 0) return;
    menu = {
      ...at,
      items: [
        { header: true, label: t("list.scheduleLabel") },
        ...app.review.presets.map((m) => ({
          id: `in-${m}`,
          label: fmtDuration(m),
          icon: "calendar-clock" as const,
          onclick: () => void scheduleOne(p.id, m),
        })),
      ],
    };
  }

  async function focusCard(index: number) {
    const pane = paneEl;
    const id = pages[index]?.id;
    if (!pane || !id) return;
    readViewport();
    const row = Math.floor(index / cols);
    const top = gridTop + offsets[row];
    const bottom = top + (heights[row] || estimate || 0);
    if (top < pane.scrollTop + 8) pane.scrollTop = Math.max(0, top - 24);
    else if (bottom > pane.scrollTop + pane.clientHeight) pane.scrollTop = bottom - pane.clientHeight + 24;
    readViewport();
    await tick();
    gridEl?.querySelector<HTMLElement>(`[data-id="${CSS.escape(id)}"] .open-overlay`)?.focus();
  }

  function onCardKey(e: KeyboardEvent, p: Row) {
    const target = e.target as HTMLElement;
    if (!target.classList.contains("open-overlay") || e.ctrlKey || e.metaKey || e.altKey) return;
    const dir = { ArrowUp: "up", ArrowDown: "down", ArrowLeft: "left", ArrowRight: "right" }[e.key] as
      | "up"
      | "down"
      | "left"
      | "right"
      | undefined;
    if (dir) {
      e.preventDefault();
      const next = stepIndex(pages.findIndex((q) => q.id === p.id), dir, cols, pages.length);
      if (next !== null) void focusCard(next);
    } else if (e.key.toLowerCase() === "x" && !e.shiftKey) {
      e.preventDefault();
      toggleSelect(p.id, false);
    } else if (e.key.toLowerCase() === "s" && !e.shiftKey) {
      e.preventDefault();
      const r = target.getBoundingClientRect();
      openScheduleMenu({ x: r.left + 24, y: r.bottom }, p);
    } else if (e.key === "Delete") {
      e.preventDefault();
      void deletePages([p.id]);
    } else if (e.key === "Escape" && selected.size > 0) {
      e.stopPropagation();
      clearSelection();
    }
  }

  function onWindowKey(e: KeyboardEvent) {
    if (e.defaultPrevented || !(e.ctrlKey || e.metaKey) || e.shiftKey || e.altKey) return;
    if (e.key.toLowerCase() !== "a" || pages.length === 0) return;
    const el = e.target as HTMLElement | null;
    if (el && (el.isContentEditable || /^(INPUT|TEXTAREA|SELECT)$/.test(el.tagName))) return;
    if (document.querySelector('[aria-modal="true"]')) return;
    e.preventDefault();
    selected = new Set(pages.map((p) => p.id));
  }
</script>

<svelte:window onkeydown={onWindowKey} />

{#snippet marked(text: string)}
  {#each markParts(text) as part, i (i)}{#if part.mark}<mark>{part.text}</mark>{:else}{part.text}{/if}{/each}
{/snippet}

<section class="view-shell" aria-label={t("list.label")}>
  <!-- Flat Sticky Swiss Toolbar -->
  <header class="view-bar lib-bar">
    <div class="scope-crumb">
      {#if app.folderFilter}
        <span class="scope-icon" data-color={scopeFolderColor}>
          <Icon name="folder" size={14} />
        </span>
      {:else if app.tagFilter}
        <span class="scope-icon" data-color={scopeTagColor}>
          <Icon name="hash" size={14} />
        </span>
      {:else}
        <span class="scope-icon">
          <Icon name="files" size={14} />
        </span>
      {/if}

      <h1 class="display scope-title ellipsis" title={heading}>
        {#if app.tagFilter}#{/if}{heading}
      </h1>

      {#if app.busy}
        <span class="spinner bar-spin" aria-hidden="true"></span>
      {:else if !(app.busy && app.pages.length === 0)}
        <span class="scope-count mono-num">{Math.round(countTween.current)}</span>
      {/if}

      {#if filtersActive}
        <button type="button" class="btn btn-xs btn-ghost clear-filter-btn" onclick={clearFilters}>
          <Icon name="x" size={10} />
          <span>{t("list.clearFilters")}</span>
        </button>
      {/if}
    </div>

    <div class="search-cluster">
      <div class="search">
        <Icon name="search" size={13} class="search-icon" />
        <input
          id="page-search"
          type="text"
          bind:value={searchInput}
          oninput={onSearch}
          placeholder={t("list.searchPlaceholder")}
          aria-label={t("list.searchLabel")}
          title={t("search.filtersHelp")}
          spellcheck="false"
          autocomplete="off"
        />
        {#if searchInput}
          <button type="button" class="clear" aria-label={t("list.clearSearch")} onclick={clearSearch}>
            <Icon name="x" size={11} />
          </button>
        {:else}
          <kbd class="kbd slash">/</kbd>
        {/if}
      </div>

      {#if saveName !== null}
        <!-- svelte-ignore a11y_autofocus -->
        <input
          class="save-name"
          type="text"
          bind:value={saveName}
          onkeydown={onSaveNameKey}
          onblur={() => (saveName = null)}
          placeholder={t("search.namePlaceholder")}
          aria-label={t("search.nameLabel")}
          maxlength="80"
          autofocus
        />
      {:else if searching && !searchSaved}
        <button
          type="button"
          class="btn btn-sm btn-subtle"
          onclick={() => (saveName = app.search.trim())}
          title={t("search.saveHint")}
        >
          <Icon name="plus" size={11} />
          <span>{t("search.save")}</span>
        </button>
      {/if}
    </div>

    <div class="tools">
      <Select
        value={sortValue}
        options={sortOptions}
        icon="arrow-up-down"
        ariaLabel={t("list.sort")}
        onchange={(val) => setSort(val)}
        size="sm"
      />

      <div class="seg" role="group" aria-label={t("list.layout")}>
        <button
          type="button"
          class="seg-btn"
          class:active={app.layout === "grid"}
          aria-pressed={app.layout === "grid"}
          title={t("list.grid")}
          onclick={() => setLayout("grid")}
        >
          <Icon name="layout-grid" size={13} />
        </button>
        <button
          type="button"
          class="seg-btn"
          class:active={app.layout === "list"}
          aria-pressed={app.layout === "list"}
          title={t("list.list")}
          onclick={() => setLayout("list")}
        >
          <Icon name="rows-3" size={13} />
        </button>
      </div>

      <button type="button" class="btn btn-sm btn-primary" onclick={() => (app.importOpen = true)}>
        <Icon name="plus" size={12} />
        <span>{t("list.import")}</span>
      </button>
    </div>
  </header>

  {#if app.savedSearches.length > 0}
    <div class="saved-strip" role="region" aria-label={t("sidebar.savedSearches")}>
      <span class="saved-label"><Icon name="search" size={11} /></span>
      <div class="saved-pills">
        {#each app.savedSearches as s (s.name)}
          {@const active = app.search.trim() === s.query.trim()}
          <button
            type="button"
            class="saved-pill"
            class:active
            title={s.query}
            onclick={() => toggleSavedSearch(s.query)}
          >
            <span class="ellipsis">{s.name}</span>
          </button>
        {/each}
      </div>
    </div>
  {/if}

  <div class="view-scroll" bind:this={paneEl} onscroll={onPaneScroll}>
    <div class="inner" class:list-inner={app.layout === "list"}>
      {#if app.loadError && pages.length > 0}
        <div class="error-banner" role="status">
          <Icon name="info" size={14} />
          <span class="error-text">{t("list.loadFailed")} <em>{app.loadError}</em></span>
          <button type="button" class="btn btn-ghost btn-sm" onclick={() => void reloadPages()}>
            {t("list.retry")}
          </button>
        </div>
      {/if}

      {#if app.busy && app.pages.length === 0}
        <div class="grid" class:list={app.layout === "list"} aria-hidden="true">
          {#each Array(8) as _, i (i)}
            <div class="skel"></div>
          {/each}
        </div>
      {:else if app.loadError && pages.length === 0}
        <div class="empty">
          <span class="empty-icon danger"><Icon name="info" size={18} /></span>
          <strong>{t("list.loadFailed")}</strong>
          <span class="detail">{app.loadError}</span>
          <button type="button" class="btn btn-sm" onclick={() => void reloadPages()}>
            {t("list.retry")}
          </button>
        </div>
      {:else if pages.length === 0}
        <div class="empty" in:fade={{ duration: reducedMotion() ? 0 : 160 }}>
          <span class="empty-icon">
            <Icon name={app.search ? "search" : filtersActive ? "folder" : "files"} size={18} />
          </span>
          <strong>
            {app.search
              ? t("list.noMatch", { query: app.search })
              : filtersActive
                ? t("list.emptyFilter")
                : t("list.empty")}
          </strong>
          <span>
            {app.search
              ? t("list.noMatchHint")
              : filtersActive
                ? t("list.emptyFilterHint")
                : t("list.emptyHint")}
          </span>
          <div class="empty-actions">
            {#if app.search}
              <button type="button" class="btn btn-sm" onclick={clearSearch}>{t("list.clearSearch")}</button>
            {/if}
            {#if filtersActive}
              <button type="button" class="btn btn-sm" onclick={clearFilters}>{t("list.clearFilters")}</button>
            {:else if !app.search}
              <button type="button" class="btn btn-primary btn-sm" onclick={() => (app.importOpen = true)}>
                <Icon name="plus" size={12} />
                <span>{t("list.importPage")}</span>
                <kbd class="kbd">I</kbd>
              </button>
            {/if}
          </div>
        </div>
      {:else}
        <div class="stage" bind:this={stageEl}>
          {#key app.layout}
            <div
              class="grid"
              bind:this={gridEl}
              style:padding-top="{padTop}px"
              style:padding-bottom="{padBottom}px"
              class:list={app.layout === "list"}
              class:selecting={selected.size > 0}
              in:swap
              out:swap
            >
              {#each shown as p, i (p.id)}
                {@const index = range.first * cols + i}
                {@const due = dueInfo(p.nextReview)}
                {@const tone = dueTone(p.nextReview)}
                {@const selectedRow = selected.has(p.id)}
                <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
                <article
                  class="page"
                  class:selected={selectedRow}
                  use:enter={index}
                  aria-posinset={index + 1}
                  aria-setsize={pages.length}
                  data-id={p.id}
                  draggable="true"
                  ondragstart={(e) => onDragStart(e, p)}
                  oncontextmenu={(e) => openPageMenu(e, p)}
                  onkeydown={(e) => onCardKey(e, p)}
                >
                  <button
                    type="button"
                    class="open-overlay"
                    aria-label={label(p)}
                    onclick={(e) => onOpenPage(e, p.id)}
                  ></button>

                  {#if app.layout === "grid"}
                    <div
                      class="preview"
                      class:no-preview={!app.previews[p.id]}
                      aria-hidden="true"
                    >
                      <div class="preview-inner">
                        {#if app.previews[p.id]}
                          <Miniature digest={app.previews[p.id]} />
                        {:else if p.ext?.look?.icon}
                          <span class="placeholder-emoji">{p.ext.look.icon}</span>
                        {:else}
                          <div class="placeholder-lines">
                            <span class="pl-title"></span>
                            <span class="pl-line w-85"></span>
                            <span class="pl-line w-92"></span>
                            <span class="pl-line w-62"></span>
                          </div>
                        {/if}
                      </div>
                    </div>
                  {/if}

                  <div class="page-open">
                    <span class="thumb">
                      <PageIcon page={p} size={14} />
                    </span>

                    <span class="page-body">
                      <span class="page-title">{@render marked(label(p))}</span>
                      {#if searching && p.snippet}
                        <span class="note snippet">
                          {#each snippetParts(p.snippet) as part, j (j)}
                            {#if part.mark}<mark>{part.text}</mark>{:else}{part.text}{/if}
                          {/each}
                        </span>
                      {:else if p.note}
                        <span class="note">{@render marked(p.note)}</span>
                      {/if}
                      {#if app.layout === "grid" || (p.folder && p.folder !== app.folderFilter) || p.tags.length > 0}
                        <span class="meta">
                          {#if p.folder && p.folder !== app.folderFilter}
                            <button
                              type="button"
                              class="loc chip-link"
                              style:color={folderLook(p.folder).color ? `var(--c-${folderLook(p.folder).color})` : undefined}
                              title={t("list.showFolder", { folder: p.folder })}
                              onclick={() => void showFolder(p.folder!)}
                            >
                              <Icon name="folder" size={10} />
                              <span class="ellipsis">{p.folder}</span>
                            </button>
                          {/if}
                          {#each p.tags.slice(0, 3) as tag (tag)}
                            <button
                              type="button"
                              class="tag-link chip-link"
                              data-color={tagColor(tag)}
                              title={t("list.showTag", { tag })}
                              onclick={() => void showTag(tag)}
                              oncontextmenu={(e) => {
                                e.preventDefault();
                                e.stopPropagation();
                                app.lookEdit = { kind: "tag", key: tag };
                              }}
                            >
                              #{tag}
                            </button>
                          {/each}
                          {#if p.tags.length > 3}
                            <span class="tag-more">+{p.tags.length - 3}</span>
                          {/if}
                          {#if app.layout === "grid"}
                            <span class="leaf-slot"><VitalityLeaf meta={p} size={13} /></span>
                          {/if}
                        </span>
                      {/if}
                    </span>
                  </div>

                  <span class="page-side">
                    <label class="check">
                      <input
                        type="checkbox"
                        class="cbx"
                        checked={selectedRow}
                        onclick={(e) => toggleSelect(p.id, e.shiftKey)}
                        aria-label={t("list.select", { title: label(p) })}
                      />
                    </label>
                    {#if app.layout === "list"}
                      <span class="leaf-col"><VitalityLeaf meta={p} size={13} /></span>
                    {/if}
                    <span class="due-slot">
                      {#if due}
                        <span class="due mono-num" data-tone={tone}>
                          <span class="due-dot" aria-hidden="true"></span>
                          <span>{due.label}</span>
                        </span>
                      {/if}
                    </span>
                    {#if app.layout === "list"}
                      <span class="date-col mono-num">{fmtDate(p.updatedAt)}</span>
                    {/if}
                  </span>

                  <span class="quick">
                    <button
                      type="button"
                      class="btn btn-sm btn-icon"
                      aria-label={t("list.scheduleFor", { title: label(p) })}
                      title={`${t("list.schedule")} (S)`}
                      aria-haspopup="menu"
                      disabled={app.review.presets.length === 0}
                      onclick={(e) => openScheduleMenu(anchor(e), p)}
                    >
                      <Icon name="calendar-clock" size={13} />
                    </button>
                    <button
                      type="button"
                      class="btn btn-sm btn-icon"
                      aria-label={t("list.moreFor", { title: label(p) })}
                      title={t("list.menu")}
                      aria-haspopup="menu"
                      onclick={(e) => openPageMenu(e, p)}
                    >
                      <Icon name="dots-three" size={13} />
                    </button>
                  </span>
                </article>
              {/each}
            </div>
          {/key}
        </div>
      {/if}

      {#if selectedIds.length > 0}
        <div class="bulk-dock" role="group" aria-label={t("list.bulk")} in:fly={barIn()} out:fly={barOut()}>
          <div class="bulk-left">
            <label class="bulk-all">
              <input
                type="checkbox"
                class="cbx"
                bind:this={selectAllEl}
                checked={allSelected}
                onchange={toggleAll}
                aria-label={t("list.selectAll")}
              />
            </label>
            <span class="bulk-badge mono-num">{selectedIds.length}</span>
            <span class="bulk-count">{t("list.selected", { count: selectedIds.length })}</span>
          </div>

          <span class="bulk-sep" aria-hidden="true"></span>

          <div class="bulk-actions">
            <button type="button" class="btn btn-sm" onclick={plantSelected}>
              <Icon name="tree-structure" size={13} />
              <span>{t("list.bulkPlant")}</span>
            </button>
            <button type="button" class="btn btn-sm" onclick={() => void movePages(selectedIds)}>
              <Icon name="folder" size={13} />
              <span>{t("list.move")}</span>
            </button>

            <div class="bulk-tag-group">
              <input
                type="text"
                bind:value={tagDraft}
                placeholder={t("list.tagsPlaceholder")}
                aria-label={t("list.tagsLabel")}
                spellcheck="false"
                autocomplete="off"
              />
              <button type="button" class="btn btn-sm" onclick={() => void bulkTags("add")} title={t("list.addTags")}>
                <Icon name="plus" size={11} />
                <span>{t("list.addTags")}</span>
              </button>
              <button type="button" class="btn btn-sm" onclick={() => void bulkTags("remove")} title={t("list.removeTags")}>
                <Icon name="minus" size={11} />
              </button>
            </div>

            <div class="schedule">
              <Select
                value={scheduleMinutes}
                options={scheduleOptions}
                ariaLabel={t("list.scheduleLabel")}
                onchange={(val) => (scheduleMinutes = val)}
                size="sm"
                align="right"
                disabled={scheduleOptions.length === 0}
              />
              <button
                type="button"
                class="btn btn-sm"
                disabled={scheduleOptions.length === 0}
                onclick={() => void bulkSchedule()}
              >
                <Icon name="calendar-clock" size={13} />
                <span>{t("list.schedule")}</span>
              </button>
            </div>

            <button type="button" class="btn btn-sm btn-danger" onclick={() => void deletePages(selectedIds)}>
              <Icon name="trash-2" size={13} />
              <span>{t("list.trash")}</span>
            </button>
            <button
              type="button"
              class="btn btn-ghost btn-sm btn-icon"
              aria-label={t("list.clearSelection")}
              title={t("list.clearSelection")}
              onclick={clearSelection}
            >
              <Icon name="x" size={13} />
            </button>
          </div>
        </div>
      {/if}
    </div>
  </div>
</section>

{#if menu}
  <ContextMenu
    x={menu.x}
    y={menu.y}
    items={menu.items}
    ariaLabel={t("list.menu")}
    onclose={() => (menu = null)}
  />
{/if}

<style>
  /* ---- Sticky Flat Toolbar ---- */
  .lib-bar {
    gap: 10px 14px;
    flex-wrap: wrap;
    padding-top: 6px;
    padding-bottom: 6px;
  }

  .scope-crumb {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    max-width: 300px;
  }

  .scope-icon {
    flex: none;
    display: inline-flex;
    align-items: center;
    color: var(--muted);
  }
  .scope-icon[data-color] {
    color: var(--chip-ink);
  }

  .scope-title {
    font-size: var(--fs-md);
    font-weight: 560;
    min-width: 0;
  }

  .scope-count {
    font-size: var(--fs-xs);
    color: var(--muted);
  }

  .bar-spin {
    width: 13px;
    height: 13px;
  }

  .clear-filter-btn {
    flex: none;
  }

  .search-cluster {
    display: flex;
    align-items: center;
    gap: 8px;
    flex: 1 1 200px;
    max-width: 400px;
  }

  .search {
    position: relative;
    display: flex;
    align-items: center;
    flex: 1;
    min-width: 180px;
  }
  .search :global(.search-icon) {
    position: absolute;
    left: 9px;
    color: var(--muted);
    pointer-events: none;
  }
  .search input {
    width: 100%;
    height: 28px;
    min-height: 28px;
    padding: 0 32px 0 28px;
    background: var(--sunken);
    border-color: var(--border);
    font-size: var(--fs-xs);
  }
  .search input:hover {
    border-color: var(--border-strong);
  }
  .search input:focus {
    background: var(--bg);
    border-color: var(--accent);
  }
  .save-name {
    width: 160px;
    height: 28px;
    min-height: 28px;
    font-size: var(--fs-xs);
  }
  .slash {
    position: absolute;
    right: 6px;
    pointer-events: none;
  }
  .clear {
    position: absolute;
    right: 4px;
    width: 20px;
    height: 20px;
    display: grid;
    place-items: center;
    border-radius: var(--radius-xs);
    color: var(--muted);
  }
  .clear:hover {
    background: var(--surface-hover);
    color: var(--text);
  }

  .tools {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-left: auto;
  }

  /* ---- Saved Search Strip ---- */
  .saved-strip {
    flex: none;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 20px;
    background: var(--bg);
    border-bottom: 1px solid var(--border);
    overflow-x: auto;
  }
  .saved-label {
    flex: none;
    display: inline-flex;
    color: var(--muted);
  }
  .saved-pills {
    display: flex;
    align-items: center;
    gap: 5px;
    min-width: 0;
  }
  .saved-pill {
    display: inline-flex;
    align-items: center;
    max-width: 180px;
    height: 22px;
    padding: 0 8px;
    border: 1px solid var(--border);
    border-radius: var(--radius-xs);
    background: transparent;
    color: var(--muted-strong);
    font-size: var(--fs-2xs);
    font-weight: 500;
    transition:
      background var(--t-fast) var(--ease-out),
      border-color var(--t-fast) var(--ease-out),
      color var(--t-fast) var(--ease-out);
  }
  .saved-pill:hover {
    background: var(--surface-hover);
    border-color: var(--border-strong);
    color: var(--text);
  }
  .saved-pill.active {
    background: var(--surface-active);
    border-color: var(--border-hover);
    color: var(--text);
  }

  /* ---- Main Container ---- */
  .inner {
    width: 100%;
    max-width: 1220px;
    margin: 0 auto;
    padding: 20px 24px 88px;
    display: flex;
    flex-direction: column;
    gap: 16px;
  }
  .inner.list-inner {
    max-width: none;
    padding: 0 0 88px;
    gap: 0;
  }

  .error-banner {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 14px;
    border: 1px solid var(--danger-border);
    border-radius: var(--radius-sm);
    background: var(--danger-soft);
    color: var(--danger);
    font-size: var(--fs-sm);
  }
  .list-inner .error-banner {
    margin: 12px 20px;
  }
  .error-banner .error-text {
    flex: 1;
    min-width: 0;
    display: flex;
    gap: 6px;
    align-items: baseline;
    flex-wrap: wrap;
  }
  .error-banner em {
    font-style: normal;
    opacity: 0.85;
    overflow-wrap: anywhere;
  }
  .empty .detail {
    color: var(--text-soft);
    overflow-wrap: anywhere;
    max-width: 44ch;
  }
  .empty .danger {
    background: var(--danger-soft);
    border-color: var(--danger-border);
    color: var(--danger);
  }

  /* ---- Floating Bulk Action Dock ---- */
  .bulk-dock {
    position: sticky;
    bottom: 18px;
    z-index: var(--z-sticky);
    align-self: center;
    width: fit-content;
    max-width: calc(100% - 32px);
    display: flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
    padding: 7px 11px;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-md);
    background: var(--surface);
    box-shadow: var(--shadow);
  }
  .bulk-left {
    display: inline-flex;
    align-items: center;
    gap: 8px;
  }
  .bulk-all,
  .check {
    display: inline-flex;
    align-items: center;
  }
  .bulk-badge {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 20px;
    height: 19px;
    padding: 0 6px;
    border-radius: var(--radius-xs);
    background: var(--surface-active);
    color: var(--text);
    font-size: var(--fs-2xs);
    font-weight: 600;
  }
  .bulk-count {
    font-size: var(--fs-xs);
    font-weight: 500;
    color: var(--text-soft);
    white-space: nowrap;
  }
  .bulk-sep {
    width: 1px;
    height: 18px;
    background: var(--border);
  }
  .bulk-actions {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }
  .bulk-tag-group {
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }
  .bulk-tag-group input {
    width: 116px;
    height: 26px;
    min-height: 26px;
    padding: 0 8px;
    font-size: var(--fs-xs);
    background: var(--bg);
  }
  .schedule {
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }

  /* ---- Grid: Crisp Flat Low-Radius Tiles ---- */
  .stage {
    display: grid;
  }
  .grid {
    grid-area: 1 / 1;
    min-width: 0;
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(236px, 1fr));
    gap: 14px;
    align-content: start;
  }

  .page {
    position: relative;
    display: flex;
    flex-direction: column;
    min-width: 0;
    background: var(--bg);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    transition:
      border-color var(--t-fast) var(--ease-out),
      background var(--t-fast) var(--ease-out);
  }
  .page:hover {
    border-color: var(--border-hover);
  }
  .grid:not(.list) .page {
    overflow: hidden;
  }

  .page:global(.enter) {
    animation: card-in var(--t-enter) var(--ease-out) backwards;
    animation-delay: calc(var(--i, 0) * 26ms);
  }
  .page:global(.fresh) {
    animation: card-fade var(--t-fast) var(--ease-out) backwards;
  }
  @keyframes card-in {
    from {
      opacity: 0;
      transform: translateY(5px);
    }
  }
  @keyframes card-fade {
    from {
      opacity: 0;
    }
  }

  .page.selected {
    border-color: var(--accent);
  }
  .page.selected .page-open {
    background: var(--accent-soft);
  }

  .open-overlay {
    position: absolute;
    inset: 0;
    z-index: 0;
    border: none;
    background: transparent;
    border-radius: inherit;
    cursor: pointer;
  }
  .open-overlay:focus-visible {
    outline: 1.5px solid var(--focus-ring);
    outline-offset: -1.5px;
  }

  .page-open {
    position: relative;
    z-index: 1;
    pointer-events: none;
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 6px;
    padding: 11px 13px 12px;
    text-align: left;
    border-radius: inherit;
  }
  .grid:not(.list) .page-open {
    border-radius: 0;
  }
  .grid:not(.list) .thumb {
    display: none;
  }
  .thumb {
    flex: none;
    display: inline-flex;
  }

  .page-body {
    flex: 1;
    width: 100%;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .page-title {
    font-family: var(--font);
    font-size: var(--fs-sm);
    font-weight: 540;
    line-height: 1.32;
    letter-spacing: -0.01em;
    color: var(--text);
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
    overflow-wrap: anywhere;
  }

  .note {
    font-size: var(--fs-xs);
    line-height: 1.48;
    color: var(--muted);
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
    overflow-wrap: anywhere;
  }

  mark {
    background: var(--warn-soft);
    color: var(--text);
    border-radius: 2px;
    padding: 0 1px;
    -webkit-box-decoration-break: clone;
    box-decoration-break: clone;
  }

  .meta {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
    margin-top: auto;
    padding-top: 6px;
  }
  .page-open .meta {
    pointer-events: none;
  }

  .loc {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    max-width: 126px;
    min-width: 0;
    font-size: var(--fs-2xs);
    color: var(--muted);
  }
  .loc :global(svg) {
    flex: none;
  }
  .chip-link {
    pointer-events: auto;
    cursor: pointer;
  }
  button.loc.chip-link {
    font-family: inherit;
    transition: color var(--t-fast) var(--ease-out);
  }
  button.loc.chip-link:hover {
    color: var(--text);
  }

  .tag-link {
    display: inline-flex;
    align-items: center;
    font-size: var(--fs-2xs);
    color: var(--muted);
    transition: color var(--t-fast) var(--ease-out);
  }
  .tag-link[data-color] {
    color: var(--chip-ink);
  }
  .tag-link:hover {
    color: var(--text);
  }
  .tag-more {
    font-size: var(--fs-2xs);
    color: var(--muted);
  }

  .page-side {
    position: absolute;
    z-index: 2;
    top: 7px;
    right: 7px;
    left: 7px;
    display: flex;
    justify-content: flex-end;
    align-items: center;
    gap: 4px;
    pointer-events: none;
  }
  .page-side > :global(*) {
    pointer-events: auto;
  }

  .check {
    margin-right: auto;
    display: grid;
    place-items: center;
    width: 22px;
    height: 22px;
    border-radius: var(--radius-xs);
    background: var(--bg);
    border: 1px solid var(--border);
    opacity: 0;
    transition: opacity var(--t-fast) var(--ease-out);
  }
  .page:hover .check,
  .page:focus-within .check,
  .page.selected .check,
  .selecting .check {
    opacity: 1;
  }

  /* Crisp flat checkbox */
  .cbx {
    appearance: none;
    -webkit-appearance: none;
    position: relative;
    width: 14px;
    height: 14px;
    margin: 0;
    border: 1px solid var(--border-input);
    border-radius: 3px;
    background: var(--bg);
    cursor: pointer;
    transition:
      background var(--t-fast) var(--ease-out),
      border-color var(--t-fast) var(--ease-out);
  }
  .cbx:hover {
    border-color: var(--border-input-hover);
  }
  .cbx:checked,
  .cbx:indeterminate {
    background: var(--accent-fill);
    border-color: var(--accent-fill);
  }
  .cbx::after {
    content: "";
    position: absolute;
    inset: 1px;
    background: var(--on-accent);
    -webkit-mask: var(--tick) center / 10px no-repeat;
    mask: var(--tick) center / 10px no-repeat;
    --tick: url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 256 256'%3E%3Cpath d='M232.49 80.49l-128 128a12 12 0 0 1-17 0l-56-56a12 12 0 1 1 17-17L96 183 215.51 63.51a12 12 0 0 1 17 17Z'/%3E%3C/svg%3E");
    transform: scale(0);
    transition: transform 180ms var(--ease-out);
  }
  .cbx:checked::after,
  .cbx:indeterminate::after {
    transform: scale(1);
  }
  .cbx:indeterminate::after {
    --tick: url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 256 256'%3E%3Cpath d='M228 128a12 12 0 0 1-12 12H40a12 12 0 0 1 0-24h176a12 12 0 0 1 12 12Z'/%3E%3C/svg%3E");
  }

  /* Whisper-quiet minimal corner status tag on grid tiles */
  .due {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 10.5px;
    line-height: 1.2;
    color: var(--muted-strong);
    white-space: nowrap;
  }
  .due-dot {
    width: 5px;
    height: 5px;
    border-radius: 50%;
    flex: none;
    background: var(--muted);
  }
  .due[data-tone="rose"] .due-dot {
    background: var(--danger);
  }
  .due[data-tone="amber"] .due-dot {
    background: var(--warn);
  }
  .grid:not(.list) .due {
    padding: 2px 6px;
    border-radius: var(--radius-xs);
    background: var(--bg);
    border: 1px solid var(--border);
  }
  .due-slot {
    display: flex;
    justify-content: flex-end;
  }
  .leaf-slot {
    margin-left: auto;
    display: flex;
    align-items: center;
    pointer-events: auto;
  }
  .leaf-col {
    width: 18px;
    display: grid;
    place-items: center;
  }
  .date-col {
    display: none;
  }

  /* Hover quick actions over the preview corner */
  .quick {
    position: absolute;
    z-index: 2;
    right: 7px;
    top: 84px;
    display: flex;
    gap: 4px;
    opacity: 0;
    pointer-events: none;
    transition: opacity var(--t-fast) var(--ease-out);
  }
  .page:hover .quick,
  .page:focus-within .quick {
    opacity: 1;
    pointer-events: auto;
  }
  .quick .btn {
    background: var(--bg);
    border: 1px solid var(--border-strong);
    color: var(--muted-strong);
  }
  .quick .btn:hover:not(:disabled) {
    background: var(--surface-hover);
    color: var(--text);
  }

  /* ---- Preview Viewport (Flat hairline frame, zero dot-grid) ---- */
  .preview {
    height: 116px;
    border-bottom: 1px solid var(--border);
    overflow: hidden;
    background: var(--raised);
    pointer-events: none;
  }
  .list .preview {
    display: none;
  }
  .preview-inner {
    width: 100%;
    height: 100%;
  }
  .preview.no-preview {
    background: var(--raised);
  }
  .no-preview .preview-inner {
    display: flex;
    align-items: center;
    justify-content: center;
  }
  .placeholder-lines {
    width: 100%;
    height: 100%;
    padding: 20px 22px;
    display: flex;
    flex-direction: column;
    justify-content: center;
    gap: 8px;
  }
  .pl-title {
    display: block;
    width: 44%;
    height: 5px;
    border-radius: 2px;
    background: var(--border-strong);
  }
  .pl-line {
    display: block;
    height: 3.5px;
    border-radius: 2px;
    background: var(--border);
  }
  .pl-line.w-85 {
    width: 85%;
  }
  .pl-line.w-92 {
    width: 92%;
  }
  .pl-line.w-62 {
    width: 62%;
  }
  .placeholder-emoji {
    font-size: var(--fs-2xl);
    line-height: 1;
  }

  /* ---- List View: Full-Bleed Hairline-Divided Linear Rows ---- */
  .grid.list {
    grid-template-columns: 1fr;
    gap: 0;
  }
  .list .page {
    flex-direction: row;
    align-items: center;
    border: none;
    border-bottom: 1px solid var(--border-subtle);
    border-radius: 0;
    background: transparent;
    padding: 0 16px;
  }
  .list .page:hover {
    background: var(--surface-hover);
  }
  .list .page.selected {
    background: var(--surface-active);
  }
  .list .page.selected .page-open {
    background: transparent;
  }
  .list .page-open {
    flex-direction: row;
    align-items: center;
    gap: 10px;
    padding: 9px 10px;
  }
  .list .page-body {
    flex-direction: row;
    align-items: center;
    gap: 10px;
  }
  .list .page-title {
    flex: 0 1 auto;
    min-width: 0;
    font-weight: 480;
    letter-spacing: 0;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    display: block;
  }
  .list .note {
    flex: 1 3 0;
    min-width: 0;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    display: block;
    font-size: var(--fs-xs);
    color: var(--muted);
  }
  .list .meta {
    flex: none;
    margin-top: 0;
    margin-left: auto;
    padding-top: 0;
    flex-wrap: nowrap;
    gap: 8px;
  }
  .list .page-side {
    display: contents;
  }
  .list .check {
    order: -1;
    position: relative;
    z-index: 2;
    flex: none;
    margin: 0;
    background: transparent;
    border-color: transparent;
  }
  .list .leaf-col {
    position: relative;
    z-index: 2;
    flex: none;
    margin-right: 12px;
  }
  .list .due-slot {
    position: relative;
    z-index: 2;
    flex: none;
    width: 104px;
    margin-right: 10px;
  }
  .list .due[data-tone="rose"] {
    color: var(--danger);
  }
  .list .due[data-tone="amber"] {
    color: var(--warn);
  }
  .list .due[data-tone="muted"] {
    color: var(--muted);
  }
  .list .due-dot {
    display: none;
  }
  .list .date-col {
    display: block;
    position: relative;
    z-index: 2;
    flex: none;
    width: 76px;
    margin-right: 8px;
    font-size: var(--fs-2xs);
    color: var(--muted);
    text-align: right;
  }
  .list .quick {
    position: static;
    flex: none;
    padding-right: 2px;
    opacity: 0;
    pointer-events: auto;
  }
  .list .quick .btn {
    background: transparent;
    border-color: transparent;
  }
  .list .quick .btn:hover:not(:disabled) {
    background: var(--surface-active);
    border-color: transparent;
  }
  .list .page:hover .quick,
  .list .page:focus-within .quick {
    opacity: 1;
  }

  /* ---- Skeletons & Empty Actions ---- */
  .skel {
    height: 224px;
    border-radius: var(--radius);
    border: 1px solid var(--border);
    background: var(--raised);
    animation: pulse 1.5s ease-in-out infinite;
  }
  .list .skel {
    height: 44px;
    border: none;
    border-bottom: 1px solid var(--border-subtle);
    border-radius: 0;
    background: transparent;
  }
  @keyframes pulse {
    50% {
      opacity: 0.45;
    }
  }

  .empty-actions {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 8px;
    margin-top: 10px;
  }
  .empty-actions .btn {
    margin-top: 0;
  }
</style>
