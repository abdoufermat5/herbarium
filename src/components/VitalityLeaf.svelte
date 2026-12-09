<script lang="ts">
  import type { PageMeta } from "../lib/types";
  import { vitality, type VitalityLevel } from "../lib/vitality";
  import { t } from "../lib/i18n.svelte";

  let {
    meta,
    size = 14,
    now,
  }: { meta: Pick<PageMeta, "lastReview" | "nextReview" | "ext">; size?: number; now?: number } = $props();

  const RADIUS = 5.5;
  const CIRCUMFERENCE = 2 * Math.PI * RADIUS;

  const FALLBACK_FRACTION: Record<VitalityLevel, number> = {
    seed: 0,
    thriving: 0.94,
    healthy: 0.72,
    thirsty: 0.42,
    wilting: 0.18,
  };

  const v = $derived(vitality(meta, now));
  const label = $derived(
    v.recall == null
      ? t(`vitality.${v.level}`)
      : `${t(`vitality.${v.level}`)} · ${t("vitality.recall", { percent: Math.round(v.recall * 100) })}`,
  );
  const fraction = $derived(
    v.level === "seed"
      ? 0
      : v.recall != null
        ? Math.max(0.14, Math.min(1, v.recall))
        : FALLBACK_FRACTION[v.level],
  );
  const dashOffset = $derived(CIRCUMFERENCE * (1 - fraction));
</script>

<svg
  class="vitality {v.level}"
  width={size}
  height={size}
  viewBox="0 0 16 16"
  role="img"
  aria-label={label}
>
  <title>{label}</title>
  {#if v.level === "seed"}
    <circle class="seed-ring" cx="8" cy="8" r={RADIUS} />
    <circle class="seed-core" cx="8" cy="8" r="1.5" />
  {:else}
    <circle class="track" cx="8" cy="8" r={RADIUS} />
    <circle
      class="arc"
      cx="8"
      cy="8"
      r={RADIUS}
      transform="rotate(-90 8 8)"
      stroke-dasharray={CIRCUMFERENCE}
      stroke-dashoffset={dashOffset}
    />
    <circle class="core" cx="8" cy="8" r="1.75" />
  {/if}
</svg>

<style>
  .vitality {
    display: block;
    flex: none;
    overflow: visible;
    --ink: var(--ok);
  }
  .thriving {
    --ink: var(--ok);
  }
  .healthy {
    --ink: var(--accent);
  }
  .thirsty {
    --ink: var(--warn);
  }
  .wilting {
    --ink: var(--danger);
  }
  .seed {
    --ink: var(--muted);
  }

  .seed-ring {
    fill: none;
    stroke: var(--border-hover);
    stroke-width: 1.35;
    stroke-dasharray: 2.2 2.2;
    stroke-linecap: round;
  }
  .seed-core {
    fill: var(--muted);
    opacity: 0.7;
  }

  .track {
    fill: none;
    stroke: var(--border-strong);
    stroke-width: 1.5;
  }

  .arc {
    fill: none;
    stroke: var(--ink);
    stroke-width: 1.65;
    stroke-linecap: round;
    transition:
      stroke-dashoffset var(--t-slow) var(--ease-out),
      stroke var(--t-med) var(--ease-out);
  }

  .core {
    fill: var(--ink);
    transition:
      fill var(--t-med) var(--ease-out),
      opacity var(--t-med) var(--ease-out);
  }
  .healthy .core {
    opacity: 0.85;
  }
</style>
