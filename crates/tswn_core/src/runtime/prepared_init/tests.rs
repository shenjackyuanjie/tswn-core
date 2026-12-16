use super::*;

#[test]
fn invisible_input_matches_clean_roster_rng_and_rounds() {
    for (raw, clean) in [
        ("\u{2028}seed:52@!\nalice\nbob", "seed:52@!\nalice\nbob"),
        ("alice\n\u{2028}:\nbob", "alice\n\nbob"),
        ("alice\n\u{2029}@\nbob", "alice\n\nbob"),
        ("\u{2028}yuri@!\n\nd", "yuri@!\n\nd"),
        ("red\n\t:@ a\n\u{3000}b\n\nblue\n c\n d", "a@red\nb@red\n\nc@blue\nd@blue"),
        ("al\0ice@red\u{3000}+fire\n\u{200b}\nbo\u{202e}b", "alice@red+fire\n\nbob"),
    ] {
        let [mut actual, mut expected] = [raw, clean].map(|s| RuntimeRunner::new_from_namerena_raw(s.into()).unwrap());
        assert_eq!(actual.player_snapshots(), expected.player_snapshots(), "{raw:?}");
        assert_eq!(actual.runtime().rng.main_val, expected.runtime().rng.main_val, "{raw:?}");
        assert_eq!(
            actual.run_until_winner_normalized_rounds(1024),
            expected.run_until_winner_normalized_rounds(1024),
            "{raw:?}"
        );
    }
}

#[test]
fn invisible_noise_inside_valid_text_sequences_preserves_the_battle() {
    for (dirty, clean) in [
        ("👩\u{200d}\u{200b}💻", "👩\u{200d}💻"),
        ("5\u{fe0f}\u{2060}\u{20e3}", "5\u{fe0f}\u{20e3}"),
        ("می\u{200c}\u{202e}روم", "می\u{200c}روم"),
        ("क्\u{200d}\u{feff}ष", "क्\u{200d}ष"),
    ] {
        let [mut actual, mut expected] =
            [dirty, clean].map(|name| RuntimeRunner::new_from_namerena_raw(format!("{name}\n\nopponent")).unwrap());
        assert_eq!(actual.player_snapshots()[0].id_key_name, clean);
        assert_eq!(
            actual.run_until_winner_normalized_rounds(1024),
            expected.run_until_winner_normalized_rounds(1024)
        );
    }
}

#[test]
fn invisible_grouped_input_and_explicit_seed_use_the_same_normalization() {
    let groups = [
        vec!["\u{2028}seed:52@!".into(), "\u{200b}".into(), "a\u{2060}lice".into()],
        vec!["bob".into()],
    ];
    let actual = RuntimeRunner::new_from_groups_with_seed(&groups, &["\u{2028}se\u{200b}ed:52@!".into()]).unwrap();
    let expected = RuntimeRunner::new_from_namerena_raw("seed:52@!\nalice\nbob".into()).unwrap();
    assert_eq!(actual.player_snapshots(), expected.player_snapshots());
    assert_eq!(actual.runtime().rng.main_val, expected.runtime().rng.main_val);
}

#[test]
fn invisible_empty_battle_is_an_error_not_an_empty_rc4_key() {
    for raw in [
        "\u{feff}",
        "\u{200b}\n\u{2028}@",
        "\u{301}",
        "seed:7@!\n\u{202e}",
        "@",
        "+weapon",
    ] {
        assert!(RuntimeRunner::new_from_namerena_raw(raw.into()).is_err(), "{raw:?}");
        let (groups, seed) = RuntimeRunner::split_namerena_into_groups(raw.into());
        assert!(RuntimeRunner::new_from_groups_with_seed(&groups, &seed).is_err(), "{raw:?}");
    }
}

