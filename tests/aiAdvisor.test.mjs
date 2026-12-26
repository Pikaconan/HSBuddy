import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import {
  AI_ADVISOR_PRESETS,
  applyAiAdvisorPreset,
  checkAiAdvisorConfig,
  formatAdvisorFooter,
  isAdvisorAnswerStale,
  isLoopbackBaseUrl,
  parseAdvisorContent,
  parseReviewBlocks,
  splitInlineBold,
  validateAiBaseUrl,
} from "../src/lib/aiAdvisor.ts";

test("provider presets fill URL and models and reset the API key", () => {
  const existing = {
    aiAdvisorBaseUrl: "https://old.example/v1",
    aiAdvisorApiKey: "sk-user-secret-key",
    aiAdvisorLiveModel: "old-live",
    aiAdvisorReviewModel: "old-review",
    aiAdvisorEnabled: true,
  };
  for (const preset of AI_ADVISOR_PRESETS) {
    const patch = applyAiAdvisorPreset(preset.id);
    assert.ok(patch);
    assert.equal(patch.aiAdvisorApiKey, "");
    const merged = { ...existing, ...patch };
    assert.equal(merged.aiAdvisorApiKey, "");
    assert.equal(merged.aiAdvisorBaseUrl, preset.baseUrl);
    assert.equal(merged.aiAdvisorLiveModel, preset.liveModel);
    assert.equal(merged.aiAdvisorReviewModel, preset.reviewModel);
    assert.equal(merged.aiAdvisorEnabled, true);
  }
  assert.equal(applyAiAdvisorPreset("missing"), null);
  assert.equal(
    AI_ADVISOR_PRESETS.find((p) => p.id === "deepseek").baseUrl,
    "https://api.deepseek.com/v1"
  );
  assert.equal(
    AI_ADVISOR_PRESETS.find((p) => p.id === "gemini").baseUrl,
    "https://generativelanguage.googleapis.com/v1beta/openai"
  );
  assert.equal(AI_ADVISOR_PRESETS.find((p) => p.id === "ollama").reviewModel, "");
});

test("Base URL validation accepts https and local loopback http only", () => {
  assert.deepEqual(validateAiBaseUrl("https://api.deepseek.com/v1/"), {
    ok: true,
    normalized: "https://api.deepseek.com/v1",
  });
  assert.deepEqual(validateAiBaseUrl("http://127.0.0.1:11434/v1"), {
    ok: true,
    normalized: "http://127.0.0.1:11434/v1",
  });
  assert.deepEqual(validateAiBaseUrl("http://localhost:11434/v1/"), {
    ok: true,
    normalized: "http://localhost:11434/v1",
  });
  const invalid = [
    "",
    "ftp://api.example.com/v1",
    "file:///C:/secret",
    "http://api.example.com/v1",
    "https://",
    "https:///v1",
    "https://user:pass@api.example.com/v1",
    "https://api.example.com/v1?key=1",
    "https://api.example.com/v1#fragment",
    "https://api.example.com/v1/../admin",
    "https://api.example.com/v1/\n",
    "https://api.example.com:abc/v1",
    "https://api.example.com:70000/v1",
    "https://api.example.com/v 1",
    "https://api.example.com/v1/%2e%2e/new",
    "https://api.example.com/v1/%2E%2E/new",
    "https://api.example.com/v1/%2fnew",
    "https://api.example.com/v1/%5cnew",
    "https://api.example.com/v1/./x",
    "http://[::1]:11434/v1",
    "https://[::1]/v1",
    "https://[fc00::1]/v1",
    "https://[fe80::1]/v1",
    "https://127.0.0.1/v1",
    "https://localhost/v1",
    "https://10.0.0.1/v1",
    "https://172.16.0.1/v1",
    "https://192.168.1.1/v1",
    "https://169.254.169.254/v1",
    "https://0.0.0.0/v1",
    "https://0x7f000001/v1",
    "https://2130706433/v1",
    "https://127.1/v1",
    "https://0177.0.0.1/v1",
    "https://[::ffff:127.0.0.1]/v1",
    "https://100.64.0.1/v1",
    "https://192.0.2.10/v1",
    "https://198.18.0.1/v1",
    "https://240.0.0.1/v1",
    "https://[ff02::1]/v1",
    "https://service.internal/v1",
    "https://printer.local/v1",
    "https://foo.localhost/v1",
    "http://0x7f000001:11434/v1",
    "http://2130706433:11434/v1",
    "http://127.1:11434/v1",
  ];
  for (const bad of invalid) {
    assert.equal(validateAiBaseUrl(bad).ok, false, `expected invalid: ${JSON.stringify(bad)}`);
  }
  assert.equal(isLoopbackBaseUrl("http://127.0.0.1:11434/v1"), true);
  assert.equal(isLoopbackBaseUrl("http://localhost/v1"), true);
  assert.equal(isLoopbackBaseUrl("http://[::1]:11434/v1"), false);
  assert.equal(isLoopbackBaseUrl("https://api.openai.com/v1"), false);
  // Private/loopback https literals are rejected by the SSRF guard.
  for (const bad of [
    "https://169.254.169.254/v1",
    "https://192.168.1.1/v1",
    "https://10.0.0.1/v1",
    "https://127.0.0.1/v1",
    "https://localhost/v1",
    "http://[::1]:11434/v1",
    "https://api.example.com/v1/%2e%2e/new",
    "https://0x7f000001/v1",
    "https://2130706433/v1",
    "https://127.1/v1",
    "https://0177.0.0.1/v1",
    "https://[::ffff:127.0.0.1]/v1",
    "https://100.64.0.1/v1",
    "http://0x7f000001:11434/v1",
  ]) {
    assert.equal(validateAiBaseUrl(bad).ok, false, `expected invalid: ${bad}`);
  }
});

