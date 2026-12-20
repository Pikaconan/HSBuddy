import {
  CLASS_META,
  type CardFacetOptions,
  type CardQueryFilter,
  type Deck,
  type RuneCost,
} from "../types/tracker.ts";

export const CLASS_ORDER = [
  "DEATHKNIGHT",
  "DEMONHUNTER",
  "DRUID",
  "HUNTER",
  "MAGE",
  "PALADIN",
  "PRIEST",
  "ROGUE",
  "SHAMAN",
  "WARLOCK",
  "WARRIOR",
  "NEUTRAL",
] as const;

export const MANA_COST_OPTIONS = [0, 1, 2, 3, 4, 5, 6, 7] as const;

export const RARITY_ZH: Record<string, string> = {
  FREE: "免费",
  COMMON: "普通",
  RARE: "稀有",
  EPIC: "史诗",
  LEGENDARY: "传说",
};

export const CARD_TYPE_ZH: Record<string, string> = {
  MINION: "随从",
  SPELL: "法术",
  WEAPON: "武器",
  LOCATION: "地标",
  HERO: "英雄",
  HERO_POWER: "英雄技能",
};

export const SPELL_SCHOOL_ZH: Record<string, string> = {
  FIRE: "火焰",
  FROST: "冰霜",
  ARCANE: "奥术",
  NATURE: "自然",
  SHADOW: "暗影",
  HOLY: "神圣",
  FEL: "邪能",
};

export const RACE_ZH: Record<string, string> = {
  BEAST: "野兽",
  MURLOC: "鱼人",
  MECHANICAL: "机械",
  MECH: "机械",
  DRAGON: "龙",
  DEMON: "恶魔",
  ELEMENTAL: "元素",
  PIRATE: "海盗",
  TOTEM: "图腾",
  UNDEAD: "亡灵",
  NAGA: "纳迦",
  QUILBOAR: "野猪人",
  DRAENEI: "德莱尼",
  ALL: "全部",
};

export const MECHANIC_ZH: Record<string, string> = {
  BATTLECRY: "战吼",
  DEATHRATTLE: "亡语",
  TAUNT: "嘲讽",
  DISCOVER: "发现",
  DIVINE_SHIELD: "圣盾",
  RUSH: "突袭",
  CHARGE: "冲锋",
  LIFESTEAL: "吸血",
  POISONOUS: "剧毒",
  WINDFURY: "风怒",
  STEALTH: "潜行",
  REBORN: "复生",
  SECRET: "奥秘",
  CHOOSE_ONE: "抉择",
  COMBO: "连击",
  OVERLOAD: "过载",
  OUTCAST: "流放",
  ELUSIVE: "扰魔",
  SPELLPOWER: "法术伤害",
  FREEZE: "冻结",
  SILENCE: "沉默",
  TRADEABLE: "可交易",
  FORGE: "锻造",
  MINIATURIZE: "微缩",
  GIGANTIFY: "扩大",
  TOURIST: "游客",
  STARSHIP: "星舰",
  STARSHIP_PIECE: "星舰组件",
  DARK_GIFT: "黑暗之赐",
  IMBUE: "灌注",
  KINDRED: "延系",
  HERALD: "兆示",
  FINALE: "压轴",
  OVERHEAL: "过量治疗",
  TITAN: "泰坦",
  EXCAVATE: "发掘",
  QUICKDRAW: "快枪",
  COLOSSAL: "巨型",
  DREDGE: "探底",
  INFUSE: "注能",
  MANATHIRST: "法力渴求",
  START_OF_GAME_KEYWORD: "对战开始时",
  START_OF_GAME: "对战开始时",
  QUEST: "任务",
  QUESTLINE: "任务线",
  SIDEQUEST: "支线任务",
  MAGNETIC: "磁力",
  ECHO: "回响",
  TWINSPELL: "双生法术",
  CORRUPT: "腐蚀",
  FRENZY: "暴怒",
  HONORABLE_KILL: "荣誉消灭",
  DORMANT: "休眠",
  AURA: "光环",
  IMMUNE: "免疫",
  CASTS_WHEN_DRAWN: "抽到时施放",
  OVERKILL: "超杀",
  ADAPT: "进化",
  INSPIRE: "激励",
  RECRUIT: "招募",
};

export const RUNE_OPTIONS = [
  {
    code: "BLOOD",
    zh: "鲜血",
    dot: "bg-rose-500",
    badge: "bg-rose-500/15 text-rose-700 dark:text-rose-300 border-rose-500/30",
  },
  {
    code: "FROST",
    zh: "冰霜",
    dot: "bg-sky-500",
    badge: "bg-sky-500/15 text-sky-700 dark:text-sky-300 border-sky-500/30",
  },
  {
    code: "UNHOLY",
    zh: "邪恶",
    dot: "bg-emerald-500",
    badge: "bg-emerald-500/15 text-emerald-700 dark:text-emerald-300 border-emerald-500/30",
  },
] as const;

export const SORT_OPTIONS = [
  { value: "cost", label: "费用" },
  { value: "attack", label: "攻击力" },
  { value: "health", label: "生命/耐久" },
  { value: "rarity", label: "稀有度" },
  { value: "name", label: "名称" },
] as const;

export interface RuneToken {
  code: "BLOOD" | "FROST" | "UNHOLY";
  zh: string;
  dot: string;
  badge: string;
}

export function expandRuneTokens(runeCost?: RuneCost | null): RuneToken[] {
  if (!runeCost) return [];
  const out: RuneToken[] = [];
  const counts: Array<[RuneToken, number]> = [
    [RUNE_OPTIONS[0], runeCost.blood ?? 0],
    [RUNE_OPTIONS[1], runeCost.frost ?? 0],
    [RUNE_OPTIONS[2], runeCost.unholy ?? 0],
  ];
  for (const [meta, count] of counts) {
    for (let i = 0; i < Math.min(3, Math.max(0, count)); i++) {
      out.push(meta);
    }
  }
  return out;
}

