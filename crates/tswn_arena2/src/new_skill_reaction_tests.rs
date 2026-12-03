//! 通过完整战斗伤害入口检查被动反应、到期与不可净化的回血。
use crate::{
    PositiveEffects,
    battle::Battle,
    damage::{DamageCause, DamageType},
    skills,
    weather::{WeatherKind, WeatherPeriod},
};
fn arena(seed: u32) -> Battle {
    let mut b = Battle::from_raw("a@red\n\nb@blue", &seed.to_string(), 1000).unwrap();
    b.weather_plan.periods.clear();
    for m in &mut b.members {
        m.character.hp = 1000;
        m.character.attrs[8] = 1000;
        for id in 0..skills::SKILL_CAPACITY {
            m.character.skills.set_level(id, 0);
        }
    }
    b
}
fn arm(b: &mut Battle, id: usize, charged: bool) {
    b.members[id].character.skills.set_level(skills::TRAP, 128);
    b.members[id].character.positive.charge = charged;
    b.cast_skill(id, id, skills::TRAP, &mut Vec::new()).unwrap();
}
#[test]
fn trap_is_consumed_once_and_requires_rearming() {
    let mut b = arena(1);
    arm(&mut b, 1, false);
    for _ in 0..12 {
        assert_eq!(
            b.deal_damage(0, 1, 10, DamageType::Physical, DamageCause::BasicAttack).unwrap().actual,
            10
        );
    }
    assert_eq!(b.members[0].character.hp, 990);
    assert_eq!(b.members[1].character.hp, 880);
    assert_eq!(b.members[1].character.positive.trap_actions, 0);
    assert_eq!(b.members[1].character.positive.trap_damage_multiplier, 0);
    arm(&mut b, 1, false);
    b.deal_damage(0, 1, 10, DamageType::Physical, DamageCause::BasicAttack).unwrap();
    assert_eq!(b.members[0].character.hp, 980);
    arm(&mut b, 1, false);
    assert!(b.begin_action(1).unwrap());
    b.deal_damage(0, 1, 10, DamageType::Physical, DamageCause::BasicAttack).unwrap();
    assert_eq!(b.members[0].character.hp, 980);
}
#[test]
fn charged_trap_fires_once_for_triple_actual_damage() {
    let mut b = arena(22);
    arm(&mut b, 1, true);
    b.members[1].character.positive.charge = false;
    b.deal_damage(0, 1, 10, DamageType::Physical, DamageCause::BasicAttack).unwrap();
    assert_eq!(b.members[0].character.hp, 970);
    assert_eq!(b.members[1].character.hp, 990);
    assert_eq!(b.members[1].character.positive.trap_actions, 0);
    b.deal_damage(0, 1, 10, DamageType::Physical, DamageCause::BasicAttack).unwrap();
    assert_eq!(b.members[0].character.hp, 970);
    let mut lethal = arena(23);
    arm(&mut lethal, 1, true);
    lethal.members[1].character.hp = 7;
    lethal.deal_damage(0, 1, 100, DamageType::Spell, DamageCause::BasicAttack).unwrap();
    assert_eq!(lethal.members[0].character.hp, 979);
    assert_eq!(lethal.members[1].character.hp, 0);
}

