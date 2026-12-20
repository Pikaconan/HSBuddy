use crate::card_db::{is_standard_set, CardDb, STANDARD_SETS};
use crate::models::{CardInfo, DiscoverPoolPreview};
use crate::{discover_pool, related_cards};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

const EXCLUDED_SETS: &[&str] = &[
    "HERO_SKINS",
    "VANILLA",
    "CORE_HIDDEN",
    "BATTLEGROUNDS",
    "LETTUCE",
    "MERCENARIES_DEV",
    "MISSIONS",
    "TUTORIAL",
    "TB",
    "CREDITS",
    "PLACEHOLDER_202204",
    "TAVERNS_OF_TIME",
    "CHEAT",
    "DEBUG_SP",
    "SLUSH",
    "BLANK",
    "INVALID",
    "TEST_TEMPORARY",
    "PROLOGUE",
];

const WILD_SET_ORDER: &[&str] = &[
    "SPACE",
    "ISLAND_VACATION",
    "WHIZBANGS_WORKSHOP",
    "WILD_WEST",
    "TITANS",
    "BATTLE_OF_THE_BANDS",
    "WONDERS",
    "RETURN_OF_THE_LICH_KING",
    "PATH_OF_ARTHAS",
    "REVENDRETH",
    "THE_SUNKEN_CITY",
    "ALTERAC_VALLEY",
    "STORMWIND",
    "THE_BARRENS",
    "DARKMOON_FAIRE",
    "SCHOLOMANCE",
    "DEMON_HUNTER_INITIATE",
    "BLACK_TEMPLE",
    "YEAR_OF_THE_DRAGON",
    "DRAGONS",
    "ULDUM",
    "DALARAN",
    "TROLL",
    "BOOMSDAY",
    "GILNEAS",
    "LOOTAPALOOZA",
    "ICECROWN",
    "UNGORO",
    "GANGS",
    "KARA",
    "OG",
    "LOE",
    "TGT",
    "BRM",
    "GVG",
    "NAXX",
    "EXPERT1",
    "LEGACY",
];

const CURATED_MECHANICS: &[(&str, &str)] = &[
    ("BATTLECRY", "战吼"),
    ("DEATHRATTLE", "亡语"),
    ("TAUNT", "嘲讽"),
    ("DISCOVER", "发现"),
    ("DIVINE_SHIELD", "圣盾"),
    ("RUSH", "突袭"),
    ("CHARGE", "冲锋"),
    ("LIFESTEAL", "吸血"),
    ("POISONOUS", "剧毒"),
    ("WINDFURY", "风怒"),
    ("STEALTH", "潜行"),
    ("REBORN", "复生"),
    ("SECRET", "奥秘"),
    ("CHOOSE_ONE", "抉择"),
    ("COMBO", "连击"),
    ("OVERLOAD", "过载"),
    ("OUTCAST", "流放"),
    ("ELUSIVE", "扰魔"),
    ("SPELLPOWER", "法术伤害"),
    ("FREEZE", "冻结"),
    ("SILENCE", "沉默"),
    ("TRADEABLE", "可交易"),
    ("FORGE", "锻造"),
    ("MINIATURIZE", "微缩"),
    ("GIGANTIFY", "扩大"),
    ("TOURIST", "游客"),
    ("STARSHIP", "星舰"),
    ("STARSHIP_PIECE", "星舰组件"),
    ("DARK_GIFT", "黑暗之赐"),
    ("IMBUE", "灌注"),
    ("KINDRED", "延系"),
    ("HERALD", "兆示"),
    ("FINALE", "压轴"),
    ("OVERHEAL", "过量治疗"),
    ("TITAN", "泰坦"),
    ("EXCAVATE", "发掘"),
    ("QUICKDRAW", "快枪"),
    ("COLOSSAL", "巨型"),
    ("DREDGE", "探底"),
    ("INFUSE", "注能"),
    ("MANATHIRST", "法力渴求"),
    ("START_OF_GAME_KEYWORD", "对战开始时"),
    ("QUEST", "任务"),
    ("QUESTLINE", "任务线"),
    ("SIDEQUEST", "支线任务"),
    ("MAGNETIC", "磁力"),
    ("ECHO", "回响"),
    ("TWINSPELL", "双生法术"),
    ("CORRUPT", "腐蚀"),
    ("FRENZY", "暴怒"),
    ("HONORABLE_KILL", "荣誉消灭"),
    ("DORMANT", "休眠"),
    ("AURA", "光环"),
    ("IMMUNE", "免疫"),
    ("CASTS_WHEN_DRAWN", "抽到时施放"),
    ("OVERKILL", "超杀"),
    ("ADAPT", "进化"),
    ("INSPIRE", "激励"),
    ("RECRUIT", "招募"),
];

