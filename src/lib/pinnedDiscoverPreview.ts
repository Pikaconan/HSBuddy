import type { CardInfo, DiscoverPoolPreview } from "../types/tracker.ts";
import type { HoverMeta } from "../overlay/targets.ts";

export const MAX_HOVER_POOL_CARDS = 24;
export const PREVIEW_CARD_WIDTH_PX = 208;
export const DISCOVER_POOL_WIDTH_PX = 272;
export const PREVIEW_GAP_PX = 8;
export const VIEWPORT_MARGIN_PX = 12;
export const PINNED_POOL_MAX_HEIGHT_VH = 72;
export const PINNED_POOL_MAX_HEIGHT_CAP_PX = 560;
export const PINNED_POOL_MAX_HEIGHT_CSS = `min(${PINNED_POOL_MAX_HEIGHT_VH}vh, ${PINNED_POOL_MAX_HEIGHT_CAP_PX}px)`;

export interface PreviewAnchorRect {
  left: number;
  right: number;
  top: number;
  bottom?: number;
  width?: number;
  height?: number;
}

export interface PreviewLayoutParams {
  anchorRect: PreviewAnchorRect;
  viewportWidth: number;
  viewportHeight: number;
  totalWidth: number;
  estHeight: number;
  pinned: boolean;
}

export interface PreviewLayoutPosition {
  openLeft: boolean;
  leftPx: number;
  topPx: number;
  pinnedMaxHeightPx: number;
}

export type PinToggleAction = "pin" | "unpin" | "switch";
export type EscapeAction = "unpin_preview" | "lock_overlay" | "none";

export function isDiscoverPinnableTarget(
  meta: HoverMeta | null | undefined,
  pool: DiscoverPoolPreview | null | undefined
): boolean {
  if (!meta || !pool) return false;
  if (meta.kind === "card") {
    return meta.discoverOwner === "player" || Boolean(meta.isHandCard);
  }
  if (meta.kind === "oppHand") {
    return !meta.hand.revealedCardId && Boolean(meta.hand.creatorCardId);
  }
  return false;
}

export function resolvePinToggleAction(
  currentPinnedKey: string | null | undefined,
  clickedKey: string
): PinToggleAction {
  if (!currentPinnedKey) return "pin";
  if (currentPinnedKey === clickedKey) return "unpin";
  return "switch";
}

export function resolveEscapeAction(options: {
  hasPinnedPreview: boolean;
  overlayLocked: boolean;
}): EscapeAction {
  if (options.hasPinnedPreview) return "unpin_preview";
  if (!options.overlayLocked) return "lock_overlay";
  return "none";
}

export function getVisibleDiscoverCandidates(
  candidates: CardInfo[],
  pinned: boolean
): { shown: CardInfo[]; hiddenCount: number } {
  if (pinned) {
    return { shown: candidates, hiddenCount: 0 };
  }
  const shown = candidates.slice(0, MAX_HOVER_POOL_CARDS);
  return {
    shown,
    hiddenCount: Math.max(0, candidates.length - shown.length),
  };
}

export function getDiscoverPoolFooterHint(
  totalCandidates: number,
  pinned: boolean
): string | null {
  if (pinned) return null;
  const hiddenCount = Math.max(0, totalCandidates - MAX_HOVER_POOL_CARDS);
  if (hiddenCount > 0) {
    return `池中另有 ${hiddenCount} 张 · 双击该牌锁定并滚动查看全部`;
  }
  return "双击该牌可锁定并查看候选卡详情";
}

export function computePinnedPoolMaxHeightPx(viewportHeight: number): number {
  const safeH =
    typeof viewportHeight === "number" && Number.isFinite(viewportHeight) && viewportHeight > 0
      ? viewportHeight
      : 720;
  return Math.min(
    PINNED_POOL_MAX_HEIGHT_CAP_PX,
    Math.max(200, Math.ceil((safeH * PINNED_POOL_MAX_HEIGHT_VH) / 100))
  );
}

export function computePreviewPosition(params: PreviewLayoutParams): PreviewLayoutPosition {
  const { anchorRect, viewportWidth, viewportHeight, totalWidth, estHeight, pinned } = params;
  const safeW =
    typeof viewportWidth === "number" && Number.isFinite(viewportWidth) && viewportWidth > 0
      ? viewportWidth
      : 1280;
  const safeH =
    typeof viewportHeight === "number" && Number.isFinite(viewportHeight) && viewportHeight > 0
      ? viewportHeight
      : 720;

  const pinnedMaxHeightPx = computePinnedPoolMaxHeightPx(safeH);
  const effectiveHeight = pinned ? Math.max(estHeight, pinnedMaxHeightPx) : estHeight;
  const openLeft = anchorRect.left > safeW / 2;

  const maxTop = Math.max(VIEWPORT_MARGIN_PX, safeH - effectiveHeight - VIEWPORT_MARGIN_PX);
  const topPx = Math.max(VIEWPORT_MARGIN_PX, Math.min(maxTop, anchorRect.top - 40));

  const rawLeft = openLeft
    ? anchorRect.left - totalWidth - VIEWPORT_MARGIN_PX
    : anchorRect.right + VIEWPORT_MARGIN_PX;
  const maxLeft = Math.max(VIEWPORT_MARGIN_PX, safeW - totalWidth - VIEWPORT_MARGIN_PX);
  const leftPx = Math.max(VIEWPORT_MARGIN_PX, Math.min(maxLeft, rawLeft));

  return {
    openLeft,
    leftPx,
    topPx,
    pinnedMaxHeightPx,
  };
}
