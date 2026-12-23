import type { OverlayThemeMode, ThemeMode } from "../types/tracker";

const THEME_STORAGE_KEY = "hearthlens.themeMode";
const LEGACY_THEME_STORAGE_KEY = "hsbuddy.themeMode";
const OVERLAY_THEME_STORAGE_KEY = "hearthlens.overlayTheme";
const LEGACY_OVERLAY_THEME_STORAGE_KEY = "hsbuddy.overlayTheme";

export type ResolvedTheme = "light" | "dark";

export function normalizeThemeMode(value?: string | null): ThemeMode {
  if (value === "light" || value === "dark" || value === "system") {
    return value;
  }
  return "system";
}

export function normalizeOverlayThemeMode(value?: string | null): OverlayThemeMode {
  if (value === "light" || value === "dark" || value === "follow") {
    return value;
  }
  return "dark";
}

export function getSystemPrefersDark(): boolean {
  if (typeof window === "undefined" || !window.matchMedia) return true;
  return window.matchMedia("(prefers-color-scheme: dark)").matches;
}

export function resolveTheme(mode: ThemeMode, systemDark = getSystemPrefersDark()): ResolvedTheme {
  if (mode === "light") return "light";
  if (mode === "dark") return "dark";
  return systemDark ? "dark" : "light";
}

export function resolveOverlayTheme(
  overlayTheme: OverlayThemeMode,
  mainMode: ThemeMode,
  systemDark = getSystemPrefersDark()
): ResolvedTheme {
  if (overlayTheme === "light") return "light";
  if (overlayTheme === "dark") return "dark";
  return resolveTheme(mainMode, systemDark);
}

export function readCachedThemeMode(): ThemeMode {
  try {
    const stored = window.localStorage.getItem(THEME_STORAGE_KEY);
    if (stored !== null) {
      return normalizeThemeMode(stored);
    }
    // One-time read of the legacy HSBuddy key, then write it back under the new key.
    const legacy = window.localStorage.getItem(LEGACY_THEME_STORAGE_KEY);
    if (legacy !== null) {
      const mode = normalizeThemeMode(legacy);
      window.localStorage.setItem(THEME_STORAGE_KEY, mode);
      return mode;
    }
    return "system";
  } catch {
    return "system";
  }
}

export function writeCachedThemeMode(mode: ThemeMode): void {
  try {
    window.localStorage.setItem(THEME_STORAGE_KEY, mode);
  } catch {
    // ignore storage quota errors
  }
}

export function readCachedOverlayThemeMode(): OverlayThemeMode {
  try {
    const stored = window.localStorage.getItem(OVERLAY_THEME_STORAGE_KEY);
    if (stored !== null) {
      return normalizeOverlayThemeMode(stored);
    }
    // One-time read of the legacy HSBuddy key, then write it back under the new key.
    const legacy = window.localStorage.getItem(LEGACY_OVERLAY_THEME_STORAGE_KEY);
    if (legacy !== null) {
      const mode = normalizeOverlayThemeMode(legacy);
      window.localStorage.setItem(OVERLAY_THEME_STORAGE_KEY, mode);
      return mode;
    }
    return "dark";
  } catch {
    return "dark";
  }
}

export function writeCachedOverlayThemeMode(mode: OverlayThemeMode): void {
  try {
    window.localStorage.setItem(OVERLAY_THEME_STORAGE_KEY, mode);
  } catch {
    // ignore storage quota errors
  }
}

export function applyMainTheme(mode: ThemeMode): ResolvedTheme {
  const resolved = resolveTheme(mode);
  const root = document.documentElement;
  root.setAttribute("data-theme", resolved);
  root.classList.toggle("dark", resolved === "dark");
  root.style.colorScheme = resolved;
  writeCachedThemeMode(mode);
  return resolved;
}

export function applyOverlayTheme(
  overlayTheme: OverlayThemeMode,
  mainMode: ThemeMode
): ResolvedTheme {
  const resolved = resolveOverlayTheme(overlayTheme, mainMode);
  const root = document.documentElement;
  root.setAttribute("data-theme", resolved);
  root.setAttribute("data-overlay-theme", resolved);
  root.classList.toggle("dark", resolved === "dark");
  writeCachedOverlayThemeMode(overlayTheme);
  return resolved;
}

export function subscribeSystemTheme(onChange: (prefersDark: boolean) => void): () => void {
  if (typeof window === "undefined" || !window.matchMedia) return () => {};
  const mq = window.matchMedia("(prefers-color-scheme: dark)");
  const handler = (e: MediaQueryListEvent) => onChange(e.matches);
  mq.addEventListener("change", handler);
  return () => mq.removeEventListener("change", handler);
}
