use super::super::*;

impl CombatRuntime {
    pub fn plain_summon_probability_allowed(&self, actor: EntityIdx, smart: bool) -> bool {
        let owner = self
            .entities
            .get(actor)
            .unwrap_or_else(|| panic!("unknown runtime summon owner: {}", actor.0));
        if smart && owner.runtime.hp < 80 {
            return false;
        }
        let remembered_slot = self.plain_summon_entity_slot();
        match owner.slots.get(remembered_slot) {
            Some(SlotValue::U64(raw)) => {
                let summoned = EntityIdx((*raw).try_into().expect("runtime remembered summon index overflow"));
                !self
                    .entities
                    .get(summoned)
                    .unwrap_or_else(|| panic!("runtime remembered summon disappeared: {}", summoned.0))
                    .runtime
                    .alive
            }
            Some(_) => panic!("runtime core summoned entity slot has invalid value"),
            None => true,
        }
    }

    pub fn drain_plain_summon_skill_into(&mut self, actor: EntityIdx, updates: &mut RunUpdates) {
        updates.add(crate::runtime::update::RunUpdate::new(
            "[0]使用[血祭]",
            actor.0 as usize,
            actor.0 as usize,
            60,
        ));
        let charge_active = self
            .entities
            .get(actor)
            .unwrap_or_else(|| panic!("unknown runtime summon owner: {}", actor.0))
            .runtime
            .at_boost_millionths
            >= 3_000_000;
        let random_move_points = self.rng.r255() as i32 * 4;
        let move_points = if charge_active { 2048 } else { random_move_points };
        let blueprint = self.plain_summon_blueprint(actor);
        let remembered_slot = self.plain_summon_entity_slot();
        let remembered = match self.entities.get(actor).unwrap().slots.get(remembered_slot) {
            Some(SlotValue::U64(raw)) => Some(EntityIdx((*raw).try_into().expect("runtime remembered summon index overflow"))),
            Some(_) => panic!("runtime core summoned entity slot has invalid value"),
            None => None,
        };

        if let Some(summoned) = remembered {
            if self
                .entities
                .get(summoned)
                .unwrap_or_else(|| panic!("runtime remembered summon disappeared: {}", summoned.0))
                .runtime
                .alive
            {
                return;
            }
            self.reset_plain_summon(actor, summoned, blueprint, move_points, !charge_active);
            updates.add(RuntimeFrame::replay_update(
                actor.0 as usize,
                summoned.0 as usize,
                "召唤出[1]",
                0,
            ));
            return;
        }

        let mut template = blueprint;
        let summoned = self.entities.next_spawn_idx(&template);
        template.name = self.allocate_plain_minion_name(actor);
        template.team = self.entities.get(actor).unwrap().runtime.team;
        template.move_state.speed_points = move_points;
        self.set_plain_summon_share_level(&mut template.skills, !charge_active);
        self.effects.push(QueuedEffect::SpawnWithMessage {
            caster: actor,
            template: Box::new(template),
            message: std::borrow::Cow::Borrowed("召唤出[1]"),
        });
        self.drain_effects_into(updates);
        assert!(
            self.entities.get(summoned).is_some(),
            "runtime summon spawn did not create expected entity {}",
            summoned.0
        );
        self.entities
            .get_mut(actor)
            .expect("runtime summon owner disappeared after spawn")
            .slots
            .set(remembered_slot, SlotValue::U64(u64::from(summoned.0)))
            .expect("runtime core summoned entity slot must exist");
    }

    pub fn drain_plain_summon_explode_into(&mut self, actor: EntityIdx, target: EntityIdx, updates: &mut RunUpdates) {
        self.effects.push(QueuedEffect::SummonExplode {
            caster: actor,
            target,
            fire_state_key: PLAIN_FIRE_STATE_KEY,
        });
        self.drain_effects_into(updates);
    }

    pub fn drain_plain_summon_share_damage_into(
        &mut self,
        summoned: EntityIdx,
        level: u32,
        damage: i32,
        caster: EntityIdx,
        updates: &mut RunUpdates,
    ) {
        self.drain_plain_summon_share_damage_with_trap_into(summoned, level, damage, caster, true, updates);
    }

