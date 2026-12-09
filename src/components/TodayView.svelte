<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { api } from "../lib/api";
  import {
    app,
    errorMessage,
    goAll,
    goView,
    openAi,
    openInPath,
    openPage,
    openPathView,
    openPlantPath,
    openSettings,
    reloadPages,
    showFolder,
    showTag,
    startReviewSession,
    toast,
  } from "../lib/state.svelte";
  import { dateFormat, fmtDate, plural, timeAgo } from "../lib/format";
  import { i18n, t, LOCALES, type MessageKey } from "../lib/i18n.svelte";
  import type { PageMeta, TodaySummary } from "../lib/types";
  import { vitality, type VitalityLevel } from "../lib/vitality";
  import { pathGrowth, wasCelebrated, markCelebrated } from "../lib/grove";
  import { celebrate } from "../lib/celebrate";
  import { isTypingTarget } from "../lib/typing";
  import { treeStage, type TreeStage } from "../lib/tree";
  import { folderLook, tagColor } from "../lib/appearance";
  import { reveal } from "../lib/reveal";
  import Icon from "../lib/Icon.svelte";
  import PageIcon from "./PageIcon.svelte";
  import VitalityLeaf from "./VitalityLeaf.svelte";

  let summary = $state<TodaySummary | null>(null);
  /** The shared statistics, kept current by the app's refreshes and pushed page events. */
  const stats = $derived(app.reviewStats);
  let error = $state<string | null>(null);

  const now = new Date();
  const hour = now.getHours();
  const greeting = $derived(
    hour < 5 ? t("today.evening") : hour < 12 ? t("today.morning") : hour < 18 ? t("today.afternoon") : t("today.evening"),
  );
  const dateLabel = $derived(
    now.toLocaleDateString(LOCALES[i18n.locale].bcp47, { weekday: "long", month: "short", day: "numeric" }),
  );

  async function load() {
    try {
      summary = await api.today();
      error = null;
    } catch (e) {
      error = errorMessage(e);
    }
  }

  // Refresh when the vault changes (saves, rescans, reviews elsewhere).
  $effect(() => {
    void app.vaultRevision;
    void app.library.length;
    void app.dueCount;
    void load();
  });

  async function addSamples() {
    try {
      await api.addSamples();
      await reloadPages(true);
      await load();
    } catch (e) {
      toast(errorMessage(e), "error");
    }
  }

  function yearsAgo(p: PageMeta): string {
    const then = new Date(p.createdAt);
    const years = now.getFullYear() - then.getFullYear();
    if (years >= 1 && then.getMonth() === now.getMonth()) return t("today.yearsAgo", { count: years });
    return fmtDate(p.createdAt);
  }

  /* ------------------------------------------------------------- vitality */

  const LEVELS: readonly VitalityLevel[] = ["thriving", "healthy", "thirsty", "wilting", "seed"];

  const LEVEL_LABEL: Record<VitalityLevel, MessageKey> = {
    thriving: "today.levelThriving",
    healthy: "today.levelHealthy",
    thirsty: "today.levelThirsty",
    wilting: "today.levelWilting",
    seed: "today.levelSeed",
  };

  /** Aligned with VitalityLeaf retention ring tokens. */
  const LEVEL_COLOR: Record<VitalityLevel, string> = {
    thriving: "var(--ok)",
    healthy: "var(--accent)",
    thirsty: "var(--warn)",
    wilting: "var(--danger)",
    seed: "var(--muted)",
  };

  const counts = $derived.by(() => {
    const c: Record<VitalityLevel, number> = { seed: 0, thriving: 0, healthy: 0, thirsty: 0, wilting: 0 };
    for (const p of app.library) c[vitality(p).level] += 1;
    return c;
  });
  const thirstyCount = $derived(counts.thirsty + counts.wilting);

  const garden = $derived.by(() => {
    return LEVELS.map((level) => ({ level, count: counts[level] })).filter((segment) => segment.count > 0);
  });

  const subline = $derived.by(() => {
    if (app.library.length === 0) {
      return summary ? t("today.subtitle", { pages: plural(summary.totalPages, "page") }) : "";
    }
    if (thirstyCount === 0) return t("today.allThriving");
    const thirsty = t("today.vitalityThirsty", { count: thirstyCount });
    if (counts.thriving === 0) return `${thirsty}.`;
    return `${thirsty}, ${t("today.vitalityThriving", { count: counts.thriving })}.`;
  });

  const rediscover = $derived(summary?.rediscover ?? null);
  const hasDue = $derived((summary?.dueTotal ?? 0) > 0);

  /** No paths yet but enough pages to build one: invite creating a reading path. */
  const showPlantInvite = $derived(app.paths.length === 0 && app.library.length >= 2);

  /* ----------------------------------------------------------------- paths */

  const GROVE_MAX = 6;
  const GROW_MS = 1200;

  interface GroveTree {
    id: string;
    name: string;
    read: number;
    total: number;
    mature: boolean;
    stage: TreeStage;
    nextPageId: string | null;
    nextPageTitle: string | null;
    position: number | null;
  }

  const continueByPath = $derived.by(() => {
    const map = new Map<string, { pageId: string; title: string; position: number; total: number }>();
    for (const c of summary?.continue ?? []) {
      map.set(c.pathId, {
        pageId: c.page.id,
        title: c.page.title,
        position: c.position,
        total: c.total,
      });
    }
    return map;
  });

  /** Active reading paths sorted by progress then name. */
  const grove = $derived.by(() => {
    const all: GroveTree[] = app.paths
      .map((p) => {
        const g = pathGrowth(p.id);
        const cont = continueByPath.get(p.id);
        return {
          id: p.id,
          name: p.name,
          read: g.read,
          total: g.total,
          mature: g.mature,
          stage: treeStage(g.read, g.total),
          nextPageId: cont?.pageId ?? null,
          nextPageTitle: cont?.title ?? null,
          position: cont?.position ?? null,
        };
      })
      .sort((a, b) => {
        // Active in-progress paths first, then by completion ratio and name.
        const aActive = a.nextPageId ? 1 : 0;
        const bActive = b.nextPageId ? 1 : 0;
        if (aActive !== bActive) return bActive - aActive;
        const pa = a.total > 0 ? a.read / a.total : 0;
        const pb = b.total > 0 ? b.read / b.total : 0;
        return pb - pa || a.name.localeCompare(b.name);
      });
    return {
      shown: all.slice(0, GROVE_MAX),
      hidden: Math.max(0, all.length - GROVE_MAX),
      overflow: all[GROVE_MAX]?.id ?? null,
    };
  });

  function openNextGrovePath() {
    if (grove.overflow) void openPathView(grove.overflow);
  }

  // One path may have matured since the last visit: celebrate once.
  const momentId = untrack(
    () => grove.shown.find((tree) => tree.mature && !wasCelebrated(tree.id))?.id ?? null,
  );
  let momentEl = $state<HTMLElement | null>(null);

  function trackMoment(node: HTMLElement, id: string) {
    if (id !== momentId) return;
    momentEl = node;
    return {
      destroy() {
        if (momentEl === node) momentEl = null;
      },
    };
  }

  $effect(() => {
    const el = momentEl;
    const id = momentId;
    if (!el || !id) return;
    const timer = setTimeout(() => {
      const r = el.getBoundingClientRect();
      void celebrate({ x: r.left + r.width / 2, y: r.top + r.height / 2 });
      markCelebrated(id);
    }, GROW_MS);
    return () => clearTimeout(timer);
  });

  /* ---------------------------------------------------------------- streak */

  const miniGarden = $derived(stats?.activity.slice(-28) ?? []);
  const MILESTONES: number[] = [3, 7, 14, 30, 50, 100, 365];
  const milestone = $derived(stats != null && MILESTONES.includes(stats.streak));

  /** Four weeks of reviews as a flat neutral-to-muted-cobalt ramp. */
  function dayTint(count: number): string {
    if (count <= 0) return "var(--sunken)";
    if (count === 1) return "color-mix(in srgb, var(--accent) 26%, var(--sunken))";
    if (count === 2) return "color-mix(in srgb, var(--accent) 58%, var(--sunken))";
    return "var(--accent)";
  }

  function weekday(day: string): string {
    return dateFormat("utcWeekday", { weekday: "narrow", timeZone: "UTC" }).format(new Date(`${day}T00:00:00Z`));
  }

  /* ------------------------------------------------------------------ ring */

  const RING_RADIUS = 15;
  const RING_LENGTH = 2 * Math.PI * RING_RADIUS;
  let ringReady = $state(false);
  let ringPlayed = false;

  $effect(() => {
    if (ringPlayed || !summary || !stats) return;
    ringPlayed = true;
    requestAnimationFrame(() => requestAnimationFrame(() => (ringReady = true)));
  });

  const ringProgress = $derived.by(() => {
    const done = stats?.reviewedToday ?? 0;
    const total = done + (summary?.dueTotal ?? 0);
    return total > 0 ? done / total : 0;
  });
  const ringOffset = $derived(RING_LENGTH * (1 - ringProgress));
  const ringLabel = $derived(
    stats && summary
      ? t("today.reviewProgress", { done: stats.reviewedToday, total: stats.reviewedToday + summary.dueTotal })
      : "",
  );

  /** Count a number up from its previous value in 500ms; instant with reduced motion. */
  function countUp(node: HTMLElement, value: number) {
    const reduced =
      typeof matchMedia === "function" && matchMedia("(prefers-reduced-motion: reduce)").matches;
    let shown = 0;
    let frame = 0;

    function paint(n: number) {
      shown = n;
      node.textContent = String(Math.round(n));
    }

    function run(to: number) {
      cancelAnimationFrame(frame);
      if (reduced) {
        paint(to);
        return;
      }
      const from = shown;
      const start = performance.now();
      const step = (at: number) => {
        const k = Math.min(1, (at - start) / 500);
        paint(from + (to - from) * (1 - Math.pow(1 - k, 3)));
        if (k < 1) frame = requestAnimationFrame(step);
        else paint(to);
      };
      frame = requestAnimationFrame(step);
    }

    run(value);
    return {
      update(next: number) {
        run(next);
      },
      destroy() {
        cancelAnimationFrame(frame);
      },
    };
  }

  /* -------------------------------------------------------------- keyboard */

  function onKeydown(e: KeyboardEvent) {
    if (e.key.toLowerCase() !== "r" || e.repeat) return;
    if (e.metaKey || e.ctrlKey || e.altKey || e.shiftKey) return;
    if (isTypingTarget(e.target)) return;
    if (app.paletteOpen || app.importOpen) return;
    if (document.querySelector('[aria-modal="true"]')) return;
    e.preventDefault();
    void startReviewSession();
  }

  onMount(() => {
    void load();
    window.addEventListener("keydown", onKeydown);
    return () => window.removeEventListener("keydown", onKeydown);
  });