#[test]
fn split_namerena_raw_normalizes_crlf_and_cr_before_parsing() {
    fn roster(runner: &RuntimeRunner) -> Vec<Vec<(&str, &str)>> {
        runner
            .input_groups()
            .iter()
            .map(|team| {
                team.iter()
                    .map(|entity| {
                        let template = &runner.runtime().entities.get(*entity).unwrap().template;
                        (template.name.as_str(), template.clan_name.as_str())
                    })
                    .collect()
            })
            .collect()
    }

    fn rng_state(runner: &RuntimeRunner) -> (NormalizedRngCheckpoint, [u8; 256]) {
        let rng = &runner.runtime().rng;
        (NormalizedRngCheckpoint::from_rc4(rng), rng.main_val)
    }

    let mut runners = ["\n", "\r\n", "\r"].map(|separator| {
        let raw = ["alice@red", "bob@red", "", "seed:52@!", "", "carol@blue", ""].join(separator);
        let (groups, seed) = PreparedBattleInit::split_namerena_raw(raw.clone());
        assert_eq!(
            groups,
            [vec!["alice@red", "bob@red", "seed:52@!"], vec!["carol@blue"]],
            "换行符 {separator:?}"
        );
        assert_eq!(seed, ["seed:52@!"], "换行符 {separator:?}");
        RuntimeRunner::from_custom_mixed_namerena_raw(raw, default_custom_runtime_import_config().unwrap()).unwrap()
    });

    let [lf, crlf, cr] = runners.each_ref().map(roster);
    assert_eq!(lf, crlf, "CRLF 阵容");
    assert_eq!(lf, cr, "CR 阵容");

    let [lf, crlf, cr] = runners.each_ref().map(rng_state);
    assert_eq!(lf, crlf, "CRLF 初始 RC4");
    assert_eq!(lf, cr, "CR 初始 RC4");

    for round in 1..=1024 {
        let [lf, crlf, cr] = runners.each_mut().map(RuntimeRunner::run_round_normalized);
        assert_eq!(lf, crlf, "CRLF 第 {round} 轮");
        assert_eq!(lf, cr, "CR 第 {round} 轮");
        if lf.winner_team.is_some() {
            let [lf, crlf, cr] = runners.each_ref().map(rng_state);
            assert_eq!(lf, crlf, "CRLF 最终 RC4");
            assert_eq!(lf, cr, "CR 最终 RC4");
            return;
        }
    }
    panic!("换行符回归对局在上限内未产生胜者");
}

#[test]
fn small_team_seed_views_match_scalar_with_inactive_players() {
    let groups = [vec!["a".to_owned(), "b".to_owned()], vec!["c".to_owned(), "d".to_owned()]];
    for alive in [[false, true, true, false], [true, true, false, false]] {
        let mut roster = RuntimeRunner::prepare_groups_with_eval_rq(&groups, crate::namerena::eval_name::WIN_RATE_EVAL_RQ)
            .unwrap()
            .battle_roster;
        roster.player_alive.copy_from_slice(&alive);
        roster.prepare_small_team_seed_views();
        assert!(roster.small_team_seed_views.is_some());
        let mut states: [_; 4] = std::array::from_fn(|_| roster.new_seed_state());
        let mut scalar = roster.new_seed_state();
        for start in (0..128).step_by(4) {
            let keys: [_; 4] = std::array::from_fn(|lane| {
                let mut key = String::new();
                let seed = format!("seed:{}@!", PROFILE_START as usize + start + lane);
                roster.refill_seed_key(&[seed], &mut key);
                key
            });
            let rngs = roster.prepare_seed_rngs(keys.each_ref().map(|key| key.as_bytes()));
            roster.refill_small_team_seed_batch(&mut states, rngs.clone());
            for (candidate, rng) in states.iter().zip(rngs) {
                roster.refill_seed_state_with_rng(&mut scalar, rng);
                assert_eq!(candidate.team_roster, scalar.team_roster);
                assert_eq!(candidate.team_alive, scalar.team_alive);
                assert_eq!(candidate.flat_alive, scalar.flat_alive);
                assert_eq!(candidate.teams, scalar.teams);
                assert_eq!(candidate.round_order, scalar.round_order);
                assert_eq!(candidate.speed_points, scalar.speed_points);
            }
        }
    }
}

