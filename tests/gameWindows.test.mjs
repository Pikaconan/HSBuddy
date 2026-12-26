import assert from "node:assert/strict";
import test from "node:test";
import { replay } from "./measure-game-updates.mjs";

function fixture() {
  const deck = { id: "fixture", name: "Fixture", heroClass: "MAGE", format: 2, cards: [] };
  const summary = { activeDeckId: deck.id, suggestedDeckId: null, suggestedDeckName: null, inGame: false };
  const initial = {
    ...summary, phase: "IDLE", scene: "HUB", turn: 0, turnSecondsRemaining: 75, turnDuration: 75,
    playerDeck: [], playerHand: [], playerPlayed: [], opponentHand: [], opponentPlayed: [],
    activeSecrets: [], playerClass: "MAGE", opponentClass: "DRUID",
  };
  const live = { ...initial, inGame: true, phase: "PLAYING", scene: "GAMEPLAY", turn: 2 };
  return {
    deck, initial, summary, otherDecks: [{ ...deck, id: "other", name: "Other" }],
    scenarios: [
      { name: "start", frames: [live], summaries: [{ ...summary, inGame: true }] },
      { name: "timer", frames: [74, 73, 72].map(turnSecondsRemaining => ({ ...live, turnSecondsRemaining })), summaries: [] },
      { name: "end", frames: [initial], summaries: [summary] },
    ],
  };
}

test("main deck lock follows summaries while overlay keeps the full timer stream", async () => {
  await replay(fixture());
});

test("overlay panels preserve interactions, visibility and per-turn values", async () => {
  const trace = fixture();
  const live = {
    ...trace.scenarios[0].frames[0], isPlayerTurn: false,
    opponentBoardAttack: 17, opponentReadyAttack: 9, playerBoardAttack: 7, playerReadyAttack: 3,
    playerCounters: [{ id: "test", label: "测试计数", value: "4", tone: "active", details: ["计数详情"] }],
    activeDiscoverPool: {
      sourceCardId: "source", sourceName: "测试候选池", totalCount: 1, hitRatePercent: 100, candidates: [],
    },
    playerGraveyard: {
      deadMinions: [{ cardId: "minion", name: "测试随从", count: 2, cost: 2 }],
      castSpells: [], discardedCards: [], burnedCards: [],
    },
  };
  await replay(trace, async (page) => {
    const send = (name, value) => page.evaluate(
      ([event, json]) => window.replay([[event, json]]), [name, JSON.stringify(value)],
    );
    const count = (label) => page.getByText(label, { exact: true }).count();
    const moveTo = async (el) => {
      const box = await el.boundingBox();
      assert.ok(box);
      await send("overlay-cursor-pos", { inside: true, x: box.x + box.width / 2, y: box.y + box.height / 2 });
    };
    const update = (frame) => send("game-state-updated", frame);
    await update(live);
    await send("recorder-status-updated", { recording: true, elapsedSec: 125, fps: 60, codec: "h264" });
    await send("fps-metrics-updated", { gameFps: 58, low1Fps: 43 });
    for (const label of ["9", "7", "02:05", "58", "43"]) assert.equal(await count(label), 1, label);
    assert.equal(await count("测试候选池"), 0, "discover pool must not auto-popup on 3-choice");
    await moveTo(page.getByText("测试计数", { exact: true }));
    assert.equal(await count("• 计数详情"), 1);
    await send("overlay-cursor-pos", { inside: false });
    assert.equal(await count("• 计数详情"), 0);
    const grave = page.getByText("墓地 (2)", { exact: true });
    await moveTo(grave);
    await send("overlay-cursor-pos", { inside: false });
    assert.deepEqual(await page.evaluate(() => window.interactive), [true, false]);
    await grave.click({ timeout: 2000 });
    await page.getByText("测试随从", { exact: true }).waitFor({ timeout: 2000 });
    await update({ ...live, isPlayerTurn: true });
    assert.equal(await count("17"), 1);
    assert.equal(await count("3"), 1);
    await update(trace.initial);
    assert.equal(await count("我方场攻"), 0);
    await update(live);
    assert.equal(await count("测试随从"), 1);
    await update(trace.initial);
    await send("overlay-settings-updated", {
      revision: 2, overlayLocked: false,
      layout: {
        turnTimer: { x: 80, y: 40 }, playerDeck: { x: 180, y: 25 },
        opponentPanel: { x: 20, y: 25 }, secretPanel: { x: 300, y: 30 },
      },
    });
    assert.equal(await count("拖拽移动"), 9);
    // A web sync started before the unlock can deliver an older settings event later.
    await send("overlay-settings-updated", { revision: 1, overlayLocked: true });
    assert.equal(await count("拖拽移动"), 9, "stale settings must not undo an unlock");
    await page.getByText("回合计时与机制计数", { exact: true }).dispatchEvent("mousedown", {
      clientX: 85, clientY: 45,
    });
    await page.mouse.move(135, 75);
    await page.mouse.up();
    await page.waitForFunction(() => window.layoutPatches.length, null, { timeout: 3000 });
    assert.deepEqual(await page.evaluate(() => window.layoutPatches), [{ layout: { turnTimer: { x: 130, y: 70 } } }]);
    await page.keyboard.press("Escape");
    await page.getByText("拖拽移动", { exact: true }).first().waitFor({ state: "hidden", timeout: 2000 });
    assert.equal(await count("拖拽移动"), 0);
  });
});

