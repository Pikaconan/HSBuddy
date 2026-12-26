import assert from "node:assert/strict";
import test from "node:test";
import {
  DEFAULT_META_API_BASE_URL,
  DEFAULT_META_SLICES,
  buildArchetypeNameMap,
  buildMetaSlicePath,
  hasUnmatchedArchetype,
  normalizeArchetypeKey,
  popularArchetypes,
  formatLabel,
  isCacheDayFresh,
  isValidSliceKey,
  logicalDayKey,
  metaSliceStatus,
  pickSliceFor,
  rankLabel,
  resolveDeckDisplayName,
  resolveMetaApiBaseUrl,
  resolveMetaSlices,
  sanitizeMetaErrorMessage,
  shouldRefreshArchetypes,
  periodLabel,
  validateMetaApiBaseUrl,
} from "../src/lib/metaCloud.ts";

test("meta logical day switches at 08:00 UTC+8", () => {
  const before = Date.parse("2026-12-24T07:59:59+08:00") / 1000;
  const atBoundary = Date.parse("2026-12-24T08:00:00+08:00") / 1000;
  const after = Date.parse("2026-12-24T23:59:59+08:00") / 1000;
  assert.equal(logicalDayKey(before), "2026-12-23");
  assert.equal(logicalDayKey(atBoundary), "2026-12-24");
  assert.equal(logicalDayKey(after), "2026-12-24");
  assert.equal(isCacheDayFresh("2026-12-23", before), true);
  assert.equal(isCacheDayFresh("2026-12-23", atBoundary), false);
  assert.equal(isCacheDayFresh("2026-12-24", atBoundary), true);
});

test("official meta cloud default domain and dev env override resolution", () => {
  assert.equal(
    DEFAULT_META_API_BASE_URL,
    "https://data.hearthlens.cn"
  );
  assert.equal(resolveMetaApiBaseUrl(), DEFAULT_META_API_BASE_URL);
  assert.equal(
    resolveMetaApiBaseUrl("https://env-override.example.com/"),
    "https://env-override.example.com"
  );
  assert.throws(() => resolveMetaApiBaseUrl("http://evil.example"));
});

test("meta cloud base URL validation enforces https and local dev exceptions", () => {
  assert.equal(validateMetaApiBaseUrl(""), "");
  assert.equal(
    validateMetaApiBaseUrl("https://hearthlens-data.example.workers.dev///"),
    "https://hearthlens-data.example.workers.dev"
  );
  assert.equal(
    validateMetaApiBaseUrl("https://meta.example.com/api/"),
    "https://meta.example.com/api"
  );
  assert.equal(validateMetaApiBaseUrl("http://127.0.0.1:8787/"), "http://127.0.0.1:8787");
  assert.equal(validateMetaApiBaseUrl("http://localhost:8787"), "http://localhost:8787");

  for (const bad of [
    "file:///C:/Windows/notepad.exe",
    "javascript:alert(1)",
    "http://example.com",
    "http://127.0.0.1.evil.example",
    "https://user:pass@example.com",
    "https://example.com/?a=1",
    "https://example.com/#frag",
    " https://example.com",
    "https://example.com/a b",
    "https://example.com/%2e%2e/evil",
    "https://fixture.invalid/prefix/../other",
    "https://fixture.invalid/prefix/./other",
    "https:fixture.invalid",
    "https://fixture.invalid\\evil",
    "not-a-url",
  ]) {
    assert.throws(() => validateMetaApiBaseUrl(bad), /./, `must reject ${JSON.stringify(bad)}`);
  }
});

test("the 12 deck slices cover both formats, three ranks and both time windows", () => {
  const slices = resolveMetaSlices(null);
  assert.equal(slices.length, 12);
  for (const [mode, format] of [["standard", 2], ["wild", 1]]) {
    for (const [rank, bracket] of [["all", "all"], ["diamond_to_legend", "d5l"], ["top_legend", "top1k"]]) {
      for (const [period, range] of [["past_day", "1d"], ["current_patch", "patch"]]) {
        const key = [mode, bracket, range, "decks"].join("_");
        const slice = slices.find((s) => s.key === key);
        assert.deepEqual([slice.kind, slice.format, slice.rank, slice.period, slice.path],
          ["decks", format, rank, period, buildMetaSlicePath(key)]);
        assert.equal(pickSliceFor(slices, key), slice);
      }
    }
  }
  assert.equal(pickSliceFor(slices)?.key, "standard_d5l_patch_decks");
  assert.equal(pickSliceFor([slices[6], slices[0]], "gone"), slices[0]);
  assert.equal(pickSliceFor([slices[6]]), slices[6]);
  assert.equal(rankLabel("all"), "全分段");
  assert.equal(rankLabel("diamond_to_legend"), "钻五至传说");
  assert.equal(rankLabel("top_legend"), "传说前 1000");
  assert.equal(periodLabel("current_patch", " 37.2.2 "), "当前补丁 · 37.2.2");
  assert.equal(periodLabel("current_patch", "Arcane Seal Nerf"), "当前补丁 · Arcane Seal Nerf");
  assert.equal(periodLabel("current_patch", " "), "当前补丁");
  assert.equal(periodLabel("past_day", "ignored"), "近 24 小时");
  assert.equal(periodLabel("1d"), "近 24 小时");
  assert.doesNotMatch(periodLabel("current_patch", "private.example.com"), /example/);
  assert.equal(formatLabel(2), "标准");
  assert.equal(formatLabel(1), "狂野");
  assert.equal(rankLabel("d5l"), "钻五至传说");
  assert.equal(rankLabel("top1k"), "传说前 1000");
  assert.equal(buildMetaSlicePath("standard_d5l_3d_decks"), "/v1/snapshots/standard_d5l_3d_decks.json");
  assert.equal(isValidSliceKey("../evil"), false);
  assert.throws(() => buildMetaSlicePath("../evil"));
});

