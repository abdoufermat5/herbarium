<script lang="ts">
  import Icon from "../lib/Icon.svelte";
  import { t } from "../lib/i18n.svelte";

  let {
    open,
    query = $bindable(""),
    total,
    current,
    matchCase,
    wholeWord,
    onquery,
    onstep,
    ontogglecase,
    ontoggleword,
    onclose,
  }: {
    open: boolean;
    query?: string;
    total: number;
    current: number;
    matchCase: boolean;
    wholeWord: boolean;
    onquery: (q: string) => void;
    onstep: (delta: 1 | -1) => void;
    ontogglecase: () => void;
    ontoggleword: () => void;
    onclose: () => void;
  } = $props();

  let inputEl: HTMLInputElement | undefined = $state();

  const hasQuery = $derived(query.trim().length > 0);

  export function focusInput() {
    inputEl?.focus();
    inputEl?.select();
  }

  $effect(() => {
    if (open && inputEl) {
      inputEl.focus();
      inputEl.select();
    }
  });

  function onInput(e: Event) {
    const value = (e.currentTarget as HTMLInputElement).value;
    query = value;
    onquery(value);
  }

  function clearQuery() {
    query = "";
    onquery("");
    inputEl?.focus();
  }

  function onInputKey(e: KeyboardEvent) {
    if (e.key === "Enter") {
      e.preventDefault();
      e.stopPropagation();
      onstep(e.shiftKey ? -1 : 1);
    } else if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      onclose();
    } else if (e.key === "F3") {
      e.preventDefault();
      e.stopPropagation();
      onstep(e.shiftKey ? -1 : 1);
    }
  }
</script>

