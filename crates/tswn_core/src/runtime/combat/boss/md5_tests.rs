//! MD5大作战的固定属性、展示数值与主要技能播报。
use crate::runtime::combat::boss::md5::{ID, SKILL_LEVEL, SKILLS};
use crate::runtime::combat::{EntityIdx, RunUpdate, RunUpdates, RuntimeRunner, default_custom_runtime_import_config};

fn battle() -> (RuntimeRunner, EntityIdx) {
    let config = default_custom_runtime_import_config().unwrap();
    let runner = RuntimeRunner::from_custom_mixed_namerena_raw("md5@!\n\nalpha\nbeta\n\nseed:1".into(), config).unwrap();
    let boss = runner.runtime().entities.iter().find(|(_, e)| e.template.name == ID).unwrap().0;
    (runner, boss)
}

fn player(runner: &RuntimeRunner, name: &str) -> EntityIdx {
    runner.runtime().entities.iter().find(|(_, e)| e.template.name == name).unwrap().0
}

fn messages(updates: &RunUpdates) -> Vec<&str> { updates.updates.iter().map(|update| update.message.as_ref()).collect() }

#[test]
fn fixed_stats_use_md5_engine_values_and_display_block() {
    let (runner, boss) = battle();
    let entity = runner.runtime().entities.get(boss).unwrap();
    let r = &entity.runtime;
    assert_eq!(
        [r.attack, r.defense, r.speed, r.agility, r.magic, r.resistance, r.wisdom],
        [106, 106, 266, 106, 106, 106, 106]
    );
    assert_eq!(r.hp, 389);
    assert_eq!(entity.template.display_name, "MD5大作战");
    let state = r.md5.as_ref().expect("md5 boss should carry its display block");
    assert_eq!(
        [state.atk, state.def, state.spd, state.acr_milli, state.luk_milli],
        [100, 87, 93, 990, 1000]
    );
    assert_eq!(SKILL_LEVEL, 106);
    assert_eq!(SKILLS.len(), 8);
}

#[test]
fn dodge_message_switches_only_for_md5() {
    let (runner, boss) = battle();
    let alpha = player(&runner, "alpha");
    let rt = runner.runtime();
    assert_eq!(rt.dodge_message_for(boss), "但是被[0][闪开]了");
    assert_eq!(rt.dodge_message_for(alpha), "[0][回避]了攻击");
}

#[test]
fn plain_attack_uses_md5_banner() {
    let (mut runner, boss) = battle();
    let alpha = player(&runner, "alpha");
    let rt = runner.runtime_mut();
    let mut u = RunUpdates::new();
    rt.md5_plain_attack(boss, alpha, &mut u, 0);
    let lines = messages(&u);
    assert!(lines.iter().any(|line| line.contains("向") && line.contains("发起攻击，")));
}

#[test]
fn combo_banner_matches_md5() {
    let (mut runner, boss) = battle();
    let alpha = player(&runner, "alpha");
    let rt = runner.runtime_mut();
    let mut u = RunUpdates::new();
    rt.md5_plain_attack(boss, alpha, &mut u, 1);
    assert!(messages(&u).iter().any(|line| line.contains("发动[连击]")));
}

/// 普攻按原版排版：公告与伤害落在同一行，形如「X向Y发起攻击，Y受到N点伤害」。
#[test]
fn plain_attack_damage_stays_on_the_announce_row() {
    let (mut runner, boss) = battle();
    let alpha = player(&runner, "alpha");
    let rt = runner.runtime_mut();
    // 清零目标幸运，避免随机闪避打断命中行。
    rt.entities.get_mut(alpha).unwrap().runtime.wisdom = 0;
    let mut u = RunUpdates::new();
    rt.md5_plain_attack(boss, alpha, &mut u, 0);
    let mut row: Vec<&str> = Vec::new();
    let mut matched = false;
    let tail = RunUpdate::new_newline();
    for update in u.updates.iter().chain(std::iter::once(&tail)) {
        if update.update_type == crate::runtime::update::UpdateType::NextLine {
            let announced = row.iter().any(|message| message.contains("发起攻击，"));
            let damaged = row.iter().any(|message| message.contains("受到") && message.contains("点伤害"));
            if announced && damaged {
                matched = true;
            }
            row.clear();
        } else {
            row.push(update.message.as_ref());
        }
    }
    assert!(matched, "攻击公告与伤害必须在同一行");
}

