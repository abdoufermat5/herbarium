// Pure in-page find helpers shared with the reader UI and mirrored by
// `desktop/src/reader_bridge.js` inside the sandboxed page iframe.

export interface FindOptions {
  matchCase: boolean;
  wholeWord: boolean;
}

export interface FindResult {
  query: string;
  total: number;
  current: number;
}

export interface TextMatch {
  start: number;
  end: number;
}

export const MAX_FIND_MATCHES = 2000;
export const MAX_FIND_SELECTION_LENGTH = 80;

const WORD_CHAR_RE: RegExp = (() => {
  try {
    return new RegExp("[\\p{L}\\p{N}_]", "u");
  } catch {
    return /[A-Za-z0-9_\u00C0-\u024F]/;
  }
})();

function isWordChar(ch: string): boolean {
  return ch.length > 0 && WORD_CHAR_RE.test(ch);
}

function charBefore(text: string, idx: number): string {
  if (idx <= 0) return "";
  const code = text.charCodeAt(idx - 1);
  if (code >= 0xdc00 && code <= 0xdfff && idx >= 2) {
    const hi = text.charCodeAt(idx - 2);
    if (hi >= 0xd800 && hi <= 0xdbff) return text.slice(idx - 2, idx);
  }
  return text.charAt(idx - 1);
}

function charAfter(text: string, idx: number): string {
  if (idx >= text.length) return "";
  const code = text.charCodeAt(idx);
  if (code >= 0xd800 && code <= 0xdbff && idx + 1 < text.length) {
    const lo = text.charCodeAt(idx + 1);
    if (lo >= 0xdc00 && lo <= 0xdfff) return text.slice(idx, idx + 2);
  }
  return text.charAt(idx);
}

/**
 * Find non-overlapping occurrences of `query` in `text`.
 * Mirrors the matching algorithm in `desktop/src/reader_bridge.js`.
 */
export function findTextMatches(
  text: string,
  query: string,
  opts?: Partial<FindOptions>,
  maxMatches: number = MAX_FIND_MATCHES,
): TextMatch[] {
  const out: TextMatch[] = [];
  if (!text || !query || maxMatches <= 0) return out;

  const matchCase = !!opts?.matchCase;
  const wholeWord = !!opts?.wholeWord;
  const haystack = matchCase ? text : text.toLowerCase();
  const needle = matchCase ? query : query.toLowerCase();
  if (!needle) return out;

  if (haystack.length === text.length) {
    let pos = 0;
    while (out.length < maxMatches) {
      const at = haystack.indexOf(needle, pos);
      if (at < 0) break;
      const end = at + needle.length;
      if (wholeWord && (isWordChar(charBefore(text, at)) || isWordChar(charAfter(text, end)))) {
        pos = at + 1;
        continue;
      }
      out.push({ start: at, end });
      pos = end;
    }
    return out;
  }

  // Fallback when lowercasing changes UTF-16 length (e.g. Turkish dotted I).
  const map: number[] = [];
  const loweredParts: string[] = [];
  for (let i = 0; i < text.length; i++) {
    const piece = text.charAt(i).toLowerCase();
    loweredParts.push(piece);
    for (let k = 0; k < piece.length; k++) map.push(i);
  }
  const mappedHaystack = loweredParts.join("");
  let pos = 0;
  let lastOrigEnd = 0;
  while (out.length < maxMatches) {
    const at = mappedHaystack.indexOf(needle, pos);
    if (at < 0) break;
    const end = at + needle.length;
    const origStart = map[at];
    const origEnd = map[end - 1] + 1;
    if (origStart < lastOrigEnd) {
      pos = at + 1;
      continue;
    }
    if (wholeWord && (isWordChar(charBefore(text, origStart)) || isWordChar(charAfter(text, origEnd)))) {
      pos = at + 1;
      continue;
    }
    out.push({ start: origStart, end: origEnd });
    lastOrigEnd = origEnd;
    pos = end;
  }
  return out;
}

/** Step a 1-based match index forward (`1`) or backward (`-1`) with wrap-around. */
export function stepMatchIndex(current: number, total: number, delta: 1 | -1): number {
  if (!Number.isFinite(total)) return 0;
  const safeTotal = Math.floor(total);
  if (safeTotal <= 0) return 0;
  if (!Number.isFinite(current) || current < 1 || current > safeTotal) {
    return delta > 0 ? 1 : safeTotal;
  }
  const zeroBased = Math.floor(current) - 1;
  return ((((zeroBased + delta) % safeTotal) + safeTotal) % safeTotal) + 1;
}

/** Clean a page text selection for pre-filling the find bar (trimmed, single-line, ≤ 80 chars). */
export function sanitizeFindSelection(raw: unknown): string {
  if (typeof raw !== "string") return "";
  const trimmed = raw.trim();
  if (!trimmed || trimmed.length > MAX_FIND_SELECTION_LENGTH || /[\r\n\u2028\u2029]/.test(trimmed)) {
    return "";
  }
  return trimmed;
}
