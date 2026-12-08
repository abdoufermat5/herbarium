<script lang="ts">
  import { onDestroy, onMount, tick } from "svelte";
  import { listen, type UnlistenFn } from "@tauri-apps/api/event";
  import { api } from "../../lib/api";
  import { t } from "../../lib/i18n.svelte";
  import Icon from "../../lib/Icon.svelte";
  import { app, errorMessage, openPage, reloadPages, toast } from "../../lib/state.svelte";
  import type { AskSource, AskVaultDelta, ChatTurn } from "../../lib/types";

  interface VaultMessage {
    role: "user" | "assistant";
    content: string;
    sources?: AskSource[];
  }

  type Segment =
    | { kind: "text"; text: string }
    | { kind: "link"; label: string; pageId: string };

  const CITE_RE = /\[([^\]]+)\]\(herbarium-app:\/\/open\/([^)\s]+)\)/g;

  let {
    busy = $bindable(false),
    initialQuestion = "",
    ready,
    onClose,
  }: {
    busy?: boolean;
    initialQuestion?: string;
    ready: boolean;
    onClose: () => void;
  } = $props();

  let messages = $state<VaultMessage[]>([]);
  // svelte-ignore state_referenced_locally
  let draft = $state(initialQuestion);
  let folder = $state<string>("");
  let streaming = $state(false);
  let streamingText = $state("");
  let chatId = $state("");
  let synthesizing = $state(false);
  let synthesizingIdx = $state<number | null>(null);
  let error = $state<string | null>(null);

  let scrollEl: HTMLDivElement | undefined = $state();
  let inputEl: HTMLTextAreaElement | undefined = $state();
  let unlisten: UnlistenFn | null = null;
  let destroyed = false;

  function safeDecode(raw: string): string {
    try {
      return decodeURIComponent(raw);
    } catch {
      return raw;
    }
  }

  function parseSegments(content: string): Segment[] {
    const out: Segment[] = [];
    let last = 0;
    for (const m of content.matchAll(CITE_RE)) {
      const idx = m.index ?? 0;
      if (idx > last) out.push({ kind: "text", text: content.slice(last, idx) });
      out.push({ kind: "link", label: m[1], pageId: safeDecode(m[2]) });
      last = idx + m[0].length;
    }
    if (last < content.length) out.push({ kind: "text", text: content.slice(last) });
    return out;
  }

  function scrollToBottom() {
    if (!scrollEl) return;
    scrollEl.scrollTop = scrollEl.scrollHeight;
  }

  function autoGrow() {
    if (!inputEl) return;
    inputEl.style.height = "auto";
    inputEl.style.height = `${Math.min(inputEl.scrollHeight, 120)}px`;
  }

  function nextChatId(): string {
    if (typeof crypto !== "undefined" && typeof crypto.randomUUID === "function") {
      return crypto.randomUUID();
    }
    return `ask-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`;
  }

  function openCitedPage(pageId: string) {
    onClose();
    void openPage(pageId);
  }

  async function send() {
    const content = draft.trim();
    if (!content || streaming || synthesizing || !ready) return;

    const turns: ChatTurn[] = [
      ...messages.map((m) => ({ role: m.role, content: m.content })),
      { role: "user", content },
    ];

    messages = [...messages, { role: "user", content }];
    draft = "";
    if (inputEl) inputEl.style.height = "auto";
    error = null;

    const id = nextChatId();
    chatId = id;
    streamingText = "";
    streaming = true;
    busy = true;
    await tick();
    scrollToBottom();

    try {
      const res = await api.askVault(id, turns, folder || null);
      if (destroyed) return;
      messages = [...messages, { role: "assistant", content: res.answer, sources: res.sources }];
      streamingText = "";
    } catch (e) {
      if (destroyed) return;
      const msg = errorMessage(e);
      if (msg === "cancelled") {
        const partial = streamingText.trim();
        if (partial) {
          messages = [...messages, { role: "assistant", content: partial }];
        }
        error = null;
      } else {
        error = msg;
      }
    } finally {
      if (!destroyed) {
        streamingText = "";
        chatId = "";
        streaming = false;
        busy = synthesizing;
        await tick();
        scrollToBottom();
        inputEl?.focus();
      }
    }
  }

  function stop() {
    if (chatId) void api.cancelAskVault(chatId);
  }

  function clearChat() {
    if (streaming || synthesizing) return;
    messages = [];
    streamingText = "";
    error = null;
    inputEl?.focus();
  }

  function questionFor(index: number): string {
    for (let i = index - 1; i >= 0; i--) {
      if (messages[i].role === "user") return messages[i].content;
    }
    return "";
  }

  function deriveTitle(question: string): string {
    const cleaned = question.replace(/\s+/g, " ").trim().replace(/[?!.]+$/, "");
    if (!cleaned) return t("ai.ask.title");
    const capped = cleaned.length > 72 ? `${cleaned.slice(0, 69).trimEnd()}…` : cleaned;
    return capped.charAt(0).toUpperCase() + capped.slice(1);
  }

  async function synthesize(index: number, msg: VaultMessage) {
    if (streaming || synthesizing) return;
    const lastQuestion = questionFor(index);
    const title = deriveTitle(lastQuestion);
    const sourceIds = (msg.sources ?? []).map((s) => s.id);
    synthesizing = true;
    synthesizingIdx = index;
    busy = true;
    error = null;
    try {
      const created = await api.synthesizeVaultPage(
        title,
        lastQuestion,
        msg.content,
        sourceIds,
        folder || null,
      );
      if (destroyed) return;
      synthesizing = false;
      synthesizingIdx = null;
      busy = streaming;
      void reloadPages();
      toast(t("ai.ask.synthesized", { title: created.title }), "success");
      onClose();
      void openPage(created.id);
    } catch (e) {
      if (destroyed) return;
      const err = errorMessage(e);
      error = err;
      toast(err, "error");
    } finally {
      if (!destroyed) {
        synthesizing = false;
        synthesizingIdx = null;
        busy = streaming;
      }
    }
  }

  function onComposerKey(e: KeyboardEvent) {
    if (e.key === "Enter" && !e.shiftKey && !e.isComposing) {
      e.preventDefault();
      void send();
    }
  }

  onMount(() => {
    inputEl?.focus();
    autoGrow();
    void listen<AskVaultDelta>("ask-vault-delta", (e) => {
      if (destroyed) return;
      if (chatId && e.payload.id === chatId && e.payload.delta) {
        streamingText += e.payload.delta;
        void tick().then(scrollToBottom);
      }
    }).then((stopListening) => {
      if (destroyed) stopListening();
      else unlisten = stopListening;
    });
  });

  onDestroy(() => {
    destroyed = true;
    if (streaming && chatId) void api.cancelAskVault(chatId);
    unlisten?.();
  });
