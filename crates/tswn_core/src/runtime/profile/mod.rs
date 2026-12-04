//! 默认游戏规则的配置入口：导出名称、主动技能分类、注册、导入与 handler 绑定。
//!
//! [`default_custom_runtime_import_config`] 组装普通名字、Boss、Boost、召唤物与
//! bed2 的运行配置。`registry` 描述技能/状态/种类/槽，`import` 将构建资料转成模板，
//! `hooks` 提供阶段实现；这三部分共同将游戏机制接入 Runtime。
//! `exports` 集中默认导出名常量，`errors` 集中导入链路错误与 `From` 转换。
//! export_name 用于查找与导入，legacy key 用于兼容原游戏的技能/状态类别。
//! 新机制可以沿注册、导入、函数绑定和数据投影四个环节接入。

use super::*;
use crate::runtime::entity::ScoreSkillHookPlanEntry;

mod errors;
mod exports;
mod hooks;
mod import;
mod registry;

pub use errors::*;
pub use exports::*;
pub use hooks::*;
pub use registry::*;

/// 内置主动技能枚举，覆盖普通技能、召唤物技能与武器/修改器技能。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuiltinActiveSkill {
    Fire,
    Ice,
    Thunder,
    Quake,
    Absorb,
    Poison,
    Rapid,
    Critical,
    Half,
    Exchange,
    Berserk,
    Charm,
    Haste,
    Slow,
    Curse,
    Heal,
    Revive,
    Disperse,
    Iron,
    Charge,
    Accumulate,
    Assassinate,
    Summon,
    SummonExplode,
    Clone,
    Shadow,
    Possess,
    WeaponS11,
    WeaponDeathNote,
    WeaponXuanYue,
    RinickIceAge,
    RinickYuriControl,
    #[cfg(feature = "new_skills")]
    Trap,
    #[cfg(feature = "new_skills")]
    Wither,
}

/// 受伤后由内置被动链执行的技能，按注册表的导出名称区分。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuiltinPostDamageSkill {
    Upgrade,
    Hide,
    Counter,
    Assassinate,
    SummonShareDamage,
    WeaponDeathNote,
    WeaponXuanYue,
}

impl BuiltinPostDamageSkill {
    pub fn from_export_name(export_name: &str) -> Option<Self> {
        Some(match export_name {
            DEFAULT_CORE_UPGRADE_SKILL_EXPORT => Self::Upgrade,
            DEFAULT_CORE_HIDE_SKILL_EXPORT => Self::Hide,
            DEFAULT_CORE_COUNTER_SKILL_EXPORT => Self::Counter,
            DEFAULT_CORE_SUMMON_SHARE_DAMAGE_SKILL_EXPORT => Self::SummonShareDamage,
            DEFAULT_CORE_WEAPON_DEATH_NOTE_SKILL_EXPORT => Self::WeaponDeathNote,
            DEFAULT_CORE_WEAPON_XUAN_YUE_COUNTER_SKILL_EXPORT => Self::WeaponXuanYue,
            name if name == BuiltinActiveSkill::Assassinate.export_name() => Self::Assassinate,
            _ => return None,
        })
    }

    /// 死亡笔记和影袭排在静态钩子之后，同级按实际登记顺序执行。
    pub const fn priority(self) -> i32 {
        match self {
            Self::WeaponDeathNote => i32::MAX - 1,
            Self::Assassinate => i32::MAX,
            _ => 0,
        }
    }
}