    pub fn drain_plain_summon_share_damage_with_trap_into(
        &mut self,
        summoned: EntityIdx,
        level: u32,
        damage: i32,
        caster: EntityIdx,
        triggers_trap: bool,
        updates: &mut RunUpdates,
    ) {
        if level == 0 {
            return;
        }
        let owner = self
            .entities
            .get(summoned)
            .unwrap_or_else(|| panic!("unknown runtime summon share source: {}", summoned.0))
            .runtime
            .owner;
        if owner == summoned || self.entities.get(owner).is_none() {
            return;
        }
        let shared_damage = damage / 2;
        let (killed, trap_amount) = {
            let owner_entity = self
                .entities
                .get_mut(owner)
                .unwrap_or_else(|| panic!("runtime summon share owner disappeared: {}", owner.0));
            // 饥饿退场的一拳不在名单里，但对象仍存活，血祭分摊仍可真正击倒他。
            let object_alive = owner_entity.runtime.alive
                || (owner_entity.runtime.hp > 0 && owner_entity.states.entry(PLAIN_SAITAMA_BOSS_STATE_KEY).is_some());
            let trap_amount = if triggers_trap {
                Self::trap_hit_amount(caster, owner, owner_entity, shared_damage)
            } else {
                0
            };
            owner_entity.runtime.hp = (owner_entity.runtime.hp - shared_damage).max(0);
            (owner_entity.runtime.hp == 0 && object_alive, trap_amount)
        };
        updates.add(RuntimeFrame::legacy_damage_update(
            caster.0 as usize,
            owner.0 as usize,
            shared_damage,
        ));
        self.drain_plain_post_damage_skill_chain_with_share_into(owner, shared_damage, caster, triggers_trap, updates);
        self.settle_trap_after_hit_into(caster, owner, trap_amount, killed, updates);
        if !killed {
            return;
        }
        self.emit_plain_lethal_replay_into(caster, owner, updates);
        self.drain_die_hooks_into(owner, updates);
        let (hp, team) = self
            .entities
            .get(owner)
            .map(|entity| (entity.runtime.hp, entity.runtime.team))
            .unwrap_or_else(|| panic!("runtime summon share owner disappeared after die hooks: {}", owner.0));
        if hp > 0 {
            self.resolve_lethal_trap_into(owner, updates);
            return;
        }
        let dead_owner = &mut self.entities.get_mut(owner).unwrap().runtime;
        dead_owner.alive = false;
        dead_owner.trap_durability = 0;
        dead_owner.wither_actions = 0;
        if let Some(entity) = self.entities.get_mut(summoned)
            && entity.runtime.alive
            && entity.runtime.hp > 0
        {
            entity.runtime.hp = 0;
        }
        self.cleanup_linked_share_minions_for_owner_except(owner, Some(summoned), updates);
        self.world.mark_dead(owner, team);
        if self.should_run_kill_hooks(caster, owner) {
            self.drain_kill_hooks_into(caster, owner, updates);
        }
        if self
            .entities
            .get(summoned)
            .is_some_and(|entity| entity.runtime.alive && entity.runtime.hp == 0)
        {
            // 当前使魔由外层伤害处理完成退场，终局需要等它一起判定。
            for hit in updates.lethal_traps.iter_mut().filter(|hit| hit.wait_for_death == owner) {
                hit.wait_for_death = summoned;
            }
        } else {
            self.resolve_lethal_trap_into(owner, updates);
        }
    }

    /// 取出召唤蓝图模板：确保最小代蓝图存在；开启继承时把 owner 的防御/抗性同步到蓝图并重算派生属性。
    fn plain_summon_blueprint(&mut self, actor: EntityIdx) -> PlayerTemplate {
        self.ensure_plain_minion_blueprint(actor, crate::namerena::MinionKind::Summon);
        let slot = self
            .registry
            .entity_slot_id_by_export_name(DEFAULT_CORE_SUMMON_BLUEPRINT_ENTITY_EXPORT)
            .expect("default runtime profile must reserve core summon blueprint slot");
        let owner = self
            .entities
            .get(actor)
            .unwrap_or_else(|| panic!("unknown runtime summon owner: {}", actor.0));
        let mut template = match owner.slots.get(slot) {
            Some(SlotValue::PlayerTemplate(template)) => template.as_ref().clone(),
            Some(_) => panic!("runtime core summon blueprint slot has invalid value"),
            None => panic!("runtime summon owner {} is missing core summon blueprint", actor.0),
        };
        if template.inherit_owner_def_res
            && let (Some(owner_build), Some(summon_build)) = (owner.template.clone_build.as_ref(), template.clone_build.as_mut())
        {
            summon_build.refresh_summon_owner_attrs(owner_build);
            let stats = summon_build.derive_stats();
            template.apply_derived_stats(stats);
            template.magic_point = (template.wisdom >> 1).max(0);
        }
        template
    }

    /// 解析默认召唤物实体槽的 ID。
    fn plain_summon_entity_slot(&self) -> EntitySlotId {
        self.registry
            .entity_slot_id_by_export_name(DEFAULT_CORE_SUMMON_ENTITY_EXPORT)
            .expect("default runtime profile must reserve core summoned entity slot")
    }

