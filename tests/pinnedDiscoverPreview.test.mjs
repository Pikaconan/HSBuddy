import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import {
  DISCOVER_POOL_WIDTH_PX,
  MAX_HOVER_POOL_CARDS,
  PINNED_POOL_MAX_HEIGHT_CAP_PX,
  PINNED_POOL_MAX_HEIGHT_CSS,
  PREVIEW_CARD_WIDTH_PX,
  PREVIEW_GAP_PX,
  VIEWPORT_MARGIN_PX,
  computePinnedPoolMaxHeightPx,
  computePreviewPosition,
  getDiscoverPoolFooterHint,
  getVisibleDiscoverCandidates,
  isDiscoverPinnableTarget,
  resolveEscapeAction,
  resolvePinToggleAction,
} from "../src/lib/pinnedDiscoverPreview.ts";

function makeCandidates(count) {
  return Array.from({ length: count }, (_, i) => ({
    dbfId: 1000 + i,
    cardId: `DISC_${i + 1}`,
    name: `候选牌 ${i + 1}`,
    cost: (i % 10) + 1,
    cardClass: "MAGE",
    rarity: "RARE",
    cardType: "SPELL",
    text: `效果描述 ${i + 1}`,
    set: "TEST",
    mechanics: [],
    collectible: true,
  }));
}

function makePool(count) {
  return {
    sourceCardId: "SRC_DISCOVER",
    sourceName: "发现源牌",
    ruleLabel: "发现法术",
    isStandardPool: true,
    totalCount: count,
    hitRatePercent: count > 0 ? Math.min(100, (3 / count) * 100) : 0,
    candidates: makeCandidates(count),
  };
}

test("pinnable target eligibility, double-click toggle state machine, and Esc priority", () => {
  const pool = makePool(30);

  // Player deck/hand/pinned/sideboard cards with discoverOwner or isHandCard are pinnable
  assert.equal(
    isDiscoverPinnableTarget(
      { kind: "card", cardId: "A", name: "牌A", cost: 2, text: "", discoverOwner: "player" },
      pool
    ),
    true
  );
  assert.equal(
    isDiscoverPinnableTarget(
      { kind: "card", cardId: "B", name: "牌B", cost: 2, text: "", isHandCard: true },
      pool
    ),
    true
  );
  // Opponent unrevealed hand card with creatorCardId is pinnable
  assert.equal(
    isDiscoverPinnableTarget(
      {
        kind: "oppHand",
        hand: {
          entityId: 42,
          zonePosition: 1,
          turnAcquired: 2,
          isMulligan: false,
          isCoin: false,
          isGenerated: true,
          creatorCardId: "CREATOR_1",
          revealedCardId: null,
        },
      },
      pool
    ),
    true
  );
  // Opponent revealed hand card, cards without pool, or counters are NOT pinnable
  assert.equal(
    isDiscoverPinnableTarget(
      {
        kind: "oppHand",
        hand: {
          entityId: 43,
          zonePosition: 2,
          turnAcquired: 2,
          isMulligan: false,
          isCoin: false,
          isGenerated: true,
          creatorCardId: "CREATOR_1",
          revealedCardId: "REV_CARD",
        },
      },
      pool
    ),
    false
  );
  assert.equal(
    isDiscoverPinnableTarget(
      { kind: "card", cardId: "A", name: "牌A", cost: 2, text: "", discoverOwner: "player" },
      null
    ),
    false
  );
  assert.equal(
    isDiscoverPinnableTarget(
      { kind: "counter", counter: { id: "c", label: "计数", value: "1", tone: "neutral", details: [] } },
      pool
    ),
    false
  );

  // Double-click toggle: pin -> unpin on same card -> switch on another card
  assert.equal(resolvePinToggleAction(null, "p-CARD_A"), "pin");
  assert.equal(resolvePinToggleAction("p-CARD_A", "p-CARD_A"), "unpin");
  assert.equal(resolvePinToggleAction("p-CARD_A", "p-CARD_B"), "switch");

  // Esc priority: always unpins pinnedPreview first (even when layout editing is unlocked)
  assert.equal(resolveEscapeAction({ hasPinnedPreview: true, overlayLocked: true }), "unpin_preview");
  assert.equal(resolveEscapeAction({ hasPinnedPreview: true, overlayLocked: false }), "unpin_preview");
  assert.equal(resolveEscapeAction({ hasPinnedPreview: false, overlayLocked: false }), "lock_overlay");
  assert.equal(resolveEscapeAction({ hasPinnedPreview: false, overlayLocked: true }), "none");
});

test("unlocked preview truncates at 24 cards with exact hints while pinned mode renders all 52 candidates", () => {
  assert.equal(MAX_HOVER_POOL_CARDS, 24);
  const candidates52 = makeCandidates(52);

  // Unlocked > 24
  const unlocked52 = getVisibleDiscoverCandidates(candidates52, false);
  assert.equal(unlocked52.shown.length, 24);
  assert.equal(unlocked52.hiddenCount, 28);
  assert.equal(
    getDiscoverPoolFooterHint(52, false),
    "池中另有 28 张 · 双击该牌锁定并滚动查看全部"
  );

  // Locked > 24: shows all 52 candidates with zero truncation
  const locked52 = getVisibleDiscoverCandidates(candidates52, true);
  assert.equal(locked52.shown.length, 52);
  assert.equal(locked52.hiddenCount, 0);
  assert.equal(locked52.shown[51].cardId, "DISC_52");
  assert.equal(getDiscoverPoolFooterHint(52, true), null);

  // Unlocked <= 24
  const candidates12 = makeCandidates(12);
  const unlocked12 = getVisibleDiscoverCandidates(candidates12, false);
  assert.equal(unlocked12.shown.length, 12);
  assert.equal(unlocked12.hiddenCount, 0);
  assert.equal(
    getDiscoverPoolFooterHint(12, false),
    "双击该牌可锁定并查看候选卡详情"
  );
  assert.equal(getDiscoverPoolFooterHint(24, false), "双击该牌可锁定并查看候选卡详情");
  assert.equal(getDiscoverPoolFooterHint(12, true), null);
});

