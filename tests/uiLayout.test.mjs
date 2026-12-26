import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

test("plugins page peer cards use restrained floating-vs-recessed selection", () => {
  const src = readFileSync("src/components/PluginsPage.tsx", "utf8");
  const start = src.indexOf("{/* Peer plugin selector cards */}");
  const end = src.indexOf("{/* Selected plugin detail panel */}");
  assert.ok(start >= 0 && end > start);
  const cards = src.slice(start, end);
  // Selected: fine accent border + elevated foreground card + small current pill.
  assert.match(
    cards,
    /border-\[var\(--accent\)\]\/75 bg-\[var\(--bg-elevated\)\] shadow-\[var\(--shadow-hover\)\] ring-1 ring-\[var\(--accent-border\)\]/
  );
  assert.match(cards, /rounded-xl border \$\{[\s\S]{0,80}?border-\[var\(--accent-border\)\] bg-\[var\(--accent-soft\)\] text-\[var\(--accent\)\]/);
  assert.match(cards, /rounded-md bg-\[var\(--accent-soft\)\] px-1\.5 py-0\.5 text-\[10px\] font-medium text-\[var\(--accent-text\)\]/);
  assert.equal((cards.match(/>\s*当前\s*</g) ?? []).length, 2);
  // Unselected: clearly recessed with neutral icon container and secondary title.
  assert.match(
    cards,
    /border-\[var\(--border\)\] bg-\[var\(--bg-subtle\)\]\/40 opacity-60 hover:opacity-90 hover:bg-\[var\(--bg-elevated\)\]\/70 hover:border-\[var\(--border-strong\)\] shadow-none/
  );
  assert.match(cards, /border-\[var\(--border\)\] bg-\[var\(--bg-subtle\)\] text-\[var\(--text-tertiary\)\]/);
  assert.match(cards, /text-\[var\(--text-secondary\)\]/);
  // Tags stay uniformly neutral (no blue selected tag variant).
  const tagClasses = cards.match(/className="rounded-full border border-\[var\(--border\)\] bg-\[var\(--bg-subtle\)\] px-2 py-0\.5 text-\[10px\] font-medium text-\[var\(--text-secondary\)\]"/g) ?? [];
  assert.equal(tagClasses.length, 2, "both tag groups must use neutral styling");
  // Heavy decorations removed.
  assert.equal(cards.includes("ring-2"), false);
  assert.equal(cards.includes("当前配置中"), false);
  assert.equal(cards.includes("点击切换配置"), false);
  assert.equal(cards.includes("inset-y-0 left-0"), false);
  assert.equal(cards.includes("bg-[var(--accent)] text-white"), false);
});

test("deck library uses flex height chain with fixed import area and independently scrolling list/detail", () => {
  const app = readFileSync("src/App.tsx", "utf8");
  assert.match(app, /tab === "decks" \? "lg:flex lg:flex-col lg:overflow-hidden lg:min-h-0" : ""/);
  assert.match(app, /className="mb-3 shrink-0 rounded-xl/);
  assert.match(app, /className="mb-4 flex shrink-0 items-center/);

  const deck = readFileSync("src/components/DeckLibrary.tsx", "utf8");
  assert.match(deck, /space-y-5 lg:space-y-0 lg:flex lg:flex-col lg:gap-4 lg:flex-1 lg:min-h-0/);
  assert.match(deck, /apple-card shrink-0 rounded-2xl p-4/);
  assert.match(deck, /grid grid-cols-1 gap-5 lg:grid-cols-12 lg:flex-1 lg:min-h-0/);
  assert.match(deck, /lg:col-span-5 flex flex-col gap-2\.5 lg:min-h-0/);
  assert.match(deck, /space-y-2 lg:flex-1 lg:min-h-0 lg:overflow-y-auto lg:pr-1/);
  assert.match(deck, /apple-card lg:col-span-7 rounded-2xl p-4 lg:h-full lg:min-h-0 lg:flex lg:flex-col/);
  assert.equal(deck.includes("lg:sticky"), false);
  assert.match(deck, /lg:flex-1 lg:min-h-0 lg:max-h-none/);
  // DeckLibrary uses pure automatic tracking with a read-only active badge (no manual switch button).
  assert.equal(deck.includes("设为当前"), false);
  assert.equal(deck.includes("handleSetActive"), false);
  assert.equal(deck.includes("setActiveDeck"), false);
  assert.equal(deck.includes("一键导入并启用"), false);
  assert.match(deck, /一键导入/);
  assert.match(deck, /当前追踪/);
  assert.match(deck, /disabled=\{busyDeck \|\| \(inGame && isActive\)\}/);
  // Copy deck code button uses fixed centered width to prevent jitter between "复制" and "已复制".
  assert.match(
    deck,
    /title="复制卡组代码到剪贴板"\s+className="apple-btn-secondary inline-flex w-\[72px\] items-center justify-center gap-1 whitespace-nowrap rounded-lg px-2 py-1 text-\[11px\] font-medium shrink-0"/
  );
});
