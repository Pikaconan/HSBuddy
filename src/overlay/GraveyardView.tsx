import React from "react";
import { Skull } from "lucide-react";
import { cardTileUrl, type GraveyardSnapshot, type ResolvedDeckCard } from "../types/tracker";
import { type OverlayTargets } from "./targets";

const SPELL_SCHOOL_BADGE: Record<string, { zh: string; cls: string }> = {
  FIRE: { zh: "火", cls: "bg-orange-500/25 text-orange-200" },
  FROST: { zh: "冰", cls: "bg-cyan-500/25 text-cyan-200" },
  ARCANE: { zh: "奥", cls: "bg-fuchsia-500/25 text-fuchsia-200" },
  NATURE: { zh: "自", cls: "bg-emerald-500/25 text-emerald-200" },
  HOLY: { zh: "圣", cls: "bg-amber-400/25 text-amber-200" },
  SHADOW: { zh: "暗", cls: "bg-purple-500/25 text-purple-200" },
  FEL: { zh: "邪", cls: "bg-lime-500/25 text-lime-200" },
};

const RACE_ZH: Record<string, string> = {
  ELEMENTAL: "元素",
  DRAGON: "龙",
  MECH: "机械",
  UNDEAD: "亡灵",
  PIRATE: "海盗",
  MURLOC: "鱼人",
  BEAST: "野兽",
  DEMON: "恶魔",
  NAGA: "纳迦",
  TOTEM: "图腾",
  DRAENEI: "德莱尼",
  ALL: "全种族",
};

export function graveyardTotalCount(gy?: GraveyardSnapshot): number {
  if (!gy) return 0;
  const sum = (arr: ResolvedDeckCard[]) => arr.reduce((s, c) => s + c.count, 0);
  return (
    sum(gy.deadMinions) +
    sum(gy.castSpells) +
    sum(gy.discardedCards) +
    sum(gy.burnedCards)
  );
}

interface GraveyardViewProps {
  prefix: string;
  graveyard?: GraveyardSnapshot;
  registerTarget: OverlayTargets["registerTarget"];
}

export const GraveyardView: React.FC<GraveyardViewProps> = ({ prefix, graveyard, registerTarget }) => {
  const sections: {
    id: string;
    title: string;
    accent: string;
    badgeCls: string;
    cards: ResolvedDeckCard[];
    showMinionTags?: boolean;
    showSchoolTag?: boolean;
  }[] = [
    {
      id: "dead",
      title: "死亡随从（复活池）",
      accent: "text-rose-300",
      badgeCls: "bg-rose-500/30 text-rose-200",
      cards: graveyard?.deadMinions ?? [],
      showMinionTags: true,
    },
    {
      id: "spells",
      title: "已施放法术",
      accent: "text-sky-300",
      badgeCls: "bg-sky-500/30 text-sky-200",
      cards: graveyard?.castSpells ?? [],
      showSchoolTag: true,
    },
    {
      id: "discard",
      title: "弃牌",
      accent: "text-purple-300",
      badgeCls: "bg-purple-500/30 text-purple-200",
      cards: graveyard?.discardedCards ?? [],
    },
    {
      id: "burn",
      title: "爆牌 / 摧毁",
      accent: "text-amber-300",
      badgeCls: "bg-amber-500/30 text-amber-200",
      cards: graveyard?.burnedCards ?? [],
    },
  ].filter((s) => s.cards.length > 0);

  if (sections.length === 0) {
    return <div className="py-6 text-center text-[11px] text-slate-500">墓地暂无记录</div>;
  }

  return (
    <div className="space-y-2">
      {sections.map((sec) => {
        const countSum = sec.cards.reduce((s, c) => s + c.count, 0);
        return (
          <div key={sec.id} className="space-y-0.5">
            <div className={`px-1 text-[10px] font-medium ${sec.accent}`}>
              {sec.title} ({countSum})
            </div>
            {sec.cards.map((card) => {
              const isDr = card.mechanics?.some((m) => m.toUpperCase() === "DEATHRATTLE");
              const firstRace = card.races?.[0] ? RACE_ZH[card.races[0].toUpperCase()] : null;
              const schoolBadge =
                sec.showSchoolTag && card.spellSchool
                  ? SPELL_SCHOOL_BADGE[card.spellSchool.toUpperCase()]
                  : null;
              return (
                <div
                  key={`${prefix}-gy-${sec.id}-${card.cardId}`}
                  ref={registerTarget(`${prefix}-gy-${sec.id}-${card.cardId}`, {
                    kind: "card",
                    cardId: card.cardId,
                    name: card.name,
                    cost: card.cost,
                    text: card.text,
                  })}
                  className="relative flex items-center justify-between overflow-hidden rounded-lg border border-white/10 bg-slate-900/70 px-2 py-[3px] text-[11px]"
                >
                  <div
                    className="pointer-events-none absolute inset-y-0 right-0 w-2/3 opacity-35 bg-cover bg-center"
                    style={{
                      backgroundImage: `linear-gradient(to right, var(--ov-card-fade-from, rgba(20,20,24,0.96)) 5%, var(--ov-card-fade-to, rgba(20,20,24,0.16)) 100%), url(${cardTileUrl(card.cardId)})`,
                    }}
                  />
                  <div className="relative flex items-center gap-1 min-w-0">
                    <span
                      className={`flex h-[18px] w-[18px] shrink-0 items-center justify-center rounded text-[10px] font-bold ${sec.badgeCls}`}
                    >
                      {card.cost}
                    </span>
                    <span className="truncate font-medium text-slate-100">{card.name}</span>
                    {sec.showMinionTags && isDr && (
                      <Skull className="h-2.5 w-2.5 shrink-0 text-amber-300" />
                    )}
                    {sec.showMinionTags && firstRace && (
                      <span className="shrink-0 rounded bg-white/10 px-1 text-[8px] text-slate-300">
                        {firstRace}
                      </span>
                    )}
                    {schoolBadge && (
                      <span
                        className={`shrink-0 rounded px-1 text-[8px] font-semibold ${schoolBadge.cls}`}
                      >
                        {schoolBadge.zh}
                      </span>
                    )}
                  </div>
                  <span className="relative ml-1 rounded bg-black/50 px-1.5 py-[1px] text-[10px] font-bold text-slate-200">
                    ×{card.count}
                  </span>
                </div>
              );
            })}
          </div>
        );
      })}
    </div>
  );
};
