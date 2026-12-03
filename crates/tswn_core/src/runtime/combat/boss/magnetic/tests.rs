//! 验证四个磁场 Boss 的实际转阶段、伤害、模拟体归属和回放确定性。
use crate::runtime::combat::{
    BuiltinActiveSkill, CombatRuntime, DamageKind, EntityIdx, RunUpdates, RuntimeDefendValue, RuntimeRunner,
    default_custom_runtime_import_config,
};
fn battle(name: &str) -> (RuntimeRunner, EntityIdx, EntityIdx) {
    let c = default_custom_runtime_import_config().unwrap();
    let r = RuntimeRunner::from_custom_mixed_namerena_raw(format!("{name}@!\n\nalpha\n\nseed:2"), c).unwrap();
    let b = r.input_groups[0][0];
    let t = r.input_groups[1][0];
    (r, b, t)
}
fn defend(rt: &mut CombatRuntime, caster: EntityIdx, target: EntityIdx, damage: i32, u: &mut RunUpdates) -> i32 {
    let mut v = RuntimeDefendValue::Damage {
        value: damage,
        caster,
        target,
        kind: DamageKind::Default,
    };
    rt.drain_post_defend_hooks_into(target, u, &mut v);
    v.damage().unwrap()
}
#[test]
fn tiger_low_hp_upgrades_once_and_million_counter_blocks_revive() {
    let (mut r, b, t) = battle("tigershark");
    let rt = r.runtime_mut();
    let mut u = RunUpdates::new();
    assert_eq!(rt.entities.get(b).unwrap().runtime.speed, 289);
    assert_eq!(defend(rt, t, b, 200, &mut u), 200);
    assert_eq!(rt.entities.get(b).unwrap().runtime.speed, 578);
    assert_eq!(rt.ros_state(b).levels[2], 100);
    rt.entities.get_mut(b).unwrap().refresh_runtime_stats_from_template();
    assert_eq!(rt.entities.get(b).unwrap().runtime.speed, 578);
    rt.ros_state(b).levels[1] = 128;
    rt.entities.get_mut(t).unwrap().runtime.agility = 0;
    if rt.apply_plain_legacy_damage_into(t, b, 1000, &mut u) {
        rt.drain_plain_lethal_damage_into(t, b, &mut u);
    }
    assert_eq!(rt.entities.get(b).unwrap().runtime.hp, 180);
    assert_eq!(rt.ros_state(b).levels[1], 0);
    assert!(rt.magnetic_cursed(t));
    assert_eq!(rt.entities.get(b).unwrap().runtime.speed, 578);
    if rt.apply_plain_legacy_damage_into(t, b, 1000, &mut u) {
        rt.drain_plain_lethal_damage_into(t, b, &mut u);
    }
    assert_eq!(rt.entities.get(b).unwrap().runtime.hp, 0);
}
#[test]
fn dark_revival_stages_keep_seven_action_limit() {
    let (mut r, b, t) = battle("dark");
    let rt = r.runtime_mut();
    let mut u = RunUpdates::new();
    if rt.apply_plain_legacy_damage_into(t, b, 500, &mut u) {
        rt.drain_plain_lethal_damage_into(t, b, &mut u);
    }
    assert_eq!(rt.magnetic_state(b).phase, 2);
    assert_eq!(rt.entities.get(b).unwrap().runtime.hp, 425);
    if rt.apply_plain_legacy_damage_into(t, b, 500, &mut u) {
        rt.drain_plain_lethal_damage_into(t, b, &mut u);
    }
    assert_eq!(rt.magnetic_state(b).phase, 3);
    assert_eq!(rt.entities.get(b).unwrap().runtime.speed, 23300);
    rt.end_magnetic_action(b, &mut u);
    if rt.apply_plain_legacy_damage_into(t, b, 500, &mut u) {
        rt.drain_plain_lethal_damage_into(t, b, &mut u);
    }
    assert_eq!(rt.magnetic_state(b).super_turns, 6);
    for _ in 0..6 {
        rt.end_magnetic_action(b, &mut u);
    }
    assert_eq!(rt.entities.get(b).unwrap().runtime.hp, 0);
    assert!(!rt.entities.get(b).unwrap().runtime.alive);
}
#[test]
fn hell_threshold_blocks_the_triggering_hit_and_summons_owned_wargod() {
    let (mut r, b, t) = battle("hell");
    let rt = r.runtime_mut();
    let mut u = RunUpdates::new();
    rt.ros_state(b).levels[5] = 0;
    assert_eq!(defend(rt, t, b, 200, &mut u), 0);
    assert_eq!(rt.entities.get(b).unwrap().runtime.hp, 369);
    assert_eq!(rt.ros_state(b).levels[2], 138);
    rt.magnetic_cast(b, 0, &mut u);
    let child = rt.ros_state(b).child.unwrap();
    assert_eq!(rt.entities.get(child).unwrap().runtime.owner, b);
    assert_eq!(rt.entities.get(child).unwrap().runtime.hp, 369);
    assert_eq!(rt.entities.get(child).unwrap().runtime.move_state.speed_points, 2048);
    rt.entities.get_mut(child).unwrap().runtime.move_state.speed_points = 0;
    rt.ros_state(b).levels[5] = 256;
    assert_eq!(defend(rt, t, b, 640, &mut u), 10);
    assert_eq!(rt.entities.get(child).unwrap().runtime.move_state.speed_points, 2048);
    rt.entities.get_mut(b).unwrap().runtime.hp = 0;
    rt.drain_plain_lethal_damage_into(t, b, &mut u);
    assert_eq!(rt.entities.get(child).unwrap().runtime.hp, 0);
}
#[test]
fn ironbird_shield_discards_overflow_and_force_field_covers_robots() {
    let (mut r, b, t) = battle("ironbird");
    let rt = r.runtime_mut();
    let mut u = RunUpdates::new();
    assert_eq!(defend(rt, t, b, 1500, &mut u), 0);
    assert_eq!(defend(rt, t, b, 40, &mut u), 40);
    rt.magnetic_cast(b, 1, &mut u);
    rt.end_magnetic_action(b, &mut u);
    rt.end_magnetic_action(b, &mut u);
    assert!(rt.magnetic_state(b).robots.is_empty());
    rt.end_magnetic_action(b, &mut u);
    let robot = rt.magnetic_state(b).robots[0];
    assert_eq!(
        rt.entities.get(robot).unwrap().template.skills,
        rt.entities.get(t).unwrap().template.skills
    );
    assert_eq!(rt.entities.get(robot).unwrap().runtime.hp, 330);
    assert_eq!(rt.entities.get(robot).unwrap().runtime.speed, 204);
    assert!(rt.entities.get(robot).unwrap().runtime.is_combat_minion());
    rt.magnetic_cast(b, 3, &mut u);
    assert_eq!(defend(rt, t, robot, 99999, &mut u), 0);
    rt.dispel_rosmontic_into(b, &mut u);
    assert_eq!(defend(rt, t, robot, 40, &mut u), 40);
    assert_eq!(rt.magnetic_state(b).shield_pool, 100);
    assert_eq!(defend(rt, t, b, 101, &mut u), 0);
    assert_eq!(defend(rt, t, b, 40, &mut u), 40);
    rt.entities.get_mut(robot).unwrap().runtime.hp = 0;
    rt.drain_plain_lethal_damage_into(t, robot, &mut u);
    rt.magnetic_cast(b, 5, &mut u);
    assert!(rt.entities.get(robot).unwrap().runtime.alive);
    assert!(rt.world.flat_alive().contains(&robot));
    let hp = rt.entities.get(robot).unwrap().runtime.hp;
    rt.magnetic_cast(b, 4, &mut u);
    assert!(rt.entities.get(robot).unwrap().template.attack > 44);
    assert_eq!(rt.entities.get(robot).unwrap().runtime.hp, hp);
}
#[test]
fn ironbird_simulates_boss_initial_phase_and_keeps_real_mechanism() {
    let c = default_custom_runtime_import_config().unwrap();
    let mut r = RuntimeRunner::from_custom_mixed_namerena_raw("ironbird@!\n\nhell@!\n\nalpha\n\nseed:4".to_owned(), c).unwrap();
    let b = r.input_groups[0][0];
    let t = r.input_groups[1][0];
    let rt = r.runtime_mut();
    let mut u = RunUpdates::new();
    rt.magnetic_state(t).upgraded = true;
    rt.ros_state(t).levels[1] = 48;
    rt.magnetic_simulate(b, &mut u);
    let robots = rt.magnetic_state(b).robots.clone();
    let robot = robots
        .into_iter()
        .find(|id| rt.entities.get(*id).unwrap().template.name == "hell")
        .unwrap();
    assert!(!rt.magnetic_state(robot).upgraded);
    assert_eq!(rt.ros_state(robot).levels[1], 0);
    assert!(rt.has_rosmontic_action(robot));
    assert_eq!(rt.entities.get(robot).unwrap().runtime.owner, b);
}
/// 本体与原生分身编号不同，海虎反击仍须逐个结算。
#[test]
fn tiger_million_counter_reaches_native_clones() {
    let (mut r, b, t) = battle("tigershark");
    let rt = r.runtime_mut();
    let mut u = RunUpdates::new();
    let skills = &mut rt.entities.get_mut(t).unwrap().template.skills;
    let lane = (0..skills.len())
        .find(|&lane| skills.fixed_lane_key_at(lane) == Some(BuiltinActiveSkill::Clone.legacy_key()))
        .unwrap();
    skills.set_level_at(lane, 128);
    rt.drain_plain_clone_skill_into(t, lane, &mut u);
    let clone = rt.entities.iter().find(|(id, e)| *id != t && e.runtime.root_owner == t).unwrap().0;
    for id in [t, clone] {
        let e = rt.entities.get_mut(id).unwrap();
        e.runtime.hp = 10;
        e.runtime.defense = 0;
        e.runtime.agility = 0;
    }
    rt.ros_state(b).levels[1] = 128;
    assert!(rt.apply_plain_legacy_damage_into(t, b, 1000, &mut u));
    rt.drain_plain_lethal_damage_into(t, b, &mut u);
    assert!(rt.magnetic_cursed(t));
    assert!(rt.magnetic_cursed(clone));
}
/// 虚拟厨师不能经模拟体泄露到参战名单。
#[test]
fn ironbird_simulation_excludes_hidden_restaurant_chef() {
    let mut r = RuntimeRunner::from_custom_mixed_namerena_raw(
        "ironbird@!\n\n会员制餐厅@!\n\nalpha\n\nseed:4".to_owned(),
        default_custom_runtime_import_config().unwrap(),
    )
    .unwrap();
    let b = r.input_groups[0][0];
    let restaurant = r.input_groups[1][0];
    let rt = r.runtime_mut();
    rt.restaurant_chef(restaurant);
    let mut u = RunUpdates::new();
    rt.magnetic_simulate(b, &mut u);
    assert_eq!(rt.magnetic_state(b).robots.len(), 2);
    let mut names: Vec<_> = rt
        .magnetic_state(b)
        .robots
        .clone()
        .into_iter()
        .map(|id| rt.entities.get(id).unwrap().template.name.clone())
        .collect();
    names.sort();
    assert_eq!(names, ["alpha", "会员制餐厅"]);
}
#[test]
fn magnetic_battles_capture_and_fast_paths_have_identical_results() {
    for name in ["tigershark", "dark", "hell", "ironbird"] {
        let (mut r, _, _) = battle(name);
        let mut copy = r.clone();
        let full = r.run_until_winner(20000);
        let fast = copy.run_to_completion(20000);
        assert!(!full.guard_exhausted, "{name}");
        assert_eq!(full.winner_team, fast.winner_team, "{name}");
        assert_eq!(full.rounds.len(), fast.rounds, "{name}");
        assert_eq!(r.runtime().entities, copy.runtime().entities, "{name}");
    }
}
