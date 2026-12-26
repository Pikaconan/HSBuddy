import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import {
  HIGHLANDER_DUPLICATE_BANNER_TOOLTIP,
  resolveDeckStatusBanner,
} from "../src/lib/deckStatusBanner.ts";
import { replay } from "./measure-game-updates.mjs";

test("non-highlander decks never render a top duplicate banner even with generated duplicates", () => {
  // Normal constructed 2-ofs only -> hidden
  assert.equal(
    resolveDeckStatusBanner(
      {
        isHighlanderDeck: false,
        hasDuplicates: true,
        duplicates: [
          { cardId: "CORE_EX1_606", name: "盾牌格挡", count: 2, isGenerated: false },
          { cardId: "CORE_EX1_407", name: "绝命乱斗", count: 2, isGenerated: false },
        ],
      },
      { showHighlanderAlert: true, inGame: true }
    ),
    null
  );

  // Empty duplicates -> hidden
  assert.equal(
    resolveDeckStatusBanner(
      { isHighlanderDeck: false, hasDuplicates: false, duplicates: [] },
      { showHighlanderAlert: true, inGame: true }
    ),
    null
  );

  // Even if generated duplicates (e.g. plagues/bombs or Hogger copies) exist in payload -> still hidden!
  assert.equal(
    resolveDeckStatusBanner(
      {
        isHighlanderDeck: false,
        hasDuplicates: true,
        duplicates: [
          { cardId: "TTN_454t", name: "冰霜疫病", count: 2, isGenerated: true },
          { cardId: "DAL_060t", name: "炸弹", count: 3, isGenerated: true },
        ],
      },
      { showHighlanderAlert: true, inGame: true }
    ),
    null
  );
});

test("highlander banner shows ready state or top two duplicates with accurate tooltip and respects settings/inGame gate", () => {
  const ready = resolveDeckStatusBanner(
    { isHighlanderDeck: true, hasDuplicates: false, duplicates: [] },
    { showHighlanderAlert: true, inGame: true }
  );
  assert.ok(ready);
  assert.equal(ready.tone, "ready");
  assert.equal(ready.summaryText, "✦ 当前牌库无重复");
  assert.equal(ready.title, undefined);

  const duplicated = resolveDeckStatusBanner(
    {
      isHighlanderDeck: true,
      hasDuplicates: true,
      duplicates: [
        { cardId: "TTN_454t", name: "冰霜疫病", count: 3, isGenerated: true },
        { cardId: "LEG_A", name: "传奇甲", count: 2, isGenerated: true },
        { cardId: "LEG_B", name: "传奇乙", count: 2, isGenerated: false },
      ],
    },
    { showHighlanderAlert: true, inGame: true }
  );
  assert.ok(duplicated);
  assert.equal(duplicated.tone, "alert");
  assert.deepEqual(
    duplicated.items.map((d) => d.cardId),
    ["TTN_454t", "LEG_A"]
  );
  assert.equal(duplicated.summaryText, "牌库有重复 · 冰霜疫病×3、传奇甲×2");
  assert.equal(
    duplicated.title,
    "当前剩余牌库含重复牌（仅影响实时检测牌库的宇宙效果，构筑时判定的宇宙牌不受影响）"
  );
  assert.equal(duplicated.title, HIGHLANDER_DUPLICATE_BANNER_TOOLTIP);

  // Respects toggle and inGame gate
  assert.equal(
    resolveDeckStatusBanner(
      { isHighlanderDeck: true, hasDuplicates: false, duplicates: [] },
      { showHighlanderAlert: false, inGame: true }
    ),
    null
  );
  assert.equal(
    resolveDeckStatusBanner(
      { isHighlanderDeck: true, hasDuplicates: false, duplicates: [] },
      { showHighlanderAlert: true, inGame: false }
    ),
    null
  );
});

test("PlayerPanel, SettingsPage, and OverlayApp enforce Highlander-only accurate wording and overlay-only contextmenu block", async () => {
  const playerSrc = readFileSync("src/overlay/PlayerPanel.tsx", "utf8");
  assert.match(playerSrc, /import\s+\{\s*resolveDeckStatusBanner\s*\}\s+from\s+"\.\.\/lib\/deckStatusBanner"/);
  assert.match(playerSrc, /resolveDeckStatusBanner\(state\?\.deckStatus,/);
  assert.match(playerSrc, /title=\{deckStatusBanner\.title\}/);
  assert.equal(playerSrc.includes("hasGeneratedDuplicate"), false);
  assert.equal(playerSrc.includes("宇宙失效"), false);
  assert.equal(playerSrc.includes("牌库重复 ·"), false);

  const bannerSrc = readFileSync("src/lib/deckStatusBanner.ts", "utf8");
  assert.equal(bannerSrc.includes("宇宙失效"), false);
  assert.equal(bannerSrc.includes("宇宙就绪"), false);

  const settingsSrc = readFileSync("src/components/SettingsPage.tsx", "utf8");
  assert.match(settingsSrc, /title="宇宙套牌牌库重复提醒"/);
  assert.match(
    settingsSrc,
    /description="识别宇宙套牌后在牌库顶部实时提示当前牌库有无重复牌（供实时检测牌库的宇宙效果参考，构筑时判定的宇宙牌不受局内塞牌影响）"/
  );
  assert.equal(settingsSrc.includes("宇宙失效"), false);

  const overlaySrc = readFileSync("src/overlay/OverlayApp.tsx", "utf8");
  assert.match(overlaySrc, /const onContextMenu = \(e: MouseEvent\) => \{\s*e\.preventDefault\(\);\s*\};/);
  assert.match(overlaySrc, /window\.addEventListener\("contextmenu", onContextMenu, \{ capture: true \}\)/);
  assert.match(overlaySrc, /window\.removeEventListener\("contextmenu", onContextMenu, true\)/);

  const mainSrc = readFileSync("src/App.tsx", "utf8");
  assert.equal(mainSrc.includes("contextmenu"), false, "main window must keep default context menu for debugging");

  // Real Chromium verification: overlay suppresses contextmenu while main window leaves it uncanceled.
  const deck = { id: "ctx-deck", name: "Ctx", heroClass: "WARRIOR", format: 2, cards: [] };
  const summary = { activeDeckId: deck.id, suggestedDeckId: null, suggestedDeckName: null, inGame: false };
  const initial = {
    ...summary,
    phase: "IDLE",
    scene: "HUB",
    turn: 0,
    turnSecondsRemaining: 75,
    turnDuration: 75,
    playerDeck: [],
    playerHand: [],
    playerPlayed: [],
    opponentHand: [],
    opponentPlayed: [],
    activeSecrets: [],
    playerClass: "WARRIOR",
    opponentClass: "MAGE",
  };
  await replay(
    { deck, initial, summary, otherDecks: [], scenarios: [] },
    async (overlayPage) => {
      const overlayDispatched = await overlayPage.evaluate(() => {
        const ev = new MouseEvent("contextmenu", { bubbles: true, cancelable: true });
        document.body.dispatchEvent(ev);
        return ev.defaultPrevented;
      });
      assert.equal(overlayDispatched, true, "overlay must prevent default contextmenu");
    },
    async (mainPage) => {
      const mainDispatched = await mainPage.evaluate(() => {
        const ev = new MouseEvent("contextmenu", { bubbles: true, cancelable: true });
        document.body.dispatchEvent(ev);
        return ev.defaultPrevented;
      });
      assert.equal(mainDispatched, false, "main window must NOT prevent default contextmenu");
    }
  );
});
