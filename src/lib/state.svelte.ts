import { getCurrentWindow } from "@tauri-apps/api/window";
import { api } from "./api";
import { confirmAction } from "./confirm.svelte";
import { pickFolder } from "./folder-picker.svelte";
import { compareTitles } from "./collate";
import { t } from "./i18n.svelte";
import { navigate } from "./navigation.svelte";
import { dateFormat } from "./format";
import { transition } from "./motion";
import { notifyDue } from "./notifier";
import { prefs } from "./prefs.svelte";
import { vitality, type VitalityLevel } from "./vitality";
import { affectsReviewQueue, applyPageEvents, introducesFolder, isPageEvent, tagCounts, type PageEvent, type VaultEvent } from "./vault-events";
import type {
  BulkError,
  BulkUpdateResult,
  Config,
  PageMeta,
  PathProgress,
  ProposalSummary,
  ReadingPath,
  Appearance,
  PreviewDigest,
  ReviewSettings,
  ReviewGrade,
  ReviewStats,
  SavedSearch,
  TagCount,
} from "./types";

export type View = "today" | "list" | "review" | "settings" | "trash" | "graph" | "path" | "highlights";
export type Layout = "grid" | "list";
/** `relevance` keeps the backend's full-text ranking while searching and falls back to recent otherwise. */
export type SettingsTab = "general" | "review" | "vault" | "capture" | "ai" | "about";
export type SortKey = "relevance" | "recent" | "title" | "review";
/** The theme actually shown. */
export type Theme = "light" | "dark";
/** What the user picked; `system` follows the OS. */
export type ThemeChoice = "system" | "light" | "dark";
export type ToastKind = "info" | "success" | "error";

interface Toast {
  id: number;
  message: string;
  kind: ToastKind;
  action?: ToastAction;
}

export interface ToastAction {
  label: string;
  run: () => void;
}

/** Files dropped anywhere on the window (or staged by a folder drop), waiting to be imported. */
export const pendingFiles = $state<{ files: File[]; folder?: string | null; allowCdn?: boolean }>({
  files: [],
});

/** A sidebar creation requested from elsewhere (palette, menus); the Sidebar consumes and clears it. */
export interface CreateRequest {
  kind: "page" | "folder";
  /** Parent folder path, "" for the vault root. */
  parent: string;
}

interface AppState {
  initialized: boolean;
  initError: string | null;
  /** Why the library could not be loaded, shown distinctly from an empty library. */
  loadError: string | null;
  /** Why the vault's review settings could not be read (e.g. a corrupt review.json). */
  reviewError: string | null;
  config: Config | null;
  view: View;
  pages: PageMeta[];
  folders: string[];
  tags: TagCount[];
  /** Pages due now, uncapped (not limited by the queue limit). */
  dueCount: number;
  reviewStats: ReviewStats | null;
  /** Every page regardless of search, for the sidebar folder tree. */
  library: PageMeta[];
  /** Bumped after each rescan so open documents can reload external changes. */
  vaultRevision: number;
  sidebarOpen: boolean;
  search: string;
  folderFilter: string | null;
  tagFilter: string | null;
  importOpen: boolean;
  readId: string | null;
  /** Open reader tabs (capped at 12). */
  openTabs: string[];
  /** Secondary page shown side-by-side in split view; null when single-pane. */
  splitId: string | null;
  /** Keys the open page saved for itself (`storage.get`); 0 when none or no page is open. */
  readStorageKeys: number;
  /** The reader was opened by a review session (auto-advance on completion). */
  reviewSession: boolean;
  createRequest: CreateRequest | null;
  busy: boolean;
  paletteOpen: boolean;
  inspectorOpen: boolean;
  /** The reader's version-history panel is open. */
  historyOpen: boolean;
  /** Agent edits waiting for approval, newest first. */
  proposals: ProposalSummary[];
  /** The reader's proposal panel (review an agent's edit) is open. */
  proposalOpen: boolean;
  savedSearches: SavedSearch[];
  paths: ReadingPath[];
  /** Opened pages of each reading path (see `paths.progress`); grows its tree. */
  pathProgress: PathProgress;
  /** Icons and colours of folders and tags. */
  appearance: Appearance;
  /** Page previews by id (made in the background by the Thumbnailer). */
  previews: Record<string, PreviewDigest>;
  /** The reading path the reader was opened from, for previous/next. */
  pathId: string | null;
  /** The reading path the path view (its tree) shows. */
  pathView: string | null;
  /** The "plant a reading path" dialog, and what it opened with; null when closed. */
  plant: PlantRequest | null;
  /** A path just planted: its view plays the planting moment once. */
  justPlanted: string | null;
  /** The reader hides the sidebar, details and review bar. */
  focusMode: boolean;
  /** The "import from a Claude or ChatGPT export" dialog is open. */
  aiImportOpen: boolean;
  /** The AI panel, and the part it opened on; null when closed. */
  ai: AiStart | null;
  /** The vault-wide page health report is open. */
  healthOpen: boolean;
  /** The folder or tag whose icon and colour are being edited. */
  lookEdit: { kind: "folder" | "tag"; key: string } | null;
  /** The Settings tab shown. */
  settingsTab: SettingsTab;
  layout: Layout;
  sort: SortKey;
  /** The theme in effect. */
  theme: Theme;
  /** The user's choice, possibly `system`. */
  themeChoice: ThemeChoice;
  toasts: Toast[];
  /** The vault's review settings (preset intervals, strategy, queue). */
  review: ReviewSettings;
}

const DEFAULT_REVIEW: ReviewSettings = {
  presets: [1440, 4320, 10080, 43200],
  strategy: "fsrs",
  multiplier: 2,
  maxIntervalMinutes: 525600,
  desiredRetention: 0.9,
  importReviewMinutes: null,
  queueLimit: null,
  excludeFolders: [],
  excludeTags: [],
};

function storedLayout(): Layout {
  return localStorage.getItem("herbarium.layout") === "list" ? "list" : "grid";
}

function systemTheme(): Theme {
  return window.matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
}

/** Earlier versions stored only light/dark (and nothing for "follow the OS"); both stay valid. */
function storedThemeChoice(): ThemeChoice {
  const v = localStorage.getItem("herbarium.theme");
  return v === "light" || v === "dark" ? v : "system";
}

function resolveTheme(choice: ThemeChoice): Theme {
  return choice === "system" ? systemTheme() : choice;
}

function storedSort(): SortKey {
  const v = localStorage.getItem("herbarium.sort");
  return v === "title" || v === "review" || v === "recent" ? v : "relevance";
}

