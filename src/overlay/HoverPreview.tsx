import { Compass } from "lucide-react";
import { cardRenderUrl, cardTileUrl, type CardInfo, type DiscoverPoolPreview } from "../types/tracker";
import { type HoverItem, ORIGIN_META } from "./targets";

interface HoverPreviewProps {
  hovered: HoverItem;
  locale: string;
  cachedRenderSrc: Record<string, string>;
  relatedCards: CardInfo[];
  hoveredDiscoverInfo: DiscoverPoolPreview | null;
  showRelatedCards: boolean;
}

const MAX_HOVER_POOL_CARDS = 24;

function DiscoverPoolCard({
  pool,
  isOpponent,
}: {
  pool: DiscoverPoolPreview;
  isOpponent: boolean;
}) {
  const shown = pool.candidates.slice(0, MAX_HOVER_POOL_CARDS);
  const hiddenCount = Math.max(0, pool.candidates.length - shown.length);

  return (
    <div className="w-[272px] rounded-2xl glass-panel p-2.5 shadow-2xl space-y-1.5">
      <div className="border-b border-white/10 pb-1.5">
        <div
          className={`flex items-center gap-1.5 text-[11px] font-bold ${
            isOpponent ? "text-purple-300" : "text-sky-300"
          }`}
        >
          <Compass className="h-3.5 w-3.5 shrink-0" />
          <span className="truncate">
            {isOpponent ? "对手可能发现的候选池" : "发现候选池预览"}
          </span>
        </div>
        <div className="mt-0.5 flex flex-wrap items-center gap-x-1.5 gap-y-0.5 text-[10px] text-slate-300">
          <span>{pool.ruleLabel}</span>
          <span>·</span>
          <span>{pool.isStandardPool ? "标准池" : "狂野池"}</span>
          <span>·</span>
          <span className="font-semibold text-amber-300">
            {pool.totalCount} 张 (命中 {pool.hitRatePercent.toFixed(1)}%)
          </span>
        </div>
      </div>

      {shown.length > 0 && (
        <div className="grid grid-cols-2 gap-1">
          {shown.map((c) => (
            <div
              key={`hdp-${c.cardId}`}
              className="relative flex items-center gap-1 overflow-hidden rounded-lg border border-white/10 bg-slate-900/75 px-1.5 py-1 text-[10px]"
            >
              <div
                className="pointer-events-none absolute inset-y-0 right-0 w-2/3 opacity-35 bg-cover bg-center"
                style={{
                  backgroundImage: `linear-gradient(to right, var(--ov-card-fade-from, rgba(20,20,24,0.96)) 5%, var(--ov-card-fade-to, rgba(20,20,24,0.16)) 100%), url(${cardTileUrl(c.cardId)})`,
                }}
              />
              <span className="relative flex h-4 w-4 shrink-0 items-center justify-center rounded bg-sky-500/30 text-[9px] font-bold text-sky-200">
                {c.cost}
              </span>
              <span className="relative truncate font-medium text-slate-100">
                {c.name}
              </span>
            </div>
          ))}
        </div>
      )}

      {hiddenCount > 0 && (
        <div className="text-center text-[9px] text-slate-400">
          池中另有 {hiddenCount} 张候选牌（可在「卡牌图鉴」查看完整列表）
        </div>
      )}
    </div>
  );
}