test("meta slice selection only exposes slices present in the manifest", () => {
  const future = [
    ...DEFAULT_META_SLICES,
    {
      key: "standard_top1k_7d_decks",
      kind: "decks",
      format: 2,
      rank: "top1k",
      period: "7d",
      count: 30,
      updatedAt: 123,
      etag: "x",
      path: "/v1/snapshots/standard_top1k_7d_decks.json",
    },
  ];
  const resolved = resolveMetaSlices(future);
  assert.equal(resolved.length, 13);
  assert.equal(pickSliceFor(resolved, "standard_top1k_7d_decks")?.period, "7d");

  // Invalid/poisoned manifest slices are dropped and never become buttons.
  const dirty = resolveMetaSlices([
    { key: "../evil", kind: "decks", format: 2, rank: "x", period: "3d", path: "/x" },
    { key: "ok_meta", kind: "meta", format: 2, rank: "d5l", period: "3d", path: "/v1/snapshots/ok_meta.json" },
  ]);
  assert.deepEqual(dirty, DEFAULT_META_SLICES);
  const patch = { ...DEFAULT_META_SLICES[3], periodLabel: "37.2.2" };
  assert.deepEqual(resolveMetaSlices([patch, {kind: "meta"}, {...patch, path: "/bad"}]), [patch]);
});

test("popular archetypes merge variants, skip unnamed decks and rank by total games", () => {
  const decks = [
    { hsguruArchetype: " Fire ", nameZh: "甲", rawName: "Fire", games: 300 },
    { hsguruArchetype: "fire", nameZh: "乙", rawName: "Fire", games: 250 },
    { nameZh: "冰法", rawName: "Frost", games: 500 },
    { nameZh: "", rawName: "Other" },
    { nameZh: "", rawName: "" },
  ];
  assert.deepEqual(popularArchetypes(decks.slice(0, 2)), []);
  assert.deepEqual(popularArchetypes(decks).map(({ key, label, games, count }) => [key, label, games, count]),
    [["fire", "甲", 550, 2], ["冰法", "冰法", 500, 1], ["other", "Other", 0, 1]]);
  const dict = buildArchetypeNameMap({ "  FIRE  ": "火法", other: "其他卡组" });
  assert.deepEqual(popularArchetypes(decks, dict).map(({ key, label, games, count }) => [key, label, games, count]),
    [["fire", "火法", 550, 2], ["冰法", "冰法", 500, 1], ["other", "其他卡组", 0, 1]]);
});

