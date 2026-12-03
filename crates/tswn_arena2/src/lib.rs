//! 名字竞技场2.0的独立规则入口，不链接原版引擎或任何特殊角色实现。
pub mod actions;
pub mod active_skills;
#[cfg(test)]
mod attribute_tests;
pub mod battle;
pub mod combat;
pub mod damage;
#[cfg(test)]
mod new_skill_action_tests;
#[cfg(test)]
mod new_skill_reaction_tests;
pub mod new_skills;
pub mod purify;
pub mod reactions;
pub mod rng;
pub mod runner;
#[cfg(test)]
mod skill_frequency_tests;
pub mod skills;
pub mod status;
pub mod weapon;
#[cfg(test)]
mod weapon_tests;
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
    /// 陷阱按持有者的实际行动到期；愤怒只将下一次行动视为蓄力。
    pub trap_actions: u8,
    pub trap_damage_multiplier: u8,
    pub enraged: bool,
    pub rage_active: bool,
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
    pub piercing_hits: u8,
    /// 反击每个全局行动最多成功一次，与一次性陷阱分别结算。
    pub counter_round: Option<u32>,
    /// 强袭的后续回血是不可净化的独立结算，不属于正负面状态。
    pub assault_heals: Vec<status::DelayedRecovery>,
    /// 势从智后的下一组三数中位数计算，显示时不缩回36～100。
    pub momentum: u8,
    /// 按角色下一次行动机会消耗，不按日志或画面刷新消耗。
    pub frozen_turns: u8,
    pub skills: SkillSet,
    pub weapon: Option<weapon::EquippedWeapon>,
}
impl Character {
    /// 规范身份包含装备，输入顺序变化时同名但不同装备也有稳定排序。
    pub fn identity_key(&self) -> (&str, &str, Option<&str>) {
        (&self.name, &self.team, self.weapon.as_ref().map(|weapon| weapon.name.as_str()))
    }
    /// 分身与召唤同步换算无武器基准，顶栏差值始终对应当前属性。
    pub fn scale_combat_attrs(&mut self, numerator: u32, denominator: u32) {
        for index in 0..7 {
            self.attrs[index] = (self.attrs[index] * numerator / denominator).max(1);
            if let Some(weapon) = &mut self.weapon {
                weapon.base_attrs[index] = (weapon.base_attrs[index] * numerator / denominator).max(1);
            }
        }
        if let Some(weapon) = &mut self.weapon {
            weapon.refresh_delta(&self.attrs);
        }
    }
    pub fn scale_max_hp(&mut self, numerator: u32, denominator: u32) {
        self.attrs[8] = (self.attrs[8] * numerator / denominator).max(1);
        if let Some(weapon) = &mut self.weapon {
            weapon.base_attrs[8] = (weapon.base_attrs[8] * numerator / denominator).max(1);
            weapon.refresh_delta(&self.attrs);
        }
    }
    /// 所有后缀仅作为普通队伍字符串参与派生，没有特殊身份或替换表。
    pub fn from_name(raw: &str) -> Result<Self, String> {
        let (identity, suffix) = raw.split_once('+').map_or((raw, None), |(identity, suffix)| (identity, Some(suffix)));
        let explicit_team = identity.split_once('@');
        let (name, team) = explicit_team.unwrap_or((identity, identity));
        let weapon_name = suffix.map(str::trim).filter(|name| !name.is_empty()).map(|weapon| {
            // 武器自带的战队始终忽略，统一使用持有者的有效战队。
            let weapon = weapon.split_once('@').map_or(weapon, |(name, _)| name);
            format!("{weapon}@{team}")
        });
        if weapon_name.as_ref().is_some_and(|name| name.len() > 255) {
            return Err("武器名称与战队合计不能超过255字节".into());
        }
        let normalized = weapon_name
            .as_ref()
            .map_or_else(|| identity.to_owned(), |weapon| format!("{identity}+{weapon}"));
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
        let unarmed_attrs = attributes_from_base(&base);
        let mut build = weapon_name.as_deref().map(weapon::WeaponBuild::new);
        if let Some(weapon) = &mut build {
            weapon.prepare_base(&mut base);
        }
        let mut attrs = attributes_from_base(&base);
        if let Some(weapon) = &build {
            weapon.apply_attrs(&mut attrs);
        }
        let skills = SkillSet::from_name_with_bonus(&base, &mut rng, build.as_ref().and_then(weapon::WeaponBuild::skill_bonus));
        let weapon = weapon_name.map(|name| weapon::EquippedWeapon::new(name, unarmed_attrs, &attrs));
        Ok(Self {
            raw: normalized,
            name: name.into(),
            team: team.into(),
            hp: attrs[8] as i32,
            positive: PositiveEffects::default(),
            negative: status::NegativeEffects::default(),
            pending_backstab: None,
            piercing_hits: 0,
            counter_round: None,
            assault_heals: Vec::new(),
            attrs,
            momentum: attrs[7] as u8,
            frozen_turns: 0,
            skills,
            weapon,
        })
    }
}
/// 装备和未装备共用属性换算，差值包括武器的三元组强化与直接加成。
fn attributes_from_base(base: &[u8; 128]) -> [u32; 9] {
    let mut head = base[..10].to_vec();
    head.sort_unstable();
    let mut attrs = [0; 9];
    for (attr, offset) in attrs[..8].iter_mut().zip((10..34).step_by(3)) {
        let mut values = [base[offset], base[offset + 1], base[offset + 2]];
        values.sort_unstable();
        *attr = u32::from(values[1]);
    }
    attrs[7] = u32::from(momentum_from_raw(attrs[7]));
    attrs[8] = 154 + head[3..7].iter().map(|&v| u32::from(v)).sum::<u32>();
    attrs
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
