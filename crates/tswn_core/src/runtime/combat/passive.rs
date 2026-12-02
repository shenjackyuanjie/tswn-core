use super::*;

/// `on_update_end` 排空时要处理的反击寄存器；玄月奖杯与普通反击分开保存。
#[derive(Debug, Clone, Copy)]
enum PlainUpdateEndCounter {
    Counter,
    XuanYue,
}

impl CombatRuntime {
    /// 行动前解除隐匿并重算属性。
    pub fn clear_plain_hide_before_action(&mut self, actor: EntityIdx) {
        let Some(actor) = self.entities.get_mut(actor) else {
            return;
        };
        if actor.runtime.hide.take().is_none() {
            return;
        }
        // legacy 的 Hide.pre_action 会在清除隐匿标记后调用 update_states，同时同步疾走等待生效状态。
        actor.refresh_runtime_stats_from_template();
    }

    /// 按 post_damage 顺序执行受伤方的被动链，结尾处理新冠与懒癌传染。
    pub fn drain_plain_post_damage_skill_chain_into(
        &mut self,
        target: EntityIdx,
        damage: i32,
        caster: EntityIdx,
        updates: &mut RunUpdates,
    ) {
        if damage <= 0 {
            return;
        }
        // 高体力阶段的剑技受到实际伤害后中断，低体力阶段不挂中断钩子。
        // 蓄力在实际受伤后中断；转阶段本身不冒充受伤。
        if self.is_rosmontic_boss(target, "yukari") || self.is_rosmontic_boss(target, "fox1") {
            let s = self.ros_state(target);
            if s.break_on_damage && s.charged_skill.take().is_some() {
                s.break_on_damage = false;
                self.rosmontic_message(target, "[0]的蓄力被打断了", updates);
            }
        }
        self.pcb_after_damage(target, updates);
        self.interrupt_megia_into(target, updates);
        self.upgrade_rumia_into(target, updates);
        // 红温在每次真实受伤后立即触发，不等待整段连击结束。
        self.try_squall_red(target, updates);

        if self.has_boss_entities {
            // 来源：KODU16。高体力阶段的剑技受到实际伤害后中断，低体力阶段不挂中断钩子。
            self.interrupt_megia_into(target, updates);
            self.upgrade_rumia_into(target, updates);
            // 蓄力在实际受伤后中断；转阶段本身不冒充受伤。
            if self.is_rosmontic_boss(target, "yukari") || self.is_rosmontic_boss(target, "fox1") {
                let s = self.ros_state(target);
                if s.break_on_damage && s.charged_skill.take().is_some() {
                    s.break_on_damage = false;
                    self.rosmontic_message(target, "[0]的蓄力被打断了", updates);
                }
            }
            self.pcb_after_damage(target, updates);
        }

        struct PlannedSkill {
            skill: BuiltinPostDamageSkill,
            level: u32,
            #[cfg(not(feature = "no_debug"))]
            registration_order: usize,
        }

        let target_entity = self
            .entities
            .get(target)
            .unwrap_or_else(|| panic!("unknown runtime post-damage target: {}", target.0));
        let skills = &target_entity.template.skills;
        if !skills.post_damage_order().is_empty() {
            let mut plan = smallvec::SmallVec::<[PlannedSkill; 4]>::new();
            let mut last_priority = 0;
            let mut needs_sort = false;
            for (registration_order, &lane) in skills.post_damage_order().iter().enumerate() {
                let Some(level) = skills.level_at(lane).filter(|level| *level != 0) else {
                    continue;
                };
                let Some(skill) = skills.skills().get(lane).and_then(|&id| self.registry.builtin_post_damage_skill(id)) else {
                    continue;
                };
                let priority = skill.priority();
                needs_sort |= priority < last_priority;
                last_priority = priority;
                #[cfg(feature = "no_debug")]
                let _ = registration_order;
                plan.push(PlannedSkill {
                    skill,
                    level,
                    #[cfg(not(feature = "no_debug"))]
                    registration_order,
                });
            }
            // 吞噬可在运行期登记原本为零级的技能。同优先级沿用当时的登记顺序。
            if needs_sort {
                plan.sort_by_key(|entry| entry.skill.priority());
            }
            #[cfg(not(feature = "no_debug"))]
            let debug_counter = crate::debug::probe_counter().is_some();
            #[cfg(not(feature = "no_debug"))]
            if debug_counter {
                eprintln!(
                    "[counter_probe:runtime:plan] target={} caster={} damage={} updates_id={} plan={:?} rc4=({}, {})",
                    target.0,
                    caster.0,
                    damage,
                    updates.id,
                    plan.iter()
                        .map(|entry| (entry.skill, entry.level, entry.skill.priority(), entry.registration_order))
                        .collect::<Vec<_>>(),
                    self.rng.i,
                    self.rng.j,
                );
            }

            for PlannedSkill { skill, level, .. } in plan {
                #[cfg(not(feature = "no_debug"))]
                let rng_before = (self.rng.i, self.rng.j);
                match skill {
                    BuiltinPostDamageSkill::Upgrade => {
                        self.run_plain_upgrade_post_damage_into(target, level, damage, caster, updates);
                    }
                    BuiltinPostDamageSkill::Hide => {
                        self.run_plain_hide_post_damage_into(target, level, damage, caster, updates);
                    }
                    BuiltinPostDamageSkill::Counter => {
                        self.run_plain_counter_post_damage_into(target, level, damage, caster, updates);
                    }
                    BuiltinPostDamageSkill::Assassinate => {
                        self.run_plain_assassinate_post_damage_into(target, damage, updates);
                    }
                    BuiltinPostDamageSkill::SummonShareDamage => {
                        self.drain_plain_summon_share_damage_into(target, level, damage, caster, updates);
                    }
                    BuiltinPostDamageSkill::WeaponDeathNote => {
                        self.run_plain_weapon_death_note_post_damage(target, damage, caster);
                    }
                    BuiltinPostDamageSkill::WeaponXuanYue => {
                        self.run_plain_weapon_xuan_yue_post_damage_into(target, caster, updates);
                    }
                }
                #[cfg(not(feature = "no_debug"))]
                if debug_counter {
                    eprintln!(
                        "[counter_probe:runtime:skill] target={} caster={} skill={:?} level={} updates_id={} rc4=({}, {}) -> ({}, {})",
                        target.0, caster.0, skill, level, updates.id, rng_before.0, rng_before.1, self.rng.i, self.rng.j,
                    );
                }
            }
        }
        if self.has_boss_entities {
            if let Some(mutation) = self.covid_boss_mutation(target) {
                self.try_covid_spread_to_attacker_into(target, caster, mutation, updates);
            }
            if self.lazy_boss_at_boost(target).is_some() {
                self.infect_with_lazy_into(target, caster, updates);
            }
        }
    }

