<script lang="ts">
  import { onMount } from "svelte";
  import Icon from "../lib/Icon.svelte";
  import { t } from "../lib/i18n.svelte";
  import { sectionForContext, shortcutSections, type ShortcutContext, type ShortcutSectionId } from "../lib/shortcuts";

  let {
    onclose,
    context,
    section,
  }: {
    onclose: () => void;
    /** Screen the dialog was opened from; selects the matching section. */
    context?: ShortcutContext;
    /** Explicit section; wins over `context`. Omit both to show everything. */
    section?: ShortcutSectionId;
  } = $props();

  let dialogEl: HTMLDivElement | undefined = $state();
  let filterEl: HTMLInputElement | undefined = $state();
  const prevFocus = document.activeElement as HTMLElement | null;

  // Initial selection only; the user drives it afterwards.
  // svelte-ignore state_referenced_locally
  let selected = $state<ShortcutSectionId | "all">(section ?? (context ? sectionForContext(context) : "all"));
  let filter = $state("");

  const sections = $derived(shortcutSections());
  const visible = $derived.by(() => {
    const q = filter.trim().toLowerCase();
    return sections
      .filter((s) => q !== "" || selected === "all" || s.id === selected)
      .map((s) => ({
        ...s,
        items: q
          ? s.items.filter((i) =>
              `${i.action} ${i.contextLabel} ${i.keys.join(" ")}`.toLowerCase().includes(q),
            )
          : s.items,
      }))
      .filter((s) => s.items.length > 0);
  });

  const FOCUSABLE = 'button:not(:disabled), input:not(:disabled), [tabindex]:not([tabindex="-1"])';

  // Capture phase: the dialog owns Escape/Tab before App's shortcuts see them.
  function onKey(e: KeyboardEvent) {
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      if (filter.trim() && document.activeElement === filterEl) {
        filter = "";
        return;
      }
      onclose();
      return;
    }
    if (e.key !== "Tab" || !dialogEl) return;
    const items = Array.from(dialogEl.querySelectorAll<HTMLElement>(FOCUSABLE));
    if (items.length === 0) return;
    const first = items[0];
    const last = items[items.length - 1];
    const active = document.activeElement;
    if (e.shiftKey && (active === first || !dialogEl.contains(active))) {
      e.preventDefault();
      last.focus();
    } else if (!e.shiftKey && (active === last || !dialogEl.contains(active))) {
      e.preventDefault();
      first.focus();
    }
  }

  onMount(() => {
    filterEl?.focus();
    window.addEventListener("keydown", onKey, true);
    return () => {
      window.removeEventListener("keydown", onKey, true);
      if (prevFocus?.isConnected) prevFocus.focus();
    };
  });
</script>

