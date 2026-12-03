use crate::runtime::{
    BuiltinActiveSkill, DEFAULT_CORE_CHARM_STATE_EXPORT, DEFAULT_CORE_COUNTER_SKILL_EXPORT,
    DEFAULT_CORE_COVID_INFECTION_STATE_EXPORT, DEFAULT_CORE_CURSE_STATE_EXPORT, DEFAULT_CORE_DEFEND_SKILL_EXPORT,
    DEFAULT_CORE_HASTE_STATE_EXPORT, DEFAULT_CORE_HIDE_SKILL_EXPORT, DEFAULT_CORE_IRON_STATE_EXPORT,
    DEFAULT_CORE_LAZY_INFECTION_STATE_EXPORT, DEFAULT_CORE_MERGE_SKILL_EXPORT, DEFAULT_CORE_POISON_STATE_EXPORT,
    DEFAULT_CORE_PROTECT_SKILL_EXPORT, DEFAULT_CORE_REFLECT_SKILL_EXPORT, DEFAULT_CORE_RERAISE_SKILL_EXPORT,
    DEFAULT_CORE_SAITAMA_BOSS_STATE_EXPORT, DEFAULT_CORE_SHIELD_SKILL_EXPORT, DEFAULT_CORE_SLOW_STATE_EXPORT,
    DEFAULT_CORE_TESTSUBJECT_NO_ENTITY_STATE_EXPORT, DEFAULT_CORE_TESTSUBJECT_SKULL_FRACTURE_STATE_EXPORT,
    DEFAULT_CORE_UPGRADE_SKILL_EXPORT, DEFAULT_CORE_ZOMBIE_SKILL_EXPORT, ExtensionCapability, ExtensionRegistry, SkillHandlerFn,
    SkillId, StateHandlerFn, StateId, run_charge_post_action_skill, run_charm_post_action_state, run_covid_infection_state,
    run_curse_post_defend_state, run_defend_post_defend_skill, run_haste_post_action_state, run_iron_post_defend_state,
    run_lazy_infection_state, run_merge_kill_skill, run_plain_passive_noop_skill, run_poison_post_action_state,
    run_protect_post_action_skill, run_reflect_pre_defend_skill, run_reraise_die_skill, run_saitama_boss_state,
    run_shield_pre_action_skill, run_slow_post_action_state, run_testsubject_no_entity_state,
    run_testsubject_skull_fracture_state,
};

type BuiltinHook<F> = (&'static str, F, &'static [ExtensionCapability]);

const ALLIES: &[ExtensionCapability] = &[ExtensionCapability::ReadAllies];
const ALLIES_AND_ENEMIES: &[ExtensionCapability] = &[ExtensionCapability::ReadAllies, ExtensionCapability::ReadEnemies];

// 四个占位钩子的机制由战斗阶段直接结算，保留登记用于顺序和效果队列边界。
const SKILL_HOOKS: &[BuiltinHook<Option<SkillHandlerFn>>] = &[
    (DEFAULT_CORE_SHIELD_SKILL_EXPORT, Some(run_shield_pre_action_skill), &[]),
    (DEFAULT_CORE_PROTECT_SKILL_EXPORT, Some(run_protect_post_action_skill), ALLIES),
    (DEFAULT_CORE_DEFEND_SKILL_EXPORT, Some(run_defend_post_defend_skill), &[]),
    (DEFAULT_CORE_REFLECT_SKILL_EXPORT, Some(run_reflect_pre_defend_skill), &[]),
    (DEFAULT_CORE_UPGRADE_SKILL_EXPORT, None, &[]),
    (DEFAULT_CORE_HIDE_SKILL_EXPORT, None, &[]),
    (DEFAULT_CORE_COUNTER_SKILL_EXPORT, None, &[]),
    (DEFAULT_CORE_ZOMBIE_SKILL_EXPORT, None, &[]),
    (DEFAULT_CORE_MERGE_SKILL_EXPORT, Some(run_merge_kill_skill), &[]),
    (DEFAULT_CORE_RERAISE_SKILL_EXPORT, Some(run_reraise_die_skill), &[]),
    (
        BuiltinActiveSkill::Charge.export_name(),
        Some(run_charge_post_action_skill),
        &[],
    ),
];

const STATE_HOOKS: &[BuiltinHook<StateHandlerFn>] = &[
    (DEFAULT_CORE_CHARM_STATE_EXPORT, run_charm_post_action_state, &[]),
    (DEFAULT_CORE_CURSE_STATE_EXPORT, run_curse_post_defend_state, &[]),
    (DEFAULT_CORE_POISON_STATE_EXPORT, run_poison_post_action_state, &[]),
    (DEFAULT_CORE_HASTE_STATE_EXPORT, run_haste_post_action_state, &[]),
    (DEFAULT_CORE_SLOW_STATE_EXPORT, run_slow_post_action_state, &[]),
    (DEFAULT_CORE_IRON_STATE_EXPORT, run_iron_post_defend_state, &[]),
    (
        DEFAULT_CORE_COVID_INFECTION_STATE_EXPORT,
        run_covid_infection_state,
        ALLIES_AND_ENEMIES,
    ),
    (
        DEFAULT_CORE_LAZY_INFECTION_STATE_EXPORT,
        run_lazy_infection_state,
        ALLIES_AND_ENEMIES,
    ),
    (
        DEFAULT_CORE_SAITAMA_BOSS_STATE_EXPORT,
        run_saitama_boss_state,
        ALLIES_AND_ENEMIES,
    ),
    (
        DEFAULT_CORE_TESTSUBJECT_SKULL_FRACTURE_STATE_EXPORT,
        run_testsubject_skull_fracture_state,
        &[],
    ),
    (
        DEFAULT_CORE_TESTSUBJECT_NO_ENTITY_STATE_EXPORT,
        run_testsubject_no_entity_state,
        &[],
    ),
];

pub fn skill_hook_index(name: &str) -> Option<usize> { SKILL_HOOKS.iter().position(|entry| entry.0 == name) }

pub fn state_hook_index(name: &str) -> Option<usize> { STATE_HOOKS.iter().position(|entry| entry.0 == name) }

impl ExtensionRegistry {
    /// 用本注册表的技能 ID 取得内置实现及其能力。外部技能由调用方的 handler 表处理。
    pub fn builtin_static_skill_handler(&self, id: SkillId) -> Option<(SkillHandlerFn, &'static [ExtensionCapability])> {
        let index = (*self.skill_hook_indices.get(id.0 as usize)?)?;
        let (_, handler, capabilities) = SKILL_HOOKS[index];
        Some((handler.unwrap_or(run_plain_passive_noop_skill), capabilities))
    }

    pub fn is_noop_skill_hook(&self, id: SkillId) -> bool {
        self.skill_hook_indices
            .get(id.0 as usize)
            .copied()
            .flatten()
            .is_some_and(|index| SKILL_HOOKS[index].1.is_none())
    }

    /// 状态的静态分发与技能一样，在注册表冻结时就已按导出名称绑定。
    pub fn builtin_static_state_handler(&self, id: StateId) -> Option<(StateHandlerFn, &'static [ExtensionCapability])> {
        let index = (*self.state_hook_indices.get(id.0 as usize)?)?;
        let (_, handler, capabilities) = STATE_HOOKS[index];
        Some((handler, capabilities))
    }
}
