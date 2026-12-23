(function () {
  // Strictly run ONLY in the top-level frame of HSGuru/d0nkey.
  // Never touch Cloudflare Turnstile or any cross-origin iframe!
  try {
    if (window !== window.top) return;
    const h = (location.hostname || "").toLowerCase();
    if (
      h !== "hsguru.com" &&
      !h.endsWith(".hsguru.com") &&
      h !== "d0nkey.top" &&
      !h.endsWith(".d0nkey.top")
    ) {
      return;
    }
    if (location.pathname.startsWith("/cdn-cgi/")) return;
  } catch (_) {
    return;
  }

  const INITIAL_CFG = __HEARTHLENS_INITIAL_CONFIG__;
  if (window.__HEARTHLENS_META__) {
    window.__HEARTHLENS_META__.setConfig(INITIAL_CFG);
    return;
  }
  const INJECTED_CSS = __HEARTHLENS_INJECTED_CSS__;
  let rawCardDict = __HEARTHLENS_CARD_DICT__ || {};

  const CFG_STORAGE_KEY = "__hearthlens_meta_cfg_v1";
  const cfg = { ...INITIAL_CFG };

  function cachedConfig() {
    try {
      return JSON.parse(window.sessionStorage.getItem(CFG_STORAGE_KEY));
    } catch (_) {
      return null;
    }
  }

  function acceptConfig(next) {
    if (!next || !Number.isSafeInteger(next.seq) || next.seq <= cfg.seq ||
        typeof next.enhancedStyle !== "boolean" || typeof next.translateZh !== "boolean") {
      return false;
    }
    cfg.seq = next.seq;
    cfg.enhancedStyle = next.enhancedStyle;
    cfg.translateZh = next.translateZh;
    return true;
  }

  function persistConfig() {
    try {
      window.sessionStorage.setItem(CFG_STORAGE_KEY, JSON.stringify(cfg));
    } catch (_) {
      // Navigation also triggers a native resync if storage is unavailable.
    }
  }

  // ==================== 1. Cloudflare Challenge Safety Guard ====================
  // Strictly passive: ONLY detect actual Cloudflare challenge interstitials.
  // IMPORTANT: Do NOT trigger on `?__cf_chl_tk=` (that is the post-verification success token on real HSGuru pages!)
  // and do NOT trigger on silent `/cdn-cgi/challenge-platform` beacons embedded on normal pages.
  function hasRealSiteContent() {
    try {
      return Boolean(
        document.querySelector(
          "nav, a[href*='/decks'], a[href*='/meta'], a[href*='/archetypes'], a[href*='/deck/']"
        )
      );
    } catch (_) {
      return false;
    }
  }

  function isCloudflareChallenge() {
    try {
      if (location.pathname.startsWith("/cdn-cgi/")) return true;
      if (
        document.querySelector(
          "#challenge-running, #challenge-stage, #challenge-form, #cf-wrapper, #turnstile-wrapper"
        )
      ) {
        return true;
      }
      if (hasRealSiteContent()) return false;
      if (typeof window._cf_chl_opt !== "undefined") return true;
      const title = (document.title || "").toLowerCase();
      if (
        title.includes("just a moment") ||
        title.includes("attention required") ||
        title.includes("one moment") ||
        title.includes("checking your browser") ||
        title.includes("请稍候") ||
        title.includes("稍候") ||
        title.includes("正在验证") ||
        title.includes("需要验证")
      ) {
        return true;
      }
    } catch (_) {}
    return false;
  }

  // ==================== 2. Style Injection ====================
  function ensureStyleElement() {
    if (document.getElementById("hearthlens-meta-style")) return;
    const style = document.createElement("style");
    style.id = "hearthlens-meta-style";
    style.textContent = INJECTED_CSS;
    (document.head || document.documentElement).appendChild(style);
  }

  function applyStyleFlag() {
    const cf = isCloudflareChallenge();
    if (cf) {
      document.documentElement.classList.remove("hearthlens-enhanced");
      return;
    }
    ensureStyleElement();
    document.documentElement.classList.toggle("hearthlens-enhanced", cfg.enhancedStyle);
  }

  // ==================== 3. Two-Layer Local Dictionary ====================
  const UI_EXACT_DICT = {
    "decks": "卡组榜",
    "deck": "卡组",
    "decklist": "卡组构筑",
    "decklists": "卡组构筑",
    "meta": "环境梯队",
    "archetype": "卡组原型",
    "archetypes": "卡组原型",
    "matchups": "对阵胜率",
    "matchup": "对阵",
    "cards": "单卡统计",
    "card": "卡牌",
    "standard": "标准",
    "wild": "狂野",
    "twist": "幻变",
    "arena": "竞技场",
    "classic": "经典",
    "battlegrounds": "酒馆战棋",
    "format": "赛制",
    "rank": "分段",
    "ranks": "分段",
    "all ranks": "全分段",
    "diamond through legend": "钻五至传说",
    "diamond-legend": "钻五至传说",
    "diamond 4-1": "钻4-钻1",
    "diamond 4-legend": "钻4-传说",
    "diamond": "钻石",
    "legend": "传说",
    "top 1000 legend": "传说前1000",
    "top 5000 legend": "传说前5000",
    "top 1k": "前1000",
    "top 5k": "前5000",
    "platinum": "白金",
    "gold": "黄金",
    "silver": "白银",
    "bronze": "青铜",
    "bronze through gold": "青铜至黄金",
    "timeframe": "时间范围",
    "time period": "时间范围",
    "period": "时间范围",
    "since last patch": "当前补丁以来",
    "current patch": "当前补丁",
    "last patch": "上个补丁",
    "last 24 hours": "最近24小时",
    "last 3 days": "最近3天",
    "last 7 days": "最近7天",
    "last 14 days": "最近14天",
    "last 30 days": "最近30天",
    "last day": "最近1天",
    "winrate": "胜率",
    "win rate": "胜率",
    "wr": "胜率",
    "games": "场次",
    "total games": "总场次",
    "sample size": "样本量",
    "popularity": "热度",
    "playrate": "出场率",
    "play rate": "出场率",
    "dust": "尘耗",
    "cost": "费用",
    "turns": "回合数",
    "avg turns": "场均回合",
    "average turns": "场均回合",
    "duration": "时长",
    "avg duration": "场均时长",
    "copy deck": "复制代码",
    "copy code": "复制代码",
    "copy": "复制",
    "copied": "已复制",
    "copied!": "已复制!",
    "view deck": "查看卡组",
    "details": "详情",
    "filter": "筛选",
    "filters": "筛选条件",
    "reset": "重置",
    "reset filters": "重置筛选",
    "apply": "应用",
    "search": "搜索",
    "sort by": "排序方式",
    "sort": "排序",
    "class": "职业",
    "classes": "职业",
    "all classes": "全职业",
    "opponent": "对手",
    "opponents": "对手",
    "include card": "包含单卡",
    "include cards": "包含单卡",
    "exclude card": "排除单卡",
    "exclude cards": "排除单卡",
    "minimum games": "最低场次",
    "min games": "最低场次",
    "show more": "显示更多",
    "load more": "加载更多",
    "mulligan": "起手留牌",
    "mulligan wr": "起手胜率",
    "drawn wr": "抽到胜率",
    "played wr": "打出胜率",
    "kept": "留牌率",
    "patch": "补丁",
    "tier 1": "T1 梯队",
    "tier 2": "T2 梯队",
    "tier 3": "T3 梯队",
    "tier 4": "T4 梯队",
    "trending": "热门飙升",
    "popular": "热门",
    "best": "最高胜率",
    "overview": "总览",
    "live": "实时",
    "streams": "直播",
    "stats": "统计",
    "home": "首页",
    "about": "关于",
    "dark mode": "深色模式",
    "light mode": "浅色模式",
    "rank range": "分段范围",
    "time frame": "时间范围",
    "deck code": "卡组代码",
    "copy deck code": "复制卡组代码",
    "deck stats": "卡组统计",
    "games played": "对局数",
    "include": "包含",
    "exclude": "排除",
    "clear": "清除",
    "all": "全部",
    "any": "任意",
    "more": "更多",
    "less": "更少",
    "next": "下一页",
    "previous": "上一页",
    "prev": "上一页",
    "mana": "法力值",
    "tier": "梯队",
    "drawn": "抽到",
    "played": "打出",
    "overall": "总计",
    "last 24h": "近24小时",
    "last 3d": "近3天",
    "last 7d": "近7天",
    "last 14d": "近14天",
    "last 30d": "近30天",
    "since patch": "当前补丁",
    "d4-d1": "钻4-钻1",
    "d-l": "钻五-传说",
    "d5-l": "钻五-传说",
    "top 1,000": "传说前1000",
    "top 5,000": "传说前5000",
    "top 1000": "传说前1000",
    "top 5000": "传说前5000",
    "archetype stats": "原型统计",
    "class filter": "职业筛选",
    "card filter": "单卡筛选",
    "dust cost": "奥术之尘",
    "win": "胜",
    "loss": "负",
    "wins": "胜场",
    "losses": "负场",
    "avg": "场均",
    "min": "最低",
    "max": "最高",
    "player": "玩家",
    "players": "玩家",
    "streamers": "主播",
    "leaderboard": "排行榜",
  };

  const CLASS_DICT = {
    "death knight": "死亡骑士",
    "demon hunter": "恶魔猎手",
    "druid": "德鲁伊",
    "hunter": "猎人",
    "mage": "法师",
    "paladin": "圣骑士",
    "priest": "牧师",
    "rogue": "潜行者",
    "shaman": "萨满",
    "warlock": "术士",
    "warrior": "战士",
    "neutral": "中立",
    "dk": "死骑",
    "dh": "恶魔猎手",
  };

  const ARCHETYPE_MODIFIERS = {
    "aggro": "快攻",
    "control": "控制",
    "midrange": "中速",
    "combo": "组合技",
    "tempo": "节奏",
    "miracle": "奇迹",
    "reno": "宇宙",
    "highlander": "宇宙",
    "rainbow": "彩虹",
    "elemental": "元素",
    "dragon": "龙",
    "mech": "机械",
    "murloc": "鱼人",
    "pirate": "海盗",
    "beast": "野兽",
    "demon": "恶魔",
    "undead": "亡灵",
    "naga": "纳迦",
    "totem": "图腾",
    "draenei": "德莱尼",
    "secret": "奥秘",
    "big spell": "大法术",
    "spell": "法术",
    "big": "大哥",
    "handbuff": "污手",
    "buff": "增益",
    "burn": "直伤",
    "ramp": "跳费",
    "token": "超生",
    "zoo": "动物园",
    "pain": "自残",
    "plague": "疫病",
    "blood": "鲜血",
    "frost": "冰霜",
    "unholy": "邪恶",
    "starship": "星舰",
    "zerg": "虫族",
    "protoss": "星灵",
    "terran": "人族",
    "discover": "发现",
    "location": "地标",
    "weapon": "武器",
    "enrage": "激怒",
    "taunt": "嘲讽",
    "deathrattle": "亡语",
    "battlecry": "战吼",
    "overheal": "过量治疗",
    "shadow": "暗影",
    "holy": "神圣",
    "nature": "自然",
    "fire": "火焰",
    "arcane": "奥术",
    "fel": "邪能",
    "asteroid": "小行星",
    "libram": "圣契",
    "imbue": "灌注",
    "leech": "水蛭",
    "cycle": "过牌",
    "mill": "爆牌",
    "otk": "OTK",
    "quest": "任务",
    "even": "偶数",
    "odd": "奇数",
    "freeze": "冰",
    "fatigue": "疲劳",
    "sludge": "淤泥",
    "excavate": "发掘",
    "automaton": "星界",
    "egg": "蛋",
    "cube": "魔块",
    "wheel": "轮盘",
    "treant": "树人",
    "swarm": "铺场",
    "menagerie": "馆长",
    "cliff dive": "跳崖",
    "shopper": "橱窗",
    "armor": "叠甲",
    "hero power": "技能",
    "flood": "铺场",
    "singleton": "宇宙",
    "shaffar": "沙法尔",
    "zarimi": "扎里米",
    "dungar": "杜加尔",
    "odyn": "奥丁",
    "lynessa": "莱妮莎",
    "nebula": "星云",
    "hydration": "补水",
    "drunk": "醉酒",
    "wisp": "小精灵",
    "ashamane": "阿莎曼",
    "ursal": "乌索尔",
    "kil'jaeden": "基尔加丹",
  };

  let cardDictLower = new Map();
  function rebuildCardIndex(dict) {
    cardDictLower = new Map();
    if (!dict || typeof dict !== "object") return;
    for (const [en, zh] of Object.entries(dict)) {
      if (en && zh) {
        cardDictLower.set(en.trim().toLowerCase(), zh);
      }
    }
  }
  rebuildCardIndex(rawCardDict);

  function translateText(raw) {
    if (!raw || typeof raw !== "string") return raw;
    const trimmed = raw.trim();
    if (!trimmed || trimmed.length > 96) return raw;
    // Skip pure numbers, percentages, deck codes, URLs, or already-Chinese text
    if (
      /^[\d.,:%+\-/\s()#]+$/.test(trimmed) ||
      /^AAE[A-Za-z0-9+/=]{16,}/.test(trimmed) ||
      /^https?:\/\//i.test(trimmed) ||
      /[\u4e00-\u9fa5]/.test(trimmed)
    ) {
      return raw;
    }

    const leading = raw.match(/^\s*/)[0];
    const trailing = raw.match(/\s*$/)[0];

    // Preserve trailing colon if present (e.g. "Format:", "Min Games:")
    let core = trimmed;
    let suffixPunct = "";
    if (core.endsWith(":") || core.endsWith("：")) {
      suffixPunct = "：";
      core = core.slice(0, -1).trim();
    }
    const lower = core.toLowerCase();

    // 1. Exact UI / Class match
    if (UI_EXACT_DICT[lower]) return leading + UI_EXACT_DICT[lower] + suffixPunct + trailing;
    if (CLASS_DICT[lower]) return leading + CLASS_DICT[lower] + suffixPunct + trailing;

    // 2. Exact official Hearthstone card name match
    const exactCard = cardDictLower.get(lower);
    if (exactCard) return leading + exactCard + suffixPunct + trailing;

    // 3. Dynamic common patterns
    let m;
    if ((m = lower.match(/^vs\.?\s+(.+)$/))) {
      const inner = translateText(m[1]);
      if (inner !== m[1]) return leading + `对阵 ${inner}` + suffixPunct + trailing;
    }
    if ((m = core.match(/^(.+?)\s*(\([\d,%.+\-\s]+\))$/))) {
      const inner = translateText(m[1]);
      if (inner !== m[1]) return leading + `${inner} ${m[2]}` + suffixPunct + trailing;
    }
    if ((m = lower.match(/^last\s+(\d+)\s+days?$/))) {
      return leading + `最近${m[1]}天` + suffixPunct + trailing;
    }
    if ((m = lower.match(/^last\s+(\d+)\s+hours?$/))) {
      return leading + `最近${m[1]}小时` + suffixPunct + trailing;
    }
    if ((m = lower.match(/^top\s+(\d[\d,]*)\s+legend$/))) {
      return leading + `传说前${m[1]}` + suffixPunct + trailing;
    }
    if ((m = lower.match(/^([\d,]+)\s+games?$/))) {
      return leading + `${m[1]} 场` + suffixPunct + trailing;
    }
    if ((m = lower.match(/^min(?:imum)?\s+([\d,]+)\s+games?$/))) {
      return leading + `至少 ${m[1]} 场` + suffixPunct + trailing;
    }
    if ((m = lower.match(/^([\d.]+)\s+turns?$/))) {
      return leading + `${m[1]} 回合` + suffixPunct + trailing;
    }

    // 4. Archetype Combinator: "<Modifiers / CardName> <Class>"
    // Check longer class names first ("death knight", "demon hunter")
    const classKeys = Object.keys(CLASS_DICT).sort((a, b) => b.length - a.length);
    for (const clsKey of classKeys) {
      if (lower.endsWith(" " + clsKey)) {
        const prefix = lower.slice(0, lower.length - clsKey.length - 1).trim();
        if (!prefix) continue;
        // Exact modifier or card name prefix?
        if (ARCHETYPE_MODIFIERS[prefix]) {
          return leading + ARCHETYPE_MODIFIERS[prefix] + CLASS_DICT[clsKey] + trailing;
        }
        const prefixCard = cardDictLower.get(prefix);
        if (prefixCard) {
          return leading + prefixCard + CLASS_DICT[clsKey] + trailing;
        }
        // Token-by-token composition (e.g. "Rainbow Zerg Death Knight" or "Reno Dragon Druid")
        const words = prefix.split(/\s+/);
        if (words.length <= 4) {
          let matchedAny = false;
          const translatedParts = words.map((w) => {
            if (ARCHETYPE_MODIFIERS[w]) {
              matchedAny = true;
              return ARCHETYPE_MODIFIERS[w];
            }
            const wc = cardDictLower.get(w);
            if (wc) {
              matchedAny = true;
              return wc;
            }
            return w;
          });
          if (matchedAny) {
            return leading + translatedParts.join("") + CLASS_DICT[clsKey] + trailing;
          }
        }
      }
    }

    return raw;
  }

  const originalTexts = new WeakMap();
  const translatedNodes = new Set();
  const originalPlaceholders = new WeakMap();
  const translatedInputs = new Set();
  const SKIP_TAGS = new Set([
    "SCRIPT",
    "STYLE",
    "NOSCRIPT",
    "INPUT",
    "TEXTAREA",
    "CODE",
    "PRE",
    "SVG",
  ]);

  function shouldSkipElement(el) {
    if (!el) return true;
    if (SKIP_TAGS.has(el.tagName)) return true;
    if (el.closest && el.closest(".hearthlens-no-translate")) return true;
    return false;
  }

  function applyTranslations(root) {
    if (!cfg.translateZh || isCloudflareChallenge()) return;
    const base = root || document.body;
    if (!base) return;
    try {
      const walker = document.createTreeWalker(base, NodeFilter.SHOW_TEXT);
      let node;
      while ((node = walker.nextNode())) {
        const parent = node.parentElement;
        if (!parent || shouldSkipElement(parent)) continue;
        const cur = node.nodeValue;
        if (!cur || !cur.trim()) continue;
        const orig = originalTexts.has(node) ? originalTexts.get(node) : cur;
        const next = translateText(orig);
        if (next !== orig) {
          if (!originalTexts.has(node)) {
            originalTexts.set(node, orig);
          }
          translatedNodes.add(node);
          if (node.nodeValue !== next) {
            node.nodeValue = next;
          }
        }
      }
      // Also translate input placeholders cleanly
      const inputs = base.querySelectorAll ? base.querySelectorAll("input[placeholder]") : [];
      inputs.forEach((inp) => {
        const cur = inp.getAttribute("placeholder");
        if (!cur) return;
        const orig = originalPlaceholders.has(inp) ? originalPlaceholders.get(inp) : cur;
        const next = translateText(orig);
        if (next !== orig) {
          if (!originalPlaceholders.has(inp)) {
            originalPlaceholders.set(inp, orig);
          }
          translatedInputs.add(inp);
          if (inp.getAttribute("placeholder") !== next) {
            inp.setAttribute("placeholder", next);
          }
        }
      });
    } catch (_) {}
  }

  function restoreOriginalText() {
    for (const node of Array.from(translatedNodes)) {
      if (!node.isConnected) {
        translatedNodes.delete(node);
        continue;
      }
      const orig = originalTexts.get(node);
      if (orig !== undefined && node.nodeValue !== orig) {
        node.nodeValue = orig;
      }
    }
    for (const inp of Array.from(translatedInputs)) {
      if (!inp.isConnected) {
        translatedInputs.delete(inp);
        continue;
      }
      const orig = originalPlaceholders.get(inp);
      if (orig !== undefined) {
        inp.setAttribute("placeholder", orig);
      }
    }
  }

  // ==================== 4. Structured DOM Extractors (Decks, Meta Tier List & Card Stats) ====================
  const DECK_CODE_RE = /AAE[A-Za-z0-9+/=_-]{20,}/;

  function extractDeckCodeFromString(str) {
    if (!str) return null;
    try {
      const decoded = decodeURIComponent(str);
      const m = decoded.match(/AAE[A-Za-z0-9+/=]{20,}/);
      if (m) return m[0];
    } catch (_) {}
    const m2 = str.match(DECK_CODE_RE);
    if (m2) return m2[0].replace(/-/g, "+").replace(/_/g, "/");
    return null;
  }

  let lastSnapshotKey = "";
  let lastMetaTierKey = "";
  let lastCfState = null;

  function extractNumericDeckId(str) {
    if (!str) return null;
    try {
      const m1 = str.match(/\/deck\/(\d{4,12})\b/i);
      if (m1) return m1[1];
      const m2 = str.match(/[?&](?:deck_id|highlight_deck)=(\d{4,12})\b/i);
      if (m2) return m2[1];
    } catch (_) {}
    return null;
  }

  function extractArchetypeFromHref(href) {
    if (!href) return null;
    try {
      const u = new URL(href, location.origin);
      const val =
        u.searchParams.get("archetype") ||
        u.searchParams.get("player_deck_archetype[]") ||
        u.searchParams.get("player_deck_archetype");
      if (val && val.trim()) return val.trim();
    } catch (_) {}
    return null;
  }

  function isCardStatsPage() {
    const p = (location.pathname || "").toLowerCase();
    return /^\/card-stats(\/|$)/.test(p);
  }

  function parseCardStatsMetricCell(td) {
    if (!td) return { val: null, count: 0 };
    const normalizeSigns = (s) =>
      String(s || "")
        .replace(/[\u2212\u2013\u2014\uFF0D]/g, "-")
        .replace(/\uFF0B/g, "+")
        .replace(/\u00A0/g, " ")
        .replace(/\s+/g, " ")
        .trim();
    let val = null;
    let count = 0;
    try {
      const tagEl = td.querySelector && td.querySelector(".tag");
      if (tagEl) {
        const tagText = normalizeSigns(tagEl.textContent);
        const tm = tagText.match(/([+-]?\d+(?:\.\d+)?)\s*%?/);
        if (tm) {
          const v = parseFloat(tm[1]);
          if (Number.isFinite(v)) val = v;
        }
      }
      const cntEl = td.querySelector && td.querySelector(".tw-text-xs, .text-xs");
      if (cntEl) {
        const cntText = normalizeSigns(cntEl.textContent);
        const cm = cntText.match(/\b(\d{1,3}(?:,\d{3})+|\d+)\b/);
        if (cm) {
          const c = parseInt(cm[1].replace(/,/g, ""), 10);
          if (Number.isFinite(c) && c >= 0) count = c;
        }
      }
      if (val === null) {
        const raw = normalizeSigns(td.textContent);
        if (!raw) return { val: null, count: 0 };
        // Prefer explicit percentage metric token (`+2.5%`, `-2.5%`) and extract thousands-grouped sample count separately
        const pctMatch = raw.match(/([+-]?\d+(?:\.\d+)?)\s*%/);
        if (pctMatch) {
          const v = parseFloat(pctMatch[1]);
          if (Number.isFinite(v)) val = v;
          if (count === 0) {
            const rest = (raw.slice(0, pctMatch.index) + " " + raw.slice(pctMatch.index + pctMatch[0].length)).trim();
            const cm = rest.match(/\b(\d{1,3}(?:,\d{3})+|\d+)\b/);
            if (cm) {
              const c = parseInt(cm[1].replace(/,/g, ""), 10);
              if (Number.isFinite(c) && c >= 0) count = c;
            }
          }
        } else {
          // Strict fallback when '%' is omitted: require clean token format (1 metric + optional sample int)
          const tokens = raw.split(" ").filter(Boolean);
          if (tokens.length >= 1 && tokens.length <= 2) {
            const m0 = tokens[0].match(/^([+-]?\d+(?:\.\d+)?)$/);
            if (m0) {
              const v = parseFloat(m0[1]);
              if (Number.isFinite(v)) val = v;
              if (count === 0 && tokens.length === 2) {
                const m1 = tokens[1].match(/^(\d{1,3}(?:,\d{3})+|\d+)$/);
                if (m1) {
                  const c = parseInt(m1[1].replace(/,/g, ""), 10);
                  if (Number.isFinite(c) && c >= 0) count = c;
                }
              }
            }
          }
        }
      }
    } catch (_) {}
    return { val, count };
  }

  function isCloudflareDocument(doc, rawHtml) {
    try {
      if (
        doc &&
        doc.querySelector &&
        doc.querySelector(
          "#challenge-running, #challenge-stage, #challenge-form, #cf-wrapper, #turnstile-wrapper"
        )
      ) {
        return true;
      }
      const title = ((doc && doc.title) || "").toLowerCase();
      if (
        title.includes("just a moment") ||
        title.includes("attention required") ||
        title.includes("checking your browser") ||
        title.includes("请稍候")
      ) {
        return true;
      }
      if (rawHtml && rawHtml.includes("/cdn-cgi/challenge-platform") && !doc.querySelector("table")) {
        return true;
      }
    } catch (_) {}
    return false;
  }

  function parseCardStatsDoc(doc, sourceUrl) {
    if (!doc) return null;
    const urlObj = new URL(sourceUrl, location.origin);
    const deckId = urlObj.searchParams.get("deck_id") || null;
    let archetype = urlObj.searchParams.get("archetype") || null;
    const fmtRaw = parseInt(urlObj.searchParams.get("format") || "2", 10);
    const format = fmtRaw === 1 ? 1 : 2;
    const coinParam = (urlObj.searchParams.get("player_has_coin") || "").toLowerCase();
    const coinMode = coinParam === "no" ? "first" : coinParam === "yes" ? "coin" : "all";
    const oppClass = (urlObj.searchParams.get("opponent_class") || "ALL").toUpperCase();
    const rankBracket = (urlObj.searchParams.get("rank") || "diamond_to_legend").toLowerCase();

    // Auto-discover archetype name from the page's archetype link if deck_id page
    if (!archetype) {
      const archLink = doc.querySelector("a[href*='/card-stats?'][href*='archetype=']");
      if (archLink) {
        try {
          const au = new URL(archLink.getAttribute("href") || "", location.origin);
          const aVal = au.searchParams.get("archetype");
          if (aVal) archetype = aVal.trim();
        } catch (_) {}
      }
    }

    const tables = Array.from(doc.querySelectorAll("table"));
    let targetTable = null;
    let mullIdx = 1;
    let drawnIdx = 2;
    let notDrawnIdx = 3;
    let keptIdx = 4;

    for (const tbl of tables) {
      const ths = Array.from(tbl.querySelectorAll("thead th, tr:first-child th"));
      if (ths.length < 2) continue;
      const lowerHeaders = ths.map((th) =>
        getOriginalInnerText(th).toLowerCase().replace(/\s+/g, " ").trim()
      );
      const mIdx = lowerHeaders.findIndex((h) => h.includes("mulligan"));
      if (mIdx >= 0 || tbl.querySelector("a[href*='/card/']")) {
        targetTable = tbl;
        if (mIdx >= 0) mullIdx = mIdx;
        const dIdx = lowerHeaders.findIndex((h) => h.includes("drawn") && !h.includes("not"));
        if (dIdx >= 0) drawnIdx = dIdx;
        const ndIdx = lowerHeaders.findIndex((h) => h.includes("not") && h.includes("drawn"));
        if (ndIdx >= 0) notDrawnIdx = ndIdx;
        const kIdx = lowerHeaders.findIndex((h) => h.includes("kept"));
        if (kIdx >= 0) keptIdx = kIdx;
        break;
      }
    }

    if (!targetTable) return null;

    const cards = [];
    const seenDbf = new Set();
    const rows = Array.from(targetTable.querySelectorAll("tbody tr, tr"));
    for (const tr of rows) {
      if (tr.closest("thead")) continue;
      const tds = Array.from(tr.querySelectorAll("td"));
      if (tds.length < 2) continue;

      let dbf = 0;
      const cardLink = tr.querySelector("a[href*='/card/']");
      if (cardLink) {
        const hm = (cardLink.getAttribute("href") || "").match(/\/card\/(\d+)/);
        if (hm) dbf = parseInt(hm[1], 10);
      }
      if (!dbf) {
        const cardNode = tr.querySelector("[class*='card-']");
        if (cardNode && typeof cardNode.className === "string") {
          const cm = cardNode.className.match(/\bcard-(\d+)\b/);
          if (cm) dbf = parseInt(cm[1], 10);
        }
      }
      if (!dbf || seenDbf.has(dbf)) continue;
      seenDbf.add(dbf);

      const mull = parseCardStatsMetricCell(tds[mullIdx]);
      const drawn = parseCardStatsMetricCell(tds[drawnIdx]);
      const notDrawn = parseCardStatsMetricCell(tds[notDrawnIdx]);
      const kept = parseCardStatsMetricCell(tds[keptIdx]);

      cards.push({
        d: dbf,
        m: mull.val,
        ms: mull.count,
        r: drawn.val,
        rs: drawn.count,
        n: notDrawn.val,
        ns: notDrawn.count,
        k: kept.val,
        ks: kept.count,
      });
    }

    return {
      u: urlObj.toString(),
      did: deckId,
      arch: archetype,
      fmt: format,
      rk: rankBracket,
      cm: coinMode,
      opp: oppClass,
      cards,
    };
  }

  let lastCardStatsKey = "";
  function emitMulliganPayload(payload, reqId) {
    try {
      const body = Object.assign({}, payload, reqId ? { reqId } : {});
      const encoded = utf8ToBase64Url(JSON.stringify(body));
      window.location.href = "hearthlens-action://mulligan-snapshot?d=" + encoded;
    } catch (_) {}
  }

  function extractAndEmitCardStats(force) {
    if (isCloudflareChallenge() || !document.body || !isCardStatsPage()) return;
    const parsed = parseCardStatsDoc(document, location.href);
    if (!parsed || parsed.cards.length === 0) return;
    const digest = computeSnapshotDigest(parsed.u, parsed.cards);
    if (!force && digest === lastCardStatsKey) return;
    lastCardStatsKey = digest;
    emitMulliganPayload(parsed, null);
  }

  async function fetchCardStatsInSession(reqId, targetUrl) {
    try {
      const urlObj = new URL(targetUrl, location.origin);
      const resp = await fetch(urlObj.toString(), {
        method: "GET",
        credentials: "include",
        headers: { Accept: "text/html,application/xhtml+xml" },
      });
      const text = await resp.text();
      const parser = new DOMParser();
      const doc = parser.parseFromString(text, "text/html");
      if (!resp.ok || isCloudflareDocument(doc, text)) {
        const isCf = resp.status === 403 || resp.status === 503 || isCloudflareDocument(doc, text);
        window.location.href =
          "hearthlens-action://mulligan-error?reqId=" +
          encodeURIComponent(reqId) +
          "&cf=" +
          (isCf ? "1" : "0") +
          "&msg=" +
          encodeURIComponent(isCf ? "需要先在环境卡组页完成 Cloudflare 验证" : "HTTP " + resp.status);
        return;
      }
      const parsed = parseCardStatsDoc(doc, urlObj.toString());
      if (!parsed || parsed.cards.length === 0) {
        window.location.href =
          "hearthlens-action://mulligan-error?reqId=" +
          encodeURIComponent(reqId) +
          "&cf=0&msg=" +
          encodeURIComponent("该筛选条件下暂无单卡留牌样本数据");
        return;
      }
      emitMulliganPayload(parsed, reqId);
    } catch (err) {
      window.location.href =
        "hearthlens-action://mulligan-error?reqId=" +
        encodeURIComponent(reqId) +
        "&cf=0&msg=" +
        encodeURIComponent(String(err || "fetch failed"));
    }
  }

  function isMetaTierPage() {
    const p = (location.pathname || "").toLowerCase();
    return /^\/meta(\/|$)/.test(p);
  }

  function resolveDecksUrl(root) {
    if (!root) return null;
    try {
      const candidates = [];
      if (root.tagName === "A" && root.getAttribute("href")) {
        candidates.push(root);
      }
      if (root.querySelectorAll) {
        root.querySelectorAll("a[href*='/decks']").forEach((a) => candidates.push(a));
      }
      for (const a of candidates) {
        const href = a.getAttribute("href") || "";
        if (!href || href.startsWith("#") || href.startsWith("javascript:")) continue;
        const resolved = new URL(href, location.origin);
        if (resolved.pathname.toLowerCase().startsWith("/decks")) {
          return resolved.toString();
        }
      }
    } catch (_) {}
    return null;
  }

  function notifyCfState(active) {
    if (lastCfState === active) return;
    lastCfState = active;
    try {
      window.location.href = `hearthlens-action://cf-state?active=${active ? "1" : "0"}`;
    } catch (_) {}
  }

  function utf8ToBase64Url(str) {
    const bytes = new TextEncoder().encode(str);
    let bin = "";
    for (let i = 0; i < bytes.length; i++) {
      bin += String.fromCharCode(bytes[i]);
    }
    return btoa(bin).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
  }

  function getOriginalInnerText(el) {
    if (!el) return "";
    let out = "";
    try {
      const ownerDoc = el.ownerDocument || document;
      const walker = ownerDoc.createTreeWalker(el, NodeFilter.SHOW_TEXT);
      let node;
      while ((node = walker.nextNode())) {
        if (node.parentElement && node.parentElement.closest(".hearthlens-no-translate")) continue;
        const txt = originalTexts.has(node) ? originalTexts.get(node) : node.nodeValue;
        if (txt) out += " " + txt;
      }
    } catch (_) {
      out = el.textContent || "";
    }
    return out.replace(/\s+/g, " ").trim();
  }

  function findSingleDeckContainer(startEl, code) {
    let cur = startEl;
    let best = startEl.parentElement || startEl;
    for (let depth = 0; depth < 7 && cur && cur.parentElement && cur.parentElement !== document.body; depth++) {
      const parent = cur.parentElement;
      const links = parent.querySelectorAll(
        "a[href*='/deck/'], a[href*='deck_code='], [data-clipboard-text], [data-deck-code], [data-code]"
      );
      const distinct = new Set();
      links.forEach((node) => {
        const raw =
          node.getAttribute("href") ||
          node.getAttribute("data-clipboard-text") ||
          node.getAttribute("data-deck-code") ||
          node.getAttribute("data-code") ||
          "";
        const c = extractDeckCodeFromString(raw);
        if (c) distinct.add(c);
      });
      if (distinct.size > 1) {
        break;
      }
      if (distinct.size === 1 && distinct.has(code)) {
        best = parent;
      }
      cur = parent;
    }
    return best;
  }

  function parseStatsFromContainer(container) {
    const rawText = getOriginalInnerText(container);

    // Winrate: e.g. "56.4%" or "56%" (plausible 20%..95%)
    let winrate = null;
    const wrMatches = rawText.matchAll(/\b(\d{2}(?:\.\d+)?)\s*%/g);
    for (const m of wrMatches) {
      const v = parseFloat(m[1]);
      if (v >= 20 && v <= 95) {
        winrate = v;
        break;
      }
    }

    // Games count: "1,234 games", "1.5k games", "Games: 420", or "(1,234)" near winrate
    let games = null;
    let gm =
      rawText.match(/\b([\d,]+)\s*(?:games?|matches?)\b/i) ||
      rawText.match(/(?:games?|sample)\s*[:：]?\s*([\d,]+)/i);
    if (gm) {
      const parsed = parseInt(gm[1].replace(/,/g, ""), 10);
      if (Number.isFinite(parsed) && parsed > 0) games = parsed;
    } else if ((gm = rawText.match(/\b(\d+(?:\.\d+)?)\s*k\s*(?:games?)\b/i))) {
      games = Math.round(parseFloat(gm[1]) * 1000);
    } else if ((gm = rawText.match(/\d{2}(?:\.\d+)?\s*%\s*\(\s*([\d,]+)\s*\)/))) {
      const parsed = parseInt(gm[1].replace(/,/g, ""), 10);
      if (Number.isFinite(parsed) && parsed > 0) games = parsed;
    }

    // Avg turns: e.g. "7.4 turns" or "Turns 7.4"
    let turns = null;
    const tm =
      rawText.match(/\b(\d+(?:\.\d+)?)\s*turns?\b/i) ||
      rawText.match(/turns?\s*[:：]?\s*(\d+(?:\.\d+)?)/i);
    if (tm) {
      const tv = parseFloat(tm[1]);
      if (tv >= 1 && tv <= 40) turns = tv;
    }

    // Dust: e.g. "6,400 dust"
    let dust = null;
    const dm = rawText.match(/\b([\d,]{3,6})\s*dust\b/i);
    if (dm) {
      const dv = parseInt(dm[1].replace(/,/g, ""), 10);
      if (dv >= 0 && dv <= 60000) dust = dv;
    }

    // Raw English archetype / deck title
    let rawName = "";
    const selectors = [
      "h1",
      "h2",
      "h3",
      "h4",
      "[class*='deck-name']",
      "[class*='archetype']",
      "[class*='title']",
      "a[href*='/archetype']",
      "a[href*='/deck/']",
    ];
    for (const sel of selectors) {
      const el = container.querySelector(sel);
      if (!el || el.closest(".hearthlens-no-translate")) continue;
      const txt = getOriginalInnerText(el);
      if (
        txt &&
        txt.length >= 2 &&
        txt.length <= 56 &&
        !DECK_CODE_RE.test(txt) &&
        !/^[\d.,%\s()]+$/.test(txt) &&
        !/^(copy|view|details|deck)$/i.test(txt)
      ) {
        rawName = txt;
        break;
      }
    }

    return { rawName, winrate, games, turns, dust };
  }

  function extractDeckMetaFromContainer(container, primaryHref) {
    let deckUrl = null;
    let numericDeckId = extractNumericDeckId(primaryHref);
    let archetype = extractArchetypeFromHref(primaryHref);

    if (primaryHref && primaryHref.includes("/deck/")) {
      try {
        deckUrl = new URL(primaryHref, location.origin).toString();
      } catch (_) {}
    }

    // Scan ALL links inside the container so `/deck/AAE...` never shadows `/card-stats?deck_id=...`
    // or `/decks?player_deck_archetype[]=...`.
    const links = container && container.querySelectorAll ? container.querySelectorAll("a[href]") : [];
    for (const a of links) {
      const aHref = a.getAttribute("href") || "";
      if (!aHref) continue;
      if (!numericDeckId) {
        const did = extractNumericDeckId(aHref);
        if (did) numericDeckId = did;
      }
      if (!archetype) {
        const arch = extractArchetypeFromHref(aHref);
        if (arch) archetype = arch;
      }
      if (!deckUrl && aHref.includes("/deck/")) {
        try {
          deckUrl = new URL(aHref, location.origin).toString();
        } catch (_) {}
      }
    }

    if (!numericDeckId && container && container.querySelectorAll) {
      const idNodes = container.querySelectorAll(
        "[data-deck-id], [phx-value-deck-id], [phx-value-deck_id], [data-id]"
      );
      for (const node of idNodes) {
        for (const attr of ["data-deck-id", "phx-value-deck-id", "phx-value-deck_id", "data-id"]) {
          const val = (node.getAttribute(attr) || "").trim();
          if (/^\d{4,12}$/.test(val)) {
            numericDeckId = val;
            break;
          }
        }
        if (numericDeckId) break;
      }
    }

    return { deckUrl, numericDeckId, archetype };
  }

  function extractDecksFromDoc(doc, pageUrl) {
    const byCode = new Map();
    if (!doc || !doc.body) return [];

    const candidates = doc.querySelectorAll(
      "a[href*='/deck/'], a[href*='deck_code='], [data-clipboard-text], [data-deck-code], [data-code], [phx-value-code], [phx-value-deck]"
    );

    candidates.forEach((el) => {
      if (byCode.size >= 40) return;
      const href = el.getAttribute("href") || "";
      const raw =
        href ||
        el.getAttribute("data-clipboard-text") ||
        el.getAttribute("data-deck-code") ||
        el.getAttribute("data-code") ||
        el.getAttribute("phx-value-code") ||
        el.getAttribute("phx-value-deck") ||
        "";
      const code = extractDeckCodeFromString(raw);
      if (!code || byCode.has(code)) return;

      const container = findSingleDeckContainer(el, code);
      const stats = parseStatsFromContainer(container);
      const meta = extractDeckMetaFromContainer(container, href);

      byCode.set(code, {
        c: code,
        n: stats.rawName || meta.archetype || "",
        a: meta.archetype || null,
        w: stats.winrate,
        g: stats.games,
        t: stats.turns,
        d: stats.dust,
        u: meta.deckUrl,
        id: meta.numericDeckId || null,
      });
    });

    // Also handle single-deck detail page
    const pageCode = extractDeckCodeFromString(pageUrl || "");
    if (pageCode && !byCode.has(pageCode)) {
      const stats = parseStatsFromContainer(doc.body);
      const meta = extractDeckMetaFromContainer(doc.body, pageUrl || "");
      byCode.set(pageCode, {
        c: pageCode,
        n: stats.rawName || meta.archetype || "",
        a: meta.archetype || null,
        w: stats.winrate,
        g: stats.games,
        t: stats.turns,
        d: stats.dust,
        u: pageUrl || null,
        id: meta.numericDeckId || extractNumericDeckId(pageUrl || ""),
      });
    }

    return Array.from(byCode.values());
  }

  function extractAndEmitSnapshot(force) {
    if (isCloudflareChallenge() || !document.body) return;

    const items = extractDecksFromDoc(document, location.href);
    if (items.length === 0 && !force) return;

    // C6: Full business-field content digest so middle-row winrate/games changes are never skipped
    const digest = computeSnapshotDigest(location.href, items);
    if (!force && digest === lastSnapshotKey) return;
    lastSnapshotKey = digest;

    emitChunkedPayload("snapshot", location.href, items, digest);
  }

  async function resolveDeckInSession(reqId, deckCode, format, heroClass) {
    const emitErr = (cf, msg) => {
      try {
        window.location.href =
          "hearthlens-action://deck-resolve-error?reqId=" +
          encodeURIComponent(reqId) +
          "&cf=" +
          (cf ? "1" : "0") +
          "&msg=" +
          encodeURIComponent(msg);
      } catch (_) {}
    };

    try {
      const parser = new DOMParser();

      // Step 1: Try resolving the exact deck code directly via HSGuru `/deck/<code_or_id>`
      if (deckCode) {
        const directUrl =
          location.origin +
          "/deck/" +
          encodeURIComponent(deckCode) +
          "?format=" +
          (format === 1 ? "1" : "2");
        const resp = await fetch(directUrl, {
          method: "GET",
          credentials: "include",
          redirect: "follow",
          headers: { Accept: "text/html,application/xhtml+xml" },
        });
        const html = await resp.text();
        const doc = parser.parseFromString(html, "text/html");
        if (resp.status === 403 || resp.status === 503 || isCloudflareDocument(doc, html)) {
          emitErr(true, "需要先在「环境卡组」页面完成 Cloudflare 验证");
          return;
        }
        if (resp.ok) {
          const meta = extractDeckMetaFromContainer(doc.body, resp.url || directUrl);
          const did = meta.numericDeckId || extractNumericDeckId(resp.url || "");
          const arch = meta.archetype || extractArchetypeFromHref(resp.url || "");
          if (did || arch) {
            const payload = utf8ToBase64Url(
              JSON.stringify({ reqId, u: resp.url || directUrl, did: did || null, arch: arch || null, items: [] })
            );
            window.location.href = "hearthlens-action://deck-resolved?d=" + payload;
            return;
          }
        }
      }

      // Step 2: Fallback for tweaked decks — fetch the class's HSGuru `/decks` page for overlap matching
      const listParams = new URLSearchParams();
      listParams.set("format", format === 1 ? "1" : "2");
      if (heroClass && heroClass !== "NEUTRAL") {
        listParams.set("player_class", heroClass.toUpperCase());
      }
      const listUrl = location.origin + "/decks?" + listParams.toString();
      const listResp = await fetch(listUrl, {
        method: "GET",
        credentials: "include",
        headers: { Accept: "text/html,application/xhtml+xml" },
      });
      const listHtml = await listResp.text();
      const listDoc = parser.parseFromString(listHtml, "text/html");
      if (
        !listResp.ok ||
        listResp.status === 403 ||
        listResp.status === 503 ||
        isCloudflareDocument(listDoc, listHtml)
      ) {
        const isCf =
          listResp.status === 403 ||
          listResp.status === 503 ||
          isCloudflareDocument(listDoc, listHtml);
        emitErr(isCf, isCf ? "需要先在「环境卡组」页面完成 Cloudflare 验证" : "HTTP " + listResp.status);
        return;
      }

      const items = extractDecksFromDoc(listDoc, listResp.url || listUrl).slice(0, 25);
      const payload = utf8ToBase64Url(
        JSON.stringify({ reqId, u: listResp.url || listUrl, did: null, arch: null, items })
      );
      window.location.href = "hearthlens-action://deck-resolved?d=" + payload;
    } catch (err) {
      emitErr(false, String(err || "deck resolve failed"));
    }
  }

  let chunkEmitTimers = [];
  function computeSnapshotDigest(url, items) {
    const canonical = JSON.stringify({ u: url, items });
    let h1 = 0x811c9dc5;
    let h2 = 0x9e3779b9;
    for (let i = 0; i < canonical.length; i++) {
      const ch = canonical.charCodeAt(i);
      h1 ^= ch;
      h1 = Math.imul(h1, 0x01000193);
      h2 ^= ch + (i & 255);
      h2 = Math.imul(h2, 0x85ebca6b);
    }
    return (
      items.length +
      ":" +
      (h1 >>> 0).toString(16) +
      "_" +
      (h2 >>> 0).toString(16)
    );
  }

  function emitChunkedPayload(actionName, url, items, digest) {
    try {
      chunkEmitTimers.forEach((t) => clearTimeout(t));
      chunkEmitTimers = [];

      const MAX_B64_LEN = 24000;
      const single = utf8ToBase64Url(JSON.stringify({ u: url, cid: digest, idx: 0, tot: 1, items }));
      if (single.length <= MAX_B64_LEN || items.length <= 1) {
        window.location.href = "hearthlens-action://" + actionName + "?d=" + single;
        return;
      }

      // Split into safe chunks under WebView2 URL length limit without silently dropping tail items
      const chunks = [];
      let cur = [];
      for (let i = 0; i < items.length; i++) {
        cur.push(items[i]);
        const probe = utf8ToBase64Url(
          JSON.stringify({ u: url, cid: digest, idx: chunks.length, tot: 99, items: cur })
        );
        if (probe.length > MAX_B64_LEN && cur.length > 1) {
          cur.pop();
          chunks.push(cur);
          cur = [items[i]];
        }
      }
      if (cur.length > 0) chunks.push(cur);

      const tot = chunks.length;
      chunks.forEach((chunk, idx) => {
        const send = () => {
          try {
            const enc = utf8ToBase64Url(
              JSON.stringify({ u: url, cid: digest, idx, tot, items: chunk })
            );
            window.location.href = "hearthlens-action://" + actionName + "?d=" + enc;
          } catch (_) {}
        };
        if (idx === 0) {
          send();
        } else {
          chunkEmitTimers.push(setTimeout(send, idx * 35));
        }
      });
    } catch (_) {}
  }

  // ---- /meta Archetype Tier List Extractor ----
  const CLASS_HINTS = [
    ["death knight", "DEATHKNIGHT"],
    ["deathknight", "DEATHKNIGHT"],
    ["death_knight", "DEATHKNIGHT"],
    ["death-knight", "DEATHKNIGHT"],
    ["demon hunter", "DEMONHUNTER"],
    ["demonhunter", "DEMONHUNTER"],
    ["demon_hunter", "DEMONHUNTER"],
    ["demon-hunter", "DEMONHUNTER"],
    ["warrior", "WARRIOR"],
    ["shaman", "SHAMAN"],
    ["rogue", "ROGUE"],
    ["paladin", "PALADIN"],
    ["hunter", "HUNTER"],
    ["druid", "DRUID"],
    ["warlock", "WARLOCK"],
    ["mage", "MAGE"],
    ["priest", "PRIEST"],
  ];

  function detectClassHint(el) {
    if (!el) return null;
    try {
      const parts = [];
      if (typeof el.className === "string") parts.push(el.className);
      if (el.getAttribute) {
        parts.push(el.getAttribute("data-class") || "");
        parts.push(el.getAttribute("aria-label") || "");
        parts.push(el.getAttribute("title") || "");
        parts.push(el.getAttribute("href") || "");
      }
      const imgs = el.querySelectorAll ? el.querySelectorAll("img, svg, [class]") : [];
      const limit = Math.min(imgs.length, 16);
      for (let i = 0; i < limit; i++) {
        const node = imgs[i];
        if (node.getAttribute) {
          parts.push(node.getAttribute("alt") || "");
          parts.push(node.getAttribute("src") || "");
          parts.push(node.getAttribute("title") || "");
          parts.push(node.getAttribute("data-class") || "");
        }
        if (typeof node.className === "string") {
          parts.push(node.className);
        }
      }
      const blob = parts.join(" ").toLowerCase();
      for (const [needle, code] of CLASS_HINTS) {
        if (blob.includes(needle)) return code;
      }
    } catch (_) {}
    return null;
  }

  function parseTierBadge(text) {
    if (!text) return null;
    const m = text.match(/\b(?:tier\s*([1-4])|T([1-4]))\b/i);
    if (m) return "T" + (m[1] || m[2]);
    return null;
  }

  function detectTierFromContext(el) {
    if (!el) return null;
    let cur = el;
    for (let depth = 0; depth < 6 && cur && cur !== document.body; depth++) {
      // Check previous siblings at this level for a Tier heading
      let prev = cur.previousElementSibling;
      let steps = 0;
      while (prev && steps < 6) {
        const txt = getOriginalInnerText(prev);
        if (txt && txt.length <= 80) {
          const t = parseTierBadge(txt);
          if (t) return t;
        }
        const heading = prev.querySelector && prev.querySelector("h1, h2, h3, h4, [class*='tier']");
        if (heading) {
          const t = parseTierBadge(getOriginalInnerText(heading));
          if (t) return t;
        }
        prev = prev.previousElementSibling;
        steps++;
      }
      // Check own container's heading
      if (depth > 0 && cur.querySelector) {
        const directHeading = cur.querySelector(":scope > h1, :scope > h2, :scope > h3, :scope > h4, :scope > [class*='tier']");
        if (directHeading && !directHeading.contains(el)) {
          const t = parseTierBadge(getOriginalInnerText(directHeading));
          if (t) return t;
        }
      }
      cur = cur.parentElement;
    }
    return null;
  }

  function parseCompactInt(str) {
    if (!str) return null;
    const s = str.trim();
    const km = s.match(/(\d+(?:\.\d+)?)\s*([km])\b/i);
    if (km) {
      const mul = km[2].toLowerCase() === "m" ? 1000000 : 1000;
      const v = Math.round(parseFloat(km[1]) * mul);
      return Number.isFinite(v) && v > 0 ? v : null;
    }
    const nm = s.match(/\b(\d{1,3}(?:,\d{3})+|\d{2,7})\b/);
    if (nm) {
      const v = parseInt(nm[1].replace(/,/g, ""), 10);
      return Number.isFinite(v) && v > 0 ? v : null;
    }
    return null;
  }

  function parsePercentVal(str) {
    if (!str) return null;
    const m = str.match(/(\d+(?:\.\d+)?)\s*%/);
    if (m) {
      const v = parseFloat(m[1]);
      return Number.isFinite(v) ? v : null;
    }
    return null;
  }

  const GENERIC_NAV_NAMES = new Set([
    "decks",
    "meta",
    "archetypes",
    "archetype",
    "cards",
    "matchups",
    "standard",
    "wild",
    "twist",
    "arena",
    "all",
    "all classes",
    "home",
    "about",
    "login",
    "sign in",
    "register",
    "premium",
    "view",
    "details",
    "copy",
    "more",
    "show more",
    "load more",
    "leaderboard",
    "streams",
    "battlegrounds",
    "live",
  ]);

  function cleanArchetypeName(raw) {
    if (!raw) return "";
    let s = raw.replace(/\s+/g, " ").trim();
    // Strip leading rank numbers like "#1 " or "1. "
    s = s.replace(/^#?\d+[.)]?\s+/, "").trim();
    // Strip trailing winrate/games badges accidentally concatenated inside link text
    s = s.replace(/\s+\d+(?:\.\d+)?\s*%.*$/, "").trim();
    s = s.replace(/\s*\([\d.,%\s+kKmM]+\)\s*$/, "").trim();
    return s;
  }

  function isValidArchetypeName(name) {
    if (!name || name.length < 2 || name.length > 52) return false;
    if (DECK_CODE_RE.test(name)) return false;
    if (/^[\d.,:%+\-/\s()]+$/.test(name)) return false;
    if (GENERIC_NAV_NAMES.has(name.toLowerCase())) return false;
    if (/^(tier\s*\d|t[1-4]|rank|format|period|last\s+\d)/i.test(name)) return false;
    return true;
  }

  function parseWinrateAndPopFromText(rawText) {
    let winrate = null;
    let popularity = null;
    let games = null;

    // Labeled matches first
    const wrLabel =
      rawText.match(/(?:win\s*rate|winrate|\bwr\b)\s*[:：]?\s*(\d{2}(?:\.\d+)?)\s*%/i) ||
      rawText.match(/(\d{2}(?:\.\d+)?)\s*%\s*(?:win\s*rate|winrate|\bwr\b)/i);
    if (wrLabel) {
      const v = parseFloat(wrLabel[1]);
      if (v >= 15 && v <= 90) winrate = v;
    }

    const popLabel =
      rawText.match(/(?:popularity|play\s*rate|meta\s*share|share|freq(?:uency)?)\s*[:：]?\s*(\d+(?:\.\d+)?)\s*%/i) ||
      rawText.match(/(\d+(?:\.\d+)?)\s*%\s*(?:popularity|play\s*rate|of\s*meta|meta|share)/i);
    if (popLabel) {
      const v = parseFloat(popLabel[1]);
      if (v > 0 && v <= 100) popularity = v;
    }

    // Collect all percentage values in order
    const pcts = [];
    for (const m of rawText.matchAll(/(\d+(?:\.\d+)?)\s*%/g)) {
      const v = parseFloat(m[1]);
      if (Number.isFinite(v) && v >= 0 && v <= 100) pcts.push(v);
    }

    if (winrate === null && pcts.length > 0) {
      if (pcts.length >= 2) {
        const a = pcts[0];
        const b = pcts[1];
        // Usually winrate is in [30, 80] while popularity is often < 35
        if (a >= 30 && a <= 80 && (b < 30 || b === popularity)) {
          winrate = a;
          if (popularity === null && b > 0 && b <= 60) popularity = b;
        } else if (b >= 30 && b <= 80 && a < 35) {
          winrate = b;
          if (popularity === null && a > 0 && a <= 60) popularity = a;
        } else {
          const wrCand = pcts.find((v) => v >= 25 && v <= 85);
          if (wrCand !== undefined) winrate = wrCand;
          if (popularity === null) {
            const popCand = pcts.find((v) => v !== winrate && v > 0 && v <= 60);
            if (popCand !== undefined) popularity = popCand;
          }
        }
      } else if (pcts[0] >= 25 && pcts[0] <= 85) {
        winrate = pcts[0];
      }
    } else if (popularity === null && pcts.length >= 2) {
      const popCand = pcts.find((v) => v !== winrate && v > 0 && v <= 60);
      if (popCand !== undefined) popularity = popCand;
    }

    // Games count
    let gm =
      rawText.match(/\b([\d,]+)\s*(?:games?|matches?)\b/i) ||
      rawText.match(/(?:games?|sample)\s*[:：]?\s*([\d,]+)/i);
    if (gm) {
      const v = parseInt(gm[1].replace(/,/g, ""), 10);
      if (Number.isFinite(v) && v > 0) games = v;
    } else if ((gm = rawText.match(/\b(\d+(?:\.\d+)?)\s*([km])\s*(?:games?|matches?)\b/i))) {
      games = Math.round(parseFloat(gm[1]) * (gm[2].toLowerCase() === "m" ? 1000000 : 1000));
    } else if ((gm = rawText.match(/\(\s*([\d,]{2,})\s*\)/))) {
      const v = parseInt(gm[1].replace(/,/g, ""), 10);
      if (Number.isFinite(v) && v >= 10) games = v;
    }

    return { winrate, popularity, games };
  }

  function extractAndEmitMetaTiers(force) {
    if (isCloudflareChallenge() || !document.body || !isMetaTierPage()) return;

    const byName = new Map();

    function addEntry(entry) {
      if (byName.size >= 60) return;
      const name = cleanArchetypeName(entry.n);
      if (!isValidArchetypeName(name)) return;
      const key = name.toLowerCase();
      const prev = byName.get(key);
      if (prev) {
        // Merge missing fields if duplicate row/card appears
        if (prev.w == null && entry.w != null) prev.w = entry.w;
        if (prev.p == null && entry.p != null) prev.p = entry.p;
        if (prev.g == null && entry.g != null) prev.g = entry.g;
        if (!prev.t && entry.t) prev.t = entry.t;
        if (!prev.c && entry.c) prev.c = entry.c;
        if (!prev.u && entry.u) prev.u = entry.u;
        return;
      }
      byName.set(key, {
        n: name,
        t: entry.t || null,
        w: entry.w != null ? entry.w : null,
        p: entry.p != null ? entry.p : null,
        g: entry.g != null ? entry.g : null,
        c: entry.c || null,
        u: entry.u || null,
      });
    }

    // Strategy 1: Structured HTML Tables (HSGuru /meta main tier table)
    const tables = document.querySelectorAll("table");
    tables.forEach((table) => {
      if (table.closest("header, nav, footer")) return;
      const headerCells = Array.from(table.querySelectorAll("thead th, tr:first-child th"));
      let nameIdx = -1;
      let tierIdx = -1;
      let wrIdx = -1;
      let popIdx = -1;
      let gamesIdx = -1;

      headerCells.forEach((th, idx) => {
        const txt = getOriginalInnerText(th).toLowerCase();
        if (nameIdx < 0 && /(archetype|deck|name|class)/.test(txt)) nameIdx = idx;
        else if (tierIdx < 0 && /\btier\b/.test(txt)) tierIdx = idx;
        else if (wrIdx < 0 && /(win\s*rate|winrate|\bwr\b)/.test(txt)) wrIdx = idx;
        else if (popIdx < 0 && /(pop|share|play\s*rate|freq|meta\s*%)/.test(txt)) popIdx = idx;
        else if (gamesIdx < 0 && /(games|matches|sample|count|total)/.test(txt)) gamesIdx = idx;
      });

      let currentTableTier = detectTierFromContext(table);
      const rows = Array.from(table.querySelectorAll("tbody tr, tr"));
      rows.forEach((tr) => {
        if (tr.closest("thead")) return;
        const cells = Array.from(tr.querySelectorAll("td, th"));
        if (cells.length === 0) return;
        // Skip pure header row
        if (cells.every((c) => c.tagName === "TH")) {
          const tBadge = parseTierBadge(getOriginalInnerText(tr));
          if (tBadge) currentTableTier = tBadge;
          return;
        }
        // Single-cell Tier separator row
        if (cells.length === 1) {
          const tBadge = parseTierBadge(getOriginalInnerText(cells[0]));
          if (tBadge) currentTableTier = tBadge;
          return;
        }

        const link =
          tr.querySelector("a[href*='/decks'], a[href*='archetype='], a[href*='/archetype'], a[href*='/deck']") ||
          (nameIdx >= 0 && cells[nameIdx] ? cells[nameIdx].querySelector("a") : null);

        let rawName = "";
        if (link) {
          rawName = cleanArchetypeName(getOriginalInnerText(link));
        }
        if (!isValidArchetypeName(rawName) && nameIdx >= 0 && cells[nameIdx]) {
          rawName = cleanArchetypeName(getOriginalInnerText(cells[nameIdx]));
        }
        if (!isValidArchetypeName(rawName)) {
          // Try first cell with non-numeric alphabetic text
          for (const cell of cells) {
            const cand = cleanArchetypeName(getOriginalInnerText(cell));
            if (isValidArchetypeName(cand)) {
              rawName = cand;
              break;
            }
          }
        }
        if (!isValidArchetypeName(rawName)) return;

        let tier =
          (tierIdx >= 0 && cells[tierIdx] ? parseTierBadge(getOriginalInnerText(cells[tierIdx])) : null) ||
          parseTierBadge(getOriginalInnerText(tr)) ||
          currentTableTier ||
          detectTierFromContext(tr);

        let winrate = wrIdx >= 0 && cells[wrIdx] ? parsePercentVal(getOriginalInnerText(cells[wrIdx])) : null;
        let popularity = popIdx >= 0 && cells[popIdx] ? parsePercentVal(getOriginalInnerText(cells[popIdx])) : null;
        let games = gamesIdx >= 0 && cells[gamesIdx] ? parseCompactInt(getOriginalInnerText(cells[gamesIdx])) : null;

        // Fill any missing stats heuristically from full row text
        if (winrate === null || popularity === null || games === null) {
          const rowText = getOriginalInnerText(tr);
          const fallback = parseWinrateAndPopFromText(rowText);
          if (winrate === null) winrate = fallback.winrate;
          if (popularity === null) popularity = fallback.popularity;
          if (games === null) games = fallback.games;
          // Also inspect numeric-only cells for games if still null
          if (games === null) {
            for (let i = 0; i < cells.length; i++) {
              if (i === nameIdx || i === tierIdx || i === wrIdx || i === popIdx) continue;
              const ct = getOriginalInnerText(cells[i]);
              if (!ct.includes("%") && /^\s*[\d,.]+[kKmM]?\s*$/.test(ct)) {
                const parsed = parseCompactInt(ct);
                if (parsed && parsed >= 20) {
                  games = parsed;
                  break;
                }
              }
            }
          }
        }

        if (winrate === null && popularity === null && games === null) return;

        const archetypeUrl = resolveDecksUrl(tr) || resolveDecksUrl(link);

        addEntry({
          n: rawName,
          t: tier,
          w: winrate,
          p: popularity,
          g: games,
          c: detectClassHint(tr) || detectClassHint(link),
          u: archetypeUrl,
        });
      });
    });

    // Strategy 2: Card / Grid / Div-based Tier Lists (fallback if table layout isn't used)
    if (byName.size < 3) {
      const links = document.querySelectorAll(
        "a[href*='archetype='], a[href*='/archetype'], a[href*='/decks?']"
      );
      links.forEach((a) => {
        if (byName.size >= 60) return;
        if (a.closest("header, nav, footer, .hearthlens-no-translate")) return;
        const href = a.getAttribute("href") || "";
        let rawName = cleanArchetypeName(getOriginalInnerText(a));
        if (!isValidArchetypeName(rawName)) {
          // Try extracting archetype name from query string ?archetype=...
          try {
            const parsedUrl = new URL(href, location.origin);
            const qArch = parsedUrl.searchParams.get("archetype") || parsedUrl.searchParams.get("archetypes");
            if (qArch) rawName = cleanArchetypeName(qArch);
          } catch (_) {}
        }
        if (!isValidArchetypeName(rawName)) return;

        // Walk up to find the single archetype card/row container
        let container = a.parentElement || a;
        let cur = a;
        for (let depth = 0; depth < 5 && cur && cur.parentElement && cur.parentElement !== document.body; depth++) {
          const parent = cur.parentElement;
          const siblingLinks = parent.querySelectorAll(
            "a[href*='archetype='], a[href*='/archetype'], a[href*='/decks?']"
          );
          const distinctHrefs = new Set();
          siblingLinks.forEach((l) => {
            const h = l.getAttribute("href");
            if (h) distinctHrefs.add(h);
          });
          if (distinctHrefs.size > 1) break;
          container = parent;
          cur = parent;
        }

        const rawText = getOriginalInnerText(container);
        const stats = parseWinrateAndPopFromText(rawText);
        if (stats.winrate === null && stats.popularity === null && stats.games === null) return;

        const archetypeUrl = resolveDecksUrl(a) || resolveDecksUrl(container);

        addEntry({
          n: rawName,
          t: parseTierBadge(rawText) || detectTierFromContext(container),
          w: stats.winrate,
          p: stats.popularity,
          g: stats.games,
          c: detectClassHint(container) || detectClassHint(a),
          u: archetypeUrl,
        });
      });
    }

    const items = Array.from(byName.values());
    if (items.length === 0 && !force) return;

    const digest = computeSnapshotDigest(location.href, items);
    if (!force && digest === lastMetaTierKey) return;
    lastMetaTierKey = digest;

    emitChunkedPayload("meta-snapshot", location.href, items, digest);
  }

  // ==================== 5. Orchestrator & Observer ====================
  let rafScheduled = false;
  let debounceTimer = null;
  let extractTimer = null;

  function scheduleExtract(force) {
    if (extractTimer) clearTimeout(extractTimer);
    extractTimer = setTimeout(() => {
      extractTimer = null;
      if (isCardStatsPage()) {
        extractAndEmitCardStats(Boolean(force));
      } else if (isMetaTierPage()) {
        extractAndEmitMetaTiers(Boolean(force));
      } else {
        extractAndEmitSnapshot(Boolean(force));
      }
    }, force ? 50 : 280);
  }

  function runEnhancements() {
    applyStyleFlag();
    if (isCloudflareChallenge()) {
      notifyCfState(true);
      return;
    }
    notifyCfState(false);
    if (cfg.translateZh) {
      applyTranslations(document.body);
    }
    scheduleExtract(false);
  }

  function scheduleRun() {
    if (debounceTimer) clearTimeout(debounceTimer);
    debounceTimer = setTimeout(() => {
      debounceTimer = null;
      if (rafScheduled) return;
      rafScheduled = true;
      requestAnimationFrame(() => {
        rafScheduled = false;
        runEnhancements();
      });
    }, 60);
  }

  function startObserver() {
    // Two boot scripts can both be waiting for DOMContentLoaded. Reuse the
    // first observer and its original-text map when the second one fires.
    if (window.__HEARTHLENS_META__) {
      window.__HEARTHLENS_META__.setConfig(INITIAL_CFG);
      return;
    }
    // On a Cloudflare challenge page, notify host passively (to surface the WebView for user verification)
    // and exit completely with ZERO DOM/CSS/global footprint.
    if (isCloudflareChallenge()) {
      notifyCfState(true);
      return;
    }
    notifyCfState(false);
    acceptConfig(cachedConfig());
    persistConfig();
    window.__HEARTHLENS_META_LOADED__ = true;
    window.__HEARTHLENS_META__ = {
      setConfig(next) {
        if (isCloudflareChallenge() || !acceptConfig(next)) return;
        persistConfig();
        applyStyleFlag();
        if (cfg.translateZh) {
          applyTranslations(document.body);
        } else {
          restoreOriginalText();
        }
      },
      setCardDict(dict) {
        if (dict && typeof dict === "object") {
          rawCardDict = dict;
          rebuildCardIndex(rawCardDict);
          if (cfg.translateZh && !isCloudflareChallenge()) {
            applyTranslations(document.body);
          }
        }
      },
      extractNow() {
        scheduleExtract(true);
      },
      fetchCardStats(reqId, targetUrl) {
        fetchCardStatsInSession(reqId, targetUrl);
      },
      resolveDeck(reqId, deckCode, format, heroClass) {
        resolveDeckInSession(reqId, deckCode, format, heroClass);
      },
    };

    window.addEventListener("pageshow", (event) => {
      if (event.persisted) window.__HEARTHLENS_META__.setConfig(cachedConfig());
    });
    runEnhancements();
    if (!document.documentElement) return;
    const styleGuard = new MutationObserver(() => {
      if (!isCloudflareChallenge() &&
          document.documentElement.classList.contains("hearthlens-enhanced") !== cfg.enhancedStyle) {
        applyStyleFlag();
      }
    });
    styleGuard.observe(document.documentElement, { attributes: true, attributeFilter: ["class"] });
    const observer = new MutationObserver(() => {
      if (isCloudflareChallenge()) {
        document.documentElement.classList.remove("hearthlens-enhanced");
        notifyCfState(true);
        observer.disconnect();
        styleGuard.disconnect();
        return;
      }
      scheduleRun();
    });
    observer.observe(document.documentElement, {
      childList: true,
      subtree: true,
    });
  }

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", startObserver, { once: true });
  } else {
    startObserver();
  }
})();