function storedSidebar(): boolean {
  return localStorage.getItem("herbarium.sidebar") !== "closed";
}

const initialThemeChoice = storedThemeChoice();

// The big collections are replaced, never mutated: `$state.raw` keeps Svelte
// from deep-proxying every page. `library` and `pages` also share one array
// (and so one identity) when no search is active.
let libraryRaw = $state.raw<PageMeta[]>([]);
let pagesRaw = $state.raw<PageMeta[]>([]);
let previewsRaw = $state.raw<Record<string, PreviewDigest>>({});

export const app: AppState = $state({
  initialized: false,
  initError: null,
  loadError: null,
  reviewError: null,
  config: null,
  view: "list",
  get pages() {
    return pagesRaw;
  },
  set pages(value: PageMeta[]) {
    pagesRaw = value;
  },
  folders: [],
  tags: [],
  get library() {
    return libraryRaw;
  },
  set library(value: PageMeta[]) {
    libraryRaw = value;
  },
  vaultRevision: 0,
  sidebarOpen: storedSidebar(),
  dueCount: 0,
  reviewStats: null,
  search: "",
  folderFilter: null,
  tagFilter: null,
  importOpen: false,
  readId: null,
  openTabs: [],
  splitId: null,
  readStorageKeys: 0,
  reviewSession: false,
  createRequest: null,
  busy: false,
  paletteOpen: false,
  inspectorOpen: prefs.detailsOpen,
  historyOpen: false,
  proposals: [],
  proposalOpen: false,
  savedSearches: [],
  paths: [],
  pathProgress: {},
  appearance: { folders: {}, tags: {} },
  get previews() {
    return previewsRaw;
  },
  set previews(value: Record<string, PreviewDigest>) {
    previewsRaw = value;
  },
  pathId: null,
  pathView: null,
  plant: null,
  justPlanted: null,
  focusMode: false,
  aiImportOpen: false,
  ai: null,
  lookEdit: null,
  settingsTab: "general",
  healthOpen: false,
  layout: storedLayout(),
  sort: storedSort(),
  theme: resolveTheme(initialThemeChoice),
  themeChoice: initialThemeChoice,
  toasts: [],
  review: { ...DEFAULT_REVIEW },
});

/** Actions the open reader exposes to the palette; set while a ReadView is mounted. */
export const readerActions: { resetStorage?: () => Promise<void>; openFind?: () => void } = {};

/** A readable message for anything thrown by a backend call (Tauri rejects with plain strings). */
export function errorMessage(error: unknown): string {
  if (typeof error === "string" && error.trim()) return error;
  if (error instanceof Error && error.message) return error.message;
  if (error && typeof error === "object" && "message" in error) {
    const m = (error as { message: unknown }).message;
    if (typeof m === "string" && m) return m;
  }
  return t("error.unknown");
}

/* ------------------------------------------------------------------ toasts */

let toastSeq = 0;

/** Each toast's remaining lifetime; `handle` is unset while the toasts are paused. */
const toastTimers = new Map<number, { handle?: ReturnType<typeof setTimeout>; left: number; since: number }>();

function armToast(id: number) {
  const timer = toastTimers.get(id);
  if (!timer) return;
  timer.since = Date.now();
  timer.handle = setTimeout(() => dismissToast(id), timer.left);
}

/** Show a toast and return its id. `action` adds a button that runs it and dismisses the toast. */
export function toast(message: string, kind: ToastKind = "info", ttl?: number, action?: ToastAction): number {
  const id = ++toastSeq;
  app.toasts = [...app.toasts, { id, message, kind, action }].slice(-4);
  // Toasts pushed off the stack no longer need a timer.
  for (const known of toastTimers.keys()) {
    if (!app.toasts.some((x) => x.id === known)) dismissToast(known);
  }
  toastTimers.set(id, { left: ttl ?? (kind === "error" ? 6000 : 4200), since: 0 });
  if (!toastsPaused) armToast(id);
  return id;
}

export function dismissToast(id: number) {
  clearTimeout(toastTimers.get(id)?.handle);
  toastTimers.delete(id);
  app.toasts = app.toasts.filter((t) => t.id !== id);
}

let toastsPaused = false;

/** Hold every toast's countdown (pointer over the stack, focus inside it). */
export function pauseToasts() {
  toastsPaused = true;
  const now = Date.now();
  for (const timer of toastTimers.values()) {
    if (timer.handle === undefined) continue;
    clearTimeout(timer.handle);
    timer.handle = undefined;
    timer.left = Math.max(timer.left - (now - timer.since), 1200);
  }
}

/** Let the countdowns run again; each toast keeps what was left (at least 1.2s). */
export function resumeToasts() {
  toastsPaused = false;
  for (const [id, timer] of toastTimers) if (timer.handle === undefined) armToast(id);
}

/* ------------------------------------------------------------------ prefs */

export function setLayout(layout: Layout) {
  app.layout = layout;
  localStorage.setItem("herbarium.layout", layout);
}

/**
 * Tell the window which theme to use, so pages in the reader (which only see
 * `prefers-color-scheme`) follow the app's choice instead of the OS's.
 * `null` hands it back to the OS.
 */
async function applyNativeTheme(choice: ThemeChoice): Promise<void> {
  try {
    await getCurrentWindow().setTheme(choice === "system" ? null : choice);
  } catch (e) {
    console.warn("window theme:", e);
  }
}

/** Pick a theme; `system` follows the OS and keeps following it. */
export function setTheme(choice: ThemeChoice) {
  const fromForced = app.themeChoice !== "system";
  app.themeChoice = choice;
  // While a theme was forced on the window, the media query reports that one,
  // not the OS's: keep the current look until the window reports again.
  app.theme = choice === "system" && fromForced ? app.theme : resolveTheme(choice);
  document.documentElement.dataset.theme = app.theme;
  if (choice === "system") localStorage.removeItem("herbarium.theme");
  else localStorage.setItem("herbarium.theme", choice);
  void applyNativeTheme(choice).then(() => {
    if (app.themeChoice !== "system") return;
    app.theme = systemTheme();
    document.documentElement.dataset.theme = app.theme;
  });
}

/** Flip the theme in effect to its opposite as an explicit choice. */
export function toggleTheme() {
  setTheme(app.theme === "dark" ? "light" : "dark");
}

/** Apply the theme on boot and follow OS changes while `system` is selected. */
export function initTheme() {
  document.documentElement.dataset.theme = app.theme;
  if (app.themeChoice !== "system") void applyNativeTheme(app.themeChoice);
  window.matchMedia("(prefers-color-scheme: dark)").addEventListener("change", () => {
    if (app.themeChoice !== "system") return;
    app.theme = systemTheme();
    document.documentElement.dataset.theme = app.theme;
  });
}

