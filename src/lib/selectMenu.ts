export const SELECT_MENU_GAP_PX = 4;
export const SELECT_MENU_VIEWPORT_MARGIN_PX = 8;
export const SELECT_MENU_MAX_HEIGHT_PX = 256;
export const SELECT_MENU_ITEM_EST_HEIGHT_PX = 28;
export const SELECT_MENU_PADDING_Y_PX = 10;

export interface SelectOptionItem<T extends string | number = string> {
  value: T;
  label: string;
  disabled?: boolean;
}

export interface SelectTriggerRect {
  left: number;
  right: number;
  top: number;
  bottom: number;
  width: number;
  height: number;
}

export interface SelectMenuLayoutParams {
  triggerRect: SelectTriggerRect;
  viewportWidth: number;
  viewportHeight: number;
  optionCount: number;
  measuredMenuWidth?: number;
  measuredMenuHeight?: number;
  maxHeightPx?: number;
  gapPx?: number;
  marginPx?: number;
}

export interface SelectMenuLayout {
  placement: "bottom" | "top";
  left: number;
  top: number;
  minWidth: number;
  maxHeight: number;
}

export function computeSelectMenuLayout(params: SelectMenuLayoutParams): SelectMenuLayout {
  const {
    triggerRect,
    viewportWidth,
    viewportHeight,
    optionCount,
    measuredMenuWidth,
    measuredMenuHeight,
    maxHeightPx = SELECT_MENU_MAX_HEIGHT_PX,
    gapPx = SELECT_MENU_GAP_PX,
    marginPx = SELECT_MENU_VIEWPORT_MARGIN_PX,
  } = params;

  const safeVW =
    typeof viewportWidth === "number" && Number.isFinite(viewportWidth) && viewportWidth > 0
      ? viewportWidth
      : 1280;
  const safeVH =
    typeof viewportHeight === "number" && Number.isFinite(viewportHeight) && viewportHeight > 0
      ? viewportHeight
      : 720;

  const estimatedContentHeight =
    typeof measuredMenuHeight === "number" &&
    Number.isFinite(measuredMenuHeight) &&
    measuredMenuHeight > 0
      ? Math.min(measuredMenuHeight, maxHeightPx)
      : Math.min(
          maxHeightPx,
          Math.max(
            SELECT_MENU_ITEM_EST_HEIGHT_PX,
            Math.max(1, optionCount) * SELECT_MENU_ITEM_EST_HEIGHT_PX + SELECT_MENU_PADDING_Y_PX
          )
        );

  const spaceBelow = Math.max(0, safeVH - triggerRect.bottom - gapPx - marginPx);
  const spaceAbove = Math.max(0, triggerRect.top - gapPx - marginPx);

  const openUpward = spaceBelow < estimatedContentHeight && spaceAbove > spaceBelow;
  const placement: "bottom" | "top" = openUpward ? "top" : "bottom";
  const availableHeight = openUpward ? spaceAbove : spaceBelow;
  const maxHeight = Math.max(40, Math.min(maxHeightPx, Math.floor(availableHeight)));
  const renderedHeight = Math.min(estimatedContentHeight, maxHeight);

  const top = openUpward
    ? Math.max(marginPx, Math.round(triggerRect.top - gapPx - renderedHeight))
    : Math.min(
        Math.max(marginPx, Math.round(triggerRect.bottom + gapPx)),
        Math.max(marginPx, Math.round(safeVH - renderedHeight - marginPx))
      );

  const minWidth = Math.max(0, Math.ceil(triggerRect.width));
  const effectiveWidth = Math.max(
    minWidth,
    typeof measuredMenuWidth === "number" &&
      Number.isFinite(measuredMenuWidth) &&
      measuredMenuWidth > 0
      ? Math.ceil(measuredMenuWidth)
      : minWidth
  );
  const maxLeft = Math.max(marginPx, Math.floor(safeVW - effectiveWidth - marginPx));
  const left = Math.max(marginPx, Math.min(maxLeft, Math.round(triggerRect.left)));

  return {
    placement,
    left,
    top,
    minWidth,
    maxHeight,
  };
}

export function findFirstEnabledIndex<T extends string | number>(
  options: readonly SelectOptionItem<T>[]
): number {
  for (let i = 0; i < options.length; i += 1) {
    if (!options[i].disabled) return i;
  }
  return -1;
}

export function findLastEnabledIndex<T extends string | number>(
  options: readonly SelectOptionItem<T>[]
): number {
  for (let i = options.length - 1; i >= 0; i -= 1) {
    if (!options[i].disabled) return i;
  }
  return -1;
}

export function findInitialActiveIndex<T extends string | number>(
  options: readonly SelectOptionItem<T>[],
  value: T
): number {
  const selectedIndex = options.findIndex((opt) => opt.value === value && !opt.disabled);
  if (selectedIndex >= 0) return selectedIndex;
  return findFirstEnabledIndex(options);
}

export function getNextEnabledIndex<T extends string | number>(
  options: readonly SelectOptionItem<T>[],
  currentIndex: number,
  direction: 1 | -1
): number {
  const len = options.length;
  if (len === 0) return -1;

  if (currentIndex < 0 || currentIndex >= len) {
    return direction === 1 ? findFirstEnabledIndex(options) : findLastEnabledIndex(options);
  }

  for (let step = 1; step <= len; step += 1) {
    const candidate = (currentIndex + direction * step + len) % len;
    if (!options[candidate].disabled) {
      return candidate;
    }
  }
  return -1;
}