test("archetype helpers normalize keys, resolve display names, detect unmatched and gate refreshes", () => {
  assert.equal(normalizeArchetypeKey("  Imbue   MAGE\t\n "), "imbue mage");
  const dict = buildArchetypeNameMap({
    "  Imbue   Mage ": " 灌注法 ",
    "Frost   DK": "冰霜死骑",
    "   ": "ignored",
    empty: "   ",
  });
  assert.equal(dict.size, 2);
  assert.equal(
    resolveDeckDisplayName({ rawName: "Imbue   Mage", hsguruArchetype: "Other", nameZh: "规则法" }, dict),
    "灌注法"
  );
  assert.equal(
    resolveDeckDisplayName({ rawName: "Custom List", hsguruArchetype: "Frost DK", nameZh: "规则死骑" }, dict),
    "冰霜死骑"
  );
  assert.equal(
    resolveDeckDisplayName({ rawName: "Unknown List", hsguruArchetype: "Unknown", nameZh: "规则译名" }, dict),
    "规则译名"
  );
  assert.equal(
    resolveDeckDisplayName({ rawName: "Raw Only", hsguruArchetype: null, nameZh: "" }, dict),
    "Raw Only"
  );

  assert.equal(
    hasUnmatchedArchetype([{ rawName: "Imbue Mage", hsguruArchetype: null }], dict),
    false
  );
  assert.equal(
    hasUnmatchedArchetype([{ rawName: "New Deck", hsguruArchetype: "Frost DK" }], dict),
    false
  );
  assert.equal(
    hasUnmatchedArchetype([{ rawName: "New Deck", hsguruArchetype: "Brand New" }], dict),
    true
  );

  const now = 1_000_000;
  // 1. Cold cache: refresh immediately on first visit, respect cooldown after failure.
  assert.equal(
    shouldRefreshArchetypes({
      configured: true, inFlight: false, hasCache: false, localEtag: null,
      manifestArchetypesEtag: "\"v1\"", hasUnmatched: false, lastAttemptAt: null, now,
    }),
    true
  );
  assert.equal(
    shouldRefreshArchetypes({
      configured: true, inFlight: false, hasCache: false, localEtag: null,
      manifestArchetypesEtag: "\"v1\"", hasUnmatched: false, lastAttemptAt: now - 10_000, now,
    }),
    false
  );
  assert.equal(
    shouldRefreshArchetypes({
      configured: true, inFlight: false, hasCache: false, localEtag: null,
      manifestArchetypesEtag: "\"v1\"", hasUnmatched: false, lastAttemptAt: now - 300_000, now,
    }),
    true
  );
  // 2. Manifest archetypesEtag changed: refresh immediately even within cooldown,
  //    but once attempted for that exact manifest ETag, obey cooldown until it advances again.
  assert.equal(
    shouldRefreshArchetypes({
      configured: true, inFlight: false, hasCache: true, localEtag: "W/\"v1\"",
      manifestArchetypesEtag: "\"v2\"", hasUnmatched: false,
      lastAttemptAt: now - 1_000, lastAttemptedManifestEtag: "\"v1\"", now,
    }),
    true
  );
  assert.equal(
    shouldRefreshArchetypes({
      configured: true, inFlight: false, hasCache: true, localEtag: "\"v1\"",
      manifestArchetypesEtag: "\"v2\"", hasUnmatched: false,
      lastAttemptAt: now - 1_000, lastAttemptedManifestEtag: "W/\"v2\"", now,
    }),
    false
  );
  assert.equal(
    shouldRefreshArchetypes({
      configured: true, inFlight: false, hasCache: true, localEtag: "\"v1\"",
      manifestArchetypesEtag: "\"v2\"", hasUnmatched: false,
      lastAttemptAt: now - 300_000, lastAttemptedManifestEtag: "\"v2\"", now,
    }),
    true
  );
  assert.equal(
    shouldRefreshArchetypes({
      configured: true, inFlight: false, hasCache: true, localEtag: "\"v1\"",
      manifestArchetypesEtag: "\"v3\"", hasUnmatched: false,
      lastAttemptAt: now - 1_000, lastAttemptedManifestEtag: "\"v2\"", now,
    }),
    true
  );
  // 3. Unmatched archetype, but manifest ETag matches local ETag: do NOT waste a request.
  assert.equal(
    shouldRefreshArchetypes({
      configured: true, inFlight: false, hasCache: true, localEtag: "W/\"v2\"",
      manifestArchetypesEtag: "v2", hasUnmatched: true, lastAttemptAt: null, now,
    }),
    false
  );
  // 4. Unmatched archetype without manifest ETag (legacy fallback): 5-min cooldown debounce.
  assert.equal(
    shouldRefreshArchetypes({
      configured: true, inFlight: false, hasCache: true, localEtag: "\"v2\"",
      manifestArchetypesEtag: null, hasUnmatched: true, lastAttemptAt: now - 60_000, now,
    }),
    false
  );
  assert.equal(
    shouldRefreshArchetypes({
      configured: true, inFlight: false, hasCache: true, localEtag: "\"v2\"",
      manifestArchetypesEtag: null, hasUnmatched: true, lastAttemptAt: now - 300_000, now,
    }),
    true
  );
  // 5. All matched + same ETag (or inFlight / unconfigured): zero extra requests.
  assert.equal(
    shouldRefreshArchetypes({
      configured: true, inFlight: false, hasCache: true, localEtag: "\"v2\"",
      manifestArchetypesEtag: "\"v2\"", hasUnmatched: false, lastAttemptAt: null, now,
    }),
    false
  );
  assert.equal(
    shouldRefreshArchetypes({
      configured: true, inFlight: true, hasCache: false, localEtag: null,
      manifestArchetypesEtag: "\"v2\"", hasUnmatched: true, lastAttemptAt: null, now,
    }),
    false
  );
  assert.equal(
    shouldRefreshArchetypes({
      configured: false, inFlight: false, hasCache: false, localEtag: null,
      manifestArchetypesEtag: "\"v2\"", hasUnmatched: true, lastAttemptAt: null, now,
    }),
    false
  );
});


test("meta cloud error messages are masked before rendering", () => {
  for (const token of [
    "ERR_data.hearthlens.cn", "ERR_DATA.HEARTHLENS.CN",
    "ERR_DaTa.HeArThLeNs.Cn_X", "ERR_HeArThLeNs-DaTa_X", "ERR_Workers.Dev_X",
  ]) {
    const masked = sanitizeMetaErrorMessage(token + " 37.2.2");
    assert.doesNotMatch(masked, /data\.hearthlens\.cn|hearthlens-data|workers\.dev/i);
    assert.ok(masked.endsWith(" 37.2.2"));
  }
  assert.equal(sanitizeMetaErrorMessage("37.2.2"), "37.2.2");
  assert.doesNotMatch(sanitizeMetaErrorMessage("127.0.0.1"), /127\.0\.0\.1/);
  const raw = `请求失败: error sending request for url (${DEFAULT_META_API_BASE_URL}/v1/manifest.json)`;
  const clean = sanitizeMetaErrorMessage(raw);
  for (const forbidden of [
    DEFAULT_META_API_BASE_URL,
    "data.hearthlens.cn",
    "workers.dev",
    "hearthlens-data",
    "https://",
    "http://",
  ]) {
    assert.equal(clean.includes(forbidden), false, `leaked ${forbidden}: ${clean}`);
  }
  const env = sanitizeMetaErrorMessage("云端失败 https://override.example.com/api 与 http://127.0.0.1:8787/v1");
  assert.equal(env.includes("https://"), false);
  assert.equal(env.includes("http://"), false);
  assert.equal(env.includes("example.com"), false);
  assert.equal(env.includes("127.0.0.1"), false);
  assert.equal(sanitizeMetaErrorMessage(""), "");
  assert.equal(sanitizeMetaErrorMessage(null), "");
});

