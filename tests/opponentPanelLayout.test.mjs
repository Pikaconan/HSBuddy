import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import {
  OPPONENT_PANEL_DEFAULT_SCALE,
  OPPONENT_PANEL_DEFAULT_TOP_PX,
  OPPONENT_PANEL_MAX_HEIGHT_VH,
  OPPONENT_PANEL_MIN_EFFECTIVE_SCALE,
  OPPONENT_PANEL_MIN_HEIGHT_PX,
  buildOpponentPanelMaxHeightCss,
  computeOpponentPanelMaxHeightPx,
  computeOpponentPanelMetrics,
  normalizeOpponentPanelScale,
} from "../src/lib/opponentPanelLayout.ts";

function approxEqual(actual, expected, epsilon = 1e-6) {
  assert.ok(
    Math.abs(actual - expected) <= epsilon,
    `expected ${actual} to be within ${epsilon} of ${expected}`
  );
}

test("default scale=1.0 meets visual height and bottom-left clearance targets across 720p/1080p/1440p", () => {
  assert.equal(OPPONENT_PANEL_DEFAULT_TOP_PX, 40);
  assert.equal(OPPONENT_PANEL_MAX_HEIGHT_VH, 65);
  assert.equal(OPPONENT_PANEL_MIN_HEIGHT_PX, 240);

  // 1920x1080: visual max height in [660, 740], bottom clearance in [280, 360]
  const fhd = computeOpponentPanelMetrics(1080, 1.0);
  approxEqual(fhd.cssMaxHeightPx, 702);
  approxEqual(fhd.visualMaxHeightPx, 702);
  approxEqual(fhd.visualBottomPx, 742);
  approxEqual(fhd.bottomClearancePx, 338);
  assert.equal(fhd.minHeightFloorApplied, false);
  assert.ok(fhd.visualMaxHeightPx >= 660 && fhd.visualMaxHeightPx <= 740);
  assert.ok(fhd.bottomClearancePx >= 280 && fhd.bottomClearancePx <= 360);

  // 1280x720: visual max height in [450, 490], bottom clearance in [180, 220]
  const hd = computeOpponentPanelMetrics(720, 1.0);
  approxEqual(hd.cssMaxHeightPx, 468);
  approxEqual(hd.visualMaxHeightPx, 468);
  approxEqual(hd.visualBottomPx, 508);
  approxEqual(hd.bottomClearancePx, 212);
  assert.equal(hd.minHeightFloorApplied, false);
  assert.ok(hd.visualMaxHeightPx >= 450 && hd.visualMaxHeightPx <= 490);
  assert.ok(hd.bottomClearancePx >= 180 && hd.bottomClearancePx <= 220);

  // 2560x1440: proportional bottom-left clearance
  const qhd = computeOpponentPanelMetrics(1440, 1.0);
  approxEqual(qhd.cssMaxHeightPx, 936);
  approxEqual(qhd.visualMaxHeightPx, 936);
  approxEqual(qhd.visualBottomPx, 976);
  approxEqual(qhd.bottomClearancePx, 464);
  assert.equal(qhd.minHeightFloorApplied, false);
  assert.ok(qhd.bottomClearancePx >= 400);
});

test("overlay_scale compensation (0.8 ~ 1.4) keeps visual bottom edge fixed above bottom-left game buttons", () => {
  const resolutions = [
    { name: "720p", height: 720, expectedVisual: 468, expectedClearance: 212 },
    { name: "1080p", height: 1080, expectedVisual: 702, expectedClearance: 338 },
    { name: "1440p", height: 1440, expectedVisual: 936, expectedClearance: 464 },
  ];
  const scales = [0.8, 1.0, 1.2, 1.25, 1.4];

  for (const res of resolutions) {
    for (const scale of scales) {
      const css = buildOpponentPanelMaxHeightCss(scale);
      assert.equal(css, `max(240px, calc(65vh / ${scale}))`, `${res.name} @ scale ${scale}`);

      const metrics = computeOpponentPanelMetrics(res.height, scale);
      approxEqual(metrics.effectiveScale, scale);
      approxEqual(metrics.cssMaxHeightPx, res.expectedVisual / scale);
      approxEqual(metrics.cssMaxHeightPx, computeOpponentPanelMaxHeightPx(res.height, scale));
      approxEqual(metrics.visualMaxHeightPx, res.expectedVisual);
      approxEqual(metrics.visualBottomPx, OPPONENT_PANEL_DEFAULT_TOP_PX + res.expectedVisual);
      approxEqual(metrics.bottomClearancePx, res.expectedClearance);
      assert.equal(metrics.minHeightFloorApplied, false);
    }
  }
});

