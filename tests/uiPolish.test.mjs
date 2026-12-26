import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

test("card browser exposes top-right sync button with notice, loading state and callback refresh", () => {
  const src = readFileSync("src/components/CardBrowser.tsx", "utf8");
  assert.match(src, /同步最新卡牌/);
  assert.match(src, /同步中\.\.\./);
  assert.match(src, /api\.syncCardDb\(locale\)/);
  assert.match(src, /onCardDbChanged\(status\)/);
  assert.match(src, /disabled=\{syncingDb\}/);
  assert.match(src, /syncNotice/);
  assert.match(src, /role=\{syncNotice\.kind === "err" \? "alert" : "status"\}/);
  assert.match(src, /setTimeout\(\(\) => \{[\s\S]{0,160}setSyncNotice/);
  assert.match(src, /aria-label="关闭同步提示"/);
  // Header action group sits beside the scope-count pill.
  const headerBlock = src.slice(src.indexOf("卡牌图鉴"), src.indexOf("Unsynced Seed DB Banner"));
  assert.match(headerBlock, /同步最新卡牌/);
  assert.match(headerBlock, /当前范围共/);
});

test("meta browser removes import actions, decorative top bars, and uses compact two-column deck cards", () => {
  const src = readFileSync("src/components/MetaBrowser.tsx", "utf8");
  assert.equal(src.includes("导入卡组库"), false);
  assert.equal(src.includes("导入并追踪"), false);
  assert.equal(src.includes("handleImportDeck"), false);
  assert.equal(src.includes("handleSetActiveImportedDeck"), false);
  assert.equal(src.includes("Download"), false);
  assert.equal(src.includes("Target"), false);
  assert.equal(src.includes("linear-gradient(90deg"), false);
  assert.equal(src.includes("h-1 w-full"), false);
  // Decks use two independent responsive flex waterfall columns on >=768px so
  // expanding a card in one column never shifts the other column; narrow screens
  // render a single original-order column without duplicate DOM.
  assert.match(src, /window\.matchMedia\("\(min-width: 768px\)"\)/);
  assert.match(src, /mql\.addEventListener\("change", onChange\)/);
  assert.match(src, /mql\.removeEventListener\("change", onChange\)/);
  assert.match(src, /mql\.addListener\(onChange\)/);
  assert.match(src, /mql\.removeListener\(onChange\)/);
  assert.match(src, /grid grid-cols-2 gap-3 items-start/);
  const leftCol = src.includes('idx % 2 === 0 ? renderDeckCard(deck, idx) : null');
  const rightCol = src.includes('idx % 2 === 1 ? renderDeckCard(deck, idx) : null');
  assert.equal(leftCol, true);
  assert.equal(rightCol, true);
  assert.match(src, /filteredDecks\.map\(\(deck, idx\) => renderDeckCard\(deck, idx\)\)/);
  const columnCls = (src.match(/flex flex-col gap-3 min-w-0/g) ?? []).length;
  assert.ok(columnCls >= 2, "two independent flex columns must exist");
  // The deck cards keep stable collapsed heights and independent columns.
  assert.match(src, /p-3 space-y-2\.5/);
  assert.match(src, /flex h-11 items-start justify-between gap-2/);
  assert.match(src, /h-4 truncate text-\[10px\] leading-4/);
  assert.match(src, /h-\[48px\]/);
  assert.match(src, /flex h-7 shrink-0 items-end gap-0\.5/);
  assert.match(src, /flex h-7 items-center/);
  assert.doesNotMatch(src, /环境梯队|subTab|metaSortBy|\.tiers|<select\b/);
  assert.equal((src.match(/<AppleSelect\b/g) ?? []).length, 6);
  assert.match(src, /aria-pressed=\{selectedArchetype === key\}/);
  assert.match(src, /setActiveArchetypeFilter\(selectedArchetype === key \? null : key\)/);
  assert.match(src, /setExpandedDeckId\(null\);[\s\S]*?\[activeSlice\?\.key, baseSource\]/);
  assert.match(src, /setActiveArchetypeFilter\(null\);[\s\S]*?\[baseSource\]/);
  assert.match(src, /key !== "NEUTRAL" && \(classCounts\[key\] \|\| key === classFilter\)/);
  assert.match(src, /重置筛选/);
  assert.match(src, /currentSlice\?\.periodLabel[\s\S]*?activeSlice\.periodLabel/);
  assert.match(src, /< minGamesFilter/);
  // No UI interpolation of raw baseUrl / defaultApiBaseUrl.
  assert.equal(src.includes("defaultApiBaseUrl"), false);
  assert.equal(/\{[^}\n]*\b(baseUrl|defaultApiBaseUrl)\b/.test(src), false);
  // All user-facing error/notice/toast messages pass through the frontend sanitizer.
  assert.match(src, /sanitizeMetaErrorMessage\(notice\.text\)/);
  assert.match(src, /sanitizeMetaErrorMessage\(toast\.title\)/);
  assert.match(src, /sanitizeMetaErrorMessage\(toast\.message\)/);
  assert.match(src, /sanitizeMetaErrorMessage\(raw\)/);
});

test("about page removes the diagnostic card and drops unused props", () => {
  const about = readFileSync("src/components/AboutPage.tsx", "utf8");
  for (const removed of [
    "快速诊断辅助",
    "diagnosticSummary",
    "openLogs",
    "copyText(diagnosticSummary",
    "复制诊断摘要",
    "打开运行日志目录",
    "FileSearch",
    "FolderOpen",
    "detectPlatform",
    "cardDb",
    "logConfig",
  ]) {
    assert.equal(about.includes(removed), false, `should be removed: ${removed}`);
  }
  assert.match(about, /export const AboutPage: React\.FC = \(\) =>/);
  // QQ group and plain-text email cards remain intact and symmetric.
  assert.match(about, /1128868170/);
  assert.match(about, /pikaconan@qq\.com/);
  assert.equal(about.includes("mailto:"), false);
  assert.match(about, /grid grid-cols-1 gap-2\.5 sm:grid-cols-2/);

  const app = readFileSync("src/App.tsx", "utf8");
  assert.match(app, /<AboutPage \/>/);
  assert.match(app, /<MetaBrowser \/>/);
  assert.equal(app.includes("<MetaBrowser\n"), false);
  assert.equal(app.includes("<AboutPage logConfig"), false);
});

test("meta cloud sanitizer has no URL or service-domain leakage", () => {
  const src = readFileSync("src/lib/metaCloud.ts", "utf8");
  assert.match(src, /export function sanitizeMetaErrorMessage/);
  assert.match(src, /workers\\\.dev/);
  assert.match(src, /https\?:\\\/\\\//);
});


test("match stats top toolbar combines sub-tabs and mode filters in one balanced card", () => {
  const src = readFileSync("src/components/MatchStats.tsx", "utf8");
  assert.equal(src.includes("{/* Mode Filter Bar (shared by Overview & Match Records) */}"), false);
  const start = src.indexOf("{/* Unified compact toolbar");
  const end = src.indexOf("{/* Sub-Tab 1: Overview */}", start);
  assert.ok(start >= 0 && end > start, "unified toolbar block must exist");
  const toolbar = src.slice(start, end);
  assert.match(
    toolbar,
    /apple-card flex flex-wrap items-center justify-between gap-x-3 gap-y-2 rounded-2xl px-4 py-2\.5/
  );
  // Left side: three main sub-tabs with compact rounded-xl segmented container.
  for (const label of ["战绩总览", "对局记录", "录像管理"]) {
    assert.ok(toolbar.includes(label), `missing main tab ${label}`);
  }
  assert.match(toolbar, /rounded-xl border border-\[var\(--border\)\] bg-\[var\(--bg-subtle\)\] p-0\.5/);
  // Right side: mode filter tabs share the same row for overview/matches.
  assert.match(toolbar, /filterTabs\.map\(\(t\) =>/);
  assert.match(toolbar, /subTab === "overview" \|\| subTab === "matches"/);
  // Recordings sub-tab shows summary + directory button on the right.
  assert.match(toolbar, /storageSummary\.totalCount/);
  assert.match(toolbar, /api\.openRecordingsRoot\(\)/);
  // Recording indicator and matches-tab recording shortcuts live in the secondary strip.
  const secondaryStart = toolbar.indexOf("Secondary status strip");
  assert.ok(secondaryStart > 0);
  const secondary = toolbar.slice(secondaryStart);
  assert.match(secondary, /recorderStatus\?\.recording/);
  assert.match(secondary, /subTab === "matches" && storageSummary/);
  assert.match(secondary, /subTab === "matches" && \(/);
  // Preserve existing features: copy report, AI review modal, recording filter.
  assert.match(src, /handleCopyDailyReport/);
  assert.match(src, /AiReviewModal/);
  assert.match(src, /filteredRecordings/);
});


test("sidebar log pending button renders strictly only when log config is known unconfigured", () => {
  const app = readFileSync("src/App.tsx", "utf8");
  assert.equal(app.includes("日志状态"), false, "static always-on log status row must be absent");
  assert.equal(app.includes('? "已就绪" : "待配置"'), false);
  assert.match(
    app,
    /\{logConfig && !logConfig\.configured && \(\s*<button\s+type="button"/
  );
  const blockStart = app.indexOf("{logConfig && !logConfig.configured && (");
  const blockEnd = app.indexOf("{recorderStatus?.recording && (", blockStart);
  assert.ok(blockStart >= 0 && blockEnd > blockStart);
  const block = app.slice(blockStart, blockEnd);
  assert.match(block, /AlertTriangle/);
  assert.match(block, /日志待配置/);
  assert.match(block, /去设置/);
  assert.match(block, /border-amber-500\/35 bg-amber-500\/12/);
  assert.match(block, /setStatsDeck\(null\);/);
  assert.match(block, /setFocusDeckId\(null\);/);
  assert.match(block, /setTab\("settings"\);/);
  assert.match(block, /cursor-pointer/);
});

test("sidebar footer has no temporary flags or overlay lock button and keeps theme/REC/status prompts", () => {
  const app = readFileSync("src/App.tsx", "utf8");
  for (const removed of [
    "hearthlens.tmpSidebarFooter",
    "sidebarFooterFlags",
    "readSidebarFooterFlags",
    "updateSidebarFooterFlag",
    "SIDEBAR_FOOTER_STORAGE_KEY",
    "解锁浮窗拖拽",
    "锁定浮窗穿透",
    "解锁拖拽（需先开游戏）",
    "toggleOverlayLock",
    "canToggleOverlayLock",
    "isOverlayLocked",
    "setOverlayLocked",
  ]) {
    assert.equal(app.includes(removed), false, `should be removed: ${removed}`);
  }
  assert.equal(/^\s*(Lock|Unlock),$/m.test(app), false);
  // Three-way theme segmented switcher stays above the log/REC/status stack.
  assert.match(app, /aria-label="外观主题"/);
  assert.match(app, /readCachedThemeMode/);
  for (const label of ["浅色", "随系统", "深色"]) {
    assert.ok(app.includes(`label: "${label}"`), `missing theme option ${label}`);
  }
  // Dynamic REC and pending log prompts remain.
  assert.match(app, /logConfig && !logConfig\.configured/);
  assert.match(app, /日志待配置/);
  assert.match(app, /recorderStatus\?\.recording/);
  assert.match(app, /REC 录屏中/);
  // Final sidebar stack order: theme switcher < log pending < REC < Hearthstone status card.
  const themeIdx = app.indexOf('aria-label="外观主题"');
  const logIdx = app.indexOf("{logConfig && !logConfig.configured && (");
  const recIdx = app.indexOf("{recorderStatus?.recording && (");
  const statusIdx = app.indexOf("{/* Single-line Hearthstone live status card */}");
  assert.ok(
    themeIdx >= 0 &&
      themeIdx < logIdx &&
      logIdx < recIdx &&
      recIdx < statusIdx,
    "sidebar footer final order must be theme, log pending, REC, Hearthstone status"
  );
});

test("settings page removes temporary debug card and sidebar footer flag props", () => {
  const settings = readFileSync("src/components/SettingsPage.tsx", "utf8");
  for (const removed of [
    "临时调试 · 侧边栏左下角元素开关",
    "SidebarFooterFlags",
    "sidebarFooterFlags",
    "onSidebarFooterFlagChange",
    "DEFAULT_SIDEBAR_FOOTER_FLAGS",
  ]) {
    assert.equal(settings.includes(removed), false, `should be removed: ${removed}`);
  }
});

test("settings page keeps overlay lock toggle entry in overlay visuals section", () => {
  const settings = readFileSync("src/components/SettingsPage.tsx", "utf8");
  assert.match(settings, /透明浮窗与性能监测/);
  assert.match(settings, /api\.setOverlayLocked\(!settings\.overlayLocked\)/);
  assert.match(settings, /浮窗已锁定（鼠标穿透）/);
  assert.match(settings, /已解锁拖拽布局/);
});


test("sidebar shows compact single-line live Hearthstone status below theme switcher at sidebar bottom", () => {
  const app = readFileSync("src/App.tsx", "utf8");
  const statusStart = app.indexOf("{/* Single-line Hearthstone live status card */}");
  const themeStart = app.indexOf('aria-label="外观主题"');
  assert.ok(statusStart >= 0 && themeStart >= 0 && themeStart < statusStart, "theme switcher must sit above the live status card");
  const statusEnd = app.indexOf("</aside>", statusStart);
  assert.ok(statusEnd > statusStart);
  const status = app.slice(statusStart, statusEnd);
  assert.match(
    status,
    /flex items-center justify-between gap-2 rounded-xl border border-\[var\(--border\)\] bg-\[var\(--bg-subtle\)\] px-3 py-2 text-\[11px\]/
  );
  // Active match state: breathing accent dot + phase/turn/fallback.
  assert.match(status, /gameState\?\.inGame \?/);
  assert.match(status, /bg-\[var\(--accent\)\] animate-pulse/);
  assert.match(status, /对局中/);
  assert.match(status, /gameState\?\.phase === "MULLIGAN"/);
  assert.match(status, /换牌阶段/);
  assert.match(status, /`第 \$\{gameState\?\.turn\} 回合`/);
  assert.match(status, /"进行中"/);
  assert.match(status, /font-mono text-\[10px\] text-\[var\(--accent-text\)\]/);
  // Hearthstone running but not in match.
  assert.match(status, /hearthstoneRunning \?/);
  assert.match(status, /bg-emerald-500/);
  assert.match(status, /炉石运行中/);
  assert.match(status, /等待对局/);
  // Not running default state.
  assert.match(status, /bg-slate-400\/70/);
  assert.match(status, /炉石未运行/);
  assert.match(status, /等待启动/);
  // Strictly single line: no deck-name row inside the status card.
  assert.equal(status.includes("activeDeckName"), false);
  assert.equal(status.includes("trackedDeck"), false);
  // Live status card remains pinned at the bottom of the sidebar controls.
  const headerClose = app.indexOf("</aside>");
  assert.ok(statusStart < headerClose && headerClose - statusStart < 3000);
});

test("all 7 non-deck-library primary pages share unified iconless header style and meta popular archetypes wrap", () => {
  const pages = [
    ["src/components/CardBrowser.tsx", "卡牌图鉴"],
    ["src/components/MetaBrowser.tsx", "环境卡组"],
    ["src/components/MatchStats.tsx", "战绩统计"],
    ["src/components/BnetAccountManager.tsx", "战网账号"],
    ["src/components/PluginsPage.tsx", "扩展插件"],
    ["src/components/SettingsPage.tsx", "系统设置"],
    ["src/components/AboutPage.tsx", "关于炉境"],
  ];
  for (const [file, title] of pages) {
    const src = readFileSync(file, "utf8");
    assert.match(
      src,
      new RegExp(
        `flex flex-wrap items-end justify-between gap-3 border-b border-\\[var\\(--border\\)\\] pb-3[\\s\\S]{0,160}<h1 className="text-lg font-bold tracking-tight text-\\[var\\(--text-primary\\)\\]">${title}<\\/h1>\\s*<p className="mt-0\\.5 text-xs text-\\[var\\(--text-secondary\\)\\]">`
      ),
      `${file} must use unified iconless header with title "${title}"`
    );
  }
  const meta = readFileSync("src/components/MetaBrowser.tsx", "utf8");
  assert.equal(meta.includes(">卡组榜<"), false);
  // Metadata pill row sits below the header divider rather than inside the header block.
  const metaHeaderStart = meta.indexOf("border-b border-[var(--border)] pb-3");
  const metaPillsStart = meta.indexOf('<div className="flex flex-wrap items-center gap-1.5 text-[11px]">');
  const metaNoticeStart = meta.indexOf("{/* Notice banners");
  assert.ok(metaHeaderStart >= 0 && metaPillsStart > metaHeaderStart && metaNoticeStart > metaPillsStart);
  const metaHeaderBlock = meta.slice(metaHeaderStart, metaPillsStart);
  assert.equal(metaHeaderBlock.includes("数据日"), false);
  assert.match(metaHeaderBlock, /刷新/);
  const metaPillsBlock = meta.slice(metaPillsStart, metaNoticeStart);
  assert.match(metaPillsBlock, /数据日[\s\S]*更新于[\s\S]*来源[\s\S]*statusLabel/);
  const popularStart = meta.indexOf("{popular.length > 1 && (");
  const popularEnd = meta.indexOf("{decks.length > 0 &&", popularStart);
  assert.ok(popularStart >= 0 && popularEnd > popularStart);
  const popularBlock = meta.slice(popularStart, popularEnd);
  assert.match(popularBlock, /flex flex-wrap items-center gap-x-2 gap-y-1\.5 text-xs/);
  assert.equal(popularBlock.includes("overflow-x-auto"), false);
  assert.equal(popularBlock.includes("whitespace-nowrap"), false);

  const accounts = readFileSync("src/components/BnetAccountManager.tsx", "utf8");
  assert.equal(accounts.includes("战网账号切换"), false);

  const plugins = readFileSync("src/components/PluginsPage.tsx", "utf8");
  assert.doesNotMatch(plugins, /<Plug\b/);
});
