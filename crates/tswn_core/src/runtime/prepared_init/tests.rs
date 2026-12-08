use super::*;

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
