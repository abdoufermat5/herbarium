<script lang="ts">
  import type { PageMeta } from "../lib/types";
  import Icon from "../lib/Icon.svelte";

  /** A page's emoji icon, or a crisp flat document glyph. */
  let { page, size = 14 }: { page: Pick<PageMeta, "ext">; size?: number } = $props();
  const icon = $derived(page.ext?.look?.icon);
</script>

{#if icon}
  <span
    class="page-icon emoji"
    style={`width:${Math.max(16, size + 2)}px;height:${Math.max(16, size + 2)}px;font-size:${size}px`}
    aria-hidden="true"
  >
    {icon}
  </span>
{:else}
  <span
    class="page-icon glyph"
    style={`width:${Math.max(16, size + 2)}px;height:${Math.max(16, size + 2)}px`}
    aria-hidden="true"
  >
    <Icon name="file-text" size={size} />
  </span>
{/if}

<style>
  .page-icon {
    flex: none;
    display: inline-grid;
    place-items: center;
    line-height: 1;
  }
  .glyph {
    color: var(--muted);
  }
</style>