export function HoverPreview({
  hovered, locale, cachedRenderSrc, relatedCards, hoveredDiscoverInfo, showRelatedCards,
}: HoverPreviewProps) {
  const openLeft = hovered.rect.left > window.innerWidth / 2;

  if (hovered.kind === "counter") {
    const leftPx = openLeft
      ? Math.max(12, hovered.rect.left - 268)
      : Math.min(window.innerWidth - 268, hovered.rect.right + 10);
    return (
      <div
        style={{ left: `${leftPx}px`, top: `${Math.max(12, hovered.rect.top - 8)}px` }}
        className="pointer-events-none fixed z-50 w-64 rounded-xl glass-panel p-2.5 shadow-2xl space-y-1"
      >
        <div className="text-xs font-bold text-slate-100">
          {hovered.counter.label} · {hovered.counter.value}
        </div>
        {hovered.counter.details.map((line, i) => (
          <div key={i} className="text-[10px] text-slate-300 leading-snug">
            • {line}
          </div>
        ))}
      </div>
    );
  }

  if (hovered.kind === "oppHand") {
    const h = hovered.hand;
    const origin =
      ORIGIN_META[
        h.originKind ||
          (h.isCoin
            ? "COIN"
            : h.isGenerated
              ? "GENERATED"
              : h.isMulligan
                ? "MULLIGAN"
                : "DRAW")
      ] ?? ORIGIN_META.DRAW;
    const showOppPool = !h.revealedCardId && Boolean(hoveredDiscoverInfo);
    const totalWidth = 208 + (showOppPool ? 272 + 8 : 0);
    const estHeight = showOppPool ? 380 : 330;
    const topPx = Math.max(12, Math.min(window.innerHeight - estHeight, hovered.rect.top - 40));
    const leftPx = openLeft
      ? Math.max(12, hovered.rect.left - totalWidth - 12)
      : Math.min(window.innerWidth - totalWidth - 12, hovered.rect.right + 12);

    return (
      <div
        style={{ left: `${leftPx}px`, top: `${topPx}px` }}
        className={`pointer-events-none fixed z-50 flex items-start gap-2 ${
          openLeft ? "flex-row-reverse" : "flex-row"
        }`}
      >
        <div className="w-52 rounded-2xl glass-panel p-2.5 shadow-2xl space-y-1.5">
          {h.revealedCardId ? (
            <img
              src={
                cachedRenderSrc[h.revealedCardId] ||
                cardRenderUrl(h.revealedCardId, locale)
              }
              alt={h.revealedName || h.revealedCardId}
              className="w-full rounded-xl object-contain"
              onError={(e) => {
                (e.target as HTMLImageElement).style.display = "none";
              }}
            />
          ) : (
            <div className="flex items-center justify-between border-b border-white/10 pb-1.5">
              <span className="text-xs font-bold text-slate-100">未知对手手牌</span>
              <span className="rounded bg-white/10 px-1.5 py-0.5 text-[10px] text-amber-300">
                第 {h.turnAcquired} 回合
              </span>
            </div>
          )}

          <div className="space-y-1 text-[10px] text-slate-300">
            <div className="flex items-center justify-between">
              <span className="text-slate-400">入手方式</span>
              <span className="font-semibold text-slate-100">
                {origin.label} · T{h.turnAcquired}
              </span>
            </div>

            {h.creatorName && (
              <div className="rounded-lg border border-purple-400/25 bg-purple-500/15 p-1.5 space-y-1">
                <div className="text-[10px] text-purple-200 font-medium">
                  {h.originKind === "BOUNCED" ? "原衍生来源：" : "衍生来源："}
                  {h.creatorName}
                </div>
                {!h.revealedCardId && h.creatorCardId && (
                  <img
                    src={cardTileUrl(h.creatorCardId)}
                    alt={h.creatorName}
                    className="h-9 w-full rounded object-cover opacity-90"
                    onError={(e) => {
                      (e.target as HTMLImageElement).style.display = "none";
                    }}
                  />
                )}
              </div>
            )}

            {h.currentCost != null && (
              <div className="flex items-center justify-between">
                <span className="text-slate-400">费用变化</span>
                <span className="font-mono font-semibold text-sky-300">
                  {h.baseCost != null && h.baseCost !== h.currentCost
                    ? `${h.baseCost} → ${h.currentCost} 费`
                    : `${h.currentCost} 费`}
                </span>
              </div>
            )}

            {((h.buffAttack ?? 0) !== 0 || (h.buffHealth ?? 0) !== 0) && (
              <div className="flex items-center justify-between">
                <span className="text-slate-400">手牌身材 Buff</span>
                <span className="font-mono font-bold text-emerald-300">
                  {(h.buffAttack ?? 0) >= 0 ? `+${h.buffAttack ?? 0}` : h.buffAttack}/
                  {(h.buffHealth ?? 0) >= 0 ? `+${h.buffHealth ?? 0}` : h.buffHealth}
                </span>
              </div>
            )}

            {h.enchantmentNames && h.enchantmentNames.length > 0 && (
              <div className="space-y-0.5 pt-0.5 border-t border-white/10">
                <div className="text-[9px] text-emerald-300 font-semibold">手牌附魔</div>
                {h.enchantmentNames.slice(0, 4).map((en, i) => (
                  <div key={i} className="truncate text-[10px] text-slate-200">
                    ✦ {en}
                  </div>
                ))}
              </div>
            )}
          </div>
        </div>

        {showOppPool && hoveredDiscoverInfo && (
          <DiscoverPoolCard pool={hoveredDiscoverInfo} isOpponent />
        )}
      </div>
    );
  }

  // Default: kind === "card" (with optional Related Cards strip + Pre-play Discover Pool panel)
  const relToShow = showRelatedCards ? relatedCards.slice(0, 4) : [];
  const showPoolPanel = Boolean(hoveredDiscoverInfo);
  const relWidth = relToShow.length > 0 ? Math.min(relToShow.length, 2) * 144 + 8 : 0;
  const poolWidth = showPoolPanel ? 272 + 8 : 0;
  const totalWidth = 208 + Math.max(relWidth, poolWidth);
  const estHeight = showPoolPanel ? 400 : 330;
  const topPx = Math.max(12, Math.min(window.innerHeight - estHeight, hovered.rect.top - 40));
  const leftPx = openLeft
    ? Math.max(12, hovered.rect.left - totalWidth - 12)
    : Math.min(window.innerWidth - totalWidth - 12, hovered.rect.right + 12);

  return (
    <div
      style={{ left: `${leftPx}px`, top: `${topPx}px` }}
      className={`pointer-events-none fixed z-50 flex items-start gap-2 ${
        openLeft ? "flex-row-reverse" : "flex-row"
      }`}
    >
      <div className="w-52 rounded-2xl glass-panel p-2.5 shadow-2xl">
        <img
          src={
            cachedRenderSrc[hovered.cardId] ||
            cardRenderUrl(hovered.cardId, locale)
          }
          alt={hovered.name}
          className="w-full rounded-xl object-contain"
          onError={(e) => {
            (e.target as HTMLImageElement).style.display = "none";
          }}
        />
        <div className="mt-1.5 space-y-0.5 px-1">
          <div className="flex items-center justify-between text-xs font-bold text-slate-100">
            <span className="truncate">{hovered.name}</span>
            <span className="shrink-0 text-sky-300">{hovered.cost} 费</span>
          </div>
          {hovered.text && (
            <p className="text-[10px] leading-snug text-slate-300">{hovered.text}</p>
          )}
        </div>
      </div>

      {(showPoolPanel || relToShow.length > 0) && (
        <div className="flex flex-col gap-2">
          {hoveredDiscoverInfo && (
            <DiscoverPoolCard pool={hoveredDiscoverInfo} isOpponent={false} />
          )}

          {relToShow.length > 0 && (
            <div className="grid grid-cols-2 gap-1.5 max-w-[292px]">
              {relToShow.map((rc) => (
                <div
                  key={rc.cardId}
                  className="w-36 rounded-xl glass-panel p-1.5 shadow-xl space-y-1"
                >
                  <img
                    src={cardRenderUrl(rc.cardId, locale)}
                    alt={rc.name}
                    className="w-full rounded-lg object-contain"
                    onError={(e) => {
                      (e.target as HTMLImageElement).style.display = "none";
                    }}
                  />
                  <div className="flex items-center justify-between text-[10px] font-semibold text-slate-100 px-0.5">
                    <span className="truncate">{rc.name}</span>
                    <span className="shrink-0 text-sky-300">{rc.cost}</span>
                  </div>
                </div>
              ))}
            </div>
          )}
        </div>
      )}
    </div>
  );
}