</script>

<div class="ai-body chat-body" bind:this={scrollEl}>
  {#if messages.length === 0 && !streaming}
    <div class="empty">
      <span class="empty-icon"><Icon name="sparkle" size={20} /></span>
      <h3>{t("ai.ask.title")}</h3>
      <p class="desc">{t("ai.ask.desc")}</p>
      <p class="hint">{t("ai.ask.empty")}</p>
    </div>
  {:else}
    <div class="thread" role="log" aria-live="polite">
      {#each messages as msg, i (i)}
        <article class="msg" class:user={msg.role === "user"} class:assistant={msg.role === "assistant"}>
          <div class="bubble">
            {#if msg.role === "user"}
              <p class="content">{msg.content}</p>
            {:else}
              <p class="content">
                {#each parseSegments(msg.content) as seg, j (j)}
                  {#if seg.kind === "link"}
                    <button
                      type="button"
                      class="cite-link"
                      onclick={() => openCitedPage(seg.pageId)}
                    >{seg.label}</button>
                  {:else}
                    {seg.text}
                  {/if}
                {/each}
              </p>
            {/if}
          </div>

          {#if msg.role === "assistant" && msg.sources?.length}
            <div class="sources-block">
              <div class="sources-row">
                <span class="sources-label">{t("ai.ask.sources")}</span>
                {#each msg.sources as src (src.id)}
                  <button
                    type="button"
                    class="source-pill"
                    title={src.snippet || src.title}
                    onclick={() => openCitedPage(src.id)}
                  >
                    <Icon name="file-text" size={12} />
                    <span class="ellipsis">{src.title || t("common.untitled")}</span>
                  </button>
                {/each}
              </div>
              <div class="synth-row">
                <button
                  type="button"
                  class="btn btn-xs synth-btn"
                  disabled={busy || synthesizing}
                  onclick={() => void synthesize(i, msg)}
                >
                  {#if synthesizing && synthesizingIdx === i}
                    <span class="spinner tiny"></span>
                    {t("ai.ask.synthesizing")}
                  {:else}
                    <Icon name="plus" size={12} />
                    {t("ai.ask.synthesize")}
                  {/if}
                </button>
              </div>
            </div>
          {/if}
        </article>
      {/each}

      {#if streaming}
        <article class="msg assistant streaming">
          <div class="bubble">
            {#if streamingText}
              <p class="content">
                {#each parseSegments(streamingText) as seg, j (j)}
                  {#if seg.kind === "link"}
                    <button
                      type="button"
                      class="cite-link"
                      onclick={() => openCitedPage(seg.pageId)}
                    >{seg.label}</button>
                  {:else}
                    {seg.text}
                  {/if}
                {/each}
                <span class="cursor" aria-hidden="true"></span>
              </p>
            {:else}
              <div class="thinking">
                <span class="spinner tiny"></span>
                <span>{t("ai.ask.title")}…</span>
              </div>
            {/if}
          </div>
        </article>
      {/if}
    </div>
  {/if}

  {#if error}
    <p class="err" role="alert">{error}</p>
  {/if}
</div>

<footer class="ai-foot composer">
  <div class="composer-bar">
    <div class="scope-wrap">
      <Icon name="folder" size={13} />
      <select
        class="scope-select"
        aria-label={t("ai.ask.allFolders")}
        bind:value={folder}
        disabled={busy || synthesizing}
      >
        <option value="">{t("ai.ask.allFolders")}</option>
        {#each app.folders as f (f)}
          <option value={f}>{f}</option>
        {/each}
      </select>
    </div>

    {#if messages.length > 0}
      <button
        type="button"
        class="btn btn-xs btn-ghost"
        disabled={busy || synthesizing}
        onclick={clearChat}
      >
        <Icon name="refresh-cw" size={12} />
        {t("ai.ask.clear")}
      </button>
    {/if}
  </div>

  <div class="composer-input-row">
    <textarea
      bind:this={inputEl}
      bind:value={draft}
      rows="1"
      placeholder={t("ai.ask.placeholder")}
      aria-label={t("ai.ask.placeholder")}
      disabled={!ready || busy || synthesizing}
      oninput={autoGrow}
      onkeydown={onComposerKey}
    ></textarea>

    {#if streaming}
      <button type="button" class="btn btn-sm" onclick={stop}>
        {t("ai.ask.stop")}
      </button>
    {:else}
      <button
        type="button"
        class="btn btn-sm btn-primary"
        disabled={!ready || !draft.trim() || synthesizing}
        onclick={() => void send()}
      >
        <Icon name="sparkle" size={13} />
        {t("ai.ask.send")}
      </button>
    {/if}
  </div>
</footer>

<style>
  div.ai-body.chat-body {
    min-height: 280px;
    max-height: 54vh;
  }

  .empty {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 8px;
    padding: 36px 16px;
    text-align: center;
    margin: auto 0;
  }

  .empty-icon {
    display: grid;
    place-items: center;
    width: 40px;
    height: 40px;
    border-radius: 9999px;
    background: var(--leaf-soft);
    color: var(--leaf);
    margin-bottom: 4px;
  }

  .empty h3 {
    margin: 0;
    font-family: var(--font-display);
    font-variation-settings: var(--font-display-settings);
    font-size: calc(var(--fs-lg) * var(--display-size-adjust));
    font-weight: 500;
    color: var(--text);
  }

  .desc {
    margin: 0;
    max-width: 420px;
    color: var(--text-soft);
    font-size: var(--fs-sm);
    line-height: 1.5;
  }

  .hint {
    margin: 2px 0 0;
    max-width: 420px;
    color: var(--muted);
    font-size: var(--fs-xs);
    line-height: 1.45;
  }

  .thread {
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  .msg {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .msg.user {
    align-items: flex-end;
  }

  .msg.assistant {
    align-items: flex-start;
  }

  .bubble {
    max-width: 92%;
    padding: 10px 13px;
    border-radius: var(--radius);
    font-size: var(--fs-sm);
    line-height: 1.55;
  }

  .msg.user .bubble {
    background: var(--sunken);
    color: var(--text);
    border: 1px solid var(--border);
  }

  .msg.assistant .bubble {
    max-width: 100%;
    padding: 12px 14px;
    background: var(--raised);
    color: var(--text);
    border: 1px solid var(--border);
  }

  .content {
    margin: 0;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .cite-link {
    display: inline;
    padding: 1px 6px;
    margin: 0 1px;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-xs);
    background: var(--leaf-soft);
    color: var(--leaf);
    font: inherit;
    font-size: var(--fs-xs);
    font-weight: 500;
    cursor: pointer;
    vertical-align: baseline;
    transition:
      background var(--t-fast) var(--ease-out),
      border-color var(--t-fast) var(--ease-out);
  }

  .cite-link:hover {
    border-color: var(--leaf);
    background: var(--surface);
  }

  .thinking {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    color: var(--muted);
    font-size: var(--fs-xs);
  }

  .cursor {
    display: inline-block;
    width: 2px;
    height: 1em;
    margin-left: 2px;
    vertical-align: -2px;
    background: var(--leaf);
    animation: blink 1s steps(2, start) infinite;
  }

  @keyframes blink {
    to {
      opacity: 0;
    }
  }

  .sources-block {
    display: flex;
    flex-direction: column;
    gap: 8px;
    width: 100%;
  }

  .sources-row {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .sources-label {
    font-size: var(--fs-2xs);
    font-weight: 500;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--muted);
    margin-right: 2px;
  }

  .source-pill {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    max-width: 220px;
    height: 24px;
    padding: 0 9px;
    border: 1px solid var(--border);
    border-radius: 9999px;
    background: var(--surface);
    color: var(--text-soft);
    font-size: var(--fs-xs);
    cursor: pointer;
    transition:
      border-color var(--t-fast) var(--ease-out),
      color var(--t-fast) var(--ease-out),
      background var(--t-fast) var(--ease-out);
  }

  .source-pill:hover {
    border-color: var(--leaf);
    color: var(--leaf);
    background: var(--leaf-soft);
  }

  .synth-row {
    display: flex;
    align-items: center;
  }

  .synth-btn {
    color: var(--leaf);
    border-color: var(--border-strong);
  }

  .synth-btn:hover:not(:disabled) {
    border-color: var(--leaf);
    background: var(--leaf-soft);
  }

  .err {
    margin: 0;
    padding: 8px 10px;
    border-radius: var(--radius-sm);
    background: var(--danger-soft);
    color: var(--danger);
    font-size: var(--fs-sm);
    overflow-wrap: anywhere;
  }

  /* --------------------------------------------------------------- composer */

  footer.ai-foot.composer {
    flex-direction: column;
    align-items: stretch;
    justify-content: flex-start;
    gap: 8px;
    padding: 10px 14px 12px;
  }

  .composer-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .scope-wrap {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    color: var(--muted);
  }

  .scope-select {
    height: 26px;
    max-width: 220px;
    padding: 0 8px;
    border: 1px solid var(--border);
    border-radius: var(--radius-xs);
    background: var(--surface);
    color: var(--text-soft);
    font-size: var(--fs-xs);
  }

  .composer-input-row {
    display: flex;
    align-items: flex-end;
    gap: 8px;
  }

  .composer-input-row textarea {
    flex: 1;
    min-height: 34px;
    max-height: 120px;
    padding: 7px 10px;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-sm);
    background: var(--surface);
    color: var(--text);
    font: inherit;
    font-size: var(--fs-sm);
    line-height: 1.45;
    resize: none;
  }

  .composer-input-row textarea:focus {
    outline: none;
    border-color: var(--border-input-hover);
    box-shadow: 0 0 0 3px var(--accent-ring);
  }

  .spinner.tiny {
    width: 11px;
    height: 11px;
  }
</style>