/// 火焰精通状态的 legacy 兼容键。
pub const PLAIN_FIRE_STATE_KEY: u32 = 0;
/// 冰冻状态的 legacy 兼容键。
pub const PLAIN_ICE_STATE_KEY: u32 = 1;
/// 狂暴状态的 legacy 兼容键。
pub const PLAIN_BERSERK_STATE_KEY: u32 = 10;
/// 诅咒状态的 legacy 兼容键。
pub const PLAIN_CURSE_STATE_KEY: u32 = 73;
/// 护盾状态的 legacy 兼容键。
pub const PLAIN_SHIELD_STATE_KEY: u32 = 74;
/// 中毒状态的 legacy 兼容键。
pub const PLAIN_POISON_STATE_KEY: u32 = 75;
/// 魅惑状态的 legacy 兼容键。
pub const PLAIN_CHARM_STATE_KEY: u32 = 76;
/// 疾走状态的 legacy 兼容键。
pub const PLAIN_HASTE_STATE_KEY: u32 = 77;
/// 迟缓状态的 legacy 兼容键。
pub const PLAIN_SLOW_STATE_KEY: u32 = 78;
/// 铁壁状态的 legacy 兼容键。
pub const PLAIN_IRON_STATE_KEY: u32 = 79;
/// 新冠 Boss 变异状态的 legacy 兼容键。
pub const PLAIN_COVID_BOSS_STATE_KEY: u32 = 90;
/// 新冠传染状态的 legacy 兼容键。
pub const PLAIN_COVID_INFECTION_STATE_KEY: u32 = 91;
/// 懒癌 Boss 加成状态的 legacy 兼容键。
pub const PLAIN_LAZY_BOSS_STATE_KEY: u32 = 92;
/// 懒癌传染状态的 legacy 兼容键。
pub const PLAIN_LAZY_INFECTION_STATE_KEY: u32 = 93;
/// 一拳超人 Boss状态的 legacy 兼容键。
pub const PLAIN_SAITAMA_BOSS_STATE_KEY: u32 = 94;
/// 马里奥成长状态的 legacy 兼容键。
pub const PLAIN_MARIO_BOSS_STATE_KEY: u32 = 95;
/// 实验体「颅骨重击」附加的易伤状态的 legacy 兼容键。
pub const PLAIN_TESTSUBJECT_SKULL_FRACTURE_STATE_KEY: u32 = 96;
/// 实验体第三阶段无实体状态的 legacy 兼容键。
pub const PLAIN_TESTSUBJECT_NO_ENTITY_STATE_KEY: u32 = 97;

/// 默认规则会产生的 legacy state key，按原始值升序冻结给 encoder 分类词表。
///
/// 新状态接入时必须同步追加，否则 encoder 的 `state.legacy_order_key` 词表会把
/// 该键判为未知类别并直接报错。
pub const PLAIN_STATE_LEGACY_KEYS: [u32; 18] = [
    PLAIN_FIRE_STATE_KEY,
    PLAIN_ICE_STATE_KEY,
    PLAIN_BERSERK_STATE_KEY,
    PLAIN_CURSE_STATE_KEY,
    PLAIN_SHIELD_STATE_KEY,
    PLAIN_POISON_STATE_KEY,
    PLAIN_CHARM_STATE_KEY,
    PLAIN_HASTE_STATE_KEY,
    PLAIN_SLOW_STATE_KEY,
    PLAIN_IRON_STATE_KEY,
    PLAIN_COVID_BOSS_STATE_KEY,
    PLAIN_COVID_INFECTION_STATE_KEY,
    PLAIN_LAZY_BOSS_STATE_KEY,
    PLAIN_LAZY_INFECTION_STATE_KEY,
    PLAIN_SAITAMA_BOSS_STATE_KEY,
    PLAIN_MARIO_BOSS_STATE_KEY,
    PLAIN_TESTSUBJECT_SKULL_FRACTURE_STATE_KEY,
    PLAIN_TESTSUBJECT_NO_ENTITY_STATE_KEY,
];

impl BuiltinActiveSkill {
    /// 核心主动技能集合；集合顺序即模型技能编号。
    pub const CORE: [Self; 25] = [
        Self::Fire,
        Self::Ice,
        Self::Thunder,
        Self::Quake,
        Self::Absorb,
        Self::Poison,
        Self::Rapid,
        Self::Critical,
        Self::Half,
        Self::Exchange,
        Self::Berserk,
        Self::Charm,
        Self::Haste,
        Self::Slow,
        Self::Curse,
        Self::Heal,
        Self::Revive,
        Self::Disperse,
        Self::Iron,
        Self::Charge,
        Self::Accumulate,
        Self::Assassinate,
        Self::Summon,
        Self::Clone,
        Self::Shadow,
    ];

    /// 全部内置主动技能，含武器与属性修改器技能。
    pub const ALL: [Self; 31 + 2 * cfg!(feature = "new_skills") as usize] = [
        Self::Fire,
        Self::Ice,
        Self::Thunder,
        Self::Quake,
        Self::Absorb,
        Self::Poison,
        Self::Rapid,
        Self::Critical,
        Self::Half,
        Self::Exchange,
        Self::Berserk,
        Self::Charm,
        Self::Haste,
        Self::Slow,
        Self::Curse,
        Self::Heal,
        Self::Revive,
        Self::Disperse,
        Self::Iron,
        Self::Charge,
        Self::Accumulate,
        Self::Assassinate,
        Self::Summon,
        Self::Clone,
        Self::Shadow,
        Self::Possess,
        Self::WeaponS11,
        Self::WeaponDeathNote,
        Self::WeaponXuanYue,
        Self::RinickIceAge,
        Self::RinickYuriControl,
        #[cfg(feature = "new_skills")]
        Self::Trap,
        #[cfg(feature = "new_skills")]
        Self::Wither,
    ];

