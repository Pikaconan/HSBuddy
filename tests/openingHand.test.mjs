import assert from "node:assert/strict";
import test from "node:test";
import cases from "./coin-cases.json" with { type: "json" };
import { openingHand } from "../src/lib/openingHand.ts";

test("mulligan respects the snapshot flag without filtering other mana spells", () => {
  for (const [cardId, name, cost, , coin] of cases) {
    const card = { cardId, name, cost, text: "获得一个法力水晶", ...(coin && { isCoin: true }) };
    const other = { cardId: "CORE_CS2_029" };
    const hand = [card, other];
    const result = openingHand(hand);
    assert.equal(result.hasCoin, coin, cardId);
    assert.deepEqual(result.cards, coin ? [other] : hand, cardId);
    assert.equal(hand.length, 2);
  }
  assert.deepEqual(openingHand(), { cards: [], hasCoin: false });
});
