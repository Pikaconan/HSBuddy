import assert from "node:assert/strict";
import test from "node:test";
import {
  buildActiveFilterChips,
  cardClassList,
  countAdvancedFilters,
  expandRuneTokens,
  findDecksUsingCard,
} from "../src/lib/cardMetadata.ts";

test("findDecksUsingCard aggregates main and sideboard counts sorted by updatedAt", () => {
  const decks = [
    {
      id: "old",
      name: "旧法师",
      heroClass: "MAGE",
      format: 2,
      deckCode: "AAEC",
      cards: [{ dbfId: 315, count: 2 }],
      createdAt: 1,
      updatedAt: 100,
    },
    {
      id: "new-etc",
      name: "带牛的卡组",
      heroClass: "WARRIOR",
      format: 1,
      deckCode: "AAEBA",
      cards: [
        { dbfId: 90749, count: 1 },
        { dbfId: 315, count: 1, sideboardOwner: 90749 },
      ],
      createdAt: 2,
      updatedAt: 200,
    },
    {
      id: "other",
      name: "无关联卡组",
      heroClass: "HUNTER",
      format: 2,
      deckCode: "AAEC",
      cards: [{ dbfId: 662, count: 2 }],
      createdAt: 3,
      updatedAt: 300,
    },
  ];

  const hits = findDecksUsingCard(decks, 315);
  assert.equal(hits.length, 2);
  assert.equal(hits[0].deck.id, "new-etc");
  assert.equal(hits[0].count, 1);
  assert.equal(hits[0].inSideboard, true);
  assert.equal(hits[1].deck.id, "old");
  assert.equal(hits[1].count, 2);
  assert.equal(hits[1].inSideboard, false);
});

test("expandRuneTokens and cardClassList normalize Death Knight runes and multi-class cards", () => {
  const runes = expandRuneTokens({ blood: 1, frost: 2, unholy: 0 });
  assert.deepEqual(
    runes.map((r) => r.code),
    ["BLOOD", "FROST", "FROST"]
  );
  assert.deepEqual(expandRuneTokens(null), []);

  assert.deepEqual(cardClassList("DRUID", ["druid", "mage", "DRUID"]), ["DRUID", "MAGE"]);
  assert.deepEqual(cardClassList("neutral", []), ["NEUTRAL"]);
});

test("buildActiveFilterChips and countAdvancedFilters reflect active filter dimensions", () => {
  const filter = {
    format: "standard",
    search: "龙 发现",
    classes: ["MAGE"],
    costs: [7],
    sets: ["EMERALD_DREAM"],
    rarities: ["LEGENDARY"],
    mechanics: ["DISCOVER"],
    runes: ["FROST"],
    attackMin: 5,
    healthMax: 8,
    includeUncollectible: true,
  };
  const facets = {
    totalInScope: 100,
    sets: [{ code: "EMERALD_DREAM", labelZh: "漫游翡翠梦境", isStandard: true, count: 145 }],
    races: [],
    spellSchools: [],
    mechanics: [],
    rarities: [],
    cardTypes: [],
  };

  assert.equal(countAdvancedFilters(filter), 7);
  const chips = buildActiveFilterChips(filter, facets);
  assert.ok(chips.some((c) => c.label === "搜索：龙 发现"));
  assert.ok(chips.some((c) => c.label === "职业：法师"));
  assert.ok(chips.some((c) => c.label === "费用：7+"));
  assert.ok(chips.some((c) => c.label === "系列：漫游翡翠梦境"));
  assert.ok(chips.some((c) => c.label === "攻击力：5–∞"));
  assert.ok(chips.some((c) => c.label === "生命/耐久：0–8"));
  assert.ok(chips.some((c) => c.group === "includeUncollectible"));
});
