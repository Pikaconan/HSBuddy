import type { MetaCloudSlice, MetaSliceResponse } from "../types/tracker.ts";

/** Only pass the response for the selected source and slice. An empty array is a valid snapshot. */
export function metaSliceStatus(
  response: MetaSliceResponse | null,
  kind: "decks" | "meta",
  loading: boolean
) {
  if (loading) return "同步中";
  const items = kind === "meta" ? response?.tiers?.archetypes : response?.decks?.decks;
  if (!response || !Array.isArray(items)) return "连接异常";
  if (response.error) return "离线回退";
  if (items.length === 0) return "暂无数据";
  return response.fromCache ? "本地缓存" : "云端已同步";
}

export const DEFAULT_META_API_BASE_URL = "https://hearthlens-data.952716224.workers.dev";

export const DEFAULT_META_SLICES: MetaCloudSlice[] = [
  { key: "standard_d5l_3d_decks", kind: "decks", format: 2, rank: "d5l", period: "3d", count: 0, updatedAt: 0, etag: null, path: "/v1/snapshots/standard_d5l_3d_decks.json" },
  { key: "standard_d5l_3d_meta", kind: "meta", format: 2, rank: "d5l", period: "3d", count: 0, updatedAt: 0, etag: null, path: "/v1/snapshots/standard_d5l_3d_meta.json" },
  { key: "standard_top1k_3d_decks", kind: "decks", format: 2, rank: "top1k", period: "3d", count: 0, updatedAt: 0, etag: null, path: "/v1/snapshots/standard_top1k_3d_decks.json" },
  { key: "standard_top1k_3d_meta", kind: "meta", format: 2, rank: "top1k", period: "3d", count: 0, updatedAt: 0, etag: null, path: "/v1/snapshots/standard_top1k_3d_meta.json" },
  { key: "wild_d5l_3d_decks", kind: "decks", format: 1, rank: "d5l", period: "3d", count: 0, updatedAt: 0, etag: null, path: "/v1/snapshots/wild_d5l_3d_decks.json" },
  { key: "wild_d5l_3d_meta", kind: "meta", format: 1, rank: "d5l", period: "3d", count: 0, updatedAt: 0, etag: null, path: "/v1/snapshots/wild_d5l_3d_meta.json" },
];


/**
 * Defense-in-depth mask for user-facing meta cloud errors/notices/toasts.
 * Strips URLs, hosts and service domains so the hard-coded endpoint can never
 * leak into the UI (even if a backend or IPC error embeds it).
 */
export function sanitizeMetaErrorMessage(message?: string | null): string {
  if (!message) return "";
  let text = String(message);
  text = text.replace(/https?:\/\/[^\s"'<>，。；;）)]+/gi, "云端数据服务");
  text = text.replace(/\bworkers\.dev\b/gi, "云端数据服务");
  text = text.replace(/\bhearthlens-data\b/gi, "云端数据服务");
  text = text.replace(/\b952716224\b/g, "");
  // Remaining dotted hostnames (e.g. env override hosts).
  text = text.replace(/\b[a-z0-9][a-z0-9-]*(?:\.[a-z0-9-]+)+\b/gi, "云端数据服务");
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
      isValidSliceKey(s.key) &&
      (s.kind === "decks" || s.kind === "meta") &&
      (s.format === 1 || s.format === 2)
  );
  return cleaned.length > 0 ? cleaned : DEFAULT_META_SLICES;
}

export function slicesForKind(slices: MetaCloudSlice[], kind: "decks" | "meta"): MetaCloudSlice[] {
  return slices.filter((s) => s.kind === kind);
}

export function sliceMatches(
  slice: MetaCloudSlice,
  format: number,
  rank: string,
  period: string
): boolean {
  return slice.format === format && slice.rank === rank && slice.period === period;
}

export function findSliceForFilters(
  slices: MetaCloudSlice[],
  kind: "decks" | "meta",
  format: number,
  rank: string,
  period: string
): MetaCloudSlice | null {
  return (
    slicesForKind(slices, kind).find((s) => sliceMatches(s, format, rank, period)) ?? null
  );
}

export function pickSliceFor(
  slices: MetaCloudSlice[],
  kind: "decks" | "meta",
  preferredKey?: string | null,
  preferredFormat?: number,
  preferredRank?: string,
  preferredPeriod?: string
): MetaCloudSlice | null {
  const list = slicesForKind(slices, kind);
  if (list.length === 0) return null;
  if (preferredKey) {
    const exact = list.find((s) => s.key === preferredKey);
    if (exact) return exact;
  }
  if (preferredFormat != null) {
    const sameFormat = list.find(
      (s) =>
        s.format === preferredFormat &&
        (preferredRank == null || s.rank === preferredRank) &&
        (preferredPeriod == null || s.period === preferredPeriod)
    );
    if (sameFormat) return sameFormat;
    const formatOnly = list.find((s) => s.format === preferredFormat);
    if (formatOnly) return formatOnly;
  }
  return list[0];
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
  return rank;
}

export function periodLabel(period: string): string {
  const key = period.trim().toLowerCase();
  if (key === "3d" || key === "past_3_days") return "最近 3 天";
  if (key === "7d" || key === "past_7_days") return "最近 7 天";
  if (key === "1d" || key === "past_day") return "最近 24 小时";
  return period;
}

export function formatMetaTimestamp(unixSecs?: number | null): string {
  if (!unixSecs || unixSecs <= 0) return "—";
  const d = new Date(unixSecs * 1000);
  if (Number.isNaN(d.getTime())) return "—";
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}
