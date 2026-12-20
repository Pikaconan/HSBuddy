import type { ResolvedDeckCard } from "../types/tracker";

// Rust classifies the card using its original cost and card type.
export function openingHand(hand: ResolvedDeckCard[] = []) {
  const cards = hand.filter((card) => !card.isCoin);
  return { cards, hasCoin: cards.length !== hand.length };
}