    /// 原游戏中的技能兼容键，用于 score 与 legacy 输入。
    pub const fn legacy_key(self) -> usize {
        match self {
            Self::Fire => 0,
            Self::Ice => 1,
            Self::Thunder => 2,
            Self::Quake => 3,
            Self::Absorb => 4,
            Self::Poison => 5,
            Self::Rapid => 6,
            Self::Critical => 7,
            Self::Half => 8,
            Self::Exchange => 9,
            Self::Berserk => 10,
            Self::Charm => 11,
            Self::Haste => 12,
            Self::Slow => 13,
            Self::Curse => 14,
            Self::Heal => 15,
            Self::Revive => 16,
            Self::Disperse => 17,
            Self::Iron => 18,
            Self::Charge => 19,
            Self::Accumulate => 20,
            Self::Assassinate => 21,
            Self::Summon => 22,
            Self::SummonExplode => 255,
            Self::Clone => 23,
            Self::Shadow => 24,
            Self::Possess => 43,
            Self::WeaponS11 => 44,
            Self::WeaponDeathNote => 45,
            Self::WeaponXuanYue => 46,
            Self::RinickIceAge => 47,
            Self::RinickYuriControl => 48,
            #[cfg(feature = "new_skills")]
            Self::Trap => crate::namerena::TRAP_SKILL_KEY,
            #[cfg(feature = "new_skills")]
            Self::Wither => crate::namerena::WITHER_SKILL_KEY,
        }
    }

