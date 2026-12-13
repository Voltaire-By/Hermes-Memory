/** Semantic colour system (DESIGN.md §8.2): colour always encodes
 *  entity type, channel, namespace, or score component — never
 *  decoration, and never the only carrier of meaning. */

export const ENTITY_COLORS: Record<string, string> = {
  person: "#f0b35e",
  organization: "#5ea8f0",
  concept: "#9d8cff",
  tool: "#3fd0c9",
  place: "#7ee08a",
  event: "#f07ea8",
  project: "#ff9d5c",
  system: "#4cc3ff",
};

export const entityColor = (type: string) =>
  ENTITY_COLORS[type.toLowerCase()] ?? "#8b98a9";

export const CHANNEL_COLORS: Record<string, string> = {
  telegram: "#4cc3ff",
  cli: "#a3e635",
  dashboard: "#f0b35e",
  api: "#c084fc",
};

export const channelColor = (channel: string | null) =>
  (channel && CHANNEL_COLORS[channel.toLowerCase()]) || "#8b98a9";

export const NAMESPACE_COLORS: Record<string, string> = {
  SEKOLAH: "#5ea8f0",
  KULIAH_UT: "#9d8cff",
  PERSONAL: "#f0b35e",
  SYSTEM: "#3fd0c9",
  CREATOR_STUDIO: "#f07ea8",
};

export const namespaceColor = (namespace: string) =>
  NAMESPACE_COLORS[namespace] ?? "#8b98a9";

export const SCORE_COLORS = {
  vector: "#9d8cff",
  keyword: "#5ea8f0",
  graph: "#3fd0c9",
  temporal: "#f0b35e",
  importance: "#f07ea8",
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
