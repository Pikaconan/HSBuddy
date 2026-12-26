//! Authoritative catalog of every mechanic counter emitted by HearthLens.
//!
//! This is the Single Source of Truth used by settings normalization and the
//! counter-management modal. New counters must be added here as well — the
//! unit tests below scan all counter-construction modules and fail if any
//! `MechanicCounter` id is missing from the catalog (or vice versa).
use once_cell::sync::Lazy;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CounterDefinition {
    pub id: String,
    pub label: String,
    pub category: String,
    pub category_label: String,
    pub description: String,
}

pub const CATEGORY_GENERIC: &str = "generic";
pub const CATEGORY_LABEL_GENERIC: &str = "通用机制";
pub const CATEGORY_LEGACY: &str = "legacy";
pub const CATEGORY_LABEL_LEGACY: &str = "经典 / 上古之神";
pub const CATEGORY_DEATHKNIGHT: &str = "deathknight";
pub const CATEGORY_LABEL_DEATHKNIGHT: &str = "死亡骑士";
pub const CATEGORY_FABLED: &str = "fabled";
pub const CATEGORY_LABEL_FABLED: &str = "奇闻与光环";
pub const CATEGORY_RAPTOR: &str = "raptor";
pub const CATEGORY_LABEL_RAPTOR: &str = "2025 迅猛龙年";
pub const CATEGORY_SCARAB: &str = "scarab";
pub const CATEGORY_LABEL_SCARAB: &str = "2026 圣甲虫年";

fn def(
    id: &str,
    label: &str,
    category: &str,
    category_label: &str,
    description: &str,
) -> CounterDefinition {
    CounterDefinition {
        id: id.to_string(),
        label: label.to_string(),
        category: category.to_string(),
        category_label: category_label.to_string(),
        description: description.to_string(),
    }
}

