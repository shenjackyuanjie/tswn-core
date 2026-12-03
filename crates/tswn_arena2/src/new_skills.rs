//! 2.0新增主动技能；伤害统一经过受击反应入口。
use crate::{
    battle::Battle,
    damage::{DamageElement, DamageType},
    runner::Event,
    skills,
    status::DelayedRecovery,
};
impl Battle {
    /// 自定义发动文本保持独立技能标记，便于日志高亮而不误解析名字。
    pub fn skill_note(&self, actor: usize, subject: usize, skill: usize, suffix: &str, highlight: &str, events: &mut Vec<Event>) {
        self.note(actor, subject, suffix, events);
        let e = events.last_mut().unwrap();
        e.skill = Some(skill);
        e.skill_text = Some(highlight.into());
    }
    pub fn cast_new_skill(&mut self, a: usize, t: usize, id: usize, events: &mut Vec<Event>) -> Result<(), String> {
        let charged = self.members[a].character.is_charged();
        match id {
            skills::TRAP => {
                self.skill_note(a, a, id, "布下陷阱", "陷阱", events);
                let p = &mut self.members[a].character.positive;
                p.trap_actions = if charged { 3 } else { 1 };
                p.trap_damage_multiplier = if charged { 3 } else { 1 };
            }
            skills::PIERCING => {
                self.skill_note(a, a, id, "发动穿刺", "穿刺", events);
                for _ in 0..6 {
                    if self.members[a].character.hp <= 0 {
                        break;
                    }
                    let pool = self.candidates(a, false, true);
                    let Some(target) = self.pick(&pool) else {
                        break;
                    };
                    let actual = self.strike(a, target, id, DamageType::Physical, 0.18, events)?;
                    if actual > 0 {
                        let c = &mut self.members[target].character;
                        c.piercing_hits = (c.piercing_hits + 1) % 3;
                        if c.piercing_hits == 0 && c.hp > 0 {
                            c.negative.rend_stacks = c.negative.rend_stacks.saturating_add(1);
                            self.note(a, target, "获得一层撕裂", events);
                        }
                    }
                }
            }
            skills::CHAOS_BOMB => {
                self.skill_note(a, a, id, "投掷出炸弹", "炸弹", events);
                let count = if charged {
                    3
                } else {
                    1 + usize::from(self.action_rng.byte() & 1)
                };
                for _ in 0..count {
                    if self.members[a].character.hp <= 0 || self.members[t].character.hp <= 0 {
                        break;
                    }
                    let flavor = self.action_rng.range(3);
                    let kind = if flavor == 0 {
                        DamageType::Physical
                    } else {
                        DamageType::Spell
                    };
                    let power = self.power_with_charge(a, kind, false) * 0.7;
                    let start = events.len();
                    self.strike_power(a, t, Some(id), kind, power, 0, false, events)?;
                    if flavor == 2 {
                        for event in &mut events[start..] {
                            if event.caster == a && event.subject == t && event.damage_type == Some(DamageType::Spell) {
                                event.element = Some(DamageElement::Fire);
                                event.text = event.text.replace("点法术伤害", "点火属性伤害");
                            }
                        }
                    }
                }
            }
            skills::SWEEP => {
                self.skill_note(a, a, id, "发动横斩", "横斩", events);
                let c = &self.members[t].character;
                let scale = if i64::from(c.hp) * 2 > i64::from(c.attrs[8]) {
                    1.3
                } else {
                    1.0
                };
                self.strike(a, t, id, DamageType::Physical, scale, events)?;
            }
            skills::ASSAULT => {
                self.skill_note(a, a, id, &format!("强袭{}", self.members[t].character.raw), "强袭", events);
                let e = events.last_mut().unwrap();
                e.secondary_subject = Some(t);
                e.target = Some(t);
                let actual = self.strike(a, t, id, DamageType::Physical, 3.0, events)?;
                if actual > 0 && self.members[t].character.hp > 0 {
                    self.members[t].character.assault_heals.push(DelayedRecovery {
                        amount: actual / 3 + i32::from(actual % 3 != 0),
                        remaining: 2,
                    });
                }
            }
            _ => return Err("该新增技能不是主动技能".into()),
        }
        Ok(())
    }
}
