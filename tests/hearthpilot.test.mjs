import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import {
  isHearthPilotManualActionEnabled,
  isHearthPilotMatchSupported,
  isHearthPilotReplayCancelledFooter,
  isHearthPilotReplayCompleted,
  isHearthPilotReplayFailedFooter,
  resolveHearthPilotReplayFailure,
} from "../src/lib/hearthpilot.ts";

test("HearthPilot standard-mode support rejects non-standard and unknown formats", () => {
  assert.equal(isHearthPilotMatchSupported("STANDARD"), true);
  assert.equal(isHearthPilotMatchSupported("standard"), true);
  assert.equal(isHearthPilotMatchSupported("WILD"), false);
  assert.equal(isHearthPilotMatchSupported("BATTLEGROUNDS"), false);
  assert.equal(isHearthPilotMatchSupported("UNKNOWN"), false);
  assert.equal(isHearthPilotMatchSupported(""), false);
  assert.equal(isHearthPilotMatchSupported(null), false);
});

test("manual analyze/winrate buttons are disabled in layout preview and paused/non-standard states", () => {
  assert.equal(
    isHearthPilotManualActionEnabled({ locked: true, gameFormat: "STANDARD" }),
    true
  );
  assert.equal(
    isHearthPilotManualActionEnabled({ locked: false, gameFormat: "STANDARD" }),
    false,
    "unlocked layout preview must not allow manual actions"
  );
  assert.equal(
    isHearthPilotManualActionEnabled({
      locked: true,
      gameFormat: "STANDARD",
      pausedReason: "仅支持标准模式，当前非标准对局已暂停",
    }),
    false,
    "paused state must disable manual actions"
  );
  assert.equal(
    isHearthPilotManualActionEnabled({ locked: true, gameFormat: "WILD" }),
    false
  );
  assert.equal(
    isHearthPilotManualActionEnabled({ locked: true, gameFormat: "STANDARD", busy: true }),
    false
  );
});

test("overlay panel uses the shared gate and hides non-standard locked panels", () => {
  const src = readFileSync("src/overlay/HearthPilotPanel.tsx", "utf8");
  assert.match(src, /isHearthPilotManualActionEnabled/);
  assert.match(src, /isHearthPilotMatchSupported/);
  assert.match(src, /if \(locked && \(!visible \|\| !isStandard\)\) return null;/);
  const advise = src.match(/hp-advise-btn[\s\S]*?<\/button>/);
  const winrate = src.match(/hp-winrate-btn[\s\S]*?<\/button>/);
  assert.ok(advise && /disabled=\{!manualActionsEnabled\}/.test(advise[0]));
  assert.ok(winrate && /disabled=\{!manualActionsEnabled\}/.test(winrate[0]));
});

test("plugins page exposes a manual retry button for circuit-open error state", () => {
  const src = readFileSync("src/components/PluginsPage.tsx", "utf8");
  assert.match(src, /hpState\?\.phase === "error"/);
  assert.match(src, /手动重试启动/);
});

test("replay notice reconciliation detects cancelled/completed backend states", () => {
  assert.equal(
    isHearthPilotReplayCancelledFooter(
      "历史日志追平后检测到进行中的实战对局，已取消排队的离线回放"
    ),
    true
  );
  assert.equal(
    isHearthPilotReplayCancelledFooter("实战对局已开始，已作废未完成的离线回放"),
    true
  );
  assert.equal(
    isHearthPilotReplayCancelledFooter("实战对局进行中，暂不执行离线回放"),
    true
  );
  assert.equal(
    isHearthPilotReplayCancelledFooter("历史日志已追平，离线回放已排队，模型就绪后自动开始"),
    false
  );
  assert.equal(
    isHearthPilotReplayCompleted({
      responseKind: "advise",
      footer: "评估完成 · 1 节点",
      inGame: false,
    }),
    true
  );
  assert.equal(
    isHearthPilotReplayCompleted({
      responseKind: "advise",
      footer: "评估完成 · 1 节点",
      inGame: true,
    }),
    false
  );
});

test("replay failure resolution aligns footer phrases and structurally falls back on phase=error", () => {
  assert.equal(isHearthPilotReplayFailedFooter("评估失败"), true);
  assert.equal(isHearthPilotReplayFailedFooter("离线回放评估失败"), true);
  assert.equal(
    resolveHearthPilotReplayFailure({
      phase: "error",
      lastError: null,
      footer: "评估失败",
    }),
    "评估失败"
  );
  assert.equal(
    resolveHearthPilotReplayFailure({
      phase: "error",
      lastError: null,
      footer: "某些未列出的终端提示",
    }),
    "某些未列出的终端提示"
  );
  assert.equal(
    resolveHearthPilotReplayFailure({
      phase: "error",
      lastError: null,
      footer: "",
    }),
    "离线回放评估失败"
  );
  assert.equal(
    resolveHearthPilotReplayFailure({
      phase: "booting",
      lastError: null,
      footer: "正在追平历史日志，完成后自动开始离线回放…",
    }),
    null
  );
});

test("plugins page reconciles replay notice via structured failure resolution", () => {
  const src = readFileSync("src/components/PluginsPage.tsx", "utf8");
  assert.match(src, /resolveHearthPilotReplayFailure/);
  assert.match(src, /phase: hpState\?\.phase/);
  assert.match(src, /lastError: hpState\?\.lastError/);
  assert.match(src, /if \(failure\) \{\s*setNotice\(\{ kind: "err", text: failure \}\);/);
});

test("replay failure footer without lastError is detected as terminal failure", () => {
  assert.equal(isHearthPilotReplayFailedFooter("日志中未解析到我方回合"), true);
  assert.equal(isHearthPilotReplayFailedFooter("未找到指定的 Power.log 文件"), true);
  assert.equal(isHearthPilotReplayFailedFooter("无法回放日志"), true);
  assert.equal(isHearthPilotReplayFailedFooter("离线回放评估失败"), true);
  assert.equal(isHearthPilotReplayFailedFooter("正在解析离线日志…"), false);
  assert.equal(isHearthPilotReplayFailedFooter("引擎预热中，就绪后自动开始离线回放…"), false);
  assert.equal(isHearthPilotReplayFailedFooter("评估完成 · 1 节点 · 0.01 秒"), false);
});
