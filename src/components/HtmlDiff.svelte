<script lang="ts">
  import { onDestroy } from "svelte";
  import { MergeView } from "@codemirror/merge";
  import { EditorState } from "@codemirror/state";
  import { EditorView } from "@codemirror/view";
  import { syntaxHighlighting, HighlightStyle } from "@codemirror/language";
  import { html } from "@codemirror/lang-html";
  import { tags as lezerTags } from "@lezer/highlight";

  /** Read-only side-by-side diff of two HTML documents. */
  let { before, after, label }: { before: string; after: string; label: string } = $props();

  let mergeHost: HTMLElement | undefined = $state();
  let mergeView: MergeView | undefined;

  // Restrained Swiss syntax palette aligned with HtmlEditor.svelte.
  const highlight = HighlightStyle.define([
    { tag: lezerTags.tagName, color: "var(--c-sky, #2f5ab5)", fontWeight: "500" },
    { tag: lezerTags.angleBracket, color: "var(--muted, #6e6e77)" },
    { tag: lezerTags.attributeName, color: "var(--c-amber, #9c6514)" },
    { tag: [lezerTags.attributeValue, lezerTags.string], color: "var(--c-teal, #1d7378)" },
    { tag: lezerTags.comment, color: "var(--muted, #6e6e77)", fontStyle: "italic" },
    { tag: lezerTags.keyword, color: "var(--c-rose, #b03a5b)", fontWeight: "500" },
    { tag: lezerTags.propertyName, color: "var(--c-sky, #2f5ab5)" },
    { tag: lezerTags.number, color: "var(--c-plum, #6d47a8)" },
    { tag: lezerTags.bool, color: "var(--c-plum, #6d47a8)" },
  ]);

  const diffTheme = EditorView.theme({
    "&": {
      backgroundColor: "var(--diff-canvas, var(--bg))",
      color: "var(--text)",
      fontSize: "12.5px",
    },
    ".cm-scroller": {
      fontFamily: "var(--mono)",
      lineHeight: "1.6",
    },
    ".cm-content": { padding: "10px 0" },
    ".cm-line": { padding: "0 12px" },
    ".cm-gutters": {
      backgroundColor: "var(--diff-gutter, var(--raised))",
      color: "var(--muted)",
      borderRight: "1px solid var(--border)",
      borderTop: "none",
      borderBottom: "none",
      borderLeft: "none",
    },
    // @codemirror/merge paints this bar with a hard-coded light gradient.
    ".cm-collapsedLines": {
      background: "var(--raised)",
      color: "var(--muted)",
      borderTop: "1px solid var(--border)",
      borderBottom: "1px solid var(--border)",
      fontSize: "11px",
      padding: "4px 12px",
    },
  });

  function side(doc: string) {
    return {
      doc,
      extensions: [
        html(),
        syntaxHighlighting(highlight),
        diffTheme,
        EditorState.readOnly.of(true),
        EditorView.editable.of(false),
        EditorView.lineWrapping,
      ],
    };
  }

  onDestroy(() => mergeView?.destroy());

  // Rebuild the diff whenever either side changes.
  $effect(() => {
    const host = mergeHost;
    const a = before;
    const b = after;
    if (!host) return;
    mergeView = new MergeView({
      a: side(a),
      b: side(b),
      parent: host,
      highlightChanges: true,
      gutter: true,
      collapseUnchanged: { margin: 3, minSize: 6 },
    });
    return () => {
      mergeView?.destroy();
      mergeView = undefined;
    };
  });
</script>

<div class="merge" bind:this={mergeHost} aria-label={label}></div>

<style>
  .merge {
    --diff-canvas: #ffffff;
    --diff-gutter: #f7f7f8;

    flex: 1;
    min-height: 0;
    position: relative;
    overflow: hidden;
    background: var(--diff-canvas);
    font-variation-settings: var(--font-mono-settings);
  }

  :global([data-theme="dark"]) .merge {
    --diff-canvas: #0c0c0d;
    --diff-gutter: #111113;
  }

  /* The merge view scrolls as a whole (both sides inside it, kept aligned),
     so it needs a box with a definite height. A percentage of the flex item
     does not give one in every webview and the view just grew to its full
     length, clipped, so it is pinned to the box instead. */
  .merge :global(.cm-mergeView) {
    position: absolute;
    inset: 0;
    overflow-y: auto;
    background: var(--diff-canvas);
  }

  .merge :global(.cm-mergeViewEditors) {
    gap: 0;
  }

  .merge :global(.cm-mergeViewEditor:first-child) {
    border-right: 1px solid var(--border);
  }

  .merge :global(.cm-merge-a .cm-changedLine) {
    background: var(--danger-soft);
  }

  .merge :global(.cm-merge-b .cm-changedLine) {
    background: var(--ok-soft);
  }

  .merge :global(.cm-merge-a .cm-changedText) {
    background: color-mix(in oklab, var(--danger) 24%, transparent);
    border-radius: 2px;
  }

  .merge :global(.cm-merge-b .cm-changedText) {
    background: color-mix(in oklab, var(--ok) 24%, transparent);
    border-radius: 2px;
  }

  .merge :global(.cm-merge-a .cm-changedLineGutter) {
    background: var(--danger);
  }

  .merge :global(.cm-merge-b .cm-changedLineGutter) {
    background: var(--ok);
  }

  .merge :global(.cm-collapsedLines:hover) {
    background: var(--surface-hover);
    color: var(--text);
  }
</style>