{#if open}
  <div
    class="find-bar"
    role="search"
    aria-label={t("read.find.aria")}
  >
    <span class="find-icon" aria-hidden="true">
      <Icon name="search" size={14} />
    </span>

    <input
      bind:this={inputEl}
      class="find-input"
      type="text"
      value={query}
      oninput={onInput}
      onkeydown={onInputKey}
      placeholder={t("read.find.placeholder")}
      aria-label={t("read.find.aria")}
      spellcheck={false}
      autocomplete="off"
    />

    {#if query.length > 0}
      <button
        type="button"
        class="find-clear"
        onclick={clearQuery}
        title={t("read.find.clear")}
        aria-label={t("read.find.clear")}
      >
        <Icon name="x" size={11} />
      </button>
    {/if}

    <div class="find-status" aria-live="polite" aria-atomic="true">
      {#if hasQuery}
        {#if total > 0}
          <span class="find-count mono-num" title={t("read.find.count", { current, total })}>
            {current} / {total}
          </span>
        {:else}
          <span class="find-none">{t("read.find.noMatches")}</span>
        {/if}
      {/if}
    </div>

    <span class="find-sep" aria-hidden="true"></span>

    <div class="find-group">
      <button
        type="button"
        class="find-btn find-opt"
        class:active={matchCase}
        aria-pressed={matchCase}
        onclick={ontogglecase}
        title={t("read.find.caseSensitive")}
        aria-label={t("read.find.caseSensitive")}
      >
        Aa
      </button>

      <button
        type="button"
        class="find-btn find-opt find-word"
        class:active={wholeWord}
        aria-pressed={wholeWord}
        onclick={ontoggleword}
        title={t("read.find.wholeWord")}
        aria-label={t("read.find.wholeWord")}
      >
        <span class="word-glyph">ab</span>
      </button>
    </div>

    <span class="find-sep" aria-hidden="true"></span>

    <div class="find-group">
      <button
        type="button"
        class="find-btn"
        onclick={() => onstep(-1)}
        disabled={total === 0}
        title={t("read.find.prev")}
        aria-label={t("read.find.prev")}
      >
        <Icon name="chevron-up" size={13} />
      </button>

      <button
        type="button"
        class="find-btn"
        onclick={() => onstep(1)}
        disabled={total === 0}
        title={t("read.find.next")}
        aria-label={t("read.find.next")}
      >
        <Icon name="chevron-down" size={13} />
      </button>

      <button
        type="button"
        class="find-btn find-close"
        onclick={onclose}
        title={t("read.find.close")}
        aria-label={t("read.find.close")}
      >
        <Icon name="x" size={13} />
      </button>
    </div>
  </div>
{/if}

<style>
  .find-bar {
    position: absolute;
    top: 10px;
    right: 14px;
    z-index: 25;
    display: flex;
    align-items: center;
    gap: 4px;
    max-width: calc(100% - 28px);
    padding: 4px 5px 4px 10px;
    background: var(--surface);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius);
    box-shadow: var(--shadow);
    animation: find-in var(--t-fast) var(--ease-out);
    transition: border-color var(--t-fast) var(--ease-out);
  }

  .find-bar:focus-within {
    border-color: var(--border-hover);
  }

  .find-bar:focus-within .find-icon {
    color: var(--text);
  }

  @keyframes find-in {
    from {
      opacity: 0;
      transform: translateY(-4px);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .find-bar {
      animation: none;
    }
  }

  .find-icon {
    display: inline-flex;
    align-items: center;
    color: var(--muted);
    flex: none;
    transition: color var(--t-fast) var(--ease-out);
  }

  .find-input {
    min-width: 156px;
    width: 196px;
    max-width: 36vw;
    min-height: 24px;
    padding: 2px 4px;
    border: none;
    border-radius: 0;
    background: transparent;
    color: var(--text);
    font-size: var(--fs-sm);
    line-height: 1.35;
    box-shadow: none;
  }

  .find-input:hover,
  .find-input:focus {
    border-color: transparent;
    background: transparent;
    box-shadow: none;
    outline: none;
  }

  .find-clear {
    flex: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 18px;
    height: 18px;
    border-radius: var(--radius-xs);
    color: var(--muted);
    transition:
      background var(--t-fast) var(--ease-out),
      color var(--t-fast) var(--ease-out);
  }

  .find-clear:hover {
    background: var(--surface-hover);
    color: var(--text);
  }

  .find-status {
    display: inline-flex;
    align-items: center;
    flex: none;
  }

  .find-count {
    font-size: var(--fs-2xs);
    font-weight: 500;
    color: var(--muted-strong);
    padding: 0 5px;
    white-space: nowrap;
    line-height: 1.3;
  }

  .find-none {
    font-size: var(--fs-2xs);
    font-weight: 500;
    color: var(--danger);
    padding: 0 5px;
    white-space: nowrap;
    line-height: 1.3;
  }

  .find-sep {
    width: 1px;
    height: 14px;
    background: var(--border);
    margin: 0 2px;
    flex: none;
  }

  .find-group {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    flex: none;
  }

  .find-btn {
    flex: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 24px;
    height: 24px;
    border: 1px solid transparent;
    border-radius: var(--radius-xs);
    color: var(--muted-strong);
    transition:
      background var(--t-fast) var(--ease-out),
      border-color var(--t-fast) var(--ease-out),
      color var(--t-fast) var(--ease-out);
  }

  .find-btn:hover:not(:disabled) {
    background: var(--surface-hover);
    color: var(--text);
  }

  .find-btn:focus-visible {
    outline: 1.5px solid var(--focus-ring);
    outline-offset: -1px;
  }

  .find-btn:disabled {
    opacity: 0.35;
    cursor: default;
  }

  .find-opt {
    font-family: var(--mono);
    font-variation-settings: var(--font-mono-settings);
    font-size: var(--fs-2xs);
    font-weight: 600;
    letter-spacing: -0.02em;
  }

  .find-opt.active {
    background: var(--surface-active);
    color: var(--text);
    border-color: var(--border-strong);
  }

  .find-opt.active:hover:not(:disabled) {
    background: var(--surface-active);
    color: var(--text);
    border-color: var(--border-hover);
  }

  .word-glyph {
    border-bottom: 1.5px solid currentColor;
    padding-bottom: 1px;
    line-height: 1;
  }

  .find-close:hover:not(:disabled) {
    color: var(--text);
  }
</style>