export function setSort(sort: SortKey) {
  app.sort = sort;
  localStorage.setItem("herbarium.sort", sort);
}

/* ------------------------------------------------------------------- data */

export function toggleSidebar() {
  app.sidebarOpen = !app.sidebarOpen;
  localStorage.setItem("herbarium.sidebar", app.sidebarOpen ? "open" : "closed");
}

function openSidebar() {
  if (app.sidebarOpen) return;
  app.sidebarOpen = true;
  localStorage.setItem("herbarium.sidebar", "open");
}

let refreshSeq = 0;
/** Page events applied so far, and when the last full refresh finished. */
let eventCount = 0;
let lastRefresh = 0;

/**
 * Reload folders, tags, the whole library, the review queue/stats and the
 * review settings. Each source is independent: a corrupt review.json is
 * reported in `app.reviewError` and never prevents the library from loading;
 * a library failure sets `app.loadError`. Resolves to the library, or null
 * when it could not be loaded.
 */
export async function refreshAll(): Promise<PageMeta[] | null> {
  const seq = ++refreshSeq;
  const eventsAtStart = eventCount;
  const [tags, folders, due, library, settings, stats, proposals, searches, paths, looks, progress] = await Promise.allSettled([
    api.tags(),
    api.folders(),
    api.reviewToday(),
    api.listPages(),
    api.reviewSettings(),
    api.reviewStats(),
    api.listProposals(),
    api.savedSearches(),
    api.listPaths(),
    api.appearance(),
    api.pathProgress(),
  ]);
  // A newer refresh owns the shared state; this one only hands back its library.
  if (seq !== refreshSeq) return library.status === "fulfilled" ? library.value : null;

  if (tags.status === "fulfilled") app.tags = tags.value;
  else console.error(tags.reason);
  if (folders.status === "fulfilled") app.folders = folders.value;
  else console.error(folders.reason);

  if (settings.status === "fulfilled") {
    app.review = settings.value;
    app.reviewError = null;
  } else {
    console.error(settings.reason);
    app.reviewError = errorMessage(settings.reason);
  }
  if (stats.status === "fulfilled") {
    app.reviewStats = stats.value;
    app.dueCount = stats.value.dueTotal;
  } else {
    console.error(stats.reason);
    if (due.status === "fulfilled") app.dueCount = due.value.length;
  }
  if (due.status === "fulfilled") void notifyDue(due.value);
  else console.error(due.reason);
  if (proposals.status === "fulfilled") {
    app.proposals = proposals.value;
    announceProposals(proposals.value);
  } else console.error(proposals.reason);
  if (searches.status === "fulfilled") app.savedSearches = searches.value;
  else console.error(searches.reason);
  if (paths.status === "fulfilled") app.paths = paths.value;
  else console.error(paths.reason);
  if (looks.status === "fulfilled") app.appearance = looks.value;
  else console.error(looks.reason);
  if (progress.status === "fulfilled") app.pathProgress = progress.value;
  else console.error(progress.reason);

  if (library.status === "rejected") {
    console.error(library.reason);
    app.loadError = errorMessage(library.reason);
    return null;
  }
  app.library = library.value;
  // Without a search the list is the library; a search keeps its own hits.
  if (!app.search.trim()) app.pages = library.value;
  armDueTimer(library.value);
  lastRefresh = Date.now();
  // A page changed while this fetch was in flight: it may predate that change.
  if (eventCount !== eventsAtStart) scheduleRefresh();
  return library.value;
}

/** Proposals already announced (`id:at`); null until the vault's first load. */
let knownProposals: Set<string> | null = null;

/** Toast agent edits that arrived since the last refresh: on the vault's first
 *  load, one summary of everything waiting; afterwards, each new proposal. */
function announceProposals(list: ProposalSummary[]) {
  const keys = new Set(list.map((p) => `${p.id}:${p.at}`));
  // A remix is announced by its own dialog.
  const fresh = (knownProposals ? list.filter((p) => !knownProposals!.has(`${p.id}:${p.at}`)) : list).filter(
    (p) => p.source !== "remix",
  );
  knownProposals = keys;
  if (fresh.length === 0) return;
  const first = fresh[0];
  const message =
    fresh.length === 1
      ? t("proposal.arrived", { title: first.pageTitle })
      : t("proposal.arrivedMany", { count: fresh.length });
  toast(message, "info", 10000, {
    label: t("proposal.review"),
    run: () => void reviewProposal(first.id),
  });
}

/** Open a page with its pending agent edit shown for review. */
export async function reviewProposal(id: string): Promise<boolean> {
  const opened = app.readId === id || (await openPage(id));
  if (opened) {
    app.historyOpen = false;
    app.proposalOpen = true;
  }
  return opened;
}

/** Interval of the background refresh; a review due sooner gets its own timer. */
const POLL_MS = 60_000;
let dueTimer: ReturnType<typeof setTimeout> | undefined;

/** Refresh right when the next scheduled review comes due, so a 5-minute review
 *  is announced on time instead of up to a poll late. */
function armDueTimer(library: PageMeta[]) {
  clearTimeout(dueTimer);
  const now = Date.now();
  let soonest = Infinity;
  for (const p of library) {
    if (p.nextReview && p.nextReview > now && p.nextReview < soonest) soonest = p.nextReview;
  }
  const wait = soonest - now;
  if (wait <= POLL_MS) dueTimer = setTimeout(() => void refreshAll(), wait + 250);
}

/** Persist new review settings; on rejection the old ones stay and the error is thrown. */
export async function saveReviewSettings(next: ReviewSettings) {
  app.review = await api.configureReview(next);
  app.reviewError = null;
  try {
    app.reviewStats = await api.reviewStats();
    app.dueCount = app.reviewStats.dueTotal;
  } catch (e) {
    console.error(e);
  }
}


/* ------------------------------------------------------- backend push events */

interface Debounced {
  (): void;
  cancel(): void;
}

function debounced(run: () => void, ms: number): Debounced {
  let timer: ReturnType<typeof setTimeout> | undefined;
  const call = (() => {
    clearTimeout(timer);
    timer = setTimeout(run, ms);
  }) as Debounced;
  call.cancel = () => clearTimeout(timer);
  return call;
}

/** Everything but the page list, for when only aggregates went stale. */
const scheduleRefresh = debounced(() => void refreshAll(), 400);
/** The vault changed under the lists (a rescan found changes, a folder was
 *  renamed…): readers refetch, lists reload. */