    /// 注册表内的本地名。
    pub const fn local_name(self) -> &'static str {
        match self {
            Self::Fire => "fire",
            Self::Ice => "ice",
            Self::Thunder => "thunder",
            Self::Quake => "quake",
            Self::Absorb => "absorb",
            Self::Poison => "poison",
            Self::Rapid => "rapid",
            Self::Critical => "critical",
            Self::Half => "half",
            Self::Exchange => "exchange",
            Self::Berserk => "berserk",
            Self::Charm => "charm",
            Self::Haste => "haste",
            Self::Slow => "slow",
            Self::Curse => "curse",
            Self::Heal => "heal",
            Self::Revive => "revive",
            Self::Disperse => "disperse",
            Self::Iron => "iron",
            Self::Charge => "charge",
            Self::Accumulate => "accumulate",
            Self::Assassinate => "assassinate",
            Self::Summon => "summon",
            Self::SummonExplode => "summon-explode",
            Self::Clone => "clone",
            Self::Shadow => "shadow",
            Self::Possess => "minion-possess",
            Self::WeaponS11 => "weapon-s11",
            Self::WeaponDeathNote => "weapon-death-note",
            Self::WeaponXuanYue => "weapon-xuan-yue-counter",
            Self::RinickIceAge => "weapon-rinick-ice-age",
            Self::RinickYuriControl => "weapon-rinick-yuri-control",
            #[cfg(feature = "new_skills")]
            Self::Trap => "trap",
            #[cfg(feature = "new_skills")]
            Self::Wither => "wither",
        }
    }

    /// 导出名，用于导入与跨版本查找。
    pub const fn export_name(self) -> &'static str {
        match self {
            Self::Fire => "core.skill.fire",
            Self::Ice => "core.skill.ice",
            Self::Thunder => "core.skill.thunder",
            Self::Quake => "core.skill.quake",
            Self::Absorb => "core.skill.absorb",
            Self::Poison => "core.skill.poison",
            Self::Rapid => "core.skill.rapid",
            Self::Critical => "core.skill.critical",
            Self::Half => "core.skill.half",
            Self::Exchange => "core.skill.exchange",
            Self::Berserk => "core.skill.berserk",
            Self::Charm => "core.skill.charm",
            Self::Haste => "core.skill.haste",
            Self::Slow => "core.skill.slow",
            Self::Curse => "core.skill.curse",
            Self::Heal => "core.skill.heal",
            Self::Revive => "core.skill.revive",
            Self::Disperse => "core.skill.disperse",
            Self::Iron => "core.skill.iron",
            Self::Charge => "core.skill.charge",
            Self::Accumulate => "core.skill.accumulate",
            Self::Assassinate => "core.skill.assassinate",
            Self::Summon => "core.skill.summon",
            Self::SummonExplode => DEFAULT_CORE_SUMMON_EXPLODE_SKILL_EXPORT,
            Self::Clone => "core.skill.clone",
            Self::Shadow => "core.skill.shadow",
            Self::Possess => DEFAULT_CUSTOM_MINION_POSSESS_SKILL_EXPORT,
            Self::WeaponS11 => DEFAULT_CORE_WEAPON_S11_SKILL_EXPORT,
            Self::WeaponDeathNote => DEFAULT_CORE_WEAPON_DEATH_NOTE_SKILL_EXPORT,
            Self::WeaponXuanYue => DEFAULT_CORE_WEAPON_XUAN_YUE_COUNTER_SKILL_EXPORT,
            Self::RinickIceAge => DEFAULT_CORE_WEAPON_RINICK_ICE_AGE_SKILL_EXPORT,
            Self::RinickYuriControl => DEFAULT_CORE_WEAPON_RINICK_YURI_CONTROL_SKILL_EXPORT,
            #[cfg(feature = "new_skills")]
            Self::Trap => "core.skill.trap",
            #[cfg(feature = "new_skills")]
            Self::Wither => "core.skill.wither",
        }
    }

    /// 该技能的默认目标策略。
    pub const fn target_policy(self) -> TargetPolicy {
        match self {
            #[cfg(feature = "new_skills")]
            Self::Trap => TargetPolicy::None,
            Self::Iron
            | Self::Charge
            | Self::Accumulate
            | Self::Summon
            | Self::Clone
            | Self::Shadow
            | Self::WeaponS11
            | Self::WeaponDeathNote
            | Self::WeaponXuanYue => TargetPolicy::None,
            Self::Haste | Self::Heal | Self::Revive => TargetPolicy::Ally,
            _ => TargetPolicy::Enemy,
        }
    }

    /// 按兼容键反查内置技能。
    pub fn from_legacy_key(key: usize) -> Option<Self> { Self::ALL.into_iter().find(|skill| skill.legacy_key() == key) }

    /// 按导出名反查内置技能。
    pub fn from_export_name(export_name: &str) -> Option<Self> {
        if export_name == DEFAULT_CORE_SUMMON_EXPLODE_SKILL_EXPORT {
            return Some(Self::SummonExplode);
        }
        Self::ALL.into_iter().find(|skill| skill.export_name() == export_name)
    }
}

/// 内置技能在注册表中的 ID 映射，以及 score 用的 hook 计划缓存。
#[derive(Debug, Clone)]
pub struct BuiltinSkillImportMap {
    plain_by_legacy_key: [Option<SkillId>; 35],
    score_hook_plan: Vec<ScoreSkillHookPlanEntry>,
    score_hook_plan_needs_active_sort: bool,
    special_skill_ids: [Option<SkillId>; 9],
    #[cfg(feature = "new_skills")]
    trap_skill_id: Option<SkillId>,
    #[cfg(feature = "new_skills")]
    wither_skill_id: Option<SkillId>,
}