test("config readiness matches backend requirements", () => {
  assert.equal(
    checkAiAdvisorConfig({ aiAdvisorBaseUrl: "", aiAdvisorLiveModel: "m" }, "live").ready,
    false
  );
  assert.equal(
    checkAiAdvisorConfig(
      { aiAdvisorBaseUrl: "https://api.deepseek.com/v1", aiAdvisorApiKey: "", aiAdvisorLiveModel: "deepseek-chat" },
      "live"
    ).ready,
    false
  );
  assert.equal(
    checkAiAdvisorConfig(
      { aiAdvisorBaseUrl: "http://127.0.0.1:11434/v1", aiAdvisorApiKey: "", aiAdvisorLiveModel: "qwen2.5:14b" },
      "live"
    ).ready,
    true
  );
  assert.equal(
    checkAiAdvisorConfig(
      { aiAdvisorBaseUrl: "https://api.openai.com/v1", aiAdvisorApiKey: "sk-x", aiAdvisorLiveModel: "gpt-4o-mini" },
      "review"
    ).ready,
    true,
    "review mode reuses live model when review model is empty"
  );
  assert.equal(
    checkAiAdvisorConfig(
      { aiAdvisorBaseUrl: "https://api.openai.com/v1", aiAdvisorApiKey: "sk-x", aiAdvisorLiveModel: "", aiAdvisorReviewModel: "" },
      "live"
    ).ready,
    false
  );
});

test("structured advisor markdown is parsed into core/steps/cautions", () => {
  const raw = `### 核心建议
先解掉对手的 2 攻随从，再站场。
### 推荐步骤
1. 用法术解掉敌方随从
2. 打出 3 费随从
- 留 1 费过牌
### 注意事项
- 防对手 4 费 AOE
- 注意血量差
`;
  const parsed = parseAdvisorContent(raw);
  assert.equal(parsed.structured, true);
  assert.equal(parsed.core, "先解掉对手的 2 攻随从，再站场。");
  assert.deepEqual(parsed.steps, ["用法术解掉敌方随从", "打出 3 费随从", "留 1 费过牌"]);
  assert.deepEqual(parsed.cautions, ["防对手 4 费 AOE", "注意血量差"]);
});

test("inline section headings and JSON fenced blocks are parsed", () => {
  const inline = parseAdvisorContent(`核心建议：直接打脸赢下比赛
推荐步骤：1. 打火球术；2. 下回合收尾
注意事项：防斩杀`);
  assert.equal(inline.structured, true);
  assert.equal(inline.core, "直接打脸赢下比赛");
  assert.ok(inline.steps.length >= 1);

  const fenced = parseAdvisorContent(
    "```json\n{\"core_advice\":\"控场\",\"steps\":[\"解法术\",\"上随从\"],\"cautions\":[\"防AOE\"]}\n```"
  );
  assert.equal(fenced.structured, true);
  assert.equal(fenced.core, "控场");
  assert.deepEqual(fenced.steps, ["解法术", "上随从"]);
  assert.deepEqual(fenced.cautions, ["防AOE"]);
});

