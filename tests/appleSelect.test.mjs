import assert from "node:assert/strict";
import { readdirSync, readFileSync, statSync } from "node:fs";
import path from "node:path";
import test from "node:test";
import {
  SELECT_MENU_GAP_PX,
  SELECT_MENU_MAX_HEIGHT_PX,
  SELECT_MENU_VIEWPORT_MARGIN_PX,
  computeSelectMenuLayout,
  findFirstEnabledIndex,
  findInitialActiveIndex,
  findLastEnabledIndex,
  getNextEnabledIndex,
} from "../src/lib/selectMenu.ts";

function collectSourceFiles(dir) {
  const out = [];
  for (const entry of readdirSync(dir)) {
    const full = path.join(dir, entry);
    const st = statSync(full);
    if (st.isDirectory()) {
      out.push(...collectSourceFiles(full));
    } else if (/\.(tsx|ts|jsx|js)$/.test(entry)) {
      out.push(full);
    }
  }
  return out;
}

test("computeSelectMenuLayout opens downward by default and flips upward when bottom space is tight", () => {
  assert.equal(SELECT_MENU_GAP_PX, 4);
  // Ample space below -> opens downward, minWidth >= trigger.width
  const down = computeSelectMenuLayout({
    triggerRect: { left: 120, right: 200, top: 100, bottom: 128, width: 80, height: 28 },
    viewportWidth: 1280,
    viewportHeight: 720,
    optionCount: 3,
    measuredMenuWidth: 78,
  });
  assert.equal(down.placement, "bottom");
  assert.equal(down.top, 128 + SELECT_MENU_GAP_PX);
  assert.equal(down.left, 120);
  assert.equal(down.minWidth, 80);
  assert.equal(down.left + down.minWidth, 200);
  assert.equal(down.maxHeight, SELECT_MENU_MAX_HEIGHT_PX);

  // Near bottom edge -> flips upward automatically without overflowing viewport
  const up = computeSelectMenuLayout({
    triggerRect: { left: 120, right: 260, top: 640, bottom: 672, width: 140, height: 32 },
    viewportWidth: 1280,
    viewportHeight: 720,
    optionCount: 8,
    measuredMenuHeight: 240,
  });
  assert.equal(up.placement, "top");
  assert.equal(up.maxHeight, SELECT_MENU_MAX_HEIGHT_PX);
  assert.ok(up.top >= SELECT_MENU_VIEWPORT_MARGIN_PX);
  assert.equal(up.top, 640 - SELECT_MENU_GAP_PX - 240);

  // Tight viewport height clamps maxHeight so menu never overflows
  const tight = computeSelectMenuLayout({
    triggerRect: { left: 50, right: 170, top: 180, bottom: 212, width: 120, height: 32 },
    viewportWidth: 800,
    viewportHeight: 360,
    optionCount: 20,
  });
  assert.equal(tight.placement, "top");
  assert.ok(tight.maxHeight <= 180 - SELECT_MENU_GAP_PX - SELECT_MENU_VIEWPORT_MARGIN_PX);
  assert.ok(tight.top >= SELECT_MENU_VIEWPORT_MARGIN_PX);
});

test("computeSelectMenuLayout clamps left/right viewport boundaries cleanly", () => {
  // Wide menu near right edge clamps left so left + measuredWidth <= vw - margin
  const nearRight = computeSelectMenuLayout({
    triggerRect: { left: 1120, right: 1240, top: 100, bottom: 132, width: 120, height: 32 },
    viewportWidth: 1280,
    viewportHeight: 720,
    optionCount: 4,
    measuredMenuWidth: 260,
  });
  assert.equal(nearRight.minWidth, 120);
  assert.ok(nearRight.left + 260 <= 1280 - SELECT_MENU_VIEWPORT_MARGIN_PX);
  assert.ok(nearRight.left >= SELECT_MENU_VIEWPORT_MARGIN_PX);

  // Trigger clipped past left edge clamps left to margin
  const nearLeft = computeSelectMenuLayout({
    triggerRect: { left: -20, right: 100, top: 100, bottom: 132, width: 120, height: 32 },
    viewportWidth: 1280,
    viewportHeight: 720,
    optionCount: 3,
  });
  assert.equal(nearLeft.left, SELECT_MENU_VIEWPORT_MARGIN_PX);
});

