import { describe, it, expect } from "vitest";
import {
  MAX_FIND_MATCHES,
  MAX_FIND_SELECTION_LENGTH,
  findTextMatches,
  stepMatchIndex,
  sanitizeFindSelection,
} from "./find";

describe("findTextMatches", () => {
  it("returns empty array for empty text, empty query, or non-positive maxMatches", () => {
    expect(findTextMatches("", "rust")).toEqual([]);
    expect(findTextMatches("rust", "")).toEqual([]);
    expect(findTextMatches("", "")).toEqual([]);
    expect(findTextMatches("rust rust", "rust", undefined, 0)).toEqual([]);
    expect(findTextMatches("rust rust", "rust", undefined, -5)).toEqual([]);
  });

  it("matches case-insensitively by default", () => {
    const text = "Rust, rust, and RUST ownership";
    const matches = findTextMatches(text, "rust");
    expect(matches).toEqual([
      { start: 0, end: 4 },
      { start: 6, end: 10 },
      { start: 16, end: 20 },
    ]);
    expect(matches.map((m) => text.slice(m.start, m.end))).toEqual(["Rust", "rust", "RUST"]);
  });

  it("supports case-sensitive matching when matchCase is true", () => {
    const text = "Rust, rust, and RUST";
    expect(findTextMatches(text, "Rust", { matchCase: true })).toEqual([{ start: 0, end: 4 }]);
    expect(findTextMatches(text, "RUST", { matchCase: true })).toEqual([{ start: 16, end: 20 }]);
    expect(findTextMatches(text, "rUsT", { matchCase: true })).toEqual([]);
  });

  it("produces non-overlapping matches", () => {
    expect(findTextMatches("aaaa", "aa")).toEqual([
      { start: 0, end: 2 },
      { start: 2, end: 4 },
    ]);
    expect(findTextMatches("aaaaa", "aa")).toEqual([
      { start: 0, end: 2 },
      { start: 2, end: 4 },
    ]);
    expect(findTextMatches("ababa", "aba")).toEqual([{ start: 0, end: 3 }]);
  });

  it("enforces whole-word boundaries including underscores and digits", () => {
    const text = "cat concatenate scatter cat_1 2cat (cat). cat";
    const matches = findTextMatches(text, "cat", { wholeWord: true });
    expect(matches).toEqual([
      { start: 0, end: 3 },
      { start: 36, end: 39 },
      { start: 42, end: 45 },
    ]);
    expect(matches.map((m) => text.slice(m.start, m.end))).toEqual(["cat", "cat", "cat"]);
  });

  it("handles Unicode letters in case-insensitive and whole-word matching", () => {
    const text = "Café cafélatte CAFÉ über café!";
    const matches = findTextMatches(text, "café", { wholeWord: true });
    expect(matches).toEqual([
      { start: 0, end: 4 },
      { start: 15, end: 19 },
      { start: 25, end: 29 },
    ]);
    expect(matches.map((m) => text.slice(m.start, m.end))).toEqual(["Café", "CAFÉ", "café"]);
  });

  it("combines matchCase and wholeWord together", () => {
    const text = "Map map mapping Map. maps";
    expect(findTextMatches(text, "Map", { matchCase: true, wholeWord: true })).toEqual([
      { start: 0, end: 3 },
      { start: 16, end: 19 },
    ]);
  });

  it("does not skip valid matches after a rejected whole-word candidate", () => {
    const text = "a-a-a";
    expect(findTextMatches(text, "a-a", { wholeWord: true })).toEqual([{ start: 0, end: 3 }]);

    const text2 = "ba-a a-a";
    expect(findTextMatches(text2, "a-a", { wholeWord: true })).toEqual([{ start: 5, end: 8 }]);
  });

  it("treats NUL block sentinels as word boundaries and prevents cross-block matches", () => {
    const text = "Hello\u0000World\u0000cat\u0000dog";
    expect(findTextMatches(text, "HelloWorld")).toEqual([]);
    expect(findTextMatches(text, "cat", { wholeWord: true })).toEqual([{ start: 12, end: 15 }]);
  });

  it("preserves exact original indices when toLowerCase changes UTF-16 length", () => {
    const text = "İstanbul cat and aİ";
    const catMatches = findTextMatches(text, "cat");
    expect(catMatches).toEqual([{ start: 9, end: 12 }]);
    expect(text.slice(catMatches[0].start, catMatches[0].end)).toBe("cat");

    const istMatches = findTextMatches(text, "İs");
    expect(istMatches).toEqual([{ start: 0, end: 2 }]);
    expect(text.slice(istMatches[0].start, istMatches[0].end)).toBe("İs");

    const aiMatches = findTextMatches(text, "ai");
    expect(aiMatches).toEqual([{ start: 17, end: 19 }]);
    expect(text.slice(aiMatches[0].start, aiMatches[0].end)).toBe("aİ");
  });

  it("caps matches at maxMatches and defaults to MAX_FIND_MATCHES", () => {
    expect(MAX_FIND_MATCHES).toBe(2000);
    const customCapped = findTextMatches("eeeeeeeeee", "e", undefined, 3);
    expect(customCapped).toEqual([
      { start: 0, end: 1 },
      { start: 1, end: 2 },
      { start: 2, end: 3 },
    ]);

    const huge = "a".repeat(2500);
    expect(findTextMatches(huge, "a")).toHaveLength(MAX_FIND_MATCHES);
  });
});

