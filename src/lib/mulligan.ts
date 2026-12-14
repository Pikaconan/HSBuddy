import {
  CLASS_META,
  type MulliganCardStat,
  type MulliganGuide,
  type MulliganRankBracket,
} from "../types/tracker";

export const MULLIGAN_RANK_OPTIONS: {
  id: MulliganRankBracket;
  label: string;
  shortLabel: string;
}[] = [
  { id: "top_legend", label: "传说前1000", shortLabel: "前1k" },
  { id: "top_5k", label: "传说前5000", shortLabel: "前5k" },
  { id: "legend", label: "全传说", shortLabel: "传说" },
  { id: "diamond_4to1", label: "钻4–钻1", shortLabel: "钻4-1" },
  { id: "diamond_to_legend", label: "钻石–传说", shortLabel: "钻–传" },
  { id: "bronze_plat", label: "青铜–白金", shortLabel: "铜–白金" },
  { id: "all", label: "全分段", shortLabel: "全分段" },
];

export function normalizeMulliganRank(raw?: string | null): MulliganRankBracket {
  const v = (raw || "").trim().toLowerCase();
  const hit = MULLIGAN_RANK_OPTIONS.find((o) => o.id === v);
  return hit ? hit.id : "diamond_to_legend";
}

export function getMulliganRankLabel(raw?: string | null, short = false): string {
  const id = normalizeMulliganRank(raw);
  const opt = MULLIGAN_RANK_OPTIONS.find((o) => o.id === id);
  if (!opt) return short ? "钻–传" : "钻石–传说";
  return short ? opt.shortLabel : opt.label;
}

export type MulliganVerdictTone = "mustKeep" | "keep" | "situational" | "toss" | "none";

export interface MulliganVerdict {
  label: string;
  tone: MulliganVerdictTone;
  badgeClass: string;
  overlayBadgeClass: string;
}

export const MIN_CARD_MULLIGAN_SAMPLES = 30;

export function getMulliganVerdict(stat?: MulliganCardStat | null): MulliganVerdict {
  if (!stat || stat.mulliganImpact == null) {
    return {
      label: "无数据",
      tone: "none",
      badgeClass:
        "border border-[var(--border)] bg-[var(--bg-subtle)] text-[var(--text-tertiary)]",
      overlayBadgeClass: "border-white/15 bg-white/5 text-slate-400",
    };
  }
  const samples = typeof stat.mulliganSamples === "number" ? stat.mulliganSamples : 0;
  if (samples < MIN_CARD_MULLIGAN_SAMPLES) {
    return {
      label: "不足以判断",
      tone: "none",
      badgeClass:
        "border border-[var(--border)] bg-[var(--bg-subtle)] text-[var(--text-tertiary)]",
      overlayBadgeClass: "border-white/15 bg-white/5 text-slate-300",
    };
  }
  const v = stat.mulliganImpact;
  if (v >= 2.0) {
    return {
      label: "必留",
      tone: "mustKeep",
      badgeClass:
        "border border-emerald-500/35 bg-emerald-500/15 text-emerald-700 dark:text-emerald-300",
      overlayBadgeClass: "border-emerald-400/45 bg-emerald-500/25 text-emerald-200",
    };
  }
  if (v >= 0.8) {
    return {
      label: "建议留",
      tone: "keep",
      badgeClass:
        "border border-sky-500/35 bg-sky-500/15 text-sky-700 dark:text-sky-300",
      overlayBadgeClass: "border-sky-400/40 bg-sky-500/20 text-sky-200",
    };
  }
  if (v <= -0.8) {
    return {
      label: "建议换",
      tone: "toss",
      badgeClass:
        "border border-rose-500/35 bg-rose-500/15 text-rose-700 dark:text-rose-300",
      overlayBadgeClass: "border-rose-400/40 bg-rose-500/20 text-rose-200",
    };
  }
  return {
    label: "视情况",
    tone: "situational",
    badgeClass:
      "border border-amber-500/35 bg-amber-500/15 text-amber-700 dark:text-amber-300",
    overlayBadgeClass: "border-amber-400/40 bg-amber-500/20 text-amber-200",
  };
}

export function formatImpact(val?: number | null): string {
  if (val == null || Number.isNaN(val)) return "--";
  const sign = val > 0 ? "+" : "";
  return `${sign}${val.toFixed(1)}%`;
}

export function impactTextClass(val?: number | null, forOverlay = false): string {
  if (val == null || Number.isNaN(val)) {
    return forOverlay ? "text-slate-400" : "text-[var(--text-tertiary)]";
  }
  if (val >= 1.5) {
    return forOverlay ? "text-emerald-300" : "text-emerald-600 dark:text-emerald-400";
  }
  if (val > 0) {
    return forOverlay ? "text-sky-300" : "text-sky-600 dark:text-sky-400";
  }
  if (val <= -1.5) {
    return forOverlay ? "text-rose-300" : "text-rose-600 dark:text-rose-400";
  }
  if (val < 0) {
    return forOverlay ? "text-amber-300" : "text-amber-600 dark:text-amber-400";
  }
  return forOverlay ? "text-slate-300" : "text-[var(--text-secondary)]";
}

export function formatGamesCount(n: number): string {
  if (!n || n <= 0) return "0局";
  return `${n.toLocaleString()}局`;
}

export function formatCoinModeZh(coinMode: string): string {
  switch (coinMode) {
    case "first":
      return "先手";
    case "coin":
      return "后手";
    default:
      return "综合";
  }
}

export function formatMulliganScope(guide: MulliganGuide): string {
  const isArch = guide.sourceKey?.startsWith("arch:");
  const opp =
    !guide.opponentClass || guide.opponentClass === "ALL"
      ? "全职业"
      : `对阵 ${CLASS_META[guide.opponentClass.toUpperCase()]?.zh ?? guide.opponentClass}`;
  const prefix = isArch ? "同原型 · " : "";
  return `${prefix}${opp} · ${formatCoinModeZh(guide.coinMode)}`;
}

export function formatSyncAge(fetchedAtSec: number): string {
  if (!fetchedAtSec) return "";
  const nowSec = Math.floor(Date.now() / 1000);
  const diff = Math.max(0, nowSec - fetchedAtSec);
  if (diff < 60) return "刚刚更新";
  if (diff < 3600) return `${Math.floor(diff / 60)} 分钟前`;
  if (diff < 86400) return `${Math.floor(diff / 3600)} 小时前`;
  const d = new Date(fetchedAtSec * 1000);
  const mm = String(d.getMonth() + 1).padStart(2, "0");
  const dd = String(d.getDate()).padStart(2, "0");
  return `${mm}/${dd}`;
}
