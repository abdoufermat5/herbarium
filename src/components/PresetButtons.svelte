<script lang="ts">
  import { onDestroy } from "svelte";
  import { app } from "../lib/state.svelte";
  import { t } from "../lib/i18n.svelte";
  import { fmtDuration, fmtDurationShort } from "../lib/format";

  // The vault's preset review intervals as quick-pick buttons. `current` marks
  // the interval the page is on now (when it matches a preset).
  let {
    onpick,
    disabled = false,
    current = null,
  }: { onpick: (minutes: number) => void; disabled?: boolean; current?: number | null } = $props();

  /** The preset just picked: it pops once, springing back. */
  let picked = $state<number | null>(null);
  let timer: ReturnType<typeof setTimeout> | undefined;

  function pick(minutes: number) {
    picked = minutes;
    clearTimeout(timer);
    timer = setTimeout(() => (picked = null), 380);
    onpick(minutes);
  }

  /** Semantic cadence tone across the ordered presets: short -> medium -> long. */
  function toneFor(index: number, total: number): "short" | "mid" | "good" | "long" {
    if (total <= 1) return "good";
    const ratio = index / (total - 1);
    if (ratio <= 0.15) return "short";
    if (ratio <= 0.48) return "mid";
    if (ratio <= 0.82) return "good";
    return "long";
  }

  onDestroy(() => clearTimeout(timer));
</script>

{#each app.review.presets as minutes, idx (minutes)}
  <button
    type="button"
    class="btn btn-xs preset"
    data-tone={toneFor(idx, app.review.presets.length)}
    class:current={current === minutes}
    class:picked={picked === minutes}
    aria-pressed={current == null ? undefined : current === minutes}
    title={t("review.againIn", { when: fmtDuration(minutes) })}
    {disabled}
    onclick={() => pick(minutes)}
  >
    <span class="preset-label mono-num">{fmtDurationShort(minutes)}</span>
  </button>
{/each}

<style>
  .preset {
    position: relative;
    overflow: hidden;
    min-height: 24px;
    padding: 0 8px 1px;
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius-xs);
    color: var(--text-soft);
    box-shadow: none;
    transition:
      background var(--t-fast) var(--ease-out),
      border-color var(--t-fast) var(--ease-out),
      color var(--t-fast) var(--ease-out),
      transform var(--t-fast) var(--ease-out);
  }

  .preset::after {
    content: "";
    position: absolute;
    left: 0;
    right: 0;
    bottom: 0;
    height: 1.5px;
    background: var(--tone-color, var(--muted));
    opacity: 0.42;
    transition: opacity var(--t-fast) var(--ease-out);
  }

  .preset[data-tone="short"] {
    --tone-color: var(--danger);
  }
  .preset[data-tone="mid"] {
    --tone-color: var(--warn);
  }
  .preset[data-tone="good"] {
    --tone-color: var(--accent);
  }
  .preset[data-tone="long"] {
    --tone-color: var(--ok);
  }

  .preset:hover:not(:disabled) {
    background: var(--surface-hover);
    border-color: var(--border-strong);
    color: var(--text);
  }
  .preset:hover:not(:disabled)::after {
    opacity: 0.85;
  }

  .preset.current {
    background: var(--surface-active);
    border-color: var(--border-strong);
    color: var(--text);
    font-weight: 600;
  }
  .preset.current::after {
    background: var(--accent);
    opacity: 0.95;
  }

  .preset-label {
    font-size: var(--fs-2xs);
    line-height: 1;
    letter-spacing: 0.01em;
  }

  .preset.picked {
    animation: preset-pop 280ms var(--ease-out);
  }

  @keyframes preset-pop {
    0% {
      transform: scale(0.94);
    }
    55% {
      transform: scale(1.03);
    }
    100% {
      transform: scale(1);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .preset.picked {
      animation: none;
    }
  }
</style>
