<script lang="ts">
  import { app, closeSplit, closeTab, openPage, openSplit, swapSplit } from "../lib/state.svelte";
  import { t } from "../lib/i18n.svelte";
  import type { PageMeta } from "../lib/types";
  import Icon from "../lib/Icon.svelte";
  import PageIcon from "./PageIcon.svelte";

  const pageById = $derived(new Map<string, PageMeta>(app.library.map((p) => [p.id, p])));

  function tabTitle(id: string): string {
    const known = pageById.get(id);
    if (known !== undefined) return known.title || t("common.untitled");
    return id;
  }

  function onAuxClick(e: MouseEvent, id: string) {
    if (e.button === 1) {
      e.preventDefault();
      void closeTab(id);
    }
  }

  function onMouseDown(e: MouseEvent) {
    // Prevent middle-click auto-scroll cursor on Linux/Windows.
    if (e.button === 1) e.preventDefault();
  }

  function splitWithRecent() {
    for (let i = app.openTabs.length - 1; i >= 0; i--) {
      const candidate = app.openTabs[i];
      if (candidate !== app.readId) {
        void openSplit(candidate);
        return;
      }
    }
  }
</script>

<div class="reader-tabs">
  <div class="tabs-scroll" role="tablist" aria-label={t("tabs.aria")}>
    {#each app.openTabs as id (id)}
      {@const active = id === app.readId}
      {@const isSplit = id === app.splitId}
      {@const meta = pageById.get(id)}
      {@const title = tabTitle(id)}
      <div class="tab" class:active class:split={isSplit}>
        <button
          type="button"
          class="tab-main"
          role="tab"
          aria-selected={active}
          {title}
          onclick={() => void openPage(id)}
          onmousedown={onMouseDown}
          onauxclick={(e) => onAuxClick(e, id)}
        >
          <span class="tab-icon" aria-hidden="true">
            {#if meta}
              <PageIcon page={meta} size={13} />
            {:else}
              <Icon name="file-text" size={13} />
            {/if}
          </span>
          <span class="tab-title ellipsis">{title}</span>
          {#if isSplit}
            <span class="split-badge" aria-hidden="true" title={t("tabs.split")}>
              <Icon name="columns" size={10} />
            </span>
          {/if}
        </button>
        <button
          type="button"
          class="tab-close"
          title={t("tabs.close")}
          aria-label={`${t("tabs.close")} ${title}`}
          onclick={() => void closeTab(id)}
        >
          <Icon name="x" size={10} />
        </button>
      </div>
    {/each}
  </div>

  {#if app.splitId || app.openTabs.length > 1}
    <div class="tabs-controls">
      {#if app.splitId}
        <span class="split-pill" aria-hidden="true">
          <Icon name="columns" size={11} />
        </span>
        <button
          type="button"
          class="ctrl-btn"
          title={t("tabs.swapSplit")}
          aria-label={t("tabs.swapSplit")}
          onclick={() => swapSplit()}
        >
          <Icon name="arrow-up-down" size={13} />
        </button>
        <button
          type="button"
          class="ctrl-btn ctrl-close"
          title={t("tabs.closeSplit")}
          aria-label={t("tabs.closeSplit")}
          onclick={() => closeSplit()}
        >
          <Icon name="x" size={13} />
        </button>
      {:else if app.openTabs.length > 1}
        <button
          type="button"
          class="ctrl-btn"
          title={t("tabs.split")}
          aria-label={t("tabs.split")}
          onclick={splitWithRecent}
        >
          <Icon name="columns" size={13} />
        </button>
      {/if}
    </div>
  {/if}
</div>

<style>
  .reader-tabs {
    flex: none;
    height: 34px;
    background: var(--bg-shell);
    border-bottom: 1px solid var(--border);
    display: flex;
    align-items: stretch;
    gap: 4px;
    padding: 0 8px 0 0;
    min-width: 0;
    user-select: none;
  }

  .tabs-scroll {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: stretch;
    gap: 0;
    overflow-x: auto;
    overflow-y: hidden;
    scrollbar-width: none;
    scroll-behavior: smooth;
  }
  .tabs-scroll::-webkit-scrollbar {
    display: none;
  }

  .tab {
    position: relative;
    flex: 0 1 196px;
    min-width: 96px;
    max-width: 216px;
    height: 100%;
    display: flex;
    align-items: center;
    gap: 2px;
    padding: 0 5px 0 2px;
    border-right: 1px solid var(--border-subtle);
    border-left: 1px solid transparent;
    color: var(--muted);
    transition:
      background var(--t-fast) var(--ease-out),
      color var(--t-fast) var(--ease-out);
  }

  .tab:first-child {
    border-left: none;
  }

  .tab:hover {
    background: var(--surface-hover);
    color: var(--text-soft);
  }

  .tab.split:not(.active) {
    background: var(--surface-hover);
    color: var(--text-soft);
  }

  .tab.active {
    background: var(--bg);
    border-left-color: var(--border);
    border-right-color: var(--border);
    color: var(--text);
    margin-left: -1px;
    margin-bottom: -1px;
    padding-bottom: 1px;
    z-index: 2;
  }

  .tab:first-child.active {
    margin-left: 0;
    border-left: none;
  }

  /* Crisp 1.5px flat muted-cobalt top indicator ONLY on active tab (zero glow) */
  .tab.active::before {
    content: "";
    position: absolute;
    top: 0;
    left: 0;
    right: 0;
    height: 1.5px;
    background: var(--accent);
    pointer-events: none;
  }

  .tab-main {
    flex: 1;
    min-width: 0;
    height: 100%;
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 0 4px 0 10px;
    border: none;
    background: none;
    color: inherit;
    font-size: var(--fs-xs);
    font-weight: 500;
    letter-spacing: -0.005em;
    text-align: left;
    cursor: pointer;
  }

  .tab:not(.active) .tab-main {
    font-weight: 400;
  }

  .tab-main:focus-visible,
  .tab-close:focus-visible,
  .ctrl-btn:focus-visible {
    outline: 1.5px solid var(--focus-ring);
    outline-offset: -2px;
  }

  .tab-icon {
    flex: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--muted);
    transition: color var(--t-fast) var(--ease-out);
  }

  .tab.active .tab-icon {
    color: var(--text-soft);
  }

  .tab-title {
    min-width: 0;
    flex: 1;
  }

  .split-badge {
    flex: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 16px;
    height: 16px;
    border-radius: var(--radius-xs);
    background: var(--sunken);
    color: var(--muted-strong);
  }

  .tab-close {
    flex: none;
    width: 18px;
    height: 18px;
    display: grid;
    place-items: center;
    border: none;
    border-radius: var(--radius-xs);
    background: none;
    color: var(--muted);
    opacity: 0;
    cursor: pointer;
    transition:
      opacity var(--t-fast) var(--ease-out),
      background var(--t-fast) var(--ease-out),
      color var(--t-fast) var(--ease-out);
  }

  .tab:hover .tab-close,
  .tab.active .tab-close,
  .tab:focus-within .tab-close {
    opacity: 1;
  }

  .tab-close:hover {
    background: var(--surface-active);
    color: var(--text);
  }

  .tabs-controls {
    flex: none;
    margin-left: auto;
    display: flex;
    align-items: center;
    gap: 2px;
    padding-left: 6px;
    margin-block: 5px;
    border-left: 1px solid var(--border);
  }

  .split-pill {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 22px;
    height: 22px;
    border-radius: var(--radius-xs);
    background: var(--sunken);
    color: var(--muted-strong);
    margin-right: 2px;
  }

  .ctrl-btn {
    width: 24px;
    height: 24px;
    display: grid;
    place-items: center;
    border: none;
    border-radius: var(--radius-xs);
    background: none;
    color: var(--muted);
    cursor: pointer;
    transition:
      background var(--t-fast) var(--ease-out),
      color var(--t-fast) var(--ease-out);
  }

  .ctrl-btn:hover {
    background: var(--surface-hover);
    color: var(--text);
  }

  .ctrl-close:hover {
    color: var(--danger);
    background: var(--danger-soft);
  }
</style>
