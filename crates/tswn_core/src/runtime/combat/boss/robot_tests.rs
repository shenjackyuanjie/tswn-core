//! 验证输入投影、被动反应与无日志模拟的一致性。
use crate::runtime::combat::{EntityIdx, RunUpdates, RuntimeRunner, default_custom_runtime_import_config};
fn setup() -> (RuntimeRunner, EntityIdx, EntityIdx) {
    let r = RuntimeRunner::from_custom_mixed_namerena_raw(
        "robot@!\n\nalpha\n\nseed:robot".to_owned(),
        default_custom_runtime_import_config().unwrap(),
    )
    .unwrap();
    let b = r.input_groups[0][0];
    let t = r.input_groups[1][0];
    (r, b, t)
}
#[test]
fn robot_charm_is_silent_and_enemy_operation_triggers_dialogue() {
    let (mut r, b, t) = setup();
    let rt = r.runtime_mut();
    let mut u = RunUpdates::new();
    let hp = rt.entities.get(b).unwrap().runtime.hp;
    rt.drain_plain_charm_skill_into(t, b, &mut u);
    assert!(rt.entities.get(b).unwrap().states.entry(76).is_none());
    assert_eq!(rt.entities.get(b).unwrap().runtime.hp, hp);
    assert!(!u.updates.iter().any(|e| e.message.contains("回避")));
    rt.robot_finish_operation(&mut u);
    assert!(u.updates.iter().any(|e| e.dialogue));
    assert!(u.updates.iter().any(|e| e.message == "[0]输入了魅惑"));
}
#[test]
fn robot_ally_input_never_replies_and_ordinary_turn_never_attacks() {
    let (mut r, b, t) = setup();
    let rt = r.runtime_mut();
    let team = rt.entities.get(b).unwrap().runtime.team;
    rt.entities.get_mut(t).unwrap().runtime.team = team;
    let mut u = RunUpdates::new();
    rt.drain_plain_charm_skill_into(t, b, &mut u);
    rt.robot_finish_operation(&mut u);
    assert!(!u.updates.iter().any(|e| e.dialogue));
    u = RunUpdates::new();
    rt.drain_rosmontic_action_into(b, &mut u);
    assert!(u.updates.is_empty());
}

/// 普攻声明和独立伤害消息均折叠为输入文本，血量与伤害记录保持真实。
#[test]
fn robot_basic_attack_log_is_only_input_and_keeps_damage() {
    let (mut r, b, t) = setup();
    let rt = r.runtime_mut();
    rt.entities.get_mut(b).unwrap().runtime.agility = 0;
    let mut u = RunUpdates::new();
    let hp = rt.entities.get(b).unwrap().runtime.hp;
    rt.drain_plain_default_attack_into(t, b, false, &mut u);
    let after = rt.entities.get(b).unwrap().runtime.hp;
    assert!(after < hp);
    let damage_records: Vec<_> = u.updates.iter().map(|e| (e.score, e.param, e.target)).collect();
    rt.robot_finish_operation(&mut u);
    assert!(u.updates.iter().any(|e| e.message == "[0]输入了普攻" && e.caster == t.0 as usize));
    assert!(
        !u.updates
            .iter()
            .any(|e| e.target == b.0 as usize && (e.message.contains("受到") || e.message.contains("发起"))),
        "{:?}",
        u.updates.iter().map(|e| e.message.as_ref()).collect::<Vec<_>>()
    );
    assert_eq!(
        damage_records,
        u.updates
            .iter()
            .take(damage_records.len())
            .map(|e| (e.score, e.param, e.target))
            .collect::<Vec<_>>()
    );
}

/// 用户报告的无 seed 对局必须正常结束。
#[test]
fn robot_one_without_seed_finishes() {
    let mut r =
        RuntimeRunner::from_custom_mixed_namerena_raw("1\n\nrobot@!".to_owned(), default_custom_runtime_import_config().unwrap())
            .unwrap();
    for _ in 0..2000 {
        let o = r.run_round();
        if o.winner_team.is_some() {
            return;
        }
    }
    panic!("对局未结束");
}
/// 随机被动授予使魔后，死亡再召唤仍保留内部伤害分摊槽。
#[test]
fn robot_and_restaurant_passives_preserve_summon_recast() {
    for key in 25..35 {
        let (mut r, b, t) = setup();
        let rt = r.runtime_mut();
        let mut u = RunUpdates::new();
        rt.drain_plain_summon_skill_into(t, &mut u);
        let child = rt
            .entities
            .iter()
            .find(|(id, e)| *id != t && e.runtime.owner == t && e.runtime.is_combat_minion())
            .unwrap()
            .0;
        rt.restaurant_cast(b, Some(b), key, child, &mut u);
        let skills = &rt.entities.get(child).unwrap().template.skills;
        assert!(
            (0..skills.len()).any(|lane| skills.fixed_lane_key_at(lane) == Some(crate::namerena::SUMMON_SHARE_DAMAGE_SKILL_KEY)),
            "key={key}"
        );
        let team = rt.entities.get(child).unwrap().runtime.team;
        let e = rt.entities.get_mut(child).unwrap();
        e.runtime.hp = 0;
        e.runtime.alive = false;
        rt.world.mark_dead(child, team);
        rt.drain_plain_summon_skill_into(t, &mut u);
        assert!(rt.entities.get(child).unwrap().runtime.alive, "key={key}");
    }
}
/// 多组名字、空 seed 和显式 seed 均走真实战斗，覆盖随机授技与再召唤组合。
#[test]
fn robot_varied_battles_complete_without_panics() {
    for name in ["1", "2", "alpha", "beta", "召唤师"] {
        for seed in ["", "\n\nseed:1", "\n\nseed:2", "\n\nseed:3"] {
            let mut r = RuntimeRunner::from_custom_mixed_namerena_raw(
                format!("{name}\n\nrobot@!{seed}"),
                default_custom_runtime_import_config().unwrap(),
            )
            .unwrap();
            let outcome = r.run_to_completion(10000);
            assert!(!outcome.guard_exhausted, "{name} {seed}");
        }
    }
}
#[test]
fn robot_full_and_fast_battles_match() {
    let (mut r, _, _) = setup();
    let mut fast = r.clone();
    let a = r.run_until_winner(10000);
    let b = fast.run_to_completion(10000);
    assert_eq!(a.winner_team, b.winner_team);
    assert_eq!(a.rounds.len(), b.rounds);
    assert_eq!(r.runtime().entities, fast.runtime().entities);
}
