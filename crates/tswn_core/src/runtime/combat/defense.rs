use super::*;

/// Boss 专属 POST_DEFEND 吸收和免伤技能。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PlainBossDefend {
    /// 冴月麟在伤害换算后归零，也覆盖跳过回避的攻击。
    Rin,
    /// 琪露诺只免疫冰属性伤害，仍可被附加冰冻。
    Cirno,
    /// 青雉：吸收冰冻伤害，免疫物理伤害。
    Aokiji,
    /// 斑鸠：吸收奇数伤害。
    Ikaruga,
    /// 被子：本体不可被选中，直接命中一律不造成伤害；只有衍生物的伤害传导才会扣血。
    Quilt,
}

impl CombatRuntime {
    /// 驱散命中：清除目标正面状态并按档位扣除 MP。
    ///
    /// 仅当对局包含 Boss 实体时才进入 Boss 专属免疫/驱散钩子；这些钩子只读取已有
    /// `boss` 扩展，不得为普通角色分配空状态。
    pub fn apply_disperse_hit_into(&mut self, caster: EntityIdx, target: EntityIdx, updates: &mut RunUpdates) {
        if self.has_boss_entities {
            if self.rv_immune(target) {
                return;
            }
            // 净化也能解除科研 Boss 的铁壁、蓄势、剪枝与嘲讽交换。
            self.dispel_squall_effects(target, updates);
            self.dispel_rosmontic_into(target, updates);
        }
        let Some(target_entity) = self.entities.get_mut(target) else {
            panic!("unknown runtime disperse target entity: {}", target.0);
        };
        let clear_messages = target_entity.clear_positive_messages();
        let mp = target_entity.runtime.magic_point;
        target_entity.runtime.magic_point = if mp > 64 {
            mp - 64
        } else if mp > 32 {
            0
        } else {
            mp - 32
        };
        for (_, message) in clear_messages {
            updates.add_newline();
            updates.add(RuntimeFrame::replay_update(caster.0 as usize, target.0 as usize, message, 0));
        }
    }

    /// 致死钩子：走 die hook，未被救回时按条件触发 kill hook。
    pub fn drain_lethal_damage_hooks_into(&mut self, caster: EntityIdx, target: EntityIdx, updates: &mut RunUpdates) {
        if self.has_boss_entities {
            self.magnetic_set_killer(caster, target);
        }
        self.drain_die_hooks_into(target, updates);
        if self.entities.get(target).is_some_and(|entity| entity.runtime.hp > 0) {
            return;
        }
        // 确认未复活的菜品由击倒者吃下，配方消费独立于常规击杀奖励。
        if self.has_boss_entities {
            self.restaurant_dish_defeated(caster, target, updates);
        }
        if self.should_run_kill_hooks(caster, target) {
            self.drain_kill_hooks_into(caster, target, updates);
        }
    }

    /// 施法者是否仍有存活敌人，或队列中等待生成的敌方单位。
    pub fn has_alive_enemy_or_pending_spawn(&self, caster: EntityIdx) -> bool {
        let caster_team = self
            .entities
            .get(caster)
            .unwrap_or_else(|| panic!("runtime kill caster disappeared: {}", caster.0))
            .runtime
            .team;
        if self
            .world
            .flat_alive()
            .iter()
            .copied()
            .any(|target| self.entities.get(target).is_some_and(|entity| entity.runtime.team != caster_team))
        {
            return true;
        }

        self.has_pending_spawn_outside_team(caster_team)
    }

    /// 效果队列中是否有由 `team` 之外的单位发起的待生成效果；判胜与击杀判定用它确认敌方仍有后续单位。
    fn has_pending_spawn_outside_team(&self, team: usize) -> bool {
        self.effects.iter().any(|effect| {
            let owner = match effect {
                QueuedEffect::Spawn { caster, .. }
                | QueuedEffect::SpawnSilent { caster, .. }
                | QueuedEffect::SpawnWithMessage { caster, .. } => *caster,
                _ => return false,
            };
            self.entities.get(owner).is_some_and(|entity| entity.runtime.team != team)
        })
    }

    /// 判胜按真实存活队伍；被魅惑者也可能清空自己的原队。
    pub fn plain_battle_has_ended(&mut self) -> bool {
        self.world.has_declared_winner()
            || self
                .world
                .sync_winner_from_alive_views()
                .is_some_and(|winner| !self.has_pending_spawn_outside_team(winner))
    }

    /// 是否应执行击杀回调：非自杀、施法者存活且仍有敌人。
    pub fn should_run_kill_hooks(&self, caster: EntityIdx, killed_target: EntityIdx) -> bool {
        caster != killed_target
            && self.entities.get(caster).is_some_and(|entity| entity.runtime.hp > 0)
            && self.has_alive_enemy_or_pending_spawn(caster)
    }

    /// 执行目标的 PRE_DEFEND 技能与状态 hook。
    pub fn drain_pre_defend_hooks_into(
        &mut self,
        target: EntityIdx,
        updates: &mut RunUpdates,
        defend_value: &mut RuntimeDefendValue,
    ) {
        self.drain_pre_defend_hooks_with_on_damage_into(target, updates, defend_value, PlainAttackOnDamage::None);
    }

    /// 执行 PRE_DEFEND hook，并附带本次普攻的伤害效果。
    pub fn drain_pre_defend_hooks_with_on_damage_into(
        &mut self,
        target: EntityIdx,
        updates: &mut RunUpdates,
        defend_value: &mut RuntimeDefendValue,
        on_damage: PlainAttackOnDamage,
    ) {
        if !self.has_boss_entities {
            let defender = self.entities.get(target).expect("runtime pre-defend target missing");
            if (defender.runtime.protect_from.is_empty() || defender.runtime.protect_pre_defend_skill_count.is_none())
                && !defender.template.skills.may_have_enabled_hook(ProcMask::PRE_DEFEND)
                && !defender.states.hook_mask().intersects(ProcMask::PRE_DEFEND)
            {
                return;
            }
        }
        self.drain_pre_defend_with_hooks_into(target, updates, defend_value, on_damage);
    }

