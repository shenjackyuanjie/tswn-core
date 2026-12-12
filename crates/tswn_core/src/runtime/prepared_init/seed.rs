use super::*;
use crate::namerena::MinionKind;
use crate::runtime::slot::SharedPlayerTemplateSlot;
use std::sync::Arc;

impl PreparedBattleSeed {
    /// seed 快照中记录的输入分组。
    pub fn input_groups(&self) -> &[Vec<EntityIdx>] { &self.input_groups }

    /// 把本轮已排好的输入分组交给 runner，并接管 runner 上一轮的向量作为下次复用缓冲。
    pub fn swap_input_groups(&mut self, target: &mut Vec<Vec<EntityIdx>>) { std::mem::swap(target, &mut self.input_groups); }

    pub fn into_init(self, players: Vec<Option<PreparedPlayerInit>>) -> PreparedBattleInit {
        self.into_init_with_score_buffers(players, None)
    }

    pub fn into_init_with_score_buffers(
        self,
        mut players: Vec<Option<PreparedPlayerInit>>,
        score_buffers: Option<ScoreRosterBuffers>,
    ) -> PreparedBattleInit {
        for (index, player) in players.iter_mut().enumerate() {
            let Some(player) = player else {
                continue;
            };
            PreparedBattleInit::set_prepared_team(player, self.teams[index]);
            player.template.move_state.speed_points = self.speed_points[index];
        }
        PreparedBattleInit {
            players,
            input_groups: self.input_groups,
            round_order: self.round_order,
            team_roster: self.team_roster,
            team_alive: self.team_alive,
            flat_alive: self.flat_alive,
            rng: self.rng,
            teams: self.teams,
            speed_points: self.speed_points,
            sort_ints: self.sort_ints,
            battle_groups: self.battle_groups,
            rc4_key: self.rc4_key,
            score_buffers,
        }
    }

    pub fn apply_entity_seed_values(
        teams: &[usize],
        speed_points: &[i32],
        runtime: &mut CombatRuntime,
    ) -> Result<(), RuntimeBattleInitError> {
        if teams.len() != runtime.entities.len() {
            return Err(RuntimeBattleInitError::EntityCountMismatch {
                prepared: teams.len(),
                runtime: runtime.entities.len(),
            });
        }

        let blueprint_slots = runtime.registry.seed_blueprint_slots();
        let boss_kind = runtime.registry.player_kind_id_by_export_name(DEFAULT_CORE_BOSS_KIND_EXPORT);
        let boost_kind = runtime.registry.player_kind_id_by_export_name(DEFAULT_CORE_BOOST_KIND_EXPORT);
        for (index, (&team, &speed_points)) in teams.iter().zip(speed_points).enumerate() {
            let entity_idx = PreparedBattleInit::entity_idx(index);
            let entity = runtime
                .entities
                .get_mut(entity_idx)
                .unwrap_or_else(|| panic!("runtime entity disappeared during seed reset: {}", entity_idx.0));
            entity.template.team = team;
            entity.runtime.team = team;
            let kind = entity.template.kind;
            if kind != PlayerTemplate::DEFAULT_KIND && Some(kind) != boss_kind && Some(kind) != boost_kind {
                continue;
            }
            entity.template.move_state.speed_points = speed_points;
            entity.runtime.move_state.speed_points = speed_points;
            for slot in blueprint_slots.into_iter().flatten() {
                entity.slots.update_player_template_team(slot, team);
            }
        }

        Ok(())
    }

    /// 把 seed 的各队编号与行动点写回已复位的 runtime 实体。
    fn apply_entities(&self, runtime: &mut CombatRuntime) -> Result<(), RuntimeBattleInitError> {
        Self::apply_entity_seed_values(&self.teams, &self.speed_points, runtime)
    }

    /// 把 seed 状态应用到已复位的 Runtime，并重置行动模式。
    pub fn apply(self, runtime: &mut CombatRuntime) -> Result<(), RuntimeBattleInitError> {
        self.apply_entities(runtime)?;

        runtime.world.sync_initial_views(
            &runtime.entities,
            self.round_order,
            self.team_roster,
            self.team_alive,
            self.flat_alive,
        );
        runtime.rng = self.rng;
        runtime.scheduler.reset_action_mode_from_entities(&runtime.entities);
        Ok(())
    }

    /// 将 seed 状态应用到已复位的 runtime，同时保留本对象和 world 内部向量的容量。
    pub fn apply_reusing(&self, runtime: &mut CombatRuntime) -> Result<(), RuntimeBattleInitError> {
        self.apply_entities(runtime)?;
        runtime.world.sync_initial_views_reusing(
            &runtime.entities,
            &self.round_order,
            &self.team_roster,
            &self.team_alive,
            &self.flat_alive,
        );
        runtime.rng.clone_from(&self.rng);
        runtime.scheduler.reset_action_mode_from_entities(&runtime.entities);
        Ok(())
    }

