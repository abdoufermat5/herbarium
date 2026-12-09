<script lang="ts">
  import { onDestroy, onMount, tick } from "svelte";
  import { api } from "../lib/api";
  import { app, fmtClock, goAll, goView, nextDueLine, session, startReviewSession } from "../lib/state.svelte";
  import { plural } from "../lib/format";
  import { celebrate } from "../lib/celebrate";
  import { t } from "../lib/i18n.svelte";
  import type { ReviewGrade, ReviewStats } from "../lib/types";
  import Icon from "../lib/Icon.svelte";
  import VitalityLeaf from "./VitalityLeaf.svelte";

  // Shown in place of the review view when a session ends with pages graded.
  // `session.summary` is frozen by the state layer; the streak and what is still
  // due come from a fresh `review.stats`.
  const summary = $derived(session.summary);

  const GRADES: ReviewGrade[] = ["again", "hard", "good", "easy"];
  const MAX_RECOVERED = 5;

  let stats = $state<ReviewStats | null>(null);
  let bloomEl = $state<SVGSVGElement | null>(null);
  let primaryEl = $state<HTMLButtonElement | null>(null);
  /** Flips the recovered leaves from how they were to how they are. */
  let revived = $state(false);
  let reviveTimer: ReturnType<typeof setTimeout> | undefined;

  const shownStats = $derived(stats ?? app.reviewStats);
  const moreDue = $derived((shownStats?.dueTotal ?? 0) > 0);
  const newBest = $derived(!!shownStats && shownStats.streak > 1 && shownStats.streak === shownStats.longestStreak);

  const headline = $derived.by(() => {
    if (!summary) return "";
    const n = summary.graded;
    const words = t("session.words").split(",");
    const spelled = n <= words.length ? words[n - 1] : String(n);
    return t("session.headline", { count: n, words: spelled.charAt(0).toUpperCase() + spelled.slice(1) });
  });

  const recovered = $derived(summary?.recovered ?? []);
  const entries = $derived(summary?.entries ?? []);

  function gradesLabel(): string {
    const c = summary?.counts;
    return t("session.gradesLabel", { again: c?.again ?? 0, hard: c?.hard ?? 0, good: c?.good ?? 0, easy: c?.easy ?? 0 });
  }

  function primary() {
    if (moreDue) void startReviewSession();
    else void goAll();
  }

  function onKey(e: KeyboardEvent) {
    if (e.defaultPrevented || e.repeat || e.ctrlKey || e.metaKey || e.altKey || e.shiftKey) return;
    if (app.paletteOpen || app.importOpen || document.querySelector('[aria-modal="true"]')) return;
    const target = e.target as HTMLElement | null;
    if (target?.closest("input, textarea, select, [contenteditable='true']")) return;
    if (e.key === "Escape") {
      e.preventDefault();
      void goAll();
    } else if (e.key === "Enter" && !target?.closest("button, a")) {
      // A focused button already activates itself on Enter.
      e.preventDefault();
      primary();
    }
  }

  onMount(() => {
    void api
      .reviewStats()
      .then((value) => (stats = value))
      .catch((e) => console.error(e));

    // Fire restrained celebration burst from the orbital emblem center; vitality transitions after.
    if (bloomEl) {
      const box = bloomEl.getBoundingClientRect();
      void celebrate({ x: box.left + box.width / 2, y: box.top + box.height * 0.5 });
    }
    reviveTimer = setTimeout(() => (revived = true), 700);

    // Enter is the primary action: put it under the keyboard right away.
    void tick().then(() => primaryEl?.focus({ preventScroll: true }));

    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  onDestroy(() => {
    clearTimeout(reviveTimer);
    // Leaving the screen, by any route, retires the summary.
    session.summary = null;
  });
</script>

{#if summary}
  <div class="pane">
    <div class="inner">
      <section class="done" aria-labelledby="session-headline">
        <div class="emblem-wrap">
          <svg
            bind:this={bloomEl}
            class="mark"
            viewBox="0 0 56 56"
            width="48"
            height="48"
            aria-hidden="true"
          >
            <circle class="mark-ring" cx="28" cy="28" r="24" />
            <path class="mark-check" d="M19 28.5L25.2 34.5L37 22" pathLength="1" />
          </svg>
        </div>

        <span class="done-label">{t("session.eyebrow")}</span>
        <h1 id="session-headline" class="display headline">{headline}</h1>
        {#if summary.skipped > 0}
          <p class="sub">{t("session.skipped", { count: summary.skipped })}</p>
        {/if}
      </section>

      <dl class="stats">
        <div class="stat">
          <dt>{t("session.time")}</dt>
          <dd class="mono-num">{fmtClock(summary.durationMs)}</dd>
        </div>
        <div class="stat">
          <dt>{t("session.recovered")}</dt>
          <dd class="mono-num">{recovered.length}</dd>
        </div>
        <div class="stat">
          <dt>{t("session.streak")}</dt>
          <dd class="mono-num" class:best={newBest}>{shownStats ? plural(shownStats.streak, "day") : "–"}</dd>
        </div>
      </dl>

      {#if newBest && shownStats}
        <p class="best-line" role="status">
          <Icon name="sparkle" size={13} />
          <span>{t("session.streakBest", { days: plural(shownStats.streak, "day") })}</span>
        </p>
      {/if}

      <section class="dist-block" aria-label={t("session.grades")}>
        <div class="block-head">
          <span class="block-title">{t("session.grades")}</span>
          <span class="mono-num graded-total">{summary.graded}</span>
        </div>
        <div class="dist" role="img" aria-label={gradesLabel()}>
          {#each GRADES as g (g)}
            {#if summary.counts[g] > 0}
              <span class="dist-seg" data-grade={g} style:flex-grow={summary.counts[g]}></span>
            {/if}
          {/each}
        </div>
        <ul class="legend">
          {#each GRADES as g (g)}
            <li data-grade={g} class:zero={summary.counts[g] === 0}>
              <span class="dot" aria-hidden="true"></span>
              <span>{t(`review.${g}`)}</span>
              <span class="n mono-num">{summary.counts[g]}</span>
            </li>
          {/each}
        </ul>
      </section>

      {#if recovered.length > 0}
        <section class="recovered">
          <div class="block-head">
            <h2 class="block-title">{t("session.recoveredCount", { count: recovered.length })}</h2>
          </div>
          <ul>
            {#each recovered.slice(0, MAX_RECOVERED) as e (e.id)}
              <li>
                <span class="vital-col">
                  <VitalityLeaf
                    meta={revived ? e.afterSnapshot : e.beforeSnapshot}
                    now={revived ? e.afterSnapshot.at : e.beforeSnapshot.at}
                    size={15}
                  />
                </span>
                <span class="item-title ellipsis">{e.title || t("common.untitled")}</span>
                <span class="grade-tag" data-grade={e.grade}>{t(`review.grade.${e.grade}`)}</span>
              </li>
            {/each}
          </ul>
          {#if recovered.length > MAX_RECOVERED}
            <p class="more mono-num">{t("session.recoveredMore", { count: recovered.length - MAX_RECOVERED })}</p>
          {/if}
        </section>
      {:else if entries.length > 0}
        <section class="recovered">
          <div class="block-head">
            <h2 class="block-title">{t("session.grades")}</h2>
          </div>
          <ul>
            {#each entries.slice(0, MAX_RECOVERED) as e (e.id)}
              <li>
                <span class="vital-col">
                  <VitalityLeaf meta={e.afterSnapshot} now={e.afterSnapshot.at} size={15} />
                </span>
                <span class="item-title ellipsis">{e.title || t("common.untitled")}</span>
                <span class="grade-tag" data-grade={e.grade}>{t(`review.grade.${e.grade}`)}</span>
              </li>
            {/each}
          </ul>
          {#if entries.length > MAX_RECOVERED}
            <p class="more mono-num">{t("session.recoveredMore", { count: entries.length - MAX_RECOVERED })}</p>
          {/if}
        </section>
      {/if}

      <footer class="done-foot">
        {#if shownStats}
          <p class="next mono-num">
            {#if shownStats.dueTotal > 0}{t("session.stillDue", { count: shownStats.dueTotal })}{" "}{/if}{nextDueLine(shownStats)}
          </p>
        {/if}

        <div class="actions">
          <button
            bind:this={primaryEl}
            class="btn btn-primary"
            title={moreDue ? t("session.moreHint") : t("session.backHint")}
            onclick={primary}
          >
            {moreDue ? t("session.more") : t("session.back")}
            <span class="kbd">Enter</span>
          </button>
          {#if moreDue}
            <button class="btn" onclick={() => void goAll()} title={t("session.backHint")}>
              {t("session.back")}
              <span class="kbd">Esc</span>
            </button>
          {:else}
            <button class="btn" onclick={() => void goView("today")}>
              <Icon name="calendar-clock" size={13} />
              {t("sidebar.today")}
            </button>
          {/if}
        </div>
      </footer>
    </div>
  </div>
{/if}

<style>
  .pane {
    height: 100%;
    overflow-y: auto;
    background: var(--bg);
    display: flex;
    flex-direction: column;
  }

  .inner {
    width: 100%;
    max-width: 560px;
    margin: auto;
    padding: 44px 28px 56px;
    display: flex;
    flex-direction: column;
    gap: 28px;
    animation: rise var(--t-enter) var(--ease-out) backwards;
  }

  @keyframes rise {
    from {
      opacity: 0;
      transform: translateY(6px);
    }
  }

  .done {
    display: flex;
    flex-direction: column;
    align-items: center;
    text-align: center;
    gap: 8px;
  }

  .emblem-wrap {
    margin-bottom: 6px;
  }

  .mark {
    display: block;
    overflow: visible;
  }

  .mark-ring {
    fill: none;
    stroke: var(--border-strong);
    stroke-width: 1.25;
  }

  .mark-check {
    fill: none;
    stroke: var(--text);
    stroke-width: 2;
    stroke-linecap: round;
    stroke-linejoin: round;
    stroke-dasharray: 1;
    animation: check-draw 420ms var(--ease-out) 120ms backwards;
  }

  @keyframes check-draw {
    from {
      stroke-dashoffset: 1;
      opacity: 0;
    }
  }

  .done-label {
    font-size: var(--fs-xs);
    font-weight: 500;
    color: var(--muted);
  }

  .headline {
    font-size: var(--fs-3xl);
    max-width: 24ch;
    text-wrap: balance;
    margin: 0;
  }

  .sub {
    margin: 0;
    font-size: var(--fs-xs);
    color: var(--muted);
  }

  /* ------------------------------------------------------------ telemetry */

  .stats {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    margin: 0;
    border-top: 1px solid var(--border);
    border-bottom: 1px solid var(--border);
  }

  .stat {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 14px 16px;
  }

  .stat + .stat {
    border-left: 1px solid var(--border);
  }

  .stat dt {
    font-size: var(--fs-xs);
    font-weight: 500;
    color: var(--muted);
  }

  .stat dd {
    margin: 0;
    font-size: var(--fs-xl);
    font-weight: 600;
    line-height: 1.15;
    color: var(--text);
    letter-spacing: -0.02em;
  }

  .stat dd.best {
    animation: pop 320ms var(--ease-out) 620ms backwards;
  }

  @keyframes pop {
    from {
      transform: scale(0.92);
      opacity: 0;
    }
  }

  .best-line {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    margin: -14px 0 0;
    color: var(--text-soft);
    font-size: var(--fs-xs);
    font-weight: 500;
  }

  /* --------------------------------------------------------- distribution */

  .dist-block {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .block-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .block-title {
    margin: 0;
    font-size: var(--fs-xs);
    font-weight: 500;
    color: var(--muted);
  }

  .graded-total {
    font-size: var(--fs-xs);
    color: var(--muted);
  }

  .dist {
    display: flex;
    gap: 2px;
    height: 6px;
    transform-origin: left center;
    animation: bar-grow 420ms var(--ease-out) 180ms backwards;
  }

  @keyframes bar-grow {
    from {
      transform: scaleX(0);
    }
  }

  [data-grade="again"] {
    --g: var(--danger);
  }
  [data-grade="hard"] {
    --g: var(--warn);
  }
  [data-grade="good"] {
    --g: var(--accent);
  }
  [data-grade="easy"] {
    --g: var(--ok);
  }

  .dist-seg {
    flex-basis: 0;
    min-width: 6px;
    border-radius: 2px;
    background: var(--g);
    opacity: 0.85;
  }

  .legend {
    display: flex;
    flex-wrap: wrap;
    gap: 6px 18px;
    margin: 0;
    padding: 0;
    list-style: none;
    font-size: var(--fs-xs);
    color: var(--text-soft);
  }

  .legend li {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  .legend li.zero {
    color: var(--muted);
    opacity: 0.55;
  }

  .dot {
    width: 6px;
    height: 6px;
    border-radius: 2px;
    background: var(--g);
  }

  .n {
    font-size: var(--fs-2xs);
    color: var(--muted);
  }

  /* ------------------------------------------------------------ recovered */

  .recovered {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .recovered ul {
    margin: 0;
    padding: 0;
    list-style: none;
    border-top: 1px solid var(--border);
  }

  .recovered li {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 9px 2px;
    border-bottom: 1px solid var(--border-subtle);
    font-size: var(--fs-sm);
    color: var(--text);
  }

  .vital-col {
    flex: none;
    display: inline-flex;
    align-items: center;
  }

  .item-title {
    flex: 1;
    min-width: 0;
  }

  .grade-tag {
    flex: none;
    font-size: var(--fs-xs);
    font-weight: 500;
    color: var(--g);
  }

  .more {
    margin: 2px 0 0;
    font-size: var(--fs-2xs);
    color: var(--muted);
  }

  /* --------------------------------------------------------------- footer */

  .done-foot {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 14px;
    padding-top: 20px;
    border-top: 1px solid var(--border);
  }

  .next {
    margin: 0;
    font-size: var(--fs-xs);
    color: var(--muted);
    text-align: center;
  }

  .actions {
    display: flex;
    justify-content: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .actions .kbd {
    margin-left: 3px;
  }

  @media (max-width: 520px) {
    .inner {
      padding: 28px 18px 36px;
    }
    .stats {
      grid-template-columns: 1fr;
    }
    .stat + .stat {
      border-left: none;
      border-top: 1px solid var(--border);
    }
  }
</style>