    #[inline(never)]
    fn drain_pre_defend_with_hooks_into(
        &mut self,
        target: EntityIdx,
        updates: &mut RunUpdates,
        defend_value: &mut RuntimeDefendValue,
        on_damage: PlainAttackOnDamage,
    ) {
        if self.has_boss_entities {
            // 法术与专属攻击共用的前防御入口，禁止目盲攻击触发反击或命中回调。
            if self.miss_squad_blinded_attack(defend_value.caster(), target, updates) {
                defend_value.set_atp(0.0);
                return;
            }
            let before_magnetic = defend_value.atp();
            self.magnetic_pre_defend(target, defend_value, updates);
            if before_magnetic != Some(0.0) && defend_value.atp() == Some(0.0) {
                return;
            }
            self.remaining_pre_defend(target, defend_value, updates);
            self.pcb_letty_shield(target, updates);
            // 大妖精支付自己的反射消耗，成功后本次入射威力归零。
            if self.is_rosmontic_boss(target, "daiyousei")
                && self.entities.get(defend_value.caster()).is_some_and(|e| e.runtime.hp > 0)
                && self.rng.next_u8() < 85
            {
                let byte = i32::from(self.rng.next_u8());
                let cost = ((((byte & 15) + 1) * (((byte >> 4) & 15) + 1)) >> 5) + 1;
                let r = &mut self.entities.get_mut(target).unwrap().runtime;
                if r.hp > 0 && r.magic_point >= cost {
                    r.magic_point -= cost;
                    defend_value.set_atp(0.0);
                    self.rosmontic_message(target, "[0]反射并抵消了攻击", updates);
                    return;
                }
            }
            // 黑雾反击绕过 PRE_DEFEND，避免反射双方递归互弹。
            self.reflect_rumia_into(target, defend_value.caster(), updates);
        }
        let defender = self.entities.get(target).expect("runtime pre-defend target missing");
        let skills = &defender.template.skills;
        let protect_split = (!defender.runtime.protect_from.is_empty())
            .then_some(defender.runtime.protect_pre_defend_skill_count)
            .flatten();
        if protect_split.is_none() && !skills.may_have_enabled_hook(ProcMask::PRE_DEFEND) {
            self.drain_pre_defend_state_hooks_into(target, updates, defend_value);
            return;
        }
        let skill_plan = self
            .scheduler
            .skill_hook_plan_for_loadout(skills, &self.registry, target, ProcMask::PRE_DEFEND);
        if let Some(protect_split) = protect_split {
            let started_zero = defend_value.atp() == Some(0.0);
            let protect_split = protect_split.min(skill_plan.entries.len());
            let before_protect = SkillHookPlan {
                owner: skill_plan.owner,
                hook: skill_plan.hook,
                loadout_len: skill_plan.loadout_len,
                entries: smallvec::SmallVec::from_slice(&skill_plan.entries[..protect_split]),
            };
            self.drain_skill_hook_plan_with_defend_value_and_on_damage_into(&before_protect, updates, defend_value, on_damage);
            if defend_value.atp() == Some(0.0) && (!started_zero || protect_split > 0) {
                return;
            }
            if self.drain_plain_protect_pre_defend_into(target, updates, defend_value, on_damage) {
                return;
            }
            let after_protect = SkillHookPlan {
                owner: skill_plan.owner,
                hook: skill_plan.hook,
                loadout_len: skill_plan.loadout_len,
                entries: smallvec::SmallVec::from_slice(&skill_plan.entries[protect_split..]),
            };
            self.drain_skill_hook_plan_with_defend_value_and_on_damage_into(&after_protect, updates, defend_value, on_damage);
            if defend_value.atp() == Some(0.0) {
                return;
            }
        } else {
            self.drain_skill_hook_plan_with_defend_value_and_on_damage_into(&skill_plan, updates, defend_value, on_damage);
        }
        self.drain_pre_defend_state_hooks_into(target, updates, defend_value);
    }

    #[inline]
    fn drain_pre_defend_state_hooks_into(
        &mut self,
        target: EntityIdx,
        updates: &mut RunUpdates,
        defend_value: &mut RuntimeDefendValue,
    ) {
        // 防御技能或守护可能在执行时写入状态。
        let defender = self.entities.get(target).expect("runtime pre-defend state target missing");
        if defender.states.hook_mask().intersects(ProcMask::PRE_DEFEND) {
            let plan = self.scheduler.state_hook_plan(&self.entities, target, ProcMask::PRE_DEFEND);
            self.drain_state_hook_plan_with_defend_value_into(&plan, updates, defend_value);
        }
    }

    /// 读取 owner 的守护技能等级；实体缺失或未装备时用回退值。
    pub fn plain_protect_level(&self, owner: EntityIdx, fallback: u32) -> u32 {
        let Some(owner) = self.entities.get(owner) else {
            return fallback;
        };
        owner
            .template
            .skills
            .skills()
            .iter()
            .copied()
            .enumerate()
            .find_map(|(fixed_lane, skill_id)| {
                (self.registry.skill(skill_id)?.export_name == DEFAULT_CORE_PROTECT_SKILL_EXPORT)
                    .then(|| owner.template.skills.level_at(fixed_lane))
                    .flatten()
            })
            .unwrap_or(fallback)
    }

    /// 直接调用守护技能的 POST_ACTION，不受延后分区过滤。
    pub fn drain_plain_protect_post_action_into(&mut self, owner: EntityIdx, updates: &mut RunUpdates) {
        // 守护触发时，JS 会直接调用 ProtectSkill.post_action；即使该技能是 Merge 中途注册、
        // 在常规 POST_ACTION 队列里处于延后位置，这次直接调用也不能被延后过滤掉。
        let mut plan = self
            .scheduler
            .skill_hook_plan(&self.entities, &self.registry, owner, ProcMask::POST_ACTION);
        plan.entries.retain(|entry| {
            self.registry
                .skill(entry.skill_id)
                .is_some_and(|skill| skill.export_name == DEFAULT_CORE_PROTECT_SKILL_EXPORT)
        });
        if !plan.entries.is_empty() {
            self.drain_skill_hook_plan_into(&plan, updates);
        }
    }

    /// 保护者在 PRE_DEFEND 中代为承受伤害；返回是否发生替身。
    pub fn drain_plain_protect_pre_defend_into(
        &mut self,
        target: EntityIdx,
        updates: &mut RunUpdates,
        defend_value: &mut RuntimeDefendValue,
        on_damage: PlainAttackOnDamage,
    ) -> bool {
        let Some(incoming_atp) = defend_value.atp() else {
            return false;
        };
        let is_magic = defend_value.is_magic().expect("runtime protect PRE_DEFEND value must carry attack type");
        let caster = defend_value.caster();
        let target_team = self
            .entities
            .get(target)
            .unwrap_or_else(|| panic!("runtime protect target disappeared: {}", target.0))
            .runtime
            .team;

        loop {
            let link_count = self
                .entities
                .get(target)
                .unwrap_or_else(|| panic!("runtime protect target disappeared: {}", target.0))
                .runtime
                .protect_from
                .len();
            let link_index = match link_count {
                0 => return false,
                1 => 0,
                count => self.rng.next_i32(count as i32) as usize,
            };
            let link = self
                .entities
                .get(target)
                .unwrap()
                .runtime
                .protect_from
                .get(link_index)
                .cloned()
                .unwrap_or_else(|| panic!("runtime protect link index disappeared: {link_index}"));
            let level = self.plain_protect_level(link.owner, link.level);
            let same_group = self
                .entities
                .get(link.owner)
                .is_some_and(|_| self.plain_effective_team(link.owner) == target_team);
            let mut force_guard = false;
            if same_group && self.control.passive_decision_mode() {
                let Some(decision) = self.control.next_passive_decision() else {
                    let request = PassiveRequest {
                        initiator: Some(caster.0 as PlrId),
                        mp_costs: self.passive_mp_costs(link.owner, "core.skill.protect", true),
                        actor: link.owner.0 as PlrId,
                        target: Some(target.0 as PlrId),
                        skill: "core.skill.protect".to_owned(),
                        level,
                        candidates: Vec::new(),
                        unavoidable: false,
                        intercept: true,
                        batch_id: self.control.damage_batch().map(|batch| batch.id),
                        phase: Some(crate::runtime::DamageDecisionPhase::Protect),
                    };
                    self.control.record_damage_phase(crate::runtime::DamageDecisionPhase::Protect);
                    self.control.set_pending_passive(request);
                    self.control.set_pending_updates(updates);
                    std::panic::panic_any(PassivePause);
                };
                if !decision.activate || !decision.success {
                    if let Some(target_entity) = self.entities.get_mut(target) {
                        target_entity.runtime.protect_from.retain(|item| item.owner != link.owner);
                        if target_entity.runtime.protect_from.is_empty() {
                            target_entity.runtime.protect_pre_defend_skill_count = None;
                            target_entity.states.clear_compressed_legacy_state(CompressedLegacyState::Protect);
                        }
                    }
                    if let Some(protector) = self.entities.get_mut(link.owner)
                        && protector.runtime.protect_to == Some(target)
                    {
                        protector.runtime.protect_to = None;
                    }
                    continue;
                }
                force_guard = true;
            }
            let trigger_ok = same_group && (force_guard || self.rng.r127() < level);
            // 守护按实际守护者的能力计算。
            #[cfg(feature = "cards")]
            let _ability = self.ability_scope(link.owner, "core.skill.protect");
            let protector_ready = trigger_ok && self.entity_mp_ready(link.owner);

            #[cfg(not(feature = "no_debug"))]
            if crate::debug::probe_protect().is_some() {
                eprintln!(
                    "[protect_probe:runtime] target={} protector={} link_index={} links={} same_group={} level={} trigger_ok={} protector_ready={} rc4=({}, {})",
                    target.0,
                    link.owner.0,
                    link_index,
                    link_count,
                    same_group,
                    level,
                    trigger_ok,
                    protector_ready,
                    self.rng.i,
                    self.rng.j,
                );
            }

            if trigger_ok && protector_ready {
                self.drain_plain_protect_post_action_into(link.owner, updates);
                updates.add(crate::runtime::update::RunUpdate::new(
                    "[0][守护][1]",
                    link.owner.0 as usize,
                    target.0 as usize,
                    40,
                ));

                let mut redirected_atp = RuntimeDefendValue::Atp {
                    value: incoming_atp,
                    caster,
                    target: link.owner,
                    is_magic,
                    kind: defend_value.kind(),
                };
                self.drain_pre_defend_hooks_with_on_damage_into(link.owner, updates, &mut redirected_atp, on_damage);
                let redirected_atp = redirected_atp.atp().expect("runtime protect pre-defend hooks must leave an atp value");
                if redirected_atp == 0.0 {
                    defend_value.set_atp(0.0);
                    return true;
                }

                let defense = {
                    let protector = self
                        .entities
                        .get(link.owner)
                        .unwrap_or_else(|| panic!("runtime protector disappeared: {}", link.owner.0));
                    if is_magic {
                        protector.runtime.resistance + 64
                    } else {
                        protector.runtime.defense + 64
                    }
                };
                let redirected_damage = (redirected_atp * 0.5 / defense as f64).floor() as i32;
                let mut redirected_damage_value = RuntimeDefendValue::Damage {
                    value: redirected_damage,
                    caster,
                    target: link.owner,
                    kind: defend_value.kind(),
                };
                self.drain_post_defend_hooks_into(link.owner, updates, &mut redirected_damage_value);
                let redirected_damage = redirected_damage_value
                    .damage()
                    .expect("runtime protect post-defend hooks must leave a damage value");
                self.apply_wheel_post_defend_spsum(link.owner, redirected_damage);
                if self.apply_plain_attack_damage_with_covid_and_on_damage_into(
                    caster,
                    link.owner,
                    redirected_damage,
                    None,
                    on_damage,
                    updates,
                ) {
                    self.drain_plain_lethal_damage_into(caster, link.owner, updates);
                }
                defend_value.set_atp(0.0);
                return true;
            }

            let target_entity = self.entities.get_mut(target).unwrap();
            target_entity.runtime.protect_from.remove(link_index);
            if target_entity.runtime.protect_from.is_empty() {
                target_entity.runtime.protect_pre_defend_skill_count = None;
                target_entity.states.clear_compressed_legacy_state(CompressedLegacyState::Protect);
            }
            if let Some(protector) = self.entities.get_mut(link.owner)
                && protector.runtime.protect_to == Some(target)
            {
                protector.runtime.protect_to = None;
            }
        }
    }