    /// 为已复位的批量 runner 交换场前视图；旧视图由下一局 seed 重新填写。
    pub fn apply_swapping_views(&mut self, runtime: &mut CombatRuntime) -> Result<(), RuntimeBattleInitError> {
        self.apply_entities(runtime)?;
        runtime.world.swap_initial_views(
            &runtime.entities,
            &mut self.round_order,
            &mut self.team_roster,
            &mut self.team_alive,
            &mut self.flat_alive,
        );
        runtime.rng.clone_from(&self.rng);
        Ok(())
    }
}

/// 与注册表 seed_blueprint_slots 的顺序一致。
const BLUEPRINT_KINDS: [MinionKind; 3] = [MinionKind::Shadow, MinionKind::Summon, MinionKind::Zombie];

fn blueprint_export(kind: MinionKind) -> &'static str {
    match kind {
        MinionKind::Shadow => DEFAULT_CORE_SHADOW_BLUEPRINT_ENTITY_EXPORT,
        MinionKind::Summon => DEFAULT_CORE_SUMMON_BLUEPRINT_ENTITY_EXPORT,
        MinionKind::Zombie => DEFAULT_CORE_ZOMBIE_BLUEPRINT_ENTITY_EXPORT,
    }
}

/// 只在分身前冻结一次；不能从分身的展示名或本体衰减后的属性重算。
struct MinionBlueprintInputs {
    base_name: String,
    clan_name: String,
    owner_attrs: [u32; 8],
    at_boost: f64,
    team: usize,
    child_name_factor: f64,
    skill_import: BuiltinSkillImportMap,
}

impl MinionBlueprintInputs {
    fn capture(entity: &EntityRecord, build: &CloneBuildData, registry: &ExtensionRegistry) -> Self {
        let template = &entity.template;
        // JS 给召唤物展示名追加 ?N，内部身份却保留 ?shadow / ?summon。
        let base_name = boss_combat_identity_override(&template.id_key_name)
            .unwrap_or(&template.id_key_name)
            .strip_suffix(&format!("@{}", template.clan_name))
            .unwrap_or(&template.name);
        Self {
            base_name: base_name.to_owned(),
            clan_name: template.clan_name.clone(),
            owner_attrs: build.attrs(),
            at_boost: f64::from_bits(template.at_boost_bits),
            team: entity.runtime.team,
            child_name_factor: build.child_name_factor(),
            skill_import: BuiltinSkillImportMap::new_score_minions(registry),
        }
    }

    /// 扩展注册表或缺失注册项按原顺序逐项生成。已有模板可能根本不需要对应类型或技能，
    /// 不能因为要冻结其它槽而提前报错，也不能将原有的导入错误推迟到首次召唤。
    fn freeze_kinds(registry: &ExtensionRegistry) -> Option<[PlayerKindId; 3]> {
        if !registry.installed_extensions().is_empty() {
            return None;
        }
        for name in [
            BuiltinActiveSkill::Fire.export_name(),
            DEFAULT_CORE_SUMMON_EXPLODE_SKILL_EXPORT,
            DEFAULT_CORE_SUMMON_SHARE_DAMAGE_SKILL_EXPORT,
            DEFAULT_CUSTOM_MINION_POSSESS_SKILL_EXPORT,
        ] {
            registry.skill_id_by_export_name(name)?;
        }
        let [shadow, summon, zombie] = BLUEPRINT_KINDS.map(|kind| PreparedBattleInit::plain_minion_kind_id(registry, kind));
        Some([shadow?, summon?, zombie?])
    }

    fn build(&self, kind: MinionKind, player_kind: PlayerKindId) -> PlayerTemplate {
        PreparedBattleInit::build_plain_score_minion_blueprint(
            &self.base_name,
            &self.clan_name,
            self.owner_attrs,
            self.at_boost,
            self.team,
            player_kind,
            &self.skill_import,
            self.child_name_factor,
            kind,
        )
    }
}

