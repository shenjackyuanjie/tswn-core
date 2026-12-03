//! 验证真实名字输入、通用武器差值与带装备的确定性战斗。
use crate::{Character, battle::Battle};
#[test]
fn weapon_always_uses_the_holder_team_and_discards_its_own_team() {
    let implicit = Character::from_name("1@1+剑").unwrap();
    let explicit = Character::from_name("1@1+剑@1").unwrap();
    assert_eq!(implicit, explicit);
    assert_eq!(implicit.raw, "1@1+剑@1");
    assert_eq!(implicit.name, "1");
    assert_eq!(implicit.team, "1");
    assert_eq!(Character::from_name("1+剑").unwrap().weapon.unwrap().name, "剑@1");
    assert_eq!(Character::from_name("1@1+剑@别队").unwrap(), explicit);
    assert_eq!(Character::from_name("1@1+剑@2").unwrap().raw, "1@1+剑@1");
}
#[test]
fn weapon_delta_is_the_total_difference_from_the_same_unarmed_name() {
    let base = Character::from_name("名字@普通队").unwrap();
    let mut changed = 0;
    for i in 0..128 {
        let equipped = Character::from_name(&format!("名字@普通队+武器{i}")).unwrap();
        let weapon = equipped.weapon.as_ref().unwrap();
        assert_eq!(weapon.base_attrs, base.attrs);
        assert_eq!(equipped.momentum, base.momentum);
        assert_eq!(weapon.attr_delta[7], 0);
        for j in 0..9 {
            assert_eq!(weapon.attr_delta[j], equipped.attrs[j] as i32 - base.attrs[j] as i32);
        }
        if equipped.attrs != base.attrs {
            changed += 1;
        }
        assert_eq!(equipped.hp, equipped.attrs[8] as i32);
    }
    assert!(changed > 100);
}
#[test]
fn old_builtin_weapon_names_use_the_ordinary_build_path() {
    let base = Character::from_name("ordinary").unwrap();
    for name in ["剁手刀", "桂月奖杯", "玄月奖杯", "死亡笔记", "属性修改器", "saber!"] {
        let equipped = Character::from_name(&format!("ordinary+{name}")).unwrap();
        assert_eq!(equipped.name, base.name);
        assert_eq!(equipped.weapon.as_ref().unwrap().name, format!("{name}@ordinary"));
        assert_eq!(equipped.skills.order(), base.skills.order());
        assert_ne!(equipped.attrs, base.attrs);
    }
}
#[test]
fn scaling_preserves_the_actual_weapon_difference() {
    let mut c = Character::from_name("1@1+剑").unwrap();
    c.scale_combat_attrs(3, 4);
    c.scale_max_hp(1, 2);
    let weapon = c.weapon.as_ref().unwrap();
    for i in 0..9 {
        assert_eq!(weapon.attr_delta[i], c.attrs[i] as i32 - weapon.base_attrs[i] as i32);
    }
}
#[test]
fn same_names_with_different_weapons_have_stable_order_and_battle_results() {
    let mut a = Battle::from_raw("1@1+剑\n1@1+弓\n\n2@2+刀", "fixed", 1000).unwrap();
    let mut b = Battle::from_raw("2@2+刀@2\n\n1@1+弓@1\n1@1+剑@1", "fixed", 1000).unwrap();
    assert_eq!(a.weather_plan, b.weather_plan);
    assert_eq!(a.snapshot(), b.snapshot());
    while !a.is_done() {
        assert_eq!(a.step().unwrap(), b.step().unwrap());
    }
    assert!(b.is_done());
}
#[test]
fn oversized_weapon_input_is_rejected_without_a_partial_build() {
    assert!(Character::from_name(&format!("1@1+{}", "刃".repeat(86))).is_err());
    assert!(Character::from_name("1@1+").unwrap().weapon.is_none());
}
