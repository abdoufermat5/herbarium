<script lang="ts">
  import { onMount } from "svelte";
  import { api } from "../../lib/api";
  import { reloadPages, toast, errorMessage } from "../../lib/state.svelte";
  import { t } from "../../lib/i18n.svelte";
  import type { GitSyncStatus } from "../../lib/types";
  import Icon from "../../lib/Icon.svelte";
  import SettingsSection from "./SettingsSection.svelte";
  import SettingRow from "./SettingRow.svelte";

  let status = $state<GitSyncStatus | null>(null);
  let loaded = $state(false);
  let remoteDraft = $state("");
  let initializing = $state(false);
  let savingRemote = $state(false);
  let syncing = $state(false);
  let errorMsg = $state("");

  const busy = $derived(initializing || savingRemote || syncing);

  async function loadStatus() {
    errorMsg = "";
    try {
      const next = await api.gitSyncStatus();
      status = next;
      remoteDraft = next.remote ?? "";
    } catch (e) {
      console.error(e);
      errorMsg = errorMessage(e);
    } finally {
      loaded = true;
    }
  }

  async function initRepo() {
    if (busy) return;
    initializing = true;
    errorMsg = "";
    try {
      const next = await api.gitSyncInit(remoteDraft.trim() || null);
      status = next;
      remoteDraft = next.remote ?? remoteDraft.trim();
      toast(next.summary || t("settings.git.clean"), "success");
    } catch (e) {
      console.error(e);
      errorMsg = errorMessage(e);
      toast(errorMsg, "error");
    } finally {
      initializing = false;
    }
  }

  async function saveRemote() {
    const url = remoteDraft.trim();
    if (!url || busy) return;
    savingRemote = true;
    errorMsg = "";
    try {
      const next = await api.gitSyncRemote(url);
      status = next;
      remoteDraft = next.remote ?? url;
      toast(next.summary || t("settings.git.saveRemote"), "success");
    } catch (e) {
      console.error(e);
      errorMsg = errorMessage(e);
      toast(errorMsg, "error");
    } finally {
      savingRemote = false;
    }
  }

  async function syncNow() {
    if (busy) return;
    syncing = true;
    errorMsg = "";
    try {
      const next = await api.gitSyncNow();
      status = next;
      remoteDraft = next.remote ?? remoteDraft;
      void reloadPages(true);
      toast(next.summary || t("settings.git.clean"), "success");
    } catch (e) {
      console.error(e);
      errorMsg = errorMessage(e);
      toast(errorMsg, "error");
    } finally {
      syncing = false;
    }
  }

  onMount(() => {
    void loadStatus();
  });
</script>

<SettingsSection id="settings-git-sync" title={t("settings.git.title")} note={t("settings.git.note")}>
  {#if loaded && status && !status.available}
    <div class="git-unavailable">
      <Icon name="git-branch" size={14} />
      <span>{t("settings.git.unavailable")}</span>
    </div>
  {:else if status && !status.initialized}
    <SettingRow title={t("settings.git.status")} hint={t("settings.git.notInit")}>
      <span class="git-badge muted">{t("settings.git.notInit")}</span>
    </SettingRow>
    <SettingRow title={t("settings.git.remote")} stacked>
      <form
        class="git-form"
        onsubmit={(e) => {
          e.preventDefault();
          void initRepo();
        }}
      >
        <input
          type="text"
          bind:value={remoteDraft}
          placeholder={t("settings.git.remotePlaceholder")}
          aria-label={t("settings.git.remote")}
          spellcheck="false"
          autocomplete="off"
          disabled={busy}
        />
        <button type="submit" class="btn btn-primary" disabled={busy}>
          <Icon name="git-branch" size={13} />
          {t("settings.git.init")}
        </button>
      </form>
    </SettingRow>
  {:else if status}
    <SettingRow title={t("settings.git.status")} hint={status.lastCommit ?? undefined}>
      <button class="btn btn-primary" disabled={busy} onclick={syncNow}>
        {#if syncing}
          <span class="spinner" aria-hidden="true"></span>
        {:else}
          <Icon name="refresh-cw" size={13} />
        {/if}
        {syncing ? t("settings.git.syncing") : t("settings.git.syncNow")}
      </button>
    </SettingRow>

    <div class="git-meta">
      {#if status.branch}
        <span class="git-pill">
          <Icon name="git-branch" size={12} />
          {status.branch}
        </span>
      {/if}
      {#if status.dirtyCount > 0}
        <span class="git-badge dirty">{t("settings.git.changes", { count: status.dirtyCount })}</span>
      {:else}
        <span class="git-badge clean">{t("settings.git.clean")}</span>
      {/if}
      {#if status.ahead > 0}
        <span class="git-pill">↑{status.ahead}</span>
      {/if}
      {#if status.behind > 0}
        <span class="git-pill">↓{status.behind}</span>
      {/if}
    </div>

    <SettingRow title={t("settings.git.remote")} stacked>
      <form
        class="git-form"
        onsubmit={(e) => {
          e.preventDefault();
          void saveRemote();
        }}
      >
        <input
          type="text"
          bind:value={remoteDraft}
          placeholder={t("settings.git.remotePlaceholder")}
          aria-label={t("settings.git.remote")}
          spellcheck="false"
          autocomplete="off"
          disabled={busy}
        />
        <button
          type="submit"
          class="btn"
          disabled={busy || !remoteDraft.trim() || remoteDraft.trim() === (status.remote ?? "")}
        >
          {t("settings.git.saveRemote")}
        </button>
      </form>
    </SettingRow>

    {#if status.summary && !errorMsg}
      <p class="git-summary">
        <Icon name="circle-check" size={14} />
        <span>{status.summary}</span>
      </p>
    {/if}
  {/if}

  {#if errorMsg}
    <p class="git-error">{errorMsg}</p>
  {/if}
</SettingsSection>

<style>
  .git-unavailable {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 18px 24px;
    font-size: var(--fs-sm);
    color: var(--muted);
  }
  .git-meta {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    padding: 12px 24px;
  }
  .git-pill {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 2px 8px;
    border: 1px solid var(--border);
    border-radius: 999px;
    background: var(--sunken);
    color: var(--text-soft);
    font-family: var(--mono);
    font-variation-settings: var(--font-mono-settings);
    font-size: var(--fs-xs);
  }
  .git-badge {
    display: inline-flex;
    align-items: center;
    padding: 2px 9px;
    border-radius: 999px;
    font-size: var(--fs-xs);
    font-weight: 500;
  }
  .git-badge.clean {
    background: var(--leaf-soft);
    color: var(--leaf);
  }
  .git-badge.dirty {
    background: var(--warn-soft);
    color: var(--warn);
  }
  .git-badge.muted {
    background: var(--sunken);
    color: var(--muted);
  }
  .git-form {
    display: flex;
    gap: 8px;
    align-items: center;
    width: 100%;
    max-width: 540px;
  }
  .git-form input {
    flex: 1;
    min-width: 0;
    background: var(--surface);
    font-family: var(--mono);
    font-variation-settings: var(--font-mono-settings);
    font-size: var(--fs-xs);
  }
  .git-summary {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 14px 24px;
    font-size: var(--fs-sm);
    color: var(--leaf);
  }
  .git-error {
    padding: 14px 24px;
    font-size: var(--fs-sm);
    color: var(--danger);
    overflow-wrap: anywhere;
  }
</style>