impl BuiltinSkillImportMap {
    /// 从注册表构建内置技能映射；导出名缺失会 panic。
    pub fn new(registry: &ExtensionRegistry) -> Self {
        let mut active_by_legacy_key = [None; 256];
        for skill in BuiltinActiveSkill::ALL {
            active_by_legacy_key[skill.legacy_key()] = registry.skill_id_by_export_name(skill.export_name());
        }
        let mut plain_by_legacy_key = [None; 35];
        plain_by_legacy_key[..25].copy_from_slice(&active_by_legacy_key[..25]);
        for (key, export_name) in [
            DEFAULT_CORE_DEFEND_SKILL_EXPORT,
            DEFAULT_CORE_PROTECT_SKILL_EXPORT,
            DEFAULT_CORE_REFLECT_SKILL_EXPORT,
            DEFAULT_CORE_RERAISE_SKILL_EXPORT,
            DEFAULT_CORE_SHIELD_SKILL_EXPORT,
            DEFAULT_CORE_COUNTER_SKILL_EXPORT,
            DEFAULT_CORE_MERGE_SKILL_EXPORT,
            DEFAULT_CORE_ZOMBIE_SKILL_EXPORT,
            DEFAULT_CORE_UPGRADE_SKILL_EXPORT,
            DEFAULT_CORE_HIDE_SKILL_EXPORT,
        ]
        .into_iter()
        .enumerate()
        {
            plain_by_legacy_key[25 + key] = registry.skill_id_by_export_name(export_name);
        }
        let mut score_hook_plan = Vec::new();
        for (legacy_key, skill_id) in plain_by_legacy_key.iter().copied().enumerate() {
            let Some(skill_id) = skill_id else {
                continue;
            };
            let spec = registry
                .skill(skill_id)
                .unwrap_or_else(|| panic!("默认 score 技能映射引用了未知技能 {}", skill_id.0));
            let mut hooks = spec.hook_mask.0 & 0xff;
            while hooks != 0 {
                let hook_index = hooks.trailing_zeros() as u8;
                hooks &= hooks - 1;
                score_hook_plan.push(ScoreSkillHookPlanEntry {
                    legacy_key,
                    hook_index,
                    skill_id: spec.id,
                    target_policy: spec.target_policy,
                    priority: spec.priority,
                    post_action_phase: spec.post_action_phase,
                    registration_order: spec.registration_order,
                });
            }
        }
        score_hook_plan.sort_by_key(|entry| (entry.hook_index, entry.priority, entry.registration_order));
        let score_hook_plan_needs_active_sort = score_hook_plan
            .windows(2)
            .any(|pair| pair[0].hook_index == pair[1].hook_index && pair[0].priority == pair[1].priority);
        Self {
            plain_by_legacy_key,
            #[cfg(feature = "new_skills")]
            trap_skill_id: active_by_legacy_key[BuiltinActiveSkill::Trap.legacy_key()],
            #[cfg(feature = "new_skills")]
            wither_skill_id: active_by_legacy_key[BuiltinActiveSkill::Wither.legacy_key()],
            score_hook_plan,
            score_hook_plan_needs_active_sort,
            special_skill_ids: [
                registry.skill_id_by_export_name(BuiltinActiveSkill::Fire.export_name()),
                registry.skill_id_by_export_name(DEFAULT_CORE_SUMMON_EXPLODE_SKILL_EXPORT),
                registry.skill_id_by_export_name(DEFAULT_CORE_SUMMON_SHARE_DAMAGE_SKILL_EXPORT),
                registry.skill_id_by_export_name(DEFAULT_CUSTOM_MINION_POSSESS_SKILL_EXPORT),
                registry.skill_id_by_export_name(DEFAULT_CORE_WEAPON_S11_SKILL_EXPORT),
                registry.skill_id_by_export_name(DEFAULT_CORE_WEAPON_DEATH_NOTE_SKILL_EXPORT),
                registry.skill_id_by_export_name(DEFAULT_CORE_WEAPON_XUAN_YUE_COUNTER_SKILL_EXPORT),
                registry.skill_id_by_export_name(DEFAULT_CORE_WEAPON_RINICK_ICE_AGE_SKILL_EXPORT),
                registry.skill_id_by_export_name(DEFAULT_CORE_WEAPON_RINICK_YURI_CONTROL_SKILL_EXPORT),
            ],
        }
    }

    /// 只解析数字 score 召唤物需要的四个技能，避免首次触发时扫描整张 legacy 映射表。
    pub fn new_score_minions(registry: &ExtensionRegistry) -> Self {
        Self {
            plain_by_legacy_key: [None; 35],
            #[cfg(feature = "new_skills")]
            trap_skill_id: None,
            #[cfg(feature = "new_skills")]
            wither_skill_id: None,
            score_hook_plan: Vec::new(),
            score_hook_plan_needs_active_sort: false,
            special_skill_ids: [
                registry.skill_id_by_export_name(BuiltinActiveSkill::Fire.export_name()),
                registry.skill_id_by_export_name(DEFAULT_CORE_SUMMON_EXPLODE_SKILL_EXPORT),
                registry.skill_id_by_export_name(DEFAULT_CORE_SUMMON_SHARE_DAMAGE_SKILL_EXPORT),
                registry.skill_id_by_export_name(DEFAULT_CUSTOM_MINION_POSSESS_SKILL_EXPORT),
                None,
                None,
                None,
                None,
                None,
            ],
        }
    }

