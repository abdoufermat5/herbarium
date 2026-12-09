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

  const qrDataUrl = $derived(
    status?.qrSvg ? `data:image/svg+xml;charset=utf-8,${encodeURIComponent(status.qrSvg)}` : null,
  );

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
      {#if qrDataUrl}
        <div class="qr-frame">
          <img
            class="qr-img"
            src={qrDataUrl}
            width="156"
            height="156"
            alt={t("settings.mobile.scanHint")}
          />
        </div>
      {/if}
      <div class="mobile-info">
        <div class="mobile-badges">
          <span class="chip mono-num">
            <Icon name="calendar-clock" size={12} />
            {t("settings.mobile.due", { count: status.dueCount })}
          </span>
        </div>
        <div class="url-row">
          <code class="lan-url">{status.url}</code>
          <button type="button" class="btn btn-sm" class:copied-btn={copied} onclick={copyLink}>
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
    padding: 3px 8px;
    border-radius: var(--radius-xs);
    background: var(--sunken);
    color: var(--muted-strong);
    font-size: var(--fs-2xs);
    font-weight: 500;
    white-space: nowrap;
  }
  .state-badge.on {
    background: var(--ok-soft);
    color: var(--ok);
  }
  .dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: currentColor;
  }

  .mobile-panel {
    display: flex;
    align-items: center;
    gap: 18px;
    padding: 16px 0;
    flex-wrap: wrap;
  }
  .qr-frame {
    flex: none;
    display: flex;
    align-items: center;
    justify-content: center;
    width: 172px;
    height: 172px;
    padding: 8px;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: #ffffff;
  }
  .qr-img {
    display: block;
    width: 156px;
    height: 156px;
    image-rendering: pixelated;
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
  .copied-btn {
    background: var(--ok-soft);
    border-color: var(--ok-border);
    color: var(--ok);
  }
  .scan-hint {
    font-size: var(--fs-xs);
    color: var(--muted);
    line-height: 1.45;
  }
  .mobile-error {
    padding: 12px 0;
    font-size: var(--fs-xs);
    color: var(--danger);
    overflow-wrap: anywhere;
  }
</style>