describe("stepMatchIndex", () => {
  it("returns 0 when total is zero, negative, or non-finite", () => {
    expect(stepMatchIndex(0, 0, 1)).toBe(0);
    expect(stepMatchIndex(0, 0, -1)).toBe(0);
    expect(stepMatchIndex(1, 0, 1)).toBe(0);
    expect(stepMatchIndex(1, -3, 1)).toBe(0);
    expect(stepMatchIndex(1, Number.NaN, 1)).toBe(0);
  });

  it("steps forward and wraps from total to 1", () => {
    expect(stepMatchIndex(1, 3, 1)).toBe(2);
    expect(stepMatchIndex(2, 3, 1)).toBe(3);
    expect(stepMatchIndex(3, 3, 1)).toBe(1);
  });

  it("steps backward and wraps from 1 to total", () => {
    expect(stepMatchIndex(3, 3, -1)).toBe(2);
    expect(stepMatchIndex(2, 3, -1)).toBe(1);
    expect(stepMatchIndex(1, 3, -1)).toBe(3);
  });

  it("handles a single match cleanly", () => {
    expect(stepMatchIndex(1, 1, 1)).toBe(1);
    expect(stepMatchIndex(1, 1, -1)).toBe(1);
  });

  it("recovers cleanly when current is out of range", () => {
    expect(stepMatchIndex(0, 5, 1)).toBe(1);
    expect(stepMatchIndex(0, 5, -1)).toBe(5);
    expect(stepMatchIndex(9, 5, 1)).toBe(1);
    expect(stepMatchIndex(-2, 5, -1)).toBe(5);
  });
});

describe("sanitizeFindSelection", () => {
  it("returns empty string for non-string or blank inputs", () => {
    expect(sanitizeFindSelection(null)).toBe("");
    expect(sanitizeFindSelection(undefined)).toBe("");
    expect(sanitizeFindSelection(42)).toBe("");
    expect(sanitizeFindSelection({})).toBe("");
    expect(sanitizeFindSelection("")).toBe("");
    expect(sanitizeFindSelection("   \t  ")).toBe("");
  });

  it("trims single-line selections", () => {
    expect(sanitizeFindSelection("  ownership  ")).toBe("ownership");
    expect(sanitizeFindSelection("\n  borrowing\n")).toBe("borrowing");
  });

  it("rejects multi-line selections", () => {
    expect(sanitizeFindSelection("line one\nline two")).toBe("");
    expect(sanitizeFindSelection("line one\r\nline two")).toBe("");
    expect(sanitizeFindSelection("line one\rline two")).toBe("");
    expect(sanitizeFindSelection("line one\u2028line two")).toBe("");
    expect(sanitizeFindSelection("line one\u2029line two")).toBe("");
  });

  it("enforces the 80-character limit after trimming", () => {
    const exact = "a".repeat(MAX_FIND_SELECTION_LENGTH);
    expect(sanitizeFindSelection(exact)).toBe(exact);
    expect(sanitizeFindSelection(`  ${exact}  `)).toBe(exact);
    expect(sanitizeFindSelection("a".repeat(MAX_FIND_SELECTION_LENGTH + 1))).toBe("");
  });
});