    /// 反击被动：按等级与智慧判定是否登记本批次的反击目标。
    pub fn run_plain_counter_post_damage_into(
        &mut self,
        target: EntityIdx,
        level: u32,
        _damage: i32,
        caster: EntityIdx,
        updates: &mut RunUpdates,
    ) {
        if level == 0 {
            return;
        }
        let owner_wisdom = self
            .entities
            .get(target)
            .unwrap_or_else(|| panic!("unknown runtime counter owner: {}", target.0))
            .runtime
            .wisdom
            .clamp(0, 127) as u32;
        let owner_ally_team = self.plain_effective_team(target);
        let caster_team = self
            .entities
            .get(caster)
            .unwrap_or_else(|| panic!("unknown runtime counter caster: {}", caster.0))
            .runtime
            .team;
        if owner_ally_team == caster_team && self.rng.r63() < owner_wisdom {
            return;
        }

        let counter = &self
            .entities
            .get(target)
            .unwrap_or_else(|| panic!("runtime counter owner disappeared: {}", target.0))
            .runtime
            .counter;
        #[cfg(not(feature = "no_debug"))]
        if crate::debug::probe_counter().is_some() {
            eprintln!(
                "[counter_probe:runtime:state] target={} caster={} updates_id={} last_updates_id={:?} pending={} last_target={:?}",
                target.0,
                caster.0,
                updates.id,
                counter.last_updates_id,
                counter.pending,
                counter.last_target.map(|idx| idx.0),
            );
        }
        if counter.last_updates_id == Some(updates.id) {
            if counter.pending && Some(caster) != counter.last_target && self.rng.r127() < level {
                self.entities
                    .get_mut(target)
                    .unwrap_or_else(|| panic!("runtime counter owner disappeared: {}", target.0))
                    .runtime
                    .counter
                    .last_target = Some(caster);
            }
            return;
        }

        if self.control.passive_decision_mode() {
            if !self.entities.get(target).is_some_and(EntityRecord::is_active) {
                return;
            }
            let magic_cost = self
                .passive_mp_costs(target, DEFAULT_CORE_COUNTER_SKILL_EXPORT, false)
                .get(DEFAULT_CORE_COUNTER_SKILL_EXPORT)
                .copied();
            let Some(decision) = self.control.next_passive_decision() else {
                let request = PassiveRequest {
                    initiator: Some(caster.0 as PlrId),
                    mp_costs: self.passive_mp_costs(target, DEFAULT_CORE_COUNTER_SKILL_EXPORT, false),
                    actor: target.0 as PlrId,
                    target: Some(caster.0 as PlrId),
                    skill: DEFAULT_CORE_COUNTER_SKILL_EXPORT.to_owned(),
                    level,
                    candidates: Vec::new(),
                    unavoidable: false,
                    intercept: false,
                    batch_id: self.control.damage_batch().map(|batch| batch.id),
                    phase: None,
                };
                self.control.set_pending_passive(request);
                self.control.set_pending_updates(updates);
                std::panic::panic_any(PassivePause);
            };

            let counter = &mut self
                .entities
                .get_mut(target)
                .unwrap_or_else(|| panic!("runtime counter owner disappeared: {}", target.0))
                .runtime
                .counter;
            counter.last_updates_id = Some(updates.id);
            counter.pending = decision.activate && decision.success;
            counter.magic_cost = counter.pending.then_some(magic_cost).flatten();
            counter.last_target = counter.pending.then_some(caster);
            if counter.pending {
                updates.on_update_end.push(target.0 as usize);
            }
            return;
        }

        let counter = &mut self
            .entities
            .get_mut(target)
            .unwrap_or_else(|| panic!("runtime counter owner disappeared: {}", target.0))
            .runtime
            .counter;
        counter.last_updates_id = Some(updates.id);
        if self.rng.r255() < level {
            counter.last_target = Some(caster);
            counter.pending = true;
            updates.on_update_end.push(target.0 as usize);
        } else {
            counter.pending = false;
            counter.last_target = None;
        }
    }

