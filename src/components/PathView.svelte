<script lang="ts">
  import { onDestroy, onMount, untrack } from "svelte";
  import {
    app,
    deletePath,
    goView,
    openInPath,
    openPlantPath,
    refreshPathProgress,
    setPageInPath,
  } from "../lib/state.svelte";
  import { exportPrintablePathFile } from "../lib/exports";
  import { pathGrowth, wasCelebrated, markCelebrated } from "../lib/grove";
  import { celebrate } from "../lib/celebrate";
  import { treeStage } from "../lib/tree";
  import { t, type MessageKey } from "../lib/i18n.svelte";
  import Icon from "../lib/Icon.svelte";
  import PageIcon from "./PageIcon.svelte";
  import VitalityLeaf from "./VitalityLeaf.svelte";
  import PathTree from "./PathTree.svelte";
  import TreeHero3D from "./TreeHero3D.svelte";

  const GROW_MS = 1200;

  const id = untrack(() => app.pathView);
  const path = $derived(app.paths.find((p) => p.id === id) ?? null);
  const growth = $derived(id ? pathGrowth(id) : { read: 0, total: 0, mature: false, next: null });
  const pct = $derived(growth.total > 0 ? Math.round((growth.read / growth.total) * 100) : 0);
  const readSet = $derived(new Set(id ? (app.pathProgress[id]?.read ?? []) : []));
  const byId = $derived(new Map(app.library.map((p) => [p.id, p])));
  const rows = $derived(
    (path?.pages ?? []).map((pageId, i) => {
      const meta = byId.get(pageId) ?? null;
      return {
        pageId,
        i,
        meta,
        title: meta ? meta.title || t("common.untitled") : null,
        state: !meta ? "missing" : readSet.has(pageId) ? "read" : pageId === growth.next ? "next" : "todo",
      } as const;
    }),
  );
  const nextTitle = $derived(rows.find((r) => r.pageId === growth.next)?.title ?? null);
  const firstTitle = $derived(rows[0]?.title ?? rows[0]?.pageId ?? null);
  const stage = $derived(t(`tree.stage.${treeStage(growth.read, growth.total)}` as MessageKey));

  // The maturity moment plays once per path: decided when the view opens.
  const playMoment = untrack(() => !!id && pathGrowth(id).mature && !wasCelebrated(id));
  let momentDone = $state(false);
  let prefer3d = $state(true);
  let hero3d = $state(false);
  let can3d = $state(false);
  let planted = $state(false);
  let removingId = $state<string | null>(null);
  let stageEl = $state<HTMLElement | null>(null);
  let timer: ReturnType<typeof setTimeout> | undefined;

  function onHeroActive(on: boolean) {
    hero3d = on;
    if (on) can3d = true;
  }

  function setVisualMode(mode: "2d" | "3d") {
    prefer3d = mode === "3d";
    if (!prefer3d) hero3d = false;
  }

  onMount(() => {
    // Planting is a discrete act, so it drops once and never celebrates.
    if (id && app.justPlanted === id) {
      planted = true;
      app.justPlanted = null;
    }
    if (!playMoment || !id) return;
    const pathId = id;
    timer = setTimeout(() => {
      momentDone = true;
      markCelebrated(pathId);
      const r = stageEl?.getBoundingClientRect();
      void celebrate(r ? { x: r.left + r.width / 2, y: r.top + r.height * 0.4 } : undefined);
    }, GROW_MS);
  });
  onDestroy(() => clearTimeout(timer));

  let highlight = $state<number | null>(null);
  let rowEls: Array<HTMLButtonElement | null> = [];

  function open(pageId: string) {
    if (path) void openInPath(path.id, pageId);
  }
  function openIndex(i: number) {
    const r = rows[i];
    if (r?.meta) open(r.pageId);
  }
  function primary() {
    if (!path) return;
    const target = growth.mature ? path.pages.find((p) => byId.has(p)) : growth.next;
    if (target) open(target);
  }

  async function removeStep(pageId: string) {
    if (!path || removingId) return;
    removingId = pageId;
    try {
      await setPageInPath(path.id, pageId, false);
      void refreshPathProgress();
    } finally {
      removingId = null;
    }
  }

  async function removePath() {
    if (!path) return;
    const ok = await deletePath(path.id);
    if (ok) void goView("today");
  }

  function onTrailKey(e: KeyboardEvent) {
    if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
    const current = rowEls.findIndex((el) => el === document.activeElement);
    const step = e.key === "ArrowDown" ? 1 : -1;
    for (let i = current + step; i >= 0 && i < rows.length; i += step) {
      if (rows[i].meta) {
        e.preventDefault();
        rowEls[i]?.focus();
        return;
      }
    }
    e.preventDefault();
  }

  function onWindowKey(e: KeyboardEvent) {
    if (e.key !== "Enter" || e.defaultPrevented || e.metaKey || e.ctrlKey || e.altKey) return;
    const el = document.activeElement;
    if (
      el &&
      el !== document.body &&
      el.tagName !== "MAIN" &&
      !el.classList.contains("pane") &&
      !el.classList.contains("view-scroll")
    ) {
      return;
    }
    e.preventDefault();
    primary();
  }