#[test]
fn score_clone_blueprints_match_eager_battle_and_reset_with_profile() {
    use crate::namerena::MinionKind::{Shadow, Summon, Zombie};

    let rq = crate::namerena::eval_name::WIN_RATE_EVAL_RQ;
    let mut groups = [
        vec!["! #NHe2ywg@Unbound".to_owned(), "33555277@!".to_owned()],
        vec!["33555278@!".to_owned(), "33555279@!".to_owned()],
    ];
    let prepared = RuntimeRunner::prepare_groups_with_eval_rq(&groups, rq).unwrap();
    let mut runner = prepared.new_reusable_runner();
    let mut skills: [_; 3] = std::array::from_fn(|_| SkillLoadout::default());
    let mut names: [_; 3] = std::array::from_fn(|_| ScoreIdentityBuffer::default());
    let mut scratch = ScoreRoundScratch::default();
    let mut buffers = ScoreRosterBuffers::default();
    let mut reset = |runner: &mut RuntimeRunner, groups: &[Vec<String>]| {
        prepared
            .reset_score_groups_with_seed_and_eval_rq(
                runner,
                groups,
                &[1, 2, 3],
                "!",
                &crate::namerena::score_profile_team_rng("!"),
                &mut skills,
                &mut names,
                &mut scratch,
                &mut buffers,
                &[],
                rq,
            )
            .unwrap();
    };
    reset(&mut runner, &groups);
    let mut eager = runner.clone();
    for index in 1..=3 {
        for kind in [Shadow, Summon, Zombie] {
            assert!(eager.runtime_mut().ensure_plain_minion_blueprint(EntityIdx(index), kind));
        }
    }
    for _ in 0..14 {
        assert_eq!(runner.run_round_normalized(), eager.run_round_normalized());
        assert_eq!(runner.runtime().rng.main_val, eager.runtime().rng.main_val);
    }
    let clone = EntityIdx(4);
    let child = runner.runtime().entities.get(clone).expect("第 14 轮应有评分分身");
    let owner = child.runtime.root_owner;
    assert_ne!(owner, EntityIdx(0));
    let slots = runner.runtime().registry.seed_blueprint_slots().map(Option::unwrap);
    for slot in slots {
        let value = child.slots.get(slot).unwrap();
        assert_eq!(Some(value), eager.runtime().entities.get(clone).unwrap().slots.get(slot));
        assert!(std::ptr::eq(
            value,
            runner.runtime().entities.get(owner).unwrap().slots.get(slot).unwrap()
        ));
    }
    for (i, name) in groups.iter_mut().flatten().skip(1).enumerate() {
        *name = format!("{}@!", 33555280 + i);
    }
    reset(&mut runner, &groups);
    assert_eq!(runner.runtime().entities.len(), 4);
    let current = runner.runtime().entities.get(owner).unwrap();
    assert!(slots.iter().all(|&slot| current.slots.get(slot).is_none()));
    let next = runner.runtime().preview_plain_minion_blueprint(owner, Summon).unwrap();
    assert_eq!(next.name, format!("{}?summon", current.template.name));
    assert!(slots.iter().all(|&slot| current.slots.get(slot).is_none()));
}