test("unstructured model output degrades to raw text without throwing", () => {
  const raw = "先打脸，再看情况解场。";
  const parsed = parseAdvisorContent(raw);
  assert.equal(parsed.structured, false);
  assert.equal(parsed.raw, raw);
  assert.equal(parsed.core, "");
  const empty = parseAdvisorContent("   ");
  assert.equal(empty.structured, false);
  assert.equal(empty.raw, "");
  const brokenJson = parseAdvisorContent("{not valid json");
  assert.equal(brokenJson.structured, false);
  assert.equal(brokenJson.raw, "{not valid json");
});

test("review markdown parser renders headings, paragraphs, unordered and ordered lists", () => {
  const blocks = parseReviewBlocks(`## 本局总评
这是一局节奏对抗。

### 关键转折回合
- 第 3 回合
- 第 6 回合
1. 第一点
2. 第二点
---`);
  assert.deepEqual(blocks[0], { type: "heading", level: 2, text: "本局总评" });
  assert.deepEqual(blocks[1], { type: "paragraph", text: "这是一局节奏对抗。" });
  assert.deepEqual(blocks[2], { type: "heading", level: 3, text: "关键转折回合" });
  assert.deepEqual(blocks[3], { type: "list", items: ["第 3 回合", "第 6 回合"] });
  assert.deepEqual(blocks[4], { type: "ordered", items: ["第一点", "第二点"] });
});

test("inline bold splitting keeps plain segments and bold segments", () => {
  assert.deepEqual(splitInlineBold("先 **解场** 再 **站场**"), [
    { bold: false, text: "先 " },
    { bold: true, text: "解场" },
    { bold: false, text: " 再 " },
    { bold: true, text: "站场" },
  ]);
  assert.deepEqual(splitInlineBold("plain"), [{ bold: false, text: "plain" }]);
});

test("advisor answer staleness follows turn and phase progression", () => {
  assert.equal(isAdvisorAnswerStale({ turn: 3, phase: "PLAYING" }, { turn: 3, phase: "PLAYING" }), false);
  assert.equal(isAdvisorAnswerStale({ turn: 3, phase: "PLAYING" }, { turn: 4, phase: "PLAYING" }), true);
  assert.equal(isAdvisorAnswerStale({ turn: 0, phase: "MULLIGAN" }, { turn: 1, phase: "PLAYING" }), true);
  assert.equal(isAdvisorAnswerStale(null, { turn: 2, phase: "PLAYING" }), false);
});

test("footer formats model, latency and token usage", () => {
  assert.equal(
    formatAdvisorFooter({ model: "deepseek-chat", latencyMs: 2400, promptTokens: 300, completionTokens: 120 }),
    "deepseek-chat · 2.4s · 420 tokens"
  );
  assert.equal(formatAdvisorFooter({}), "");
});

test("overlay panel only renders when enabled and registers interactive/scroll targets", () => {
  const src = readFileSync("src/overlay/AiAdvisorPanel.tsx", "utf8");
  assert.match(src, /if \(!enabled\) return null;/);
  assert.match(src, /if \(!inGame && locked\) return null;/);
  assert.match(src, /registerInteractiveTarget\("ai-advisor-ask-btn"\)/);
  assert.match(src, /registerScrollContainer\("ai-advisor-body"\)/);
  assert.match(src, /parseAdvisorContent/);
  // Ask must only be triggered from the click handler, never automatically in an effect.
  assert.equal((src.match(/askAiAdvisorLive/g) ?? []).length, 1);
  assert.match(src, /onClick=\{\(\) => void handleAsk\(\)\}/);
});

test("plugins page hosts two peer plugin cards and never overwrites API key on preset click", () => {
  const src = readFileSync("src/components/PluginsPage.tsx", "utf8");
  assert.match(src, /AI 军师与战后复盘/);
  assert.match(src, /HearthPilot/);
  assert.match(src, /通用大模型 \(BYOK\)/);
  assert.match(src, /零环境依赖/);
  assert.match(src, /按需调用/);
  assert.match(src, /本地模型/);
  assert.match(src, /仅标准模式/);
  assert.match(src, /独立部署/);
  assert.match(src, /applyAiAdvisorPreset/);
  assert.match(src, /近期可复盘对局/);
  assert.match(src, /if \(aiEnabled && !hpEnabled\) setSelected\(PLUGIN_TAB_AI\);/);
  assert.match(src, /setApiKey\(""\)/);
});