/// The single authoritative directory of all 41 mechanic counters.
pub static COUNTER_CATALOG: Lazy<Vec<CounterDefinition>> = Lazy::new(|| {
    vec![
        // ---- 通用机制 (14) ----
        def(
            "friendly_dead_minions",
            "友方阵亡",
            CATEGORY_GENERIC,
            CATEGORY_LABEL_GENERIC,
            "本局友方随从死亡数量（艾森娜 20 个门槛与星涌术伤害加成）"
        ),
        def(
            "friendly_dead_minions_turn",
            "本回合阵亡",
            CATEGORY_GENERIC,
            CATEGORY_LABEL_GENERIC,
            "本回合友方随从死亡数量（巢穴女王沙卡尔 5 个门槛等本回合条件）"
        ),
        def(
            "dead_minions_turn",
            "本回合总阵亡",
            CATEGORY_GENERIC,
            CATEGORY_LABEL_GENERIC,
            "本回合敌我双方阵亡随从总数（愤怒残魂每只减 1 费）"
        ),
        def(
            "cards_played_turn",
            "本回合用牌",
            CATEGORY_GENERIC,
            CATEGORY_LABEL_GENERIC,
            "本回合已使用卡牌数量（永燃火凤减费 / 迪菲亚跟风狗连击成长）"
        ),
        def(
            "spells_played_turn",
            "本回合法术",
            CATEGORY_GENERIC,
            CATEGORY_LABEL_GENERIC,
            "本回合已施放法术数量与派系（紫罗兰条令 / 火焰 / 神圣暗影进度）"
        ),
        def(
            "overload_this_game",
            "过载水晶",
            CATEGORY_GENERIC,
            CATEGORY_LABEL_GENERIC,
            "本局已过载的法力水晶总数（失控龙蛙每点减 1 费）"
        ),
        def(
            "cards_discarded",
            "本局弃牌",
            CATEGORY_GENERIC,
            CATEGORY_LABEL_GENERIC,
            "本局被真实弃掉的卡牌数量（不含爆牌；地狱公爵每张 +2/+2）"
        ),
        def(
            "friendly_attacks",
            "友方攻击",
            CATEGORY_GENERIC,
            CATEGORY_LABEL_GENERIC,
            "本局友方角色累计攻击次数（随从与英雄；穆拉丁的奋战每 1 次减 1 费）"
        ),
        def(
            "hero_attacks",
            "英雄攻击",
            CATEGORY_GENERIC,
            CATEGORY_LABEL_GENERIC,
            "本局我方英雄攻击次数（污染厨房强化进度）"
        ),
        def(
            "cards_not_in_deck",
            "套外卡牌",
            CATEGORY_GENERIC,
            CATEGORY_LABEL_GENERIC,
            "本局使用非初始套牌卡牌数量（含幸运币/衍生/发现；科技恐龙每张减 1 费）"
        ),
        def(
            "treant_dead",
            "树人阵亡",
            CATEGORY_GENERIC,
            CATEGORY_LABEL_GENERIC,
            "本局友方树人阵亡数量（破碎现实预计 +X/+X 成长）"
        ),
        def(
            "fel_spells",
            "邪能法术",
            CATEGORY_GENERIC,
            CATEGORY_LABEL_GENERIC,
            "本局从手牌施放的邪能法术数量（贪婪的邪能钓鱼者每张减 1 费）"
        ),
        def(
            "hero_power_use",
            "英雄技能",
            CATEGORY_GENERIC,
            CATEGORY_LABEL_GENERIC,
            "本局使用英雄技能次数（明根捕食花每 1 次减 1 费）"
        ),
        def(
            "hero_damage_instances_turn",
            "敌方英雄受击",
            CATEGORY_GENERIC,
            CATEGORY_LABEL_GENERIC,
            "本回合敌方英雄受到伤害的次数（狡诈的郊狼每 1 次减 1 费）"
        ),
        // ---- 经典 / 上古之神 (8 = legacy 7 + nzoth 1) ----
        def(
            "cthun",
            "克苏恩",
            CATEGORY_LEGACY,
            CATEGORY_LABEL_LEGACY,
            "克苏恩：四项技能点亮进度（4/4 四倍就绪）与经典克苏恩属性成长"
        ),
        def(
            "herald",
            "兆示",
            CATEGORY_LEGACY,
            CATEGORY_LABEL_LEGACY,
            "兆示次数与灭世者死亡之翼灾变阶数（2 次 1 阶 / 4 次满阶）"
        ),
        def(
            "deathwing_discount",
            "死亡之翼",
            CATEGORY_LEGACY,
            CATEGORY_LABEL_LEGACY,
            "灭世者死亡之翼法力消耗减免进度（兆示与奥卓克希昂叠加）"
        ),
        def(
            "imbue",
            "灌注",
            CATEGORY_LEGACY,
            CATEGORY_LABEL_LEGACY,
            "本局灌注次数与英雄技能当前升级形态层数"
        ),
        def(
            "kindred",
            "延系",
            CATEGORY_LEGACY,
            CATEGORY_LABEL_LEGACY,
            "延系：上回合打出的随从类型/法术派系，用于判定本回合延系激活"
        ),
        def(
            "yshaarj_mana",
            "亚煞极",
            CATEGORY_LEGACY,
            CATEGORY_LABEL_LEGACY,
            "亚煞极：本局随从牌消耗法力累计（达 30 点触发 1 回合免疫）"
        ),
        def(
            "fatigue",
            "疲劳",
            CATEGORY_LEGACY,
            CATEGORY_LABEL_LEGACY,
            "牌库耗尽后的疲劳层数与下一次抽牌承受的疲劳伤害"
        ),
        def(
            "nzoth_dreams_end",
            "恩佐斯",
            CATEGORY_LEGACY,
            CATEGORY_LABEL_LEGACY,
            "恩佐斯，梦境之末：本局已召唤的亡语随从数量与费用减免进度"
        ),
        // ---- 死亡骑士 (3) ----
        def(
            "corpses",
            "残骸",
            CATEGORY_DEATHKNIGHT,
            CATEGORY_LABEL_DEATHKNIGHT,
            "当前可用残骸数量与本局累计消耗/获得残骸"
        ),
        def(
            "uldir_runes",
            "奥迪尔",
            CATEGORY_DEATHKNIGHT,
            CATEGORY_LABEL_DEATHKNIGHT,
            "奥迪尔隔离区鲜血/冰霜/邪恶符文的使用进度（3/3 开启）"
        ),
        def(
            "ghuun_blood_runes",
            "戈霍恩",
            CATEGORY_DEATHKNIGHT,
            CATEGORY_LABEL_DEATHKNIGHT,
            "戈霍恩已使用的鲜血符文数量（每 1 个使偷取生命 +1）"
        ),
        // ---- 奇闻与光环 (4) ----
        def(
            "rafaam_time",
            "拉法姆",
            CATEGORY_FABLED,
            CATEGORY_LABEL_FABLED,
            "时光大盗拉法姆系列：已打出的其余 9 位拉法姆组件数量（集齐后本体可斩杀）"
        ),
        def(
            "windrunner_sisters",
            "风行者",
            CATEGORY_FABLED,
            CATEGORY_LABEL_FABLED,
            "风行者三姐妹已打出状态（奥蕾莉亚/温蕾萨 0/2）与战吼预计触发次数"
        ),
        def(
            "leyline_aura",
            "魔网",
            CATEGORY_FABLED,
            CATEGORY_LABEL_FABLED,
            "魔网牌累计减费、效果强度提升与额外触发次数"
        ),
        def(
            "therazane",
            "塞拉赞恩",
            CATEGORY_FABLED,
            CATEGORY_LABEL_FABLED,
            "塞拉赞恩：7 种法术派系各自剩余的双重施放进度（无减费）"
        ),
        // ---- 2025 迅猛龙年 (5) ----
        def(
            "tyrande",
            "泰兰德",
            CATEGORY_RAPTOR,
            CATEGORY_LABEL_RAPTOR,
            "泰兰德：剩余双施放法术张数（每从手牌施放一张法术消耗 1 层，无减费）"
        ),
        def(
            "aviana_elunes_chosen",
            "艾维娜",
            CATEGORY_RAPTOR,
            CATEGORY_LABEL_RAPTOR,
            "艾维娜，艾露恩钦选者：月相演变剩余己方回合数与满月（全牌 1 费）状态"
        ),
        def(
            "ysondre",
            "伊森德雷",
            CATEGORY_RAPTOR,
            CATEGORY_LABEL_RAPTOR,
            "伊森德雷本体本局死亡次数与预计召唤的龙数量"
        ),
        def(
            "renferal_the_malignant",
            "雷弗拉尔",
            CATEGORY_RAPTOR,
            CATEGORY_LABEL_RAPTOR,
            "本局已使用雷弗拉尔次数与下一次预计困住敌方手牌张数（1+次数）"
        ),
        def(
            "dive_the_golakka_depths",
            "葛拉卡任务",
            CATEGORY_RAPTOR,
            CATEGORY_LABEL_RAPTOR,
            "潜入葛拉卡任务：已完成轮数、当前轮进度（/6）与鱼人永久增益"
        ),
        // ---- 2026 圣甲虫年 (7) ----
        def(
            "godfrey_the_betrayer",
            "高弗雷",
            CATEGORY_SCARAB,
            CATEGORY_LABEL_SCARAB,
            "背叛者高弗雷：当前暂存过量抽牌数量（手牌有空位时返手并 -1 费）与已知暂存卡牌明细"
        ),
        def(
            "silver_hand_recruit_aura",
            "白银新兵",
            CATEGORY_SCARAB,
            CATEGORY_LABEL_SCARAB,
            "白银之手新兵本局累计永久攻血增益与当前基础身材"
        ),
        def(
            "animal_companion_aura",
            "动物伙伴",
            CATEGORY_SCARAB,
            CATEGORY_LABEL_SCARAB,
            "动物伙伴光环：额外召唤的伙伴数量与召唤野兽费用加成"
        ),
        def(
            "bashana",
            "巴珊娜",
            CATEGORY_SCARAB,
            CATEGORY_LABEL_SCARAB,
            "巴珊娜：3 张树人关联自然法术的剩余可施放法力池与已确认消耗"
        ),
        def(
            "spellweavers_brilliance",
            "织法者",
            CATEGORY_SCARAB,
            CATEGORY_LABEL_SCARAB,
            "织法者的光辉：本回合法术伤害总点数与减费进度（每点伤害 -1 费，不计法术张数）"
        ),
        def(
            "aqir_goliath",
            "亚基巨怪",
            CATEGORY_SCARAB,
            CATEGORY_LABEL_SCARAB,
            "亚基巨怪：本回合已使用连击牌数量与减费进度（每张连击牌 -2 费）"
        ),
        def(
            "jade_guardians",
            "青玉守卫",
            CATEGORY_SCARAB,
            CATEGORY_LABEL_SCARAB,
            "青玉守卫：本局以 2 费打出的卡牌数量与两张 8 费随从减费进度（每张 -1 费）"
        ),
    ]
});

