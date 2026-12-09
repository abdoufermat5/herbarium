<script lang="ts">
  import { onMount } from "svelte";
  import { getVersion } from "@tauri-apps/api/app";
  import { isPermissionGranted, requestPermission } from "@tauri-apps/plugin-notification";
  import { app, setTheme, setLayout, setSort, toast, errorMessage, type SettingsTab, type ThemeChoice } from "../lib/state.svelte";
  import type { IconName } from "../lib/icons";
  import { navigate } from "../lib/navigation.svelte";
  import { api } from "../lib/api";
  import { confirmAction } from "../lib/confirm.svelte";
  import { t, i18n, setLocale, LOCALES } from "../lib/i18n.svelte";
  import { prefs, setPref } from "../lib/prefs.svelte";
  import { TEXT_SCALES, TYPE_STYLES } from "../lib/typography";
  import type { UpdateChannel, UpdateInfo } from "../lib/types";
  import Icon from "../lib/Icon.svelte";
  import Select from "./Select.svelte";
  import SettingsSection from "./settings/SettingsSection.svelte";
  import SettingRow from "./settings/SettingRow.svelte";
  import Switch from "./settings/Switch.svelte";
  import EditorSettingsSection from "./settings/EditorSettingsSection.svelte";
  import ReviewSettingsSection from "./settings/ReviewSettingsSection.svelte";
  import VaultSettingsSection from "./settings/VaultSettingsSection.svelte";
  import GitSyncSettingsSection from "./settings/GitSyncSettingsSection.svelte";
  import MobileReviewSettingsSection from "./settings/MobileReviewSettingsSection.svelte";
  import BrowserSettingsSection from "./settings/BrowserSettingsSection.svelte";
  import CaptureSettingsSection from "./settings/CaptureSettingsSection.svelte";
  import AiSettingsSection from "./settings/AiSettingsSection.svelte";
  import PublishSettingsSection from "./settings/PublishSettingsSection.svelte";

  const TABS: Array<{ id: SettingsTab; icon: IconName }> = [
    { id: "general", icon: "settings" },
    { id: "review", icon: "calendar-clock" },
    { id: "vault", icon: "folder" },
    { id: "capture", icon: "upload" },
    { id: "ai", icon: "sparkle" },
    { id: "about", icon: "info" },
  ];

  const THEME_CHOICES: ThemeChoice[] = ["system", "dark", "light"];

  let scroller: HTMLDivElement | undefined = $state();

  function pickTab(tab: SettingsTab) {
    app.settingsTab = tab;
    scroller?.scrollTo({ top: 0 });
  }

  /** Arrow keys move between category rail tabs. */
  function onTabKey(e: KeyboardEvent) {
    const i = TABS.findIndex((x) => x.id === app.settingsTab);
    const next =
      e.key === "ArrowDown" || e.key === "ArrowRight"
        ? i + 1
        : e.key === "ArrowUp" || e.key === "ArrowLeft"
          ? i - 1
          : e.key === "Home"
            ? 0
            : e.key === "End"
              ? TABS.length - 1
              : null;
    if (next === null) return;
    e.preventDefault();
    const tab = TABS[(next + TABS.length) % TABS.length];
    pickTab(tab.id);
    document.getElementById(`settings-tab-${tab.id}`)?.focus();
  }

  function setDetailsOpen(open: boolean) {
    setPref("detailsOpen", open);
    app.inspectorOpen = open;
  }

  const themeCards = $derived<Array<{ value: ThemeChoice; label: string; icon: IconName }>>([
    { value: "system", label: t("prefs.themeOptionSystem"), icon: "columns" },
    { value: "dark", label: t("prefs.themeOptionDark"), icon: "moon" },
    { value: "light", label: t("prefs.themeOptionLight"), icon: "sun" },
  ]);

  function onThemeKey(e: KeyboardEvent) {
    const len = THEME_CHOICES.length;
    const i = THEME_CHOICES.indexOf(app.themeChoice);
    const next =
      e.key === "Home"
        ? THEME_CHOICES[0]
        : e.key === "End"
          ? THEME_CHOICES[len - 1]
          : e.key === "ArrowRight" || e.key === "ArrowDown"
            ? THEME_CHOICES[(i + 1) % len]
            : e.key === "ArrowLeft" || e.key === "ArrowUp"
              ? THEME_CHOICES[(i - 1 + len) % len]
              : null;
    if (!next) return;
    e.preventDefault();
    setTheme(next);
    requestAnimationFrame(() =>
      document.querySelector<HTMLButtonElement>(`[data-theme-choice="${next}"]`)?.focus(),
    );
  }

  /* --------------------------------------------------------------- type style */

  const sizeOptions = $derived([
    { value: 0.92, pct: "92%", label: t("settings.typeSizeSmall") },
    { value: 1, pct: "100%", label: t("settings.typeSizeDefault") },
    { value: 1.08, pct: "108%", label: t("settings.typeSizeLarge") },
    { value: 1.16, pct: "116%", label: t("settings.typeSizeLarger") },
  ]);

  let specimens: HTMLDivElement | undefined = $state();

  /** Each specimen shows its own family via `data-type`, which is what makes the
   *  browser fetch that family's font files. Apply it only once the card is on
   *  screen, so opening Settings loads the few visible families, not all of them. */
  function typeWhenVisible(node: HTMLElement, type: string) {
    const io = new IntersectionObserver((entries) => {
      if (!entries.some((e) => e.isIntersecting)) return;
      node.dataset.type = type;
      io.disconnect();
    });
    io.observe(node);
    return { destroy: () => io.disconnect() };
  }

  /** Arrow keys walk the specimen radios and apply each one, as a radio group does. */
  function onSpecimenKey(e: KeyboardEvent) {
    const len = TYPE_STYLES.length;
    const i = TYPE_STYLES.findIndex((s) => s.id === prefs.typeStyle);
    const next =
      e.key === "Home"
        ? TYPE_STYLES[0]
        : e.key === "End"
          ? TYPE_STYLES[len - 1]
          : e.key === "ArrowRight" || e.key === "ArrowDown"
            ? TYPE_STYLES[(i + 1) % len]
            : e.key === "ArrowLeft" || e.key === "ArrowUp"
              ? TYPE_STYLES[(i - 1 + len) % len]
              : null;
    if (!next) return;
    e.preventDefault();
    setPref("typeStyle", next.id);
    requestAnimationFrame(() =>
      specimens?.querySelector<HTMLButtonElement>(`[data-style="${next.id}"]`)?.focus(),
    );
  }

  function onSizeKey(e: KeyboardEvent) {
    const len = TEXT_SCALES.length;
    const i = TEXT_SCALES.indexOf(prefs.textScale as (typeof TEXT_SCALES)[number]);
    const next =
      e.key === "Home"
        ? TEXT_SCALES[0]
        : e.key === "End"
          ? TEXT_SCALES[len - 1]
          : e.key === "ArrowRight" || e.key === "ArrowDown"
            ? TEXT_SCALES[(i + 1) % len]
            : e.key === "ArrowLeft" || e.key === "ArrowUp"
              ? TEXT_SCALES[(i - 1 + len) % len]
              : null;
    if (next === null) return;
    e.preventDefault();
    setPref("textScale", next);
    document.querySelector<HTMLButtonElement>(`[data-scale="${next}"]`)?.focus();
  }

  function resetType() {
    if (prefs.typeStyle !== "herbarium") setPref("typeStyle", "herbarium");
    if (prefs.textScale !== 1) setPref("textScale", 1);
  }

  /* ------------------------------------------------------ desktop integration */

  type Permission = "checking" | "granted" | "denied" | "prompt" | "unsupported";

  let permission = $state<Permission>("checking");

  const permissionLabel = $derived(
    permission === "granted"
      ? t("settings.notifyGranted")
      : permission === "denied"
        ? t("settings.notifyDenied")
        : permission === "unsupported"
          ? t("settings.notifyUnsupported")
          : t("settings.notifyPrompt"),
  );

  async function askPermission() {
    try {
      const result = await requestPermission();
      permission = result === "granted" ? "granted" : result === "denied" ? "denied" : "prompt";
    } catch (e) {
      console.error(e);
      permission = "unsupported";
    }
  }

  async function setTray(enabled: boolean) {
    try {
      app.config = await api.setCloseToTray(enabled);
    } catch (e) {
      console.error(e);
      toast(t("settings.closeToTrayFailed", { detail: errorMessage(e) }), "error");
    }
  }

  /* ----------------------------------------------------------------- updates */

  let version = $state("");
  let update = $state<UpdateInfo | null>(null);
  let checking = $state(false);
  let upToDate = $state(false);
  let updateError = $state("");
  let installing = $state(false);
  // "snap" when the Snap Store owns updates; then the check/install button is
  // replaced by an explanatory row and no endpoint is ever contacted.
  let updateChannel = $state<UpdateChannel | null>(null);
  const snapManaged = $derived(updateChannel === "snap");

  async function initMeta() {
    try {
      version = await getVersion();
    } catch (e) {
      console.error(e);
    }
    try {
      permission = (await isPermissionGranted()) ? "granted" : "prompt";
    } catch (e) {
      console.error(e);
      permission = "unsupported";
    }
    try {
      updateChannel = await api.updateManagedBy();
    } catch (e) {
      console.error(e);
    }
  }

  onMount(() => void initMeta());

  async function checkForUpdates() {
    if (checking || snapManaged) return;
    checking = true;
    updateError = "";
    upToDate = false;
    update = null;
    try {
      const info = await api.checkUpdate();
      if (info) update = info;
      else upToDate = true;
    } catch (e) {
      console.error(e);
      updateError = errorMessage(e);
    } finally {
      checking = false;
    }
  }

  /** Confirm, then let the shared leave guards clear unsaved work before installing. */
  async function installUpdate() {
    const info = update;
    if (!info || installing || snapManaged) return;
    const confirmed = await confirmAction({
      title: t("settings.updateConfirmTitle", { version: info.version }),
      message: t("settings.updateConfirmMessage"),
      confirmLabel: t("settings.updateConfirm"),
    });
    if (!confirmed) return;
    installing = true;
    try {
      const changed = await navigate(() => api.installUpdate(info.version));
      if (changed) toast(t("settings.updateInstalled"), "success");
    } catch (e) {
      console.error(e);
      toast(t("settings.updateInstallFailed", { detail: errorMessage(e) }), "error");
    } finally {
      installing = false;
    }
  }