pub fn set_label_zh(code: &str) -> String {
    let norm = code.trim().to_uppercase();
    let zh = match norm.as_str() {
        "CORE" => "核心系列",
        "EVENT" => "活动系列",
        "WHIZBANGS_WORKSHOP" => "威兹班的工坊",
        "ISLAND_VACATION" => "胜地历险记",
        "SPACE" => "深暗领域",
        "EMERALD_DREAM" => "漫游翡翠梦境",
        "THE_LOST_CITY" => "安戈洛龟途",
        "TIME_TRAVEL" => "穿越时间流",
        "CATACLYSM" | "CATA" => "大地的裂变",
        "ESCAPEFROM_VIOLET_HOLD" => "逃离紫罗兰监狱",
        "BE" | "BLACK_EMPIRE" => "黑暗帝国的统治",
        "WILD_WEST" => "决战荒芜之地",
        "TITANS" => "泰坦诸神",
        "BATTLE_OF_THE_BANDS" => "传奇音乐节",
        "WONDERS" => "时光之穴",
        "RETURN_OF_THE_LICH_KING" => "巫妖王的进军",
        "PATH_OF_ARTHAS" => "阿尔萨斯之路",
        "REVENDRETH" => "纳斯利亚堡的悬案",
        "THE_SUNKEN_CITY" => "探寻沉没之城",
        "ALTERAC_VALLEY" => "奥特兰克的决裂",
        "STORMWIND" => "暴风城下的集结",
        "THE_BARRENS" => "贫瘠之地的锤炼",
        "DARKMOON_FAIRE" => "疯狂的暗月马戏团",
        "SCHOLOMANCE" => "通灵学园",
        "DEMON_HUNTER_INITIATE" => "恶魔猎手新兵",
        "BLACK_TEMPLE" => "外域的灰烬",
        "YEAR_OF_THE_DRAGON" => "迦拉克隆的觉醒",
        "DRAGONS" => "巨龙降临",
        "ULDUM" => "奥丹姆奇兵",
        "DALARAN" => "暗影崛起",
        "TROLL" => "拉斯塔哈的大乱斗",
        "BOOMSDAY" => "砰砰计划",
        "GILNEAS" => "女巫森林",
        "LOOTAPALOOZA" => "狗头人与地下世界",
        "ICECROWN" => "冰封王座的骑士",
        "UNGORO" => "勇闯安戈洛",
        "GANGS" => "龙争虎斗加基森",
        "KARA" => "卡拉赞之夜",
        "OG" => "上古之神的低语",
        "LOE" => "探险者协会",
        "TGT" => "冠军的试炼",
        "BRM" => "黑石山的火焰",
        "GVG" => "地精大战侏儒",
        "NAXX" => "纳克萨玛斯的诅咒",
        "EXPERT1" => "经典扩展包",
        "LEGACY" => "怀旧系列",
        _ => return norm,
    };
    zh.to_string()
}

pub fn race_label_zh(code: &str) -> &'static str {
    match code {
        "BEAST" => "野兽",
        "MURLOC" => "鱼人",
        "MECHANICAL" | "MECH" => "机械",
        "DRAGON" => "龙",
        "DEMON" => "恶魔",
        "ELEMENTAL" => "元素",
        "PIRATE" => "海盗",
        "TOTEM" => "图腾",
        "UNDEAD" => "亡灵",
        "NAGA" => "纳迦",
        "QUILBOAR" => "野猪人",
        "DRAENEI" => "德莱尼",
        "ALL" => "全部",
        _ => "",
    }
}

pub fn spell_school_label_zh(code: &str) -> &'static str {
    match code {
        "FIRE" => "火焰",
        "FROST" => "冰霜",
        "ARCANE" => "奥术",
        "NATURE" => "自然",
        "SHADOW" => "暗影",
        "HOLY" => "神圣",
        "FEL" => "邪能",
        _ => "",
    }
}

pub fn mechanic_label_zh(code: &str) -> Option<&'static str> {
    if code == "START_OF_GAME" {
        return Some("对战开始时");
    }
    CURATED_MECHANICS
        .iter()
        .find(|&&(k, _)| k == code)
        .map(|&(_, v)| v)
}

pub fn card_type_label_zh(code: &str) -> &'static str {
    match code {
        "MINION" => "随从",
        "SPELL" => "法术",
        "WEAPON" => "武器",
        "LOCATION" => "地标",
        "HERO" => "英雄",
        "HERO_POWER" => "英雄技能",
        _ => "",
    }
}

pub fn rarity_label_zh(code: &str) -> &'static str {
    match code {
        "LEGENDARY" => "传说",
        "EPIC" => "史诗",
        "RARE" => "稀有",
        "COMMON" => "普通",
        "FREE" => "免费",
        _ => "",
    }
}

