<script lang="ts">
  import type { PreviewDigest } from "../lib/types";

  /**
   * A page's first screen drawn from its layout digest: background boxes,
   * text as lines, media as panels, and the one sampled image. Cropped to
   * the card's aspect from the top.
   */
  let { digest, aspect = 0.62 }: { digest: PreviewDigest; aspect?: number } = $props();

  const w = $derived(digest.w);
  const h = $derived(Math.min(digest.h, digest.w * aspect));
  const isEmpty = $derived(digest.blocks.length === 0 && !digest.image);

  function lines(b: PreviewDigest["blocks"][number]) {
    const size = b.s ?? 14;
    const lh = Math.max(size, b.lh ?? size * 1.4);
    const count = Math.max(1, Math.min(12, Math.round(b.h / lh)));
    const bar = Math.max(2, size * 0.48);
    return Array.from({ length: count }, (_, i) => ({
      y: b.y + i * lh + (lh - bar) / 2,
      w: count > 1 && i === count - 1 ? b.w * 0.62 : b.w,
      h: bar,
    }));
  }
</script>

<div class="mini-frame" aria-hidden="true">
  {#if isEmpty}
    <div class="skel-lines">
      <span class="sk-title"></span>
      <span class="sk-line w-85"></span>
      <span class="sk-line w-92"></span>
      <span class="sk-line w-68"></span>
    </div>
  {:else}
    <svg class="mini" viewBox={`0 0 ${w} ${h}`} preserveAspectRatio="xMidYMin slice">
      <rect x="0" y="0" width={w} height={h} class="canvas" fill={digest.bg || undefined} />
      {#each digest.blocks as b, i (i)}
        {#if b.y < h}
          {#if b.k === "box"}
            <rect x={b.x} y={b.y} width={b.w} height={b.h} rx={b.r ?? 0} fill={b.c} />
          {:else if b.k === "img"}
            <rect x={b.x} y={b.y} width={b.w} height={b.h} rx={b.r ?? 2} class="media" />
          {:else}
            {#each lines(b) as l, j (j)}
              <rect x={b.x} y={l.y} width={l.w} height={l.h} rx={l.h / 2} fill={b.c} opacity="0.48" />
            {/each}
          {/if}
        {/if}
      {/each}
      {#if digest.image}
        <image
          href={digest.image.src}
          x={digest.image.x}
          y={digest.image.y}
          width={digest.image.w}
          height={digest.image.h}
          preserveAspectRatio="xMidYMid slice"
        />
      {/if}
    </svg>
  {/if}
</div>

<style>
  .mini-frame {
    position: relative;
    width: 100%;
    height: 100%;
    overflow: hidden;
    background: var(--raised);
  }

  /* Previews are drawn in the background; one that arrives later fades in over its placeholder. */
  .mini {
    display: block;
    width: 100%;
    height: 100%;
    animation: mini-in var(--t-med) var(--ease-out) backwards;
  }

  .canvas {
    fill: var(--bg);
  }

  @keyframes mini-in {
    from {
      opacity: 0;
    }
  }

  .media {
    fill: var(--border-strong);
    opacity: 0.42;
  }

  .skel-lines {
    height: 100%;
    padding: 18px 20px;
    display: flex;
    flex-direction: column;
    justify-content: center;
    gap: 8px;
  }
  .sk-title {
    display: block;
    width: 46%;
    height: 6px;
    border-radius: 2px;
    background: var(--border-strong);
  }
  .sk-line {
    display: block;
    height: 4px;
    border-radius: 2px;
    background: var(--border);
  }
  .sk-line.w-85 {
    width: 85%;
  }
  .sk-line.w-92 {
    width: 92%;
  }
  .sk-line.w-68 {
    width: 68%;
  }
</style>