test("mulligan uses the coin matchup and displays only playable opening cards", async () => {
  const trace = fixture();
  const card = { cardId: "opening", dbfId: 123, name: "起手样本", count: 1, cost: 1 };
  const coin = { ...card, cardId: "ART_COIN", dbfId: 456, name: "幸运币", cost: 0, isCoin: true };
  trace.mulligan = {
    guide: {
      sourceKey: "deck:fixture", coinMode: "coin", opponentClass: "DRUID",
      cards: [{ ...card, mulliganImpact: 3, mulliganSamples: 500 }],
    },
    exactMatch: true,
  };
  await replay(trace, async (page) => {
    const update = (frame) => page.evaluate(
      (json) => window.replay([["game-state-updated", json]]), JSON.stringify(frame),
    );
    await update({ ...trace.scenarios[0].frames[0], phase: "MULLIGAN", playerHand: [card, coin] });
    await page.getByText("必留", { exact: true }).waitFor({ timeout: 3000 });
    assert.equal(await page.evaluate(() => window.mulliganQueries.at(-1).coinMode), "coin");
    // Both cards appear in the hand, but only the non-coin card is repeated in the guide.
    assert.equal(await page.getByText(card.name, { exact: true }).count(), 2);
    assert.equal(await page.getByText(coin.name, { exact: true }).count(), 1);
    await update(trace.scenarios[0].frames[0]);
    assert.equal(await page.getByText("起手留牌建议", { exact: true }).count(), 0);
  });
});

const settingsEvent = (page, prefs) => page.evaluate(
  (value) => window.replay([["overlay-settings-updated", JSON.stringify(value)]]), prefs,
);
const unlocked = {
  revision: 2, recordingPrompted: true, overlayLocked: false, themeMode: "dark",
  layout: {
    turnTimer: { x: 80, y: 40 }, playerDeck: { x: 180, y: 25 },
    opponentPanel: { x: 20, y: 25 }, secretPanel: { x: 300, y: 30 },
  },
};

test("late startup and command replies cannot roll back newer settings in either window", async () => {
  const trace = { ...fixture(), deferRead: true, scenarios: [] };
  const start = async (page) => {
    await page.waitForFunction(() => window.readPending, null, { timeout: 3000 });
    await settingsEvent(page, unlocked);
    await page.evaluate(() => window.releaseRead());
    await page.evaluate(() => new Promise(requestAnimationFrame));
  };
  await replay(trace, async (page) => {
    await start(page);
    assert.equal(await page.getByText("拖拽移动", { exact: true }).count(), 9);
  }, async (page) => {
    await start(page);
    const dark = page.getByTitle("切换为深色模式");
    await page.waitForSelector('[title="切换为深色模式"][aria-checked="true"]', { timeout: 3000 });
    await page.evaluate(() => {
      window.delayWrite = new Promise((resolve) => { window.releaseWrite = resolve; });
    });
    await page.getByTitle("切换为浅色模式").click({ timeout: 3000 });
    await page.waitForFunction(() => window.revision === 3, null, { timeout: 3000 });
    await settingsEvent(page, { ...unlocked, revision: 4 });
    await page.evaluate(() => window.releaseWrite());
    await page.evaluate(() => new Promise(requestAnimationFrame));
    assert.equal(await dark.getAttribute("aria-checked"), "true");
    await page.evaluate(() => {
      for (const title of ["切换为浅色模式", "切换为深色模式", "切换为浅色模式"]) {
        document.querySelector('[title="' + title + '"]').click();
      }
    });
    await page.waitForSelector('[title="切换为浅色模式"][aria-checked="true"]', { timeout: 3000 });
    await page.waitForFunction(() => window.revision === 7, null, { timeout: 3000 });
    await settingsEvent(page, { ...unlocked, revision: 6 });
    assert.equal(await dark.getAttribute("aria-checked"), "false");
    await page.evaluate(() => window.replay([["pending-warning", JSON.stringify("队列重试中")]]));
    assert.equal(await page.getByText("队列重试中").count(), 1);
    await page.evaluate(() => window.replay([["pending-warning", "null"]]));
    assert.equal(await page.getByText("队列重试中").count(), 0);
  });
});