export const scheduleReindexed = debounced(() => {
  app.vaultRevision++;
  void reloadPages(true);
}, 250);
const scheduleStats = debounced(() => void refreshStats(), 300);
const scheduleFolders = debounced(() => void refreshFolders(), 300);
const scheduleProposals = debounced(() => void refreshProposals(), 300);
const scheduleSearch = debounced(() => void searchLibrary(), 300);
const flushEvents = debounced(applyPendingEvents, 30);

let pendingEvents: PageEvent[] = [];
const vaultListeners = new Set<(events: PageEvent[]) => void>();

/** Call `listener` with each batch of page events once applied to the lists
 *  (readers of one page watch for external edits this way). Returns the unsubscribe. */
export function onPageEvents(listener: (events: PageEvent[]) => void): () => void {
  vaultListeners.add(listener);
  return () => vaultListeners.delete(listener);
}

async function refreshStats() {
  try {
    const stats = await api.reviewStats();
    app.reviewStats = stats;
    app.dueCount = stats.dueTotal;
  } catch (e) {
    console.error(e);
  }
}

async function refreshFolders() {
  try {
    app.folders = await api.folders();
  } catch (e) {
    console.error(e);
  }
}

async function refreshProposals() {
  try {
    const list = await api.listProposals();
    app.proposals = list;
    announceProposals(list);
  } catch (e) {
    console.error(e);
  }
}

/**
 * Apply a `vault-event` pushed by the backend. Page events patch the lists
 * (batched, so a bulk edit renders once); the aggregates they cannot update
 * locally are refreshed on a debounce; everything else falls back to a reload.
 */
export function applyVaultEvent(event: VaultEvent) {
  if (!app.config?.vaultPath) return;
  if (isPageEvent(event)) {
    pendingEvents.push(event);
    flushEvents();
  } else if (event.kind === "vault.indexed") {
    if (event.report && (event.report.indexed > 0 || event.report.removed > 0)) scheduleReindexed();
  } else if (event.kind === "proposal.created" || event.kind === "proposal.resolved") {
    scheduleProposals();
  }
}

function applyPendingEvents() {
  const events = pendingEvents;
  pendingEvents = [];
  if (events.length === 0 || !app.config?.vaultPath) return;
  eventCount += events.length;

  const before = new Map(libraryRaw.map((p) => [p.id, p]));
  const next = applyPageEvents(libraryRaw, events, true);
  if (next !== libraryRaw) {
    const searching = app.search.trim() !== "";
    app.library = next;
    if (searching) {
      app.pages = applyPageEvents(pagesRaw, events, false);
      scheduleSearch();
    } else {
      app.pages = next;
    }
    app.tags = tagCounts(next);
    armDueTimer(next);
  }
  if (events.some((e) => affectsReviewQueue(before.get(e.meta.id), e))) scheduleStats();
  if (events.some((e) => introducesFolder(app.folders, e))) scheduleFolders();
  const deletedIds: string[] = [];
  for (const event of events) {
    if (event.kind === "page.deleted") {
      dropPreview(event.meta.id);
      deletedIds.push(event.meta.id);
    }
  }
  if (deletedIds.length > 0) pruneDeletedTabs(deletedIds);
  for (const listener of vaultListeners) listener(events);
}

/** Forget a page's preview so the thumbnailer makes a fresh one. */
function dropPreview(id: string) {
  if (!(id in previewsRaw)) return;
  const { [id]: _gone, ...rest } = previewsRaw;
  app.previews = rest;
}

/** Add or replace previews without rebuilding the whole map's consumers' inputs. */
export function mergePreviews(digests: Record<string, PreviewDigest>) {
  app.previews = { ...previewsRaw, ...digests };
}

let reloadSeq = 0;

/**
 * Reload the page list (search results when a query is set) and every
 * sidebar/badge source. Failures land in `app.loadError`; `quiet` skips the
 * busy indicator and the error toast, for background refreshes.
 */
export async function reloadPages(quiet = false) {
  const seq = ++reloadSeq;
  if (!quiet) app.busy = true;
  try {
    const q = app.search.trim();
    const search = q
      ? api.searchPages(q).then(
          (hits) => ({ hits }),
          (error: unknown) => ({ error }),
        )
      : null;
    const library = await refreshAll();
    const outcome = search ? await search : null;
    // A newer reload (e.g. the search changed meanwhile) owns the list.
    if (seq !== reloadSeq) return;
    if (outcome && "error" in outcome) throw outcome.error;
    if (outcome) app.pages = outcome.hits;
    else if (library) app.pages = library;
    else throw new Error(app.loadError ?? t("toast.loadFailed"));
    if (library) app.loadError = null;
  } catch (e) {
    if (seq !== reloadSeq) return;
    console.error(e);
    app.loadError = errorMessage(e);
    if (!quiet) toast(`${t("toast.loadFailed")} ${app.loadError}`, "error");
  } finally {
    if (!quiet && seq === reloadSeq) app.busy = false;
  }
}

/** Show the results of `app.search` (or the whole library when empty)
 *  without reloading everything else. */
export async function searchLibrary() {
  const seq = ++reloadSeq;
  const q = app.search.trim();
  try {
    const pages = q ? await api.searchPages(q) : app.library;
    if (seq !== reloadSeq) return;
    app.pages = pages;
  } catch (e) {
    if (seq !== reloadSeq) return;
    console.error(e);
    toast(`${t("toast.loadFailed")} ${errorMessage(e)}`, "error");
  }
}

/** Pick up changes made while the window was in the background (agents over
 *  MCP, edits or sync tools touching the vault folder). */
const RESYNC_MIN_MS = 2000;
let lastResync = 0;

async function resync() {
  if (!prefs.refreshOnFocus || !app.config?.vaultPath || app.busy) return;
  // Alt-tabbing back is frequent: rescan at most once in a while.
  const now = Date.now();
  if (now - lastResync < RESYNC_MIN_MS) return;
  lastResync = now;
  try {
    const report = await api.rescan();
    if (report.skipped.length > 0) console.warn("rescan skipped files", report.skipped);
    // Only a rescan that found something is worth refetching for.
    if (report.indexed > 0 || report.removed > 0) scheduleReindexed();
  } catch (e) {
    console.error(e);
  }
}

/** Re-read the vault from disk now and refresh every list. */
export async function rescanVault() {
  const report = await api.rescan();
  if (report.indexed > 0 || report.removed > 0) scheduleReindexed();
  return report;
}

