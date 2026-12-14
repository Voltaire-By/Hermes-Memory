/** Semantic colour system (DESIGN.md §8.2): colour always encodes
 *  entity type, channel, namespace, or score component — never
 *  decoration, and never the only carrier of meaning. */

/* Colours are CSS variable references so every theme template
 * (app.css [data-theme]) recolours them; the graph canvas resolves
 * them through lib/theme.svelte.ts resolveColor(). */
export const ENTITY_COLORS: Record<string, string> = {
  person: "var(--color-amber)",
  organization: "var(--color-sky)",
  concept: "var(--color-violet)",
  tool: "var(--color-teal)",
  place: "var(--color-leaf)",
  event: "var(--color-rose)",
  project: "var(--color-ember)",
  system: "var(--color-sky-bright)",
};

export const entityColor = (type: string) =>
  ENTITY_COLORS[type.toLowerCase()] ?? "var(--color-neutral)";

export const CHANNEL_COLORS: Record<string, string> = {
  telegram: "var(--color-sky-bright)",
  cli: "var(--color-lime)",
  dashboard: "var(--color-amber)",
  api: "var(--color-grape)",
};

export const channelColor = (channel: string | null) =>
  (channel && CHANNEL_COLORS[channel.toLowerCase()]) || "var(--color-neutral)";

export const NAMESPACE_COLORS: Record<string, string> = {
  SEKOLAH: "var(--color-sky)",
  KULIAH_UT: "var(--color-violet)",
  PERSONAL: "var(--color-amber)",
  SYSTEM: "var(--color-teal)",
  CREATOR_STUDIO: "var(--color-rose)",
};

export const namespaceColor = (namespace: string) =>
  NAMESPACE_COLORS[namespace] ?? "var(--color-neutral)";

export const SCORE_COLORS = {
  vector: "var(--color-violet)",
  keyword: "var(--color-sky)",
  graph: "var(--color-teal)",
  temporal: "var(--color-amber)",
  importance: "var(--color-rose)",
} as const;

const dateFmt = new Intl.DateTimeFormat("id-ID", {
  day: "2-digit",
  month: "short",
  hour: "2-digit",
  minute: "2-digit",
});

export function fmtTime(epochSecs: number | null): string {
  if (!epochSecs) return "—";
  return dateFmt.format(new Date(epochSecs * 1000));
}

export function fmtAgo(epochSecs: number | null): string {
  if (!epochSecs) return "—";
  const diff = Math.max(0, Math.floor(Date.now() / 1000) - epochSecs);
  if (diff < 60) return "baru saja";
  if (diff < 3600) return `${Math.floor(diff / 60)} mnt lalu`;
  if (diff < 86400) return `${Math.floor(diff / 3600)} jam lalu`;
  if (diff < 86400 * 30) return `${Math.floor(diff / 86400)} hari lalu`;
  return fmtTime(epochSecs);
}

export function fmtUptime(secs: number): string {
  if (secs < 60) return `${secs}s`;
  if (secs < 3600) return `${Math.floor(secs / 60)}m`;
  if (secs < 86400) return `${Math.floor(secs / 3600)}j ${Math.floor((secs % 3600) / 60)}m`;
  return `${Math.floor(secs / 86400)}h`;
}

export const fmtScore = (v: number | null) =>
  v === null ? "  —  " : v.toFixed(3);