    /// 执行目标的 POST_DEFEND 技能与状态 hook，含 Boss 专属防御。
    pub fn drain_post_defend_hooks_into(
        &mut self,
        target: EntityIdx,
        updates: &mut RunUpdates,
        defend_value: &mut RuntimeDefendValue,
    ) {
        if !self.has_boss_entities {
            let defender = self.entities.get(target).expect("runtime 防御钩子目标已消失");
            // 独立的普通护盾不会注册新钩子，直接结算即可。
            if !defender.states.hook_mask().intersects(ProcMask::POST_DEFEND)
                && !defender.template.skills.may_have_enabled_hook(ProcMask::POST_DEFEND)
            {
                if defender.runtime.shield > 0 {
                    self.apply_runtime_shield_post_defend(target, defend_value);
                }
                return;
            }
        }
        self.drain_post_defend_with_hooks_into(target, updates, defend_value);
    }

    #[inline(never)]
    fn drain_post_defend_with_hooks_into(
        &mut self,
        target: EntityIdx,
        updates: &mut RunUpdates,
        defend_value: &mut RuntimeDefendValue,
    ) {
        if self.has_boss_entities {
            // 被子衍生物在睡5觉/钻被/猴儿冰冻期间固定 0 伤，不再借用超大护盾。
            if self.quilt_minion_sleeping(target) {
                defend_value.set_damage(0);
                return;
            }
            if self.magnetic_defend(target, defend_value, updates) {
                return;
            }
            if self.remaining_defend(target, defend_value, updates) {
                return;
            }
            if self.pcb_defend(target, defend_value, updates) {
                return;
            }
        }
        #[derive(Clone, Copy)]
        enum DefendHookPlanEntry {
            Skill(SkillHookPlanEntry),
            State(StateHookPlanEntry),
            RuntimeShield,
            BossDefend(PlainBossDefend),
        }

        let boss_defend = if self.has_boss_entities {
            self.plain_boss_defend(target)
        } else {
            None
        };
        let mut executed_skill_lanes = smallvec::SmallVec::<[usize; 8]>::new();
        let mut executed_state_keys = smallvec::SmallVec::<[u32; 8]>::new();
        let mut executed_runtime_shield = false;
        let mut executed_boss_defend = false;
        loop {
            // 状态钩子可能修改自身存储（最常见的是铁甲被击破）。
            // 先记录两类计划代数和护盾存在性；只有执行确实改变计划成员时才重建，
            // 常规防御链可以沿同一份有序计划连续执行，仍以执行记录避免动态重建后重复触发。
            let defender = self
                .entities
                .get(target)
                .unwrap_or_else(|| panic!("runtime 防御钩子目标已消失：{}", target.0));
            let skills = &defender.template.skills;
            let shield_active = defender.runtime.shield > 0;
            if boss_defend.is_none()
                && !shield_active
                && !defender.states.hook_mask().intersects(ProcMask::POST_DEFEND)
                && !skills.may_have_enabled_hook(ProcMask::POST_DEFEND)
            {
                break;
            }
            let skill_generation = skills.hook_generation();
            let state_generation = defender.states.generation();
            let skill_plan = if skills.may_have_enabled_hook(ProcMask::POST_DEFEND) {
                self.scheduler
                    .skill_hook_plan_for_loadout(skills, &self.registry, target, ProcMask::POST_DEFEND)
            } else {
                SkillHookPlan {
                    owner: target,
                    hook: ProcMask::POST_DEFEND,
                    loadout_len: skills.len(),
                    entries: smallvec::SmallVec::new(),
                }
            };
            let state_plan = if defender.states.hook_mask().intersects(ProcMask::POST_DEFEND) {
                self.scheduler.state_hook_plan(&self.entities, target, ProcMask::POST_DEFEND)
            } else {
                StateHookPlan {
                    hook: ProcMask::POST_DEFEND,
                    store_generation: state_generation,
                    entries: smallvec::SmallVec::new(),
                }
            };
            debug_assert_eq!(state_plan.store_generation, state_generation);
            let total_entries = skill_plan.entries.len()
                + state_plan.entries.len()
                + usize::from(shield_active)
                + usize::from(boss_defend.is_some());
            if total_entries == 0 {
                break;
            }
            // 快路径：绝大多数受击只有单个 POST_DEFEND 钩子（仅防御/仅护盾/仅状态），跳过 528 B 数组与排序。
            if total_entries == 1 {
                let mut ran = false;
                if let Some(&entry) = skill_plan.entries.first() {
                    if !executed_skill_lanes.contains(&entry.fixed_lane) {
                        executed_skill_lanes.push(entry.fixed_lane);
                        self.drain_skill_hook_entry_with_defend_value_and_on_damage_into(
                            entry,
                            updates,
                            defend_value,
                            PlainAttackOnDamage::None,
                        );
                        ran = true;
                    }
                } else if let Some(&entry) = state_plan.entries.first() {
                    if !executed_state_keys.contains(&entry.legacy_order_key) {
                        executed_state_keys.push(entry.legacy_order_key);
                        self.drain_state_hook_entry_with_defend_value_into(state_plan.hook, entry, updates, defend_value);
                        ran = true;
                    }
                } else if shield_active {
                    if !executed_runtime_shield {
                        executed_runtime_shield = true;
                        self.apply_runtime_shield_post_defend(target, defend_value);
                        ran = true;
                    }
                } else if let Some((_, boss)) = boss_defend
                    && !executed_boss_defend
                {
                    executed_boss_defend = true;
                    self.apply_plain_boss_defend(target, boss, defend_value, updates);
                    ran = true;
                }
                if !ran {
                    break;
                }
                let entity = self
                    .entities
                    .get(target)
                    .unwrap_or_else(|| panic!("runtime 防御钩子目标已消失：{}", target.0));
                let rebuild = entity.template.skills.hook_generation() != skill_generation
                    || entity.states.generation() != state_generation
                    || (entity.runtime.shield > 0) != shield_active;
                if !rebuild {
                    break;
                }
                continue;
            }
            let mut entries =
                smallvec::SmallVec::<[(SkillPriority, u8, usize, RegistrationOrder, DefendHookPlanEntry); 8]>::new();
            entries.extend(skill_plan.entries.iter().copied().map(|entry| {
                (
                    entry.priority,
                    0_u8,
                    entry.active_order,
                    entry.registration_order,
                    DefendHookPlanEntry::Skill(entry),
                )
            }));
            entries.extend(state_plan.entries.iter().copied().map(|entry| {
                (
                    entry.priority,
                    1_u8,
                    usize::MAX,
                    entry.registration_order,
                    DefendHookPlanEntry::State(entry),
                )
            }));
            if shield_active {
                // legacy 的 ShieldStat 是优先级 6000 的 y2/post_defend 项，位于
                // Defend（2000）和 Curse（10000）之间。即使护盾压缩成 runtime 字段，
                // 也不能把它移到整条钩子链的末尾。
                entries.push((
                    SkillPriority(6000),
                    1_u8,
                    usize::MAX,
                    RegistrationOrder(u32::MAX),
                    DefendHookPlanEntry::RuntimeShield,
                ));
            }
            if let Some((priority, boss)) = boss_defend {
                // 专属防御技能在 `ac()` 中最先注册，且青雉使用默认 ga4=10000、
                // 斑鸠使用 `$.pk()`=20000；同等优先级下先于状态项执行。
                entries.push((
                    priority,
                    0_u8,
                    0_usize,
                    RegistrationOrder(0),
                    DefendHookPlanEntry::BossDefend(boss),
                ));
            }
            entries.sort_by_key(|(priority, kind_order, active_order, registration_order, _)| {
                (*priority, *kind_order, *active_order, *registration_order)
            });
            let mut rebuild = false;
            for (_, _, _, _, entry) in entries {
                match entry {
                    DefendHookPlanEntry::Skill(entry) if !executed_skill_lanes.contains(&entry.fixed_lane) => {
                        executed_skill_lanes.push(entry.fixed_lane);
                        self.drain_skill_hook_entry_with_defend_value_and_on_damage_into(
                            entry,
                            updates,
                            defend_value,
                            PlainAttackOnDamage::None,
                        );
                    }
                    DefendHookPlanEntry::State(entry) if !executed_state_keys.contains(&entry.legacy_order_key) => {
                        executed_state_keys.push(entry.legacy_order_key);
                        self.drain_state_hook_entry_with_defend_value_into(state_plan.hook, entry, updates, defend_value);
                    }
                    DefendHookPlanEntry::RuntimeShield if !executed_runtime_shield => {
                        executed_runtime_shield = true;
                        self.apply_runtime_shield_post_defend(target, defend_value);
                    }
                    DefendHookPlanEntry::BossDefend(boss) if !executed_boss_defend => {
                        executed_boss_defend = true;
                        self.apply_plain_boss_defend(target, boss, defend_value, updates);
                    }
                    _ => continue,
                }

                let entity = self
                    .entities
                    .get(target)
                    .unwrap_or_else(|| panic!("runtime 防御钩子目标已消失：{}", target.0));
                rebuild = entity.template.skills.hook_generation() != skill_generation
                    || entity.states.generation() != state_generation
                    || (entity.runtime.shield > 0) != shield_active;
                if rebuild {
                    break;
                }
            }
            if !rebuild {
                break;
            }
        }
        if self.has_boss_entities {
            // 灵梦的常驻减伤和结界、蕾米莉亚的鲜红印记都作用于换算后的伤害。
            if let Some(amount) = defend_value.damage().filter(|n| *n > 0) {
                if self.is_rosmontic_boss(target, "reimu") {
                    let mut damage = (i64::from(amount) * 4 / 5) as i32;
                    let s = self.ros_state(target);
                    if s.barrier_turns > 0 {
                        if damage <= 100 {
                            damage = 1;
                        } else {
                            damage -= 100;
                            s.barrier_turns = 0;
                            self.rosmontic_message(target, "[0]的[结界]被打破了", updates);
                        }
                    }
                    defend_value.set_damage(damage);
                } else if self.is_rosmontic_boss(target, "remilia") {
                    let count = self.ros_state(target).scarlet;
                    defend_value.set_damage((f64::from(amount) * (1.0 + 0.75 * f64::from(count))).floor() as i32);
                }
            }
            // 科研铁壁和复查易伤应用于完成常规防御后的正伤害。
            self.apply_squall_defense(target, defend_value);
        }
    }

