<script lang="ts">
  import { publishSite } from "../lib/exports";
  import { folderLook } from "../lib/appearance";
  import { onMount, tick, untrack } from "svelte";
  import { flip } from "svelte/animate";
  import { slide } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import { compareTitles } from "../lib/collate";
  import { slideIndicator } from "../lib/motion";
  import {
    app,
    clearFilters,
    deletePages,
    dueLabel,
    duplicatePage,
    errorMessage,
    goAll,
    runSearch,
    deleteSavedSearch,
    openInPath,
    openPlantPath,
    renamePath,
    deletePath,
    movePageInPath,
    setPageInPath,
    goView,
    inFolder,
    movePages,
    openPage,
    openSplit,
    openPathView,
    pendingFiles,
    refreshAll,
    reloadPages,
    showFolder,
    showTag,
    switchVault,
    toast,
  } from "../lib/state.svelte";
  import { api } from "../lib/api";
  import { pathGrowth } from "../lib/grove";
  import Icon from "../lib/Icon.svelte";
  import Logo from "../lib/Logo.svelte";
  import { modKey, vaultLabels, vaultName as nameOf } from "../lib/format";
  import { t } from "../lib/i18n.svelte";
  import { currentEditor, loadEditors } from "../lib/editors.svelte";
  import { confirmAction } from "../lib/confirm.svelte";
  import { pickFolder } from "../lib/folder-picker.svelte";
  import { shortcutHint } from "../lib/shortcuts";
  import type { PageMeta } from "../lib/types";
  import ContextMenu from "./ContextMenu.svelte";
  import DropdownMenu, { type DropdownMenuItem } from "./DropdownMenu.svelte";
  import PathTree from "./PathTree.svelte";

  let { onshortcuts }: { onshortcuts?: () => void } = $props();

  interface Branch {
    name: string;
    path: string;
    folders: Branch[];
    pages: PageMeta[];
  }

  /** One rendered line of the tree: a page, a folder or the inline creator. */
  interface TreeRow {
    kind: "page" | "folder" | "creator";
    key: string;
    depth: number;
    parent: string;
    name: string;
    path?: string;
    id?: string;
    page?: PageMeta;
    expanded?: boolean;
    createKind?: "page" | "folder";
  }

  const STORAGE_KEY = "herbarium.expanded";
  /** Drag payload shared with the page list; JSON array of page ids. */
  const PAGE_DRAG_MIME = "application/x-herbarium-page-ids";

  function loadExpanded(): Set<string> {
    try {
      return new Set(JSON.parse(localStorage.getItem(STORAGE_KEY) ?? "[]"));
    } catch {
      return new Set();
    }
  }

  let expanded = $state(loadExpanded());
  let creating = $state<{ kind: "page" | "folder"; parent: string } | null>(null);
  let draftName = $state("");
  let renaming = $state<{
    kind: "page" | "folder";
    id?: string;
    path?: string;
    parent: string;
  } | null>(null);
  let renameValue = $state("");
  let focusedKey = $state("");
  /** Folder path under the pointer during a drop, "" for the vault root, null for none. */
  let dropTarget = $state<string | null>(null);
  let menu = $state<{ x: number; y: number; items: DropdownMenuItem[] } | null>(null);
  let treeEl: HTMLElement | undefined = $state();
  let asideEl: HTMLElement | undefined = $state();

  function persistExpanded(next: Set<string>) {
    expanded = next;
    localStorage.setItem(STORAGE_KEY, JSON.stringify([...next]));
  }

  function setExpanded(path: string, open: boolean) {
    const next = new Set(expanded);
    if (open) next.add(path);
    else next.delete(path);
    persistExpanded(next);
  }

  function toggleFolder(path: string) {
    setExpanded(path, !expanded.has(path));
  }

  /** Tree geometry: each level indents by INDENT; labels clear the chevron column. */
  const INDENT = 16;
  const LABEL_GAP = 18;
  function indent(depth: number): number {
    return 4 + depth * INDENT;
  }

  function collapseAll() {
    persistExpanded(new Set());
  }

  /* ------------------------------------------------------ section folding */

  type Section = "paths" | "saved" | "files" | "tags";
  const SECTIONS_KEY = "herbarium.sidebarSections";

  function loadFolded(): Set<Section> {
    try {
      return new Set(JSON.parse(localStorage.getItem(SECTIONS_KEY) ?? "[]"));
    } catch {
      return new Set();
    }
  }

  let folded = $state(loadFolded());

  /* ------------------------------------------------------------------ tags */

  const VISIBLE_TAGS = 8;
  let tagsExpanded = $state(false);
  let tagQuery = $state("");

  const sortedTags = $derived(
    [...app.tags].sort((a, b) => b.count - a.count || a.tag.localeCompare(b.tag)),
  );

  const visibleTags = $derived.by(() => {
    if (tagsExpanded) {
      const q = tagQuery.trim().toLowerCase();
      return q ? sortedTags.filter((tg) => tg.tag.toLowerCase().includes(q)) : sortedTags;
    }
    const top = sortedTags.slice(0, VISIBLE_TAGS);
    if (app.tagFilter && !top.some((tg) => tg.tag === app.tagFilter)) {
      const active = sortedTags.find((tg) => tg.tag === app.tagFilter);
      if (active) return [...top.slice(0, VISIBLE_TAGS - 1), active];
    }
    return top;
  });

  const hiddenTagCount = $derived(Math.max(0, sortedTags.length - visibleTags.length));

  function collapseTags() {
    tagsExpanded = false;
    tagQuery = "";
  }

  function toggleSection(section: Section) {
    const next = new Set(folded);
    if (next.has(section)) next.delete(section);
    else next.add(section);
    folded = next;
    try {
      localStorage.setItem(SECTIONS_KEY, JSON.stringify([...next]));
    } catch {
      // Folding still works for this session.
    }
  }

  /* --------------------------------------------------------- resizable width */

  const WIDTH_KEY = "herbarium.sidebarWidth";
  const MIN_WIDTH = 200;
  const MAX_WIDTH = 480;
  let width = $state<number | null>(null);
  let resizing = $state(false);

  function applyWidth(next: number | null) {
    width = next === null ? null : Math.round(Math.max(MIN_WIDTH, Math.min(MAX_WIDTH, next)));
    const root = document.documentElement;
    if (width === null) root.style.removeProperty("--sidebar-w");
    else root.style.setProperty("--sidebar-w", `${width}px`);
  }

  function saveWidth() {
    try {
      if (width === null) localStorage.removeItem(WIDTH_KEY);
      else localStorage.setItem(WIDTH_KEY, String(width));
    } catch {
      // The width still applies until the app restarts.
    }
  }

  onMount(() => {
    const stored = Number(localStorage.getItem(WIDTH_KEY));
    if (stored > 0) applyWidth(stored);
  });

  function currentWidth(): number {
    return width ?? asideEl?.getBoundingClientRect().width ?? MIN_WIDTH;
  }

  function onResizeStart(e: PointerEvent) {
    if (e.button !== 0) return;
    e.preventDefault();
    const handle = e.currentTarget as HTMLElement;
    handle.setPointerCapture(e.pointerId);
    const startX = e.clientX;
    const startWidth = currentWidth();
    resizing = true;
    const move = (ev: PointerEvent) => applyWidth(startWidth + ev.clientX - startX);
    const end = () => {
      resizing = false;
      handle.removeEventListener("pointermove", move);
      handle.removeEventListener("pointerup", end);
      handle.removeEventListener("pointercancel", end);
      saveWidth();
    };
    handle.addEventListener("pointermove", move);
    handle.addEventListener("pointerup", end);
    handle.addEventListener("pointercancel", end);
  }

  function onResizeKey(e: KeyboardEvent) {
    const step = e.shiftKey ? 48 : 16;
    if (e.key === "ArrowLeft") applyWidth(currentWidth() - step);
    else if (e.key === "ArrowRight") applyWidth(currentWidth() + step);
    else if (e.key === "Home") applyWidth(MIN_WIDTH);
    else if (e.key === "End") applyWidth(MAX_WIDTH);
    else return;
    e.preventDefault();
    saveWidth();
  }

  function resetWidth() {
    applyWidth(null);
    saveWidth();
  }

  /* ------------------------------------------------- reveal the open page */

  // Like Obsidian's "reveal active file": opening a page unfolds its folders
  // and scrolls its row into view, so the tree always shows where you are.
  $effect(() => {
    const id = app.readId;
    if (!id) return;
    const folder = untrack(() => app.library.find((p) => p.id === id)?.folder ?? "");
    untrack(() => {
      if (folder) {
        const parts = folder.split("/");
        const missing = parts
          .map((_, i) => parts.slice(0, i + 1).join("/"))
          .filter((path) => !expanded.has(path));
        if (missing.length > 0) persistExpanded(new Set([...expanded, ...missing]));
      }
      if (folded.has("files")) return;
      void tick().then(() => {
        treeEl
          ?.querySelector<HTMLElement>(`[data-key="${cssEscape(`p:${id}`)}"]`)
          ?.scrollIntoView({ block: "nearest" });
      });
    });
  });

  /** Changes whenever the active nav item does, so the indicator knows to slide. */
  const navKey = $derived(`${app.readId}|${app.view}|${app.folderFilter}|${app.tagFilter}`);

  // The due badge pops when its number changes (not when it first appears with the app).
  let badgeTick = $state(0);
  let lastDue = app.dueCount;
  $effect(() => {
    const n = app.dueCount;
    if (n === lastDue) return;
    lastDue = n;
    badgeTick++;
  });

  const motionQuery = window.matchMedia("(prefers-reduced-motion: reduce)");
  let reduceMotion = $state(motionQuery.matches);
  $effect(() => {
    const onChange = (e: MediaQueryListEvent) => (reduceMotion = e.matches);
    motionQuery.addEventListener("change", onChange);
    return () => motionQuery.removeEventListener("change", onChange);
  });

  const vaultName = $derived(nameOf(app.config?.vaultPath ?? ""));

  /** The open vault first, then the other recent ones. */
  const vaults = $derived.by(() => {
    const current = app.config?.vaultPath;
    const recent = app.config?.recentVaults ?? [];
    return current ? [current, ...recent.filter((p) => p !== current)] : recent;
  });
  /** Labels for `vaults`, told apart when two share a folder name; the first is the open one. */
  const labels = $derived(vaultLabels(vaults));

  let switching = $state(false);
  const vaultItems = $derived.by((): DropdownMenuItem[] => {
    return [
      { header: true, label: t("sidebar.vaults") },
      ...vaults.map((path, i) => ({
        id: path,
        label: labels[i],
        icon: "folder" as const,
        checked: path === app.config?.vaultPath,
        disabled: switching,
        onclick: () => void openVault(path),
      })),
      { divider: true },
      { id: "manage", label: t("sidebar.manageVaults"), icon: "settings", onclick: () => void goView("settings") },
    ];
  });

  async function openVault(path: string) {
    if (switching) return;
    switching = true;
    try {
      if (await switchVault(path)) toast(t("toast.vaultOpenedNamed", { name: nameOf(path) }), "success");
    } catch (e) {
      console.error(e);
      toast(t("settings.vaultOpenFailed", { detail: errorMessage(e) }), "error");
    } finally {
      switching = false;
    }
  }

  /** Nested folders (including empty intermediate ones) with their pages. */
  const tree = $derived.by(() => {
    const root: Branch = { name: "", path: "", folders: [], pages: [] };
    const byPath = new Map<string, Branch>([["", root]]);
    const ensure = (path: string): Branch => {
      const known = byPath.get(path);
      if (known) return known;
      const cut = path.lastIndexOf("/");
      const parent = ensure(cut < 0 ? "" : path.slice(0, cut));
      const node: Branch = { name: path.slice(cut + 1), path, folders: [], pages: [] };
      parent.folders.push(node);
      byPath.set(path, node);
      return node;
    };
    for (const f of app.folders) ensure(f);
    for (const p of app.library) ensure(p.folder ?? "").pages.push(p);
    for (const node of byPath.values()) {
      node.folders.sort((a, b) => compareTitles(a.name, b.name));
      node.pages.sort((a, b) => compareTitles(a.title, b.title));
    }
    return root;
  });

  /**
   * Flattened display order used by the roving keyboard focus: exactly the
   * rows that are visible (a folder's children only while it is expanded).
   */
  /** Above this many visible rows the tree stops animating reorders and entrances. */
  const ANIMATED_ROWS = 60;

  const rows = $derived.by(() => {
    const out: TreeRow[] = [];
    const walk = (node: Branch, depth: number) => {
      if (creating && creating.parent === node.path) {
        out.push({ kind: "creator", key: `c:${node.path}`, depth, parent: node.path, name: "", createKind: creating.kind });
      }
      for (const folder of node.folders) {
        const open = expanded.has(folder.path);
        out.push({ kind: "folder", key: `f:${folder.path}`, depth, parent: node.path, name: folder.name, path: folder.path, expanded: open });
        if (open) walk(folder, depth + 1);
      }
      for (const page of node.pages) {
        out.push({ kind: "page", key: `p:${page.id}`, depth, parent: node.path, name: page.title || t("common.untitled"), id: page.id, page });
      }
    };
    walk(tree, 0);
    return out;
  });

  /** The row that owns the single tab stop; keeps one row reachable if focus was lost. */
  const tabbableKey = $derived(
    rows.some((r) => r.key === focusedKey) ? focusedKey : (rows[0]?.key ?? ""),
  );

  function cssEscape(value: string): string {
    try {
      return CSS.escape(value);
    } catch {
      return value.replace(/["\\]/g, "\\$&");
    }
  }

  function focusRow(key: string) {
    focusedKey = key;
    void tick().then(() => {
      treeEl?.querySelector<HTMLElement>(`[data-key="${cssEscape(key)}"]`)?.focus();
    });
  }

  function moveFocus(index: number) {
    if (rows.length === 0) return;
    const clamped = Math.max(0, Math.min(rows.length - 1, index));
    focusRow(rows[clamped].key);
  }

  function expandRow(index: number, row: TreeRow) {
    if (row.kind !== "folder") return;
    if (!row.expanded) setExpanded(row.path!, true);
    else moveFocus(index + 1);
  }

  function collapseRow(row: TreeRow) {
    if (row.kind === "folder" && row.expanded) {
      setExpanded(row.path!, false);
      return;
    }
    if (row.parent === "") return;
    const parentIndex = rows.findIndex((r) => r.key === `f:${row.parent}`);
    if (parentIndex >= 0) focusRow(rows[parentIndex].key);
  }

  function onTreeKey(e: KeyboardEvent) {
    // Inputs (creator, rename) keep their own arrow/caret behaviour.
    if (e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement) return;
    const key = (e.target as HTMLElement | null)?.closest<HTMLElement>("[data-key]")?.dataset.key ?? focusedKey;
    const index = rows.findIndex((r) => r.key === key);
    if (index < 0) return;
    const row = rows[index];
    switch (e.key) {
      case "ArrowDown":
        e.preventDefault();
        moveFocus(index + 1);
        break;
      case "ArrowUp":
        e.preventDefault();
        moveFocus(index - 1);
        break;
      case "Home":
        e.preventDefault();
        moveFocus(0);
        break;
      case "End":
        e.preventDefault();
        moveFocus(rows.length - 1);
        break;
      case "ArrowRight":
        e.preventDefault();
        expandRow(index, row);
        break;
      case "ArrowLeft":
        e.preventDefault();
        collapseRow(row);
        break;
      case "F2":
        e.preventDefault();
        if (row.kind !== "creator") startRename(row);
        break;
      case "Delete":
        e.preventDefault();
        if (row.kind !== "creator") void removeRow(row);
        break;
    }
  }

  /* ------------------------------------------------------------------ create */

  function startCreate(kind: "page" | "folder", parent: string) {
    if (parent) setExpanded(parent, true);
    draftName = "";
    renaming = null;
    creating = { kind, parent };
  }

  function cancelCreate() {
    creating = null;
  }

  async function commitCreate() {
    const target = creating;
    if (!target) return;
    const name = draftName.trim();
    if (!name) return;
    const path = target.parent ? `${target.parent}/${name}` : name;
    if (target.kind === "folder") {
      try {
        const made = await api.createFolder(path);
        for (let p = made; p; p = p.includes("/") ? p.slice(0, p.lastIndexOf("/")) : "") setExpanded(p, true);
        creating = null;
        draftName = "";
        await refreshAll();
        toast(t("sidebar.folderCreated", { name: made }), "success");
      } catch (e) {
        toast(`${t("sidebar.folderFailed")}: ${errorMessage(e)}`, "error");
      }
    } else {
      try {
        const page = await api.createPage(name, target.parent || null);
        creating = null;
        draftName = "";
        await reloadPages();
        await openPage(page.id);
      } catch (e) {
        toast(`${t("sidebar.pageFailed")}: ${errorMessage(e)}`, "error");
      }
    }
  }

  function onCreateKey(e: KeyboardEvent) {
    if (e.key === "Enter") {
      e.preventDefault();
      void commitCreate();
    } else if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      cancelCreate();
    }
  }

  // A creation asked for elsewhere (palette, menus): consume it, then clear it.
  $effect(() => {
    const request = app.createRequest;
    if (!request) return;
    app.createRequest = null;
    startCreate(request.kind, request.parent);
  });

  /* ------------------------------------------------------------------ rename */

  function startRename(row: TreeRow) {
    if (row.kind === "page") {
      renaming = { kind: "page", id: row.id, parent: row.parent };
      renameValue = row.page?.title ?? row.name;
    } else if (row.kind === "folder") {
      renaming = { kind: "folder", path: row.path, parent: row.parent };
      renameValue = row.name;
    }
  }

  function cancelRename() {
    renaming = null;
  }

  function onRenameKey(e: KeyboardEvent) {
    e.stopPropagation();
    if (e.key === "Enter") {
      e.preventDefault();
      void commitRename();
    } else if (e.key === "Escape") {
      e.preventDefault();
      cancelRename();
    }
  }

  function afterFolderMoved(from: string, to: string) {
    const next = new Set<string>();
    for (const p of expanded) {
      if (p === from) next.add(to);
      else if (p.startsWith(`${from}/`)) next.add(`${to}${p.slice(from.length)}`);
      else next.add(p);
    }
    persistExpanded(next);
    if (app.folderFilter && inFolder(app.folderFilter, from)) {
      app.folderFilter = `${to}${app.folderFilter.slice(from.length)}`;
    }
  }

  async function commitRename() {
    const target = renaming;
    if (!target) return;
    const value = renameValue.trim();
    if (!value) {
      cancelRename();
      return;
    }
    if (target.kind === "page") {
      const id = target.id!;
      try {
        await api.updatePageMeta(id, { title: value });
        renaming = null;
        focusRow(`p:${id}`);
      } catch (e) {
        toast(t("sidebar.renameFailed", { detail: errorMessage(e) }), "error");
      }
      return;
    }
    if (target.kind === "folder") {
      const from = target.path!;
      const to = target.parent ? `${target.parent}/${value}` : value;
      if (to === from) {
        cancelRename();
        return;
      }
      try {
        const res = await api.renameFolder(from, to);
        renaming = null;
        afterFolderMoved(from, res.folder);
        await refreshAll();
        focusRow(`f:${res.folder}`);
      } catch (e) {
        toast(t("sidebar.renameFailed", { detail: errorMessage(e) }), "error");
      }
      return;
    }
  }

  /* ------------------------------------------------------------------ delete */

  async function removeRow(row: TreeRow) {
    if (row.kind === "page") await deletePages([row.id!]);
    else if (row.kind === "folder") await confirmDeleteFolder(row.path!, row.name);
  }

  async function restorePages(ids: string[]) {
    const restored: string[] = [];
    const errors: string[] = [];
    for (const id of ids) {
      try {
        await api.restorePage(id);
        restored.push(id);
      } catch (e) {
        errors.push(errorMessage(e));
      }
    }
    if (restored.length > 0) toast(t("toast.restored", { count: restored.length }), "success");
    if (errors.length > 0) toast(t("toast.restoreFailed", { detail: errors[0] }), "error");
  }

  async function confirmDeleteFolder(path: string, name: string) {
    const pages = app.library.filter((p) => inFolder(p.folder, path));
    const folders = app.folders.filter((f) => f !== path && inFolder(f, path));
    const confirmed = await confirmAction({
      title: t("sidebar.deleteFolderTitle", { name }),
      message:
        pages.length > 0
          ? t("sidebar.deleteFolderWithPages", { count: pages.length })
          : folders.length > 0
            ? t("sidebar.deleteFolderSubfolders")
            : t("sidebar.deleteFolderMessage"),
      confirmLabel: pages.length > 0 ? t("sidebar.deleteFolderAndPages") : t("sidebar.deleteFolder"),
      danger: true,
      subject: {
        icon: "folder",
        label: name,
        meta: path.includes("/") ? path.slice(0, path.lastIndexOf("/")) : t("confirm.vaultRoot"),
      },
    });
    if (!confirmed) return;
    const ids = pages.map((p) => p.id);
    try {
      const res = await api.deleteFolder(path, ids.length > 0);
      if (app.folderFilter && inFolder(app.folderFilter, path)) clearFilters();
      setExpanded(path, false);
      await refreshAll();
      if (res.trashed > 0) {
        toast(t("toast.trashed", { count: res.trashed }), "success", 8000, {
          label: t("toast.undo"),
          run: () => void restorePages(ids),
        });
      } else {
        toast(t("sidebar.folderDeleted", { name }), "success");
      }
    } catch (e) {
      toast(t("sidebar.folderDeleteFailed", { detail: errorMessage(e) }), "error");
    }
  }

  /* ------------------------------------------------------------------- menus */

  function isInputTarget(e: Event): boolean {
    const el = e.target as HTMLElement | null;
    return !!el && (el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement || el.isContentEditable);
  }

  /** Right click anchors at the pointer; the context-menu key (clientX/Y = 0) at the row. */
  function anchor(e: MouseEvent): { x: number; y: number } {
    e.preventDefault();
    e.stopPropagation();
    if (e.clientX === 0 && e.clientY === 0 && e.currentTarget instanceof HTMLElement) {
      const r = e.currentTarget.getBoundingClientRect();
      return { x: r.left + 24, y: r.bottom };
    }
    return { x: e.clientX, y: e.clientY };
  }

  function openMenu(e: MouseEvent, items: DropdownMenuItem[]) {
    menu = { ...anchor(e), items };
  }

  function createItems(parent: string): DropdownMenuItem[] {
    return [
      { id: "new-page", label: t("sidebar.newPage"), icon: "file-plus", onclick: () => startCreate("page", parent) },
      { id: "new-folder", label: t("sidebar.newFolder"), icon: "folder-plus", onclick: () => startCreate("folder", parent) },
    ];
  }

  function filesMenu(e: MouseEvent) {
    // Keep the native cut/copy/paste menu inside a name input.
    if (isInputTarget(e)) return;
    openMenu(e, createItems(""));
  }

  function folderMenu(e: MouseEvent, row: TreeRow) {
    if (isInputTarget(e)) return;
    const path = row.path!;
    const open = !!row.expanded;
    openMenu(e, [
      ...createItems(path),
      { divider: true },
      { id: "show", label: t("sidebar.showPages"), icon: "files", shortcut: shortcutHint("openItem"), onclick: () => void showFolder(path) },
      {
        id: "toggle",
        label: open ? t("sidebar.collapse") : t("sidebar.expand"),
        icon: open ? "folder" : "folder-open",
        onclick: () => toggleFolder(path),
      },
      { divider: true },
      { id: "look", label: t("look.menu"), icon: "sparkle", onclick: () => (app.lookEdit = { kind: "folder", key: path }) },
      { id: "publish", label: t("export.siteFolder"), icon: "upload", onclick: () => void publishSite(path) },
      { id: "move", label: t("folderPicker.move"), icon: "folder", onclick: () => void moveFolder(row) },
      { id: "rename", label: t("sidebar.rename"), icon: "folder", shortcut: shortcutHint("renameItem"), onclick: () => startRename(row) },
      { id: "delete", label: t("sidebar.deleteFolder"), icon: "trash-2", danger: true, shortcut: shortcutHint("deleteItem"), onclick: () => void confirmDeleteFolder(path, row.name) },
    ]);
  }

  function tagMenu(e: MouseEvent, tag: string) {
    if (isInputTarget(e)) return;
    openMenu(e, [
      { id: "show", label: t("sidebar.showPages"), icon: "files", onclick: () => void showTag(tag) },
      { id: "look", label: t("look.menu"), icon: "sparkle", onclick: () => (app.lookEdit = { kind: "tag", key: tag }) },
    ]);
  }

  /** A folder's own icon, and its colour (or its nearest coloured parent's). */
  function folderIcon(path: string | undefined): string | undefined {
    return path ? app.appearance.folders[path]?.icon : undefined;
  }
  function folderColor(path: string | undefined): string | undefined {
    const color = folderLook(path).color;
    return color ? `var(--c-${color})` : undefined;
  }

  /* ---------------------------------------------------------- reading paths */

  let openPaths = $state<Set<string>>(new Set());
  /** Inline name field while renaming an existing path. */
  let pathDraft = $state<{ id: string; name: string } | null>(null);

  function togglePathOpen(id: string) {
    const next = new Set(openPaths);
    if (next.has(id)) next.delete(id);
    else next.add(id);
    openPaths = next;
  }

  const titleById = $derived(new Map(app.library.map((p) => [p.id, p.title])));

  function pageTitle(id: string): string | null {
    return titleById.get(id) ?? null;
  }

  async function commitPathDraft() {
    const draft = pathDraft;
    if (!draft) return;
    const name = draft.name.trim();
    pathDraft = null;
    if (!name) return;
    await renamePath(draft.id, name);
  }

  function onPathDraftKey(e: KeyboardEvent) {
    if (e.key === "Enter") {
      e.preventDefault();
      void commitPathDraft();
    } else if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      pathDraft = null;
    }
  }

  function pathMenu(e: MouseEvent, id: string, name: string) {
    e.preventDefault();
    menu = {
      ...anchor(e),
      items: [
        { id: "tend", label: t("paths.plantTend"), icon: "list-checks", onclick: () => openPlantPath({ pathId: id }) },
        { divider: true },
        { id: "rename", label: t("sidebar.rename"), icon: "file-text", onclick: () => (pathDraft = { id, name }) },
        { id: "delete", label: t("paths.delete"), icon: "trash-2", danger: true, onclick: () => void deletePath(id) },
      ],
    };
  }

  function pathPageMenu(e: MouseEvent, pathId: string, pageId: string, index: number, count: number) {
    e.preventDefault();
    menu = {
      ...anchor(e),
      items: [
        { id: "open", label: t("common.open"), icon: "file-text", onclick: () => void openInPath(pathId, pageId) },
        { divider: true },
        { id: "up", label: t("paths.moveUp"), disabled: index === 0, onclick: () => void movePageInPath(pathId, pageId, -1) },
        { id: "down", label: t("paths.moveDown"), disabled: index === count - 1, onclick: () => void movePageInPath(pathId, pageId, 1) },
        { divider: true },
        { id: "remove", label: t("paths.remove"), icon: "x", onclick: () => void setPageInPath(pathId, pageId, false) },
      ],
    };
  }

  function pageMenu(e: MouseEvent, row: TreeRow) {
    if (isInputTarget(e)) return;
    const page = row.page;
    if (!page) return;
    const at = anchor(e);
    // Resolve the editor first so its name is in the label.
    void (async () => {
      await loadEditors();
      const editor = currentEditor();
      const splitItem: DropdownMenuItem[] =
        app.readId && app.readId !== page.id && !app.reviewSession
          ? [{ id: "open-split", label: t("tabs.split"), icon: "columns", onclick: () => void openSplit(page.id) }]
          : [];
      menu = {
        ...at,
        items: [
          { id: "open", label: t("common.open"), icon: "file-text", shortcut: shortcutHint("openItem"), onclick: () => void openPage(page.id) },
          { id: "open-new-tab", label: t("tabs.newTab"), icon: "plus", onclick: () => void openPage(page.id, { newTab: true }) },
          ...splitItem,
          {
            id: "editor",
            label: editor ? t("sidebar.openIn", { editor: editor.name }) : t("sidebar.noEditor"),
            icon: "external-link",
            disabled: !editor,
            onclick: () => void openInEditor(page),
          },
          { divider: true },
          { id: "move", label: t("folderPicker.move"), icon: "folder", onclick: () => void movePages([page.id]) },
          { id: "duplicate", label: t("list.duplicate"), icon: "files", onclick: () => void duplicatePage(page.id) },
          { id: "reveal", label: t("list.reveal"), icon: "external-link", onclick: () => void revealPage(page) },
          { divider: true },
          { id: "rename", label: t("sidebar.rename"), icon: "file-text", shortcut: shortcutHint("renameItem"), onclick: () => startRename(row) },
          { id: "delete", label: t("insp.deletePage"), icon: "trash-2", danger: true, shortcut: shortcutHint("deleteItem"), onclick: () => void deletePages([page.id]) },
        ],
      };
    })();
  }

  async function openInEditor(page: PageMeta) {
    const editor = currentEditor();
    if (!editor) return;
    try {
      const name = await api.openInEditor(page.id, editor.id, editor.custom);
      toast(t("edit.openedIn", { editor: name }), "success");
    } catch (e) {
      toast(`${t("edit.openFailed")}: ${errorMessage(e)}`, "error");
    }
  }

  async function revealPage(page: PageMeta) {
    try {
      await api.revealPage(page.id);
    } catch (e) {
      toast(t("list.revealFailed", { detail: errorMessage(e) }), "error");
    }
  }

  async function moveFolder(row: TreeRow) {
    const from = row.path!;
    const parent = from.includes("/") ? from.slice(0, from.lastIndexOf("/")) : "";
    const dest = await pickFolder({ title: t("folderPicker.move"), initial: parent || null, exclude: from });
    if (dest === undefined) return;
    const to = dest ? `${dest}/${row.name}` : row.name;
    if (to === from) return;
    try {
      const res = await api.renameFolder(from, to);
      afterFolderMoved(from, res.folder);
      await refreshAll();
      toast(t("sidebar.folderMoved", { name: res.folder }), "success");
    } catch (e) {
      toast(t("sidebar.folderMoveFailed", { detail: errorMessage(e) }), "error");
    }
  }

  /* ------------------------------------------------------------- drag and drop */

  function hasOsFiles(e: DragEvent): boolean {
    return !!e.dataTransfer && Array.from(e.dataTransfer.types).includes("Files");
  }

  function hasPageDrag(e: DragEvent): boolean {
    return !!e.dataTransfer && Array.from(e.dataTransfer.types).includes(PAGE_DRAG_MIME);
  }

  function readPageIds(dataTransfer: DataTransfer | null): string[] {
    const raw = dataTransfer?.getData(PAGE_DRAG_MIME);
    if (!raw) return [];
    try {
      const parsed: unknown = JSON.parse(raw);
      return Array.isArray(parsed) ? parsed.filter((v): v is string => typeof v === "string") : [];
    } catch {
      return [];
    }
  }

  function onPageDragStart(e: DragEvent, id: string) {
    const dt = e.dataTransfer;
    if (!dt) return;
    dt.setData(PAGE_DRAG_MIME, JSON.stringify([id]));
    dt.effectAllowed = "move";
  }

  function stageOsDrop(e: DragEvent, folder: string) {
    const files = Array.from(e.dataTransfer?.files ?? []).filter((f) => /\.html?$/i.test(f.name));
    if (files.length === 0) return;
    pendingFiles.files = files;
    // "" is the vault root; null tells the importer explicitly to use the root.
    pendingFiles.folder = folder === "" ? null : folder;
    pendingFiles.allowCdn = undefined;
    app.importOpen = true;
  }

  async function moveDropped(ids: string[], folder: string) {
    const dest = folder === "" ? null : folder;
    try {
      const result = await api.bulkUpdate(ids, { folder: dest });
      if (result.errors.length > 0) {
        toast(
          t("toast.movePartial", { done: result.updated.length, failed: result.errors.length, detail: result.errors[0].error }),
          "error",
        );
      } else {
        toast(t("toast.moved", { count: result.updated.length }), "success");
      }
    } catch (e) {
      toast(t("toast.moveFailed", { detail: errorMessage(e) }), "error");
    }
  }

  function onDragOverTarget(e: DragEvent, folder: string) {
    if (!hasPageDrag(e) && !hasOsFiles(e)) return;
    e.preventDefault();
    e.stopPropagation();
    if (e.dataTransfer) e.dataTransfer.dropEffect = hasOsFiles(e) ? "copy" : "move";
    dropTarget = folder;
  }

  async function onDropTarget(e: DragEvent, folder: string) {
    if (!hasPageDrag(e) && !hasOsFiles(e)) return;
    e.preventDefault();
    e.stopPropagation();
    dropTarget = null;
    if (hasOsFiles(e)) {
      stageOsDrop(e, folder);
      return;
    }
    const ids = readPageIds(e.dataTransfer);
    if (ids.length > 0) await moveDropped(ids, folder);
  }

  function clearDropTarget(folder: string) {
    if (dropTarget === folder) dropTarget = null;
  }