test("meta slice status distinguishes valid empty snapshots from connection failures", () => {
  const payload = { decks: { decks: [] } };
  assert.equal(metaSliceStatus(null, true), "同步中");
  assert.equal(metaSliceStatus(null, false), "连接异常");
  assert.equal(metaSliceStatus({ error: "offline" }, false), "连接异常");
  assert.equal(metaSliceStatus(payload, false), "暂无数据");
  assert.equal(metaSliceStatus({ ...payload, fromCache: true }, false), "暂无数据");
  assert.equal(metaSliceStatus({ ...payload, error: "offline" }, false), "离线回退");
  const decks = { decks: { decks: [{}] } };
  assert.equal(metaSliceStatus(decks, false), "云端已同步");
  assert.equal(metaSliceStatus({ ...decks, fromCache: true }, false), "本地缓存");
});

async function withDeckBoard(run, setup = () => {}) {
  const { build } = await import("esbuild");
  const { chromium } = await import("playwright-core");
  const bundle = await build({
    stdin: {
      contents: `
        import { createRoot } from "react-dom/client";
        import { MetaBrowser } from "./src/components/MetaBrowser";
        import { DEFAULT_META_SLICES } from "./src/lib/metaCloud";
        import { api, events } from "./src/lib/tauri";
        events.onMetaActionToast = events.onCardDbUpdated = async () => () => {};
        api.getMetaCloudManifest = async () => ({
          baseUrl: "fixture", configured: true, stale: false, fromCache: true,
          logicalDayKey: "2026-12-24", manifest: { slices: DEFAULT_META_SLICES, archetypesEtag: "\\"arch-v1\\"" },
        });
        api.getMetaCloudArchetypes = async () => ({
          configured: true, baseUrl: "fixture", etag: "\\"arch-v1\\"", updatedAt: 1,
          names: {}, fromCache: true, notModified: false, hasCache: true, error: null,
        });
        api.refreshMetaCloudArchetypes = async () => ({
          ...await api.getMetaCloudArchetypes(), notModified: true,
        });
        api.getMetaCloudSlice = async (sliceKey) => ({
          baseUrl: "fixture", sliceKey, fromCache: true, stale: false, periodLabel: "37.2.2",
          decks: { decks: sliceKey === "wild_top1k_1d_decks" ? [] :
            ["Fire", "Fire", "Fireball"].map((name, i) => ({
              id: String(i), nameZh: name, rawName: name, heroClass: "MAGE", cards: [],
              games: [100, 400, 1200][i], manaCurve: [1], dustCost: 100, totalCards: 30,
            })) },
        });
        api.refreshMetaCloudManifest = api.getMetaCloudManifest;
        api.refreshMetaCloudSlice = async (key) => ({ ...await api.getMetaCloudSlice(key), notModified: true });
        (${setup.toString()})(api, events);
        createRoot(document.body).render(<MetaBrowser />);
      `,
      loader: "tsx", resolveDir: process.cwd(),
    },
    bundle: true, jsx: "automatic", write: false, define: { "process.env.NODE_ENV": '"production"' },
  });
  const browser = await chromium.launch({ channel: process.env.HEARTHLENS_TEST_BROWSER || process.env.HSBUDDY_TEST_BROWSER || "chrome" });
  try {
    const page = await browser.newPage();
    page.setDefaultTimeout(4000);
    await page.addScriptTag({ content: bundle.outputFiles[0].text });
    const choose = async (name, option) => {
      await page.getByRole("combobox", { name }).click();
      await page.getByRole("option", { name: option, exact: true }).click();
    };
    await run(page, choose);
  } finally {
    await browser.close();
  }
}

test("deck board filters builds, preserves filters across slices and renders empty slices", async () => {
  await withDeckBoard(async (page, choose) => {
    await page.getByText("当前补丁 · 37.2.2").waitFor();
    const fire = page.getByRole("button", { name: "Fire 2 套" });
    await fire.click();
    await page.getByText("共 2 套卡组").waitFor();
    await fire.click();
    await page.getByText("共 3 套卡组").waitFor();
    await choose("最低场次", "1000+ 场");
    await page.getByText("共 1 套卡组").waitFor();
    await fire.click();
    await page.getByText("共 0 套卡组").waitFor();
    await choose("筛选模式", "狂野");
    // Filters persist across slice switches and empty matches expose one-click reset.
    assert.equal(await fire.getAttribute("aria-pressed"), "true");
    await page.getByText("当前筛选条件下暂无匹配卡组").waitFor();
    await page.getByRole("button", { name: "重置筛选" }).click();
    await page.getByText("共 3 套卡组").waitFor();
    assert.equal(await fire.getAttribute("aria-pressed"), "false");
    await choose("筛选分段", "传说前 1000");
    await choose("筛选时间范围", "近 24 小时");
    await page.getByText("暂无数据", { exact: true }).waitFor();
    assert.doesNotMatch(await page.locator("body").innerText(), /连接异常|环境梯队|37\.2\.2/);
  });
});