test("overlay flushes two drags on Esc, keeps reset after a delayed save and reports failed writes", async () => {
  await replay({ ...fixture(), scenarios: [] }, async (page) => {
    const drag = async (panel, x, y) => {
      const handle = page.getByText(panel, { exact: true }).first();
      await handle.dispatchEvent("mousedown", { clientX: 10, clientY: 10 }, { timeout: 2500 });
      await page.mouse.move(10 + x, 10 + y);
      await page.mouse.up();
    };
    await settingsEvent(page, unlocked);
    await drag("回合计时与机制计数", 40, 10);
    await drag("我方牌库", 20, 20);
    await page.keyboard.press("Escape");
    await page.waitForFunction(() => window.revision >= 4, null, { timeout: 3000 });
    assert.deepEqual(await page.evaluate(() => Object.assign({}, ...window.layoutPatches.map(p => p.layout))), {
      turnTimer: { x: 120, y: 50 }, playerDeck: { x: 200, y: 45 },
    });
    await settingsEvent(page, { ...unlocked, revision: 8 });
    await page.evaluate(() => {
      window.delayWrite = new Promise((resolve) => { window.releaseWrite = resolve; });
    });
    await drag("回合计时与机制计数", 10, 20);
    await page.waitForFunction(() => window.revision === 9, null, { timeout: 3000 });
    await page.getByText("重置位置", { exact: true }).click({ timeout: 2500 });
    await page.evaluate(() => window.releaseWrite());
    await page.waitForFunction(() => window.revision === 10, null, { timeout: 3000 });
    assert.equal(await page.evaluate(() => window.layoutPatches.at(-1).layout.turnTimer.y), 14);
    await page.evaluate(() => { window.failWrite = true; });
    await drag("回合计时与机制计数", 10, 20);
    await page.keyboard.press("Escape");
    await page.getByRole("alert").waitFor({ timeout: 3000 });
    assert.equal(await page.getByText("拖拽移动", { exact: true }).count(), 9);
    await page.evaluate(() => { window.failWrite = false; });
    await page.keyboard.press("Escape");
    await page.getByRole("alert").waitFor({ state: "hidden", timeout: 3000 });
    assert.equal(await page.getByText("拖拽移动", { exact: true }).count(), 0);
  });
});

test("deck filters, favorites and linked matchup records preserve the deck ID", async () => {
  const trace = fixture();
  trace.scenarios = [];
  trace.otherDecks[0] = { ...trace.otherDecks[0], format: 1, name: "星空", heroClass: "DRUID" };
  await replay(trace, undefined, async (page) => {
    page.setDefaultTimeout(10000);
    await page.evaluate(() => {
      window.filters = [];
      const invoke = window.__TAURI_INTERNALS__.invoke;
      window.__TAURI_INTERNALS__.invoke = async (command, args) => {
        if (command !== "query_matches") return invoke(command, args);
        const f = args.filter;
        window.filters.push(f);
        if (window.rejectQuery) throw new Error("offline");
        const matchups = [
          { opponentClass: "MAGE", games: 30, wins: 18, losses: 10, firstGames: 20, firstWins: 14, durationSec: 9000 },
          { opponentClass: "DRUID", games: 10, wins: 2, losses: 8, firstGames: 0, firstWins: 0, durationSec: 6000 },
        ];
        const totalCount = f.opponentClass ? 30 : 40;
        return {
          items: [{ id: "m1", playerClass: "MAGE", opponentClass: "MAGE", deckId: "other", deckName: "星空",
            gameFormat: "WILD", result: "WIN", wentFirst: true, durationSec: 360, playedAt: 101, turns: 5 }],
          totalCount, page: f.page, pageSize: 25, totalPages: 2, matchups,
          deckOptions: [{ key: "id:other", label: "星空", playerClass: "DRUID", count: 40 }],
        };
      };
    });
    const text = (name) => page.getByText(name, { exact: true });
    const pickOption = async (label, optionLabel, exact = false) => {
      await page.getByLabel(label, exact ? { exact: true } : undefined).click();
      await page.getByRole("option", { name: optionLabel, exact: true }).click();
    };
    const search = page.getByLabel("搜索卡组");
    await search.fill("星空 德鲁伊");
    assert.equal(await page.getByTitle("收藏卡组", { exact: true }).count(), 1);
    await page.getByTitle("收藏卡组", { exact: true }).click();
    await page.getByTitle("取消收藏卡组").waitFor();
    await search.clear();
    await text("只看收藏").click();
    assert.equal(await text("对阵分析").count(), 1);
    await pickOption("卡组模式", "标准");
    await text("清空筛选").click();
    await pickOption("卡组排序", "收藏优先 · 最近更新");
    await page.getByTitle("删除卡组", { exact: true }).first().click();
    await text("确认删除").waitFor();
    await text("取消").click();
    await text("对阵分析").first().click();
    const panel = page.getByRole("region", { name: "对阵分析" });
    await panel.getByText("全部对手 · 40 局").waitFor();
    assert.equal(await page.getByLabel("战绩卡组").getAttribute("data-value"), "id:other");
    await panel.getByText("20 胜 · 18 负 · 2 平").waitFor();
    await text("下一页").click();
    await page.waitForFunction(() => window.filters.at(-1).page === 2);
    await panel.getByRole("button", { name: /法师/ }).click();
    await panel.getByText("对阵法师 · 30 局").waitFor();
    await panel.getByText("70.0%", { exact: true }).waitFor();
    await pickOption("先后手", "后手", true);
    await text("近30天").click();
    await page.waitForFunction(() => window.filters.at(-1).sinceTs > 0);
    const last = await page.evaluate(() => window.filters.at(-1));
    assert.equal(last.opponentClass, "MAGE");
    assert.equal(last.deckId, "id:other");
    assert.equal(last.wentFirst, false);
    assert.equal(last.page, 1);
    await page.evaluate(() => { window.rejectQuery = true; });
    await text("重置筛选").click();
    await text("重试").waitFor();
    assert.equal(await panel.count(), 0);
    await page.evaluate(() => { window.rejectQuery = false; });
    await text("重试").click();
    await panel.getByText("全部对手 · 40 局").waitFor();
    const reset = await page.evaluate(() => window.filters.at(-1));
    for (const key of ["deckId", "opponentClass", "wentFirst", "sinceTs"]) assert.equal(reset[key], null);
    await text("卡组库").click();
    await page.getByTitle("取消收藏卡组").waitFor();
  });
});

