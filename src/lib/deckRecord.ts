import type { DeckStatSummary } from "../types/tracker.ts";

export interface FormattedDeckRecord {
  deckId: string | null;
  wins: number;
  losses: number;
  ties: number;
  totalGames: number;
  winRate: number;
  isWinning: boolean;
  recordText: string;
  winRateText: string;
  overlayTitle: string;
  libraryTitle: string;
}

export function findDeckStatById(
  byDeck: readonly DeckStatSummary[] | null | undefined,
  deckId: string | null | undefined
): DeckStatSummary | null {
  if (!deckId || !byDeck?.length) return null;
  return byDeck.find((entry) => entry.deckId === deckId) ?? null;
}

export function matchActiveDeckStat(
  activeDeckId: string | null | undefined,
  stats: DeckStatSummary | null | undefined
): DeckStatSummary | null {
  if (!activeDeckId || !stats || stats.deckId !== activeDeckId) {
    return null;
  }
  return stats;
}

export function isSameDeckStat(
  a: DeckStatSummary | null | undefined,
  b: DeckStatSummary | null | undefined
): boolean {
  if (a === b) return true;
  if (!a || !b) return false;
  return (
    (a.deckId ?? null) === (b.deckId ?? null) &&
    a.wins === b.wins &&
    a.losses === b.losses &&
    a.ties === b.ties &&
    a.winRate === b.winRate &&
    a.avgTurns === b.avgTurns &&
    a.avgDurationSec === b.avgDurationSec
  );
}

export function formatAvgDurationZh(seconds: number | null | undefined): string | null {
  if (typeof seconds !== "number" || !Number.isFinite(seconds) || seconds <= 0) {
    return null;
  }
  const totalSec = Math.round(seconds);
  const mins = Math.floor(totalSec / 60);
  const secs = totalSec % 60;
  if (mins <= 0) {
    return `${secs}秒`;
  }
  return `${mins}分${String(secs).padStart(2, "0")}秒`;
}

/**
 * Formats a `DeckStatSummary` into a unified visual record (`3-1` / `3-1-1` + `75.0%`)
 * shared identically by both `PlayerPanel` (overlay header second row) and `DeckLibrary`
 * (left deck card footer), while keeping full Chinese details in hover tooltips.
 * Returns `null` when missing or when `wins + losses + ties === 0` (never shows `0-0`).
 */
export function formatDeckRecord(
  stat: DeckStatSummary | null | undefined
): FormattedDeckRecord | null {
  if (!stat) return null;

  const wins = Math.max(0, Math.trunc(Number.isFinite(stat.wins) ? stat.wins : 0));
  const losses = Math.max(0, Math.trunc(Number.isFinite(stat.losses) ? stat.losses : 0));
  const ties = Math.max(0, Math.trunc(Number.isFinite(stat.ties) ? stat.ties : 0));
  const totalGames = wins + losses + ties;
  if (totalGames <= 0) return null;

  const winRate =
    typeof stat.winRate === "number" &&
    Number.isFinite(stat.winRate) &&
    stat.winRate >= 0 &&
    stat.winRate <= 100
      ? stat.winRate
      : (wins / totalGames) * 100;
  const isWinning = winRate >= 50;

  const recordText = ties > 0 ? `${wins}-${losses}-${ties}` : `${wins}-${losses}`;
  const winRateText = `${winRate.toFixed(1)}%`;

  const scoreZh = ties > 0 ? `${wins}胜 ${losses}负 ${ties}平` : `${wins}胜 ${losses}负`;
  const overlayTitle = `当前卡组战绩：${scoreZh}（胜率 ${winRateText}，共 ${totalGames} 局）`;

  const extras: string[] = [];
  if (typeof stat.avgTurns === "number" && Number.isFinite(stat.avgTurns) && stat.avgTurns > 0) {
    extras.push(`场均 ${stat.avgTurns.toFixed(1)} 回合`);
  }
  const avgDurationLabel = formatAvgDurationZh(stat.avgDurationSec);
  if (avgDurationLabel) {
    extras.push(`场均 ${avgDurationLabel}`);
  }
  const libraryTitle =
    extras.length > 0
      ? `${scoreZh} · 胜率 ${winRateText} · 共 ${totalGames} 局 · ${extras.join(" · ")}`
      : `${scoreZh} · 胜率 ${winRateText} · 共 ${totalGames} 局`;

  return {
    deckId: stat.deckId ?? null,
    wins,
    losses,
    ties,
    totalGames,
    winRate,
    isWinning,
    recordText,
    winRateText,
    overlayTitle,
    libraryTitle,
  };
}
