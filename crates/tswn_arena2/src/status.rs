//! 独立保存控制与持续状态；计时仅随受影响角色的行动机会推进。
use crate::{
    Character,
    battle::Battle,
    damage::{DamageCause, DamageType},
    runner::Event,
};
use serde::Serialize;
/// 每次受击者的行动机会开始时回复一次，不复活已经死亡的角色。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DelayedRecovery {
    pub amount: i32,
    pub remaining: u8,
}
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct NegativeEffects {
    pub poison: i32,
    pub poison_owner: Option<usize>,
    pub poison_turns: u8,
    pub berserk_turns: u8,
    pub charm_team: Option<usize>,
    pub charm_turns: u8,
    pub slow_turns: u8,
    pub burn_turns: u8,
    pub curse_chance: u32,
    pub curse_multiplier: u32,
    pub rend_stacks: u32,
}
impl Character {
    /// 状态在读取属性时生效，初始名基值保持不变。
    pub fn stat(&self, index: usize) -> i32 {
        let value = self.attrs[index] as i32;
        if index == 4 && self.negative.burn_turns > 0 {
            value / 2
        } else {
            value
        }
    }
    pub fn is_charged(&self) -> bool { self.positive.charge || self.positive.rage_active }
    pub fn attack_multiplier(&self) -> f64 { (if self.is_charged() { 3.0 } else { 1.0 }) * self.unscaled_attack_multiplier() }
    pub fn unscaled_attack_multiplier(&self) -> f64 { if self.positive.accumulate { 1.6 } else { 1.0 } }
    pub fn clear_negative(&mut self) {
        self.negative = NegativeEffects::default();
        self.frozen_turns = 0;
    }
}
impl Battle {
    pub fn effective_team(&self, id: usize) -> usize {
        let m = &self.members[id];
        if m.character.negative.charm_turns > 0 {
            m.character.negative.charm_team.unwrap_or(m.team_index)
        } else {
            m.team_index
        }
    }
    /// 持续伤害走统一天气入口；冻结只由本次真实伤害记录触发。
    pub fn tick_poison(&mut self, id: usize, events: &mut Vec<Event>) -> Result<(), String> {
        let state = &mut self.members[id].character.negative;
        if state.poison_turns == 0 {
            return Ok(());
        }
        state.poison_turns -= 1;
        let amount = state.poison;
        let source = state.poison_owner;
        if state.poison_turns == 0 {
            state.poison = 0;
            state.poison_owner = None;
        }
        let owner = source.filter(|&i| i < self.members.len()).unwrap_or(id);
        self.inflict(owner, id, amount, DamageType::Spell, DamageCause::Ongoing, events)?;
        Ok(())
    }
    /// 新施加的状态不在同一次行动末尾立刻扣掉一回合。
    pub fn tick_statuses(&mut self, id: usize, before: &Character) {
        let c = &mut self.members[id].character;
        if before.positive.haste_turns > 0 && c.positive.haste_turns <= before.positive.haste_turns {
            c.positive.haste_turns = c.positive.haste_turns.saturating_sub(1);
        }
        if c.positive.haste_turns == 0 {
            c.positive.haste_bonus = 0;
        }
        if before.positive.iron_turns > 0 && c.positive.iron_turns <= before.positive.iron_turns {
            c.positive.iron_turns = c.positive.iron_turns.saturating_sub(1);
        }
        if c.positive.iron_turns == 0 {
            c.positive.iron = 0;
        }
        if before.positive.charge_turns > 0 && c.positive.charge_turns <= before.positive.charge_turns {
            c.positive.charge_turns = c.positive.charge_turns.saturating_sub(1);
        }
        if c.positive.charge_turns == 0 {
            c.positive.charge = false;
        }
        if before.negative.berserk_turns > 0 {
            c.negative.berserk_turns = c.negative.berserk_turns.saturating_sub(1);
        }
        if before.negative.charm_turns > 0 {
            c.negative.charm_turns = c.negative.charm_turns.saturating_sub(1);
        }
        if c.negative.charm_turns == 0 {
            c.negative.charm_team = None;
        }
        if before.negative.slow_turns > 0 {
            c.negative.slow_turns = c.negative.slow_turns.saturating_sub(1);
        }
        if before.negative.burn_turns > 0 {
            c.negative.burn_turns = c.negative.burn_turns.saturating_sub(1);
        }
        c.positive.rage_active = false;
    }
}
