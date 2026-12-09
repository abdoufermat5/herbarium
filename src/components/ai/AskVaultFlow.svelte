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
    <div class="ask-empty">
      <span class="ask-icon"><Icon name="sparkle" size={18} /></span>
      <h3 class="display">{t("ai.ask.title")}</h3>
      <p class="desc">{t("ai.ask.desc")}</p>
      <p class="hint">{t("ai.ask.empty")}</p>
    </div>
  {:else}
    <div class="thread" role="log" aria-live="polite">
      {#each messages as msg, i (i)}
        <article class="msg" class:user={msg.role === "user"} class:assistant={msg.role === "assistant"}>
          {#if msg.role === "user"}
            <p class="user-prompt">{msg.content}</p>
          {:else}
            <div class="assistant-head">
              <span class="assistant-icon"><Icon name="sparkle" size={11} /></span>
              <span class="assistant-label">Herbarium AI</span>
            </div>
            <p class="content">
              {#each parseSegments(msg.content) as seg, j (j)}
                {#if seg.kind === "link"}
                  <button
                    type="button"
                    class="cite-link"
                    onclick={() => openCitedPage(seg.pageId)}
                  >
                    {seg.label}
                  </button>
                {:else}
                  {seg.text}
                {/if}
              {/each}
            </p>
          {/if}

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
                    <Icon name="file-text" size={11} />
                    <span class="ellipsis">{src.title || t("common.untitled")}</span>
                  </button>
                {/each}
              </div>
              <div class="synth-row">
                <button
                  type="button"
                  class="btn btn-xs btn-ghost"
                  disabled={busy || synthesizing}
                  onclick={() => void synthesize(i, msg)}
                >
                  {#if synthesizing && synthesizingIdx === i}
                    <span class="spinner tiny"></span>
                    <span>{t("ai.ask.synthesizing")}</span>
                  {:else}
                    <Icon name="plus" size={11} />
                    <span>{t("ai.ask.synthesize")}</span>
                  {/if}
                </button>
              </div>
            </div>
          {/if}
        </article>
      {/each}

      {#if streaming}
        <article class="msg assistant streaming">
          <div class="assistant-head">
            <span class="assistant-icon"><Icon name="sparkle" size={11} /></span>
            <span class="assistant-label">Herbarium AI</span>
          </div>
          {#if streamingText}
            <p class="content">
              {#each parseSegments(streamingText) as seg, j (j)}
                {#if seg.kind === "link"}
                  <button
                    type="button"
                    class="cite-link"
                    onclick={() => openCitedPage(seg.pageId)}
                  >
                    {seg.label}
                  </button>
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
      <Icon name="folder" size={12} />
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
        <Icon name="refresh-cw" size={11} />
        <span>{t("ai.ask.clear")}</span>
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
      <button type="button" class="btn btn-sm btn-danger" onclick={stop}>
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
        <span>{t("ai.ask.send")}</span>
      </button>
    {/if}
  </div>
</footer>

<style>
  div.ai-body.chat-body {
    min-height: 300px;
    max-height: 54vh;
    padding: 0 16px;
  }

  .ask-empty {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 6px;
    padding: 36px 16px;
    text-align: center;
    margin: auto 0;
  }

  .ask-icon {
    display: inline-flex;
    color: var(--muted);
    margin-bottom: 4px;
  }

  .ask-empty h3 {
    margin: 0;
    font-size: var(--fs-md);
    font-weight: 560;
    color: var(--text);
  }

  .desc {
    margin: 0;
    max-width: 44ch;
    color: var(--text-soft);
    font-size: var(--fs-sm);
    line-height: 1.55;
  }

  .hint {
    margin: 2px 0 0;
    max-width: 46ch;
    color: var(--muted);
    font-size: var(--fs-xs);
    line-height: 1.45;
  }

  /* Hairline-divided Q&A stream (zero chat bubbles) */
  .thread {
    display: flex;
    flex-direction: column;
  }

  .msg {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 14px 0;
  }

  .msg + .msg {
    border-top: 1px solid var(--border-subtle);
  }

  .msg.user {
    padding-bottom: 10px;
  }

  .msg.user + .msg.assistant {
    border-top: none;
    padding-top: 0;
  }

  .user-prompt {
    margin: 0;
    color: var(--text);
    font-size: var(--fs-sm);
    font-weight: 540;
    line-height: 1.5;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .assistant-head {
    display: flex;
    align-items: center;
    gap: 6px;
    color: var(--muted);
  }
  .assistant-icon {
    display: inline-flex;
    color: var(--muted);
  }
  .assistant-label {
    font-size: 11px;
    font-weight: 500;
    color: var(--muted);
  }

  .content {
    margin: 0;
    color: var(--text-soft);
    font-size: var(--fs-sm);
    line-height: 1.62;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  /* Surgical muted-cobalt active inline citation */
  .cite-link {
    display: inline;
    padding: 0 4px;
    margin: 0 1px;
    border: none;
    border-bottom: 1px solid var(--accent-border);
    border-radius: 2px;
    background: var(--accent-soft);
    color: var(--accent);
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
    border-bottom-color: var(--accent);
    background: var(--accent-soft-hover);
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
    width: 1.5px;
    height: 1em;
    margin-left: 2px;
    vertical-align: -2px;
    background: var(--muted-strong);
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
    gap: 6px;
    width: 100%;
    padding-top: 6px;
  }

  .sources-row {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .sources-label {
    font-size: 11px;
    font-weight: 500;
    color: var(--muted);
    margin-right: 2px;
  }

  .source-pill {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    max-width: 220px;
    height: 23px;
    padding: 0 7px;
    border: 1px solid var(--border);
    border-radius: var(--radius-xs);
    background: var(--bg);
    color: var(--text-soft);
    font-size: var(--fs-2xs);
    cursor: pointer;
    transition:
      border-color var(--t-fast) var(--ease-out),
      color var(--t-fast) var(--ease-out),
      background var(--t-fast) var(--ease-out);
  }
  .source-pill:hover {
    border-color: var(--border-hover);
    color: var(--text);
    background: var(--surface-hover);
  }

  .synth-row {
    display: flex;
    align-items: center;
  }

  .err {
    margin: 12px 0;
    padding: 8px 10px;
    border-radius: var(--radius-xs);
    border: 1px solid var(--danger-border);
    background: var(--danger-soft);
    color: var(--danger);
    font-size: var(--fs-xs);
    overflow-wrap: anywhere;
  }

  /* ---- Composer ---- */
  footer.ai-foot.composer {
    flex-direction: column;
    align-items: stretch;
    justify-content: flex-start;
    gap: 8px;
    padding: 10px 16px 12px;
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
    height: 24px;
    max-width: 220px;
    padding: 0 8px;
    border: 1px solid var(--border);
    border-radius: var(--radius-xs);
    background: var(--bg);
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
    min-height: 32px;
    max-height: 120px;
    padding: 6px 10px;
    border: 1px solid var(--border-input);
    border-radius: var(--radius-sm);
    background: var(--bg);
    color: var(--text);
    font: inherit;
    font-size: var(--fs-sm);
    line-height: 1.45;
    resize: none;
  }

  .composer-input-row textarea:focus {
    outline: none;
    background: var(--bg);
    border-color: var(--accent);
    box-shadow: 0 0 0 2px var(--accent-ring);
  }

  .spinner.tiny {
    width: 11px;
    height: 11px;
  }
</style>
