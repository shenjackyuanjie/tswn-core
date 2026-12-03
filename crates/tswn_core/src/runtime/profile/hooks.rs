use super::*;
use crate::runtime::combat::PlainAttackOnDamage;

/// 防御技能 POST_DEFEND：按等级概率发动，把本次伤害减半。
pub fn run_defend_post_defend_skill(context: &mut SkillContext<'_>, entry: &SkillHookPlanEntry) {
    let damage = context.defend_damage().expect("runtime defend skill must run during POST_DEFEND");
    let level = context.skill_level(entry);
    if !context.force_passive() && context.rng_r255() >= level {
        return;
    }
    if !context.owner_mp_ready().expect("runtime defend skill owner must exist") {
        return;
    }
    let caster = context.defend_caster().expect("runtime defend skill must receive incoming caster");
    context.add_plain_defense_with(context.owner_idx().0 as usize, caster.0 as usize);
    context.set_defend_damage(damage / 2);
}

/// 伤害反弹 PRE_DEFEND：按等级与五成概率把攻击威力反弹给攻击者。
pub fn run_reflect_pre_defend_skill(context: &mut SkillContext<'_>, entry: &SkillHookPlanEntry) {
    let atp = context.defend_atp().expect("runtime reflect skill must run during PRE_DEFEND");
    if !context.defend_caster_active().expect("runtime reflect incoming caster must exist") {
        return;
    }

    let level = context.skill_level(entry);
    if !context.force_passive() && (context.rng_r255() >= level || !context.rng_c50()) {
        return;
    }
    if !context.owner_mp_ready().expect("runtime reflect skill owner must exist") {
        return;
    }

    let caster = context.defend_caster().expect("runtime reflect skill must receive incoming caster");
    let reflect_atp = (context.owner_attack_power(true).expect("runtime reflect skill owner must exist") * 0.5).min(atp);
    let on_damage = match context.defend_on_damage() {
        PlainAttackOnDamage::Trap => {
            context.add_update(RunUpdate::new("[0]的陷阱生效", caster.0 as usize, caster.0 as usize, 1));
            PlainAttackOnDamage::ReflectedTrap { owner: caster }
        }
        on_damage => on_damage,
    };
    let mut update =
        crate::runtime::update::RunUpdate::new("[0]使用[伤害反弹]", context.owner_idx().0 as usize, caster.0 as usize, 20);
    update.delay0 = 1500;
    context.add_update(update);
    context.set_defend_atp(0.0);
    context.push_nested(QueuedEffect::ReflectedAttack {
        caster: context.owner_idx(),
        target: caster,
        atp_bits: reflect_atp.to_bits(),
        kind: context.defend_kind().expect("runtime reflect skill must receive damage kind"),
        on_damage,
    });
}

/// 护盾技能 PRE_ACTION：等级不低于当前盾值时按公式追加护盾。
pub fn run_shield_pre_action_skill(context: &mut SkillContext<'_>, entry: &SkillHookPlanEntry) {
    let level = context.skill_level(entry);
    let shield = context.owner_shield().expect("runtime shield skill owner must exist");
    if (level as i32) < shield {
        return;
    }
    let max = (1 + (level as i32 * 3 / 4)).max(1);
    let add = context.rng_next_i32(max) + 1;
    // 护盾增量按能力倍率缩放；随机流与关闭 feature 时一致。
    #[cfg(feature = "cards")]
    let add = (add as f64 * context.ability_multiplier()).round() as i32;
    context.set_owner_shield(shield + add).expect("runtime shield skill owner must exist");
}

/// 守护技能 POST_ACTION：按等级重选保护目标并维护保护链接。
pub fn run_protect_post_action_skill(context: &mut SkillContext<'_>, entry: &SkillHookPlanEntry) {
    let level = context.skill_level(entry);
    let forced_target = context.selected_target();
    context
        .refresh_owner_protect_target(level, forced_target)
        .expect("runtime protect post-action context must access allies");
}

/// 空操作的被动 handler：占位且不产生任何效果。
pub fn run_plain_passive_noop_skill(_: &mut SkillContext<'_>, _: &SkillHookPlanEntry) {}

/// 吞噬 KILL：按等级概率把死亡目标并入施法者。
pub fn run_merge_kill_skill(context: &mut SkillContext<'_>, entry: &SkillHookPlanEntry) {
    let level = context.skill_level(entry);
    let roll = context.rng_r63();
    if !context.force_passive() && roll >= level {
        return;
    }
    let Some(target) = context.selected_target() else {
        return;
    };
    context.push_nested(QueuedEffect::Merge {
        caster: context.owner_idx(),
        target,
    });
}

/// 护身符 DIE：按等级概率抵挡死亡，按随机体力复活并播报两条消息。
pub fn run_reraise_die_skill(context: &mut SkillContext<'_>, entry: &SkillHookPlanEntry) {
    if context.owner().is_some_and(|owner| owner.runtime.is_withered()) {
        return;
    }
    let level = context.skill_level(entry);
    if !context.force_passive() && !context.roll_automatic_skill(level, 128) {
        return;
    }
    let hp = context.rng_r16() as i32;
    // 复活体力按能力倍率缩放；随机流与关闭 feature 时一致。
    #[cfg(feature = "cards")]
    let hp = (hp as f64 * context.ability_multiplier()).round() as i32;
    context.reraise_owner(entry, hp).expect("runtime reraise owner must exist");
    let mut reraise_update = crate::runtime::update::RunUpdate::new(
        "[0]使用[护身符]抵挡了一次死亡",
        context.owner_idx().0 as usize,
        context.owner_idx().0 as usize,
        80,
    );
    reraise_update.delay0 = 1500;
    context.add_update(reraise_update);
    let mut recover_update = crate::runtime::update::RunUpdate::new(
        "[1]回复体力[2]点",
        context.owner_idx().0 as usize,
        context.owner_idx().0 as usize,
        0,
    );
    recover_update.param = Some(hp as u32);
    context.add_update(recover_update);
}