pub fn counter_definitions() -> Vec<CounterDefinition> {
    COUNTER_CATALOG.clone()
}

pub fn is_known_counter(id: &str) -> bool {
    COUNTER_CATALOG.iter().any(|def| def.id == id)
}

/// Normalize `disabled_counters`: trim, drop empty/unknown ids, and de-duplicate
/// while preserving the original order.
pub fn normalize_disabled_counters(ids: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for raw in ids {
        let id = raw.trim();
        if id.is_empty() || !is_known_counter(id) || out.iter().any(|x| x == id) {
            continue;
        }
        out.push(id.to_string());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn catalog_ids_are_unique_and_fields_are_non_empty() {
        let mut seen = HashSet::new();
        for def in COUNTER_CATALOG.iter() {
            assert!(seen.insert(def.id.as_str()), "duplicate catalog id: {}", def.id);
            assert!(!def.id.trim().is_empty());
            assert!(!def.label.trim().is_empty(), "empty label for {}", def.id);
            assert!(!def.category.trim().is_empty(), "empty category for {}", def.id);
            assert!(!def.category_label.trim().is_empty(), "empty category label for {}", def.id);
            assert!(!def.description.trim().is_empty(), "empty description for {}", def.id);
        }
        assert_eq!(COUNTER_CATALOG.len(), 41);
    }

    #[test]
    fn catalog_descriptions_match_actual_tracking_logic() {
        let d = |id: &str| {
            COUNTER_CATALOG
                .iter()
                .find(|x| x.id == id)
                .unwrap_or_else(|| panic!("missing {id}"))
                .description
                .clone()
        };
        // Aqir Goliath tracks combo cards played this turn (not two-cost cards).
        let aqir = d("aqir_goliath");
        assert!(aqir.contains("连击牌") && aqir.contains("-2 费"));
        assert!(!aqir.contains("两费"));
        // Jade Guardians tracks 2-cost cards played this game (not treant deaths).
        let jade = d("jade_guardians");
        assert!(jade.contains("2 费") && jade.contains("8 费"));
        assert!(!jade.contains("树人"));
        assert!(d("therazane").contains("双重施放") && d("therazane").contains("无减费"));
        assert!(d("tyrande").contains("双施放") && d("tyrande").contains("无减费"));
        let sw = d("spellweavers_brilliance");
        assert!(sw.contains("法术伤害") && sw.contains("不计法术张数"));
        let nzoth = d("nzoth_dreams_end");
        assert!(nzoth.contains("亡语随从") && nzoth.contains("减免"));
        let ysondre = d("ysondre");
        assert!(ysondre.contains("本体") && ysondre.contains("龙"));
        let discarded = d("cards_discarded");
        assert!(discarded.contains("不含爆牌"));
        let godfrey = d("godfrey_the_betrayer");
        assert!(godfrey.contains("暂存过量抽牌") && godfrey.contains("-1 费") && godfrey.contains("明细"));
        let bashana = d("bashana");
        assert!(bashana.contains("自然法术") && bashana.contains("法力池"));
        let herald = d("herald");
        assert!(herald.contains("兆示") && herald.contains("死亡之翼"));
        let windrunner = d("windrunner_sisters");
        assert!(windrunner.contains("战吼") && windrunner.contains("触发"));
        let leyline = d("leyline_aura");
        assert!(leyline.contains("减费") && leyline.contains("强度") && leyline.contains("额外触发"));
    }

    #[test]
    fn catalog_covers_every_mechanic_counter_literal_in_source() {
        // Every module that constructs MechanicCounter values.
        let sources: &[(&str, &str)] = &[
            ("legacy.rs", include_str!("legacy.rs")),
            ("nzoth.rs", include_str!("nzoth.rs")),
            ("deathknight.rs", include_str!("deathknight.rs")),
            ("generic.rs", include_str!("generic.rs")),
            ("fabled.rs", include_str!("fabled.rs")),
            ("raptor.rs", include_str!("raptor.rs")),
            ("scarab.rs", include_str!("scarab.rs")),
            ("mod.rs", include_str!("mod.rs")),
        ];
        static LITERAL: once_cell::sync::Lazy<regex::Regex> = once_cell::sync::Lazy::new(|| {
            regex::Regex::new(
                r#"MechanicCounter\s*\{\s*id:\s*"([^"]+)"(?:\.to_string\(\))?\s*,\s*label:\s*"([^"]+)"(?:\.to_string\(\))?"#,
            )
            .unwrap()
        });
        let mut source_pairs: Vec<(String, String)> = Vec::new();
        for (file, src) in sources {
            let literal_count = src.matches("MechanicCounter {").count();
            let matches: Vec<_> = LITERAL.captures_iter(src).collect();
            assert_eq!(
                literal_count,
                matches.len(),
                "{file}: every MechanicCounter literal must start with id/label so it can be audited"
            );
            for caps in matches {
                source_pairs.push((caps[1].to_string(), caps[2].to_string()));
            }
        }
        // game_state (and any other module) must not construct counters directly.
        let game_state = include_str!("../game_state.rs");
        assert_eq!(
            game_state.matches("MechanicCounter {").count(),
            0,
            "MechanicCounter literals outside counters/ must also be added to the catalog audit"
        );

        assert!(!source_pairs.is_empty());
        let catalog_ids: HashSet<&str> = COUNTER_CATALOG.iter().map(|d| d.id.as_str()).collect();
        let source_ids: HashSet<&str> = source_pairs.iter().map(|(id, _)| id.as_str()).collect();
        let missing: Vec<_> = source_ids.difference(&catalog_ids).collect();
        assert!(missing.is_empty(), "counter ids missing from COUNTER_CATALOG: {missing:?}");
        let dangling: Vec<_> = catalog_ids.difference(&source_ids).collect();
        assert!(
            dangling.is_empty(),
            "COUNTER_CATALOG contains ids not produced by any module: {dangling:?}"
        );
        for (id, label) in &source_pairs {
            let def = COUNTER_CATALOG
                .iter()
                .find(|d| d.id == *id)
                .unwrap_or_else(|| panic!("missing catalog entry for {id}"));
            assert_eq!(&def.label, label, "catalog label differs from runtime label for {id}");
        }
        // Sanity: static audit found all 41 unique ids.
        assert_eq!(source_ids.len(), 41);
    }

    #[test]
    fn build_mechanic_counters_only_emits_catalog_ids() {
        use crate::card_db::CardDb;
        use crate::counters::{build_mechanic_counters, CounterContext, PlayerMechanicState};
        let db = CardDb::new("target/test_counter_catalog".into(), "zhCN");
        let mut state = PlayerMechanicState::default();
        state.friendly_dead_minions = 2;
        state.friendly_dead_minions_turn = 1;
        state.dead_minions_turn = 1;
        state.cards_played_turn = 2;
        state.spells_played_turn = 1;
        state.overload_this_game = 3;
        state.cards_discarded = 1;
        state.friendly_attacks = 1;
        state.hero_attacks = 1;
        state.cards_not_in_deck = 1;
        state.treant_dead = 1;
        state.fel_spells_cast_game = 1;
        state.hero_power_use_count = 1;
        state.enemy_hero_damage_instances_turn = 1;
        state.corpses_tag = 2;
        state.rafaam_played.insert("TIME_005".into());
        for key in [
            "cards_played_turn",
            "spells_played_turn",
            "overload",
            "discard",
            "friendly_attacks",
            "hero_attacks",
            "not_in_deck",
            "treant_dead",
            "fel_spells",
            "hero_power_use",
            "hero_damage_instances",
        ] {
            state.seen_categories.insert(key.to_string());
        }
        let ctx = CounterContext {
            is_local_player: true,
            in_game: true,
            turn: 5,
            deck_remaining: 20,
            fatigue: 0,
            active_deck: None,
            has_yshaarj_in_live_deck: false,
            player_class: "MAGE",
            live_cards: &[],
        };
        let counters = build_mechanic_counters(&state, &ctx, &db);
        assert!(!counters.is_empty());
        for counter in counters {
            assert!(
                is_known_counter(&counter.id),
                "runtime counter id {} is missing from COUNTER_CATALOG",
                counter.id
            );
        }
    }

    #[test]
    fn normalize_disabled_counters_trims_dedups_and_drops_unknown() {
        let raw = vec![
            " cthun ".to_string(),
            "unknown_id".to_string(),
            "".to_string(),
            "cthun".to_string(),
            "corpses".to_string(),
            "   ".to_string(),
            "corpses".to_string(),
        ];
        assert_eq!(normalize_disabled_counters(&raw), vec!["cthun", "corpses"]);
        assert!(normalize_disabled_counters(&[]).is_empty());
    }
}
