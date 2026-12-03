//! 2.0独立逐回合执行器，按熟练度扫描全部已接入主动技能。
use crate::{
    battle::{Battle, Snapshot},
    damage::DamageType,
    weather::WeatherKind,
};
use serde::Serialize;
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Event {
    pub caster: usize,
    pub target: Option<usize>,
    pub subject: usize,
    pub skill: Option<usize>,
    pub skill_text: Option<String>,
    pub secondary_subject: Option<usize>,
    pub element: Option<crate::damage::DamageElement>,
    pub text: String,
    pub damage: Option<i32>,
    pub damage_type: Option<DamageType>,
    pub hp_before: Option<i32>,
    pub hp_after: Option<i32>,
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
impl Battle {
    pub fn winner_team(&self) -> Option<usize> {
        let mut teams = self
            .members
            .iter()
            .enumerate()
            .filter(|(_, m)| m.character.hp > 0 && m.minion_kind.as_deref() != Some("phantom"))
            .map(|(id, _)| self.effective_team(id));
        let first = teams.next()?;
        teams.all(|team| team == first).then_some(first)
    }
    pub fn is_done(&self) -> bool {
        self.finished || self.members.iter().all(|m| m.character.hp <= 0) || self.winner_team().is_some()
    }
    /// 有效速度直接用作抽样权重，加速和迟缓不需要行动点字段。
    pub fn choose_actor(&mut self) -> Option<usize> {
        let weights: Vec<usize> = self
            .members
            .iter()
            .map(|m| {
                let c = &m.character;
                if c.hp <= 0 {
                    0
                } else {
                    let speed = (i64::from(c.attrs[2]) + 160 + i64::from(c.positive.haste_bonus)).clamp(1, 65535);
                    (if c.negative.slow_turns > 0 { speed / 2 } else { speed }).max(1) as usize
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
    pub fn step(&mut self) -> Result<Option<Step>, String> {
        if self.is_done() {
            return Ok(None);
        }
        // 幻影随本体消失；稳定实体编号供回放、状态与召唤归属共同使用。
        for id in 0..self.members.len() {
            if self.members[id].minion_kind.as_deref() == Some("phantom")
                && self.members[id].owner_id.is_some_and(|owner| self.members[owner].character.hp <= 0)
            {
                self.members[id].character.hp = 0;
            }
        }
        let actor = self.choose_actor();
        let weather = self.weather();
        let mut events = Vec::new();
        let mut selected = None;
        if let Some(a) = actor {
            let before = self.members[a].character.clone();
            self.tick_assault_recovery(a, &mut events);
            self.tick_poison(a, &mut events)?;
            if self.members[a].character.hp > 0 {
                if !self.begin_action(a)? {
                    self.note(a, a, "被冰冻，跳过本次行动", &mut events);
                } else if self.members[a].character.negative.berserk_turns > 0 {
                    let targets: Vec<_> = self
                        .members
                        .iter()
                        .enumerate()
                        .filter_map(|(id, m)| (id != a && m.character.hp > 0).then_some(id))
                        .collect();
                    if let Some(t) = self.pick(&targets) {
                        self.basic_attack(a, t, &mut events)?;
                    }
                } else {
                    // 天气先限制技能合法性；普通熟练度只抽一次，不额外添加MP/SP门槛。
                    let pending = self.members[a]
                        .character
                        .pending_backstab
                        .filter(|&t| t < self.members.len() && self.members[t].character.hp > 0);
                    if weather != Some(WeatherKind::Downpour) && pending.is_some() {
                        let t = pending.unwrap();
                        self.members[a].character.pending_backstab = None;
                        selected = Some(21);
                        self.announce(a, t, 21, &mut events);
                        let mut power = 0.0f64;
                        for _ in 0..3 {
                            power = power.max(self.power(a, DamageType::Physical));
                        }
                        self.strike_power(a, t, Some(21), DamageType::Physical, power * 4.0, 0, true, &mut events)?;
                    } else {
                        let targets: Vec<Vec<usize>> = (0..crate::skills::SKILL_CAPACITY)
                            .map(|id| {
                                if crate::skills::implemented(id) {
                                    self.skill_targets(a, id)
                                } else {
                                    Vec::new()
                                }
                            })
                            .collect();
                        if weather != Some(WeatherKind::Downpour) {
                            selected = self.members[a]
                                .character
                                .skills
                                .select_where(&mut self.action_rng, |id| !targets[id].is_empty());
                        }
                        if let Some(id) = selected {
                            let t = self.pick(&targets[id]).expect("合法技能应至少有一个目标");
                            self.cast_skill(a, t, id, &mut events)?;
                        } else {
                            let foes = self.candidates(a, false, true);
                            if let Some(t) = self.pick(&foes) {
                                self.basic_attack(a, t, &mut events)?;
                            }
                        }
                    }
                }
            }
            self.tick_statuses(a, &before);
        }
        let winner_team = self.winner_team();
        let truncated = winner_team.is_none() && self.round >= self.weather_plan.max_rounds;
        let done = winner_team.is_some() || truncated || self.members.iter().all(|m| m.character.hp <= 0);
        self.finished = done;
        let frame = Step {
            round: self.round,
            weather,
            actor,
            skill: selected,
            events,
            snapshot: self.snapshot(),
            winner_team,
            done,
            truncated,
        };
        if !done {
            self.round += 1;
        }
        Ok(Some(frame))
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