    /// 常规护盾在 POST_DEFEND 中抵减伤害；护盾不足时清零且不抵消伤害。
    pub fn apply_runtime_shield_post_defend(&mut self, target: EntityIdx, defend_value: &mut RuntimeDefendValue) {
        let Some(damage) = defend_value.damage() else {
            return;
        };
        if damage <= 0 {
            return;
        }
        let target = self
            .entities
            .get_mut(target)
            .unwrap_or_else(|| panic!("runtime shield target disappeared: {}", target.0));
        if target.runtime.shield <= 0 {
            return;
        }
        if damage > target.runtime.shield {
            target.runtime.shield = 0;
        } else {
            target.runtime.shield -= damage;
            defend_value.set_damage(0);
        }
    }

    /// 专属防御技能不占用通用技能表槽位，在伤害换算后按优先级执行。
    fn plain_boss_defend(&self, target: EntityIdx) -> Option<(SkillPriority, PlainBossDefend)> {
        let entity = self.entities.get(target)?;
        if !entity.runtime.flags.contains(PlayerKindFlags::BOSS) {
            return None;
        }
        match entity.template.name.as_str() {
            "aokiji" => Some((SkillPriority(10_000), PlainBossDefend::Aokiji)),
            "ikaruga" => Some((SkillPriority(20_000), PlainBossDefend::Ikaruga)),
            "quilt" => Some((SkillPriority(30_000), PlainBossDefend::Quilt)),
            "cirno" => Some((SkillPriority(10_000), PlainBossDefend::Cirno)),
            "rin" => Some((SkillPriority(10_000), PlainBossDefend::Rin)),
            _ => None,
        }
    }

