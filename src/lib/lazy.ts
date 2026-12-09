// Components loaded on first use. CodeMirror (the source editor and the
// diffs) is most of the interface's code, and the heavy views and dialogs
// are opened in a minority of sessions; Today, Library and Read stay eager.
import type HtmlEditor from "../components/HtmlEditor.svelte";
import type HtmlDiff from "../components/HtmlDiff.svelte";
import type GraphView from "../components/GraphView.svelte";
import type SettingsView from "../components/SettingsView.svelte";
import type PathView from "../components/PathView.svelte";
import type TrashView from "../components/TrashView.svelte";
import type AiPanel from "../components/ai/AiPanel.svelte";
import type ImportDialog from "../components/ImportDialog.svelte";
import type AiImportDialog from "../components/AiImportDialog.svelte";
import type HealthDialog from "../components/HealthDialog.svelte";
import type PlantPathDialog from "../components/PlantPathDialog.svelte";
import type HighlightsView from "../components/HighlightsView.svelte";
import type Onboarding from "../components/Onboarding.svelte";
import type LookDialog from "../components/LookDialog.svelte";
import type ShortcutsDialog from "../components/ShortcutsDialog.svelte";
import type ReaderTabs from "../components/ReaderTabs.svelte";
import type FolderPicker from "../components/FolderPicker.svelte";
import type ReviewView from "../components/ReviewView.svelte";
import type CommandPalette from "../components/CommandPalette.svelte";

function once<T>(load: () => Promise<T>): () => Promise<T> {
  let promise: Promise<T> | null = null;
  return () => {
    promise ??= load().catch((e) => {
      promise = null; // let a later attempt retry
      throw e;
    });
    return promise;
  };
}

export const loadHtmlEditor = once(
  (): Promise<typeof HtmlEditor> => import("../components/HtmlEditor.svelte").then((m) => m.default),
);
export const loadHtmlDiff = once(
  (): Promise<typeof HtmlDiff> => import("../components/HtmlDiff.svelte").then((m) => m.default),
);

export const loadGraphView = once(
  (): Promise<typeof GraphView> => import("../components/GraphView.svelte").then((m) => m.default),
);
export const loadSettingsView = once(
  (): Promise<typeof SettingsView> => import("../components/SettingsView.svelte").then((m) => m.default),
);
export const loadPathView = once(
  (): Promise<typeof PathView> => import("../components/PathView.svelte").then((m) => m.default),
);
export const loadTrashView = once(
  (): Promise<typeof TrashView> => import("../components/TrashView.svelte").then((m) => m.default),
);
export const loadAiPanel = once(
  (): Promise<typeof AiPanel> => import("../components/ai/AiPanel.svelte").then((m) => m.default),
);
export const loadImportDialog = once(
  (): Promise<typeof ImportDialog> => import("../components/ImportDialog.svelte").then((m) => m.default),
);
export const loadAiImportDialog = once(
  (): Promise<typeof AiImportDialog> => import("../components/AiImportDialog.svelte").then((m) => m.default),
);
export const loadHealthDialog = once(
  (): Promise<typeof HealthDialog> => import("../components/HealthDialog.svelte").then((m) => m.default),
);
export const loadPlantPathDialog = once(
  (): Promise<typeof PlantPathDialog> => import("../components/PlantPathDialog.svelte").then((m) => m.default),
);
export const loadHighlightsView = once(
  (): Promise<typeof HighlightsView> => import("../components/HighlightsView.svelte").then((m) => m.default),
);
export const loadOnboarding = once(
  (): Promise<typeof Onboarding> => import("../components/Onboarding.svelte").then((m) => m.default),
);
export const loadLookDialog = once(
  (): Promise<typeof LookDialog> => import("../components/LookDialog.svelte").then((m) => m.default),
);
export const loadShortcutsDialog = once(
  (): Promise<typeof ShortcutsDialog> => import("../components/ShortcutsDialog.svelte").then((m) => m.default),
);
export const loadReaderTabs = once(
  (): Promise<typeof ReaderTabs> => import("../components/ReaderTabs.svelte").then((m) => m.default),
);
export const loadFolderPicker = once(
  (): Promise<typeof FolderPicker> => import("../components/FolderPicker.svelte").then((m) => m.default),
);
export const loadReviewView = once(
  (): Promise<typeof ReviewView> => import("../components/ReviewView.svelte").then((m) => m.default),
);
export const loadCommandPalette = once(
  (): Promise<typeof CommandPalette> => import("../components/CommandPalette.svelte").then((m) => m.default),
);