#[test]
fn curse_scales_five_stats_and_announces() {
    let (mut runner, boss) = battle();
    let alpha = player(&runner, "alpha");
    let before = {
        let e = runner.runtime().entities.get(alpha).unwrap();
        [
            e.runtime.attack,
            e.runtime.defense,
            e.runtime.speed,
            e.runtime.agility,
            e.runtime.wisdom,
        ]
    };
    let rt = runner.runtime_mut();
    let mut u = RunUpdates::new();
    rt.md5_curse(boss, alpha, &mut u);
    let after = {
        let e = rt.entities.get(alpha).unwrap();
        [
            e.runtime.attack,
            e.runtime.defense,
            e.runtime.speed,
            e.runtime.agility,
            e.runtime.wisdom,
        ]
    };
    let expected = before.map(|value| ((value as f64) * 0.8).round() as i32);
    assert_eq!(after, expected);
    assert!(messages(&u).iter().any(|line| line.contains("所有数值下降")));
}

#[test]
fn poison_halves_hp_and_announces() {
    let (mut runner, boss) = battle();
    let alpha = player(&runner, "alpha");
    let before = runner.runtime().entities.get(alpha).unwrap().runtime.hp;
    let rt = runner.runtime_mut();
    let mut u = RunUpdates::new();
    rt.md5_poison(boss, alpha, &mut u);
    assert!(rt.entities.get(alpha).unwrap().runtime.hp <= (before + 1) / 2);
    assert!(messages(&u).iter().any(|line| line.contains("体力减半")));
}

#[test]
fn dying_boost_applies_once() {
    let (mut runner, boss) = battle();
    let rt = runner.runtime_mut();
    let before = rt.entities.get(boss).unwrap().runtime.md5.as_ref().unwrap().atk;
    let expected = ((before as f64) * 1.4).round() as i32;
    let mut first = RunUpdates::new();
    rt.md5_trigger_dying(boss, &mut first);
    assert_eq!(rt.entities.get(boss).unwrap().runtime.md5.as_ref().unwrap().atk, expected);
    assert_eq!(messages(&first).iter().filter(|line| line.contains("垂死抗争")).count(), 1);
    let mut second = RunUpdates::new();
    rt.md5_trigger_dying(boss, &mut second);
    assert_eq!(rt.entities.get(boss).unwrap().runtime.md5.as_ref().unwrap().atk, expected);
    assert!(second.updates.is_empty());
}

#[test]
fn defeat_line_matches_md5() {
    let (mut runner, boss) = battle();
    let alpha = player(&runner, "alpha");
    let rt = runner.runtime_mut();
    rt.entities.get_mut(boss).unwrap().runtime.hp = 0;
    let mut u = RunUpdates::new();
    rt.drain_plain_lethal_damage_into(alpha, boss, &mut u);
    assert!(messages(&u).contains(&"[1]被击败了"));
}

#[test]
fn icon_route_uses_puzzle_badge() {
    let rgba = crate::namerena::icon_render::render_icon_vec_from_name("md5@!");
    assert_eq!(rgba.len(), 1024);
    assert!(rgba.as_chunks::<4>().0.iter().any(|pixel| pixel[3] > 0));
}

/// 多目标实战推进不挂起，覆盖优先级链与反应链的组合。
#[test]
fn md5_battles_finish_with_seeded_opponents() {
    for seed in [2, 19, 37] {
        let config = default_custom_runtime_import_config().unwrap();
        let raw = format!("md5@!\n\nalpha\nbeta\ngamma\n\nseed:{seed}");
        let mut runner = RuntimeRunner::from_custom_mixed_namerena_raw(raw, config).unwrap();
        let out = runner.run_until_winner(20000);
        assert!(!out.guard_exhausted, "seed={seed}");
    }
}