    /// 0.5.5 `SklDeathNote.aD`：被命中后按闪避判定把攻击者写进死亡笔记。
    pub fn run_plain_weapon_death_note_post_damage(&mut self, owner: EntityIdx, damage: i32, caster: EntityIdx) {
        if damage <= 0 || caster == owner {
            return;
        }
        let accuracy = {
            let caster_entity = self
                .entities
                .get(caster)
                .unwrap_or_else(|| panic!("unknown runtime death note caster: {}", caster.0));
            caster_entity.runtime.wisdom + caster_entity.runtime.resistance
        };
        let dodge_value = {
            let owner_entity = self
                .entities
                .get(owner)
                .unwrap_or_else(|| panic!("unknown runtime death note owner: {}", owner.0));
            owner_entity.runtime.wisdom + owner_entity.runtime.magic
        };
        if PlayerRuntime::dodge(accuracy, dodge_value, &mut self.rng) {
            self.entities
                .get_mut(owner)
                .unwrap_or_else(|| panic!("runtime death note owner disappeared: {}", owner.0))
                .runtime
                .death_note_mark = Some(caster);
        }
    }

    /// 0.5.5 `SklCounter.hc.aD`：玄月奖杯只登记本批次的攻击者，不掷骰。
    pub fn run_plain_weapon_xuan_yue_post_damage_into(&mut self, owner: EntityIdx, caster: EntityIdx, updates: &mut RunUpdates) {
        let owner_ally_team = self.plain_effective_team(owner);
        let caster_team = self
            .entities
            .get(caster)
            .unwrap_or_else(|| panic!("unknown runtime xuan yue caster: {}", caster.0))
            .runtime
            .team;
        if owner_ally_team == caster_team {
            return;
        }
        let counter = &mut self
            .entities
            .get_mut(owner)
            .unwrap_or_else(|| panic!("runtime xuan yue owner disappeared: {}", owner.0))
            .runtime
            .counter_xuan_yue;
        if counter.last_updates_id == Some(updates.id) {
            // 同一批次内后来的攻击者会覆盖待执行的反击目标。
            if counter.pending && counter.last_target != Some(caster) {
                counter.last_target = Some(caster);
            }
            return;
        }
        counter.last_updates_id = Some(updates.id);
        counter.last_target = Some(caster);
        counter.pending = true;
        updates.on_update_end.push(owner.0 as usize);
    }