fn rarity_rank(code: &str) -> u8 {
    match code.trim().to_uppercase().as_str() {
        "FREE" => 0,
        "COMMON" => 1,
        "RARE" => 2,
        "EPIC" => 3,
        "LEGENDARY" => 4,
        _ => 0,
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CardQueryFilter {
    #[serde(default)]
    pub format: Option<String>, // "standard" (default) | "wild"
    #[serde(default)]
    pub include_uncollectible: bool,
    #[serde(default)]
    pub search: Option<String>,
    #[serde(default)]
    pub classes: Vec<String>,
    #[serde(default)]
    pub costs: Vec<i32>,
    #[serde(default)]
    pub sets: Vec<String>,
    #[serde(default)]
    pub rarities: Vec<String>,
    #[serde(default)]
    pub card_types: Vec<String>,
    #[serde(default)]
    pub races: Vec<String>,
    #[serde(default)]
    pub spell_schools: Vec<String>,
    #[serde(default)]
    pub mechanics: Vec<String>,
    #[serde(default)]
    pub runes: Vec<String>,
    #[serde(default)]
    pub attack_min: Option<i32>,
    #[serde(default)]
    pub attack_max: Option<i32>,
    #[serde(default)]
    pub health_min: Option<i32>,
    #[serde(default)]
    pub health_max: Option<i32>,
    #[serde(default)]
    pub sort_by: Option<String>, // "cost" | "attack" | "health" | "name" | "rarity"
    #[serde(default)]
    pub sort_dir: Option<String>, // "asc" | "desc"
    #[serde(default)]
    pub page: Option<usize>,
    #[serde(default)]
    pub page_size: Option<usize>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CardBrowserItem {
    #[serde(flatten)]
    pub card: CardInfo,
    pub english_name: Option<String>,
    pub is_standard: bool,
    pub set_name_zh: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CardPageResult {
    pub items: Vec<CardBrowserItem>,
    pub total: usize,
    pub page: usize,
    pub page_size: usize,
    pub total_pages: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CardSetFacet {
    pub code: String,
    pub label_zh: String,
    pub is_standard: bool,
    pub count: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CardFacetBucket {
    pub code: String,
    pub label_zh: String,
    pub count: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CardFacetOptions {
    pub total_in_scope: usize,
    pub sets: Vec<CardSetFacet>,
    pub races: Vec<CardFacetBucket>,
    pub spell_schools: Vec<CardFacetBucket>,
    pub mechanics: Vec<CardFacetBucket>,
    pub rarities: Vec<CardFacetBucket>,
    pub card_types: Vec<CardFacetBucket>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CardDetailResult {
    pub card: CardBrowserItem,
    pub related_cards: Vec<CardBrowserItem>,
    pub discover_pool: Option<DiscoverPoolPreview>,
}

fn normalize_format(raw: Option<&str>) -> bool {
    !matches!(
        raw.map(|s| s.trim().to_ascii_lowercase()).as_deref(),
        Some("wild") | Some("all")
    )
}

pub fn is_browsable_card(card: &CardInfo, standard_only: bool, include_uncollectible: bool) -> bool {
    if card.name.trim().is_empty() || card.card_id.trim().is_empty() {
        return false;
    }
    let set_norm = card.set.trim().to_uppercase();
    if set_norm.is_empty() || EXCLUDED_SETS.iter().any(|&s| s == set_norm) {
        return false;
    }

    let ctype = card.card_type.trim().to_uppercase();
    if include_uncollectible {
        if !matches!(
            ctype.as_str(),
            "MINION" | "SPELL" | "WEAPON" | "LOCATION" | "HERO" | "HERO_POWER"
        ) {
            return false;
        }
    } else {
        if !card.collectible {
            return false;
        }
        if !matches!(
            ctype.as_str(),
            "MINION" | "SPELL" | "WEAPON" | "LOCATION" | "HERO"
        ) {
            return false;
        }
    }

    // Hide starter default hero portraits (e.g. HERO_01..HERO_11) even if placed outside HERO_SKINS
    if ctype == "HERO"
        && card.card_id.starts_with("HERO_")
        && card.cost == 0
        && card.text.trim().is_empty()
    {
        return false;
    }

    if standard_only && !is_standard_set(&set_norm) {
        return false;
    }

    true
}

fn to_browser_item(card: &CardInfo, db: &CardDb) -> CardBrowserItem {
    let set_norm = card.set.trim().to_uppercase();
    CardBrowserItem {
        card: card.clone(),
        english_name: db.english_name_for_zh(&card.name).map(|s| s.to_string()),
        is_standard: is_standard_set(&set_norm),
        set_name_zh: set_label_zh(&set_norm),
    }
}

fn card_effective_health(card: &CardInfo) -> Option<i32> {
    card.health.or(card.durability)
}

fn matches_class_filter(card: &CardInfo, classes: &HashSet<String>) -> bool {
    if classes.is_empty() {
        return true;
    }
    let primary = card.card_class.trim().to_uppercase();
    if classes.contains(&primary) {
        return true;
    }
    card.classes
        .iter()
        .any(|c| classes.contains(&c.trim().to_uppercase()))
}

fn matches_cost_filter(card: &CardInfo, costs: &[i32]) -> bool {
    if costs.is_empty() {
        return true;
    }
    costs.iter().any(|&c| {
        if c >= 7 {
            card.cost >= 7
        } else {
            card.cost == c
        }
    })
}

fn matches_race_filter(card: &CardInfo, races: &HashSet<String>) -> bool {
    if races.is_empty() {
        return true;
    }
    let card_races: Vec<String> = card
        .races
        .iter()
        .map(|r| {
            let norm = r.trim().to_uppercase();
            if norm == "MECH" {
                "MECHANICAL".to_string()
            } else {
                norm
            }
        })
        .collect();
    if card_races.is_empty() {
        return false;
    }
    card_races
        .iter()
        .any(|r| races.contains(r) || r == "ALL")
}

fn matches_mechanics_filter(card: &CardInfo, req_mechanics: &[String]) -> bool {
    if req_mechanics.is_empty() {
        return true;
    }
    req_mechanics.iter().all(|req| {
        let has_direct = card
            .mechanics
            .iter()
            .chain(card.referenced_tags.iter())
            .any(|m| {
                let norm = m.trim().to_uppercase();
                norm == *req
                    || (req == "START_OF_GAME_KEYWORD" && norm == "START_OF_GAME")
                    || (req == "START_OF_GAME" && norm == "START_OF_GAME_KEYWORD")
            });
        has_direct
    })
}

fn matches_rune_filter(card: &CardInfo, runes: &[String]) -> bool {
    if runes.is_empty() {
        return true;
    }
    let Some(rc) = card.rune_cost.as_ref() else {
        return false;
    };
    runes.iter().all(|r| match r.as_str() {
        "BLOOD" => rc.blood > 0,
        "FROST" => rc.frost > 0,
        "UNHOLY" => rc.unholy > 0,
        _ => true,
    })
}

fn matches_search_tokens(card: &CardInfo, db: &CardDb, tokens: &[String]) -> bool {
    if tokens.is_empty() {
        return true;
    }
    let name_lc = card.name.to_lowercase();
    let text_lc = card.text.to_lowercase();
    let id_lc = card.card_id.to_lowercase();
    let set_norm = card.set.trim().to_uppercase();
    let set_lc = set_norm.to_lowercase();
    let set_zh_lc = set_label_zh(&set_norm).to_lowercase();
    let en_lc = db
        .english_name_for_zh(&card.name)
        .map(|s| s.to_lowercase())
        .unwrap_or_default();
    let artist_lc = card
        .artist
        .as_deref()
        .map(|s| s.to_lowercase())
        .unwrap_or_default();
    let school_lc = card
        .spell_school
        .as_deref()
        .map(|s| {
            let norm = s.trim().to_uppercase();
            format!("{} {}", norm.to_lowercase(), spell_school_label_zh(&norm))
        })
        .unwrap_or_default();
    let races_lc = if card.races.is_empty() {
        String::new()
    } else {
        card.races
            .iter()
            .map(|r| {
                let norm = r.trim().to_uppercase();
                format!("{} {}", norm.to_lowercase(), race_label_zh(&norm))
            })
            .collect::<Vec<_>>()
            .join(" ")
    };
    let mech_lc = if card.mechanics.is_empty() && card.referenced_tags.is_empty() {
        String::new()
    } else {
        card.mechanics
            .iter()
            .chain(card.referenced_tags.iter())
            .map(|m| {
                let norm = m.trim().to_uppercase();
                let zh = mechanic_label_zh(&norm).unwrap_or("");
                format!("{} {}", norm.to_lowercase(), zh)
            })
            .collect::<Vec<_>>()
            .join(" ")
    };

    tokens.iter().all(|tok| {
        name_lc.contains(tok)
            || text_lc.contains(tok)
            || en_lc.contains(tok)
            || races_lc.contains(tok)
            || school_lc.contains(tok)
            || mech_lc.contains(tok)
            || set_zh_lc.contains(tok)
            || set_lc.contains(tok)
            || artist_lc.contains(tok)
            || id_lc.contains(tok)
    })
}

fn compare_optional_stat(a: Option<i32>, b: Option<i32>, desc: bool) -> Ordering {
    match (a, b) {
        (Some(va), Some(vb)) => {
            if desc {
                vb.cmp(&va)
            } else {
                va.cmp(&vb)
            }
        }
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

pub fn query_cards(db: &CardDb, filter: &CardQueryFilter) -> CardPageResult {
    let standard_only = normalize_format(filter.format.as_deref());
    let include_uncollectible = filter.include_uncollectible;

    let classes: HashSet<String> = filter
        .classes
        .iter()
        .map(|s| s.trim().to_uppercase())
        .filter(|s| !s.is_empty())
        .collect();
    let sets: HashSet<String> = filter
        .sets
        .iter()
        .map(|s| s.trim().to_uppercase())
        .filter(|s| !s.is_empty())
        .collect();
    let rarities: HashSet<String> = filter
        .rarities
        .iter()
        .map(|s| s.trim().to_uppercase())
        .filter(|s| !s.is_empty())
        .collect();
    let card_types: HashSet<String> = filter
        .card_types
        .iter()
        .map(|s| s.trim().to_uppercase())
        .filter(|s| !s.is_empty())
        .collect();
    let races: HashSet<String> = filter
        .races
        .iter()
        .map(|s| {
            let norm = s.trim().to_uppercase();
            if norm == "MECH" {
                "MECHANICAL".to_string()
            } else {
                norm
            }
        })
        .filter(|s| !s.is_empty())
        .collect();
    let spell_schools: HashSet<String> = filter
        .spell_schools
        .iter()
        .map(|s| s.trim().to_uppercase())
        .filter(|s| !s.is_empty())
        .collect();
    let req_mechanics: Vec<String> = filter
        .mechanics
        .iter()
        .map(|s| s.trim().to_uppercase())
        .filter(|s| !s.is_empty())
        .collect();
    let runes: Vec<String> = filter
        .runes
        .iter()
        .map(|s| s.trim().to_uppercase())
        .filter(|s| !s.is_empty())
        .collect();
    let search_tokens: Vec<String> = filter
        .search
        .as_deref()
        .unwrap_or("")
        .split_whitespace()
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .collect();

    let mut matched: Vec<&CardInfo> = db
        .iter_cards()
        .filter(|card| is_browsable_card(card, standard_only, include_uncollectible))
        .filter(|card| matches_class_filter(card, &classes))
        .filter(|card| matches_cost_filter(card, &filter.costs))
        .filter(|card| sets.is_empty() || sets.contains(&card.set.trim().to_uppercase()))
        .filter(|card| rarities.is_empty() || rarities.contains(&card.rarity.trim().to_uppercase()))
        .filter(|card| {
            card_types.is_empty() || card_types.contains(&card.card_type.trim().to_uppercase())
        })
        .filter(|card| matches_race_filter(card, &races))
        .filter(|card| {
            spell_schools.is_empty()
                || card
                    .spell_school
                    .as_deref()
                    .map(|s| spell_schools.contains(&s.trim().to_uppercase()))
                    .unwrap_or(false)
        })
        .filter(|card| matches_mechanics_filter(card, &req_mechanics))
        .filter(|card| matches_rune_filter(card, &runes))
        .filter(|card| {
            if filter.attack_min.is_none() && filter.attack_max.is_none() {
                return true;
            }
            let Some(atk) = card.attack else {
                return false;
            };
            if let Some(min) = filter.attack_min {
                if atk < min {
                    return false;
                }
            }
            if let Some(max) = filter.attack_max {
                if atk > max {
                    return false;
                }
            }
            true
        })
        .filter(|card| {
            if filter.health_min.is_none() && filter.health_max.is_none() {
                return true;
            }
            let Some(hp) = card_effective_health(card) else {
                return false;
            };
            if let Some(min) = filter.health_min {
                if hp < min {
                    return false;
                }
            }
            if let Some(max) = filter.health_max {
                if hp > max {
                    return false;
                }
            }
            true
        })
        .filter(|card| matches_search_tokens(card, db, &search_tokens))
        .collect();

    let sort_by = filter
        .sort_by
        .as_deref()
        .unwrap_or("cost")
        .trim()
        .to_ascii_lowercase();
    let desc = matches!(
        filter
            .sort_dir
            .as_deref()
            .map(|s| s.trim().to_ascii_lowercase())
            .as_deref(),
        Some("desc")
    );

    matched.sort_by(|a, b| {
        let primary = match sort_by.as_str() {
            "attack" => compare_optional_stat(a.attack, b.attack, desc),
            "health" => {
                compare_optional_stat(card_effective_health(a), card_effective_health(b), desc)
            }
            "rarity" => {
                let ord = rarity_rank(&a.rarity).cmp(&rarity_rank(&b.rarity));
                if desc { ord.reverse() } else { ord }
            }
            "name" => {
                let ord = a.name.cmp(&b.name);
                if desc { ord.reverse() } else { ord }
            }
            _ => {
                let ord = a.cost.cmp(&b.cost);
                if desc { ord.reverse() } else { ord }
            }
        };
        primary
            .then_with(|| a.cost.cmp(&b.cost))
            .then_with(|| a.name.cmp(&b.name))
            .then_with(|| a.card_id.cmp(&b.card_id))
    });

    let total = matched.len();
    let page_size = filter.page_size.unwrap_or(48).clamp(1, 120);
    let total_pages = if total == 0 {
        1
    } else {
        total.div_ceil(page_size)
    };
    let page = filter.page.unwrap_or(1).max(1).min(total_pages);
    let start = (page - 1) * page_size;
    let items = matched
        .into_iter()
        .skip(start)
        .take(page_size)
        .map(|card| to_browser_item(card, db))
        .collect();

    CardPageResult {
        items,
        total,
        page,
        page_size,
        total_pages,
    }
}

pub fn get_card_facets(
    db: &CardDb,
    format: Option<&str>,
    include_uncollectible: bool,
) -> CardFacetOptions {
    let standard_only = normalize_format(format);
    let mut set_counts: HashMap<String, usize> = HashMap::new();
    let mut race_counts: HashMap<String, usize> = HashMap::new();
    let mut school_counts: HashMap<String, usize> = HashMap::new();
    let mut mech_counts: HashMap<String, usize> = HashMap::new();
    let mut rarity_counts: HashMap<String, usize> = HashMap::new();
    let mut type_counts: HashMap<String, usize> = HashMap::new();
    let mut total_in_scope = 0usize;

    for card in db
        .iter_cards()
        .filter(|c| is_browsable_card(c, standard_only, include_uncollectible))
    {
        total_in_scope += 1;
        let set_norm = card.set.trim().to_uppercase();
        *set_counts.entry(set_norm).or_insert(0) += 1;

        let rarity_norm = card.rarity.trim().to_uppercase();
        if !rarity_label_zh(&rarity_norm).is_empty() {
            *rarity_counts.entry(rarity_norm).or_insert(0) += 1;
        }

        let type_norm = card.card_type.trim().to_uppercase();
        if !card_type_label_zh(&type_norm).is_empty() {
            *type_counts.entry(type_norm).or_insert(0) += 1;
        }

        for r in &card.races {
            let mut norm = r.trim().to_uppercase();
            if norm == "MECH" {
                norm = "MECHANICAL".to_string();
            }
            if !race_label_zh(&norm).is_empty() {
                *race_counts.entry(norm).or_insert(0) += 1;
            }
        }

        if let Some(school) = card.spell_school.as_deref() {
            let norm = school.trim().to_uppercase();
            if !spell_school_label_zh(&norm).is_empty() {
                *school_counts.entry(norm).or_insert(0) += 1;
            }
        }

        let mut seen_mechs: HashSet<String> = HashSet::new();
        for m in card.mechanics.iter().chain(card.referenced_tags.iter()) {
            let mut norm = m.trim().to_uppercase();
            if norm == "START_OF_GAME" {
                norm = "START_OF_GAME_KEYWORD".to_string();
            }
            if mechanic_label_zh(&norm).is_some() && seen_mechs.insert(norm.clone()) {
                *mech_counts.entry(norm).or_insert(0) += 1;
            }
        }
    }

    let mut sets: Vec<CardSetFacet> = set_counts
        .into_iter()
        .map(|(code, count)| CardSetFacet {
            is_standard: is_standard_set(&code),
            label_zh: set_label_zh(&code),
            code,
            count,
        })
        .collect();
    sets.sort_by(|a, b| {
        b.is_standard
            .cmp(&a.is_standard)
            .then_with(|| {
                if a.is_standard {
                    let ia = STANDARD_SETS
                        .iter()
                        .position(|&s| s == a.code)
                        .unwrap_or(usize::MAX);
                    let ib = STANDARD_SETS
                        .iter()
                        .position(|&s| s == b.code)
                        .unwrap_or(usize::MAX);
                    // Put newer expansions first, CORE at top
                    if a.code == "CORE" {
                        Ordering::Less
                    } else if b.code == "CORE" {
                        Ordering::Greater
                    } else {
                        ib.cmp(&ia)
                    }
                } else {
                    let ia = WILD_SET_ORDER
                        .iter()
                        .position(|&s| s == a.code)
                        .unwrap_or(usize::MAX);
                    let ib = WILD_SET_ORDER
                        .iter()
                        .position(|&s| s == b.code)
                        .unwrap_or(usize::MAX);
                    ia.cmp(&ib)
                }
            })
            .then_with(|| b.count.cmp(&a.count))
            .then_with(|| a.code.cmp(&b.code))
    });

    let mut races: Vec<CardFacetBucket> = race_counts
        .into_iter()
        .map(|(code, count)| CardFacetBucket {
            label_zh: race_label_zh(&code).to_string(),
            code,
            count,
        })
        .collect();
    races.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.code.cmp(&b.code)));

    let mut spell_schools: Vec<CardFacetBucket> = school_counts
        .into_iter()
        .map(|(code, count)| CardFacetBucket {
            label_zh: spell_school_label_zh(&code).to_string(),
            code,
            count,
        })
        .collect();
    spell_schools.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.code.cmp(&b.code)));

    let mut mechanics: Vec<CardFacetBucket> = mech_counts
        .into_iter()
        .filter_map(|(code, count)| {
            mechanic_label_zh(&code).map(|zh| CardFacetBucket {
                code,
                label_zh: zh.to_string(),
                count,
            })
        })
        .collect();
    mechanics.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.code.cmp(&b.code)));

    let rarity_order = ["FREE", "COMMON", "RARE", "EPIC", "LEGENDARY"];
    let rarities: Vec<CardFacetBucket> = rarity_order
        .iter()
        .filter_map(|&code| {
            rarity_counts.get(code).map(|&count| CardFacetBucket {
                code: code.to_string(),
                label_zh: rarity_label_zh(code).to_string(),
                count,
            })
        })
        .collect();

    let type_order = ["MINION", "SPELL", "WEAPON", "LOCATION", "HERO", "HERO_POWER"];
    let card_types: Vec<CardFacetBucket> = type_order
        .iter()
        .filter_map(|&code| {
            type_counts.get(code).map(|&count| CardFacetBucket {
                code: code.to_string(),
                label_zh: card_type_label_zh(code).to_string(),
                count,
            })
        })
        .collect();

    CardFacetOptions {
        total_in_scope,
        sets,
        races,
        spell_schools,
        mechanics,
        rarities,
        card_types,
    }
}

pub fn get_card_detail(
    db: &CardDb,
    card_id: &str,
    game_format: Option<&str>,
) -> Result<CardDetailResult, String> {
    let card = db
        .get_by_id(card_id)
        .ok_or_else(|| format!("未找到卡牌：{}", card_id))?;
    let item = to_browser_item(card, db);

    let related_cards: Vec<CardBrowserItem> = related_cards::resolve_related_cards(card_id, db, None)
        .into_iter()
        .map(|rel| to_browser_item(&rel, db))
        .collect();

    let eff_class = if !card.card_class.trim().is_empty()
        && !card.card_class.eq_ignore_ascii_case("NEUTRAL")
    {
        card.card_class.to_uppercase()
    } else if let Some(first_cls) = card
        .classes
        .iter()
        .find(|c| !c.trim().is_empty() && !c.eq_ignore_ascii_case("NEUTRAL"))
    {
        first_cls.to_uppercase()
    } else {
        "MAGE".to_string()
    };

    let is_standard = match game_format.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
        Some("wild") | Some("all") => false,
        Some("standard") => true,
        _ => item.is_standard,
    };

    let discover_pool = discover_pool::query_discover_pool(card_id, &eff_class, is_standard, db);

    Ok(CardDetailResult {
        card: item,
        related_cards,
        discover_pool,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::RuneCost;
    use std::path::PathBuf;

    fn make_test_db() -> CardDb {
        let mut db = CardDb::new(PathBuf::from("target/test_cache_card_browser"), "zhCN");
        // Insert diverse test cards covering Standard, Wild, Core reprint, Hero Skin, Vanilla, BG, Token, Enchantment, Multi-class, DK Runes
        db.insert_card_for_test(CardInfo {
            dbf_id: 990001,
            card_id: "TEST_STD_DRAGON".into(),
            name: "测试翡翠巨龙".into(),
            cost: 8,
            card_class: "DRUID".into(),
            rarity: "LEGENDARY".into(),
            card_type: "MINION".into(),
            text: "战吼：发现一张龙牌。".into(),
            attack: Some(8),
            health: Some(8),
            set: "EMERALD_DREAM".into(),
            mechanics: vec!["BATTLECRY".into()],
            referenced_tags: vec!["DISCOVER".into()],
            races: vec!["DRAGON".into()],
            classes: vec!["DRUID".into(), "MAGE".into()],
            collectible: true,
            flavor: Some("翡翠梦境的守护者。".into()),
            artist: Some("Test Artist".into()),
            ..Default::default()
        });
        db.insert_card_for_test(CardInfo {
            dbf_id: 990002,
            card_id: "TEST_DK_RUNE".into(),
            name: "测试符文打击".into(),
            cost: 3,
            card_class: "DEATHKNIGHT".into(),
            rarity: "EPIC".into(),
            card_type: "SPELL".into(),
            text: "造成4点伤害。".into(),
            set: "EMERALD_DREAM".into(),
            spell_school: Some("FROST".into()),
            collectible: true,
            rune_cost: Some(RuneCost {
                blood: 1,
                frost: 2,
                unholy: 0,
            }),
            ..Default::default()
        });
        db.insert_card_for_test(CardInfo {
            dbf_id: 990003,
            card_id: "TEST_WILD_REPRINT".into(),
            name: "火球术".into(),
            cost: 4,
            card_class: "MAGE".into(),
            rarity: "FREE".into(),
            card_type: "SPELL".into(),
            text: "造成6点伤害。".into(),
            set: "LEGACY".into(),
            spell_school: Some("FIRE".into()),
            collectible: true,
            ..Default::default()
        });
        db.insert_card_for_test(CardInfo {
            dbf_id: 990004,
            card_id: "TEST_SKIN".into(),
            name: "限定法师皮肤".into(),
            cost: 0,
            card_class: "MAGE".into(),
            rarity: "FREE".into(),
            card_type: "HERO".into(),
            set: "HERO_SKINS".into(),
            collectible: true,
            ..Default::default()
        });
        db.insert_card_for_test(CardInfo {
            dbf_id: 990005,
            card_id: "TEST_VANILLA".into(),
            name: "怀旧经典火球".into(),
            cost: 4,
            card_class: "MAGE".into(),
            rarity: "FREE".into(),
            card_type: "SPELL".into(),
            set: "VANILLA".into(),
            collectible: true,
            ..Default::default()
        });
        db.insert_card_for_test(CardInfo {
            dbf_id: 990006,
            card_id: "TEST_BG_MINION".into(),
            name: "酒馆随从".into(),
            cost: 0,
            card_class: "NEUTRAL".into(),
            rarity: "COMMON".into(),
            card_type: "MINION".into(),
            set: "BATTLEGROUNDS".into(),
            collectible: false,
            ..Default::default()
        });
        db.insert_card_for_test(CardInfo {
            dbf_id: 990007,
            card_id: "TEST_STD_DRAGONt1".into(),
            name: "翡翠幼龙衍生物".into(),
            cost: 2,
            card_class: "DRUID".into(),
            rarity: "FREE".into(),
            card_type: "MINION".into(),
            attack: Some(2),
            health: Some(2),
            set: "EMERALD_DREAM".into(),
            races: vec!["DRAGON".into()],
            collectible: false,
            ..Default::default()
        });
        db.insert_card_for_test(CardInfo {
            dbf_id: 990008,
            card_id: "TEST_STD_DRAGONe1".into(),
            name: "内部附魔".into(),
            cost: 0,
            card_class: "DRUID".into(),
            rarity: "FREE".into(),
            card_type: "ENCHANTMENT".into(),
            set: "EMERALD_DREAM".into(),
            collectible: false,
            ..Default::default()
        });
        db
    }

    #[test]
    fn test_visibility_excludes_skins_vanilla_bg_and_enchantments() {
        let db = make_test_db();
        let wild_all = query_cards(
            &db,
            &CardQueryFilter {
                format: Some("wild".into()),
                include_uncollectible: true,
                page_size: Some(120),
                ..Default::default()
            },
        );
        let ids: Vec<&str> = wild_all.items.iter().map(|i| i.card.card_id.as_str()).collect();
        assert!(ids.contains(&"TEST_STD_DRAGON"));
        assert!(ids.contains(&"TEST_STD_DRAGONt1"));
        assert!(!ids.contains(&"TEST_SKIN"));
        assert!(!ids.contains(&"TEST_VANILLA"));
        assert!(!ids.contains(&"TEST_BG_MINION"));
        assert!(!ids.contains(&"TEST_STD_DRAGONe1"));
    }

    #[test]
    fn test_wild_keeps_reprints_without_dedup() {
        let db = make_test_db();
        let res = query_cards(
            &db,
            &CardQueryFilter {
                format: Some("wild".into()),
                search: Some("火球术".into()),
                page_size: Some(48),
                ..Default::default()
            },
        );
        let fireballs: Vec<&str> = res
            .items
            .iter()
            .filter(|i| i.card.name == "火球术")
            .map(|i| i.card.set.as_str())
            .collect();
        assert!(fireballs.contains(&"CORE"));
        assert!(fireballs.contains(&"LEGACY"));
    }

    #[test]
    fn test_multiclass_cost7plus_search_and_runes() {
        let db = make_test_db();

        // Multi-class card (DRUID + MAGE) found when filtering MAGE, cost 7+, multi-word search "龙 发现"
        let res = query_cards(
            &db,
            &CardQueryFilter {
                format: Some("standard".into()),
                classes: vec!["MAGE".into()],
                costs: vec![7],
                search: Some("龙 发现".into()),
                mechanics: vec!["DISCOVER".into()],
                attack_min: Some(7),
                health_min: Some(8),
                ..Default::default()
            },
        );
        assert_eq!(res.total, 1);
        assert_eq!(res.items[0].card.card_id, "TEST_STD_DRAGON");

        // Rune filter: BLOOD + FROST matches TEST_DK_RUNE; UNHOLY excludes it
        let dk_hit = query_cards(
            &db,
            &CardQueryFilter {
                format: Some("standard".into()),
                runes: vec!["BLOOD".into(), "FROST".into()],
                ..Default::default()
            },
        );
        assert_eq!(dk_hit.total, 1);
        assert_eq!(dk_hit.items[0].card.card_id, "TEST_DK_RUNE");

        let dk_miss = query_cards(
            &db,
            &CardQueryFilter {
                format: Some("standard".into()),
                runes: vec!["UNHOLY".into()],
                ..Default::default()
            },
        );
        assert_eq!(dk_miss.total, 0);

        // English name search ("Fireball" -> "火球术")
        let en_res = query_cards(
            &db,
            &CardQueryFilter {
                format: Some("standard".into()),
                search: Some("fireball".into()),
                ..Default::default()
            },
        );
        assert!(en_res.items.iter().any(|i| i.card.name == "火球术"));
    }

    #[test]
    fn test_facets_and_detail_resolution() {
        let db = make_test_db();
        let facets = get_card_facets(&db, Some("standard"), false);
        assert!(facets.total_in_scope > 0);
        assert!(facets.sets.iter().all(|s| s.is_standard));
        assert!(facets.sets.iter().any(|s| s.code == "EMERALD_DREAM"));

        let detail = get_card_detail(&db, "TEST_STD_DRAGON", Some("standard")).unwrap();
        assert_eq!(detail.card.card.artist.as_deref(), Some("Test Artist"));
        assert!(detail
            .related_cards
            .iter()
            .any(|c| c.card.card_id == "TEST_STD_DRAGONt1"));
    }

    #[test]
    fn test_standard_rotation_excludes_2024_sets_and_includes_2026_sets() {
        assert!(!is_standard_set("WHIZBANGS_WORKSHOP"));
        assert!(!is_standard_set("ISLAND_VACATION"));
        assert!(!is_standard_set("SPACE"));
        assert!(!is_standard_set("CORE_HIDDEN"));

        assert!(is_standard_set("CORE"));
        assert!(is_standard_set("EVENT"));
        assert!(is_standard_set("EMERALD_DREAM"));
        assert!(is_standard_set("THE_LOST_CITY"));
        assert!(is_standard_set("TIME_TRAVEL"));
        assert!(is_standard_set("CATACLYSM"));
        assert!(is_standard_set("ESCAPEFROM_VIOLET_HOLD"));
        assert!(is_standard_set("BE"));
    }
}
