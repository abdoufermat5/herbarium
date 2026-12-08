<script module lang="ts">
  /** Where the previous page's progress bar ended, so the next page's bar continues from it. */
  const hud = { start: 0, fill: 0 };
</script>

<script lang="ts">
  import { onMount, onDestroy } from "svelte";
  import { api } from "../lib/api";
  import {
    app,
    session,
    recordGrade,
    fmtClock,
    reloadPages,
    onPageEvents,
    toast,
    errorMessage,
    deletePages,
    movePages,
    duplicatePage,
    nextReviewPage,
    goView,
    openPage,
    openInPath,
    openPlantPath,
    setPageInPath,
    refreshPathProgress,
    openPathView,
    openSettings,
    readerActions,
    closeSplit,
    swapSplit,
  } from "../lib/state.svelte";
  import { pathGrowth, wasCelebrated, markCelebrated } from "../lib/grove";
  import { celebrate } from "../lib/celebrate";
  import { isTypingTarget } from "../lib/typing";
  import { treeStage } from "../lib/tree";
  import PathTree from "./PathTree.svelte";
  import { registerLeaveGuard } from "../lib/navigation.svelte";
  import { confirmAction, confirmState } from "../lib/confirm.svelte";
  import { folderPickerState } from "../lib/folder-picker.svelte";
  import { fmtDate, fmtDateTime, timeAgo, fmtDuration, fmtDurationShort, dueInfo, modKey } from "../lib/format";
  import { shortcutHint } from "../lib/shortcuts";
  import { offerWebLink, pageLinkId } from "../lib/links";
  import type { HealthIssue, Highlight, HighlightColor, Page, PageLinks, PageMeta, PageStorage, ReviewGrade, ReviewPreview, StorageChange } from "../lib/types";
  import Icon from "../lib/Icon.svelte";
  import { t } from "../lib/i18n.svelte";
  import PresetButtons from "./PresetButtons.svelte";
  import VitalityLeaf from "./VitalityLeaf.svelte";
  import { reducedMotion } from "../lib/motion";
  import { loadHtmlEditor } from "../lib/lazy";
  import HistoryPanel from "./HistoryPanel.svelte";
  import { exportPageFile, exportPrintablePageFile } from "../lib/exports";
  import { ICON_CHOICES, tagColor } from "../lib/appearance";
  import ProposalPanel from "./ProposalPanel.svelte";
  import ShareMenu from "./ShareMenu.svelte";
  import FindBar from "./FindBar.svelte";
  import { prefs, setPref, READER_ZOOMS, getScrollBookmark, saveScrollBookmark } from "../lib/prefs.svelte";
  import DropdownMenu, { type DropdownMenuItem } from "./DropdownMenu.svelte";
  import { loadEditors, currentEditor } from "../lib/editors.svelte";
  // Single source of truth for the page storage shim, shared with the Rust
  // reader via `include_str!` in `desktop/src/protocol.rs`.
  import storageShimJs from "../../desktop/src/storage_shim.js?raw";

  let { id, secondary = false }: { id: string; secondary?: boolean } = $props();

  // `localStorage` and `window.storage` are supported by the reader's shim, so
  // they no longer indicate a Claude-only page; `window.claude` still does.
  const CLAUDE_MARKERS = [
    "window.claude",
    "claude.ai",
    "webui.chat",
    "window.parent.postMessage",
  ];

  // The draft preview renders the unsaved source in a sandboxed iframe. The
  // app's own CSP is inherited by `srcdoc`, so this policy can only tighten it;
  // it mirrors the served page's policy (assets over `herbarium:`, CDNs only
  // when the page allows them) so the preview never grants more than the page.
  const DRAFT_CSP_BLOCK =
    "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; font-src herbarium: data:; img-src herbarium: data: blob:; media-src herbarium: data: blob:; connect-src 'none'; frame-src 'none'; object-src 'none'; form-action 'none'";
  const DRAFT_CSP_ALLOW =
    "default-src 'none'; script-src 'unsafe-inline' 'unsafe-eval' 'wasm-unsafe-eval' herbarium: https://cdnjs.cloudflare.com https://cdn.jsdelivr.net https://unpkg.com https://code.jquery.com; style-src 'unsafe-inline' herbarium: https://fonts.googleapis.com https://cdnjs.cloudflare.com https://cdn.jsdelivr.net https://unpkg.com; font-src herbarium: data: https://fonts.gstatic.com https://cdnjs.cloudflare.com https://cdn.jsdelivr.net https://unpkg.com; img-src herbarium: https: data: blob:; media-src herbarium: https: data: blob:; connect-src herbarium: https://fonts.googleapis.com https://fonts.gstatic.com https://cdnjs.cloudflare.com https://cdn.jsdelivr.net https://unpkg.com https://code.jquery.com https://esm.sh; worker-src blob: herbarium:; frame-src 'none'; object-src 'none'; form-action 'none'";

  /** Maximum tag chips rendered in the reader header before collapsing into `+N`. */
  const MAX_HEADER_TAGS = 3;

  /** Namespaces a page's saved state lives in. */
  const STORAGE_AREAS = ["local", "personal", "shared"] as const;
  const EMPTY_STORAGE: PageStorage = { local: {}, personal: {}, shared: {} };

  function storageCount(state: PageStorage): number {
    return STORAGE_AREAS.reduce((n, area) => n + Object.keys(state[area]).length, 0);
  }

  /** Metadata comparison for external-change detection. */
  function metaSignature(meta: PageMeta): string {
    return JSON.stringify(meta);
  }

  /** Escape JSON for an inline script: `<` can close it early, U+2028/9 are illegal. */
  function escapeScriptJson(json: string): string {
    return json
      .replace(/</g, "\\u003c")
      .replace(/\u2028/g, "\\u2028")
      .replace(/\u2029/g, "\\u2029");
  }

  let page = $state<Page | null>(null);
  /** What the open page saved for itself; loaded with `storage.get`, kept in step with writes. */
  let storage = $state<PageStorage>(EMPTY_STORAGE);
  let error = $state<string | null>(null);
  /** Intervals each grade would schedule for the open page (review session only). */
  let preview = $state<ReviewPreview | null>(null);
  /** Which button was just pressed, for the ~400ms of feedback. */
  let pressed = $state<ReviewGrade | "skip" | null>(null);
  let pressTimer: ReturnType<typeof setTimeout> | undefined;
  /** The reader's content is sliding out: another page is about to open. */
  let leaving = $state(false);
  /** The review bar just changed the schedule: its date springs in once. */
  let pulse = $state(false);
  let pulseTimer: ReturnType<typeof setTimeout> | undefined;
  function pulseBar() {
    pulse = true;
    clearTimeout(pulseTimer);
    pulseTimer = setTimeout(() => (pulse = false), 600);
  }

  // Review-session HUD: progress, the clock and the spring-driven fill.
  const handled = $derived(session.graded + session.skipped);
  const sessionTotal = $derived(Math.max(session.total, handled + 1));
  let clockNow = $state(Date.now());
  const clock = $derived(fmtClock(clockNow - session.startedAt));
  let fill = $state(hud.start === session.startedAt ? hud.fill : 0);

  $effect(() => {
    if (!app.reviewSession) return;
    const timer = setInterval(() => (clockNow = Date.now()), 1000);
    return () => clearInterval(timer);
  });

  // Continue the bar from where the previous page left it, so it visibly moves.
  $effect(() => {
    if (!app.reviewSession) return;
    const target = Math.min(1, handled / sessionTotal);
    hud.start = session.startedAt;
    const raf = requestAnimationFrame(() => {
      fill = target;
      hud.fill = target;
    });
    return () => cancelAnimationFrame(raf);
  });
  let frameReady = $state(false);
  let saving = $state(false);
  let deleting = $state(false);
  let frameTimer: ReturnType<typeof setTimeout> | undefined;

  /** The page disappeared from the vault on disk (external delete). */
  let pageGone = $state(false);
  /** Updated-at taken from the last load/save; sent as `baseUpdatedAt` so a stale write fails. */
  let baseUpdatedAt = $state(0);
  /** Set when a save was rejected with `conflict:`; holds which draft was refused. */
  let conflict = $state<{ kind: "source" | "meta" } | null>(null);

  // Draft state for the details inspector
  let dTitle = $state("");
  let dFolder = $state("");
  let dTags = $state<string[]>([]);
  let dNote = $state("");
  let tagInput = $state("");

  const claudeDependent = $derived(
    !!page && CLAUDE_MARKERS.some((m) => page!.html.toLowerCase().includes(m)),
  );
  const due = $derived(page ? dueInfo(page.meta.nextReview) : null);
  const dirty = $derived(isDirty());
  const hasStorageData = $derived(storageCount(storage) > 0);

  function sameTags(a: string[], b: string[]): boolean {
    return a.length === b.length && a.every((v, i) => v === b[i]);
  }

  function isDirty(): boolean {
    if (!page) return false;
    return (
      dTitle !== page.meta.title ||
      dFolder !== (page.meta.folder ?? "") ||
      !sameTags(dTags, page.meta.tags) ||
      dNote !== page.meta.note
    );
  }

  function syncDraft(meta: PageMeta) {
    dTitle = meta.title;
    dFolder = meta.folder ?? "";
    dTags = [...meta.tags];
    dNote = meta.note;
    tagInput = "";
  }

  /* -------------------------------------------------------------- page state */

  // Writes flow one way: the served iframe posts batches of changes, the reader
  // validates them, debounces, and persists them under its own page id. The
  // page's state is then applied locally so a rescan never mistakes the write
  // for an external edit and reloads the frame.
  interface StorageBatch {
    id: string;
    changes: StorageChange[];
  }

  let servedFrame: HTMLIFrameElement | undefined = $state();
  let pendingStorage: StorageBatch | null = null;
  let storageTimer: ReturnType<typeof setTimeout> | undefined;
  let storageChain: Promise<void> = Promise.resolve();

  function applyStorageState(id: string, state: PageStorage) {
    if (page && page.meta.id === id) {
      storage = state;
      // The palette offers "Reset page data" for the open page from this count.
      if (!secondary) app.readStorageKeys = storageCount(state);
    }
  }

  /** Validate one `herbarium:storage` message; the page id never comes from it. */
  function sanitizeChanges(raw: unknown): StorageChange[] {
    if (!Array.isArray(raw)) return [];
    const out: StorageChange[] = [];
    for (const entry of raw) {
      if (out.length >= 10_000) break;
      if (!entry || typeof entry !== "object") continue;
      const { area, key, value } = entry as Record<string, unknown>;
      if (typeof area !== "string") continue;
      if (area !== "local" && area !== "personal" && area !== "shared") continue;
      if (typeof key !== "string") continue;
      const keyChars = Array.from(key).length;
      if (keyChars < 1 || keyChars > 200) continue;
      let stringValue: string | null;
      if (value === null) stringValue = null;
      else if (typeof value === "string") stringValue = value;
      else continue;
      out.push({ area, key, value: stringValue });
    }
    return out;
  }

  function enqueueStorage(id: string, changes: StorageChange[]) {
    if (pendingStorage && pendingStorage.id !== id) void flushStorage();
    if (!pendingStorage) pendingStorage = { id, changes: [] };
    pendingStorage.changes.push(...changes);
    clearTimeout(storageTimer);
    storageTimer = setTimeout(() => void flushStorage(), 300);
  }

  /**
   * Persist queued changes in order; safe to call with nothing queued. Resolves
   * once every queued write for the page has reached the backend, so callers
   * that are about to reload the frame can await it first. Write failures are
   * logged and never reject, so a failed flush cannot block the reload.
   */
  function flushStorage(): Promise<void> {
    clearTimeout(storageTimer);
    const batch = pendingStorage;
    pendingStorage = null;
    if (!batch) return storageChain;
    storageChain = storageChain.then(async () => {
      try {
        applyStorageState(batch.id, await api.writeStorage(batch.id, batch.changes));
      } catch (e) {
        console.error("storage write failed", e);
      }
    });
    return storageChain;
  }

  /** Best effort: persist queued state when the window is closed. */
  const onPageHide = () => void flushStorage();

  function onStorageMessage(event: MessageEvent) {
    const p = page;
    const frame = servedFrame;
    if (!p || !frame || event.source !== frame.contentWindow) return;
    const data = event.data as { type?: unknown; changes?: unknown; items?: unknown } | null;
    if (data?.type === "herbarium:headings") {
      toc = sanitizeHeadings(data.items);
      return;
    }
    if (data?.type === "herbarium:selection") {
      onFrameSelection(data as unknown as FrameSelection);
      return;
    }
    if (data?.type === "herbarium:highlight-click") {
      const id = (data as { id?: unknown }).id;
      if (typeof id === "string") focusHighlight(id);
      return;
    }
    if (data?.type === "herbarium:link") {
      const href = (data as { href?: unknown }).href;
      if (typeof href === "string") void followLink(href);
      return;
    }
    if (data?.type === "herbarium:highlights-applied") {
      const found = (data as { found?: unknown }).found;
      anchored = new Set(Array.isArray(found) ? found.filter((x): x is string => typeof x === "string") : []);
      return;
    }
    if (data?.type === "herbarium:find-result") {
      const d = data as { query?: unknown; total?: unknown; current?: unknown };
      if (typeof d.total === "number" && typeof d.current === "number") {
        if (findOpen && findQuery.trim().length > 0) {
          findTotal = Math.max(0, Math.floor(d.total));
          findCurrent = Math.max(0, Math.floor(d.current));
        } else {
          findTotal = 0;
          findCurrent = 0;
        }
      }
      return;
    }
    if (data?.type === "herbarium:find-open") {
      const d = data as { selection?: unknown };
      const sel =
        typeof d.selection === "string" && d.selection.trim()
          ? d.selection.trim().slice(0, 200)
          : undefined;
      openFind(sel);
      return;
    }
    if (data?.type === "herbarium:find-key") {
      const d = data as { action?: unknown };
      if (d.action === "next") stepFind(1);
      else if (d.action === "prev") stepFind(-1);
      else if (d.action === "close") closeFind();
      return;
    }
    if (data?.type === "herbarium:scroll-state") {
      const d = data as { progress?: unknown; scrollY?: unknown; activeHeading?: unknown };
      const progress =
        typeof d.progress === "number" && Number.isFinite(d.progress)
          ? Math.min(1, Math.max(0, d.progress))
          : 0;
      const scrollY =
        typeof d.scrollY === "number" && Number.isFinite(d.scrollY)
          ? Math.max(0, d.scrollY)
          : 0;
      const heading =
        typeof d.activeHeading === "number" && Number.isInteger(d.activeHeading)
          ? d.activeHeading
          : -1;
      scrollProgress = progress;
      activeHeading = heading;
      const pageId = p.meta.id;
      clearTimeout(scrollSaveTimer);
      scrollSaveTimer = setTimeout(() => {
        saveScrollBookmark(pageId, progress, scrollY);
      }, 300);
      return;
    }
    if (data?.type === "herbarium:print-request") {
      if (!editing && !pageGone) {
        void exportPrintablePageFile(p.meta, !quizMode);
      }
      return;
    }
    if (!data || data.type !== "herbarium:storage") return;
    const changes = sanitizeChanges(data.changes);
    if (changes.length > 0) enqueueStorage(p.meta.id, changes);
  }

  // A page's script can post the same message as a click: follow at most one
  // link a second, so pages cannot bounce the reader between each other.
  let lastLinkAt = 0;

  /** Follow a link clicked in the page: another page opens here, a web link is offered. */
  async function followLink(href: string) {
    const now = Date.now();
    if (now - lastLinkAt < 1000 || href.length > 4096 || editing) return;
    lastLinkAt = now;
    const id = pageLinkId(href);
    if (id !== null) {
      const known = () => app.library.some((p) => p.id === id) || app.pages.some((p) => p.id === id);
      if (!known()) await reloadPages(true);
      if (known()) await openPage(id);
      else toast(t("deepLink.notFound"), "error");
    } else if (/^https?:\/\//i.test(href)) {
      offerWebLink(href);
    }
  }

  /** Discard a page's saved state and reload its frame with an empty shim. */
  async function resetStorage() {
    const p = page;
    if (!p || pageGone) return;
    const ok = await confirmAction({
      title: t("read.resetStorageTitle"),
      message: t("read.resetStorageMessage"),
      confirmLabel: t("read.resetStorageConfirm"),
      danger: true,
    });
    if (!ok) return;
    // A reset discards everything, including writes still waiting to be sent.
    pendingStorage = null;
    clearTimeout(storageTimer);
    try {
      // Let any write already in flight land before the clear, so it cannot
      // reappear in the state the reloaded frame reads.
      await storageChain;
      applyStorageState(p.meta.id, await api.clearStorage(p.meta.id));
      // The old frame may queue more writes while the clear runs; drop them so
      // they cannot repopulate the state the page just reset.
      // `pendingStorage` may have been set by a message during the awaits above.
      const queued = pendingStorage as StorageBatch | null;
      if (queued && queued.id === p.meta.id) {
        pendingStorage = null;
        clearTimeout(storageTimer);
      }
      reloadFrame();
      toast(t("read.resetDone"), "success");
    } catch (e) {
      toast(`${t("read.resetFailed")}: ${errorMessage(e)}`, "error");
    }
  }

  /* ------------------------------------------------------------------ tags */

  function normalizeTag(raw: string): string {
    return raw.trim().replace(/^#/, "").replace(/\s+/g, " ");
  }

  function normalizeTags(list: string[]): string[] {
    const out: string[] = [];
    for (const raw of list) {
      const tag = normalizeTag(raw);
      if (tag && !out.includes(tag)) out.push(tag);
    }
    return out;
  }

  function addTag(raw: string) {
    const tag = normalizeTag(raw);
    if (!tag) return;
    if (!dTags.includes(tag)) dTags = [...dTags, tag];
    tagInput = "";
  }

  function removeTag(tag: string) {
    dTags = dTags.filter((x) => x !== tag);
  }

  function onTagKey(e: KeyboardEvent) {
    if (e.key === "Enter" || e.key === "," || e.key === ";") {
      e.preventDefault();
      addTag(tagInput);
    } else if (e.key === "Backspace" && tagInput === "" && dTags.length > 0) {
      removeTag(dTags[dTags.length - 1]);
    }
  }

  function commitTagInput() {
    if (tagInput.trim()) addTag(tagInput);
  }

  /* ------------------------------------------------------------- load/save */

  async function load() {
    error = null;
    pageGone = false;
    conflict = null;
    frameReady = false;
    findTotal = 0;
    findCurrent = 0;
    scrollProgress = 0;
    activeHeading = -1;
    clearTimeout(scrollSaveTimer);
    try {
      await flushStorage();
      const loaded = await api.getPage(id);
      page = loaded;
      storage = EMPTY_STORAGE;
      if (!secondary) app.readStorageKeys = 0;
      void api
        .getStorage(id)
        .then((state) => applyStorageState(id, state))
        .catch((e) => console.error(e));
      void api
        .markRead(id)
        .then(() => (app.paths.some((p) => p.pages.includes(id)) ? refreshPathProgress() : undefined))
        .catch((e) => console.error(e));
      baseUpdatedAt = loaded.meta.updatedAt;
      source = loaded.html;
      syncDraft(loaded.meta);
      reloadFrame();
      if (!secondary && app.reviewSession) {
        // Label the grade buttons with what each one would schedule now.
        void api
          .previewReview(id)
          .then((value) => {
            if (page?.meta.id === id) preview = value;
          })
          .catch((e) => console.error(e));
      } else {
        preview = null;
      }
    } catch (e) {
      error = errorMessage(e);
    }
  }

  function back() {
    void goView(app.view);
  }

  function reloadFrame(bumpNonce = true) {
    frameReady = false;
    selection = null;
    if (bumpNonce) previewNonce++;
    clearTimeout(frameTimer);
    frameTimer = setTimeout(() => (frameReady = true), 1200);
  }

  function markReady() {
    clearTimeout(frameTimer);
    frameReady = true;
    sendToFrame({ type: "herbarium:zoom", zoom: prefs.readerZoom });
    sendThemeAdapt();
    if (page) {
      const bm = getScrollBookmark(page.meta.id);
      if (bm && (bm.progress > 0.02 || bm.scrollY > 40)) {
        sendToFrame({ type: "herbarium:scroll-restore", progress: bm.progress, scrollY: bm.scrollY });
      }
    }
    selection = null;
    sendHighlights();
    if (findOpen && findQuery.trim()) {
      sendFind(findQuery, findMatchCase, findWholeWord, true);
    }
  }

  /* ---------------------------------------------------- highlights & notes */

  interface FrameSelection {
    text: string;
    prefix?: string;
    suffix?: string;
    rect?: { x: number; y: number; w: number; h: number };
  }

  const HIGHLIGHT_COLORS: HighlightColor[] = ["yellow", "green", "blue", "pink"];
  const highlights = $derived<Highlight[]>(page?.meta.ext?.highlights ?? []);
  /** Highlights the page could place (others lost their text in an edit). */
  let anchored = $state<Set<string>>(new Set());
  /** The selection in the page, with where to show the highlight toolbar. */
  let selection = $state<(FrameSelection & { left: number; top: number }) | null>(null);
  let focusedHighlight = $state<string | null>(null);

  function sendHighlights() {
    sendToFrame({
      type: "herbarium:highlights",
      quiz: quizMode,
      items: highlights.map((h) => ({
        id: h.id,
        quote: h.quote,
        prefix: h.prefix,
        suffix: h.suffix,
        color: h.color,
        recall: !!h.recall,
      })),
    });
  }

  function onFrameSelection(sel: FrameSelection) {
    const frame = servedFrame;
    if (!frame || typeof sel.text !== "string" || !sel.text.trim() || !sel.rect || editing) {
      selection = null;
      return;
    }
    const box = frame.getBoundingClientRect();
    const zoom = prefs.readerZoom || 1;
    const relY = sel.rect.y * zoom;
    const relBottom = (sel.rect.y + sel.rect.h) * zoom;
    const rawLeft = box.left + (sel.rect.x + sel.rect.w / 2) * zoom;
    const halfToolbar = 148;
    const minLeft = Math.min(box.left + halfToolbar, box.left + box.width / 2);
    const maxLeft = Math.max(box.right - halfToolbar, box.left + box.width / 2);
    const clampedLeft = Math.min(Math.max(minLeft, rawLeft), maxLeft);
    const toolbarHeight = 38;
    const rawTop = relY < 52 ? box.top + relBottom + 8 : box.top + relY - (toolbarHeight + 8);
    const maxTop = Math.max(box.top + 8, box.bottom - toolbarHeight - 8);
    const clampedTop = Math.min(Math.max(box.top + 8, rawTop), maxTop);
    selection = {
      text: sel.text.slice(0, 2000),
      prefix: typeof sel.prefix === "string" ? sel.prefix.slice(-64) : "",
      suffix: typeof sel.suffix === "string" ? sel.suffix.slice(0, 64) : "",
      left: clampedLeft,
      top: clampedTop,
    };
  }

  function onWindowResize() {
    if (selection) selection = null;
  }

  /** Apply a highlight change: adopt the page meta and redraw the marks. */
  function adoptHighlights(meta: PageMeta) {
    if (!page) return;
    page.meta = meta;
    baseUpdatedAt = meta.updatedAt;
    sendHighlights();
  }

  async function highlightSelection(color: HighlightColor, withNote = false, recall = false) {
    const p = page;
    const sel = selection;
    if (!p || !sel || pageGone) return;
    selection = null;
    try {
      const out = await api.addHighlight(p.meta.id, {
        quote: sel.text,
        prefix: sel.prefix ?? "",
        suffix: sel.suffix ?? "",
        color,
        recall,
      });
      adoptHighlights(out.page);
      if (withNote) focusHighlight(out.highlight.id);
    } catch (e) {
      toast(`${t("hl.failed")}: ${errorMessage(e)}`, "error");
    }
  }

  async function toggleHighlightRecall(h: Highlight) {
    const p = page;
    if (!p) return;
    try {
      adoptHighlights((await api.updateHighlight(p.meta.id, h.id, { recall: !h.recall })).page);
    } catch (e) {
      toast(`${t("hl.failed")}: ${errorMessage(e)}`, "error");
    }
  }

  async function saveHighlightNote(id: string, note: string) {
    const p = page;
    const current = highlights.find((h) => h.id === id);
    if (!p || !current || (current.note ?? "") === note.trim()) return;
    try {
      adoptHighlights((await api.updateHighlight(p.meta.id, id, { note })).page);
    } catch (e) {
      toast(`${t("hl.failed")}: ${errorMessage(e)}`, "error");
    }
  }

  async function recolorHighlight(id: string, color: HighlightColor) {
    const p = page;
    if (!p) return;
    try {
      adoptHighlights((await api.updateHighlight(p.meta.id, id, { color })).page);
    } catch (e) {
      toast(`${t("hl.failed")}: ${errorMessage(e)}`, "error");
    }
  }

  async function removeHighlight(id: string) {
    const p = page;
    if (!p) return;
    try {
      adoptHighlights((await api.removeHighlight(p.meta.id, id)).page);
    } catch (e) {
      toast(`${t("hl.failed")}: ${errorMessage(e)}`, "error");
    }
  }

  /** Show a highlight's note in the details panel and the passage in the page. */
  function focusHighlight(id: string) {
    focusedHighlight = id;
    if (!secondary) {
      if (app.focusMode) app.focusMode = false;
      app.inspectorOpen = true;
    }
    sendToFrame({ type: "herbarium:highlight-scroll", id });
    if (!secondary) {
      setTimeout(() => document.getElementById(`hl-note-${id}`)?.focus(), 50);
    }
  }

  /* ----------------------------------------------------------- find in page */

  let findOpen = $state(false);
  let findQuery = $state("");
  let findMatchCase = $state(false);
  let findWholeWord = $state(false);
  let findTotal = $state(0);
  let findCurrent = $state(0);
  let findBarRef: { focusInput: () => void } | null | undefined = $state(null);
  let findTimer: ReturnType<typeof setTimeout> | undefined;

  function sendFind(query: string, matchCase: boolean, wholeWord: boolean, immediate = false) {
    clearTimeout(findTimer);
    if (!query.trim()) {
      clearFind();
      return;
    }
    const run = () => {
      sendToFrame({ type: "herbarium:find", query, matchCase, wholeWord });
    };
    if (immediate) run();
    else findTimer = setTimeout(run, 35);
  }

  function stepFind(delta: 1 | -1) {
    if (!findQuery.trim()) return;
    sendToFrame({ type: "herbarium:find-step", delta });
  }

  function clearFind() {
    clearTimeout(findTimer);
    sendToFrame({ type: "herbarium:find-clear" });
    findTotal = 0;
    findCurrent = 0;
  }

  function openFind(initialQuery?: string) {
    if (editing || !page) return;
    selection = null;
    findOpen = true;
    if (initialQuery && initialQuery.trim()) {
      findQuery = initialQuery;
      sendFind(findQuery, findMatchCase, findWholeWord, true);
    } else if (findQuery.trim()) {
      sendFind(findQuery, findMatchCase, findWholeWord, true);
    }
    requestAnimationFrame(() => findBarRef?.focusInput());
  }

  function closeFind() {
    if (!findOpen) return;
    findOpen = false;
    clearFind();
    requestAnimationFrame(() => {
      if (document.activeElement === document.body) {
        document.querySelector<HTMLElement>(".read .bar button")?.focus();
      }
    });
  }

  function onFindQuery(q: string) {
    findQuery = q;
    sendFind(q, findMatchCase, findWholeWord, false);
  }

  function toggleFindCase() {
    findMatchCase = !findMatchCase;
    if (findQuery.trim()) sendFind(findQuery, findMatchCase, findWholeWord, true);
  }

  function toggleFindWord() {
    findWholeWord = !findWholeWord;
    if (findQuery.trim()) sendFind(findQuery, findMatchCase, findWholeWord, true);
  }

  /* --------------------------------------------- contents, zoom, focus mode */

  interface Heading {
    level: number;
    text: string;
    index: number;
  }

  /** Headings the page reported through the reader bridge. */
  let toc = $state<Heading[]>([]);
  let scrollProgress = $state(0);
  let activeHeading = $state(-1);
  let scrollSaveTimer: ReturnType<typeof setTimeout> | undefined;
  const darkAdaptActive = $derived(app.theme === "dark" && prefs.readerDarkAdapt);

  /** The page controls what it reports: keep only well-formed, bounded entries. */
  function sanitizeHeadings(items: unknown): Heading[] {
    if (!Array.isArray(items)) return [];
    const out: Heading[] = [];
    for (const item of items.slice(0, 200)) {
      const h = item as Partial<Heading> | null;
      if (
        h &&
        typeof h.text === "string" &&
        typeof h.index === "number" &&
        Number.isInteger(h.index) &&
        (h.level === 1 || h.level === 2 || h.level === 3)
      ) {
        out.push({ level: h.level, text: h.text.slice(0, 120), index: h.index });
      }
    }
    return out;
  }

  function sendToFrame(message: Record<string, unknown>) {
    // The frame's origin is opaque (sandboxed), so "*" is the only target.
    servedFrame?.contentWindow?.postMessage(message, "*");
  }

  function sendThemeAdapt() {
    sendToFrame({
      type: "herbarium:theme-adapt",
      dark: app.theme === "dark" && prefs.readerDarkAdapt,
      width: prefs.readerWidth,
    });
  }

  $effect(() => {
    const dark = app.theme === "dark" && prefs.readerDarkAdapt;
    const width = prefs.readerWidth;
    if (!frameReady || editing) return;
    sendToFrame({ type: "herbarium:theme-adapt", dark, width });
  });

  function setZoom(zoom: number) {
    setPref("readerZoom", zoom);
    sendToFrame({ type: "herbarium:zoom", zoom });
  }

  function stepZoom(dir: 1 | -1) {
    const i = READER_ZOOMS.indexOf(prefs.readerZoom);
    const next = READER_ZOOMS[Math.min(READER_ZOOMS.length - 1, Math.max(0, (i < 0 ? 4 : i) + dir))];
    setZoom(next);
  }

  function truncateTocLabel(text: string, max = 56): string {
    return text.length > max ? `${text.slice(0, max - 1).trimEnd()}…` : text;
  }

  const viewItems = $derived.by((): DropdownMenuItem[] => {
    const items: DropdownMenuItem[] = [
      {
        label: app.focusMode ? t("read.view.exitFocus") : t("read.view.focus"),
        checked: app.focusMode,
        shortcut: "F",
        onclick: () => (app.focusMode = !app.focusMode),
      },
      {
        label: t("read.view.darkAdapt"),
        checked: prefs.readerDarkAdapt,
        onclick: () => setPref("readerDarkAdapt", !prefs.readerDarkAdapt),
      },
    ];
    if (!secondary && toc.length > 0) {
      items.push({
        label: t("read.view.tocPanel"),
        checked: prefs.readerTocOpen,
        onclick: () => setPref("readerTocOpen", !prefs.readerTocOpen),
      });
    }
    items.push(
      { divider: true },
      { label: t("read.view.widthFull"), checked: prefs.readerWidth === "full", onclick: () => setPref("readerWidth", "full") },
      { label: t("read.view.widthWide"), checked: prefs.readerWidth === "wide", onclick: () => setPref("readerWidth", "wide") },
      { label: t("read.view.widthNarrow"), checked: prefs.readerWidth === "narrow", onclick: () => setPref("readerWidth", "narrow") },
      { divider: true },
      { header: true, label: t("read.view.zoom", { percent: Math.round(prefs.readerZoom * 100) }) },
      { label: t("read.view.zoomIn"), shortcut: `${modKey("=")}`, onclick: () => stepZoom(1) },
      { label: t("read.view.zoomOut"), shortcut: `${modKey("-")}`, onclick: () => stepZoom(-1) },
      { label: t("read.view.zoomReset"), shortcut: `${modKey("0")}`, onclick: () => setZoom(1) },
    );
    if (toc.length > 0) {
      items.push({ divider: true }, { header: true, label: t("read.view.contents") });
      for (const h of toc) {
        items.push({
          label: `${"\u2003".repeat(h.level - 1)}${truncateTocLabel(h.text, 56)}`,
          onclick: () => sendToFrame({ type: "herbarium:goto", index: h.index }),
        });
      }
    }
    return items;
  });

  /** The page's less frequent actions, so the toolbar keeps room for its labels. */
  const moreItems = $derived.by((): DropdownMenuItem[] => {
    const p = page;
    if (!p) return [];
    const items: DropdownMenuItem[] = [];
    if (!secondary) {
      items.push({
        label: t("history.title"),
        icon: "refresh-cw",
        checked: app.historyOpen,
        disabled: pageGone,
        onclick: () => (app.historyOpen = !app.historyOpen),
      });
    }
    items.push(
      {
        label: t("read.exportPrintable"),
        icon: "printer",
        disabled: pageGone,
        onclick: () => void exportPrintablePageFile(p.meta, true),
      },
      {
        label: t("read.netMenu"),
        icon: p.meta.allowCdn ? "wifi" : "wifi-off",
        checked: p.meta.allowCdn,
        disabled: pageGone,
        onclick: () => void toggleNetwork(),
      },
    );
    if (hasStorageData) {
      items.push(
        { divider: true },
        { label: t("read.resetStorage"), icon: "trash-2", danger: true, disabled: pageGone, onclick: () => void resetStorage() },
      );
    }
    return items;
  });

  function onViewKey(e: KeyboardEvent) {
    if (!page || confirmState.pending || folderPickerState.pending || app.paletteOpen || app.importOpen) return;
    if (document.querySelector('[aria-modal="true"]')) return;
    const mod = e.ctrlKey || e.metaKey;
    if (mod && !e.altKey && !e.repeat && e.key.toLowerCase() === "f") {
      if (editing && (e.target as HTMLElement | null)?.closest?.(".cm-editor")) return;
      if (!editing) {
        e.preventDefault();
        e.stopPropagation();
        openFind();
      }
      return;
    }
    if (mod && !e.altKey && !e.repeat && e.key.toLowerCase() === "p") {
      if (!editing && !pageGone) {
        e.preventDefault();
        e.stopPropagation();
        void exportPrintablePageFile(page.meta, !quizMode);
      }
      return;
    }
    if (!mod && !e.altKey && e.key === "F3") {
      if (!editing) {
        e.preventDefault();
        e.stopPropagation();
        if (!findOpen) openFind();
        else stepFind(e.shiftKey ? -1 : 1);
      }
      return;
    }
    if (!mod && !e.altKey && e.key === "Escape" && findOpen) {
      e.preventDefault();
      e.stopPropagation();
      closeFind();
      return;
    }
    if (isTypingTarget(e.target) || e.altKey || e.repeat) return;
    if (mod && (e.key === "=" || e.key === "+")) {
      e.preventDefault();
      e.stopPropagation();
      stepZoom(1);
    } else if (mod && e.key === "-") {
      e.preventDefault();
      e.stopPropagation();
      stepZoom(-1);
    } else if (mod && e.key === "0") {
      e.preventDefault();
      e.stopPropagation();
      setZoom(1);
    } else if (!mod && !e.shiftKey && (e.key === "f" || e.key === "F") && !app.reviewSession) {
      e.preventDefault();
      e.stopPropagation();
      app.focusMode = !app.focusMode;
    } else if (!mod && e.key === "Escape" && app.focusMode && !app.historyOpen && !app.proposalOpen) {
      e.preventDefault();
      e.stopPropagation();
      app.focusMode = false;
    }
  }

  async function toggleNetwork() {
    const p = page;
    if (!p || pageGone) return;
    try {
      p.meta = await api.setNetwork(p.meta.id, !p.meta.allowCdn);
      baseUpdatedAt = p.meta.updatedAt;
      // The CSP is chosen when the page is served: flush queued state, then
      // reload so the new CSP and fresh state apply together.
      await flushStorage();
      reloadFrame();
      toast(
        p.meta.allowCdn ? t("read.netEnabled") : t("read.netDisabled"),
        "success",
      );
    } catch (e) {
      toast(`${t("read.netFailed")} ${errorMessage(e)}`, "error");
    }
  }

  function toggleInspector() {
    if (app.focusMode) {
      app.focusMode = false;
      app.inspectorOpen = true;
      return;
    }
    app.inspectorOpen = !app.inspectorOpen;
  }

  let iconPicker = $state(false);

  /** Set or clear the page's icon; saved right away, like the network switch. */
  async function setIcon(icon: string | null) {
    const p = page;
    if (!p || pageGone) return;
    iconPicker = false;
    try {
      p.meta = await api.setPageIcon(p.meta.id, icon);
      baseUpdatedAt = p.meta.updatedAt;
    } catch (e) {
      toast(`${t("look.failed")}: ${errorMessage(e)}`, "error");
    }
  }

  /* ------------------------------------------------------------ page actions */

  async function reveal() {
    const p = page;
    if (!p) return;
    try {
      await api.revealPage(p.meta.id);
    } catch (e) {
      toast(t("read.revealFailed", { error: errorMessage(e) }), "error");
    }
  }

  async function duplicate() {
    const p = page;
    if (!p) return;
    await duplicatePage(p.meta.id);
  }

  async function move() {
    const p = page;
    if (!p) return;
    const result = await movePages([p.meta.id]);
    const fresh = result?.updated[0];
    if (!fresh) return;
    p.meta = { ...p.meta, ...fresh };
    baseUpdatedAt = p.meta.updatedAt;
    if (!dirty) syncDraft(p.meta);
    await flushStorage();
    reloadFrame();
  }

  async function remove() {
    const p = page;
    if (!p || deleting) return;
    deleting = true;
    try {
      // Shared confirm + trash + Undo toast; it also asks this view's leave
      // guard before closing the reader so unsaved work is never dropped.
      await deletePages([p.meta.id]);
    } finally {
      deleting = false;
    }
  }

  /* --------------------------------------------------------- source editing */

  let editing = $state(false);
  let source = $state("");
  let savingSource = $state(false);
  let previewNonce = $state(0);

  /** Answers the page marks with `data-herbarium-recall`, hidden in quiz mode. */
  const recallCount = $derived(page ? (page.html.match(/\bdata-herbarium-recall\b/gi) ?? []).length : 0);
  const clozeCount = $derived(highlights.filter((h) => h.recall).length);
  const totalRecallCount = $derived(recallCount + clozeCount);
  /** Quiz mode hides those answers until revealed; review sessions start in it. */
  let quizMode = $state(app.reviewSession);
  let openingExternal = $state(false);
  /** Set after the file was handed to another editor: reload it when we regain focus. */
  let externalPending = false;
  const externalEditor = $derived(currentEditor());
  const sourceDirty = $derived(editing && !!page && source !== page.html);

  function isConflict(msg: string): boolean {
    return msg.startsWith("conflict:");
  }

  function startEditing() {
    if (!page) return;
    if (findOpen) {
      findOpen = false;
      clearFind();
    }
    selection = null;
    source = page.html;
    editing = true;
    void loadEditors();
  }

  function stopEditing() {
    if (!sourceDirty) {
      reloadFrame(false);
      editing = false;
    }
  }

  function toggleQuizMode() {
    quizMode = !quizMode;
    if (recallCount > 0) {
      reloadFrame(false);
    } else {
      sendHighlights();
    }
  }

  function discardSource() {
    if (page) source = page.html;
  }

  const pageSource = $derived(page?.meta.ext?.source ?? null);

  let pageLinks = $state<PageLinks | null>(null);
  let healthIssues = $state<HealthIssue[]>([]);

  // Health follows the page's content: recheck when it changes.
  $effect(() => {
    const p = page;
    void app.vaultRevision;
    if (!p) return;
    const pageId = p.meta.id;
    void p.meta.updatedAt;
    void p.meta.allowCdn;
    api
      .pageHealth(pageId)
      .then((r) => {
        if (page?.meta.id === pageId) healthIssues = r.issues;
      })
      .catch((e) => console.error(e));
  });

  async function inlineAssets() {
    const p = page;
    if (!p || pageGone) return;
    if (!(await confirmDiscardUnsaved())) return;
    try {
      await api.inlineAssets(p.meta.id);
      await load();
      toast(t("health.inlined"), "success");
    } catch (e) {
      toast(`${t("health.fixFailed")}: ${errorMessage(e)}`, "error");
    }
  }

  let vendoringDeps = $state(false);

  async function vendorDependencies() {
    const p = page;
    if (!p || pageGone || vendoringDeps) return;
    if (!(await confirmDiscardUnsaved())) return;
    vendoringDeps = true;
    try {
      const report = await api.vendorDeps(p.meta.id);
      await load();
      const nCopied = report.vendored.length;
      const mBundled = report.bundled.length;
      const kFailed = report.failed.length;
      if (kFailed === 0) {
        toast(t("health.vendorSuccess", { copied: nCopied, bundled: mBundled }), "success");
      } else {
        toast(t("health.vendorPartial", { copied: nCopied, bundled: mBundled, failed: kFailed }), "info");
      }
    } catch (e) {
      toast(`${t("health.fixFailed")}: ${errorMessage(e)}`, "error");
    } finally {
      vendoringDeps = false;
    }
  }

  function issueText(issue: HealthIssue): string {
    const items = (issue.items ?? []).slice(0, 4).join(", ") + ((issue.items?.length ?? 0) > 4 ? "…" : "");
    return t(`health.${issue.kind}`, { items, count: issue.items?.length ?? 0 });
  }

  /** The reading path this page was opened from, when the page is in it. */
  const currentPath = $derived.by(() => {
    const p = page;
    if (!p || !app.pathId) return null;
    const path = app.paths.find((x) => x.id === app.pathId);
    if (!path) return null;
    const index = path.pages.indexOf(p.meta.id);
    if (index < 0) return null;
    // Step over pages that are no longer in the vault (trashed).
    const present = (id: string) => app.library.some((x) => x.id === id);
    const prev = path.pages.slice(0, index).reverse().find(present) ?? null;
    const next = path.pages.slice(index + 1).find(present) ?? null;
    return { path, index, prev, next };
  });

  const barGrowth = $derived(currentPath ? pathGrowth(currentPath.path.id) : null);
  const barStage = $derived(barGrowth ? treeStage(barGrowth.read, barGrowth.total) : "seed");
  let barTree = $state<HTMLElement | null>(null);
  let grownBanner = $state<string | null>(null);
  // What this reader last saw of a path, to catch the read < total -> read === total step.
  // Plain variable: it only feeds the next comparison.
  let seenGrowth: { id: string; mature: boolean } | null = null;

  $effect(() => {
    const id = currentPath?.path.id;
    const g = barGrowth;
    if (!id || !g || app.reviewSession) {
      seenGrowth = null;
      return;
    }
    // Progress not loaded yet: a baseline taken now would be a guess.
    if (!app.pathProgress[id]) return;
    const before = seenGrowth;
    seenGrowth = { id, mature: g.mature };
    if (!before || before.id !== id || before.mature || !g.mature) return;
    if (wasCelebrated(id)) return;
    markCelebrated(id);
    grownBanner = id;
    const r = barTree?.getBoundingClientRect();
    celebrate(r ? { x: r.left + r.width / 2, y: r.top + r.height / 2 } : undefined);
  });

  // The banner belongs to one path; leaving it clears the banner.
  $effect(() => {
    if (grownBanner && currentPath?.path.id !== grownBanner) grownBanner = null;
  });

  // Links change when this page or any other is rewritten; refetch on both.
  $effect(() => {
    const p = page;
    void app.vaultRevision;
    if (!p) return;
    const pageId = p.meta.id;
    void p.meta.updatedAt;
    api
      .pageLinks(pageId)
      .then((links) => {
        if (page?.meta.id === pageId) pageLinks = links;
      })
      .catch((e) => console.error(e));
  });

  /** Copy the link other pages use to point here. */
  async function copyPageLink() {
    const p = page;
    if (!p) return;
    try {
      await navigator.clipboard.writeText(`herbarium-app://open/${p.meta.id}`);
      toast(t("links.copied"), "success");
    } catch (e) {
      toast(`${t("links.copyFailed")}: ${errorMessage(e)}`, "error");
    }
  }
  const sourceHost = $derived.by(() => {
    const url = pageSource?.url;
    if (!url) return "";
    try {
      return new URL(url).host || url;
    } catch {
      return url;
    }
  });

  /** The user clicked the recorded source link: open it in the browser. */
  function openSourceUrl() {
    const url = pageSource?.url;
    if (!url || !/^https?:\/\//i.test(url)) return;
    api.openExternal(url).catch((e) => {
      console.error(e);
      toast(t("link.failed"), "error");
    });
  }

  async function openExternally() {
    const p = page;
    const choice = externalEditor;
    if (!p || !choice || sourceDirty || openingExternal || pageGone) return;
    openingExternal = true;
    try {
      const name = await api.openInEditor(p.meta.id, choice.id, choice.custom);
      externalPending = true;
      toast(t("edit.openedIn", { editor: name }), "success");
    } catch (e) {
      toast(`${t("edit.openFailed")}: ${errorMessage(e)}`, "error");
    } finally {
      openingExternal = false;
    }
  }

  async function saveSource() {
    const p = page;
    if (!p || savingSource || !sourceDirty) return;
    if (pageGone) {
      toast(t("read.deletedOnDisk"), "error");
      return;
    }
    savingSource = true;
    const draft = source;
    try {
      p.meta = await api.setPageHtml(p.meta.id, draft, baseUpdatedAt);
      baseUpdatedAt = p.meta.updatedAt;
      p.html = draft;
      conflict = null;
      await flushStorage();
      reloadFrame();
      toast(t("edit.saved"), "success");
    } catch (e) {
      const msg = errorMessage(e);
      if (isConflict(msg)) conflict = { kind: "source" };
      else toast(`${t("edit.saveFailed")}: ${msg}`, "error");
    } finally {
      savingSource = false;
    }
  }

  async function save() {
    const p = page;
    if (!p || saving) return;
    if (pageGone) {
      toast(t("read.deletedOnDisk"), "error");
      return;
    }
    const sTitle = dTitle;
    const sFolder = dFolder;
    const sTags = [...dTags];
    const sNote = dNote;
    const patch = {
      title: sTitle.trim() || p.meta.title || t("common.untitled"),
      folder: sFolder.trim() || null,
      tags: normalizeTags(sTags),
      note: sNote,
    };
    saving = true;
    try {
      p.meta = await api.updatePageMeta(p.meta.id, patch, baseUpdatedAt);
      baseUpdatedAt = p.meta.updatedAt;
      // Only overwrite a field the user has not kept typing in since.
      if (dTitle === sTitle) dTitle = p.meta.title;
      if (dFolder === sFolder) dFolder = p.meta.folder ?? "";
      if (sameTags(dTags, sTags)) dTags = [...p.meta.tags];
      if (dNote === sNote) dNote = p.meta.note;
      conflict = null;
      toast(t("read.saved"), "success");
    } catch (e) {
      const msg = errorMessage(e);
      if (isConflict(msg)) conflict = { kind: "meta" };
      else toast(`${t("read.saveFailed")}: ${msg}`, "error");
    } finally {
      saving = false;
    }
  }

  function discard() {
    if (page) syncDraft(page.meta);
  }

  /* ------------------------------------------------------ version history */

  /**
   * Restore `at` from the page history. Unsaved source or inspector edits get
   * the same confirmation as leaving the page, since the reload drops them.
   * Returns whether the reader reloaded the restored page.
   */
  async function restoreVersion(at: number): Promise<boolean> {
    const p = page;
    if (!p || pageGone) return false;
    if (!(await confirmDiscardUnsaved())) return false;
    try {
      await api.restoreHistory(p.meta.id, at, baseUpdatedAt);
      await load();
      toast(t("history.restored"), "success");
      return true;
    } catch (e) {
      const msg = errorMessage(e);
      toast(`${t("history.restoreFailed")}: ${msg}`, "error");
      return false;
    }
  }

  /* ------------------------------------------------------- agent proposals */


  const pendingProposal = $derived(app.proposals.find((x) => x.id === page?.meta.id) ?? null);

  async function acceptProposal(): Promise<boolean> {
    const p = page;
    if (!p || pageGone) return false;
    if (!(await confirmDiscardUnsaved())) return false;
    try {
      try {
        await api.acceptProposal(p.meta.id);
      } catch (e) {
        if (!errorMessage(e).startsWith("conflict")) throw e;
        const force = await confirmAction({
          title: t("proposal.staleTitle"),
          message: t("proposal.staleMessage"),
          confirmLabel: t("proposal.acceptAnyway"),
          danger: true,
        });
        if (!force) return false;
        await api.acceptProposal(p.meta.id, true);
      }
      await load();
      toast(t("proposal.accepted"), "success");
      return true;
    } catch (e) {
      toast(`${t("proposal.acceptFailed")}: ${errorMessage(e)}`, "error");
      return false;
    }
  }

  async function rejectProposal(): Promise<boolean> {
    const p = page;
    if (!p) return false;
    try {
      await api.rejectProposal(p.meta.id);
      toast(t("proposal.rejected"), "success");
      return true;
    } catch (e) {
      toast(`${t("proposal.rejectFailed")}: ${errorMessage(e)}`, "error");
      return false;
    }
  }

  /* ------------------------------------------------------ conflict handling */

  function keepEditing() {
    conflict = null;
  }

  async function reloadPage() {
    conflict = null;
    await load();
  }

  /** Explicitly replace the newer on-disk version with the local draft. */
  async function overwriteConflict() {
    if (!conflict) return;
    const kind = conflict.kind;
    const ok = await confirmAction({
      title: t("read.conflict.overwriteTitle"),
      message: t("read.conflict.overwriteMessage"),
      confirmLabel: t("read.conflict.overwrite"),
      danger: true,
    });
    if (!ok) return;
    try {
      // Re-read the latest baseline so the write is not rejected as stale again.
      const fresh = await api.getPage(id);
      baseUpdatedAt = fresh.meta.updatedAt;
      conflict = null;
      if (kind === "source") await saveSource();
      else await save();
    } catch (e) {
      toast(errorMessage(e), "error");
    }
  }

  /* ------------------------------------------------------ external revisions */

  async function refreshFromDisk(announce: boolean) {
    if (!page) return;
    // Land queued writes first: they are the page's own state, so they must
    // reach the sidecar before the comparison below (and before any reload it
    // triggers), or they would look like an external change and be lost.
    await flushStorage();
    const p = page;
    if (!p) return;
    let fresh: Page;
    try {
      fresh = await api.getPage(p.meta.id);
    } catch (e) {
      // The page is genuinely gone only when the library no longer lists it.
      if (!app.library.some((x) => x.id === p.meta.id)) markDeleted();
      else if (announce) toast(errorMessage(e), "error");
      return;
    }
    pageGone = false;
    // A rescan runs every time the window regains focus; only a real change on
    // disk may reload the frame (which resets the page's interactive state).
    const htmlChanged = fresh.html !== p.html;
    const metaChanged =
      fresh.meta.updatedAt !== p.meta.updatedAt || metaSignature(fresh.meta) !== metaSignature(p.meta);
    if (!htmlChanged && !metaChanged) return;
    if (sourceDirty || dirty) {
      if (announce) toast(t("read.changedOnDisk"), "info");
      return;
    }
    page = fresh;
    baseUpdatedAt = fresh.meta.updatedAt;
    source = fresh.html;
    syncDraft(fresh.meta);
    conflict = null;
    if (htmlChanged) {
      reloadFrame();
      if (announce) toast(t("read.reloaded"), "info");
    }
  }

  function markDeleted() {
    const clean = !sourceDirty && !dirty;
    pageGone = true;
    if (clean) {
      toast(t("read.deletedOnDiskClean"), "info");
      if (secondary) closeSplit();
      else void goView(app.view);
    } else {
      toast(t("read.deletedOnDisk"), "error");
    }
  }

  function onFocus() {
    if (!externalPending) return;
    externalPending = false;
    void refreshFromDisk(true);
  }

  let lastRevision = app.vaultRevision;
  $effect(() => {
    const rev = app.vaultRevision;
    if (rev === lastRevision) return;
    lastRevision = rev;
    void refreshFromDisk(true);
  });

  // An edit made elsewhere in this app (an accepted proposal, a restored
  // version…) is pushed as an event. This reader's own writes arrive with the
  // `updatedAt` it already holds (or while it is saving), so they are ignored.
  $effect(() =>
    onPageEvents((events) => {
      const current = page;
      if (!current || saving || savingSource) return;
      const mine = events.filter((e) => e.meta.id === current.meta.id);
      if (mine.some((e) => e.kind === "page.deleted" || e.meta.updatedAt !== current.meta.updatedAt)) {
        void refreshFromDisk(true);
      }
    }),
  );

  /* ----------------------------------------------------------- draft preview */

  let draftDoc = $state("");
  let draftTimer: ReturnType<typeof setTimeout> | undefined;

  function buildDraftDoc(
    html: string,
    pageId: string,
    allowCdn: boolean,
    storage: PageStorage,
  ): string {
    // The draft gets the same API and current values as the served page, but
    // with persistence off: `window.__herbariumPersist = false` stops the shim
    // from ever posting to the reader, so a draft never writes to the vault.
    const shim = `<script>window.__herbariumState=${escapeScriptJson(JSON.stringify(storage))};window.__herbariumPersist=false;${storageShimJs}<\/script>`;
    const head =
      `<base href="herbarium://page/${encodeURIComponent(pageId)}/">` +
      `<meta http-equiv="Content-Security-Policy" content="${allowCdn ? DRAFT_CSP_ALLOW : DRAFT_CSP_BLOCK}">` +
      shim;
    const lower = html.toLowerCase();
    const headAt = lower.indexOf("<head");
    const insertAt = headAt >= 0 ? lower.indexOf(">", headAt) + 1 : -1;
    if (insertAt > 0) return html.slice(0, insertAt) + head + html.slice(insertAt);
    return head + html;
  }

  $effect(() => {
    const p = page;
    const src = source;
    const open = editing;
    const allow = p?.meta.allowCdn ?? false;
    const state = p ? storage : EMPTY_STORAGE;
    clearTimeout(draftTimer);
    if (!open || !p) {
      draftDoc = "";
      return;
    }
    draftTimer = setTimeout(() => {
      draftDoc = buildDraftDoc(src, p.meta.id, allow, state);
    }, 300);
  });

  /* ------------------------------------------------------------ review flow */

  async function schedule(minutes: number) {
    const p = page;
    if (!p || saving || pageGone) return;
    saving = true;
    try {
      p.meta = await api.scheduleReview(p.meta.id, minutes);
      baseUpdatedAt = p.meta.updatedAt;
      toast(t("toast.reviewScheduled", { when: fmtDuration(minutes) }), "success");
      pulseBar();
    } catch (e) {
      toast(`${t("read.scheduleFailed")} ${errorMessage(e)}`, "error");
    } finally {
      saving = false;
    }
  }

  async function clearReview() {
    const p = page;
    if (!p || saving || pageGone) return;
    saving = true;
    try {
      p.meta = await api.clearReview(p.meta.id);
      baseUpdatedAt = p.meta.updatedAt;
      toast(t("read.reviewCleared"), "success");
    } catch (e) {
      toast(`${t("read.clearFailed")} ${errorMessage(e)}`, "error");
    } finally {
      saving = false;
    }
  }

  const GRADES = [
    { id: "again", key: "1" },
    { id: "hard", key: "2" },
    { id: "good", key: "3" },
    { id: "easy", key: "4" },
  ] as const;

  const LEAVE_MS = 200;
  const sleep = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));

  /** Press feedback: the button pops and the bar washes in the grade's colour (~400ms). */
  function press(key: ReviewGrade | "skip") {
    pressed = key;
    clearTimeout(pressTimer);
    pressTimer = setTimeout(() => (pressed = null), 420);
  }

  /** Record a grade; only a successful grade advances the session. */
  async function grade(g: ReviewGrade) {
    const p = page;
    if (!p || saving || pageGone) return;
    if (sourceDirty || dirty) {
      toast(t("edit.saveFirst"), "info");
      return;
    }
    saving = true;
    press(g);
    const inSession = app.reviewSession;
    const before = $state.snapshot(p.meta);
    try {
      // The page slides away while the grade is written; whichever is slower sets the pace.
      leaving = inSession && !reducedMotion();
      const [meta] = await Promise.all([api.completeReview(p.meta.id, g), leaving ? sleep(LEAVE_MS) : undefined]);
      p.meta = meta;
      baseUpdatedAt = meta.updatedAt;
      if (inSession) {
        // The HUD's intervals and the wash already say what happened.
        recordGrade(before, meta, g);
        await nextReviewPage();
      } else {
        toast(t("toast.reviewed", { when: fmtDuration(meta.intervalMinutes ?? 1) }), "success");
        pulseBar();
      }
    } catch (e) {
      toast(`${t("read.scheduleFailed")} ${errorMessage(e)}`, "error");
    } finally {
      leaving = false;
      saving = false;
    }
  }

  async function skip() {
    const p = page;
    if (!p || saving || pageGone) return;
    saving = true;
    press("skip");
    try {
      leaving = !reducedMotion();
      if (leaving) await sleep(LEAVE_MS);
      // `nextReviewPage` leaves the page due but out of this session; the leave
      // guard still gets its say so a dirty draft is never dropped.
      await nextReviewPage(p.meta.id);
    } finally {
      leaving = false;
      saving = false;
    }
  }

  async function exitSession() {
    await goView(app.view);
  }

  /* --------------------------------------------------------------- shortcuts */

  // Capture phase so the review-session keys win over the window-level app
  // shortcuts (which would otherwise close the reader on Escape).
  function onSessionKey(e: KeyboardEvent) {
    if (!app.reviewSession || !page) return;
    if (confirmState.pending || folderPickerState.pending || app.paletteOpen || app.importOpen) return;
    if (e.ctrlKey || e.metaKey || e.altKey || e.repeat) return;
    if (isTypingTarget(e.target)) return;
    const key = e.key;
    const graded: ReviewGrade | null =
      key === "1" ? "again" : key === "2" ? "hard" : key === "3" ? "good" : key === "4" ? "easy" : null;
    if (graded) {
      e.preventDefault();
      e.stopPropagation();
      void grade(graded);
    } else if (key === "s" || key === "S") {
      e.preventDefault();
      e.stopPropagation();
      void skip();
    } else if (key === "Escape" && !findOpen) {
      e.preventDefault();
      e.stopPropagation();
      void exitSession();
    }
  }

  let unregisterGuard: (() => void) | undefined;

  /**
   * Ask before dropping unsaved source or inspector edits. Used by the leave
   * guard and by restoring a version, which replaces the current page.
   */
  async function confirmDiscardUnsaved(): Promise<boolean> {
    if (!sourceDirty && !dirty) return true;
    const message =
      sourceDirty && dirty
        ? t("read.leave.messageBoth")
        : sourceDirty
          ? t("read.leave.messageSource")
          : t("read.leave.messageMeta");
    return confirmAction({
      title: t("read.leave.title"),
      message,
      confirmLabel: t("read.leave.discard"),
      danger: true,
    });
  }

  onMount(() => {
    if (secondary) quizMode = false;
    void load();
    if (!secondary) app.historyOpen = false;
    window.addEventListener("focus", onFocus);
    window.addEventListener("resize", onWindowResize);
    if (!secondary) {
      window.addEventListener("keydown", onViewKey, true);
      window.addEventListener("keydown", onSessionKey, true);
    }
    window.addEventListener("message", onStorageMessage);
    window.addEventListener("pagehide", onPageHide);
    // Nothing leaves this page (navigation, close, delete) without flushing the
    // page's queued state, then the user choosing to discard unsaved source or
    // inspector edits. Cancel is the safe default.
    unregisterGuard = registerLeaveGuard(async () => {
      await flushStorage();
      return confirmDiscardUnsaved();
    });
    const openFindAction = () => openFind();
    if (!secondary) {
      readerActions.resetStorage = resetStorage;
      readerActions.openFind = openFindAction;
    }
    return () => {
      if (!secondary) {
        if (readerActions.resetStorage === resetStorage) delete readerActions.resetStorage;
        if (readerActions.openFind === openFindAction) delete readerActions.openFind;
        app.readStorageKeys = 0;
        window.removeEventListener("keydown", onViewKey, true);
        window.removeEventListener("keydown", onSessionKey, true);
      }
      window.removeEventListener("focus", onFocus);
      window.removeEventListener("resize", onWindowResize);
      window.removeEventListener("message", onStorageMessage);
      window.removeEventListener("pagehide", onPageHide);
    };
  });

  onDestroy(() => {
    clearTimeout(frameTimer);
    clearTimeout(pressTimer);
    clearTimeout(pulseTimer);
    clearTimeout(draftTimer);
    clearTimeout(findTimer);
    clearTimeout(scrollSaveTimer);
    void flushStorage();
    unregisterGuard?.();
  });