    /// 排空 update-end 队列并执行待发反击，最多迭代 64 轮。
    pub fn drain_plain_update_end_into(&mut self, updates: &mut RunUpdates) {
        let mut guard = 0usize;
        while guard < 64 && !updates.on_update_end.is_empty() {
            let pending = std::mem::take(&mut updates.on_update_end);
            for actor in pending {
                let Ok(actor) = u32::try_from(actor) else {
                    continue;
                };
                self.run_plain_counter_update_end_into(EntityIdx(actor), updates);
            }
            guard += 1;
        }
    }

    /// 执行一个实体的待发反击：先普通反击，再结算玄月反击。
    pub fn run_plain_counter_update_end_into(&mut self, owner: EntityIdx, updates: &mut RunUpdates) {
        for _level in self.plain_update_end_counter_levels(owner, DEFAULT_CORE_COUNTER_SKILL_EXPORT) {
            self.run_plain_update_end_counter_attack_into(owner, PlainUpdateEndCounter::Counter, updates);
        }
        // 普通反击可能间接登记玄月，因此在它结算后重新读取；没有本批次待发反击时无需扫技能表。
        let xuan_yue_pending = self.entities.get(owner).is_some_and(|entity| {
            let counter = &entity.runtime.counter_xuan_yue;
            counter.pending && counter.last_updates_id == Some(updates.id)
        });
        if xuan_yue_pending {
            for _level in self.plain_update_end_counter_levels(owner, DEFAULT_CORE_WEAPON_XUAN_YUE_COUNTER_SKILL_EXPORT) {
                self.run_plain_update_end_counter_attack_into(owner, PlainUpdateEndCounter::XuanYue, updates);
            }
        }
    }

