//! 天气只由规范化的初始分队、固定seed及最高势推导，不读取战斗随机流。
use crate::{Character, damage::DamageType, rng::Random};
use serde::Serialize;
pub const WEATHER_CAPACITY: usize = 35;
pub const MAX_ROUNDS: u32 = 100_000;
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WeatherKind {
    Sandstorm,
    Blizzard,
    /// 飓风的加倍类别在开局排程时确定，整段持续期间保持不变。
    HurricanePhysical,
    HurricaneSpell,
    Downpour,
}
impl WeatherKind {
    /// 统一伤害入口按本段飓风类别加倍，查询不消耗随机数。
    pub fn boosted_damage(self) -> Option<DamageType> {
        match self {
            Self::HurricanePhysical => Some(DamageType::Physical),
            Self::HurricaneSpell => Some(DamageType::Spell),
            _ => None,
        }
    }
    pub fn id(self) -> usize {
        match self {
            Self::Sandstorm => 0,
            Self::Blizzard => 1,
            Self::HurricanePhysical | Self::HurricaneSpell => 2,
            Self::Downpour => 3,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Sandstorm => "沙尘暴",
            Self::Blizzard => "暴雪",
            Self::HurricanePhysical | Self::HurricaneSpell => "飓风",
            Self::Downpour => "暴雨",
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WeatherSlot {
    pub id: usize,
    pub name: Option<&'static str>,
}
pub fn catalog() -> Vec<WeatherSlot> {
    (0..WEATHER_CAPACITY)
        .map(|id| WeatherSlot {
            id,
            name: match id {
                0 => Some("沙尘暴"),
                1 => Some("暴雪"),
                2 => Some("飓风"),
                3 => Some("暴雨"),
                _ => None,
            },
        })
        .collect()
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WeatherPeriod {
    pub start_round: u32,
    pub duration: u32,
    pub kind: WeatherKind,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WeatherPlan {
    pub max_momentum: u8,
    pub max_rounds: u32,
    pub periods: Vec<WeatherPeriod>,
}
/// 只重排输入表示，不拆散或合并队伍；同名重复成员的数量也参与种子。
pub fn canonical_groups(mut groups: Vec<Vec<Character>>) -> Result<Vec<Vec<Character>>, String> {
    if groups.len() < 2 || groups.iter().any(Vec::is_empty) {
        return Err("至少需要两支非空队伍".into());
    }
    if groups.iter().map(Vec::len).sum::<usize>() > 256 {
        return Err("初始角色最多256名".into());
    }
    for group in &mut groups {
        group.sort_by(|a, b| (&a.name, &a.team).cmp(&(&b.name, &b.team)));
    }
    groups.sort_by(|a, b| a.iter().map(|p| (&p.name, &p.team)).cmp(b.iter().map(|p| (&p.name, &p.team))));
    Ok(groups)
}
/// 编码层级和长度，避免用换行/@拼接造成不同分队碰撞。
pub fn battle_material(groups: &[Vec<Character>], seed: &str) -> Vec<u8> {
    let mut bytes = Vec::new();
    let append = |data: &[u8], out: &mut Vec<u8>| {
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(data);
    };
    append(seed.as_bytes(), &mut bytes);
    bytes.extend_from_slice(&(groups.len() as u32).to_le_bytes());
    for group in groups {
        bytes.extend_from_slice(&(group.len() as u32).to_le_bytes());
        for player in group {
            append(player.name.as_bytes(), &mut bytes);
            append(player.team.as_bytes(), &mut bytes);
        }
    }
    bytes
}
impl WeatherPlan {
    /// 每段天气2～4回合，互不重叠；最高势仅缩短晴天间隔，不偏置天气种类。
    pub fn generate(groups: &[Vec<Character>], seed: &str, max_rounds: u32) -> Result<Self, String> {
        if !(1..=MAX_ROUNDS).contains(&max_rounds) || seed.len() > 4096 {
            return Err("天气回合上限须为1～100000，seed最多4096字节".into());
        }
        let groups = canonical_groups(groups.to_vec())?;
        let max_momentum = groups.iter().flatten().map(|c| c.momentum).max().unwrap();
        if max_momentum < 36 {
            return Err("势须为36～255".into());
        }
        let material = battle_material(&groups, seed);
        let mut timing = Random::from_material(b"arena2:weather:timing:v1", &material);
        let mut kind_rng = Random::from_material(b"arena2:weather:kind:v1", &material);
        let mut duration_rng = Random::from_material(b"arena2:weather:duration:v1", &material);
        let mut hurricane_rng = Random::from_material(b"arena2:weather:hurricane:v1", &material);
        let low = 255 - u32::from(max_momentum);
        let quiet_min = 2 + low * 10 / 219;
        let quiet_span = 2 + low * 4 / 219;
        let mut periods = Vec::new();
        let mut round = 1u32;
        loop {
            round = round.saturating_add(quiet_min + timing.range((quiet_span + 1) as usize) as u32);
            if round > max_rounds {
                break;
            }
            let duration = 2 + duration_rng.range(3) as u32;
            let kind = match kind_rng.range(4) {
                0 => WeatherKind::Sandstorm,
                1 => WeatherKind::Blizzard,
                2 if hurricane_rng.range(2) == 0 => WeatherKind::HurricanePhysical,
                2 => WeatherKind::HurricaneSpell,
                _ => WeatherKind::Downpour,
            };
            periods.push(WeatherPeriod {
                start_round: round,
                duration: duration.min(max_rounds - round + 1),
                kind,
            });
            round = round.saturating_add(duration);
        }
        Ok(Self {
            max_momentum,
            max_rounds,
            periods,
        })
    }
    pub fn at(&self, round: u32) -> Option<WeatherKind> {
        let index = self.periods.partition_point(|p| p.start_round <= round);
        index
            .checked_sub(1)
            .and_then(|i| self.periods.get(i))
            .filter(|p| round < p.start_round + p.duration)
            .map(|p| p.kind)
    }
}