    /// 按索引取召唤物专用技能 ID；默认 profile 未注册该索引时 panic。
    fn special_skill_id(&self, index: usize) -> SkillId {
        self.special_skill_ids[index].unwrap_or_else(|| panic!("runtime 默认 profile 未注册召唤物技能索引 {index}"))
    }

    /// 把导入的技能条目与各顺序键落成 [`SkillLoadout`]：固定键映射到 lane，未列入行动序的 lane 追加到末尾。
    fn finish_import(
        &self,
        imported: Vec<(usize, SkillId, u32, bool, Option<crate::namerena::SkillBoost>)>,
        merge_lane_order_keys: &[usize],
        active_order_keys: &[usize],
        pre_action_order_keys: &[usize],
        post_damage_order_keys: &[usize],
        post_action_after_states_keys: &[(u64, usize)],
    ) -> SkillLoadout {
        let mut lane_by_key = vec![usize::MAX; imported.iter().map(|(key, _, _, _, _)| *key).max().unwrap_or(0) + 1];
        for (lane, (key, _, _, _, _)) in imported.iter().enumerate() {
            lane_by_key[*key] = lane;
        }
        let lane_for_key = |key: usize| lane_by_key.get(key).copied().filter(|lane| *lane != usize::MAX);
        let merge_lane_order = merge_lane_order_keys.iter().filter_map(|key| lane_for_key(*key)).collect::<Vec<_>>();
        let mut active_order = active_order_keys.iter().filter_map(|key| lane_for_key(*key)).collect::<Vec<_>>();
        let mut active_lanes = vec![false; imported.len()];
        for &lane in &active_order {
            active_lanes[lane] = true;
        }
        for lane in 0..imported.len() {
            if !active_lanes[lane] {
                active_order.push(lane);
            }
        }
        let pre_action_order = pre_action_order_keys.iter().filter_map(|key| lane_for_key(*key)).collect::<Vec<_>>();
        let post_damage_order = post_damage_order_keys.iter().filter_map(|key| lane_for_key(*key)).collect::<Vec<_>>();
        let post_action_after_states = post_action_after_states_keys
            .iter()
            .filter_map(|(cursor, key)| lane_for_key(*key).map(|lane| (*cursor, lane)))
            .collect::<Vec<_>>();

        let fixed_lane_keys = imported.iter().map(|(key, _, _, _, _)| *key).collect::<Vec<_>>();
        let boosted = imported.iter().map(|(_, _, _, boosted, _)| *boosted).collect::<Vec<_>>();
        SkillLoadout::from_skill_levels_and_boosts(
            imported.into_iter().map(|(_, skill_id, level, _, boost)| (skill_id, level, boost)),
        )
        .with_fixed_lane_keys(fixed_lane_keys)
        .with_boosted_flags(boosted)
        .with_merge_lane_order(merge_lane_order)
        .with_active_order(active_order)
        .with_pre_action_order(pre_action_order)
        .with_post_damage_order(post_damage_order)
        .with_post_action_after_states(post_action_after_states)
    }

    /// 将 namerena 纯数据技能表解析为 Runtime loadout。
    pub fn import_namerena(&self, spec: &crate::namerena::SkillLoadoutSpec) -> SkillLoadout {
        use crate::namerena::BuiltinSkillRef;

        let imported = spec
            .entries
            .iter()
            .filter_map(|entry| {
                let skill_id = match entry.skill {
                    #[cfg(feature = "new_skills")]
                    BuiltinSkillRef::Normal(crate::namerena::TRAP_SKILL_KEY) => self.trap_skill_id,
                    #[cfg(feature = "new_skills")]
                    BuiltinSkillRef::Normal(crate::namerena::WITHER_SKILL_KEY) => self.wither_skill_id,
                    BuiltinSkillRef::Normal(kind_key) => self.plain_by_legacy_key.get(kind_key).copied().flatten(),
                    BuiltinSkillRef::SummonFire => self.special_skill_ids[0],
                    BuiltinSkillRef::SummonExplode => self.special_skill_ids[1],
                    BuiltinSkillRef::SummonShareDamage => self.special_skill_ids[2],
                    BuiltinSkillRef::Possess => self.special_skill_ids[3],
                    BuiltinSkillRef::WeaponS11 => self.special_skill_ids[4],
                    BuiltinSkillRef::WeaponDeathNote => self.special_skill_ids[5],
                    BuiltinSkillRef::WeaponXuanYue => self.special_skill_ids[6],
                    BuiltinSkillRef::RinickIceAge => self.special_skill_ids[7],
                    BuiltinSkillRef::RinickYuriControl => self.special_skill_ids[8],
                }?;
                Some((entry.key, skill_id, entry.level, entry.boosted, entry.boost.clone()))
            })
            .collect();
        self.finish_import(
            imported,
            &spec.fixed_lanes,
            &spec.active_order,
            &spec.pre_action_order,
            &spec.post_damage_order,
            &spec.post_action_after_states,
        )
        .with_effective_skill_weights(
            spec.effective_skill_weights.as_deref(),
            spec.effective_skill_redistribution,
            spec.effective_skill_adjustment.as_deref(),
        )
    }

