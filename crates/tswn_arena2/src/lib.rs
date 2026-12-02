//! 名字竞技场2.0的独立规则入口，不链接原版引擎或任何特殊角色实现。
pub mod combat;
pub mod rng;
pub mod skills;
use rng::Random;
use serde::Serialize;
use skills::SkillSet;
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Character {
    pub raw: String,
    pub name: String,
    pub team: String,
    /// 基础八围的顺序为攻、防、速、敏、魔、抗、智、HP。
    pub attrs: [u32; 8],
    pub hp: i32,
    pub mp: i32,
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
        let mut attrs = [0u32; 8];
        for (attr, offset) in attrs[..7].iter_mut().zip((10..31).step_by(3)) {
            let mut values = [base[offset], base[offset + 1], base[offset + 2]];
            values.sort_unstable();
            *attr = u32::from(values[1]);
        }
        attrs[7] = 154 + head[3..7].iter().map(|&v| u32::from(v)).sum::<u32>();
        let skills = SkillSet::from_name(&base, &mut rng);
        Ok(Self {
            raw: raw.into(),
            name: name.into(),
            team: team.into(),
            hp: attrs[7] as i32,
            mp: (attrs[6] >> 1) as i32,
            attrs,
            skills,
        })
    }
}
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
