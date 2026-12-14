<script lang="ts">
  import { onMount } from "svelte";
  import type { ActivityEvent, GraphSnapshot } from "../lib/types";
  import { channelColor, entityColor } from "../lib/format";
  import { resolveColor, rgbTriplet, themeState } from "../lib/theme.svelte";

  // Canvas colours come from the active theme's CSS variables.
  // The cache is cleared whenever the theme changes (effect below).
  const paletteCache = new Map<string, string>();
  const col = (value: string) => resolveColor(value, paletteCache);
  const rgb = (name: string, alpha: number) =>
    `rgb(${rgbTriplet(name, paletteCache)} / ${alpha})`;

  export type Selection = { kind: "entity" | "memory"; id: number } | null;

  interface Props {
    snapshot: GraphSnapshot | null;
    namespaces: Set<string> | null; // null = all
    channels: Set<string> | null;
    selected: Selection;
    /** Latest Live Neural Pulse event from the SSE stream. */
    pulse: { event: ActivityEvent; nonce: number } | null;
    eventsLive: boolean;
    onSelect: (sel: Selection) => void;
  }
  let { snapshot, namespaces, channels, selected, pulse, eventsLive, onSelect }: Props =
    $props();

  interface SimNode {
    key: string;
    kind: "entity" | "memory";
    id: number;
    label: string;
    sub: string;
    ns: string;
    color: string;
    r: number;
    x: number;
    y: number;
    vx: number;
    vy: number;
    fixed: boolean;
  }
  interface SimLink {
    a: SimNode;
    b: SimNode;
    kind: "relation" | "memory";
    relationId?: number;
    label?: string;
    /** Quadratic control-point offset in screen pixels. Parallel and
     * nearby relations fan out instead of sharing one straight line. */
    curve: number;
  }

  let canvas: HTMLCanvasElement;
  let wrap: HTMLDivElement;
  let nodes: SimNode[] = [];
  let links: SimLink[] = [];
  let byKey = new Map<string, SimNode>();
  let neighbors = new Map<string, Set<string>>();

  let view = { x: 0, y: 0, k: 1 };
  let alpha = 0;
  let entrance = 0; // 0..1 fade-in, once
  let hovered: SimNode | null = null;
  let dragNode: SimNode | null = null;
  let panning: { sx: number; sy: number; vx: number; vy: number } | null = null;
  let downAt: { x: number; y: number; node: SimNode | null } | null = null;
  let raf = 0;
  let width = 800;
  let height = 600;
  const reduced =
    typeof matchMedia !== "undefined" &&
    matchMedia("(prefers-reduced-motion: reduce)").matches;

  function buildGraph() {
    if (!snapshot) {
      nodes = [];
      links = [];
      return;
    }
    const prev = byKey;
    const nextNodes: SimNode[] = [];
    const nextByKey = new Map<string, SimNode>();

    const visibleMemories = snapshot.memories.filter(
      (m) =>
        (!namespaces || namespaces.has(m.namespace)) &&
        (!channels || (m.channel && channels.has(m.channel))),
    );
    const visibleMemoryIds = new Set(visibleMemories.map((m) => m.id));

    let entityIndex = 0;
    for (const node of snapshot.nodes) {
      if (namespaces && !namespaces.has(node.namespace)) continue;
      const linkedVisible = node.memory_ids.filter((id) =>
        visibleMemoryIds.has(id),
      );
      if (channels && linkedVisible.length === 0) continue;
      const key = `e${node.id}`;
      const old = prev.get(key);
      // Golden-angle spiral: hundreds of entities start spread over
      // the canvas instead of piling onto one small ellipse.
      const angle = entityIndex * 2.399963;
      const radius = 25 * Math.sqrt(entityIndex + 1);
      entityIndex++;
      const sim: SimNode = {
        key,
        kind: "entity",
        id: node.id,
        label: node.name,
        sub: node.type,
        ns: node.namespace,
        color: entityColor(node.type),
        r: Math.min(19, 8 + Math.sqrt(node.memory_count) * 3.4),
        x: old?.x ?? Math.cos(angle) * radius * 1.25,
        y: old?.y ?? Math.sin(angle) * radius * 0.85,
        vx: old?.vx ?? 0,
        vy: old?.vy ?? 0,
        fixed: false,
      };
      nextNodes.push(sim);
      nextByKey.set(key, sim);
    }

    for (const memory of visibleMemories) {
      const key = `m${memory.id}`;
      const old = prev.get(key);
      const angle = (memory.id * 97.3 * Math.PI) / 180;
      const sim: SimNode = {
        key,
        kind: "memory",
        id: memory.id,
        label: memory.content.slice(0, 42),
        sub: memory.namespace,
        ns: memory.namespace,
        color: channelColor(memory.channel),
        r: 4.6,
        x: old?.x ?? Math.cos(angle) * 280,
        y: old?.y ?? Math.sin(angle) * 210,
        vx: old?.vx ?? 0,
        vy: old?.vy ?? 0,
        fixed: false,
      };
      nextNodes.push(sim);
      nextByKey.set(key, sim);
    }

    const nextLinks: SimLink[] = [];
    const pairCounts = new Map<string, number>();
    for (const rel of snapshot.relations) {
      const a = nextByKey.get(`e${rel.source_entity}`);
      const b = nextByKey.get(`e${rel.target_entity}`);
      if (!a || !b) continue;
      const pairKey = [rel.source_entity, rel.target_entity].sort((x, y) => x - y).join(":");
      const pairIndex = pairCounts.get(pairKey) ?? 0;
      pairCounts.set(pairKey, pairIndex + 1);
      // Deterministic fan-out: the first edge already bends, parallel
      // edges alternate sides and bend farther. This keeps relation
      // labels apart around dense hubs such as Hermes-Commander.
      const direction = (rel.id + pairIndex) % 2 === 0 ? 1 : -1;
      const curve = direction * (24 + pairIndex * 22 + (rel.id % 3) * 5);
      nextLinks.push({ a, b, kind: "relation", label: rel.relation_type, curve, relationId: rel.id });
    }
    for (const node of snapshot.nodes) {
      const entity = nextByKey.get(`e${node.id}`);
      if (!entity) continue;
      for (const mid of node.memory_ids) {
        const memory = nextByKey.get(`m${mid}`);
        if (memory) {
          const direction = (node.id + mid) % 2 === 0 ? 1 : -1;
          nextLinks.push({ a: entity, b: memory, kind: "memory", curve: direction * 7 });
        }
      }
    }

    nodes = nextNodes;
    links = nextLinks;
    byKey = nextByKey;
    neighbors = new Map();
    for (const link of links) {
      if (!neighbors.has(link.a.key)) neighbors.set(link.a.key, new Set());
      if (!neighbors.has(link.b.key)) neighbors.set(link.b.key, new Set());
      neighbors.get(link.a.key)!.add(link.b.key);
      neighbors.get(link.b.key)!.add(link.a.key);
    }
    alpha = Math.max(alpha, 0.55);
    if (!fittedOnce && nodes.length > 0) {
      // First paint: pre-settle synchronously, then frame the whole
      // graph so the canvas opens composed, not half-empty. Dense
      // graphs need more iterations to spread out.
      const settle = nodes.length > 120 ? 520 : 220;
      for (let i = 0; i < settle; i++) tick();
      fittedOnce = true;
      fitView();
    }
    if (reduced) {
      for (let i = 0; i < 260; i++) tick();
      alpha = 0;
    }
    draw();
  }

  function tick() {
    const n = nodes.length;
    if (n === 0) return;
    // Dense graphs (hundreds of unlinked entities) need stronger,
    // longer-range repulsion and weaker centre gravity to fill the
    // canvas instead of collapsing into a label soup.
    const density = Math.min(2.0, Math.max(1, n / 95));
    const cutoff = 420 * Math.sqrt(density);
    // Repulsion (O(n²) is fine at dashboard scale, cutoff keeps it cheap).
    for (let i = 0; i < n; i++) {
      const a = nodes[i];
      for (let j = i + 1; j < n; j++) {
        const b = nodes[j];
        let dx = a.x - b.x;
        let dy = a.y - b.y;
        let d2 = dx * dx + dy * dy;
        if (d2 > cutoff * cutoff) continue;
        if (d2 < 1) {
          dx = (Math.random() - 0.5) * 2;
          dy = (Math.random() - 0.5) * 2;
          d2 = 1;
        }
        const d = Math.sqrt(d2);
        // Stronger global repulsion plus a near-field push: dense
        // hubs spread enough for curved edges and relation labels.
        const nearField = d < 165 ? (165 - d) * 0.02 * alpha : 0;
        const force = (8200 * density * alpha) / d2 + nearField;
        const fx = (dx / d) * force;
        const fy = (dy / d) * force;
        a.vx += fx;
        a.vy += fy;
        b.vx -= fx;
        b.vy -= fy;
      }
    }
    // Springs.
    for (const link of links) {
      const rest = link.kind === "relation" ? 168 : 94;
      const dx = link.b.x - link.a.x;
      const dy = link.b.y - link.a.y;
      const d = Math.max(1, Math.hypot(dx, dy));
      const force = ((d - rest) / d) * 0.028 * alpha * 8;
      link.a.vx += dx * force * 0.5;
      link.a.vy += dy * force * 0.5;
      link.b.vx -= dx * force * 0.5;
      link.b.vy -= dy * force * 0.5;
    }
    // Centre gravity + integrate. Gravity eases off as the graph
    // grows so large unlinked sets can use the full canvas.
    const gravity = 0.0011 / density;
    for (const node of nodes) {
      node.vx += -node.x * gravity * alpha * 8;
      node.vy += -node.y * gravity * alpha * 8;
      if (!node.fixed) {
        node.x += node.vx;
        node.y += node.vy;
      }
      node.vx *= 0.82;
      node.vy *= 0.82;
    }
    alpha *= 0.985;
    if (alpha < 0.004) alpha = 0;
  }

  function toScreen(node: SimNode) {
    return {
      x: width / 2 + view.x + node.x * view.k,
      y: height / 2 + view.y + node.y * view.k,
    };
  }
  function toWorld(sx: number, sy: number) {
    return {
      x: (sx - width / 2 - view.x) / view.k,
      y: (sy - height / 2 - view.y) / view.k,
    };
  }

  interface RelationLabel {
    text: string;
    x: number;
    y: number;
    width: number;
    height: number;
  }

  function edgeGeometry(link: SimLink) {
    const a = toScreen(link.a);
    const b = toScreen(link.b);
    const dx = b.x - a.x;
    const dy = b.y - a.y;
    const length = Math.max(1, Math.hypot(dx, dy));
    const normal = { x: -dy / length, y: dx / length };
    const curve = link.curve * Math.min(1.2, Math.max(0.55, view.k));
    const control = {
      x: (a.x + b.x) / 2 + normal.x * curve,
      y: (a.y + b.y) / 2 + normal.y * curve,
    };
    // Point on the quadratic curve at t=0.5, nudged farther along the
    // same normal so the label sits beside, not on, the stroke.
    const labelPoint = {
      x: 0.25 * a.x + 0.5 * control.x + 0.25 * b.x + normal.x * Math.sign(curve || 1) * 9,
      y: 0.25 * a.y + 0.5 * control.y + 0.25 * b.y + normal.y * Math.sign(curve || 1) * 9,
    };
    return { a, b, control, labelPoint };
  }

  function separateLabels(labels: RelationLabel[]) {
    // Small deterministic rectangle relaxation. Relation labels are
    // few (only the focused neighbourhood), so this stays cheap and
    // guarantees visible pills do not sit on top of one another.
    for (let iteration = 0; iteration < 90; iteration++) {
      let moved = false;
      for (let i = 0; i < labels.length; i++) {
        for (let j = i + 1; j < labels.length; j++) {
          const a = labels[i];
          const b = labels[j];
          const overlapX = (a.width + b.width) / 2 + 7 - Math.abs(a.x - b.x);
          const overlapY = (a.height + b.height) / 2 + 5 - Math.abs(a.y - b.y);
          if (overlapX <= 0 || overlapY <= 0) continue;
          moved = true;
          if (overlapY <= overlapX) {
            const push = overlapY / 2 + 0.5;
            const direction = a.y <= b.y ? -1 : 1;
            a.y += direction * push;
            b.y -= direction * push;
          } else {
            const push = overlapX / 2 + 0.5;
            const direction = a.x <= b.x ? -1 : 1;
            a.x += direction * push;
            b.x -= direction * push;
          }
        }
      }
      for (const label of labels) {
        label.x = Math.min(width - label.width / 2 - 6, Math.max(label.width / 2 + 6, label.x));
        label.y = Math.min(height - 16, Math.max(16, label.y));
      }
      if (!moved) break;
    }
  }


  // ---- Live Neural Pulse ------------------------------------------
  // Electric particles travel the curved edges Hermes just used:
  // cyan = recall (search/graph/resume), emerald = write/checkpoint.
  const PULSE_COLORS = {
    recall: "var(--color-pulse-recall)",
    write: "var(--color-pulse-write)",
    checkpoint: "var(--color-pulse-write)",
  };
  interface Particle {
    link: SimLink;
    reverse: boolean;
    born: number;
    travel: number;
    color: string;
  }
  interface Emitter {
    link: SimLink;
    reverse: boolean;
    color: string;
    until: number;
    nextAt: number;
  }
  let particles: Particle[] = [];
  let emitters: Emitter[] = [];
  let glows = new Map<string, { color: string; until: number; born: number }>();
  const MAX_PARTICLES = 260;

  function spawnPulse(event: ActivityEvent) {
    if (nodes.length === 0) return;
    const color = col(PULSE_COLORS[event.activity]);
    const entityKeys = new Set(event.entity_ids.map((id) => `e${id}`));
    const memoryKeys = new Set(event.memory_ids.map((id) => `m${id}`));
    const relationIds = new Set(event.relation_ids);
    const now = performance.now();

    let chosen: { link: SimLink; reverse: boolean }[] = [];
    for (const link of links) {
      if (link.kind === "relation") {
        const hit =
          (link.relationId !== undefined && relationIds.has(link.relationId)) ||
          entityKeys.has(link.a.key) ||
          entityKeys.has(link.b.key);
        if (hit) {
          // Flow toward the active entity (b if it is the target).
          chosen.push({ link, reverse: entityKeys.has(link.a.key) && !entityKeys.has(link.b.key) });
        }
      } else if (memoryKeys.has(link.b.key) || entityKeys.has(link.a.key)) {
        // Memory satellite link: write flows entity -> memory,
        // recall flows memory -> entity (Hermes remembering).
        chosen.push({ link, reverse: event.activity === "recall" });
      }
    }
    // Checkpoint/consolidate carry no ids: pulse the namespace.
    if (chosen.length === 0 && event.namespace) {
      const nsKeys = new Set(
        nodes.filter((n) => n.ns === event.namespace).map((n) => n.key),
      );
      for (const link of links) {
        if (nsKeys.has(link.a.key) || nsKeys.has(link.b.key)) {
          chosen.push({ link, reverse: false });
        }
      }
      for (const key of nsKeys) glows.set(key, { color, born: now, until: now + 2400 });
    }
    // Prefer explicitly named relations, cap the fan-out.
    chosen.sort((x, y) => {
      const xr = x.link.relationId !== undefined && relationIds.has(x.link.relationId) ? 0 : 1;
      const yr = y.link.relationId !== undefined && relationIds.has(y.link.relationId) ? 0 : 1;
      return xr - yr;
    });
    chosen = chosen.slice(0, 26);

    for (const key of [...entityKeys, ...memoryKeys]) {
      if (byKey.has(key)) glows.set(key, { color, born: now, until: now + 2600 });
    }
    if (reduced) {
      draw();
      return;
    }
    for (const { link, reverse } of chosen) {
      emitters.push({ link, reverse, color, until: now + 980, nextAt: now });
      glows.set(link.a.key, { color, born: now, until: now + 2200 });
      glows.set(link.b.key, { color, born: now, until: now + 2200 });
    }
  }

  let simulateFlip = false;
  function simulatePulse() {
    if (nodes.length === 0) return;
    // Hub entity with the most neighbours, like a real recall/write.
    let hub: SimNode | null = null;
    let best = -1;
    for (const node of nodes) {
      if (node.kind !== "entity") continue;
      const degree = neighbors.get(node.key)?.size ?? 0;
      if (degree > best) {
        best = degree;
        hub = node;
      }
    }
    if (!hub) return;
    simulateFlip = !simulateFlip;
    spawnPulse({
      activity: simulateFlip ? "recall" : "write",
      tool: "simulate",
      channel: "dashboard",
      session_id: null,
      model: null,
      namespace: hub.ns,
      entity_ids: [hub.id],
      memory_ids: [],
      relation_ids: [],
      timestamp: Math.floor(Date.now() / 1000),
    });
  }

  function quadPoint(
    a: { x: number; y: number },
    control: { x: number; y: number },
    b: { x: number; y: number },
    t: number,
  ) {
    const u = 1 - t;
    return {
      x: u * u * a.x + 2 * u * t * control.x + t * t * b.x,
      y: u * u * a.y + 2 * u * t * control.y + t * t * b.y,
    };
  }

  function drawPulses(ctx: CanvasRenderingContext2D, now: number) {
    // Spawn from live emitters (a stream, not a single dot).
    emitters = emitters.filter((e) => now < e.until);
    for (const emitter of emitters) {
      while (emitter.nextAt <= now && particles.length < MAX_PARTICLES) {
        particles.push({
          link: emitter.link,
          reverse: emitter.reverse,
          born: emitter.nextAt,
          travel: 820,
          color: emitter.color,
        });
        emitter.nextAt += 105;
      }
      if (emitter.nextAt <= now) emitter.nextAt = now + 105;
    }
    particles = particles.filter((pt) => now - pt.born < pt.travel);

    for (const pt of particles) {
      const { a, b, control } = edgeGeometry(pt.link);
      const from = pt.reverse ? b : a;
      const to = pt.reverse ? a : b;
      const t = Math.min(1, (now - pt.born) / pt.travel);
      // Bright head + fading electric trail along the curve.
      const steps = 7;
      for (let i = steps; i >= 0; i--) {
        const tt = t - i * 0.028;
        if (tt < 0) continue;
        const pos = quadPoint(from, control, to, tt);
        const fadeTrail = 1 - i / (steps + 1);
        ctx.beginPath();
        ctx.arc(pos.x, pos.y, i === 0 ? 2.6 : 1.7 * fadeTrail, 0, Math.PI * 2);
        ctx.fillStyle = pt.color;
        ctx.globalAlpha = (i === 0 ? 0.98 : 0.55 * fadeTrail);
        ctx.shadowColor = pt.color;
        ctx.shadowBlur = i === 0 ? 13 : 7;
        ctx.fill();
      }
      ctx.shadowBlur = 0;
      ctx.globalAlpha = 1;
    }

    // Pulse glow rings on active nodes.
    for (const [key, glow] of glows) {
      if (now > glow.until) {
        glows.delete(key);
        continue;
      }
      const node = byKey.get(key);
      if (!node) continue;
      const p = toScreen(node);
      const age = (now - glow.born) / 1000;
      const life = Math.max(0, (glow.until - now) / 2600);
      const ringR = node.r + 6 + (reduced ? 0 : (age % 0.9) * 16);
      ctx.beginPath();
      ctx.arc(p.x, p.y, ringR, 0, Math.PI * 2);
      ctx.strokeStyle = glow.color;
      ctx.globalAlpha = 0.75 * Math.min(1, life + 0.25);
      ctx.lineWidth = 1.6;
      ctx.shadowColor = glow.color;
      ctx.shadowBlur = 12;
      ctx.stroke();
      ctx.shadowBlur = 0;
      ctx.globalAlpha = 1;
    }
  }

  function pulsesActive() {
    const now = performance.now();
    return emitters.length > 0 || particles.length > 0 || [...glows.values()].some((g) => g.until > now);
  }

  function draw() {
    const ctx = canvas?.getContext("2d");
    if (!ctx) return;
    const dpr = Math.min(2, devicePixelRatio || 1);
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, width, height);

    // Precision-lab dot grid, panning with the world.
    ctx.fillStyle = rgb("--rgb-grid", 0.13);
    const step = 34 * view.k;
    if (step > 12) {
      const ox = (width / 2 + view.x) % step;
      const oy = (height / 2 + view.y) % step;
      for (let x = ox; x < width; x += step)
        for (let y = oy; y < height; y += step) ctx.fillRect(x, y, 1.2, 1.2);
    }

    const focus = hovered ?? (selected ? byKey.get(`${selected.kind === "entity" ? "e" : "m"}${selected.id}`) ?? null : null);
    const focusSet = focus
      ? new Set([focus.key, ...(neighbors.get(focus.key) ?? [])])
      : null;
    const fade = entrance;

    // Curved edges. Relation labels are collected and drawn after
    // nodes, with collision separation, so dense hubs stay readable.
    const relationLabels: RelationLabel[] = [];
    for (const link of links) {
      const { a, b, control, labelPoint } = edgeGeometry(link);
      const inFocus =
        !focusSet || (focusSet.has(link.a.key) && focusSet.has(link.b.key));
      const base = link.kind === "relation" ? 0.5 : 0.22;
      ctx.strokeStyle =
        link.kind === "relation"
          ? rgb("--rgb-edge", (inFocus ? base : 0.05) * fade)
          : rgb("--rgb-edge-soft", (inFocus ? base : 0.04) * fade);
      ctx.lineWidth = link.kind === "relation" ? 1.1 : 0.8;
      ctx.beginPath();
      ctx.moveTo(a.x, a.y);
      ctx.quadraticCurveTo(control.x, control.y, b.x, b.y);
      ctx.stroke();
      if (link.kind === "relation" && focus && inFocus && link.label) {
        ctx.font = "9.5px 'JetBrains Mono Variable', monospace";
        relationLabels.push({
          text: link.label,
          x: labelPoint.x,
          y: labelPoint.y,
          width: ctx.measureText(link.label).width + 14,
          height: 18,
        });
      }
    }

    // Label budget: with hundreds of nodes, labelling everything is
    // unreadable soup. Always label the focus neighbourhood; beyond
    // that, label the largest entities up to a budget that grows
    // with zoom and canvas area. Zooming in reveals more labels.
    const entityCount = nodes.reduce(
      (sum, node) => sum + (node.kind === "entity" ? 1 : 0),
      0,
    );
    const labelBudget =
      entityCount <= 60
        ? entityCount
        : Math.round(
            Math.min(entityCount, (26 + view.k * view.k * 90) * (width / 1280)),
          );
    const labelled = new Set<string>();
    if (labelBudget < entityCount) {
      const entities = nodes.filter((node) => node.kind === "entity");
      // Largest first, but stride-sample ties so labels spread
      // across the canvas instead of clustering on early ids.
      const stride = entities.length / labelBudget;
      for (let i = 0; i < labelBudget; i++) {
        labelled.add(entities[Math.floor(i * stride)].key);
      }
    } else {
      for (const node of nodes) if (node.kind === "entity") labelled.add(node.key);
    }
    if (focusSet) for (const key of focusSet) labelled.add(key);

    // Nodes.
    for (const node of nodes) {
      const p = toScreen(node);
      const inFocus = !focusSet || focusSet.has(node.key);
      const dim = inFocus ? 1 : 0.18;
      const r = node.r * Math.min(1.25, Math.max(0.72, view.k)) * (0.6 + 0.4 * fade);
      ctx.globalAlpha = dim * fade;
      if (node.kind === "entity") {
        // Halo for the focused / selected entity.
        if (focus?.key === node.key) {
          ctx.beginPath();
          ctx.arc(p.x, p.y, r + 7, 0, Math.PI * 2);
          ctx.strokeStyle = col(node.color);
          ctx.globalAlpha = 0.55 * fade;
          ctx.lineWidth = 1;
          ctx.stroke();
          ctx.globalAlpha = dim * fade;
        }
        ctx.beginPath();
        ctx.arc(p.x, p.y, r, 0, Math.PI * 2);
        ctx.fillStyle = col("var(--color-panel)");
        ctx.fill();
        ctx.strokeStyle = col(node.color);
        ctx.lineWidth = 1.6;
        ctx.stroke();
        ctx.beginPath();
        ctx.arc(p.x, p.y, Math.max(2.4, r * 0.34), 0, Math.PI * 2);
        ctx.fillStyle = col(node.color);
        ctx.fill();
        // Label under entity nodes (within the label budget, or in
        // the focus neighbourhood).
        if (labelled.has(node.key)) {
          ctx.font = "600 11px 'Space Grotesk Variable', sans-serif";
          ctx.textAlign = "center";
          ctx.fillStyle = col("var(--color-label)");
          ctx.shadowColor = rgb("--rgb-label-shadow", 0.9);
          ctx.shadowBlur = 5;
          ctx.fillText(node.label, p.x, p.y + r + 15);
          ctx.shadowBlur = 0;
          if (view.k >= 0.85 || focus?.key === node.key) {
            ctx.font = "9px 'JetBrains Mono Variable', monospace";
            ctx.fillStyle = col(node.color);
            ctx.fillText(node.sub.toUpperCase(), p.x, p.y + r + 27);
          }
        }
      } else {
        // Memory satellite: small diamond in channel colour.
        ctx.beginPath();
        ctx.moveTo(p.x, p.y - r);
        ctx.lineTo(p.x + r, p.y);
        ctx.lineTo(p.x, p.y + r);
        ctx.lineTo(p.x - r, p.y);
        ctx.closePath();
        ctx.fillStyle = col(node.color);
        ctx.fill();
        if (focus?.key === node.key) {
          ctx.strokeStyle = col("var(--color-ink)");
          ctx.lineWidth = 1;
          ctx.stroke();
        }
      }
      ctx.globalAlpha = 1;
    }

    drawPulses(ctx, performance.now());

    if (relationLabels.length > 0) {
      separateLabels(relationLabels);
      ctx.font = "9.5px 'JetBrains Mono Variable', monospace";
      ctx.textAlign = "center";
      ctx.textBaseline = "middle";
      for (const label of relationLabels) {
        const x = label.x - label.width / 2;
        const y = label.y - label.height / 2;
        ctx.beginPath();
        ctx.roundRect(x, y, label.width, label.height, 4);
        ctx.fillStyle = rgb("--rgb-label-bg", 0.9 * fade);
        ctx.fill();
        ctx.strokeStyle = rgb("--rgb-label-line", 0.95 * fade);
        ctx.lineWidth = 1;
        ctx.stroke();
        ctx.fillStyle = rgb("--rgb-label-text", 0.96 * fade);
        ctx.fillText(label.text, label.x, label.y + 0.5);
      }
      ctx.textBaseline = "alphabetic";
    }

    if (nodes.length === 0) {
      ctx.font = "12px 'JetBrains Mono Variable', monospace";
      ctx.fillStyle = col("var(--color-faint)");
      ctx.textAlign = "center";
      ctx.fillText(
        snapshot ? "tidak ada node pada filter ini" : "memuat graph…",
        width / 2,
        height / 2,
      );
    }
  }

  function loop() {
    let dirty = false;
    if (alpha > 0) {
      tick();
      dirty = true;
    }
    if (entrance < 1) {
      entrance = Math.min(1, entrance + 0.028);
      dirty = true;
    }
    if (pulsesActive()) dirty = true;
    if (dirty) draw();
    raf = requestAnimationFrame(loop);
  }

  function pick(sx: number, sy: number): SimNode | null {
    let best: SimNode | null = null;
    let bestDist = Infinity;
    for (const node of nodes) {
      const p = toScreen(node);
      const d = Math.hypot(p.x - sx, p.y - sy);
      const threshold = Math.max(13, node.r + 5);
      if (d < threshold && d < bestDist) {
        best = node;
        bestDist = d;
      }
    }
    return best;
  }

  function localPos(event: PointerEvent | WheelEvent) {
    const rect = canvas.getBoundingClientRect();
    return { x: event.clientX - rect.left, y: event.clientY - rect.top };
  }

  function onPointerDown(event: PointerEvent) {
    const pos = localPos(event);
    const node = pick(pos.x, pos.y);
    downAt = { x: pos.x, y: pos.y, node };
    canvas.setPointerCapture(event.pointerId);
    if (node) {
      dragNode = node;
      node.fixed = true;
      alpha = Math.max(alpha, 0.35);
    } else {
      panning = { sx: pos.x, sy: pos.y, vx: view.x, vy: view.y };
    }
  }

  function onPointerMove(event: PointerEvent) {
    const pos = localPos(event);
    if (dragNode) {
      const world = toWorld(pos.x, pos.y);
      dragNode.x = world.x;
      dragNode.y = world.y;
      dragNode.vx = 0;
      dragNode.vy = 0;
      alpha = Math.max(alpha, 0.3);
      draw();
      return;
    }
    if (panning) {
      view.x = panning.vx + (pos.x - panning.sx);
      view.y = panning.vy + (pos.y - panning.sy);
      draw();
      return;
    }
    const node = pick(pos.x, pos.y);
    if (node !== hovered) {
      hovered = node;
      canvas.style.cursor = node ? "pointer" : "grab";
      draw();
    }
  }

  function onPointerUp(event: PointerEvent) {
    const pos = localPos(event);
    const moved = downAt ? Math.hypot(pos.x - downAt.x, pos.y - downAt.y) : 99;
    if (moved < 5) {
      const node = pick(pos.x, pos.y);
      onSelect(node ? { kind: node.kind, id: node.id } : null);
    }
    if (dragNode) {
      dragNode.fixed = false;
      dragNode = null;
      alpha = Math.max(alpha, 0.3);
    }
    panning = null;
    downAt = null;
    draw();
  }

  function onWheel(event: WheelEvent) {
    event.preventDefault();
    const pos = localPos(event);
    const before = toWorld(pos.x, pos.y);
    const factor = Math.exp(-event.deltaY * 0.0014);
    view.k = Math.min(2.6, Math.max(0.32, view.k * factor));
    const after = toWorld(pos.x, pos.y);
    view.x += (after.x - before.x) * view.k;
    view.y += (after.y - before.y) * view.k;
    draw();
  }

  function fitView() {
    if (nodes.length === 0) return;
    let minX = Infinity, maxX = -Infinity, minY = Infinity, maxY = -Infinity;
    for (const node of nodes) {
      minX = Math.min(minX, node.x - node.r - 46);
      maxX = Math.max(maxX, node.x + node.r + 46);
      minY = Math.min(minY, node.y - node.r - 30);
      maxY = Math.max(maxY, node.y + node.r + 44);
    }
    const bw = Math.max(120, maxX - minX);
    const bh = Math.max(120, maxY - minY);
    view.k = Math.min(1.7, Math.max(0.32, Math.min(width / bw, height / bh)));
    view.x = -((minX + maxX) / 2) * view.k;
    view.y = -((minY + maxY) / 2) * view.k;
  }

  let fittedOnce = false;
  function resetView() {
    fitView();
    alpha = Math.max(alpha, 0.25);
    draw();
  }

  $effect(() => {
    // Rebuild when data or filters change (positions preserved).
    void snapshot;
    void namespaces;
    void channels;
    buildGraph();
  });

  $effect(() => {
    void selected;
    draw();
  });

  $effect(() => {
    // Theme switch: drop cached colours and repaint immediately.
    void themeState.id;
    paletteCache.clear();
    draw();
  });

  let lastPulseNonce = 0;
  $effect(() => {
    if (pulse && pulse.nonce !== lastPulseNonce) {
      lastPulseNonce = pulse.nonce;
      spawnPulse(pulse.event);
    }
  });

  onMount(() => {
    const resize = () => {
      const rect = wrap.getBoundingClientRect();
      width = Math.max(200, rect.width);
      height = Math.max(200, rect.height);
      const dpr = Math.min(2, devicePixelRatio || 1);
      canvas.width = Math.round(width * dpr);
      canvas.height = Math.round(height * dpr);
      canvas.style.width = `${width}px`;
      canvas.style.height = `${height}px`;
      draw();
    };
    resize();
    const observer = new ResizeObserver(resize);
    observer.observe(wrap);
    entrance = reduced ? 1 : 0;
    raf = requestAnimationFrame(loop);
    // Test hook for screenshot verification (node screen positions).
    (window as unknown as { __hermesGraph?: unknown }).__hermesGraph = {
      nodeScreenPos: (kind: string, id: number) => {
        const node = byKey.get(`${kind === "entity" ? "e" : "m"}${id}`);
        if (!node) return null;
        const rect = canvas.getBoundingClientRect();
        const p = toScreen(node);
        return { x: rect.left + p.x, y: rect.top + p.y };
      },
      nodeCount: () => nodes.length,
      simulatePulse: () => simulatePulse(),
      pulseCount: () => particles.length + emitters.length,
      settle: () => {
        for (let i = 0; i < 400 && alpha > 0; i++) tick();
        entrance = 1;
        fitView();
        draw();
      },
    };
    return () => {
      observer.disconnect();
      cancelAnimationFrame(raf);
    };
  });
