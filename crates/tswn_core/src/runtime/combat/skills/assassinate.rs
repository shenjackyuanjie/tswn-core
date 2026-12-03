use crate::runtime::combat::{
    AssassinateRuntime, BuiltinActiveSkill, CombatRuntime, DEFAULT_CORE_HIDE_SKILL_EXPORT, EntityIdx, PreparedBuiltinSkillAction,
    PreparedTargetList, RunUpdates, RuntimeFrame, SelectedBuiltinSkill,
};

/// 预行动累积结果：本回合被迫使用的技能与是否清除强制行动标记。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlainSkillPreActionOutcome {
    pub forced_skill: Option<PreparedBuiltinSkillAction>,
    pub clear_forced_action: bool,
}

// 通过同一调用凭据捕获原版与武器技能，不复制效果公式。
#[tswn_skill_capture::capture_skills(standard_assassinate)]
impl CombatRuntime {
    /// 执行行动前的 pre-action 累积：解除隐匿、把待发暗杀转为强制技能，并标记是否清除强制行动。
    pub fn run_plain_skill_pre_action_accumulator(&mut self, actor: EntityIdx) -> PlainSkillPreActionOutcome {
        let pre_action_order = self
            .entities
            .get(actor)
            .unwrap_or_else(|| panic!("unknown runtime pre-action owner: {}", actor.0))
            .template
            .skills
            .pre_action_order()
            .iter()
            .copied()
            .collect::<smallvec::SmallVec<[usize; 4]>>();
        let mut outcome = PlainSkillPreActionOutcome::default();
        for fixed_lane in pre_action_order {
            let skill_id = self
                .entities
                .get(actor)
                .and_then(|entity| entity.template.skills.skills().get(fixed_lane))
                .copied()
                .unwrap_or_else(|| panic!("runtime pre-action order references missing fixed lane {fixed_lane}"));
            let export_name = self
                .registry
                .skill(skill_id)
                .unwrap_or_else(|| panic!("unknown runtime pre-action skill id: {}", skill_id.0))
                .export_name
                .as_str();
            match export_name {
                DEFAULT_CORE_HIDE_SKILL_EXPORT => {
                    // 隐匿的 pre-action 只负责解除隐匿。上游还会在带狂暴时置
                    // clear_forced_action，`hide_berserk_compat` 修正为不再取消强制行动；
                    // 否则带隐匿 + 狂暴的单位会永远不攻击、step 也不递减。
                    self.clear_plain_hide_before_action(actor);
                    // 默认保持上游语义：隐匿会取消狂暴强制行动。
                    #[cfg(not(feature = "hide_berserk_compat"))]
                    if self.has_plain_berserk_state(actor) {
                        outcome.clear_forced_action = true;
                    }
                    outcome.forced_skill = None;
                }
                export_name if export_name == BuiltinActiveSkill::Assassinate.export_name() => {
                    let pending = self.entities.get(actor).and_then(|entity| entity.runtime.assassinate);
                    let Some(pending) = pending else {
                        self.entities
                            .get_mut(actor)
                            .expect("runtime assassinate owner disappeared")
                            .template
                            .skills
                            .remove_pre_action_lane(fixed_lane);
                        continue;
                    };
                    if self.entities.get(pending.target).is_some_and(|entity| entity.runtime.active()) {
                        outcome.forced_skill = Some(PreparedBuiltinSkillAction {
                            selected: SelectedBuiltinSkill {
                                skill: BuiltinActiveSkill::Assassinate,
                                fixed_lane: pending.fixed_lane,
                            },
                            targets: smallvec::smallvec![pending.target],
                        });
                    } else {
                        self.clear_plain_assassinate_pending(actor);
                        outcome.forced_skill = None;
                        outcome.clear_forced_action = true;
                    }
                }
                _ => {}
            }
            if outcome.forced_skill.is_some() {
                outcome.clear_forced_action = false;
            }
        }
        outcome
    }

    pub fn select_plain_assassinate_targets(&mut self, actor: EntityIdx, smart: bool) -> PreparedTargetList {
        // 菜品固定作用于食客，避免原技能再次随机选中其他角色。
        if let Some(target) = self.captured_skill_target(actor) {
            return smallvec::smallvec![target];
        }
        if self.entities.get(actor).is_some_and(|entity| entity.runtime.assassinate.is_some()) {
            return PreparedTargetList::new();
        }
        self.select_plain_filtered_enemy_targets(
            actor,
            smart,
            |target, smart| target.is_some_and(|entity| !smart || entity.runtime.hp > 160),
            Self::score_plain_assassinate_target,
        )
    }