test("pinned preview clamps top/left coordinates and maxHeight safely inside 720p and 1080p viewports", () => {
  assert.equal(PINNED_POOL_MAX_HEIGHT_CSS, "min(72vh, 560px)");
  assert.equal(computePinnedPoolMaxHeightPx(1080), PINNED_POOL_MAX_HEIGHT_CAP_PX);
  assert.equal(computePinnedPoolMaxHeightPx(720), 519);

  const totalWidth = PREVIEW_CARD_WIDTH_PX + DISCOVER_POOL_WIDTH_PX + PREVIEW_GAP_PX;

  // 1080p near bottom-right (PlayerPanel bottom card)
  const fhdBottomRight = computePreviewPosition({
    anchorRect: { left: 1660, right: 1900, top: 980 },
    viewportWidth: 1920,
    viewportHeight: 1080,
    totalWidth,
    estHeight: 400,
    pinned: true,
  });
  assert.equal(fhdBottomRight.openLeft, true);
  assert.ok(fhdBottomRight.topPx >= VIEWPORT_MARGIN_PX);
  assert.ok(fhdBottomRight.topPx + fhdBottomRight.pinnedMaxHeightPx <= 1080 - VIEWPORT_MARGIN_PX);
  assert.ok(fhdBottomRight.leftPx >= VIEWPORT_MARGIN_PX);
  assert.ok(fhdBottomRight.leftPx + totalWidth <= 1920 - VIEWPORT_MARGIN_PX);

  // 720p near bottom-left (OpponentPanel bottom card)
  const hdBottomLeft = computePreviewPosition({
    anchorRect: { left: 16, right: 256, top: 660 },
    viewportWidth: 1280,
    viewportHeight: 720,
    totalWidth,
    estHeight: 380,
    pinned: true,
  });
  assert.equal(hdBottomLeft.openLeft, false);
  assert.ok(hdBottomLeft.topPx >= VIEWPORT_MARGIN_PX);
  assert.ok(hdBottomLeft.topPx + hdBottomLeft.pinnedMaxHeightPx <= 720 - VIEWPORT_MARGIN_PX);
  assert.ok(hdBottomLeft.leftPx >= VIEWPORT_MARGIN_PX);
  assert.ok(hdBottomLeft.leftPx + totalWidth <= 1280 - VIEWPORT_MARGIN_PX);

  // Extreme top-left and narrow-right clamping
  const hdTop = computePreviewPosition({
    anchorRect: { left: 5, right: 120, top: 4 },
    viewportWidth: 1280,
    viewportHeight: 720,
    totalWidth,
    estHeight: 400,
    pinned: true,
  });
  assert.equal(hdTop.topPx, VIEWPORT_MARGIN_PX);
  assert.ok(hdTop.leftPx >= VIEWPORT_MARGIN_PX);

  const clampedRight = computePreviewPosition({
    anchorRect: { left: 500, right: 1180, top: 200 },
    viewportWidth: 1280,
    viewportHeight: 720,
    totalWidth,
    estHeight: 400,
    pinned: true,
  });
  assert.ok(clampedRight.leftPx + totalWidth <= 1280 - VIEWPORT_MARGIN_PX);
});

test("HoverPreview, OverlayApp, and DraggablePanel wire pinned discover locking, scrolling, and interactivity cleanly", () => {
  const draggableSrc = readFileSync("src/overlay/DraggablePanel.tsx", "utf8");
  assert.match(draggableSrc, /if \(isLiveDrag\) \{\s*if \(!locked \|\| positionLocked\) return;\s*if \(e\.detail >= 2\) return;/);

  const hoverSrc = readFileSync("src/overlay/HoverPreview.tsx", "utf8");
  assert.match(hoverSrc, /PINNED_POOL_MAX_HEIGHT_CSS/);
  assert.match(hoverSrc, /已锁定/);
  assert.match(hoverSrc, /aria-label="关闭并解锁发现池"/);
  assert.match(hoverSrc, /registerInteractiveTarget\?\.\("pinned-discover-preview"\)/);
  assert.match(hoverSrc, /registerScrollContainer\?\.\("discover-pool-pinned"\)/);
  assert.match(hoverSrc, /pointer-events-auto/);
  assert.match(hoverSrc, /flex-1 min-h-0 overflow-y-auto/);
  assert.match(hoverSrc, /pinned && hoveredCandidate \?/);
  assert.match(hoverSrc, /<img\s+key=\{card\.cardId\}/);

  const overlaySrc = readFileSync("src/overlay/OverlayApp.tsx", "utf8");
  assert.match(overlaySrc, /"pinnable-discover-target"/);
  assert.match(overlaySrc, /syncInteractiveHotspot/);
  assert.match(overlaySrc, /window\.addEventListener\("dblclick", onDblClick, \{ capture: true \}\)/);
  assert.match(overlaySrc, /window\.removeEventListener\("dblclick", onDblClick, true\)/);
  assert.match(overlaySrc, /resolveEscapeAction\(/);
  assert.match(overlaySrc, /resolvePinToggleAction\(/);
  assert.match(overlaySrc, /isDiscoverPinnableTarget\(/);
  assert.match(overlaySrc, /if \(!showGameplayPanels \|\| !state\?\.inGame\)/);
});
