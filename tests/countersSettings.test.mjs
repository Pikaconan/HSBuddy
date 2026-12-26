import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import {
  countEnabledCounters,
  filterEnabledCounters,
  groupCounterDefinitions,
  matchesCounterQuery,
  normalizeDisabledCounters,
  setCategoryCountersEnabled,
  setCounterEnabled,
  toggleCounterId,
} from "../src/lib/counters.ts";

const COUNTERS = [
  { id: "cthun", label: "克苏恩", value: "4/4", tone: "emerald", details: [] },
  { id: "corpses", label: "残骸", value: "3", tone: "active", details: [] },
  { id: "jade_guardians", label: "青玉守卫", value: "2", tone: "neutral", details: [] },
];

const DEFS = [
  {
    id: "cthun",
    label: "克苏恩",
    category: "legacy",
    categoryLabel: "经典 / 上古之神",
    description: "克苏恩技能进度",
  },
  {
    id: "corpses",
    label: "残骸",
    category: "deathknight",
    categoryLabel: "死亡骑士",
    description: "死亡骑士残骸数量",
  },
  {
    id: "jade_guardians",
    label: "青玉守卫",
    category: "scarab",
    categoryLabel: "2026 圣甲虫年",
    description: "青玉守卫：本局以 2 费打出的卡牌数量与两张 8 费随从减费进度",
  },
];

test("filterEnabledCounters uses a disabled blacklist preserving order", () => {
  assert.deepEqual(
    filterEnabledCounters(COUNTERS, []).map((c) => c.id),
    ["cthun", "corpses", "jade_guardians"]
  );
  assert.deepEqual(
    filterEnabledCounters(COUNTERS, ["corpses"]).map((c) => c.id),
    ["cthun", "jade_guardians"]
  );
  assert.deepEqual(
    filterEnabledCounters(COUNTERS, ["corpses", "unknown_id", "corpses"]).map((c) => c.id),
    ["cthun", "jade_guardians"]
  );
  assert.deepEqual(filterEnabledCounters(COUNTERS, null).length, 3);
  assert.deepEqual(filterEnabledCounters(COUNTERS, ["cthun", "corpses", "jade_guardians"]), []);
});

test("toggleCounterId / setCounterEnabled add and remove ids without duplicates", () => {
  assert.deepEqual(toggleCounterId([], "cthun"), ["cthun"]);
  assert.deepEqual(toggleCounterId(["cthun", "corpses"], "cthun"), ["corpses"]);
  assert.deepEqual(toggleCounterId([" cthun ", "corpses"], "corpses"), ["cthun"]);
  assert.deepEqual(toggleCounterId(["cthun", "cthun"], "cthun"), []);
  assert.deepEqual(toggleCounterId(["cthun"], "  "), ["cthun"]);
  assert.deepEqual(setCounterEnabled(["cthun"], "cthun", true), []);
  assert.deepEqual(setCounterEnabled(["cthun"], "cthun", false), ["cthun"]);
  assert.deepEqual(setCounterEnabled(["cthun"], "corpses", false), ["cthun", "corpses"]);
  assert.deepEqual(setCounterEnabled(["cthun"], "corpses", true), ["cthun"]);
});

test("setCategoryCountersEnabled toggles only the selected category ids", () => {
  const all = DEFS.map((d) => d.id);
  const disabledOne = ["cthun"];
  assert.deepEqual(
    setCategoryCountersEnabled(disabledOne, ["corpses", "jade_guardians"], false),
    ["cthun", "corpses", "jade_guardians"]
  );
  assert.deepEqual(
    setCategoryCountersEnabled(all, ["corpses", "jade_guardians"], true),
    ["cthun"]
  );
  assert.deepEqual(setCategoryCountersEnabled([], ["cthun"], true), []);
  // Repeated call is idempotent.
  const off = setCategoryCountersEnabled([], ["corpses"], false);
  assert.deepEqual(setCategoryCountersEnabled(off, ["corpses"], false), ["corpses"]);
});