// Hold the IPC responses so the assertions run between the cache read and HTTP completion.
function deferredCloud(api, events) {
  window.pending = [];
  window.manifests = [];
  window.reads = [];
  const read = api.getMetaCloudSlice;
  api.getMetaCloudSlice = async (key) => {
    window.reads.push(key);
    if (window.holdCache) await new Promise((resolve) => { window.resumeCache = resolve; });
    const data = await read(key);
    data.decks.decks[0].nameZh = "缓存 " + key;
    return data;
  };
  api.refreshMetaCloudManifest = () => new Promise((resolve) => {
    window.manifests.push(async (changes, topLevel = {}) => {
      const data = await api.getMetaCloudManifest();
      data.manifest.slices = data.manifest.slices.map((s) => ({ ...s, ...changes }));
      resolve({ ...data, ...topLevel });
    });
  });
  api.refreshMetaCloudSlice = (key) => new Promise((resolve) => {
    window.pending.push({ key, finish: async (changes) => {
      const data = await read(key);
      data.decks.decks[0].nameZh = "云端 " + key;
      resolve({ ...data, fromCache: false, ...changes });
    } });
  });
  events.onCardDbUpdated = async (callback) => {
    window.updateCards = callback;
    return () => {};
  };
}

test("fresh same-day cache remains visible during revalidation, 304 keeps it, late replies lose", async () => {
  await withDeckBoard(async (page, choose) => {
    const ready = (count) => page.waitForFunction((n) => window.pending.length === n, count);
    const finish = (i, changes) => page.evaluate(([index, response]) =>
      window.pending[index].finish(response), [i, changes]);
    const visible = (text) => page.getByRole("heading", { name: text, exact: true }).waitFor();
    const standard = "standard_d5l_patch_decks";
    const wild = "wild_d5l_patch_decks";
    const top = "wild_top1k_patch_decks";
    await ready(1);
    await visible("缓存 " + standard);
    assert.equal(await page.evaluate(() => window.manifests.length), 1);
    await page.evaluate(() => window.manifests[0]({}));
    await finish(0, { fromCache: true, notModified: true, decks: null });
    await page.getByText("本地缓存", { exact: true }).waitFor();
    await visible("缓存 " + standard);
    assert.deepEqual(await page.evaluate(() => window.reads), [standard]);

    await choose("筛选模式", "狂野");
    await ready(2);
    await visible("缓存 " + wild);
    await choose("筛选分段", "传说前 1000");
    await ready(3);
    await visible("缓存 " + top);
    await finish(2, {});
    await visible("云端 " + top);
    await finish(1, { error: "obsolete" });
    await page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));
    await visible("云端 " + top);
    assert.doesNotMatch(await page.locator("body").innerText(), /obsolete|同步中/);
    assert.deepEqual(await page.evaluate(() => window.pending.map((p) => p.key)), [standard, wild, top]);

    await choose("筛选分段", "全分段");
    await ready(4);
    await choose("筛选时间范围", "近 24 小时");
    await ready(5);
    await finish(3, {});
    await finish(4, { decks: null, error: "ERR_DATA.HEARTHLENS.CN" });
    await page.getByText("离线回退", { exact: true }).waitFor();
    await visible("缓存 wild_all_1d_decks");
    assert.doesNotMatch(await page.locator("body").innerText(), /data\.hearthlens\.cn|hearthlens-data|workers\.dev/i);
  }, deferredCloud);
});

for (const change of [{ etag: "new" }, { updatedAt: 123 }]) {
  test("same-day catalog change revalidates once without clearing cards: " + Object.keys(change)[0], async () => {
    await withDeckBoard(async (page) => {
      const cached = page.getByRole("heading", { name: "缓存 standard_d5l_patch_decks" });
      await cached.waitFor();
      await page.evaluate(() => {
        window.holdCache = true;
        window.lostCards = false;
        new MutationObserver(() => {
          if (!document.querySelector("h3")) window.lostCards = true;
        }).observe(document.body, { childList: true, subtree: true });
      });
      await page.evaluate((next) => window.manifests[0](next), change);
      await page.waitForFunction(() => Boolean(window.resumeCache));
      await cached.waitFor();
      await page.evaluate(() => window.resumeCache());
      await page.waitForFunction(() => window.pending.length === 2);
      await cached.waitFor();
      await page.evaluate(() => window.pending[1].finish({}));
      await page.getByText("云端已同步", { exact: true }).waitFor();
      await page.evaluate(() => window.pending[0].finish({ error: "obsolete", decks: null }));
      await page.getByRole("heading", { name: "云端 standard_d5l_patch_decks" }).waitFor();
      assert.equal(await page.evaluate(() => window.lostCards), false);
      assert.equal(await page.evaluate(() => window.reads.length), 2);
      assert.equal(await page.getByRole("button", { name: "刷新", exact: true }).isEnabled(), true);
    }, deferredCloud);
  });
}

