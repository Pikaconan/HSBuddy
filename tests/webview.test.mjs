import assert from "node:assert/strict";
import test from "node:test";
import {
  DEFAULT_META_API_BASE_URL,
  DEFAULT_META_SLICES,
  buildMetaSlicePath,
  findSliceForFilters,
  formatLabel,
  isCacheDayFresh,
  isValidSliceKey,
  logicalDayKey,
  metaSliceStatus,
  pickSliceFor,
  rankLabel,
  resolveMetaApiBaseUrl,
  resolveMetaSlices,
  sanitizeMetaErrorMessage,
  slicesForKind,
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
    "https://hearthlens-data.952716224.workers.dev"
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

test("meta slice catalog defaults cover the six core cloud slices", () => {
  assert.equal(DEFAULT_META_SLICES.length, 6);
  const keys = DEFAULT_META_SLICES.map((s) => s.key);
  assert.deepEqual(keys, [
    "standard_d5l_3d_decks",
    "standard_d5l_3d_meta",
    "standard_top1k_3d_decks",
    "standard_top1k_3d_meta",
    "wild_d5l_3d_decks",
    "wild_d5l_3d_meta",
  ]);
  const resolved = resolveMetaSlices(null);
  assert.equal(resolved.length, 6);
  assert.equal(slicesForKind(resolved, "decks").length, 3);
  assert.equal(slicesForKind(resolved, "meta").length, 3);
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
  const decks = slicesForKind(resolved, "decks");
  assert.equal(decks.length, 4);
  const picked = findSliceForFilters(resolved, "decks", 2, "top1k", "7d");
  assert.equal(picked?.key, "standard_top1k_7d_decks");
  assert.equal(findSliceForFilters(resolved, "decks", 2, "top1k", "30d"), null);
  const fallback = pickSliceFor(resolved, "decks", null, 1);
  assert.equal(fallback?.key, "wild_d5l_3d_decks");

  // Invalid/poisoned manifest slices are dropped and never become buttons.
  const dirty = resolveMetaSlices([
    { key: "../evil", kind: "decks", format: 2, rank: "x", period: "3d", path: "/x" },
    { key: "ok_meta", kind: "meta", format: 2, rank: "d5l", period: "3d", path: "/v1/snapshots/ok_meta.json" },
  ]);
  assert.deepEqual(dirty.map((s) => s.key), ["ok_meta"]);
});


test("meta cloud error messages are masked before rendering", () => {
  const raw = `请求失败: error sending request for url (${DEFAULT_META_API_BASE_URL}/v1/manifest.json)`;
  const clean = sanitizeMetaErrorMessage(raw);
  for (const forbidden of [
    DEFAULT_META_API_BASE_URL,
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
  for (const [kind, payload] of [
    ["decks", { decks: { decks: [] } }],
    ["meta", { tiers: { archetypes: [] } }],
  ]) {
    assert.equal(metaSliceStatus(null, kind, true), "同步中");
    assert.equal(metaSliceStatus(null, kind, false), "连接异常");
    assert.equal(metaSliceStatus({ error: "offline" }, kind, false), "连接异常");
    assert.equal(metaSliceStatus(payload, kind, false), "暂无数据");
    assert.equal(metaSliceStatus({ ...payload, fromCache: true }, kind, false), "暂无数据");
    assert.equal(metaSliceStatus({ ...payload, error: "offline" }, kind, false), "离线回退");
    assert.equal(metaSliceStatus(payload, kind === "meta" ? "decks" : "meta", false), "连接异常");
  }
  const decks = { decks: { decks: [{}] } };
  assert.equal(metaSliceStatus(decks, "decks", false), "云端已同步");
  assert.equal(metaSliceStatus({ ...decks, fromCache: true }, "decks", false), "本地缓存");
});