#[test]
fn charged_trap_survives_until_third_real_action() {
    let mut b = arena(2);
    arm(&mut b, 1, true);
    b.members[1].character.positive.charge = false;
    b.members[1].character.frozen_turns = 1;
    assert!(!b.begin_action(1).unwrap());
    assert_eq!(b.members[1].character.positive.trap_actions, 3);
    for expected in [2, 1, 0] {
        assert!(b.begin_action(1).unwrap());
        assert_eq!(b.members[1].character.positive.trap_actions, expected);
    }
}
#[test]
fn fatal_damage_still_triggers_trap_with_actual_lost_hp() {
    let mut b = arena(3);
    arm(&mut b, 1, false);
    b.members[1].character.hp = 13;
    let mut events = Vec::new();
    let r = b
        .deal_damage_with_events(0, 1, 200, DamageType::Spell, DamageCause::BasicAttack, &mut events)
        .unwrap();
    assert_eq!(r.actual, 13);
    assert_eq!(b.members[1].character.hp, 0);
    assert_eq!(b.members[0].character.hp, 987);
    assert!(events.iter().any(|e| e.skill == Some(skills::TRAP) && e.text.contains("的陷阱生效")));
}
#[test]
fn trap_echo_is_not_doubled_or_absorbed_twice() {
    let mut b = arena(4);
    arm(&mut b, 1, false);
    b.weather_plan.periods = vec![WeatherPeriod {
        start_round: 1,
        duration: 100,
        kind: WeatherKind::HurricanePhysical,
    }];
    b.members[0].character.positive.iron = 999;
    b.members[0].character.positive.shield = 999;
    let r = b.deal_damage(0, 1, 10, DamageType::Physical, DamageCause::BasicAttack).unwrap();
    assert_eq!(r.actual, 20);
    assert_eq!(b.members[0].character.hp, 980);
    assert_eq!(b.members[0].character.positive.shield, 999);
}
#[test]
fn trap_and_reflection_cannot_trigger_another_trap() {
    let mut b = arena(5);
    arm(&mut b, 0, false);
    arm(&mut b, 1, false);
    for cause in [DamageCause::Trap, DamageCause::Reflection] {
        let mut events = Vec::new();
        b.deal_damage_with_events(0, 1, 7, DamageType::Physical, cause, &mut events).unwrap();
        assert!(!events.iter().any(|e| e.skill == Some(skills::TRAP)));
    }
    let mut events = Vec::new();
    b.deal_damage_with_events(0, 1, 7, DamageType::Physical, DamageCause::BasicAttack, &mut events)
        .unwrap();
    assert_eq!(events.iter().filter(|e| e.skill == Some(skills::TRAP)).count(), 1);
}
#[test]
fn trap_and_counter_both_trigger_for_one_hit() {
    let mut b = arena(6);
    arm(&mut b, 1, false);
    b.members[1].character.skills.set_level(skills::COUNTER, 128);
    let mut events = Vec::new();
    b.deal_damage_with_events(0, 1, 10, DamageType::Physical, DamageCause::BasicAttack, &mut events)
        .unwrap();
    assert!(events.iter().any(|e| e.skill == Some(skills::TRAP)));
    assert!(events.iter().any(|e| e.skill == Some(skills::COUNTER)));
}
#[test]
fn enrage_is_consumed_by_one_unfrozen_action_and_can_be_purified() {
    let mut b = arena(7);
    b.members[1].character.skills.set_level(skills::ENRAGE, 128);
    let mut events = Vec::new();
    b.deal_damage_with_events(0, 1, 1, DamageType::Physical, DamageCause::BasicAttack, &mut events)
        .unwrap();
    assert!(b.members[1].character.positive.enraged);
    assert!(events.iter().any(|e| e.text.ends_with("被激怒")));
    assert!(events.iter().any(|e| e.text.ends_with("进入愤怒状态")));
    b.members[1].character.frozen_turns = 1;
    assert!(!b.begin_action(1).unwrap());
    assert!(b.members[1].character.positive.enraged);
    let before = b.members[1].character.clone();
    assert!(b.begin_action(1).unwrap());
    assert!(b.members[1].character.is_charged());
    assert_eq!(b.members[1].character.attack_multiplier(), 3.0);
    b.tick_statuses(1, &before);
    assert!(!b.members[1].character.is_charged());
    assert!(!b.members[1].character.positive.enraged);
    let mut cleared = false;
    for seed in 0..64 {
        let mut c = arena(seed);
        c.members[0].character.skills.set_level(17, 128);
        c.members[0].character.attrs[4] = 200;
        c.members[1].character.skills.set_level(skills::ENRAGE, 128);
        let r = c.purify(0, 1).unwrap();
        if r.damage.actual > 0 {
            assert!(!c.members[1].character.positive.enraged);
            assert!(!c.members[1].character.positive.rage_active);
            cleared = true;
            break;
        }
    }
    assert!(cleared);
}
#[test]
fn purification_does_not_prevent_the_trap_from_firing_on_that_hit() {
    let mut hit = false;
    for seed in 0..64 {
        let mut b = arena(seed);
        arm(&mut b, 1, false);
        b.members[0].character.skills.set_level(17, 128);
        let hp = b.members[0].character.hp;
        let mut events = Vec::new();
        let r = b.purify_with_events(0, 1, &mut events).unwrap();
        if r.damage.actual > 0 {
            assert_eq!(b.members[0].character.hp, hp - r.damage.actual);
            assert!(events.iter().any(|e| e.skill == Some(skills::TRAP)));
            assert_eq!(b.members[1].character.positive.trap_actions, 0);
            hit = true;
            break;
        }
    }
    assert!(hit);
}
#[test]
fn assault_recovers_twice_and_survives_purification() {
    let mut tested = false;
    for seed in 0..64 {
        let mut b = arena(seed);
        b.members[0].character.skills.set_level(skills::ASSAULT, 128);
        let before = b.members[1].character.hp;
        b.cast_skill(0, 1, skills::ASSAULT, &mut Vec::new()).unwrap();
        let lost = before - b.members[1].character.hp;
        if lost <= 0 {
            continue;
        }
        let recovery = b.members[1].character.assault_heals.clone();
        assert_eq!(recovery.len(), 1);
        let amount = lost / 3 + i32::from(lost % 3 != 0);
        assert_eq!(recovery[0].amount, amount);
        b.members[0].character.skills.set_level(17, 128);
        b.members[0].character.attrs[4] = 200;
        b.members[1].character.positive.charge = true;
        let mut purified = false;
        for _ in 0..64 {
            let r = b.purify(0, 1).unwrap();
            if r.damage.actual > 0 {
                purified = true;
                break;
            }
        }
        assert!(purified);
        assert_eq!(b.members[1].character.positive, PositiveEffects::default());
        assert_eq!(b.members[1].character.assault_heals, recovery);
        b.members[1].character.clear_negative();
        assert_eq!(b.members[1].character.assault_heals, recovery);
        let hp = b.members[1].character.hp;
        b.tick_assault_recovery(1, &mut Vec::new());
        assert_eq!(b.members[1].character.hp, (hp + amount).min(1000));
        assert_eq!(b.members[1].character.assault_heals[0].remaining, 1);
        b.tick_assault_recovery(1, &mut Vec::new());
        assert_eq!(b.members[1].character.hp, (hp + amount * 2).min(1000));
        assert!(b.members[1].character.assault_heals.is_empty());
        tested = true;
        break;
    }
    assert!(tested);
}
#[test]
fn assault_recovery_does_not_revive_dead_targets() {
    let mut b = arena(8);
    b.members[1].character.assault_heals.push(crate::status::DelayedRecovery {
        amount: 10,
        remaining: 2,
    });
    b.members[1].character.hp = 0;
    b.tick_assault_recovery(1, &mut Vec::new());
    assert_eq!(b.members[1].character.hp, 0);
}
#[test]
fn mutual_trap_kill_finishes_the_frame_as_a_draw() {
    let mut saw = false;
    for seed in 0..64 {
        let mut b = arena(seed);
        let a = b.clone().choose_actor().unwrap();
        let t = 1 - a;
        b.members[a].character.hp = 13;
        b.members[t].character.hp = 13;
        b.members[a].character.attrs[0] = 10000;
        b.members[t].character.positive.trap_actions = 1;
        let f = b.step().unwrap().unwrap();
        if b.members.iter().all(|m| m.character.hp == 0) {
            assert!(f.done);
            assert_eq!(f.winner_team, None);
            saw = true;
            break;
        }
    }
    assert!(saw);
}

