//! 验证名字顺序不影响排程、势只影响密度，以及天气的真实伤害和状态边界。
use crate::{
    Character,
    battle::Battle,
    combat,
    damage::{DamageCause, DamageRequest, DamageType, apply, skill_can_hit},
    rng::Random,
    weather::{WeatherKind, WeatherPeriod, WeatherPlan},
};
fn teams() -> Vec<Vec<Character>> {
    [vec!["alpha@red", "beta@red"], vec!["gamma@blue", "delta@blue"]]
        .into_iter()
        .map(|g| g.into_iter().map(|n| Character::from_name(n).unwrap()).collect())
        .collect()
}
#[test]
fn schedule_is_seeded_and_invariant_to_member_and_team_order() {
    let a = teams();
    let mut b = a.clone();
    for g in &mut b {
        g.reverse();
    }
    b.reverse();
    let plan = WeatherPlan::generate(&a, "same", 2000).unwrap();
    assert_eq!(plan, WeatherPlan::generate(&b, "same", 2000).unwrap());
    assert_ne!(plan.periods, WeatherPlan::generate(&a, "other", 2000).unwrap().periods);
    let moved = vec![vec![a[0][0].clone(), a[1][0].clone()], vec![a[0][1].clone(), a[1][1].clone()]];
    assert_ne!(plan.periods, WeatherPlan::generate(&moved, "same", 2000).unwrap().periods);
}
#[test]
fn all_names_after_the_first_256_bytes_still_affect_schedule() {
    let mut a = vec![Vec::new(), Vec::new()];
    for i in 0..20 {
        a[i % 2].push(
            Character::from_name(&format!(
                "long-name-{i:03}-abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyz@team"
            ))
            .unwrap(),
        );
    }
    for p in a.iter_mut().flatten() {
        p.momentum = 128;
    }
    let mut b = a.clone();
    b[1][9] = Character::from_name("long-name-999-changed-only-the-last-member@team").unwrap();
    b[1][9].momentum = 128;
    assert_ne!(
        WeatherPlan::generate(&a, "seed", 2000).unwrap().periods,
        WeatherPlan::generate(&b, "seed", 2000).unwrap().periods
    );
}
#[test]
fn maximum_momentum_controls_density_but_not_type_or_duration_stream() {
    let mut low = teams();
    for p in low.iter_mut().flatten() {
        p.momentum = 36;
    }
    let mut high = low.clone();
    high[0][0].momentum = 255;
    let a = WeatherPlan::generate(&low, "same", 5000).unwrap();
    let b = WeatherPlan::generate(&high, "same", 5000).unwrap();
    assert!(b.periods.len() > a.periods.len() * 2);
    assert_eq!(a.distribution, b.distribution);
    for (x, y) in a.periods.iter().zip(&b.periods).take(a.periods.len() - 1) {
        assert_eq!((x.kind, x.duration), (y.kind, y.duration));
    }
    let mut others = high.clone();
    for p in others.iter_mut().flatten() {
        p.momentum = 200;
    }
    others[0][0].momentum = 255;
    assert_eq!(b, WeatherPlan::generate(&others, "same", 5000).unwrap());
}
#[test]
fn period_boundaries_never_overlap_and_have_no_extra_weather() {
    let p = WeatherPlan::generate(&teams(), "bounds", 1000).unwrap();
    assert_eq!(p.at(0), None);
    assert_eq!(p.at(1001), None);
    for event in &p.periods {
        assert_eq!(p.at(event.start_round), Some(event.kind));
        assert_eq!(p.at(event.start_round + event.duration), None);
        assert!((1..=4).contains(&event.duration));
    }
    assert!(p.periods.windows(2).all(|w| w[0].start_round + w[0].duration < w[1].start_round));
    assert!(WeatherPlan::generate(&teams(), "bad", 0).is_err());
}
#[test]
fn storm_misses_hostile_skills_but_preserves_friendly_skills_and_existing_damage() {
    assert!(!skill_can_hit(Some(WeatherKind::Sandstorm), true));
    assert!(skill_can_hit(Some(WeatherKind::Sandstorm), false));
    let mut c = Character::from_name("target").unwrap();
    let hp = c.hp;
    let r = apply(
        &mut c,
        DamageRequest {
            amount: 20,
            damage_type: DamageType::Spell,
            cause: DamageCause::Skill(17),
            hostile: true,
            minimum_hp: 0,
        },
        Some(WeatherKind::Sandstorm),
    );
    assert!(r.weather_evaded);
    assert_eq!(c.hp, hp);
    let reflected = apply(
        &mut c,
        DamageRequest {
            amount: 20,
            damage_type: DamageType::Physical,
            cause: DamageCause::Reflection,
            hostile: true,
            minimum_hp: 0,
        },
        Some(WeatherKind::Sandstorm),
    );
    assert!(reflected.weather_evaded);
    assert_eq!(reflected.actual, 0);
    for cause in [DamageCause::BasicAttack, DamageCause::Ongoing] {
        let r = apply(
            &mut c,
            DamageRequest {
                amount: 20,
                damage_type: DamageType::Spell,
                cause,
                hostile: true,
                minimum_hp: 0,
            },
            Some(WeatherKind::Sandstorm),
        );
        assert_eq!(r.actual, if cause == DamageCause::BasicAttack { 0 } else { 20 });
        assert_eq!(r.weather_evaded, cause == DamageCause::BasicAttack);
    }
}
#[test]
fn blizzard_freezes_both_damage_types_only_after_real_positive_damage() {
    for kind in [DamageType::Physical, DamageType::Spell] {
        let mut c = Character::from_name("target").unwrap();
        let zero = apply(
            &mut c,
            DamageRequest {
                amount: 0,
                damage_type: kind,
                cause: DamageCause::Ongoing,
                hostile: true,
                minimum_hp: 0,
            },
            Some(WeatherKind::Blizzard),
        );
        assert!(!zero.freeze_applied);
        assert_eq!(c.frozen_turns, 0);
        let r = apply(
            &mut c,
            DamageRequest {
                amount: 1,
                damage_type: kind,
                cause: DamageCause::Ongoing,
                hostile: true,
                minimum_hp: 0,
            },
            Some(WeatherKind::Blizzard),
        );
        assert!(r.freeze_applied);
        assert_eq!(c.frozen_turns, 1);
    }
}
fn battle() -> Battle {
    Battle::new(
        vec![vec!["fighter0@team".into(), "ally@team".into()], vec!["enemy@other".into()]],
        "battle",
        1000,
    )
    .unwrap()
}
#[test]
fn weather_gates_cleanse_but_not_ally_haste_or_revive() {
    let mut b = battle();
    b.weather_plan.periods = vec![WeatherPeriod {
        start_round: 1,
        duration: 3,
        kind: WeatherKind::Sandstorm,
    }];
    let a = b.members.iter().position(|m| m.character.name == "fighter0").unwrap();
    let ally = b.members.iter().position(|m| m.character.name == "ally").unwrap();
    let foe = b.members.iter().position(|m| m.character.name == "enemy").unwrap();
    assert!(!b.skill_can_hit(a, foe, 17).unwrap());
    assert!(b.skill_can_hit(a, ally, 12).unwrap());
    b.members[ally].character.hp = 0;
    assert!(b.skill_can_hit(a, ally, 16).unwrap());
    assert!(b.deal_damage(a, foe, 10, DamageType::Physical, DamageCause::Skill(0)).is_err());
}
#[test]
fn sacrifice_keeps_self_damage_in_storm_and_freezes_self_in_blizzard() {
    for weather in [WeatherKind::Sandstorm, WeatherKind::Blizzard] {
        let mut actor = (0..1000)
            .map(|i| Character::from_name(&format!("fighter{i}@team")).unwrap())
            .find(|c| c.skills.level(crate::skills::SACRIFICE).unwrap_or(0) > 0)
            .unwrap();
        actor.hp = 2;
        actor.attrs[0] = 10000;
        let mut target = Character::from_name("target").unwrap();
        let hp = target.hp;
        let r = combat::sacrifice_with_weather(&mut actor, &mut target, &mut Random::new(b"hit"), Some(weather), true).unwrap();
        assert_eq!(r.self_hp, 1);
        assert_eq!(r.self_damage, 1);
        if weather == WeatherKind::Sandstorm {
            assert_eq!(target.hp, hp);
            assert!(r.weather_evaded);
        } else {
            assert!(r.self_frozen);
            assert_eq!(actor.frozen_turns, 1);
        }
    }
}
#[test]
fn frozen_action_is_skipped_once_and_ordered_battles_have_identical_results() {
    let mut a = battle();
    let mut b = Battle::new(
        vec![vec!["enemy@other".into()], vec!["ally@team".into(), "fighter0@team".into()]],
        "battle",
        1000,
    )
    .unwrap();
    assert_eq!(a.snapshot(), b.snapshot());
    assert_eq!(a.weather_plan, b.weather_plan);
    let actor = a.members.iter().position(|m| m.character.name == "fighter0").unwrap();
    let foe = a.members.iter().position(|m| m.character.name == "enemy").unwrap();
    for _ in 0..20 {
        let x = a.begin_action(actor).unwrap();
        let y = b.begin_action(actor).unwrap();
        assert_eq!(x, y);
        if x && a.members[foe].character.hp > 0 {
            assert_eq!(a.sacrifice(actor, foe), b.sacrifice(actor, foe));
        }
        assert_eq!(a.snapshot(), b.snapshot());
        if a.members[foe].character.hp <= 0 {
            break;
        }
        a.advance_round().unwrap();
        b.advance_round().unwrap();
    }
    a.members[actor].character.frozen_turns = 1;
    assert!(!a.begin_action(actor).unwrap());
    assert!(a.begin_action(actor).unwrap());
}