    /// 应用 Boss 专属防御：根据伤害分类或数值决定免伤、吸收或保留原伤害。
    fn apply_plain_boss_defend(
        &mut self,
        target: EntityIdx,
        boss: PlainBossDefend,
        defend_value: &mut RuntimeDefendValue,
        updates: &mut RunUpdates,
    ) {
        let Some(damage) = defend_value.damage() else {
            panic!("runtime boss defend hooks must run after damage conversion");
        };
        if damage <= 0 {
            return;
        }
        match boss {
            PlainBossDefend::Aokiji => match defend_value.kind() {
                DamageKind::Ice => {
                    updates.add(
                        RunUpdate::new_lang(
                            crate::runtime::lang::keys::SKL_AOKIJI_DEFEND,
                            target.0 as usize,
                            target.0 as usize,
                            damage as u32,
                        )
                        .without_replay_target(),
                    );
                    defend_value.set_damage(-damage);
                }
                DamageKind::Physical => defend_value.set_damage(0),
                DamageKind::Default => {}
            },
            PlainBossDefend::Cirno => {
                if defend_value.kind() == DamageKind::Ice {
                    updates.add(RunUpdate::new(
                        "[0][免疫]冰冻伤害",
                        target.0 as usize,
                        target.0 as usize,
                        damage as u32,
                    ));
                    defend_value.set_damage(0);
                }
            }
            PlainBossDefend::Quilt | PlainBossDefend::Rin => defend_value.set_damage(0),
            PlainBossDefend::Ikaruga => {
                if damage & 1 == 1 {
                    updates.add_with(|| {
                        RunUpdate::new_lang(
                            crate::runtime::lang::keys::SKL_IKARUGA_DEFEND,
                            target.0 as usize,
                            target.0 as usize,
                            damage as u32,
                        )
                        .without_replay_target()
                    });
                    defend_value.set_damage(-damage);
                }
            }
        }
    }

    /// 负数伤害的恢复结算，对应 0.5.5 `aF` 的 `a < 0` 分支。
    ///
    /// 消息携带的恢复量是吸收值本身（`HRecover(-a)`），实际回血按最大体力截断。
    pub fn apply_plain_absorb_heal_into(&mut self, caster: EntityIdx, target: EntityIdx, heal: i32, updates: &mut RunUpdates) {
        let target_entity = self
            .entities
            .get_mut(target)
            .unwrap_or_else(|| panic!("unknown runtime absorb heal target: {}", target.0));
        target_entity.runtime.hp = (target_entity.runtime.hp + heal).min(target_entity.template.max_hp);
        let mut update = crate::runtime::update::RunUpdate::new("[1]回复体力[2]点", caster.0 as usize, target.0 as usize, 0);
        update.param = Some(heal as u32);
        updates.add(update);
    }

    /// 执行目标的死亡 hook：护身符、史莱姆分裂、马里奥复活等。
    pub fn drain_die_hooks_into(&mut self, target: EntityIdx, updates: &mut RunUpdates) {
        if self.has_boss_entities {
            // 只有餐厅自己的爆鸣能终止免疫，其他直接归零生命的技能也不能击倒它。
            if self.restaurant_restore(target) {
                return;
            }
            // 百万力量击倒后禁止任何复活，黑暗和海虎在原生死亡链之前转阶段。
            if self.magnetic_cursed(target) {
                return;
            }
            if self.magnetic_revive(target, updates) {
                return;
            }
            // 保留上游实验体在真正死亡之前的异常再生。
            if self.drain_testsubject_reraise_into(target, updates) {
                return;
            }
            // 确定次数护符先于随机死亡钩子消耗。
            if self.rv_reraise(target, updates) {
                return;
            }
            // 反魂蝶先恢复生命，式神死亡返还只执行一次。
            if self.remaining_revive(target, updates) {
                return;
            }
            if self.revive_pcb_into(target, updates) {
                return;
            }
            self.pcb_child_died(target);
            // 无名的决意在首次致死时恢复 199 HP，并中止死亡链。
            if self.revive_megia_into(target, updates) {
                return;
            }
            // 猴区的 HOUQU_BLAST 先于其它死亡钩子结算，分裂出的子体不再继续分裂。
            self.drain_quilt_split_into(target, updates);
            // 史莱姆分裂的死亡钩子优先级为 0，先于马里奥复活（10）和通用死亡链；
            // 分裂不阻止本体死亡，因此继续走后续死亡流程。
            self.drain_plain_slime_split_into(target, updates);
            // 马里奥的专属复活技能优先级为 10，先于通用死亡链；复活成功后整条死亡链中止。
            if self.drain_plain_mario_reraise_into(target, updates) {
                return;
            }
        }
        let skills = &self.entities.get(target).expect("runtime die hook target missing").template.skills;
        if skills.may_have_enabled_hook(ProcMask::DIE) {
            let plan = self.scheduler.skill_hook_plan_for_loadout(skills, &self.registry, target, ProcMask::DIE);
            self.drain_skill_hook_plan_into(&plan, updates);
        }
        if self.entities.get(target).is_some_and(|entity| entity.runtime.hp > 0)
            || self.drain_plain_rinick_reraise_into(target, updates)
        {
            return;
        }
        if self.entities.get(target).unwrap().states.hook_mask().intersects(ProcMask::DIE) {
            let plan = self.scheduler.state_hook_plan(&self.entities, target, ProcMask::DIE);
            self.drain_state_hook_plan_into(&plan, updates);
        }
        if self.has_boss_entities {
            self.pcb_child_died(target);
        }
    }

    /// 执行击杀者的 KILL hook。
    pub fn drain_kill_hooks_into(&mut self, caster: EntityIdx, killed_target: EntityIdx, updates: &mut RunUpdates) {
        // 美游击杀敌方本体后增加威力并提前行动。
        if self.has_boss_entities
            && self.is_rosmontic_boss(caster, "ribbit4")
            && self.plain_effective_team(caster) != self.plain_effective_team(killed_target)
            && !self.entities.get(killed_target).unwrap().runtime.is_combat_minion()
        {
            self.ros_power(caster, 1.0, 0.5);
            self.ros_advance(caster, 2048);
        }
        let kill_skill_plan = self.scheduler.skill_hook_plan(&self.entities, &self.registry, caster, ProcMask::KILL);
        self.drain_plain_kill_skill_plan_into(&kill_skill_plan, killed_target, updates);
        let kill_state_plan = self.scheduler.state_hook_plan(&self.entities, caster, ProcMask::KILL);
        self.drain_state_hook_plan_into(&kill_state_plan, updates);
    }

    /// 施加伤害并按需走致死链；目标本次被击倒时返回 true。
    pub fn apply_damage_into(&mut self, caster: EntityIdx, target: EntityIdx, amount: i32, updates: &mut RunUpdates) -> bool {
        self.apply_damage_with_replay_into(caster, target, amount, updates, RuntimeFrame::damage_update)
    }

    /// 按原版口径施加伤害并播报受击消息。
    pub fn apply_legacy_damage_into(
        &mut self,
        caster: EntityIdx,
        target: EntityIdx,
        amount: i32,
        updates: &mut RunUpdates,
    ) -> bool {
        self.apply_damage_with_replay_into(caster, target, amount, updates, RuntimeFrame::legacy_damage_update)
    }

    /// 普通角色普攻的伤害施加入口。
    pub fn apply_plain_legacy_damage_into(
        &mut self,
        caster: EntityIdx,
        target: EntityIdx,
        amount: i32,
        updates: &mut RunUpdates,
    ) -> bool {
        self.apply_plain_legacy_damage_with_fire_into(caster, target, amount, None, updates)
    }