#[test]
fn a_single_use_trap_and_counter_do_not_repeat_without_rearming() {
    let mut b = arena(20);
    arm(&mut b, 1, false);
    b.members[1].character.skills.set_level(skills::COUNTER, 128);
    let mut events = Vec::new();
    for _ in 0..6 {
        b.deal_damage_with_events(0, 1, 1, DamageType::Physical, DamageCause::BasicAttack, &mut events)
            .unwrap();
    }
    assert_eq!(events.iter().filter(|e| e.skill == Some(skills::TRAP)).count(), 1);
    assert_eq!(events.iter().filter(|e| e.skill == Some(skills::COUNTER)).count(), 1);
}
#[test]
fn an_existing_trap_still_fires_in_bad_weather_without_recasting() {
    for weather in [WeatherKind::Sandstorm, WeatherKind::Downpour] {
        let mut b = arena(21);
        arm(&mut b, 1, false);
        b.weather_plan.periods = vec![WeatherPeriod {
            start_round: 1,
            duration: 100,
            kind: weather,
        }];
        b.deal_damage(0, 1, 10, DamageType::Spell, DamageCause::Ongoing).unwrap();
        assert_eq!(b.members[0].character.hp, 990);
        assert_eq!(b.members[1].character.hp, 990);
    }
}
