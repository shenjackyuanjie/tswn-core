//! TigerStar 的固定属性与主要技能。
use crate::runtime::combat::boss::tiger::ID;
use crate::runtime::combat::{EntityIdx, RunUpdates, RuntimeRunner, default_custom_runtime_import_config};

fn battle() -> (RuntimeRunner, EntityIdx) {
    let config = default_custom_runtime_import_config().unwrap();
    let runner = RuntimeRunner::from_custom_mixed_namerena_raw("TigerStar@!\n\nalpha\nbeta\n\nseed:1".into(), config).unwrap();
    let boss = runner.runtime().entities.iter().find(|(_, e)| e.template.name == ID).unwrap().0;
    (runner, boss)
}

#[test]
fn fixed_stats_match_squall_tier() {
    let (runner, boss) = battle();
    let entity = runner.runtime().entities.get(boss).unwrap();
    let r = &entity.runtime;
    assert_eq!(
        [r.attack, r.defense, r.speed, r.agility, r.magic, r.resistance, r.wisdom],
        [106, 106, 266, 106, 106, 106, 106]
    );
    assert_eq!(r.hp, 360);
    assert_eq!(entity.template.display_name, "豹星");
}

#[test]
fn grass_uses_its_line() {
    let (mut runner, boss) = battle();
    let rt = runner.runtime_mut();
    let mut u = RunUpdates::new();
    rt.tiger_grass(boss, &mut u);
    let messages: Vec<&str> = u.updates.iter().map(|update| update.message.as_ref()).collect();
    assert!(messages.iter().any(|message| message.contains("草你")));
}

#[test]
fn tiger_thanks_halves_charge_mp_gain() {
    let (mut runner, boss) = battle();
    let runtime = runner.runtime_mut();
    let mut updates = RunUpdates::new();
    runtime.tiger_thanks_leopard(boss, &mut updates);
    let marked = updates.updates.iter().find(|update| update.message == "[1]被拜谢").unwrap().target;
    let marked = EntityIdx(marked as u32);
    runtime.entities.get_mut(marked).unwrap().runtime.magic_point = 80;

    runtime.drain_plain_charge_skill_into(marked, &mut updates);

    assert_eq!(runtime.entities.get(marked).unwrap().runtime.magic_point, 96);
}

#[test]
fn masochist_sets_two_turns() {
    let (mut runner, boss) = battle();
    let rt = runner.runtime_mut();
    let mut u = RunUpdates::new();
    rt.tiger_masochist(boss, &mut u);
    assert_eq!(
        rt.entities
            .get(boss)
            .unwrap()
            .runtime
            .boss
            .as_deref()
            .and_then(|b| b.tiger.as_ref())
            .unwrap()
            .m_turns,
        2
    );
}

#[test]
fn buff_skill_uses_the_new_line() {
    let (mut runner, boss) = battle();
    let rt = runner.runtime_mut();
    let mut u = RunUpdates::new();
    rt.tiger_buff(boss, &mut u);
    let messages: Vec<&str> = u.updates.iter().map(|update| update.message.as_ref()).collect();
    assert!(messages.iter().any(|message| message.contains("我知道微弱的优势")));
}
