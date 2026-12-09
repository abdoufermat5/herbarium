<script lang="ts" module>
  export type IllustrationName =
    | "seedling"
    | "pressed-flower"
    | "magnifier-leaf"
    | "watering-can"
    | "empty-pot"
    | "sprouting-book";

  interface Diagram {
    strokes: string[];
    accentStrokes: string[];
  }

  const circle = (cx: number, cy: number, r: number) =>
    `M${cx - r} ${cy}a${r} ${r} 0 1 0 ${2 * r} 0a${r} ${r} 0 1 0 ${-2 * r} 0Z`;

  const rect = (x: number, y: number, w: number, h: number, r: number) =>
    `M${x + r} ${y}H${x + w - r}a${r} ${r} 0 0 1 ${r} ${r}V${y + h - r}a${r} ${r} 0 0 1 ${-r} ${r}H${x + r}` +
    `a${r} ${r} 0 0 1 ${-r} ${-r}V${y + r}a${r} ${r} 0 0 1 ${r} ${-r}Z`;

  // Restrained Swiss technical linework — zero blobs, zero glows, 1.25px monochrome strokes.
  const drawings: Record<IllustrationName, Diagram> = {
    seedling: {
      strokes: [
        rect(28, 30, 64, 60, 6),
        "M28 44H92",
        "M38 58H68",
        "M38 68H80",
        "M38 78H56",
      ],
      accentStrokes: ["M72 78L77 83L86 72"],
    },
    "pressed-flower": {
      strokes: [
        rect(30, 26, 60, 68, 5),
        "M42 44H78",
        "M42 56H78",
        "M42 68H64",
      ],
      accentStrokes: ["M30 38H90"],
    },
    "magnifier-leaf": {
      strokes: [
        circle(54, 54, 22),
        "M70 70L88 88",
        "M45 54H63",
      ],
      accentStrokes: ["M54 45V63"],
    },
    "watering-can": {
      strokes: [
        circle(60, 60, 28),
        "M60 26V32",
        "M60 88V94",
        "M26 60H32",
        "M88 60H94",
      ],
      accentStrokes: ["M49 60L57 68L72 51"],
    },
    "empty-pot": {
      strokes: [
        rect(28, 32, 28, 24, 4),
        rect(64, 32, 28, 24, 4),
        rect(28, 64, 28, 24, 4),
        rect(64, 64, 28, 24, 4),
      ],
      accentStrokes: ["M78 70V82", "M72 76H84"],
    },
    "sprouting-book": {
      strokes: [
        "M28 80H92",
        "M28 40H92",
        "M28 60H92",
      ],
      accentStrokes: [
        circle(38, 40, 4),
        circle(60, 60, 4),
        circle(82, 80, 4),
      ],
    },
  };
</script>

<script lang="ts">
  let {
    name,
    size = 96,
    animate = false,
    decorative = true,
    label,
  }: {
    name: IllustrationName;
    size?: number;
    animate?: boolean;
    decorative?: boolean;
    label?: string;
  } = $props();

  const diagram = $derived(drawings[name]);
  const hidden = $derived(decorative && !label);
</script>

<svg
  class="illustration"
  class:animate
  width={size}
  height={size}
  viewBox="0 0 120 120"
  fill="none"
  focusable="false"
  aria-hidden={hidden ? "true" : undefined}
  role={hidden ? undefined : "img"}
  aria-label={hidden ? undefined : label}
>
  <g class="ink">
    {#each diagram.strokes as d, i (i)}
      <path class="stroke" {d} pathLength="1" style:--i={i} />
    {/each}
  </g>
  <g class="accent-ink">
    {#each diagram.accentStrokes as d, i (i)}
      <path class="stroke" {d} pathLength="1" style:--i={i + 3} />
    {/each}
  </g>
</svg>

<style>
  .illustration {
    display: block;
    flex: none;
    color: var(--ill-ink, var(--border-hover));
  }
  .ink {
    stroke: currentColor;
    stroke-width: 1.35;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .accent-ink {
    stroke: var(--accent);
    stroke-width: 1.65;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .stroke {
    fill: none;
  }

  .animate .stroke {
    stroke-dasharray: 1 1;
    animation: ill-draw 420ms var(--ease-out) backwards;
    animation-delay: calc(min(var(--i), 5) * 30ms);
  }

  @keyframes ill-draw {
    from {
      stroke-dashoffset: 1;
      opacity: 0;
    }
    to {
      stroke-dashoffset: 0;
      opacity: 1;
    }
  }
</style>
