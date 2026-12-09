<script lang="ts">
  import { onMount } from "svelte";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { t } from "../lib/i18n.svelte";
  import { app, openAi, toggleSidebar, toggleTheme } from "../lib/state.svelte";
  import { modKey, vaultName as nameOf } from "../lib/format";
  import Icon from "../lib/Icon.svelte";
  import Logo from "../lib/Logo.svelte";

  const win = getCurrentWindow();
  let maximized = $state(false);

  const ready = $derived(!!app.config?.vaultPath && app.initialized && !app.initError);
  const currentVaultName = $derived(nameOf(app.config?.vaultPath ?? "") || "Herbarium");

  async function sync() {
    maximized = await win.isMaximized();
  }

  onMount(() => {
    void sync();
    let unlisten: (() => void) | undefined;
    void win.onResized(sync).then((fn) => (unlisten = fn));
    return () => unlisten?.();
  });
</script>

<header class="titlebar" data-tauri-drag-region>
  <div class="left" data-tauri-drag-region>
    {#if app.config?.vaultPath}
      <button
        class="tb-btn toggle"
        aria-label={app.sidebarOpen ? t("sidebar.hide") : t("sidebar.show")}
        aria-pressed={app.sidebarOpen}
        title="{app.sidebarOpen ? t('sidebar.hide') : t('sidebar.show')} ({modKey('B')})"
        onclick={toggleSidebar}
      >
        <svg width="15" height="15" viewBox="0 0 16 16" aria-hidden="true">
          <rect class="pane" x="2" y="2.5" width="4.5" height="11" rx="1" />
          <rect x="2" y="2.5" width="12" height="11" rx="2" />
          <path d="M6.5 2.5v11" />
        </svg>
      </button>

      {#if !app.sidebarOpen || (app.focusMode && !!app.readId)}
        <div class="brand-chip" data-tauri-drag-region title={app.config.vaultPath}>
          <Logo size={17} />
          <span class="brand-title ellipsis">{currentVaultName}</span>
        </div>
      {/if}
    {:else}
      <div class="brand-chip" data-tauri-drag-region>
        <Logo size={17} />
        <span class="brand-title">Herbarium</span>
      </div>
    {/if}
  </div>

  <div class="drag-flank" data-tauri-drag-region></div>

  {#if ready}
    <button
      type="button"
      class="cmd-trigger"
      aria-haspopup="dialog"
      aria-label={t("palette.label")}
      title="{t('palette.label')} ({modKey('K')})"
      onclick={() => (app.paletteOpen = true)}
    >
      <span class="cmd-icon" aria-hidden="true"><Icon name="search" size={12} /></span>
      <span class="cmd-text ellipsis">{t("palette.placeholder")}</span>
      <kbd class="kbd cmd-kbd">{modKey("K")}</kbd>
    </button>
  {/if}

  <div class="drag-flank" data-tauri-drag-region></div>

  <div class="right" data-tauri-drag-region>
    {#if ready}
      <!-- The one way into every AI feature, whatever the view. -->
      <button
        type="button"
        class="ask-ai"
        class:on={!!app.ai}
        aria-haspopup="dialog"
        aria-keyshortcuts={modKey("J").startsWith("⌘") ? "Meta+J" : "Control+J"}
        title={t("ai.panelHint")}
        onclick={() => openAi()}
      >
        <span class="ai-spark" aria-hidden="true"><Icon name="sparkle" size={12} /></span>
        <span>{t("ai.panel")}</span>
        <kbd class="kbd ai-kbd">{modKey("J")}</kbd>
      </button>

      <button
        type="button"
        class="tb-btn theme-btn"
        aria-label={app.theme === "dark" ? t("prefs.themeLight") : t("prefs.themeDark")}
        title={app.theme === "dark" ? t("prefs.themeLight") : t("prefs.themeDark")}
        onclick={toggleTheme}
      >
        <Icon name={app.theme === "dark" ? "sun" : "moon"} size={14} />
      </button>

      <span class="sep" aria-hidden="true"></span>
    {:else}
      <button
        type="button"
        class="tb-btn theme-btn"
        aria-label={app.theme === "dark" ? t("prefs.themeLight") : t("prefs.themeDark")}
        title={app.theme === "dark" ? t("prefs.themeLight") : t("prefs.themeDark")}
        onclick={toggleTheme}
      >
        <Icon name={app.theme === "dark" ? "sun" : "moon"} size={14} />
      </button>
      <span class="sep" aria-hidden="true"></span>
    {/if}

    <div class="controls">
      <button class="ctl" aria-label={t("window.minimize")} onclick={() => win.minimize()}>
        <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true"><path d="M1.5 5h7" /></svg>
      </button>
      <button
        class="ctl"
        aria-label={maximized ? t("window.restore") : t("window.maximize")}
        onclick={() => win.toggleMaximize()}
      >
        {#if maximized}
          <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true">
            <path d="M3.5 3.5V1.5h5v5h-2M1.5 3.5h5v5h-5z" />
          </svg>
        {:else}
          <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true"><path d="M1.5 1.5h7v7h-7z" /></svg>
        {/if}
      </button>
      <button class="ctl close" aria-label={t("window.close")} onclick={() => win.close()}>
        <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true"><path d="M1.5 1.5l7 7M8.5 1.5l-7 7" /></svg>
      </button>
    </div>
  </div>
</header>

<style>
  .titlebar {
    flex: none;
    height: var(--titlebar-h);
    display: flex;
    align-items: center;
    background: var(--bg-shell);
    border-bottom: 1px solid var(--border);
    user-select: none;
    padding-left: 6px;
  }

  .left,
  .right {
    flex: none;
    display: flex;
    align-items: center;
    gap: 4px;
    height: 100%;
  }

  .drag-flank {
    flex: 1;
    min-width: 16px;
    height: 100%;
  }

  .tb-btn {
    display: grid;
    place-items: center;
    width: 28px;
    height: 28px;
    border-radius: var(--radius-sm);
    color: var(--muted);
    transition:
      background var(--t-fast) var(--ease-out),
      color var(--t-fast) var(--ease-out),
      border-color var(--t-fast) var(--ease-out);
  }
  .tb-btn:hover {
    background: var(--surface-hover);
    color: var(--text);
  }
  .tb-btn:focus-visible {
    outline: 1.5px solid var(--focus-ring);
    outline-offset: -1.5px;
  }

  .toggle svg {
    fill: none;
    stroke: currentColor;
    stroke-width: 1.3;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .toggle .pane {
    fill: transparent;
    stroke: none;
    transition:
      fill var(--t-fast) var(--ease-out),
      opacity var(--t-fast) var(--ease-out);
  }
  .toggle[aria-pressed="true"] {
    color: var(--text-soft);
  }
  .toggle[aria-pressed="true"] .pane {
    fill: currentColor;
    opacity: 0.22;
  }

  .brand-chip {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    padding: 0 8px 0 4px;
    max-width: 180px;
    color: var(--text-soft);
  }
  .brand-title {
    font-family: var(--font-display);
    font-variation-settings: var(--font-display-settings);
    font-size: var(--fs-xs);
    font-weight: 560;
    letter-spacing: -0.02em;
    color: var(--text);
  }

  /* Center global command trigger — understated flat monochrome */
  .cmd-trigger {
    flex: 0 1 340px;
    min-width: 180px;
    height: 25px;
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 0 4px 0 9px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--sunken);
    color: var(--muted);
    font-size: var(--fs-xs);
    transition:
      background var(--t-fast) var(--ease-out),
      border-color var(--t-fast) var(--ease-out),
      color var(--t-fast) var(--ease-out);
  }
  .cmd-trigger:hover {
    background: var(--surface-hover);
    border-color: var(--border-strong);
    color: var(--text-soft);
  }
  .cmd-trigger:focus-visible {
    outline: 1.5px solid var(--focus-ring);
    outline-offset: -1.5px;
  }
  .cmd-icon {
    flex: none;
    display: grid;
    place-items: center;
    color: var(--muted);
    transition: color var(--t-fast) var(--ease-out);
  }
  .cmd-trigger:hover .cmd-icon {
    color: var(--text-soft);
  }
  .cmd-text {
    flex: 1;
    min-width: 0;
    text-align: left;
  }
  .cmd-kbd {
    flex: none;
    height: 17px;
    min-width: 18px;
    padding: 0 4px;
    font-size: 10px;
    background: var(--surface);
    border-color: var(--border);
  }

  /* AI Command Trigger — flat neutral monochrome, quiet accent dot/icon only when active */
  .ask-ai {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 25px;
    padding: 0 4px 0 8px;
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
  .ai-spark {
    display: grid;
    place-items: center;
    color: var(--muted);
    transition: color var(--t-fast) var(--ease-out);
  }
  .ask-ai:hover {
    background: var(--surface-hover);
    border-color: var(--border-strong);
    color: var(--text);
  }
  .ask-ai:hover .ai-spark {
    color: var(--text-soft);
  }
  .ask-ai.on {
    background: var(--surface-active);
    border-color: var(--border-strong);
    color: var(--text);
  }
  .ask-ai.on .ai-spark {
    color: var(--accent);
  }
  .ai-kbd {
    height: 17px;
    min-width: 18px;
    padding: 0 4px;
    font-size: 10px;
    background: var(--sunken);
    border-color: var(--border);
  }
  .ask-ai.on .ai-kbd {
    background: var(--surface);
    border-color: var(--border-strong);
    color: var(--text-soft);
  }

  .sep {
    flex: none;
    width: 1px;
    height: 14px;
    background: var(--border);
    margin: 0 2px;
  }

  .controls {
    display: flex;
    height: 100%;
  }

  .ctl {
    width: 44px;
    height: 100%;
    display: grid;
    place-items: center;
    color: var(--muted);
    transition:
      background var(--t-fast) var(--ease-out),
      color var(--t-fast) var(--ease-out);
  }
  .ctl:focus-visible {
    outline-offset: -2px;
  }
  .ctl svg {
    fill: none;
    stroke: currentColor;
    stroke-width: 1.2;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .ctl:hover {
    background: var(--surface-hover);
    color: var(--text);
  }
  .ctl.close:hover {
    background: var(--danger-fill);
    color: var(--on-danger);
  }

  @media (max-width: 680px) {
    .cmd-trigger {
      min-width: 120px;
    }
    .ask-ai span:not(.ai-spark) {
      display: none;
    }
  }
</style>
