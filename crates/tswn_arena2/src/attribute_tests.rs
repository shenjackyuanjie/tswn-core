//! 智后新增势不能重抽原七围、HP或名字技能。
use crate::{Character, battle::Battle, momentum_from_raw};
#[test]
fn momentum_uses_full_range_and_is_inside_the_attribute_vector() {
    assert_eq!(momentum_from_raw(0), 36);
    assert_eq!(momentum_from_raw(63), 255);
    for n in 0..1000 {
        let c = Character::from_name(&format!("attribute{n}@team")).unwrap();
        assert_eq!(c.attrs.len(), 9);
        assert_eq!(c.attrs[7], u32::from(c.momentum));
        assert_eq!(c.attrs[8], c.hp as u32);
        assert!((36..=255).contains(&c.momentum));
    }
}
#[test]
fn inline_seed_and_explicit_seed_are_equivalent() {
    let a = Battle::from_raw("alpha\n\nbeta\nseed:fixed", "", 1000).unwrap();
    let b = Battle::from_raw("beta\n\nalpha", "fixed", 1000).unwrap();
    assert_eq!(a.weather_plan, b.weather_plan);
    assert_eq!(a.snapshot(), b.snapshot());
    assert!(Battle::from_raw("alpha\n\nbeta\nseed:fixed", "other", 1000).is_err());
    assert_eq!(Battle::from_raw("alpha\nbeta", "fixed", 1000).unwrap().snapshot(), b.snapshot());
}