    /// 背刺选目评分：普通模式按随机值加仇恨；smart 按高体力权重乘以队伍人数或属性总和。
    fn score_plain_assassinate_target(&mut self, target: EntityIdx, smart: bool) -> f64 {
        let entity = self
            .entities
            .get(target)
            .unwrap_or_else(|| panic!("unknown runtime assassinate target: {}", target.0));
        if !smart {
            return self.rng.rFFFF() as f64 + entity.runtime.attract();
        }
        let rate_hi_hp = |hp: i32| -> f64 {
            if hp < 20 {
                30.0
            } else if hp > 300 {
                300.0
            } else {
                hp as f64
            }
        };
        if self.world.alive_group_count() > 2 {
            rate_hi_hp(entity.runtime.hp) * self.world.alive_group_len_containing(target) as f64 * entity.runtime.attract()
        } else {
            rate_hi_hp(entity.runtime.hp) * entity.runtime.attr_sum as f64 * entity.runtime.attract()
        }
    }

    /// 取走并清空实体的待发背刺记录，同时移除对应的 PRE_ACTION lane。
    fn clear_plain_assassinate_pending(&mut self, actor: EntityIdx) -> Option<AssassinateRuntime> {
        let entity = self
            .entities
            .get_mut(actor)
            .unwrap_or_else(|| panic!("unknown runtime assassinate owner: {}", actor.0));
        let pending = entity.runtime.assassinate.take();
        if let Some(pending) = pending {
            entity.template.skills.remove_pre_action_lane(pending.fixed_lane);
        }
        pending
    }

    pub fn drain_plain_assassinate_skill_into(
        &mut self,
        actor: EntityIdx,
        fixed_lane: usize,
        target: EntityIdx,
        updates: &mut RunUpdates,
    ) {
        if let Some(pending) = self.clear_plain_assassinate_pending(actor) {
            let target = pending.target;
            if !self.entities.get(target).is_some_and(|entity| entity.runtime.active()) {
                return;
            }
            updates.add(RuntimeFrame::replay_update(
                actor.0 as usize,
                target.0 as usize,
                "[0]发动[背刺]",
                1,
            ));
            let atp = {
                let owner = &self
                    .entities
                    .get(actor)
                    .unwrap_or_else(|| panic!("runtime assassinate owner disappeared: {}", actor.0))
                    .runtime;
                let at1 = owner.get_at(true, &mut self.rng);
                let at2 = owner.get_at(true, &mut self.rng);
                let at3 = owner.get_at(true, &mut self.rng);
                at1.max(at2).max(at3) * 4.0
            };
            if self.status_immune(target, "assassinate") {
                updates.add(RuntimeFrame::replay_update(
                    target.0 as usize,
                    actor.0 as usize,
                    self.dodge_message_for(target),
                    0,
                ));
                return;
            }
            self.drain_plain_attack_from_defense_into(actor, target, true, atp, updates);
            return;
        }

        let owner = self
            .entities
            .get_mut(actor)
            .unwrap_or_else(|| panic!("unknown runtime assassinate owner: {}", actor.0));
        let charge_active = owner.runtime.charge.active;
        owner.runtime.move_state.speed_points += owner.runtime.magic * 3 + if charge_active { 1600 } else { 0 };
        owner.runtime.assassinate = Some(AssassinateRuntime {
            fixed_lane,
            target,
            break_on_damage: !charge_active,
        });
        owner.template.skills.ensure_pre_action_lane(fixed_lane);
        owner.states.register_assassinate_pre_action();
        updates.add(RuntimeFrame::replay_update(
            actor.0 as usize,
            target.0 as usize,
            "[0][潜行]到[1]身后",
            1,
        ));
    }

    pub fn run_plain_assassinate_post_damage_into(&mut self, owner: EntityIdx, damage: i32, updates: &mut RunUpdates) {
        if damage <= 0
            || !self
                .entities
                .get(owner)
                .and_then(|entity| entity.runtime.assassinate)
                .is_some_and(|pending| pending.break_on_damage)
        {
            return;
        }
        let pending = self
            .clear_plain_assassinate_pending(owner)
            .expect("runtime assassinate pending disappeared during post-damage");
        updates.add_newline();
        updates.add(RuntimeFrame::replay_update(
            owner.0 as usize,
            pending.target.0 as usize,
            "[0]的[潜行]被识破",
            0,
        ));
    }
}