test("manual refresh and card database updates each revalidate the current slice once", async () => {
  await withDeckBoard(async (page) => {
    await page.waitForFunction(() => window.pending.length === 1);
    await page.evaluate(async () => {
      await window.manifests[0]({});
      await window.pending[0].finish({ notModified: true, fromCache: true });
    });
    await page.getByRole("button", { name: "刷新", exact: true }).click();
    await page.waitForFunction(() => window.manifests.length === 2);
    await page.evaluate(() => window.manifests[1]({ etag: "v2", updatedAt: 123 }));
    await page.waitForFunction(() => window.pending.length === 2);
    await page.evaluate(() => window.pending[1].finish({}));
    await page.getByText("已刷新云端数据").waitFor();
    await page.evaluate(() => window.updateCards());
    await page.waitForFunction(() => window.pending.length === 3);
    await page.evaluate(() => window.pending[2].finish({ notModified: true, fromCache: true }));
    await page.getByText("本地缓存", { exact: true }).waitFor();
    assert.deepEqual(await page.evaluate(() => [window.manifests.length, window.reads.length, window.pending.length]),
      [2, 3, 3]);
  }, deferredCloud);
});

test("switching A -> B -> A while A refresh is still pending renders A immediately without blank loading", async () => {
  await withDeckBoard(async (page, choose) => {
    const standard = "standard_d5l_patch_decks";
    const wild = "wild_d5l_patch_decks";
    const visible = (text) => page.getByRole("heading", { name: text, exact: true }).waitFor();

    // Load A and keep A's first background refresh pending.
    await page.waitForFunction(() => window.pending.length === 1);
    await visible("缓存 " + standard);
    await page.evaluate(() => window.manifests[0]({}));

    // Switch to B.
    await choose("筛选模式", "狂野");
    await page.waitForFunction(() => window.pending.length === 2);
    await visible("缓存 " + wild);

    // Hold local cache IPC read and observe DOM mutations while switching back to A.
    await page.evaluate(() => {
      window.holdCache = true;
      window.lostCards = false;
      new MutationObserver(() => {
        if (!document.querySelector("h3")) window.lostCards = true;
      }).observe(document.body, { childList: true, subtree: true });
    });

    // Switch back to A while A's first refresh is STILL pending and before getMetaCloudSlice(A) returns.
    await choose("筛选模式", "标准");
    await visible("缓存 " + standard);
    assert.equal(await page.evaluate(() => window.lostCards), false);
    await page.waitForFunction(() => Boolean(window.resumeCache));

    // Resume getMetaCloudSlice(A), settle stale refresh #1 late, then settle current refresh #3 with 304.
    await page.evaluate(() => {
      window.holdCache = false;
      window.resumeCache();
    });
    await page.waitForFunction(() => window.pending.length === 3);
    await page.evaluate(() => window.pending[0].finish({ error: "stale-a-error", decks: null }));
    await page.evaluate(() => window.pending[2].finish({ fromCache: true, notModified: true, decks: null }));
    await page.getByText("本地缓存", { exact: true }).waitFor();
    await visible("缓存 " + standard);
    assert.equal(await page.evaluate(() => window.lostCards), false);
    assert.doesNotMatch(await page.locator("body").innerText(), /stale-a-error/);
  }, deferredCloud);
});

test("manifest refresh failure notice is not cleared when slice 304 resolves in the same batch", async () => {
  await withDeckBoard(async (page) => {
    await page.waitForFunction(() => window.manifests.length === 1 && window.pending.length === 1);
    await page.getByRole("heading", { name: "缓存 standard_d5l_patch_decks", exact: true }).waitFor();

    // Resolve manifest failure and slice 304 synchronously in the same batch.
    await page.evaluate(() => {
      window.manifests[0]({}, {
        error: "云端刷新失败，已回退本地缓存：ERR_DATA.HEARTHLENS.CN",
      });
      window.pending[0].finish({ fromCache: true, notModified: true, decks: null, error: null });
    });

    const banner = page.getByRole("status");
    await banner.waitFor();
    const bannerText = await banner.innerText();
    assert.match(bannerText, /云端刷新失败/);
    assert.doesNotMatch(bannerText, /data\.hearthlens\.cn|hearthlens-data|workers\.dev/i);
    await page.getByText("本地缓存", { exact: true }).waitFor();
  }, deferredCloud);
});

