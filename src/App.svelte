<script lang="ts">
  import { onMount, tick } from "svelte";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { listen } from "@tauri-apps/api/event";
  import { invoke } from "@tauri-apps/api/core";
  import { app, applyVaultEvent, pendingFiles, initApp, clearFilters, toggleSidebar, goView, openPage, closeTab, cycleTab, reloadPages, toast, errorMessage, openAi, openPlantPath } from "./lib/state.svelte";
  import {
    loadGraphView, loadSettingsView, loadTrashView, loadPathView, loadAiPanel,
    loadImportDialog, loadAiImportDialog, loadHealthDialog, loadPlantPathDialog,
  } from "./lib/lazy";
  import { isTypingTarget } from "./lib/typing";
  import { navigate } from "./lib/navigation.svelte";
  import { folderPickerState } from "./lib/folder-picker.svelte";
  import { api } from "./lib/api";
  import FolderPicker from "./components/FolderPicker.svelte";
  import Sidebar from "./components/Sidebar.svelte";
  import PageList from "./components/PageList.svelte";
  import ReviewView from "./components/ReviewView.svelte";
  import TodayView from "./components/TodayView.svelte";
  import ReadView from "./components/ReadView.svelte";
  import ReaderTabs from "./components/ReaderTabs.svelte";
  import LookDialog from "./components/LookDialog.svelte";
  import Thumbnailer from "./components/Thumbnailer.svelte";
  import Onboarding from "./components/Onboarding.svelte";
  import CommandPalette from "./components/CommandPalette.svelte";
  import TitleBar from "./components/TitleBar.svelte";
  import Toasts from "./components/Toasts.svelte";
  import ConfirmDialog from "./components/ConfirmDialog.svelte";
  import ShortcutsDialog from "./components/ShortcutsDialog.svelte";
  import { confirmState } from "./lib/confirm.svelte";
  import Icon from "./lib/Icon.svelte";
  import Logo from "./lib/Logo.svelte";
  import { rafThrottle, reducedMotion } from "./lib/motion";
  import type { ShortcutContext } from "./lib/shortcuts";
  import type { CaptureOffer } from "./lib/types";
  import type { VaultEvent } from "./lib/vault-events";
  import { t } from "./lib/i18n.svelte";

  let highlightsViewPromise: Promise<typeof import("./components/HighlightsView.svelte").default> | null = null;
  function loadHighlightsView() {
    highlightsViewPromise ??= import("./components/HighlightsView.svelte")
      .then((m) => m.default)
      .catch((e) => {
        highlightsViewPromise = null;
        throw e;
      });
    return highlightsViewPromise;
  }

  let dragging = $state(false);
  let veilEl: HTMLElement | undefined = $state();
  let dragTimer: ReturnType<typeof setTimeout> | undefined;
  let retrying = $state(false);
  let shortcutsOpen = $state(false);

  const shortcutContext: ShortcutContext = $derived(
    app.readId ? "reader" : app.view === "review" ? "review" : app.view === "list" ? "list" : "global",
  );

  function hasFiles(e: DragEvent): boolean {
    return !!e.dataTransfer && Array.from(e.dataTransfer.types).includes("Files");
  }

  // The specimen card leans toward the pointer; updated at most once per frame.
  const tilt = rafThrottle((x: number, y: number) => {
    if (!veilEl) return;
    const nx = (x / window.innerWidth - 0.5) * 2;
    const ny = (y / window.innerHeight - 0.5) * 2;
    veilEl.style.setProperty("--ry", `${(nx * 6).toFixed(2)}deg`);
    veilEl.style.setProperty("--rx", `${(-ny * 5).toFixed(2)}deg`);
    veilEl.style.setProperty("--tx", `${(nx * 10).toFixed(1)}px`);
    veilEl.style.setProperty("--ty", `${(ny * 8).toFixed(1)}px`);
  });

  function onDragOver(e: DragEvent) {
    if (!hasFiles(e)) return;
    e.preventDefault();
    if (app.config?.vaultPath) dragging = true;
    if (!reducedMotion()) tilt(e.clientX, e.clientY);
    clearTimeout(dragTimer);
    dragTimer = setTimeout(() => (dragging = false), 180);
  }

  function onDrop(e: DragEvent) {
    if (!hasFiles(e)) return;
    e.preventDefault();
    clearTimeout(dragTimer);
    dragging = false;
    // The open import dialog stages its own drops for review.
    if (app.importOpen) return;
    const files = Array.from(e.dataTransfer?.files ?? []).filter((f) =>
      /\.html?$/i.test(f.name),
    );
    if (files.length === 0) return;
    pendingFiles.files = files;
    pendingFiles.folder = undefined;
    pendingFiles.allowCdn = undefined;
    app.importOpen = true;
  }

  function onKeydown(e: KeyboardEvent) {
    // A confirmation or folder chooser owns the keyboard until it settles.
    if (confirmState.pending || folderPickerState.pending) return;
    // The shortcuts reference is modal: it owns every key until it closes.
    if (shortcutsOpen) return;
    const mod = e.metaKey || e.ctrlKey;

    // Command palette — works even while typing.
    if (mod && e.key.toLowerCase() === "k" && app.config?.vaultPath) {
      e.preventDefault();
      app.paletteOpen = !app.paletteOpen;
      return;
    }
    if (mod && e.key.toLowerCase() === "b" && app.config?.vaultPath && !app.importOpen && !app.paletteOpen) {
      e.preventDefault();
      toggleSidebar();
      return;
    }
    if (mod && e.key === "," && app.config?.vaultPath && !app.importOpen && !app.paletteOpen) {
      e.preventDefault();
      void goView("settings");
      return;
    }
    // Everything AI lives in one panel; it closes itself on the same keys.
    if (mod && e.key.toLowerCase() === "j" && app.config?.vaultPath && !document.querySelector('[aria-modal="true"]')) {
      e.preventDefault();
      openAi();
      return;
    }
    if (
      mod &&
      !e.shiftKey &&
      !e.altKey &&
      e.key.toLowerCase() === "w" &&
      app.readId &&
      !app.reviewSession &&
      app.openTabs.length > 1 &&
      !app.importOpen &&
      !app.paletteOpen &&
      !document.querySelector('[aria-modal="true"]') &&
      !isTypingTarget(e.target)
    ) {
      e.preventDefault();
      void closeTab(app.readId);
      return;
    }
    if (
      e.ctrlKey &&
      !e.metaKey &&
      !e.altKey &&
      e.key === "Tab" &&
      app.readId &&
      !app.reviewSession &&
      app.openTabs.length > 1 &&
      !app.importOpen &&
      !app.paletteOpen &&
      !document.querySelector('[aria-modal="true"]')
    ) {
      e.preventDefault();
      cycleTab(e.shiftKey ? -1 : 1);
      return;
    }


    if (e.key === "Escape") {
      if (app.paletteOpen) {
        // Topmost modal consumes Escape so the dialog beneath keeps its draft.
        e.preventDefault();
        app.paletteOpen = false;
        return;
      }
      if (app.importOpen) return; // handled by the dialog
      if (app.readId) {
        // Leaving a field keeps the inspector draft; a second Escape closes.
        if (isTypingTarget(e.target)) {
          (e.target as HTMLElement).blur();
          return;
        }
        void goView(app.view);
        return;
      }
      if (app.view === "settings" || app.view === "trash") {
        if (!e.defaultPrevented) void goView("list");
        return;
      }
      if (app.folderFilter || app.tagFilter) {
        clearFilters();
        return;
      }
      return;
    }

    if (isTypingTarget(e.target) || e.defaultPrevented || e.repeat) return;
    // Single-key shortcuts never act behind an open dialog.
    if (document.querySelector('[aria-modal="true"]')) return;

    if (e.key === "?" && !mod && app.config?.vaultPath && !app.importOpen && !app.paletteOpen) {
      e.preventDefault();
      shortcutsOpen = true;
      return;
    }

    if (e.key === "/" && !mod && !e.altKey) {
      const input = document.getElementById("page-search") as HTMLInputElement | null;
      if (input) {
        e.preventDefault();
        input.focus();
        input.select();
      }
      return;
    }

    // P plants a reading path from anywhere but the reader (whose keys are its own),
    // and never under an open menu, which may use letters for type-ahead.
    if (e.key.toLowerCase() === "p" && !mod && !e.altKey && !e.shiftKey) {
      if (app.readId || app.importOpen || app.paletteOpen || app.ai || app.plant) return;
      if (document.querySelector('[role="menu"]')) return;
      e.preventDefault();
      openPlantPath();
      return;
    }

    if (e.key.toLowerCase() === "i" && !mod && !e.altKey && !e.shiftKey) {
      if (app.readId) {
        app.inspectorOpen = !app.inspectorOpen;
      } else if (!app.importOpen && !app.paletteOpen) {
        app.importOpen = true;
      }
    }
  }

  // When a view change or a closing modal leaves focus on a removed element,
  // hand it to a stable control instead of dropping it on <body>.
  let focusSeen = false;
  $effect(() => {
    app.readId;
    app.view;
    app.importOpen;
    app.paletteOpen;
    app.ai;
    app.aiImportOpen;
    app.healthOpen;
    app.lookEdit;
    app.plant;
    shortcutsOpen;
    if (!focusSeen) {
      focusSeen = true;
      return;
    }
    void tick().then(() => {
      if (
        app.importOpen ||
        app.paletteOpen ||
        app.ai ||
        app.aiImportOpen ||
        app.healthOpen ||
        app.lookEdit ||
        app.plant ||
        shortcutsOpen
      )
        return;
      const a = document.activeElement;
      if (a && a !== document.body && a.isConnected && !a.closest("[inert]")) return;
      // Stay in the view that was opened: falling back to the sidebar put the
      // focus ring on "All pages" while another view was shown.
      document
        .querySelector<HTMLElement>(app.readId ? ".main .bar button" : ".main #page-search, .main button")
        ?.focus();
    });
  });

  // Deep links (`herbarium-app://`): the backend emits `deep-link` with
  // {kind:"open", id} or {kind:"review"}. Live links arrive while the window
  // runs; links the app was launched with are drained on mount. Both wait for
  // the vault to finish loading and go through the existing leave guards.
  interface DeepLinkPayload {
    kind: "open" | "review";
    id?: string;
  }

  const deepLinkQueue: DeepLinkPayload[] = [];
  let deepLinksReady = false;
  let deepLinkDraining = false;

  async function handleDeepLink(link: DeepLinkPayload) {
    if (!app.config?.vaultPath) return;
    if (link.kind === "review") {
      await goView("review");
      return;
    }
    const id = link.id;
    if (!id) return;
    const known = () =>
      app.library.some((p) => p.id === id) || app.pages.some((p) => p.id === id);
    // The page may have just been added on disk by `herbarium add`.
    if (!known()) await reloadPages(true);
    if (known()) await openPage(id);
    else toast(t("deepLink.notFound"), "error");
  }

  async function drainDeepLinks() {
    if (!deepLinksReady || deepLinkDraining) return;
    deepLinkDraining = true;
    try {
      while (deepLinkQueue.length > 0) await handleDeepLink(deepLinkQueue.shift()!);
    } finally {
      deepLinkDraining = false;
    }
  }

  function queueDeepLink(link: DeepLinkPayload) {
    deepLinkQueue.push(link);
    void drainDeepLinks();
  }

  // Only act once the library is loaded; anything queued before then is kept.
  $effect(() => {
    if (app.initialized && !deepLinksReady) {
      deepLinksReady = true;
      void drainDeepLinks();
    }
  });

  // Native close and tray quit both use the same serialized leave guards as
  // navigation. The backend never hides the window ahead of a draft prompt.
  let closing = false;
  let lastTrayNav = 0;

  onMount(() => {
    const win = getCurrentWindow();
    const unlisten: Array<() => void> = [];
    let disposed = false;
    const keep = (p: Promise<() => void>) =>
      void p.then((fn) => (disposed ? fn() : unlisten.push(fn))).catch((e) => console.error(e));

    async function requestClose(quit: boolean) {
      if (closing) return;
      closing = true;
      try {
        if (!(await win.isVisible())) {
          await win.show();
          await win.setFocus();
        }
        await navigate(async () => {
          if (quit || !(app.config?.closeToTray ?? true)) await api.quitApp();
          else await win.hide();
        });
      } catch (e) {
        console.error(e);
        toast(errorMessage(e), "error");
      } finally {
        closing = false;
      }
    }

    keep(win.onCloseRequested((event) => {
      event.preventDefault();
      void requestClose(false);
    }));
    keep(listen("quit-requested", () => void requestClose(true)));

    // Tray menu "Review today". The backend emits it on the window and the app, so de-duplicate.
    keep(
      listen<string>("navigate", (event) => {
        if (event.payload !== "review" || !app.config?.vaultPath) return;
        const now = Date.now();
        if (now - lastTrayNav < 500) return;
        lastTrayNav = now;
        void goView("review");
      }),
    );

    // Quick capture: pages saved from outside the window, and offers from
    // the Downloads and clipboard watchers.
    keep(listen("vault-changed", () => void reloadPages(true)));
    // Changes this process made, pushed by the backend: patch the lists in place.
    keep(listen<VaultEvent>("vault-event", (event) => applyVaultEvent(event.payload)));
    keep(
      listen<CaptureOffer>("download-offer", (event) => {
        const offer = event.payload;
        if (!offer.path || !app.config?.vaultPath) return;
        toast(t("capture.downloadOffer", { name: offer.name ?? offer.title }), "info", 15000, {
          label: t("capture.save"),
          run: () =>
            void api
              .saveDownload(offer.path!)
              .then((title) => toast(t("capture.saved", { title }), "success"))
              .catch((e) => toast(`${t("capture.failed")}: ${errorMessage(e)}`, "error")),
        });
      }),
    );
    keep(
      listen<CaptureOffer>("clipboard-offer", (event) => {
        if (!app.config?.vaultPath) return;
        toast(t("capture.clipboardOffer", { title: event.payload.title }), "info", 15000, {
          label: t("capture.save"),
          run: () =>
            void api
              .saveClipboardPage()
              .then((title) => toast(t("capture.saved", { title }), "success"))
              .catch((e) => toast(`${t("capture.failed")}: ${errorMessage(e)}`, "error")),
        });
      }),
    );

    // Deep links from the backend, and any the app was launched with (the
    // matching event fired before this listener existed, so ask for them).
    keep(listen<DeepLinkPayload>("deep-link", (event) => queueDeepLink(event.payload)));
    // A page following a link to another page. Only the page open in the
    // reader may: the hidden frame that draws previews runs pages too, and
    // one that redirects on load would otherwise switch pages out of nowhere.
    keep(
      listen<DeepLinkPayload>("page-link", (event) => {
        if (app.readId) queueDeepLink(event.payload);
      }),
    );
    void invoke<DeepLinkPayload[]>("take_deep_links")
      .then((links) => {
        if (disposed) return;
        for (const link of links) queueDeepLink(link);
      })
      .catch((e) => console.error(e));

    return () => {
      disposed = true;
      unlisten.forEach((fn) => fn());
    };
  });

  async function retry() {
    retrying = true;
    await initApp();
    retrying = false;
  }
