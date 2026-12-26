import type { MetaCloudSlice, MetaDeckItem, MetaSliceResponse } from "../types/tracker.ts";

/** Only pass the response for the selected source and slice. An empty array is a valid snapshot. */
export function metaSliceStatus(
  response: MetaSliceResponse | null,
  loading: boolean
) {
  if (loading) return "同步中";
  const items = response?.decks?.decks;
  if (!response || !Array.isArray(items)) return "连接异常";
  if (response.error) return "离线回退";
  if (items.length === 0) return "暂无数据";
  return response.fromCache ? "本地缓存" : "云端已同步";
}

export const DEFAULT_META_API_BASE_URL = "https://data.hearthlens.cn";

export const DEFAULT_META_SLICES: MetaCloudSlice[] = [];
for (const [mode, format] of [["standard", 2], ["wild", 1]] as const) {
  for (const [bracket, rank] of [["all", "all"], ["d5l", "diamond_to_legend"], ["top1k", "top_legend"]]) {
    for (const [range, period] of [["1d", "past_day"], ["patch", "current_patch"]]) {
      const key = [mode, bracket, range, "decks"].join("_");
      DEFAULT_META_SLICES.push({
        key, kind: "decks", format, rank, period, path: buildMetaSlicePath(key),
      });
    }
  }
}

/**
 * Defense-in-depth mask for user-facing meta cloud errors/notices/toasts.
 * Strips URLs, hosts and service domains so the hard-coded endpoint can never
 * leak into the UI (even if a backend or IPC error embeds it).
 */