</script>

<div class="read" class:focus={app.focusMode} class:secondary>
  <header class="bar">
    {#if secondary}
      <div class="split-controls">
        <button
          class="btn btn-ghost btn-icon"
          onclick={() => void swapSplit()}
          title={t("tabs.swapSplit")}
          aria-label={t("tabs.swapSplit")}
        >
          <Icon name="arrow-up-down" size={15} />
        </button>
        <button
          class="btn btn-ghost btn-icon"
          onclick={() => void closeSplit()}
          title={t("tabs.closeSplit")}
          aria-label={t("tabs.closeSplit")}
        >
          <Icon name="x" size={15} />
        </button>
      </div>
    {:else}
      <button
        class="btn btn-ghost btn-icon"
        onclick={back}
        title={t("read.back")}
        aria-label={t("read.backLabel")}
      >
        <Icon name="arrow-left" size={16} />
      </button>
    {/if}

    {#if page}
      <div class="identity">
        <div class="title-row">
          <h1 class="title ellipsis" title={page.meta.title || t("common.untitled")}>
            {#if page.meta.ext?.look?.icon}<span class="title-icon">{page.meta.ext.look.icon}</span>{/if}
            {page.meta.title || t("common.untitled")}
          </h1>
          <VitalityLeaf meta={page.meta} size={18} />
        </div>
        {#if page.meta.folder || page.meta.tags.length > 0 || page.meta.allowCdn}
          <div class="meta">
            {#if page.meta.folder}
              <span class="loc"><Icon name="folder" size={12} />{page.meta.folder}</span>
            {/if}
            {#each page.meta.tags.slice(0, MAX_HEADER_TAGS) as tag (tag)}
              <span class="chip chip-muted" data-color={tagColor(tag)}>{tag}</span>
            {/each}
            {#if page.meta.tags.length > MAX_HEADER_TAGS}
              {@const extraTags = page.meta.tags.length - MAX_HEADER_TAGS}
              <button
                type="button"
                class="chip chip-muted more-tags-btn"
                onclick={() => {
                  if (app.focusMode) app.focusMode = false;
                  app.inspectorOpen = true;
                }}
                title={t("read.moreTags", { count: extraTags })}
              >
                +{extraTags}
              </button>
            {/if}
            {#if page.meta.allowCdn}
              <span class="loc net-on" title={t("read.netOnHint")}><Icon name="wifi" size={12} />{t("read.netChip")}</span>
            {/if}
          </div>
        {/if}
      </div>

      <div class="actions">
        <button
          class="btn btn-sm details-btn tb-btn"
          class:active={findOpen}
          aria-pressed={findOpen}
          onclick={() => (findOpen ? closeFind() : openFind())}
          disabled={editing}
          title={`${t("read.find.button")} · ${shortcutHint("findInPage")}`}
        >
          <Icon name="search" size={14} />
          <span class="btn-lbl">{t("read.find.button")}</span>
        </button>
        <DropdownMenu items={viewItems} align="right" class="view-dropdown" ariaLabel={t("read.view.label")}>
          {#snippet trigger({ open, toggle })}
            <button
              class="btn btn-sm details-btn tb-btn"
              class:active={open || app.focusMode || prefs.readerZoom !== 1 || prefs.readerDarkAdapt || prefs.readerWidth !== "full" || (!secondary && prefs.readerTocOpen && toc.length > 0)}
              aria-expanded={open}
              aria-haspopup="menu"
              onclick={toggle}
              title={t("read.view.hint")}
            >
              <Icon name="layout-grid" size={14} />
              <span class="btn-lbl">{t("read.view.label")}</span>
            </button>
          {/snippet}
        </DropdownMenu>

        <span class="tb-sep" aria-hidden="true"></span>

        <button
          class="btn btn-sm details-btn tb-btn"
          class:active={editing}
          aria-pressed={editing}
          onclick={() => (editing ? stopEditing() : startEditing())}
          disabled={editing && sourceDirty}
          title={editing && sourceDirty ? t("edit.saveFirst") : t("read.editHint")}
        >
          <Icon name="file-text" size={14} />
          <span class="btn-lbl">{t("read.edit")}</span>
          {#if sourceDirty}<span class="dirty-dot" aria-hidden="true"></span>{/if}
        </button>
        {#if !secondary}
          <button
            class="btn btn-sm details-btn tb-btn"
            class:active={app.inspectorOpen && !app.focusMode}
            aria-pressed={app.inspectorOpen && !app.focusMode}
            onclick={toggleInspector}
            title={`${t("read.details")} · ${shortcutHint("inspector")}`}
          >
            <Icon name="info" size={14} />
            <span class="btn-lbl">{t("read.details")}</span>
            {#if dirty}<span class="dirty-dot" aria-hidden="true"></span>{/if}
          </button>
        {/if}
        {#if totalRecallCount > 0}
          <button
            class="btn btn-sm details-btn tb-btn quiz-btn"
            class:active={quizMode}
            aria-pressed={quizMode}
            onclick={toggleQuizMode}
            title={t("read.quizHint", { count: totalRecallCount })}
          >
            <Icon name="circle-check" size={14} />
            <span class="btn-lbl">{t("read.quiz")}</span>
          </button>
        {/if}

        <span class="tb-sep" aria-hidden="true"></span>

        <ShareMenu id={page.meta.id} title={page.meta.title} html={source} disabled={pageGone} />
        <DropdownMenu items={moreItems} align="right" ariaLabel={t("read.more")}>
          {#snippet trigger({ open, toggle })}
            <button
              class="btn btn-sm details-btn more"
              class:active={open || (!secondary && app.historyOpen)}
              aria-expanded={open}
              aria-haspopup="menu"
              aria-label={t("read.more")}
              onclick={toggle}
              title={t("read.more")}
            >
              <Icon name="dots-three" size={16} />
            </button>
          {/snippet}
        </DropdownMenu>
      </div>
    {/if}
  </header>

  {#if error}
    <div class="err-wrap">
      <div class="err card">
        <strong>{t("read.openFailed")}</strong>
        <p class="muted">{error}</p>
        <div class="err-actions">
          <button class="btn btn-sm" onclick={() => (secondary ? void closeSplit() : back())}>{t("common.back")}</button>
          <button class="btn btn-sm btn-primary" onclick={load}>{t("boot.retry")}</button>
        </div>
      </div>
    </div>
  {:else if page}
    {#if pageGone}
      <div class="banner danger" role="status">
        <Icon name="info" size={14} />
        <span>{t("read.deletedOnDisk")}</span>
        <button class="btn btn-xs" onclick={() => (secondary ? void closeSplit() : back())}>{t("common.back")}</button>
      </div>
    {/if}

    {#if !secondary && currentPath && !app.reviewSession}
      <div class="path-bar">
        {#if barGrowth}
          <span class="bar-tree" bind:this={barTree}>
            <PathTree detail="mini" size={28} seed={currentPath.path.id} read={barGrowth.read} total={barGrowth.total} animate />
          </span>
        {/if}
        <button
          class="bar-name ellipsis"
          title={t("paths.bar.open", { name: currentPath.path.name })}
          onclick={() => currentPath && void openPathView(currentPath.path.id)}
        >{currentPath.path.name}</button>
        <span class="muted">{t("paths.position", { n: currentPath.index + 1, total: currentPath.path.pages.length })}</span>
        {#if barGrowth}
          <span class="muted bar-mono">{t("paths.bar.read", { read: barGrowth.read, total: barGrowth.total })}</span>
          <span class="chip" data-color={barStage === "mature" ? "rose" : "sage"}>{t(`tree.stage.${barStage}`)}</span>
        {/if}
        <span class="grow"></span>
        <button
          class="btn btn-xs"
          disabled={!currentPath.prev}
          onclick={() => currentPath?.prev && void openInPath(currentPath.path.id, currentPath.prev)}
        >
          <Icon name="arrow-left" size={12} />{t("paths.previous")}
        </button>
        <button
          class="btn btn-xs btn-primary"
          disabled={!currentPath.next}
          onclick={() => currentPath?.next && void openInPath(currentPath.path.id, currentPath.next)}
        >
          {t("paths.next")}<Icon name="chevron-right" size={12} />
        </button>
      </div>
      {#if grownBanner === currentPath.path.id}
        <div class="grown-banner" role="status">
          <div class="grown-text">
            <strong class="display">{t("paths.bar.grownTitle")}</strong>
            <span>{t("paths.bar.grownText", { name: currentPath.path.name })}</span>
          </div>
          <button class="btn btn-xs btn-primary" onclick={() => currentPath && void openPathView(currentPath.path.id)}>
            {t("paths.bar.seeTree")}
          </button>
          <button class="btn btn-xs" aria-label={t("paths.bar.dismiss")} onclick={() => (grownBanner = null)}>
            <Icon name="x" size={12} />
          </button>
        </div>
      {/if}
    {/if}

    {#if !secondary && app.reviewSession && highlights.length > 0}
      <details class="hl-strip">
        <summary>{t("hl.yours", { count: highlights.length })}</summary>
        <ul>
          {#each highlights as h (h.id)}
            <li>
              {#if quizMode && h.recall}
                <button class="hl-cloze-pill" onclick={() => focusHighlight(h.id)}>
                  <Icon name="eye-slash" size={12} />
                  <span>{t("read.hl.clozeHidden")}</span>
                </button>
              {:else}
                <button class="hl-quote" data-hl={h.color} onclick={() => focusHighlight(h.id)}>“{h.quote}”</button>
              {/if}
              {#if h.note}<span class="hl-note-text">{h.note}</span>{/if}
            </li>
          {/each}
        </ul>
      </details>
    {/if}

    {#if !secondary && pendingProposal && !app.proposalOpen}
      <div class="banner proposal" role="status">
        <Icon name="file-text" size={14} />
        <div class="banner-text">
          <strong>{pendingProposal.source === "remix" ? t("proposal.bannerTitleRemix") : t("proposal.bannerTitle")}</strong>
          <span>{t("proposal.bannerMessage", { when: timeAgo(pendingProposal.at) })}</span>
        </div>
        <div class="banner-actions">
          <button class="btn btn-xs btn-primary" onclick={() => (app.proposalOpen = true)}>
            {t("proposal.review")}
          </button>
        </div>
      </div>
    {/if}

    {#if conflict}
      <div class="banner warn" role="alert">
        <Icon name="info" size={14} />
        <div class="banner-text">
          <strong>{t("read.conflict.title")}</strong>
          <span>{t("read.conflict.message")}</span>
        </div>
        <div class="banner-actions">
          <button class="btn btn-xs" onclick={reloadPage}>{t("read.conflict.reload")}</button>
          <button class="btn btn-xs" onclick={keepEditing}>{t("read.conflict.keep")}</button>
          <button class="btn btn-xs btn-danger" onclick={overwriteConflict}>
            {t("read.conflict.overwrite")}
          </button>
        </div>
      </div>
    {/if}

    {#if !secondary && app.reviewSession}
      <div class="review-bar session-bar" data-flash={pressed && pressed !== "skip" ? pressed : undefined}>
        <span class="rb-label eyebrow" title={t("read.session.active")}>
          <Icon name="calendar-clock" size={12} />{t("read.session.active")}
        </span>
        <div
          class="hud-progress"
          role="progressbar"
          aria-label={t("read.session.progressLabel", { n: Math.min(handled + 1, sessionTotal), total: sessionTotal })}
          aria-valuemin={0}
          aria-valuemax={sessionTotal}
          aria-valuenow={handled}
        >
          <span class="hud-count">
            {t("read.session.progress", { n: Math.min(handled + 1, sessionTotal), total: sessionTotal })}
          </span>
          <span class="hud-track" aria-hidden="true">
            <span class="hud-fill" style:transform={`scaleX(${fill})`}></span>
          </span>
        </div>
        <span class="hud-time" title={t("read.session.elapsed")}>{clock}</span>
        <div class="grades" role="group" aria-label={t("read.session.active")}>
          {#each GRADES as g (g.id)}
            <button
              class="grade"
              class:pressed={pressed === g.id}
              data-grade={g.id}
              onclick={() => grade(g.id)}
              disabled={saving || pageGone}
              title={t(`read.session.${g.id}Hint`)}
            >
              <span class="g-top"><kbd class="kbd">{g.key}</kbd>{t(`review.${g.id}`)}</span>
              <span class="g-int">{preview ? fmtDurationShort(preview[g.id]) : "–"}</span>
            </button>
          {/each}
        </div>
        <span class="rb-sep" aria-hidden="true"></span>
        <button
          class="btn btn-xs btn-ghost"
          class:pressed={pressed === "skip"}
          onclick={skip}
          disabled={saving || pageGone}
          title={t("read.session.skipHint")}
        >
          <kbd class="kbd">S</kbd><span class="lbl">{t("read.session.skip")}</span>
        </button>
        <button class="btn btn-xs btn-ghost" onclick={exitSession} title={t("read.session.exitHint")}>
          <kbd class="kbd">Esc</kbd><span class="lbl">{t("read.session.exit")}</span>
        </button>
      </div>
    {:else if !secondary && !app.focusMode}
      <div class="review-bar" class:pulse>
        {#if page.meta.nextReview}
          <button
            class="btn btn-xs done"
            class:pressed={pressed === "good"}
            onclick={() => grade("good")}
            disabled={saving}
            title={t("review.doneHint")}
          >
            <Icon name="check" size={12} />{t("review.done")}
          </button>
          <span class="rb-label eyebrow" title={t("read.nextReview")}><Icon name="calendar-clock" size={12} />{t("read.nextReview")}</span>
          {#key page.meta.nextReview}
            <span class="rb-date" class:overdue={due?.overdue}>
              {fmtDateTime(page.meta.nextReview)}
              {#if due?.overdue}· {due.label}{/if}
            </span>
          {/key}
          <span class="rb-sep" aria-hidden="true"></span>
          <span class="rb-label rb-secondary eyebrow">{t("read.reschedule")}</span>
          <div class="rb-btns">
            <PresetButtons onpick={schedule} disabled={saving || pageGone} current={page.meta.intervalMinutes} />
          </div>
          <button class="btn btn-xs btn-ghost" onclick={clearReview} disabled={saving || pageGone}>
            {t("common.clear")}
          </button>
        {:else}
          <span class="rb-label eyebrow" title={t("read.reviewIn")}><Icon name="calendar-clock" size={12} />{t("read.reviewIn")}</span>
          <div class="rb-btns">
            <PresetButtons onpick={schedule} disabled={saving || pageGone} />
          </div>
        {/if}
        {#if page.meta.lastReview}
          <span class="rb-last">{t("read.lastReviewed", { when: timeAgo(page.meta.lastReview) })}</span>
        {/if}
        {#if saving}
          <span class="spinner" role="status" aria-label={t("read.saving")}></span>
        {/if}
      </div>
    {/if}

    <div class="content" class:leaving={!secondary && leaving} class:enter={!secondary && app.reviewSession && handled > 0}>
      {#if !secondary && !editing && !app.focusMode && prefs.readerTocOpen && toc.length > 0}
        <aside class="toc-panel" aria-label={t("read.toc.title")}>
          <div class="toc-head">
            <span class="eyebrow">{t("read.toc.title")}</span>
            <button
              type="button"
              class="btn btn-ghost btn-icon toc-close"
              onclick={() => setPref("readerTocOpen", false)}
              title={t("read.toc.close")}
              aria-label={t("read.toc.close")}
            >
              <Icon name="x" size={13} />
            </button>
          </div>
          <nav class="toc-list">
            {#each toc as h (h.index)}
              <button
                type="button"
                class="toc-item"
                class:active={activeHeading === h.index}
                data-level={h.level}
                title={h.text}
                onclick={() => sendToFrame({ type: "herbarium:goto", index: h.index })}
              >
                <span class="toc-label">{h.text}</span>
              </button>
            {/each}
          </nav>
        </aside>
      {/if}
      <div class="frame-wrap">
        {#if claudeDependent}
          <div class="notice">
            <Icon name="info" size={14} />
            <span>{t("read.claudeNotice")}</span>
          </div>
        {/if}
        {#if editing}
          <div class="split" class:below={prefs.editorPreview === "below"} class:solo={prefs.editorPreview === "off"}>
            <div class="editor">
              <div class="editor-bar">
                <span class="eyebrow">{t("edit.source")}</span>
                {#if sourceDirty}<span class="unsaved">· {t("edit.unsaved")}</span>{/if}
                <span class="grow"></span>
                {#if externalEditor}
                  <button
                    class="btn btn-xs"
                    onclick={openExternally}
                    disabled={sourceDirty || openingExternal || pageGone}
                    title={sourceDirty ? t("edit.saveFirst") : t("edit.openInHint", { editor: externalEditor.name })}
                  >
                    <Icon name="external-link" size={12} />{externalEditor.name}
                  </button>
                {/if}
                <button class="btn btn-xs" onclick={discardSource} disabled={!sourceDirty || savingSource}>
                  {t("edit.discard")}
                </button>
                <button
                  class="btn btn-xs btn-primary"
                  onclick={saveSource}
                  disabled={!sourceDirty || savingSource || pageGone}
                  title={t("edit.shortcut", { key: modKey("S") })}
                >
                  {savingSource ? t("insp.saving") : t("edit.save")}
                </button>
                <button class="btn btn-xs btn-ghost" onclick={stopEditing} disabled={sourceDirty}>
                  {t("edit.close")}
                </button>
              </div>
              {#await loadHtmlEditor() then HtmlEditor}
                <HtmlEditor
                  bind:value={source}
                  onsave={saveSource}
                  wrap={prefs.editorWrap}
                  fontSize={prefs.editorFontSize}
                  lineHeight={prefs.editorLineHeight}
                  tabSize={prefs.editorTabSize}
                  tabIndents={prefs.editorTabIndents}
                  spellcheck={prefs.editorSpellcheck}
                  fontFamily={prefs.editorFont === "system"
                    ? "ui-monospace, SFMono-Regular, Menlo, Consolas, monospace"
                    : "var(--mono)"}
                  ariaLabel={t("edit.source")}
                  readonly={pageGone}
                />
              {/await}
            </div>
            {#if prefs.editorPreview !== "off"}
              <div class="frame-holder">
                <iframe
                  class="ready"
                  title={t("edit.preview")}
                  srcdoc={draftDoc}
                  sandbox="allow-scripts allow-popups"
                ></iframe>
              </div>
            {/if}
          </div>
        {:else}
        <div class="frame-holder">
          <div
            class="read-progress"
            class:visible={scrollProgress > 0.01}
            style:transform={`scaleX(${scrollProgress})`}
            aria-hidden="true"
          ></div>
          {#if !secondary && app.focusMode}
            <button
              type="button"
              class="focus-exit"
              onclick={() => (app.focusMode = false)}
              title={`${t("read.exitFocus")} (Esc)`}
            >
              <Icon name="corners-out" size={13} />
              <span>{t("read.exitFocus")}</span>
              <kbd class="kbd">Esc</kbd>
            </button>
          {/if}
          <FindBar
            bind:this={findBarRef}
            open={findOpen}
            bind:query={findQuery}
            total={findTotal}
            current={findCurrent}
            matchCase={findMatchCase}
            wholeWord={findWholeWord}
            onquery={onFindQuery}
            onstep={stepFind}
            ontogglecase={toggleFindCase}
            ontoggleword={toggleFindWord}
            onclose={closeFind}
          />
          {#if !frameReady}
            <div class="frame-skel">
              <span class="spinner"></span>
              <span>{t("read.loadingPage")}</span>
            </div>
          {/if}
          <iframe
            class:ready={frameReady}
            class:dark-canvas={darkAdaptActive}
            title={t("read.preview")}
            src={`herbarium://page/${encodeURIComponent(page.meta.id)}?v=${previewNonce}${quizMode && recallCount > 0 ? "&recall=1" : ""}`}
            sandbox="allow-scripts allow-popups"
            onload={markReady}
            bind:this={servedFrame}
          ></iframe>
        </div>
        {/if}
      </div>

      {#if !secondary && app.inspectorOpen && !app.focusMode}
        <aside class="inspector" aria-label={t("insp.label")}>
          <section class="insp-section">
            <h2 class="eyebrow">{t("read.details")}</h2>
            <div class="field">
              <label for="d-title">{t("insp.title")}</label>
              <div class="inspector-title-row">
                <button
                  type="button"
                  class="icon-btn"
                  aria-expanded={iconPicker}
                  onclick={() => (iconPicker = !iconPicker)}
                  title={t("look.pageIcon")}
                  aria-label={t("look.pageIcon")}
                  disabled={pageGone}
                >
                  {#if page.meta.ext?.look?.icon}{page.meta.ext.look.icon}{:else}<Icon name="leaf" size={13} />{/if}
                </button>
                <input id="d-title" type="text" bind:value={dTitle} />
              </div>
              {#if iconPicker}
                <div class="icon-grid" role="group" aria-label={t("look.pageIcon")}>
                  {#each ICON_CHOICES as choice (choice)}
                    <button type="button" onclick={() => void setIcon(choice)}>{choice}</button>
                  {/each}
                  <button type="button" class="clear-icon" onclick={() => void setIcon(null)} title={t("look.noIcon")}>
                    <Icon name="x" size={12} />
                  </button>
                </div>
              {/if}
            </div>
            <div class="field">
              <label for="d-folder">{t("insp.folder")}</label>
              <div class="folder-input-wrap">
                <input
                  id="d-folder"
                  type="text"
                  bind:value={dFolder}
                  placeholder={t("common.none")}
                  list="folder-options"
                />
                {#if app.folders.length > 0}
                  <datalist id="folder-options">
                    {#each app.folders as folder (folder)}
                      <option value={folder}></option>
                    {/each}
                  </datalist>
                {/if}
              </div>
            </div>
            <div class="field">
              <label for="d-tags">{t("insp.tags")}</label>
              <div class="tag-editor">
                {#each dTags as tag (tag)}
                  <span class="tag-chip">
                    {tag}
                    <button
                      type="button"
                      class="tag-remove"
                      onclick={() => removeTag(tag)}
                      title={t("insp.removeTag", { tag })}
                      aria-label={t("insp.removeTag", { tag })}
                    >
                      <Icon name="x" size={10} />
                    </button>
                  </span>
                {/each}
                <input
                  id="d-tags"
                  class="tag-input"
                  type="text"
                  bind:value={tagInput}
                  onkeydown={onTagKey}
                  onblur={commitTagInput}
                  placeholder={t("insp.addTag")}
                  list="tag-options"
                />
                {#if app.tags.length > 0}
                  <datalist id="tag-options">
                    {#each app.tags as tc (tc.tag)}
                      <option value={tc.tag}></option>
                    {/each}
                  </datalist>
                {/if}
              </div>
            </div>
            <div class="field">
              <label for="d-note">{t("insp.note")}</label>
              <textarea
                id="d-note"
                rows={3}
                bind:value={dNote}
                placeholder={t("insp.notePlaceholder")}
              ></textarea>
            </div>
            <div class="insp-actions">
              <button class="btn btn-sm" onclick={discard} disabled={!dirty || saving}>
                {t("insp.discard")}
              </button>
              <button class="btn btn-sm btn-primary" onclick={save} disabled={!dirty || saving || pageGone}>
                {saving ? t("insp.saving") : t("insp.save")}
              </button>
            </div>
          </section>

          <section class="insp-section">
            <h2 class="eyebrow">{t("read.actions")}</h2>
            <div class="actions-row">
              <button class="btn btn-sm" onclick={move} disabled={saving || pageGone} title={t("read.moveHint")}>
                <Icon name="folder-open" size={13} />{t("read.move")}
              </button>
              <button class="btn btn-sm" onclick={duplicate} disabled={saving} title={t("read.duplicateHint")}>
                <Icon name="files" size={13} />{t("read.duplicate")}
              </button>
              <button class="btn btn-sm" onclick={() => page && void exportPageFile(page.meta)} disabled={pageGone} title={t("export.pageHint")}>
                <Icon name="upload" size={13} />{t("export.page")}
              </button>
              <button class="btn btn-sm" onclick={reveal} disabled={pageGone} title={t("read.revealHint")}>
                <Icon name="external-link" size={13} />{t("read.reveal")}
              </button>
            </div>
          </section>

          <section class="insp-section">
            <h2 class="eyebrow">{t("paths.title")}</h2>
            {#if app.paths.length > 0}
              <ul class="links-list">
                {#each app.paths as path (path.id)}
                  <li>
                    <label class="path-check">
                      <input
                        type="checkbox"
                        checked={path.pages.includes(page.meta.id)}
                        disabled={pageGone}
                        onchange={(e) => void setPageInPath(path.id, page!.meta.id, e.currentTarget.checked)}
                      />
                      <span class="ellipsis">{path.name}</span>
                    </label>
                  </li>
                {/each}
              </ul>
            {/if}
            <button
              type="button"
              class="btn btn-ghost btn-sm plant-new"
              disabled={pageGone}
              onclick={() => page && openPlantPath({ pages: [page.meta.id] })}
            >
              <Icon name="plus" size={12} />
              {t("paths.plantNew")}
            </button>
          </section>

          {#if healthIssues.length > 0}
            <section class="insp-section">
              <h2 class="eyebrow">{t("health.title")}</h2>
              <ul class="health">
                {#each healthIssues as issue (issue.kind)}
                  <li data-level={issue.level}>
                    <Icon name={issue.level === "info" ? "info" : "wifi-off"} size={13} />
                    <span>{issueText(issue)}</span>
                    {#if issue.fix === "enable-network"}
                      <button class="btn btn-xs" onclick={toggleNetwork} disabled={pageGone}>{t("health.enableNetwork")}</button>
                    {:else if issue.fix === "inline-assets"}
                      <button class="btn btn-xs" onclick={inlineAssets} disabled={pageGone}>{t("health.inline")}</button>
                    {:else if issue.fix === "vendor-deps"}
                      <button class="btn btn-xs" onclick={vendorDependencies} disabled={pageGone || vendoringDeps}>
                        {vendoringDeps ? t("health.savingCopies") : t("health.saveCopies")}
                      </button>
                    {:else if issue.fix === "configure-render"}
                      <button class="btn btn-xs" onclick={() => void openSettings("vault")} disabled={pageGone}>
                        {t("health.configureRender")}
                      </button>
                    {/if}
                  </li>
                {/each}
              </ul>
            </section>
          {/if}

          <section class="insp-section">
            <h2 class="eyebrow">{t("hl.title")}</h2>
            {#if highlights.length === 0}
              <p class="hint">{t("hl.none")}</p>
            {:else}
              <ul class="hl-list">
                {#each highlights as h (h.id)}
                  <li class:focused={focusedHighlight === h.id}>
                    <div class="hl-head">
                      <span class="hl-colors">
                        {#each HIGHLIGHT_COLORS as c (c)}
                          <button
                            class="hl-dot"
                            data-hl={c}
                            class:on={h.color === c}
                            aria-label={t(`hl.color.${c}`)}
                            title={t(`hl.color.${c}`)}
                            onclick={() => void recolorHighlight(h.id, c)}
                          ></button>
                        {/each}
                      </span>
                      <span class="hl-head-actions">
                        <button
                          type="button"
                          class="btn btn-ghost btn-icon hl-cloze-toggle"
                          class:active={!!h.recall}
                          aria-pressed={!!h.recall}
                          title={h.recall ? t("read.hl.clozeOn") : t("read.hl.clozeOff")}
                          aria-label={h.recall ? t("read.hl.clozeOn") : t("read.hl.clozeOff")}
                          onclick={() => void toggleHighlightRecall(h)}
                        >
                          <Icon name="eye-slash" size={12} />
                        </button>
                        <button class="btn btn-ghost btn-icon hl-remove" title={t("hl.remove")} aria-label={t("hl.remove")} onclick={() => void removeHighlight(h.id)}>
                          <Icon name="x" size={12} />
                        </button>
                      </span>
                    </div>
                    <button class="hl-quote" data-hl={h.color} onclick={() => focusHighlight(h.id)}>“{h.quote}”</button>
                    {#if frameReady && !anchored.has(h.id)}
                      <span class="hl-lost">{t("hl.lost")}</span>
                    {/if}
                    <textarea
                      id={`hl-note-${h.id}`}
                      rows="2"
                      placeholder={t("hl.notePlaceholder")}
                      value={h.note ?? ""}
                      onblur={(e) => void saveHighlightNote(h.id, e.currentTarget.value)}
                    ></textarea>
                  </li>
                {/each}
              </ul>
            {/if}
          </section>

          <section class="insp-section">
            <div class="links-head">
              <h2 class="eyebrow">{t("links.title")}</h2>
              <button class="btn btn-xs btn-ghost" onclick={copyPageLink} title={t("links.copyHint")}>
                {t("links.copy")}
              </button>
            </div>
            {#if pageLinks && (pageLinks.links.length || pageLinks.backlinks.length || pageLinks.broken.length)}
              {#if pageLinks.links.length || pageLinks.broken.length}
                <h3 class="links-sub">{t("links.to")}</h3>
                <ul class="links-list">
                  {#each pageLinks.links as l (l.id)}
                    <li><button class="link-btn" onclick={() => void openPage(l.id)}>{l.title}</button></li>
                  {/each}
                  {#each pageLinks.broken as id (id)}
                    <li class="broken" title={t("links.brokenHint")}>{id}</li>
                  {/each}
                </ul>
              {/if}
              {#if pageLinks.backlinks.length}
                <h3 class="links-sub">{t("links.from")}</h3>
                <ul class="links-list">
                  {#each pageLinks.backlinks as l (l.id)}
                    <li><button class="link-btn" onclick={() => void openPage(l.id)}>{l.title}</button></li>
                  {/each}
                </ul>
              {/if}
            {:else}
              <p class="hint">{t("links.none")}</p>
            {/if}
          </section>

          {#if pageSource}
            <section class="insp-section">
              <h2 class="eyebrow">{t("insp.source")}</h2>
              <dl class="facts">
                {#if pageSource.tool}
                  <div><dt>{t("insp.sourceTool")}</dt><dd>{pageSource.tool}</dd></div>
                {/if}
                {#if pageSource.url}
                  <div>
                    <dt>{t("insp.sourceUrl")}</dt>
                    <dd>
                      <button class="link-btn" onclick={openSourceUrl} title={pageSource.url}>
                        {sourceHost}<Icon name="external-link" size={11} />
                      </button>
                    </dd>
                  </div>
                {/if}
              </dl>
              {#if pageSource.prompt}
                <details class="source-prompt">
                  <summary>{t("insp.sourcePrompt")}</summary>
                  <p>{pageSource.prompt}</p>
                </details>
              {/if}
            </section>
          {/if}

          <section class="insp-section">
            <h2 class="eyebrow">{t("insp.activity")}</h2>
            <dl class="facts">
              <div><dt>{t("insp.created")}</dt><dd>{fmtDate(page.meta.createdAt)}</dd></div>
              <div>
                <dt>{t("insp.updated")}</dt>
                <dd title={fmtDateTime(page.meta.updatedAt)}>{timeAgo(page.meta.updatedAt)}</dd>
              </div>
              <div>
                <dt>{t("insp.lastReviewed")}</dt>
                <dd>{page.meta.lastReview ? fmtDateTime(page.meta.lastReview) : "—"}</dd>
              </div>
              <div>
                <dt>{t("insp.nextReview")}</dt>
                <dd>{page.meta.nextReview ? fmtDateTime(page.meta.nextReview) : "—"}</dd>
              </div>
            </dl>
          </section>

          <section class="insp-section">
            <h2 class="eyebrow">{t("insp.danger")}</h2>
            <button
              class="btn btn-sm btn-danger delete-btn"
              onclick={remove}
              disabled={deleting}
            >
              <Icon name="trash-2" size={13} />
              {deleting ? t("insp.deleting") : t("insp.deletePage")}
            </button>
            <p class="hint">{t("insp.deleteHint")}</p>
          </section>
        </aside>
      {/if}
    </div>

    {#if !secondary && app.historyOpen}
      <HistoryPanel
        pageId={page.meta.id}
        currentHtml={page.html}
        onRestore={restoreVersion}
        onClose={() => (app.historyOpen = false)}
      />
    {/if}

    {#if !secondary && app.proposalOpen && pendingProposal}
      <ProposalPanel
        pageId={page.meta.id}
        currentHtml={page.html}
        onAccept={acceptProposal}
        onReject={rejectProposal}
        onClose={() => (app.proposalOpen = false)}
      />
    {/if}
  {:else}
    <div class="load">
      <span class="spinner"></span>
      <span>{t("read.opening")}</span>
    </div>
  {/if}
</div>

{#if selection}
  <div class="hl-toolbar" style={`left:${selection.left}px;top:${selection.top}px`} role="toolbar" aria-label={t("hl.toolbar")}>
    {#each HIGHLIGHT_COLORS as c (c)}
      <button class="hl-dot" data-hl={c} aria-label={t(`hl.color.${c}`)} title={t(`hl.color.${c}`)} onmousedown={(e) => e.preventDefault()} onclick={() => void highlightSelection(c)}></button>
    {/each}
    <button class="hl-note-btn" onmousedown={(e) => e.preventDefault()} onclick={() => void highlightSelection("yellow", true)}>
      {t("hl.addNote")}
    </button>
    <button
      type="button"
      class="hl-cloze"
      title={t("read.hl.clozeTip")}
      onmousedown={(e) => e.preventDefault()}
      onclick={() => void highlightSelection("yellow", false, true)}
    >
      <Icon name="eye-slash" size={13} />
      <span>{t("read.hl.cloze")}</span>
    </button>
  </div>
{/if}

<style>
  .read {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-width: 0;
    background: var(--surface);
  }

  .bar {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 14px;
    min-height: 52px;
    border-bottom: 1px solid var(--border);
    background: var(--surface);
    z-index: 5;
    flex: none;
  }

  .split-controls {
    display: flex;
    align-items: center;
    gap: 2px;
    flex: none;
  }

  .read.secondary .bar {
    padding: 6px 12px;
    min-height: 46px;
  }

  .read.focus .bar {
    padding: 5px 14px;
    min-height: 42px;
    background: var(--raised);
  }

  .read.focus .bar .meta {
    display: none;
  }

  .read.focus .bar .title {
    font-size: calc(var(--fs-md) * var(--display-size-adjust));
  }

  .identity {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .title-row {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }

  .title {
    min-width: 0;
    font-family: var(--font-display);
    font-variation-settings: var(--font-display-settings);
    font-size-adjust: none;
    font-size: calc(var(--fs-lg) * var(--display-size-adjust));
    font-weight: var(--display-weight);
    line-height: 1.18;
    letter-spacing: var(--display-tracking);
  }

  .meta {
    display: flex;
    align-items: center;
    gap: 5px;
    flex-wrap: wrap;
  }

  .more-tags-btn {
    border: 1px solid var(--border);
    cursor: pointer;
    transition:
      background var(--t-fast) var(--ease-out),
      color var(--t-fast) var(--ease-out),
      border-color var(--t-fast) var(--ease-out);
  }

  .more-tags-btn:hover {
    background: var(--accent-soft);
    border-color: var(--border-hover);
    color: var(--text);
  }

  .loc {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    color: var(--muted);
    font-size: var(--fs-xs);
  }

  .actions {
    display: flex;
    align-items: center;
    gap: 4px;
    flex: none;
  }

  .tb-sep {
    width: 1px;
    height: 16px;
    background: var(--border-strong);
    margin: 0 3px;
    flex: none;
  }

  .tb-btn {
    position: relative;
  }

  .dirty-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--warn);
    flex: none;
  }

  /* Quiet toolbar: borderless until hovered or switched on. */
  .actions :global(:where(.btn.btn-sm)) {
    border-color: transparent;
    background: transparent;
    box-shadow: none;
    color: var(--muted);
  }
  .actions :global(:where(.btn.btn-sm):hover:not(:disabled)) {
    background: var(--sunken);
    color: var(--text);
  }

  .actions :global(.view-dropdown .dropdown-menu) {
    max-width: 280px;
  }

  .done {
    color: var(--ok);
    background: var(--ok-soft);
    border-color: transparent;
  }
  .done:hover:not(:disabled) {
    filter: brightness(0.97);
  }
  .done.pressed {
    background: color-mix(in oklab, var(--ok) 18%, var(--ok-soft));
  }

  /* Narrow windows: keep the review bar sleek without leaving bare ambiguous icons. */
  @media (max-width: 1240px) {
    .review-bar .rb-secondary,
    .review-bar .rb-sep {
      display: none;
    }
    .review-bar .rb-label {
      letter-spacing: 0.04em;
    }
    .session-bar .lbl {
      display: none;
    }
    .grade {
      min-width: 74px;
    }
  }

  @media (max-width: 920px) {
    .review-bar .rb-last {
      margin-left: 0;
    }
  }

  /* Narrow windows: hide secondary toolbar labels cleanly while keeping icon alignment & tooltips. */
  @media (max-width: 1040px) {
    .actions .btn-lbl {
      display: none;
    }
    .actions .tb-btn {
      padding-inline: 7px;
      gap: 4px;
    }
  }

  .more {
    padding-inline: 6px;
  }
  .net-on {
    color: var(--ok);
  }

  .details-btn.active {
    background: var(--sunken);
    border-color: var(--border-strong);
    color: var(--text);
  }

  .quiz-btn.active {
    background: var(--leaf-soft);
    border-color: color-mix(in oklab, var(--leaf) 35%, var(--border-strong));
    color: var(--leaf);
  }
  .quiz-btn.active:hover:not(:disabled) {
    background: color-mix(in oklab, var(--leaf) 14%, var(--leaf-soft));
    color: var(--leaf);
  }

  .banner {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 16px;
    border-bottom: 1px solid var(--border);
    font-size: var(--fs-sm);
    flex: none;
  }

  .banner.warn {
    background: var(--warn-soft);
    color: var(--warn);
    border-bottom-color: var(--warn-border);
  }

  .banner.proposal {
    background: var(--raised);
    color: var(--text);
  }

  .banner.danger {
    background: var(--danger-soft, var(--sunken));
    color: var(--danger);
  }

  .banner-text {
    display: flex;
    flex-direction: column;
    gap: 2px;
    flex: 1;
    min-width: 0;
  }

  .banner-actions {
    display: flex;
    gap: 6px;
    flex: none;
  }

  .review-bar {
    display: flex;
    align-items: center;
    gap: 6px 10px;
    flex-wrap: wrap;
    padding: 6px 18px;
    min-height: 38px;
    border-bottom: 1px solid var(--border);
    background: var(--raised);
    font-size: var(--fs-sm);
    color: var(--muted);
    flex: none;
  }

  .rb-label {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    white-space: nowrap;
  }

  .rb-date {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    color: var(--text);
    font-family: var(--mono);
    font-variation-settings: var(--font-mono-settings);
    font-size: var(--fs-xs);
    white-space: nowrap;
  }
  .review-bar.pulse .rb-date {
    animation: date-in 360ms var(--ease-spring);
  }
  @keyframes date-in {
    from {
      opacity: 0;
      transform: translateY(5px);
    }
  }

  .rb-date.overdue {
    color: var(--danger);
  }

  .rb-sep {
    width: 1px;
    height: 14px;
    background: var(--border-strong);
    margin: 0 2px;
  }

  .rb-btns {
    display: flex;
    gap: 4px;
  }

  .rb-last {
    margin-left: auto;
    font-size: var(--fs-xs);
    white-space: nowrap;
  }

  /* ------------------------------------------------- review session HUD */

  .session-bar {
    position: relative;
    isolation: isolate;
    gap: 8px 12px;
    padding: 6px 18px;
    min-height: 44px;
  }
  /* The bar takes the colour of the grade just given, then lets go. */
  .session-bar::before {
    content: "";
    position: absolute;
    inset: 0;
    z-index: -1;
    background: var(--g-soft);
    opacity: 0;
    pointer-events: none;
  }
  .session-bar[data-flash]::before {
    animation: bar-wash 420ms var(--ease-out);
  }
  @keyframes bar-wash {
    0% {
      opacity: 0;
    }
    25% {
      opacity: 1;
    }
    100% {
      opacity: 0;
    }
  }

  [data-grade="again"],
  [data-flash="again"] {
    --g: var(--c-rose);
    --g-soft: var(--c-rose-soft);
  }
  [data-grade="hard"],
  [data-flash="hard"] {
    --g: var(--c-amber);
    --g-soft: var(--c-amber-soft);
  }
  [data-grade="good"],
  [data-flash="good"] {
    --g: var(--c-sage);
    --g-soft: var(--c-sage-soft);
  }
  [data-grade="easy"],
  [data-flash="easy"] {
    --g: var(--c-sky);
    --g-soft: var(--c-sky-soft);
  }

  .hud-progress {
    display: flex;
    flex-direction: column;
    gap: 4px;
    flex: 0 1 150px;
    min-width: 96px;
  }
  .hud-count {
    font-family: var(--mono);
    font-variation-settings: var(--font-mono-settings);
    font-size: var(--fs-2xs);
    line-height: 1;
    color: var(--text);
    font-variant-numeric: tabular-nums;
  }
  .hud-track {
    height: 3px;
    border-radius: 2px;
    background: var(--border-strong);
    overflow: hidden;
  }
  .hud-fill {
    display: block;
    width: 100%;
    height: 100%;
    background: var(--c-sage);
    transform-origin: left center;
    transform: scaleX(0);
    transition: transform 400ms var(--ease-spring);
  }
  .hud-time {
    font-family: var(--mono);
    font-variation-settings: var(--font-mono-settings);
    font-size: var(--fs-xs);
    color: var(--text-soft);
    font-variant-numeric: tabular-nums;
  }

  .grades {
    display: flex;
    gap: 6px;
    margin-left: auto;
  }
  .grade {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 2px;
    min-width: 88px;
    padding: 4px 10px 3px;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-sm);
    background: var(--surface);
    color: var(--text);
    font-size: var(--fs-xs);
    font-weight: 500;
    line-height: 1.2;
    transition:
      background var(--t-fast) var(--ease-out),
      border-color var(--t-fast) var(--ease-out),
      color var(--t-fast) var(--ease-out);
  }
  .grade[data-grade="good"] {
    border-color: color-mix(in oklab, var(--c-sage) 55%, var(--border-strong));
  }
  .grade:hover:not(:disabled) {
    background: var(--g-soft);
    border-color: var(--g);
  }
  .grade:disabled {
    opacity: 0.45;
  }
  .grade .kbd {
    height: 16px;
    min-width: 16px;
    padding: 0 4px;
  }
  .g-top {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
  .g-int {
    font-family: var(--mono);
    font-variation-settings: var(--font-mono-settings);
    font-size: var(--fs-2xs);
    color: var(--muted);
  }
  .grade.pressed,
  .grade.pressed:disabled {
    background: var(--g-soft);
    border-color: var(--g);
    color: var(--g);
    opacity: 1;
  }
  .grade.pressed .g-int {
    color: var(--g);
  }

  /* A quick dip, then a spring back: the same for every pressed control here. */
  .pressed {
    animation: press-pop 360ms var(--ease-spring);
  }
  @keyframes press-pop {
    from {
      transform: scale(0.92);
    }
  }

  .session-bar :global(.btn-ghost .kbd) {
    height: 16px;
    min-width: 16px;
    padding: 0 4px;
  }

  /* The page slides out to the left as the next one slides in from the right. */
  .content {
    flex: 1;
    min-height: 0;
    display: flex;
    transition:
      opacity var(--t-med) var(--ease-out),
      transform var(--t-med) var(--ease-out);
  }
  .content.leaving {
    opacity: 0;
    transform: translateX(-12px);
  }
  .content.enter {
    animation: page-in var(--t-med) var(--ease-out) backwards;
  }
  @keyframes page-in {
    from {
      opacity: 0;
      transform: translateX(12px);
    }
  }

  .frame-wrap {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }

  .toc-panel {
    width: 220px;
    flex: none;
    border-right: 1px solid var(--border);
    background: var(--raised);
    overflow-y: auto;
    overscroll-behavior: contain;
    display: flex;
    flex-direction: column;
  }

  .toc-head {
    position: sticky;
    top: 0;
    z-index: 1;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 12px 10px 10px 14px;
    background: var(--raised);
    border-bottom: 1px solid var(--border);
  }

  .toc-close {
    width: 24px;
    height: 24px;
  }

  .toc-list {
    display: flex;
    flex-direction: column;
    gap: 1px;
    padding: 8px 6px 16px;
  }

  .toc-item {
    position: relative;
    display: flex;
    align-items: center;
    width: 100%;
    padding: 5px 10px 5px 12px;
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-soft);
    font: inherit;
    font-size: var(--fs-xs);
    line-height: 1.35;
    text-align: left;
    cursor: pointer;
    transition:
      background var(--t-fast) var(--ease-out),
      color var(--t-fast) var(--ease-out);
  }

  .toc-item[data-level="1"] {
    font-weight: 500;
    color: var(--text);
  }

  .toc-item[data-level="2"] {
    padding-left: 22px;
  }

  .toc-item[data-level="3"] {
    padding-left: 32px;
    font-size: var(--fs-2xs);
    color: var(--muted);
  }

  .toc-item:hover {
    background: var(--sunken);
    color: var(--text);
  }

  .toc-item.active {
    background: var(--leaf-soft);
    color: var(--leaf);
    font-weight: 500;
  }

  .toc-item.active::before {
    content: "";
    position: absolute;
    left: 0;
    top: 5px;
    bottom: 5px;
    width: 2.5px;
    border-radius: 2px;
    background: var(--leaf);
  }

  .toc-label {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .notice {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 16px;
    background: var(--warn-soft);
    color: var(--warn);
    font-size: var(--fs-sm);
    border-bottom: 1px solid var(--warn-border);
    flex: none;
  }

  .frame-holder {
    position: relative;
    flex: 1;
    min-height: 0;
  }

  .read-progress {
    position: absolute;
    top: 0;
    left: 0;
    right: 0;
    height: 2px;
    background: var(--leaf);
    transform-origin: left center;
    z-index: 20;
    pointer-events: none;
    opacity: 0;
    transition:
      transform 120ms linear,
      opacity var(--t-fast) var(--ease-out);
  }

  .read-progress.visible {
    opacity: 1;
  }

  .focus-exit {
    position: absolute;
    top: 12px;
    left: 16px;
    z-index: 24;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 5px 9px 5px 10px;
    border: 1px solid var(--border-strong);
    border-radius: 999px;
    background: var(--surface);
    color: var(--text-soft);
    font-size: var(--fs-xs);
    font-weight: 500;
    box-shadow: var(--shadow);
    opacity: 0.68;
    transition:
      opacity var(--t-fast) var(--ease-out),
      background var(--t-fast) var(--ease-out),
      border-color var(--t-fast) var(--ease-out),
      color var(--t-fast) var(--ease-out);
  }

  .focus-exit:hover,
  .focus-exit:focus-visible {
    opacity: 1;
    border-color: var(--border-hover);
    color: var(--text);
    box-shadow: var(--shadow-lg);
    outline: none;
  }

  .focus-exit .kbd {
    height: 16px;
    min-width: 16px;
    padding: 0 4px;
  }

  .frame-skel {
    position: absolute;
    inset: 0;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 10px;
    color: var(--muted);
    font-size: var(--fs-sm);
    background: var(--surface);
    z-index: 1;
  }

  /* Saved pages render on white regardless of theme — they bring their own styles. */
  iframe {
    width: 100%;
    height: 100%;
    border: none;
    background: var(--page-canvas);
    opacity: 0;
    transition: opacity var(--t-slow) var(--ease-out);
    display: block;
  }

  iframe.ready {
    opacity: 1;
  }

  iframe.dark-canvas {
    background: #171716;
  }

  .split {
    flex: 1;
    min-height: 0;
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
  }
  .split.below {
    grid-template-columns: minmax(0, 1fr);
    grid-template-rows: minmax(0, 1fr) minmax(0, 1fr);
  }
  .split.solo {
    grid-template-columns: minmax(0, 1fr);
  }
  .editor {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    border-right: 1px solid var(--border);
  }
  .below .editor {
    border-right: none;
    border-bottom: 1px solid var(--border);
  }
  .solo .editor {
    border-right: none;
  }
  .editor-bar {
    flex: none;
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
    padding: 6px 12px;
    border-bottom: 1px solid var(--border);
    background: var(--raised);
    font-size: var(--fs-xs);
    color: var(--muted);
  }
  .editor-bar .grow {
    flex: 1;
  }
  .editor-bar .unsaved {
    color: var(--warn, var(--accent-strong));
  }

  .tag-editor {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 4px;
    padding: 4px 6px;
    min-height: 34px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm, 6px);
    background: var(--surface);
  }

  .title-icon {
    margin-right: 6px;
  }

  .inspector-title-row {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .inspector-title-row input {
    flex: 1;
    min-width: 0;
  }

  .icon-btn {
    flex: none;
    display: grid;
    place-items: center;
    width: 34px;
    height: 34px;
    border: 1px solid var(--border-input);
    border-radius: var(--radius-sm);
    background: var(--surface);
    color: var(--muted);
    font-size: var(--fs-md);
    cursor: pointer;
    transition:
      border-color var(--t-fast) var(--ease-out),
      background var(--t-fast) var(--ease-out),
      color var(--t-fast) var(--ease-out);
  }

  .icon-btn:hover:not(:disabled) {
    border-color: var(--border-input-hover);
    background: var(--sunken);
    color: var(--text);
  }

  .icon-grid {
    display: grid;
    grid-template-columns: repeat(9, 1fr);
    gap: 2px;
    margin-top: 6px;
  }

  .icon-grid button {
    height: 26px;
    border: 0;
    border-radius: var(--radius-sm);
    background: none;
    font-size: var(--fs-md);
    cursor: pointer;
  }

  .icon-grid button:hover {
    background: var(--sunken);
  }

  .icon-grid .clear-icon {
    color: var(--muted);
  }

  .tag-chip {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    padding: 2px 4px 2px 8px;
    border-radius: 999px;
    background: var(--sunken);
    border: 1px solid var(--border);
    font-size: var(--fs-xs);
    color: var(--text);
  }

  .tag-remove {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 16px;
    height: 16px;
    border: none;
    border-radius: 999px;
    background: transparent;
    color: var(--muted);
    cursor: pointer;
    padding: 0;
  }

  .tag-remove:hover {
    color: var(--danger);
    background: var(--danger-soft, var(--sunken));
  }

  .tag-input {
    flex: 1;
    min-width: 90px;
    border: none;
    outline: none;
    background: transparent;
    color: var(--text);
    font-size: var(--fs-sm);
    padding: 3px 4px;
  }

  .actions-row {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .inspector {
    width: var(--inspector-w);
    flex: none;
    border-left: 1px solid var(--border);
    background: var(--raised);
    overflow-y: auto;
    overscroll-behavior: contain;
    padding: 18px 18px 24px;
    display: flex;
    flex-direction: column;
    gap: 0;
    animation: insp-in var(--t-slow) var(--ease-out);
  }

  @keyframes insp-in {
    from {
      transform: translateX(12px);
      opacity: 0;
    }
  }

  .insp-section {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 16px 0;
    border-top: 1px solid var(--border);
  }

  .insp-section:first-child {
    padding-top: 0;
    border-top: none;
  }

  .insp-section:last-child {
    padding-bottom: 0;
  }

  .insp-actions {
    display: flex;
    gap: 8px;
    justify-content: flex-end;
  }

  .facts {
    display: flex;
    flex-direction: column;
    margin: 0;
  }

  .facts > div {
    display: flex;
    justify-content: space-between;
    gap: 10px;
    padding: 8px 0;
    font-size: var(--fs-sm);
    border-bottom: 1px solid var(--border);
  }

  .facts > div:first-child {
    border-top: 1px solid var(--border);
  }

  .facts dt {
    color: var(--muted);
  }

  .facts dd {
    margin: 0;
    color: var(--text);
    font-family: var(--mono);
    font-variation-settings: var(--font-mono-settings);
    font-size: var(--fs-xs);
    text-align: right;
  }

  .delete-btn {
    align-self: flex-start;
  }

  .link-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 0;
    border: 0;
    background: none;
    color: var(--accent);
    font: inherit;
    cursor: pointer;
  }

  .link-btn:hover {
    text-decoration: underline;
  }

  .path-bar {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 6px 16px;
    border-bottom: 1px solid var(--border);
    background: var(--raised);
    font-size: var(--fs-sm);
    flex: none;
    min-width: 0;
  }

  .path-bar .grow {
    flex: 1;
  }

  .path-bar .muted {
    color: var(--muted);
    white-space: nowrap;
  }

  .bar-tree {
    display: inline-flex;
    flex: none;
    color: var(--text-soft);
  }

  .bar-name {
    min-width: 0;
    padding: 0;
    border: 0;
    background: none;
    color: var(--text);
    font: inherit;
    font-weight: 600;
    text-align: left;
    cursor: pointer;
  }

  .bar-name:hover {
    text-decoration: underline;
  }

  .bar-mono {
    font-family: var(--mono);
    font-variation-settings: var(--font-mono-settings);
    font-size: var(--fs-xs);
    font-variant-numeric: tabular-nums;
  }

  .grown-banner {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 8px 16px;
    border-bottom: 1px solid var(--border);
    background: var(--c-sage-soft);
    font-size: var(--fs-sm);
    flex: none;
    animation: grown-in var(--t-enter) var(--ease-out);
  }

  .grown-text {
    display: flex;
    align-items: baseline;
    gap: 10px;
    flex: 1;
    min-width: 0;
  }

  .grown-text strong {
    font-size: var(--fs-lg);
    font-weight: 500;
  }

  @keyframes grown-in {
    from {
      opacity: 0;
      transform: translateY(-4px);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .grown-banner {
      animation: none;
    }
  }

  .path-check {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    cursor: pointer;
  }

  .plant-new {
    align-self: flex-start;
    margin-top: -4px;
  }

  .health {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 8px;
    font-size: var(--fs-sm);
  }

  .health li {
    display: grid;
    grid-template-columns: auto 1fr;
    gap: 4px 8px;
    align-items: start;
    color: var(--text-soft);
  }

  .health li[data-level="error"] {
    color: var(--danger);
  }

  .health li[data-level="warn"] {
    color: var(--warn);
  }

  .health li :global(svg) {
    margin-top: 3px;
  }

  .health li .btn {
    grid-column: 2;
    justify-self: start;
  }

  .hl-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .hl-list li {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 8px 10px;
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
  }

  .hl-list li.focused {
    border-color: var(--text-soft);
  }

  .hl-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }

  .hl-colors {
    display: flex;
    gap: 4px;
  }

  [data-hl="yellow"] { --hl: rgba(250, 204, 21, 0.55); }
  [data-hl="green"] { --hl: rgba(74, 222, 128, 0.5); }
  [data-hl="blue"] { --hl: rgba(96, 165, 250, 0.5); }
  [data-hl="pink"] { --hl: rgba(244, 114, 182, 0.5); }

  .hl-dot {
    width: 16px;
    height: 16px;
    padding: 0;
    border: 2px solid var(--surface);
    border-radius: 50%;
    outline: 1px solid var(--border);
    background: var(--hl);
    cursor: pointer;
  }

  .hl-dot.on {
    outline: 2px solid var(--text);
  }

  .hl-quote {
    padding: 0;
    border: 0;
    background: linear-gradient(transparent 55%, var(--hl) 55%);
    color: var(--text);
    font: inherit;
    font-size: var(--fs-sm);
    text-align: left;
    cursor: pointer;
    display: -webkit-box;
    -webkit-line-clamp: 4;
    line-clamp: 4;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }

  .hl-lost {
    font-size: var(--fs-2xs);
    color: var(--warn);
  }

  .hl-list textarea {
    font-size: var(--fs-sm);
    resize: vertical;
  }

  .hl-head-actions {
    display: inline-flex;
    align-items: center;
    gap: 2px;
  }

  .hl-cloze-toggle,
  .hl-remove {
    width: 22px;
    height: 22px;
  }

  .hl-cloze-toggle.active {
    color: var(--leaf);
    background: var(--leaf-soft);
  }

  .hl-cloze-pill {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 2px 8px;
    border: 1px dashed var(--border-strong);
    border-radius: 999px;
    background: var(--sunken);
    color: var(--muted);
    font: inherit;
    font-size: var(--fs-xs);
    cursor: pointer;
    transition:
      color var(--t-fast) var(--ease-out),
      border-color var(--t-fast) var(--ease-out);
  }

  .hl-cloze-pill:hover {
    color: var(--text);
    border-color: var(--border-hover);
  }

  .hl-strip {
    flex: none;
    padding: 6px 16px;
    border-bottom: 1px solid var(--border);
    background: var(--raised);
    font-size: var(--fs-sm);
  }

  .hl-strip summary {
    cursor: pointer;
    color: var(--text-soft);
  }

  .hl-strip ul {
    list-style: none;
    margin: 6px 0 2px;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
    max-height: 30vh;
    overflow-y: auto;
  }

  .hl-note-text {
    display: block;
    color: var(--muted);
    font-size: var(--fs-xs);
  }

  .hl-toolbar {
    position: fixed;
    z-index: var(--z-palette);
    transform: translateX(-50%);
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 6px 8px;
    border: 1px solid var(--border);
    border-radius: 999px;
    background: var(--surface);
    box-shadow: var(--shadow-lg);
  }

  .hl-note-btn {
    padding: 2px 8px;
    border: 0;
    border-radius: 999px;
    background: var(--sunken);
    color: var(--text);
    font-size: var(--fs-xs);
    cursor: pointer;
  }

  .hl-cloze {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px 8px;
    border: 0;
    border-radius: 999px;
    background: var(--sunken);
    color: var(--text);
    font-size: var(--fs-xs);
    cursor: pointer;
    white-space: nowrap;
    transition:
      background var(--t-fast) var(--ease-out),
      color var(--t-fast) var(--ease-out);
  }

  .hl-cloze:hover {
    background: var(--leaf-soft);
    color: var(--leaf);
  }

  .links-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .links-sub {
    margin: 8px 0 4px;
    font-size: var(--fs-xs);
    font-weight: 500;
    color: var(--muted);
  }

  .links-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 4px;
    font-size: var(--fs-sm);
  }

  .links-list .link-btn {
    text-align: left;
  }

  .links-list .broken {
    color: var(--muted);
    text-decoration: line-through;
    font-family: var(--mono);
    font-variation-settings: var(--font-mono-settings);
    font-size: var(--fs-xs);
  }

  .source-prompt {
    margin-top: 8px;
    font-size: var(--fs-sm);
  }

  .source-prompt summary {
    color: var(--muted);
    cursor: pointer;
  }

  .source-prompt p {
    margin: 6px 0 0;
    max-height: 200px;
    overflow: auto;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    color: var(--text);
  }

  .hint {
    font-size: var(--fs-xs);
    color: var(--muted);
  }

  .load,
  .err-wrap {
    flex: 1;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 10px;
    color: var(--muted);
    padding: 32px;
  }

  .err {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 28px 32px;
    max-width: 460px;
  }

  .err strong {
    font-family: var(--font-display);
    font-variation-settings: var(--font-display-settings);
    font-size-adjust: none;
    font-size: calc(var(--fs-xl) * var(--display-size-adjust));
    font-weight: var(--display-weight);
    letter-spacing: var(--display-tracking);
  }

  .err-actions {
    display: flex;
    gap: 8px;
    margin-top: 8px;
  }
</style>