</script>

{#snippet guides(depth: number)}
  {#each { length: depth } as _, i}
    <span class="guide" style:left="{indent(i) + 8}px" aria-hidden="true"></span>
  {/each}
{/snippet}

{#snippet treeRow(row: TreeRow)}
  {#if row.kind === "creator"}
    {@render creatorRow(row)}
  {:else if row.kind === "folder"}
    {@render folderRow(row)}
  {:else}
    {@render pageRow(row)}
  {/if}
{/snippet}

{#snippet creatorRow(row: TreeRow)}
  <div class="tree-row">
    {@render guides(row.depth)}
    <span class="nav-item tree-item creator" style:padding-left="{indent(row.depth) + LABEL_GAP}px">
      <span class="nav-icon"><Icon name={row.createKind === "folder" ? "folder" : "file-text"} size={14} /></span>
      <!-- svelte-ignore a11y_autofocus -->
      <input
        class="create-input"
        autofocus
        spellcheck="false"
        aria-label={row.createKind === "folder" ? t("sidebar.folderName") : t("sidebar.pageName")}
        placeholder={row.createKind === "folder" ? t("sidebar.folderName") : t("sidebar.pageName")}
        bind:value={draftName}
        onkeydown={onCreateKey}
        onblur={cancelCreate}
      />
    </span>
  </div>
{/snippet}

{#snippet folderRow(row: TreeRow)}
  <div
    class="tree-row"
    class:drop={dropTarget === row.path}
    role="presentation"
    ondragover={(e) => onDragOverTarget(e, row.path!)}
    ondragleave={() => clearDropTarget(row.path!)}
    ondrop={(e) => void onDropTarget(e, row.path!)}
  >
    {@render guides(row.depth)}
    {#if renaming?.kind === "folder" && renaming.path === row.path}
      <span class="nav-item tree-item tree-folder" style:padding-left="{indent(row.depth) + LABEL_GAP}px">
        <span class="nav-icon"><Icon name={row.expanded ? "folder-open" : "folder"} size={14} /></span>
        <!-- svelte-ignore a11y_autofocus -->
        <input
          class="create-input"
          autofocus
          spellcheck="false"
          aria-label={t("sidebar.folderName")}
          bind:value={renameValue}
          onkeydown={onRenameKey}
          onblur={cancelRename}
        />
      </span>
    {:else}
      <button
        type="button"
        class="nav-item tree-item tree-folder"
        class:active={app.folderFilter === row.path}
        style:padding-left="{indent(row.depth) + LABEL_GAP}px"
        title={row.path}
        data-key={row.key}
        tabindex={tabbableKey === row.key ? 0 : -1}
        aria-expanded={row.expanded}
        aria-current={app.folderFilter === row.path ? "true" : undefined}
        onfocus={() => (focusedKey = row.key)}
        onkeydown={onTreeKey}
        onclick={() => void showFolder(row.path!)}
        oncontextmenu={(e) => folderMenu(e, row)}
      >
        <span class="nav-icon" style:color={folderColor(row.path)}>
          {#if folderIcon(row.path)}<span class="row-emoji">{folderIcon(row.path)}</span>{:else}<Icon name={row.expanded ? "folder-open" : "folder"} size={14} />{/if}
        </span>
        <span class="nav-label ellipsis">{row.name}</span>
      </button>
      <!-- After the label so it paints above it; positioned into the indent. -->
      <button
        type="button"
        class="chev-btn"
        style:left="{indent(row.depth)}px"
        tabindex="-1"
        aria-label={row.expanded ? t("sidebar.collapse") : t("sidebar.expand")}
        aria-expanded={row.expanded}
        onclick={() => toggleFolder(row.path!)}
      >
        <span class="chev" class:open={row.expanded}><Icon name="chevron-right" size={10} /></span>
      </button>
      <span class="row-actions">
        <button class="tool" title={t("sidebar.newPage")} aria-label={t("sidebar.newPage")} onclick={() => startCreate("page", row.path!)}>
          <Icon name="file-plus" size={13} />
        </button>
        <button class="tool" title={t("sidebar.newFolder")} aria-label={t("sidebar.newFolder")} onclick={() => startCreate("folder", row.path!)}>
          <Icon name="folder-plus" size={13} />
        </button>
      </span>
    {/if}
  </div>
{/snippet}

{#snippet pageRow(row: TreeRow)}
  <div class="tree-row">
    {@render guides(row.depth)}
    {#if renaming?.kind === "page" && renaming.id === row.id}
      <span class="nav-item tree-item tree-page" style:padding-left="{indent(row.depth) + LABEL_GAP}px">
        <span class="nav-icon"><Icon name="file-text" size={14} /></span>
        <!-- svelte-ignore a11y_autofocus -->
        <input
          class="create-input"
          autofocus
          spellcheck="false"
          aria-label={t("sidebar.pageName")}
          bind:value={renameValue}
          onkeydown={onRenameKey}
          onblur={cancelRename}
        />
      </span>
    {:else}
      <button
        type="button"
        class="nav-item tree-item tree-page"
        class:active={app.readId === row.id}
        style:padding-left="{indent(row.depth) + LABEL_GAP}px"
        title={row.name}
        data-key={row.key}
        tabindex={tabbableKey === row.key ? 0 : -1}
        aria-current={app.readId === row.id ? "page" : undefined}
        draggable="true"
        onfocus={() => (focusedKey = row.key)}
        onkeydown={onTreeKey}
        onclick={(e) => void openPage(row.id!, e.ctrlKey || e.metaKey ? { newTab: true } : undefined)}
        oncontextmenu={(e) => pageMenu(e, row)}
        ondragstart={(e) => onPageDragStart(e, row.id!)}
        ondragend={() => (dropTarget = null)}
        ondragover={(e) => e.stopPropagation()}
        ondrop={(e) => e.stopPropagation()}
      >
        <span class="nav-icon">
          {#if row.page?.ext?.look?.icon}<span class="row-emoji">{row.page.ext.look.icon}</span>{:else}<Icon name="file-text" size={14} />{/if}
        </span>
        <span class="nav-label ellipsis">{row.name}</span>
      </button>
    {/if}
  </div>
{/snippet}

{#snippet sectionHead(section: Section, label: string)}
  <button
    type="button"
    class="section-title"
    aria-expanded={!folded.has(section)}
    onclick={() => toggleSection(section)}
  >
    <span class="chev" class:open={!folded.has(section)}><Icon name="chevron-right" size={9} /></span>
    <span class="ellipsis">{label}</span>
  </button>
{/snippet}

<aside class="sidebar" class:resizing bind:this={asideEl}>
  <div class="head">
    <div class="workspace-row">
      {#if vaults.length > 1}
        <DropdownMenu items={vaultItems} ariaLabel={t("sidebar.switchVault")} class="brand-switch">
          {#snippet trigger({ open, toggle })}
            <button
              class="brand brand-button"
              class:open
              aria-haspopup="menu"
              aria-expanded={open}
              title={`${t("sidebar.switchVault")} — ${app.config?.vaultPath ?? ""}`}
              onclick={toggle}
            >
              <Logo size={24} />
              <span class="brand-name ellipsis">{labels[0]}</span>
              {#if switching}
                <span class="spinner small"></span>
              {:else}
                <span class="brand-chev" aria-hidden="true"><Icon name="arrow-up-down" size={11} /></span>
              {/if}
            </button>
          {/snippet}
        </DropdownMenu>
      {:else}
        <div class="brand" title={app.config?.vaultPath ?? ""}>
          <Logo size={24} />
          <span class="brand-name ellipsis">{vaultName || "Herbarium"}</span>
        </div>
      {/if}

      <div class="head-actions">
        <button
          type="button"
          class="head-icon-btn"
          title={t("health.check")}
          aria-label={t("health.check")}
          onclick={() => (app.healthOpen = true)}
        >
          <Icon name="circle-check" size={14} />
        </button>
        <button
          type="button"
          class="head-icon-btn"
          title="{t('import.title')} (I)"
          aria-label={t("import.title")}
          onclick={() => (app.importOpen = true)}
        >
          <Icon name="plus" size={14} />
        </button>
      </div>
    </div>
  </div>

  <div class="body">
    <nav class="nav primary-nav has-ind" aria-label={t("sidebar.library")} use:slideIndicator={navKey}>
      <span class="slide-ind" aria-hidden="true"></span>
      <button
        class="nav-item"
        class:active={!app.readId && app.view === "today"}
        aria-current={!app.readId && app.view === "today" ? "page" : undefined}
        onclick={() => void goView("today")}
      >
        <span class="nav-icon"><Icon name="sun" size={14} /></span>
        <span class="nav-label ellipsis">{t("sidebar.today")}</span>
      </button>
      <button
        class="nav-item"
        class:active={!app.readId && app.view === "list" && !app.folderFilter && !app.tagFilter}
        class:drop={dropTarget === ""}
        aria-current={!app.readId && app.view === "list" && !app.folderFilter && !app.tagFilter ? "page" : undefined}
        title={t("sidebar.all")}
        onclick={() => void goAll()}
        ondragover={(e) => onDragOverTarget(e, "")}
        ondragleave={() => clearDropTarget("")}
        ondrop={(e) => void onDropTarget(e, "")}
      >
        <span class="nav-icon"><Icon name="files" size={14} /></span>
        <span class="nav-label ellipsis">{t("sidebar.all")}</span>
        {#if app.library.length > 0}
          <span class="nav-count mono-num">{app.library.length}</span>
        {/if}
      </button>
      <button
        class="nav-item"
        class:active={!app.readId && app.view === "review"}
        aria-current={!app.readId && app.view === "review" ? "page" : undefined}
        title={dueLabel()}
        onclick={() => void goView("review")}
      >
        <span class="nav-icon"><Icon name="refresh-cw" size={14} /></span>
        <span class="nav-label ellipsis">{t("sidebar.review")}</span>
        {#if app.dueCount > 0}
          {#key badgeTick}
            <span class="badge due-badge mono-num" class:pop={badgeTick > 0}>{app.dueCount}</span>
          {/key}
        {/if}
      </button>
      <button
        class="nav-item"
        class:active={!app.readId && app.view === "highlights"}
        aria-current={!app.readId && app.view === "highlights" ? "page" : undefined}
        onclick={() => void goView("highlights")}
      >
        <span class="nav-icon"><Icon name="highlighter" size={14} /></span>
        <span class="nav-label ellipsis">{t("nav.highlights")}</span>
      </button>
      <button
        class="nav-item"
        class:active={!app.readId && app.view === "graph"}
        aria-current={!app.readId && app.view === "graph" ? "page" : undefined}
        onclick={() => void goView("graph")}
      >
        <span class="nav-icon"><Icon name="git-branch" size={14} /></span>
        <span class="nav-label ellipsis">{t("sidebar.graph")}</span>
      </button>
    </nav>

    <section class="section">
      <div class="section-head">
        {@render sectionHead("paths", t("sidebar.paths"))}
        <div class="tools">
          <button
            class="tool"
            title={t("paths.plant")}
            aria-label={t("paths.plant")}
            onclick={() => openPlantPath()}
          >
            <Icon name="plus" size={13} />
          </button>
        </div>
      </div>
      {#if !folded.has("paths")}
        <nav class="nav" aria-label={t("sidebar.paths")}>
          {#each app.paths as path (path.id)}
            {#if pathDraft?.id === path.id}
              <!-- svelte-ignore a11y_autofocus -->
              <input
                type="text"
                class="path-input"
                bind:value={pathDraft.name}
                onkeydown={onPathDraftKey}
                onblur={() => void commitPathDraft()}
                aria-label={t("paths.nameLabel")}
                maxlength="100"
                autofocus
              />
            {:else}
              {@const g = pathGrowth(path.id)}
              {@const pct = g.total > 0 ? Math.min(100, Math.round((g.read / g.total) * 100)) : 0}
              {@const pathTitle = g.mature
                ? `${t("tree.stage.mature")} · ${path.name}`
                : path.description || path.name}
              <div
                class="nav-item path-head"
                class:active={app.view === "path" && app.pathView === path.id && !app.readId}
                title={pathTitle}
                role="presentation"
                oncontextmenu={(e) => pathMenu(e, path.id, path.name)}
              >
                <button
                  class="path-chev"
                  aria-expanded={openPaths.has(path.id)}
                  aria-label={path.name}
                  onclick={() => togglePathOpen(path.id)}
                >
                  <span class="chev" class:open={openPaths.has(path.id)}><Icon name="chevron-right" size={10} /></span>
                </button>
                <button
                  class="path-name"
                  title={pathTitle}
                  onclick={() => void openPathView(path.id)}
                >
                  <span class="path-tree">
                    <PathTree seed={path.id} read={g.read} total={g.total} size={16} detail="mini" animate />
                  </span>
                  <span class="path-meta">
                    <span class="path-top">
                      <span class="nav-label ellipsis">{path.name}</span>
                      <span class="count mono-num" class:grown={g.mature} title={g.mature ? t("paths.view.fullyGrown") : undefined}>
                        {g.read}/{g.total}
                      </span>
                    </span>
                    <span class="path-bar" aria-hidden="true">
                      <span class="path-fill" class:grown={g.mature} style:width="{pct}%"></span>
                    </span>
                  </span>
                </button>
              </div>
            {/if}
            {#if openPaths.has(path.id)}
              <div class="path-pages">
                {#each path.pages as pageId, i (pageId)}
                  {@const title = pageTitle(pageId)}
                  <button
                    class="nav-item path-page"
                    class:active={app.readId === pageId && app.pathId === path.id}
                    class:missing={title === null}
                    disabled={title === null}
                    title={title ?? t("paths.missing")}
                    onclick={() => void openInPath(path.id, pageId)}
                    oncontextmenu={(e) => pathPageMenu(e, path.id, pageId, i, path.pages.length)}
                  >
                    <span class="path-num mono-num">{i + 1}</span>
                    <span class="nav-label ellipsis">{title ?? pageId}</span>
                    {#if app.pathProgress[path.id]?.read.includes(pageId)}
                      <span class="path-read" title={t("paths.view.readMark")}><Icon name="check" size={10} /></span>
                    {/if}
                  </button>
                {:else}
                  <p class="path-empty">{t("paths.empty")}</p>
                {/each}
              </div>
            {/if}
          {:else}
            <button type="button" class="path-plant-empty" onclick={() => openPlantPath()}>
              <Icon name="plus" size={12} />
              <span>{t("paths.plantFirst")}</span>
            </button>
          {/each}
        </nav>
      {/if}
    </section>

    <section
      class="section files"
      class:drop-root={dropTarget === ""}
      role="presentation"
      oncontextmenu={filesMenu}
      ondragover={(e) => onDragOverTarget(e, "")}
      ondragleave={() => clearDropTarget("")}
      ondrop={(e) => void onDropTarget(e, "")}
    >
      <div class="section-head">
        {@render sectionHead("files", t("sidebar.files"))}
        <div class="tools">
          <button class="tool" title={t("sidebar.newPage")} aria-label={t("sidebar.newPage")} onclick={() => { if (folded.has("files")) toggleSection("files"); startCreate("page", ""); }}>
            <Icon name="file-plus" size={13} />
          </button>
          <button class="tool" title={t("sidebar.newFolder")} aria-label={t("sidebar.newFolder")} onclick={() => { if (folded.has("files")) toggleSection("files"); startCreate("folder", ""); }}>
            <Icon name="folder-plus" size={13} />
          </button>
          <button class="tool" title={t("sidebar.collapseAll")} aria-label={t("sidebar.collapseAll")} disabled={expanded.size === 0} onclick={collapseAll}>
            <Icon name="collapse-all" size={12} />
          </button>
        </div>
      </div>
      {#if !folded.has("files")}
        <nav class="tree" aria-label={t("sidebar.files")} bind:this={treeEl}>
          {#if rows.length <= ANIMATED_ROWS}
            {#each rows as row (row.key)}
              <div
                animate:flip={{ duration: reduceMotion ? 0 : 120 }}
                in:slide={{ duration: reduceMotion ? 0 : 150, easing: cubicOut }}
                out:slide={{ duration: reduceMotion ? 0 : 110, easing: cubicOut }}
              >
                {@render treeRow(row)}
              </div>
            {/each}
          {:else}
            <!-- Measuring and animating every row of a long tree costs more than it shows. -->
            {#each rows as row (row.key)}
              <div>{@render treeRow(row)}</div>
            {/each}
          {/if}
        </nav>
        {#if app.library.length === 0 && app.folders.length === 0 && !creating}
          <div class="hint">
            <Icon name="info" size={14} />
            <span>{t("sidebar.hint")}</span>
          </div>
        {/if}
      {/if}
    </section>

    {#if app.savedSearches.length > 0}
      <section class="section">
        <div class="section-head">
          {@render sectionHead("saved", t("sidebar.savedSearches"))}
        </div>
        {#if !folded.has("saved")}
          <nav class="nav" aria-label={t("sidebar.savedSearches")}>
            {#each app.savedSearches as s (s.name)}
              {@const active = !app.readId && app.view === "list" && app.search === s.query}
              <div class="saved-row">
                <button
                  class="nav-item"
                  class:active
                  aria-current={active ? "page" : undefined}
                  title={s.query}
                  onclick={() => void runSearch(s.query)}
                >
                  <span class="nav-icon"><Icon name="search" size={13} /></span>
                  <span class="nav-label ellipsis">{s.name}</span>
                </button>
                <button
                  class="tool saved-remove"
                  title={t("sidebar.removeSearch", { name: s.name })}
                  aria-label={t("sidebar.removeSearch", { name: s.name })}
                  onclick={() => void deleteSavedSearch(s.name)}
                >
                  <Icon name="x" size={12} />
                </button>
              </div>
            {/each}
          </nav>
        {/if}
      </section>
    {/if}

    {#if app.tags.length > 0}
      <section class="section">
        <div class="section-head">
          {@render sectionHead("tags", t("sidebar.tags"))}
          {#if !folded.has("tags") && tagsExpanded}
            <button type="button" class="tags-toggle-head" onclick={collapseTags}>
              {t("sidebar.tagsLess")}
            </button>
          {:else}
            <span class="section-count mono-num">{app.tags.length}</span>
          {/if}
        </div>
        {#if !folded.has("tags")}
          {#if tagsExpanded}
            <div class="tag-filter-wrap">
              <Icon name="search" size={11} />
              <input
                type="search"
                class="tag-filter"
                bind:value={tagQuery}
                placeholder={t("sidebar.tagsFilter")}
                aria-label={t("sidebar.tagsFilter")}
                onkeydown={(e) => {
                  if (e.key === "Escape") {
                    e.stopPropagation();
                    if (tagQuery) tagQuery = "";
                    else collapseTags();
                  }
                }}
              />
            </div>
          {/if}
          <div class="tag-cloud" class:expanded={tagsExpanded} role="list" aria-label={t("sidebar.tags")}>
            {#each visibleTags as tg (tg.tag)}
              {@const active = !app.readId && app.view === "list" && app.tagFilter === tg.tag}
              {@const tagColor = app.appearance.tags[tg.tag]}
              <button
                type="button"
                class="tag-pill"
                class:active
                data-color={tagColor ?? undefined}
                aria-pressed={active}
                title={`#${tg.tag} (${tg.count})`}
                onclick={() => void (active ? clearFilters() : showTag(tg.tag))}
                oncontextmenu={(e) => tagMenu(e, tg.tag)}
              >
                <span class="tag-dot" aria-hidden="true"></span>
                <span class="tag-name ellipsis">{tg.tag}</span>
                <span class="tag-count mono-num">{tg.count}</span>
              </button>
            {:else}
              <span class="tags-empty">{t("sidebar.tagsEmpty")}</span>
            {/each}
            {#if !tagsExpanded && hiddenTagCount > 0}
              <button
                type="button"
                class="tag-pill tag-more"
                onclick={() => (tagsExpanded = true)}
              >
                {t("sidebar.tagsMore", { count: hiddenTagCount })}
              </button>
            {/if}
          </div>
        {/if}
      </section>
    {/if}
  </div>

  <div class="foot">
    <button
      type="button"
      class="dock-btn"
      title="{t('import.title')} (I)"
      aria-label={t("import.title")}
      onclick={() => (app.importOpen = true)}
    >
      <Icon name="upload" size={14} />
      <span class="ellipsis">{t("import.title")}</span>
    </button>
    <button
      type="button"
      class="dock-icon"
      class:active={!app.readId && app.view === "trash"}
      aria-current={!app.readId && app.view === "trash" ? "page" : undefined}
      title={t("sidebar.trash")}
      aria-label={t("sidebar.trash")}
      onclick={() => void goView("trash")}
    >
      <Icon name="trash-2" size={14} />
    </button>
    <button
      type="button"
      class="dock-icon"
      class:active={!app.readId && app.view === "settings"}
      aria-current={!app.readId && app.view === "settings" ? "page" : undefined}
      title="{t('settings.title')} ({modKey(',')})"
      aria-label={t("settings.title")}
      onclick={() => void goView("settings")}
    >
      <Icon name="settings" size={14} />
    </button>
    <button
      type="button"
      class="dock-icon dock-kbd"
      title="{t('shortcuts.title')} (?)"
      aria-label={t("shortcuts.title")}
      onclick={() => onshortcuts?.()}
    >
      <span class="mono-num">?</span>
    </button>
  </div>

  <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
  <div
    class="resizer"
    role="separator"
    tabindex="0"
    aria-orientation="vertical"
    aria-label={t("sidebar.resize")}
    aria-valuemin={MIN_WIDTH}
    aria-valuemax={MAX_WIDTH}
    aria-valuenow={width ?? undefined}
    title={t("sidebar.resize")}
    onpointerdown={onResizeStart}
    onkeydown={onResizeKey}
    ondblclick={resetWidth}
  ></div>
</aside>

{#if menu}
  <ContextMenu x={menu.x} y={menu.y} items={menu.items} ariaLabel={t("sidebar.files")} onclose={() => (menu = null)} />
{/if}

<style>
  .sidebar {
    position: relative;
    display: flex;
    flex-direction: column;
    height: 100%;
    min-width: 0;
    min-height: 0;
    overflow: hidden;
    background: var(--bg-shell);
    border-right: 1px solid var(--border);
    font-size: var(--fs-sm);
  }
  .sidebar.resizing {
    user-select: none;
  }

  /* ---------------------------------------------------------------- head */

  .head {
    flex: none;
    padding: 8px 8px 8px 10px;
    border-bottom: 1px solid var(--border);
  }
  .workspace-row {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }
  .brand {
    flex: 1;
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    padding: 3px 6px 3px 4px;
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
  }
  .brand-name {
    flex: 1;
    min-width: 0;
    font-family: var(--font-display);
    font-variation-settings: var(--font-display-settings);
    font-size-adjust: none;
    font-size: calc(var(--fs-sm) * var(--display-size-adjust));
    font-weight: 600;
    letter-spacing: -0.02em;
    color: var(--text);
  }
  .brand-chev {
    flex: none;
    display: grid;
    place-items: center;
    color: var(--muted);
  }
  /* With several vaults the brand opens the vault switcher. */
  .sidebar :global(.brand-switch) {
    flex: 1;
    min-width: 0;
    display: flex;
  }
  .sidebar :global(.brand-switch .dropdown-menu) {
    left: 0;
    right: 0;
    max-width: none;
  }
  .brand-button {
    flex: 1;
    min-width: 0;
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
    background: none;
    color: var(--muted);
    font: inherit;
    text-align: left;
    cursor: pointer;
    transition:
      background var(--t-fast) var(--ease-out),
      border-color var(--t-fast) var(--ease-out);
  }
  .brand-button:hover,
  .brand-button.open {
    background: var(--surface-hover);
    border-color: var(--border);
  }
  .brand-button:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: -2px;
  }
  .brand-button .spinner.small {
    width: 12px;
    height: 12px;
  }

  .head-actions {
    flex: none;
    display: flex;
    align-items: center;
    gap: 3px;
  }
  .head-icon-btn {
    display: grid;
    place-items: center;
    width: 26px;
    height: 26px;
    border-radius: var(--radius-sm);
    border: 1px solid transparent;
    color: var(--muted);
    transition:
      background var(--t-fast) var(--ease-out),
      border-color var(--t-fast) var(--ease-out),
      color var(--t-fast) var(--ease-out);
  }
  .head-icon-btn:hover {
    background: var(--surface-hover);
    border-color: var(--border);
    color: var(--text);
  }

  /* ---------------------------------------------------------------- body */

  .body {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    overscroll-behavior: contain;
    padding: 8px 8px 14px;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  .nav {
    display: flex;
    flex-direction: column;
    gap: 1px;
  }

  .nav-item {
    position: relative;
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 28px;
    padding: 4px 8px;
    border-radius: var(--radius-sm);
    font-size: var(--fs-sm);
    line-height: 1.35;
    color: var(--text-soft);
    text-align: left;
    transition:
      background var(--t-fast) var(--ease-out),
      color var(--t-fast) var(--ease-out);
  }
  .primary-nav > .nav-item {
    min-height: 29px;
    padding: 4px 9px;
  }
  .nav-item:hover {
    background: var(--surface-hover);
    color: var(--text);
  }
  .nav-item:focus-visible,
  .dock-btn:focus-visible,
  .dock-icon:focus-visible,
  .section-title:focus-visible {
    outline: 1.5px solid var(--focus-ring);
    outline-offset: -1.5px;
  }
  .nav-item.active {
    background: var(--surface-active);
    color: var(--text);
    font-weight: 500;
  }
  /* Rows are large click targets: they get no press-scale. */
  .nav-item:active,
  .dock-btn:active,
  .section-title:active {
    scale: 1;
  }

  /* Sliding neutral surface highlight for primary navigation (Linear-style) */
  .has-ind {
    position: relative;
  }
  .slide-ind {
    position: absolute;
    top: 0;
    left: 0;
    width: var(--ind-w, 0px);
    height: var(--ind-h, 0px);
    transform: translate(var(--ind-x, 0px), var(--ind-y, 0px));
    border-radius: var(--radius-sm);
    background: var(--surface-active);
    opacity: var(--ind-on, 0);
    pointer-events: none;
  }
  .has-ind:global([data-ready]) > .slide-ind {
    transition:
      transform var(--t-med) var(--ease-out),
      opacity var(--t-fast) var(--ease-out);
  }
  .has-ind > .nav-item {
    position: relative;
  }
  .has-ind > .nav-item.active,
  .has-ind > .nav-item.active:hover {
    background: transparent;
    box-shadow: none;
    color: var(--text);
  }
  .nav-item.drop {
    background: var(--surface-hover);
    box-shadow: inset 0 0 0 1px var(--border-hover);
  }
  .nav-icon {
    flex: none;
    display: grid;
    place-items: center;
    width: 16px;
    color: var(--muted);
    transition: color var(--t-fast) var(--ease-out);
  }
  .nav-item:hover .nav-icon {
    color: var(--text-soft);
  }
  .nav-item.active .nav-icon {
    color: var(--text);
  }
  .nav-label {
    flex: 1;
    min-width: 0;
  }
  .nav-count {
    flex: none;
    margin-left: auto;
    font-size: var(--fs-2xs);
    color: var(--muted);
  }
  .nav-item.active .nav-count {
    color: var(--muted-strong);
  }
  .due-badge {
    margin-left: auto;
    background: var(--warn-soft);
    border: none;
    color: var(--warn);
    height: 17px;
    min-width: 18px;
    padding: 0 5px;
  }
  .badge.pop {
    animation: badge-pop var(--t-enter) var(--ease-spring);
  }
  @keyframes badge-pop {
    from {
      transform: scale(0.6);
    }
  }

  /* ------------------------------------------------------------ sections */

  .section {
    display: flex;
    flex-direction: column;
    gap: 2px;
    border-radius: var(--radius-sm);
  }
  /* Files fill the rest of the body so its empty space takes the context menu and root drops. */
  .section.files {
    flex: 1 0 auto;
  }
  .section.drop-root {
    background: var(--surface-hover);
    box-shadow: inset 0 0 0 1px var(--border-hover);
  }
  .section-head {
    position: sticky;
    top: -8px;
    z-index: 1;
    display: flex;
    align-items: center;
    gap: 2px;
    margin-bottom: 0;
    background: var(--bg-shell);
  }
  .section-title {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 4px;
    height: 24px;
    padding: 0 6px 0 3px;
    border-radius: var(--radius-xs);
    font-size: 11.5px;
    font-weight: 500;
    color: var(--muted);
    text-align: left;
    transition: color var(--t-fast) var(--ease-out);
  }
  .section-title:hover {
    color: var(--text);
  }
  .section-title .chev {
    width: 12px;
  }
  .tools {
    display: flex;
    gap: 1px;
    opacity: 0;
    transition: opacity var(--t-fast) var(--ease-out);
  }
  .section-head:hover .tools,
  .tools:focus-within {
    opacity: 1;
  }
  .row-actions {
    display: flex;
    gap: 1px;
  }
  .tool {
    display: grid;
    place-items: center;
    width: 22px;
    height: 22px;
    border-radius: var(--radius-xs);
    color: var(--muted);
    transition:
      background var(--t-fast) var(--ease-out),
      color var(--t-fast) var(--ease-out);
  }
  .tool:hover:not(:disabled) {
    background: var(--surface-hover);
    color: var(--text);
  }
  .tool:disabled {
    opacity: 0.3;
    cursor: default;
  }
  .chev {
    display: grid;
    place-items: center;
    transition: transform var(--t-fast) var(--ease-out);
  }
  .chev.open {
    transform: rotate(90deg);
  }

  /* ---------------------------------------------------------------- tree */

  .tree {
    display: flex;
    flex-direction: column;
    gap: 1px;
  }
  .tree-row {
    position: relative;
    display: flex;
    align-items: center;
  }
  .tree-item {
    flex: 1;
    min-width: 0;
    min-height: 26px;
    padding-top: 3px;
    padding-bottom: 3px;
    padding-right: 8px;
    color: var(--text-soft);
  }
  .tree-folder {
    color: var(--text-soft);
    font-weight: 500;
  }
  .tree-folder.active {
    color: var(--text);
  }
  .tree-row.drop {
    background: var(--surface-hover);
    box-shadow: inset 0 0 0 1px var(--border-hover);
    border-radius: var(--radius-xs);
  }
  /* Crisp subtle vertical guide lines */
  .guide {
    position: absolute;
    top: 0;
    bottom: 0;
    width: 1px;
    background: var(--border);
    pointer-events: none;
    transition: background var(--t-fast) var(--ease-out);
  }
  .tree:hover .guide {
    background: var(--border-strong);
  }
  .chev-btn {
    position: absolute;
    top: 50%;
    transform: translateY(-50%);
    width: 16px;
    height: 20px;
    display: grid;
    place-items: center;
    color: var(--muted);
    border-radius: var(--radius-xs);
  }
  .chev-btn:hover {
    color: var(--text);
    background: var(--surface-hover);
  }
  .row-actions {
    position: absolute;
    right: 2px;
    top: 50%;
    transform: translateY(-50%);
    opacity: 0;
    pointer-events: none;
    border-radius: var(--radius-xs);
    padding-left: 4px;
  }
  .tree-row:focus-within .row-actions {
    opacity: 1;
    pointer-events: auto;
    background: var(--bg-shell);
  }
  .tree-row:hover .row-actions {
    opacity: 1;
    pointer-events: auto;
    background: var(--surface-hover);
  }
  .tree-row:has(.tree-item.active):hover .row-actions,
  .tree-row:has(.tree-item.active):focus-within .row-actions {
    background: var(--surface-active);
  }
  .tree-row:has(.row-actions):hover .tree-item,
  .tree-row:has(.row-actions):focus-within .tree-item {
    padding-right: 52px;
  }
  .creator {
    cursor: text;
  }
  .create-input {
    flex: 1;
    min-width: 0;
    padding: 0 5px;
    height: 22px;
    min-height: 22px;
    font: inherit;
    color: var(--text);
    background: var(--bg);
    border: 1px solid var(--accent);
    border-radius: var(--radius-xs);
    box-shadow: 0 0 0 2px var(--accent-ring);
    outline: none;
  }

  .hint {
    display: flex;
    gap: 8px;
    margin: 4px 2px;
    padding: 9px 10px;
    font-size: var(--fs-xs);
    line-height: 1.5;
    color: var(--muted);
    border: 1px dashed var(--border);
    border-radius: var(--radius-sm);
    background: transparent;
  }
  .hint :global(svg) {
    flex: none;
    margin-top: 2px;
    color: var(--muted);
  }

  /* ------------------------------------------------------- reading paths */

  .path-head {
    padding: 0;
    gap: 0;
    min-height: 34px;
    cursor: default;
  }
  .path-tree {
    display: inline-flex;
    flex: none;
  }
  .path-head.active .path-chev {
    color: var(--text-soft);
  }
  .path-chev {
    flex: none;
    align-self: stretch;
    display: grid;
    place-items: center;
    width: 20px;
    border-radius: var(--radius-xs);
    color: var(--muted);
  }
  .path-chev:hover {
    color: var(--text);
  }
  .path-name {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 7px;
    align-self: stretch;
    padding: 4px 8px 4px 2px;
    border-radius: var(--radius-xs);
    color: inherit;
    font: inherit;
    text-align: left;
  }
  .path-meta {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .path-top {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }
  .path-bar {
    display: block;
    width: 100%;
    height: 1.5px;
    border-radius: 999px;
    background: var(--border);
    overflow: hidden;
  }
  .path-fill {
    display: block;
    height: 100%;
    border-radius: 999px;
    background: var(--accent);
    transition: width var(--t-med) var(--ease-out);
  }
  .path-fill.grown {
    background: var(--ok);
  }
  .path-chev:focus-visible,
  .path-name:focus-visible {
    outline: 1.5px solid var(--focus-ring);
    outline-offset: -1.5px;
  }
  .path-head .chev {
    width: 14px;
    color: inherit;
  }
  .count {
    flex: none;
    font-size: 10.5px;
    color: var(--muted);
  }
  .count.grown {
    color: var(--ok);
  }
  .path-read {
    flex: none;
    display: grid;
    place-items: center;
    color: var(--ok);
  }
  .path-pages {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: 1px;
    margin-left: 14px;
    padding-left: 6px;
    border-left: 1px solid var(--border);
  }
  .path-input {
    width: 100%;
    min-height: 28px;
    height: 28px;
    margin: 2px 0;
    padding: 2px 8px;
    font-size: var(--fs-sm);
    line-height: 1.3;
    background: var(--surface);
    border: 1px solid var(--accent);
    border-radius: var(--radius-xs);
    color: var(--text);
  }
  .path-input:focus {
    border-color: var(--accent);
    box-shadow: 0 0 0 2px var(--accent-ring);
  }
  .path-page {
    min-height: 26px;
    padding: 3px 8px 3px 6px;
    border-radius: var(--radius-xs);
  }
  .path-page.missing {
    opacity: 0.5;
    text-decoration: line-through;
  }
  .path-num {
    flex: none;
    min-width: 14px;
    font-size: var(--fs-2xs);
    color: var(--muted);
    text-align: right;
  }
  .path-empty {
    margin: 2px 0 4px 10px;
    font-size: var(--fs-xs);
    color: var(--muted);
  }
  .path-plant-empty {
    display: flex;
    align-items: center;
    gap: 6px;
    width: 100%;
    padding: 6px 8px;
    border: 1px dashed var(--border);
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--muted);
    font-size: var(--fs-xs);
    line-height: 1.3;
    text-align: left;
    cursor: pointer;
    transition:
      background var(--t-fast) var(--ease-out),
      border-color var(--t-fast) var(--ease-out),
      color var(--t-fast) var(--ease-out);
  }
  .path-plant-empty:hover {
    background: var(--surface-hover);
    border-color: var(--border-strong);
    color: var(--text);
  }
  .path-plant-empty :global(svg) {
    flex: none;
    color: var(--muted-strong);
  }

  /* ------------------------------------------------------ saved searches */

  .saved-row {
    position: relative;
    display: flex;
    align-items: center;
  }
  .saved-row .nav-item {
    flex: 1;
    min-width: 0;
    padding-right: 26px;
  }
  .saved-remove {
    position: absolute;
    right: 2px;
    width: 20px;
    height: 20px;
    opacity: 0;
  }
  .saved-row:hover .saved-remove,
  .saved-remove:focus-visible {
    opacity: 1;
  }

  /* ---------------------------------------------------------------- tags */

  .section-count {
    font-size: 10.5px;
    color: var(--muted);
    padding-right: 4px;
  }
  .tags-toggle-head {
    font-size: 11px;
    color: var(--muted);
    padding: 2px 4px;
    border-radius: var(--radius-xs);
    transition: color var(--t-fast) var(--ease-out), background var(--t-fast) var(--ease-out);
  }
  .tags-toggle-head:hover {
    color: var(--text);
    background: var(--surface-hover);
  }
  .tag-filter-wrap {
    display: flex;
    align-items: center;
    gap: 6px;
    height: 26px;
    margin: 2px 2px 6px;
    padding: 0 7px;
    border: 1px solid var(--border);
    border-radius: var(--radius-xs);
    background: var(--bg);
    color: var(--muted);
    transition: border-color var(--t-fast) var(--ease-out);
  }
  .tag-filter-wrap:focus-within {
    border-color: var(--accent);
  }
  .tag-filter {
    flex: 1;
    min-width: 0;
    min-height: 0;
    height: 100%;
    padding: 0;
    border: none;
    background: transparent;
    color: var(--text);
    font-size: var(--fs-2xs);
  }
  .tag-filter:focus {
    outline: none;
    box-shadow: none;
    border-color: transparent;
  }
  .tag-cloud {
    display: flex;
    flex-wrap: wrap;
    align-content: flex-start;
    gap: 4px;
    padding: 2px 2px 0;
  }
  .tag-cloud.expanded {
    max-height: 176px;
    overflow-y: auto;
    padding-right: 4px;
  }
  .tag-more {
    color: var(--muted);
    border-style: dashed;
  }
  .tag-more:hover {
    border-style: solid;
    color: var(--text);
  }
  .tags-empty {
    font-size: var(--fs-2xs);
    color: var(--muted);
    padding: 4px 2px;
  }
  .tag-pill {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    max-width: 100%;
    height: 22px;
    padding: 0 7px;
    border-radius: var(--radius-xs);
    border: 1px solid var(--border);
    background: transparent;
    color: var(--text-soft);
    font-size: var(--fs-2xs);
    font-weight: 500;
    transition:
      background var(--t-fast) var(--ease-out),
      border-color var(--t-fast) var(--ease-out),
      color var(--t-fast) var(--ease-out);
  }
  .tag-pill:hover {
    background: var(--surface-hover);
    border-color: var(--border-strong);
    color: var(--text);
  }
  .tag-pill.active {
    background: var(--surface-active);
    border-color: var(--border-strong);
    color: var(--text);
  }
  .tag-dot {
    flex: none;
    width: 5px;
    height: 5px;
    border-radius: 50%;
    background: var(--chip-ink, var(--muted));
    opacity: 0.85;
  }
  .tag-pill.active .tag-dot {
    background: var(--chip-ink, var(--text));
    opacity: 1;
  }
  .tag-name {
    min-width: 0;
  }
  .tag-count {
    flex: none;
    font-size: 10px;
    color: var(--muted);
  }
  .tag-pill.active .tag-count {
    color: var(--text-soft);
  }

  /* --------------------------------------------------------- bottom dock */

  .foot {
    flex: none;
    display: flex;
    align-items: center;
    gap: 3px;
    padding: 6px 8px;
    border-top: 1px solid var(--border);
    background: var(--bg-shell);
  }
  .dock-btn {
    flex: 1;
    min-width: 0;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    height: 28px;
    padding: 0 9px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-soft);
    font-size: var(--fs-xs);
    font-weight: 500;
    transition:
      background var(--t-fast) var(--ease-out),
      border-color var(--t-fast) var(--ease-out),
      color var(--t-fast) var(--ease-out);
  }
  .dock-btn:hover {
    background: var(--surface-hover);
    border-color: var(--border-strong);
    color: var(--text);
  }
  .dock-icon {
    flex: none;
    display: grid;
    place-items: center;
    width: 28px;
    height: 28px;
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
    color: var(--muted);
    transition:
      background var(--t-fast) var(--ease-out),
      border-color var(--t-fast) var(--ease-out),
      color var(--t-fast) var(--ease-out);
  }
  .dock-icon:hover {
    background: var(--surface-hover);
    color: var(--text);
  }
  .dock-icon.active {
    background: var(--surface-active);
    color: var(--text);
  }
  .dock-kbd {
    font-size: var(--fs-xs);
    font-weight: 500;
  }

  /* --------------------------------------------------------- resize grip */

  .resizer {
    position: absolute;
    top: 0;
    right: 0;
    bottom: 0;
    z-index: 2;
    width: 6px;
    cursor: col-resize;
    touch-action: none;
  }
  .resizer::after {
    content: "";
    position: absolute;
    top: 0;
    bottom: 0;
    left: 3px;
    width: 1px;
    background: transparent;
    transition: background var(--t-fast) var(--ease-out);
  }
  .resizer:hover::after {
    background: var(--border-hover);
  }
  .resizer:focus-visible::after,
  .sidebar.resizing .resizer::after {
    background: var(--accent);
  }
  .resizer:focus-visible {
    outline: none;
  }

  .row-emoji {
    font-size: var(--fs-sm);
    line-height: 1;
  }
</style>