#[test]
fn clone_only_requires_registrations_for_missing_blueprints() {
    let mut builder = ExtensionRegistryBuilder::default();
    let zombie = builder.register_player_kind("custom", "zombie", DEFAULT_CORE_ZOMBIE_KIND_EXPORT).unwrap();
    let [shadow_slot, summon_slot, zombie_slot, lazy] = [
        DEFAULT_CORE_SHADOW_BLUEPRINT_ENTITY_EXPORT,
        DEFAULT_CORE_SUMMON_BLUEPRINT_ENTITY_EXPORT,
        DEFAULT_CORE_ZOMBIE_BLUEPRINT_ENTITY_EXPORT,
        DEFAULT_CORE_LAZY_BLUEPRINT_RQ_ENTITY_EXPORT,
    ]
    .map(|export| builder.reserve_entity_slot("custom", export, export).unwrap());
    let mut template = PlayerTemplate::new(1, "owner", 0, 100, 3);
    template.clone_build = Some(CloneBuildData::from_legacy([40; 8], [0; 8], 0.0, &PlayerStats::default()));
    let mut runtime = CombatRuntime::from_template(PreparedCombatTemplate::with_registry(vec![template], builder.build()));
    let actor = EntityIdx(0);
    let slots = &mut runtime.entities.get_mut(actor).unwrap().slots;
    slots.set(lazy, SlotValue::U64(0)).unwrap();
    // 扩展直接提供幻影和使魔；没有注册其类型和技能，也不应尝试重新导入。
    for id in [shadow_slot, summon_slot] {
        slots
            .set(
                id,
                SlotValue::PlayerTemplate(Box::new(PlayerTemplate::new(4, "custom", 0, 91, 20))),
            )
            .unwrap();
    }
    runtime.freeze_blueprints_for_clone(actor);
    let slots = &runtime.entities.get(actor).unwrap().slots;
    for id in [shadow_slot, summon_slot] {
        assert_eq!(slots.preview_player_template(id).unwrap().max_hp, 91);
    }
    assert_eq!(slots.preview_player_template(zombie_slot).unwrap().kind, zombie);
}

#[test]
fn rinick_clone_uses_root_blueprint_even_with_own_lazy_marker() {
    let mut runner = RuntimeRunner::new_from_namerena_raw("owner@Rinick\n\nother".to_owned()).unwrap();
    let runtime = runner.runtime_mut();
    let root = EntityIdx(0);
    let actor = EntityIdx(1);
    let [shadow, _, _] = runtime.registry.seed_blueprint_slots().map(Option::unwrap);
    let lazy = runtime
        .registry
        .entity_slot_id_by_export_name(DEFAULT_CORE_LAZY_BLUEPRINT_RQ_ENTITY_EXPORT)
        .unwrap();
    let expected = PlayerTemplate::new(8, "root-shadow", 0, 321, 42);
    runtime
        .entities
        .get_mut(root)
        .unwrap()
        .slots
        .set(shadow, SlotValue::PlayerTemplate(Box::new(expected.clone())))
        .unwrap();
    let child = runtime.entities.get_mut(actor).unwrap();
    child.runtime.root_owner = root;
    child.template.rinick = Some(Box::default());
    child.slots.remove(shadow);
    child.slots.set(lazy, SlotValue::U64(0)).unwrap();
    runtime.freeze_blueprints_for_clone(actor);
    assert_eq!(
        runtime.entities.get(actor).unwrap().slots.preview_player_template(shadow),
        Some(expected)
    );
}

#[test]
fn plain_minion_name_base_accepts_derived_names_longer_than_name_max_len() {
    let base_name = "b".repeat(252);
    let derived_name = format!("{base_name}?shadow");
    let (actual_base, actual_rng) = PreparedBattleInit::plain_minion_name_base("shenjack", &derived_name);

    // 与原版 md5.js `LangData.fZ`（前导 0 + 完整 UTF-8 字节）直接跑 2 轮 KSA 逐字节对照。
    let mut team_key = vec![0u8];
    team_key.extend_from_slice(b"shenjack");
    let mut name_key = vec![0u8];
    name_key.extend_from_slice(derived_name.as_bytes());
    let mut expected_rng = RC4::new(&team_key, 1);
    expected_rng.update(&name_key, 2);
    assert_eq!(actual_rng.main_val, expected_rng.main_val);
    let expected_base: Vec<u8> = expected_rng
        .main_val
        .iter()
        .filter_map(|&value| {
            let mapped = ((u32::from(value) * 181) + 160) & 255;
            (89..217).contains(&mapped).then_some((mapped & 63) as u8)
        })
        .collect();
    assert_eq!(actual_base.as_slice(), expected_base.as_slice());
}
