<script lang="ts">
  import { open } from "@tauri-apps/plugin-dialog";
  import { fly } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import { api } from "../lib/api";
  import { app, reloadPages, toast } from "../lib/state.svelte";
  import Icon from "../lib/Icon.svelte";
  import Logo from "../lib/Logo.svelte";
  import { t } from "../lib/i18n.svelte";

  /** Welcome, then choose/create, then opening. */
  let step = $state<0 | 1 | 2>(0);
  let name = $state("Herbarium");
  /** Start a new vault with the sample pages and their reading path. */
  let withSamples = $state(true);
  let busy = $state<"create" | "open" | null>(null);
  let error = $state("");
  let pendingName = $state("");
  let nameEl: HTMLInputElement | undefined = $state();

  // The step entering gets the focus, so Enter and Tab always continue naturally.
  $effect(() => {
    if (step === 1) queueMicrotask(() => nameEl?.focus());
  });

  function begin() {
    step = 1;
    error = "";
  }

  function back() {
    if (busy) return;
    step = 0;
    error = "";
  }

  /** Enter moves from the welcome card to the vault choices. */
  function onKeydown(e: KeyboardEvent) {
    if (step !== 0 || e.key !== "Enter") return;
    if ((e.target as HTMLElement | null)?.closest("button, input, select, textarea, a")) return;
    e.preventDefault();
    begin();
  }

  async function createNew() {
    if (busy) return;
    error = "";
    let parent: string | string[] | null;
    try {
      parent = await open({
        directory: true,
        title: t("onboard.createDialog"),
      });
    } catch (e) {
      error = String(e);
      return;
    }
    if (typeof parent !== "string") return;
    const folderName = name.trim() || "Herbarium";
    pendingName = folderName;
    busy = "create";
    step = 2;
    try {
      app.config = await api.createVault(parent, folderName);
      if (withSamples) {
        try {
          await api.addSamples();
        } catch (e) {
          console.error(e);
        }
      }
      await reloadPages();
      toast(t("toast.vaultCreated", { name: folderName }), "success");
    } catch (e) {
      error = String(e);
      step = 1;
    } finally {
      busy = null;
    }
  }

  async function openExisting() {
    if (busy) return;
    error = "";
    let picked: string | string[] | null;
    try {
      picked = await open({
        directory: true,
        title: t("onboard.openDialog"),
      });
    } catch (e) {
      error = String(e);
      return;
    }
    if (typeof picked !== "string") return;
    pendingName = picked;
    busy = "open";
    step = 2;
    try {
      app.config = await api.setVault(picked);
      await reloadPages();
      toast(t("toast.vaultOpened"), "success");
    } catch (e) {
      error = String(e);
      step = 1;
    } finally {
      busy = null;
    }
  }
</script>

<svelte:window onkeydown={onKeydown} />