/** Forget everything tied to the open vault (selection, filters, search, caches). */
export function resetWorkspace() {
  reloadSeq++;
  refreshSeq++;
  clearTimeout(dueTimer);
  for (const timer of [scheduleRefresh, scheduleReindexed, scheduleStats, scheduleFolders, scheduleProposals, scheduleSearch, flushEvents]) {
    timer.cancel();
  }
  pendingEvents = [];
  app.pages = [];
  app.library = [];
  app.folders = [];
  app.tags = [];
  app.dueCount = 0;
  app.reviewStats = null;
  app.search = "";
  app.folderFilter = null;
  app.tagFilter = null;
  app.readId = null;
  app.openTabs = [];
  app.splitId = null;
  app.reviewSession = false;
  app.historyOpen = false;
  app.proposals = [];
  app.proposalOpen = false;
  app.savedSearches = [];
  app.paths = [];
  app.pathProgress = {};
  app.appearance = { folders: {}, tags: {} };
  app.previews = {};
  app.pathId = null;
  app.pathView = null;
  app.plant = null;
  app.justPlanted = null;
  app.focusMode = false;
  knownProposals = null;
  app.createRequest = null;
  app.loadError = null;
  app.reviewError = null;
  app.view = "list";
  pendingFiles.files = [];
  pendingFiles.folder = undefined;
  pendingFiles.allowCdn = undefined;
  resetSession();
}

/**
 * Switch the app to a vault the backend has already opened (`api.setVault` /
 * `api.createVault` resolved to `config`). Call it only after success, so a
 * failed switch leaves the current workspace untouched. Callers that can leave
 * unsaved work wrap it in `navigate`.
 */
export async function adoptVault(config: Config) {
  resetWorkspace();
  app.config = config;
  app.busy = false;
  await reloadPages();
}

/**
 * Switch to the vault at `path` once the leave guards allow it. Resolves to
 * whether it switched; a failure leaves the current vault open and throws.
 */
export async function switchVault(path: string): Promise<boolean> {
  if (path === app.config?.vaultPath) return false;
  return navigate(async () => {
    const config = await api.setVault(path);
    await adoptVault(config);
  });
}

let backgroundStarted = false;

export async function initApp() {
  try {
    const cfg = await api.getConfig();
    app.config = cfg;
    app.initError = null;
    if (cfg.vaultPath) {
      app.config = await api.setVault(cfg.vaultPath);
      await reloadPages();
      app.view = prefs.startView;
    }
  } catch (e) {
    app.initError = errorMessage(e);
  } finally {
    app.initialized = true;
    // initApp runs again on "Retry": register background work only once.
    if (!backgroundStarted) {
      backgroundStarted = true;
      window.addEventListener("focus", () => void resync());
      // Reviews can be minutes long: keep the "due" badge current while the window sits open.
      // Pushed events cover this process's edits; the poll catches other processes' writes.
      setInterval(() => {
        if (!app.config?.vaultPath || app.busy || document.hidden) return;
        if (Date.now() - lastRefresh < POLL_MS - 5000) return;
        void refreshAll();
      }, POLL_MS);
    }
  }
}

/** True when `folder` is `ancestor` or lies beneath it. */
export function inFolder(folder: string | null | undefined, ancestor: string): boolean {
  return !!folder && (folder === ancestor || folder.startsWith(`${ancestor}/`));
}

/** Apply the folder/tag filters and the current sort to a page list. A folder
 *  filter includes its subfolders. While searching, `relevance` keeps the
 *  backend's ranking; only an explicitly chosen other sort reorders hits. */
export function visiblePages(pages: PageMeta[]): PageMeta[] {
  let list = pages;
  const folder = app.folderFilter;
  const tag = app.tagFilter;
  if (folder) list = list.filter((p) => inFolder(p.folder, folder));
  if (tag) list = list.filter((p) => p.tags.includes(tag));
  if (app.sort === "relevance" && app.search.trim()) return [...list];
  const sorted = [...list];
  switch (app.sort) {
    case "title": {
      const untitled = t("common.untitled");
      sorted.sort((a, b) => compareTitles(a.title || untitled, b.title || untitled));
      break;
    }
    case "review":
      sorted.sort((a, b) => (a.nextReview ?? Infinity) - (b.nextReview ?? Infinity));
      break;
    default:
      sorted.sort((a, b) => (b.updatedAt || b.createdAt) - (a.updatedAt || a.createdAt));
  }
  return sorted;
}

export function dueLabel(): string {
  const n = app.dueCount;
  if (n === 0) return t("sidebar.review");
  return t("sidebar.reviewDue", { count: n });
}

/** Clear the folder/tag filters in place (no navigation, nothing to guard). */
export function clearFilters() {
  app.folderFilter = null;
  app.tagFilter = null;
}

/* -------------------------------------------------------------- navigation
 * Every route change goes through `navigate` so views with unsaved work can
 * veto it. These helpers resolve true when the change happened, false when a
 * guard vetoed it or it failed (the failure is toasted); they never reject. */

/**
 * `change` is the synchronous route change; it runs inside a view transition
 * (once every guard has agreed). `after` is slow follow-up work (a reload) that
 * must not hold the transition's frozen frame, so it runs once `change` landed.
 * `animate: false` runs `change` directly, for callers that animate the swap
 * themselves (review hops between pages).
 */
async function go(
  change: () => void | Promise<void>,
  after?: () => Promise<void>,
  { animate = true }: { animate?: boolean } = {},
): Promise<boolean> {
  try {
    return await navigate(async () => {
      if (animate) await transition(change);
      else await change();
      await after?.();
    });
  } catch (e) {
    console.error(e);
    toast(errorMessage(e), "error");
    return false;
  }
}

const MAX_OPEN_TABS = 12;

function addOpenTab(id: string) {
  if (app.openTabs.includes(id)) return;
  const next = [...app.openTabs, id];
  if (next.length > MAX_OPEN_TABS) {
    const dropIdx = next.findIndex((t) => t !== id && t !== app.readId && t !== app.splitId);
    if (dropIdx >= 0) next.splice(dropIdx, 1);
    else next.shift();
  }
  app.openTabs = next;
}

function pruneDeletedTabs(deleted: string[]) {
  if (deleted.length === 0) return;
  const gone = new Set(deleted);
  if (app.splitId && gone.has(app.splitId)) app.splitId = null;
  if (app.openTabs.some((id) => gone.has(id))) {
    app.openTabs = app.openTabs.filter((id) => !gone.has(id));
  }
}

/** Open a page in the reader. */
export function openPage(id: string, opts?: { newTab?: boolean }): Promise<boolean> {
  return go(() => {
    app.reviewSession = false;
    app.proposalOpen = false;
    if (id === app.splitId) app.splitId = null;
    if (opts?.newTab || app.openTabs.length === 0 || !app.openTabs.includes(id)) {
      addOpenTab(id);
    }
    app.readId = id;
  });
}