    pub fn apply_plain_legacy_damage_with_fire_into(
        &mut self,
        caster: EntityIdx,
        target: EntityIdx,
        amount: i32,
        fire_state_key: Option<u32>,
        updates: &mut RunUpdates,
    ) -> bool {
        // 涵虚减伤进入所有实际扣血入口。
        let amount = if self.has_boss_entities {
            let amount = self.return_void_damage(caster, target, self.quilt_damage(target, amount));
            self.record_magnetic_damage(caster, target, amount);
            amount
        } else {
            amount
        };
        if amount < 0 {
            self.apply_plain_absorb_heal_into(caster, target, amount.saturating_neg(), updates);
            return false;
        }
        let target_entity = self
            .entities
            .get_mut(target)
            .unwrap_or_else(|| panic!("unknown runtime plain legacy damage target entity: {}", target.0));
        let actual_damage = amount.max(0).min(target_entity.runtime.hp.max(0));
        target_entity.runtime.hp = (target_entity.runtime.hp - amount).max(0);
        let was_alive = target_entity.runtime.alive;
        let survived_hit = target_entity.runtime.hp > 0;
        if self.has_boss_entities {
            self.record_squall_damage(caster, target, actual_damage);
        }
        updates.add_with(|| RuntimeFrame::legacy_damage_update(caster.0 as usize, target.0 as usize, amount));
        if self.has_boss_entities {
            self.return_void_after_damage(caster, target, actual_damage, updates);
            self.relay_quilt_damage(caster, target, amount, updates);
        }
        // 原版 damage 先调用命中回调（含火球免疫随机数），再由 onDamaged 登记反击。
        if amount > 0
            && let Some(key) = fire_state_key
        {
            self.apply_fire_on_damage(target, key);
        }
        self.drain_plain_post_damage_skill_chain_into(target, amount, caster, updates);
        // 火球与净化走独立扣血入口，同样只让存活的小在实际受伤后反雷。
        if self.has_boss_entities && actual_damage > 0 && survived_hit && fire_state_key.is_some() {
            self.rc_thunder_on_attack(target, caster, updates);
        }
        was_alive
            && self
                .entities
                .get(target)
                .is_some_and(|entity| entity.runtime.hp == 0 && entity.runtime.alive)
    }

    /// 施加伤害并允许调用方自定义受击消息。
    pub fn apply_damage_with_replay_into(
        &mut self,
        caster: EntityIdx,
        target: EntityIdx,
        amount: i32,
        updates: &mut RunUpdates,
        replay: fn(usize, usize, i32) -> crate::runtime::update::RunUpdate,
    ) -> bool {
        // 涵虚减伤进入所有实际扣血入口。
        let amount = if self.has_boss_entities {
            let amount = self.return_void_damage(caster, target, self.quilt_damage(target, amount));
            self.record_magnetic_damage(caster, target, amount);
            amount
        } else {
            amount
        };
        let Some(target_entity) = self.entities.get_mut(target) else {
            panic!("unknown runtime damage target entity: {}", target.0);
        };
        let actual_damage = amount.max(0).min(target_entity.runtime.hp.max(0));
        target_entity.runtime.hp = (target_entity.runtime.hp - amount).max(0);
        let killed = target_entity.runtime.hp == 0 && target_entity.runtime.alive;
        if killed {
            target_entity.runtime.alive = false;
        }
        let team = target_entity.runtime.team;
        if self.has_boss_entities {
            self.record_squall_damage(caster, target, actual_damage);
        }
        updates.add(replay(caster.0 as usize, target.0 as usize, amount));
        if self.has_boss_entities {
            self.return_void_after_damage(caster, target, actual_damage, updates);
            self.relay_quilt_damage(caster, target, amount, updates);
        }
        self.drain_plain_post_damage_skill_chain_into(target, amount, caster, updates);
        if killed {
            self.mark_dead_with_linked_minions_into(target, team, updates);
        }
        killed
    }

    /// 施加毒性发作伤害。
    pub fn apply_poison_tick_damage_into(
        &mut self,
        caster: EntityIdx,
        target: EntityIdx,
        amount: i32,
        updates: &mut RunUpdates,
    ) -> bool {
        // 涵虚减伤进入所有实际扣血入口。
        let amount = if self.has_boss_entities {
            let amount = self.return_void_damage(caster, target, self.quilt_damage(target, amount));
            self.record_magnetic_damage(caster, target, amount);
            amount
        } else {
            amount
        };
        let target_entity = self
            .entities
            .get_mut(target)
            .unwrap_or_else(|| panic!("unknown runtime poison target entity: {}", target.0));
        let actual_damage = amount.max(0).min(target_entity.runtime.hp.max(0));
        target_entity.runtime.hp = (target_entity.runtime.hp - amount).max(0);
        let was_alive = target_entity.runtime.alive;
        if self.has_boss_entities {
            self.record_squall_damage(caster, target, actual_damage);
        }
        updates.add_with(|| RuntimeFrame::legacy_damage_update(caster.0 as usize, target.0 as usize, amount));
        if self.has_boss_entities {
            self.return_void_after_damage(caster, target, actual_damage, updates);
            self.relay_quilt_damage(caster, target, amount, updates);
        }
        self.drain_plain_post_damage_skill_chain_into(target, amount, caster, updates);
        was_alive
            && self
                .entities
                .get(target)
                .is_some_and(|entity| entity.runtime.hp == 0 && entity.runtime.alive)
    }

    /// 施加驱散攻击伤害。
    pub fn apply_disperse_attack_damage_into(
        &mut self,
        caster: EntityIdx,
        target: EntityIdx,
        amount: i32,
        updates: &mut RunUpdates,
    ) -> bool {
        // 回避净化也回避该次伤害。
        if self.has_boss_entities && self.rv_immune(target) {
            return false;
        }
        // 涵虚减伤进入所有实际扣血入口。
        let amount = if self.has_boss_entities {
            let amount = self.return_void_damage(caster, target, self.quilt_damage(target, amount));
            self.record_magnetic_damage(caster, target, amount);
            amount
        } else {
            amount
        };
        if amount < 0 {
            self.apply_plain_absorb_heal_into(caster, target, amount.saturating_neg(), updates);
            return false;
        }
        let Some(target_entity) = self.entities.get_mut(target) else {
            panic!("unknown runtime disperse damage target entity: {}", target.0);
        };
        let actual_damage = amount.max(0).min(target_entity.runtime.hp.max(0));
        target_entity.runtime.hp = (target_entity.runtime.hp - amount).max(0);
        let was_alive = target_entity.runtime.alive;
        let survived_hit = target_entity.runtime.hp > 0;
        if self.has_boss_entities {
            self.record_squall_damage(caster, target, actual_damage);
        }
        updates.add_with(|| RuntimeFrame::legacy_damage_update(caster.0 as usize, target.0 as usize, amount));
        if amount > 0 {
            self.apply_disperse_hit_into(caster, target, updates);
        }
        if self.has_boss_entities {
            self.return_void_after_damage(caster, target, actual_damage, updates);
            self.relay_quilt_damage(caster, target, amount, updates);
        }
        self.drain_plain_post_damage_skill_chain_into(target, amount, caster, updates);
        // 火球与净化走独立扣血入口，同样只让存活的小在实际受伤后反雷。
        if self.has_boss_entities && actual_damage > 0 && survived_hit {
            self.rc_thunder_on_attack(target, caster, updates);
        }
        was_alive
            && self
                .entities
                .get(target)
                .is_some_and(|entity| entity.runtime.hp == 0 && entity.runtime.alive)
    }

    /// 中毒层数被清零时播报解除消息。
    pub fn emit_poison_release_if_cleared(&mut self, target: EntityIdx, updates: &mut RunUpdates) {
        let Some(target_entity) = self.entities.get(target) else {
            panic!("unknown runtime poison release target entity: {}", target.0);
        };
        if target_entity
            .states
            .entries()
            .iter()
            .any(|entry| matches!(entry.payload, StatePayload::Poison { .. }))
        {
            return;
        }
        updates.add_newline();
        updates.add(RuntimeFrame::replay_update(
            target.0 as usize,
            target.0 as usize,
            "[1]从[中毒]中解除",
            0,
        ));
    }

    pub fn plain_dodge_chance(accuracy: i32, dodge_value: i32) -> u8 {
        let temp = 24 + dodge_value - accuracy;
        let chance = if temp < 7 {
            7
        } else if temp > 64 {
            temp / 4 + 48
        } else {
            temp
        };
        chance.clamp(0, 255) as u8
    }

