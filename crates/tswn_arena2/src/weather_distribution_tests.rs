//! 验证天气池和占比由完整阵容生成，与seed、势和查询长度隔离。
use crate::{
    Character,
    weather::{WEATHER_CAPACITY, WeatherPlan},
};
fn groups() -> Vec<Vec<Character>> {
    [vec!["alpha@red", "beta@red"], vec!["gamma@blue", "delta@blue"]]
        .into_iter()
        .map(|team| team.into_iter().map(|raw| Character::from_name(raw).unwrap()).collect())
        .collect()
}
#[test]
fn changing_seed_changes_schedule_but_preserves_weather_pool_and_shares() {
    let roster = groups();
    let baseline = WeatherPlan::generate(&roster, "", 5000).unwrap();
    let mut different = false;
    for seed in ["0", "another seed", "中文种子"] {
        let plan = WeatherPlan::generate(&roster, seed, 5000).unwrap();
        assert_eq!(plan.distribution, baseline.distribution);
        different |= plan.periods != baseline.periods;
    }
    assert!(different);
    assert_eq!(
        baseline.distribution,
        WeatherPlan::generate(&roster, "", 30).unwrap().distribution
    );
}
#[test]
fn changing_order_preserves_pool_shares_and_the_complete_schedule() {
    let roster = groups();
    let mut reversed = roster.clone();
    reversed.reverse();
    for team in &mut reversed {
        team.reverse();
    }
    assert_eq!(
        WeatherPlan::generate(&roster, "fixed", 5000).unwrap(),
        WeatherPlan::generate(&reversed, "fixed", 5000).unwrap()
    );
}
#[test]
fn momentum_changes_frequency_without_changing_shares() {
    let mut low = groups();
    for c in low.iter_mut().flatten() {
        c.momentum = 36;
    }
    let mut high = low.clone();
    high[1][1].momentum = 255;
    let a = WeatherPlan::generate(&low, "fixed", 5000).unwrap();
    let b = WeatherPlan::generate(&high, "fixed", 5000).unwrap();
    assert_eq!(a.distribution, b.distribution);
    assert!(b.periods.len() > a.periods.len() * 2);
    for (x, y) in a.periods.iter().zip(&b.periods).take(a.periods.len() - 1) {
        assert_eq!((x.kind, x.duration), (y.kind, y.duration));
    }
}
#[test]
fn only_roster_selected_weather_is_scheduled_and_shares_sum_to_one() {
    let mut subset = false;
    let mut mixed = false;
    let mut distinct = std::collections::BTreeSet::new();
    for index in 0..64 {
        let mut roster = groups();
        roster[0][0] = Character::from_name(&format!("variant{index}@red")).unwrap();
        let plan = WeatherPlan::generate(&roster, "fixed", 1000).unwrap();
        assert_eq!(plan.distribution.iter().map(|s| u32::from(s.basis_points)).sum::<u32>(), 10000);
        let count = plan.distribution.iter().filter(|s| s.basis_points > 0).count();
        assert!((1..=4).contains(&count));
        subset |= count < 4;
        mixed |= count > 1;
        for period in &plan.periods {
            assert!(
                plan.distribution
                    .iter()
                    .any(|share| share.id == period.kind.id() && share.basis_points > 0)
            );
            assert!(period.kind.id() < WEATHER_CAPACITY);
        }
        distinct.insert(plan.distribution.iter().map(|s| s.basis_points).collect::<Vec<_>>());
    }
    assert!(subset && mixed);
    assert!(distinct.len() > 16);
}
#[test]
fn participants_beyond_256_bytes_affect_shares_even_below_maximum_momentum() {
    let mut roster = vec![Vec::new(), Vec::new()];
    for i in 0..20 {
        let mut c = Character::from_name(&format!(
            "long-name-{i}-abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyz@team"
        ))
        .unwrap();
        c.momentum = 36;
        roster[i % 2].push(c);
    }
    roster[0][0].momentum = 255;
    let before = WeatherPlan::generate(&roster, "fixed", 1000).unwrap();
    let mut changed = false;
    for index in 0..16 {
        let mut candidate = roster.clone();
        let last = &mut candidate[1][9];
        last.name = format!("changed-last-{index}");
        last.raw = format!("{}@{}", last.name, last.team);
        let after = WeatherPlan::generate(&candidate, "fixed", 1000).unwrap();
        assert_eq!(before.max_momentum, after.max_momentum);
        changed |= before.distribution != after.distribution;
    }
    assert!(changed);
}
