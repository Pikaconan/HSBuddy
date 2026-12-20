import type { ResolvedDeckCard } from "../types/tracker.ts";

export interface PartitionedDeck {
  topCards: ResolvedDeckCard[];
  middleCards: ResolvedDeckCard[];
  bottomCards: ResolvedDeckCard[];
}

/**
 * Integrates known top-of-deck and bottom-of-deck cards directly into the deck list
 * by deducting pinned copies from `playerDeck` so every remaining copy is accounted
 * for exactly once (top + middle + bottom == total remaining).
 *
 * - Cards whose remaining copies are all pinned to top/bottom are moved out of the
 *   middle random-draw section (never rendered as dimmed `0` rows).
 * - Cards genuinely drawn/exhausted (`remaining <= 0` originally) remain in the
 *   middle section as dimmed rows.
 */
export function partitionDeckByOrder(
  playerDeck: ResolvedDeckCard[],
  playerDeckTop: ResolvedDeckCard[] | undefined,
  playerDeckBottom: ResolvedDeckCard[] | undefined,
  showDeckOrder: boolean
): PartitionedDeck {
  if (!showDeckOrder) {
    return {
      topCards: [],
      middleCards: playerDeck,
      bottomCards: [],
    };
  }

  const topCards = playerDeckTop ?? [];
  const bottomCards = playerDeckBottom ?? [];
  if (topCards.length === 0 && bottomCards.length === 0) {
    return {
      topCards: [],
      middleCards: playerDeck,
      bottomCards: [],
    };
  }

  // Count how many copies of each cardId are pinned to top or bottom
  const pinnedByCardId = new Map<string, number>();
  for (const c of topCards) {
    pinnedByCardId.set(c.cardId, (pinnedByCardId.get(c.cardId) ?? 0) + 1);
  }
  for (const c of bottomCards) {
    pinnedByCardId.set(c.cardId, (pinnedByCardId.get(c.cardId) ?? 0) + 1);
  }

  const middleCards: ResolvedDeckCard[] = [];
  for (const card of playerDeck) {
    if (card.remaining <= 0) {
      // Already fully drawn — preserve dimmed row in middle list
      middleCards.push(card);
      continue;
    }

    const pinned = pinnedByCardId.get(card.cardId) ?? 0;
    if (pinned <= 0) {
      middleCards.push(card);
      continue;
    }

    const deduct = Math.min(card.remaining, pinned);
    pinnedByCardId.set(card.cardId, pinned - deduct);
    const leftInMiddle = card.remaining - deduct;
    if (leftInMiddle > 0) {
      middleCards.push({
        ...card,
        remaining: leftInMiddle,
      });
    }
    // If leftInMiddle === 0, all remaining copies of this entry are now shown
    // in the integrated Top/Bottom sections inside the deck area.
  }

  return {
    topCards,
    middleCards,
    bottomCards,
  };
}
