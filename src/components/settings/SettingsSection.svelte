<script lang="ts">
  import type { Snippet } from "svelte";

  let {
    id,
    title,
    note,
    children,
  }: { id: string; title: string; note?: string; children: Snippet } = $props();
</script>

<section class="settings-section" aria-labelledby={id}>
  <header class="section-header">
    <h2 {id}>{title}</h2>
  </header>
  <div class="section-group">{@render children()}</div>
  {#if note}<p class="note">{note}</p>{/if}
</section>

<style>
  .settings-section {
    display: flex;
    flex-direction: column;
    gap: 10px;
    min-width: 0;
  }
  .section-header {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 12px;
  }
  h2 {
    font-family: var(--font);
    font-variation-settings: var(--font-ui-settings);
    font-size: var(--fs-sm);
    font-weight: 560;
    letter-spacing: -0.01em;
    line-height: 1.3;
    color: var(--text);
  }
  .section-group {
    display: flex;
    flex-direction: column;
    background: var(--bg);
    border-top: 1px solid var(--border);
    border-bottom: 1px solid var(--border);
    /* clip nothing: dropdown menus are allowed to extend past the group */
    overflow: visible;
  }
  .section-group > :global(* + *) {
    border-top: 1px solid var(--border-subtle);
  }
  .note {
    color: var(--muted);
    font-size: var(--fs-xs);
    line-height: 1.5;
  }
</style>
