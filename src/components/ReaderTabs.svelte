<script lang="ts">
  import { app, closeSplit, closeTab, openPage, openSplit, swapSplit } from "../lib/state.svelte";
  import { t } from "../lib/i18n.svelte";
  import Icon from "../lib/Icon.svelte";

  const titleById = $derived(new Map(app.library.map((p) => [p.id, p.title])));

  function tabTitle(id: string): string {
    const known = titleById.get(id);
    if (known !== undefined) return known || t("common.untitled");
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
          {#if isSplit}
            <span class="split-dot" aria-hidden="true"></span>
          {/if}
          <span class="tab-title ellipsis">{title}</span>
        </button>
        <button
          type="button"
          class="tab-close"
          title={t("tabs.close")}
          aria-label={`${t("tabs.close")} ${title}`}
          onclick={() => void closeTab(id)}
        >
          <Icon name="x" size={11} />
        </button>
      </div>
    {/each}
  </div>

  <div class="tabs-controls">
    {#if app.splitId}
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
        class="ctrl-btn"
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
</div>

<style>
  .reader-tabs {
    flex: none;
    height: 36px;
    background: var(--raised);
    border-bottom: 1px solid var(--border);
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 0 10px;
    min-width: 0;
  }

  .tabs-scroll {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 2px;
    overflow-x: auto;
    scrollbar-width: none;
  }
  .tabs-scroll::-webkit-scrollbar {
    display: none;
  }

  .tab {
    flex: 0 1 auto;
    min-width: 0;
    max-width: 200px;
    height: 26px;
    display: flex;
    align-items: center;
    gap: 2px;
    padding: 0 4px 0 2px;
    border-radius: var(--radius-sm);
    border: 1px solid transparent;
    color: var(--muted);
    transition:
      background var(--t-fast) var(--ease-out),
      border-color var(--t-fast) var(--ease-out),
      color var(--t-fast) var(--ease-out);
  }
  .tab:hover {
    background: var(--sunken);
    color: var(--text);
  }
  .tab.active {
    background: var(--surface);
    border-color: var(--border-strong);
    color: var(--text);
    box-shadow: var(--shadow-sm);
  }

  .tab-main {
    flex: 1;
    min-width: 0;
    height: 100%;
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 0 4px 0 8px;
    border: none;
    background: none;
    color: inherit;
    font-size: var(--fs-xs);
    font-weight: 500;
    text-align: left;
    cursor: pointer;
  }
  .tab:not(.active) .tab-main {
    font-weight: 400;
  }
  .tab-main:focus-visible,
  .tab-close:focus-visible,
  .ctrl-btn:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: -2px;
  }

  .tab-title {
    min-width: 0;
    flex: 1;
  }

  .split-dot {
    flex: none;
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--leaf);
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
    background: var(--sunken);
    color: var(--text);
  }

  .tabs-controls {
    flex: none;
    margin-left: auto;
    display: flex;
    align-items: center;
    gap: 2px;
    padding-left: 6px;
    border-left: 1px solid var(--border);
  }

  .ctrl-btn {
    width: 26px;
    height: 26px;
    display: grid;
    place-items: center;
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
    background: none;
    color: var(--muted);
    cursor: pointer;
    transition:
      background var(--t-fast) var(--ease-out),
      color var(--t-fast) var(--ease-out);
  }
  .ctrl-btn:hover {
    background: var(--sunken);
    color: var(--text);
  }
</style>
