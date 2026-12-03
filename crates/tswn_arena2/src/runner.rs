//! 2.0独立逐回合执行器；未迁移的技能效果不冒充已实现，不调用旧版战斗。
use crate::{
    battle::{Battle, Snapshot},
    combat,
    damage::{DamageCause, DamageType},
    weather::WeatherKind,
};
use serde::Serialize;
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Event {
    pub caster: usize,
    pub target: Option<usize>,
    pub text: String,
    pub damage: Option<i32>,
    pub damage_type: Option<DamageType>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Step {
    pub round: u32,
    pub weather: Option<WeatherKind>,
    pub actor: Option<usize>,
    pub skill: Option<usize>,
    pub events: Vec<Event>,
    pub snapshot: Snapshot,
    pub winner_team: Option<usize>,
    pub done: bool,
    pub truncated: bool,
}
fn event(caster: usize, target: Option<usize>, text: String, damage: Option<i32>, kind: Option<DamageType>) -> Event {
    Event {
        caster,
        target,
        text,
        damage,
        damage_type: kind,
    }
}
impl Battle {
    pub fn winner_team(&self) -> Option<usize> {
        let mut teams = self.members.iter().filter(|m| m.character.hp > 0).map(|m| m.team_index);
        let first = teams.next()?;
        teams.all(|team| team == first).then_some(first)
    }
    pub fn is_done(&self) -> bool {
        self.finished || self.members.iter().all(|m| m.character.hp <= 0) || self.winner_team().is_some()
    }
    /// 每步按存活者的有效速度直接抽行动者，无行动点累积或消耗。
    pub fn choose_actor(&mut self) -> Option<usize> {
        let weights: Vec<usize> = self
            .members
            .iter()
            .map(|m| {
                if m.character.hp <= 0 {
                    0
                } else {
                    (i64::from(m.character.attrs[2]) + 160 + i64::from(m.character.positive.haste_bonus)).clamp(1, 65535) as usize
                }
            })
            .collect();
        let total = weights.iter().sum();
        if total == 0 {
            return None;
        }
        let mut ticket = self.action_rng.range_wide(total);
        weights.iter().position(|&weight| {
            if ticket < weight {
                true
            } else {
                ticket -= weight;
                false
            }
        })
    }
    /// 冰冻只跳过被抽到的这次行动机会。
    pub fn step(&mut self) -> Result<Option<Step>, String> {
        if self.is_done() {
            return Ok(None);
        }
        let actor = self.choose_actor();
        let weather = self.weather();
        let mut events = Vec::new();
        let mut selected = None;
        if let Some(a) = actor {
            let name = self.members[a].character.raw.clone();
            if !self.begin_action(a)? {
                events.push(event(a, None, format!("{name}被冰冻，跳过本次行动"), None, None));
            } else {
                let foes: Vec<_> = self
                    .members
                    .iter()
                    .enumerate()
                    .filter_map(|(id, m)| (m.character.hp > 0 && m.team_index != self.members[a].team_index).then_some(id))
                    .collect();
                if !foes.is_empty() {
                    let t = foes[self.action_rng.range(foes.len())];
                    let target_name = self.members[t].character.raw.clone();
                    let c = &self.members[a].character;
                    // 暴雨直接普攻，禁止技能抽选和对应的熟练度随机消费。
                    if weather != Some(WeatherKind::Downpour) {
                        selected = c.skills.select_where(&mut self.action_rng, |id| id == 17 || (id == 35 && c.hp > 1));
                    }
                    match selected {
                        Some(35) => {
                            let result = self.sacrifice(a, t)?;
                            events.push(event(a, Some(t), format!("{name}发动舍身攻击"), None, None));
                            events.push(event(
                                a,
                                Some(a),
                                format!("{name}受到{}点物理自伤", result.self_damage),
                                Some(result.self_damage),
                                Some(DamageType::Physical),
                            ));
                            events.push(event(
                                a,
                                Some(t),
                                if result.target_dodged {
                                    format!("{target_name}回避了攻击")
                                } else {
                                    format!("{target_name}受到{}点物理伤害", result.target_damage)
                                },
                                Some(result.target_damage),
                                Some(DamageType::Physical),
                            ));
                        }
                        Some(17) => {
                            let result = self.purify(a, t)?;
                            events.push(event(a, Some(t), format!("{name}使用净化"), None, None));
                            events.push(event(
                                a,
                                Some(t),
                                if result.dodged {
                                    format!("{target_name}回避了净化")
                                } else {
                                    format!("{target_name}受到{}点法术伤害", result.damage.actual)
                                },
                                Some(result.damage.actual),
                                Some(DamageType::Spell),
                            ));
                            if result.dispelled {
                                events.push(event(a, Some(t), format!("{target_name}的增益被驱散"), None, None));
                            }
                        }
                        _ => {
                            let c = &self.members[a].character;
                            let target = &self.members[t].character;
                            let spell = f64::from(c.attrs[4]) / f64::from(target.attrs[5] + 64)
                                > f64::from(c.attrs[0]) / f64::from(target.attrs[1] + 64);
                            let kind = if spell { DamageType::Spell } else { DamageType::Physical };
                            let attack = c.attrs[if spell { 4 } else { 0 }] as i32;
                            let power = combat::physical_power(attack, &mut self.action_rng);
                            let divisor = target.attrs[if spell { 5 } else { 1 }] + 64;
                            let missed = if spell {
                                combat::dodged(
                                    (c.attrs[4] + c.attrs[3]) as i32,
                                    (target.attrs[5] + target.attrs[3]) as i32,
                                    &mut self.action_rng,
                                )
                            } else {
                                combat::dodged(c.attrs[3] as i32, target.attrs[3] as i32, &mut self.action_rng)
                            };
                            let amount = if missed {
                                0
                            } else {
                                (f64::from(power) / f64::from(divisor)).ceil() as i32
                            };
                            let r = self.deal_damage(a, t, amount, kind, DamageCause::BasicAttack)?;
                            let label = if spell { "法术" } else { "物理" };
                            events.push(event(a, Some(t), format!("{name}发起{label}攻击"), None, None));
                            events.push(event(
                                a,
                                Some(t),
                                if missed {
                                    format!("{target_name}回避了攻击")
                                } else {
                                    format!("{target_name}受到{}点{label}伤害", r.actual)
                                },
                                Some(r.actual),
                                Some(kind),
                            ));
                        }
                    }
                    if self.members[t].character.hp <= 0 {
                        events.push(event(a, Some(t), format!("{target_name}被击倒了"), None, None));
                    }
                    if self.members[t].character.frozen_turns > 0 && self.members[t].character.hp > 0 {
                        events.push(event(a, Some(t), format!("{target_name}处于冰冻状态"), None, None));
                    }
                }
            }
            let positive = &mut self.members[a].character.positive;
            if positive.haste_turns > 0 {
                positive.haste_turns -= 1;
                if positive.haste_turns == 0 {
                    positive.haste_bonus = 0;
                }
            }
        }
        let winner_team = self.winner_team();
        let truncated = winner_team.is_none() && self.round >= self.weather_plan.max_rounds;
        let done = winner_team.is_some() || truncated;
        self.finished = done;
        let snapshot = self.snapshot();
        let step = Step {
            round: self.round,
            weather,
            actor,
            skill: selected,
            events,
            snapshot,
            winner_team,
            done,
            truncated,
        };
        if !done {
            self.round += 1;
        }
        Ok(Some(step))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn zero_resource_battles_finish_and_permutations_have_identical_steps() {
        let mut a = Battle::from_raw("fighter0@team\n\ntarget@other", "same", 2000).unwrap();
        let mut b = Battle::from_raw("target@other\n\nfighter0@team", "same", 2000).unwrap();
        for _ in 0..2000 {
            let x = a.step().unwrap();
            let y = b.step().unwrap();
            assert_eq!(x, y);
            if x.is_none() {
                break;
            }
        }
        assert!(a.is_done());
        assert!(a.winner_team().is_some());
    }
    #[test]
    fn learned_skill_selection_consumes_no_resource_gate_randomness() {
        let actor = (0..1000)
            .find_map(|i| {
                let c = crate::Character::from_name(&format!("purifier{i}@team")).unwrap();
                (c.skills.level(17).unwrap() > 0).then_some(c)
            })
            .unwrap();
        let level = actor.skills.level(17).unwrap();
        for seed in 0..128 {
            let key = seed.to_string();
            let mut actual = crate::rng::Random::new(key.as_bytes());
            let mut expected = actual.clone();
            let wanted = (u32::from(expected.byte() & 127) < level).then_some(17);
            assert_eq!(actor.skills.select_where(&mut actual, |id| id == 17), wanted);
            assert_eq!(actual.byte(), expected.byte());
        }
    }
    #[test]
    fn purify_damage_compensation_is_applied_before_final_rounding() {
        let actor = (0..1000)
            .find_map(|i| {
                let c = crate::Character::from_name(&format!("purifier{i}@team")).unwrap();
                (c.skills.level(17).unwrap() > 0).then_some(c)
            })
            .unwrap();
        let mut saw = false;
        for i in 0..100 {
            let mut target = crate::Character::from_name("target").unwrap();
            target.hp = 10000;
            target.positive.haste_bonus = 10;
            target.positive.haste_turns = 3;
            let mut rng = crate::rng::Random::new(i.to_string().as_bytes());
            let r = crate::purify::resolve(&actor, &mut target, &mut rng, None, true).unwrap();
            assert_eq!(r.damage_multiplier, 1.5);
            if !r.dodged {
                assert_eq!(
                    r.damage.actual,
                    (f64::from(r.base_power) * 1.5 / f64::from(target.attrs[5] + 64)).ceil() as i32
                );
                assert!(r.dispelled);
                saw = true;
                break;
            }
        }
        assert!(saw);
    }
}
