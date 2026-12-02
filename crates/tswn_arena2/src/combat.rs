//! 舍身攻击独立结算；选招和熟练度概率由 SkillSet::select 处理。
use crate::{Character, rng::Random, skills::SACRIFICE};
use serde::Serialize;
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SacrificeOutcome {
    pub skill_id: usize,
    pub self_damage: i32,
    pub target_base_damage: i32,
    pub target_damage: i32,
    pub self_hp: i32,
    pub target_hp: i32,
    pub target_dodged: bool,
}
/// 物理威力沿用原版的五数中位数乘三数中位数，不调用原版角色运行态。
pub fn physical_power(attack: i32, rng: &mut Random) -> i32 {
    let mut a = [
        i32::from(rng.byte() & 127),
        i32::from(rng.byte() & 127),
        i32::from(rng.byte() & 127),
        attack.saturating_add(64),
        attack,
    ];
    let mut b = [
        i32::from(rng.byte() & 63) + 64,
        i32::from(rng.byte() & 63) + 64,
        attack.saturating_add(64),
    ];
    a.sort_unstable();
    b.sort_unstable();
    a[2].saturating_mul(b[1]).max(0)
}
fn dodged(accuracy: i32, evasion: i32, rng: &mut Random) -> bool {
    let delta = 24 + evasion - accuracy;
    let chance = if delta < 7 {
        7
    } else if delta > 64 {
        delta / 4 + 48
    } else {
        delta
    };
    i32::from(rng.byte()) <= chance
}
/// 自伤按自身防御折算，只有实际损失的 HP 参与三倍伤害，绝不使用溢出伤害。
pub fn sacrifice(actor: &mut Character, target: &mut Character, rng: &mut Random) -> Result<SacrificeOutcome, String> {
    if actor.hp <= 0 || target.hp <= 0 {
        return Err("舍身攻击的使用者和目标都必须存活".into());
    }
    if actor.skills.level(SACRIFICE).unwrap_or(0) == 0 {
        return Err("此名字尚未获得舍身攻击".into());
    }
    let power = physical_power(actor.attrs[0] as i32, rng);
    let defended = (f64::from(power) / (f64::from(actor.attrs[1]) + 64.0)).ceil() as i32;
    let self_damage = defended.min(actor.hp - 1).max(0);
    actor.hp -= self_damage;
    let target_base_damage = self_damage.saturating_mul(3);
    // 目标段沿用普通攻击命中判定；三倍的是已结算的自伤，不能再重复扣一次防御。
    let target_dodged = target_base_damage > 0 && dodged(actor.attrs[3] as i32, target.attrs[3] as i32, rng);
    let target_damage = if target_dodged { 0 } else { target_base_damage.min(target.hp) };
    target.hp -= target_damage;
    Ok(SacrificeOutcome {
        skill_id: SACRIFICE,
        self_damage,
        target_base_damage,
        target_damage,
        self_hp: actor.hp,
        target_hp: target.hp,
        target_dodged,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    fn learned() -> Character {
        (0..1000)
            .find_map(|n| {
                let c = Character::from_name(&format!("fighter{n}@team")).unwrap();
                (c.skills.level(SACRIFICE).unwrap() > 0).then_some(c)
            })
            .unwrap()
    }
    #[test]
    fn sacrifice_caps_self_damage_and_uses_actual_loss() {
        for seed in 0..128 {
            let mut actor = learned();
            actor.hp = 2;
            actor.attrs[0] = 10000;
            let mut target = Character::from_name("target@other").unwrap();
            target.hp = 10000;
            let result = sacrifice(&mut actor, &mut target, &mut Random::new(seed.to_string().as_bytes())).unwrap();
            assert_eq!(actor.hp, 1);
            assert_eq!(result.self_damage, 1);
            assert_eq!(result.target_base_damage, 3);
            assert!(result.target_damage == 0 || result.target_damage == 3);
        }
    }
    #[test]
    fn one_hp_never_hurts_either_character() {
        let mut actor = learned();
        actor.hp = 1;
        let mut target = Character::from_name("target").unwrap();
        let hp = target.hp;
        let result = sacrifice(&mut actor, &mut target, &mut Random::new(b"one")).unwrap();
        assert_eq!((actor.hp, target.hp, result.target_damage), (1, hp, 0));
    }
    #[test]
    fn a_naturally_learned_skill_participates_in_the_standard_scan() {
        let actor = learned();
        let mut selected = false;
        for n in 0..1000 {
            let mut r = Random::new(n.to_string().as_bytes());
            if let Some((id, cost)) = actor.skills.select(1000, &mut r) {
                assert!((8..=23).contains(&cost));
                if id == SACRIFICE {
                    selected = true;
                    break;
                }
            }
        }
        assert!(selected);
    }
    #[test]
    fn invalid_cast_preserves_both_health_values() {
        let mut actor = learned();
        actor.hp = 0;
        let mut target = Character::from_name("target").unwrap();
        let hp = target.hp;
        assert!(sacrifice(&mut actor, &mut target, &mut Random::new(b"dead")).is_err());
        assert_eq!((actor.hp, target.hp), (0, hp));
    }
}
