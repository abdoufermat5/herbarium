<script lang="ts">
  import { onMount } from "svelte";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { t } from "../lib/i18n.svelte";
  import { app, openAi, toggleSidebar } from "../lib/state.svelte";
  import { modKey } from "../lib/format";
  import Icon from "../lib/Icon.svelte";

  const win = getCurrentWindow();
  let maximized = $state(false);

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
  {#if app.config?.vaultPath}
    <button
      class="ctl toggle"
      aria-label={app.sidebarOpen ? t("sidebar.hide") : t("sidebar.show")}
      aria-pressed={app.sidebarOpen}
      title="{app.sidebarOpen ? t('sidebar.hide') : t('sidebar.show')} ({modKey('B')})"
      onclick={toggleSidebar}
    >
      <svg width="14" height="14" viewBox="0 0 14 14" aria-hidden="true">
        <rect class="pane" x="1.5" y="2.5" width="4" height="9" rx="1" />
        <rect x="1.5" y="2.5" width="11" height="9" rx="1.5" />
        <path d="M5.5 2.5v9" />
      </svg>
    </button>
  {/if}
  <div class="spacer" data-tauri-drag-region></div>
  {#if app.config?.vaultPath && app.initialized && !app.initError}
    <!-- The one way into every AI feature, whatever the view. -->
    <button
      class="ask-ai"
      class:on={!!app.ai}
      aria-haspopup="dialog"
      aria-keyshortcuts={modKey("J").startsWith("⌘") ? "Meta+J" : "Control+J"}
      title={t("ai.panelHint")}
      onclick={() => openAi()}
    >
      <Icon name="sparkle" size={13} />
      <span>{t("ai.panel")}</span>
      <kbd>{modKey("J")}</kbd>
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
</header>

<style>
  .titlebar {
    flex: none;
    height: 34px;
    display: flex;
    align-items: center;
    justify-content: flex-start;
    background: var(--raised);
    border-bottom: 1px solid var(--border);
    user-select: none;
  }

  .spacer {
    flex: 1;
    height: 100%;
  }
  .toggle {
    width: 40px;
    height: 100%;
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
  .sep {
    flex: none;
    width: 1px;
    height: 14px;
    background: var(--border-strong);
    margin: 0 4px;
  }
  .controls {
    display: flex;
    height: 100%;
  }

  .ask-ai {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 24px;
    margin-right: 4px;
    padding: 0 5px 0 9px;
    border: 1px solid var(--border-strong);
    border-radius: 9999px;
    background: var(--surface);
    box-shadow: var(--shadow-sm);
    color: var(--text-soft);
    font-size: var(--fs-xs);
    font-weight: 500;
    transition:
      background var(--t-fast) var(--ease-out),
      border-color var(--t-fast) var(--ease-out),
      color var(--t-fast) var(--ease-out);
  }
  .ask-ai :global(svg) {
    color: var(--leaf);
  }
  .ask-ai:hover {
    border-color: var(--border-hover);
    color: var(--text);
  }
  .ask-ai.on {
    background: var(--leaf-soft);
    border-color: var(--leaf);
    color: var(--text);
  }
  .ask-ai kbd {
    padding: 1px 5px;
    border-radius: 9999px;
    background: var(--sunken);
    color: var(--muted);
    font-family: var(--mono);
    font-variation-settings: var(--font-mono-settings);
    font-size: var(--fs-2xs);
    line-height: 1.4;
  }
  .ask-ai.on kbd {
    background: var(--surface);
    color: var(--leaf);
  }

  .ctl {
    width: 44px;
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
    background: var(--sunken);
    color: var(--text);
  }

  .ctl.close:hover {
    background: var(--danger-fill);
    color: var(--on-danger);
  }
</style>
