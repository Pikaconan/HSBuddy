// Vite alias for the desktop bridge, used only while capturing the promo.
const range = (n, fn) => Array.from({ length: n }, (_, i) => fn(i));
const now = 1797501600;
const classes =
  "MAGE HUNTER ROGUE WARRIOR SHAMAN PALADIN DRUID PRIEST WARLOCK DEMONHUNTER DEATHKNIGHT".split(" ");
const names = "节奏法 星辰猎 奇迹贼 防战 元素萨 圣契骑 跳费德 控制牧 手牌术 快攻瞎 冰霜死骑".split(" ");
const cards =
  "奥术飞弹 法力浮龙 镜像 寒冰箭 巫师学徒 奥术智慧 寒冰护体 法术反制 镜像实体 火球术 水元素 变形术 暴风雪 烈焰风暴 炎爆术"
    .split(" ")
    .map((name, i) => ({
      dbfId: i + 1,
      cardId: "DEMO_" + i,
      name,
      cost: [1, 1, 1, 2, 2, 3, 3, 3, 3, 4, 4, 4, 6, 7, 10][i],
      rarity: ["COMMON", "RARE", "EPIC"][i % 3],
      count: 2,
      remaining: 2,
      cardClass: "MAGE",
      text: "",
      generated: false,
      mulliganImpact: [3.2, 2.7, 1.5, 0.4, 1.8, 0.9, -1.2, -0.3, 0.1, -1.6, 0.2, -2.1, -2.4, -2.5, -3.1][
        i
      ],
      keptImpact: 2.1 - i * 0.35,
      drawnImpact: 1.5 - i * 0.2,
      mulliganSamples: 1852 - i * 24,
      keptSamples: 916 - i * 36,
      drawnSamples: 2541 - i * 22,
    }));