test("plugin disable toggle submits only enabled=false even with invalid unsaved form values", () => {
  const src = readFileSync("src/components/PluginsPage.tsx", "utf8");
  const aiToggle = src.match(/const handleToggleEnabled = async \(\) => \{[\s\S]*?\n  \};/g);
  assert.ok(aiToggle && aiToggle.length >= 1);
  const aiSection = aiToggle[aiToggle.length - 1];
  const disableBranch = aiSection.match(/if \(!nextEnabled\) \{([\s\S]*?)\n    \}/);
  assert.ok(disableBranch, "disable branch must exist");
  assert.match(disableBranch[1], /persistPatch\(\{ aiAdvisorEnabled: false \}\)/);
  assert.equal(/validateBaseUrlField|aiAdvisorBaseUrl|checkAiAdvisorConfig/.test(disableBranch[1]), false);
  // Enabling still validates configuration.
  assert.match(aiSection, /checkAiAdvisorConfig/);
});

test("review modal and stats only generate when plugin is enabled and cancel in-flight reviews", () => {
  const modal = readFileSync("src/components/AiReviewModal.tsx", "utf8");
  assert.match(modal, /api\.getSettings\(\)/);
  assert.match(modal, /if \(!enabled\) \{/);
  assert.match(modal, /AI 军师插件当前已关闭/);
  assert.match(modal, /pluginEnabled === false/);
  assert.match(modal, /cancelAiAdvisorReview/);
  assert.match(modal, /disabled=\{busy \|\| pluginEnabled === false \|\| !timelineAvailable\}/);
  assert.match(modal, /该局时间轴已滚出保留上限，当前仅支持只读查看已缓存复盘/);
  assert.match(modal, /match\.hasTimeline !== false/);
  assert.match(
    modal,
    /api\.getMatchAiReview\(match\.matchId\)[\s\S]*?if \(cached\)[\s\S]*?if \(!enabled\)[\s\S]*?void generate\(false\)/,
    "cached lookup and disabled gate precede generation"
  );

  const stats = readFileSync("src/components/MatchStats.tsx", "utf8");
  assert.doesNotMatch(stats, /api\.listReviewableMatches/);
  assert.match(stats, /matchPage\?\.items[\s\S]*m\.hasTimeline \|\| m\.hasReview/);
  assert.match(stats, /api\.getSettings\(\)/);
  assert.match(stats, /disabled=\{!aiAdvisorEnabled && !reviewableMatches\[m\.id\]\.hasReview\}/);
  assert.match(stats, /只读查看已缓存的 AI 深度复盘/);
});

test("summary, cloud refresh and local mulligan paths stay independent", () => {
  const read = path => readFileSync(path, "utf8");
  assert.doesNotMatch(read("src/App.tsx"), /api\.getGameState\(/);
  const meta = read("src/components/MetaBrowser.tsx");
  assert.match(meta, /finally \{\s*if \(mseq === manifestSeqRef\.current\) \{\s*setLoadingManifest\(false\);\s*setRefreshing\(false\)/);
  assert.match(meta, /currentSlice = sliceMatchesSelection\s*\?\s*sliceResp\s*:\s*memSnapshot[\s\S]*?:\s*null/);
  assert.match(meta, /metaSliceStatus\(currentSlice, universalLoading\)/);
  const ipc = read("src/lib/tauri.ts");
  assert.doesNotMatch(ipc, /sync_deck_mulligan|mulligan-guide-updated|list_deck_mulligan_guides/);
  assert.match(ipc, /lookup_mulligan_guide/);
  assert.match(ipc, /set_mulligan_rank/);
  for (const file of ["src/lib/tauri.ts", "src-tauri/src/commands/meta.rs", "src-tauri/src/lib.rs",
    "src-tauri/src/meta_browser.rs", "src-tauri/src/storage.rs"]) {
    assert.doesNotMatch(read(file), /linkDeckHsguru|link_deck_hsguru|update_deck_hsguru_link\(/);
  }
  const backend = read("src-tauri/src/lib.rs");
  assert.match(backend, /commands::meta::lookup_mulligan_guide/);
  assert.match(backend, /commands::meta::set_mulligan_rank/);
});
test("release checks tag input before checkout and verifies commit and versions twice", () => {
  const workflow = readFileSync(".github/workflows/release.yml", "utf8");
  assert.ok(workflow.indexOf("-cnotmatch") < workflow.indexOf("actions/checkout"));
  assert.match(workflow, /ref: refs\/tags\//);
  for (const part of ["git rev-parse --verify HEAD","git ls-remote","src-tauri/tauri.conf.json","cargo metadata"]) {
    assert.equal(workflow.split(part).length, 3);
  }
});
