<script lang="ts">
  import { onMount, onDestroy } from "svelte";
  import { api } from "../../lib/api";
  import { toast, errorMessage } from "../../lib/state.svelte";
  import { t } from "../../lib/i18n.svelte";
  import type { MobileReviewStatus } from "../../lib/types";
  import Icon from "../../lib/Icon.svelte";
  import SettingsSection from "./SettingsSection.svelte";
  import SettingRow from "./SettingRow.svelte";

  let status = $state<MobileReviewStatus | null>(null);
  let loaded = $state(false);
  let busy = $state(false);
  let copied = $state(false);
  let errorMsg = $state("");
  let copyTimer: ReturnType<typeof setTimeout> | null = null;

  async function loadStatus() {
    errorMsg = "";
    try {
      status = await api.mobileReviewStatus();
    } catch (e) {
      console.error(e);
      errorMsg = errorMessage(e);
    } finally {
      loaded = true;
    }
  }

  async function startServer() {
    if (busy) return;
    busy = true;
    errorMsg = "";
    try {
      status = await api.mobileReviewStart();
    } catch (e) {
      console.error(e);
      errorMsg = errorMessage(e);
      toast(errorMsg, "error");
    } finally {
      busy = false;
    }
  }

  async function stopServer() {
    if (busy) return;
    busy = true;
    errorMsg = "";
    try {
      status = await api.mobileReviewStop();
    } catch (e) {
      console.error(e);
      errorMsg = errorMessage(e);
      toast(errorMsg, "error");
    } finally {
      busy = false;
    }
  }

  async function copyLink() {
    const url = status?.url;
    if (!url) return;
    try {
      await navigator.clipboard.writeText(url);
      copied = true;
      toast(t("settings.mobile.copied"), "success");
      if (copyTimer) clearTimeout(copyTimer);
      copyTimer = setTimeout(() => {
        copied = false;
        copyTimer = null;
      }, 2000);
    } catch (e) {
      console.error(e);
      toast(errorMessage(e), "error");
    }
  }

  onMount(() => {
    void loadStatus();
  });

  onDestroy(() => {
    if (copyTimer) clearTimeout(copyTimer);
  });
</script>

<SettingsSection
  id="settings-mobile-review"
  title={t("settings.mobile.title")}
  note={t("settings.mobile.note")}
>
  <SettingRow
    title={t("settings.mobile.server")}
    hint={status?.running ? t("settings.mobile.running") : t("settings.mobile.stopped")}
  >
    <div class="server-control">
      <span class="state-badge" class:on={!!status?.running}>
        <span class="dot" aria-hidden="true"></span>
        {status?.running ? t("settings.mobile.running") : t("settings.mobile.stopped")}
      </span>
      {#if status?.running}
        <button class="btn" disabled={busy} onclick={stopServer}>
          {t("settings.mobile.stop")}
        </button>
      {:else}
        <button class="btn btn-primary" disabled={!loaded || busy} onclick={startServer}>
          <Icon name="device-mobile" size={13} />
          {t("settings.mobile.start")}
        </button>
      {/if}
    </div>
  </SettingRow>

  {#if status?.running && status.url}
    <div class="mobile-panel">
      {#if status.qrSvg}
        <div class="qr-frame" aria-hidden="true">
          {@html status.qrSvg}
        </div>
      {/if}
      <div class="mobile-info">
        <div class="mobile-badges">
          <span class="due-badge">
            <Icon name="calendar-clock" size={12} />
            {t("settings.mobile.due", { count: status.dueCount })}
          </span>
        </div>
        <div class="url-row">
          <code class="lan-url">{status.url}</code>
          <button type="button" class="btn btn-sm" onclick={copyLink}>
            <Icon name={copied ? "check" : "share"} size={13} />
            {copied ? t("settings.mobile.copied") : t("settings.mobile.copy")}
          </button>
        </div>
        <p class="scan-hint">{t("settings.mobile.scanHint")}</p>
      </div>
    </div>
  {/if}

  {#if errorMsg}
    <p class="mobile-error">{errorMsg}</p>
  {/if}
</SettingsSection>

<style>
  .server-control {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 10px;
    flex-wrap: wrap;
  }
  .state-badge {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 3px 9px;
    border-radius: 999px;
    background: var(--sunken);
    color: var(--muted);
    font-size: var(--fs-xs);
    font-weight: 500;
    white-space: nowrap;
  }
  .state-badge.on {
    background: var(--leaf-soft);
    color: var(--leaf);
  }
  .dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: currentColor;
  }

  .mobile-panel {
    display: flex;
    align-items: center;
    gap: 20px;
    padding: 20px 24px;
    flex-wrap: wrap;
  }
  .qr-frame {
    flex: none;
    padding: 10px;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: #ffffff;
    box-shadow: var(--shadow-sm);
  }
  .qr-frame :global(svg) {
    display: block;
    width: 140px;
    height: 140px;
  }

  .mobile-info {
    flex: 1;
    min-width: 200px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .mobile-badges {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }
  .due-badge {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 2px 9px;
    border-radius: 999px;
    background: var(--leaf-soft);
    color: var(--leaf);
    font-size: var(--fs-xs);
    font-weight: 500;
  }
  .url-row {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }
  .lan-url {
    flex: 1;
    min-width: 0;
    padding: 6px 10px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--sunken);
    color: var(--text);
    font-family: var(--mono);
    font-variation-settings: var(--font-mono-settings);
    font-size: var(--fs-xs);
    overflow-wrap: anywhere;
    user-select: all;
  }
  .scan-hint {
    font-size: var(--fs-xs);
    color: var(--muted);
  }
  .mobile-error {
    padding: 14px 24px;
    font-size: var(--fs-sm);
    color: var(--danger);
    overflow-wrap: anywhere;
  }
</style>
