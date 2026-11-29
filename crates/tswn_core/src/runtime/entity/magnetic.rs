//! 海虎、黑暗、地狱与亚飞Ⅲ的专属状态；整数和位模式保证快照可精确复制。
use super::EntityIdx;
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct MagneticRuntime {
    pub upgraded: bool,
    pub phase: u8,
    pub super_turns: u8,
    pub super_ended: bool,
    pub haste_turns: u16,
    pub haste_factor: u16,
    pub iron_turns: u8,
    pub iron_threshold: i32,
    pub shield_pool: i32,
    pub simulate_turns: u8,
    pub robots: Vec<EntityIdx>,
    pub robot_owner: Option<EntityIdx>,
    pub last_caster: Option<EntityIdx>,
    pub last_damage: i32,
    pub million_power: bool,
    pub million_bonus: bool,
    pub tiger_curse: bool,
    pub reflecting: bool,
}