const decks = names.map((name, i) => ({
  id: "deck" + i,
  name,
  nameZh: name,
  rawName: name,
  heroClass: classes[i],
  format: 2,
  deckCode: "AAECAf0EAo27AxDRA+EHjLkDIo7NA/fNA9DOA+jhA4zhA4fkA5boAwAA",
  cards,
  createdAt: now,
  updatedAt: now,
  hsguruDeckId: String(10500 + i),
  totalCards: 30,
  dustCost: 4600 + 160 * i,
  winrate: 56.2 - i * 0.63,
  games: 18450 - i * 1250,
  avgTurns: 8.3,
  manaCurve: [0, 6, 4, 8, 6, 0, 2, 4],
  tier: "T" + (1 + Math.floor(i / 3)),
  popularity: 14 - i,
}));
const guide = {
  sourceKey: "deck:10500",
  deckIdNum: "10500",
  format: 2,
  rankBracket: "diamond_to_legend",
  coinMode: "all",
  opponentClass: "ALL",
  cards,
  fetchedAt: now,
};
const pos = (x, y) => ({ x, y });
let settings = {
  themeMode: "light",
  locale: "zhCN",
  overlayTheme: "dark",
  overlayScale: 1,
  overlayOpacity: 0.94,
  overlayBlur: 10,
  fpsMonitorEnabled: false,
  fpsMonitorAlwaysVisible: false,
  overlayLocked: true,
  recordingPrompted: true,
  recordingEnabled: true,
  recordingMaxCount: 50,
  recordingQuality: "1080p60",
  recordingCodec: "h264",
  recordingDir: "",
  ffmpegPath: "",
  autoFollowHearthstone: true,
  clipboardWatch: true,
  bnetSyncRegion: true,
  bnetMaskEmail: true,
  mulliganRank: guide.rankBracket,
  showGraveyardTab: true,
  showCounters: true,
  showDiscoverPool: true,
  showMulliganGuide: true,
  layout: {
    playerDeck: pos(1002, 24),
    opponentPanel: pos(20, 24),
    turnTimer: pos(535, 14),
    playerAttack: pos(868, 458),
    opponentAttack: pos(868, 154),
    mulliganGuide: pos(430, 195),
    secretPanel: pos(304, 275),
    discoverPool: pos(575, 275),
  },
};
const imported = true;
const snapshot = (phase = "IDLE", left = 20, attack = 10, time = 38, extras = 0) => ({
  inGame: phase !== "IDLE",
  phase,
  scene: "GAMEPLAY",
  gameFormat: "STANDARD",
  turn: phase === "MULLIGAN" ? 0 : extras ? 9 : time === 38 ? 7 : 8,
  isPlayerTurn: phase === "MULLIGAN" || extras > 0 || time === 38,
  turnDuration: 75,
  turnSecondsRemaining: time,
  wentFirst: true,
  playerName: "Buddy",
  opponentName: "Nova",
  playerClass: "MAGE",
  opponentClass: "MAGE",
  activeDeckId: imported ? "deck0" : "deck1",
  activeDeckName: names[imported ? 0 : 1],
  playerDeck: cards.map((c, i) => ({ ...c, remaining: i < 30 - left ? 1 : 2 })),
  playerHand:
    phase === "MULLIGAN"
      ? [0, 3, 9].map((i) => ({ ...cards[i], count: 1 }))
      : [cards[0], cards[3], cards[5], cards[7], cards[9], cards[10]].slice(0, 25 - left),
  playerPlayed: [1, 2, 4, 6, 8].map((i) => ({ ...cards[i], count: 1 })),
  playerDeckCount: left,
  playerHandCount: 25 - left,
  drawProbOne: 100 / left,
  drawProbTwo: 200 / left,
  playerGraveyard: {
    deadMinions: [1, 4].map((i) => ({ ...cards[i], count: 1 })),
    castSpells: [2, 6, 8].map((i) => ({ ...cards[i], count: 1 })),
    discardedCards: [],
    burnedCards: [],
  },
  opponentHand: ["MULLIGAN", "DRAW", "GENERATED", "BOUNCED", "COPIED", "DRAW"].map((originKind, i) => ({
    entityId: i,
    originKind,
    zonePosition: i + 1,
    turnAcquired: [0, 2, 3, 5, 6, 8][i],
    isMulligan: !i,
    isGenerated: i === 2,
  })),
  opponentPlayed: cards.slice(2, 7).map((c) => ({ ...c, count: 1 })),
  opponentDeckCount: 19,
  playerBoardAttack: 5,
  playerReadyAttack: 5,
  opponentBoardAttack: 10,
  opponentReadyAttack: attack,
  activeSecrets: extras
    ? [
        {
          entityId: 35,
          heroClass: "MAGE",
          turnPlayed: 6,
          candidates: [6, 7, 8].map((i, k) => ({
            ...cards[i],
            excluded: k === 1 && extras > 1,
            excludeReason: k === 1 && extras > 1 ? "施放法术后未触发" : null,
          })),
        },
      ]
    : [],
  playerCounters: extras
    ? [{ id: "infuse", label: "灌注", value: String(extras + 1), details: [], tone: "emerald" }]
    : [],
  activeDiscoverPool:
    extras === 2
      ? {
          sourceName: "法术发现",
          ruleLabel: "法师法术",
          totalCount: 6,
          hitRatePercent: 50,
          isDiscover: true,
          isStandardPool: true,
          candidates: [0, 2, 3, 5, 7, 9].map((i) => cards[i]),
        }
      : null,
});
const markers = range(13, (i) => ({
  phase: i ? "PLAYING" : "MULLIGAN",
  turn: i,
  isPlayerTurn: !!(i % 2),
  offsetSec: i * 30,
  label: i ? "回合 " + i + (i % 2 ? " · 我方" : " · 对手") : "对局开始",
}));
const matches = range(10, (i) => ({
  id: "m" + i,
  deckId: "deck0",
  deckName: names[0],
  opponentClass: classes[i],
  opponentName: ["Nova", "Echo", "June", "Rin", "Lumi", "Blue", "Mars", "Leo", "Sunny", "Rain"][i],
  playerClass: "MAGE",
  gameFormat: "STANDARD",
  wentFirst: !(i % 2),
  result: i % 3 === 1 ? "LOSS" : "WIN",
  turns: 12,
  durationSec: 390,
  playedAt: now - i * 550,
  recording: {
    id: "r" + i,
    matchId: "m" + i,
    filePath: "HSBuddy.mp4",
    fileSizeBytes: 358145213,
    durationSec: 390,
    width: 1920,
    height: 1080,
    fps: 60,
    hasAudio: true,
    markers,
    createdAt: now - i * 550,
  },
}));
const record = (wins, totalGames) => ({
  wins,
  totalGames,
  losses: totalGames - wins,
  ties: 0,
  winRate: (100 * wins) / totalGames,
  avgDurationSec: 390,
  totalDurationSec: 390 * totalGames,
  avgTurns: 12,
});
const overall = record(72, 120);
const stats = {
  ...overall,
  firstWinRate: 63.3,
  coinWinRate: 56.7,
  byFormat: [{ ...overall, gameFormat: "STANDARD" }],
  byDeck: [{ ...overall, deckId: "deck0", deckName: names[0], playerClass: "MAGE" }],
  byOpponentClass: classes.map((opponentClass, i) => ({
    ...record([7, 6, 8, 5, 9, 4, 7, 6, 5, 8, 7][i], i ? 11 : 10),
    opponentClass,
  })),
};
const report = {
  days: 7,
  gameFormat: "STANDARD",
  duration: {
    ...overall,
    avgWinDurationSec: 348,
    avgLossDurationSec: 453,
    avgSecPerTurn: 32.5,
    fastestMatchSec: 107,
    longestMatchSec: 986,
  },
  session: {
    todayGames: 10,
    todayWins: 7,
    todayLosses: 3,
    todayTies: 0,
    todayWinRate: 70,
    todayDurationSec: 3900,
    todayAvgDurationSec: 390,
    todayTopDeckName: names[0],
    sessionGames: 10,
    sessionWins: 7,
    sessionLosses: 3,
    sessionTies: 0,
    sessionWinRate: 70,
    sessionDurationSec: 3900,
    currentStreak: 1,
    bestWinStreak: 5,
    worstLossStreak: 2,
  },
  daily: range(7, (i) => ({
    ...record([7, 11, 8, 15, 10, 14, 7][i], [15, 18, 16, 22, 19, 20, 10][i]),
    date: "2026-12-" + (11 + i),
    topDeckName: names[0],
  })),
  byTimeBucket: [],
};
const accounts = ["CN", "US"].map((region, i) => ({
  id: "a" + i,
  accountEmail: (i ? "nova" : "demo") + i + "@example.com",
  displayName: "账号 " + (i + 1),
  region,
  isCurrent: !i,
  createdAt: now,
  updatedAt: now,
}));
const status = {
  active: true,
  visible: false,
  enhancedStyle: true,
  translateZh: true,
  enNameCount: 12360,
  currentUrl: "https://www.hsguru.com/decks",
  cfChallenge: false,
};
const hooks = new Map();
export const events = new Proxy(
  {},
  {
    get: (_, key) => async (fn) => {
      const wrapped = (x) => fn(x);
      hooks.set(key, wrapped);
      return () => {
        if (hooks.get(key) === wrapped) hooks.delete(key);
      };
    },
  },
);
const emit = (key, data) => hooks.get(key)?.(data);
window.playState = (...args) => emit("onGameState", snapshot(...args));
export const installFrontendErrorLogging = () => {};
export const recordingStreamUrl = () => "/promo/cache/placeholder.webm";
const meta = () => ({
  updatedAt: now,
  sourceUrl: status.currentUrl,
  cfChallenge: false,
  decks,
  archetypes: decks,
});
const methods = {
  getSettings: () => settings,
  patchSettings: (p) => {
    settings = { ...settings, ...p };
    emit("onSettingsUpdated", settings);
    return settings;
  },
  getGameState: () => snapshot(imported && location.pathname.includes("overlay") ? "PLAYING" : "IDLE"),
  isHearthstoneRunning: () => false,
  getLogConfigStatus: () => ({
    configured: true,
    exists: true,
    path: "Hearthstone/log.config",
    missingSections: [],
  }),
  getCardDbStatus: () => ({ cardCount: 16385, locale: "zhCN", source: "HearthstoneJSON" }),
  getRecorderStatus: () => ({ recording: false }),
  getFpsMetrics: () => ({ monitoring: false, gameFps: 60, low1Fps: 58 }),
  getRecordingStorageSummary: () => ({
    totalCount: 10,
    totalBytes: 3581452130,
    pinnedCount: 0,
    effectiveDir: "Videos/HSBuddy",
  }),
  listDecks: () => decks.slice(imported ? 0 : 1, 7),
  resolveDeckCards: (id) =>
    id === "deck1"
      ? cards.map((c, i) => ({
          ...c,
          name: "追踪术 奥术射击 森林狼 快速射击 爆炸陷阱 鹰角弓 动物伙伴 杀戮命令 关门放狗 驯兽师 多重射击 冰冻陷阱 长鬃草原狮 角斗士的长弓 兽群呼唤".split(
            " ",
          )[i],
        }))
      : cards,
  listDeckMulliganGuides: () => [],
  lookupMulliganGuide: () => ({
    guide: { ...guide, opponentClass: "MAGE", coinMode: "first" },
    exactMatch: true,
  }),
  setMulliganRank: (rank) => methods.patchSettings({ mulliganRank: rank }),
  getMetaDecks: meta,
  getMetaTiers: meta,
  metaBrowserStatus: () => status,
  metaBrowserSync: () => status,
  metaBrowserNavigate: () => {
    setTimeout(() => {
      emit("onMetaDecksUpdated", meta());
      emit("onMetaTiersUpdated", meta());
    }, 50);
    return status;
  },
  getMatchStats: () => stats,
  getDailyReport: () => report,
  listMatches: () => matches,
  queryMatches: () => ({
    items: matches,
    totalCount: 120,
    pageSize: 10,
    page: 1,
    totalPages: 12,
    deckOptions: [{ key: "deck0", label: names[0], count: 120, playerClass: "MAGE" }],
  }),
  listRecordingsWithMatch: () => matches.map((m) => ({ ...m, matchResult: m.result })),
  listBnetAccounts: () => accounts,
  getBnetStatus: () => ({
    pathDetect: { found: true, resolvedPath: "Battle.net.exe", source: "default" },
    liveState: {
      configExists: true,
      configPath: "Battle.net.config",
      currentEmail: accounts[0].accountEmail,
      currentRegion: { region: "CN" },
      savedAccountNames: [],
    },
    matchedAccountId: "a0",
    bnetRunning: true,
  }),
  newsBrowserStatus: () => ({ active: false }),
  getNewsFeed: (source) => ({
    source,
    updatedAt: now,
    fetchMode: "cache",
    items: [
      "本周天梯观察：法师的三种构筑思路",
      "卡组分享｜从费用曲线到节奏转换",
      "对局复盘：如何规划关键回合",
      "标准环境速览与职业对阵分析",
      "新手指南：构筑你的第一套卡组",
    ].map((title, i) => ({
      source,
      id: String(i),
      title:
        source === "iyingdi"
          ? [
              "卡组工坊｜如何平衡前期节奏与后期资源",
              "法师对局笔记：如何安排关键回合？",
              "一周热门卡组回顾",
              "从牌库顺序判断下一抽",
              "天梯实战问答",
            ][i]
          : source === "dashen"
            ? title
            : [
                "标准模式赛事观赛指南",
                "本周活动与任务一览",
                "赛季回顾与奖励预览",
                "社区赛事日程",
                "新赛季卡组分享活动",
              ][i],
      summary: [
        "一起看看不同套牌在天梯上的表现。",
        "结合常见对局，聊聊费用分配和出牌顺序。",
        "回到对局现场，看看不同选择的影响。",
        "从近期数据中寻找新的构筑灵感。",
        "从核心思路到费用曲线，逐步完善套牌。",
      ][i],
      publishedText: i + 1 + " 小时前",
      tags: ["标准", "天梯"],
      url: "https://example.com/" + i,
    })),
  }),
};
export const api = new Proxy(
  {},
  {
    get:
      (_, key) =>
      async (...args) =>
        methods[key]?.(...args),
  },
);