    /// 在确定成为目标时预演并记录回避；真正的回避结算仍由 `roll_plain_dodge` 消费。
    pub fn prepare_plain_dodge(
        &mut self,
        target: EntityIdx,
        accuracy: i32,
        dodge_value: i32,
        unavoidable: bool,
        updates: &RunUpdates,
    ) {
        if !self.control.passive_decision_mode() {
            return;
        }
        if self.control.damage_batch().and_then(|batch| batch.evade).is_some() {
            return;
        }
        let Some(batch_id) = self.control.damage_batch().map(|batch| batch.id) else {
            return;
        };
        let chance = Self::plain_dodge_chance(accuracy, dodge_value);
        let Some(decision) = self.control.next_passive_decision() else {
            let request = PassiveRequest {
                initiator: self.control.damage_batch().map(|batch| batch.attacker),
                mp_costs: Default::default(),
                actor: target.0 as PlrId,
                target: Some(target.0 as PlrId),
                skill: "evade".to_owned(),
                level: u32::from(chance),
                candidates: Vec::new(),
                unavoidable,
                intercept: false,
                batch_id: Some(batch_id),
                phase: Some(crate::runtime::DamageDecisionPhase::Evade),
            };
            self.control.record_damage_phase(crate::runtime::DamageDecisionPhase::Evade);
            self.control.set_pending_passive(request);
            self.control.set_pending_updates(updates);
            std::panic::panic_any(PassivePause);
        };
        self.control.set_evade_decision(crate::runtime::control::EvadeDecision {
            activate: decision.activate,
            success: decision.success,
            unavoidable,
        });
        self.control.record_damage_phase(crate::runtime::DamageDecisionPhase::Evade);
    }

    /// 普通回避判定；强命技能直接判为命中。
    pub fn roll_plain_dodge(&mut self, target: EntityIdx, accuracy: i32, dodge_value: i32, unavoidable: bool) -> bool {
        self.roll_plain_dodge_with_updates(target, accuracy, dodge_value, unavoidable, None)
    }

    /// 雷击逐段暂停时需要保留前面各段已产生的伤害与状态快照。
    pub fn roll_plain_dodge_with_updates(
        &mut self,
        target: EntityIdx,
        accuracy: i32,
        dodge_value: i32,
        unavoidable: bool,
        updates: Option<&RunUpdates>,
    ) -> bool {
        // 即使外部脚本直接提交目标，固定回避也先于必中特例。
        if self.has_boss_entities && self.is_quilt(target) {
            return true;
        }
        if self.control.passive_decision_mode() {
            if let Some(decision) = self.control.take_evade_decision() {
                return !decision.unavoidable && decision.activate && decision.success;
            }
            let chance = Self::plain_dodge_chance(accuracy, dodge_value);
            let Some(decision) = self.control.next_passive_decision() else {
                let batch_id = self.control.damage_batch().map(|batch| batch.id);
                let request = PassiveRequest {
                    initiator: self.control.damage_batch().map(|batch| batch.attacker),
                    mp_costs: Default::default(),
                    actor: target.0 as PlrId,
                    target: Some(target.0 as PlrId),
                    skill: "evade".to_owned(),
                    level: u32::from(chance),
                    candidates: Vec::new(),
                    unavoidable,
                    intercept: false,
                    batch_id,
                    phase: Some(crate::runtime::DamageDecisionPhase::Evade),
                };
                self.control.record_damage_phase(crate::runtime::DamageDecisionPhase::Evade);
                self.control.set_pending_passive(request);
                if let Some(updates) = updates {
                    self.control.set_pending_updates(updates);
                }
                std::panic::panic_any(PassivePause);
            };
            let success = !unavoidable && decision.activate && decision.success;
            self.control.record_direct_evade_result(success);
            return success;
        }
        PlayerRuntime::dodge(accuracy, dodge_value, &mut self.rng)
    }

    /// 魔法攻击的回避判定，取施法者魔法命中与目标魔法闪避。
    pub fn magic_attack_dodged(&mut self, caster: EntityIdx, target: EntityIdx) -> bool {
        // 控制类法术也无法绕过闪光目盲，目标冻结时同样失效。
        if self.has_boss_entities && caster != target && self.squad_attack_blinded(caster) {
            return true;
        }
        let Some(target_entity) = self.entities.get(target) else {
            panic!("unknown runtime magic attack dodge target entity: {}", target.0);
        };
        if !target_entity.is_active() {
            return false;
        }

        let accuracy = self.entities.get(caster).unwrap().runtime.magic_accuracy();
        let dodge_value = target_entity.runtime.magic_dodge();
        self.roll_plain_dodge(target, accuracy, dodge_value, false)
    }

    /// 命中时给目标叠加火焰精通状态。
    pub fn apply_fire_on_damage(&mut self, target: EntityIdx, fire_state_key: u32) {
        let Some(target_entity) = self.entities.get(target) else {
            panic!("unknown runtime fire target entity: {}", target.0);
        };
        if target_entity.runtime.hp <= 0 || self.fire_immune(target) {
            return;
        }

        let Some(target_entity) = self.entities.get_mut(target) else {
            panic!("unknown runtime fire target entity: {}", target.0);
        };
        target_entity.states.add_fire_mag_half_step(fire_state_key);
    }

    /// 命中时给目标施加或延长冰冻状态。
    pub fn apply_ice_on_damage(&mut self, caster: EntityIdx, target: EntityIdx, updates: &mut RunUpdates) {
        let Some(target_entity) = self.entities.get(target) else {
            panic!("unknown runtime ice target entity: {}", target.0);
        };
        if target_entity.runtime.hp <= 0 || !target_entity.runtime.alive || self.ice_immune(target) {
            return;
        }
        let caster_entity = self.entities.get(caster);
        let charge_active = caster_entity.is_some_and(|entity| entity.runtime.charge.active);
        // 蕾蒂的延长冬日与寒流额外冻结时长独立于普通蓄力。
        let frost = caster_entity
            .and_then(|e| e.runtime.boss.as_deref())
            .and_then(|b| b.rosmontic.as_ref())
            .map_or(0, |s| i32::from(s.frost_mode) * 1024);
        let frozen_step = 1024 + frost + if charge_active { 2048 } else { 0 };
        let target_entity = self.entities.get_mut(target).unwrap();
        let first_application = target_entity.states.entry(PLAIN_ICE_STATE_KEY).is_none();
        target_entity.states.add_ice_frozen_step(PLAIN_ICE_STATE_KEY, frozen_step);
        if first_application {
            // legacy 首次写入 IceState 会通过 set_state 立即调用 update_states；
            // 已存在冰冻时只延长 frozen_step，不应重复提交等待生效的状态倍率。
            target_entity.refresh_runtime_stats_from_template();
        }
        updates.add(RuntimeFrame::replay_update(
            caster.0 as usize,
            target.0 as usize,
            "[1]被[冰冻]了",
            40,
        ));
    }

    /// 目标对指定状态是否免疫：Boss 与加成角色按阈值判定。
    pub fn status_immune(&mut self, target: EntityIdx, status: &'static str) -> bool {
        if self.has_boss_entities {
            if self.is_restaurant(target) {
                return true;
            }
            // 专属回避确定免疫净化和背刺。
            if matches!(status, "assassinate" | "disperse") && self.rv_immune(target) {
                return true;
            }
            if self.remaining_child_immune(target, status) {
                return true;
            }
            // 明确指定目标的异常状态也无法命中被子。
            if self.is_quilt(target) {
                return true;
            }
        }
        let Some(target_entity) = self.entities.get(target) else {
            panic!("unknown runtime {status} immune target entity: {}", target.0);
        };
        if target_entity.runtime.flags.contains(PlayerKindFlags::BOSS) {
            let threshold = crate::namerena::boss_immune_threshold(&target_entity.template.name, status);
            return threshold > 0 && i32::from(self.rng.next_u8()) < threshold;
        }
        if target_entity.runtime.flags.contains(PlayerKindFlags::BOOST) {
            return self.rng.r127() < crate::namerena::boost_value(&target_entity.template.name);
        }
        false
    }

