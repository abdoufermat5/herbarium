<script lang="ts">
  import { t } from "../../lib/i18n.svelte";
  import Icon from "../../lib/Icon.svelte";

  /** A command or path to paste somewhere else, with a Copy button. */
  let { text, label }: { text: string; label?: string } = $props();

  let copied = $state(false);
  let timer: ReturnType<typeof setTimeout> | undefined;

  async function copy() {
    try {
      await navigator.clipboard.writeText(text);
      copied = true;
      clearTimeout(timer);
      timer = setTimeout(() => (copied = false), 1800);
    } catch (e) {
      console.error(e);
    }
  }
</script>

<div class="cmd" class:copied>
  <span class="prompt" aria-hidden="true">$</span>
  <code aria-label={label}>{text}</code>
  <button class="btn btn-xs copy-btn" class:is-copied={copied} type="button" onclick={copy} aria-live="polite">
    <Icon name={copied ? "check" : "files"} size={11} />
    {copied ? t("setup.copied") : t("setup.copy")}
  </button>
</div>

<style>
  .cmd {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    max-width: 100%;
    padding: 5px 5px 5px 10px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--sunken);
    transition: border-color var(--t-fast) var(--ease-out);
  }
  .cmd:hover {
    border-color: var(--border-strong);
  }
  .cmd.copied {
    border-color: var(--ok-border);
  }
  .prompt {
    flex: none;
    font-family: var(--mono);
    font-variation-settings: var(--font-mono-settings);
    font-size: var(--fs-xs);
    color: var(--muted);
    user-select: none;
  }
  code {
    flex: 1;
    min-width: 0;
    white-space: normal;
    overflow-wrap: anywhere;
    font-family: var(--mono);
    font-variation-settings: var(--font-mono-settings);
    font-size: var(--fs-xs);
    line-height: 1.45;
    color: var(--text);
    user-select: all;
  }
  .copy-btn {
    flex: none;
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 3px 8px;
  }
  .copy-btn.is-copied {
    background: var(--ok-soft);
    border-color: var(--ok-border);
    color: var(--ok);
  }
</style>
