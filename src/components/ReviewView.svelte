<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { api } from "../lib/api";
  import {
    app,
    errorMessage,
    fmtDay,
    goAll,
    goView,
    nextDueLine,
    openPage,
    openSettings,
    session,
    startReviewSession,
    toast,
  } from "../lib/state.svelte";
  import { dueInfo, fmtDate, fmtDateTime, fmtDuration, plural } from "../lib/format";
  import type { PageMeta, ReviewGrade, ReviewStats } from "../lib/types";
  import Icon from "../lib/Icon.svelte";
  import Illustration from "../lib/Illustration.svelte";
  import { reducedMotion } from "../lib/motion";
  import PageIcon from "./PageIcon.svelte";
  import PresetButtons from "./PresetButtons.svelte";
  import SessionComplete from "./SessionComplete.svelte";
  import VitalityLeaf from "./VitalityLeaf.svelte";
  import { t } from "../lib/i18n.svelte";

  const now = Date.now();

  let due = $state<PageMeta[]>([]);
  let queueLoaded = $state(false);
  let queueError = $state<string | null>(null);
  let stats = $state<ReviewStats | null>(null);
  let statsError = $state<string | null>(null);
  let busyId = $state<string | null>(null);
  let loadToken = 0;

  /** Freshest statistics we have: this view's fetch, else the shared poll. */
  const shownStats = $derived(stats ?? app.reviewStats);
  const upcoming = $derived(shownStats?.upcoming ?? []);
  const forecastMax = $derived(Math.max(1, ...upcoming.map((d) => d.count)));
  const forecastTotal = $derived(upcoming.reduce((sum, d) => sum + d.count, 0));

  const strategyLabel = $derived.by(() => {
    switch (app.review.strategy) {
      case "fsrs":
        return `${t("review.cfg.strategyFsrs")} · ${Math.round(app.review.desiredRetention * 100)}%`;
      case "ladder":
        return t("review.cfg.strategyLadder");
      case "multiply":
        return `${t("review.cfg.strategyMultiply")} ×${app.review.multiplier}`;
      case "same":
        return t("review.cfg.strategySame");
    }
  });

  let active = $state(0);
  let listEl = $state<HTMLDivElement | null>(null);
  let expanded = $state<Record<string, boolean>>({});
  let forecastView = $state<"chart" | "table">("chart");

  /** A number that counts up to its value (500ms); instant under reduced motion. */
  function countUp(get: () => number) {
    let shown = $state(0);
    $effect(() => {
      const to = get();
      const from = untrack(() => shown);
      if (from === to || reducedMotion()) {
        shown = to;
        return;
      }
      const start = performance.now();
      let frame: number = requestAnimationFrame(function step(nowTs) {
        const k = Math.min(1, (nowTs - start) / 500);
        shown = from + (to - from) * (1 - Math.pow(1 - k, 3));
        if (k < 1) frame = requestAnimationFrame(step);
      });
      return () => cancelAnimationFrame(frame);
    });
    return {
      get value() {
        return Math.round(shown);
      },
    };
  }

  const nDue = countUp(() => shownStats?.dueTotal ?? 0);
  const nOverdue = countUp(() => shownStats?.overdue ?? 0);
  const nToday = countUp(() => shownStats?.reviewedToday ?? 0);
  const nTotal = countUp(() => shownStats?.totalReviews ?? 0);

  /** Load the (capped) due queue and the uncapped statistics independently.
   *  `queueLoaded` stays true across reloads so the list never flashes back to
   *  the skeleton; it only starts false on the first load. */
  function load() {
    const token = ++loadToken;
    queueError = null;
    statsError = null;

    void api
      .reviewToday()
      .then((rows) => {
        if (token !== loadToken) return;
        due = [...rows].sort((a, b) => (a.nextReview ?? 0) - (b.nextReview ?? 0));
        active = Math.max(0, Math.min(active, due.length - 1));
        queueLoaded = true;
      })
      .catch((e) => {
        if (token !== loadToken) return;
        console.error(e);
        due = [];
        queueError = errorMessage(e);
        queueLoaded = true;
      });

    void api
      .reviewStats()
      .then((value) => {
        if (token !== loadToken) return;
        stats = value;
        statsError = null;
      })
      .catch((e) => {
        if (token !== loadToken) return;
        console.error(e);
        statsError = errorMessage(e);
      });
  }

  $effect(() => {
    if (app.view !== "review") return;
    // Re-read on every rescan so external changes are reflected.
    void app.vaultRevision;
    load();
  });

  // Keep the roving tabindex in range as the queue shrinks.
  $effect(() => {
    if (active >= due.length) active = Math.max(0, due.length - 1);
  });

  async function reschedule(id: string, minutes: number) {
    if (busyId) return;
    busyId = id;
    try {
      await api.scheduleReview(id, minutes);
      due = due.filter((p) => p.id !== id);
      active = Math.max(0, Math.min(active, due.length - 1));
      toast(t("toast.reviewScheduled", { when: fmtDuration(minutes) }), "success");
      // Re-sync the queue (a capped list may uncover the next page) and the stats;
      // the page's change event updates the library and refreshes the shared stats.
      load();
    } catch (e) {
      console.error(e);
      toast(t("review.rescheduleFailed"), "error");
    } finally {
      busyId = null;
    }
  }

  function focusRow(index: number) {
    const rows = listEl?.querySelectorAll<HTMLButtonElement>("button.row-open");
    rows?.[index]?.focus();
  }

  function moveRow(index: number) {
    if (due.length === 0) return;
    const next = Math.max(0, Math.min(due.length - 1, index));
    active = next;
    focusRow(next);
  }

  function onRowKey(e: KeyboardEvent, index: number) {
    switch (e.key) {
      case "ArrowDown":
        e.preventDefault();
        moveRow(index + 1);
        break;
      case "ArrowUp":
        e.preventDefault();
        moveRow(index - 1);
        break;
      case "Home":
        e.preventDefault();
        moveRow(0);
        break;
      case "End":
        e.preventDefault();
        moveRow(due.length - 1);
        break;
    }
  }

  function onTabKey(e: KeyboardEvent) {
    if (e.key !== "ArrowLeft" && e.key !== "ArrowRight") return;
    e.preventDefault();
    forecastView = forecastView === "chart" ? "table" : "chart";
    requestAnimationFrame(() => document.getElementById(`forecast-tab-${forecastView}`)?.focus());
  }

  function toggleHistory(id: string) {
    expanded = { ...expanded, [id]: !expanded[id] };
  }

  function gradeLabel(grade: ReviewGrade): string {
    return t(`review.grade.${grade}`);
  }

  /** Activity heatmap: columns are weeks (Monday first, UTC), oldest left. */
  const activity = $derived(shownStats?.activity ?? []);
  const activityTotal = $derived(activity.reduce((sum, d) => sum + d.count, 0));
  const activityMax = $derived(Math.max(0, ...activity.map((d) => d.count)));
  type Cell = { day: string; count: number; i: number };
  const activityWeeks = $derived.by(() => {
    if (activity.length === 0) return [] as Array<Array<Cell | null>>;
    const [y, m, d] = activity[0].day.split("-").map(Number);
    // getUTCDay: 0 = Sunday; shift so Monday is row 0.
    const lead = (new Date(Date.UTC(y, m - 1, d)).getUTCDay() + 6) % 7;
    const cells: Array<Cell | null> = [...Array(lead).fill(null), ...activity.map((a, i) => ({ ...a, i }))];
    const weeks = [];
    for (let i = 0; i < cells.length; i += 7) weeks.push(cells.slice(i, i + 7));
    return weeks;
  });

  const monthFmt = new Intl.DateTimeFormat(undefined, { month: "short", timeZone: "UTC" });
  const weekMonthLabels = $derived.by(() => {
    let lastMonth = -1;
    let lastLabeledCol = -4;
    return activityWeeks.map((week, col) => {
      const first = week.find((c): c is Cell => c !== null);
      if (!first) return "";
      const [y, m] = first.day.split("-").map(Number);
      if (m !== lastMonth) {
        lastMonth = m;
        if (col - lastLabeledCol >= 3) {
          lastLabeledCol = col;
          return monthFmt.format(Date.UTC(y, m - 1, 1));
        }
      }
      return "";
    });
  });

  /** 0 for no reviews, else 1..4 by share of the busiest day. */
  function level(count: number): number {
    if (count === 0 || activityMax === 0) return 0;
    return Math.min(4, Math.max(1, Math.ceil((count / activityMax) * 4)));
  }

  // One roving tab stop for the whole heatmap; arrows move between days.
  let heatEl = $state<HTMLDivElement | null>(null);
  let heatWrap = $state<HTMLDivElement | null>(null);
  let heatFocus = $state(-1);
  const heatActive = $derived(heatFocus >= 0 ? Math.min(heatFocus, activity.length - 1) : activity.length - 1);
  let tip = $state<{ text: string; x: number; y: number } | null>(null);

  function showTip(el: HTMLElement, cell: Cell) {
    const wrap = heatWrap?.getBoundingClientRect();
    if (!wrap) return;
    const box = el.getBoundingClientRect();
    const rawX = box.left - wrap.left + box.width / 2;
    const pad = Math.min(72, wrap.width / 2);
    tip = {
      text: `${fmtDay(cell.day)} · ${plural(cell.count, "review")}`,
      x: Math.max(pad, Math.min(wrap.width - pad, rawX)),
      y: box.top - wrap.top,
    };
  }

  function onCellKey(e: KeyboardEvent, i: number) {
    const step =
      e.key === "ArrowLeft" ? -7 : e.key === "ArrowRight" ? 7 : e.key === "ArrowUp" ? -1 : e.key === "ArrowDown" ? 1
      : e.key === "Home" ? -i : e.key === "End" ? activity.length - 1 - i : 0;
    if (!step) return;
    e.preventDefault();
    const next = Math.max(0, Math.min(activity.length - 1, i + step));
    heatFocus = next;
    heatEl?.querySelector<HTMLElement>(`[data-i="${next}"]`)?.focus();
  }

  const utcToday = new Date().toISOString().slice(0, 10);

  // R starts a session, as on the Today board.
  function onKey(e: KeyboardEvent) {
    if (e.key.toLowerCase() !== "r" || e.repeat || e.metaKey || e.ctrlKey || e.altKey || e.shiftKey) return;
    if (app.view !== "review" || app.readId || !queueLoaded || due.length === 0) return;
    if (app.paletteOpen || app.importOpen || document.querySelector('[aria-modal="true"]')) return;
    const el = e.target as HTMLElement | null;
    if (el?.closest("input, textarea, select, [contenteditable='true']")) return;
    e.preventDefault();
    void startReviewSession();
  }

  onMount(() => {
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  function barHeight(count: number): string {
    if (count <= 0) return "0%";
    return `${Math.max(8, Math.round((count / forecastMax) * 100))}%`;
  }
</script>

{#if session.summary}
  <SessionComplete />
{:else}
  <div class="view-shell">
    <header class="view-bar">
      <div class="bar-left">
        <h1 class="bar-title display">{t("review.title")}</h1>
        <span class="bar-date mono-num">{fmtDate(now)}</span>
      </div>

      <div class="bar-right">
        <button
          type="button"
          class="btn btn-sm btn-ghost strategy-btn"
          title={t("review.cfg.strategy")}
          onclick={() => void openSettings("review")}
        >
          <span class="mono-num">{strategyLabel}</span>
          <Icon name="settings" size={12} />
        </button>

        <button type="button" class="btn btn-sm btn-ghost" onclick={() => void goAll()}>
          {t("review.allPages")}
        </button>
      </div>
    </header>

    <div class="view-scroll">
      <div class="view-container review-inner">
        {#if statsError && !shownStats}
          <div class="notice notice-error" role="alert">
            <Icon name="info" size={15} />
            <span>{t("review.statsUnavailable", { error: statsError })}</span>
            <button class="btn btn-sm" onclick={load}>{t("boot.retry")}</button>
          </div>
        {:else if statsError && shownStats}
          <div class="notice notice-warn" role="status">
            <span>{t("review.statsUnavailable", { error: statsError })}</span>
            <button class="btn btn-xs" onclick={load}>{t("boot.retry")}</button>
          </div>
        {/if}

        {#if !queueLoaded}
          <section class="hero-loading" aria-hidden="true">
            <div class="skel-hero-top"></div>
            <div class="skel-hero-bar"></div>
          </section>
          <div class="queue-list" role="status" aria-label={t("review.loading")}>
            {#each [0, 1, 2] as i (i)}
              <div class="skel-row" aria-hidden="true"></div>
            {/each}
          </div>
        {:else if queueError}
          <div class="empty error-band" role="alert">
            <span class="empty-icon"><Icon name="info" size={20} /></span>
            <strong>{t("review.loadFailed")}</strong>
            <span>{t("review.loadFailedHint")}</span>
            <span class="err-detail">{queueError}</span>
            <button class="btn btn-sm" onclick={load}>{t("boot.retry")}</button>
          </div>
        {:else if due.length === 0}
          <section class="zero-hero">
            <div class="zero-visual">
              <Illustration name="watering-can" size={96} animate />
            </div>
            <div class="zero-copy">
              <h2 class="display zero-title">{t("review.caughtUp")}</h2>
              <p class="zero-sub">{t("review.caughtUpHint")}</p>
              {#if shownStats}
                <p class="caught-next mono-num">
                  <Icon name="calendar-clock" size={12} />
                  <span>{nextDueLine(shownStats)}</span>
                </p>
              {/if}
              <div class="zero-actions">
                <button class="btn btn-primary btn-sm" onclick={() => void goAll()}>
                  <Icon name="files" size={13} />
                  {t("review.browse")}
                </button>
                <button class="btn btn-sm" onclick={() => void goView("today")}>
                  <Icon name="tree-structure" size={13} />
                  {t("sidebar.today")}
                </button>
              </div>
            </div>
          </section>

          {#if shownStats}
            <dl class="telemetry-strip">
              <div class="t-cell">
                <dt>{t("review.stat.due")}</dt>
                <dd class="mono-num zero">{nDue.value}</dd>
              </div>
              <div class="t-cell">
                <dt>{t("review.stat.overdue")}</dt>
                <dd class="mono-num zero">{nOverdue.value}</dd>
              </div>
              <div class="t-cell">
                <dt>{t("review.stat.today")}</dt>
                <dd class="mono-num" class:ok={shownStats.reviewedToday > 0} class:zero={shownStats.reviewedToday === 0}>
                  {nToday.value}
                </dd>
              </div>
              <div class="t-cell">
                <dt>{t("review.stat.total")}</dt>
                <dd class="mono-num" class:zero={shownStats.totalReviews === 0}>{nTotal.value}</dd>
              </div>
            </dl>
          {/if}
        {:else}
          <section class="editorial-head">
            <div class="hero-main">
              <div class="hero-copy">
                <div class="hero-metric-row">
                  <span class="hero-count display mono-num">{shownStats ? nDue.value : due.length}</span>
                  <div class="hero-desc">
                    <div class="hero-lead-row">
                      <p class="hero-lead">{t("review.toReview", { pages: plural(shownStats ? shownStats.dueTotal : due.length, "page") })}</p>
                      {#if shownStats && shownStats.overdue > 0}
                        <span class="overdue-note mono-num">
                          <span class="status-dot" aria-hidden="true"></span>
                          {t("review.overdue", { pages: plural(nOverdue.value, "page") })}
                        </span>
                      {/if}
                    </div>
                    <p class="sub">{t("review.sub")}</p>
                  </div>
                </div>
              </div>

              <div class="hero-cta">
                <button
                  class="btn btn-primary launch-btn"
                  title={t("review.startHint")}
                  onclick={() => void startReviewSession()}
                >
                  <span>{t("review.start")}</span>
                  <span class="kbd">R</span>
                </button>
              </div>
            </div>

            {#if shownStats}
              <dl class="telemetry-strip">
                <div class="t-cell">
                  <dt>{t("review.stat.due")}</dt>
                  <dd class="mono-num">{nDue.value}</dd>
                </div>
                <div class="t-cell">
                  <dt>{t("review.stat.overdue")}</dt>
                  <dd class="mono-num" class:hot={shownStats.overdue > 0} class:zero={shownStats.overdue === 0}>
                    {nOverdue.value}
                  </dd>
                </div>
                <div class="t-cell">
                  <dt>{t("review.stat.today")}</dt>
                  <dd class="mono-num" class:ok={shownStats.reviewedToday > 0} class:zero={shownStats.reviewedToday === 0}>
                    {nToday.value}
                  </dd>
                </div>
                <div class="t-cell">
                  <dt>{t("review.stat.total")}</dt>
                  <dd class="mono-num" class:zero={shownStats.totalReviews === 0}>{nTotal.value}</dd>
                </div>
              </dl>
            {/if}
          </section>

          <section class="queue-section">
            <div class="queue-head">
              <div class="section-title-group">
                <h2>{t("review.queueLabel")}</h2>
                <span class="count-quiet mono-num">{due.length}</span>
              </div>
              {#if shownStats && due.length < shownStats.dueTotal}
                <p class="capped mono-num">
                  {t("review.queueCapped", { shown: due.length, total: shownStats.dueTotal })}
                </p>
              {/if}
            </div>

            <p id="queue-keys" class="sr-only">{t("review.queueKeys")}</p>
            <div
              class="queue-list"
              role="list"
              aria-label={t("review.queueLabel")}
              aria-describedby="queue-keys"
              bind:this={listEl}
            >
              {#each due as p, i (p.id)}
                {@const d = dueInfo(p.nextReview)}
                {@const hist = p.ext?.review}
                <article class="row" role="listitem">
                  <div class="row-main">
                    <button
                      class="row-open"
                      tabindex={i === active ? 0 : -1}
                      onfocus={() => (active = i)}
                      onkeydown={(e) => onRowKey(e, i)}
                      onclick={() => void openPage(p.id)}
                    >
                      <span class="page-icon">
                        <PageIcon page={p} size={14} />
                      </span>
                      <span class="vital-col">
                        <VitalityLeaf meta={p} size={15} />
                      </span>
                      <span class="body">
                        <span class="title ellipsis">{p.title || t("common.untitled")}</span>
                        <span class="meta">
                          {#if p.folder}
                            <span class="loc"><Icon name="folder" size={11} />{p.folder}</span>
                          {/if}
                          {#each p.tags.slice(0, 3) as tag (tag)}
                            <span class="chip tag-pill">{tag}</span>
                          {/each}
                          <span class="date mono-num">{fmtDateTime(p.nextReview)}</span>
                        </span>
                      </span>
                    </button>

                    <span class="side">
                      {#if d}
                        <span class="due-tag mono-num" class:overdue={d.overdue}>
                          {d.label}
                        </span>
                      {/if}
                      {#if hist && hist.count > 0}
                        <button
                          class="btn btn-xs btn-ghost hist-toggle"
                          aria-expanded={!!expanded[p.id]}
                          aria-controls={`hist-${p.id}`}
                          onclick={() => toggleHistory(p.id)}
                        >
                          {expanded[p.id] ? t("review.historyHide") : t("review.historyShow")}
                        </button>
                      {/if}
                      <span class="resched" role="group" aria-label={t("review.reschedule")}>
                        <PresetButtons onpick={(m) => reschedule(p.id, m)} disabled={busyId === p.id} />
                      </span>
                      <button class="btn btn-sm btn-ghost open-btn" onclick={() => void openPage(p.id)}>
                        {t("common.open")}
                      </button>
                    </span>
                  </div>

                  {#if expanded[p.id]}
                    <div
                      class="hist"
                      id={`hist-${p.id}`}
                      role="region"
                      aria-label={t("review.historyTitle", {
                        title: p.title || t("common.untitled"),
                      })}
                    >
                      {#if hist && hist.log.length > 0}
                        <p class="hist-count">{t("review.historyCount", { count: hist.count })}</p>
                        <ul class="hist-log">
                          {#each hist.log as _, k (k)}
                            {@const entry = hist.log[hist.log.length - 1 - k]}
                            <li class="hist-entry">
                              <span class="hist-pip" data-grade={entry.grade} aria-hidden="true"></span>
                              <span class="mono-num">
                                {t("review.logEntry", {
                                  when: fmtDateTime(entry.at),
                                  grade: gradeLabel(entry.grade),
                                  interval: fmtDuration(entry.intervalMinutes),
                                })}
                              </span>
                            </li>
                          {/each}
                        </ul>
                        {#if hist.count > hist.log.length}
                          <p class="hist-more">
                            {t("review.historyLimit", {
                              shown: hist.log.length,
                              count: hist.count,
                            })}
                          </p>
                        {/if}
                      {:else}
                        <p class="hist-count muted">{t("review.noHistory")}</p>
                      {/if}
                    </div>
                  {/if}
                </article>
              {/each}
            </div>
          </section>
        {/if}

        {#if shownStats}
          <div class="analytics-stack">
            <section class="forecast">
              <header class="fc-head">
                <div class="fc-text">
                  <div class="fc-title-row">
                    <h2 class="fc-title">{t("review.forecast.title")}</h2>
                    <span class="count-quiet mono-num">{forecastTotal}</span>
                  </div>
                  <p class="fc-hint">{t("review.forecast.hint")}</p>
                </div>
                <div
                  class="seg"
                  role="tablist"
                  aria-label={t("review.forecast.title")}
                  tabindex="-1"
                  onkeydown={onTabKey}
                >
                  <button
                    id="forecast-tab-chart"
                    class="seg-btn tab-btn"
                    class:active={forecastView === "chart"}
                    role="tab"
                    aria-selected={forecastView === "chart"}
                    aria-controls="forecast-panel"
                    tabindex={forecastView === "chart" ? 0 : -1}
                    onclick={() => (forecastView = "chart")}
                  >
                    {t("review.forecast.chart")}
                  </button>
                  <button
                    id="forecast-tab-table"
                    class="seg-btn tab-btn"
                    class:active={forecastView === "table"}
                    role="tab"
                    aria-selected={forecastView === "table"}
                    aria-controls="forecast-panel"
                    tabindex={forecastView === "table" ? 0 : -1}
                    onclick={() => (forecastView = "table")}
                  >
                    {t("review.forecast.table")}
                  </button>
                </div>
              </header>

              <div
                id="forecast-panel"
                class="fc-body"
                role="tabpanel"
                aria-labelledby={`forecast-tab-${forecastView}`}
              >
                {#if upcoming.length === 0}
                  <p class="fc-empty muted">{t("review.forecast.empty")}</p>
                {:else if forecastView === "chart"}
                  <div class="chart-stage">
                    <div class="chart-gridlines" aria-hidden="true">
                      <span></span>
                      <span></span>
                      <span></span>
                    </div>
                    <div
                      class="chart"
                      role="list"
                      aria-label={t("review.forecast.chartLabel", { total: forecastTotal })}
                    >
                      {#each upcoming as day, k (day.day)}
                        <div
                          class="bar-col"
                          class:today={day.day === utcToday}
                          class:has-val={day.count > 0}
                          role="listitem"
                          title={`${fmtDay(day.day)} · ${plural(day.count, "page")}`}
                          aria-label={`${fmtDay(day.day)}: ${plural(day.count, "page")}`}
                        >
                          <span class="bar-count mono-num" class:zero={day.count === 0} aria-hidden="true">
                            {day.count}
                          </span>
                          <span class="bar-track" aria-hidden="true">
                            <span class="bar" style:height={barHeight(day.count)} style:--k={k}></span>
                          </span>
                          <span class="bar-day mono-num" aria-hidden="true">
                            {day.day === utcToday ? t("review.forecast.todayTag") : fmtDay(day.day)}
                          </span>
                        </div>
                      {/each}
                    </div>
                  </div>
                {:else}
                  <table class="fc-table">
                    <caption class="sr-only">{t("review.forecast.title")}</caption>
                    <thead>
                      <tr>
                        <th scope="col">{t("review.forecast.day")}</th>
                        <th scope="col">{t("review.forecast.pages")}</th>
                      </tr>
                    </thead>
                    <tbody>
                      {#each upcoming as day (day.day)}
                        <tr class:today-row={day.day === utcToday}>
                          <th scope="row">
                            {day.day === utcToday ? `${fmtDay(day.day)} (${t("review.forecast.todayTag")})` : fmtDay(day.day)}
                          </th>
                          <td class="mono-num">{day.count}</td>
                        </tr>
                      {/each}
                    </tbody>
                  </table>
                {/if}
              </div>
            </section>

            <section class="activity">
              <header class="fc-head">
                <div class="fc-text">
                  <h2 class="fc-title">{t("review.activity.title")}</h2>
                  <p class="fc-hint">{t("review.activity.hint", { total: activityTotal })}</p>
                </div>
                <div class="fc-side">
                  {#if shownStats.streak > 0}
                    <p class="streak-callout">
                      <Icon name="sparkle" size={12} />
                      <span>{t("review.streak.line", { count: shownStats.streak })}</span>
                      {#if shownStats.streak > 1 && shownStats.streak === shownStats.longestStreak}
                        <span class="best">· {t("review.streak.best")}</span>
                      {/if}
                    </p>
                  {/if}
                  <dl class="streaks">
                    <div>
                      <dt>{t("review.activity.longest")}</dt>
                      <dd class="mono-num">{plural(shownStats.longestStreak, "day")}</dd>
                    </div>
                  </dl>
                </div>
              </header>

              {#if activityTotal === 0}
                <p class="fc-empty muted">{t("review.activity.empty")}</p>
              {:else}
                <div class="heat-wrap" bind:this={heatWrap}>
                  <div
                    class="heatmap"
                    role="group"
                    aria-label={t("review.activity.label", {
                      total: activityTotal,
                      streak: shownStats.streak,
                      longest: shownStats.longestStreak,
                    })}
                    bind:this={heatEl}
                    onscroll={() => (tip = null)}
                  >
                    {#each activityWeeks as week, w (w)}
                      <div class="hm-week">
                        <span class="hm-month mono-num" aria-hidden="true">{weekMonthLabels[w]}</span>
                        {#each week as cell, i (i)}
                          {#if cell}
                            <button
                              class="hm-cell l{level(cell.count)}"
                              class:today={cell.day === utcToday}
                              data-i={cell.i}
                              tabindex={cell.i === heatActive ? 0 : -1}
                              aria-label={`${fmtDay(cell.day)}: ${plural(cell.count, "review")}`}
                              onmouseenter={(e) => showTip(e.currentTarget, cell)}
                              onmouseleave={() => (tip = null)}
                              onfocus={(e) => {
                                heatFocus = cell.i;
                                showTip(e.currentTarget, cell);
                              }}
                              onblur={() => (tip = null)}
                              onkeydown={(e) => onCellKey(e, cell.i)}
                            ></button>
                          {:else}
                            <span class="hm-cell blank"></span>
                          {/if}
                        {/each}
                      </div>
                    {/each}
                  </div>
                  {#if tip}
                    <div class="hm-tip mono-num" role="tooltip" style:left={`${tip.x}px`} style:top={`${tip.y}px`}>
                      {tip.text}
                    </div>
                  {/if}
                </div>

                <div class="hm-legend" aria-hidden="true">
                  <span>{t("review.activity.less")}</span>
                  {#each [0, 1, 2, 3, 4] as l (l)}
                    <span class="hm-cell l{l}"></span>
                  {/each}
                  <span>{t("review.activity.more")}</span>
                </div>
              {/if}
            </section>
          </div>
        {/if}
      </div>
    </div>
  </div>
{/if}

<style>
  /* -------------------------------------------------------------- top bar */

  .bar-left {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
  }

  .bar-title {
    font-size: var(--fs-md);
    line-height: 1.2;
    margin: 0;
    white-space: nowrap;
  }

  .bar-date {
    font-size: var(--fs-2xs);
    color: var(--muted);
    padding-left: 10px;
    border-left: 1px solid var(--border);
    white-space: nowrap;
  }

  .bar-right {
    margin-left: auto;
    display: flex;
    align-items: center;
    gap: 4px;
    flex-wrap: wrap;
  }

  .strategy-btn {
    color: var(--text-soft);
    font-size: var(--fs-xs);
  }

  /* --------------------------------------------------------------- layout */

  .review-inner {
    display: flex;
    flex-direction: column;
    gap: 32px;
    container: review / inline-size;
  }

  /* ---------------------------------------------------- editorial & metrics */

  .editorial-head {
    display: flex;
    flex-direction: column;
    gap: 20px;
  }

  .hero-main {
    display: flex;
    align-items: flex-end;
    justify-content: space-between;
    gap: 20px;
    flex-wrap: wrap;
  }

  .hero-copy {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }

  .hero-metric-row {
    display: flex;
    align-items: baseline;
    gap: 18px;
  }

  .hero-count {
    font-size: var(--fs-5xl);
    line-height: 0.92;
    color: var(--text);
    letter-spacing: -0.04em;
    flex: none;
  }

  .hero-desc {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
  }

  .hero-lead-row {
    display: flex;
    align-items: center;
    gap: 12px;
    flex-wrap: wrap;
  }

  .hero-lead {
    font-size: var(--fs-md);
    font-weight: 500;
    color: var(--text);
  }

  .overdue-note {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: var(--fs-xs);
    color: var(--danger);
  }

  .status-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--danger);
  }

  .sub {
    font-size: var(--fs-xs);
    color: var(--muted);
    max-width: 54ch;
  }

  .hero-cta {
    flex: none;
    display: flex;
    align-items: center;
  }

  .launch-btn {
    min-height: 36px;
    padding: 0 15px;
    font-size: var(--fs-sm);
    font-weight: 500;
    gap: 8px;
    box-shadow: none;
  }

  .telemetry-strip {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    margin: 0;
    border-top: 1px solid var(--border);
    border-bottom: 1px solid var(--border);
  }

  .t-cell {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 14px 16px;
  }

  .t-cell:first-child {
    padding-left: 0;
  }

  .t-cell + .t-cell {
    border-left: 1px solid var(--border);
  }

  .t-cell dt {
    font-size: var(--fs-xs);
    font-weight: 500;
    color: var(--muted);
  }

  .t-cell dd {
    margin: 0;
    font-size: var(--fs-xl);
    font-weight: 600;
    line-height: 1.15;
    letter-spacing: -0.02em;
    color: var(--text);
  }

  .t-cell dd.zero {
    color: var(--muted);
    opacity: 0.5;
  }

  .t-cell dd.hot {
    color: var(--danger);
  }

  .t-cell dd.ok {
    color: var(--ok);
  }

  /* ------------------------------------------------------------ zero queue */

  .zero-hero {
    display: flex;
    align-items: center;
    gap: 28px;
    padding: 12px 0 4px;
    flex-wrap: wrap;
  }

  .zero-visual {
    flex: none;
    display: grid;
    place-items: center;
  }

  .zero-copy {
    flex: 1;
    min-width: 220px;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 8px;
  }

  .zero-title {
    font-size: var(--fs-2xl);
    margin: 0;
  }

  .zero-sub {
    font-size: var(--fs-sm);
    color: var(--text-soft);
    max-width: 48ch;
  }

  .caught-next {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: var(--fs-xs);
    color: var(--muted);
    margin-top: 2px;
  }

  .zero-actions {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-top: 6px;
    flex-wrap: wrap;
  }

  /* -------------------------------------------------------------- notices */

  .notice {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 9px 12px;
    border: 1px solid var(--border);
    border-radius: var(--radius-xs);
    font-size: var(--fs-sm);
  }

  .notice-error {
    border-color: var(--danger-border);
    background: var(--danger-soft);
    color: var(--danger);
  }

  .notice-warn {
    border-color: var(--warn-border);
    background: var(--warn-soft);
    color: var(--warn);
  }

  .notice > span {
    flex: 1;
    min-width: 0;
  }

  .error-band {
    border-top: 1px solid var(--border);
    border-bottom: 1px solid var(--border);
    padding: 40px 16px;
  }

  .err-detail {
    font-family: var(--mono);
    font-variation-settings: var(--font-mono-settings);
    font-size: var(--fs-xs);
    color: var(--muted);
    overflow-wrap: anywhere;
  }

  /* ---------------------------------------------------------------- queue */

  .queue-section {
    display: flex;
    flex-direction: column;
  }

  .queue-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding-bottom: 10px;
    border-bottom: 1px solid var(--border);
  }

  .section-title-group {
    display: flex;
    align-items: baseline;
    gap: 8px;
  }

  .queue-head h2 {
    font-size: var(--fs-xs);
    font-weight: 500;
    color: var(--muted);
  }

  .count-quiet {
    font-size: var(--fs-xs);
    color: var(--muted);
  }

  .capped {
    font-size: var(--fs-2xs);
    color: var(--muted);
  }

  .queue-list {
    display: flex;
    flex-direction: column;
  }

  .row {
    border-bottom: 1px solid var(--border-subtle);
    transition: background var(--t-fast) var(--ease-out);
  }

  .row:hover {
    background: var(--surface-hover);
  }

  .row-main {
    display: flex;
    align-items: center;
    gap: 10px;
    padding-right: 4px;
  }

  .row-open {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 11px 8px 11px 4px;
    text-align: left;
  }

  .row-open:focus-visible {
    outline: 1.5px solid var(--focus-ring);
    outline-offset: -2px;
  }

  .page-icon {
    flex: none;
    display: inline-flex;
    align-items: center;
    color: var(--muted-strong);
  }

  .vital-col {
    flex: none;
    display: inline-flex;
    align-items: center;
  }

  .body {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .title {
    font-size: var(--fs-sm);
    font-weight: 500;
    color: var(--text);
  }

  .meta {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .loc {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    color: var(--muted);
    font-size: var(--fs-2xs);
  }

  .tag-pill {
    font-size: var(--fs-2xs);
    padding: 0 5px;
  }

  .date {
    font-size: var(--fs-2xs);
    color: var(--muted);
  }

  .side {
    flex: none;
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .due-tag {
    font-size: var(--fs-2xs);
    font-weight: 500;
    color: var(--warn);
    white-space: nowrap;
  }

  .due-tag.overdue {
    color: var(--danger);
  }

  .resched {
    display: flex;
    gap: 4px;
    opacity: 0.78;
    transition: opacity var(--t-fast) var(--ease-out);
  }

  .row:hover .resched,
  .row:focus-within .resched {
    opacity: 1;
  }

  .hist-toggle {
    color: var(--muted);
  }

  .open-btn {
    min-height: 24px;
    padding: 0 8px;
  }

  /* --------------------------------------------------------------- history */

  .hist {
    margin: 0 4px 12px 38px;
    padding: 8px 12px;
    display: flex;
    flex-direction: column;
    gap: 6px;
    border-left: 1px solid var(--border-strong);
  }

  .hist-count {
    font-size: var(--fs-xs);
    font-weight: 500;
    color: var(--text-soft);
    margin: 0;
  }

  .hist-log {
    margin: 0;
    padding: 0;
    list-style: none;
    display: flex;
    flex-direction: column;
    gap: 4px;
    font-size: var(--fs-2xs);
    color: var(--muted-strong);
  }

  .hist-entry {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .hist-pip {
    flex: none;
    width: 5px;
    height: 5px;
    border-radius: 50%;
    background: var(--accent);
  }

  .hist-pip[data-grade="again"] {
    background: var(--danger);
  }
  .hist-pip[data-grade="hard"] {
    background: var(--warn);
  }
  .hist-pip[data-grade="good"] {
    background: var(--accent);
  }
  .hist-pip[data-grade="easy"] {
    background: var(--ok);
  }

  .hist-more {
    font-size: var(--fs-2xs);
    color: var(--muted);
    margin: 0;
  }

  /* ------------------------------------------------------------- analytics */

  .analytics-stack {
    display: flex;
    flex-direction: column;
    gap: 32px;
  }

  .forecast,
  .activity {
    padding-top: 24px;
    border-top: 1px solid var(--border);
    display: flex;
    flex-direction: column;
    gap: 16px;
  }

  .fc-head {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 16px;
    flex-wrap: wrap;
  }

  .fc-text {
    display: flex;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
  }

  .fc-title-row {
    display: flex;
    align-items: baseline;
    gap: 8px;
  }

  .fc-title {
    font-family: var(--font-display);
    font-variation-settings: var(--font-display-settings);
    font-size: var(--fs-md);
    font-weight: 560;
    letter-spacing: -0.02em;
    margin: 0;
    color: var(--text);
  }

  .fc-hint {
    font-size: var(--fs-xs);
    color: var(--muted);
    margin: 0;
  }

  .tab-btn {
    padding: 0 10px;
  }

  .chart-stage {
    position: relative;
  }

  .chart-gridlines {
    position: absolute;
    left: 0;
    right: 0;
    top: 22px;
    height: 100px;
    display: flex;
    flex-direction: column;
    justify-content: space-between;
    pointer-events: none;
  }

  .chart-gridlines span {
    display: block;
    width: 100%;
    border-top: 1px solid var(--border-subtle);
  }

  .chart {
    position: relative;
    z-index: 1;
    display: flex;
    align-items: flex-end;
    gap: 6px;
    min-height: 146px;
    overflow-x: auto;
    padding-bottom: 2px;
  }

  .bar-col {
    flex: 1;
    min-width: 38px;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
  }

  .bar-count {
    font-size: var(--fs-2xs);
    color: var(--muted-strong);
    transition: color var(--t-fast) var(--ease-out);
  }

  .bar-count.zero {
    opacity: 0.35;
  }

  .bar-track {
    width: 100%;
    max-width: 32px;
    height: 100px;
    display: flex;
    align-items: flex-end;
    border-bottom: 1px solid var(--border);
  }

  .bar {
    width: 100%;
    min-height: 0;
    border-radius: 2px 2px 0 0;
    background: var(--accent);
    opacity: 0.55;
    transform-origin: bottom;
    animation: bar-rise 380ms var(--ease-out) calc(var(--k) * 24ms) backwards;
    transition: opacity var(--t-fast) var(--ease-out);
  }

  .bar-col.has-val:hover .bar {
    opacity: 0.9;
  }

  .bar-col.has-val:hover .bar-count {
    color: var(--text);
  }

  .bar-col.today .bar {
    background: var(--accent);
    opacity: 1;
  }

  .bar-col.today .bar-day {
    color: var(--text);
    font-weight: 600;
  }

  @keyframes bar-rise {
    from {
      transform: scaleY(0);
    }
  }

  .bar-day {
    font-size: 10.5px;
    color: var(--muted);
    white-space: nowrap;
  }

  .fc-table {
    width: 100%;
    border-collapse: collapse;
    font-size: var(--fs-sm);
  }

  .fc-table th,
  .fc-table td {
    text-align: left;
    padding: 7px 4px;
    border-bottom: 1px solid var(--border-subtle);
  }

  .fc-table thead th {
    font-size: var(--fs-xs);
    color: var(--muted);
    font-weight: 500;
    border-bottom: 1px solid var(--border);
  }

  .fc-table tbody th {
    font-weight: 400;
    color: var(--text);
  }

  .fc-table tbody tr.today-row th,
  .fc-table tbody tr.today-row td {
    color: var(--text);
    font-weight: 600;
  }

  .fc-table thead th:last-child,
  .fc-table td {
    text-align: right;
  }

  .fc-table tbody tr:last-child th,
  .fc-table tbody tr:last-child td {
    border-bottom: none;
  }

  .fc-table td {
    color: var(--muted-strong);
  }

  /* --------------------------------------------------------------- heatmap */

  .fc-side {
    display: flex;
    align-items: center;
    gap: 18px;
    flex-wrap: wrap;
  }

  .streak-callout {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    margin: 0;
    color: var(--text);
    font-size: var(--fs-xs);
    font-weight: 500;
  }

  .streak-callout .best {
    font-weight: 400;
    color: var(--muted);
  }

  .streaks {
    display: flex;
    gap: 16px;
    margin: 0;
    padding-left: 16px;
    border-left: 1px solid var(--border);
  }

  .streaks div {
    display: flex;
    align-items: baseline;
    gap: 6px;
  }

  .streaks dt {
    font-size: var(--fs-xs);
    color: var(--muted);
  }

  .streaks dd {
    margin: 0;
    font-size: var(--fs-xs);
    font-weight: 600;
    color: var(--text);
  }

  .heat-wrap {
    position: relative;
  }

  .heatmap {
    display: flex;
    gap: 3px;
    overflow-x: auto;
    padding: 2px 2px 6px;
  }

  .hm-week {
    display: flex;
    flex-direction: column;
    gap: 3px;
    min-width: 11px;
  }

  .hm-month {
    height: 15px;
    font-size: 10px;
    line-height: 14px;
    color: var(--muted);
    white-space: nowrap;
    overflow: visible;
    pointer-events: none;
  }

  .hm-cell {
    display: block;
    width: 11px;
    height: 11px;
    padding: 0;
    border: 0;
    border-radius: 2px;
    background: var(--sunken);
    flex: none;
  }

  button.hm-cell {
    cursor: default;
    transition: transform var(--t-fast) var(--ease-out);
  }

  button.hm-cell:hover,
  button.hm-cell:focus-visible {
    transform: scale(1.3);
    z-index: 2;
  }

  button.hm-cell:focus-visible {
    outline: 1.5px solid var(--focus-ring);
    outline-offset: 1px;
    border-radius: 2px;
  }

  .hm-cell.today {
    box-shadow: 0 0 0 1.5px var(--text);
  }

  .hm-cell.blank {
    background: transparent;
  }

  /* Calm stepped muted-cobalt intensities: light mode */
  .hm-cell.l1 {
    background: rgba(52, 84, 184, 0.2);
  }
  .hm-cell.l2 {
    background: rgba(52, 84, 184, 0.42);
  }
  .hm-cell.l3 {
    background: rgba(52, 84, 184, 0.64);
  }
  .hm-cell.l4 {
    background: rgba(52, 84, 184, 0.85);
  }

  /* Calm stepped muted-cobalt intensities: dark mode */
  :global(:root[data-theme="dark"]) .hm-cell.l1 {
    background: rgba(114, 146, 224, 0.25);
  }
  :global(:root[data-theme="dark"]) .hm-cell.l2 {
    background: rgba(114, 146, 224, 0.46);
  }
  :global(:root[data-theme="dark"]) .hm-cell.l3 {
    background: rgba(114, 146, 224, 0.68);
  }
  :global(:root[data-theme="dark"]) .hm-cell.l4 {
    background: rgba(114, 146, 224, 0.9);
  }

  .hm-tip {
    position: absolute;
    z-index: 3;
    transform: translate(-50%, calc(-100% - 8px));
    padding: 4px 9px;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-xs);
    background: var(--surface);
    box-shadow: var(--shadow-sm);
    font-size: var(--fs-2xs);
    color: var(--text);
    white-space: nowrap;
    pointer-events: none;
    animation: tip-in var(--t-fast) var(--ease-out);
  }

  @keyframes tip-in {
    from {
      opacity: 0;
    }
  }

  .hm-legend {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 3px;
    font-size: var(--fs-2xs);
    color: var(--muted);
  }

  .hm-legend span:first-child {
    margin-right: 4px;
  }

  .hm-legend span:last-child {
    margin-left: 4px;
  }

  .fc-empty {
    font-size: var(--fs-sm);
    margin: 0;
  }

  /* ------------------------------------------------------------- skeletons */

  .hero-loading {
    display: flex;
    flex-direction: column;
    gap: 16px;
    padding-bottom: 16px;
    border-bottom: 1px solid var(--border);
  }

  .skel-hero-top {
    height: 48px;
    width: 55%;
    border-radius: var(--radius-xs);
    background: var(--sunken);
    animation: pulse 1.5s ease-in-out infinite;
  }

  .skel-hero-bar {
    height: 52px;
    width: 100%;
    border-radius: var(--radius-xs);
    background: var(--sunken);
    animation: pulse 1.5s ease-in-out infinite;
  }

  .skel-row {
    height: 54px;
    border-bottom: 1px solid var(--border-subtle);
    animation: pulse 1.5s ease-in-out infinite;
    background: transparent;
  }

  @keyframes pulse {
    50% {
      opacity: 0.45;
    }
  }

  /* ------------------------------------------------------------ responsive */

  @container review (max-width: 780px) {
    .telemetry-strip {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
    .t-cell {
      padding-left: 12px;
      border-bottom: 1px solid var(--border);
    }
    .t-cell:nth-child(odd) {
      padding-left: 0;
      border-left: none;
    }
    .t-cell:nth-last-child(-n + 2) {
      border-bottom: none;
    }
    .row-main {
      flex-direction: column;
      align-items: stretch;
      gap: 6px;
      padding-right: 0;
    }
    .row-open {
      padding-bottom: 4px;
    }
    .side {
      flex-wrap: wrap;
      padding: 0 4px 12px 38px;
      gap: 8px;
    }
    .hist {
      margin-left: 12px;
    }
  }
</style>
