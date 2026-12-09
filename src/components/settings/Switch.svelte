<script lang="ts">
  let {
    checked,
    label,
    disabled = false,
    onchange,
  }: { checked: boolean; label: string; disabled?: boolean; onchange: (checked: boolean) => void } = $props();
</script>

<button
  type="button"
  role="switch"
  class="switch"
  class:on={checked}
  aria-checked={checked}
  aria-label={label}
  {disabled}
  onclick={() => onchange(!checked)}
>
  <span class="thumb"></span>
</button>

<style>
  .switch {
    flex: none;
    position: relative;
    width: 36px;
    height: 20px;
    padding: 0;
    border: 1px solid transparent;
    border-radius: 9999px;
    background: var(--border-strong);
    cursor: pointer;
    transition:
      background var(--t-fast) var(--ease-out),
      border-color var(--t-fast) var(--ease-out);
  }
  .switch:hover:not(:disabled) {
    background: var(--border-hover);
  }
  .switch:focus-visible {
    outline: 1.5px solid var(--focus-ring);
    outline-offset: 2px;
  }
  .switch:disabled {
    opacity: 0.4;
    cursor: not-allowed;
  }
  .switch.on {
    background: var(--accent-fill);
    border-color: var(--accent-fill);
  }
  .switch.on:hover:not(:disabled) {
    background: var(--accent-fill-hover);
    border-color: var(--accent-fill-hover);
  }
  .thumb {
    position: absolute;
    top: 2px;
    left: 2px;
    width: 14px;
    height: 14px;
    border-radius: 50%;
    background: #ffffff;
    transform-origin: left center;
    transition: transform var(--t-fast) var(--ease-out);
  }
  .on .thumb {
    transform: translateX(16px);
    background: var(--on-accent);
    transform-origin: right center;
  }
  .switch:active:not(:disabled) .thumb {
    transform: scaleX(1.12);
  }
  .switch:active:not(:disabled).on .thumb {
    transform: translateX(16px) scaleX(1.12);
  }
</style>