export function cardClassList(cardClass: string, classes?: string[]): string[] {
  if (classes && classes.length > 0) {
    return Array.from(new Set(classes.map((c) => c.toUpperCase())));
  }
  return [cardClass ? cardClass.toUpperCase() : "NEUTRAL"];
}

export function findDecksUsingCard(
  decks: Deck[],
  dbfId: number
): Array<{ deck: Deck; count: number; inSideboard: boolean }> {
  if (!dbfId) return [];
  const matches: Array<{ deck: Deck; count: number; inSideboard: boolean }> = [];
  for (const deck of decks) {
    let total = 0;
    let inSideboard = false;
    for (const entry of deck.cards) {
      if (entry.dbfId === dbfId) {
        total += entry.count;
        if (entry.sideboardOwner != null) {
          inSideboard = true;
        }
      }
    }
    if (total > 0) {
      matches.push({ deck, count: total, inSideboard });
    }
  }
  matches.sort((a, b) => b.deck.updatedAt - a.deck.updatedAt);
  return matches;
}

export interface ActiveFilterChip {
  key: string;
  label: string;
  group:
    | "search"
    | "classes"
    | "costs"
    | "sets"
    | "rarities"
    | "cardTypes"
    | "races"
    | "spellSchools"
    | "mechanics"
    | "runes"
    | "attack"
    | "health"
    | "includeUncollectible";
  value?: string | number;
}

export function buildActiveFilterChips(
  filter: CardQueryFilter,
  facets?: CardFacetOptions | null
): ActiveFilterChip[] {
  const chips: ActiveFilterChip[] = [];
  const setLabelMap = new Map(facets?.sets.map((s) => [s.code, s.labelZh]) ?? []);

  if (filter.search?.trim()) {
    chips.push({ key: "search", label: `搜索：${filter.search.trim()}`, group: "search" });
  }
  for (const cls of filter.classes ?? []) {
    chips.push({
      key: `cls:${cls}`,
      label: `职业：${CLASS_META[cls]?.zh ?? cls}`,
      group: "classes",
      value: cls,
    });
  }
  for (const cost of filter.costs ?? []) {
    chips.push({
      key: `cost:${cost}`,
      label: `费用：${cost >= 7 ? "7+" : cost}`,
      group: "costs",
      value: cost,
    });
  }
  for (const setCode of filter.sets ?? []) {
    chips.push({
      key: `set:${setCode}`,
      label: `系列：${setLabelMap.get(setCode) ?? setCode}`,
      group: "sets",
      value: setCode,
    });
  }
  for (const r of filter.rarities ?? []) {
    chips.push({
      key: `rarity:${r}`,
      label: `稀有度：${RARITY_ZH[r] ?? r}`,
      group: "rarities",
      value: r,
    });
  }
  for (const t of filter.cardTypes ?? []) {
    chips.push({
      key: `type:${t}`,
      label: `类型：${CARD_TYPE_ZH[t] ?? t}`,
      group: "cardTypes",
      value: t,
    });
  }
  for (const race of filter.races ?? []) {
    chips.push({
      key: `race:${race}`,
      label: `种族：${RACE_ZH[race] ?? race}`,
      group: "races",
      value: race,
    });
  }
  for (const school of filter.spellSchools ?? []) {
    chips.push({
      key: `school:${school}`,
      label: `派系：${SPELL_SCHOOL_ZH[school] ?? school}`,
      group: "spellSchools",
      value: school,
    });
  }
  for (const mech of filter.mechanics ?? []) {
    chips.push({
      key: `mech:${mech}`,
      label: `关键字：${MECHANIC_ZH[mech] ?? mech}`,
      group: "mechanics",
      value: mech,
    });
  }
  for (const rune of filter.runes ?? []) {
    const meta = RUNE_OPTIONS.find((item) => item.code === rune);
    chips.push({
      key: `rune:${rune}`,
      label: `符文：${meta?.zh ?? rune}`,
      group: "runes",
      value: rune,
    });
  }
  if (filter.attackMin != null || filter.attackMax != null) {
    const min = filter.attackMin ?? 0;
    const max = filter.attackMax != null ? String(filter.attackMax) : "∞";
    chips.push({ key: "attack", label: `攻击力：${min}–${max}`, group: "attack" });
  }
  if (filter.healthMin != null || filter.healthMax != null) {
    const min = filter.healthMin ?? 0;
    const max = filter.healthMax != null ? String(filter.healthMax) : "∞";
    chips.push({ key: "health", label: `生命/耐久：${min}–${max}`, group: "health" });
  }
  if (filter.includeUncollectible) {
    chips.push({
      key: "includeUncollectible",
      label: "含衍生 / 不可收集牌",
      group: "includeUncollectible",
    });
  }
  return chips;
}

export function countAdvancedFilters(filter: CardQueryFilter): number {
  let count = 0;
  count += filter.sets?.length ?? 0;
  count += filter.rarities?.length ?? 0;
  count += filter.cardTypes?.length ?? 0;
  count += filter.races?.length ?? 0;
  count += filter.spellSchools?.length ?? 0;
  count += filter.mechanics?.length ?? 0;
  count += filter.runes?.length ?? 0;
  if (filter.attackMin != null || filter.attackMax != null) count += 1;
  if (filter.healthMin != null || filter.healthMax != null) count += 1;
  if (filter.includeUncollectible) count += 1;
  return count;
}
