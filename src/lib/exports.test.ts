import { describe, expect, it, vi } from "vitest";
import type { VaultHighlight } from "./types";

vi.mock("@tauri-apps/plugin-dialog", () => ({
  open: vi.fn(),
  save: vi.fn(),
}));
vi.mock("./api", () => ({ api: {} }));
vi.mock("./i18n.svelte", () => ({ t: (key: string) => key }));
vi.mock("./state.svelte", () => ({
  app: { config: null },
  errorMessage: (e: unknown) => String(e),
  toast: vi.fn(),
}));

import { fileStem, formatAnkiTsv, formatHighlightsMarkdown } from "./exports";

function makeItem(
  overrides: Omit<Partial<VaultHighlight>, "highlight"> & { highlight?: Partial<VaultHighlight["highlight"]> } = {},
): VaultHighlight {
  const { highlight, ...rest } = overrides;
  return {
    pageId: "p1",
    pageTitle: "Ownership in Rust",
    folder: "rust",
    tags: ["rust", "memory"],
    ...rest,
    highlight: {
      id: "h1",
      quote: "Every value has a single owner.",
      prefix: "In Rust, ",
      suffix: " When the owner goes out of scope, the value is dropped.",
      color: "yellow",
      at: 1700000000000,
      ...highlight,
    },
  };
}

describe("fileStem", () => {
  it("normalizes titles into clean hyphenated file stems", () => {
    expect(fileStem("Café & Crème: Guide!", "fallback")).toBe("Cafe-Creme-Guide");
    expect(fileStem("   Hello   World  ", "fallback")).toBe("Hello-World");
  });

  it("falls back when the sanitized title is empty", () => {
    expect(fileStem("!!!", "page-123")).toBe("page-123");
    expect(fileStem("   ", "page-123")).toBe("page-123");
  });

  it("truncates long titles to 80 characters", () => {
    const stem = fileStem("a".repeat(120), "fallback");
    expect(stem.length).toBe(80);
  });
});

describe("formatHighlightsMarkdown", () => {
  it("returns an empty string for an empty list", () => {
    expect(formatHighlightsMarkdown([])).toBe("");
  });

  it("groups highlights by page and includes cloze markers and notes", () => {
    const items: VaultHighlight[] = [
      makeItem({
        pageId: "p1",
        pageTitle: "Rust Basics",
        highlight: {
          id: "h1",
          quote: "Every value has a single owner.",
          recall: true,
          note: "Core move rule.",
        },
      }),
      makeItem({
        pageId: "p2",
        pageTitle: "HTTP Caching",
        highlight: {
          id: "h2",
          quote: "Cache-Control governs freshness.",
          note: "",
        },
      }),
      makeItem({
        pageId: "p1",
        pageTitle: "Rust Basics",
        highlight: {
          id: "h3",
          quote: "Line one\nLine two",
        },
      }),
    ];

    expect(formatHighlightsMarkdown(items)).toBe(
      [
        "## Rust Basics",
        "",
        "> Every value has a single owner.",
        "",
        "*(Cloze)*",
        "",
        "Core move rule.",
        "",
        "> Line one",
        "> Line two",
        "",
        "## HTTP Caching",
        "",
        "> Cache-Control governs freshness.",
        "",
      ].join("\n"),
    );
  });
});

describe("formatAnkiTsv", () => {
  it("returns an empty string for an empty list", () => {
    expect(formatAnkiTsv([])).toBe("");
  });

  it("emits standard cards and falls back to pageTitle when note is absent", () => {
    const tsv = formatAnkiTsv([
      makeItem({
        pageTitle: "Memory Model",
        tags: ["rust", "core"],
        highlight: {
          quote: "Stack frames unwind in LIFO order.",
          note: undefined,
          recall: false,
        },
      }),
    ]);

    expect(tsv).toBe("Stack frames unwind in LIFO order.\tMemory Model\trust core");
  });

  it("emits Anki cloze syntax when recall is true and uses note as back", () => {
    const tsv = formatAnkiTsv([
      makeItem({
        pageTitle: "Rust Basics",
        tags: ["rust", "systems programming", "rust"],
        highlight: {
          prefix: "In Rust, ",
          quote: "every value has an owner",
          suffix: " at any given time.",
          note: "Ownership invariant",
          recall: true,
        },
      }),
    ]);

    expect(tsv).toBe(
      "In Rust, {{c1::every value has an owner}} at any given time.\tOwnership invariant\trust systems_programming",
    );
  });

  it("escapes tabs and newlines inside fields without breaking columns", () => {
    const tsv = formatAnkiTsv([
      makeItem({
        pageTitle: "Page\tTitle",
        tags: ["tag\t1", "clean-tag", "   "],
        highlight: {
          quote: "First\tcolumn\nSecond\r\nline",
          note: "Note\twith\nbreak",
          recall: false,
        },
      }),
    ]);

    const lines = tsv.split("\n");
    expect(lines).toHaveLength(1);
    expect(lines[0].split("\t")).toEqual([
      "First column<br>Second<br>line",
      "Note with<br>break",
      "tag_1 clean-tag",
    ]);
  });

  it("handles cloze highlights with empty prefix and suffix", () => {
    const tsv = formatAnkiTsv([
      makeItem({
        pageTitle: "Glossary",
        tags: [],
        highlight: {
          prefix: "",
          quote: "RAII",
          suffix: "",
          note: "Resource Acquisition Is Initialization",
          recall: true,
        },
      }),
    ]);

    expect(tsv).toBe("{{c1::RAII}}\tResource Acquisition Is Initialization\t");
  });
});
