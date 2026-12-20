import assert from "node:assert/strict";
import test from "node:test";
import { partitionDeckByOrder } from "../src/lib/deckOrder.ts";

function card(cardId, name, remaining, count = 2) {
  return {
    dbfId: 1,
    cardId,
    name,
    cost: 3,
    rarity: "RARE",
    cardClass: "DRUID",
    count,
    remaining,
    generated: false,
    text: "",
  };
}

test("waveshaping bottom cards deduct from middle deck counts without leaving ghost zeros", () => {
  const deck = [
    card("A", "单张牌", 1, 1),
    card("B", "双张牌", 2, 2),
    card("C", "已抽完", 0, 1),
    card("D", "正常牌", 1, 1),
  ];
  const bottom = [card("A", "单张牌", 1, 1), card("B", "双张牌", 1, 1)];

  const { topCards, middleCards, bottomCards } = partitionDeckByOrder(deck, [], bottom, true);
  assert.equal(topCards.length, 0);
  assert.equal(bottomCards.length, 2);

  // A moved completely to bottom (not shown as 0 in middle); B reduced from 2 -> 1; C remains dimmed 0; D untouched
  assert.deepEqual(
    middleCards.map((c) => [c.cardId, c.remaining]),
    [
      ["B", 1],
      ["C", 0],
      ["D", 1],
    ]
  );

  // Total active remaining copies conserved: 1 (B middle) + 1 (D middle) + 2 (bottom) = 4
  const totalBefore = deck.reduce((s, c) => s + c.remaining, 0);
  const totalAfter =
    topCards.length +
    bottomCards.length +
    middleCards.reduce((s, c) => s + c.remaining, 0);
  assert.equal(totalAfter, totalBefore);
});

test("top and bottom pinned cards both deduct cleanly and disable cleanly when showDeckOrder is false", () => {
  const deck = [card("X", "两张同卡", 2, 2), card("Y", "普通牌", 1, 1)];
  const top = [card("X", "两张同卡", 1, 1)];
  const bottom = [card("X", "两张同卡", 1, 1)];

  const split = partitionDeckByOrder(deck, top, bottom, true);
  assert.equal(split.topCards.length, 1);
  assert.equal(split.bottomCards.length, 1);
  assert.deepEqual(
    split.middleCards.map((c) => [c.cardId, c.remaining]),
    [["Y", 1]]
  );

  const disabled = partitionDeckByOrder(deck, top, bottom, false);
  assert.equal(disabled.topCards.length, 0);
  assert.equal(disabled.bottomCards.length, 0);
  assert.equal(disabled.middleCards, deck);
});