test("keyboard navigation helpers skip disabled options and support Home/End/wrap", () => {
  const opts = [
    { value: "a", label: "A", disabled: true },
    { value: "b", label: "B" },
    { value: "c", label: "C", disabled: true },
    { value: "d", label: "D" },
    { value: "e", label: "E", disabled: true },
  ];

  assert.equal(findFirstEnabledIndex(opts), 1);
  assert.equal(findLastEnabledIndex(opts), 3);
  assert.equal(findInitialActiveIndex(opts, "d"), 3);
  assert.equal(findInitialActiveIndex(opts, "a"), 1); // disabled selected falls back to first enabled

  // ArrowDown skips disabled index 2 -> lands on 3, then wraps skipping 4 & 0 -> lands on 1
  assert.equal(getNextEnabledIndex(opts, 1, 1), 3);
  assert.equal(getNextEnabledIndex(opts, 3, 1), 1);

  // ArrowUp skips disabled index 0 & 4 -> wraps to 3, then skips 2 -> lands on 1
  assert.equal(getNextEnabledIndex(opts, 1, -1), 3);
  assert.equal(getNextEnabledIndex(opts, 3, -1), 1);

  // All-disabled or empty option lists return -1
  assert.equal(getNextEnabledIndex([{ value: "x", label: "X", disabled: true }], 0, 1), -1);
  assert.equal(getNextEnabledIndex([], -1, 1), -1);
});

test("entire src/ tree has zero native <select elements and all 6 pages wire AppleSelect + Portal", () => {
  const files = collectSourceFiles("src");
  const offenders = [];
  for (const file of files) {
    const content = readFileSync(file, "utf8");
    if (/<select\b/.test(content)) {
      offenders.push(file);
    }
  }
  assert.deepEqual(offenders, [], `Expected zero native <select elements in src/, found: ${offenders.join(", ")}`);

  const appleSelectSrc = readFileSync("src/components/AppleSelect.tsx", "utf8");
  assert.match(appleSelectSrc, /createPortal\([\s\S]*document\.body\s*\)/);
  assert.match(appleSelectSrc, /z-\[120\]/);
  assert.match(appleSelectSrc, /role="combobox"/);
  assert.match(appleSelectSrc, /role="listbox"/);
  assert.match(appleSelectSrc, /role="option"/);
  assert.match(appleSelectSrc, /menuRef\.current\.contains\(e\.target\)/);
  // Tight pixel alignment: h-3 w-3 icons, compact px-1 text-[11px] matching trigger left edge, restrained focus glow
  assert.match(appleSelectSrc, /ChevronDown[\s\S]{0,80}h-3 w-3/);
  assert.match(appleSelectSrc, /Check className="h-3 w-3/);
  assert.match(appleSelectSrc, /gap-1 px-1 py-1 text-\[11px\]/);
  assert.match(appleSelectSrc, /focus:!shadow-none focus-visible:!shadow-\[0_0_0_2px_var\(--accent-soft\)\]/);

  const migratedPages = [
    "src/components/DeckLibrary.tsx",
    "src/components/MetaBrowser.tsx",
    "src/components/MatchStats.tsx",
    "src/components/CardBrowser.tsx",
    "src/components/SettingsPage.tsx",
    "src/components/BnetAccountManager.tsx",
  ];
  for (const pagePath of migratedPages) {
    const src = readFileSync(pagePath, "utf8");
    assert.match(src, /import \{ AppleSelect \} from "\.\/AppleSelect"/, `${pagePath} must import AppleSelect`);
    assert.match(src, /<AppleSelect\b/, `${pagePath} must render AppleSelect`);
  }
});