</script>

<div class="settings-shell">
  <aside class="rail" aria-label={t("settings.title")}>
    <div class="rail-head">
      <h1 class="display rail-title">{t("settings.title")}</h1>
    </div>

    <div
      class="rail-tabs"
      role="tablist"
      aria-orientation="vertical"
      aria-label={t("settings.title")}
      tabindex="-1"
      onkeydown={onTabKey}
    >
      {#each TABS as tab (tab.id)}
        <button
          id={`settings-tab-${tab.id}`}
          role="tab"
          class="rail-tab"
          aria-selected={app.settingsTab === tab.id}
          aria-controls="settings-panel"
          tabindex={app.settingsTab === tab.id ? 0 : -1}
          onclick={() => pickTab(tab.id)}
        >
          <span class="rail-icon"><Icon name={tab.icon} size={15} /></span>
          <span class="rail-label ellipsis">{t(`settings.tab.${tab.id}`)}</span>
        </button>
      {/each}
    </div>

    <p class="save-hint">
      <span class="save-dot" aria-hidden="true"></span>
      <span>{t("settings.saved")}</span>
    </p>
  </aside>

  <div class="content" bind:this={scroller}>
    <div class="content-inner">
      <header class="pane-head">
        <h2 class="pane-title">{t(`settings.tab.${app.settingsTab}`)}</h2>
      </header>

      {#key app.settingsTab}
        <div id="settings-panel" class="settings-panel" role="tabpanel" aria-labelledby={`settings-tab-${app.settingsTab}`}>
          {#if app.settingsTab === "general"}
            <SettingsSection id="settings-appearance" title={t("settings.appearance")}>
              <SettingRow stacked title={t("prefs.theme")} hint={t("settings.themeHint")}>
                <div
                  class="theme-grid"
                  role="radiogroup"
                  tabindex="-1"
                  aria-label={t("prefs.theme")}
                  onkeydown={onThemeKey}
                >
                  {#each themeCards as card (card.value)}
                    {@const active = app.themeChoice === card.value}
                    <button
                      type="button"
                      role="radio"
                      aria-checked={active}
                      tabindex={active ? 0 : -1}
                      class="theme-card"
                      class:active
                      data-theme-choice={card.value}
                      onclick={() => setTheme(card.value)}
                    >
                      <div class="theme-preview theme-preview-{card.value}" aria-hidden="true">
                        {#if card.value === "system"}
                          <div class="preview-half preview-dark">
                            <div class="mini-rail"><i></i><i></i><i></i></div>
                            <div class="mini-main">
                              <span class="mini-bar"></span>
                              <span class="mini-card"></span>
                              <span class="mini-pill"></span>
                            </div>
                          </div>
                          <div class="preview-half preview-light">
                            <div class="mini-rail"><i></i><i></i><i></i></div>
                            <div class="mini-main">
                              <span class="mini-bar"></span>
                              <span class="mini-card"></span>
                              <span class="mini-pill"></span>
                            </div>
                          </div>
                        {:else}
                          <div class="mini-rail"><i></i><i></i><i></i></div>
                          <div class="mini-main">
                            <span class="mini-bar"></span>
                            <span class="mini-card"></span>
                            <span class="mini-pill"></span>
                          </div>
                        {/if}
                      </div>
                      <div class="theme-foot">
                        <span class="theme-label">
                          <Icon name={card.icon} size={13} />
                          {card.label}
                        </span>
                        {#if active}
                          <span class="theme-check" aria-hidden="true"><Icon name="check" size={11} /></span>
                        {/if}
                      </div>
                    </button>
                  {/each}
                </div>
              </SettingRow>

              <SettingRow title={t("prefs.language")} hint={t("settings.languageHint")}>
                <Select
                  fill
                  size="md"
                  align="right"
                  value={i18n.locale}
                  ariaLabel={t("prefs.language")}
                  options={[
                    { value: "en", label: LOCALES.en.name },
                    { value: "fr", label: LOCALES.fr.name },
                  ]}
                  onchange={setLocale}
                />
              </SettingRow>

              <SettingRow stacked title={t("settings.typeStyle")} hint={t("settings.typeStyleHint")}>
                <div
                  class="specimens"
                  role="radiogroup"
                  tabindex="-1"
                  aria-label={t("settings.typeStyle")}
                  onkeydown={onSpecimenKey}
                  bind:this={specimens}
                >
                  {#each TYPE_STYLES as style (style.id)}
                    <button
                      type="button"
                      role="radio"
                      aria-checked={prefs.typeStyle === style.id}
                      tabindex={prefs.typeStyle === style.id ? 0 : -1}
                      class="specimen"
                      data-style={style.id}
                      use:typeWhenVisible={style.id}
                      onclick={() => setPref("typeStyle", style.id)}
                    >
                      <div class="specimen-top">
                        <span class="specimen-aa" aria-hidden="true">Aa</span>
                        <span class="specimen-mono" aria-hidden="true">{t("settings.typeMonoSample")}</span>
                      </div>
                      <span class="specimen-name">{t(style.nameKey)}</span>
                      <span class="specimen-sample" aria-hidden="true">{t("settings.typeSample")}</span>
                      <span class="specimen-blurb">{t(style.blurbKey)}</span>
                      {#if prefs.typeStyle === style.id}
                        <span class="specimen-check" aria-hidden="true"><Icon name="check" size={11} /></span>
                      {/if}
                    </button>
                  {/each}
                </div>
              </SettingRow>

              <SettingRow stacked title={t("settings.textSize")} hint={t("settings.textSizeHint")}>
                <div class="size-control">
                  <div class="seg" role="radiogroup" tabindex="-1" aria-label={t("settings.textSize")} onkeydown={onSizeKey}>
                    {#each sizeOptions as option (option.value)}
                      <button
                        type="button"
                        role="radio"
                        aria-checked={prefs.textScale === option.value}
                        tabindex={prefs.textScale === option.value ? 0 : -1}
                        class="seg-btn size-btn"
                        class:active={prefs.textScale === option.value}
                        data-scale={option.value}
                        onclick={() => setPref("textScale", option.value)}
                      >
                        <span>{option.label}</span>
                        <span class="size-pct mono-num">{option.pct}</span>
                      </button>
                    {/each}
                  </div>
                  {#if prefs.typeStyle !== "herbarium" || prefs.textScale !== 1}
                    <button type="button" class="btn btn-ghost btn-sm" onclick={resetType}>
                      {t("settings.typeReset")}
                    </button>
                  {/if}
                </div>
              </SettingRow>
            </SettingsSection>

            <SettingsSection id="settings-library" title={t("settings.library")}>
              <SettingRow title={t("list.layout")} hint={t("settings.layoutHint")}>
                <Select
                  fill
                  size="md"
                  align="right"
                  value={app.layout}
                  ariaLabel={t("list.layout")}
                  options={[
                    { value: "grid", label: t("list.grid"), icon: "layout-grid" },
                    { value: "list", label: t("list.list"), icon: "rows-3" },
                  ]}
                  onchange={setLayout}
                />
              </SettingRow>
              <SettingRow title={t("list.sort")} hint={t("settings.sortHint")}>
                <Select
                  fill
                  size="md"
                  align="right"
                  value={app.sort === "relevance" ? "recent" : app.sort}
                  ariaLabel={t("list.sort")}
                  options={[
                    { value: "recent", label: t("list.sortRecent") },
                    { value: "title", label: t("list.sortTitle") },
                    { value: "review", label: t("list.sortReview") },
                  ]}
                  onchange={setSort}
                />
              </SettingRow>
              <SettingRow title={t("settings.startView")} hint={t("settings.startViewHint")}>
                <Select
                  fill
                  size="md"
                  align="right"
                  value={prefs.startView}
                  ariaLabel={t("settings.startView")}
                  options={[
                    { value: "today", label: t("sidebar.today") },
                    { value: "list", label: t("sidebar.all") },
                    { value: "review", label: t("sidebar.review") },
                  ]}
                  onchange={(v) => setPref("startView", v)}
                />
              </SettingRow>
            </SettingsSection>

            <SettingsSection id="settings-import" title={t("settings.import")}>
              <SettingRow title={t("settings.importTarget")} hint={t("settings.importTargetHint")}>
                <Select
                  fill
                  size="md"
                  align="right"
                  value={prefs.importTarget}
                  ariaLabel={t("settings.importTarget")}
                  options={[
                    { value: "browsing", label: t("settings.importBrowsing") },
                    { value: "last", label: t("settings.importLast") },
                    { value: "root", label: t("import.rootFolder") },
                  ]}
                  onchange={(v) => setPref("importTarget", v)}
                />
              </SettingRow>
            </SettingsSection>

            <SettingsSection id="settings-reader" title={t("settings.reader")}>
              <SettingRow title={t("settings.detailsOpen")} hint={t("settings.detailsOpenHint")}>
                <Switch checked={prefs.detailsOpen} label={t("settings.detailsOpen")} onchange={setDetailsOpen} />
              </SettingRow>
            </SettingsSection>

            <EditorSettingsSection />

            <SettingsSection id="settings-desktop" title={t("settings.desktop")}>
              <SettingRow title={t("settings.closeToTray")} hint={t("settings.closeToTrayHint")}>
                <Switch
                  checked={app.config?.closeToTray ?? true}
                  label={t("settings.closeToTray")}
                  onchange={setTray}
                />
              </SettingRow>
              <SettingRow title={t("settings.notifyPermission")} hint={t("settings.notifyPermissionHint")}>
                <div class="perm">
                  <span class="chip" class:chip-ok={permission === "granted"} class:chip-muted={permission !== "granted"}>
                    {permissionLabel}
                  </span>
                  {#if permission === "prompt"}
                    <button class="btn btn-sm" onclick={askPermission}>{t("settings.notifyRequest")}</button>
                  {/if}
                </div>
              </SettingRow>
            </SettingsSection>
          {:else if app.settingsTab === "review"}
            <ReviewSettingsSection />
          {:else if app.settingsTab === "vault"}
            <VaultSettingsSection />
            <GitSyncSettingsSection />
            <MobileReviewSettingsSection />
          {:else if app.settingsTab === "capture"}
            <BrowserSettingsSection />
            <CaptureSettingsSection />
          {:else if app.settingsTab === "ai"}
            <AiSettingsSection />
            <PublishSettingsSection />
          {:else}
            <SettingsSection
              id="settings-updates"
              title={t("settings.updates")}
              note={snapManaged ? t("settings.updatesSnapHint") : t("settings.updatesHint")}
            >
              {#if snapManaged}
                <SettingRow
                  stacked
                  title={t("settings.updatesSnapTitle")}
                  hint={version ? t("settings.updatesCurrentVersion", { version }) : undefined}
                >
                  <span class="chip chip-ok">
                    <Icon name="circle-check" size={13} />
                    {t("settings.updatesSnapManaged")}
                  </span>
                </SettingRow>
              {:else}
                <SettingRow
                  title={t("settings.checkUpdates")}
                  hint={version ? t("settings.updatesCurrentVersion", { version }) : undefined}
                >
                  <button class="btn" disabled={checking} onclick={checkForUpdates}>
                    {#if checking}<span class="spinner" aria-hidden="true"></span>{:else}<Icon name="refresh-cw" size={13} />{/if}
                    {checking ? t("settings.checking") : t("settings.checkUpdates")}
                  </button>
                </SettingRow>
                {#if update}
                  <div class="update">
                    <div class="update-head">
                      <span class="chip mono-num">v{update.version}</span>
                      <p class="update-available">{t("settings.updateAvailable", { version: update.version })}</p>
                    </div>
                    {#if update.notes}<pre class="notes">{update.notes}</pre>{/if}
                    <button class="btn btn-primary" disabled={installing} onclick={installUpdate}>
                      {installing ? t("settings.installing") : t("settings.updateInstall")}
                    </button>
                  </div>
                {:else if upToDate}
                  <p class="update-ok"><Icon name="circle-check" size={14} />{t("settings.updateUpToDate")}</p>
                {:else if updateError}
                  <p class="update-err">{t("settings.updateCheckFailed", { detail: updateError })}</p>
                {/if}
              {/if}
            </SettingsSection>
          {/if}
        </div>
      {/key}
    </div>
  </div>
</div>

<style>
  .settings-shell {
    height: 100%;
    min-height: 0;
    display: flex;
    overflow: hidden;
    background: var(--bg);
  }

  /* ---- Left Category Rail ---- */
  .rail {
    flex: none;
    width: 216px;
    display: flex;
    flex-direction: column;
    background: var(--bg-shell);
    border-right: 1px solid var(--border);
    padding: 18px 10px 14px;
    gap: 14px;
    overflow-y: auto;
  }
  .rail-head {
    padding: 0 8px;
  }
  .rail-title {
    font-size: var(--fs-md);
    font-weight: 560;
    letter-spacing: -0.02em;
  }
  .rail-tabs {
    display: flex;
    flex-direction: column;
    gap: 1px;
    flex: 1;
  }
  .rail-tab {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    padding: 6px 8px;
    border-radius: var(--radius-sm);
    color: var(--text-soft);
    font-size: var(--fs-sm);
    font-weight: 500;
    text-align: left;
    cursor: pointer;
    transition:
      background var(--t-fast) var(--ease-out),
      color var(--t-fast) var(--ease-out);
  }
  .rail-tab:hover {
    background: var(--surface-hover);
    color: var(--text);
  }
  .rail-tab[aria-selected="true"] {
    background: var(--surface-active);
    color: var(--text);
  }
  .rail-icon {
    flex: none;
    display: inline-flex;
    color: var(--muted);
    transition: color var(--t-fast) var(--ease-out);
  }
  .rail-tab:hover .rail-icon,
  .rail-tab[aria-selected="true"] .rail-icon {
    color: var(--text);
  }
  .rail-label {
    min-width: 0;
  }
  .save-hint {
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 10px 8px 0;
    border-top: 1px solid var(--border);
    color: var(--muted);
    font-size: var(--fs-2xs);
  }
  .save-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--ok);
    flex: none;
  }

  /* ---- Right Scrollable Content Pane ---- */
  .content {
    flex: 1;
    min-width: 0;
    height: 100%;
    overflow-x: hidden;
    overflow-y: auto;
    padding: 32px 36px 64px;
    container: settings / inline-size;
  }
  .content-inner {
    max-width: 680px;
    margin: 0 auto;
    display: flex;
    flex-direction: column;
    gap: 28px;
    min-width: 0;
  }
  .pane-head {
    display: flex;
    align-items: baseline;
  }
  .pane-title {
    font-family: var(--font);
    font-size: 20px;
    font-weight: 560;
    letter-spacing: -0.02em;
    line-height: 1.25;
    color: var(--text);
  }
  .settings-panel {
    display: flex;
    flex-direction: column;
    gap: 32px;
    min-width: 0;
    animation: panel-in var(--t-fast) var(--ease-out);
  }
  @keyframes panel-in {
    from {
      opacity: 0;
      transform: translateY(3px);
    }
  }

  /* ---- Visual Theme Picker ---- */
  .theme-grid {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 10px;
    width: 100%;
  }
  @container settings (max-width: 480px) {
    .theme-grid {
      grid-template-columns: minmax(0, 1fr);
    }
  }
  .theme-card {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 8px;
    border: 1.5px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg);
    color: var(--text);
    text-align: left;
    cursor: pointer;
    transition:
      border-color var(--t-fast) var(--ease-out),
      background var(--t-fast) var(--ease-out);
  }
  .theme-card:hover {
    border-color: var(--border-hover);
    background: var(--surface-hover);
  }
  .theme-card.active {
    border-color: var(--accent);
    background: var(--bg);
  }
  .theme-preview {
    position: relative;
    height: 72px;
    border-radius: var(--radius-xs);
    overflow: hidden;
    display: flex;
    border: 1px solid var(--border);
  }
  /* Pure Neutral Carbon Dark Preview (zero navy!) */
  .theme-preview-dark {
    background: #0c0c0d;
  }
  .theme-preview-dark .mini-rail {
    background: #101012;
    border-right: 1px solid #222226;
  }
  .theme-preview-dark .mini-rail i {
    background: #2c2c30;
  }
  .theme-preview-dark .mini-rail i:first-child {
    background: #52525b;
  }
  .theme-preview-dark .mini-bar {
    background: #2c2c30;
  }
  .theme-preview-dark .mini-card {
    background: #161618;
    border: 1px solid #26262a;
  }
  .theme-preview-dark .mini-pill {
    background: #7292e0;
  }

  /* Pure Architectural White Light Preview */
  .theme-preview-light {
    background: #ffffff;
  }
  .theme-preview-light .mini-rail {
    background: #f7f7f8;
    border-right: 1px solid #e6e6e9;
  }
  .theme-preview-light .mini-rail i {
    background: #d4d4d8;
  }
  .theme-preview-light .mini-rail i:first-child {
    background: #a1a1aa;
  }
  .theme-preview-light .mini-bar {
    background: #d4d4d8;
  }
  .theme-preview-light .mini-card {
    background: #f7f7f8;
    border: 1px solid #e6e6e9;
  }
  .theme-preview-light .mini-pill {
    background: #3454b8;
  }

  .theme-preview-system {
    display: grid;
    grid-template-columns: 1fr 1fr;
  }
  .preview-half {
    display: flex;
    overflow: hidden;
  }
  .preview-dark {
    background: #0c0c0d;
  }
  .preview-dark .mini-rail {
    background: #101012;
    border-right: 1px solid #222226;
  }
  .preview-dark .mini-rail i {
    background: #2c2c30;
  }
  .preview-dark .mini-rail i:first-child {
    background: #52525b;
  }
  .preview-dark .mini-bar {
    background: #2c2c30;
  }
  .preview-dark .mini-card {
    background: #161618;
    border: 1px solid #26262a;
  }
  .preview-dark .mini-pill {
    background: #7292e0;
  }
  .preview-light {
    background: #ffffff;
    border-left: 1px solid #d4d4d8;
  }
  .preview-light .mini-rail {
    background: #f7f7f8;
    border-right: 1px solid #e6e6e9;
  }
  .preview-light .mini-rail i {
    background: #d4d4d8;
  }
  .preview-light .mini-rail i:first-child {
    background: #a1a1aa;
  }
  .preview-light .mini-bar {
    background: #d4d4d8;
  }
  .preview-light .mini-card {
    background: #f7f7f8;
    border: 1px solid #e6e6e9;
  }
  .preview-light .mini-pill {
    background: #3454b8;
  }

  .mini-rail {
    width: 24%;
    padding: 8px 5px;
    display: flex;
    flex-direction: column;
    gap: 5px;
  }
  .mini-rail i {
    display: block;
    height: 3.5px;
    border-radius: 2px;
  }
  .mini-main {
    flex: 1;
    padding: 8px;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .mini-bar {
    display: block;
    width: 48%;
    height: 4px;
    border-radius: 2px;
  }
  .mini-card {
    display: block;
    flex: 1;
    border-radius: 3px;
  }
  .mini-pill {
    display: block;
    width: 28%;
    height: 4px;
    border-radius: 2px;
  }

  .theme-foot {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 0 2px;
  }
  .theme-label {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: var(--fs-xs);
    font-weight: 500;
    color: var(--text);
  }
  .theme-check {
    display: grid;
    place-items: center;
    width: 16px;
    height: 16px;
    border-radius: 50%;
    background: var(--accent-fill);
    color: var(--on-accent);
  }

  /* ---- Typography Specimens ---- */
  .specimens {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 10px;
    width: 100%;
  }
  @container settings (max-width: 460px) {
    .specimens {
      grid-template-columns: minmax(0, 1fr);
    }
  }
  .specimen {
    position: relative;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 2px;
    min-width: 0;
    padding: 12px 14px;
    border: 1.5px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg);
    color: var(--text);
    font-family: var(--font);
    font-variation-settings: var(--font-ui-settings);
    text-align: left;
    cursor: pointer;
    transition:
      border-color var(--t-fast) var(--ease-out),
      background var(--t-fast) var(--ease-out);
  }
  .specimen:hover {
    border-color: var(--border-hover);
    background: var(--surface-hover);
  }
  .specimen[aria-checked="true"] {
    border-color: var(--accent);
    background: var(--bg);
  }
  .specimen-top {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    width: 100%;
    gap: 8px;
    padding-right: 22px;
  }
  .specimen-aa {
    font-family: var(--font-display);
    font-variation-settings: var(--font-display-settings);
    font-weight: var(--display-weight);
    font-size-adjust: none;
    font-size: calc(var(--fs-2xl) * var(--display-size-adjust));
    letter-spacing: var(--display-tracking);
    line-height: var(--display-leading);
    color: var(--text);
  }
  .specimen-name {
    margin-top: 3px;
    font-size: var(--fs-sm);
    font-weight: 560;
  }
  .specimen-sample {
    max-width: 100%;
    font-family: var(--font);
    font-size: var(--fs-xs);
    line-height: 1.38;
    color: var(--text-soft);
    overflow-wrap: anywhere;
  }
  .specimen-mono {
    font-family: var(--mono);
    font-variation-settings: var(--font-mono-settings);
    font-size: var(--fs-2xs);
    color: var(--muted);
  }
  .specimen-blurb {
    margin-top: 3px;
    font-size: var(--fs-2xs);
    line-height: 1.4;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .specimen-check {
    position: absolute;
    top: 10px;
    right: 10px;
    display: grid;
    place-items: center;
    width: 16px;
    height: 16px;
    border-radius: 50%;
    background: var(--accent-fill);
    color: var(--on-accent);
  }

  .size-control {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
  }
  .size-btn {
    width: auto;
    padding: 0 10px;
    gap: 6px;
    font-size: var(--fs-xs);
  }
  .size-pct {
    font-size: var(--fs-2xs);
    color: var(--muted);
  }
  .size-btn.active .size-pct {
    color: var(--text-soft);
  }

  .perm {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
    justify-content: flex-end;
  }

  .update {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 14px 0;
    align-items: flex-start;
  }
  .update-head {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }
  .update-available {
    font-size: var(--fs-sm);
    font-weight: 500;
  }
  .notes {
    margin: 0;
    max-height: 180px;
    overflow: auto;
    width: 100%;
    padding: 10px 12px;
    background: var(--sunken);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    font-family: var(--mono);
    font-variation-settings: var(--font-mono-settings);
    font-size: var(--fs-xs);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    color: var(--text-soft);
  }
  .update-ok,
  .update-err {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 12px 0;
    font-size: var(--fs-xs);
  }
  .update-ok {
    color: var(--ok);
  }
  .update-err {
    color: var(--danger);
    overflow-wrap: anywhere;
  }

  /* ---- Responsive collapse for compact viewports ---- */
  @media (max-width: 740px) {
    .settings-shell {
      flex-direction: column;
    }
    .rail {
      width: 100%;
      flex-direction: row;
      align-items: center;
      border-right: 0;
      border-bottom: 1px solid var(--border);
      padding: 10px 14px;
      gap: 10px;
      overflow-x: auto;
      overflow-y: hidden;
    }
    .rail-head,
    .save-hint {
      display: none;
    }
    .rail-tabs {
      flex-direction: row;
      gap: 4px;
      flex: none;
    }
    .rail-tab {
      width: auto;
      padding: 6px 10px;
      white-space: nowrap;
    }
    .content {
      padding: 20px 16px 48px;
    }
  }
</style>
