//! 检查新天气的实际伤害、禁技边界与无SP行动分配。
use crate::{
    Character,
    battle::Battle,
    combat,
    damage::{self, DamageCause, DamageRequest, DamageType},
    purify,
    rng::Random,
    weather::{WeatherKind, WeatherPeriod, WeatherPlan},
};

fn battle() -> Battle { Battle::from_raw("alpha@red\n\nbeta@blue", "weather-actions", 1000).unwrap() }
fn learned(skill: usize) -> Character {
    (0..1000)
        .map(|i| Character::from_name(&format!("learner{i}@test")).unwrap())
        .find(|c| c.skills.level(skill).unwrap() > 0)
        .unwrap()
}
#[test]
fn hurricane_doubles_only_its_fixed_damage_type_before_absorption() {
    for weather in [WeatherKind::HurricanePhysical, WeatherKind::HurricaneSpell] {
        for kind in [DamageType::Physical, DamageType::Spell] {
            for cause in [
                DamageCause::BasicAttack,
                DamageCause::Skill(17),
                DamageCause::Ongoing,
                DamageCause::Reflection,
            ] {
                let mut target = Character::from_name("target").unwrap();
                target.positive.shield = 3;
                target.positive.iron = 2;
                let result = damage::apply(
                    &mut target,
                    DamageRequest {
                        amount: 10,
                        damage_type: kind,
                        cause,
                        hostile: true,
                        minimum_hp: 0,
                    },
                    Some(weather),
                );
                let expected = if weather.boosted_damage() == Some(kind) { 20 } else { 10 };
                assert_eq!(result.attempted, expected);
                assert_eq!(result.actual, expected - 5);
                assert_eq!(target.positive.shield, 0);
            }
        }
    }
}
#[test]
fn hurricane_choice_is_reproducible_and_constant_through_each_period() {
    let a = battle();
    let b = Battle::from_raw("beta@blue\n\nalpha@red", "weather-actions", 1000).unwrap();
    assert_eq!(a.weather_plan, b.weather_plan);
    for kind in [
        WeatherKind::HurricanePhysical,
        WeatherKind::HurricaneSpell,
        WeatherKind::Downpour,
    ] {
        assert!(a.weather_plan.periods.iter().any(|p| p.kind == kind));
    }
    for period in &a.weather_plan.periods {
        for round in period.start_round..period.start_round + period.duration {
            assert_eq!(a.weather_plan.at(round), Some(period.kind));
        }
    }
    let groups = vec![vec![a.members[0].character.clone()], vec![a.members[1].character.clone()]];
    assert_eq!(a.weather_plan, WeatherPlan::generate(&groups, "weather-actions", 1000).unwrap());
}
#[test]
fn rain_rejects_manual_skills_before_health_or_random_state_changes() {
    let mut target = Character::from_name("target").unwrap();
    let before = target.clone();
    let mut actor = learned(17);
    let mut rng = Random::new(b"rain");
    let mut expected = rng.clone();
    assert!(purify::resolve(&actor, &mut target, &mut rng, Some(WeatherKind::Downpour), true).is_err());
    actor = learned(35);
    let own_before = actor.clone();
    assert!(combat::sacrifice_with_weather(&mut actor, &mut target, &mut rng, Some(WeatherKind::Downpour), true).is_err());
    assert_eq!(actor, own_before);
    assert_eq!(target, before);
    assert_eq!(rng.byte(), expected.byte());
    let mut b = battle();
    b.weather_plan.periods = vec![WeatherPeriod {
        start_round: 1,
        duration: 100,
        kind: WeatherKind::Downpour,
    }];
    assert!(!b.skill_can_hit(0, 1, 17).unwrap());
    assert!(!b.skill_can_hit(0, 0, 12).unwrap());
    assert!(b.deal_damage(0, 1, 10, DamageType::Spell, DamageCause::Skill(17)).is_err());
    assert_eq!(
        b.deal_damage(0, 1, 10, DamageType::Spell, DamageCause::BasicAttack).unwrap().actual,
        10
    );
}
#[test]
fn automatic_rain_actions_are_basic_attacks_and_skills_resume_after_rain() {
    let mut b = battle();
    for member in &mut b.members {
        member.character = learned(17);
        member.character.hp = 100000;
    }
    b.weather_plan.periods = vec![WeatherPeriod {
        start_round: 1,
        duration: 20,
        kind: WeatherKind::Downpour,
    }];
    for _ in 0..20 {
        let frame = b.step().unwrap().unwrap();
        assert!(frame.skill.is_none());
        assert!(frame.events[0].text.contains("发起"));
    }
    assert_eq!(b.weather(), None);
    assert!((0..200).any(|_| b.step().unwrap().unwrap().skill.is_some()));
}
#[test]
fn direct_action_draws_follow_speed_weights_and_exclude_dead_characters() {
    let mut b = battle();
    b.members[0].character.attrs[2] = 0;
    b.members[1].character.attrs[2] = 480;
    let mut same = b.clone();
    let mut count = [0; 2];
    for _ in 0..20000 {
        let id = b.choose_actor().unwrap();
        assert_eq!(Some(id), same.choose_actor());
        count[id] += 1;
    }
    assert!((3600..4400).contains(&count[0]), "{count:?}");
    b.members[1].character.hp = 0;
    for _ in 0..100 {
        assert_eq!(b.choose_actor(), Some(0));
    }
    b.members[0].character.hp = 0;
    assert_eq!(b.choose_actor(), None);
}
