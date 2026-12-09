<script lang="ts">
  import { api } from "../lib/api";
  import { app, errorMessage, openSettings, toast } from "../lib/state.svelte";
  import { confirmAction } from "../lib/confirm.svelte";
  import { t } from "../lib/i18n.svelte";
  import { digestPng, shareCard } from "../lib/share";
  import { exportPageFile, exportPrintablePageFile } from "../lib/exports";
  import type { PageMeta, PublishRecord, PublishTarget } from "../lib/types";
  import Icon from "../lib/Icon.svelte";
  import DropdownMenu, { type DropdownMenuItem } from "./DropdownMenu.svelte";

  let {
    id,
    title,
    html,
    meta,
    disabled = false,
  }: {
    id: string;
    title: string;
    html: string;
    meta?: PageMeta;
    disabled?: boolean;
  } = $props();

  let records = $state<Partial<Record<PublishTarget, PublishRecord>>>({});
  let busy = $state<PublishTarget | null>(null);

  const isPublished = $derived(!!records.gist || !!records.site);

  async function loadRecords(pageId: string) {
    try {
      const all = await api.publishedList();
      if (pageId === id) records = all[pageId] ?? {};
    } catch (e) {
      console.error(e);
    }
  }

  $effect(() => {
    void loadRecords(id);
  });

  async function ensureConnected(): Promise<string | null> {
    const gh = await api.githubSettings();
    if (gh.hasToken) return gh.login ?? "";
    toast(t("share.connectFirst"), "info", 8000, {
      label: t("remix.openSettings"),
      run: async () => {
        await openSettings("ai");
      },
    });
    return null;
  }

  /** Where the site is served: a `<login>.github.io` repository is the user's own site. */
  function siteAddress(login: string, repo: string): string {
    const origin = `https://${login.toLowerCase()}.github.io`;
    return repo.toLowerCase() === `${login.toLowerCase()}.github.io` ? `${origin}/` : `${origin}/${repo}/`;
  }

  async function publish(target: PublishTarget) {
    if (busy) return;
    const login = await ensureConnected().catch((e) => (toast(errorMessage(e), "error"), null));
    if (login === null) return;
    if (!records[target]) {
      const gh = await api.githubSettings();
      const ok = await confirmAction(
        target === "gist"
          ? { title: t("share.gistConfirmTitle"), message: t("share.gistConfirm"), confirmLabel: t("share.gistAction") }
          : {
              title: t("share.siteConfirmTitle"),
              message: t("share.siteConfirm", { url: siteAddress(login, gh.repo) }),
              confirmLabel: t("share.siteAction"),
            },
      );
      if (!ok) return;
    }
    busy = target;
    try {
      const record = (await api.publishPage(id, target)) as PublishRecord;
      records = { ...records, [target]: record };
      await navigator.clipboard?.writeText(record.url).catch(() => {});
      toast(target === "gist" ? t("share.gistDone") : t("share.siteDone"), "success", 10000, {
        label: t("common.open"),
        run: () => void api.openExternal(record.url),
      });
    } catch (e) {
      toast(`${t("share.failed")}: ${errorMessage(e)}`, "error");
    } finally {
      busy = null;
    }
  }

  async function unpublish(target: PublishTarget) {
    const ok = await confirmAction({
      title: target === "gist" ? t("share.deleteGistTitle") : t("share.removeSiteTitle"),
      message: target === "gist" ? t("share.deleteGistMessage") : t("share.removeSiteMessage"),
      confirmLabel: target === "gist" ? t("share.deleteGist") : t("share.removeSite"),
      danger: true,
    });
    if (!ok) return;
    busy = target;
    try {
      await api.publishPage(id, target, true);
      const next = { ...records };
      delete next[target];
      records = next;
      toast(t("share.unpublished"), "success");
    } catch (e) {
      toast(`${t("share.failed")}: ${errorMessage(e)}`, "error");
    } finally {
      busy = null;
    }
  }

  async function copyCard() {
    const url = records.site?.url ?? records.gist?.url ?? null;
    const digest = app.previews[id];
    const image = digest ? await digestPng(digest) : null;
    const card = shareCard({ title, url, html, image });
    try {
      await api.copyRich(card.html, card.text);
      toast(url ? t("share.cardCopied") : t("share.cardCopiedNoLink"), "success", url ? 4000 : 8000);
    } catch (e) {
      toast(errorMessage(e), "error");
    }
  }

  async function copyLink(url: string) {
    try {
      await navigator.clipboard.writeText(url);
      toast(t("share.linkCopied"), "success");
    } catch (e) {
      toast(errorMessage(e), "error");
    }
  }

  const items = $derived.by((): DropdownMenuItem[] => {
    const list: DropdownMenuItem[] = [
      { id: "h-copy", header: true, label: t("setup.copy") },
      { id: "copy-card", label: t("share.copyCard"), icon: "share", onclick: () => void copyCard() },
      { id: "d-gist", divider: true },
      { id: "h-gist", header: true, label: t("share.gistHeader") },
    ];
    const gist = records.gist;
    list.push({
      id: "gist-publish",
      label: busy === "gist" ? t("share.working") : gist ? t("share.gistUpdate") : t("share.gistAction"),
      icon: gist ? "refresh-cw" : "globe",
      disabled: !!busy,
      onclick: () => void publish("gist"),
    });
    if (gist) {
      list.push(
        { id: "gist-open", label: t("share.open"), icon: "external-link", onclick: () => void api.openExternal(gist.url) },
        { id: "gist-copy", label: t("share.copyLink"), icon: "file-text", onclick: () => void copyLink(gist.url) },
        { id: "gist-delete", label: t("share.deleteGist"), icon: "trash-2", danger: true, disabled: !!busy, onclick: () => void unpublish("gist") },
      );
    }
    list.push({ id: "d-site", divider: true }, { id: "h-site", header: true, label: t("share.siteHeader") });
    const site = records.site;
    list.push({
      id: "site-publish",
      label: busy === "site" ? t("share.working") : site ? t("share.siteUpdate") : t("share.siteAction"),
      icon: site ? "refresh-cw" : "globe",
      disabled: !!busy,
      onclick: () => void publish("site"),
    });
    if (site) {
      list.push(
        { id: "site-open", label: t("share.open"), icon: "external-link", onclick: () => void api.openExternal(site.url) },
        { id: "site-copy", label: t("share.copyLink"), icon: "file-text", onclick: () => void copyLink(site.url) },
        { id: "site-delete", label: t("share.removeSite"), icon: "trash-2", danger: true, disabled: !!busy, onclick: () => void unpublish("site") },
      );
    }
    if (meta) {
      const m = meta;
      list.push(
        { id: "d-export", divider: true },
        { id: "h-export", header: true, label: t("export.page") },
        { id: "export-html", label: t("export.pageDialog"), icon: "upload", onclick: () => void exportPageFile(m) },
        { id: "export-print", label: t("read.exportPrintable"), icon: "printer", onclick: () => void exportPrintablePageFile(m, true) },
      );
    }
    return list;
  });