    /// 目标是否免疫冰冻。
    pub fn ice_immune(&mut self, target: EntityIdx) -> bool { self.status_immune(target, "ice") }

    /// 目标是否免疫火焰。
    pub fn fire_immune(&mut self, target: EntityIdx) -> bool { self.status_immune(target, "fire") }

    /// 不经过伤害直接击倒目标，走完整移出与连带清理；目标原本已死返回 false。
    pub fn kill_entity_without_damage_into(&mut self, target: EntityIdx, updates: &mut RunUpdates) -> bool {
        let killed = self.kill_entity_without_damage_mark_only(target);
        if killed {
            let team = self
                .entities
                .get(target)
                .unwrap_or_else(|| panic!("unknown runtime self-death target entity: {}", target.0))
                .runtime
                .team;
            self.entities.get_mut(target).unwrap().runtime.alive = false;
            self.mark_dead_with_linked_minions_into(target, team, updates);
        }
        killed
    }

    /// 只把目标体力置零并返回原存活状态，不走死亡链。
    pub fn kill_entity_without_damage_mark_only(&mut self, target: EntityIdx) -> bool {
        let Some(target_entity) = self.entities.get_mut(target) else {
            panic!("unknown runtime self-death target entity: {}", target.0);
        };
        let killed = target_entity.runtime.alive;
        target_entity.runtime.hp = 0;
        killed
    }

    /// 标记目标死亡并清理链接使魔；有延迟自杀使魔时先移主后清使魔。
    pub fn mark_dead_with_linked_minions_into(&mut self, owner: EntityIdx, team: usize, updates: &mut RunUpdates) {
        // 专属处决也不能移除餐厅；爆鸣设置 stopped 后才允许退场。
        if self.has_boss_entities && self.restaurant_restore(owner) {
            return;
        }
        let has_deferred_self_death_minion = self.entities.iter().any(|(idx, entity)| {
            idx != owner
                && entity.runtime.owner == owner
                && entity.runtime.alive
                && entity.runtime.hp <= 0
                && entity.runtime.is_combat_minion()
        });
        if has_deferred_self_death_minion {
            // 自爆先把使魔标为 hp=0，随后伤害又击杀 owner 时，legacy 的
            // death_queue 会先移除 owner，再处理使魔的延迟自杀。
            self.world.mark_dead(owner, team);
            self.cleanup_linked_minions_for_owner(owner, updates);
        } else {
            self.cleanup_linked_minions_for_owner(owner, updates);
            self.world.mark_dead(owner, team);
        }
    }

    /// 清理 owner 的全部链接使魔。
    pub fn cleanup_linked_minions_for_owner(&mut self, owner: EntityIdx, updates: &mut RunUpdates) {
        self.cleanup_linked_minions_for_owner_except(owner, None, updates);
    }

    /// 清理 owner 的分摊伤害使魔，可排除一个实体。
    pub fn cleanup_linked_share_minions_for_owner_except(
        &mut self,
        owner: EntityIdx,
        excluded: Option<EntityIdx>,
        updates: &mut RunUpdates,
    ) {
        // 分摊伤害致死时，直接绑定 owner 的幻影、使魔等都要随 owner 消失；
        // 仅通过 root_owner 关联的旁系实体，只清理直接 owner 也已死亡的使魔；
        // 若直接 owner（例如仍存活的分身）还活着，该使魔仍有独立生命周期。
        let alive_owners = self
            .entities
            .iter()
            .filter_map(|(idx, entity)| entity.runtime.alive.then_some(idx))
            .collect::<smallvec::SmallVec<[EntityIdx; 16]>>();
        self.cleanup_linked_minions_for_owner_except_if(owner, excluded, true, updates, |entity| {
            entity.runtime.owner == owner
                || (entity.runtime.flags.contains(PlayerKindFlags::SUMMON) && !alive_owners.contains(&entity.runtime.owner))
        });
    }

    /// 清理 owner 的链接使魔，可排除一个实体。
    pub fn cleanup_linked_minions_for_owner_except(
        &mut self,
        owner: EntityIdx,
        excluded: Option<EntityIdx>,
        updates: &mut RunUpdates,
    ) {
        self.cleanup_linked_minions_for_owner_except_if(owner, excluded, false, updates, |_| true);
    }

    /// 按条件清理 owner 的链接使魔，可排除实体并控制是否包含根 owner。
    pub fn cleanup_linked_minions_for_owner_except_if(
        &mut self,
        owner: EntityIdx,
        excluded: Option<EntityIdx>,
        include_root_owner: bool,
        updates: &mut RunUpdates,
        keep: impl Fn(&EntityRecord) -> bool,
    ) {
        let linked_minions = self
            .entities
            .iter()
            .filter_map(|(idx, entity)| {
                (idx != owner
                    && Some(idx) != excluded
                    && entity.runtime.alive
                    // legacy owner 死亡清理会跳过已经 HP=0、但尚未进入自身
                    // on_die 的 linked minion（典型场景是使魔自爆先标零，再击杀 owner）。
                    // 它们必须留给外层延迟死亡链处理，才能保持消息和游标顺序。
                    && entity.runtime.hp > 0
                    && (entity.runtime.owner == owner || (include_root_owner && entity.runtime.root_owner == owner))
                    && entity.runtime.is_combat_minion()
                    && keep(entity))
                .then_some(idx)
            })
            .collect::<smallvec::SmallVec<[EntityIdx; 8]>>();

        for minion in linked_minions {
            let Some(minion_entity) = self.entities.get_mut(minion) else {
                panic!("unknown runtime linked minion entity: {}", minion.0);
            };
            minion_entity.runtime.hp = 0;
            minion_entity.runtime.alive = false;
            let team = minion_entity.runtime.team;
            self.world.mark_dead(minion, team);
            updates.add_newline();
            // 属主死亡连带的消失没有施法者；旧更新仍保留属主 ID。
            updates.add_with(|| RunUpdate::new("[1]消失了", owner.0 as usize, minion.0 as usize, 50).without_caster());
        }
    }

    /// 解析伤害的实际承受者：按归属策略取自身或根 owner。
    pub fn resolve_damage_target(&self, target: EntityIdx) -> EntityIdx {
        let target_entity = self
            .entities
            .get(target)
            .unwrap_or_else(|| panic!("unknown runtime damage target entity: {}", target.0));
        match target_entity.runtime.policies.owner_resolution {
            OwnerResolutionPolicy::SelfEntity => target,
            OwnerResolutionPolicy::RootOwner => target_entity.runtime.root_owner,
        }
    }

    /// 解析需要分摊伤害的其它实体列表。
    pub fn resolve_damage_share_targets(&self, target: EntityIdx, resolved_target: EntityIdx) -> Vec<EntityIdx> {
        let target_entity = self
            .entities
            .get(target)
            .unwrap_or_else(|| panic!("unknown runtime damage target entity: {}", target.0));
        match target_entity.runtime.policies.damage_share {
            DamageSharePolicy::None => Vec::new(),
            DamageSharePolicy::ShareToOwner => {
                let owner = target_entity.runtime.owner;
                (owner != resolved_target).then_some(owner).into_iter().collect()
            }
            DamageSharePolicy::ShareToSummons => {
                if resolved_target != target {
                    return Vec::new();
                }
                self.entities
                    .iter()
                    .filter_map(|(idx, entity)| {
                        (idx != target && entity.runtime.alive && entity.runtime.owner == target).then_some(idx)
                    })
                    .collect()
            }
        }
    }

    /// 调试断言：效果涉及的实体必须存在，否则 panic 并带上效果与角色名。
    pub fn ensure_effect_entity(&self, effect: &'static str, role: &'static str, entity: EntityIdx) {
        if self.entities.get(entity).is_none() {
            panic!("unknown runtime {effect} {role} entity: {}", entity.0);
        }
    }
}