</script>

<svelte:window
  ondragover={onDragOver}
  ondrop={onDrop}
  onkeydown={onKeydown}
  ondragend={() => (dragging = false)}
/>

<div
  class="window"
  inert={app.importOpen || app.paletteOpen || !!app.ai || app.aiImportOpen || app.healthOpen || !!app.lookEdit || shortcutsOpen || !!confirmState.pending || !!folderPickerState.pending || !!app.plant}
>
<TitleBar />
<div class="content">
{#if !app.initialized}
  <div class="boot">
    <div class="boot-mark"><Logo size={56} animate /></div>
    <span class="spinner"></span>
    <p>{t("boot.opening")}</p>
  </div>
{:else if app.initError}
  <div class="boot boot-error">
    <div class="boot-mark"><Logo size={56} animate /></div>
    <h1 class="display">{t("boot.failed")}</h1>
    <p class="error-text">{app.initError}</p>
    <button class="btn btn-primary" onclick={retry} disabled={retrying}>
      {retrying ? t("boot.retrying") : t("boot.retry")}
    </button>
  </div>
{:else if !app.config?.vaultPath}
  <Onboarding />
{:else}
  <div class="shell" class:collapsed={!app.sidebarOpen || (app.focusMode && !!app.readId)}>
    {#if app.sidebarOpen && !(app.focusMode && app.readId)}<Sidebar />{/if}
    <main class="main">
      {#if app.readId}
        <div class="reader-shell">
          {#if !app.reviewSession && !app.focusMode && (app.openTabs.length > 1 || app.splitId)}
            <ReaderTabs />
          {/if}
          {#if app.splitId && !app.reviewSession}
            <div class="reader-split">
              <div class="split-pane">
                {#key app.readId}
                  <ReadView id={app.readId} />
                {/key}
              </div>
              <div class="split-pane secondary">
                {#key app.splitId}
                  <ReadView id={app.splitId} secondary />
                {/key}
              </div>
            </div>
          {:else}
            {#key app.readId}
              <ReadView id={app.readId} />
            {/key}
          {/if}
        </div>
      {:else if app.view === "today"}
        <TodayView />
      {:else if app.view === "graph"}
        {#await loadGraphView() then View}<View />{/await}
      {:else if app.view === "highlights"}
        {#await loadHighlightsView() then View}<View />{/await}
      {:else if app.view === "review"}
        <ReviewView />
      {:else if app.view === "settings"}
        {#await loadSettingsView() then View}<View />{/await}
      {:else if app.view === "trash"}
        {#await loadTrashView() then View}<View />{/await}
      {:else if app.view === "path"}
        {#key app.pathView}
          {#await loadPathView() then View}<View />{/await}
        {/key}
      {:else}
        <PageList />
      {/if}
    </main>
  </div>
{/if}

</div>
</div>

{#if app.config?.vaultPath && app.initialized}
  <Thumbnailer />
{/if}
{#if app.healthOpen}
  <div inert={app.paletteOpen || shortcutsOpen || !!confirmState.pending || !!folderPickerState.pending}>
    {#await loadHealthDialog() then Dialog}<Dialog />{/await}
  </div>
{/if}
{#if app.lookEdit}
  <div inert={app.paletteOpen || shortcutsOpen || !!confirmState.pending || !!folderPickerState.pending}>
    {#key app.lookEdit}
      <LookDialog />
    {/key}
  </div>
{/if}
{#if app.ai}
  <div inert={app.paletteOpen || shortcutsOpen || !!confirmState.pending}>
    {#await loadAiPanel() then Panel}<Panel start={app.ai} />{/await}
  </div>
{/if}
{#if app.aiImportOpen}
  <div inert={app.paletteOpen || shortcutsOpen || !!confirmState.pending || !!folderPickerState.pending}>
    {#await loadAiImportDialog() then Dialog}<Dialog />{/await}
  </div>
{/if}
{#if app.importOpen}
  <div inert={app.paletteOpen || shortcutsOpen || !!confirmState.pending || !!folderPickerState.pending}>
    {#await loadImportDialog() then Dialog}<Dialog />{/await}
  </div>
{/if}

{#if app.plant}
  <div inert={app.paletteOpen || shortcutsOpen || !!confirmState.pending || !!folderPickerState.pending}>
    {#await loadPlantPathDialog() then Dialog}<Dialog />{/await}
  </div>
{/if}

{#if app.paletteOpen}
  <div inert={shortcutsOpen || !!confirmState.pending || !!folderPickerState.pending}>
    <CommandPalette />
  </div>
{/if}

{#if folderPickerState.pending}
  <div inert={shortcutsOpen || !!confirmState.pending}>
    <FolderPicker options={folderPickerState.pending} />
  </div>
{/if}

{#if confirmState.pending}
  <ConfirmDialog options={confirmState.pending} />
{/if}

{#if shortcutsOpen}
  <ShortcutsDialog context={shortcutContext} onclose={() => (shortcutsOpen = false)} />
{/if}

{#if dragging}
  <div class="drag-veil" aria-hidden="true" bind:this={veilEl}>
    <div class="drag-sheet"></div>
    <div class="drag-stage">
      <div class="drag-card">
        <span class="drag-leaf"><Icon name="leaf" size={22} /></span>
        <strong>{t("drag.title")}</strong>
        <span class="drag-sub">{t("drag.sub")}</span>
        <span class="drag-hint">{t("drag.hint")}</span>
      </div>
    </div>
  </div>
{/if}

<Toasts />

<style>
  .window {
    height: 100%;
    display: flex;
    flex-direction: column;
  }
  .content {
    flex: 1;
    min-height: 0;
    /* Never let a tall child push the view past the window's bottom edge. */
    overflow: hidden;
  }
  .boot {
    height: 100%;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 14px;
    color: var(--muted);
    animation: fade-in var(--t-slow) var(--ease-out);
    padding: 32px;
    text-align: center;
    font-size: var(--fs-sm);
  }
  .boot-mark {
    margin-bottom: 4px;
  }
  .boot-error h1 {
    font-size: var(--fs-3xl);
  }
  .error-text {
    max-width: 460px;
    font-size: var(--fs-sm);
    color: var(--danger);
    background: var(--danger-soft);
    border-radius: var(--radius-sm);
    padding: 10px 14px;
    overflow-wrap: anywhere;
  }

  .shell {
    display: grid;
    grid-template-columns: var(--sidebar-w) minmax(0, 1fr);
    /* One row pinned to the window height: without it the row grows to the
       sidebar's full content (a long file tree), and the bottom of the
       page view is cropped off-screen. */
    grid-template-rows: minmax(0, 1fr);
    height: 100%;
  }
  .shell.collapsed {
    grid-template-columns: minmax(0, 1fr);
  }
  .main {
    display: flex;
    flex-direction: column;
    min-width: 0;
    overflow: hidden;
    background-color: var(--bg);
    /* A single warm light spot so the canvas never reads as flat. */
    background-image: radial-gradient(
      ellipse 60% 40% at 70% 0%,
      var(--glow),
      transparent 70%
    );
  }
  .reader-shell {
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }
  .reader-split {
    flex: 1;
    min-height: 0;
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
  }
  .split-pane {
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }
  .split-pane.secondary {
    border-left: 1px solid var(--border-strong);
  }

  .drag-veil {
    position: fixed;
    inset: 0;
    z-index: var(--z-overlay);
    display: grid;
    place-items: center;
    background: var(--scrim);
    pointer-events: none;
    animation: fade-in var(--t-fast) var(--ease-out);
  }
  /* A dashed sheet of paper laid over the window: drop anywhere on it. */
  .drag-sheet {
    position: absolute;
    inset: 14px;
    border: 1.5px dashed var(--border-hover);
    border-radius: var(--radius-lg);
    animation: sheet-in var(--t-enter) var(--ease-spring) backwards;
  }
  .drag-stage {
    animation: pop-in var(--t-enter) var(--ease-spring) backwards;
  }
  /* The "pressed specimen": a card that leans toward the pointer. */
  .drag-card {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
    padding: 30px 44px 26px;
    border-radius: var(--radius-lg);
    background: var(--surface);
    border: 1px solid var(--border-strong);
    box-shadow: var(--shadow);
    color: var(--text-soft);
    text-align: center;
    transform: perspective(900px) translate3d(var(--tx, 0px), var(--ty, 0px), 0)
      rotateX(var(--rx, 0deg)) rotateY(var(--ry, 0deg)) rotate(-1.2deg);
    transition: transform var(--t-fast) var(--ease-out);
    will-change: transform;
  }
  .drag-leaf {
    display: grid;
    place-items: center;
    width: 44px;
    height: 44px;
    margin-bottom: 6px;
    border-radius: var(--radius);
    background: var(--c-sage-soft);
    color: var(--leaf);
  }
  .drag-leaf :global(svg) {
    transform-origin: 50% 100%;
    animation: sway 2.6s var(--ease-in-out) infinite alternate;
  }
  .drag-card strong {
    font-family: var(--font-display);
    font-variation-settings: var(--font-display-settings);
    font-size-adjust: none;
    font-size: calc(var(--fs-xl) * var(--display-size-adjust));
    font-weight: var(--display-weight);
    letter-spacing: var(--display-tracking);
    line-height: var(--display-leading);
    color: var(--text);
  }
  .drag-sub {
    font-size: var(--fs-sm);
    color: var(--muted);
  }
  .drag-hint {
    margin-top: 8px;
    padding-top: 10px;
    border-top: 1px dashed var(--border-strong);
    font-family: var(--mono);
    font-variation-settings: var(--font-mono-settings);
    font-size: var(--fs-2xs);
    color: var(--muted);
  }

  @keyframes sheet-in {
    from {
      opacity: 0;
      transform: scale(0.985);
    }
  }
  @keyframes sway {
    from {
      transform: rotate(-4deg);
    }
    to {
      transform: rotate(4deg);
    }
  }

  @keyframes fade-in {
    from {
      opacity: 0;
    }
  }
  @keyframes pop-in {
    from {
      opacity: 0;
      transform: translateY(8px);
    }
  }
</style>
