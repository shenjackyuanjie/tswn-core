//! 验证输入投影、被动反应与无日志模拟的一致性。
use super::super::*;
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