test("overlay profiles handle duplicate names, write failures and stale pending drags", async () => {
  const prefs = { ...unlocked, overlayScale: 1, overlayOpacity: 0.8, overlayBlur: 12,
    overlayTheme: "dark", recordingMaxCount: 10, overlayProfiles: [], layoutEpoch: 0 };
  await replay({ ...fixture(), scenarios: [] }, async (page) => {
    await settingsEvent(page, prefs);
    const drag = async () => {
      await page.getByText("回合计时与机制计数", { exact: true }).first()
        .dispatchEvent("mousedown", { clientX: 10, clientY: 10 }, { timeout: 3000 });
      await page.mouse.move(50, 20);
      await page.mouse.up();
    };
    await drag();
    await settingsEvent(page, { ...prefs, revision: 8, layoutEpoch: 1,
      layout: { ...prefs.layout, turnTimer: { x: 400, y: 130 } } });
    await page.waitForTimeout(320);
    assert.equal(await page.evaluate(() => window.layoutPatches.length), 0);
    await drag();
    await page.waitForFunction(() => window.layoutPatches.length > 0, null, { timeout: 3000 });
    assert.deepEqual(await page.evaluate(() => window.layoutPatches[0]), {
      layoutEpoch: 1, layout: { turnTimer: { x: 440, y: 140 } },
    });
  }, async (page) => {
    page.setDefaultTimeout(10000);
    await settingsEvent(page, prefs);
    await page.evaluate((settings) => {
      const invoke = window.__TAURI_INTERNALS__.invoke;
      window.actions = [];
      window.__TAURI_INTERNALS__.invoke = async (command, args) => {
        if (command !== "manage_overlay_profile") return invoke(command, args);
        if (window.rejectProfile) throw new Error("test failure");
        window.actions.push(args.action);
        if (args.action === "save") settings.overlayProfiles.push({ name: args.name, overlayTheme: "dark",
          overlayOpacity: 0.8, overlayScale: 1, overlayBlur: 12, layout: settings.layout });
        if (args.action === "delete") settings.overlayProfiles = [];
        settings.revision++;
        return structuredClone(settings);
      };
    }, prefs);
    const text = (name) => page.getByText(name, { exact: true });
    await text("系统设置").click();
    const input = page.getByLabel("浮窗方案名称");
    await input.fill("  笔记本  ");
    await text("保存当前").click();
    await text("笔记本").waitFor();
    await input.fill("笔记本");
    assert.ok(await text("保存当前").isDisabled());
    await input.clear();
    await text("覆盖").click();
    await text("确认覆盖").click();
    await page.evaluate(() => { window.rejectProfile = true; });
    await text("应用").click();
    await page.getByText(/应用失败/).waitFor();
    await page.evaluate(() => { window.rejectProfile = false; });
    await text("应用").click();
    await page.getByText(/已应用/).waitFor();
    await page.getByTitle("删除方案 笔记本").click();
    await text("确认删除").click();
    await text("笔记本").waitFor({ state: "detached" });
    assert.deepEqual(await page.evaluate(() => window.actions), ["save", "replace", "apply", "delete"]);
  });
});