    /// 原地重填标准 score profile 技能表，复用上一轮的所有 SmallVec 容量。
    pub fn reset_score_profile(
        &self,
        loadout: &mut SkillLoadout,
        levels: &[u32; 35],
        boosted: &[bool; 35],
        boosts: &[Option<crate::namerena::SkillBoost>; 35],
        action_order: &[u32; 40],
    ) {
        loadout.reset_score_profile(
            &self.plain_by_legacy_key,
            &self.score_hook_plan,
            self.score_hook_plan_needs_active_sort,
            levels,
            boosted,
            boosts,
            action_order,
        );
    }

    /// 直接构造无 overlay 幻影的唯一技能，跳过 legacy SkillStorage。
    pub fn import_score_shadow_minion(&self, base_level: u32) -> SkillLoadout {
        let possess = self.special_skill_id(3);
        let (level, boosted, boost) = if base_level > 0 {
            (
                base_level.saturating_mul(2),
                true,
                Some(crate::namerena::SkillBoost::LastBoost(base_level)),
            )
        } else {
            (0, false, None)
        };
        SkillLoadout::from_skill_levels_and_boosts([(possess, level, boost)])
            .with_boosted_flags([boosted])
            .with_fixed_lane_keys([0])
            .with_merge_lane_order([0])
            .with_active_order([0])
            .with_post_damage_order([])
    }

    /// 直接构造无 overlay 使魔的固定四技能布局，保持 legacy 洗牌与末位加成顺序。
    pub fn import_score_summon_minion(&self, slot_levels: [u32; 3], action_order: [usize; 3]) -> SkillLoadout {
        let mut levels = [0u32; 3];
        for (slot, &key) in action_order.iter().enumerate() {
            levels[key] = slot_levels[slot];
        }
        let mut boosted = [false; 3];
        let mut boosts: [Option<crate::namerena::SkillBoost>; 3] = std::array::from_fn(|_| None);
        for &key in action_order.iter().rev() {
            let base = levels[key];
            if base == 0 {
                continue;
            }
            levels[key] = base.saturating_mul(2);
            boosted[key] = true;
            boosts[key] = Some(crate::namerena::SkillBoost::LastBoost(base));
            break;
        }

        let fire = self.special_skill_id(0);
        let explode = self.special_skill_id(1);
        let share = self.special_skill_id(2);
        let imported = [
            (fire, levels[0], boosts[0].clone()),
            (fire, levels[1], boosts[1].clone()),
            (explode, levels[2], boosts[2].clone()),
            (share, 1, None),
        ];
        SkillLoadout::from_skill_levels_and_boosts(imported)
            .with_boosted_flags([boosted[0], boosted[1], boosted[2], false])
            .with_fixed_lane_keys([0, 1, 2, crate::namerena::SUMMON_SHARE_DAMAGE_SKILL_KEY])
            .with_merge_lane_order([0, 1, 2])
            .with_active_order(action_order.into_iter().chain([3]))
            .with_post_damage_order([3])
    }
}

/// 一条 bed2 行的导入结果：名字、可选队伍与体力。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomBed2Import {
    pub name: String,
    pub team: Option<String>,
    pub hp: i32,
}

/// bed2 roster 导入失败：给出队伍、行内位置与原始文本。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomBed2RosterImportError {
    pub team_index: usize,
    pub player_index: usize,
    pub raw: String,
}

/// bed2 召唤物模板 overlay 配置：模板槽、召唤物类型与火球/自爆导出名。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CustomBed2SummonTemplateConfig<'a> {
    pub template_slot: TemplateSlotId,
    pub summon_kind: PlayerKindId,
    pub fire_skill_export_name: &'a str,
    pub explode_skill_export_name: &'a str,
}

