//! 名字竞技场2.0的独立规则入口，不链接原版引擎或任何特殊角色实现。
pub mod actions;
pub mod active_skills;
#[cfg(test)]
mod attribute_tests;
pub mod battle;
pub mod combat;
pub mod damage;
pub mod purify;
pub mod rng;
pub mod runner;
#[cfg(test)]
mod skill_frequency_tests;
pub mod skills;
pub mod status;
pub mod weather;
#[cfg(test)]
mod weather_action_tests;
#[cfg(test)]
mod weather_distribution_tests;
#[cfg(test)]
mod weather_tests;
use rng::Random;
use serde::Serialize;
use skills::SkillSet;
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct PositiveEffects {
    pub shield: i32,
    pub iron: i32,
    pub haste_bonus: i32,
    pub haste_turns: u8,
    pub charge: bool,
    pub charge_turns: u8,
    pub iron_turns: u8,
    pub accumulate: bool,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Character {
    pub raw: String,
    pub name: String,
    pub team: String,
    /// 势接在智后，HP顺延；势存36～255实际值，其余基础参数保留原单位。
    pub attrs: [u32; 9],
    pub hp: i32,
    /// 2.0不含MP，增益由独立字段保存供净化驱散。
    pub positive: PositiveEffects,
    /// 原版控制和持续效果由独立状态保存，不恢复MP或SP字段。
    pub negative: status::NegativeEffects,
    pub pending_backstab: Option<usize>,
    /// 势从智后的下一组三数中位数计算，显示时不缩回36～100。
    pub momentum: u8,
    /// 按角色下一次行动机会消耗，不按日志或画面刷新消耗。
    pub frozen_turns: u8,
    pub skills: SkillSet,
}
impl Character {
    /// 所有后缀仅作为普通队伍字符串参与派生，没有特殊身份或替换表。
    pub fn from_name(raw: &str) -> Result<Self, String> {
        let (name, team) = raw.split_once('@').unwrap_or((raw, raw));
        if name.trim().is_empty() || name.len() > 255 || team.len() > 255 {
            return Err("名字和队伍必须有效且不超过255字节".into());
        }
        let mut team_key = vec![0];
        team_key.extend_from_slice(team.as_bytes());
        let mut name_key = vec![0];
        name_key.extend_from_slice(name.as_bytes());
        let mut rng = Random::new(&team_key);
        rng.update(&name_key, 2);
        let mut base = [0u8; 128];
        let mut index = 0;
        for &value in &rng.state {
            let mapped = (u32::from(value) * 181 + 160) & 255;
            if (89..217).contains(&mapped) {
                base[index] = (mapped & 63) as u8;
                index += 1;
            }
        }
        debug_assert_eq!(index, 128);
        let mut head = base[..10].to_vec();
        head.sort_unstable();
        let mut attrs = [0u32; 9];
        for (attr, offset) in attrs[..8].iter_mut().zip((10..34).step_by(3)) {
            let mut values = [base[offset], base[offset + 1], base[offset + 2]];
            values.sort_unstable();
            *attr = u32::from(values[1]);
        }
        attrs[7] = u32::from(momentum_from_raw(attrs[7]));
        attrs[8] = 154 + head[3..7].iter().map(|&v| u32::from(v)).sum::<u32>();
        let skills = SkillSet::from_name(&base, &mut rng);
        Ok(Self {
            raw: raw.into(),
            name: name.into(),
            team: team.into(),
            hp: attrs[8] as i32,
            positive: PositiveEffects::default(),
            negative: status::NegativeEffects::default(),
            pending_backstab: None,
            attrs,
            momentum: attrs[7] as u8,
            frozen_turns: 0,
            skills,
        })
    }
}
/// 名字基串仍为0～63；线性换算到36～255并直接显示，保持端点可达。
pub fn momentum_from_raw(value: u32) -> u8 { (36 + (value.min(63) * 219 + 31) / 63) as u8 }
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn skills_are_name_derived_and_sacrifice_has_mastery() {
        let mut levels = std::collections::BTreeSet::new();
        for n in 0..3000 {
            let raw = format!("名字{n}@测试");
            let c = Character::from_name(&raw).unwrap();
            assert_eq!(c, Character::from_name(&raw).unwrap());
            assert_eq!(c.skills.levels().len(), 70);
            let level = c.skills.level(skills::SACRIFICE).unwrap();
            if level > 0 {
                levels.insert(level);
            }
        }
        assert!(levels.len() > 5);
    }
    #[test]
    fn former_special_suffix_is_an_ordinary_team() {
        let c = Character::from_name("robot@!").unwrap();
        assert_eq!(c.name, "robot");
        assert_eq!(c.team, "!");
        assert!(c.attrs[..7].iter().all(|&v| v <= 63));
    }
}
