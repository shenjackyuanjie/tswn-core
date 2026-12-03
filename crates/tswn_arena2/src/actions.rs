//! 普攻与主动技能共用命中、天气、伤害和日志入口。
use crate::{
    battle::Battle,
    combat,
    damage::{DamageCause, DamageResult, DamageType},
    runner::Event,
    skills,
};
impl Battle {
    /// 事件显式携带主体与技能编号，多段技能不从名字文本反推角色。
    pub fn note(&self, caster: usize, subject: usize, suffix: impl AsRef<str>, events: &mut Vec<Event>) {
        events.push(Event {
            caster,
            target: Some(subject),
            subject,
            skill: None,
            skill_text: None,
            secondary_subject: None,
            element: None,
            text: format!("{}{}", self.members[subject].character.raw, suffix.as_ref()),
            damage: None,
            damage_type: None,
            hp_before: None,
            hp_after: None,
        });
    }
    pub fn announce(&self, actor: usize, target: usize, skill: usize, events: &mut Vec<Event>) {
        self.note(actor, actor, format!("使用{}", skills::NAMES[skill]), events);
        let e = events.last_mut().unwrap();
        e.target = Some(target);
        e.skill = Some(skill);
    }
    pub fn missed(&self, actor: usize, target: usize, events: &mut Vec<Event>) {
        self.note(actor, target, "回避了攻击", events);
        events.last_mut().unwrap().damage = Some(0);
    }
    /// 只有本次结算确实触发冰冻时才播报，不能按目标现有状态重复生成消息。
    pub fn record_damage(
        &mut self,
        actor: usize,
        target: usize,
        r: &DamageResult,
        cause: DamageCause,
        events: &mut Vec<Event>,
    ) -> Result<(), String> {
        let label = match r.damage_type {
            DamageType::Physical => "物理",
            DamageType::Spell => "法术",
        };
        self.note(actor, target, format!("受到{}点{}伤害", r.actual, label), events);
        let e = events.last_mut().unwrap();
        e.damage = Some(r.actual);
        e.damage_type = Some(r.damage_type);
        e.hp_before = Some(r.hp_after + r.actual);
        e.hp_after = Some(r.hp_after);
        if r.actual > 0 {
            if !self.members[target].character.is_charged() {
                self.members[target].character.pending_backstab = None;
            }
            if r.hp_after <= 0 {
                self.note(actor, target, "被击倒了", events);
            } else if r.freeze_applied {
                self.note(actor, target, "进入冰冻状态", events);
            }
        }
        if r.actual > 0 {
            self.after_damage(actor, target, r.actual, r.damage_type, cause, events)?;
        }
        Ok(())
    }
    pub fn inflict(
        &mut self,
        actor: usize,
        target: usize,
        amount: i32,
        kind: DamageType,
        cause: DamageCause,
        events: &mut Vec<Event>,
    ) -> Result<i32, String> {
        Ok(self.deal_damage_with_events(actor, target, amount, kind, cause, events)?.actual)
    }
    pub fn heal(&mut self, actor: usize, target: usize, amount: i32, events: &mut Vec<Event>) {
        let c = &mut self.members[target].character;
        let before = c.hp;
        c.hp = (c.hp + amount.max(0)).min(c.attrs[8] as i32).max(before);
        let after = c.hp;
        if after > before {
            self.note(actor, target, format!("回复{}点HP", after - before), events);
            let e = events.last_mut().unwrap();
            e.hp_before = Some(before);
            e.hp_after = Some(after);
        }
    }
    pub fn power(&mut self, actor: usize, kind: DamageType) -> f64 { self.power_with_charge(actor, kind, true) }
    /// 混沌炸弹的蓄力仅增加颗数，不重复叠加伤害倍率。
    pub fn power_with_charge(&mut self, actor: usize, kind: DamageType, charge: bool) -> f64 {
        let c = &self.members[actor].character;
        f64::from(combat::physical_power(
            c.stat(if kind == DamageType::Spell { 4 } else { 0 }),
            &mut self.action_rng,
        )) * if charge {
            c.attack_multiplier()
        } else {
            c.unscaled_attack_multiplier()
        }
    }
    #[allow(clippy::too_many_arguments)]
    /// 威力由技能给出；回避发生在伤害和附加状态之前。
    pub fn strike_power(
        &mut self,
        actor: usize,
        target: usize,
        skill: Option<usize>,
        kind: DamageType,
        power: f64,
        accuracy_bonus: i32,
        sure: bool,
        events: &mut Vec<Event>,
    ) -> Result<i32, String> {
        self.strike_with_cause(
            actor,
            target,
            skill.map_or(DamageCause::BasicAttack, DamageCause::Skill),
            kind,
            power,
            accuracy_bonus,
            sure,
            events,
        )
    }
    #[allow(clippy::too_many_arguments)]
    pub fn strike_with_cause(
        &mut self,
        actor: usize,
        target: usize,
        cause: DamageCause,
        kind: DamageType,
        power: f64,
        accuracy_bonus: i32,
        sure: bool,
        events: &mut Vec<Event>,
    ) -> Result<i32, String> {
        if self.members[actor].character.hp <= 0 || self.members[target].character.hp <= 0 {
            return Ok(0);
        }
        if crate::damage::weather_blocks_damage(self.weather(), cause, self.effective_team(actor) != self.effective_team(target))
        {
            self.missed(actor, target, events);
            return Ok(0);
        }
        let a = &self.members[actor].character;
        let t = &self.members[target].character;
        let accuracy = if kind == DamageType::Spell {
            a.stat(4) + a.stat(3)
        } else {
            a.stat(3)
        } + accuracy_bonus;
        let evasion = if kind == DamageType::Spell {
            t.stat(5) + t.stat(3)
        } else {
            t.stat(3)
        };
        if !sure && combat::dodged(accuracy, evasion, &mut self.action_rng) {
            self.missed(actor, target, events);
            return Ok(0);
        }
        let defense = t.stat(if kind == DamageType::Spell { 5 } else { 1 }) + 64;
        let mut amount = (power / f64::from(defense.max(1))).ceil().clamp(0.0, f64::from(i32::MAX)) as i32;
        let curse = &self.members[target].character.negative;
        if curse.curse_chance > 0 && u32::from(self.action_rng.byte()) < curse.curse_chance {
            amount = amount.saturating_mul(curse.curse_multiplier.max(2) as i32);
        }
        self.inflict(actor, target, amount, kind, cause, events)
    }
    pub fn strike(
        &mut self,
        actor: usize,
        target: usize,
        skill: usize,
        kind: DamageType,
        scale: f64,
        events: &mut Vec<Event>,
    ) -> Result<i32, String> {
        let power = self.power(actor, kind) * scale;
        self.strike_power(actor, target, Some(skill), kind, power, 0, false, events)
    }
    pub fn basic_attack(&mut self, actor: usize, target: usize, events: &mut Vec<Event>) -> Result<(), String> {
        let a = &self.members[actor].character;
        let t = &self.members[target].character;
        let spell = f64::from(a.stat(4)) / f64::from(t.stat(5) + 64) > f64::from(a.stat(0)) / f64::from(t.stat(1) + 64);
        let kind = if spell { DamageType::Spell } else { DamageType::Physical };
        self.note(actor, actor, if spell { "发起法术攻击" } else { "发起物理攻击" }, events);
        let power = self.power(actor, kind);
        self.strike_power(actor, target, None, kind, power, 0, false, events)?;
        Ok(())
    }
    pub fn candidates(&self, actor: usize, friendly: bool, alive: bool) -> Vec<usize> {
        let team = self.effective_team(actor);
        self.members
            .iter()
            .enumerate()
            .filter_map(|(id, m)| ((m.character.hp > 0) == alive && (self.effective_team(id) == team) == friendly).then_some(id))
            .collect()
    }
    pub fn pick(&mut self, items: &[usize]) -> Option<usize> {
        if items.is_empty() {
            None
        } else {
            Some(items[self.action_rng.range_wide(items.len())])
        }
    }
    pub fn skill_targets(&self, actor: usize, skill: usize) -> Vec<usize> {
        let c = &self.members[actor].character;
        match skill {
            9 => self
                .candidates(actor, false, true)
                .into_iter()
                .filter(|&i| self.members[i].character.hp > c.hp)
                .collect(),
            12 => self.candidates(actor, true, true),
            15 => self
                .candidates(actor, true, true)
                .into_iter()
                .filter(|&i| {
                    let t = &self.members[i].character;
                    t.hp < t.attrs[8] as i32 || t.frozen_turns > 0 || t.negative != Default::default()
                })
                .collect(),
            16 => self
                .candidates(actor, true, false)
                .into_iter()
                .filter(|&i| {
                    self.members[i].minion_kind.as_deref() != Some("summon")
                        && self.members[i].minion_kind.as_deref() != Some("phantom")
                })
                .collect(),
            18 if c.positive.iron_turns > 0 => vec![],
            19 if c.is_charged() => vec![],
            20 if c.positive.accumulate => vec![],
            18..=20 | skills::TRAP => vec![actor],
            22 if self
                .members
                .iter()
                .any(|m| m.owner_id == Some(actor) && m.minion_kind.as_deref() == Some("summon") && m.character.hp > 0) =>
            {
                vec![]
            }
            22..=24 if self.members.len() >= 1024 => vec![],
            22..=24 => vec![actor],
            35 if c.hp <= 1 => vec![],
            _ => self.candidates(actor, false, true),
        }
    }
}
