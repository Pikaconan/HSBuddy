import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import {
  findDeckStatById,
  formatAvgDurationZh,
  formatDeckRecord,
  isSameDeckStat,
  matchActiveDeckStat,
} from "../src/lib/deckRecord.ts";

function makeStat(overrides = {}) {
  return {
    deckId: "deck-1",
    deckName: "测试卡组",
    playerClass: "WARRIOR",
    wins: 12,
    losses: 8,
    ties: 0,
    winRate: 60,
    ...overrides,
  };
}

test("formatDeckRecord hides null, undefined, and 0-game stats and guards deckId mismatch", () => {
  assert.equal(formatDeckRecord(null), null);
  assert.equal(formatDeckRecord(undefined), null);
  assert.equal(
    formatDeckRecord(makeStat({ wins: 0, losses: 0, ties: 0, winRate: 0 })),
    null
  );
  assert.equal(
    formatDeckRecord(makeStat({ wins: -3, losses: 0, ties: 0, winRate: 0 })),
    null
  );

  // Anti-flash cross-deck guard
  const deckAStat = makeStat({ deckId: "deck-a", wins: 9, losses: 1, winRate: 90 });
  assert.equal(matchActiveDeckStat("deck-a", deckAStat), deckAStat);
  assert.equal(matchActiveDeckStat("deck-b", deckAStat), null);
  assert.equal(matchActiveDeckStat(null, deckAStat), null);
  assert.equal(matchActiveDeckStat("deck-a", null), null);
});

test("formatDeckRecord unifies W-L(-T) recordText and fixed-1dp winRateText across boundaries", () => {
  // 100% pure win
  const pureWin = formatDeckRecord(makeStat({ wins: 5, losses: 0, ties: 0, winRate: 100 }));
  assert.ok(pureWin);
  assert.equal(pureWin.totalGames, 5);
  assert.equal(pureWin.isWinning, true);
  assert.equal(pureWin.recordText, "5-0");
  assert.equal(pureWin.winRateText, "100.0%");

  // 0% pure loss
  const pureLoss = formatDeckRecord(makeStat({ wins: 0, losses: 4, ties: 0, winRate: 0 }));
  assert.ok(pureLoss);
  assert.equal(pureLoss.totalGames, 4);
  assert.equal(pureLoss.isWinning, false);
  assert.equal(pureLoss.recordText, "0-4");
  assert.equal(pureLoss.winRateText, "0.0%");

  // Exact 50% boundary -> emerald (isWinning === true)
  const even = formatDeckRecord(makeStat({ wins: 6, losses: 6, ties: 0, winRate: 50 }));
  assert.ok(even);
  assert.equal(even.isWinning, true);
  assert.equal(even.recordText, "6-6");
  assert.equal(even.winRateText, "50.0%");

  // Below 50% -> rose (isWinning === false)
  const sub50 = formatDeckRecord(makeStat({ wins: 4, losses: 5, ties: 0, winRate: 44.4444 }));
  assert.ok(sub50);
  assert.equal(sub50.isWinning, false);
  assert.equal(sub50.recordText, "4-5");
  assert.equal(sub50.winRateText, "44.4%");

  // With ties: 3-1-1 -> 60.0%
  const withTies = formatDeckRecord(
    makeStat({ wins: 3, losses: 1, ties: 1, winRate: (3 / 5) * 100 })
  );
  assert.ok(withTies);
  assert.equal(withTies.totalGames, 5);
  assert.equal(withTies.isWinning, true);
  assert.equal(withTies.recordText, "3-1-1");
  assert.equal(withTies.winRateText, "60.0%");
  assert.equal(withTies.overlayTitle, "当前卡组战绩：3胜 1负 1平（胜率 60.0%，共 5 局）");
});

