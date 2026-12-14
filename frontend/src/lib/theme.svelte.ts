/** Theme templates for the dashboard.
 *
 * A theme is just a set of semantic CSS variables (see app.css):
 * "neural" is the default Neural Telemetry palette from @theme, the
 * other three override the same tokens under [data-theme="..."].
 * The choice persists in localStorage and applies without reload;
 * the graph canvas re-reads computed colours when `themeState.id`
 * changes. */

export type ThemeId = "neural" | "light" | "amber" | "ocean";

export interface ThemeDef {
  id: ThemeId;
  name: string;
  /** Swatch dots for the picker: [background, accent, secondary]. */
  swatch: [string, string, string];
}

export const THEMES: ThemeDef[] = [
  { id: "neural", name: "Neural Telemetry", swatch: ["#0d1117", "#3fd0c9", "#9d8cff"] },
  { id: "light", name: "Precision Light", swatch: ["#faf8f2", "#0e7c86", "#b26a00"] },
  // id stays "amber" (the former Amber Console) so a stored choice
  // carries over to Crimson Light instead of resetting.
  { id: "amber", name: "Crimson Light", swatch: ["#fffaf3", "#b91c2e", "#a85b00"] },
  { id: "ocean", name: "Deep Ocean", swatch: ["#08202f", "#2dd4bf", "#fb8fab"] },
];

const STORAGE_KEY = "hms-theme";

export const themeState = $state<{ id: ThemeId }>({ id: "neural" });

function isThemeId(value: string | null): value is ThemeId {
  return THEMES.some((t) => t.id === value);
}

/** Apply the stored theme before first paint (called from main.ts). */
export function initTheme() {
  let stored: string | null = null;
  try {
    stored = localStorage.getItem(STORAGE_KEY);
  } catch {
    /* storage unavailable — default theme */
  }
  themeState.id = isThemeId(stored) ? stored : "neural";
  document.documentElement.dataset.theme = themeState.id;
}

export function setTheme(id: ThemeId) {
  themeState.id = id;
  document.documentElement.dataset.theme = id;
  try {
    localStorage.setItem(STORAGE_KEY, id);
  } catch {
    /* storage unavailable — theme lasts for this session only */
  }
}

/** Resolve a CSS variable (or a `var(--x)` string from format.ts)
 *  to its computed colour in the active theme — for canvas drawing,
 *  which cannot consume var() directly. */
export function resolveColor(value: string, cache: Map<string, string>): string {
  const match = /^var\((--[\w-]+)\)$/.exec(value.trim());
  if (!match) return value;
  const name = match[1];
  let resolved = cache.get(name);
  if (resolved === undefined) {
    resolved =
      getComputedStyle(document.documentElement).getPropertyValue(name).trim() ||
      "#8b98a9";
    cache.set(name, resolved);
  }
  return resolved;
}

/** Read a `--rgb-*` triplet token, e.g. "120 140 165", for canvas
 *  colours that need an alpha channel: `rgb(${triplet} / ${alpha})`. */
export function rgbTriplet(name: string, cache: Map<string, string>): string {
  let resolved = cache.get(name);
  if (resolved === undefined) {
    resolved =
      getComputedStyle(document.documentElement).getPropertyValue(name).trim() ||
      "120 140 165";
    cache.set(name, resolved);
  }
  return resolved;
}