impl CombatRuntime {
    /// 已有蓝图（包括上代冻结的槽）直接继承。
    pub fn freeze_blueprints_for_clone(&mut self, actor: EntityIdx) {
        let slots = self.registry.seed_blueprint_slots();
        let owner = self.entities.get_mut(actor).expect("分身本体必须存在");
        let present = slots.map(|slot| slot.and_then(|id| owner.slots.is_player_template(id)));
        if present == [Some(true); 3] {
            return;
        }

        // Rinick 可能要沿 root_owner 取值；无标记的战斗召唤物保留原有探针与生成路径。
        if owner.template.kind == PlayerTemplate::DEFAULT_KIND
            && owner.template.rinick.is_none()
            && let Some(build) = &owner.template.clone_build
            && let Some(lazy) = self.registry.entity_slot_id_by_export_name(DEFAULT_CORE_LAZY_BLUEPRINT_RQ_ENTITY_EXPORT)
            && matches!(owner.slots.get(lazy), Some(SlotValue::U64(_)))
            && slots.iter().all(Option::is_some)
            && !present.contains(&Some(false))
            && let Some(player_kinds) = MinionBlueprintInputs::freeze_kinds(&self.registry)
        {
            let inputs = Arc::new(MinionBlueprintInputs::capture(owner, build, &self.registry));
            for (index, player_kind) in player_kinds.into_iter().enumerate() {
                if present[index].is_none() {
                    let kind = BLUEPRINT_KINDS[index];
                    let source = Arc::clone(&inputs);
                    let template = SharedPlayerTemplateSlot::deferred(move || source.build(kind, player_kind));
                    owner
                        .slots
                        .set_shared_player_template(slots[index].unwrap(), template)
                        .expect("默认蓝图槽必须存在");
                }
            }
        } else {
            for kind in BLUEPRINT_KINDS {
                self.ensure_plain_minion_blueprint(actor, kind);
            }
        }
    }

    /// 为 score 的动态 profile 按需生成一类召唤物蓝图，并写回实体槽供本场复用。
    pub fn ensure_plain_minion_blueprint(&mut self, actor: EntityIdx, kind: MinionKind) -> bool {
        let slot = self
            .registry
            .entity_slot_id_by_export_name(blueprint_export(kind))
            .expect("默认蓝图槽必须存在");
        if matches!(
            self.entities.get(actor).and_then(|e| e.slots.get(slot)),
            Some(SlotValue::PlayerTemplate(_))
        ) {
            return true;
        }
        let Some(template) = self.preview_plain_minion_blueprint(actor, kind) else {
            return false;
        };
        self.entities
            .get_mut(actor)
            .unwrap()
            .slots
            .set(slot, SlotValue::PlayerTemplate(Box::new(template)))
            .expect("默认蓝图槽必须存在");
        true
    }

    /// 纯计算蓝图：可读取现有缓存，但不写槽位、不使用战斗随机数。
    pub fn preview_plain_minion_blueprint(&self, actor: EntityIdx, kind: MinionKind) -> Option<PlayerTemplate> {
        let blueprint_export = blueprint_export(kind);
        let blueprint_slot = self
            .registry
            .entity_slot_id_by_export_name(blueprint_export)
            .unwrap_or_else(|| panic!("default runtime profile must register {blueprint_export}"));
        if let Some(template) = self
            .entities
            .get(actor)
            .and_then(|entity| entity.slots.preview_player_template(blueprint_slot))
        {
            return Some(template);
        }

        if let Some(entity) = self.entities.get(actor)
            && entity.template.rinick.is_some()
            && entity.runtime.root_owner != actor
        {
            return self.preview_plain_minion_blueprint(entity.runtime.root_owner, kind);
        }

        let lazy_slot = self
            .registry
            .entity_slot_id_by_export_name(DEFAULT_CORE_LAZY_BLUEPRINT_RQ_ENTITY_EXPORT)
            .expect("default runtime profile must register core lazy blueprint rq slot");
        let entity = self
            .entities
            .get(actor)
            .unwrap_or_else(|| panic!("runtime lazy blueprint owner disappeared: {}", actor.0));
        match entity.slots.get(lazy_slot) {
            Some(SlotValue::U64(_)) => {}
            Some(_) => panic!("runtime core lazy blueprint rq slot has invalid value"),
            // 分身、幻影等战斗召唤物不会经过 score roster 的初始 profile，
            // 因而没有该标记；但它们也可能带有召唤类技能，需要按自身模板
            // 延迟构造下一层蓝图。
            None if entity.runtime.is_combat_minion() =>
            {
                #[cfg(not(feature = "no_debug"))]
                if crate::debug::probe_minion_blueprint().is_some() {
                    eprintln!(
                        "[probe:minion-blueprint] actor={} kind={kind:?} name={} source=combat-minion",
                        actor.0, entity.template.name
                    );
                }
            }
            None => return None,
        }
        let clone_build = entity
            .template
            .clone_build
            .as_ref()
            .unwrap_or_else(|| panic!("runtime lazy blueprint owner {} is missing clone build data", actor.0));
        let inputs = MinionBlueprintInputs::capture(entity, clone_build, &self.registry);
        let player_kind = PreparedBattleInit::plain_minion_kind_id(&self.registry, kind).unwrap_or_else(|| match kind {
            MinionKind::Shadow => panic!("runtime 数字幻影需要注册 core 幻影类型"),
            MinionKind::Summon => panic!("runtime 数字使魔需要注册 core 使魔类型"),
            MinionKind::Zombie => panic!("runtime 数字丧尸需要注册 core 丧尸类型"),
        });
        Some(inputs.build(kind, player_kind))
    }
}
