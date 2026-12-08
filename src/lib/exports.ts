// Exports that leave the app: one page as a self-contained HTML file, or the
// vault (or a folder) as a static website. Both ask where to write first.
import { open, save } from "@tauri-apps/plugin-dialog";
import { api } from "./api";
import { vaultName } from "./format";
import { t } from "./i18n.svelte";
import { app, errorMessage, toast } from "./state.svelte";
import type { PageMeta, VaultHighlight } from "./types";

/** A file name from a title: letters, digits and dashes. */
export function fileStem(title: string, fallback: string): string {
  const stem = title
    .normalize("NFKD")
    .replace(/[^\w\s-]/g, "")
    .trim()
    .replace(/\s+/g, "-")
    .slice(0, 80);
  return stem || fallback;
}

/** Format vault highlights as grouped Markdown sections. */
export function formatHighlightsMarkdown(items: VaultHighlight[]): string {
  if (!items.length) return "";
  const groups = new Map<string, { title: string; items: VaultHighlight[] }>();
  for (const item of items) {
    let group = groups.get(item.pageId);
    if (!group) {
      group = { title: item.pageTitle.trim() || "Untitled", items: [] };
      groups.set(item.pageId, group);
    }
    group.items.push(item);
  }
  const sections: string[] = [];
  for (const group of groups.values()) {
    const blocks: string[] = [`## ${group.title}`];
    for (const item of group.items) {
      const h = item.highlight;
      const quoteLines = h.quote
        .replace(/\r\n?/g, "\n")
        .split("\n")
        .map((line) => `> ${line}`)
        .join("\n");
      const parts: string[] = [quoteLines];
      if (h.recall) parts.push("*(Cloze)*");
      const note = (h.note ?? "").trim();
      if (note) parts.push(note);
      blocks.push(parts.join("\n\n"));
    }
    sections.push(blocks.join("\n\n"));
  }
  return `${sections.join("\n\n")}\n`;
}

function escapeAnkiField(text: string): string {
  return text
    .replace(/\r\n?/g, "<br>")
    .replace(/\n/g, "<br>")
    .replace(/\t/g, " ")
    .trim();
}

function sanitizeAnkiTags(tags: string[]): string {
  const out: string[] = [];
  const seen = new Set<string>();
  for (const raw of tags) {
    const cleaned = raw
      .trim()
      .replace(/[\s\t\r\n]+/g, "_")
      .replace(/[^\p{L}\p{N}_:/-]/gu, "");
    if (cleaned && !seen.has(cleaned)) {
      seen.add(cleaned);
      out.push(cleaned);
    }
  }
  return out.join(" ");
}

/** Format vault highlights as Anki-importable TSV (`Front\tBack\tTags`). */
export function formatAnkiTsv(items: VaultHighlight[]): string {
  if (!items.length) return "";
  return items
    .map((item) => {
      const h = item.highlight;
      const rawFront = h.recall
        ? [h.prefix.trim(), `{{c1::${h.quote.trim()}}}`, h.suffix.trim()].filter(Boolean).join(" ")
        : h.quote;
      const front = escapeAnkiField(rawFront);
      const back = escapeAnkiField((h.note ?? "").trim() || item.pageTitle);
      const tags = sanitizeAnkiTags(item.tags);
      return `${front}\t${back}\t${tags}`;
    })
    .join("\n");
}

/** Save a text export via browser download (web preview) or Tauri save dialog. */
export async function saveTextFile(
  filename: string,
  content: string,
  mime: string,
  dialogTitle: string,
  ext: string,
): Promise<boolean> {
  try {
    if (import.meta.env.MODE === "web-preview") {
      const blob = new Blob([content], { type: mime });
      const url = URL.createObjectURL(blob);
      const a = document.createElement("a");
      a.href = url;
      a.download = filename;
      document.body.appendChild(a);
      a.click();
      a.remove();
      setTimeout(() => URL.revokeObjectURL(url), 1000);
      toast(t("export.pageDone", { path: filename }), "success");
      return true;
    }
    const dest = await save({
      defaultPath: filename,
      title: dialogTitle,
      filters: [{ name: ext.toUpperCase(), extensions: [ext] }],
    });
    if (typeof dest !== "string") return false;
    await api.writeExportFile(dest, content);
    toast(t("export.pageDone", { path: dest }), "success");
    return true;
  } catch (e) {
    toast(`${t("export.failed")}: ${errorMessage(e)}`, "error");
    return false;
  }
}

/** Save one page as a printable HTML document; resolves true once written. */
export async function exportPrintablePageFile(
  page: { id: string; title: string },
  showRecall = true,
): Promise<boolean> {
  try {
    const dest = await save({
      defaultPath: `${fileStem(page.title, page.id)}-print.html`,
      title: t("export.pageDialog"),
      filters: [{ name: "HTML", extensions: ["html"] }],
    });
    if (typeof dest !== "string") return false;
    await api.exportPrintablePage(page.id, dest, showRecall);
    toast(t("export.pageDone", { path: dest }), "success");
    return true;
  } catch (e) {
    toast(`${t("export.failed")}: ${errorMessage(e)}`, "error");
    return false;
  }
}

/** Save a reading path as a printable HTML booklet; resolves true once written. */
export async function exportPrintablePathFile(
  path: { id: string; name: string },
  showRecall = true,
): Promise<boolean> {
  try {
    const dest = await save({
      defaultPath: `${fileStem(path.name, path.id)}-print.html`,
      title: t("export.pageDialog"),
      filters: [{ name: "HTML", extensions: ["html"] }],
    });
    if (typeof dest !== "string") return false;
    await api.exportPrintablePath(path.id, dest, showRecall);
    toast(t("export.pageDone", { path: dest }), "success");
    return true;
  } catch (e) {
    toast(`${t("export.failed")}: ${errorMessage(e)}`, "error");
    return false;
  }
}

/** Save one page as a standalone HTML file; resolves true once written. */
export async function exportPageFile(page: Pick<PageMeta, "id" | "title">): Promise<boolean> {
  try {
    const dest = await save({
      defaultPath: `${fileStem(page.title, page.id)}.html`,
      title: t("export.pageDialog"),
      filters: [{ name: "HTML", extensions: ["html"] }],
    });
    if (typeof dest !== "string") return false;
    await api.exportPageHtml(page.id, dest);
    toast(t("export.pageDone", { path: dest }), "success");
    return true;
  } catch (e) {
    toast(`${t("export.failed")}: ${errorMessage(e)}`, "error");
    return false;
  }
}

/** Publish the vault, or `folder` and its subfolders, as a static website. */
export async function publishSite(folder: string | null): Promise<boolean> {
  try {
    const dest = await open({ directory: true, title: t("export.siteDialog") });
    if (typeof dest !== "string") return false;
    const title = folder ? folder.split("/").pop()! : vaultName(app.config?.vaultPath ?? "") || "Herbarium";
    const report = await api.exportSite(folder, title, dest);
    toast(t("export.siteDone", { count: report.pages, path: report.index }), "success");
    return true;
  } catch (e) {
    toast(`${t("export.failed")}: ${errorMessage(e)}`, "error");
    return false;
  }
}