    /// 收集实体模板中指定导出名反击技能在各固定槽位的等级；每一级对应一次待发反击结算。
    fn plain_update_end_counter_levels(&self, owner: EntityIdx, export_name: &str) -> Vec<u32> {
        self.entities
            .get(owner)
            .map(|entity| {
                entity
                    .template
                    .skills
                    .skills()
                    .iter()
                    .copied()
                    .enumerate()
                    .filter_map(|(fixed_lane, skill_id)| {
                        (self.registry.skill(skill_id)?.export_name == export_name)
                            .then(|| entity.template.skills.level_at(fixed_lane))
                            .flatten()
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
    }

    /// 结算一次 update-end 待发反击：校验 pending 与批次、目标存活、施法者状态与 MP，扣除成本后发起反击攻击。
    fn run_plain_update_end_counter_attack_into(
        &mut self,
        owner: EntityIdx,
        kind: PlainUpdateEndCounter,
        updates: &mut RunUpdates,
    ) {
        let (target, magic_cost) = {
            let Some(owner_entity) = self.entities.get_mut(owner) else {
                return;
            };
            let counter = match kind {
                PlainUpdateEndCounter::Counter => &mut owner_entity.runtime.counter,
                PlainUpdateEndCounter::XuanYue => &mut owner_entity.runtime.counter_xuan_yue,
            };
            if !counter.pending || counter.last_updates_id != Some(updates.id) {
                return;
            }
            counter.pending = false;
            counter.last_updates_id = None;
            (counter.last_target.take(), counter.magic_cost.take())
        };
        let Some(target) = target else {
            return;
        };
        // legacy 这里只检查反击目标的 alive 标记；冰冻目标仍然可以被反击。
        if !self.entities.get(target).is_some_and(|entity| entity.runtime.alive) {
            return;
        }
        if !self.entities.get(owner).is_some_and(EntityRecord::is_active) {
            return;
        }

        #[cfg(feature = "cards")]
        let _ability = self.ability_scope(owner, "core.skill.counter");
        if let Some(required) = magic_cost {
            // 保留原支付点的随机步进，但实际扣除已向玩家展示的决策成本。
            let _ = self.rng.r3x3();
            let actor = self.entities.get_mut(owner).unwrap();
            if actor.runtime.magic_point < required as i32 {
                return;
            }
            actor.runtime.magic_point -= required as i32;
        } else if !self.entity_mp_ready(owner) {
            return;
        }
        let atp = self
            .entities
            .get(owner)
            .unwrap_or_else(|| panic!("runtime counter owner disappeared: {}", owner.0))
            .runtime
            .get_at(false, &mut self.rng);
        updates.add_newline();
        updates.add(crate::runtime::update::RunUpdate::new(
            "[0]发起[反击][s_counter]",
            owner.0 as usize,
            target.0 as usize,
            1,
        ));
        self.drain_plain_attack_with_atp_into(owner, target, false, atp, updates);
    }

    /// 垂死抗争被动：低体力时按等级概率激活，全属性上升。
    pub fn run_plain_upgrade_post_damage_into(
        &mut self,
        target: EntityIdx,
        level: u32,
        _damage: i32,
        _caster: EntityIdx,
        updates: &mut RunUpdates,
    ) {
        let (already_active, alive, hp) = self
            .entities
            .get(target)
            .map(|entity| (entity.runtime.upgrade_active, entity.runtime.alive, entity.runtime.hp))
            .unwrap_or_else(|| panic!("unknown runtime upgrade target: {}", target.0));
        if level == 0 || already_active || !alive || hp <= 0 {
            return;
        }
        let min_hp = 16 + level.saturating_sub(63) as i32;
        if hp >= min_hp + self.rng.r63() as i32 {
            return;
        }
        if !crate::runtime::control::roll_scaled_skill(&mut self.rng, level, 64, self.control.skill_multiplier()) {
            return;
        }

        updates.add_newline();
        updates.add(crate::runtime::update::RunUpdate::new(
            "[0]做出[垂死]抗争",
            target.0 as usize,
            target.0 as usize,
            60,
        ));
        updates.add(crate::runtime::update::RunUpdate::new(
            "[0]所有属性上升",
            target.0 as usize,
            target.0 as usize,
            0,
        ));
        let target = self
            .entities
            .get_mut(target)
            .unwrap_or_else(|| panic!("runtime upgrade target disappeared: {}", target.0));
        assert!(target.activate_upgrade_runtime(), "runtime upgrade activated twice");
    }

    /// 隐匿被动：受伤后按等级概率进入隐匿，降低吸引力。
    pub fn run_plain_hide_post_damage_into(
        &mut self,
        target: EntityIdx,
        level: u32,
        _damage: i32,
        caster: EntityIdx,
        updates: &mut RunUpdates,
    ) {
        #[cfg(not(feature = "no_debug"))]
        let probe_hide = crate::debug::probe_hide().is_some();
        let (already_active, owner_active) = self
            .entities
            .get(target)
            .map(|entity| (entity.runtime.hide.is_some(), entity.is_active()))
            .unwrap_or_else(|| panic!("unknown runtime hide target: {}", target.0));
        if level == 0 || already_active || !owner_active {
            #[cfg(not(feature = "no_debug"))]
            if probe_hide {
                eprintln!(
                    "[hide_probe:runtime:skip] target={} level={} already_active={} owner_active={} rc4=({}, {})",
                    target.0, level, already_active, owner_active, self.rng.i, self.rng.j,
                );
            }
            return;
        }
        let effective_team = self.plain_effective_team(target);
        let alive_allies = self.world.team_alive(effective_team).map_or(0, |team| {
            team.iter()
                .filter(|ally| self.entities.get(**ally).is_some_and(|entity| entity.runtime.alive))
                .count()
        });
        if alive_allies <= 1 {
            #[cfg(not(feature = "no_debug"))]
            if probe_hide {
                eprintln!(
                    "[hide_probe:runtime:alone] target={} team={} level={} alive_allies={} rc4=({}, {})",
                    target.0, effective_team, level, alive_allies, self.rng.i, self.rng.j,
                );
            }
            return;
        }
        if self.control.passive_decision_mode() {
            let Some(decision) = self.control.next_passive_decision() else {
                let request = PassiveRequest {
                    initiator: Some(caster.0 as PlrId),
                    mp_costs: self.passive_mp_costs(target, DEFAULT_CORE_HIDE_SKILL_EXPORT, false),
                    actor: target.0 as PlrId,
                    target: Some(caster.0 as PlrId),
                    skill: DEFAULT_CORE_HIDE_SKILL_EXPORT.to_owned(),
                    level,
                    candidates: Vec::new(),
                    unavoidable: false,
                    intercept: false,
                    batch_id: self.control.damage_batch().map(|batch| batch.id),
                    phase: None,
                };
                self.control.set_pending_passive(request);
                self.control.set_pending_updates(updates);
                std::panic::panic_any(PassivePause);
            };
            if !decision.activate || !decision.success {
                return;
            }
        } else {
            #[cfg(not(feature = "no_debug"))]
            let rng_before = (self.rng.i, self.rng.j);
            let roll = self.rng.r63();
            #[cfg(not(feature = "no_debug"))]
            if probe_hide {
                eprintln!(
                    "[hide_probe:runtime:roll] target={} team={} level={} alive_allies={} roll={} rc4=({}, {}) -> ({}, {})",
                    target.0, effective_team, level, alive_allies, roll, rng_before.0, rng_before.1, self.rng.i, self.rng.j,
                );
            }
            if roll >= level {
                return;
            }
        }

        let target_entity = self
            .entities
            .get_mut(target)
            .unwrap_or_else(|| panic!("runtime hide target disappeared: {}", target.0));
        target_entity.runtime.hide = Some(HideRuntime {
            level,
            attract_bits: target_entity.runtime.attract_bits,
            agility: target_entity.runtime.agility,
            defense: target_entity.runtime.defense,
            resistance: target_entity.runtime.resistance,
        });
        // legacy 激活隐匿后会调用 update_states，因此必须连同疾走等状态一起重算，而不是只局部改隐匿属性。
        target_entity.refresh_runtime_stats_from_template();
        updates.add(crate::runtime::update::RunUpdate::new(
            "[0]发动[隐匿]",
            target.0 as usize,
            target.0 as usize,
            10,
        ));
    }
}