/** Close an open reader tab; switches to a neighboring tab when closing the active one. */
export async function closeTab(id: string): Promise<boolean> {
  const apply = () => {
    if (id === app.splitId) app.splitId = null;
    const idx = app.openTabs.indexOf(id);
    const nextTabs = app.openTabs.filter((tabId) => tabId !== id);
    app.openTabs = nextTabs;
    if (app.readId === id) {
      const neighbor =
        nextTabs.length > 0
          ? nextTabs[Math.min(idx >= 0 ? idx : nextTabs.length - 1, nextTabs.length - 1)]
          : null;
      app.readId = neighbor;
      app.reviewSession = false;
      app.proposalOpen = false;
      if (neighbor && neighbor === app.splitId) app.splitId = null;
    }
  };
  if (app.readId === id) return go(apply);
  apply();
  return true;
}

/** Open a page side-by-side in the secondary split pane. */
export async function openSplit(id: string): Promise<boolean> {
  if (app.reviewSession || !id) return false;
  if (!app.readId) return openPage(id);
  if (id === app.readId) return false;
  app.splitId = id;
  return true;
}

/** Close the secondary split pane. */
export function closeSplit(): void {
  app.splitId = null;
}

/** Swap the primary and secondary split panes. */
export function swapSplit(): void {
  if (!app.readId || !app.splitId) return;
  const prevRead = app.readId;
  const prevSplit = app.splitId;
  app.readId = prevSplit;
  app.splitId = prevRead;
  addOpenTab(prevSplit);
}

/** Cycle to the next (+1) or previous (-1) open reader tab. */
export function cycleTab(delta: 1 | -1): void {
  if (!app.readId || app.openTabs.length <= 1) return;
  const idx = app.openTabs.indexOf(app.readId);
  const nextIdx = idx < 0 ? 0 : (idx + delta + app.openTabs.length) % app.openTabs.length;
  const nextId = app.openTabs[nextIdx];
  if (nextId && nextId !== app.readId) void openPage(nextId);
}

/** Show a top-level view (leaves the reader). */
/** Open Settings on one tab. */
/** Where the AI panel opens: its list of actions, organizing, or asking the vault. */
export type AiStart = "home" | "organize" | "ask";

/** Open the one AI panel; what it offers follows the page or view shown. */
export function openAi(start: AiStart = "home") {
  if (!app.config?.vaultPath) return;
  app.paletteOpen = false;
  app.ai = start;
}

export function openSettings(tab: SettingsTab): Promise<boolean> {
  app.settingsTab = tab;
  return goView("settings");
}

export function goView(view: View): Promise<boolean> {
  return go(() => {
    app.reviewSession = false;
    app.readId = null;
    app.splitId = null;
    app.view = view;
  });
}

/** The whole library: no filters, no search. */
export function goAll(): Promise<boolean> {
  let hadSearch = false;
  return go(
    () => {
      hadSearch = app.search !== "";
      app.reviewSession = false;
      app.readId = null;
      app.splitId = null;
      app.view = "list";
      clearFilters();
      app.search = "";
    },
    () => (hadSearch ? searchLibrary() : Promise.resolve()),
  );
}

/** Open `pageId` as part of reading path `pathId` (the reader shows previous/next). */
export async function openInPath(pathId: string, pageId: string): Promise<boolean> {
  const opened = await openPage(pageId);
  if (opened) app.pathId = pathId;
  return opened;
}

/**
 * What the plant dialog opens with. Without `pathId` it plants a new path,
 * starting from `pages` (in order) when given; with `pathId` it edits that
 * path's name and pages.
 */
export interface PlantRequest {
  pathId?: string;
  pages?: string[];
}

/** Open the dialog that plants a new reading path or tends an existing one. */
export function openPlantPath(request: PlantRequest = {}) {
  if (!app.config?.vaultPath) return;
  app.paletteOpen = false;
  app.plant = request;
}

/** Show a reading path: its tree and its pages in order. */
export function openPathView(pathId: string): Promise<boolean> {
  return go(() => {
    app.reviewSession = false;
    app.readId = null;
    app.splitId = null;
    app.pathView = pathId;
    app.view = "path";
  });
}

/** Reload how far each reading path has been read (after a page was opened). */
export async function refreshPathProgress(): Promise<void> {
  try {
    app.pathProgress = await api.pathProgress();
  } catch (e) {
    console.error(e);
  }
}

/** Run a reading-path change and adopt the result; errors are toasted. */
async function changePath(run: () => Promise<ReadingPath>): Promise<ReadingPath | null> {
  try {
    const path = await run();
    const i = app.paths.findIndex((p) => p.id === path.id);
    if (i >= 0) app.paths[i] = path;
    else app.paths = [...app.paths, path];
    return path;
  } catch (e) {
    toast(`${t("paths.failed")}: ${errorMessage(e)}`, "error");
    return null;
  }
}

export function createPath(name: string, pages: string[] = [], description = "") {
  return changePath(() => api.createPath(name, pages, description));
}

/** Rename, re-describe or reorder an existing path (the full page list, in order). */
export function savePath(
  id: string,
  patch: { name?: string; pages?: string[]; description?: string },
) {
  return changePath(() => api.updatePath(id, patch));
}

export function renamePath(id: string, name: string) {
  return changePath(() => api.updatePath(id, { name }));
}

/** Move a page one step earlier (-1) or later (+1) in a path. */
export function movePageInPath(id: string, pageId: string, dir: -1 | 1) {
  const path = app.paths.find((p) => p.id === id);
  if (!path) return Promise.resolve(null);
  const pages = [...path.pages];
  const i = pages.indexOf(pageId);
  const j = i + dir;
  if (i < 0 || j < 0 || j >= pages.length) return Promise.resolve(path);
  [pages[i], pages[j]] = [pages[j], pages[i]];
  return changePath(() => api.updatePath(id, { pages }));
}

export function setPageInPath(id: string, pageId: string, inPath: boolean) {
  return changePath(() => (inPath ? api.addToPath(id, pageId) : api.removeFromPath(id, pageId)));
}

export async function deletePath(id: string): Promise<boolean> {
  const path = app.paths.find((p) => p.id === id);
  const ok = await confirmAction({
    title: t("paths.deleteTitle"),
    message: t("paths.deleteMessage", { name: path?.name ?? id }),
    confirmLabel: t("paths.delete"),
    danger: true,
  });
  if (!ok) return false;
  try {
    await api.deletePath(id);
    app.paths = app.paths.filter((p) => p.id !== id);
    if (app.pathId === id) app.pathId = null;
    return true;
  } catch (e) {
    toast(`${t("paths.failed")}: ${errorMessage(e)}`, "error");
    return false;
  }
}

