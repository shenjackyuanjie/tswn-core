//! 2.0 战斗边界和统一结算上下文；不借用原版战斗或特殊角色规则。
use crate::{
    Character, PositiveEffects,
    combat::{self, SacrificeOutcome},
    damage::{self, DamageCause, DamageRequest, DamageResult, DamageType},
    rng::Random,
    runner::Event,
    skills,
    weather::{self, WeatherKind, WeatherPlan},
};
use serde::Serialize;
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Member {
    pub team_index: usize,
    pub character: Character,
    pub owner_id: Option<usize>,
    pub minion_kind: Option<String>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Snapshot {
    pub round: u32,
    pub weather: Option<WeatherKind>,
    pub members: Vec<Member>,
}
#[derive(Debug, Clone)]
pub struct Battle {
    pub members: Vec<Member>,
    pub weather_plan: WeatherPlan,
    pub round: u32,
    pub action_rng: Random,
    pub finished: bool,
}
impl Battle {
    pub fn purify(&mut self, actor: usize, target: usize) -> Result<crate::purify::PurifyOutcome, String> {
        self.purify_with_events(actor, target, &mut Vec::new())
    }
    /// 先结算受伤反应再驱散，净化不能抢先抹掉已经触发的致命陷阱。
    pub fn purify_with_events(
        &mut self,
        actor: usize,
        target: usize,
        events: &mut Vec<Event>,
    ) -> Result<crate::purify::PurifyOutcome, String> {
        if !self.check_pair(actor, target)? || actor == target {
            return Err("净化须指定敌对目标".into());
        }
        let a = &self.members[actor].character;
        let t = &self.members[target].character;
        if a.hp <= 0 || t.hp <= 0 {
            return Err("使用者和目标必须存活".into());
        }
        if a.frozen_turns > 0 {
            return Err("冰冻期间不能释放技能".into());
        }
        if a.skills.level(17).unwrap_or(0) == 0 {
            return Err("此名字尚未获得净化".into());
        }
        if self.weather() == Some(WeatherKind::Downpour) {
            return Err("暴雨期间无法发动技能".into());
        }
        let magic = a.stat(4);
        let accuracy = a.attrs[4] as i32;
        let evasion = (t.attrs[3] + t.attrs[5]) as i32;
        let defense = t.attrs[5] + 64;
        let multiplier = a.attack_multiplier();
        let base_power = combat::physical_power(magic, &mut self.action_rng);
        let weather = self.weather();
        let missed = !damage::skill_can_hit(weather, true) || combat::dodged(accuracy, evasion, &mut self.action_rng);
        let amount = if missed {
            0
        } else {
            (f64::from(base_power) * multiplier * crate::purify::DAMAGE_MULTIPLIER / f64::from(defense)).ceil() as i32
        };
        let damage = if missed {
            let r = damage::apply(
                &mut self.members[target].character,
                DamageRequest {
                    amount: 0,
                    damage_type: DamageType::Spell,
                    cause: DamageCause::Skill(17),
                    hostile: true,
                    minimum_hp: 0,
                },
                weather,
            );
            self.missed(actor, target, events);
            r
        } else {
            self.deal_damage_with_events(actor, target, amount, DamageType::Spell, DamageCause::Skill(17), events)?
        };
        let t = &mut self.members[target].character;
        let dispelled = damage.actual > 0 && t.positive != PositiveEffects::default();
        if damage.actual > 0 {
            t.positive = PositiveEffects::default();
            t.pending_backstab = None;
        }
        Ok(crate::purify::PurifyOutcome {
            base_power,
            damage_multiplier: crate::purify::DAMAGE_MULTIPLIER,
            damage,
            dodged: missed,
            dispelled,
        })
    }

    /// 空行分队；可在输入中写一条seed，也可由独立参数传入，不能同时指定。
    pub fn from_raw(raw: &str, seed: &str, max_rounds: u32) -> Result<Self, String> {
        let mut groups = Vec::new();
        let mut group = Vec::new();
        let mut inline_seed = None;
        for line in raw.lines() {
            let line = line.trim_end_matches(char::from(13));
            if line.trim().is_empty() {
                if !group.is_empty() {
                    groups.push(std::mem::take(&mut group));
                }
            } else if let Some(value) = line.strip_prefix("seed:") {
                if inline_seed.is_some() || !seed.is_empty() {
                    return Err("seed只允许指定一次".into());
                }
                inline_seed = Some(value.to_owned());
            } else {
                group.push(line.to_owned());
            }
        }
        if !group.is_empty() {
            groups.push(group);
        }
        // 无空行的多名字沿用原版默认：每个名字单独一队。
        if groups.len() == 1 && groups[0].len() > 1 {
            groups = groups.pop().unwrap().into_iter().map(|name| vec![name]).collect();
        }
        Self::new(groups, inline_seed.as_deref().unwrap_or(seed), max_rounds)
    }

    /// 初始成员按身份规范排序，相同阵营结构的任何输入排列得到同一状态及随机流。
    pub fn new(groups: Vec<Vec<String>>, seed: &str, max_rounds: u32) -> Result<Self, String> {
        let groups: Vec<Vec<Character>> = groups
            .into_iter()
            .map(|group| group.iter().map(|raw| Character::from_name(raw)).collect())
            .collect::<Result<_, _>>()?;
        let groups = weather::canonical_groups(groups)?;
        let plan = WeatherPlan::generate(&groups, seed, max_rounds)?;
        let action_rng = Random::from_material(b"arena2:battle:actions:v1", &weather::battle_material(&groups, seed));
        let members: Vec<Member> = groups
            .into_iter()
            .enumerate()
            .flat_map(|(team, group)| {
                group.into_iter().map(move |character| Member {
                    team_index: team,
                    character,
                    owner_id: None,
                    minion_kind: None,
                })
            })
            .collect();
        Ok(Self {
            members,
            finished: false,
            weather_plan: plan,
            round: 1,
            action_rng,
        })
    }
    pub fn weather(&self) -> Option<WeatherKind> { self.weather_plan.at(self.round) }
    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            round: self.round,
            weather: self.weather(),
            members: self.members.clone(),
        }
    }
    pub fn advance_round(&mut self) -> Result<(), String> {
        if self.round >= self.weather_plan.max_rounds {
            return Err("已到达战斗回合上限".into());
        }
        self.round += 1;
        Ok(())
    }
    fn check_pair(&self, actor: usize, target: usize) -> Result<bool, String> {
        self.members.get(actor).ok_or("使用者编号无效")?;
        self.members.get(target).ok_or("目标编号无效")?;
        Ok(self.effective_team(actor) != self.effective_team(target))
    }
    /// 冰冻只消耗受影响角色自己的下一次行动机会。
    pub fn begin_action(&mut self, actor: usize) -> Result<bool, String> {
        let c = &mut self.members.get_mut(actor).ok_or("使用者编号无效")?.character;
        c.positive.rage_active = false;
        if c.hp <= 0 {
            return Ok(false);
        }
        if c.frozen_turns > 0 {
            c.frozen_turns -= 1;
            return Ok(false);
        }
        // 陷阱在下一次实际行动前到期，蓄力陷阱在第三次实际行动前到期。
        c.positive.trap_actions = c.positive.trap_actions.saturating_sub(1);
        if c.positive.trap_actions == 0 {
            c.positive.trap_damage_multiplier = 0;
        }
        if c.positive.enraged {
            c.positive.enraged = false;
            c.positive.rage_active = true;
        }
        Ok(true)
    }
    /// 非伤害技能也必须调用此目标判定，净化/魅惑不能绕过沙尘暴。
    pub fn skill_can_hit(&self, actor: usize, target: usize, skill: usize) -> Result<bool, String> {
        if skill >= skills::NAMES.len() {
            return Err("技能尚未注册".into());
        }
        Ok(damage::skill_can_hit(self.weather(), self.check_pair(actor, target)?))
    }
    /// 所有新技能、持续伤害和反弹都经此入口；反弹必须传入原伤害类型。
    pub fn deal_damage(
        &mut self,
        actor: usize,
        target: usize,
        amount: i32,
        kind: DamageType,
        cause: DamageCause,
    ) -> Result<DamageResult, String> {
        self.deal_damage_with_events(actor, target, amount, kind, cause, &mut Vec::new())
    }
    /// 所有实际战斗伤害统一触发日志和受伤反应，包括公开手动入口。
    pub fn deal_damage_with_events(
        &mut self,
        actor: usize,
        target: usize,
        amount: i32,
        kind: DamageType,
        cause: DamageCause,
        events: &mut Vec<Event>,
    ) -> Result<DamageResult, String> {
        let hostile = self.check_pair(actor, target)?;
        if let DamageCause::Skill(id) = cause {
            if self.weather() == Some(WeatherKind::Downpour) {
                return Err("暴雨期间无法发动技能".into());
            }
            if !skills::accepts_damage_type(id, kind) {
                return Err("伤害类型与技能定义不一致".into());
            }
        }
        let weather = self.weather();
        let minimum_hp = if actor == target && cause == DamageCause::Skill(skills::SACRIFICE) {
            1
        } else {
            0
        };
        let result = damage::apply(
            &mut self.members[target].character,
            DamageRequest {
                amount,
                damage_type: kind,
                cause,
                hostile,
                minimum_hp,
            },
            weather,
        );
        if result.weather_evaded {
            self.missed(actor, target, events);
        } else {
            self.record_damage(actor, target, &result, cause, events)?;
        }
        Ok(result)
    }
    pub fn sacrifice(&mut self, actor: usize, target: usize) -> Result<SacrificeOutcome, String> {
        self.sacrifice_with_events(actor, target, &mut Vec::new())
    }
    /// 自伤、反应和对敌伤害逐段结算，反应致死时不继续输出后段攻击。
    pub fn sacrifice_with_events(
        &mut self,
        actor: usize,
        target: usize,
        events: &mut Vec<Event>,
    ) -> Result<SacrificeOutcome, String> {
        if actor == target || !self.check_pair(actor, target)? {
            return Err("舍身攻击须指定敌对目标".into());
        }
        let a = &self.members[actor].character;
        if a.hp <= 0 || self.members[target].character.hp <= 0 {
            return Err("舍身攻击的使用者和目标都必须存活".into());
        }
        if a.frozen_turns > 0 {
            return Err("冰冻期间不能释放技能".into());
        }
        if a.skills.level(skills::SACRIFICE).unwrap_or(0) == 0 {
            return Err("此名字尚未获得舍身攻击".into());
        }
        if self.weather() == Some(WeatherKind::Downpour) {
            return Err("暴雨期间无法发动技能".into());
        }
        let power = (f64::from(combat::physical_power(a.stat(0), &mut self.action_rng)) * a.attack_multiplier()).ceil() as i32;
        let amount = (f64::from(power) / f64::from(a.attrs[1] + 64)).ceil() as i32;
        let own = self.deal_damage_with_events(
            actor,
            actor,
            amount,
            DamageType::Physical,
            DamageCause::Skill(skills::SACRIFICE),
            events,
        )?;
        let target_base_damage = own.actual.saturating_mul(3);
        let weather_evaded = !damage::skill_can_hit(self.weather(), true);
        let active = self.members[actor].character.hp > 0 && self.members[target].character.hp > 0;
        let target_dodged = !active
            || weather_evaded
            || (target_base_damage > 0
                && combat::dodged(
                    self.members[actor].character.stat(3),
                    self.members[target].character.stat(3),
                    &mut self.action_rng,
                ));
        let hit = if target_dodged {
            if active {
                self.missed(actor, target, events);
            }
            DamageResult {
                damage_type: DamageType::Physical,
                attempted: 0,
                actual: 0,
                hp_after: self.members[target].character.hp,
                weather_evaded,
                freeze_applied: false,
            }
        } else {
            self.deal_damage_with_events(
                actor,
                target,
                target_base_damage,
                DamageType::Physical,
                DamageCause::Skill(skills::SACRIFICE),
                events,
            )?
        };
        Ok(SacrificeOutcome {
            skill_id: skills::SACRIFICE,
            self_damage: own.actual,
            target_base_damage,
            target_damage: hit.actual,
            self_hp: own.hp_after,
            target_hp: hit.hp_after,
            target_dodged,
            self_damage_type: DamageType::Physical,
            target_damage_type: DamageType::Physical,
            weather_evaded,
            self_frozen: own.freeze_applied,
            target_frozen: hit.freeze_applied,
        })
    }
}