</script>

<div bind:this={wrap} class="relative h-full w-full overflow-hidden">
  <canvas
    bind:this={canvas}
    class="block touch-none"
    style="cursor:grab"
    aria-label="Kanvas knowledge graph interaktif"
    onpointerdown={onPointerDown}
    onpointermove={onPointerMove}
    onpointerup={onPointerUp}
    onpointerleave={() => {
      hovered = null;
      draw();
    }}
    onwheel={onWheel}
  ></canvas>
  <div class="absolute right-3 bottom-3 flex items-center gap-2">
    <span
      class="flex items-center gap-1.5 rounded border border-line bg-obsidian/85 px-2 py-1 font-mono text-[10px] backdrop-blur {eventsLive
        ? 'text-teal'
        : 'text-faint'}"
      title={eventsLive
        ? "Live Neural Pulse terhubung: aktivitas Hermes menyalakan graph secara real-time"
        : "Live Neural Pulse belum terhubung ke stream event server"}
    >
      <span
        class="inline-block h-[6px] w-[6px] rounded-full {eventsLive
          ? 'animate-pulse bg-teal'
          : 'bg-faint'}"
      ></span>
      PULSE {eventsLive ? "LIVE" : "OFF"}
    </span>
    <button
      class="rounded border border-line bg-obsidian/85 px-2.5 py-1 font-mono text-[10.5px] text-dim backdrop-blur transition-colors duration-150 hover:border-teal/60 hover:text-teal"
      onclick={simulatePulse}
      title="Uji coba animasi aliran listrik pada graph (recall cyan / write emerald bergantian)"
    >
      SIMULATE PULSE
    </button>
    <button
      class="rounded border border-line bg-obsidian/85 px-2.5 py-1 font-mono text-[10.5px] text-dim backdrop-blur transition-colors duration-150 hover:text-ink"
      onclick={resetView}
      title="Atur ulang zoom dan posisi graph"
    >
      RESET VIEW
    </button>
  </div>
  <div
    class="pointer-events-none absolute bottom-3 left-3 font-mono text-[10px] text-faint"
  >
    drag node · scroll zoom · klik node untuk inspeksi
  </div>
</div>