/** Show the library searched for `query` (a saved search, filters included). */
export function runSearch(query: string): Promise<boolean> {
  return go(
    () => {
      app.reviewSession = false;
      app.readId = null;
      app.splitId = null;
      app.view = "list";
      clearFilters();
      app.search = query;
    },
    () => searchLibrary(),
  );
}

/** Save the search `query` under `name`; errors are toasted. */
export async function saveSearch(name: string, query: string): Promise<boolean> {
  try {
    app.savedSearches = await api.saveSearch(name, query);
    toast(t("search.saved", { name: name.trim() }), "success");
    return true;
  } catch (e) {
    toast(`${t("search.saveFailed")}: ${errorMessage(e)}`, "error");
    return false;
  }
}

export async function deleteSavedSearch(name: string) {
  try {
    app.savedSearches = await api.deleteSearch(name);
  } catch (e) {
    toast(`${t("search.deleteFailed")}: ${errorMessage(e)}`, "error");
  }
}

/** The list filtered to a folder and its subfolders. */
export function showFolder(path: string): Promise<boolean> {
  return go(() => {
    app.reviewSession = false;
    app.readId = null;
    app.splitId = null;
    app.view = "list";
    app.tagFilter = null;
    app.folderFilter = path;
  });
}

/** The list filtered to a tag. */
export function showTag(tag: string): Promise<boolean> {
  return go(() => {
    app.reviewSession = false;
    app.readId = null;
    app.splitId = null;
    app.view = "list";
    app.folderFilter = null;
    app.tagFilter = tag;
  });
}

/** Ask the sidebar to start creating a page or folder under `parent` ("" = root). */
export function requestCreate(kind: "page" | "folder", parent = "") {
  openSidebar();
  app.createRequest = { kind, parent };
}

/* ------------------------------------------------------------ review session */

/** Pages the user skipped in the running session; they stay due but are not offered again. */
const sessionSkipped = new Set<string>();

/** A vitality reading as it was at one moment: enough to redraw a leaf. */
export type VitalitySnapshot = Pick<PageMeta, "lastReview" | "nextReview" | "ext"> & { at: number };

/** One graded page: how it was doing before the grade and after it. */
export interface SessionEntry {
  id: string;
  title: string;
  grade: ReviewGrade;
  before: VitalityLevel;
  after: VitalityLevel;
  beforeSnapshot: VitalitySnapshot;
  afterSnapshot: VitalitySnapshot;
}

/** What the completion screen shows, frozen when the queue runs out. */
export interface SessionSummary {
  graded: number;
  skipped: number;
  counts: Record<ReviewGrade, number>;
  durationMs: number;
  entries: SessionEntry[];
  /** Pages whose vitality rose by at least one level (seeds are not plants yet). */
  recovered: SessionEntry[];
}

const emptyCounts = (): Record<ReviewGrade, number> => ({ again: 0, hard: 0, good: 0, easy: 0 });

/** Running session figures, read by the reader's HUD; `summary` is set once it ends. */
export const session = $state({
  startedAt: 0,
  /** Due pages when the session started; the denominator of the progress bar. */
  total: 0,
  graded: 0,
  skipped: 0,
  counts: emptyCounts(),
  entries: [] as SessionEntry[],
  summary: null as SessionSummary | null,
});

/** Health order: a later level is a healthier plant. Seeds have no rank. */
const HEALTH: Partial<Record<VitalityLevel, number>> = { wilting: 0, thirsty: 1, healthy: 2, thriving: 3 };

function snapshot(meta: PageMeta, at: number): VitalitySnapshot {
  return {
    lastReview: meta.lastReview,
    nextReview: meta.nextReview,
    ext: meta.ext?.review ? { review: meta.ext.review } : undefined,
    at,
  };
}

function resetSession() {
  sessionSkipped.clear();
  session.startedAt = Date.now();
  session.total = 0;
  session.graded = 0;
  session.skipped = 0;
  session.counts = emptyCounts();
  session.entries = [];
  session.summary = null;
}

/** Count one grade in the running session. `before` is the page as it was when opened. */
export function recordGrade(before: PageMeta, after: PageMeta, grade: ReviewGrade) {
  const at = Date.now();
  session.graded++;
  session.counts[grade]++;
  session.entries.push({
    id: after.id,
    title: after.title,
    grade,
    before: vitality(before, at).level,
    after: vitality(after, at).level,
    beforeSnapshot: snapshot(before, at),
    afterSnapshot: snapshot(after, at),
  });
}

function summarize(): SessionSummary {
  const recovered = session.entries.filter((e) => {
    const was = HEALTH[e.before];
    const now = HEALTH[e.after];
    return was != null && now != null && now > was;
  });
  return {
    graded: session.graded,
    skipped: session.skipped,
    counts: { ...session.counts },
    durationMs: Date.now() - session.startedAt,
    entries: [...session.entries],
    recovered,
  };
}

/** "4:07", or "1:04:07" past an hour: the session clock. */
export function fmtClock(ms: number): string {
  const total = Math.max(0, Math.floor(ms / 1000));
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = String(total % 60).padStart(2, "0");
  return h > 0 ? `${h}:${String(m).padStart(2, "0")}:${s}` : `${m}:${s}`;
}

/** A UTC `YYYY-MM-DD` day as a short locale date, without timezone drift. */
export function fmtDay(day: string): string {
  const [y, m, d] = day.split("-").map(Number);
  if (!y || !m || !d) return day;
  return dateFormat("utcDay", { month: "short", day: "numeric", timeZone: "UTC" }).format(Date.UTC(y, m - 1, d));
}

/** "Next: 3 pages tomorrow", from the 14-day forecast (UTC days); a plain note when nothing is scheduled. */
export function nextDueLine(stats: ReviewStats): string {
  const next = stats.upcoming.find((d) => d.count > 0);
  if (!next) return t("session.nextNone");
  const utcDay = (offsetDays: number) => new Date(Date.now() + offsetDays * 86_400_000).toISOString().slice(0, 10);
  if (next.day <= utcDay(0)) return t("session.nextToday", { count: next.count });
  if (next.day === utcDay(1)) return t("session.nextTomorrow", { count: next.count });
  return t("session.nextOn", { count: next.count, date: fmtDay(next.day) });
}

