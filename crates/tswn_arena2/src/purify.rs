//! 净化保留命中后驱散增益；2.0取消减资源，法术威力补偿为原来的1.5倍。
use crate::{
    Character, PositiveEffects, combat,
    damage::{self, DamageCause, DamageRequest, DamageResult, DamageType},
    rng::Random,
    weather::WeatherKind,
};
use serde::Serialize;
pub const SKILL_ID: usize = 17;
pub const DAMAGE_MULTIPLIER: f64 = 1.5;
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PurifyOutcome {
    pub base_power: i32,
    pub damage_multiplier: f64,
    pub damage: DamageResult,
    pub dodged: bool,
    pub dispelled: bool,
}
pub fn resolve(
    actor: &Character,
    target: &mut Character,
    rng: &mut Random,
    weather: Option<WeatherKind>,
    hostile: bool,
) -> Result<PurifyOutcome, String> {
    if actor.hp <= 0 || target.hp <= 0 {
        return Err("使用者和目标必须存活".into());
    }
    if actor.skills.level(SKILL_ID).unwrap_or(0) == 0 {
        return Err("此名字尚未获得净化".into());
    }
    // 禁技发生在随机抽样和自伤之前，拒绝施放不会改变状态。
    if weather == Some(WeatherKind::Downpour) {
        return Err("暴雨期间无法发动技能".into());
    }
    let base_power = combat::physical_power(actor.stat(4), rng);
    let missed = !damage::skill_can_hit(weather, hostile)
        || combat::dodged(actor.attrs[4] as i32, (target.attrs[3] + target.attrs[5]) as i32, rng);
    let amount = if missed {
        0
    } else {
        (f64::from(base_power) * actor.attack_multiplier() * DAMAGE_MULTIPLIER / (f64::from(target.attrs[5]) + 64.0)).ceil()
            as i32
    };
    let damage = damage::apply(
        target,
        DamageRequest {
            amount,
            damage_type: DamageType::Spell,
            cause: DamageCause::Skill(SKILL_ID),
            hostile,
            minimum_hp: 0,
        },
        weather,
    );
    let dispelled = damage.actual > 0 && target.positive != PositiveEffects::default();
    if damage.actual > 0 {
        target.positive = PositiveEffects::default();
        target.pending_backstab = None;
    }
    Ok(PurifyOutcome {
        base_power,
        damage_multiplier: DAMAGE_MULTIPLIER,
        damage,
        dodged: missed,
        dispelled,
    })
}