test("meta browser refreshes archetype dictionary on demand and updates cards, pills and search live", async () => {
  await withDeckBoard(async (page) => {
    await page.getByRole("heading", { name: "Fire", exact: true }).first().waitFor();
    await page.waitForFunction(() => window.archRefreshes.length === 1);

    // Click the popular archetype pill before dictionary updates to verify selection stays stable!
    await page.getByRole("button", { name: "Fire 2 套" }).click();
    await page.getByText("共 2 套卡组").waitFor();

    // Deliver updated dictionary from background refresh -> titles & pills update immediately without slice refetch.
    const readsBeforeDict = await page.evaluate(() => window.sliceReadCount);
    await page.evaluate(() => {
      window.archRefreshes[0]({
        configured: true,
        baseUrl: "fixture",
        etag: "\"arch-v2\"",
        updatedAt: 2,
        names: {
          fire: "灌注火法",
          fireball: "火球奥秘法",
        },
        fromCache: false,
        notModified: false,
        hasCache: true,
        error: null,
      });
    });

    await page.getByRole("heading", { name: "灌注火法", exact: true }).first().waitFor();
    const updatedPill = page.getByRole("button", { name: "灌注火法 2 套" });
    await updatedPill.waitFor();
    assert.equal(await updatedPill.getAttribute("aria-pressed"), "true");
    await page.getByText("共 2 套卡组").waitFor();

    // Clear pill filter and search using the newly fetched CN nickname.
    await updatedPill.click();
    await page.getByText("共 3 套卡组").waitFor();
    await page.getByPlaceholder("搜中文卡组名或包含单卡...").fill("火球奥秘");
    await page.getByText("共 1 套卡组").waitFor();
    await page.getByRole("heading", { name: "火球奥秘法", exact: true }).waitFor();
    // Copy uses the live dictionary display name.
    await page.getByRole("button", { name: "复制代码" }).click();
    await page.waitForFunction(() => window.copiedNames.length === 1);
    assert.deepEqual(await page.evaluate(() => window.copiedNames), ["火球奥秘法"]);
    // Zero extra slice reads triggered by dictionary update.
    assert.equal(await page.evaluate(() => window.sliceReadCount), readsBeforeDict);
    assert.equal(readsBeforeDict, 1);
  }, (api) => {
    window.archRefreshes = [];
    window.copiedNames = [];
    window.sliceReadCount = 0;
    const origSlice = api.getMetaCloudSlice;
    api.getMetaCloudSlice = async (key) => {
      window.sliceReadCount++;
      return origSlice(key);
    };
    api.refreshMetaCloudSlice = async (key) => ({
      ...(await origSlice(key)),
      notModified: true,
    });
    api.getMetaCloudManifest = async () => ({
      baseUrl: "fixture",
      configured: true,
      stale: false,
      fromCache: true,
      logicalDayKey: "2026-12-24",
      manifest: { slices: DEFAULT_META_SLICES, archetypesEtag: "\"arch-v2\"" },
    });
    api.refreshMetaCloudManifest = api.getMetaCloudManifest;
    api.getMetaCloudArchetypes = async () => ({
      configured: true,
      baseUrl: "fixture",
      etag: "\"arch-v1\"",
      updatedAt: 1,
      names: {},
      fromCache: true,
      notModified: false,
      hasCache: true,
      error: null,
    });
    api.refreshMetaCloudArchetypes = () => new Promise((resolve) => {
      window.archRefreshes.push(resolve);
    });
    api.metaCopyDeck = async (_code, name) => {
      window.copiedNames.push(name);
      return { kind: "copy", title: name, message: "" };
    };
  });
});

test("failed archetype refresh with mismatched manifest ETag does not tight-loop and retries immediately when ETag advances", async () => {
  await withDeckBoard(async (page) => {
    await page.getByRole("heading", { name: "旧版火法", exact: true }).first().waitFor();
    await page.waitForFunction(() => window.archRefreshCount === 1);

    // Wait across multiple ticks/frames after the failed fallback; must stay strictly at 1 call.
    await page.evaluate(() => new Promise((resolve) => setTimeout(resolve, 150)));
    assert.equal(await page.evaluate(() => window.archRefreshCount), 1);
    assert.equal(await page.locator('[role="status"]').count(), 0);

    // Advance manifest archetypesEtag from v2 -> v3 within the 5-min cooldown -> must trigger call #2 immediately.
    await page.evaluate(() => window.advanceManifestToV3());
    await page.waitForFunction(() => window.archRefreshCount === 2);
    await page.getByRole("heading", { name: "三版火法", exact: true }).first().waitFor();
    assert.equal(await page.evaluate(() => window.archRefreshCount), 2);
  }, (api) => {
    window.archRefreshCount = 0;
    api.getMetaCloudManifest = async () => ({
      baseUrl: "fixture",
      configured: true,
      stale: false,
      fromCache: true,
      logicalDayKey: "2026-12-24",
      manifest: { slices: DEFAULT_META_SLICES, archetypesEtag: "\"v2\"" },
    });
    api.refreshMetaCloudManifest = () => new Promise((resolve) => {
      window.advanceManifestToV3 = () => resolve({
        baseUrl: "fixture",
        configured: true,
        stale: false,
        fromCache: false,
        logicalDayKey: "2026-12-24",
        manifest: { slices: DEFAULT_META_SLICES, archetypesEtag: "\"v3\"" },
      });
    });
    api.getMetaCloudArchetypes = async () => ({
      configured: true,
      baseUrl: "fixture",
      etag: "\"v1\"",
      updatedAt: 1,
      names: { fire: "旧版火法", fireball: "旧火球法" },
      fromCache: true,
      notModified: false,
      hasCache: true,
      error: null,
    });
    api.refreshMetaCloudArchetypes = async () => {
      window.archRefreshCount++;
      if (window.archRefreshCount === 1) {
        return {
          configured: true,
          baseUrl: "fixture",
          etag: "\"v1\"",
          updatedAt: 1,
          names: { fire: "旧版火法", fireball: "旧火球法" },
          fromCache: true,
          notModified: false,
          hasCache: true,
          error: "云端词典刷新失败，已回退本地缓存：HTTP 502",
        };
      }
      return {
        configured: true,
        baseUrl: "fixture",
        etag: "\"v3\"",
        updatedAt: 3,
        names: { fire: "三版火法", fireball: "三版火球法" },
        fromCache: false,
        notModified: false,
        hasCache: true,
        error: null,
      };
    };
  });
});

