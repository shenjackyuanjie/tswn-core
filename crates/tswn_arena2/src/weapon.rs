//! 2.0通用武器：所有名称使用同一RC4规则，不包含命名武器或身份特判。
use crate::{rng::Random, skills};
use serde::Serialize;
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EquippedWeapon {
    pub name: String,
    /// 未装备时的对应属性；分身衰减时与装备后的属性同步换算。
    pub base_attrs: [u32; 9],
    pub attr_delta: [i32; 9],
}
impl EquippedWeapon {
    pub fn new(name: String, base_attrs: [u32; 9], attrs: &[u32; 9]) -> Self {
        Self {
            name,
            base_attrs,
            attr_delta: std::array::from_fn(|i| attrs[i] as i32 - base_attrs[i] as i32),
        }
    }
    pub fn refresh_delta(&mut self, attrs: &[u32; 9]) {
        self.attr_delta = std::array::from_fn(|i| attrs[i] as i32 - self.base_attrs[i] as i32);
    }
}
pub struct WeaponBuild {
    seed: [u8; 256],
    attr_bonus: [i32; 8],
    skill_index: usize,
    skill_factor: u32,
}
impl WeaponBuild {
    /// 通用武器的种子、八围分配与原版一致，技能抽样池适配2.0已注册槽。
    pub fn new(name: &str) -> Self {
        let mut key = vec![0];
        key.extend_from_slice(name.as_bytes());
        let mut rng = Random::new(&key);
        rng.update(&key, 1);
        let seed = rng.state.map(|value| value & 63);
        let skill_index = rng.range(skills::NAMES.len() + 5);
        let attr_index = rng.range(8);
        let mut weights = [0i32; 8];
        for index in 0..8 {
            let value = i32::from(seed[40 + index]);
            weights[index] = if attr_index == 6 {
                value
            } else if value > 53 {
                value - 50
            } else {
                0
            };
        }
        if attr_index != 6 {
            weights[attr_index] = 18;
        }
        let positive = weights.iter().filter(|&&value| value > 0).count() as i32;
        let sum = weights.iter().filter(|&&value| value > 0).sum::<i32>() * 3;
        let mut head: [u8; 8] = seed[..8].try_into().unwrap();
        head.sort_unstable();
        let total = i32::from(head[1]) + i32::from(head[4]) + positive;
        let mut attr_bonus = [0; 8];
        if sum > 0 {
            let mut remaining = total;
            for i in 0..7 {
                let value = total * weights[i] / sum;
                remaining -= value * 3;
                attr_bonus[i] = value;
            }
            if weights[7] > 0 {
                attr_bonus[7] = remaining;
            }
        }
        Self {
            seed,
            attr_bonus,
            skill_index,
            skill_factor: 0,
        }
    }
    /// 只强化原七围三元组；势独立于八围，不受武器修改。
    pub fn prepare_base(&mut self, base: &mut [u8; 128]) {
        let original = *base;
        let mut total = 0i32;
        for offset in (10..31).step_by(3) {
            let differences: [i32; 3] =
                std::array::from_fn(|i| i32::from(self.seed[offset + i]) - i32::from(original[offset + i]));
            if differences.iter().all(|&value| value > 0) {
                let target = offset + (differences.iter().sum::<i32>() % 3) as usize;
                let delta = (i32::from(self.seed[target]) - i32::from(base[target])) / 2 + 1;
                if delta > 0 {
                    base[target] = (i32::from(base[target]) + delta) as u8;
                }
            }
            total += differences.iter().map(|value| value.abs()).sum::<i32>();
        }
        self.skill_factor = ((480 - total) / 6).max(0) as u32;
    }
    pub fn apply_attrs(&self, attrs: &mut [u32; 9]) {
        for (index, bonus) in self.attr_bonus.iter().enumerate() {
            let target = if index == 7 { 8 } else { index };
            attrs[target] = (attrs[target] as i64 + i64::from(*bonus)).max(0) as u32;
        }
    }
    pub fn skill_bonus(&self) -> Option<(usize, u32)> {
        (self.skill_index < skills::NAMES.len() && self.skill_factor > 0).then_some((self.skill_index, self.skill_factor))
    }
}
