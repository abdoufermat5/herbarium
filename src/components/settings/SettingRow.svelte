<script lang="ts">
  import type { Snippet } from "svelte";

  // One labelled setting. The control sits in a fixed-width column on the
  // right (controls fill it; small ones like a switch hug its right edge), or
  // under the text when `stacked`; narrow containers always stack so nothing
  // can overflow.
  let {
    title,
    hint,
    stacked = false,
    children,
  }: { title: string; hint?: string; stacked?: boolean; children: Snippet } = $props();
</script>

<div class="row" class:stacked>
  <div class="copy">
    <h3>{title}</h3>
    {#if hint}<p>{hint}</p>{/if}
  </div>
  <div class="control">{@render children()}</div>
</div>

<style>
  .row {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 232px;
    align-items: center;
    gap: 12px 24px;
    padding: 14px 0;
    min-width: 0;
  }
  .row.stacked {
    grid-template-columns: minmax(0, 1fr);
    align-items: start;
    gap: 12px;
  }
  .copy {
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  h3 {
    font-size: var(--fs-sm);
    font-weight: 500;
    line-height: 1.35;
    color: var(--text);
  }
  p {
    color: var(--muted);
    font-size: var(--fs-xs);
    line-height: 1.48;
    overflow-wrap: anywhere;
  }
  .control {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    min-width: 0;
  }
  .stacked .control {
    justify-content: flex-start;
    width: 100%;
  }

  @container settings (max-width: 540px) {
    .row {
      grid-template-columns: minmax(0, 1fr);
      align-items: start;
      padding: 14px 0;
    }
    .control {
      justify-content: flex-start;
    }
  }
</style>