test("meta browser preserves class, minGames, sort, search and archetype across slices with 0-count class guard and reset", async () => {
  await withDeckBoard(async (page, choose) => {
    const searchInput = page.getByPlaceholder("搜中文卡组名或包含单卡...");
    await page.getByText("共 5 套卡组").waitFor();

    // 1. Set class, minGames, sort, search and popular archetype on standard_d5l_patch_decks.
    await choose("筛选职业", "法师 (3)");
    await choose("最低场次", "1000+ 场");
    await choose("排序", "场次");
    await searchInput.fill("Fire");
    const firePill = page.getByRole("button", { name: "Fire 2 套" });
    await firePill.click();
    await page.getByText("共 1 套卡组").waitFor();

    // 2. Switch format -> wild_d5l_patch_decks: all local filters & matching archetype stay active.
    await choose("筛选模式", "狂野");
    await page.getByText("共 1 套卡组").waitFor();
    assert.match(await page.getByRole("combobox", { name: "筛选职业" }).innerText(), /法师 \(3\)/);
    assert.match(await page.getByRole("combobox", { name: "最低场次" }).innerText(), /1000\+ 场/);
    assert.match(await page.getByRole("combobox", { name: "排序" }).innerText(), /场次/);
    assert.equal(await searchInput.inputValue(), "Fire");
    assert.equal(await page.getByRole("button", { name: "Fire 2 套" }).getAttribute("aria-pressed"), "true");

    // 3. Switch back to standard, clear filters, pick HUNTER (2), then switch to wild (0 HUNTER decks).
    await choose("筛选模式", "标准");
    await searchInput.fill("");
    await choose("最低场次", "场次不限");
    await page.getByRole("button", { name: "Fire 2 套" }).click();
    await choose("筛选职业", "猎人 (2)");
    await page.getByText("共 2 套卡组").waitFor();

    await choose("筛选模式", "狂野");
    await page.getByText("当前筛选条件下暂无匹配卡组").waitFor();
    assert.match(await page.getByRole("combobox", { name: "筛选职业" }).innerText(), /猎人 \(0\)/);
    await page.getByRole("button", { name: "重置筛选" }).click();
    await page.getByText("共 3 套卡组").waitFor();
    assert.match(await page.getByRole("combobox", { name: "筛选职业" }).innerText(), /全部职业/);

    // 4. Select Fire on wild_d5l_patch_decks, switch to wild_top1k_patch_decks (no Fire archetype):
    //    must NOT filter slice to empty; switching back restores Fire highlight & filter.
    await page.getByRole("button", { name: "Fire 2 套" }).click();
    await page.getByText("共 2 套卡组").waitFor();
    await choose("筛选分段", "传说前 1000");
    await page.getByText("共 3 套卡组").waitFor();
    await choose("筛选分段", "钻五至传说");
    await page.getByText("共 2 套卡组").waitFor();
    assert.equal(await page.getByRole("button", { name: "Fire 2 套" }).getAttribute("aria-pressed"), "true");
  }, (api) => {
    const mk = (id, name, heroClass, games, winrate = 55) => ({
      id, nameZh: name, rawName: name, hsguruArchetype: name, heroClass, format: 2,
      winrate, games, cards: [], manaCurve: [1], dustCost: 100, totalCards: 30,
    });
    const bySlice = {
      standard_d5l_patch_decks: [
        mk("s1", "Fire", "MAGE", 400, 56),
        mk("s2", "Fire", "MAGE", 1200, 58),
        mk("s3", "Frost", "MAGE", 1500, 54),
        mk("s4", "Beast", "HUNTER", 800, 57),
        mk("s5", "Beast", "HUNTER", 1300, 59),
      ],
      wild_d5l_patch_decks: [
        mk("w1", "Fire", "MAGE", 1100, 57),
        mk("w2", "Fire", "MAGE", 300, 55),
        mk("w3", "Arcane", "MAGE", 1400, 56),
      ],
      wild_top1k_patch_decks: [
        mk("t1", "Control", "WARRIOR", 1500, 56),
        mk("t2", "Control", "WARRIOR", 1200, 54),
        mk("t3", "Odyn", "WARRIOR", 1600, 58),
      ],
    };
    api.getMetaCloudSlice = async (sliceKey) => ({
      baseUrl: "fixture", sliceKey, fromCache: true, stale: false, periodLabel: "37.2.2",
      decks: { decks: bySlice[sliceKey] ?? [] },
    });
    api.refreshMetaCloudSlice = async (sliceKey) => ({
      ...(await api.getMetaCloudSlice(sliceKey)),
      notModified: true,
    });
  });
});