<div class="onboard">
  <div class="stage">
    {#key step}
      <div
        class="step"
        class:welcome={step === 0}
        in:fly={{ x: 18, duration: 220, easing: cubicOut }}
        out:fly={{ x: -18, duration: 180, easing: cubicOut }}
      >
        {#if step === 0}
          <div class="brand-mark">
            <Logo size={44} animate />
          </div>
          <h1 class="display">{t("onboard.welcome")}</h1>
          <p class="lede">{t("onboard.intro")}</p>
          <button class="btn btn-primary continue" onclick={begin}>
            <span>{t("onboard.continue")}</span>
            <kbd class="kbd">↵</kbd>
          </button>
        {:else if step === 1}
          <div class="step-head">
            <div class="brand-mark"><Logo size={32} /></div>
            <h1 class="display">{t("onboard.vaultStepTitle")}</h1>
            <p class="lede">{t("onboard.vaultStepHint")}</p>
          </div>

          <div class="cards">
            <section class="option">
              <div class="option-head">
                <span class="option-icon"><Icon name="file-plus" size={16} /></span>
                <h2>{t("onboard.createTitle")}</h2>
              </div>
              <p>{t("onboard.createText")}</p>
              <div class="name-row">
                <input
                  bind:this={nameEl}
                  type="text"
                  aria-label={t("onboard.nameLabel")}
                  placeholder="Herbarium"
                  maxlength={60}
                  bind:value={name}
                  disabled={busy !== null}
                />
                <button class="btn btn-primary" onclick={createNew} disabled={busy !== null}>
                  {#if busy === "create"}
                    <span class="spinner"></span>
                  {:else}
                    <Icon name="plus" size={13} />
                  {/if}
                  {busy === "create" ? t("onboard.creating") : t("onboard.create")}
                </button>
              </div>
              <label class="samples">
                <input type="checkbox" bind:checked={withSamples} disabled={busy !== null} />
                <span>{t("onboard.samples")}</span>
              </label>
            </section>

            <section class="option">
              <div class="option-head">
                <span class="option-icon"><Icon name="folder-open" size={16} /></span>
                <h2>{t("onboard.openTitle")}</h2>
              </div>
              <p>{t("onboard.openText")}</p>
              <div class="name-row">
                <button class="btn open-btn" onclick={openExisting} disabled={busy !== null}>
                  {#if busy === "open"}
                    <span class="spinner"></span>
                  {:else}
                    <Icon name="folder" size={13} />
                  {/if}
                  {busy === "open" ? t("onboard.opening") : t("onboard.choose")}
                </button>
              </div>
            </section>
          </div>

          {#if error}
            <p class="error" role="alert">{error}</p>
          {/if}

          <button class="btn btn-ghost back" onclick={back} disabled={busy !== null}>
            <Icon name="arrow-left" size={13} />
            {t("common.back")}
          </button>
        {:else}
          <div class="brand-mark">
            <Logo size={44} animate />
          </div>
          <h1 class="display">{t("onboard.openingTitle")}</h1>
          <p class="lede">
            {busy === "create"
              ? t("onboard.openingCreate", { name: pendingName })
              : t("onboard.openingOpen")}
          </p>
          <p class="opening-status mono-num">
            <span class="spinner" aria-hidden="true"></span>
            <span>{busy === "create" ? t("onboard.creating") : t("onboard.opening")}</span>
          </p>
        {/if}
      </div>
    {/key}
  </div>

  <div class="dots" role="group" aria-label={t("onboard.stepsLabel")}>
    {#each [0, 1, 2] as i (i)}
      <span class="dot" class:active={step === i} class:past={step > i} aria-hidden="true"></span>
    {/each}
    <span class="sr-only">{t("onboard.stepOf", { current: step + 1, total: 3 })}</span>
  </div>
</div>

<style>
  .onboard {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 32px;
    height: 100%;
    padding: 48px 32px;
    overflow-y: auto;
    background: var(--bg);
  }

  /* Both steps share one cell: the outgoing one can leave while the new one enters. */
  .stage {
    display: grid;
    width: 100%;
    justify-items: center;
  }
  .stage > .step {
    grid-area: 1 / 1;
  }

  .step {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 14px;
    width: 100%;
    max-width: 720px;
    text-align: center;
  }
  .step.welcome {
    max-width: 480px;
  }

  .step-head {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 8px;
  }

  .brand-mark {
    display: grid;
    place-items: center;
    margin-bottom: 4px;
  }

  h1 {
    font-size: calc(var(--fs-2xl) * var(--display-size-adjust));
    letter-spacing: var(--display-tracking);
  }
  .welcome h1 {
    font-size: calc(var(--fs-3xl) * var(--display-size-adjust));
    letter-spacing: var(--display-tracking);
  }

  .lede {
    font-size: var(--fs-base);
    line-height: 1.55;
    color: var(--muted);
    max-width: 440px;
  }

  .continue {
    margin-top: 8px;
    min-height: 34px;
    padding: 0 16px;
    font-size: var(--fs-sm);
    gap: 8px;
  }

  .cards {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 340px));
    gap: 12px;
    justify-content: center;
    width: 100%;
    margin-top: 8px;
  }

  .option {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 20px;
    border-radius: var(--radius-md);
    border: 1px solid var(--border);
    background: var(--bg);
    text-align: left;
    transition: border-color var(--t-fast) var(--ease-out);
  }
  .option:hover {
    border-color: var(--border-strong);
  }

  .option-head {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .option-icon {
    flex: none;
    display: grid;
    place-items: center;
    width: 30px;
    height: 30px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--sunken);
    color: var(--text-soft);
  }

  h2 {
    font-family: var(--font-display);
    font-variation-settings: var(--font-display-settings);
    font-size-adjust: none;
    font-size: calc(var(--fs-md) * var(--display-size-adjust));
    font-weight: var(--display-weight);
    letter-spacing: var(--display-tracking);
    line-height: 1.25;
    color: var(--text);
  }

  .option p {
    flex: 1;
    font-size: var(--fs-sm);
    line-height: 1.5;
    color: var(--muted);
  }

  .name-row {
    display: flex;
    gap: 8px;
    margin-top: 6px;
  }

  .name-row input {
    flex: 1;
    min-width: 0;
  }
  .open-btn {
    width: 100%;
  }

  .samples {
    display: flex;
    align-items: center;
    gap: 8px;
    padding-top: 4px;
    font-size: var(--fs-xs);
    color: var(--text-soft);
    cursor: pointer;
    user-select: none;
  }
  .samples input[type="checkbox"] {
    accent-color: var(--accent);
    width: 14px;
    height: 14px;
    margin: 0;
  }

  .error {
    padding: 10px 14px;
    border: 1px solid var(--danger-border);
    border-radius: var(--radius);
    background: var(--danger-soft);
    color: var(--danger);
    font-size: var(--fs-sm);
    max-width: 520px;
    overflow-wrap: anywhere;
  }

  .back {
    margin-top: 2px;
  }

  .opening-status {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    font-size: var(--fs-xs);
    color: var(--muted);
    margin-top: 4px;
  }
  .opening-status .spinner {
    color: var(--muted-strong);
  }

  .dots {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .dot {
    width: 5px;
    height: 5px;
    border-radius: 999px;
    background: var(--border-strong);
    transition:
      width var(--t-med) var(--ease-out),
      background-color var(--t-fast) var(--ease-out);
  }
  .dot.past {
    background: var(--muted);
  }
  .dot.active {
    width: 18px;
    background: var(--text);
  }

  @media (max-width: 740px) {
    .cards {
      grid-template-columns: minmax(0, 420px);
    }
    h1,
    .welcome h1 {
      font-size: var(--fs-2xl);
    }
  }
</style>