</script>

<DropdownMenu {items} align="right" class="share-dropdown" ariaLabel={t("share.label")}>
  {#snippet trigger({ open, toggle })}
    <button
      type="button"
      class="btn btn-sm share-btn"
      class:open
      class:published={isPublished}
      aria-expanded={open}
      aria-haspopup="menu"
      aria-label={t("share.label")}
      onclick={toggle}
      {disabled}
      title={t("share.hint")}
    >
      {#if busy}<span class="spinner small"></span>{:else}<Icon name="share" size={14} />{/if}
      <span class="share-lbl">{t("share.label")}</span>
      {#if isPublished}
        <span class="pub-dot" aria-hidden="true"></span>
      {/if}
    </button>
  {/snippet}
</DropdownMenu>

<style>
  .share-btn {
    position: relative;
    padding-inline: 8px;
  }

  .share-btn.open {
    background: var(--surface-active);
    border-color: transparent;
    color: var(--text);
  }

  .share-btn.published {
    color: var(--text);
  }

  .pub-dot {
    width: 5px;
    height: 5px;
    border-radius: 50%;
    background: var(--ok);
    flex: none;
  }

  .small {
    width: 12px;
    height: 12px;
  }

  @media (max-width: 1120px) {
    .share-lbl {
      display: none;
    }
    .share-btn {
      padding-inline: 7px;
    }
  }
</style>
