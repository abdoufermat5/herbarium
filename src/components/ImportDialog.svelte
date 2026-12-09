<script lang="ts">
  import { onMount, onDestroy, tick } from "svelte";
  import { api } from "../lib/api";
  import { app, pendingFiles, reloadPages, openPage, toast, errorMessage } from "../lib/state.svelte";
  import { plural } from "../lib/format";
  import type { ImportFile, UrlDuplicate } from "../lib/types";
  import Icon from "../lib/Icon.svelte";
  import { t } from "../lib/i18n.svelte";
  import { prefs, lastImportFolder, rememberImportFolder } from "../lib/prefs.svelte";
  import Select, { type SelectOption } from "./Select.svelte";
  import Switch from "./settings/Switch.svelte";

  type Tab = "files" | "paste" | "url";
  const TABS: readonly Tab[] = ["files", "paste", "url"];

  let tab = $state<Tab>("files");
  let urlValue = $state("");
  let cleanArticle = $state(true);
  let remoteDuplicates = $state<UrlDuplicate[]>([]);
  let dupTimer: ReturnType<typeof setTimeout> | null = null;
  let dupSeq = 0;
  let pasted = $state("");
  /** A large paste, kept out of the textarea: laying out megabytes of text
   *  there would freeze the window. Shown as a summary instead. */
  let bigPaste = $state<string | null>(null);
  const BIG_PASTE = 100_000;
  const pasteContent = $derived(bigPaste ?? pasted);
  const bigPasteTitle = $derived(
    bigPaste ? (/<title[^>]*>([^<]{0,200})/i.exec(bigPaste.slice(0, 20_000))?.[1]?.trim() ?? "") : "",
  );

  function onPaste(e: ClipboardEvent) {
    const text = e.clipboardData?.getData("text/plain") ?? "";
    if (text.length < BIG_PASTE) return;
    e.preventDefault();
    bigPaste = text;
    pasted = "";
  }
  let dragDepth = $state(0);
  let staged = $state<File[]>([]);
  let dragOver = $derived(dragDepth > 0);
  let busy = $state(false);
  let message = $state("");
  let messageErr = $state(false);
  /** Files that went in during this visit, shown ticked above the ones still waiting. */
  let imported = $state<File[]>([]);
  /** Why each staged file failed, by file key (empty when the importer gave no reason). */
  let failed = $state<Record<string, string>>({});
  /** Set once everything is in: the dialog then shows the result instead of the form. */
  let outcome = $state<{ count: number; folder: string } | null>(null);
  let doneBtn = $state<HTMLButtonElement | undefined>(undefined);
  let importedTotal = 0;
  // Network access for the pages about to be imported; starts from the vault
  // default and is overridable per import. `cdnTouched` keeps a late-arriving
  // default from clobbering an explicit choice (drop metadata or the switch).
  let allowCdn = $state(false);
  let cdnTouched = false;

  // Destination folder; "" is the vault root. Where it starts is a setting.
  let destination = $state(
    prefs.importTarget === "root" ? "" : prefs.importTarget === "last" ? lastImportFolder() : (app.folderFilter ?? ""),
  );
  // A folder that vanished since it was chosen (e.g. deleted on disk) falls back to the root.
  const target = $derived(app.folders.includes(destination) ? destination : "");
  const destOptions = $derived<SelectOption<string>[]>([
    { value: "", label: t("import.rootFolder"), icon: "folder" },
    ...app.folders.map((f) => ({ value: f, label: f, icon: "folder" as const })),
  ]);

  let dialogEl = $state<HTMLDivElement | undefined>(undefined);
  let dropBtn = $state<HTMLButtonElement | undefined>(undefined);
  let pasteArea = $state<HTMLTextAreaElement | undefined>(undefined);
  let urlInput = $state<HTMLInputElement | undefined>(undefined);
  let fileInput = $state<HTMLInputElement | undefined>(undefined);
  let prevFocus: HTMLElement | null = null;

  function parseHttpUrl(raw: string): string | null {
    const trimmed = raw.trim();
    if (!trimmed) return null;
    const candidate = /^[a-z][a-z0-9+.-]*:\/\//i.test(trimmed)
      ? trimmed
      : /^[a-z0-9.-]+\.[a-z]{2,}(?:[/?#:]|$)/i.test(trimmed)
        ? `https://${trimmed}`
        : null;
    if (!candidate) return null;
    try {
      const u = new URL(candidate);
      if (u.protocol !== "http:" && u.protocol !== "https:") return null;
      if (!u.hostname) return null;
      return u.toString();
    } catch {
      return null;
    }
  }

  function normalizeUrl(raw: string): string | null {
    const parsed = parseHttpUrl(raw);
    if (!parsed) return null;
    try {
      const u = new URL(parsed);
      u.hash = "";
      const host = u.hostname.toLowerCase().replace(/^www\./, "");
      const port =
        (u.protocol === "http:" && u.port === "80") ||
        (u.protocol === "https:" && u.port === "443") ||
        !u.port
          ? ""
          : `:${u.port}`;
      const pathname = u.pathname.replace(/\/+$/, "") || "/";
      return `${u.protocol}//${host}${port}${pathname}${u.search}`;
    } catch {
      return null;
    }
  }

  const parsedUrl = $derived(parseHttpUrl(urlValue));
  const normalizedInputUrl = $derived(normalizeUrl(urlValue));

  const localDuplicates = $derived.by<UrlDuplicate[]>(() => {
    if (!normalizedInputUrl) return [];
    const out: UrlDuplicate[] = [];
    for (const p of app.library) {
      const src = p.ext?.source?.url;
      if (!src) continue;
      if (normalizeUrl(src) === normalizedInputUrl) {
        out.push({
          id: p.id,
          title: p.title,
          folder: p.folder,
          updatedAt: p.updatedAt,
          matchKind: "url",
          score: 1,
        });
      }
    }
    return out;
  });

  const duplicate = $derived.by<UrlDuplicate | null>(() => {
    const byId = new Map<string, UrlDuplicate>();
    for (const d of localDuplicates) byId.set(d.id, d);
    for (const d of remoteDuplicates) {
      const prev = byId.get(d.id);
      if (!prev || d.score > prev.score) byId.set(d.id, d);
    }
    const merged = Array.from(byId.values()).sort((a, b) => {
      if (a.matchKind !== b.matchKind) return a.matchKind === "url" ? -1 : 1;
      return b.score - a.score || b.updatedAt - a.updatedAt;
    });
    return merged[0] ?? null;
  });

  $effect(() => {
    const active = tab === "url";
    const url = parsedUrl;
    if (dupTimer) {
      clearTimeout(dupTimer);
      dupTimer = null;
    }
    if (!active || !url) {
      dupSeq++;
      remoteDuplicates = [];
      return;
    }
    const seq = ++dupSeq;
    dupTimer = setTimeout(() => {
      dupTimer = null;
      void api
        .checkUrlDuplicates(url)
        .then((hits) => {
          if (seq === dupSeq) remoteDuplicates = hits;
        })
        .catch(() => {
          if (seq === dupSeq) remoteDuplicates = [];
        });
    }, 280);
  });

  function close(force = false) {
    if (busy && !force) return;
    app.importOpen = false;
  }

  function setTab(next: Tab) {
    if (tab === next) return;
    tab = next;
    setTimeout(() => {
      if (next === "files") dropBtn?.focus();
      else if (next === "paste") pasteArea?.focus();
      else urlInput?.focus();
    });
  }

  function onTabKeys(e: KeyboardEvent) {
    const i = TABS.indexOf(tab);
    const next =
      e.key === "ArrowRight"
        ? TABS[(i + 1) % TABS.length]
        : e.key === "ArrowLeft"
          ? TABS[(i - 1 + TABS.length) % TABS.length]
          : e.key === "Home"
            ? TABS[0]
            : e.key === "End"
              ? TABS[TABS.length - 1]
              : null;
    if (!next) return;
    e.preventDefault();
    setTab(next);
  }

  function focusables(): HTMLElement[] {
    if (!dialogEl) return [];
    return Array.from(
      dialogEl.querySelectorAll<HTMLElement>(
        'button:not(:disabled), [href], input:not(:disabled), textarea:not(:disabled), select:not(:disabled), [tabindex]:not([tabindex="-1"])',
      ),
    ).filter((el) => el.tabIndex >= 0 && !el.classList.contains("sr-only"));
  }

  function onKey(e: KeyboardEvent) {
    // The command palette, when open, is the topmost modal and owns Escape/Tab.
    if (app.paletteOpen || e.defaultPrevented) return;
    if (e.key === "Escape") {
      e.preventDefault();
      close();
      return;
    }
    if (e.key !== "Tab" && e.code !== "Tab") return;
    const els = focusables();
    if (els.length === 0) return;
    const first = els[0];
    const last = els[els.length - 1];
    const active = document.activeElement as HTMLElement | null;
    const inside = !!active && !!dialogEl?.contains(active);
    if (e.shiftKey) {
      if (!inside || active === first) {
        e.preventDefault();
        last.focus();
      }
    } else if (!inside || active === last) {
      e.preventDefault();
      first.focus();
    }
  }

  function onBackdrop(e: MouseEvent) {
    if (e.target === e.currentTarget) close();
  }

  const isHtml = (f: File) => /\.html?$/i.test(f.name);
  const fileKey = (f: File) => `${f.name}:${f.size}:${f.lastModified}`;

  function formatSize(bytes: number): string {
    if (bytes < 1024) return `${bytes} B`;
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
    return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  }

  // DOMParser accepts any text, so require a real element in head/body.
  async function sniffHtml(f: File): Promise<boolean> {
    const head = await f.slice(0, 64 * 1024).text();
    if (head.includes("\0")) return false;
    const doc = new DOMParser().parseFromString(head, "text/html");
    return doc.querySelector("head *, body *") !== null;
  }

  async function stage(files: File[]) {
    const byExt = files.filter(isHtml);
    const verdicts = await Promise.all(byExt.map(sniffHtml));
    const html = byExt.filter((_, i) => verdicts[i]);
    const known = new Set(staged.map(fileKey));
    const fresh = html.filter((f) => {
      const k = fileKey(f);
      if (known.has(k)) return false;
      known.add(k);
      return true;
    });
    staged = [...staged, ...fresh];
    const skipped = files.length - html.length;
    messageErr = skipped > 0;
    message =
      skipped > 0
        ? html.length === 0 && staged.length === 0
          ? t("import.needHtml")
          : t("import.skipped", { skipped: plural(skipped, "file") })
        : "";
  }

  function unstage(file: File) {
    staged = staged.filter((f) => f !== file);
    message = "";
  }

  function onDragEnter(e: DragEvent) {
    e.preventDefault();
    dragDepth++;
  }

  function onDragOver(e: DragEvent) {
    e.preventDefault();
    if (e.dataTransfer) e.dataTransfer.dropEffect = "copy";
  }

  // Keep the staged files the backend named in its errors so they can be
  // retried. `pages.import` labels each failure "<name>: <reason>". When no
  // label matches, a total failure keeps everything staged and a partial one
  // clears it (the importer reported no per-file detail to attribute).
  function failedStaged(files: File[], errors: string[], imported: number): File[] {
    const failed = new Set<string>();
    for (const err of errors) {
      const label = err.split(": ")[0];
      if (label && files.some((f) => f.name === label)) failed.add(label);
    }
    if (failed.size === 0) return imported === 0 ? files : [];
    return files.filter((f) => failed.has(f.name));
  }

  type FileState = "ready" | "busy" | "done" | "failed";
  function stateOf(f: File): FileState {
    if (imported.includes(f)) return "done";
    if (failed[fileKey(f)] !== undefined) return "failed";
    return busy ? "busy" : "ready";
  }

  /** "<name>: <reason>" lines from the importer, matched back to the files they name. */
  function reasonsFor(files: File[], errors: string[]): Record<string, string> {
    const out: Record<string, string> = {};
    for (const f of files) {
      const own = errors.find((e) => e.startsWith(`${f.name}: `));
      out[fileKey(f)] = own ? own.slice(f.name.length + 2) : "";
    }
    return out;
  }

  async function finish(count: number) {
    busy = false;
    bigPaste = null;
    outcome = { count, folder: target || t("import.rootFolder") };
    await tick();
    doneBtn?.focus();
  }

  function importMore() {
    outcome = null;
    imported = [];
    failed = {};
    importedTotal = 0;
    message = "";
    urlValue = "";
    remoteDuplicates = [];
    tab = "files";
    setTimeout(() => dropBtn?.focus());
  }

  async function doImport(files: File[]) {
    const htmlFiles = files.filter(isHtml);
    if (htmlFiles.length === 0) {
      messageErr = true;
      message = t("import.needHtml");
      return;
    }
    busy = true;
    message = "";
    messageErr = false;
    failed = {};
    try {
      const payload: ImportFile[] = [];
      for (const f of htmlFiles) payload.push({ name: f.name, content: await f.text() });
      const res = await api.importFiles(payload, target || null, allowCdn);
      if (res.imported > 0) rememberImportFolder(target);
      importedTotal += res.imported;
      if (res.errors.length > 0) {
        messageErr = true;
        message = t("import.partial", {
          imported: res.imported,
          failed: plural(res.errors.length, "file"),
          errors: res.errors.join("\n"),
        });
        // Keep the files the backend named so they can be retried; the rest stay ticked.
        const left = failedStaged(htmlFiles, res.errors, res.imported);
        imported = [...imported, ...htmlFiles.filter((f) => !left.includes(f))];
        staged = left;
        failed = reasonsFor(left, res.errors);
        if (res.imported > 0) void reloadPages();
      } else if (res.imported > 0) {
        imported = [...imported, ...htmlFiles];
        staged = [];
        void reloadPages();
        await finish(importedTotal);
      } else {
        message = t("import.nothing");
      }
    } catch (e) {
      messageErr = true;
      message = t("import.failed", { error: String(e) });
    } finally {
      busy = false;
    }
  }

  async function pasteImport() {
    const content = pasteContent.trim();
    if (!content || busy) return;
    busy = true;
    message = "";
    messageErr = false;
    try {
      const res = await api.importFiles([{ name: null, content }], target || null, allowCdn);
      if (res.imported > 0) rememberImportFolder(target);
      if (res.errors.length > 0) {
        messageErr = true;
        message = t("import.failed", { error: res.errors.join("\n") });
      } else {
        importedTotal += res.imported;
        void reloadPages();
        await finish(importedTotal);
      }
    } catch (e) {
      messageErr = true;
      message = t("import.failed", { error: String(e) });
    } finally {
      busy = false;
    }
  }

  async function importFromUrl(replaceId: string | null = null) {
    const url = parsedUrl;
    if (!url || busy) return;
    busy = true;
    message = "";
    messageErr = false;
    try {
      const res = await api.importUrl(url, target || null, {
        clean: cleanArticle,
        allowCdn,
        replaceId,
      });
      rememberImportFolder(target);
      void reloadPages();
      if (replaceId || res.replaced) {
        toast(t("import.url.updated"), "success");
        busy = false;
        close(true);
        void openPage(res.page.id);
      } else {
        importedTotal += 1;
        urlValue = "";
        remoteDuplicates = [];
        await finish(importedTotal);
      }
    } catch (e) {
      messageErr = true;
      message = t("import.failed", { error: errorMessage(e) });
    } finally {
      busy = false;
    }
  }

  const rows = $derived([...imported, ...staged]);

  function onPick(e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    const files = Array.from(input.files ?? []);
    input.value = "";
    if (files.length > 0) void stage(files);
  }

  function onDrop(e: DragEvent) {
    e.preventDefault();
    dragDepth = 0;
    const files = Array.from(e.dataTransfer?.files ?? []);
    if (files.length > 0) void stage(files);
  }

  // Files dropped on the window (or a folder) wait here for review; they are
  // never imported automatically, and the destination/network choice they
  // carry is preserved.
  $effect(() => {
    if (pendingFiles.files.length === 0) return;
    const files = pendingFiles.files;
    const folder = pendingFiles.folder;
    const cdn = pendingFiles.allowCdn;
    pendingFiles.files = [];
    pendingFiles.folder = undefined;
    pendingFiles.allowCdn = undefined;
    tab = "files";
    if (folder !== undefined) destination = folder ?? "";
    if (cdn !== undefined) {
      allowCdn = cdn;
      cdnTouched = true;
    }
    void stage(files);
  });

  onMount(() => {
    prevFocus = document.activeElement as HTMLElement | null;
    window.addEventListener("keydown", onKey);
    void api
      .networkSettings()
      .then((s) => {
        if (!cdnTouched) allowCdn = s.defaultAllowCdn;
      })
      .catch((e) => console.error(e));
    queueMicrotask(() => {
      if (!app.paletteOpen) dropBtn?.focus();
    });
  });

  onDestroy(() => {
    if (dupTimer) clearTimeout(dupTimer);
    window.removeEventListener("keydown", onKey);
    // A disconnected opener is skipped; App hands focus to a stable control.
    if (prevFocus?.isConnected && !app.paletteOpen) prevFocus.focus();
  });
</script>

<div class="overlay" role="presentation" onmousedown={onBackdrop}>
  <div
    class="dialog card"
    role="dialog"
    aria-modal="true"
    aria-labelledby="import-title"
    bind:this={dialogEl}
    tabindex={-1}
  >
    <header class="dlg-head">
      <div class="head-title">
        <span class="head-badge" aria-hidden="true"><Icon name="upload" size={15} /></span>
        <h2 id="import-title" class="display">{t("import.title")}</h2>
      </div>
      <button
        class="btn btn-ghost btn-icon btn-sm"
        aria-label={t("common.close")}
        disabled={busy}
        onclick={() => close(true)}
      >
        <Icon name="x" size={16} />
      </button>
    </header>

    {#if outcome}
      <div class="success" role="status">
        <div class="success-badge" aria-hidden="true">
          <Icon name="circle-check" size={30} />
        </div>
        <h3>{t("import.doneTitle", { count: outcome.count })}</h3>
        <p>{t("import.doneIn", { folder: outcome.folder })}</p>
        <div class="success-actions">
          <button type="button" class="btn" onclick={importMore}>{t("import.more")}</button>
          <button type="button" class="btn btn-primary" bind:this={doneBtn} onclick={() => close(true)}>
            {t("import.done")}
          </button>
        </div>
      </div>
    {:else}
      <div class="tabs" role="tablist" aria-label={t("import.method")} tabindex={-1} onkeydown={onTabKeys}>
        <button
          class="tab"
          class:active={tab === "files"}
          role="tab"
          id="tab-files"
          aria-selected={tab === "files"}
          aria-controls="panel-files"
          tabindex={tab === "files" ? 0 : -1}
          onclick={() => setTab("files")}
        >
          <Icon name="files" size={13} />
          {t("import.tabFiles")}
        </button>
        <button
          class="tab"
          class:active={tab === "paste"}
          role="tab"
          id="tab-paste"
          aria-selected={tab === "paste"}
          aria-controls="panel-paste"
          tabindex={tab === "paste" ? 0 : -1}
          onclick={() => setTab("paste")}
        >
          <Icon name="file-text" size={13} />
          {t("import.tabPaste")}
        </button>
        <button
          class="tab"
          class:active={tab === "url"}
          role="tab"
          id="tab-url"
          aria-selected={tab === "url"}
          aria-controls="panel-url"
          tabindex={tab === "url" ? 0 : -1}
          onclick={() => setTab("url")}
        >
          <Icon name="globe" size={13} />
          {t("import.tab.url")}
        </button>
      </div>

      <div class="dlg-body">
        <div class="opts-strip">
          {#if app.folders.length > 0}
            <div class="dest">
              <span class="dest-label">{t("import.destination")}</span>
              <Select
                value={target}
                options={destOptions}
                ariaLabel={t("import.destination")}
                disabled={busy}
                onchange={(v) => (destination = v)}
              />
            </div>
          {/if}

          <div class="cdn">
            <div class="cdn-text">
              <span class="cdn-label">{t("import.allowCdn")}</span>
              <span class="cdn-hint">{t("import.allowCdnHint")}</span>
            </div>
            <Switch
              checked={allowCdn}
              label={t("import.allowCdn")}
              disabled={busy}
              onchange={(v) => {
                allowCdn = v;
                cdnTouched = true;
              }}
            />
          </div>
        </div>

        {#if tab === "files"}
          <div class="tab-panel" role="tabpanel" id="panel-files" aria-labelledby="tab-files">
            <button
              type="button"
              class="dropzone"
              class:over={dragOver}
              bind:this={dropBtn}
              onclick={() => fileInput?.click()}
              ondragenter={onDragEnter}
              ondragover={onDragOver}
              ondragleave={() => (dragDepth = Math.max(0, dragDepth - 1))}
              ondrop={onDrop}
            >
              <span class="drop-icon"><Icon name="upload" size={18} /></span>
              <strong>{dragOver ? t("import.release") : t("import.drop")}</strong>
              <span>{t("import.browse")}</span>
            </button>
            <input
              class="sr-only"
              type="file"
              tabindex="-1"
              aria-hidden="true"
              accept=".html,.htm,text/html"
              multiple
              bind:this={fileInput}
              onchange={onPick}
            />
            {#if rows.length > 0}
              <ul class="staged" aria-label={t("import.selected")}>
                {#each rows as file, n (fileKey(file))}
                  {@const state = stateOf(file)}
                  <li style:--n={Math.min(n, 6)}>
                    <span class="tick {state}" role="img" aria-label={t(`import.status.${state}`)}>
                      {#if state === "done"}
                        <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M4 8.5 7 11.5 12 5" pathLength="1" /></svg>
                      {:else if state === "failed"}
                        <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M5 5 11 11M11 5 5 11" pathLength="1" /></svg>
                      {/if}
                    </span>
                    <span class="fname" title={file.name}>{file.name}</span>
                    {#if failed[fileKey(file)]}
                      <span class="freason" title={failed[fileKey(file)]}>{failed[fileKey(file)]}</span>
                    {/if}
                    <span class="fsize mono-num">{formatSize(file.size)}</span>
                    {#if state === "done"}
                      <span class="fgap"></span>
                    {:else}
                      <button
                        class="btn btn-ghost btn-icon btn-sm"
                        aria-label={t("import.remove", { name: file.name })}
                        disabled={busy}
                        onclick={() => unstage(file)}
                      >
                        <Icon name="x" size={13} />
                      </button>
                    {/if}
                  </li>
                {/each}
              </ul>
            {/if}
          </div>
        {:else if tab === "paste"}
          <div class="tab-panel" role="tabpanel" id="panel-paste" aria-labelledby="tab-paste">
            {#if bigPaste !== null}
              <div class="big-paste">
                <Icon name="file-text" size={16} />
                <span class="bp-text">
                  <strong>{bigPasteTitle || t("common.untitled")}</strong>
                  <small class="mono-num">{t("import.bigPaste", { size: (bigPaste.length / 1024 / 1024).toFixed(1) })}</small>
                </span>
                <button class="btn btn-sm btn-ghost" onclick={() => ((bigPaste = null), queueMicrotask(() => pasteArea?.focus()))}>
                  {t("common.clear")}
                </button>
              </div>
            {:else}
              <textarea
                bind:this={pasteArea}
                bind:value={pasted}
                onpaste={onPaste}
                rows={6}
                aria-label={t("import.tabPaste")}
                placeholder={t("import.pastePlaceholder")}
                spellcheck={false}
              ></textarea>
            {/if}
          </div>
        {:else}
          <div class="tab-panel" role="tabpanel" id="panel-url" aria-labelledby="tab-url">
            <div class="url-field">
              <label class="url-label" for="import-url-input">{t("import.url.label")}</label>
              <input
                id="import-url-input"
                type="url"
                bind:this={urlInput}
                bind:value={urlValue}
                placeholder={t("import.url.placeholder")}
                spellcheck={false}
                autocomplete="off"
                disabled={busy}
                onkeydown={(e) => {
                  if (e.key === "Enter" && parsedUrl && !busy && !duplicate) {
                    e.preventDefault();
                    void importFromUrl(null);
                  }
                }}
              />
            </div>

            <div class="cdn url-clean-row">
              <div class="cdn-text">
                <span class="cdn-label">{t("import.url.clean")}</span>
                <span class="cdn-hint">{t("import.url.cleanHint")}</span>
              </div>
              <Switch
                checked={cleanArticle}
                label={t("import.url.clean")}
                disabled={busy}
                onchange={(v) => (cleanArticle = v)}
              />
            </div>

            {#if duplicate}
              <div class="dup-card" role="status">
                <div class="dup-head">
                  <Icon name="info" size={14} />
                  <strong>{t("import.url.dupTitle")}</strong>
                </div>
                <div class="dup-meta">
                  <span class="dup-title">{duplicate.title || t("common.untitled")}</span>
                  <span class="dup-folder">
                    <Icon name="folder" size={12} />
                    {duplicate.folder || t("import.rootFolder")}
                  </span>
                </div>
                <div class="dup-actions">
                  <button
                    type="button"
                    class="btn btn-sm"
                    disabled={busy}
                    onclick={() => {
                      close(true);
                      void openPage(duplicate.id);
                    }}
                  >
                    {t("import.url.dupOpen")}
                  </button>
                  <button
                    type="button"
                    class="btn btn-sm btn-primary"
                    disabled={busy}
                    onclick={() => importFromUrl(duplicate.id)}
                  >
                    {t("import.url.dupUpdate")}
                  </button>
                  <button
                    type="button"
                    class="btn btn-sm btn-ghost"
                    disabled={busy}
                    onclick={() => importFromUrl(null)}
                  >
                    {t("import.url.dupCopy")}
                  </button>
                </div>
              </div>
            {/if}
          </div>
        {/if}

        <button
          class="btn btn-ghost btn-sm ai-link"
          onclick={() => {
            app.importOpen = false;
            app.aiImportOpen = true;
          }}
        >
          <Icon name="sparkle" size={13} />
          <span>{t("aiImport.fromDialog")}</span>
        </button>
      </div>

      <footer class="foot">
        <p class="message" class:err={messageErr} aria-live="polite">{message}</p>
        {#if busy}
          <span class="spinner" aria-label={t("import.importingLabel")}></span>
        {/if}
        {#if tab === "files" && staged.length > 0}
          <button class="btn btn-primary" disabled={busy} onclick={() => doImport(staged)}>
            {busy ? t("import.importing") : t("import.importN", { count: staged.length })}
          </button>
        {/if}
        {#if tab === "paste"}
          <button
            class="btn btn-primary"
            disabled={busy || !pasteContent.trim()}
            onclick={pasteImport}
          >
            {busy ? t("import.importing") : t("import.button")}
          </button>
        {/if}
        {#if tab === "url"}
          <button
            class="btn btn-primary"
            disabled={busy || !parsedUrl}
            onclick={() => importFromUrl(null)}
          >
            {busy ? t("import.url.fetching") : t("import.url.submit")}
          </button>
        {/if}
      </footer>
    {/if}
  </div>
</div>

<style>
  .overlay {
    position: fixed;
    inset: 0;
    z-index: var(--z-modal);
    display: flex;
    align-items: flex-start;
    justify-content: center;
    padding: 9vh 24px 24px;
    background: var(--scrim);
    animation: fade-in var(--t-fast) var(--ease-out);
  }

  .dialog {
    width: min(560px, 100%);
    max-height: 82vh;
    display: flex;
    flex-direction: column;
    background: var(--surface);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-md);
    box-shadow: var(--shadow-lg);
    overflow: hidden;
    animation: pop-in var(--t-fast) var(--ease-out);
  }

  .dlg-head {
    flex: none;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 14px 16px 13px 20px;
    border-bottom: 1px solid var(--border);
  }
  .head-title {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .head-badge {
    display: grid;
    place-items: center;
    width: 28px;
    height: 28px;
    border-radius: var(--radius-sm);
    background: var(--sunken);
    border: 1px solid var(--border);
    color: var(--text-soft);
  }

  h2 {
    font-size: var(--fs-lg);
  }

  .tabs {
    flex: none;
    display: flex;
    gap: 4px;
    padding: 0 20px;
    border-bottom: 1px solid var(--border);
    background: var(--raised);
  }

  .tab {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 9px 10px 8px;
    margin-bottom: -1px;
    font-size: var(--fs-sm);
    font-weight: 500;
    color: var(--muted);
    border-bottom: 1.5px solid transparent;
    border-radius: 0;
    transition:
      color var(--t-fast) var(--ease-out),
      border-color var(--t-fast) var(--ease-out);
  }

  .tab:hover {
    color: var(--text);
  }

  .tab.active {
    color: var(--text);
    border-bottom-color: var(--accent);
  }

  .dlg-body {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    overscroll-behavior: contain;
    display: flex;
    flex-direction: column;
    gap: 14px;
    padding: 16px 20px;
  }

  .opts-strip {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 12px 14px;
    border-radius: var(--radius);
    border: 1px solid var(--border);
    background: var(--raised);
  }

  .tab-panel {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .dropzone {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 5px;
    width: 100%;
    padding: 28px 16px;
    border: 1px dashed var(--border-hover);
    border-radius: var(--radius);
    background: var(--bg);
    color: var(--muted);
    text-align: center;
    transition:
      border-color var(--t-fast) var(--ease-out),
      background var(--t-fast) var(--ease-out),
      color var(--t-fast) var(--ease-out);
  }

  .dropzone:hover {
    border-color: var(--border-input-hover);
    background: var(--surface-hover);
    color: var(--text-soft);
  }

  .dropzone.over {
    border-style: solid;
    border-color: var(--accent);
    background: var(--surface-hover);
    color: var(--text);
  }

  .drop-icon {
    display: grid;
    place-items: center;
    width: 36px;
    height: 36px;
    margin-bottom: 4px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--sunken);
    color: var(--text-soft);
  }

  .dropzone strong {
    color: var(--text);
    font-size: var(--fs-base);
    font-weight: 500;
  }

  .dropzone span {
    font-size: var(--fs-xs);
  }

  .staged {
    list-style: none;
    margin: 0;
    padding: 0;
    max-height: 176px;
    overflow-y: auto;
    overscroll-behavior: contain;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg);
  }

  .staged li {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 5px 6px 5px 10px;
    font-size: var(--fs-sm);
    color: var(--muted);
    animation: row-in var(--t-fast) var(--ease-out) backwards;
    animation-delay: calc(var(--n, 0) * 30ms);
  }

  .staged li + li {
    border-top: 1px solid var(--border-subtle);
  }

  @keyframes row-in {
    from {
      opacity: 0;
      transform: translateY(3px);
    }
  }

  .tick {
    flex: none;
    display: grid;
    place-items: center;
    width: 16px;
    height: 16px;
    border: 1.5px solid var(--border-input);
    border-radius: 50%;
    transition:
      background var(--t-fast) var(--ease-out),
      border-color var(--t-fast) var(--ease-out);
  }
  .tick.busy {
    border-color: var(--border);
    border-top-color: var(--accent);
    animation: spin 700ms linear infinite;
  }
  .tick.done {
    background: var(--ok);
    border-color: var(--ok);
    animation: tick-pop 360ms var(--ease-spring) backwards;
    animation-delay: calc(var(--n, 0) * 60ms);
  }
  .tick.failed {
    background: var(--danger-soft);
    border-color: var(--danger);
  }
  .tick svg {
    width: 10px;
    height: 10px;
    fill: none;
    stroke-width: 2;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .tick.done svg {
    stroke: var(--on-accent);
  }
  .tick.failed svg {
    stroke: var(--danger);
  }
  .tick path {
    stroke-dasharray: 1;
    animation: tick-draw 280ms var(--ease-out) backwards;
    animation-delay: calc(var(--n, 0) * 60ms + 120ms);
  }
  @keyframes tick-pop {
    from {
      transform: scale(0.4);
      opacity: 0;
    }
  }
  @keyframes tick-draw {
    from {
      stroke-dashoffset: 1;
    }
  }
  .freason {
    flex: 0 1 40%;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--danger);
    font-size: var(--fs-xs);
  }
  .fgap {
    flex: none;
    width: 28px;
  }

  .success {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 8px;
    padding: 36px 24px 32px;
    text-align: center;
  }
  .success-badge {
    display: grid;
    place-items: center;
    width: 56px;
    height: 56px;
    margin-bottom: 6px;
    border-radius: var(--radius-lg);
    background: var(--ok-soft);
    border: 1px solid var(--ok-border);
    color: var(--ok);
  }
  .success h3 {
    margin: 4px 0 0;
    font-family: var(--font-display);
    font-variation-settings: var(--font-display-settings);
    font-size-adjust: none;
    font-size: calc(var(--fs-2xl) * var(--display-size-adjust));
    font-weight: var(--display-weight);
    letter-spacing: var(--display-tracking);
    line-height: var(--display-leading);
    color: var(--text);
  }
  .success p {
    margin: 0;
    font-size: var(--fs-sm);
    color: var(--muted);
  }
  .success-actions {
    display: flex;
    gap: 8px;
    margin-top: 14px;
  }

  .fname {
    flex: 1;
    min-width: 0;
    color: var(--text);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .fsize {
    font-size: var(--fs-xs);
    color: var(--muted);
  }

  .big-paste {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 14px 16px;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--raised);
    color: var(--muted);
  }
  .bp-text {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .bp-text strong {
    color: var(--text);
    font-weight: 500;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .bp-text small {
    font-size: var(--fs-xs);
  }
  textarea {
    width: 100%;
    min-height: 140px;
    font-family: var(--mono);
    font-variation-settings: var(--font-mono-settings);
    font-size: var(--fs-xs);
  }

  .foot {
    flex: none;
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 10px;
    padding: 12px 22px;
    border-top: 1px solid var(--border);
    background: var(--raised);
  }

  .message {
    flex: 1;
    min-width: 0;
    font-size: var(--fs-xs);
    color: var(--muted);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    max-height: 80px;
    overflow-y: auto;
  }

  .message.err {
    color: var(--danger);
  }

  @keyframes fade-in {
    from {
      opacity: 0;
    }
  }

  @keyframes pop-in {
    from {
      opacity: 0;
      transform: translateY(6px) scale(0.985);
    }
  }

  .dest {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding-bottom: 10px;
    border-bottom: 1px solid var(--border-subtle);
  }

  .dest-label {
    font-size: var(--fs-xs);
    font-weight: 500;
    color: var(--muted-strong);
  }

  .cdn {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
  }
  .url-clean-row {
    padding: 10px 12px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--raised);
  }

  .cdn-text {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .cdn-label {
    font-size: var(--fs-sm);
    font-weight: 500;
    color: var(--text);
  }

  .cdn-hint {
    font-size: var(--fs-xs);
    color: var(--muted);
  }
  .ai-link {
    align-self: flex-start;
    color: var(--muted-strong);
  }
  .ai-link:hover {
    background: var(--surface-hover);
    border-color: transparent;
    color: var(--text);
  }

  .url-field {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .url-label {
    font-size: var(--fs-xs);
    font-weight: 500;
    color: var(--muted-strong);
  }
  .url-field input {
    width: 100%;
  }

  .dup-card {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 12px 14px;
    border: 1px solid var(--warn-border);
    border-radius: var(--radius);
    background: var(--warn-soft);
  }
  .dup-head {
    display: flex;
    align-items: center;
    gap: 6px;
    color: var(--warn);
    font-size: var(--fs-xs);
  }
  .dup-head strong {
    font-weight: 600;
  }
  .dup-meta {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    min-width: 0;
  }
  .dup-title {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--fs-sm);
    font-weight: 500;
    color: var(--text);
  }
  .dup-folder {
    flex: none;
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: var(--fs-xs);
    color: var(--muted);
  }
  .dup-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    padding-top: 2px;
  }
</style>