export function sanitizeMetaErrorMessage(message?: string | null): string {
  if (!message) return "";
  let text = String(message);
  text = text.replace(/https?:\/\/[^\s"'<>，。；;）)]+/gi, "云端数据服务");
  // Error identifiers can join the endpoint to a prefix or suffix with underscores.
  text = text.replace(/data\.hearthlens\.cn|hearthlens-data|workers\.dev/gi, "云端数据服务");
  // Preserve decimal values and three-part patch numbers, but not IPv4 addresses.
  text = text.replace(/\b[a-z0-9][a-z0-9-]*(?:\.[a-z0-9-]+)+\b/gi, (token) =>
    /^\d+(?:\.\d+){1,2}$/.test(token) ? token : "云端数据服务"
  );
  text = text.replace(/https?:\/\//gi, "");
  text = text.replace(/\s+/g, " ").trim();
  while (text.includes("云端数据服务云端数据服务")) {
    text = text.replace(/云端数据服务云端数据服务/g, "云端数据服务");
  }
  return text;
}

export function isValidSliceKey(key: string): boolean {
  return key.length > 0 && key.length <= 96 && !key.includes("..") && /^[A-Za-z0-9_-]+$/.test(key);
}

/** UTC+8 logical day key; switches every day at 08:00 UTC+8. */
export function logicalDayKey(unixSecs: number): string {
  const beijing = unixSecs + 8 * 3600;
  const days = Math.floor(beijing / 86400);
  const secsOfDay = ((beijing % 86400) + 86400) % 86400;
  const logicalDays = secsOfDay < 8 * 3600 ? days - 1 : days;
  return new Date(logicalDays * 86400 * 1000).toISOString().slice(0, 10);
}

export function isCacheDayFresh(cachedDayKey: string, nowUnixSecs: number): boolean {
  return Boolean(cachedDayKey.trim()) && cachedDayKey === logicalDayKey(nowUnixSecs);
}

/**
 * Validate and normalize the Cloudflare Worker base URL.
 * Mirrors the Rust `validate_meta_api_base_url` rules.
 */
export function validateMetaApiBaseUrl(raw: string): string {
  if (raw === "") return "";
  if (/[\s\u0000-\u001f\u007f]/.test(raw)) {
    throw new Error("云端数据源地址不能包含空白或控制字符");
  }
  const lowerRaw = raw.toLowerCase();
  if (
    raw.includes("\\") ||
    lowerRaw.includes("%2e") ||
    lowerRaw.includes("%2f") ||
    lowerRaw.includes("%5c")
  ) {
    throw new Error("云端数据源地址路径不合法");
  }
  const validHttpsPrefix = raw.startsWith("https://");
  const validHttpPrefix = raw.startsWith("http://");
  if (!validHttpsPrefix && !validHttpPrefix) {
    throw new Error("云端数据源仅允许 https://（本地开发可用 http://127.0.0.1 或 http://localhost）");
  }
  const afterScheme = raw.slice(raw.indexOf("://") + 3).split(/[?#]/)[0];
  const pathIdx = afterScheme.indexOf("/");
  const rawPath = pathIdx >= 0 ? afterScheme.slice(pathIdx) : "";
  if (
    rawPath.split("/").some((seg) => seg === "." || seg === "..") ||
    rawPath.includes("/.")
  ) {
    throw new Error("云端数据源地址路径不合法");
  }
  let parsed: URL;
  try {
    parsed = new URL(raw);
  } catch {
    throw new Error("云端数据源地址格式无效");
  }
  const host = parsed.hostname.toLowerCase();
  if (parsed.protocol === "https:") {
    // ok
  } else if (parsed.protocol === "http:") {
    if (host !== "127.0.0.1" && host !== "localhost") {
      throw new Error("云端数据源仅允许 https://（本地开发可用 http://127.0.0.1 或 http://localhost）");
    }
  } else {
    throw new Error("云端数据源仅允许 https://（本地开发可用 http://127.0.0.1 或 http://localhost）");
  }
  if (!host) throw new Error("云端数据源缺少有效主机名");
  if (parsed.username || parsed.password) {
    throw new Error("云端数据源地址不允许包含用户凭据");
  }
  if (parsed.search || parsed.hash) {
    throw new Error("云端数据源地址不允许包含查询串或片段");
  }
  const lower = raw.toLowerCase();
  if (
    parsed.pathname.split("/").some((seg) => seg === "." || seg === "..") ||
    lower.includes("%2e") ||
    lower.includes("%2f") ||
    lower.includes("%5c")
  ) {
    throw new Error("云端数据源地址路径不合法");
  }
  return raw.replace(/\/+$/, "");
}

export function resolveMetaApiBaseUrl(envOverride?: string | null): string {
  const raw = envOverride && envOverride.trim() ? envOverride.trim() : DEFAULT_META_API_BASE_URL;
  return validateMetaApiBaseUrl(raw);
}

export function buildMetaSlicePath(key: string): string {
  if (!isValidSliceKey(key)) {
    throw new Error("分片 key 不合法");
  }
  return `/v1/snapshots/${key}.json`;
}

export function resolveMetaSlices(manifestSlices?: MetaCloudSlice[] | null): MetaCloudSlice[] {
  const cleaned = (manifestSlices ?? []).filter(
    (s) =>
      s?.kind === "decks" && typeof s.key === "string" &&
      isValidSliceKey(s.key) && !s.key.endsWith("_meta") &&
      s.path === buildMetaSlicePath(s.key) &&
      typeof s.rank === "string" && s.rank.trim() &&
      typeof s.period === "string" && s.period.trim() &&
      (s.format === 1 || s.format === 2) &&
      (!s.key.startsWith("standard_") || s.format === 2) &&
      (!s.key.startsWith("wild_") || s.format === 1)
  );
  return cleaned.length > 0 ? cleaned : DEFAULT_META_SLICES;
}

export function pickSliceFor(slices: MetaCloudSlice[], selectedKey?: string | null): MetaCloudSlice | null {
  return slices.find((s) => s.key === selectedKey)
    ?? slices.find((s) => s.key === "standard_d5l_patch_decks")
    ?? slices.find((s) => s.format === 2)
    ?? slices[0] ?? null;
}

export function normalizeArchetypeKey(raw?: string | null): string {
  if (!raw) return "";
  return raw
    .trim()
    .replace(/\s+/g, " ")
    .replace(/[A-Z]/g, (ch) => ch.toLowerCase());
}

export function normalizeEtagValue(raw?: string | null): string {
  if (!raw) return "";
  return raw
    .trim()
    .replace(/^w\/\s*/i, "")
    .trim()
    .replace(/^"+|"+$/g, "")
    .trim();
}

export function buildArchetypeNameMap(
  names?: Record<string, string> | null
): Map<string, string> {
  const map = new Map<string, string>();
  if (!names) return map;
  for (const [rawKey, rawVal] of Object.entries(names)) {
    const key = normalizeArchetypeKey(rawKey);
    const val = typeof rawVal === "string" ? rawVal.trim() : "";
    if (!key || !val) continue;
    map.set(key, val);
  }
  return map;
}

export function resolveDeckDisplayName(
  deck: Pick<MetaDeckItem, "rawName" | "hsguruArchetype" | "nameZh">,
  archetypeMap?: Map<string, string>
): string {
  if (archetypeMap && archetypeMap.size > 0) {
    const byRaw = normalizeArchetypeKey(deck.rawName);
    if (byRaw) {
      const hit = archetypeMap.get(byRaw);
      if (hit) return hit;
    }
    const byArch = normalizeArchetypeKey(deck.hsguruArchetype);
    if (byArch) {
      const hit = archetypeMap.get(byArch);
      if (hit) return hit;
    }
  }
  return deck.nameZh?.trim() || deck.rawName?.trim() || deck.hsguruArchetype?.trim() || "";
}

export function hasUnmatchedArchetype(
  decks: Pick<MetaDeckItem, "rawName" | "hsguruArchetype">[],
  archetypeMap?: Map<string, string>
): boolean {
  for (const deck of decks) {
    const rawKey = normalizeArchetypeKey(deck.rawName);
    const archKey = normalizeArchetypeKey(deck.hsguruArchetype);
    if (!rawKey && !archKey) continue;
    const hitRaw = Boolean(rawKey && archetypeMap?.has(rawKey));
    const hitArch = Boolean(archKey && archetypeMap?.has(archKey));
    if (!hitRaw && !hitArch) return true;
  }
  return false;
}

export const ARCHETYPES_REFRESH_COOLDOWN_MS = 300_000;

export interface ShouldRefreshArchetypesParams {
  configured: boolean;
  inFlight: boolean;
  hasCache: boolean;
  localEtag?: string | null;
  manifestArchetypesEtag?: string | null;
  hasUnmatched: boolean;
  lastAttemptAt?: number | null;
  lastAttemptedManifestEtag?: string | null;
  now?: number;
  cooldownMs?: number;
}

export function shouldRefreshArchetypes(
  params: ShouldRefreshArchetypesParams
): boolean {
  const {
    configured,
    inFlight,
    hasCache,
    localEtag,
    manifestArchetypesEtag,
    hasUnmatched,
    lastAttemptAt = null,
    lastAttemptedManifestEtag = null,
    now = Date.now(),
    cooldownMs = ARCHETYPES_REFRESH_COOLDOWN_MS,
  } = params;
  if (!configured || inFlight) return false;
  const cooldownElapsed = lastAttemptAt == null || now - lastAttemptAt >= cooldownMs;
  if (!hasCache) {
    return cooldownElapsed;
  }
  const normManifest = normalizeEtagValue(manifestArchetypesEtag);
  const normLocal = normalizeEtagValue(localEtag);
  const normAttempted = normalizeEtagValue(lastAttemptedManifestEtag);
  if (normManifest && normManifest !== normLocal) {
    if (normManifest !== normAttempted) {
      return true;
    }
    return cooldownElapsed;
  }
  if (hasUnmatched) {
    if (normManifest && normManifest === normLocal) {
      return false;
    }
    return cooldownElapsed;
  }
  return false;
}

export function deckArchetype(deck: MetaDeckItem): string {
  return deck.hsguruArchetype?.trim() || deck.nameZh.trim() || deck.rawName.trim();
}

export function popularArchetypes(
  decks: MetaDeckItem[],
  archetypeMap?: Map<string, string>
) {
  const groups = new Map<
    string,
    { key: string; label: string; games: number; count: number; fromMap: boolean }
  >();
  for (const deck of decks) {
    const rawLabel = deckArchetype(deck);
    const key = normalizeArchetypeKey(rawLabel);
    if (!key) continue;
    const mapped =
      (deck.hsguruArchetype && archetypeMap?.get(normalizeArchetypeKey(deck.hsguruArchetype))) ||
      (deck.rawName && archetypeMap?.get(normalizeArchetypeKey(deck.rawName))) ||
      archetypeMap?.get(key) ||
      "";
    const preferredLabel = mapped || deck.nameZh?.trim() || rawLabel;
    const existing = groups.get(key);
    if (existing) {
      existing.games += deck.games ?? 0;
      existing.count++;
      if (mapped && !existing.fromMap) {
        existing.label = mapped;
        existing.fromMap = true;
      }
    } else {
      groups.set(key, {
        key,
        label: preferredLabel,
        games: deck.games ?? 0,
        count: 1,
        fromMap: Boolean(mapped),
      });
    }
  }
  if (groups.size < 2) return [];
  return [...groups.values()]
    .sort((a, b) => b.games - a.games || b.count - a.count)
    .slice(0, 6)
    .map(({ key, label, games, count }) => ({ key, label, games, count }));
}

export function formatLabel(format: number): string {
  return format === 1 ? "狂野" : "标准";
}

export function rankLabel(rank: string): string {
  const key = rank.trim().toLowerCase();
  if (key === "d5l" || key === "diamond_to_legend" || key === "diamond_5_to_legend") {
    return "钻五至传说";
  }
  if (key === "top1k" || key === "top_1k" || key === "top_legend" || key === "legend_top_1000") {
    return "传说前 1000";
  }
  if (key === "diamond_4to1") return "钻4 - 钻1";
  if (key === "top_5k") return "传说前 5000";
  if (key === "all") return "全分段";
  return sanitizeMetaErrorMessage(rank);
}

export function periodLabel(period: string, patch?: string | null): string {
  const key = period.trim().toLowerCase();
  if (key === "3d" || key === "past_3_days") return "最近 3 天";
  if (key === "7d" || key === "past_7_days") return "最近 7 天";
  if (key === "1d" || key === "past_day") return "近 24 小时";
  if (key === "current_patch" || key === "patch") {
    const safe = sanitizeMetaErrorMessage(patch);
    return safe ? "当前补丁 · " + safe : "当前补丁";
  }
  return sanitizeMetaErrorMessage(period);
}

export function formatMetaTimestamp(unixSecs?: number | null): string {
  if (!unixSecs || unixSecs <= 0) return "—";
  const d = new Date(unixSecs * 1000);
  if (Number.isNaN(d.getTime())) return "—";
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}
