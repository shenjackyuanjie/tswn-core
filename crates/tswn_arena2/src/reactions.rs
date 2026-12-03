//! 受伤反应按实际HP损失触发，陷阱、反弹和反击使用不同来源以阻止递归。
use crate::{
    battle::Battle,
    damage::{DamageCause, DamageType},
    runner::Event,
    skills,
    weather::WeatherKind,
};
impl Battle {
    pub fn after_damage(
        &mut self,
        source: usize,
        target: usize,
        actual: i32,
        kind: DamageType,
        cause: DamageCause,
        events: &mut Vec<Event>,
    ) -> Result<(), String> {
        if actual <= 0 {
            return Ok(());
        }
        // 不检查陷阱持有者是否存活，致命伤的回伤也必须立即结算。
        if self.members[target].character.positive.trap_actions > 0
            && !matches!(cause, DamageCause::Trap | DamageCause::Reflection)
        {
            // 先消耗陷阱，再执行回伤，致命伤同样生效且不会遗留可再次触发的状态。
            let multiplier = self.members[target].character.positive.trap_damage_multiplier.max(1);
            self.members[target].character.positive.trap_actions = 0;
            self.members[target].character.positive.trap_damage_multiplier = 0;
            self.skill_note(target, target, skills::TRAP, "的陷阱生效", "陷阱", events);
            self.inflict(
                target,
                source,
                actual.saturating_mul(i32::from(multiplier)),
                kind,
                DamageCause::Trap,
                events,
            )?;
        }
        if self.members[target].character.hp <= 0 || self.weather() == Some(WeatherKind::Downpour) {
            return Ok(());
        }
        let level = self.members[target].character.skills.level(skills::ENRAGE).unwrap_or(0);
        if level > 0 && !self.members[target].character.positive.enraged && u32::from(self.action_rng.byte() & 127) < level {
            self.members[target].character.positive.enraged = true;
            self.skill_note(target, target, skills::ENRAGE, "被激怒", "激怒", events);
            self.skill_note(target, target, skills::ENRAGE, "进入愤怒状态", "愤怒", events);
        }
        // 陷阱与反击分别判定；反击本身不形成反击链，反弹和陷阱回伤也不反击。
        if source == target
            || self.members[source].character.hp <= 0
            || self.members[target].character.frozen_turns > 0
            || matches!(
                cause,
                DamageCause::Trap | DamageCause::Reflection | DamageCause::Counter | DamageCause::Skill(skills::COUNTER)
            )
        {
            return Ok(());
        }
        if self.members[target].character.counter_round == Some(self.round) {
            return Ok(());
        }
        let level = self.members[target].character.skills.level(skills::COUNTER).unwrap_or(0);
        if level > 0 && u32::from(self.action_rng.byte() & 127) < level {
            self.members[target].character.counter_round = Some(self.round);
            self.skill_note(target, target, skills::COUNTER, "发起反击", "反击", events);
            let power = self.power(target, DamageType::Physical);
            self.strike_with_cause(
                target,
                source,
                DamageCause::Counter,
                DamageType::Physical,
                power,
                0,
                false,
                events,
            )?;
        }
        Ok(())
    }
    /// 独立回血队列不经净化或治愈状态清除，也不会复活死者。
    pub fn tick_assault_recovery(&mut self, id: usize, events: &mut Vec<Event>) {
        if self.members[id].character.hp <= 0 {
            return;
        }
        let pending = std::mem::take(&mut self.members[id].character.assault_heals);
        for mut recovery in pending {
            if recovery.remaining == 0 {
                continue;
            }
            self.heal(id, id, recovery.amount, events);
            recovery.remaining -= 1;
            if recovery.remaining > 0 {
                self.members[id].character.assault_heals.push(recovery);
            }
        }
    }
}
