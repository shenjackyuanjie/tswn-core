//! Rosmontic 专属状态随战斗快照复制，新战斗由默认值重新初始化。
use super::{EntityIdx, MagneticRuntime};
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct RosmonticRuntime {
    pub actions: u32,
    /// 磁场角色的阶段、护盾与模拟名单独立分配并随快照复制。
    pub magnetic: Option<Box<MagneticRuntime>>,
    /// 餐厅按需分配日志材料，普通 Boss 不分配额外容器。
    pub restaurant: Option<Box<super::RestaurantRuntime>>,
    /// 涵虚的累计失血、翻面和临时状态随快照保存，菜只使用倒计时。
    pub rv_loss: u64,
    pub rv_inequalities: u32,
    pub rv_back: bool,
    pub rv_face_bonus: bool,
    pub rv_mode: u8,
    pub rv_mode_turns: u8,
    pub rv_dodge_turns: u8,
    pub rv_charms: u32,
    pub rv_reflect: bool,
    pub rv_reflect_chain: bool,
    pub rv_vegetable_turns: u8,
    /// RC 观察层数永久保留，独立于可驱散状态；增益计时按本体行动结算。
    pub rc_observations: u64,
    pub rc_boost_turns: u8,
    /// 蓝档角色的阶段、部署指令和专属状态独立保存，支持回放快照。
    pub phase: u8,
    pub deployed: bool,
    pub commands: u8,
    pub conceal: u16,
    pub aim: u32,
    pub summon_count: u8,
    pub last_stand: u8,
    pub countering: bool,
    pub shieldless: bool,
    pub plate: bool,
    pub gap: bool,
    pub boundary: u8,
    pub death_boundary: bool,
    pub locked: bool,
    pub locked_turns: u16,
    pub locked_divisor: u16,
    pub blind_turns: u16,

    pub anger_turns: u16,
    pub taunt_turns: u16,
    pub power_bits: u64,
    /// 小队的基础威力乘区独立于战斗增益，召唤物沿归属继承。
    pub squad_power_bits: u64,
    /// 闪光持续行动数；零值兼容参考版的三次行动。
    pub squad_blind_duration: u16,
    pub attract_scale_bits: u64,
    /// 专属技能按参考槽号保存等级，动态降级和一次性技能随快照复制。
    pub levels: Vec<i32>,
    pub smart: bool,
    pub dream: u8,
    pub barrier_turns: u8,
    pub energy: u8,
    pub charged_skill: Option<usize>,
    pub child: Option<EntityIdx>,
    /// 1～3 为妖精／帕秋莉／残影，4 为分身，10～18 为人偶，20～23 为式神。
    pub child_kind: u8,
    /// 妖妖梦一批：化猫、乐团成员、招架、反魂蝶和神现均随快照保存。
    pub cat: bool,
    pub phantom_members: u8,
    pub guard: u8,

    pub butterfly_prepared: bool,
    pub butterfly_revived: bool,
    pub butterfly_turns: i16,
    pub divine_turns: u8,
    pub frost_mode: u8,
    pub illusion_count: u32,
    pub child_death_notified: bool,
    pub elements: u8,
    pub time_stop: u8,
    pub scarlet: u32,
    pub aura: bool,
    pub aura_bonus: bool,
    pub qi_bits: u64,
    /// 属性变化独立保留，状态刷新时不丢失偷取、五行和妖精的复活增益。
    /// 置零与默认倍率分开标记，避免突破指令的零防御在刷新后复原。
    pub zero_stat_mask: u8,
    pub stat_add: [i32; 7],
    pub stat_scale_bits: [u64; 7],
    /// 燃烧存储未结算的威力；普通角色也可以仅携带这一状态而不接管行动。
    pub burn_owner: Option<EntityIdx>,
    pub burn_atp_bits: u64,
    pub burn_turns: u8,
    pub rumia_moons: u32,
    /// 保存月影实际增量，区分变身前后获得的增防。
    pub rumia_def_bonus: i32,
    pub rumia_destroy: bool,
    pub charge_target: Option<EntityIdx>,
    pub resolve_used: bool,
    /// 以蓄力开始时的 HP 决定是否挂受伤打断钩子。
    pub break_on_damage: bool,
}

impl RosmonticRuntime {
    /// 难度参数只在初始化时读取，随后与战斗快照一起复制和重置。
    pub fn with_squad_balance(mut self, identity: &str) -> Self {
        if let Some(balance) = crate::namerena::boss_squad_balance(identity.split('@').next().unwrap_or(identity)) {
            self.squad_power_bits = if balance.power_scale == 1.0 {
                0
            } else {
                balance.power_scale.to_bits()
            };
            self.squad_blind_duration = balance.blind_duration;
        }
        self
    }

    /// 固定槽位与参考实现一致，动态熟练度随快照保存。
    pub fn for_boss(name: &str) -> Self {
        let levels: &[i32] = match name {
            "tigershark" => &[0, 30, 20, 25, 25, 0, 30, 0, 40],
            "dark" => &[128, 0, 0, 0, 25, 27, 30],
            "hell" => &[0, 0, 0, 0, 0, 90, 20, 20, 30, 30, 0],
            "ironbird" => &[30, 100, 0, 50, 0, 0, 96],
            "reimu" => &[0, 20, 45, 65, 100, 100],
            "marisa" => &[1000, 33, 54, 65, 150],
            "daiyousei" => &[100, 80, 70, 60, 80],
            "hong" => &[0, 100, 50, 65, 150, 200],
            "koakuma" => &[0, 200, 50, 56, 100],
            "patchouli" => &[35, 35, 45, 45, 60, 60, 67, 67, 120, 120, 300],
            "sakuya" => &[50, 35, 45, 126, 100],
            "remilia" => &[0, 70, 50, 70, 300],
            "flandre" => &[44, 45, 60, 120],
            "letty" => &[0, 48, 48, 132, 66, 132],
            "chen" => &[0, 50, 55, 60, 140],
            "alice" => &[5, 1080, 80, 28, 31, 35, 40, 50, 64, 80, 400],
            "phantom" => &[0, 40, 58, 110, 0, 100],
            "youmu" => &[30, 36, 51, 82, 0, 100],
            "yuyuko" => &[29, 55, 56, 81, 100, 300, 0],

            "ran" => &[50, 70, 80, 80],
            "yukari" => &[25, 40, 63, 223, 223, 100, 0],
            "AL1S" => &[0, 1000, 1000, 210, 100, 100, 300],
            "fox1" => &[1000, 1000, 300, 100, 100, 80],
            "fox2" => &[0, 55, 66, 256],
            "fox3" => &[5, 160, 100],
            "fox4" => &[200, 40],
            "ribbit1" => &[1000, 60, 64, 100, 100],
            "ribbit2" => &[25, 0, 110, 150, 0],
            "ribbit3" => &[256, 200, 3000, 100, 0],
            "ribbit4" => &[0, 66, 100, 100, 100],
            _ => &[],
        };
        Self {
            levels: levels.to_vec(),
            magnetic: matches!(name, "tigershark" | "dark" | "hell" | "ironbird").then(|| {
                Box::new(MagneticRuntime {
                    phase: 1,
                    shield_pool: if name == "ironbird" { 1000 } else { 0 },
                    ..Default::default()
                })
            }),
            phase: if name == "AL1S" { 1 } else { 0 },
            summon_count: if name == "AL1S" { 1 } else { 0 },
            phantom_members: if name == "phantom" { 7 } else { 0 },
            ..Self::default()
        }
    }
}
