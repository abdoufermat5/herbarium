<script lang="ts" module>
  export type OrganizeStep = "options" | "working" | "review" | "applying";
</script>

<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import { listen, type UnlistenFn } from "@tauri-apps/api/event";
  import { api } from "../../lib/api";
  import { app, errorMessage, reloadPages, toast } from "../../lib/state.svelte";
  import { t } from "../../lib/i18n.svelte";
  import type { OrganizeMove, OrganizePlan } from "../../lib/types";
  import Icon from "../../lib/Icon.svelte";

  /* Organize with AI, inside the AI panel: ask for a plan, review it, apply it. */

  const KEY = "organize:library";

  let {
    scope = $bindable("unsorted"),
    wishes = $bindable(""),
    step = $bindable("options"),
    autostart = false,
    ready,
    onClose,
  }: {
    scope?: "unsorted" | "all";
    wishes?: string;
    step?: OrganizeStep;
    /** Ask for a plan at once instead of showing the options first. */
    autostart?: boolean;
    /** An AI service is set up. */
    ready: boolean;
    onClose: () => void;
  } = $props();

  let plan = $state<OrganizePlan | null>(null);
  let picked = $state<Set<string>>(new Set());
  let error = $state<string | null>(null);
  let chars = $state(0);
  let started = $state(0);
  let now = $state(0);
  let unlisten: UnlistenFn | null = null;
  let timer: ReturnType<typeof setInterval> | null = null;
  let destroyed = false;

  const unsortedCount = $derived(app.library.filter((p) => !p.folder || p.folder.toLowerCase() === "inbox").length);
  const elapsed = $derived(step === "working" ? Math.max(0, Math.round((now - started) / 1000)) : 0);

  /** The moves grouped by where they go, biggest group first. */
  const groups = $derived.by(() => {
    const by = new Map<string, { to: string | null; isNew: boolean; moves: OrganizeMove[] }>();
    for (const m of plan?.moves ?? []) {
      const key = m.to ?? "";
      const g = by.get(key) ?? { to: m.to, isNew: m.newFolder, moves: [] };
      g.moves.push(m);
      by.set(key, g);
    }
    return [...by.values()].sort((a, b) => b.moves.length - a.moves.length);
  });
  const chosen = $derived((plan?.moves ?? []).filter((m) => picked.has(m.id)));
  const folderCount = $derived(new Set(chosen.filter((m) => m.newFolder && m.to).map((m) => m.to)).size);

  async function run() {
    if (!ready || step !== "options") return;
    step = "working";
    error = null;
    chars = 0;
    started = now = Date.now();
    timer = setInterval(() => (now = Date.now()), 500);
    try {
      const result = await api.organizePlan(scope, wishes);
      if (destroyed) return;
      plan = result;
      picked = new Set(result.moves.map((m) => m.id));
      step = "review";
    } catch (e) {
      const msg = errorMessage(e);
      error = msg === "cancelled" ? null : msg;
      step = "options";
    } finally {
      if (timer) clearInterval(timer);
      timer = null;
    }
  }

  function cancel() {
    void api.cancelOrganize();
  }

  function toggle(id: string) {
    const next = new Set(picked);
    if (!next.delete(id)) next.add(id);
    picked = next;
  }

  function toggleGroup(moves: OrganizeMove[]) {
    const next = new Set(picked);
    const all = moves.every((m) => next.has(m.id));
    for (const m of moves) {
      if (all) next.delete(m.id);
      else next.add(m.id);
    }
    picked = next;
  }

  /** Move and tag the chosen pages, grouped so each call does one kind of change. */
  async function apply() {
    if (chosen.length === 0 || step !== "review") return;
    step = "applying";
    const moves = chosen;
    const done: OrganizeMove[] = [];
    let failed = 0;
    try {
      const batches = new Map<string, OrganizeMove[]>();
      for (const m of moves) {
        const key = `${m.to === m.from ? "-" : (m.to ?? "")}|${m.addTags.join(",")}`;
        batches.set(key, [...(batches.get(key) ?? []), m]);
      }
      for (const batch of batches.values()) {
        const first = batch[0];
        const result = await api.bulkUpdate(
          batch.map((m) => m.id),
          { ...(first.to !== first.from ? { folder: first.to ?? null } : {}), addTags: first.addTags },
        );
        const ok = new Set(result.updated.map((m) => m.id));
        for (const m of batch) {
          if (ok.has(m.id)) done.push(m);
          else failed++;
        }
      }
    } catch (e) {
      console.error(e);
      toast(errorMessage(e), "error");
    }
    await reloadPages(true);
    step = "review";
    onClose();
    if (done.length > 0) {
      toast(
        failed > 0
          ? t("organize.appliedPartial", { count: done.length, failed })
          : t("organize.applied", { count: done.length }),
        failed > 0 ? "info" : "success",
        15000,
        { label: t("organize.undo"), run: () => void undo(done) },
      );
    }
  }

  /** Put the pages back where they were and take the added tags off again. */
  async function undo(moves: OrganizeMove[]) {
    try {
      const batches = new Map<string, OrganizeMove[]>();
      for (const m of moves) {
        const key = `${m.to === m.from ? "-" : (m.from ?? "")}|${m.addTags.join(",")}`;
        batches.set(key, [...(batches.get(key) ?? []), m]);
      }
      for (const batch of batches.values()) {
        const first = batch[0];
        await api.bulkUpdate(
          batch.map((m) => m.id),
          { ...(first.to !== first.from ? { folder: first.from ?? null } : {}), removeTags: first.addTags },
        );
      }
      await reloadPages(true);
      toast(t("organize.undone"), "success");
    } catch (e) {
      toast(errorMessage(e), "error");
    }
  }

  onMount(async () => {
    const stop = await listen<{ id: string; chars: number }>("remix-progress", (e) => {
      if (e.payload.id === KEY && e.payload.chars > 0) chars = e.payload.chars;
    });
    if (destroyed) stop();
    else unlisten = stop;
  });

  // Started from the panel's list: the scope is already chosen. Once only.
  let autostarted = false;
  $effect(() => {
    if (autostart && ready && !autostarted) {
      autostarted = true;
      void run();
    }
  });

  onDestroy(() => {
    destroyed = true;
    if (step === "working") cancel();
    unlisten?.();
    if (timer) clearInterval(timer);
  });
