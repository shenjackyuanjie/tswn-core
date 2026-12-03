//! 2.0 所有生命损失都带明确伤害类型，天气按实际目标和实际伤害统一处理。
use crate::{Character, weather::WeatherKind};
use serde::Serialize;
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DamageType {
    Physical,
    Spell,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DamageCause {
    BasicAttack,
    Skill(usize),
    Ongoing,
    Reflection,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DamageResult {
    pub damage_type: DamageType,
    pub attempted: i32,
    pub actual: i32,
    pub hp_after: i32,
    pub weather_evaded: bool,
    pub freeze_applied: bool,
}
/// 敌对关系由当前战斗队伍判断，与技能属于增益还是减益无关。
pub fn skill_can_hit(weather: Option<WeatherKind>, hostile: bool) -> bool {
    weather != Some(WeatherKind::Downpour) && !(weather == Some(WeatherKind::Sandstorm) && hostile)
}
/// 沙尘暴阻止全部普攻及敌对新技能，已经存在的持续伤害照常结算。
pub fn weather_blocks_damage(weather: Option<WeatherKind>, cause: DamageCause, hostile: bool) -> bool {
    match cause {
        DamageCause::BasicAttack => weather == Some(WeatherKind::Sandstorm),
        DamageCause::Skill(_) | DamageCause::Reflection => !skill_can_hit(weather, hostile),
        DamageCause::Ongoing => false,
    }
}
pub struct DamageRequest {
    pub amount: i32,
    pub damage_type: DamageType,
    pub cause: DamageCause,
    pub hostile: bool,
    pub minimum_hp: i32,
}
pub fn apply(target: &mut Character, request: DamageRequest, weather: Option<WeatherKind>) -> DamageResult {
    let weather_evaded = weather_blocks_damage(weather, request.cause, request.hostile);
    // 飓风在护盾和减伤之前放大指定类别的伤害，自伤、持续伤害和反弹共用此处。
    let multiplier = if weather.and_then(WeatherKind::boosted_damage) == Some(request.damage_type) {
        2
    } else {
        1
    };
    let attempted = request.amount.max(0).saturating_mul(multiplier);
    let actual = if weather_evaded || target.hp <= 0 {
        0
    } else {
        // 减伤后的伤害必须钳制为零，负数吸收量会反向凭空增加护盾。
        let defended = attempted.saturating_sub(target.positive.iron.max(0)).max(0);
        let absorbed = defended.min(target.positive.shield.max(0));
        target.positive.shield -= absorbed;
        (defended - absorbed).min((target.hp - request.minimum_hp.max(0)).max(0))
    };
    target.hp -= actual;
    let freeze_applied = actual > 0 && target.hp > 0 && weather == Some(WeatherKind::Blizzard);
    if freeze_applied {
        target.frozen_turns = target.frozen_turns.max(1);
    }
    DamageResult {
        damage_type: request.damage_type,
        attempted,
        actual,
        hp_after: target.hp,
        weather_evaded,
        freeze_applied,
    }
}
