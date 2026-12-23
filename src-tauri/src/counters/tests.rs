use super::*;

    use crate::models::{DeckCardEntry, RuneCost};
    use std::path::PathBuf;

    fn mock_card(
        id: &str,
        name: &str,
        cost: i32,
        card_type: &str,
        text: &str,
        mechanics: &[&str],
    ) -> CardInfo {
        CardInfo {
            dbf_id: 1,
            card_id: id.to_string(),
            name: name.to_string(),
            cost,
            card_class: "NEUTRAL".to_string(),
            rarity: "LEGENDARY".to_string(),
            card_type: card_type.to_string(),
            text: text.to_string(),
            attack: None,
            health: None,
            set: "CATACLYSM".to_string(),
            mechanics: mechanics.iter().map(|s| s.to_string()).collect(),
            collectible: true,
            spell_school: None,
            races: Vec::new(),
            classes: Vec::new(),
            referenced_tags: Vec::new(),
            ..Default::default()
        }
    }

    #[test]
    fn test_standard_cthun_herald_and_deathwing_discount_counters() {
        let db = CardDb::new(PathBuf::from("target/test_cache_cnt"), "zhCN");
        let mut st = PlayerMechanicState::default();

        // 1. Herald x2 via regular Herald cards -> reaches Tier 1
        let herald_minion = mock_card(
            "CAT_001",
            "末世特使",
            3,
            "MINION",
            "<b>战吼：</b><b>兆示</b>你的巨型随从。",
            &["BATTLECRY", "HERALD"],
        );
        st.on_card_played(10, "CAT_001", Some(&herald_minion), "MINION", Some(3), false, true);
        st.on_card_played(11, "CAT_001", Some(&herald_minion), "MINION", Some(3), false, true);
        assert_eq!(st.effective_herald_count(), 2);

        // 2. Ultraxion played with 2 prior Heralds -> discounts Deathwing by 1 + 2 = 3, and Heralds becomes 3!
        let ultraxion = mock_card(
            "CAT_099",
            "奥卓克希昂",
            6,
            "MINION",
            "<b>战吼：</b><b>兆示</b>你的巨型随从。死亡之翼的法力值消耗减少（1）点<i>（随你的兆示次数提升）</i>。",
            &["BATTLECRY", "HERALD"],
        );
        st.on_card_played(12, "CAT_099", Some(&ultraxion), "MINION", Some(6), false, true);
        assert_eq!(st.effective_herald_count(), 3);
        assert_eq!(st.effective_deathwing_discount(), 3);

        // 3. One more Herald -> reaches Max Tier (4)
        st.on_card_played(13, "CAT_001", Some(&herald_minion), "MINION", Some(3), false, true);
        assert_eq!(st.effective_herald_count(), 4);

        // 4. Direct live Deathwing COST observation (e.g. discounted further to 5 mana -> -5)
        st.on_deathwing_cost_observed(10, 5);
        assert_eq!(st.effective_deathwing_discount(), 5);

        // 5. C'Thun, Eye of the Empire: creating all 4 in SETASIDE must NOT count as triggered!
        let cthun_wrath = mock_card("RBE_101", "克苏恩的愤怒", 0, "SPELL", "造成6点伤害", &[]);
        let cthun_domain = mock_card("RBE_102", "克苏恩的领域", 0, "SPELL", "获得+2/+2", &[]);
        let cthun_glare = mock_card("RBE_103", "克苏恩的凝视", 0, "SPELL", "吸血，造成5点伤害", &[]);
        let cthun_servants = mock_card("RBE_104", "克苏恩的仆从", 0, "SPELL", "召唤两个嘲讽", &[]);

        st.on_card_observed("RBE_101", Some(&cthun_wrath));
        st.on_card_observed("RBE_102", Some(&cthun_domain));
        st.on_card_observed("RBE_103", Some(&cthun_glare));
        st.on_card_observed("RBE_104", Some(&cthun_servants));
        assert_eq!(st.cthun_ability_mask, 0);
        assert_eq!(st.cthun_trigger_count, 0);

        st.on_cthun_ability_triggered(Some(20), "RBE_101", Some(&cthun_wrath));
        st.on_cthun_ability_triggered(Some(20), "RBE_101", Some(&cthun_wrath));
        assert_eq!(st.cthun_trigger_count, 1);

        st.on_cthun_ability_triggered(Some(21), "RBE_102", Some(&cthun_domain));
        let base_ctx = CounterContext {
            is_local_player: true,
            in_game: true,
            turn: 8,
            deck_remaining: 15,
            fatigue: 0,
            active_deck: None,
            has_yshaarj_in_live_deck: false,
            player_class: "NEUTRAL",
            live_cards: &[],
        };
        let mid_counters = build_mechanic_counters(&st, &base_ctx, &db);
        let cthun_mid = mid_counters.iter().find(|c| c.id == "cthun").unwrap();
        assert_eq!(cthun_mid.value, "2/4");
        assert_eq!(cthun_mid.sub_text.as_deref(), Some("怒·域"));
        // Without Y'Shaarj in deck, yshaarj_mana counter must NOT appear!
        assert!(!mid_counters.iter().any(|c| c.id == "yshaarj_mana"));

        st.on_cthun_ability_triggered(Some(22), "RBE_103", Some(&cthun_glare));
        st.on_cthun_ability_triggered(Some(23), "RBE_104", Some(&cthun_servants));
        assert_eq!(st.cthun_trigger_count, 4);

        let counters = build_mechanic_counters(&st, &base_ctx, &db);
        let cthun = counters.iter().find(|c| c.id == "cthun").unwrap();
        assert_eq!(cthun.value, "4/4");
        assert_eq!(cthun.sub_text.as_deref(), Some("四倍就绪"));
        assert_eq!(cthun.tone, "emerald");

        let herald = counters.iter().find(|c| c.id == "herald").unwrap();
        assert_eq!(herald.value, "4次");
        assert_eq!(herald.sub_text.as_deref(), Some("满阶"));
        assert_eq!(herald.tone, "emerald");

        let dw = counters.iter().find(|c| c.id == "deathwing_discount").unwrap();
        assert_eq!(dw.value, "-5费");
        assert_eq!(dw.sub_text.as_deref(), Some("现5费"));
    }

    #[test]
    fn test_imbue_kindred_fatigue_and_yshaarj_counters() {
        let db = CardDb::new(PathBuf::from("target/test_cache_cnt"), "zhCN");
        let mut st = PlayerMechanicState::default();

        // 1. Imbue x2 + Hero Power script data level 3
        let imbue_card = mock_card(
            "EDR_010",
            "梦境灌注者",
            2,
            "MINION",
            "<b>战吼：</b><b>灌注</b>你的英雄技能。",
            &["BATTLECRY", "IMBUE"],
        );
        st.on_card_played(1, "EDR_010", Some(&imbue_card), "MINION", Some(2), false, true);
        st.on_card_played(2, "EDR_010", Some(&imbue_card), "MINION", Some(2), false, true);
        st.on_imbue_hero_power_script_data(3);
        assert_eq!(st.effective_imbue_count(), 3);

        // 2. Kindred: play a Dragon minion on turn N, rotate to turn N+1 -> Dragon active!
        let mut dragon_kindred = mock_card(
            "TLC_020",
            "延系巨龙",
            5,
            "MINION",
            "<b>延系：</b>获得+3/+3。",
            &["KINDRED"],
        );
        dragon_kindred.races = vec!["DRAGON".to_string()];
        st.on_card_played(3, "TLC_020", Some(&dragon_kindred), "MINION", Some(4), false, true); // discounted to 4 mana
        st.on_new_turn();

        // 3. Y'Shaarj mana tracking:
        //    2 + 2 + 4 = 8 mana so far; add a 22-mana total minion spend (e.g. 22 via 2x10 + 2),
        //    AND a health-paid minion (5 cost, paid_with_alt_resource = true) which MUST NOT count!
        let big_minion = mock_card("RBE_200", "泰坦巨像", 10, "MINION", "", &[]);
        st.on_card_played(4, "RBE_200", Some(&big_minion), "MINION", Some(10), false, true);
        st.on_card_played(5, "RBE_200", Some(&big_minion), "MINION", Some(10), false, true);
        st.on_card_played(6, "RBE_200", Some(&big_minion), "MINION", Some(5), true, true); // paid with Health -> 0 mana!
        assert_eq!(st.effective_yshaarj_mana(), 28);

        let fake_deck = Deck {
            id: "d1".to_string(),
            name: "测试".to_string(),
            hero_class: "WARRIOR".to_string(),
            format: 2,
            deck_code: String::new(),
            cards: vec![DeckCardEntry {
                dbf_id: 999999,
                count: 1,
                sideboard_owner: None,
            }],
            created_at: 0,
            updated_at: 0,
            hsguru_deck_id: None,
            hsguru_archetype: None,
        };

        // 4. With Y'Shaarj in live deck & empty deck (fatigue = 2 -> next draw -3)
        let ctx_with_ys = CounterContext {
            is_local_player: true,
            in_game: true,
            turn: 20,
            deck_remaining: 0,
            fatigue: 2,
            active_deck: Some(&fake_deck),
            has_yshaarj_in_live_deck: true,
            player_class: "NEUTRAL",
            live_cards: &[],
        };
        let list = build_mechanic_counters(&st, &ctx_with_ys, &db);

        let imbue = list.iter().find(|c| c.id == "imbue").unwrap();
        assert_eq!(imbue.value, "3次");

        let kindred = list.iter().find(|c| c.id == "kindred").unwrap();
        assert_eq!(kindred.value, "龙");
        assert_eq!(kindred.sub_text.as_deref(), Some("已激活"));
        assert_eq!(kindred.tone, "emerald");

        let ys = list.iter().find(|c| c.id == "yshaarj_mana").unwrap();
        assert_eq!(ys.value, "28/30");
        assert_eq!(ys.sub_text.as_deref(), Some("差2"));

        let fat = list.iter().find(|c| c.id == "fatigue").unwrap();
        assert_eq!(fat.value, "下抽-3");
        assert_eq!(fat.sub_text.as_deref(), Some("已2次"));
        assert_eq!(fat.tone, "warning");

        // Spend 2 more mana on a minion -> reaches 30/30 Immune Ready!
        st.on_card_played(7, "EDR_010", Some(&imbue_card), "MINION", Some(2), false, true);
        let list2 = build_mechanic_counters(&st, &ctx_with_ys, &db);
        let ys2 = list2.iter().find(|c| c.id == "yshaarj_mana").unwrap();
        assert_eq!(ys2.value, "30/30");
        assert_eq!(ys2.sub_text.as_deref(), Some("免疫就绪"));
        assert_eq!(ys2.tone, "emerald");

        // Opponent view must NEVER display Y'Shaarj counter even if has_yshaarj_in_live_deck were true
        let opp_ctx = CounterContext {
            is_local_player: false,
            in_game: true,
            turn: 20,
            deck_remaining: 0,
            fatigue: 3,
            active_deck: None,
            has_yshaarj_in_live_deck: false,
            player_class: "NEUTRAL",
            live_cards: &[],
        };
        let opp_list = build_mechanic_counters(&st, &opp_ctx, &db);
        assert!(!opp_list.iter().any(|c| c.id == "yshaarj_mana"));
        let opp_fat = opp_list.iter().find(|c| c.id == "fatigue").unwrap();
        assert_eq!(opp_fat.value, "下抽-4");
        assert_eq!(opp_fat.tone, "rose");
    }


    fn with_rune(mut c: CardInfo, blood: u32, frost: u32, unholy: u32) -> CardInfo {
        c.rune_cost = Some(RuneCost { blood, frost, unholy });
        c
    }

    fn with_school(mut c: CardInfo, school: &str) -> CardInfo {
        c.spell_school = Some(school.to_string());
        c
    }

    fn base_ctx<'a>(is_local: bool, live: &'a [&'a CardInfo]) -> CounterContext<'a> {
        CounterContext {
            is_local_player: is_local,
            in_game: true,
            turn: 1,
            deck_remaining: 20,
            fatigue: 0,
            active_deck: None,
            has_yshaarj_in_live_deck: false,
            player_class: "NEUTRAL",
            live_cards: live,
        }
    }

    #[test]
    fn nzoth_dreams_end_counts_deathrattle_summons_dedupe_and_cost_calibration() {
        let db = CardDb::new(PathBuf::from("target/test_cache_cnt"), "zhCN");
        let mut st = PlayerMechanicState::default();
        let mut nzoth = mock_card(
            "BE_017",
            "恩佐斯，梦境之末",
            15,
            "MINION",
            "在本局对战中，你每召唤过一个亡语随从，本牌的法力值消耗便减少（1）点。",
            &[],
        );
        nzoth.dbf_id = 128389;

        // Duplicate entry events for the same in-play entity must count once.
        st.on_minion_entered_play(10, true, true);
        st.on_minion_entered_play(10, true, true);
        assert_eq!(st.nzoth_deathrattle_summoned, 1);
        // Non-minion / non-deathrattle never count.
        st.on_minion_entered_play(11, false, true);
        st.on_minion_entered_play(12, true, false);
        assert_eq!(st.nzoth_deathrattle_summoned, 1);
        // Bounce out then replay counts again.
        st.on_entity_left_play(10);
        st.on_minion_entered_play(10, true, true);
        assert_eq!(st.nzoth_deathrattle_summoned, 2);

        // Observed COST is authoritative while the N'Zoth entity stays in HAND/DECK.
        st.on_nzoth_cost_observed_entity(99, 15, 12);
        assert_eq!(st.effective_nzoth_cost(), 12);
        for eid in 20..25 {
            st.on_minion_entered_play(eid, true, true);
        }
        assert_eq!(st.nzoth_deathrattle_summoned, 7);
        assert_eq!(st.effective_nzoth_cost(), 12);
        // Cost increase effects are reflected accurately (no monotonic max clamp).
        st.on_nzoth_cost_observed_entity(99, 15, 17);
        assert_eq!(st.effective_nzoth_cost(), 17);
        assert_eq!(st.effective_nzoth_discount(), -2);
        // Leaving HAND/DECK clears the live calibration and falls back to summon count.
        st.on_nzoth_cost_entity_left(99);
        assert_eq!(st.effective_nzoth_cost(), 8);
        assert_eq!(st.effective_nzoth_discount(), 7);

        // Local deck containing N'Zoth shows the counter.
        let mut db = db;
        db.insert_card_for_test(nzoth.clone());
        let fake_deck = Deck {
            id: "d-nzoth".to_string(),
            name: "恩佐斯".to_string(),
            hero_class: "WARLOCK".to_string(),
            format: 2,
            deck_code: String::new(),
            cards: vec![DeckCardEntry {
                dbf_id: 128389,
                count: 1,
                sideboard_owner: None,
            }],
            created_at: 0,
            updated_at: 0,
            hsguru_deck_id: None,
            hsguru_archetype: None,
        };
        let mut ctx = base_ctx(true, &[]);
        ctx.active_deck = Some(&fake_deck);
        let list = build_mechanic_counters(&st, &ctx, &db);
        let nz = list.iter().find(|c| c.id == "nzoth_dreams_end").unwrap();
        assert_eq!(nz.value, "7只");
        assert_eq!(nz.sub_text.as_deref(), Some("现8费"));
        assert!(nz.details.iter().any(|d| d.contains("原 15 费 → 预计当前 8 费")));
        assert!(nz.details.iter().any(|d| d.contains("累计减费：-7 费")));

        // Opponent without observing N'Zoth never shows the counter.
        let opp_ctx = base_ctx(false, &[]);
        let mut opp_st = PlayerMechanicState::default();
        opp_st.on_minion_entered_play(10, true, true);
        let opp_list = build_mechanic_counters(&opp_st, &opp_ctx, &db);
        assert!(!opp_list.iter().any(|c| c.id == "nzoth_dreams_end"));
        // Once opponent N'Zoth is observed, it shows.
        opp_st.on_card_observed("BE_017", Some(&nzoth));
        let opp_list2 = build_mechanic_counters(&opp_st, &opp_ctx, &db);
        assert!(opp_list2.iter().any(|c| c.id == "nzoth_dreams_end"));
    }

    #[test]
    fn deathknight_corpses_semantics_uldir_runes_and_ghuun() {
        let db = CardDb::new(PathBuf::from("target/test_cache_cnt"), "zhCN");

        // 1. Cumulative-gained CORPSES semantics: available = CORPSES - CORPSES_SPENT_THIS_GAME.
        let mut st = PlayerMechanicState::default();
        st.observe_deathknight_player_tag("CORPSES", "3");
        assert_eq!(st.corpses_available(), 3);
        assert_eq!(st.corpses_spent(), 0);
        st.observe_deathknight_player_tag("CORPSES_SPENT_THIS_GAME", "2");
        assert_eq!(st.corpses_available(), 1);
        assert_eq!(st.corpses_spent(), 2);
        st.observe_deathknight_player_tag("CORPSES", "5");
        assert_eq!(st.corpses_available(), 3);
        assert_eq!(st.corpses_gained(), 5);

        // 2. Available-direct semantics: once CORPSES decreases, use it directly.
        let mut st2 = PlayerMechanicState::default();
        st2.observe_deathknight_player_tag("CORPSES", "5");
        st2.observe_deathknight_player_tag("CORPSES", "3");
        assert!(st2.corpses_saw_decrease);
        assert_eq!(st2.corpses_available(), 3);
        assert_eq!(st2.corpses_spent(), 2);
        st2.observe_deathknight_player_tag("CORPSES_SPENT_THIS_GAME", "2");
        assert_eq!(st2.corpses_available(), 3);
        assert_eq!(st2.corpses_spent(), 2);

        // 3. Uldir Quarantine tracks per in-play location instance:
        //    - rune cards played before Uldir never light it (deck/hand display 0/3)
        //    - Uldir itself never self-unlocks (starts 0/3)
        //    - later rune cards light every in-play Uldir (multi-rune lights multiple)
        //    - a second Uldir lights the first but itself still starts at 0/3
        let mut st3 = PlayerMechanicState::default();
        let double_blood = with_rune(
            mock_card("DK_BLOOD2", "双红卡", 3, "SPELL", "", &[]),
            2,
            0,
            0,
        );
        st3.on_card_played(1, "DK_BLOOD2", Some(&double_blood), "SPELL", Some(3), false, true);
        assert_eq!(st3.uldir_runes_mask, 0);
        assert_eq!(st3.ghuun_blood_runes, 2);

        let tri_rune = with_rune(
            mock_card("BE_780", "奥迪尔隔离区", 3, "LOCATION", "直到你使用了每种符文的牌才会开启。", &[]),
            1,
            1,
            1,
        );
        st3.on_card_played(2, "BE_780", Some(&tri_rune), "LOCATION", Some(3), false, true);
        assert_eq!(st3.uldir_instance_mask(2), 0);
        assert_eq!(st3.uldir_runes_mask, 0);
        assert_eq!(st3.ghuun_blood_runes, 3);

        let frost_unholy = with_rune(
            mock_card("DK_FU", "冰邪卡", 2, "SPELL", "", &[]),
            0,
            1,
            1,
        );
        st3.on_card_played(3, "DK_FU", Some(&frost_unholy), "SPELL", Some(2), false, true);
        assert_eq!(
            st3.uldir_instance_mask(2),
            ULDIR_BIT_FROST | ULDIR_BIT_UNHOLY
        );
        assert_eq!(st3.uldir_runes_mask, ULDIR_BIT_FROST | ULDIR_BIT_UNHOLY);

        // Second Uldir lights the first to 3/3 but itself remains 0/3.
        st3.on_card_played(4, "BE_780", Some(&tri_rune), "LOCATION", Some(3), false, true);
        assert_eq!(st3.uldir_instance_mask(2), 0b111);
        assert_eq!(st3.uldir_instance_mask(4), 0);
        assert_eq!(st3.uldir_runes_mask, 0b111);
        assert_eq!(st3.ghuun_blood_runes, 4);

        let uldir = tri_rune.clone();
        let ghuun = with_rune(
            mock_card("BE_287", "戈霍恩", 8, "MINION", "战吼：偷取总计6点生命值。", &[]),
            3,
            0,
            0,
        );
        let live = vec![&uldir, &ghuun];
        let ctx = base_ctx(true, &live);
        let list = build_mechanic_counters(&st3, &ctx, &db);

        let ul = list.iter().find(|c| c.id == "uldir_runes").unwrap();
        assert_eq!(ul.value, "3/3");
        assert_eq!(ul.tone, "emerald");
        assert_eq!(ul.sub_text.as_deref(), Some("血·冰·邪"));
        assert!(ul.details.iter().any(|d| d.contains("✓ 鲜血符文")));

        let gh = list.iter().find(|c| c.id == "ghuun_blood_runes").unwrap();
        assert_eq!(gh.value, "4红");
        assert_eq!(gh.sub_text.as_deref(), Some("吸10"));
        assert!(gh.details.iter().any(|d| d.contains("6 + 4 = 10")));

        // In deck/hand before being played, Uldir always displays 0/3.
        let fresh_uldir = PlayerMechanicState::default();
        let live_uldir = vec![&uldir];
        let ul0_list = build_mechanic_counters(&fresh_uldir, &base_ctx(true, &live_uldir), &db);
        let ul0 = ul0_list.iter().find(|c| c.id == "uldir_runes").unwrap();
        assert_eq!(ul0.value, "0/3");
        assert_eq!(ul0.tone, "neutral");

        // 4. Corpses visibility: Death Knight class shows it even without cards; non-DK without cards hides it.
        let dk_ctx = CounterContext {
            player_class: "DEATHKNIGHT",
            ..base_ctx(false, &[])
        };
        let dk_list = build_mechanic_counters(&st, &dk_ctx, &db);
        let corpses = dk_list.iter().find(|c| c.id == "corpses").unwrap();
        assert_eq!(corpses.value, "3");
        assert_eq!(corpses.sub_text.as_deref(), Some("耗2"));
        let mage_ctx = CounterContext {
            player_class: "MAGE",
            ..base_ctx(false, &[])
        };
        let fresh = PlayerMechanicState::default();
        let mage_list = build_mechanic_counters(&fresh, &mage_ctx, &db);
        assert!(!mage_list.iter().any(|c| c.id == "corpses"));
        // Non-DK deaths emit CORPSES tags too; tag changes alone must NOT surface the counter.
        let mut non_dk_tag_only = PlayerMechanicState::default();
        non_dk_tag_only.observe_deathknight_player_tag("CORPSES", "4");
        let tag_only_list = build_mechanic_counters(&non_dk_tag_only, &mage_ctx, &db);
        assert!(!tag_only_list.iter().any(|c| c.id == "corpses"));
        // Observing real corpse spending (spent > 0) surfaces it even for non-DK.
        non_dk_tag_only.observe_deathknight_player_tag("CORPSES_SPENT_THIS_GAME", "1");
        let spent_list = build_mechanic_counters(&non_dk_tag_only, &mage_ctx, &db);
        assert!(spent_list.iter().any(|c| c.id == "corpses"));
        // A corpse-spending card in a non-DK deck also surfaces the counter.
        let corpse_card = mock_card("RLK_503", "扛包收尸人", 1, "MINION", "战吼：获得一份残骸。", &[]);
        let live_corpse = vec![&corpse_card];
        let card_list = build_mechanic_counters(&fresh, &base_ctx(true, &live_corpse), &db);
        assert!(card_list.iter().any(|c| c.id == "corpses"));
    }

    #[test]
    fn generic_counters_track_deaths_cards_spells_overload_discard_attacks_and_techysaurus() {
        let db = CardDb::new(PathBuf::from("target/test_cache_cnt"), "zhCN");

        // Empty state with no payoff cards must emit no generic counters.
        let empty = PlayerMechanicState::default();
        let empty_list = build_mechanic_counters(&empty, &base_ctx(true, &[]), &db);
        assert!(empty_list.is_empty());

        // 1. Friendly minion deaths + turn reset.
        let mut st = PlayerMechanicState::default();
        st.on_friendly_minion_died();
        st.on_friendly_minion_died();
        st.on_any_minion_died();
        st.on_any_minion_died();
        assert_eq!(st.friendly_dead_minions, 2);
        assert_eq!(st.friendly_dead_minions_turn, 2);
        assert_eq!(st.dead_minions_turn, 2);

        // 2. Cards played / spells played / not in deck.
        let fire_spell = with_school(
            mock_card("FIRE1", "火焰法术", 2, "SPELL", "造成2点伤害。", &[]),
            "FIRE",
        );
        let minion = mock_card("MIN1", "随从", 3, "MINION", "", &[]);
        st.on_card_played(1, "MIN1", Some(&minion), "MINION", Some(3), false, true);
        st.on_card_played(2, "FIRE1", Some(&fire_spell), "SPELL", Some(2), false, false);
        st.on_card_played(3, "FIRE1", Some(&fire_spell), "SPELL", Some(2), false, false);
        assert_eq!(st.cards_played_turn, 3);
        assert_eq!(st.spells_played_turn, 2);
        assert!(st.spell_schools_played_turn.contains("FIRE"));
        assert_eq!(st.cards_not_in_deck, 2);

        // 3. Overload fallback (no tags yet) then exact tag overwrite (no double count).
        let overload_card = mock_card(
            "OV1",
            "过载卡",
            1,
            "SPELL",
            "造成2点伤害。过载：（2）",
            &["OVERLOAD"],
        );
        st.on_card_played(4, "OV1", Some(&overload_card), "SPELL", Some(1), false, true);
        assert_eq!(st.overload_this_game, 2);
        st.on_player_tag("OVERLOAD_THIS_GAME", "2");
        assert_eq!(st.overload_this_game, 2);
        // Another overload card played after tag tracking must not double count before tag arrives.
        st.on_card_played(5, "OV1", Some(&overload_card), "SPELL", Some(1), false, true);
        assert_eq!(st.overload_this_game, 2);
        st.on_player_tag("OVERLOAD_THIS_GAME", "4");
        assert_eq!(st.overload_this_game, 4);

        // OWED-only tracking never double counts turn resets.
        let mut st_owed = PlayerMechanicState::default();
        st_owed.on_player_tag("OVERLOAD_OWED", "1");
        st_owed.on_player_tag("OVERLOAD_OWED", "0"); // turn reset / locked
        st_owed.on_player_tag("OVERLOAD_OWED", "2");
        st_owed.on_player_tag("OVERLOAD_OWED", "0");
        assert_eq!(st_owed.overload_this_game, 3);

        // 4. Discard + attacks.
        st.on_card_discarded();
        st.on_card_discarded();
        st.on_attack(false);
        st.on_attack(true);
        assert_eq!(st.cards_discarded, 2);
        assert_eq!(st.friendly_attacks, 2);
        assert_eq!(st.hero_attacks, 1);

        // 5. Turn reset clears all turn-scoped counters.
        st.reset_turn_counters();
        assert_eq!(st.friendly_dead_minions_turn, 0);
        assert_eq!(st.dead_minions_turn, 0);
        assert_eq!(st.cards_played_turn, 0);
        assert_eq!(st.spells_played_turn, 0);
        assert!(st.spell_schools_played_turn.is_empty());
        assert_eq!(st.friendly_dead_minions, 2); // game-long counters survive
        assert_eq!(st.cards_not_in_deck, 2);

        // 6. Payoff-driven display and values.
        let aessina = mock_card("EDR_430", "艾森娜", 8, "MINION", "", &[]);
        let starfall = mock_card("EDR_941", "星涌术", 3, "SPELL", "", &[]);
        let sha_kar = mock_card("BE_565", "巢穴女王沙卡尔", 5, "MINION", "", &[]);
        let remnant = mock_card("END_004", "愤怒残魂", 7, "MINION", "", &[]);
        let phoenix = mock_card("FIR_919", "永燃火凤", 4, "MINION", "", &[]);
        let violet = mock_card("JAIL_735", "紫罗兰条令", 7, "SPELL", "", &[]);
        let hornswog = mock_card("END_030", "失控龙蛙", 6, "MINION", "", &[]);
        let duke = mock_card("CATA_493", "地狱公爵", 4, "MINION", "", &[]);
        let muradin = mock_card("CATA_568", "穆拉丁的奋战", 9, "SPELL", "", &[]);
        let scullery = mock_card("JAIL_200", "污染厨房", 5, "SPELL", "", &[]);
        let techysaurus = mock_card("DINO_409", "科技恐龙", 7, "MINION", "", &[]);
        let live = vec![
            &aessina, &starfall, &sha_kar, &remnant, &phoenix, &violet, &hornswog, &duke,
            &muradin, &scullery, &techysaurus,
        ];
        let list = build_mechanic_counters(&st, &base_ctx(true, &live), &db);
        let fd = list.iter().find(|c| c.id == "friendly_dead_minions").unwrap();
        assert_eq!(fd.value, "2/20");
        assert_eq!(fd.sub_text.as_deref(), Some("差18"));
        assert!(fd.details.iter().any(|d| d.contains("星涌术当前伤害：1 + 2 = 3")));
        let fdt = list
            .iter()
            .find(|c| c.id == "friendly_dead_minions_turn")
            .unwrap();
        assert_eq!(fdt.value, "0/5");
        let dt = list.iter().find(|c| c.id == "dead_minions_turn").unwrap();
        assert_eq!(dt.value, "0只");
        assert_eq!(dt.sub_text.as_deref(), Some("现7费"));
        let cp = list.iter().find(|c| c.id == "cards_played_turn").unwrap();
        assert_eq!(cp.value, "0张");
        assert_eq!(cp.sub_text.as_deref(), Some("现4费"));
        let sp = list.iter().find(|c| c.id == "spells_played_turn").unwrap();
        assert_eq!(sp.value, "0/3");
        let ov = list.iter().find(|c| c.id == "overload_this_game").unwrap();
        assert_eq!(ov.value, "4晶");
        assert_eq!(ov.sub_text.as_deref(), Some("现2费"));
        let du = list.iter().find(|c| c.id == "cards_discarded").unwrap();
        assert_eq!(du.value, "2张");
        assert_eq!(du.sub_text.as_deref(), Some("+4/+4"));
        let fa = list.iter().find(|c| c.id == "friendly_attacks").unwrap();
        assert_eq!(fa.value, "2次");
        assert_eq!(fa.sub_text.as_deref(), Some("现7费"));
        let ha = list.iter().find(|c| c.id == "hero_attacks").unwrap();
        assert_eq!(ha.value, "1次");
        let ty = list.iter().find(|c| c.id == "cards_not_in_deck").unwrap();
        assert_eq!(ty.value, "2张");
        assert_eq!(ty.sub_text.as_deref(), Some("现5费"));

        // Opponent without observed payoff cards shows nothing for the same state.
        let opp_list = build_mechanic_counters(&st, &base_ctx(false, &[]), &db);
        assert!(!opp_list.iter().any(|c| c.id == "friendly_dead_minions"));
        assert!(!opp_list.iter().any(|c| c.id == "cards_not_in_deck"));
    }

    #[test]
    fn fabled_rafaam_windrunner_leyline_and_therazane_counters() {
        let db = CardDb::new(PathBuf::from("target/test_cache_cnt"), "zhCN");

        // 1. Rafaam: 9 other Rafaams + ultimate tracked separately.
        let mut st = PlayerMechanicState::default();
        for i in 1..=8 {
            let id = format!("TIME_005t{}", i);
            let c = mock_card(&id, "拉法姆", 2, "MINION", "", &[]);
            st.on_card_played(100 + i, &id, Some(&c), "MINION", Some(2), false, true);
        }
        let rafaam_live = mock_card("TIME_005", "时空大盗拉法姆", 10, "MINION", "", &[]);
        let live = vec![&rafaam_live];
        let list = build_mechanic_counters(&st, &base_ctx(true, &live), &db);
        let rf = list.iter().find(|c| c.id == "rafaam_time").unwrap();
        assert_eq!(rf.value, "8/9");
        assert_eq!(rf.tone, "purple");
        assert!(!rf.details.iter().any(|d| d.contains("斩杀就绪")));
        let t9 = mock_card("TIME_005t9", "大法师拉法姆", 9, "MINION", "", &[]);
        st.on_card_played(120, "TIME_005t9", Some(&t9), "MINION", Some(9), false, true);
        let ult = mock_card("TIME_005", "时空大盗拉法姆", 10, "MINION", "", &[]);
        st.on_card_played(121, "TIME_005", Some(&ult), "MINION", Some(10), false, true);
        let list = build_mechanic_counters(&st, &base_ctx(true, &live), &db);
        let rf = list.iter().find(|c| c.id == "rafaam_time").unwrap();
        assert_eq!(rf.value, "9/9");
        assert_eq!(rf.sub_text.as_deref(), Some("斩杀就绪"));
        assert_eq!(rf.tone, "emerald");
        assert!(rf.details.iter().any(|d| d.contains("✓ 时空大盗拉法姆（本体）")));

        // 2. Windrunner sisters: repeat counts derived from played sisters.
        let mut wr = PlayerMechanicState::default();
        let alleria = mock_card("TIME_609t1", "游侠队长奥蕾莉亚", 3, "MINION", "", &[]);
        let vereesa = mock_card("TIME_609t2", "游侠新兵温蕾萨", 3, "MINION", "", &[]);
        let sylvanas = mock_card("TIME_609", "游侠将军希尔瓦娜斯", 3, "MINION", "", &[]);
        wr.on_card_played(1, "TIME_609t1", Some(&alleria), "MINION", Some(3), false, true);
        let live_wr = vec![&sylvanas];
        let list = build_mechanic_counters(&wr, &base_ctx(true, &live_wr), &db);
        let w = list.iter().find(|c| c.id == "windrunner_sisters").unwrap();
        assert_eq!(w.value, "1/2");
        assert!(w.details.iter().any(|d| d.contains("预计战吼总触发次数：5 次")));
        wr.on_card_played(2, "TIME_609t2", Some(&vereesa), "MINION", Some(3), false, true);
        let list = build_mechanic_counters(&wr, &base_ctx(true, &live_wr), &db);
        let w = list.iter().find(|c| c.id == "windrunner_sisters").unwrap();
        assert_eq!(w.value, "2/2");
        assert_eq!(w.tone, "emerald");
        assert_eq!(w.sub_text.as_deref(), Some("已集齐"));

        // 3. Leyline aura accumulation, repeated Battlecry and upgrade dedupe.
        let mut ll = PlayerMechanicState::default();
        let walker = mock_card("MEND_501", "魔力行者", 3, "MINION", "", &["BATTLECRY"]);
        let needle = mock_card("MEND_503", "湍流之针", 4, "MINION", "", &["BATTLECRY"]);
        let runesaber = mock_card("MEND_506", "秘魔刃豹", 2, "MINION", "", &["BATTLECRY"]);
        let unblock = mock_card("MEND_505t2", "导通", 0, "SPELL", "", &[]);
        let empower = mock_card("MEND_505t3", "强化", 0, "SPELL", "", &[]);
        let energize = mock_card("MEND_505t", "充能", 0, "SPELL", "", &[]);
        ll.on_card_played(1, "MEND_501", Some(&walker), "MINION", Some(3), false, true);
        ll.on_battlecry_triggered(Some(&walker)); // double battlecry
        ll.on_card_played(2, "MEND_503", Some(&needle), "MINION", Some(4), false, true);
        ll.on_battlecry_triggered(Some(&needle));
        ll.on_card_played(3, "MEND_506", Some(&runesaber), "MINION", Some(2), false, true);
        ll.on_battlecry_triggered(Some(&runesaber));
        ll.on_card_played(4, "MEND_505t2", Some(&unblock), "SPELL", Some(0), false, true);
        ll.on_leyline_upgrade_observed(4, &unblock); // dedupe same entity
        ll.on_card_played(5, "MEND_505t3", Some(&empower), "SPELL", Some(0), false, true);
        ll.on_card_played(6, "MEND_505t", Some(&energize), "SPELL", Some(0), false, true);
        assert_eq!(ll.leyline_discount, 4); // 2 from walker + 2 from unblock
        assert_eq!(ll.leyline_power, 4); // 2 from runesaber + 2 from empower
        assert_eq!(ll.leyline_extra_triggers, 3); // 2 from needle + 1 from energize
        let leyline_live = mock_card("MEND_500", "迸发魔网", 4, "SPELL", "", &[]);
        let live_ll = vec![&leyline_live];
        let list = build_mechanic_counters(&ll, &base_ctx(true, &live_ll), &db);
        let la = list.iter().find(|c| c.id == "leyline_aura").unwrap();
        assert_eq!(la.value, "-4费");
        assert_eq!(la.sub_text.as_deref(), Some("强+4 触+3"));
        assert!(la.details.iter().any(|d| d.contains("魔网牌累计减费：-4 费")));
        assert!(la.details.iter().any(|d| d.contains("魔网效果强度提升：+4")));
        assert!(la.details.iter().any(|d| d.contains("魔网额外触发：+3 次")));

        // 4. Therazane: activate, consume each school, auto-hide when exhausted, reset on repeat Battlecry.
        let mut th = PlayerMechanicState::default();
        let therazane = mock_card("BE_337", "地母塞拉赞恩", 6, "MINION", "", &["BATTLECRY"]);
        th.on_card_played(1, "BE_337", Some(&therazane), "MINION", Some(6), false, true);
        assert!(th.therazane_active);
        assert_eq!(th.therazane_remaining_count(), 7);
        let list = build_mechanic_counters(&th, &base_ctx(true, &[]), &db);
        let thc = list.iter().find(|c| c.id == "therazane").unwrap();
        assert_eq!(thc.value, "7/7");

        for (i, school) in SPELL_SCHOOLS.iter().enumerate() {
            let sp = with_school(
                mock_card(&format!("SP{}", i), "法术", 1, "SPELL", "", &[]),
                school,
            );
            th.on_card_played(10 + i as i32, &format!("SP{}", i), Some(&sp), "SPELL", Some(1), false, true);
            let expected = 6 - i as i32;
            assert_eq!(th.therazane_remaining_count(), expected);
            if expected == 0 {
                assert!(!th.therazane_active);
            }
        }
        let list = build_mechanic_counters(&th, &base_ctx(true, &[]), &db);
        assert!(!list.iter().any(|c| c.id == "therazane"));
        th.on_battlecry_triggered(Some(&therazane));
        assert!(th.therazane_active);
        assert_eq!(th.therazane_remaining_count(), 7);
    }

    #[test]
    fn overload_strict_parsing_and_single_source_priority() {
        let db = CardDb::new(PathBuf::from("target/test_cache_cnt"), "zhCN");

        // END_030 mentions "过载" and "减少（1）" but is NOT an Overload card: must never add.
        let hornswog = mock_card(
            "END_030",
            "失控龙蛙",
            6,
            "MINION",
            "<b>扰魔</b>。<b>嘲讽</b>。在本局对战中，你每<b>过载</b>一个法力水晶，本牌的法力值消耗便减少（1）点。",
            &["ELUSIVE", "TAUNT"],
        );
        let mut st = PlayerMechanicState::default();
        st.on_card_played(1, "END_030", Some(&hornswog), "MINION", Some(6), false, true);
        assert_eq!(st.overload_card_fallback, 0);
        assert_eq!(st.effective_overload_this_game(), 0);
        let live_h = vec![&hornswog];
        let list = build_mechanic_counters(&st, &base_ctx(true, &live_h), &db);
        let ov = list.iter().find(|c| c.id == "overload_this_game").unwrap();
        assert_eq!(ov.value, "0晶");
        assert_eq!(ov.sub_text.as_deref(), Some("现6费"));

        // Only OVERLOAD_OWED available (no OVERLOAD_THIS_GAME): card fallback + OWED must not double count.
        let lightning = mock_card(
            "CORE_EX1_238",
            "闪电箭",
            1,
            "SPELL",
            "造成$3点伤害，<b>过载：</b>（1）",
            &["OVERLOAD"],
        );
        let mut st2 = PlayerMechanicState::default();
        st2.on_card_played(2, "CORE_EX1_238", Some(&lightning), "SPELL", Some(1), false, true);
        assert_eq!(st2.overload_card_fallback, 1);
        assert_eq!(st2.effective_overload_this_game(), 1);
        st2.on_player_tag("OVERLOAD_OWED", "1");
        assert_eq!(st2.overload_owed_accumulated, 1);
        assert_eq!(st2.effective_overload_this_game(), 1);
        st2.on_player_tag("OVERLOAD_OWED", "0"); // turn reset / locked
        st2.on_player_tag("OVERLOAD_OWED", "2");
        assert_eq!(st2.overload_owed_accumulated, 3);
        assert_eq!(st2.effective_overload_this_game(), 3);
        // Another card played still only feeds fallback; OWED remains authoritative.
        st2.on_card_played(3, "CORE_EX1_238", Some(&lightning), "SPELL", Some(1), false, true);
        assert_eq!(st2.effective_overload_this_game(), 3);

        // OVERLOAD_THIS_GAME has highest priority over OWED and card fallback.
        st2.on_player_tag("OVERLOAD_THIS_GAME", "5");
        assert_eq!(st2.effective_overload_this_game(), 5);

        // Chinese/English tight parsing only; non-adjacent numbers ignored.
        let mut st3 = PlayerMechanicState::default();
        let fake = mock_card(
            "FAKE_OV",
            "伪过载",
            2,
            "SPELL",
            "在本局对战中每过载一个水晶便减少（1）点。",
            &["OVERLOAD"],
        );
        st3.on_card_played(4, "FAKE_OV", Some(&fake), "SPELL", Some(2), false, true);
        assert_eq!(st3.overload_card_fallback, 0);
        let en = mock_card(
            "EN_OV",
            "Overload Spell",
            1,
            "SPELL",
            "Deal 2 damage. Overload: (2)",
            &["OVERLOAD"],
        );
        st3.on_card_played(5, "EN_OV", Some(&en), "SPELL", Some(1), false, true);
        assert_eq!(st3.overload_card_fallback, 2);
    }

    #[test]
    fn rafaam_visibility_ignores_time_031_standalone() {
        let db = CardDb::new(PathBuf::from("target/test_cache_cnt"), "zhCN");
        let ladder = mock_card(
            "TIME_031",
            "拉法姆人梯",
            4,
            "SPELL",
            "抽三张法力值消耗不同的牌。",
            &[],
        );
        let live = vec![&ladder];
        let list = build_mechanic_counters(
            &PlayerMechanicState::default(),
            &base_ctx(true, &live),
            &db,
        );
        assert!(!list.iter().any(|c| c.id == "rafaam_time"));
        let mut st = PlayerMechanicState::default();
        st.on_card_observed("TIME_031", Some(&ladder));
        let list2 = build_mechanic_counters(&st, &base_ctx(true, &[]), &db);
        assert!(!list2.iter().any(|c| c.id == "rafaam_time"));
    }

    #[test]
    fn raptor_counters_tyrande_aviana_ysondre_renferal_and_dive_quest() {
        let db = CardDb::new(PathBuf::from("target/test_cache_cnt"), "zhCN");
        let tyrande = mock_card("EDR_464", "泰兰德", 7, "MINION", "", &["BATTLECRY"]);
        let spell = mock_card("TEST_SPELL", "测试法术", 1, "SPELL", "", &[]);
        let aviana = mock_card("EDR_895", "艾维娜，艾露恩钦选者", 9, "MINION", "", &["BATTLECRY"]);
        let ysondre = mock_card("EDR_465", "伊森德雷", 7, "MINION", "", &["DEATHRATTLE", "TAUNT"]);
        let renferal = mock_card("EDR_526", "雷弗拉尔，恶念巨蛛", 3, "MINION", "", &["BATTLECRY"]);
        let quest = mock_card("TLC_426", "潜入葛拉卡", 1, "SPELL", "", &["QUEST"]);
        let live = vec![&tyrande, &aviana, &ysondre, &renferal, &quest];

        let mut st = PlayerMechanicState::default();
        // Tyrande: 3 double-cast spells, consumed only by played spells, auto-hide at 0.
        st.on_card_played(1, "EDR_464", Some(&tyrande), "MINION", Some(7), false, true);
        assert_eq!(st.tyrande_spells_remaining, 3);
        let list = build_mechanic_counters(&st, &base_ctx(true, &live), &db);
        assert_eq!(list.iter().find(|c| c.id == "tyrande").unwrap().value, "3张");
        for i in 0..3 {
            st.on_card_played(10 + i, "TEST_SPELL", Some(&spell), "SPELL", Some(1), false, true);
        }
        assert_eq!(st.tyrande_spells_remaining, 0);
        let list = build_mechanic_counters(&st, &base_ctx(true, &live), &db);
        assert!(!list.iter().any(|c| c.id == "tyrande"));
        st.on_battlecry_triggered(Some(&tyrande));
        assert_eq!(st.tyrande_spells_remaining, 3);

        // Aviana: 3 own turn starts -> Full Moon; repeated Battlecry restarts.
        st.on_card_played(20, "EDR_895", Some(&aviana), "MINION", Some(9), false, true);
        assert_eq!(st.aviana_turns_remaining, 3);
        let list = build_mechanic_counters(&st, &base_ctx(true, &live), &db);
        assert_eq!(
            list.iter()
                .find(|c| c.id == "aviana_elunes_chosen")
                .unwrap()
                .value,
            "3回合"
        );
        st.on_own_turn_started();
        assert_eq!(st.aviana_turns_remaining, 2);
        // Re-trigger before Full Moon keeps the earliest expiry (does not reset to 3).
        st.on_card_played(21, "EDR_895", Some(&aviana), "MINION", Some(9), false, true);
        assert_eq!(st.aviana_turns_remaining, 2);
        st.on_battlecry_triggered(Some(&aviana));
        assert_eq!(st.aviana_turns_remaining, 2);
        st.on_own_turn_started();
        assert_eq!(st.aviana_turns_remaining, 1);
        st.on_own_turn_started();
        assert_eq!(st.aviana_turns_remaining, 0);
        assert!(st.aviana_full_moon);
        let list = build_mechanic_counters(&st, &base_ctx(true, &live), &db);
        let av = list.iter().find(|c| c.id == "aviana_elunes_chosen").unwrap();
        assert_eq!(av.value, "满月");
        assert_eq!(av.tone, "emerald");
        // Full Moon is permanent for the game; replay/re-trigger never resets it.
        st.on_battlecry_triggered(Some(&aviana));
        st.on_card_played(22, "EDR_895", Some(&aviana), "MINION", Some(9), false, true);
        assert_eq!(st.aviana_turns_remaining, 0);
        assert!(st.aviana_full_moon);

        // Ysondre death counter.
        st.on_ysondre_death();
        st.on_ysondre_death();
        let list = build_mechanic_counters(&st, &base_ctx(true, &live), &db);
        let ys = list.iter().find(|c| c.id == "ysondre").unwrap();
        assert_eq!(ys.value, "2次");
        assert_eq!(ys.sub_text.as_deref(), Some("召2龙"));

        // Renferal play count and next trapped cards.
        st.on_card_played(30, "EDR_526", Some(&renferal), "MINION", Some(3), false, true);
        st.on_card_played(31, "EDR_526", Some(&renferal), "MINION", Some(3), false, true);
        let list = build_mechanic_counters(&st, &base_ctx(true, &live), &db);
        let rf = list
            .iter()
            .find(|c| c.id == "renferal_the_malignant")
            .unwrap();
        assert_eq!(rf.value, "2次");
        assert_eq!(rf.sub_text.as_deref(), Some("困3"));

        // Dive the Golakka Depths: fallback Murloc summons then QUEST_PROGRESS tag calibration.
        st.on_card_played(40, "TLC_426", Some(&quest), "SPELL", Some(1), false, true);
        assert!(st.dive_quest_active);
        for _ in 0..7 {
            st.on_friendly_murloc_summoned();
        }
        let list = build_mechanic_counters(&st, &base_ctx(true, &live), &db);
        let dq = list.iter().find(|c| c.id == "dive_the_golakka_depths").unwrap();
        assert_eq!(dq.value, "1轮");
        assert_eq!(dq.sub_text.as_deref(), Some("1/6"));
        st.on_dive_quest_progress(5);
        st.on_dive_quest_progress(0);
        assert_eq!(st.dive_completed, 2);
        let list = build_mechanic_counters(&st, &base_ctx(true, &live), &db);
        let dq = list.iter().find(|c| c.id == "dive_the_golakka_depths").unwrap();
        assert_eq!(dq.value, "2轮");
        assert_eq!(dq.sub_text.as_deref(), Some("0/6"));
        assert!(dq.details.iter().any(|d| d.contains("QUEST_PROGRESS")));
    }

    #[test]
    fn scarab_auras_godfrey_masking_and_generic_small_counters() {
        let mut db = CardDb::new(PathBuf::from("target/test_cache_cnt"), "zhCN");
        db.insert_card_for_test(mock_card("TLC_451", "测试暂存牌", 2, "SPELL", "", &[]));

        // Silver Hand permanent buffs.
        let mut st = PlayerMechanicState::default();
        let blade = mock_card("MEND_803", "砺胆重剑", 5, "WEAPON", "", &["BATTLECRY"]);
        let savior = mock_card("MEND_801", "坚定的救援者", 3, "MINION", "", &["DIVINE_SHIELD"]);
        let officer = mock_card("MEND_800", "莽撞的战场军官", 2, "MINION", "", &["DEATHRATTLE"]);
        st.on_card_played(1, "MEND_803", Some(&blade), "WEAPON", Some(5), false, true);
        st.on_silver_hand_divine_shield_lost();
        st.on_silver_hand_deathrattle_death();
        let live_silver = vec![&savior, &officer];
        let list = build_mechanic_counters(&st, &base_ctx(true, &live_silver), &db);
        let sh = list
            .iter()
            .find(|c| c.id == "silver_hand_recruit_aura")
            .unwrap();
        assert_eq!(sh.value, "+2/+2");
        assert_eq!(sh.sub_text.as_deref(), Some("3/3"));

        // Animal Companion aura: Talya repeated battlecry/replay + cost upgrades.
        let mut an = PlayerMechanicState::default();
        let talya = mock_card("MEND_304", "塔雅·陆行", 5, "MINION", "", &["BATTLECRY"]);
        let tame = mock_card("MEND_300", "驯服宠物", 1, "SPELL", "", &[]);
        let wander = mock_card("MEND_307", "自由漫步", 7, "SPELL", "", &[]);
        an.on_card_played(2, "MEND_304", Some(&talya), "MINION", Some(5), false, true);
        an.on_battlecry_triggered(Some(&talya));
        an.on_card_played(3, "MEND_300", Some(&tame), "SPELL", Some(1), false, true);
        an.on_card_played(4, "MEND_307", Some(&wander), "SPELL", Some(7), false, true);
        let live_an = vec![&talya];
        let list = build_mechanic_counters(&an, &base_ctx(true, &live_an), &db);
        let ac = list
            .iter()
            .find(|c| c.id == "animal_companion_aura")
            .unwrap();
        assert_eq!(ac.value, "+2伙伴");
        assert_eq!(ac.sub_text.as_deref(), Some("费+3"));

        // Bashana pool auto-hide at 0.
        let mut ba = PlayerMechanicState::default();
        let bashana = mock_card("MEND_046", "巴珊娜·符文图腾", 7, "MINION", "", &["BATTLECRY"]);
        ba.on_card_played(5, "MEND_046", Some(&bashana), "MINION", Some(7), false, true);
        assert_eq!(ba.bashana_remaining_mana, 12);
        assert_eq!(ba.bashana_pending_treants, 3);
        let list = build_mechanic_counters(&ba, &base_ctx(true, &[]), &db);
        let bs = list.iter().find(|c| c.id == "bashana").unwrap();
        assert_eq!(bs.value, "12费");
        ba.on_bashana_treant_played(Some(10));
        assert_eq!(ba.bashana_pending_treants, 2);
        let list = build_mechanic_counters(&ba, &base_ctx(true, &[]), &db);
        assert_eq!(list.iter().find(|c| c.id == "bashana").unwrap().value, "2费");
        ba.on_bashana_treant_played(Some(2));
        assert_eq!(ba.bashana_pending_treants, 1);
        assert_eq!(ba.bashana_remaining_mana, 0);
        // One treant still pending (cost 0): keep showing 0费 until all 3 are played.
        let list = build_mechanic_counters(&ba, &base_ctx(true, &[]), &db);
        assert_eq!(list.iter().find(|c| c.id == "bashana").unwrap().value, "0费");
        ba.on_bashana_treant_played(Some(0));
        let list = build_mechanic_counters(&ba, &base_ctx(true, &[]), &db);
        assert!(!list.iter().any(|c| c.id == "bashana"));

        // Unknown association never invents a fixed 4-cost deduction.
        let mut ba2 = PlayerMechanicState::default();
        ba2.on_card_played(6, "MEND_046", Some(&bashana), "MINION", Some(7), false, true);
        ba2.on_bashana_treant_played(None);
        assert_eq!(ba2.bashana_remaining_mana, 12);
        assert_eq!(ba2.bashana_unknown_treants, 1);
        let list = build_mechanic_counters(&ba2, &base_ctx(true, &[]), &db);
        let bs2 = list.iter().find(|c| c.id == "bashana").unwrap();
        assert_eq!(bs2.value, "≤12费");
        assert_eq!(bs2.sub_text.as_deref(), Some("含未知"));
        ba2.on_bashana_treant_played(Some(10));
        ba2.on_bashana_treant_played(Some(2));
        assert_eq!(ba2.bashana_pending_treants, 0);
        assert_eq!(ba2.bashana_remaining_mana, 0);
        let list = build_mechanic_counters(&ba2, &base_ctx(true, &[]), &db);
        assert!(!list.iter().any(|c| c.id == "bashana"));

        // Godfrey stored count & local/opponent name masking.
        let mut go = PlayerMechanicState::default();
        go.on_godfrey_stored_card(150, "TLC_451");
        go.on_godfrey_stored_count(1);
        let list_local = build_mechanic_counters(&go, &base_ctx(true, &[]), &db);
        let gf = list_local
            .iter()
            .find(|c| c.id == "godfrey_the_betrayer")
            .unwrap();
        assert_eq!(gf.value, "1张");
        assert!(gf.details.iter().any(|d| d.contains("测试暂存牌")));
        let list_opp = build_mechanic_counters(&go, &base_ctx(false, &[]), &db);
        let gfo = list_opp
            .iter()
            .find(|c| c.id == "godfrey_the_betrayer")
            .unwrap();
        assert!(gfo.details.iter().any(|d| d.contains("未揭示")));
        assert!(!gfo.details.iter().any(|d| d.contains("测试暂存牌")));

        // Spellweaver / Aqir / Jade / small generic counters.
        let mut sc = PlayerMechanicState::default();
        let spellweaver = mock_card("CATA_452", "织法者的光辉", 10, "SPELL", "", &[]);
        let aqir = mock_card("BE_721", "亚基巨怪", 8, "MINION", "", &["BATTLECRY"]);
        let jade = mock_card("JAIL_474", "青玉守卫", 5, "SPELL", "", &[]);
        let combo = mock_card("TEST_COMBO", "连击牌", 2, "MINION", "", &["COMBO"]);
        let two_cost = mock_card("TEST_2", "二费牌", 2, "MINION", "", &[]);
        let fel_spell = with_school(mock_card("TEST_FEL", "邪能法术", 1, "SPELL", "", &[]), "FEL");
        let splintered = mock_card("END_009", "破碎现实", 4, "SPELL", "", &[]);
        let fisher = mock_card("CATA_529", "贪婪的邪能钓鱼者", 6, "MINION", "", &[]);
        let lure = mock_card("EDR_477", "明根捕食花", 6, "MINION", "", &["TAUNT"]);
        let coyote = mock_card("TIME_047", "狡诈的郊狼", 5, "MINION", "", &["STEALTH"]);

        sc.on_spell_damage_dealt(7);
        let live_sw = vec![&spellweaver];
        let list = build_mechanic_counters(&sc, &base_ctx(true, &live_sw), &db);
        let sw = list
            .iter()
            .find(|c| c.id == "spellweavers_brilliance")
            .unwrap();
        assert_eq!(sw.value, "7伤");
        assert_eq!(sw.sub_text.as_deref(), Some("现3费"));
        sc.on_spellweaver_cost_observed_entity(1, 10, 5);
        let list = build_mechanic_counters(&sc, &base_ctx(true, &live_sw), &db);
        assert_eq!(
            list.iter()
                .find(|c| c.id == "spellweavers_brilliance")
                .unwrap()
                .sub_text
                .as_deref(),
            Some("现5费")
        );
        // Opponent never sees local-only Spellweaver counter.
        let opp = build_mechanic_counters(&sc, &base_ctx(false, &live_sw), &db);
        assert!(!opp.iter().any(|c| c.id == "spellweavers_brilliance"));

        sc.on_card_played(10, "TEST_COMBO", Some(&combo), "MINION", Some(2), false, true);
        let live_aqir = vec![&aqir];
        let list = build_mechanic_counters(&sc, &base_ctx(true, &live_aqir), &db);
        let aq = list.iter().find(|c| c.id == "aqir_goliath").unwrap();
        assert_eq!(aq.value, "1张");
        assert_eq!(aq.sub_text.as_deref(), Some("现6费"));
        sc.on_aqir_cost_observed_entity(2, 8, 3);
        let list = build_mechanic_counters(&sc, &base_ctx(true, &live_aqir), &db);
        assert_eq!(
            list.iter().find(|c| c.id == "aqir_goliath").unwrap().sub_text.as_deref(),
            Some("现3费")
        );

        sc.on_card_played(11, "TEST_2", Some(&two_cost), "MINION", Some(2), false, true);
        sc.on_card_played(12, "TEST_2", Some(&two_cost), "MINION", Some(2), true, true);
        let live_jade = vec![&jade];
        let list = build_mechanic_counters(&sc, &base_ctx(true, &live_jade), &db);
        let jd = list.iter().find(|c| c.id == "jade_guardians").unwrap();
        // TEST_COMBO (2 mana) + TEST_2 (2 mana) count; health-paid TEST_2 does not.
        assert_eq!(jd.value, "2张");
        assert_eq!(jd.sub_text.as_deref(), Some("现6费"));
        sc.on_jade_cost_observed_entity(3, 5, 4);
        let list = build_mechanic_counters(&sc, &base_ctx(true, &live_jade), &db);
        assert!(list
            .iter()
            .find(|c| c.id == "jade_guardians")
            .unwrap()
            .details
            .iter()
            .any(|d| d.contains("当前观测费用：4 费")));

        sc.on_treant_death();
        sc.on_treant_death();
        sc.on_card_played(13, "TEST_FEL", Some(&fel_spell), "SPELL", Some(1), false, true);
        sc.on_enemy_hero_damaged_instance();
        sc.on_enemy_hero_damaged_instance();
        let live_small = vec![&splintered, &fisher, &lure, &coyote];
        let list = build_mechanic_counters(&sc, &base_ctx(true, &live_small), &db);
        assert_eq!(list.iter().find(|c| c.id == "treant_dead").unwrap().value, "2只");
        assert_eq!(list.iter().find(|c| c.id == "fel_spells").unwrap().value, "1个");
        assert_eq!(
            list.iter().find(|c| c.id == "hero_damage_instances_turn").unwrap().value,
            "2次"
        );
        // Hero Power tag priority over fallback.
        sc.on_hero_power_used_fallback();
        assert_eq!(sc.effective_hero_power_use(), 1);
        sc.on_hero_power_use_tag(3);
        assert_eq!(sc.effective_hero_power_use(), 3);
        let list = build_mechanic_counters(&sc, &base_ctx(true, &live_small), &db);
        assert_eq!(list.iter().find(|c| c.id == "hero_power_use").unwrap().value, "3次");

        // Turn reset clears turn-scoped new counters and observed turn-card costs.
        sc.reset_turn_counters();
        assert_eq!(sc.spell_damage_dealt_turn, 0);
        assert_eq!(sc.combo_cards_played_turn, 0);
        assert_eq!(sc.enemy_hero_damage_instances_turn, 0);
        assert!(sc.spellweaver_observed_cost.is_none());
        assert!(sc.aqir_observed_cost.is_none());
        assert!(sc.coyote_observed_cost.is_none());
        // Game-long counters survive turn reset.
        assert_eq!(sc.treant_dead, 2);
        assert_eq!(sc.fel_spells_cast_game, 1);
        assert_eq!(sc.cards_played_for_two_mana_game, 2);
    }