</script>

<div class="ai-body">
  {#if step === "options"}
    <p class="intro">{t("organize.intro")}</p>

    <div class="scopes" role="radiogroup" aria-label={t("organize.scope")}>
      <button
        type="button"
        role="radio"
        aria-checked={scope === "unsorted"}
        class="scope"
        class:on={scope === "unsorted"}
        onclick={() => (scope = "unsorted")}
      >
        <span class="scope-head">
          <span class="scope-icon"><Icon name="folders" size={14} /></span>
          <strong>{t("organize.scopeUnsorted")}</strong>
          <span class="scope-count mono-num">{unsortedCount}</span>
        </span>
        <span class="scope-desc">{t("organize.scopeUnsortedText", { count: unsortedCount })}</span>
      </button>

      <button
        type="button"
        role="radio"
        aria-checked={scope === "all"}
        class="scope"
        class:on={scope === "all"}
        onclick={() => (scope = "all")}
      >
        <span class="scope-head">
          <span class="scope-icon"><Icon name="tree-structure" size={14} /></span>
          <strong>{t("organize.scopeAll")}</strong>
          <span class="scope-count mono-num">{app.library.length}</span>
        </span>
        <span class="scope-desc">{t("organize.scopeAllText", { count: app.library.length })}</span>
      </button>
    </div>

    <label class="field">
      <span>{t("organize.wishes")}</span>
      <textarea rows="2" bind:value={wishes} placeholder={t("organize.wishesPlaceholder")}></textarea>
    </label>

    {#if error}
      <p class="err" role="alert">{error}</p>
    {/if}
  {:else if step === "working"}
    <div class="working" role="status" aria-live="polite">
      <span class="spinner"></span>
      <div class="working-copy">
        <strong>{t("organize.working")}</strong>
        <span class="muted small mono-num">
          {chars > 0 ? t("organize.writing", { chars, seconds: elapsed }) : t("organize.reading", { seconds: elapsed })}
        </span>
      </div>
    </div>
    <div class="progress-bar" aria-hidden="true"><span></span></div>
  {:else if plan}
    <p class="summary display">{plan.summary || t("organize.summaryNone")}</p>
    {#if plan.leftOut > 0}
      <p class="muted small note"><Icon name="info" size={12} />{t("organize.leftOut", { count: plan.leftOut })}</p>
    {/if}
    {#if plan.moves.length === 0}
      <div class="in-order">
        <span class="ok-icon"><Icon name="circle-check" size={18} /></span>
        <strong>{t("organize.inOrder")}</strong>
        <span class="muted small">{t("organize.inOrderText", { count: plan.considered })}</span>
      </div>
    {:else}
      <div class="review">
        {#each groups as g (g.to ?? "")}
          <section class="group">
            <header>
              <label class="check">
                <input
                  type="checkbox"
                  checked={g.moves.every((m) => picked.has(m.id))}
                  indeterminate={g.moves.some((m) => picked.has(m.id)) && !g.moves.every((m) => picked.has(m.id))}
                  onchange={() => toggleGroup(g.moves)}
                  disabled={step === "applying"}
                />
                <span class="folder-icon">
                  <Icon name={g.isNew ? "folder-plus" : "folder"} size={13} />
                </span>
                <strong class="ellipsis">{g.to ?? t("organize.topLevel")}</strong>
              </label>
              {#if g.isNew}<span class="new-label">{t("organize.newFolder")}</span>{/if}
              <span class="count mono-num">{g.moves.length}</span>
            </header>
            <ul>
              {#each g.moves as m (m.id)}
                <li>
                  <label class="check row">
                    <input type="checkbox" checked={picked.has(m.id)} onchange={() => toggle(m.id)} disabled={step === "applying"} />
                    <span class="what">
                      <span class="title">{m.title}</span>
                      <span class="meta">
                        {#if m.to !== m.from}
                          <span class="from-pill">{t("organize.from", { folder: m.from ?? t("organize.topLevel") })}</span>
                        {/if}
                        {#each m.addTags as tag (tag)}
                          <span class="tag-add">+{tag}</span>
                        {/each}
                        {#if m.reason}
                          <span class="reason">{m.reason}</span>
                        {/if}
                      </span>
                    </span>
                  </label>
                </li>
              {/each}
            </ul>
          </section>
        {/each}
      </div>
    {/if}
  {/if}
</div>

<footer class="ai-foot">
  {#if step === "review" && plan && plan.moves.length > 0}
    <span class="muted small mono-num">
      {t("organize.chosen", { count: chosen.length })}{folderCount > 0 ? ` · ${t("organize.newFolders", { count: folderCount })}` : ""}
    </span>
  {:else if step === "options"}
    <span class="muted small">{t("organize.privacy")}</span>
  {:else}
    <span></span>
  {/if}

  <div class="buttons">
    {#if step === "options"}
      <button type="button" class="btn btn-sm btn-primary" onclick={run} disabled={!ready}>
        <Icon name="sparkle" size={13} />
        <span>{t("organize.suggest")}</span>
      </button>
    {:else if step === "working"}
      <button type="button" class="btn btn-sm" onclick={cancel}>{t("common.cancel")}</button>
    {:else if step === "review"}
      <button type="button" class="btn btn-sm" onclick={onClose}>
        {plan && plan.moves.length > 0 ? t("organize.discard") : t("common.close")}
      </button>
      {#if plan && plan.moves.length > 0}
        <button type="button" class="btn btn-sm" onclick={() => ((step = "options"), (plan = null))}>
          {t("organize.again")}
        </button>
        <button type="button" class="btn btn-sm btn-primary" onclick={apply} disabled={chosen.length === 0}>
          {t("organize.apply", { count: chosen.length })}
        </button>
      {/if}
    {:else}
      <button type="button" class="btn btn-sm btn-primary" disabled>
        <span class="spinner small"></span>
        <span>{t("organize.applying")}</span>
      </button>
    {/if}
  </div>
</footer>

<style>
  .intro {
    margin: 0;
    color: var(--text-soft);
    font-size: var(--fs-sm);
    line-height: 1.55;
  }
  .muted {
    margin: 0;
    color: var(--muted);
    font-size: var(--fs-sm);
  }
  .small {
    font-size: var(--fs-xs);
  }
  .note {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .scopes {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(220px, 1fr));
    gap: 8px;
  }
  .scope {
    display: flex;
    flex-direction: column;
    gap: 5px;
    padding: 11px 13px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--bg);
    color: var(--text);
    text-align: left;
    cursor: pointer;
    transition:
      background var(--t-fast) var(--ease-out),
      border-color var(--t-fast) var(--ease-out);
  }
  .scope:hover {
    background: var(--surface-hover);
    border-color: var(--border-strong);
  }
  .scope.on {
    background: var(--surface-active);
    border-color: var(--border-hover);
  }
  .scope-head {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .scope-icon {
    flex: none;
    color: var(--muted);
    display: inline-flex;
  }
  .scope.on .scope-icon {
    color: var(--text);
  }
  .scope-head strong {
    flex: 1;
    font-size: var(--fs-sm);
    font-weight: 540;
  }
  .scope-count {
    font-size: var(--fs-2xs);
    color: var(--muted);
  }
  .scope-desc {
    font-size: var(--fs-xs);
    color: var(--muted);
    line-height: 1.45;
  }

  .err {
    margin: 0;
    padding: 8px 10px;
    border-radius: var(--radius-xs);
    border: 1px solid var(--danger-border);
    background: var(--danger-soft);
    color: var(--danger);
    font-size: var(--fs-xs);
  }

  .working {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 16px 0 4px;
  }
  .working-copy {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .progress-bar {
    position: relative;
    height: 2px;
    background: var(--sunken);
    overflow: hidden;
  }
  .progress-bar span {
    position: absolute;
    inset: 0 auto 0 0;
    width: 32%;
    background: var(--accent);
    animation: org-slide 1.3s var(--ease-out) infinite;
  }
  @keyframes org-slide {
    from {
      transform: translateX(-100%);
    }
    to {
      transform: translateX(340%);
    }
  }

  .summary {
    margin: 0;
    font-size: var(--fs-md);
    line-height: 1.45;
    color: var(--text);
  }

  .in-order {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
    padding: 28px 12px;
    text-align: center;
  }
  .ok-icon {
    display: inline-flex;
    color: var(--ok);
  }

  /* Hairline-divided flat review list (zero nested cards) */
  .review {
    display: flex;
    flex-direction: column;
    border-top: 1px solid var(--border);
  }
  .group {
    border-bottom: 1px solid var(--border);
  }
  .group > header {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 9px 4px;
    border-bottom: 1px solid var(--border-subtle);
  }
  .group > header .check {
    flex: 1;
    min-width: 0;
  }
  .folder-icon {
    display: inline-flex;
    color: var(--muted);
  }
  .new-label {
    font-family: var(--mono);
    font-size: 10.5px;
    color: var(--muted);
    padding: 0 5px;
    border-radius: var(--radius-xs);
    background: var(--sunken);
  }
  .check {
    display: flex;
    align-items: center;
    gap: 9px;
    cursor: pointer;
    font-size: var(--fs-sm);
  }
  .count {
    color: var(--muted);
    font-size: var(--fs-xs);
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  li + li {
    border-top: 1px solid var(--border-subtle);
  }
  .row {
    align-items: flex-start;
    padding: 8px 4px 8px 20px;
    transition: background var(--t-instant) var(--ease-out);
  }
  .row:hover {
    background: var(--surface-hover);
  }
  .what {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }
  .title {
    font-weight: 480;
    color: var(--text);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .meta {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px 8px;
    color: var(--muted);
    font-size: var(--fs-xs);
  }
  .from-pill {
    font-family: var(--mono);
    font-size: var(--fs-2xs);
    color: var(--muted-strong);
  }
  .tag-add {
    display: inline-flex;
    align-items: center;
    padding: 0 5px;
    border-radius: var(--radius-xs);
    background: var(--sunken);
    color: var(--text-soft);
    font-family: var(--mono);
    font-size: 10.5px;
    font-weight: 500;
  }
  .reason {
    color: var(--muted);
  }

  .buttons {
    display: flex;
    flex: none;
    gap: 8px;
  }
  .spinner.small {
    width: 12px;
    height: 12px;
  }
</style>
