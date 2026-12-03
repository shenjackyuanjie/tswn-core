//! 通过实际逐回合入口复现误报冰冻及已学技能被过滤的问题。
use crate::{
    Character,
    battle::Battle,
    weather::{WeatherKind, WeatherPeriod},
};
#[test]
fn dodging_does_not_report_another_freeze_from_an_old_status() {
    let quiet = (0..10000)
        .map(|i| Character::from_name(&format!("quiet{i}@team")).unwrap())
        .find(|c| {
            (0..crate::skills::NAMES.len())
                .filter(|&id| crate::skills::is_active(id))
                .all(|id| c.skills.level(id) == Some(0))
        })
        .unwrap();
    let mut saw_dodge = false;
    for seed in 0..200 {
        let mut b = Battle::from_raw("a\n\nb", &seed.to_string(), 1000).unwrap();
        b.weather_plan.periods = vec![WeatherPeriod {
            start_round: 1,
            duration: 1000,
            kind: WeatherKind::Blizzard,
        }];
        let a = b.clone().choose_actor().unwrap();
        let t = 1 - a;
        b.members[a].character = quiet.clone();
        b.members[t].character.frozen_turns = 1;
        let frame = b.step().unwrap().unwrap();
        if frame.events.iter().any(|e| e.text.contains("回避")) {
            saw_dodge = true;
            assert_eq!(frame.snapshot.members[t].character.frozen_turns, 1);
            assert!(!frame.events.iter().any(|e| e.subject == t && e.text.contains("冰冻")));
        }
    }
    assert!(saw_dodge);
}

#[test]
fn learned_fire_without_the_two_old_whitelisted_skills_can_actually_cast() {
    let actor = (0..1000)
        .map(|i| Character::from_name(&format!("caster{i}@red")).unwrap())
        .find(|c| c.skills.level(0).unwrap() > 0 && c.skills.level(17) == Some(0) && c.skills.level(35) == Some(0))
        .unwrap();
    let mut cast = false;
    for seed in 0..100 {
        let mut b = Battle::from_raw(&format!("{}\n\ntarget@blue", actor.raw), &seed.to_string(), 500).unwrap();
        b.weather_plan.periods.clear();
        for _ in 0..50 {
            for m in &mut b.members {
                m.character.hp = 100000;
                m.character.frozen_turns = 0;
            }
            let f = b.step().unwrap().unwrap();
            if f.skill == Some(0) {
                cast = true;
                break;
            }
        }
        if cast {
            break;
        }
    }
    assert!(cast, "自然学会火球术的名字必须能从真实战斗入口施放火球术");
}
#[test]
fn fresh_dodge_never_adds_blizzard_freeze() {
    let mut b = Battle::from_raw("a\n\nb", "dodge", 1000).unwrap();
    b.weather_plan.periods = vec![WeatherPeriod {
        start_round: 1,
        duration: 1000,
        kind: WeatherKind::Blizzard,
    }];
    let mut misses = 0;
    for _ in 0..200 {
        for m in &mut b.members {
            m.character.hp = 100000;
            m.character.frozen_turns = 0;
        }
        let f = b.step().unwrap().unwrap();
        if f.skill.is_none() && f.events.iter().any(|e| e.text.contains("回避")) {
            misses += 1;
            assert!(f.snapshot.members.iter().all(|m| m.character.frozen_turns == 0));
        }
    }
    assert!(misses > 0);
}