test("formatDeckRecord preserves full Chinese hover tooltip text with avgTurns and avgDurationSec", () => {
  assert.equal(formatAvgDurationZh(0), null);
  assert.equal(formatAvgDurationZh(45), "45秒");
  assert.equal(formatAvgDurationZh(425), "7分05秒");

  const full = formatDeckRecord(
    makeStat({
      wins: 3,
      losses: 1,
      ties: 0,
      winRate: 75,
      avgTurns: 8.4,
      avgDurationSec: 425,
    })
  );
  assert.ok(full);
  assert.equal(full.overlayTitle, "当前卡组战绩：3胜 1负（胜率 75.0%，共 4 局）");
  assert.equal(
    full.libraryTitle,
    "3胜 1负 · 胜率 75.0% · 共 4 局 · 场均 8.4 回合 · 场均 7分05秒"
  );

  const plain = formatDeckRecord(makeStat({ wins: 3, losses: 1, ties: 0, winRate: 75 }));
  assert.ok(plain);
  assert.equal(plain.libraryTitle, "3胜 1负 · 胜率 75.0% · 共 4 局");

  const list = [makeStat({ deckId: "a" }), makeStat({ deckId: "b", wins: 9 })];
  assert.equal(findDeckStatById(list, "b")?.wins, 9);
  assert.equal(findDeckStatById(list, "missing"), null);
  assert.equal(findDeckStatById(list, null), null);
  assert.equal(isSameDeckStat(list[0], makeStat({ deckId: "a" })), true);
  assert.equal(isSameDeckStat(list[0], list[1]), false);
});

test("OverlayApp, PlayerPanel, and DeckLibrary use unified W-L + pill style and second-row overlay layout", () => {
  const overlaySrc = readFileSync("src/overlay/OverlayApp.tsx", "utf8");
  assert.match(overlaySrc, /deckStatsReqSeqRef/);
  assert.match(overlaySrc, /api\s*\.\s*getMatchStats\(null\)/);
  assert.match(overlaySrc, /events\.onMatchesUpdated\(\(\) => \{\s*refreshActiveDeckStats\(\);\s*\}\)/);
  assert.match(overlaySrc, /<PlayerPanel \{\.\.\.trackingPanels\} activeDeckStats=\{activeDeckStats\} \/>/);

  const playerSrc = readFileSync("src/overlay/PlayerPanel.tsx", "utf8");
  assert.match(playerSrc, /import \{ formatDeckRecord, matchActiveDeckStat \} from "\.\.\/lib\/deckRecord"/);
  assert.match(playerSrc, /matchActiveDeckStat\(state\?\.activeDeckId, activeDeckStats\)/);
  assert.match(playerSrc, /title=\{deckRecord\.overlayTitle\}/);
  // Second row inside header with dual equal-height h-5 rounded-full px-2 pills
  assert.match(playerSrc, /className="mt-1 flex items-center gap-1\.5 whitespace-nowrap text-\[11px\] font-mono leading-none tabular-nums"/);
  assert.match(playerSrc, /inline-flex h-5 items-center rounded-full border border-white\/15 bg-white\/\[0\.07\] px-2 font-semibold leading-none/);
  assert.match(playerSrc, /inline-flex h-5 items-center rounded-full border px-2 font-semibold leading-none/);
  assert.match(playerSrc, /\{deckRecord\.winRateText\}/);
  assert.equal(playerSrc.includes("{deckRecord.wins}胜"), false);
  assert.equal(playerSrc.includes("{deckRecord.losses}负"), false);

  const deckSrc = readFileSync("src/components/DeckLibrary.tsx", "utf8");
  assert.match(deckSrc, /import \{ formatDeckRecord \} from "\.\.\/lib\/deckRecord"/);
  assert.match(deckSrc, /title=\{deckRecord\.libraryTitle\}/);
  assert.match(deckSrc, /text-emerald-700 dark:text-emerald-300/);
  assert.match(deckSrc, /text-rose-700 dark:text-rose-300/);
  assert.match(deckSrc, /inline-flex h-5 items-center rounded-full border border-\[var\(--border\)\] bg-\[var\(--bg-subtle\)\] px-2 font-semibold leading-none/);
  assert.match(deckSrc, /inline-flex h-5 items-center rounded-full border px-2 font-semibold leading-none/);
  assert.match(deckSrc, /\{deckRecord\.winRateText\}/);
  assert.equal(deckSrc.includes("{deckRecord.wins}胜"), false);
  assert.equal(deckSrc.includes("{deckRecord.losses}负"), false);
  assert.equal(deckSrc.includes("{deckRecord.totalGames}局"), false);
  assert.match(deckSrc, /暂无战绩/);
});