</script>

<div class="view-shell">
  <div class="view-scroll">
    <div class="inner">
      <!-- Top Swiss Header + Borderless Typographic Stat Strip -->
      <header class="cmd-head">
        <div class="cmd-title-group">
          <div class="date-row">
            <span class="date-label">{dateLabel}</span>
            {#if milestone}
              <span class="chip chip-warn">{t("today.milestone")}</span>
            {/if}
          </div>
          <h1 class="display">{greeting}</h1>
          {#if subline}
            <p class="sub">{subline}</p>
          {/if}
        </div>

        {#if summary && stats && summary.totalPages > 0}
          <div class="stat-strip" aria-label={t("today.garden")}>
            <div class="stat-item">
              <span class="stat-label">{t("today.streakCard")}</span>
              <div class="stat-val">
                <span class="mono-num stat-num" use:countUp={stats.streak}></span>
                <span class="stat-unit">{t("today.streakLabel", { count: stats.streak })}</span>
              </div>
            </div>

            <span class="stat-rule" aria-hidden="true"></span>

            <div class="stat-item">
              <span class="stat-label">{t("sidebar.library")}</span>
              <div class="stat-val">
                <span class="mono-num stat-num">{summary.totalPages}</span>
                <span class="stat-unit">{plural(summary.totalPages, "page").replace(/^\d+\s*/, "")}</span>
              </div>
            </div>

            {#if garden.length > 0}
              <span class="stat-rule" aria-hidden="true"></span>
              <div class="stat-item stat-memory">
                <span class="stat-label">{t("graph.byVitality")}</span>
                <div class="mini-bar" aria-hidden="true">
                  {#each garden as segment (segment.level)}
                    <span
                      class="mini-seg"
                      title={`${t(LEVEL_LABEL[segment.level])}: ${segment.count}`}
                      style={`flex: ${segment.count} 1 0; background: ${LEVEL_COLOR[segment.level]}`}
                    ></span>
                  {/each}
                </div>
              </div>
            {/if}
          </div>
        {/if}
      </header>

      {#if error}
        <div class="notice notice-error" role="alert">
          <Icon name="info" size={15} />
          <span class="notice-text">{error}</span>
          <button type="button" class="btn btn-sm" onclick={load}>{t("boot.retry")}</button>
        </div>
      {:else if summary && summary.totalPages === 0}
        <section class="quickstart" use:reveal>
          <div class="quickstart-head">
            <h2 class="display">{t("today.emptyTitle")}</h2>
            <p>{t("today.emptyText")}</p>
          </div>
          <div class="ctas">
            <button type="button" class="cta" onclick={() => (app.aiImportOpen = true)}>
              <span class="cta-icon"><Icon name="files" size={15} /></span>
              <span class="cta-copy">
                <strong>{t("today.ctaExport")}</strong>
                <small>{t("today.ctaExportHint")}</small>
              </span>
              <span class="cta-arrow"><Icon name="chevron-right" size={13} /></span>
            </button>
            <button type="button" class="cta" onclick={() => void openSettings("capture")}>
              <span class="cta-icon"><Icon name="external-link" size={15} /></span>
              <span class="cta-copy">
                <strong>{t("today.ctaBrowser")}</strong>
                <small>{t("today.ctaBrowserHint")}</small>
              </span>
              <span class="cta-arrow"><Icon name="chevron-right" size={13} /></span>
            </button>
            <button type="button" class="cta" onclick={() => (app.importOpen = true)}>
              <span class="cta-icon"><Icon name="upload" size={15} /></span>
              <span class="cta-copy">
                <strong>{t("today.ctaFiles")}</strong>
                <small>{t("today.ctaFilesHint")}</small>
              </span>
              <span class="cta-arrow"><Icon name="chevron-right" size={13} /></span>
            </button>
            <button type="button" class="cta" onclick={addSamples}>
              <span class="cta-icon"><Icon name="sparkle" size={15} /></span>
              <span class="cta-copy">
                <strong>{t("today.ctaSamples")}</strong>
                <small>{t("today.ctaSamplesHint")}</small>
              </span>
              <span class="cta-arrow"><Icon name="chevron-right" size={13} /></span>
            </button>
          </div>
        </section>
      {:else if summary && stats}
        <!-- Priority Review Band (Flat hairline-bounded strip, zero card box) -->
        {#if hasDue}
          <section class="focus-band" use:reveal aria-label={t("sidebar.review")}>
            <div class="focus-top">
              <div class="focus-left">
                <div class="ring-wrap" role="img" aria-label={ringLabel}>
                  <svg class="ring" width="38" height="38" viewBox="0 0 38 38" aria-hidden="true">
                    <circle class="track" cx="19" cy="19" r={RING_RADIUS} />
                    <circle
                      class="arc"
                      cx="19"
                      cy="19"
                      r={RING_RADIUS}
                      stroke-dasharray={RING_LENGTH}
                      style={`stroke-dashoffset:${ringReady ? ringOffset : RING_LENGTH}`}
                    />
                  </svg>
                  <span class="ring-count mono-num" use:countUp={stats.reviewedToday}></span>
                </div>

                <div class="focus-copy">
                  <div class="due-line">
                    <span class="due-n mono-num" use:countUp={summary.dueTotal}></span>
                    <span class="due-label">{t("today.dueLabel", { count: summary.dueTotal })}</span>
                    <span class="focus-sep" aria-hidden="true">·</span>
                    <span class="focus-meta mono-num">{ringLabel}</span>
                  </div>
                </div>
              </div>

              <div class="focus-actions">
                <button type="button" class="btn btn-primary" onclick={() => void startReviewSession()}>
                  <Icon name="refresh-cw" size={13} />
                  <span>{t("review.start")}</span>
                  <kbd class="kbd">R</kbd>
                </button>
              </div>
            </div>

            {#if summary.due.length > 0}
              <div class="due-queue">
                {#each summary.due.slice(0, 5) as p (p.id)}
                  <button type="button" class="due-row" onclick={() => void openPage(p.id)}>
                    <VitalityLeaf meta={p} size={13} />
                    <span class="due-title ellipsis">{p.title || t("common.untitled")}</span>
                    {#if p.folder}
                      <span class="due-folder ellipsis">{p.folder}</span>
                    {/if}
                    <span class="row-arrow"><Icon name="chevron-right" size={12} /></span>
                  </button>
                {/each}
              </div>
            {/if}
          </section>
        {:else}
          <section class="focus-band caught-band" use:reveal aria-label={t("today.caughtUp")}>
            <div class="caught-left">
              <span class="caught-icon"><Icon name="circle-check" size={16} /></span>
              <div class="caught-copy">
                <span class="caught-title">{t("today.caughtUp")}</span>
                <span class="focus-sep" aria-hidden="true">·</span>
                <span class="caught-sub">{t("today.caughtUpText")}</span>
              </div>
            </div>
            <div class="caught-actions">
              <button type="button" class="btn btn-sm btn-ghost" onclick={() => (app.importOpen = true)}>
                <Icon name="plus" size={12} />
                <span>{t("list.import")}</span>
              </button>
              <button type="button" class="btn btn-sm btn-ghost" onclick={() => void goView("graph")}>
                <Icon name="share" size={12} />
                <span>{t("sidebar.graph")}</span>
              </button>
              <button type="button" class="btn btn-sm btn-ghost" onclick={() => void goAll()}>
                <Icon name="files" size={12} />
                <span>{t("sidebar.all")}</span>
              </button>
              <button type="button" class="btn btn-sm" onclick={() => openAi("ask")}>
                <Icon name="sparkle" size={12} />
                <span>{t("ai.tab.askVault")}</span>
              </button>
            </div>
          </section>
        {/if}

        <!-- Active Reading Paths (Hairline-divided borderless rows, zero card soup) -->
        {#if grove.shown.length > 0}
          <section class="paths-band" use:reveal>
            <div class="section-head">
              <h2>{t("sidebar.paths")}</h2>
              <div class="section-actions">
                {#if grove.overflow}
                  <button type="button" class="btn btn-xs btn-ghost" onclick={openNextGrovePath}>
                    {t("today.grove.more", { count: grove.hidden })}
                  </button>
                {/if}
                <button type="button" class="btn btn-xs btn-ghost" onclick={() => openPlantPath()}>
                  <Icon name="plus" size={11} />
                  <span>{t("today.plantCta")}</span>
                </button>
              </div>
            </div>

            <div class="paths-list">
              {#each grove.shown as tree (tree.id)}
                {@const pct = tree.total > 0 ? Math.min(1, tree.read / tree.total) : 0}
                <div class="path-row" class:mature={tree.mature} use:trackMoment={tree.id}>
                  <button
                    type="button"
                    class="path-main"
                    aria-label={t("today.grove.open", { name: tree.name })}
                    onclick={() => void openPathView(tree.id)}
                  >
                    <div class="path-head">
                      <span class="path-name ellipsis">{tree.name}</span>
                      <span class="path-step mono-num">
                        {#if tree.position != null}
                          {tree.position + 1}/{tree.total}
                        {:else}
                          {t("today.grove.read", { read: tree.read, total: tree.total })}
                        {/if}
                      </span>
                    </div>

                    <div class="path-bar-track" aria-hidden="true">
                      <span class="path-bar-fill" style={`transform: scaleX(${pct})`}></span>
                    </div>

                    <div class="path-sub">
                      {#if tree.nextPageTitle}
                        <span class="path-next ellipsis">{tree.nextPageTitle}</span>
                      {:else}
                        <span class="path-stage ellipsis">
                          {t(`tree.stage.${tree.stage}` as MessageKey)}
                        </span>
                      {/if}
                    </div>
                  </button>

                  {#if tree.nextPageId}
                    <button
                      type="button"
                      class="btn btn-xs btn-ghost path-go"
                      title={tree.nextPageTitle ?? tree.name}
                      onclick={() => void openInPath(tree.id, tree.nextPageId!)}
                    >
                      <span>{t("common.open")}</span>
                      <Icon name="chevron-right" size={11} />
                    </button>
                  {:else}
                    <button
                      type="button"
                      class="btn btn-xs btn-ghost path-go icon-only"
                      aria-label={t("today.grove.open", { name: tree.name })}
                      onclick={() => void openPathView(tree.id)}
                    >
                      <Icon name="chevron-right" size={12} />
                    </button>
                  {/if}
                </div>
              {/each}
            </div>
          </section>
        {:else if showPlantInvite}
          <section class="plant-strip" use:reveal>
            <div class="plant-left">
              <span class="plant-icon"><Icon name="tree-structure" size={15} /></span>
              <div>
                <h2 class="plant-title">{t("today.plantTitle")}</h2>
                <p class="plant-body">{t("today.plantBody")}</p>
              </div>
            </div>
            <button type="button" class="btn btn-sm" onclick={() => openPlantPath()}>
              <Icon name="plus" size={12} />
              <span>{t("today.plantCta")}</span>
              <kbd class="kbd">P</kbd>
            </button>
          </section>
        {/if}

        <!-- Asymmetric Two-Column Split (62% / 38%, separated by vertical hairline) -->
        <div class="workspace">
          <!-- Left: Recently Saved Flat Linear Rows -->
          <div class="col-primary">
            <section class="stream-section" use:reveal>
              <div class="section-head">
                <h2>{t("today.recent")}</h2>
                <button type="button" class="btn btn-xs btn-ghost" onclick={() => void goAll()}>
                  <span>{t("sidebar.all")}</span>
                  <Icon name="chevron-right" size={11} />
                </button>
              </div>

              <div class="stream-list">
                {#each summary.recent as p (p.id)}
                  <div class="stream-row">
                    <button type="button" class="stream-open" onclick={() => void openPage(p.id)}>
                      <PageIcon page={p} size={14} />
                      <span class="stream-copy">
                        <span class="stream-title ellipsis">{p.title || t("common.untitled")}</span>
                        {#if p.note}
                          <span class="stream-note ellipsis">{p.note}</span>
                        {/if}
                      </span>
                    </button>

                    <div class="stream-meta">
                      {#if p.folder}
                        <button
                          type="button"
                          class="meta-link folder-link"
                          style:color={folderLook(p.folder).color ? `var(--c-${folderLook(p.folder).color})` : undefined}
                          onclick={() => void showFolder(p.folder!)}
                        >
                          <Icon name="folder" size={10} />
                          <span class="ellipsis">{p.folder}</span>
                        </button>
                      {/if}
                      {#each p.tags.slice(0, 2) as tag (tag)}
                        <button
                          type="button"
                          class="meta-link tag-link"
                          data-color={tagColor(tag)}
                          onclick={() => void showTag(tag)}
                        >
                          #{tag}
                        </button>
                      {/each}
                      <span class="stream-signal"><VitalityLeaf meta={p} size={13} /></span>
                      <span class="stream-time mono-num">
                        {timeAgo(p.createdAt)}
                      </span>
                    </div>
                  </div>
                {/each}
              </div>
            </section>
          </div>

          <!-- Right: Memory Health, 28-Day Cadence, Rediscover & On This Day -->
          <div class="col-context">
            <section class="ctx-block" use:reveal>
              <div class="ctx-head">
                <h2>{t("graph.byVitality")}</h2>
                {#if thirstyCount > 0}
                  <button type="button" class="btn btn-xs btn-ghost" onclick={() => void startReviewSession()}>
                    <span>{t("today.water")}</span>
                    <Icon name="chevron-right" size={11} />
                  </button>
                {/if}
              </div>

              <div class="health-bar" aria-hidden="true">
                {#each garden as segment (segment.level)}
                  <span
                    class="health-seg"
                    style={`flex: ${segment.count} 1 0; background: ${LEVEL_COLOR[segment.level]}`}
                  ></span>
                {/each}
              </div>

              <ul class="legend">
                {#each garden as segment (segment.level)}
                  <li>
                    <span class="swatch" style={`background: ${LEVEL_COLOR[segment.level]}`}></span>
                    <span class="legend-name ellipsis">{t(LEVEL_LABEL[segment.level])}</span>
                    <span class="legend-count mono-num">{segment.count}</span>
                  </li>
                {/each}
              </ul>

              {#if miniGarden.length > 0}
                <div class="cadence">
                  <div class="cadence-head">
                    <span class="cadence-title">{t("today.streakCard")}</span>
                    <span class="longest mono-num">{t("today.longestStreak", { count: stats.longestStreak })}</span>
                  </div>
                  <div class="mini-garden" aria-hidden="true">
                    <div class="mini-head">
                      {#each miniGarden.slice(0, 7) as day (day.day)}
                        <span>{weekday(day.day)}</span>
                      {/each}
                    </div>
                    <div class="mini-grid">
                      {#each miniGarden as day, i (day.day)}
                        <span
                          class="cell"
                          class:today={i === miniGarden.length - 1}
                          style={`background:${dayTint(day.count)}`}
                        ></span>
                      {/each}
                    </div>
                  </div>
                </div>
              {/if}
            </section>

            {#if rediscover}
              <section class="ctx-block" use:reveal>
                <div class="ctx-head">
                  <h2>{t("today.rediscover")}</h2>
                  <VitalityLeaf meta={rediscover} size={13} />
                </div>
                <button type="button" class="feature-btn" onclick={() => void openPage(rediscover.id)}>
                  <h3 class="feature-title">{rediscover.title || t("common.untitled")}</h3>
                  {#if rediscover.note}
                    <p class="feature-note">{rediscover.note}</p>
                  {/if}
                </button>
                <div class="feature-foot">
                  <span class="feature-meta mono-num">
                    <span>{t("today.savedAgo", { when: timeAgo(rediscover.createdAt) })}</span>
                    {#if rediscover.folder}
                      <span aria-hidden="true">·</span>
                      <span class="ellipsis">{rediscover.folder}</span>
                    {/if}
                  </span>
                  <button type="button" class="btn btn-xs btn-ghost" onclick={() => void openPage(rediscover.id)}>
                    <span>{t("common.open")}</span>
                    <Icon name="chevron-right" size={11} />
                  </button>
                </div>
              </section>
            {/if}

            {#if summary.onThisDay.length > 0}
              <section class="ctx-block" use:reveal>
                <div class="ctx-head">
                  <h2>{t("today.onThisDay")}</h2>
                  <span class="mono-num ctx-count">{summary.onThisDay.length}</span>
                </div>
                <ul class="timeline">
                  {#each summary.onThisDay as p (p.id)}
                    <li>
                      <button type="button" class="timeline-row" onclick={() => void openPage(p.id)}>
                        <PageIcon page={p} size={13} />
                        <span class="timeline-title ellipsis">{p.title || t("common.untitled")}</span>
                        <span class="timeline-when mono-num">{yearsAgo(p)}</span>
                      </button>
                    </li>
                  {/each}
                </ul>
              </section>
            {/if}
          </div>
        </div>
      {:else}
        <div class="loading"><span class="spinner"></span></div>
      {/if}
    </div>
  </div>
</div>

<style>
  .inner {
    width: 100%;
    max-width: 1080px;
    margin: 0 auto;
    padding: 32px 36px 64px;
    display: flex;
    flex-direction: column;
    gap: 0;
    container: today / inline-size;
  }

  /* ---- Swiss Header & Borderless Typographic Stat Strip ---- */
  .cmd-head {
    display: flex;
    align-items: flex-end;
    justify-content: space-between;
    gap: 24px;
    flex-wrap: wrap;
    padding-bottom: 22px;
  }
  .cmd-title-group {
    display: flex;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
  }
  .date-row {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .date-label {
    font-size: var(--fs-xs);
    color: var(--muted);
    font-weight: 450;
  }
  .cmd-title-group h1 {
    font-size: var(--fs-2xl);
    font-weight: 560;
    letter-spacing: -0.025em;
    line-height: 1.15;
  }
  .sub {
    margin-top: 2px;
    color: var(--muted);
    font-size: var(--fs-sm);
  }

  .stat-strip {
    display: inline-flex;
    align-items: center;
    gap: 18px;
    flex-wrap: wrap;
    padding-bottom: 2px;
  }
  .stat-item {
    display: flex;
    flex-direction: column;
    gap: 3px;
  }
  .stat-label {
    font-size: 11px;
    font-weight: 450;
    color: var(--muted);
    line-height: 1.2;
  }
  .stat-val {
    display: flex;
    align-items: baseline;
    gap: 4px;
  }
  .stat-num {
    font-size: var(--fs-md);
    font-weight: 560;
    line-height: 1.1;
    color: var(--text);
  }
  .stat-unit {
    font-size: var(--fs-xs);
    color: var(--muted);
  }
  .stat-rule {
    width: 1px;
    height: 24px;
    background: var(--border);
  }
  .stat-memory {
    min-width: 96px;
  }
  .mini-bar {
    display: flex;
    gap: 2px;
    height: 4px;
    margin-top: 6px;
    border-radius: 2px;
    overflow: hidden;
    background: var(--sunken);
  }
  .mini-seg {
    min-width: 3px;
  }

  /* ---- Error notice ---- */
  .notice {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 12px 0;
    border-top: 1px solid var(--border);
    border-bottom: 1px solid var(--border);
    font-size: var(--fs-sm);
  }
  .notice-error {
    color: var(--danger);
  }
  .notice-text {
    flex: 1;
    min-width: 0;
  }

  /* ---- Empty Vault Quickstart (Flat hairline grid) ---- */
  .quickstart {
    display: flex;
    flex-direction: column;
    gap: 20px;
    padding: 24px 0;
    border-top: 1px solid var(--border);
  }
  .quickstart-head h2 {
    font-size: var(--fs-lg);
    margin-bottom: 4px;
  }
  .quickstart-head p {
    color: var(--muted);
    font-size: var(--fs-sm);
    max-width: 56ch;
    line-height: 1.55;
  }
  .ctas {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    border-top: 1px solid var(--border);
  }
  .cta {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 14px 12px;
    border-bottom: 1px solid var(--border-subtle);
    color: var(--text);
    text-align: left;
    transition: background var(--t-fast) var(--ease-out);
  }
  .cta:nth-child(odd) {
    border-right: 1px solid var(--border-subtle);
  }
  .cta:hover {
    background: var(--surface-hover);
  }
  .cta-icon {
    flex: none;
    display: inline-flex;
    color: var(--muted-strong);
  }
  .cta-copy {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .cta-copy strong {
    font-size: var(--fs-sm);
    font-weight: 500;
  }
  .cta-copy small {
    font-size: var(--fs-xs);
    color: var(--muted);
  }
  .cta-arrow {
    color: var(--muted);
    opacity: 0.5;
    transition: opacity var(--t-fast) var(--ease-out), color var(--t-fast) var(--ease-out);
  }
  .cta:hover .cta-arrow {
    opacity: 1;
    color: var(--text);
  }

  /* ---- Priority Review Band (Hairline top/bottom, ZERO card box) ---- */
  .focus-band {
    border-top: 1px solid var(--border);
    border-bottom: 1px solid var(--border);
  }
  .focus-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    padding: 18px 0;
    flex-wrap: wrap;
  }
  .focus-left {
    display: flex;
    align-items: center;
    gap: 14px;
    min-width: 0;
  }
  .ring-wrap {
    position: relative;
    width: 38px;
    height: 38px;
    flex: none;
  }
  .ring {
    display: block;
    transform: rotate(-90deg);
  }
  .ring .track {
    fill: none;
    stroke: var(--border-strong);
    stroke-width: 2.5;
  }
  .ring .arc {
    fill: none;
    stroke: var(--accent);
    stroke-width: 2.5;
    stroke-linecap: round;
    transition: stroke-dashoffset var(--t-slow) var(--ease-out);
  }
  .ring-count {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    font-size: var(--fs-xs);
    font-weight: 560;
    color: var(--text);
  }
  .focus-copy {
    min-width: 0;
  }
  .due-line {
    display: flex;
    align-items: baseline;
    gap: 7px;
    flex-wrap: wrap;
  }
  .due-n {
    font-size: var(--fs-xl);
    font-weight: 560;
    line-height: 1.1;
    color: var(--text);
  }
  .due-label {
    font-size: var(--fs-base);
    font-weight: 500;
    color: var(--text);
  }
  .focus-sep {
    color: var(--border-hover);
  }
  .focus-meta {
    font-size: var(--fs-xs);
    color: var(--muted);
  }
  .focus-actions {
    display: flex;
    align-items: center;
    gap: 8px;
    flex: none;
  }

  .due-queue {
    display: flex;
    flex-direction: column;
    border-top: 1px solid var(--border-subtle);
  }
  .due-row {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 6px;
    margin: 0 -6px;
    text-align: left;
    color: var(--text);
    border-bottom: 1px solid var(--border-subtle);
    min-width: 0;
    transition: background var(--t-fast) var(--ease-out);
  }
  .due-row:last-child {
    border-bottom: none;
  }
  .due-row:hover {
    background: var(--surface-hover);
  }
  .due-title {
    flex: 1;
    min-width: 0;
    font-size: var(--fs-sm);
    font-weight: 450;
  }
  .due-folder {
    max-width: 140px;
    font-size: var(--fs-2xs);
    color: var(--muted);
  }
  .row-arrow {
    color: var(--muted);
    opacity: 0;
    flex: none;
    transition: opacity var(--t-fast) var(--ease-out);
  }
  .due-row:hover .row-arrow {
    opacity: 1;
  }

  .caught-band {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    flex-wrap: wrap;
    padding: 15px 0;
  }
  .caught-left {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
  }
  .caught-icon {
    flex: none;
    display: inline-flex;
    color: var(--ok);
  }
  .caught-copy {
    display: flex;
    align-items: baseline;
    gap: 7px;
    flex-wrap: wrap;
    min-width: 0;
  }
  .caught-title {
    font-size: var(--fs-sm);
    font-weight: 500;
    color: var(--text);
  }
  .caught-sub {
    font-size: var(--fs-sm);
    color: var(--muted);
  }
  .caught-actions {
    display: flex;
    align-items: center;
    gap: 4px;
    flex-wrap: wrap;
  }

  /* ---- Reading Paths Section (Borderless 2-col hairline grid) ---- */
  .paths-band {
    display: flex;
    flex-direction: column;
    padding: 22px 0 8px;
  }
  .section-actions {
    display: flex;
    align-items: center;
    gap: 4px;
  }
  .paths-list {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    border-top: 1px solid var(--border-subtle);
  }
  .path-row {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 12px 10px;
    border-bottom: 1px solid var(--border-subtle);
    min-width: 0;
    transition: background var(--t-fast) var(--ease-out);
  }
  .path-row:nth-child(odd) {
    border-right: 1px solid var(--border-subtle);
    padding-left: 4px;
    padding-right: 18px;
  }
  .path-row:nth-child(even) {
    padding-left: 18px;
    padding-right: 4px;
  }
  .path-row:hover {
    background: var(--surface-hover);
  }
  .path-main {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
    text-align: left;
  }
  .path-head {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 10px;
  }
  .path-name {
    font-size: var(--fs-sm);
    font-weight: 500;
    color: var(--text);
  }
  .path-step {
    flex: none;
    font-size: var(--fs-2xs);
    color: var(--muted);
  }
  .path-row.mature .path-step {
    color: var(--ok);
  }
  .path-bar-track {
    height: 2px;
    background: var(--sunken);
    overflow: hidden;
  }
  .path-bar-fill {
    display: block;
    height: 100%;
    background: var(--accent);
    transform-origin: left center;
    transition: transform var(--t-slow) var(--ease-out);
  }
  .path-row.mature .path-bar-fill {
    background: var(--ok);
  }
  .path-sub {
    display: flex;
    align-items: center;
    min-width: 0;
  }
  .path-next,
  .path-stage {
    font-size: var(--fs-xs);
    color: var(--muted);
  }
  .path-go {
    flex: none;
    color: var(--muted);
    opacity: 0.72;
    transition: opacity var(--t-fast) var(--ease-out), color var(--t-fast) var(--ease-out);
  }
  .path-row:hover .path-go {
    opacity: 1;
    color: var(--text);
  }

  .plant-strip {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    flex-wrap: wrap;
    padding: 16px 0;
    border-bottom: 1px solid var(--border);
  }
  .plant-left {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .plant-icon {
    flex: none;
    display: inline-flex;
    color: var(--muted-strong);
  }
  .plant-title {
    font-size: var(--fs-sm);
    font-weight: 500;
    color: var(--text);
  }
  .plant-body {
    font-size: var(--fs-xs);
    color: var(--muted);
    margin-top: 2px;
  }

  /* ---- Asymmetric Two-Column Split (62% / 38% + vertical hairline) ---- */
  .workspace {
    display: grid;
    grid-template-columns: minmax(0, 1.63fr) minmax(260px, 1fr);
    align-items: start;
    margin-top: 16px;
    border-top: 1px solid var(--border);
  }
  .col-primary {
    min-width: 0;
    padding: 20px 28px 0 0;
    border-right: 1px solid var(--border);
  }
  .col-context {
    min-width: 0;
    display: flex;
    flex-direction: column;
    padding: 20px 0 0 28px;
  }

  /* ---- Left Column: Recently Saved Flat Linear Rows ---- */
  .stream-list {
    display: flex;
    flex-direction: column;
    border-top: 1px solid var(--border-subtle);
  }
  .stream-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 9px 6px;
    margin: 0 -6px;
    border-bottom: 1px solid var(--border-subtle);
    transition: background var(--t-fast) var(--ease-out);
  }
  .stream-row:hover {
    background: var(--surface-hover);
  }
  .stream-open {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 10px;
    text-align: left;
  }
  .stream-copy {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 1px;
  }
  .stream-title {
    font-size: var(--fs-sm);
    font-weight: 480;
    color: var(--text);
  }
  .stream-note {
    font-size: var(--fs-xs);
    color: var(--muted);
  }
  .stream-meta {
    flex: none;
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .meta-link {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    max-width: 108px;
    color: var(--muted);
    font-size: var(--fs-2xs);
    transition: color var(--t-fast) var(--ease-out);
  }
  .meta-link:hover {
    color: var(--text);
  }
  .tag-link[data-color] {
    color: var(--chip-ink);
  }
  .stream-signal {
    display: inline-flex;
    align-items: center;
  }
  .stream-time {
    font-size: var(--fs-2xs);
    color: var(--muted);
    min-width: 52px;
    text-align: right;
  }

  /* ---- Right Column: Hairline-Separated Blocks ---- */
  .ctx-block {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 0 0 22px;
    min-width: 0;
  }
  .ctx-block + .ctx-block {
    padding-top: 20px;
    border-top: 1px solid var(--border);
  }
  .ctx-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }
  .ctx-head h2 {
    font-size: var(--fs-xs);
    font-weight: 500;
    color: var(--muted);
  }
  .ctx-count {
    font-size: var(--fs-2xs);
    color: var(--muted);
  }

  /* ---- Memory Health & 28-Day Cadence ---- */
  .health-bar {
    display: flex;
    gap: 2px;
    height: 4px;
    border-radius: 2px;
    overflow: hidden;
    background: var(--sunken);
  }
  .health-seg {
    min-width: 3px;
  }
  .legend {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 6px 16px;
  }
  .legend li {
    display: flex;
    align-items: center;
    gap: 7px;
    font-size: var(--fs-xs);
    color: var(--text-soft);
    min-width: 0;
  }
  .swatch {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    flex: none;
  }
  .legend-name {
    flex: 1;
    min-width: 0;
  }
  .legend-count {
    color: var(--muted);
    font-size: var(--fs-2xs);
  }

  .cadence {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding-top: 14px;
    margin-top: 4px;
    border-top: 1px solid var(--border-subtle);
  }
  .cadence-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }
  .cadence-title {
    font-size: var(--fs-xs);
    font-weight: 500;
    color: var(--muted);
  }
  .longest {
    font-size: var(--fs-2xs);
    color: var(--muted);
  }
  .mini-garden {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .mini-head,
  .mini-grid {
    display: grid;
    grid-template-columns: repeat(7, 1fr);
    gap: 3px;
  }
  .mini-head span {
    text-align: center;
    font-family: var(--mono);
    font-size: 10px;
    color: var(--muted);
  }
  .cell {
    aspect-ratio: 1;
    max-height: 16px;
    border-radius: 2px;
  }
  .cell.today {
    outline: 1px solid var(--text);
    outline-offset: 1px;
  }

  /* ---- Rediscover ---- */
  .feature-btn {
    display: flex;
    flex-direction: column;
    gap: 5px;
    text-align: left;
    color: var(--text);
  }
  .feature-title {
    font-size: var(--fs-md);
    font-weight: 560;
    letter-spacing: -0.015em;
    line-height: 1.3;
    color: var(--text);
    transition: color var(--t-fast) var(--ease-out);
  }
  .feature-btn:hover .feature-title {
    color: var(--accent);
  }
  .feature-note {
    font-size: var(--fs-xs);
    color: var(--muted-strong);
    line-height: 1.5;
    display: -webkit-box;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  .feature-foot {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }
  .feature-meta {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    min-width: 0;
    font-size: var(--fs-2xs);
    color: var(--muted);
  }

  /* ---- On This Day ---- */
  .timeline {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    border-top: 1px solid var(--border-subtle);
  }
  .timeline-row {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 6px;
    margin: 0 -6px;
    border-bottom: 1px solid var(--border-subtle);
    text-align: left;
    transition: background var(--t-fast) var(--ease-out);
  }
  .timeline-row:hover {
    background: var(--surface-hover);
  }
  .timeline-title {
    flex: 1;
    min-width: 0;
    font-size: var(--fs-sm);
    font-weight: 450;
    color: var(--text);
  }
  .timeline-when {
    flex: none;
    font-size: var(--fs-2xs);
    color: var(--muted);
  }

  .loading {
    display: grid;
    place-items: center;
    padding: 80px 0;
  }

  @container today (max-width: 820px) {
    .workspace {
      grid-template-columns: 1fr;
    }
    .col-primary {
      padding: 20px 0 24px;
      border-right: none;
      border-bottom: 1px solid var(--border);
    }
    .col-context {
      padding: 20px 0 0;
    }
    .paths-list,
    .ctas {
      grid-template-columns: 1fr;
    }
    .path-row:nth-child(odd),
    .path-row:nth-child(even) {
      border-right: none;
      padding-left: 4px;
      padding-right: 4px;
    }
    .cta:nth-child(odd) {
      border-right: none;
    }
    .stream-meta .tag-link {
      display: none;
    }
  }

  @container today (max-width: 560px) {
    .inner {
      padding: 20px 16px 48px;
    }
    .stream-meta .folder-link {
      display: none;
    }
  }
</style>