/** Open the first due page in the reader and keep advancing as pages are completed. */
export async function startReviewSession(): Promise<boolean> {
  let queue: PageMeta[];
  let dueTotal = 0;
  try {
    queue = await api.reviewToday();
    // The queue is capped by a setting; the statistics count every due page.
    if (queue.length > 0) dueTotal = await api.reviewStats().then((s) => s.dueTotal, () => 0);
  } catch (e) {
    console.error(e);
    toast(errorMessage(e), "error");
    return false;
  }
  const first = queue[0];
  if (!first) {
    toast(t("toast.reviewEmpty"));
    return false;
  }
  const ok = await go(() => {
    resetSession();
    session.total = Math.max(dueTotal, queue.length);
    app.splitId = null;
    app.reviewSession = true;
    app.readId = first.id;
  });
  return ok && app.reviewSession;
}

/**
 * Advance the session to the next due page. `skipId` is a page to leave due
 * but not offer again this session (skipping never touches its schedule). When
 * nothing is left the session ends: on the completion screen when pages were
 * graded, else on the review view. Resolves true when another page was opened.
 */
export async function nextReviewPage(skipId?: string): Promise<boolean> {
  let due: PageMeta[];
  try {
    due = await api.reviewToday();
  } catch (e) {
    console.error(e);
    toast(errorMessage(e), "error");
    return false;
  }
  const next = due.find((p) => p.id !== skipId && !sessionSkipped.has(p.id) && p.id !== app.readId);
  const ok = await go(
    () => {
      // Counted once the guards agreed, so a vetoed skip leaves the page in play.
      if (skipId && !sessionSkipped.has(skipId)) {
        sessionSkipped.add(skipId);
        session.skipped++;
      }
      if (next) {
        app.splitId = null;
        app.reviewSession = true;
        app.readId = next.id;
        return;
      }
      app.splitId = null;
      app.reviewSession = false;
      app.readId = null;
      app.view = "review";
      if (session.graded > 0) {
        session.summary = summarize();
      } else {
        toast(t("toast.reviewSessionDone"), "success");
      }
      void refreshAll();
    },
    undefined,
    // Hopping between pages animates itself (the reader slides content out and
    // in); only the end of the session gets the shell's view transition.
    { animate: !next },
  );
  return ok && app.reviewSession;
}

/* ------------------------------------------------------------- page actions */

function titleOf(id: string): string {
  const meta = app.library.find((p) => p.id === id);
  return meta?.title || t("common.untitled");
}

/** First failure as "Title: reason", with a count of the rest. */
function failureDetail(errors: BulkError[]): string {
  const first = errors[0];
  if (!first) return "";
  const rest = errors.length > 1 ? ` (+${errors.length - 1})` : "";
  return `${titleOf(first.id)}: ${first.error}${rest}`;
}

/**
 * Choose a destination folder, then move `ids` there (null = vault root).
 * Resolves to the bulk result, or null when cancelled or the call failed
 * (toasted). Per-page failures are reported and listed in `errors`.
 */
export async function movePages(ids: string[]): Promise<BulkUpdateResult | null> {
  if (ids.length === 0) return null;
  const folders = new Set(ids.map((id) => app.library.find((p) => p.id === id)?.folder ?? null));
  const initial = folders.size === 1 ? [...folders][0] : undefined;
  const dest = await pickFolder({ title: t("folderPicker.move"), initial });
  if (dest === undefined) return null;
  try {
    const result = await api.bulkUpdate(ids, { folder: dest });
    const done = result.updated.length;
    if (result.errors.length > 0) {
      toast(
        t("toast.movePartial", { done, failed: result.errors.length, detail: failureDetail(result.errors) }),
        "error",
      );
    } else {
      toast(t("toast.moved", { count: done }), "success");
    }
    return result;
  } catch (e) {
    console.error(e);
    toast(t("toast.moveFailed", { detail: errorMessage(e) }), "error");
    return null;
  }
}

async function restoreTrashed(ids: string[]) {
  const restored: string[] = [];
  const errors: BulkError[] = [];
  for (const id of ids) {
    try {
      await api.restorePage(id);
      restored.push(id);
    } catch (e) {
      errors.push({ id, error: errorMessage(e) });
    }
  }
  if (restored.length > 0) toast(t("toast.restored", { count: restored.length }), "success");
  if (errors.length > 0) toast(t("toast.restoreFailed", { detail: failureDetail(errors) }), "error");
}

/**
 * Confirm, then move pages to the trash with an Undo toast. Resolves to the
 * ids actually trashed ([] when cancelled, vetoed or failed). Per-page
 * failures are reported. Closes the reader when its page was trashed.
 */
export async function deletePages(ids: string[]): Promise<string[]> {
  if (ids.length === 0) return [];
  const single = ids.length === 1 ? app.library.find((p) => p.id === ids[0]) : undefined;
  const confirmed = await confirmAction({
    title: t("confirm.trash.title", { count: ids.length }),
    message: t("confirm.trash.message"),
    confirmLabel: t("confirm.trash.confirm"),
    danger: true,
    subject: single
      ? { icon: "file-text", label: single.title || t("common.untitled"), meta: single.folder ?? t("confirm.vaultRoot") }
      : undefined,
  });
  if (!confirmed) return [];

  let trashed: string[] = [];
  const run = async () => {
    try {
      const result = await api.trashPages(ids);
      trashed = result.deleted;
      if (result.errors.length > 0) {
        toast(
          t("toast.trashPartial", { done: trashed.length, failed: result.errors.length, detail: failureDetail(result.errors) }),
          "error",
        );
      }
    } catch (e) {
      console.error(e);
      toast(t("toast.trashFailed", { detail: errorMessage(e) }), "error");
      return;
    }
    pruneDeletedTabs(trashed);
    if (app.readId && trashed.includes(app.readId)) {
      app.readId = null;
      app.reviewSession = false;
    }
  };
  // Trashing the open page leaves the reader, so unsaved edits get their say first.
  if (app.readId && ids.includes(app.readId)) {
    if (!(await go(run))) return [];
  } else {
    await run();
  }

  if (trashed.length > 0) {
    const restorable = [...trashed];
    const message = t("toast.trashed", { count: trashed.length });
    toast(message, "success", 8000, {
      label: t("toast.undo"),
      run: () => void restoreTrashed(restorable),
    });
  }
  return trashed;
}

/** Copy a page (new id, title "… (copy)"). Resolves to the copy, or null on failure (toasted). */
export async function duplicatePage(id: string): Promise<PageMeta | null> {
  try {
    const copy = await api.duplicatePage(id);
    toast(t("toast.duplicated", { title: copy.title || t("common.untitled") }), "success");
    return copy;
  } catch (e) {
    console.error(e);
    toast(t("toast.duplicateFailed", { detail: errorMessage(e) }), "error");
    return null;
  }
}
