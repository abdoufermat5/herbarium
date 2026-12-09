<script module lang="ts">
  /** Where each page settled, kept for the session: coming back to the graph
   *  shows the same picture at once instead of laying it out again. */
  const remembered = new Map<string, { x: number; y: number }>();
</script>

<script lang="ts">
  import { onDestroy, onMount, tick } from "svelte";
  import { api } from "../lib/api";
  import { app, errorMessage, onPageEvents, openPage } from "../lib/state.svelte";
  import { t } from "../lib/i18n.svelte";
  import { folderLook } from "../lib/appearance";
  import { Simulation, groupAnchors, seedPosition, type SimNode } from "../lib/graph-sim";
  import type { PageGraph } from "../lib/types";
  import Icon from "../lib/Icon.svelte";
  import VitalityLeaf from "./VitalityLeaf.svelte";
  import { vitality, type VitalityLevel } from "../lib/vitality";

  // Identity colour is the top-level folder. A folder the user coloured keeps
  // its colour; the others take the first three categorical slots (the ones
  // that stay apart for every pair, since any node can sit next to any other),
  // and the rest share a neutral "Other".
  const SLOTS = 3;
  const MAX_LABELS = 160;
  const MIN_ZOOM = 0.04;
  const MAX_ZOOM = 6;
  /** Above this many links, a zoomed-out map bundles those between folders. */
  const BUNDLE_ABOVE = 1200;
  /** How far links bow, as a share of their length. */
  const BEND = 0.08;
  /** Opacity of the pages outside the one in focus. */
  const DIM = 0.14;
  /** Vitality levels in legend order, with the token each is drawn in (the same ones VitalityLeaf uses). */
  const LEVELS: VitalityLevel[] = ["thriving", "healthy", "thirsty", "wilting", "seed"];
  const LEVEL_TOKENS = ["--c-sage", "--c-teal", "--c-amber", "--c-clay", "--muted"];

  interface Group {
    key: string;
    label: string;
    count: number;
    /** CSS colour expression (a custom property). */
    css: string;
    other: boolean;
  }

  interface Item {
    id: string;
    title: string;
    group: number;
    out: number[];
    in: number[];
    /** Neighbours either way, without repeats. */
    near: number[];
  }

  let graph = $state<PageGraph | null>(null);
  let error = $state<string | null>(null);
  let showAll = $state(readShowAll());
  let groups = $state<Group[]>([]);
  let linkCount = $state(0);
  let unlinked = $state(0);
  let selected = $state<number | null>(null);
  let hovered = $state<number | null>(null);
  let tip = $state({ x: 0, y: 0 });
  let isolated = $state<number | null>(null);
  let query = $state("");
  let activeMatch = $state(0);
  let arranging = $state(false);
  let dragging = $state(false);
  let zoomPct = $state(100);
  /** What a page's disc is tinted by: how well it is remembered, or its top-level folder. */
  let colorBy = $state<"vitality" | "folder">(readColorBy());
  let levelCounts = $state<number[]>([0, 0, 0, 0, 0]);

  let stage: HTMLDivElement | undefined = $state();
  let canvas: HTMLCanvasElement | undefined = $state();

  // Drawing state lives outside Svelte's reactivity: it changes every frame.
  // Raw state: replaced whole on each load, never changed in place.
  let items = $state.raw<Item[]>([]);
  let sim: Simulation | null = null;
  let edgeA = new Int32Array(0);
  let edgeB = new Int32Array(0);
  /** 1: a→b, 2: b→a, 3: both ways. */
  let edgeDir = new Uint8Array(0);
  /** Node indices by importance, for labels. */
  let byDegree: number[] = [];
  /** Per page, an index into LEVELS. */
  let levelOf = new Uint8Array(0);
  /** Eased 0..1: the picture grows in when the view opens. */
  let grow = 1;
  let entry: { start: number; ms: number } | null = null;
  let opened = false;
  /** Opacity of the pages outside the one in focus, eased toward `dimTarget`. */
  let dim = 1;
  let dimTarget = 1;
  let litPrev: Uint8Array | null = null;
  let labelWidth = new Float32Array(0);
  let cam = { k: 1, tx: 0, ty: 0 };
  let size = { w: 0, h: 0, dpr: 1 };
  let raf = 0;
  let dirty = true;
  let lastFrame = 0;
  let flight: { from: typeof cam; to: typeof cam; start: number; ms: number } | null = null;
  let userMoved = false;
  let colors = readColorsFallback();
  const reducedMotion =
    typeof matchMedia === "function" && matchMedia("(prefers-reduced-motion: reduce)").matches;

  const matches = $derived.by(() => {
    const q = fold(query.trim());
    if (!q || !graph) return [] as number[];
    const out: number[] = [];
    for (let i = 0; i < items.length && out.length < 200; i++) {
      if (fold(items[i].title).includes(q)) out.push(i);
    }
    // Best-connected first: the page you most likely mean.
    return out.sort((a, b) => items[b].near.length - items[a].near.length);
  });

  const summary = $derived(
    graph
      ? [
          t("unit.page", { count: graph.nodes.length }),
          t("graph.degree", { count: linkCount }),
          ...(showAll && unlinked > 0 ? [t("graph.unlinked", { count: unlinked })] : []),
        ].join(" · ")
      : "",
  );

  const card = $derived.by(() => {
    if (selected === null || !items[selected]) return null;
    const it = items[selected];
    const pageMeta = app.library.find((p) => p.id === it.id);
    const brief = (i: number) => ({ index: i, title: items[i].title, color: groups[items[i].group]?.css });
    return {
      ...it,
      meta: pageMeta ?? { lastReview: null, nextReview: null },
      tags: pageMeta?.tags ?? [],
      group: groups[it.group],
      out: it.out.map(brief).sort((a, b) => a.title.localeCompare(b.title)),
      in: it.in.map(brief).sort((a, b) => a.title.localeCompare(b.title)),
    };
  });

  function readShowAll(): boolean {
    try {
      return localStorage.getItem("herbarium.graph.all") === "1";
    } catch {
      return false;
    }
  }

  function readColorBy(): "vitality" | "folder" {
    try {
      return localStorage.getItem("herbarium.graph.color") === "folder" ? "folder" : "vitality";
    } catch {
      return "vitality";
    }
  }

  function setColorBy(next: "vitality" | "folder") {
    colorBy = next;
    try {
      localStorage.setItem("herbarium.graph.color", next);
    } catch {
      /* the choice just won't persist */
    }
    invalidate();
  }

  /** Lowercase without accents, for search. */
  function fold(s: string): string {
    return s.normalize("NFD").replace(/[̀-ͯ]/g, "").toLowerCase();
  }

  function topFolder(folder: string | null): string {
    return folder ? folder.split("/")[0] : "";
  }

  function radius(degree: number): number {
    return 4.5 + Math.min(12.5, Math.sqrt(degree) * 2.25);
  }

  /* ------------------------------------------------------------- colours */

  function readColorsFallback() {
    return {
      bg: "#0c0c0d",
      surface: "#161618",
      text: "#ededef",
      soft: "#b4b4bc",
      muted: "#787882",
      accent: "#7292e0",
      edge: "rgba(255, 255, 255, 0.12)",
      font: "sans-serif",
      groups: [] as string[],
      levels: [] as string[],
    };
  }

  /** Resolve the theme's tokens once per theme, not per frame. */
  function readColors() {
    if (!stage) return;
    const cs = getComputedStyle(stage);
    const v = (name: string) => cs.getPropertyValue(name).trim();
    colors = {
      bg: v("--bg") || "#0c0c0d",
      surface: v("--surface") || "#161618",
      text: v("--text") || "#ededef",
      soft: v("--text-soft") || "#b4b4bc",
      muted: v("--muted") || "#787882",
      accent: v("--accent") || "#7292e0",
      edge: v("--graph-edge") || "rgba(255, 255, 255, 0.12)",
      font: v("--font") || "sans-serif",
      groups: groups.map((g) => {
        const m = /^var\((--[\w-]+)\)$/.exec(g.css);
        return (m ? v(m[1]) : g.css) || v("--series-other");
      }),
      levels: LEVEL_TOKENS.map((name) => v(name) || v("--muted")),
    };
    dirty = true;
    schedule();
  }

  /* -------------------------------------------------------------- data */

  async function load() {
    try {
      const data = await api.pageGraph(showAll);
      error = null;
      build(data);
      graph = data;
      await tick();
      readColors();
      resize();
      if (!opened) {
        // The first picture of this visit settles in instead of appearing at once.
        opened = true;
        if (!reducedMotion && data.nodes.length > 0) {
          grow = 0;
          entry = { start: performance.now(), ms: 700 };
          schedule();
        }
      }
      if (!userMoved) fit(false);
    } catch (e) {
      error = errorMessage(e);
    }
  }

  function build(data: PageGraph) {
    // Groups, biggest first.
    const counts = new Map<string, number>();
    for (const n of data.nodes) counts.set(topFolder(n.folder), (counts.get(topFolder(n.folder)) ?? 0) + 1);
    const ordered = [...counts.entries()].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]));
    let slot = 0;
    const list: Group[] = ordered.map(([key, count]) => {
      const own = key ? folderLook(key).color : undefined;
      if (own) return { key, label: key || t("graph.root"), count, css: `var(--c-${own})`, other: false };
      if (slot < SLOTS) {
        slot++;
        return { key, label: key || t("graph.root"), count, css: `var(--series-${slot})`, other: false };
      }
      return { key, label: key || t("graph.root"), count, css: "var(--series-other)", other: true };
    });
    const groupIndex = new Map(list.map((g, i) => [g.key, i]));

    // Items and their links; two pages linking both ways are one line.
    const index = new Map(data.nodes.map((n, i) => [n.id, i]));
    const next: Item[] = data.nodes.map((n) => ({
      id: n.id,
      title: n.title || n.id,
      group: groupIndex.get(topFolder(n.folder)) ?? 0,
      out: [],
      in: [],
      near: [],
    }));
    const pairs = new Map<string, number>();
    const ea: number[] = [];
    const eb: number[] = [];
    const ed: number[] = [];
    for (const [from, to] of data.edges) {
      const a = index.get(from);
      const b = index.get(to);
      if (a === undefined || b === undefined || a === b) continue;
      next[a].out.push(b);
      next[b].in.push(a);
      const key = a < b ? `${a}:${b}` : `${b}:${a}`;
      const at = pairs.get(key);
      const dir = a < b ? 1 : 2;
      if (at === undefined) {
        pairs.set(key, ea.length);
        ea.push(Math.min(a, b));
        eb.push(Math.max(a, b));
        ed.push(dir);
      } else {
        ed[at] |= dir;
      }
    }
    for (const it of next) it.near = [...new Set([...it.out, ...it.in])];

    // Layout: remembered places first, new pages near their folder.
    const anchors = groupAnchors(list.map((g) => g.count));
    let fresh = 0;
    const nodes: SimNode[] = next.map((it) => {
      const known = remembered.get(it.id);
      const p = known ?? seedPosition(it.id, anchors[it.group], 30 * Math.sqrt(list[it.group].count));
      if (!known) fresh++;
      return {
        id: it.id,
        group: it.group,
        degree: it.near.length,
        r: radius(it.near.length),
        x: p.x,
        y: p.y,
        vx: 0,
        vy: 0,
        fx: null,
        fy: null,
      };
    });
    sim = new Simulation(
      nodes,
      ea.map((a, i) => ({ a, b: eb[i] })),
      anchors,
    );
    sim.alpha = fresh === 0 ? 0 : fresh === nodes.length ? 1 : 0.5;

    items = next;
    edgeA = Int32Array.from(ea);
    edgeB = Int32Array.from(eb);
    edgeDir = Uint8Array.from(ed);
    byDegree = next.map((_, i) => i).sort((a, b) => next[b].near.length - next[a].near.length);
    labelWidth = new Float32Array(next.length).fill(-1);
    groups = list;
    linkCount = ea.length;
    unlinked = next.filter((it) => it.near.length === 0).length;
    const metas = new Map(app.library.map((p) => [p.id, p]));
    const counts5 = [0, 0, 0, 0, 0];
    levelOf = Uint8Array.from(next, (it) => {
      const meta = metas.get(it.id);
      const level = LEVELS.indexOf(meta ? vitality(meta).level : "seed");
      counts5[level]++;
      return level;
    });
    levelCounts = counts5;
    // Keep the selection when the page is still there.
    const keep = selected !== null ? graph?.nodes[selected]?.id : undefined;
    selected = keep !== undefined && index.has(keep) ? index.get(keep)! : null;
    hovered = null;
    isolated = isolated !== null && isolated < list.length ? isolated : null;
    arranging = sim.running && reducedMotion;
    dirty = true;
    schedule();
  }

  /* ------------------------------------------------------------ the loop */

  function schedule() {
    if (!raf) raf = requestAnimationFrame(frame);
  }

  function frame(now: number) {
    raf = 0;
    if (sim?.running) {
      // Spend ~7 ms of each frame on the layout; when painting is what makes
      // frames slow, more layout per frame settles it in fewer of them.
      const budget = now - lastFrame > 40 ? 24 : 7;
      lastFrame = now;
      const start = performance.now();
      do sim.tick();
      while (sim.running && performance.now() - start < budget);
      dirty = true;
      // Until the user takes over, the camera eases along as the picture grows.
      const to = !userMoved && !flight ? fitTarget() : null;
      if (to) {
        const ease = 0.12;
        cam = {
          k: Math.exp(Math.log(cam.k) + (Math.log(to.k) - Math.log(cam.k)) * ease),
          tx: cam.tx + (to.tx - cam.tx) * ease,
          ty: cam.ty + (to.ty - cam.ty) * ease,
        };
      }
      if (!sim.running) {
        for (const n of sim.nodes) remembered.set(n.id, { x: n.x, y: n.y });
        if (arranging) arranging = false;
        if (!userMoved) fit(true);
      }
    }
    if (flight) {
      const p = Math.min(1, (now - flight.start) / flight.ms);
      const e = 1 - Math.pow(1 - p, 3);
      // Zoom moves in log space, so it feels even at every scale.
      const k = Math.exp(Math.log(flight.from.k) + (Math.log(flight.to.k) - Math.log(flight.from.k)) * e);
      cam = {
        k,
        tx: flight.from.tx + (flight.to.tx - flight.from.tx) * e,
        ty: flight.from.ty + (flight.to.ty - flight.from.ty) * e,
      };
      if (p >= 1) flight = null;
      dirty = true;
    }
    if (entry) {
      const p = Math.min(1, (now - entry.start) / entry.ms);
      grow = 1 - Math.pow(1 - p, 3);
      dirty = true;
      if (p >= 1) entry = null;
    }
    if (Math.abs(dim - dimTarget) > 0.004) {
      dim = reducedMotion ? dimTarget : dim + (dimTarget - dim) * 0.35;
      dirty = true;
    } else {
      dim = dimTarget;
    }
    if (dirty && !(arranging && sim?.running)) draw();
    if (sim?.running || flight || entry || dim !== dimTarget) schedule();
  }

  function invalidate() {
    dirty = true;
    schedule();
  }

  /* ------------------------------------------------------------- drawing */

  /** Which nodes stand out: a page and its neighbours, search hits or a folder. */
  function emphasis(): Uint8Array | null {
    const focus = hovered ?? selected;
    if (focus !== null && items[focus]) {
      const lit = new Uint8Array(items.length);
      lit[focus] = 2;
      for (const j of items[focus].near) lit[j] = 1;
      return lit;
    }
    if (matches.length > 0) {
      const lit = new Uint8Array(items.length);
      for (const i of matches) lit[i] = 1;
      return lit;
    }
    if (isolated !== null) {
      const lit = new Uint8Array(items.length);
      items.forEach((it, i) => {
        if (it.group === isolated) lit[i] = 1;
      });
      return lit;
    }
    return null;
  }

  function screenRadius(r: number): number {
    const { k } = cam;
    return k < 1 ? Math.max(2.2, r * Math.sqrt(k)) : r * (1 + (k - 1) * 0.3);
  }

  function draw() {
    dirty = false;
    const ctx = canvas?.getContext("2d");
    if (!ctx || !sim) return;
    const { w, h, dpr } = size;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, w, h);
    const nodes = sim.nodes;
    const { k, tx, ty } = cam;
    const nextPct = Math.round(k * 100);
    if (nextPct !== zoomPct) zoomPct = nextPct;
    const sx = (x: number) => x * k + tx;
    const sy = (y: number) => y * k + ty;
    const current = emphasis();
    if (current) litPrev = current;
    // While the dimming eases out, keep drawing the last emphasis so it fades rather than snaps.
    const lit = current ?? (dim < 0.99 ? litPrev : null);
    dimTarget = current ? DIM : 1;
    const focus = hovered ?? selected;
    const margin = 40;
    const visible = (i: number) => {
      const x = sx(nodes[i].x);
      const y = sy(nodes[i].y);
      return x > -margin && y > -margin && x < w + margin && y < h + margin;
    };

    // Where each folder's island is, for bundles and region names.
    const islands = groups.map(() => ({ x: 0, y: 0, n: 0, spread: 0 }));
    for (const n of nodes) {
      const g = islands[n.group];
      g.x += n.x;
      g.y += n.y;
      g.n++;
    }
    for (const g of islands) {
      if (!g.n) continue;
      g.x /= g.n;
      g.y /= g.n;
    }
    for (const n of nodes) {
      const g = islands[n.group];
      g.spread += (n.x - g.x) ** 2 + (n.y - g.y) ** 2;
    }
    for (const g of islands) g.spread = g.n ? Math.sqrt(g.spread / g.n) : 0;

    // Zoomed out on a busy map, links between folders become one ribbon per
    // pair of folders: thousands of crossing lines read as noise (and cost a
    // lot to paint), the ribbons say which folders talk to each other.
    const overview = edgeA.length > BUNDLE_ABOVE && cam.k < 0.6 && groups.length > 1;
    ctx.lineCap = "round";
    const quiet = new Path2D();
    const loud = new Path2D();
    const inside = groups.map(() => new Path2D());
    const bundles = new Map<number, number>();
    for (let e = 0; e < edgeA.length; e++) {
      const ia = edgeA[e];
      const ib = edgeB[e];
      const strong = lit && focus !== null ? ia === focus || ib === focus : lit ? lit[ia] && lit[ib] : false;
      const ga = items[ia].group;
      const gb = items[ib].group;
      if (overview && !strong && ga !== gb) {
        const key = Math.min(ga, gb) * 4096 + Math.max(ga, gb);
        bundles.set(key, (bundles.get(key) ?? 0) + 1);
        continue;
      }
      const a = nodes[ia];
      const b = nodes[ib];
      const x1 = sx(a.x);
      const y1 = sy(a.y);
      const x2 = sx(b.x);
      const y2 = sy(b.y);
      if ((x1 < 0 && x2 < 0) || (y1 < 0 && y2 < 0) || (x1 > w && x2 > w) || (y1 > h && y2 > h)) continue;
      const path = strong ? loud : overview ? inside[ga] : quiet;
      // A slight bend: straight lines read as a mesh, curves as connections.
      path.moveTo(x1, y1);
      path.quadraticCurveTo((x1 + x2) / 2 - (y2 - y1) * BEND, (y1 + y2) / 2 + (x2 - x1) * BEND, x2, y2);
    }
    const fade = lit ? 1 - 0.8 * ((1 - dim) / (1 - DIM)) : 1;
    const sizeGrow = 0.55 + 0.45 * grow;
    if (bundles.size) {
      ctx.strokeStyle = colors.muted;
      for (const [key, count] of bundles) {
        const a = islands[Math.floor(key / 4096)];
        const b = islands[key % 4096];
        const x1 = sx(a.x);
        const y1 = sy(a.y);
        const x2 = sx(b.x);
        const y2 = sy(b.y);
        ctx.globalAlpha = fade * Math.min(0.4, 0.1 + count / 400);
        ctx.lineWidth = Math.min(14, 1 + Math.sqrt(count) * 0.7) * Math.max(0.6, Math.sqrt(cam.k * 2));
        ctx.beginPath();
        ctx.moveTo(x1, y1);
        ctx.quadraticCurveTo((x1 + x2) / 2 - (y2 - y1) * BEND * 2, (y1 + y2) / 2 + (x2 - x1) * BEND * 2, x2, y2);
        ctx.stroke();
      }
    }
    ctx.lineWidth = 1;
    if (overview) {
      inside.forEach((p, g) => {
        ctx.globalAlpha = fade * 0.45;
        ctx.strokeStyle = colors.groups[g] ?? colors.muted;
        ctx.stroke(p);
      });
    } else {
      ctx.strokeStyle = colors.edge;
      ctx.globalAlpha = fade * grow;
      ctx.stroke(quiet);
    }
    ctx.globalAlpha = 1;
    if (lit) {
      // Crisp flat muted-cobalt 1st-degree edges (zero halo/glow stroke)
      ctx.strokeStyle = colors.accent;
      ctx.lineWidth = 1.5;
      ctx.stroke(loud);
      if (focus !== null) drawArrows(ctx, focus, sx, sy);
    }

    // Pages, a path per colour; the faded ones first.
    for (const pass of lit ? [0, 1] : [1]) {
      ctx.globalAlpha = (lit && pass === 0 ? dim : 1) * grow;
      const byLevel = colorBy === "vitality";
      const paths = Array.from({ length: byLevel ? LEVELS.length : groups.length }, () => new Path2D());
      for (let i = 0; i < nodes.length; i++) {
        if (lit && (lit[i] ? 1 : 0) !== pass) continue;
        if (!visible(i)) continue;
        const r = screenRadius(nodes[i].r) * sizeGrow;
        const x = sx(nodes[i].x);
        const y = sy(nodes[i].y);
        const path = paths[byLevel ? levelOf[i] : items[i].group];
        path.moveTo(x + r, y);
        path.arc(x, y, r, 0, Math.PI * 2);
      }
      // A crisp hairline cutout ring around each disc against the flat canvas.
      ctx.lineWidth = Math.min(1.5, Math.max(0, screenRadius(5) - 2.2) * 0.6);
      ctx.strokeStyle = colors.bg;
      paths.forEach((p, slot) => {
        ctx.fillStyle = (byLevel ? colors.levels[slot] : colors.groups[slot]) ?? colors.muted;
        ctx.fill(p);
        if (ctx.lineWidth > 0.2) ctx.stroke(p);
      });
    }
    ctx.globalAlpha = 1;

    // Flat crisp rings: active node in muted cobalt with crisp white/black ring, hairline neighbor rings.
    const ring = (i: number, gap: number, width: number, color: string) => {
      const r = screenRadius(nodes[i].r) + gap;
      ctx.beginPath();
      ctx.arc(sx(nodes[i].x), sy(nodes[i].y), r, 0, Math.PI * 2);
      ctx.lineWidth = width;
      ctx.strokeStyle = color;
      ctx.stroke();
    };
    const fillFocusNode = (i: number) => {
      const r = screenRadius(nodes[i].r) * sizeGrow;
      ctx.beginPath();
      ctx.arc(sx(nodes[i].x), sy(nodes[i].y), r, 0, Math.PI * 2);
      ctx.fillStyle = colors.accent;
      ctx.fill();
      ctx.lineWidth = 1.5;
      ctx.strokeStyle = colors.bg;
      ctx.stroke();
    };
    if (focus === null) for (const i of matches.slice(0, 50)) ring(i, 2.5, 1.5, colors.accent);
    if (focus !== null && items[focus]) {
      for (const j of items[focus].near) {
        if (visible(j)) ring(j, 2, 1.1, colors.accent);
      }
    }
    if (selected !== null && items[selected] && visible(selected)) {
      fillFocusNode(selected);
      ring(selected, 2.5, 1.5, colors.text);
    }
    if (hovered !== null && hovered !== selected && items[hovered] && visible(hovered)) {
      fillFocusNode(hovered);
      ring(hovered, 2.5, 1.5, colors.text);
    }

    ctx.globalAlpha = grow;
    drawLabels(ctx, lit, sx, sy, visible, islands);
    ctx.globalAlpha = 1;
  }

  /** Small heads on the focused page's links, showing which way each one goes. */
  function drawArrows(ctx: CanvasRenderingContext2D, focus: number, sx: (x: number) => number, sy: (y: number) => number) {
    const nodes = sim!.nodes;
    ctx.fillStyle = colors.accent;
    for (let e = 0; e < edgeA.length; e++) {
      if (edgeA[e] !== focus && edgeB[e] !== focus) continue;
      for (const [, to, bit] of [
        [edgeA[e], edgeB[e], 1],
        [edgeB[e], edgeA[e], 2],
      ] as const) {
        if (!(edgeDir[e] & bit)) continue;
        const a = nodes[edgeA[e]];
        const b = nodes[edgeB[e]];
        const x1 = sx(a.x);
        const y1 = sy(a.y);
        const x2 = sx(b.x);
        const y2 = sy(b.y);
        if (Math.hypot(x2 - x1, y2 - y1) < 24) continue;
        // The curve ends along the line from its control point to the end.
        const cx = (x1 + x2) / 2 - (y2 - y1) * BEND;
        const cy = (y1 + y2) / 2 + (x2 - x1) * BEND;
        const end = nodes[to];
        const ex = sx(end.x);
        const ey = sy(end.y);
        const dx = ex - cx;
        const dy = ey - cy;
        const d = Math.hypot(dx, dy) || 1;
        const ux = dx / d;
        const uy = dy / d;
        const tipX = ex - ux * (screenRadius(end.r) + 4);
        const tipY = ey - uy * (screenRadius(end.r) + 4);
        ctx.beginPath();
        ctx.moveTo(tipX, tipY);
        ctx.lineTo(tipX - ux * 7.5 - uy * 3.6, tipY - uy * 7.5 + ux * 3.6);
        ctx.lineTo(tipX - ux * 7.5 + uy * 3.6, tipY - uy * 7.5 - ux * 3.6);
        ctx.closePath();
        ctx.fill();
      }
    }
  }

  /** Each folder's name over its island, faint, while the map is zoomed out. */
  function drawRegions(
    ctx: CanvasRenderingContext2D,
    sx: (x: number) => number,
    sy: (y: number) => number,
    placed: Array<[number, number, number, number]>,
    font: string,
    islands: Array<{ x: number; y: number; n: number; spread: number }>,
  ) {
    if (groups.length < 2 || cam.k > 1.6) return;
    ctx.font = `500 11px ${font}`;
    ctx.globalAlpha = Math.min(1, (1.6 - cam.k) / 0.5) * 0.8 * grow;
    groups.forEach((group, i) => {
      const g = islands[i];
      if (!g || g.n < 3) return;
      const text = group.label;
      const x = sx(g.x);
      // Above the bulk of the island, not above its furthest stray page.
      const y = sy(g.y - g.spread * 1.25) - 18;
      const width = ctx.measureText(text).width;
      if (x < 0 || x > size.w || y < 0 || y > size.h) return;
      const box: [number, number, number, number] = [x - width / 2 - 4, y - 2, x + width / 2 + 4, y + 16];
      if (placed.some((p) => box[0] < p[2] && box[2] > p[0] && box[1] < p[3] && box[3] > p[1])) return;
      placed.push(box);
      ctx.lineWidth = 4;
      ctx.strokeStyle = colors.bg;
      ctx.strokeText(text, x, y);
      ctx.fillStyle = colors.muted;
      ctx.fillText(text, x, y);
    });
    ctx.globalAlpha = 1;
  }

  /** Titles, most important first, never on top of each other. */
  function drawLabels(
    ctx: CanvasRenderingContext2D,
    lit: Uint8Array | null,
    sx: (x: number) => number,
    sy: (y: number) => number,
    visible: (i: number) => boolean,
    islands: Array<{ x: number; y: number; n: number; spread: number }>,
  ) {
    const nodes = sim!.nodes;
    const focus = hovered ?? selected;
    const placed: Array<[number, number, number, number]> = [];
    const font = colors.font;
    ctx.textAlign = "center";
    ctx.textBaseline = "top";
    ctx.lineJoin = "round";
    // Zoomed out, only the hubs speak; zoomed in, everyone does.
    const budget = cam.k >= 1.4 ? MAX_LABELS : Math.max(5, Math.round(MAX_LABELS * cam.k * cam.k * 0.18));
    const order = lit
      ? [...(focus !== null ? [focus] : []), ...byDegree.filter((i) => lit[i] && i !== focus)]
      : byDegree;
    let shown = 0;
    // Folder names first: they are the map's regions.
    if (!lit) drawRegions(ctx, sx, sy, placed, font, islands);
    ctx.globalAlpha = grow;
    for (const i of order) {
      if (shown >= (lit ? MAX_LABELS : budget)) break;
      if (!visible(i)) continue;
      if (!lit && nodes.length > 12 && items[i].near.length === 0 && cam.k < 1.2) continue;
      const strong = i === focus;
      ctx.font = `${strong ? 600 : 500} ${strong ? 13 : 12}px ${font}`;
      const text = items[i].title.length > 34 ? `${items[i].title.slice(0, 33)}…` : items[i].title;
      if (labelWidth[i] < 0 || strong) labelWidth[i] = ctx.measureText(text).width;
      const width = labelWidth[i];
      const x = sx(nodes[i].x);
      const y = sy(nodes[i].y) + screenRadius(nodes[i].r) + 6;
      const box: [number, number, number, number] = [x - width / 2 - 4, y - 1, x + width / 2 + 4, y + 17];
      if (!strong && placed.some((p) => box[0] < p[2] && box[2] > p[0] && box[1] < p[3] && box[3] > p[1])) continue;
      placed.push(box);
      ctx.lineWidth = 4;
      ctx.strokeStyle = colors.bg;
      ctx.strokeText(text, x, y);
      ctx.fillStyle = strong || (lit && lit[i]) ? colors.text : colors.soft;
      ctx.fillText(text, x, y);
      shown++;
    }
  }

  /* -------------------------------------------------------------- camera */

  function resize() {
    if (!stage || !canvas) return;
    const rect = stage.getBoundingClientRect();
    const dpr = window.devicePixelRatio || 1;
    // Keep the middle of the picture where it was.
    if (size.w > 0) {
      cam.tx += (rect.width - size.w) / 2;
      cam.ty += (rect.height - size.h) / 2;
    }
    size = { w: rect.width, h: rect.height, dpr };
    canvas.width = Math.max(1, Math.round(rect.width * dpr));
    canvas.height = Math.max(1, Math.round(rect.height * dpr));
    canvas.style.width = `${rect.width}px`;
    canvas.style.height = `${rect.height}px`;
    invalidate();
  }

  function flyTo(to: typeof cam, animate = true) {
    if (!animate || reducedMotion) {
      cam = to;
      flight = null;
      invalidate();
      return;
    }
    flight = { from: { ...cam }, to, start: performance.now(), ms: 520 };
    schedule();
  }

  /** Frame `indices` (every page when empty). */
  function fit(animate = true, indices: number[] = []) {
    const to = fitTarget(indices);
    if (to) flyTo(to, animate);
  }

  /** The camera that frames `indices` (every page when empty). */
  function fitTarget(indices: number[] = []): typeof cam | null {
    if (!sim || sim.nodes.length === 0 || size.w === 0) return null;
    const list = indices.length ? indices.map((i) => sim!.nodes[i]) : sim.nodes;
    let x0 = Infinity;
    let y0 = Infinity;
    let x1 = -Infinity;
    let y1 = -Infinity;
    for (const n of list) {
      x0 = Math.min(x0, n.x - n.r);
      y0 = Math.min(y0, n.y - n.r);
      x1 = Math.max(x1, n.x + n.r);
      y1 = Math.max(y1, n.y + n.r);
    }
    const pad = 76;
    const k = Math.min(
      MAX_ZOOM,
      indices.length ? 2 : 1.6,
      Math.max(MIN_ZOOM, Math.min((size.w - pad * 2) / Math.max(1, x1 - x0), (size.h - pad * 2) / Math.max(1, y1 - y0))),
    );
    return { k, tx: size.w / 2 - ((x0 + x1) / 2) * k, ty: size.h / 2 - ((y0 + y1) / 2) * k };
  }

  function zoomAt(factor: number, px = size.w / 2, py = size.h / 2) {
    const k = Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, cam.k * factor));
    const f = k / cam.k;
    cam = { k, tx: px - (px - cam.tx) * f, ty: py - (py - cam.ty) * f };
    flight = null;
    userMoved = true;
    invalidate();
  }

  function zoomButton(factor: number) {
    userMoved = true;
    const k = Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, cam.k * factor));
    const f = k / cam.k;
    flyTo({ k, tx: size.w / 2 - (size.w / 2 - cam.tx) * f, ty: size.h / 2 - (size.h / 2 - cam.ty) * f });
  }

  function refit() {
    userMoved = false;
    fit(true, isolated !== null ? items.flatMap((it, i) => (it.group === isolated ? [i] : [])) : []);
  }

  /** Bring a page into view and select it. */
  function focusNode(i: number) {
    selected = i;
    userMoved = true;
    const n = sim?.nodes[i];
    if (!n) return;
    const k = Math.max(cam.k, 1.15);
    // Leave room for the inspector card on the right.
    const offset = size.w > 760 ? 156 : 0;
    flyTo({ k, tx: size.w / 2 - offset - n.x * k, ty: size.h / 2 - n.y * k });
  }

  /* --------------------------------------------------------- interaction */

  function nodeAt(px: number, py: number): number | null {
    if (!sim) return null;
    let best: number | null = null;
    let bestD = Infinity;
    const nodes = sim.nodes;
    for (let i = 0; i < nodes.length; i++) {
      const dx = nodes[i].x * cam.k + cam.tx - px;
      const dy = nodes[i].y * cam.k + cam.ty - py;
      const d = dx * dx + dy * dy;
      const reach = screenRadius(nodes[i].r) + 6;
      if (d < reach * reach && d < bestD) {
        best = i;
        bestD = d;
      }
    }
    return best;
  }

  function local(e: PointerEvent | WheelEvent | MouseEvent) {
    const rect = canvas!.getBoundingClientRect();
    return { x: e.clientX - rect.left, y: e.clientY - rect.top };
  }

  let press: { x: number; y: number; node: number | null; tx: number; ty: number; moved: boolean } | null = null;

  function onDown(e: PointerEvent) {
    if (e.button !== 0 || !canvas) return;
    const p = local(e);
    press = { ...p, node: nodeAt(p.x, p.y), tx: cam.tx, ty: cam.ty, moved: false };
    (e.currentTarget as Element).setPointerCapture(e.pointerId);
    flight = null;
  }

  function onMove(e: PointerEvent) {
    if (!canvas || !sim) return;
    const p = local(e);
    if (press) {
      if (!press.moved && Math.hypot(p.x - press.x, p.y - press.y) < 4) return;
      press.moved = true;
      dragging = true;
      userMoved = true;
      if (press.node !== null) {
        const n = sim.nodes[press.node];
        n.fx = (p.x - cam.tx) / cam.k;
        n.fy = (p.y - cam.ty) / cam.k;
        hovered = press.node;
        sim.reheat(0.12);
      } else {
        cam = { ...cam, tx: press.tx + (p.x - press.x), ty: press.ty + (p.y - press.y) };
      }
      invalidate();
      return;
    }
    const hit = nodeAt(p.x, p.y);
    if (hit !== hovered) {
      hovered = hit;
      invalidate();
    }
    tip = {
      x: Math.max(12, Math.min(p.x + 14, Math.max(12, size.w - 272))),
      y: Math.max(12, Math.min(p.y + 14, Math.max(12, size.h - 68))),
    };
    (e.currentTarget as HTMLElement).style.cursor = hit !== null ? "pointer" : "";
  }

  function onUp(e: PointerEvent) {
    if (!press || !sim) return;
    const was = press;
    press = null;
    dragging = false;
    (e.currentTarget as Element | null)?.releasePointerCapture?.(e.pointerId);
    if (was.node !== null) {
      const n = sim.nodes[was.node];
      n.fx = null;
      n.fy = null;
      remembered.set(n.id, { x: n.x, y: n.y });
    }
    if (!was.moved) {
      // A click: select the page under the pointer, or clear the selection.
      selected = was.node;
    }
    invalidate();
  }

  function onLeave() {
    if (press) return;
    hovered = null;
    invalidate();
  }

  function onDouble(e: MouseEvent) {
    const p = local(e);
    const hit = nodeAt(p.x, p.y);
    if (hit !== null) void openPage(items[hit].id);
    else zoomAt(1.8, p.x, p.y);
  }

  function onWheel(e: WheelEvent) {
    e.preventDefault();
    const p = local(e);
    // Trackpad pinches arrive as ctrl+wheel with small deltas.
    const speed = e.ctrlKey ? 0.012 : 0.0016;
    const delta = e.deltaMode === 1 ? e.deltaY * 16 : e.deltaY;
    zoomAt(Math.exp(-delta * speed), p.x, p.y);
  }

  function onCanvasKey(e: KeyboardEvent) {
    const step = 60;
    const keys: Record<string, () => void> = {
      "+": () => zoomButton(1.4),
      "=": () => zoomButton(1.4),
      "-": () => zoomButton(1 / 1.4),
      "0": refit,
      ArrowLeft: () => flyTo({ ...cam, tx: cam.tx + step }, false),
      ArrowRight: () => flyTo({ ...cam, tx: cam.tx - step }, false),
      ArrowUp: () => flyTo({ ...cam, ty: cam.ty + step }, false),
      ArrowDown: () => flyTo({ ...cam, ty: cam.ty - step }, false),
      Enter: () => selected !== null && void openPage(items[selected].id),
      Escape: () => (selected = null),
    };
    const run = keys[e.key];
    if (!run || e.ctrlKey || e.metaKey || e.altKey) return;
    e.preventDefault();
    e.stopPropagation();
    userMoved = true;
    run();
    invalidate();
  }

  function onSearchKey(e: KeyboardEvent) {
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      if (matches.length === 0) return;
      const n = Math.min(matches.length, 8);
      activeMatch = (activeMatch + (e.key === "ArrowDown" ? 1 : n - 1)) % n;
    } else if (e.key === "Enter") {
      e.preventDefault();
      const i = matches[activeMatch];
      if (i === undefined) return;
      if (selected === i) void openPage(items[i].id);
      else focusNode(i);
      query = "";
    } else if (e.key === "Escape" && query) {
      e.preventDefault();
      e.stopPropagation();
      query = "";
    }
  }

  function toggleIsolate(g: number) {
    isolated = isolated === g ? null : g;
    selected = null;
    if (isolated !== null) fit(true, items.flatMap((it, i) => (it.group === g ? [i] : [])));
    invalidate();
  }

  async function setShowAll(next: boolean) {
    if (showAll === next) return;
    showAll = next;
    try {
      localStorage.setItem("herbarium.graph.all", showAll ? "1" : "0");
    } catch {
      /* the choice just won't persist */
    }
    userMoved = false;
    await load();
  }

  async function toggleAll() {
    await setShowAll(!showAll);
  }

  // Anything shown differently: redraw.
  $effect(() => {
    void matches;
    void selected;
    void isolated;
    void colorBy;
    invalidate();
  });
  $effect(() => {
    activeMatch = matches.length ? Math.min(activeMatch, Math.min(matches.length, 8) - 1) : 0;
  });
  $effect(() => {
    void app.theme;
    void app.appearance;
    // Wait for the theme's tokens to land on the page.
    requestAnimationFrame(() => readColors());
  });
  // Reload when a rescan found changes, and shortly after pages change here
  // (a burst of edits rebuilds the graph once).
  $effect(() => {
    void app.vaultRevision;
    void load();
  });
  $effect(() => {
    let timer: ReturnType<typeof setTimeout> | undefined;
    const off = onPageEvents(() => {
      clearTimeout(timer);
      timer = setTimeout(() => void load(), 600);
    });
    return () => {
      off();
      clearTimeout(timer);
    };
  });

  let observer: ResizeObserver | null = null;
  onMount(() => {
    observer = new ResizeObserver(() => resize());
    if (stage) observer.observe(stage);
  });

  onDestroy(() => {
    observer?.disconnect();
    if (raf) cancelAnimationFrame(raf);
    if (sim) for (const n of sim.nodes) remembered.set(n.id, { x: n.x, y: n.y });
  });
