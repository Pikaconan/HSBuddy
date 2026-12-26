export const OPPONENT_PANEL_MAX_HEIGHT_VH = 65;
export const OPPONENT_PANEL_MIN_HEIGHT_PX = 240;
export const OPPONENT_PANEL_DEFAULT_TOP_PX = 40;
export const OPPONENT_PANEL_DEFAULT_SCALE = 1;
export const OPPONENT_PANEL_MIN_EFFECTIVE_SCALE = 0.5;
export const OPPONENT_PANEL_MAX_EFFECTIVE_SCALE = 10;

export interface OpponentPanelHeightMetrics {
  effectiveScale: number;
  cssMaxHeightPx: number;
  visualMaxHeightPx: number;
  visualBottomPx: number;
  bottomClearancePx: number;
  minHeightFloorApplied: boolean;
}

/**
 * Normalizes overlay scale for opponent panel height calculations.
 * Invalid, non-finite, or non-positive scales fall back to 1.0, and tiny or
 * extreme positive scales are clamped to prevent division spikes or invalid CSS.
 */
export function normalizeOpponentPanelScale(scale: number | null | undefined): number {
  if (typeof scale !== "number" || !Number.isFinite(scale) || scale <= 0) {
    return OPPONENT_PANEL_DEFAULT_SCALE;
  }
  return Math.min(
    OPPONENT_PANEL_MAX_EFFECTIVE_SCALE,
    Math.max(OPPONENT_PANEL_MIN_EFFECTIVE_SCALE, scale)
  );
}

/**
 * Builds a pure CSS `max-height` expression for `OpponentPanel`.
 *
 * `DraggablePanel` scales its subtree via `transform: scale(scale)` with
 * `transform-origin: top left`, so dividing the viewport-height budget (`65vh`)
 * by the effective scale keeps the rendered visual bottom edge clear of
 * Hearthstone's bottom-left friends/social button regardless of `overlay_scale`,
 * while `max(240px, ...)` guarantees a usable scroll viewport on small windows.
 */
export function buildOpponentPanelMaxHeightCss(
  scale: number | null | undefined = OPPONENT_PANEL_DEFAULT_SCALE
): string {
  const effectiveScale = normalizeOpponentPanelScale(scale);
  const scaleDivisor = Number(effectiveScale.toFixed(4));
  return `max(${OPPONENT_PANEL_MIN_HEIGHT_PX}px, calc(${OPPONENT_PANEL_MAX_HEIGHT_VH}vh / ${scaleDivisor}))`;
}

/**
 * Computes the numeric CSS max-height (pre-transform) for a given viewport height
 * and overlay scale, matching `buildOpponentPanelMaxHeightCss`.
 */
export function computeOpponentPanelMaxHeightPx(
  viewportHeight: number,
  scale: number | null | undefined = OPPONENT_PANEL_DEFAULT_SCALE
): number {
  const effectiveScale = normalizeOpponentPanelScale(scale);
  const safeViewportHeight =
    typeof viewportHeight === "number" && Number.isFinite(viewportHeight) && viewportHeight > 0
      ? viewportHeight
      : 0;
  const scaledTargetPx =
    ((safeViewportHeight * OPPONENT_PANEL_MAX_HEIGHT_VH) / 100) / effectiveScale;
  return Math.max(OPPONENT_PANEL_MIN_HEIGHT_PX, scaledTargetPx);
}

/**
 * Evaluates pre-transform CSS max-height, post-transform visual height/bottom,
 * and remaining bottom-left clearance for verification across resolutions/scales.
 */
export function computeOpponentPanelMetrics(
  viewportHeight: number,
  scale: number | null | undefined = OPPONENT_PANEL_DEFAULT_SCALE,
  topPx: number = OPPONENT_PANEL_DEFAULT_TOP_PX
): OpponentPanelHeightMetrics {
  const effectiveScale = normalizeOpponentPanelScale(scale);
  const safeViewportHeight =
    typeof viewportHeight === "number" && Number.isFinite(viewportHeight) && viewportHeight > 0
      ? viewportHeight
      : 0;
  const safeTopPx =
    typeof topPx === "number" && Number.isFinite(topPx)
      ? topPx
      : OPPONENT_PANEL_DEFAULT_TOP_PX;

  const scaledTargetPx =
    ((safeViewportHeight * OPPONENT_PANEL_MAX_HEIGHT_VH) / 100) / effectiveScale;
  const minHeightFloorApplied = scaledTargetPx < OPPONENT_PANEL_MIN_HEIGHT_PX;
  const cssMaxHeightPx = Math.max(OPPONENT_PANEL_MIN_HEIGHT_PX, scaledTargetPx);
  const visualMaxHeightPx = cssMaxHeightPx * effectiveScale;
  const visualBottomPx = safeTopPx + visualMaxHeightPx;
  const bottomClearancePx = safeViewportHeight - visualBottomPx;

  return {
    effectiveScale,
    cssMaxHeightPx,
    visualMaxHeightPx,
    visualBottomPx,
    bottomClearancePx,
    minHeightFloorApplied,
  };
}
