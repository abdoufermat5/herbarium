// Reader bridge, injected into every served page after the storage shim. The
// page runs in a sandboxed frame the reader cannot reach into, so the two talk
// by message: the page reports its headings (for the table of contents) and
// follows the reader's "go to heading" and zoom requests. Only messages from
// the reader (the parent window) are obeyed.
(function () {
  var MAX_HEADINGS = 200;
  var MAX_TEXT = 120;
  var SELECTOR = "h1, h2, h3";

  function headings() {
    var out = [];
    var els = document.querySelectorAll(SELECTOR);
    for (var i = 0; i < els.length && out.length < MAX_HEADINGS; i++) {
      var el = els[i];
      // Recall covers live inside answers; a heading's own text is enough.
      var text = (el.textContent || "").replace(/\s+/g, " ").trim().slice(0, MAX_TEXT);
      if (text) out.push({ level: Number(el.tagName.charAt(1)), text: text, index: i });
    }
    return out;
  }

  /** Alpha of a computed colour (0 for transparent). */
  function alpha(c) {
    var m = /rgba\([^)]*,\s*([\d.]+)\)/.exec(c);
    return m ? parseFloat(m[1]) : c && c.indexOf("rgb") === 0 ? 1 : 0;
  }

  /**
   * A layout digest of the first screen, for the library's miniature: boxes
   * with a background, text runs, media, and one small image when its
   * pixels can be read.
   */
  function digest() {
    var W = document.documentElement.clientWidth || innerWidth || 1024;
    var H = Math.min(innerHeight || 768, 900);
    var root = document.body || document.documentElement;
    var bg = getComputedStyle(root).backgroundColor;
    if (!alpha(bg)) bg = getComputedStyle(document.documentElement).backgroundColor;
    if (!alpha(bg)) bg = "rgb(255, 255, 255)";
    var boxes = [];
    var texts = [];
    var media = [];
    var image = null;
    var els = root.querySelectorAll("*");
    for (var i = 0; i < els.length && i < 4000; i++) {
      var el = els[i];
      if (el.closest && el.closest(".herbarium-recall-cover")) continue;
      var r = el.getBoundingClientRect();
      if (r.width < 3 || r.height < 3 || r.bottom < 0 || r.top > H || r.right < 0 || r.left > W) continue;
      var cs = getComputedStyle(el);
      if (cs.visibility === "hidden" || parseFloat(cs.opacity) === 0) continue;
      var rect = { x: r.left, y: r.top, w: r.width, h: r.height };
      var tag = el.tagName;
      if (tag === "IMG" || tag === "SVG" || tag === "svg" || tag === "CANVAS" || tag === "VIDEO") {
        media.push({ k: "img", x: rect.x, y: rect.y, w: rect.w, h: rect.h, r: parseFloat(cs.borderTopLeftRadius) || 0 });
        if (!image && rect.w >= 48 && rect.h >= 48) {
          try {
            var canvas = document.createElement("canvas");
            var scale = Math.min(1, 240 / rect.w);
            canvas.width = Math.max(1, Math.round(rect.w * scale));
            canvas.height = Math.max(1, Math.round(rect.h * scale));
            var ctx = canvas.getContext("2d");
            if (tag === "CANVAS") ctx.drawImage(el, 0, 0, canvas.width, canvas.height);
            else if (tag === "IMG" && el.complete && el.naturalWidth) ctx.drawImage(el, 0, 0, canvas.width, canvas.height);
            else canvas = null;
            if (canvas) image = { x: rect.x, y: rect.y, w: rect.w, h: rect.h, src: canvas.toDataURL("image/jpeg", 0.7) };
          } catch (e) {
            image = null; // a cross-origin image taints the canvas
          }
        }
        continue;
      }
      if (alpha(cs.backgroundColor) > 0.05 && rect.w * rect.h > 400) {
        boxes.push({ k: "box", x: rect.x, y: rect.y, w: rect.w, h: rect.h, c: cs.backgroundColor, r: parseFloat(cs.borderTopLeftRadius) || 0 });
      }
      var hasText = false;
      for (var n = el.firstChild; n; n = n.nextSibling) {
        if (n.nodeType === 3 && /\S/.test(n.nodeValue)) {
          hasText = true;
          break;
        }
      }
      if (hasText) {
        var range = document.createRange();
        range.selectNodeContents(el);
        var tr = range.getBoundingClientRect();
        if (tr.width >= 2 && tr.height >= 2) {
          texts.push({
            k: "text",
            x: tr.left,
            y: tr.top,
            w: tr.width,
            h: tr.height,
            c: cs.color,
            s: parseFloat(cs.fontSize) || 16,
            lh: parseFloat(cs.lineHeight) || (parseFloat(cs.fontSize) || 16) * 1.4,
          });
        }
      }
    }
    boxes.sort(function (a, b) { return b.w * b.h - a.w * a.h; });
    var blocks = boxes.slice(0, 40).concat(media.slice(0, 20), texts.slice(0, 60));
    return { w: W, h: H, bg: bg, blocks: blocks, image: image && image.src.length < 80000 ? image : null };
  }

  /* ---------------------------------------------------------- highlights */

  var HL = "herbarium-hl";
  var SKIP = { SCRIPT: 1, STYLE: 1, NOSCRIPT: 1, TEMPLATE: 1, TEXTAREA: 1 };

  /** Every visible text node of the page, with its offset in the joined text. */
  function textIndex() {
    var nodes = [];
    var text = "";
    var root = document.body || document.documentElement;
    var walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT, {
      acceptNode: function (n) {
        for (var p = n.parentNode; p && p !== root; p = p.parentNode) {
          if (SKIP[p.nodeName] || (p.classList && p.classList.contains("herbarium-recall-cover"))) {
            return NodeFilter.FILTER_REJECT;
          }
        }
        return NodeFilter.FILTER_ACCEPT;
      },
    });
    for (var n = walker.nextNode(); n; n = walker.nextNode()) {
      nodes.push({ node: n, start: text.length });
      text += n.nodeValue;
    }
    return { nodes: nodes, text: text };
  }

  /** The joined-text offset of a range boundary. */
  function offsetOf(index, container, offset) {
    for (var i = 0; i < index.nodes.length; i++) {
      var entry = index.nodes[i];
      if (entry.node === container) return entry.start + offset;
    }
    // An element boundary: the first text node at or after it.
    var probe = document.createRange();
    probe.setStart(container, offset);
    for (var j = 0; j < index.nodes.length; j++) {
      if (probe.comparePoint(index.nodes[j].node, 0) >= 0) return index.nodes[j].start;
    }
    return index.text.length;
  }

  var selectionTimer = null;
  function reportSelection() {
    clearTimeout(selectionTimer);
    selectionTimer = setTimeout(function () {
      var sel = getSelection();
      var msg = { type: "herbarium:selection", text: "" };
      if (sel && sel.rangeCount && !sel.isCollapsed) {
        var range = sel.getRangeAt(0);
        var index = textIndex();
        var start = offsetOf(index, range.startContainer, range.startOffset);
        var end = offsetOf(index, range.endContainer, range.endOffset);
        var quote = index.text.slice(start, end);
        var trimmedStart = start + (quote.length - quote.replace(/^\s+/, "").length);
        var trimmedEnd = end - (quote.length - quote.replace(/\s+$/, "").length);
        if (trimmedEnd > trimmedStart && trimmedEnd - trimmedStart <= 2000) {
          var r = range.getBoundingClientRect();
          msg = {
            type: "herbarium:selection",
            text: index.text.slice(trimmedStart, trimmedEnd),
            prefix: index.text.slice(Math.max(0, trimmedStart - 32), trimmedStart),
            suffix: index.text.slice(trimmedEnd, trimmedEnd + 32),
            rect: { x: r.left, y: r.top, w: r.width, h: r.height },
          };
        }
      }
      try {
        window.parent.postMessage(msg, "*");
      } catch (e) {
        /* the reader is gone */
      }
    }, 60);
  }
  document.addEventListener("mouseup", reportSelection);
  document.addEventListener("keyup", reportSelection);
  document.addEventListener("touchend", reportSelection);

  function unwrapHighlights() {
    var marks = document.querySelectorAll("mark." + HL);
    for (var i = 0; i < marks.length; i++) {
      var m = marks[i];
      var parent = m.parentNode;
      while (m.firstChild) parent.insertBefore(m.firstChild, m);
      parent.removeChild(m);
      parent.normalize();
    }
  }

  /** Characters `a` and `b` share at their ends (`fromEnd`) or starts. */
  function shared(a, b, fromEnd) {
    var n = 0;
    while (n < a.length && n < b.length) {
      var ca = fromEnd ? a.charAt(a.length - 1 - n) : a.charAt(n);
      var cb = fromEnd ? b.charAt(b.length - 1 - n) : b.charAt(n);
      if (ca !== cb) break;
      n++;
    }
    return n;
  }

  /** Where `h.quote` best fits, using its prefix and suffix to choose. */
  function locate(text, h) {
    var best = -1;
    var bestScore = -1;
    for (var at = text.indexOf(h.quote); at >= 0; at = text.indexOf(h.quote, at + 1)) {
      var score =
        shared(text.slice(Math.max(0, at - 64), at), h.prefix || "", true) +
        shared(text.slice(at + h.quote.length, at + h.quote.length + 64), h.suffix || "", false);
      if (score > bestScore) {
        best = at;
        bestScore = score;
      }
    }
    return best;
  }

  function wrap(index, start, end, h, quiz) {
    var parts = [];
    for (var i = 0; i < index.nodes.length; i++) {
      var e = index.nodes[i];
      var nStart = e.start;
      var nEnd = e.start + e.node.nodeValue.length;
      if (nEnd <= start || nStart >= end) continue;
      parts.push({ node: e.node, from: Math.max(start, nStart) - nStart, to: Math.min(end, nEnd) - nStart });
    }
    for (var j = 0; j < parts.length; j++) {
      var p = parts[j];
      var node = p.node;
      if (p.to < node.nodeValue.length) node.splitText(p.to);
      if (p.from > 0) node = node.splitText(p.from);
      var mark = document.createElement("mark");
      mark.className = h.recall && quiz ? HL + " cloze" : HL;
      mark.setAttribute("data-hl", h.id);
      mark.setAttribute("data-color", h.color || "yellow");
      if (h.recall) mark.setAttribute("data-recall", "1");
      node.parentNode.insertBefore(mark, node);
      mark.appendChild(node);
    }
  }

  function applyHighlights(items, quiz) {
    if (!document.getElementById("herbarium-hl-style")) {
      var style = document.createElement("style");
      style.id = "herbarium-hl-style";
      style.textContent =
        "mark." + HL + "{color:inherit;border-radius:2px;cursor:pointer;padding:0;box-decoration-break:clone;-webkit-box-decoration-break:clone}" +
        "mark." + HL + "[data-color=yellow]{background:rgba(250,204,21,.42)}" +
        "mark." + HL + "[data-color=green]{background:rgba(74,222,128,.38)}" +
        "mark." + HL + "[data-color=blue]{background:rgba(96,165,250,.38)}" +
        "mark." + HL + "[data-color=pink]{background:rgba(244,114,182,.38)}" +
        "mark." + HL + ".flash{outline:2px solid currentColor}" +
        "mark." + HL + ".cloze:not(.revealed){color:transparent!important;background:rgba(128,128,128,0.28)!important;border-bottom:1.5px dashed rgba(128,128,128,0.65);border-radius:3px;cursor:pointer;user-select:none}" +
        "mark." + HL + ".cloze:not(.revealed):hover{background:rgba(128,128,128,0.38)!important}" +
        "mark." + HL + ".cloze.revealed{transition:color 0.18s ease,background 0.18s ease}";
      (document.head || document.documentElement).appendChild(style);
    }
    var savedFind = activeFind.query
      ? {
          query: activeFind.query,
          matchCase: activeFind.matchCase,
          wholeWord: activeFind.wholeWord,
          current: activeFind.current,
        }
      : null;
    if (savedFind) unwrapFind();
    unwrapHighlights();
    var found = [];
    for (var i = 0; i < items.length; i++) {
      var h = items[i];
      if (!h || typeof h.quote !== "string" || !h.quote) continue;
      var index = textIndex();
      var at = locate(index.text, h);
      if (at < 0) continue;
      wrap(index, at, at + h.quote.length, h, !!quiz);
      found.push(h.id);
    }
    if (savedFind) {
      runFind(savedFind.query, savedFind.matchCase, savedFind.wholeWord, savedFind.current, false);
    }
    window.parent.postMessage({ type: "herbarium:highlights-applied", found: found }, "*");
  }

  document.addEventListener("click", function (e) {
    var mark = e.target && e.target.closest ? e.target.closest("mark." + HL) : null;
    if (!mark || String(getSelection() || "").length) return;
    var hlId = mark.getAttribute("data-hl") || "";
    if (mark.classList && mark.classList.contains("cloze") && !mark.classList.contains("revealed")) {
      var segs = document.querySelectorAll("mark." + HL);
      for (var i = 0; i < segs.length; i++) {
        if (segs[i].getAttribute("data-hl") === hlId) {
          segs[i].classList.add("revealed");
        }
      }
      e.preventDefault();
      e.stopPropagation();
      return;
    }
    window.parent.postMessage({ type: "herbarium:highlight-click", id: hlId }, "*");
  });

  /* ---------------------------------------------------------- in-page find */

  var FIND_CLS = "herbarium-find";
  var FIND_CURRENT_CLS = "herbarium-find-current";
  var FIND_STYLE_ID = "herbarium-find-style";
  var MAX_FIND_MATCHES = 2000;
  var MAX_FIND_SELECTION_LENGTH = 80;
  var FIND_SKIP = {
    SCRIPT: 1,
    STYLE: 1,
    NOSCRIPT: 1,
    TEMPLATE: 1,
    TEXTAREA: 1,
    SVG: 1,
    svg: 1,
    SELECT: 1,
    OPTION: 1,
    TITLE: 1,
  };
  var INLINE_DISPLAY = {
    inline: 1,
    "inline-block": 1,
    "inline-flex": 1,
    "inline-grid": 1,
    "inline-table": 1,
    ruby: 1,
    "ruby-text": 1,
    contents: 1,
  };
  var WORD_CHAR_RE;
  try {
    WORD_CHAR_RE = new RegExp("[\\p{L}\\p{N}_]", "u");
  } catch (e) {
    WORD_CHAR_RE = /[A-Za-z0-9_\u00C0-\u024F]/;
  }

  var activeFind = { query: "", matchCase: false, wholeWord: false, total: 0, current: 0 };

  function postToParent(msg) {
    try {
      window.parent.postMessage(msg, "*");
    } catch (e) {
      /* the reader is gone */
    }
  }

  function ensureFindStyle() {
    if (document.getElementById(FIND_STYLE_ID)) return;
    var style = document.createElement("style");
    style.id = FIND_STYLE_ID;
    style.textContent =
      "mark." + FIND_CLS + "{background:rgba(250,204,21,0.38)!important;color:inherit!important;border-radius:2px;padding:0;box-shadow:0 0 0 1px rgba(202,138,4,0.28)}" +
      "mark." + FIND_CLS + "." + FIND_CURRENT_CLS + "{background:#f59e0b!important;color:#111111!important;border-radius:2px;box-shadow:0 0 0 2px rgba(245,158,11,0.55)}";
    (document.head || document.documentElement).appendChild(style);
  }

  function isWordChar(ch) {
    return !!ch && WORD_CHAR_RE.test(ch);
  }

  function charBefore(text, idx) {
    if (idx <= 0) return "";
    var code = text.charCodeAt(idx - 1);
    if (code >= 0xdc00 && code <= 0xdfff && idx >= 2) {
      var hi = text.charCodeAt(idx - 2);
      if (hi >= 0xd800 && hi <= 0xdbff) return text.slice(idx - 2, idx);
    }
    return text.charAt(idx - 1);
  }

  function charAfter(text, idx) {
    if (idx >= text.length) return "";
    var code = text.charCodeAt(idx);
    if (code >= 0xd800 && code <= 0xdbff && idx + 1 < text.length) {
      var lo = text.charCodeAt(idx + 1);
      if (lo >= 0xdc00 && lo <= 0xdfff) return text.slice(idx, idx + 2);
    }
    return text.charAt(idx);
  }

  function isElementSearchable(el, root, cache) {
    var chain = [];
    var cur = el;
    var ok = true;
    while (cur && cur.nodeType === 1) {
      if (cache && cache.has(cur)) {
        ok = cache.get(cur);
        break;
      }
      if (
        FIND_SKIP[cur.nodeName] ||
        cur.namespaceURI === "http://www.w3.org/2000/svg" ||
        cur.hidden ||
        (cur.classList && cur.classList.contains("herbarium-recall-cover")) ||
        (cur.classList && cur.classList.contains("cloze") && !cur.classList.contains("revealed")) ||
        (cur.hasAttribute && cur.hasAttribute("data-herbarium-recall") && !cur.hasAttribute("data-herbarium-shown"))
      ) {
        ok = false;
        if (cache) cache.set(cur, false);
        break;
      }
      var cs = getComputedStyle(cur);
      if (cs && (cs.display === "none" || cs.visibility === "hidden" || parseFloat(cs.opacity) === 0)) {
        ok = false;
        if (cache) cache.set(cur, false);
        break;
      }
      chain.push(cur);
      if (cur === root) break;
      cur = cur.parentNode;
    }
    if (cache) {
      for (var i = 0; i < chain.length; i++) cache.set(chain[i], ok);
    }
    return ok;
  }

  function closestBlock(el, root, blockCache) {
    var cur = el;
    var chain = [];
    var found = root;
    while (cur && cur.nodeType === 1) {
      if (blockCache && blockCache.has(cur)) {
        found = blockCache.get(cur);
        break;
      }
      if (cur === root) {
        found = root;
        chain.push(cur);
        break;
      }
      var cs = getComputedStyle(cur);
      var disp = cs ? cs.display : "";
      if (disp && !INLINE_DISPLAY[disp]) {
        found = cur;
        chain.push(cur);
        break;
      }
      chain.push(cur);
      cur = cur.parentNode;
    }
    if (blockCache) {
      for (var i = 0; i < chain.length; i++) blockCache.set(chain[i], found);
    }
    return found;
  }

  /** Visible text index for search, inserting NUL sentinels between separate blocks. */
  function findTextIndex() {
    var root = document.body || document.documentElement;
    var nodes = [];
    var parts = [];
    if (!root) return { nodes: nodes, text: "" };
    var visCache = typeof WeakMap !== "undefined" ? new WeakMap() : null;
    var blockCache = typeof WeakMap !== "undefined" ? new WeakMap() : null;
    var walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT, {
      acceptNode: function (n) {
        if (!n.nodeValue || !n.nodeValue.length) return NodeFilter.FILTER_REJECT;
        var parent = n.parentNode;
        if (!parent || parent.nodeType !== 1) return NodeFilter.FILTER_REJECT;
        return isElementSearchable(parent, root, visCache) ? NodeFilter.FILTER_ACCEPT : NodeFilter.FILTER_REJECT;
      },
    });
    var offset = 0;
    var prevBlock = null;
    for (var n = walker.nextNode(); n; n = walker.nextNode()) {
      var block = closestBlock(n.parentNode, root, blockCache);
      if (prevBlock !== null && block !== prevBlock) {
        parts.push("\u0000");
        offset += 1;
      }
      prevBlock = block;
      var val = n.nodeValue;
      var start = offset;
      var end = start + val.length;
      nodes.push({ node: n, start: start, end: end });
      parts.push(val);
      offset = end;
    }
    return { nodes: nodes, text: parts.join("") };
  }

  function findMatchesInText(text, query, matchCase, wholeWord, maxMatches) {
    var limit = typeof maxMatches === "number" ? maxMatches : MAX_FIND_MATCHES;
    var out = [];
    if (!text || !query || limit <= 0) return out;
    var haystack = matchCase ? text : text.toLowerCase();
    var needle = matchCase ? query : query.toLowerCase();
    if (!needle) return out;

    if (haystack.length === text.length) {
      var pos = 0;
      while (out.length < limit) {
        var at = haystack.indexOf(needle, pos);
        if (at < 0) break;
        var end = at + needle.length;
        if (wholeWord && (isWordChar(charBefore(text, at)) || isWordChar(charAfter(text, end)))) {
          pos = at + 1;
          continue;
        }
        out.push({ start: at, end: end });
        pos = end;
      }
      return out;
    }

    // Fallback when lowercasing changes UTF-16 length (e.g. Turkish dotted I).
    var map = [];
    var loweredParts = [];
    for (var i = 0; i < text.length; i++) {
      var piece = text.charAt(i).toLowerCase();
      loweredParts.push(piece);
      for (var k = 0; k < piece.length; k++) map.push(i);
    }
    var mappedHaystack = loweredParts.join("");
    var mPos = 0;
    var lastOrigEnd = 0;
    while (out.length < limit) {
      var mAt = mappedHaystack.indexOf(needle, mPos);
      if (mAt < 0) break;
      var mEnd = mAt + needle.length;
      var origStart = map[mAt];
      var origEnd = map[mEnd - 1] + 1;
      if (origStart < lastOrigEnd) {
        mPos = mAt + 1;
        continue;
      }
      if (wholeWord && (isWordChar(charBefore(text, origStart)) || isWordChar(charAfter(text, origEnd)))) {
        mPos = mAt + 1;
        continue;
      }
      out.push({ start: origStart, end: origEnd });
      lastOrigEnd = origEnd;
      mPos = mEnd;
    }
    return out;
  }

  function unwrapFind() {
    var marks = document.querySelectorAll("mark." + FIND_CLS);
    if (!marks.length) return;
    var parents = [];
    var seen = typeof Set !== "undefined" ? new Set() : null;
    for (var i = 0; i < marks.length; i++) {
      var m = marks[i];
      var parent = m.parentNode;
      if (!parent) continue;
      while (m.firstChild) parent.insertBefore(m.firstChild, m);
      parent.removeChild(m);
      if (seen) {
        if (!seen.has(parent)) {
          seen.add(parent);
          parents.push(parent);
        }
      } else {
        parents.push(parent);
      }
    }
    for (var j = 0; j < parents.length; j++) {
      parents[j].normalize();
    }
  }

  function wrapFindMatches(index, matches) {
    var firstMarks = new Array(matches.length);
    if (!matches.length || !index.nodes.length) return firstMarks;
    var slices = [];
    var ni = 0;
    var nodes = index.nodes;
    for (var mi = 0; mi < matches.length; mi++) {
      var m = matches[mi];
      while (ni < nodes.length && nodes[ni].end <= m.start) ni++;
      for (var nj = ni; nj < nodes.length && nodes[nj].start < m.end; nj++) {
        var entry = nodes[nj];
        var from = Math.max(m.start, entry.start) - entry.start;
        var to = Math.min(m.end, entry.end) - entry.start;
        if (to > from) {
          slices.push({ node: entry.node, from: from, to: to, idx: mi });
        }
      }
    }
    // Wrap right-to-left so earlier offsets inside split text nodes remain valid.
    for (var s = slices.length - 1; s >= 0; s--) {
      var sl = slices[s];
      var node = sl.node;
      if (!node.parentNode) continue;
      if (sl.to < node.nodeValue.length) node.splitText(sl.to);
      if (sl.from > 0) node = node.splitText(sl.from);
      var mark = document.createElement("mark");
      mark.className = FIND_CLS;
      mark.setAttribute("data-find-idx", String(sl.idx));
      node.parentNode.insertBefore(mark, node);
      mark.appendChild(node);
      firstMarks[sl.idx] = mark;
    }
    return firstMarks;
  }

  function setCurrentMatch(oneBasedIndex, shouldScroll) {
    var prev = document.querySelectorAll("mark." + FIND_CURRENT_CLS);
    for (var i = 0; i < prev.length; i++) {
      prev[i].classList.remove(FIND_CURRENT_CLS);
    }
    if (oneBasedIndex < 1 || oneBasedIndex > activeFind.total) {
      activeFind.current = 0;
      return;
    }
    activeFind.current = oneBasedIndex;
    var curMarks = document.querySelectorAll('mark.' + FIND_CLS + '[data-find-idx="' + (oneBasedIndex - 1) + '"]');
    for (var j = 0; j < curMarks.length; j++) {
      curMarks[j].classList.add(FIND_CURRENT_CLS);
    }
    if (shouldScroll !== false && curMarks.length > 0) {
      try {
        curMarks[0].scrollIntoView({ behavior: "smooth", block: "center", inline: "nearest" });
      } catch (e) {
        curMarks[0].scrollIntoView();
      }
    }
  }

  function pickInitialMatch(firstMarks) {
    for (var i = 0; i < firstMarks.length; i++) {
      var mark = firstMarks[i];
      if (!mark) continue;
      var r = mark.getBoundingClientRect();
      if (r.top >= 0 && (r.width > 0 || r.height > 0)) {
        return i + 1;
      }
    }
    return firstMarks.length > 0 ? 1 : 0;
  }

  function runFind(query, matchCase, wholeWord, preferredIndex, shouldScroll) {
    var q = typeof query === "string" ? query : "";
    var mc = !!matchCase;
    var ww = !!wholeWord;
    var sameQuery = q === activeFind.query && mc === activeFind.matchCase && ww === activeFind.wholeWord;
    var prevCurrent = activeFind.current;

    unwrapFind();

    if (!q) {
      activeFind.query = "";
      activeFind.matchCase = mc;
      activeFind.wholeWord = ww;
      activeFind.total = 0;
      activeFind.current = 0;
      return { query: "", total: 0, current: 0 };
    }

    ensureFindStyle();
    var index = findTextIndex();
    var matches = findMatchesInText(index.text, q, mc, ww, MAX_FIND_MATCHES);
    var firstMarks = wrapFindMatches(index, matches);

    activeFind.query = q;
    activeFind.matchCase = mc;
    activeFind.wholeWord = ww;
    activeFind.total = matches.length;
    activeFind.current = 0;

    if (matches.length > 0) {
      var target;
      if (typeof preferredIndex === "number" && preferredIndex > 0) {
        target = Math.min(matches.length, Math.max(1, Math.floor(preferredIndex)));
      } else if (sameQuery && prevCurrent > 0) {
        target = Math.min(matches.length, Math.max(1, prevCurrent));
      } else {
        target = pickInitialMatch(firstMarks);
      }
      setCurrentMatch(target, shouldScroll);
    }

    return { query: activeFind.query, total: activeFind.total, current: activeFind.current };
  }

  function stepFind(delta) {
    if (activeFind.total <= 0) {
      return { query: activeFind.query, total: 0, current: 0 };
    }
    var step = delta < 0 ? -1 : 1;
    var cur = activeFind.current;
    var next;
    if (cur < 1 || cur > activeFind.total) {
      next = step > 0 ? 1 : activeFind.total;
    } else {
      next = (((cur - 1 + step) % activeFind.total) + activeFind.total) % activeFind.total + 1;
    }
    if (activeFind.query && !document.querySelector("mark." + FIND_CLS)) {
      return runFind(activeFind.query, activeFind.matchCase, activeFind.wholeWord, next, true);
    }
    setCurrentMatch(next, true);
    return { query: activeFind.query, total: activeFind.total, current: activeFind.current };
  }

  function clearFind() {
    unwrapFind();
    activeFind.query = "";
    activeFind.matchCase = false;
    activeFind.wholeWord = false;
    activeFind.total = 0;
    activeFind.current = 0;
    return { query: "", total: 0, current: 0 };
  }

  function sanitizeFindSelection(raw) {
    if (typeof raw !== "string") return "";
    var trimmed = raw.trim();
    if (!trimmed || trimmed.length > MAX_FIND_SELECTION_LENGTH || /[\r\n\u2028\u2029]/.test(trimmed)) {
      return "";
    }
    return trimmed;
  }

  function isEditableTarget(el) {
    if (!el || el.nodeType !== 1) return false;
    var tag = el.tagName;
    return tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT" || !!el.isContentEditable;
  }

  document.addEventListener("keydown", function (e) {
    if ((e.ctrlKey || e.metaKey) && !e.altKey && (e.key === "f" || e.key === "F")) {
      e.preventDefault();
      e.stopPropagation();
      var sel = getSelection();
      var selection = sanitizeFindSelection(sel ? String(sel) : "");
      postToParent({ type: "herbarium:find-open", selection: selection });
      return;
    }
    if ((e.ctrlKey || e.metaKey) && !e.altKey && (e.key === "p" || e.key === "P")) {
      e.preventDefault();
      e.stopPropagation();
      postToParent({ type: "herbarium:print-request" });
      return;
    }
    if (e.key === "F3") {
      e.preventDefault();
      e.stopPropagation();
      postToParent({ type: "herbarium:find-key", action: e.shiftKey ? "prev" : "next" });
      return;
    }
    if (e.key === "Escape" && activeFind.query && !isEditableTarget(e.target)) {
      e.preventDefault();
      postToParent({ type: "herbarium:find-key", action: "close" });
    }
  });

  // Links to other pages and to the web. Some engines block a frame's own
  // navigation before the app can see it, so a plain click would do nothing:
  // the reader follows them instead (opening the page, or offering the web
  // link). Clicks the page handles itself are left alone.
  window.addEventListener("click", function (e) {
    if (e.defaultPrevented || e.button !== 0) return;
    var a = e.target && e.target.closest ? e.target.closest("a[href]") : null;
    if (!a) return;
    var href = String(a.href || "");
    if (!/^(herbarium-app:|https?:)/i.test(href) || href.length > 4096) return;
    e.preventDefault();
    window.parent.postMessage({ type: "herbarium:link", href: href }, "*");
  });

  /* --------------------------------------------------- adaptive theme & width */

  var THEME_STYLE_ID = "herbarium-theme-style";

  function parseRgba(c) {
    if (!c || typeof c !== "string") return null;
    var m = /rgba?\(\s*([\d.]+)\s*,\s*([\d.]+)\s*,\s*([\d.]+)(?:\s*,\s*([\d.]+))?\s*\)/.exec(c);
    if (!m) {
      m = /rgba?\(\s*([\d.]+)\s+([\d.]+)\s+([\d.]+)(?:\s*\/\s*([\d.]+%?))?\s*\)/.exec(c);
    }
    if (!m) return null;
    var a = 1;
    if (m[4] !== undefined) {
      a = m[4].indexOf("%") >= 0 ? parseFloat(m[4]) / 100 : parseFloat(m[4]);
    }
    return { r: parseFloat(m[1]), g: parseFloat(m[2]), b: parseFloat(m[3]), a: isNaN(a) ? 1 : a };
  }

  function isPageAlreadyDark() {
    var root = document.body || document.documentElement;
    if (!root) return false;
    var cs = getComputedStyle(root);
    var htmlCs = document.documentElement && document.documentElement !== root ? getComputedStyle(document.documentElement) : null;
    var bg = parseRgba(cs.backgroundColor);
    if ((!bg || bg.a <= 0.5) && htmlCs) {
      bg = parseRgba(htmlCs.backgroundColor);
    }
    if (bg && bg.a > 0.5) {
      var lum = 0.2126 * bg.r + 0.7152 * bg.g + 0.0722 * bg.b;
      if (lum < 110) return true;
    }
    var scheme = (String(cs.colorScheme || "") + " " + (htmlCs ? String(htmlCs.colorScheme || "") : "")).toLowerCase();
    return scheme.indexOf("dark") >= 0;
  }

  function applyThemeAdapt(dark, width) {
    var style = document.getElementById(THEME_STYLE_ID);
    if (style) style.textContent = "";
    var rules = [];
    if (dark && !isPageAlreadyDark()) {
      rules.push(
        '@media screen { html { filter: invert(0.92) hue-rotate(180deg) !important; background: #e8e7e3 !important; } ' +
        'img, video, canvas, picture, iframe, [style*="background-image"] { filter: invert(1) hue-rotate(180deg) !important; } }'
      );
    }
    if (width === "narrow") {
      rules.push("body { max-width: 720px !important; margin-left: auto !important; margin-right: auto !important; }");
    } else if (width === "wide") {
      rules.push("body { max-width: 960px !important; margin-left: auto !important; margin-right: auto !important; }");
    }
    if (rules.length > 0) {
      if (!style) {
        style = document.createElement("style");
        style.id = THEME_STYLE_ID;
        (document.head || document.documentElement).appendChild(style);
      }
      style.textContent = rules.join("\n");
    } else if (style && style.parentNode) {
      style.parentNode.removeChild(style);
    }
  }

  /* -------------------------------------------- scroll progress & restore */

  var scrollRaf = 0;
  var lastScrollState = null;

  function computeActiveHeading() {
    var els = document.querySelectorAll(SELECTOR);
    if (!els.length) return -1;
    var active = -1;
    for (var i = 0; i < els.length && i < MAX_HEADINGS; i++) {
      if (els[i].getBoundingClientRect().top <= 96) {
        active = i;
      }
    }
    return active >= 0 ? active : 0;
  }

  function emitScrollState(force) {
    var docEl = document.documentElement;
    var scrollHeight = docEl ? docEl.scrollHeight : 0;
    var innerH = window.innerHeight || 0;
    var maxScroll = Math.max(0, scrollHeight - innerH);
    var scrollY = typeof window.scrollY === "number" ? window.scrollY : (window.pageYOffset || 0);
    var progress = maxScroll > 0 ? Math.min(1, Math.max(0, scrollY / maxScroll)) : 1;
    var activeHeading = computeActiveHeading();
    if (
      !force &&
      lastScrollState &&
      Math.abs(progress - lastScrollState.progress) < 0.005 &&
      Math.abs(scrollY - lastScrollState.scrollY) < 16 &&
      activeHeading === lastScrollState.activeHeading
    ) {
      return;
    }
    lastScrollState = { progress: progress, scrollY: scrollY, activeHeading: activeHeading };
    postToParent({
      type: "herbarium:scroll-state",
      progress: progress,
      scrollY: scrollY,
      activeHeading: activeHeading,
    });
  }

  function scheduleScrollState() {
    if (scrollRaf) return;
    var raf = window.requestAnimationFrame || function (cb) { return setTimeout(cb, 16); };
    scrollRaf = raf(function () {
      scrollRaf = 0;
      emitScrollState(false);
    });
  }

  window.addEventListener("scroll", scheduleScrollState, { passive: true });
  window.addEventListener("resize", scheduleScrollState, { passive: true });

  var restoreTimer = null;
  var restoreCancelCleanup = null;

  function cancelScrollRestore() {
    if (restoreTimer !== null) {
      clearTimeout(restoreTimer);
      restoreTimer = null;
    }
    if (restoreCancelCleanup) {
      restoreCancelCleanup();
      restoreCancelCleanup = null;
    }
  }

  function restoreScroll(progress, scrollY) {
    cancelScrollRestore();
    var p = typeof progress === "number" && isFinite(progress) ? Math.min(1, Math.max(0, progress)) : 0;
    var sy = typeof scrollY === "number" && isFinite(scrollY) ? Math.max(0, scrollY) : 0;

    function applyScroll() {
      var docEl = document.documentElement;
      var maxScroll = Math.max(0, (docEl ? docEl.scrollHeight : 0) - (window.innerHeight || 0));
      var targetY = p > 0 && maxScroll > 0 ? Math.round(p * maxScroll) : Math.round(sy);
      window.scrollTo(0, targetY);
      return docEl ? docEl.scrollHeight : 0;
    }

    var initialHeight = applyScroll();
    var onUserInput = function () {
      cancelScrollRestore();
    };
    window.addEventListener("wheel", onUserInput, { passive: true });
    window.addEventListener("touchstart", onUserInput, { passive: true });
    window.addEventListener("keydown", onUserInput);
    restoreCancelCleanup = function () {
      window.removeEventListener("wheel", onUserInput);
      window.removeEventListener("touchstart", onUserInput);
      window.removeEventListener("keydown", onUserInput);
    };
    restoreTimer = setTimeout(function () {
      restoreTimer = null;
      var docEl = document.documentElement;
      var newHeight = docEl ? docEl.scrollHeight : 0;
      if (newHeight > initialHeight) {
        applyScroll();
      }
      cancelScrollRestore();
    }, 180);
  }

  var lastReport = "";
  function report() {
    var items = headings();
    var key = JSON.stringify(items);
    if (key === lastReport) return;
    lastReport = key;
    try {
      window.parent.postMessage({ type: "herbarium:headings", items: items }, "*");
    } catch (e) {
      /* the reader is gone */
    }
  }

  window.addEventListener("message", function (event) {
    if (event.source !== window.parent) return;
    var data = event.data;
    if (!data || typeof data !== "object") return;
    if (data.type === "herbarium:goto" && typeof data.index === "number") {
      var el = document.querySelectorAll(SELECTOR)[data.index];
      if (el) el.scrollIntoView({ behavior: "smooth", block: "start" });
    } else if (data.type === "herbarium:zoom" && typeof data.zoom === "number") {
      var zoom = Math.min(2, Math.max(0.5, data.zoom));
      document.documentElement.style.zoom = zoom === 1 ? "" : String(zoom);
    } else if (data.type === "herbarium:highlights" && Array.isArray(data.items)) {
      applyHighlights(data.items, !!data.quiz);
    } else if (data.type === "herbarium:highlight-scroll" && typeof data.id === "string") {
      var mark = document.querySelector('mark.' + HL + '[data-hl="' + data.id.replace(/[^A-Za-z0-9_-]/g, "") + '"]');
      if (mark) {
        mark.scrollIntoView({ behavior: "smooth", block: "center" });
        mark.classList.add("flash");
        setTimeout(function () { mark.classList.remove("flash"); }, 1200);
      }
    } else if (data.type === "herbarium:theme-adapt") {
      applyThemeAdapt(!!data.dark, data.width);
    } else if (data.type === "herbarium:scroll-restore") {
      restoreScroll(data.progress, data.scrollY);
    } else if (data.type === "herbarium:print") {
      window.print();
    } else if (data.type === "herbarium:digest") {
      var d = null;
      try {
        d = digest();
      } catch (e) {
        d = null;
      }
      window.parent.postMessage({ type: "herbarium:digest", digest: d }, "*");
    } else if (data.type === "herbarium:find") {
      var findRes = runFind(data.query, data.matchCase, data.wholeWord, null, true);
      postToParent({
        type: "herbarium:find-result",
        query: findRes.query,
        total: findRes.total,
        current: findRes.current,
      });
    } else if (data.type === "herbarium:find-step") {
      var stepRes = stepFind(typeof data.delta === "number" ? data.delta : 1);
      postToParent({
        type: "herbarium:find-result",
        query: stepRes.query,
        total: stepRes.total,
        current: stepRes.current,
      });
    } else if (data.type === "herbarium:find-clear") {
      var clearRes = clearFind();
      postToParent({
        type: "herbarium:find-result",
        query: clearRes.query,
        total: clearRes.total,
        current: clearRes.current,
      });
    } else if (data.type === "herbarium:hello") {
      lastReport = "";
      report();
      emitScrollState(true);
    }
  });

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", function () {
      report();
      emitScrollState(false);
    });
  } else {
    report();
    emitScrollState(false);
  }
  // Pages often build their content in script; report again once settled.
  window.addEventListener("load", function () {
    report();
    emitScrollState(false);
    setTimeout(function () {
      report();
      emitScrollState(false);
    }, 800);
  });
})();