test("invalid, non-positive, and tiny scale values fall back safely without division by zero", () => {
  for (const invalid of [0, -0.5, -100, Number.NaN, Number.POSITIVE_INFINITY, Number.NEGATIVE_INFINITY, undefined, null]) {
    assert.equal(normalizeOpponentPanelScale(invalid), OPPONENT_PANEL_DEFAULT_SCALE);
    assert.equal(buildOpponentPanelMaxHeightCss(invalid), "max(240px, calc(65vh / 1))");
    const metrics = computeOpponentPanelMetrics(1080, invalid);
    approxEqual(metrics.cssMaxHeightPx, 702);
    approxEqual(metrics.bottomClearancePx, 338);
  }

  for (const tiny of [0.001, 0.1, 0.49]) {
    assert.equal(normalizeOpponentPanelScale(tiny), OPPONENT_PANEL_MIN_EFFECTIVE_SCALE);
    assert.equal(buildOpponentPanelMaxHeightCss(tiny), "max(240px, calc(65vh / 0.5))");
  }
});

test("minimum height floor protects small viewports and very high scales", () => {
  // Small viewport at default scale: 320 * 0.65 = 208 < 240
  const tinyViewport = computeOpponentPanelMetrics(320, 1.0);
  assert.equal(tinyViewport.minHeightFloorApplied, true);
  assert.equal(tinyViewport.cssMaxHeightPx, OPPONENT_PANEL_MIN_HEIGHT_PX);
  assert.equal(tinyViewport.visualMaxHeightPx, 240);

  // Small viewport + high scale: 400 * 0.65 / 1.4 = 185.71 < 240
  const smallAndScaled = computeOpponentPanelMetrics(400, 1.4);
  assert.equal(smallAndScaled.minHeightFloorApplied, true);
  assert.equal(smallAndScaled.cssMaxHeightPx, OPPONENT_PANEL_MIN_HEIGHT_PX);
  approxEqual(smallAndScaled.visualMaxHeightPx, 240 * 1.4);

  // 720p at extreme scale=2.0: 468 / 2.0 = 234 < 240
  const highScale720p = computeOpponentPanelMetrics(720, 2.0);
  assert.equal(highScale720p.minHeightFloorApplied, true);
  assert.equal(highScale720p.cssMaxHeightPx, OPPONENT_PANEL_MIN_HEIGHT_PX);
  assert.equal(highScale720p.visualMaxHeightPx, 480);

  // Zero/invalid viewport height still returns the safe floor
  assert.equal(computeOpponentPanelMaxHeightPx(0, 1.0), OPPONENT_PANEL_MIN_HEIGHT_PX);
  assert.equal(computeOpponentPanelMaxHeightPx(-500, 1.25), OPPONENT_PANEL_MIN_HEIGHT_PX);
});

test("OpponentPanel integrates dynamic maxHeight while preserving scroll container and leaving PlayerPanel untouched", () => {
  const opponentSrc = readFileSync("src/overlay/OpponentPanel.tsx", "utf8");
  assert.equal(
    opponentSrc.includes("max-h-[calc(100vh-80px)]"),
    false,
    "hardcoded max-h-[calc(100vh-80px)] should be removed"
  );
  assert.match(opponentSrc, /import\s+\{\s*buildOpponentPanelMaxHeightCss\s*\}\s+from\s+"\.\.\/lib\/opponentPanelLayout"/);
  assert.match(opponentSrc, /buildOpponentPanelMaxHeightCss\(controls\.scale\)/);
  assert.match(
    opponentSrc,
    /className="w-60 flex flex-col overflow-hidden rounded-2xl"\s+style=\{\{\s*maxHeight:\s*panelMaxHeight\s*\}\}/
  );
  assert.match(opponentSrc, /ref=\{registerScrollContainer\("opponent-main"\)\}/);
  assert.match(opponentSrc, /className="flex-1 min-h-0 overflow-y-auto p-1\.5 space-y-0\.5"/);

  const playerSrc = readFileSync("src/overlay/PlayerPanel.tsx", "utf8");
  assert.equal(playerSrc.includes("opponentPanelLayout"), false);
});