#[test]
fn all_name_derived_active_skills_have_real_effects() {
    for id in (0..25).chain([35]) {
        let learned = (0..10000)
            .map(|i| Character::from_name(&format!("skill{i}@red")).unwrap())
            .find(|c| c.skills.level(id).unwrap_or(0) > 0)
            .unwrap();
        let mut effect = false;
        for seed in 0..64 {
            let mut b = Battle::from_raw("owner\nally\n\nfoe1\nfoe2", &seed.to_string(), 1000).unwrap();
            b.weather_plan.periods.clear();
            let a = b.members.iter().position(|m| m.character.name == "owner").unwrap();
            let ally = b.members.iter().position(|m| m.character.name == "ally").unwrap();
            b.members[a].character = learned.clone();
            for m in &mut b.members {
                m.character.hp = 10000;
                m.character.attrs[8] = 10000;
            }
            if id == 9 {
                b.members[a].character.hp = 50;
            }
            if id == 15 {
                b.members[ally].character.hp = 1;
            }
            if id == 16 {
                b.members[ally].character.hp = 0;
            }
            let targets = b.skill_targets(a, id);
            assert!(!targets.is_empty(), "skill={id}");
            let t = targets[0];
            let before = b.snapshot();
            let mut events = Vec::new();
            b.cast_skill(a, t, id, &mut events).unwrap();
            effect = match id {
                0..=8 | 10 | 14 | 17 | 35 => b.members.iter().zip(&before.members).any(|(x, y)| x.character.hp < y.character.hp),
                9 => b.members[a].character.hp > before.members[a].character.hp,
                11 => b.members[t].character.negative.charm_turns > 0,
                12 => b.members[t].character.positive.haste_turns > 0,
                13 => b.members[t].character.negative.slow_turns > 0,
                15 => b.members[ally].character.hp > 1,
                16 => b.members[ally].character.hp > 0,
                18 => b.members[a].character.positive.iron > 0,
                19 => b.members[a].character.positive.charge,
                20 => b.members[a].character.positive.accumulate,
                21 => b.members[a].character.pending_backstab.is_some(),
                22..=24 => b.members.len() > before.members.len(),
                _ => false,
            };
            if effect {
                break;
            }
        }
        assert!(effect, "技能{id}不能只输出文字，必须执行实际效果");
    }
}
#[test]
fn the_reported_ten_name_melee_uses_a_variety_of_active_skills() {
    let raw = "云剑狄卡敢\n白胡子\n1\n2\n3\n4\n5\n6\n史莱姆\n田一人";
    let mut kinds = std::collections::BTreeSet::new();
    let mut actions = 0;
    let mut casts = 0;
    for seed in 0..20 {
        let mut b = Battle::from_raw(raw, &seed.to_string(), 2000).unwrap();
        while !b.is_done() {
            let f = b.step().unwrap().unwrap();
            actions += 1;
            if let Some(id) = f.skill {
                kinds.insert(id);
                casts += 1;
            }
        }
    }
    assert!(kinds.len() >= 8, "{kinds:?}");
    assert!(casts * 10 > actions, "{casts}/{actions}");
}

#[test]
fn iron_absorption_never_creates_shield_or_freezes_on_zero_damage() {
    for shield in [0, 5] {
        let mut target = Character::from_name("protected").unwrap();
        target.positive.iron = 100;
        target.positive.shield = shield;
        let hp = target.hp;
        let r = crate::damage::apply(
            &mut target,
            crate::damage::DamageRequest {
                amount: 10,
                damage_type: crate::damage::DamageType::Physical,
                cause: crate::damage::DamageCause::BasicAttack,
                hostile: true,
                minimum_hp: 0,
            },
            Some(WeatherKind::Blizzard),
        );
        assert_eq!(r.actual, 0);
        assert!(!r.freeze_applied);
        assert_eq!(target.hp, hp);
        assert_eq!(target.positive.shield, shield);
    }
}

#[test]
fn sandstorm_evades_physical_and_spell_basics_in_both_entry_points() {
    for kind in [crate::damage::DamageType::Physical, crate::damage::DamageType::Spell] {
        for hostile in [false, true] {
            let mut c = Character::from_name("target").unwrap();
            let hp = c.hp;
            c.positive.shield = 5;
            let r = crate::damage::apply(
                &mut c,
                crate::damage::DamageRequest {
                    amount: 100,
                    damage_type: kind,
                    cause: crate::damage::DamageCause::BasicAttack,
                    hostile,
                    minimum_hp: 0,
                },
                Some(WeatherKind::Sandstorm),
            );
            assert!(r.weather_evaded);
            assert_eq!(c.hp, hp);
            assert_eq!(c.positive.shield, 5);
            assert!(!r.freeze_applied);
        }
        let mut b = Battle::from_raw("a\n\nb", "storm", 100).unwrap();
        b.weather_plan.periods = vec![WeatherPeriod {
            start_round: 1,
            duration: 100,
            kind: WeatherKind::Sandstorm,
        }];
        let hp = b.members[1].character.hp;
        let mut events = Vec::new();
        let hit = b.strike_power(0, 1, None, kind, 100000.0, 10000, true, &mut events).unwrap();
        assert_eq!(hit, 0);
        assert_eq!(b.members[1].character.hp, hp);
        assert!(events.iter().any(|e| e.text.contains("回避")));
        assert!(events.iter().all(|e| e.damage.unwrap_or(0) == 0));
    }
}
