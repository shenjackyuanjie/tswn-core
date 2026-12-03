//! 2.0 战斗边界和统一结算上下文；不借用原版战斗或特殊角色规则。
use crate::{
    Character,
    combat::{self, SacrificeOutcome},
    damage::{self, DamageCause, DamageRequest, DamageResult, DamageType},
    rng::Random,
    skills,
    weather::{self, WeatherKind, WeatherPlan},
};
use serde::Serialize;
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Member {
    pub team_index: usize,
    pub character: Character,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Snapshot {
    pub round: u32,
    pub weather: Option<WeatherKind>,
    pub members: Vec<Member>,
    /// 将真实行动条交给原版样式的状态栏，不参与战斗计算。
    pub move_points: Vec<i32>,
}
#[derive(Debug, Clone)]
pub struct Battle {
    pub members: Vec<Member>,
    pub weather_plan: WeatherPlan,
    pub round: u32,
    pub(crate) action_rng: Random,
    pub(crate) action_cursor: usize,
    pub(crate) speed_points: Vec<i32>,
    pub(crate) finished: bool,
}
impl Battle {
    pub fn purify(&mut self, actor: usize, target: usize) -> Result<crate::purify::PurifyOutcome, String> {
        let hostile = self.check_pair(actor, target)?;
        if !hostile || actor == target {
            return Err("净化须指定敌对目标".into());
        }
        if self.members[actor].character.frozen_turns > 0 {
            return Err("冰冻期间不能释放技能".into());
        }
        let weather = self.weather();
        let (a, t) = if actor < target {
            let (l, r) = self.members.split_at_mut(target);
            (&l[actor].character, &mut r[0].character)
        } else {
            let (l, r) = self.members.split_at_mut(actor);
            (&r[0].character, &mut l[target].character)
        };
        crate::purify::resolve(a, t, &mut self.action_rng, weather, hostile)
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
                })
            })
            .collect();
        let speed_points = vec![0; members.len()];
        Ok(Self {
            members,
            action_cursor: 0,
            speed_points,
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
            move_points: self.speed_points.clone(),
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
        let a = self.members.get(actor).ok_or("使用者编号无效")?;
        let t = self.members.get(target).ok_or("目标编号无效")?;
        Ok(a.team_index != t.team_index)
    }
    /// 冰冻只消耗受影响角色自己的下一次行动机会。
    pub fn begin_action(&mut self, actor: usize) -> Result<bool, String> {
        let c = &mut self.members.get_mut(actor).ok_or("使用者编号无效")?.character;
        if c.hp <= 0 {
            return Ok(false);
        }
        if c.frozen_turns > 0 {
            c.frozen_turns -= 1;
            return Ok(false);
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
        let hostile = self.check_pair(actor, target)?;
        if let DamageCause::Skill(id) = cause {
            let expected = skills::damage_type(id).ok_or("该技能没有已登记的伤害类型")?;
            if expected != kind {
                return Err("伤害类型与技能定义不一致".into());
            }
        }
        let weather = self.weather();
        Ok(damage::apply(
            &mut self.members[target].character,
            DamageRequest {
                amount,
                damage_type: kind,
                cause,
                hostile,
                minimum_hp: 0,
            },
            weather,
        ))
    }
    pub fn sacrifice(&mut self, actor: usize, target: usize) -> Result<SacrificeOutcome, String> {
        if actor == target {
            return Err("敌方目标不能是使用者自己".into());
        }
        let hostile = self.check_pair(actor, target)?;
        if !hostile {
            return Err("舍身攻击须指定敌对目标".into());
        }
        if self.members[actor].character.frozen_turns > 0 {
            return Err("冰冻期间不能释放技能".into());
        }
        let weather = self.weather();
        let (a, t) = if actor < target {
            let (left, right) = self.members.split_at_mut(target);
            (&mut left[actor].character, &mut right[0].character)
        } else {
            let (left, right) = self.members.split_at_mut(actor);
            (&mut right[0].character, &mut left[target].character)
        };
        combat::sacrifice_with_weather(a, t, &mut self.action_rng, weather, hostile)
    }
}