test("normalizeDisabledCounters filters unknown ids and counts enabled definitions", () => {
  assert.deepEqual(
    normalizeDisabledCounters([" cthun ", "unknown", "cthun", "", "corpses"], DEFS),
    ["cthun", "corpses"]
  );
  assert.equal(countEnabledCounters(DEFS, []), 3);
  assert.equal(countEnabledCounters(DEFS, ["corpses"]), 2);
  assert.equal(countEnabledCounters(DEFS, ["corpses", "unknown"]), 2);
  assert.equal(countEnabledCounters(DEFS, DEFS.map((d) => d.id)), 0);
});

test("category grouping and search match label/description/category/id", () => {
  const groups = groupCounterDefinitions(DEFS);
  assert.deepEqual(
    groups.map((g) => [g.key, g.label, g.definitions.length]),
    [
      ["legacy", "经典 / 上古之神", 1],
      ["deathknight", "死亡骑士", 1],
      ["scarab", "2026 圣甲虫年", 1],
    ]
  );
  assert.equal(matchesCounterQuery(DEFS[1], "残骸"), true);
  assert.equal(matchesCounterQuery(DEFS[1], "死亡骑士"), true);
  assert.equal(matchesCounterQuery(DEFS[1], "corpses"), true);
  assert.equal(matchesCounterQuery(DEFS[1], "圣甲虫"), false);
  assert.equal(matchesCounterQuery(DEFS[1], "  "), true);
  assert.equal(matchesCounterQuery(DEFS[2], "8 费 减费"), true);
  assert.equal(matchesCounterQuery(DEFS[2], "树人 阵亡"), false);
});

test("settings page keeps the row compact and hosts the counter management modal", () => {
  const settings = readFileSync("src/components/SettingsPage.tsx", "utf8");
  assert.match(settings, /机制专属计数器（整合于回合计时条）/);
  assert.match(settings, /管理单项/);
  assert.match(settings, /CounterSettingsModal/);
  assert.match(settings, /listCounterDefinitions/);
  // Master switch is preserved beside the compact management button.
  assert.match(settings, /<ToggleSwitch[\s\S]{0,160}checked=\{settings\.showCounters \?\? true\}/);
  // Row-height-safe: compact fixed h-5 button next to the h-5 toggle.
  assert.match(settings, /inline-flex h-5 items-center gap-1 rounded-lg px-2 text-\[10px\]/);
  assert.match(settings, /someCountersDisabled[\s\S]{0,200}text-amber-600 dark:text-amber-300/);

  const modal = readFileSync("src/components/CounterSettingsModal.tsx", "utf8");
  assert.match(modal, /机制计数器开关/);
  assert.match(modal, /已启用 \{enabledTotal\} \/ \{definitions\.length\}/);
  assert.match(modal, /全部开启/);
  assert.match(modal, /全部关闭/);
  assert.match(modal, /当前总开关已关闭，开启总开关后下方单项配置将在对局中生效/);
  assert.match(modal, /立即开启总开关/);
  assert.match(modal, /搜索名称、说明、分类或 ID/);
  assert.match(modal, /本组全开/);
  assert.match(modal, /本组全关/);
  assert.match(modal, /max-h-\[55vh\]/);
  assert.match(modal, /grid-cols-1 gap-2 md:grid-cols-2/);
  assert.match(modal, /没有匹配的计数器/);
  assert.match(modal, /api\.patchSettings\(\{ disabledCounters: normalized \}\)/);
  assert.match(modal, /ev\.key === "Escape"/);
  assert.match(modal, /if \(e\.target === e\.currentTarget\) onClose\(\)/);
});

test("overlay filters counters from settings with immediate empty-state semantics", () => {
  const timer = readFileSync("src/overlay/TimerPanel.tsx", "utf8");
  assert.match(timer, /filterEnabledCounters\(playerCounters, disabledCounters\)/);
  assert.match(timer, /filterEnabledCounters\(opponentCounters, disabledCounters\)/);
  assert.match(timer, /showCounters && \(hasCounters \|\| !locked\)/);
  assert.match(timer, /!hasCounters \?/);
  const overlay = readFileSync("src/overlay/OverlayApp.tsx", "utf8");
  assert.match(overlay, /disabledCounters=\{settings\?\.disabledCounters \?\? \[\]\}/);
  const tauri = readFileSync("src/lib/tauri.ts", "utf8");
  assert.match(tauri, /invoke<CounterDefinition\[\]>\("list_counter_definitions"\)/);
});