<div class="overlay" role="presentation" onmousedown={(e) => e.target === e.currentTarget && onclose()}>
  <div
    class="dialog card"
    role="dialog"
    aria-modal="true"
    aria-labelledby="shortcuts-title"
    aria-describedby="shortcuts-hint"
    tabindex="-1"
    bind:this={dialogEl}
  >
    <header class="head">
      <div class="titles">
        <h2 id="shortcuts-title" class="display">{t("shortcuts.title")}</h2>
        <p id="shortcuts-hint" class="hint">{t("shortcuts.hint")}</p>
      </div>
      <button class="btn btn-ghost btn-icon btn-sm" onclick={onclose} aria-label={t("common.close")} title={t("common.close")}>
        <Icon name="x" size={16} />
      </button>
    </header>

    <div class="controls">
      <div class="filter-box">
        <span class="filter-icon" aria-hidden="true"><Icon name="search" size={14} /></span>
        <input
          class="filter"
          type="search"
          placeholder={t("shortcuts.filter")}
          aria-label={t("shortcuts.filter")}
          bind:this={filterEl}
          bind:value={filter}
        />
      </div>

      <div class="tabs" role="group" aria-label={t("shortcuts.sections")}>
        <button class="tab" class:active={selected === "all"} aria-pressed={selected === "all"} onclick={() => (selected = "all")}>
          {t("shortcuts.section.all")}
        </button>
        {#each sections as s (s.id)}
          <button class="tab" class:active={selected === s.id} aria-pressed={selected === s.id} onclick={() => (selected = s.id)}>
            {s.title}
          </button>
        {/each}
      </div>
    </div>

    <div class="body" class:single={visible.length === 1}>
      {#each visible as s (s.id)}
        <section class="sheet" aria-labelledby={`shortcuts-sec-${s.id}`}>
          <h3 id={`shortcuts-sec-${s.id}`} class="sec-title">{s.title}</h3>
          <ul>
            {#each s.items as item (item.id)}
              <li>
                <div class="what">
                  <span class="action">{item.action}</span>
                  <span class="ctx">{item.contextLabel}</span>
                </div>
                <div class="keys">
                  {#each item.keys as k, i (i)}
                    {#if i > 0}<span class="or">{t("shortcuts.or")}</span>{/if}
                    <kbd class="kbd key">{k}</kbd>
                  {/each}
                </div>
              </li>
            {/each}
          </ul>
        </section>
      {:else}
        <p class="empty">{t("shortcuts.empty")}</p>
      {/each}
    </div>
  </div>
</div>

<style>
  .overlay {
    position: fixed;
    inset: 0;
    z-index: var(--z-modal);
    display: flex;
    align-items: flex-start;
    justify-content: center;
    padding: 8vh 24px 24px;
    background: var(--scrim);
    animation: sc-fade var(--t-fast) var(--ease-out);
  }

  .dialog {
    width: min(740px, 100%);
    max-height: 84vh;
    display: flex;
    flex-direction: column;
    background: var(--surface);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-md);
    box-shadow: var(--shadow-lg);
    overflow: hidden;
    outline: none;
    animation: sc-pop 130ms var(--ease-out);
  }

  .head {
    flex: none;
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 12px;
    padding: 16px 18px 14px 20px;
    border-bottom: 1px solid var(--border);
  }

  h2 {
    font-size: var(--fs-lg);
  }

  .hint {
    margin-top: 2px;
    font-size: var(--fs-xs);
    color: var(--muted);
  }

  .controls {
    flex: none;
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 12px 20px;
    border-bottom: 1px solid var(--border);
    background: var(--raised);
  }

  .filter-box {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 0 10px;
    border: 1px solid var(--border-input);
    border-radius: var(--radius-sm);
    background: var(--bg);
    color: var(--muted);
    transition:
      border-color var(--t-fast) var(--ease-out),
      box-shadow var(--t-fast) var(--ease-out);
  }
  .filter-box:focus-within {
    border-color: var(--accent);
    box-shadow: 0 0 0 2px var(--accent-ring);
  }
  .filter-box:focus-within .filter-icon {
    color: var(--text-soft);
  }
  .filter-icon {
    flex: none;
    display: grid;
    place-items: center;
  }

  .filter {
    flex: 1;
    min-width: 0;
    min-height: 0;
    padding: 6px 0;
    border: none;
    background: transparent;
    color: var(--text);
    font: inherit;
    font-size: var(--fs-sm);
    outline: none;
    box-shadow: none;
  }

  .tabs {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }

  .tab {
    padding: 4px 9px;
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--muted-strong);
    font: inherit;
    font-size: var(--fs-xs);
    font-weight: 500;
    cursor: pointer;
    transition:
      background var(--t-fast) var(--ease-out),
      border-color var(--t-fast) var(--ease-out),
      color var(--t-fast) var(--ease-out);
  }

  .tab:hover {
    background: var(--surface-hover);
    color: var(--text);
  }

  .tab.active {
    background: var(--surface-active);
    border-color: var(--border-strong);
    color: var(--text);
  }

  .tab:focus-visible {
    outline: 1.5px solid var(--focus-ring);
    outline-offset: -1.5px;
  }

  .body {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    align-items: start;
    gap: 24px 32px;
    padding: 18px 20px 22px;
  }

  .body.single {
    grid-template-columns: minmax(0, 1fr);
  }

  .sec-title {
    margin-bottom: 8px;
    padding-bottom: 6px;
    border-bottom: 1px solid var(--border);
    font-size: var(--fs-xs);
    font-weight: 500;
    color: var(--muted);
  }

  ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }

  li {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 14px;
    padding: 7px 0;
    border-top: 1px solid var(--border-subtle);
  }

  li:first-child {
    border-top: none;
  }

  .what {
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: 1px;
    min-width: 0;
  }

  .action {
    font-size: var(--fs-sm);
    font-weight: 500;
    color: var(--text);
  }

  .ctx {
    font-size: var(--fs-2xs);
    color: var(--muted);
  }

  .keys {
    flex: 0 1 auto;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: flex-end;
    gap: 5px;
  }

  .key {
    min-width: 24px;
    height: 22px;
    padding: 0 6px;
  }

  .or {
    font-size: var(--fs-2xs);
    color: var(--muted);
  }

  .empty {
    grid-column: 1 / -1;
    padding: 28px 0;
    text-align: center;
    font-size: var(--fs-sm);
    color: var(--muted);
  }

  @keyframes sc-fade {
    from {
      opacity: 0;
    }
  }

  @keyframes sc-pop {
    from {
      opacity: 0;
      transform: scale(0.985) translateY(-4px);
    }
  }

  @media (max-width: 760px) {
    .body {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>