</script>

<svelte:window onkeydown={onWindowKey} />

<div class="view-shell">
  <header class="view-bar">
    <div class="bar-left">
      <button
        type="button"
        class="btn btn-ghost btn-sm bar-back"
        title={t("paths.view.back")}
        onclick={() => void goView("today")}
      >
        <Icon name="arrow-left" size={14} />
        <span>{t("sidebar.today")}</span>
      </button>
      <span class="bar-sep" aria-hidden="true">/</span>
      <span class="bar-crumb">{t("paths.view.eyebrow")}</span>
      {#if path}
        <span class="bar-sep" aria-hidden="true">/</span>
        <span class="bar-name ellipsis">{path.name}</span>
        <span class="bar-stage" class:mature={growth.mature}>{stage}</span>
      {/if}
    </div>

    {#if path}
      <div class="bar-right">
        {#if can3d}
          <div class="seg" role="group" aria-label="Visualization mode">
            <button
              type="button"
              class="seg-btn mode-btn"
              class:active={!prefer3d}
              onclick={() => setVisualMode("2d")}
            >
              2D
            </button>
            <button
              type="button"
              class="seg-btn mode-btn"
              class:active={prefer3d}
              onclick={() => setVisualMode("3d")}
            >
              3D
            </button>
          </div>
        {/if}

        <button type="button" class="btn btn-sm" onclick={() => openPlantPath({ pathId: path.id })}>
          <Icon name="list-checks" size={13} />
          <span>{t("paths.view.addPages")}</span>
        </button>

        <button
          type="button"
          class="btn btn-sm"
          title={t("path.exportBooklet")}
          onclick={() => void exportPrintablePathFile({ id: path.id, name: path.name }, true)}
        >
          <Icon name="printer" size={13} />
          <span class="hide-narrow">{t("path.exportBooklet")}</span>
        </button>

        <button
          type="button"
          class="btn btn-ghost btn-icon btn-sm bar-delete"
          title={t("paths.delete")}
          aria-label={t("paths.delete")}
          onclick={() => void removePath()}
        >
          <Icon name="trash-2" size={14} />
        </button>
      </div>
    {/if}
  </header>

  <div class="view-scroll pane">
    <div class="view-container path-inner">
      {#if !path}
        <div class="gone">
          <span class="empty-icon"><Icon name="tree-structure" size={20} /></span>
          <p class="display gone-title">{t("paths.view.notFound")}</p>
          <button class="btn btn-primary btn-sm" onclick={() => void goView("today")}>{t("paths.view.back")}</button>
        </div>
      {:else}
        <header class="journey-head">
          <div class="head-top">
            <div class="head-copy">
              <div class="head-kicker">
                <span class="head-label">{t("paths.view.eyebrow")}</span>
                {#if growth.mature}
                  <span class="mature-note">
                    <Icon name="circle-check" size={12} />
                    {t("paths.view.fullyGrown")}
                  </span>
                {/if}
              </div>
              <h1 class="display">{path.name}</h1>
              {#if path.description}
                <p class="desc">{path.description}</p>
              {/if}
            </div>

            {#if rows.length > 0 && (growth.mature || growth.next)}
              <div class="head-cta">
                <button class="btn btn-primary primary-cta" onclick={primary}>
                  <span class="ellipsis">
                    {growth.mature ? t("paths.view.again") : t("paths.view.continue", { title: nextTitle ?? "" })}
                  </span>
                  <Icon name="chevron-right" size={14} />
                </button>
              </div>
            {/if}
          </div>

          <div class="progress-block">
            <div class="progress-meta">
              <span class="progress-stage">{stage}</span>
              {#if growth.total > 0}
                <span class="progress-nums mono-num">
                  <strong>{growth.read} / {growth.total}</strong> {t("paths.view.pagesRead")}
                  <span class="dot" aria-hidden="true">·</span>
                  <span class="pct">{pct}%</span>
                </span>
              {/if}
            </div>
            <div class="progress-track" role="progressbar" aria-valuenow={pct} aria-valuemin={0} aria-valuemax={100}>
              <div class="progress-fill" class:mature={growth.mature} style:width={`${pct}%`}></div>
            </div>
          </div>

          {#if planted}
            <div class="planted" role="status">
              <span class="planted-icon" aria-hidden="true">
                <Icon name="sparkle" size={14} />
              </span>
              <div class="planted-copy">
                <p class="planted-title">{t("paths.view.planted")}</p>
                {#if firstTitle}
                  <p class="planted-body">{t("paths.view.plantedBody", { title: firstTitle })}</p>
                {/if}
              </div>
            </div>
          {/if}
        </header>

        <div class="hero">
          <div class="stage" bind:this={stageEl}>
            <div class="stage-hud">
              <span class="hud-label mono-num">{stage} · {pct}%</span>
              {#if can3d}
                <div class="seg hud-seg" role="group" aria-label="Canvas mode">
                  <button
                    type="button"
                    class="seg-btn mode-btn"
                    class:active={!prefer3d}
                    onclick={() => setVisualMode("2d")}
                  >
                    2D
                  </button>
                  <button
                    type="button"
                    class="seg-btn mode-btn"
                    class:active={prefer3d}
                    onclick={() => setVisualMode("3d")}
                  >
                    3D
                  </button>
                </div>
              {/if}
            </div>

            <div class="tree">
              <span class="tree-seed" class:drop={planted} class:hero3d={prefer3d && hero3d}>
                <span class="tree-fallback" aria-hidden={prefer3d && hero3d ? "true" : undefined}>
                  <PathTree
                    seed={path.id}
                    read={growth.read}
                    total={growth.total}
                    size={360}
                    detail="full"
                    animate
                    growOnMount={playMoment}
                    {highlight}
                    onlimbclick={openIndex}
                    label={path.name}
                  />
                </span>
                {#if prefer3d}
                  {#key path.id}
                    <TreeHero3D
                      seed={path.id}
                      read={growth.read}
                      total={growth.total}
                      size={360}
                      label={path.name}
                      {highlight}
                      onlimbclick={openIndex}
                      animate
                      entrance={playMoment}
                      onactive={onHeroActive}
                    />
                  {/key}
                {/if}
              </span>
            </div>

            {#if playMoment && momentDone}
              <div class="grown" role="status">
                <p class="grown-title">{t("paths.view.grownTitle")}</p>
                <p class="grown-body">{t("paths.view.grownBody", { name: path.name })}</p>
              </div>
            {/if}

            {#if rows.length === 0}
              <p class="hint">{t("paths.view.emptyHint")}</p>
              <button class="btn btn-primary empty-pick" onclick={() => openPlantPath({ pathId: path.id })}>
                <Icon name="plus" size={14} />
                {t("paths.view.pick")}
              </button>
            {/if}
          </div>

          {#if rows.length > 0}
            <section class="curriculum">
              <div class="curr-head">
                <h2 class="curr-title">{t("paths.view.trail")}</h2>
                <span class="curr-count mono-num">{growth.read} / {growth.total}</span>
              </div>

              <ol class="trail" aria-label={t("paths.view.trail")}>
                {#each rows as r (r.pageId)}
                  <li class="step {r.state}">
                    <div class="step-shell">
                      <button
                        class="row"
                        bind:this={rowEls[r.i]}
                        disabled={r.state === "missing"}
                        aria-current={r.state === "next" ? "step" : undefined}
                        title={r.state === "missing" ? t("paths.missing") : undefined}
                        onclick={() => open(r.pageId)}
                        onkeydown={onTrailKey}
                        onmouseenter={() => (highlight = r.i)}
                        onmouseleave={() => (highlight = null)}
                        onfocus={() => (highlight = r.i)}
                        onblur={() => (highlight = null)}
                      >
                        <span class="node" aria-hidden="true">
                          {#if r.state === "read"}
                            <Icon name="check" size={10} />
                          {:else if r.state === "next"}
                            <span class="node-core"></span>
                          {/if}
                        </span>

                        <span class="num mono-num">{String(r.i + 1).padStart(2, "0")}</span>

                        {#if r.meta}
                          <span class="step-icon">
                            <PageIcon page={r.meta} size={13} />
                          </span>
                        {/if}

                        <span class="step-body">
                          <span class="title ellipsis">{r.title ?? r.pageId}</span>
                          {#if r.meta && (r.meta.folder || r.meta.tags.length > 0)}
                            <span class="step-sub">
                              {#if r.meta.folder}
                                <span class="step-folder ellipsis">
                                  <Icon name="folder" size={10} />
                                  {r.meta.folder}
                                </span>
                              {/if}
                              {#each r.meta.tags.slice(0, 2) as tag (tag)}
                                <span class="chip step-tag">{tag}</span>
                              {/each}
                            </span>
                          {/if}
                        </span>

                        {#if r.state === "read"}
                          <span class="sr">{t("paths.view.readMark")}</span>
                        {/if}
                        {#if r.state === "next"}
                          <span class="next-chip">{t("paths.view.nextChip")}</span>
                        {/if}
                        {#if r.meta}
                          <span class="leaf"><VitalityLeaf meta={r.meta} size={14} /></span>
                        {/if}
                      </button>

                      <div class="row-actions">
                        {#if r.meta}
                          <button
                            type="button"
                            class="btn btn-ghost btn-icon row-act"
                            title={t("common.open")}
                            aria-label={t("common.open")}
                            onclick={() => open(r.pageId)}
                          >
                            <Icon name="chevron-right" size={13} />
                          </button>
                        {/if}
                        <button
                          type="button"
                          class="btn btn-ghost btn-icon row-act row-act-remove"
                          title={t("paths.remove")}
                          aria-label={t("paths.remove")}
                          disabled={removingId === r.pageId}
                          onclick={() => void removeStep(r.pageId)}
                        >
                          <Icon name="x" size={12} />
                        </button>
                      </div>
                    </div>
                  </li>
                {/each}
              </ol>
            </section>
          {/if}
        </div>
      {/if}
    </div>
  </div>
</div>

<style>
  /* -------------------------------------------------------------- top bar */

  .bar-left {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }

  .bar-back {
    padding: 0 8px;
  }

  .bar-sep {
    color: var(--border-hover);
    font-size: var(--fs-xs);
    user-select: none;
  }

  .bar-crumb {
    font-size: var(--fs-xs);
    color: var(--muted);
    white-space: nowrap;
  }

  .bar-name {
    font-size: var(--fs-sm);
    font-weight: 500;
    color: var(--text);
    max-width: 240px;
  }

  .bar-stage {
    font-size: var(--fs-2xs);
    color: var(--muted);
    padding-left: 8px;
    border-left: 1px solid var(--border);
    white-space: nowrap;
  }

  .bar-stage.mature {
    color: var(--ok);
  }

  .bar-right {
    margin-left: auto;
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .mode-btn {
    min-width: 30px;
    font-family: var(--mono);
    font-size: 10.5px;
    font-weight: 500;
  }

  .bar-delete:hover:not(:disabled) {
    color: var(--danger);
    background: var(--danger-soft);
    border-color: var(--danger-border);
  }

  /* --------------------------------------------------------------- layout */

  .path-inner {
    display: flex;
    flex-direction: column;
    gap: 28px;
    container: pathview / inline-size;
  }

  /* -------------------------------------------------------- journey header */

  .journey-head {
    display: flex;
    flex-direction: column;
    gap: 18px;
    padding-bottom: 22px;
    border-bottom: 1px solid var(--border);
  }

  .head-top {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 20px;
    flex-wrap: wrap;
  }

  .head-copy {
    flex: 1;
    min-width: 220px;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .head-kicker {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .head-label {
    font-size: var(--fs-xs);
    font-weight: 500;
    color: var(--muted);
  }

  .mature-note {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: var(--fs-xs);
    font-weight: 500;
    color: var(--ok);
  }

  .journey-head h1 {
    font-size: var(--fs-3xl);
    margin: 0;
  }

  .desc {
    margin: 2px 0 0;
    max-width: 64ch;
    color: var(--text-soft);
    font-size: var(--fs-sm);
  }

  .head-cta {
    flex: none;
    display: flex;
    align-items: center;
  }

  .primary-cta {
    max-width: 340px;
    min-height: 34px;
    padding: 0 14px;
    overflow: hidden;
    box-shadow: none;
  }

  .primary-cta .ellipsis {
    min-width: 0;
  }

  .progress-block {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .progress-meta {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    font-size: var(--fs-xs);
    flex-wrap: wrap;
  }

  .progress-stage {
    font-weight: 500;
    color: var(--text-soft);
  }

  .progress-nums {
    color: var(--muted);
  }

  .progress-nums strong {
    color: var(--text);
    font-weight: 600;
  }

  .progress-nums .dot {
    margin: 0 4px;
  }

  .progress-nums .pct {
    color: var(--text);
    font-weight: 500;
  }

  .progress-track {
    height: 2px;
    background: var(--border);
    overflow: hidden;
  }

  .progress-fill {
    height: 100%;
    background: var(--accent);
    transition: width var(--t-slow) var(--ease-out);
  }

  .progress-fill.mature {
    background: var(--ok);
  }

  .planted {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    padding: 10px 14px;
    border-left: 2px solid var(--border-strong);
    background: var(--raised);
    animation: planted-in var(--t-enter) var(--ease-out) both;
  }

  .planted-icon {
    flex: none;
    display: inline-flex;
    align-items: center;
    padding-top: 2px;
    color: var(--muted-strong);
  }

  .planted-copy {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .planted-title {
    margin: 0;
    font-size: var(--fs-sm);
    font-weight: 600;
    color: var(--text);
  }

  .planted-body {
    margin: 0;
    font-size: var(--fs-xs);
    color: var(--text-soft);
  }

  @keyframes planted-in {
    from {
      opacity: 0;
      transform: translateY(4px);
    }
  }

  /* ------------------------------------------------------------ split pane */

  .hero {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 24px;
    align-items: start;
  }

  @container pathview (min-width: 820px) {
    .hero {
      grid-template-columns: minmax(0, 1fr) minmax(0, 1.2fr);
      gap: 28px;
    }
    .stage {
      position: sticky;
      top: 20px;
    }
    .curriculum {
      padding-left: 28px;
      border-left: 1px solid var(--border);
    }
  }

  /* --------------------------------------------------------- visual canvas */

  .stage {
    position: relative;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: flex-end;
    min-height: 430px;
    padding: 48px 18px 22px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--raised);
    overflow: hidden;
  }

  .stage-hud {
    position: absolute;
    top: 12px;
    left: 14px;
    right: 12px;
    z-index: 3;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    pointer-events: none;
  }

  .hud-label {
    font-size: var(--fs-2xs);
    color: var(--muted);
    pointer-events: auto;
  }

  .hud-seg {
    pointer-events: auto;
    background: var(--surface);
  }

  .tree {
    width: min(100%, 360px);
    color: var(--muted-strong);
  }

  .tree-seed {
    display: block;
    position: relative;
    width: fit-content;
    margin: 0 auto;
    transform-origin: 50% 92%;
  }

  .tree-fallback {
    display: block;
  }

  .tree-seed :global(svg.tree) {
    transition: opacity 280ms ease;
  }

  .tree-seed.hero3d :global(svg.tree) {
    opacity: 0;
    pointer-events: none;
  }

  .tree-seed.drop {
    animation: seed-drop 380ms var(--ease-out) both;
  }

  @keyframes seed-drop {
    from {
      opacity: 0;
      transform: translateY(-10px) scale(0.94);
    }
    to {
      opacity: 1;
      transform: translateY(0) scale(1);
    }
  }

  .empty-pick {
    margin-top: 12px;
  }

  .grown {
    position: absolute;
    bottom: 12px;
    left: 12px;
    right: 12px;
    padding: 10px 14px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border-strong);
    background: var(--surface);
    text-align: center;
    pointer-events: none;
    animation: grown-in var(--t-enter) var(--ease-out) both;
  }

  .grown-title {
    margin: 0;
    font-family: var(--font-display);
    font-variation-settings: var(--font-display-settings);
    font-size: var(--fs-md);
    font-weight: 600;
    letter-spacing: -0.02em;
    color: var(--text);
  }

  .grown-body {
    margin: 2px 0 0;
    font-size: var(--fs-xs);
    color: var(--text-soft);
  }

  @keyframes grown-in {
    from {
      opacity: 0;
      transform: translateY(4px);
    }
  }

  .hint {
    margin: 12px 0 0;
    max-width: 38ch;
    text-align: center;
    font-size: var(--fs-sm);
    color: var(--muted);
  }

  /* ------------------------------------------------------------ curriculum */

  .curriculum {
    display: flex;
    flex-direction: column;
  }

  .curr-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 0 2px 10px;
    border-bottom: 1px solid var(--border);
  }

  .curr-title {
    margin: 0;
    font-size: var(--fs-xs);
    font-weight: 500;
    color: var(--muted);
  }

  .curr-count {
    font-size: var(--fs-2xs);
    color: var(--muted);
  }

  .trail {
    list-style: none;
    margin: 0;
    padding: 0;
  }

  .step {
    position: relative;
    border-bottom: 1px solid var(--border-subtle);
  }

  /* Subtle 1px vertical timeline rail */
  .step::before {
    content: "";
    position: absolute;
    left: 19px;
    top: 0;
    bottom: 0;
    width: 1px;
    background: var(--border);
    z-index: 1;
    pointer-events: none;
  }

  .step.read::before {
    background: var(--border-strong);
  }

  .step:first-child::before {
    top: 50%;
  }

  .step:last-child::before {
    bottom: 50%;
  }

  .step:only-child::before {
    display: none;
  }

  .step-shell {
    position: relative;
    display: flex;
    align-items: center;
    transition: background var(--t-fast) var(--ease-out);
  }

  .step-shell:hover,
  .step-shell:focus-within {
    background: var(--surface-hover);
  }

  .step.next .step-shell {
    background: var(--surface-active);
  }

  .row {
    position: relative;
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 11px 8px 11px 10px;
    border: 0;
    background: transparent;
    color: var(--text);
    font: inherit;
    font-size: var(--fs-sm);
    text-align: left;
    cursor: pointer;
  }

  .row:focus-visible {
    outline: 1.5px solid var(--focus-ring);
    outline-offset: -2px;
  }

  .row:disabled {
    cursor: default;
    opacity: 0.45;
  }

  .row:active {
    scale: 1;
  }

  .node {
    position: relative;
    z-index: 2;
    flex: none;
    display: grid;
    place-items: center;
    width: 18px;
    height: 18px;
    box-sizing: border-box;
    border-radius: 50%;
    border: 1px solid var(--border-strong);
    background: var(--bg);
    color: var(--text);
    transition:
      background var(--t-fast) var(--ease-out),
      border-color var(--t-fast) var(--ease-out);
  }

  .read .node {
    background: var(--surface-active);
    border-color: var(--border-strong);
    color: var(--text);
  }

  .next .node {
    border-color: var(--accent);
    background: var(--bg);
  }

  .node-core {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--accent);
  }

  .todo .row:hover .node {
    border-color: var(--border-hover);
  }

  .missing .node {
    border-style: dashed;
  }

  .num {
    flex: none;
    min-width: 20px;
    font-size: var(--fs-2xs);
    font-weight: 500;
    color: var(--muted);
    text-align: right;
  }

  .next .num {
    color: var(--text);
    font-weight: 600;
  }

  .step-icon {
    flex: none;
    display: inline-flex;
    align-items: center;
  }

  .step-body {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .title {
    color: var(--text);
  }

  .read .title {
    color: var(--text-soft);
  }

  .missing .title {
    text-decoration: line-through;
    color: var(--muted);
  }

  .next .title {
    font-weight: 600;
    color: var(--text);
  }

  .step-sub {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    flex-wrap: wrap;
  }

  .step-folder {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    font-size: 10.5px;
    color: var(--muted);
    max-width: 180px;
  }

  .step-tag {
    font-size: 10px;
    padding: 0 5px;
    line-height: 1.4;
  }

  .next-chip {
    flex: none;
    padding: 1px 6px;
    border-radius: var(--radius-xs);
    border: 1px solid var(--border-strong);
    background: var(--surface);
    color: var(--text);
    font-size: var(--fs-2xs);
    font-weight: 500;
    line-height: 1.5;
    white-space: nowrap;
  }

  .leaf {
    flex: none;
    display: inline-flex;
  }

  .row-actions {
    flex: none;
    display: flex;
    align-items: center;
    gap: 2px;
    padding-right: 6px;
    opacity: 0;
    transition: opacity var(--t-fast) var(--ease-out);
  }

  .step-shell:hover .row-actions,
  .step-shell:focus-within .row-actions {
    opacity: 1;
  }

  .row-act {
    width: 24px;
    height: 24px;
    min-height: 24px;
  }

  .row-act-remove:hover:not(:disabled) {
    color: var(--danger);
    background: var(--danger-soft);
  }

  .sr {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
  }

  /* ------------------------------------------------------------- not found */

  .gone {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    text-align: center;
    gap: 12px;
    padding: 64px 24px;
    border-top: 1px solid var(--border);
    border-bottom: 1px solid var(--border);
  }

  .gone-title {
    margin: 0;
    font-size: var(--fs-xl);
    color: var(--text-soft);
  }

  @media (max-width: 720px) {
    .hide-narrow {
      display: none;
    }
    .row-actions {
      opacity: 1;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .grown,
    .planted,
    .tree-seed.drop {
      animation: none;
    }
    .tree-seed :global(svg.tree) {
      transition: none;
    }
  }
</style>