</script>

<div class="graph-shell">
  {#if error}
    <div class="empty-wrap">
      <div class="empty">
        <span class="empty-icon err-icon"><Icon name="info" size={20} /></span>
        <strong>{t("graph.title")}</strong>
        <span class="err-msg" role="alert">{error}</span>
      </div>
    </div>
  {:else if graph && graph.nodes.length === 0}
    <div class="empty-wrap">
      <div class="empty">
        <span class="empty-icon"><Icon name="share" size={22} /></span>
        <strong>{t("graph.emptyTitle")}</strong>
        <p class="empty-desc">{t("graph.emptyText")}</p>
        {#if !showAll}
          <button type="button" class="btn btn-subtle btn-sm" onclick={toggleAll}>
            {t("graph.showAll")}
          </button>
        {/if}
      </div>
    </div>
  {/if}

  <div class="stage" class:hidden={!graph || graph.nodes.length === 0 || !!error} bind:this={stage}>
    <!-- A pan-and-zoom surface driven by pointer and keys (arrows, +, -, 0,
         Enter, Escape): ARIA's "application" role, which Svelte lists as
         non-interactive. -->
    <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
    <div
      class="surface"
      class:dragging
      tabindex="0"
      role="application"
      aria-roledescription="graph"
      aria-label={graph ? t("graph.label", { pages: graph.nodes.length, links: linkCount }) : ""}
      onpointerdown={onDown}
      onpointermove={onMove}
      onpointerup={onUp}
      onpointercancel={onUp}
      onpointerleave={onLeave}
      ondblclick={onDouble}
      onwheel={onWheel}
      onkeydown={onCanvasKey}
    >
      <canvas bind:this={canvas} aria-hidden="true"></canvas>
    </div>

    {#if arranging}
      <p class="arranging" role="status"><span class="spinner" aria-hidden="true"></span>{t("graph.arranging")}</p>
    {/if}

    <!-- Floating Top-Left HUD Bar -->
    <div class="hud-top-left" class:beside={!!card}>
      <div class="hud-bar">
        <div class="search-wrap">
          <div class="search" role="combobox" aria-expanded={matches.length > 0} aria-haspopup="listbox" aria-controls="graph-matches">
            <Icon name="search" size={13} />
            <input
              bind:value={query}
              type="search"
              placeholder={t("graph.searchPlaceholder")}
              aria-label={t("graph.search")}
              aria-autocomplete="list"
              aria-activedescendant={matches.length ? `graph-match-${activeMatch}` : undefined}
              spellcheck="false"
              onkeydown={onSearchKey}
            />
            {#if query}
              <button
                type="button"
                class="search-clear"
                aria-label={t("common.close")}
                onclick={() => (query = "")}
              >
                <Icon name="x" size={11} />
              </button>
            {/if}
          </div>

          {#if query.trim()}
            <ul class="matches card" id="graph-matches" role="listbox" aria-label={t("graph.search")}>
              {#each matches.slice(0, 8) as i, n (i)}
                <li
                  id={`graph-match-${n}`}
                  role="option"
                  aria-selected={n === activeMatch}
                  class:active={n === activeMatch}
                >
                  <button type="button" tabindex="-1" onmousedown={(e) => e.preventDefault()} onclick={() => { focusNode(i); query = ""; }}>
                    <span class="dot" style={`background:${groups[items[i].group]?.css}`}></span>
                    <span class="title ellipsis">{items[i].title}</span>
                    <span class="meta mono-num">{t("graph.degree", { count: items[i].near.length })}</span>
                  </button>
                </li>
              {:else}
                <li class="none">{t("graph.noMatch")}</li>
              {/each}
            </ul>
          {/if}
        </div>

        <span class="hud-sep" aria-hidden="true"></span>

        <div class="seg hud-seg" role="group" aria-label={t("graph.colorBy")}>
          <button
            type="button"
            class="seg-btn"
            class:active={colorBy === "vitality"}
            aria-pressed={colorBy === "vitality"}
            onclick={() => setColorBy("vitality")}
          >
            {t("graph.byVitality")}
          </button>
          <button
            type="button"
            class="seg-btn"
            class:active={colorBy === "folder"}
            aria-pressed={colorBy === "folder"}
            onclick={() => setColorBy("folder")}
          >
            {t("graph.byFolder")}
          </button>
        </div>

        <span class="hud-sep" aria-hidden="true"></span>

        <button
          type="button"
          class="hud-toggle"
          class:active={showAll}
          aria-pressed={showAll}
          onclick={toggleAll}
          title={t("graph.showAll")}
        >
          <span class="toggle-dot" aria-hidden="true"></span>
          <span>{t("graph.showAll")}</span>
        </button>
      </div>

      {#if colorBy === "vitality" && items.length > 0}
        <ul class="vkey" aria-label={t("graph.vitalityLegend")}>
          {#each LEVELS as level, n (level)}
            {#if levelCounts[n] > 0}
              <li>
                <span class="dot" style={`background:var(${LEVEL_TOKENS[n]})`}></span>
                <span>{t(`graph.level.${level}`)}</span>
                <span class="count mono-num">{levelCounts[n]}</span>
              </li>
            {/if}
          {/each}
        </ul>
      {/if}
    </div>

    <!-- Bottom-Left Folder Island Filter Bar -->
    {#if groups.length > 1}
      <ul class="legend" class:beside={!!card} aria-label={t("graph.legend")}>
        {#each groups as g, i (g.key)}
          {#if !g.other}
            <li>
              <button
                type="button"
                class:on={isolated === i}
                class:off={isolated !== null && isolated !== i}
                aria-pressed={isolated === i}
                title={t("graph.isolate", { folder: g.label })}
                onclick={() => toggleIsolate(i)}
              >
                <span class="dot" class:hollow={colorBy === "vitality"} style={`background:${g.css}`}></span>
                <span>{g.label}</span>
                <span class="count mono-num">{g.count}</span>
              </button>
            </li>
          {/if}
        {/each}
        {#if groups.some((g) => g.other)}
          <li class="other">
            <span class="dot" style="background:var(--series-other)"></span>
            {t("graph.other", { count: groups.filter((g) => g.other).length })}
          </li>
        {/if}
      </ul>
    {/if}

    <!-- Floating Bottom-Right Controls & Telemetry Dock -->
    <div class="controls-dock" class:beside={!!card}>
      {#if graph}
        <div class="telemetry mono-num" title={t("graph.hint")}>
          <span>{summary}</span>
          <span class="telemetry-sep" aria-hidden="true">·</span>
          <span class="zoom-readout">{zoomPct}%</span>
        </div>
        <span class="hud-sep" aria-hidden="true"></span>
      {/if}
      <div class="zoom-btns">
        <button class="btn btn-icon btn-ghost btn-sm" onclick={() => zoomButton(1 / 1.4)} aria-label={t("graph.zoomOut")} title={t("graph.zoomOut")}>
          <Icon name="minus" size={14} />
        </button>
        <button class="btn btn-icon btn-ghost btn-sm" onclick={refit} aria-label={t("graph.fit")} title={t("graph.fit")}>
          <Icon name="corners-out" size={14} />
        </button>
        <button class="btn btn-icon btn-ghost btn-sm" onclick={() => zoomButton(1.4)} aria-label={t("graph.zoomIn")} title={t("graph.zoomIn")}>
          <Icon name="plus" size={14} />
        </button>
      </div>
    </div>

    <!-- Contextual Node Inspector Panel -->
    {#if card}
      <aside class="inspector-panel" aria-label={card.title}>
        <header class="insp-head">
          <span class="dot big" style={`background:${card.group?.css}`}></span>
          <div class="who">
            <strong class="display">{card.title}</strong>
            <div class="who-chips">
              <span class="chip chip-muted">
                <Icon name="folder" size={10} />
                <span class="ellipsis">{card.group?.label}</span>
              </span>
              <span class="vitality-pill">
                <VitalityLeaf meta={card.meta} size={13} />
              </span>
            </div>
          </div>
          <button class="btn btn-icon btn-ghost btn-sm" onclick={() => (selected = null)} aria-label={t("graph.closeCard")}>
            <Icon name="x" size={14} />
          </button>
        </header>

        {#if card.tags.length > 0}
          <div class="insp-tags">
            {#each card.tags.slice(0, 6) as tag (tag)}
              <span class="chip"><Icon name="hash" size={10} />{tag}</span>
            {/each}
          </div>
        {/if}

        <div class="degree-strip">
          <div class="degree-cell">
            <span class="degree-val mono-num">{card.out.length}</span>
            <span class="degree-lbl">{t("graph.linksTo")}</span>
          </div>
          <div class="degree-cell">
            <span class="degree-val mono-num">{card.in.length}</span>
            <span class="degree-lbl">{t("graph.linkedFrom")}</span>
          </div>
        </div>

        <div class="lists">
          {#if card.near.length === 0}
            <p class="muted small empty-links">{t("graph.noLinks")}</p>
          {/if}
          {#each [{ label: t("graph.linksTo"), list: card.out }, { label: t("graph.linkedFrom"), list: card.in }] as part (part.label)}
            {#if part.list.length}
              <p class="list-heading">{part.label}</p>
              <ul>
                {#each part.list as n (n.index)}
                  <li>
                    <button type="button" onclick={() => focusNode(n.index)} title={n.title}>
                      <span class="dot" style={`background:${n.color}`}></span>
                      <span class="ellipsis">{n.title}</span>
                      <span class="jump-ico"><Icon name="chevron-right" size={11} /></span>
                    </button>
                  </li>
                {/each}
              </ul>
            {/if}
          {/each}
        </div>

        <div class="insp-foot">
          <button class="btn btn-primary open" onclick={() => void openPage(card.id)}>
            <Icon name="external-link" size={13} />
            {t("graph.open")}
          </button>
        </div>
      </aside>
    {/if}

    {#if hovered !== null && hovered !== selected && items[hovered] && !dragging}
      <div class="tip" style={`left:${tip.x}px;top:${tip.y}px`} role="tooltip">
        <strong>{items[hovered].title}</strong>
        <span class="mono-num">{groups[items[hovered].group]?.label} · {t("graph.degree", { count: items[hovered].near.length })}</span>
      </div>
    {/if}
  </div>
</div>

<style>
  .graph-shell {
    /* Restrained Swiss categorical slots + neutral graphite edges. */
    --series-1: var(--c-sky);
    --series-2: var(--c-clay);
    --series-3: var(--c-teal);
    --series-other: #8e8e98;
    --graph-edge: rgba(17, 17, 19, 0.14);
    height: 100%;
    width: 100%;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    background: var(--bg);
  }
  :global(:root[data-theme="dark"]) .graph-shell {
    --series-1: var(--c-sky);
    --series-2: var(--c-clay);
    --series-3: var(--c-teal);
    --series-other: #686872;
    --graph-edge: rgba(255, 255, 255, 0.12);
  }

  .empty-wrap {
    flex: 1;
    display: grid;
    place-items: center;
    padding: 32px;
  }
  .empty-desc {
    max-width: 440px;
    line-height: 1.55;
    color: var(--muted);
  }
  .err-icon {
    color: var(--danger);
    border-color: var(--danger-border);
    background: var(--danger-soft);
  }
  .err-msg {
    color: var(--danger);
    max-width: 440px;
  }

  .stage {
    position: relative;
    flex: 1;
    min-height: 0;
    background: var(--bg);
    overflow: hidden;
  }
  .stage.hidden {
    display: none;
  }
  .surface {
    position: absolute;
    inset: 0;
    cursor: grab;
    touch-action: none;
    outline: none;
  }
  .surface.dragging {
    cursor: grabbing;
  }
  canvas {
    display: block;
  }
  .surface:focus-visible {
    box-shadow: inset 0 0 0 1.5px var(--accent);
  }

  /* ---- Whisper-Quiet Floating Top-Left HUD Bar ---- */
  .hud-top-left {
    position: absolute;
    top: 14px;
    left: 14px;
    z-index: 4;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 8px;
    max-width: calc(100% - 28px);
  }
  .hud-top-left.beside {
    max-width: calc(100% - 340px);
  }
  .hud-bar {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
    padding: 4px 6px;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow-sm);
  }
  .hud-sep {
    width: 1px;
    height: 16px;
    background: var(--border);
    flex: none;
  }

  .search-wrap {
    position: relative;
    width: 204px;
    max-width: 100%;
  }
  .search {
    display: flex;
    align-items: center;
    gap: 6px;
    height: 26px;
    padding: 0 7px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--bg);
    color: var(--muted);
    transition: border-color var(--t-fast) var(--ease-out);
  }
  .search:focus-within {
    border-color: var(--accent);
    color: var(--text);
  }
  .search input {
    flex: 1;
    min-width: 0;
    min-height: 0;
    height: 100%;
    padding: 0;
    border: 0;
    outline: none;
    box-shadow: none;
    background: transparent;
    color: var(--text);
    font: inherit;
    font-size: var(--fs-xs);
  }
  .search input:focus {
    background: transparent;
    box-shadow: none;
  }
  .search-clear {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 18px;
    height: 18px;
    border-radius: var(--radius-xs);
    color: var(--muted);
  }
  .search-clear:hover {
    background: var(--surface-hover);
    color: var(--text);
  }
  .matches {
    position: absolute;
    top: calc(100% + 6px);
    left: 0;
    width: min(300px, calc(100vw - 40px));
    list-style: none;
    margin: 0;
    padding: 4px;
    max-height: 290px;
    overflow: auto;
    background: var(--surface);
    border-color: var(--border-strong);
    box-shadow: var(--shadow);
    z-index: 10;
  }
  .matches li.none {
    padding: 8px 10px;
    color: var(--muted);
    font-size: var(--fs-xs);
  }
  .matches button,
  .lists button {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    padding: 6px 8px;
    border: 0;
    border-radius: var(--radius-xs);
    background: transparent;
    color: var(--text-soft);
    font: inherit;
    font-size: var(--fs-xs);
    text-align: left;
    cursor: pointer;
    transition: background var(--t-instant) var(--ease-out), color var(--t-instant) var(--ease-out);
  }
  .matches li.active button,
  .matches button:hover,
  .lists button:hover {
    background: var(--surface-hover);
    color: var(--text);
  }
  .matches .title {
    flex: 1;
    min-width: 0;
  }
  .matches .meta {
    color: var(--muted);
    font-size: var(--fs-2xs);
    white-space: nowrap;
  }

  .hud-seg {
    min-height: 26px;
  }
  .hud-seg .seg-btn {
    height: 20px;
    padding: 0 8px;
    font-size: var(--fs-xs);
  }

  .hud-toggle {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 26px;
    padding: 0 8px;
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-soft);
    font-size: var(--fs-xs);
    font-weight: 500;
    white-space: nowrap;
    cursor: pointer;
    transition:
      background var(--t-fast) var(--ease-out),
      border-color var(--t-fast) var(--ease-out),
      color var(--t-fast) var(--ease-out);
  }
  .hud-toggle:hover {
    background: var(--surface-hover);
    color: var(--text);
  }
  .hud-toggle.active {
    background: var(--surface-active);
    border-color: var(--border);
    color: var(--text);
  }
  .toggle-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    border: 1.5px solid var(--muted);
    transition: background var(--t-fast) var(--ease-out), border-color var(--t-fast) var(--ease-out);
  }
  .hud-toggle.active .toggle-dot {
    background: var(--accent);
    border-color: var(--accent);
  }

  /* ---- Vitality Legend Strip ---- */
  .vkey {
    margin: 0;
    padding: 4px 10px;
    list-style: none;
    display: flex;
    flex-wrap: wrap;
    gap: 6px 12px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--surface);
    font-size: var(--fs-2xs);
    color: var(--text-soft);
    animation: vkey-in var(--t-fast) var(--ease-out) backwards;
  }
  .vkey li {
    display: flex;
    align-items: center;
    gap: 5px;
  }
  .vkey .count {
    color: var(--muted);
  }
  @keyframes vkey-in {
    from {
      opacity: 0;
      transform: translateY(-3px);
    }
  }

  /* ---- Bottom-Left Folder Island Filter Bar ---- */
  .legend {
    position: absolute;
    left: 14px;
    bottom: 14px;
    z-index: 3;
    max-width: calc(100% - 340px);
    list-style: none;
    margin: 0;
    padding: 3px;
    display: flex;
    flex-wrap: wrap;
    gap: 2px;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow-sm);
    font-size: var(--fs-xs);
  }
  .legend.beside {
    max-width: calc(100% - 650px);
  }
  .legend button,
  .legend .other {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 3px 8px;
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-soft);
    font: inherit;
    font-size: var(--fs-xs);
  }
  .legend button {
    cursor: pointer;
    transition: background var(--t-fast) var(--ease-out), color var(--t-fast) var(--ease-out), opacity var(--t-fast) var(--ease-out);
  }
  .legend button:hover {
    background: var(--surface-hover);
    color: var(--text);
  }
  .legend button.on {
    background: var(--surface-active);
    border-color: var(--border);
    color: var(--text);
    font-weight: 500;
  }
  .legend button.off {
    opacity: 0.42;
  }
  .legend .count {
    color: var(--muted);
    font-size: var(--fs-2xs);
  }
  .legend .other {
    color: var(--muted);
  }
  .dot {
    flex: none;
    width: 7px;
    height: 7px;
    border-radius: 50%;
  }
  .dot.big {
    width: 9px;
    height: 9px;
    margin-top: 6px;
  }
  .dot.hollow {
    background: transparent !important;
    box-shadow: inset 0 0 0 1.5px var(--muted);
  }

  /* ---- Floating Bottom-Right Controls & Telemetry Dock ---- */
  .controls-dock {
    position: absolute;
    right: 14px;
    bottom: 14px;
    z-index: 3;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 3px 5px 3px 11px;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow-sm);
    transition: right var(--t-med) var(--ease-out);
  }
  .controls-dock.beside {
    right: 326px;
  }
  .telemetry {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: var(--fs-2xs);
    color: var(--muted);
    white-space: nowrap;
  }
  .telemetry-sep {
    opacity: 0.5;
  }
  .zoom-readout {
    color: var(--text);
    font-weight: 500;
    min-width: 34px;
    text-align: right;
  }
  .zoom-btns {
    display: flex;
    align-items: center;
    gap: 2px;
  }

  /* ---- Flat Hairline-Structured Contextual Node Inspector ---- */
  .inspector-panel {
    position: absolute;
    top: 0;
    right: 0;
    bottom: 0;
    z-index: 5;
    width: min(312px, 100%);
    display: flex;
    flex-direction: column;
    border-left: 1px solid var(--border);
    background: var(--bg);
    animation: slide-in var(--t-fast) var(--ease-out);
  }
  @keyframes slide-in {
    from {
      opacity: 0;
      transform: translateX(8px);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .inspector-panel {
      animation: none;
    }
  }
  .insp-head {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    padding: 16px 16px 14px;
    border-bottom: 1px solid var(--border);
  }
  .who {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .who strong {
    font-size: var(--fs-md);
    line-height: 1.25;
    overflow-wrap: anywhere;
  }
  .who-chips {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }
  .who-chips .chip {
    max-width: 170px;
    font-size: var(--fs-2xs);
  }
  .vitality-pill {
    display: inline-flex;
    align-items: center;
  }
  .insp-tags {
    display: flex;
    flex-wrap: wrap;
    gap: 5px;
    padding: 10px 16px;
    border-bottom: 1px solid var(--border);
  }
  .degree-strip {
    display: grid;
    grid-template-columns: 1fr 1fr;
    border-bottom: 1px solid var(--border);
  }
  .degree-cell {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 10px 16px;
  }
  .degree-cell + .degree-cell {
    border-left: 1px solid var(--border);
  }
  .degree-val {
    font-size: var(--fs-lg);
    font-weight: 560;
    color: var(--text);
    line-height: 1.2;
  }
  .degree-lbl {
    font-size: var(--fs-2xs);
    color: var(--muted);
  }

  .lists {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 10px 8px;
  }
  .list-heading {
    margin: 10px 0 4px 8px;
    font-size: var(--fs-2xs);
    font-weight: 500;
    color: var(--muted);
  }
  .list-heading:first-child {
    margin-top: 2px;
  }
  .lists ul {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 1px;
  }
  .lists button .ellipsis {
    flex: 1;
    min-width: 0;
  }
  .jump-ico {
    flex: none;
    color: var(--muted);
    opacity: 0;
    transition: opacity var(--t-instant) var(--ease-out);
  }
  .lists button:hover .jump-ico {
    opacity: 1;
    color: var(--text);
  }
  .empty-links {
    padding: 10px 8px;
  }
  .small {
    font-size: var(--fs-xs);
  }
  .insp-foot {
    padding: 12px 16px;
    border-top: 1px solid var(--border);
  }
  .open {
    width: 100%;
    justify-content: center;
  }

  /* ---- Hover Tooltip ---- */
  .tip {
    position: absolute;
    z-index: 6;
    display: flex;
    flex-direction: column;
    gap: 2px;
    max-width: 260px;
    padding: 6px 9px;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-sm);
    background: var(--surface);
    box-shadow: var(--shadow);
    font-size: var(--fs-xs);
    pointer-events: none;
  }
  .tip strong {
    font-weight: 560;
    color: var(--text);
  }
  .tip span {
    color: var(--muted);
    font-size: var(--fs-2xs);
  }
  .arranging {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    margin: 0;
    color: var(--muted);
    font-size: var(--fs-sm);
    pointer-events: none;
  }

  @media (max-width: 780px) {
    .hud-top-left.beside,
    .legend.beside {
      max-width: calc(100% - 28px);
    }
    .controls-dock.beside {
      right: 14px;
    }
    .telemetry {
      display: none;
    }
  }
</style>
