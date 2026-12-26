import type { DeckStatusSummary, DuplicateCardEntry } from "../types/tracker.ts";

export const HIGHLANDER_DUPLICATE_BANNER_TOOLTIP =
  "当前剩余牌库含重复牌（仅影响实时检测牌库的宇宙效果，构筑时判定的宇宙牌不受影响）";

export interface DeckStatusBannerModel {
  tone: "alert" | "ready";
  items: DuplicateCardEntry[];
  summaryText: string;
  title?: string;
}

/**
 * Resolves the top-of-deck Highlander status banner for `PlayerPanel`.
 * - Non-highlander decks NEVER show a top duplicate warning banner (shuffled tokens
 *   already render with their generated badge inside the deck list).
 * - Highlander decks show either "✦ 当前牌库无重复" or "牌库有重复 · ..." with up to 2 duplicates.
 */
export function resolveDeckStatusBanner(
  deckStatus: DeckStatusSummary | null | undefined,
  options: { showHighlanderAlert: boolean; inGame: boolean }
): DeckStatusBannerModel | null {
  if (
    !options.showHighlanderAlert ||
    !options.inGame ||
    !deckStatus ||
    !deckStatus.isHighlanderDeck
  ) {
    return null;
  }

  const validDuplicates = (deckStatus.duplicates ?? []).filter((d) => d.count >= 2);
  if (deckStatus.hasDuplicates && validDuplicates.length > 0) {
    const items = validDuplicates.slice(0, 2);
    return {
      tone: "alert",
      items,
      summaryText: `牌库有重复 · ${items.map((d) => `${d.name}×${d.count}`).join("、")}`,
      title: HIGHLANDER_DUPLICATE_BANNER_TOOLTIP,
    };
  }

  return {
    tone: "ready",
    items: [],
    summaryText: "✦ 当前牌库无重复",
  };
}