/// bed2 幻影模板 overlay 配置：模板槽、幻影类型与附体技能导出名。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CustomBed2ShadowTemplateConfig<'a> {
    pub template_slot: TemplateSlotId,
    pub shadow_kind: PlayerKindId,
    pub possess_skill_export_name: &'a str,
}

/// bed2 亡灵模板 overlay 配置：模板槽、亡灵类型与技能导出名前缀。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CustomBed2ZombieTemplateConfig<'a> {
    pub template_slot: TemplateSlotId,
    pub zombie_kind: PlayerKindId,
    pub skill_export_name_prefix: &'a str,
}

/// 三类使魔模板 overlay 的组合配置。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CustomBed2MinionOverlayConfig<'a> {
    pub summon: CustomBed2SummonTemplateConfig<'a>,
    pub shadow: CustomBed2ShadowTemplateConfig<'a>,
    pub zombie: CustomBed2ZombieTemplateConfig<'a>,
}

/// 自定义 Runtime 导入配置：注册表、bed2 参数、overlay 与 handler 绑定。
#[derive(Clone)]
pub struct CustomRuntimeImportConfig<'a> {
    pub registry: ExtensionRegistry,
    pub bed2_kind: PlayerKindId,
    pub bed2_summon_skill: SkillId,
    pub bed2_minion_overlays: Option<CustomBed2MinionOverlayConfig<'a>>,
    pub skill_handlers: Vec<RuntimeSkillHandlerBinding>,
    pub state_handlers: Vec<RuntimeStateHandlerBinding>,
}

/// 一条 skill handler 绑定：技能 ID、函数与上下文能力。
#[derive(Clone)]
pub struct RuntimeSkillHandlerBinding {
    pub skill_id: SkillId,
    pub handler: SkillHandlerFn,
    pub capabilities: Vec<ExtensionCapability>,
}

/// 一条 state handler 绑定：状态 ID、函数与上下文能力。
#[derive(Clone)]
pub struct RuntimeStateHandlerBinding {
    pub state_id: StateId,
    pub handler: StateHandlerFn,
    pub capabilities: Vec<ExtensionCapability>,
}

impl<'a> CustomRuntimeImportConfig<'a> {
    /// 构造只含注册表与 bed2 参数的导入配置。
    pub fn new(registry: ExtensionRegistry, bed2_kind: PlayerKindId, bed2_summon_skill: SkillId) -> Self {
        Self {
            registry,
            bed2_kind,
            bed2_summon_skill,
            bed2_minion_overlays: None,
            skill_handlers: Vec::new(),
            state_handlers: Vec::new(),
        }
    }

    /// 附加使魔模板 overlay 配置。
    pub fn with_bed2_minion_overlays(mut self, config: CustomBed2MinionOverlayConfig<'a>) -> Self {
        self.bed2_minion_overlays = Some(config);
        self
    }

    /// 追加一条不声明额外能力的 skill handler 绑定。
    pub fn with_skill_handler(mut self, skill_id: SkillId, handler: SkillHandlerFn) -> Self {
        self.skill_handlers.push(RuntimeSkillHandlerBinding {
            skill_id,
            handler,
            capabilities: Vec::new(),
        });
        self
    }

    /// 追加一条带上下文能力的 skill handler 绑定。
    pub fn with_skill_handler_with_capabilities(
        mut self,
        skill_id: SkillId,
        handler: SkillHandlerFn,
        capabilities: &[ExtensionCapability],
    ) -> Self {
        self.skill_handlers.push(RuntimeSkillHandlerBinding {
            skill_id,
            handler,
            capabilities: capabilities.to_vec(),
        });
        self
    }

    /// 追加一条不声明额外能力的 state handler 绑定。
    pub fn with_state_handler(mut self, state_id: StateId, handler: StateHandlerFn) -> Self {
        self.state_handlers.push(RuntimeStateHandlerBinding {
            state_id,
            handler,
            capabilities: Vec::new(),
        });
        self
    }

    /// 追加一条带上下文能力的 state handler 绑定。
    pub fn with_state_handler_with_capabilities(
        mut self,
        state_id: StateId,
        handler: StateHandlerFn,
        capabilities: &[ExtensionCapability],
    ) -> Self {
        self.state_handlers.push(RuntimeStateHandlerBinding {
            state_id,
            handler,
            capabilities: capabilities.to_vec(),
        });
        self
    }
}