    /// 按开关设置召唤蓝图中分摊伤害固定 lane 的等级（开为 1、关为 0）。
    fn set_plain_summon_share_level(&self, skills: &mut SkillLoadout, enabled: bool) {
        let lane = (0..skills.len())
            .find(|lane| skills.fixed_lane_key_at(*lane) == Some(crate::namerena::SUMMON_SHARE_DAMAGE_SKILL_KEY));
        let Some(lane) = lane else {
            panic!("runtime summon blueprint is missing share-damage fixed lane");
        };
        assert!(
            skills.set_level_at(lane, u32::from(enabled)),
            "runtime summon share-damage fixed lane disappeared"
        );
    }

    /// 用新蓝图复位已记住的召唤物：沿用既有身份与 root owner，按复用开关继承技能/属性，重设伤害分享等级并重建运行态。
    fn reset_plain_summon(
        &mut self,
        actor: EntityIdx,
        summoned: EntityIdx,
        mut template: PlayerTemplate,
        move_points: i32,
        share_damage: bool,
    ) {
        let reuse_skills_on_recast = template.reuse_skills_on_recast;
        let reuse_stats_on_recast = template.reuse_stats_on_recast;
        let (id, name, id_key_name, clan_name, display_name, root_owner, recast_skills, recast_stats) = {
            let existing = self
                .entities
                .get(summoned)
                .unwrap_or_else(|| panic!("runtime remembered summon disappeared: {}", summoned.0));
            (
                existing.template.id,
                existing.template.name.clone(),
                existing.template.id_key_name.clone(),
                existing.template.clan_name.clone(),
                existing.template.display_name.clone(),
                existing.runtime.root_owner,
                reuse_skills_on_recast.then(|| existing.template.skills.clone()),
                reuse_stats_on_recast.then(|| existing.template.clone()),
            )
        };
        template.id = id;
        template.name = name;
        template.id_key_name = id_key_name;
        template.clan_name = clan_name;
        template.display_name = display_name;
        template.team = self.entities.get(actor).unwrap().runtime.team;
        template.move_state.speed_points = move_points;
        if let Some(recast_stats) = recast_stats {
            // legacy 在无属性 overlay 时复用死亡使魔对象；清空状态后重新 update_states，
            // 不会从已经发生分身衰减的 owner 再复制一次防御与抗性。
            template.reuse_summon_stats_from(&recast_stats);
        }
        if let Some(mut skills) = recast_skills {
            self.set_plain_summon_share_level(&mut skills, share_damage);
            skills.boost_last_active_except_key(crate::namerena::SUMMON_SHARE_DAMAGE_SKILL_KEY);
            template.skills = skills;
        } else {
            self.set_plain_summon_share_level(&mut template.skills, share_damage);
        }
        let runtime = PlayerRuntime::from_template(&template, &self.registry, actor, root_owner);
        *self
            .entities
            .get_mut(summoned)
            .unwrap_or_else(|| panic!("runtime remembered summon disappeared: {}", summoned.0)) = EntityRecord {
            template,
            runtime,
            states: StateStore::default(),
            slots: EntitySlotStorage::from_registry(&self.registry),
        };
        let team = self.entities.get(summoned).unwrap().runtime.team;
        self.world.revive_round_actor(summoned);
        self.world.revive_alive(summoned, team);
    }

    /// 为使魔分配唯一名字：以根实体名为基础，追加实体槽中的自增计数。
    pub fn allocate_plain_minion_name(&mut self, actor: EntityIdx) -> String {
        let root = self.plain_minion_name_root(actor);
        let counter_slot = self
            .registry
            .entity_slot_id_by_export_name(DEFAULT_CORE_MINION_COUNTER_ENTITY_EXPORT)
            .expect("default runtime profile must register core minion counter slot");
        let root_entity = self
            .entities
            .get(root)
            .unwrap_or_else(|| panic!("unknown runtime minion name root: {}", root.0));
        let root_name = root_entity.template.name.clone();
        let next = match root_entity.slots.get(counter_slot) {
            Some(SlotValue::U64(next)) => *next,
            Some(_) => panic!("runtime core minion counter slot has invalid value"),
            None => 0,
        };
        self.entities
            .get_mut(root)
            .expect("runtime minion name root disappeared")
            .slots
            .set(counter_slot, SlotValue::U64(next + 1))
            .expect("runtime core minion counter slot must exist");
        format!("{root_name}?{next}")
    }

    /// 沿 owner 链找到最小代名字的根实体：首个战斗使魔或链尾自身。
    fn plain_minion_name_root(&self, start: EntityIdx) -> EntityIdx {
        let mut current = start;
        loop {
            let entity = self
                .entities
                .get(current)
                .unwrap_or_else(|| panic!("unknown runtime minion name owner: {}", current.0));
            if entity.runtime.is_combat_minion() {
                return current;
            }
            if entity.runtime.owner == current {
                return current;
            }
            current = entity.runtime.owner;
        }
    }
}
