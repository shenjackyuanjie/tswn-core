use super::*;

impl PreparedBattleInit {
    /// 把 namerena 原始文本拆成输入分组与 seed 行：空行分队，纯 seed 组并入相邻队伍。
    ///
    /// 只有 `seed:<非空字符串>@!` 形式的行会被视为 seed；其他 `seed:` 开头的行
    /// 留在玩家组中。这里保留全部合法 seed 行，数量校验由构造入口执行。
    pub fn split_namerena_raw(raw_input: String) -> (Vec<Vec<String>>, Vec<String>) {
        let raw_input = raw_input.replace("\r\n", "\n").replace('\r', "\n");
        let mut lines = raw_input.split('\n').map(trim_js_line_end).map(str::to_owned).collect::<Vec<_>>();
        while lines.last().is_some_and(|line| line.is_empty()) {
            lines.pop();
        }

        let seed = lines.iter().filter(|line| is_seed_line(line)).cloned().collect::<Vec<_>>();
        if !lines.iter().any(|line| line.is_empty()) {
            return (lines.into_iter().map(|line| vec![line]).collect(), seed);
        }

        let mut groups = Vec::new();
        let mut current_group = Vec::new();
        for line in lines {
            if line.is_empty() {
                if !current_group.is_empty() {
                    groups.push(std::mem::take(&mut current_group));
                }
            } else {
                current_group.push(line);
            }
        }
        if !current_group.is_empty() {
            groups.push(current_group);
        }

        let is_seed_only = |group: &Vec<String>| !group.is_empty() && group.iter().all(|name| is_seed_line(name));
        let mut index = 0;
        while index < groups.len() {
            if !is_seed_only(&groups[index]) {
                index += 1;
                continue;
            }

            let previous = (0..index).rev().find(|candidate| !is_seed_only(&groups[*candidate]));
            let next = ((index + 1)..groups.len()).find(|candidate| !is_seed_only(&groups[*candidate]));
            let Some(target_index) = previous.or(next) else {
                index += 1;
                continue;
            };

            let seed_group = groups.remove(index);
            if target_index < index {
                groups[target_index].extend(seed_group);
                index = target_index + 1;
            } else {
                let adjusted = target_index - 1;
                let mut merged = seed_group;
                merged.extend(groups[adjusted].clone());
                groups[adjusted] = merged;
                index = adjusted + 1;
            }
        }
        (groups, seed)
    }

    /// 校验显式传入的 seed 行最多一条；多条时返回明确的初始化错误。
    pub fn validate_seed_lines(seed: &[String]) -> Result<(), RuntimeBattleInitError> {
        if seed.len() > 1 {
            return Err(RuntimeBattleInitError::MultipleSeeds { count: seed.len() });
        }
        Ok(())
    }

    /// 与 [`Self::split_namerena_raw`] 相同，但拒绝输入中出现多条合法 seed 行。
    pub fn try_split_namerena_raw(raw_input: String) -> Result<(Vec<Vec<String>>, Vec<String>), RuntimeBattleInitError> {
        let split = Self::split_namerena_raw(raw_input);
        Self::validate_seed_lines(&split.1)?;
        Ok(split)
    }

    /// 用默认 eval_rq 从原始分组构造完整初始状态。
    pub fn from_groups(
        raw_groups: &[Vec<String>],
        seed: &[String],
        registry: &ExtensionRegistry,
    ) -> Result<Self, RuntimeBattleInitError> {
        Self::from_groups_with_eval_rq(raw_groups, seed, crate::namerena::eval_name::DEFAULT_EVAL_RQ, registry)
    }

    /// 按指定 eval_rq 从原始分组构造完整初始状态。
    pub fn from_groups_with_eval_rq(
        raw_groups: &[Vec<String>],
        seed: &[String],
        eval_rq: f64,
        registry: &ExtensionRegistry,
    ) -> Result<Self, RuntimeBattleInitError> {
        Self::validate_seed_lines(seed)?;
        Ok(PreparedBattleRoster::from_groups_with_eval_rq(raw_groups, eval_rq, registry)?.with_seed(seed))
    }

    /// 输入分组对应的实体下标。
    pub fn input_groups(&self) -> &[Vec<EntityIdx>] { &self.input_groups }

    pub fn has_score_reuse_buffers(&self) -> bool { self.score_buffers.is_some() }

    /// 把初始状态应用到 Runtime；实体数与准备值不一致时返回错误。
    pub fn apply(self, runtime: &mut CombatRuntime) -> Result<(), RuntimeBattleInitError> {
        self.apply_and_recover_seed(runtime).map(drop)
    }

    /// 应用本轮初始化并收回 seed 缓冲区，供同一 worker 的下一轮复用。
    pub fn apply_and_recover_seed(
        mut self,
        runtime: &mut CombatRuntime,
    ) -> Result<(PreparedBattleSeed, Option<ScoreRosterBuffers>), RuntimeBattleInitError> {
        if self.players.len() != runtime.entities.len() {
            return Err(RuntimeBattleInitError::EntityCountMismatch {
                prepared: self.players.len(),
                runtime: runtime.entities.len(),
            });
        }

        let shadow_blueprint_slot = runtime
            .registry
            .entity_slot_id_by_export_name(DEFAULT_CORE_SHADOW_BLUEPRINT_ENTITY_EXPORT);
        let summon_blueprint_slot = runtime
            .registry
            .entity_slot_id_by_export_name(DEFAULT_CORE_SUMMON_BLUEPRINT_ENTITY_EXPORT);
        let zombie_blueprint_slot = runtime
            .registry
            .entity_slot_id_by_export_name(DEFAULT_CORE_ZOMBIE_BLUEPRINT_ENTITY_EXPORT);
        let lazy_blueprint_rq_slot = runtime
            .registry
            .entity_slot_id_by_export_name(DEFAULT_CORE_LAZY_BLUEPRINT_RQ_ENTITY_EXPORT);
        let score_profile_reset = self.score_buffers.is_some();
        for (index, prepared) in self.players.iter_mut().enumerate() {
            let Some(prepared) = prepared.take() else {
                continue;
            };
            let entity_idx = Self::entity_idx(index);
            let entity = runtime
                .entities
                .get_mut(entity_idx)
                .unwrap_or_else(|| panic!("runtime entity disappeared during battle init: {}", entity_idx.0));
            if score_profile_reset {
                entity.states.clear_score_profile_for_reuse();
                entity.slots.clear();
            }
            entity.template.team = prepared.template.team;
            entity.runtime.team = prepared.template.team;
            if entity.template.kind != PlayerTemplate::DEFAULT_KIND {
                continue;
            }

            let prepared_template = prepared.template;
            entity.template.name = prepared_template.name;
            entity.template.display_name = prepared_template.display_name;
            entity.template.id_key_name = prepared_template.id_key_name;
            entity.template.clan_name = prepared_template.clan_name;
            entity.template.kind = prepared_template.kind;
            entity.template.max_hp = prepared_template.max_hp;
            entity.template.attack = prepared_template.attack;
            entity.template.magic = prepared_template.magic;
            entity.template.magic_point = prepared_template.magic_point;
            entity.template.wisdom = prepared_template.wisdom;
            entity.template.speed = prepared_template.speed;
            entity.template.defense = prepared_template.defense;
            entity.template.resistance = prepared_template.resistance;
            entity.template.agility = prepared_template.agility;
            entity.template.at_boost_bits = prepared_template.at_boost_bits;
            entity.template.at_boost_millionths = prepared_template.at_boost_millionths;
            entity.template.attr_sum = prepared_template.attr_sum;
            entity.template.atk_sum = prepared_template.atk_sum;
            entity.template.attract_bits = prepared_template.attract_bits;
            entity.template.move_state = prepared_template.move_state;
            entity.template.skills = prepared_template.skills;
            entity.template.skills.prepare_hook_cache(&runtime.registry);
            entity.template.clone_build = prepared_template.clone_build;
            entity.template.covid_mask = prepared_template.covid_mask;
            entity.template.native_boss_skills = prepared_template.native_boss_skills;
            entity.template.rinick = prepared_template.rinick;
            if score_profile_reset {
                entity
                    .runtime
                    .reset_score_profile_from_template(&entity.template, entity_idx, prepared.hp, prepared.alive);
            } else {
                entity.runtime = PlayerRuntime::from_template(&entity.template, &runtime.registry, entity_idx, entity_idx);
                entity.runtime.hp = prepared.hp;
                entity.runtime.alive = prepared.alive;
            }

            // score 的 prototype 带着首轮蓝图；每轮替换 profile 时必须先清掉旧值，
            // 否则延迟构造标记会错误地命中首轮模板。
            if !score_profile_reset {
                for slot in [shadow_blueprint_slot, summon_blueprint_slot, zombie_blueprint_slot]
                    .into_iter()
                    .flatten()
                {
                    entity.slots.remove(slot);
                }
            }
            if let Some(slot) = lazy_blueprint_rq_slot {
                if !score_profile_reset {
                    entity.slots.remove(slot);
                }
                if let Some(rq_bits) = prepared.lazy_blueprint_rq_bits {
                    entity
                        .slots
                        .set(slot, SlotValue::U64(rq_bits))
                        .expect("runtime core lazy blueprint rq slot must exist");
                }
            }

            match prepared.boss_state {
                PreparedBossState::None => {}
                PreparedBossState::Covid => {
                    entity.states.add_entry(StateEntry::covid_boss(PLAIN_COVID_BOSS_STATE_KEY, 40));
                }
                PreparedBossState::Lazy => {
                    entity.states.add_entry(StateEntry::lazy_boss(PLAIN_LAZY_BOSS_STATE_KEY, 1.0));
                }
                PreparedBossState::Saitama => {
                    let state_id = runtime
                        .registry
                        .state_id_by_export_name(DEFAULT_CORE_SAITAMA_BOSS_STATE_EXPORT)
                        .expect("default runtime profile must register saitama boss state");
                    entity.states.add_entry(StateEntry::saitama_boss(
                        PLAIN_SAITAMA_BOSS_STATE_KEY,
                        state_id,
                        SkillPriority(i32::MAX),
                    ));
                }
            }

            if let Some(template) = prepared.shadow_blueprint {
                let slot = shadow_blueprint_slot.expect("runtime shadow skill requires the core shadow blueprint entity slot");
                entity
                    .slots
                    .set(slot, SlotValue::PlayerTemplate(template))
                    .expect("runtime core shadow blueprint slot must exist");
            }
            if let Some(template) = prepared.summon_blueprint {
                let slot = summon_blueprint_slot.expect("runtime summon skill requires the core summon blueprint entity slot");
                entity
                    .slots
                    .set(slot, SlotValue::PlayerTemplate(template))
                    .expect("runtime core summon blueprint slot must exist");
            }
            if let Some(template) = prepared.zombie_blueprint {
                let slot = zombie_blueprint_slot.expect("runtime zombie skill requires the core zombie blueprint entity slot");
                entity
                    .slots
                    .set(slot, SlotValue::PlayerTemplate(template))
                    .expect("runtime core zombie blueprint slot must exist");
            }
        }

        // 固定 target 虽然不需要重写冷模板，但 profile 名变化仍可能改变输入组排序，
        // 因此所有实体的本轮 team 与初始移动点都必须按 seed 结果刷新。
        PreparedBattleSeed::apply_entity_seed_values(&self.teams, &self.speed_points, runtime)?;

        runtime.world.sync_initial_views_reusing(
            &runtime.entities,
            &self.round_order,
            &self.team_roster,
            &self.team_alive,
            &self.flat_alive,
        );
        // 完成 Boss 类型与运行态覆盖后重建科研索引，避免把导入占位模板当作最终身份。
        runtime.squall_bosses.clear();
        runtime.squall_bosses.extend(
            runtime
                .entities
                .iter()
                .filter_map(|(idx, e)| e.runtime.boss.as_ref().is_some_and(|b| b.squall.is_some()).then_some(idx)),
        );
        runtime.has_boss_entities = CombatRuntime::compute_has_boss_entities(&runtime.entities);
        runtime.rng.clone_from(&self.rng);
        runtime.scheduler.reset_action_mode_from_entities(&runtime.entities);
        let seed = PreparedBattleSeed {
            input_groups: self.input_groups,
            round_order: self.round_order,
            team_roster: self.team_roster,
            team_alive: self.team_alive,
            flat_alive: self.flat_alive,
            teams: self.teams,
            speed_points: self.speed_points,
            rng: self.rng,
            sort_ints: self.sort_ints,
            battle_groups: self.battle_groups,
            rc4_key: self.rc4_key,
        };
        let score_buffers = self.score_buffers.map(|mut buffers| {
            buffers.players = self.players;
            buffers
        });
        Ok((seed, score_buffers))
    }

    pub fn set_prepared_team(prepared: &mut PreparedPlayerInit, team: usize) {
        prepared.template.team = team;
        for blueprint in [
            &mut prepared.shadow_blueprint,
            &mut prepared.summon_blueprint,
            &mut prepared.zombie_blueprint,
        ] {
            if let Some(template) = blueprint.as_mut() {
                template.team = team;
            }
        }
    }

    pub fn prepare_namerena_player(
        player: &crate::namerena::PreparedPlayer,
        team: usize,
        registry: &ExtensionRegistry,
        skill_import: &BuiltinSkillImportMap,
        eval_rq: f64,
        lazy_blueprints: bool,
    ) -> PreparedPlayerInit {
        let skills = skill_import.import_namerena(&player.skills);
        let kind = match player.class {
            crate::namerena::PlayerClass::Boss => registry
                .player_kind_id_by_export_name(DEFAULT_CORE_BOSS_KIND_EXPORT)
                .expect("default runtime profile must register core boss kind"),
            crate::namerena::PlayerClass::Boost => registry
                .player_kind_id_by_export_name(DEFAULT_CORE_BOOST_KIND_EXPORT)
                .expect("default runtime profile must register core boost kind"),
            _ => PlayerTemplate::DEFAULT_KIND,
        };
        let child_clone_name_factor = Self::namerena_child_clone_name_factor(player, eval_rq);
        let mut clone_build =
            CloneBuildData::from_legacy(player.attrs, player.weapon_attr_bonus, player.name_factor, &player.status)
                .with_child_name_factor(child_clone_name_factor);
        if let Some(initially_boosted_mask) = player.clone_initially_boosted_mask {
            clone_build = clone_build.with_score_skill_boost_plan(ScoreCloneSkillBoostPlan {
                initially_boosted_mask,
                slot_boosts: player.clone_slot_boosts,
            });
        }
        let flags = registry.player_kind(kind).map_or(PlayerKindFlags::NONE, |entry| entry.flags);
        let mut template = Self::template_from_namerena_player(player, player.id, team, skills.clone(), flags);
        template.kind = kind;
        template.native_boss_skills = player.class == crate::namerena::PlayerClass::Boss
            && player
                .overlay
                .as_ref()
                .is_none_or(|overlay| overlay.skills.is_none() && overlay.effective_skills.is_none());
        template.clone_build = Some(clone_build);
        template.rinick = player.rinick.as_ref().map(|data| {
            Box::new(crate::runtime::RinickTemplateData {
                revive_attrs: data.revive_attrs,
                clone_skills: data.clone_skills.as_ref().map(|skills| skill_import.import_namerena(skills)),
            })
        });

        let shadow_blueprint = (!lazy_blueprints)
            .then(|| registry.skill_id_by_export_name(BuiltinActiveSkill::Shadow.export_name()))
            .flatten()
            .filter(|skill| skills.skills().contains(skill))
            .map(|_| {
                Box::new(Self::template_from_namerena_minion(
                    player.minion_blueprint(crate::namerena::MinionKind::Shadow, eval_rq),
                    team,
                    registry,
                    skill_import,
                    child_clone_name_factor,
                ))
            });
        let summon_blueprint = (!lazy_blueprints)
            .then(|| registry.skill_id_by_export_name(BuiltinActiveSkill::Summon.export_name()))
            .flatten()
            .filter(|skill| skills.skills().contains(skill))
            .map(|_| {
                Box::new(Self::template_from_namerena_minion(
                    player.minion_blueprint(crate::namerena::MinionKind::Summon, eval_rq),
                    team,
                    registry,
                    skill_import,
                    child_clone_name_factor,
                ))
            });
        let zombie_blueprint = (!lazy_blueprints)
            .then(|| registry.skill_id_by_export_name(DEFAULT_CORE_ZOMBIE_SKILL_EXPORT))
            .flatten()
            .filter(|skill| skills.skills().contains(skill))
            .map(|_| {
                Box::new(Self::template_from_namerena_minion(
                    player.minion_blueprint(crate::namerena::MinionKind::Zombie, eval_rq),
                    team,
                    registry,
                    skill_import,
                    child_clone_name_factor,
                ))
            });
        let boss_state = match player.combat_name() {
            "covid" if player.class == crate::namerena::PlayerClass::Boss => PreparedBossState::Covid,
            "lazy" if player.class == crate::namerena::PlayerClass::Boss => PreparedBossState::Lazy,
            "saitama" if player.class == crate::namerena::PlayerClass::Boss => PreparedBossState::Saitama,
            _ => PreparedBossState::None,
        };
        PreparedPlayerInit {
            template,
            hp: player.status.hp,
            alive: player.status.alive(),
            boss_state,
            shadow_blueprint,
            summon_blueprint,
            zombie_blueprint,
            lazy_blueprint_rq_bits: lazy_blueprints.then_some(eval_rq.to_bits()),
        }
    }

    /// 由最小代蓝图构造使魔模板：按种类绑定玩家类型、导入技能，并带上克隆构建与复用开关。
    fn template_from_namerena_minion(
        blueprint: crate::namerena::PreparedMinionBlueprint,
        team: usize,
        registry: &ExtensionRegistry,
        skill_import: &BuiltinSkillImportMap,
        child_clone_name_factor: f64,
    ) -> PlayerTemplate {
        let skills = skill_import.import_namerena(&blueprint.player.skills);
        let kind = match blueprint.kind {
            crate::namerena::MinionKind::Shadow => registry
                .player_kind_id_by_export_name(DEFAULT_CORE_SHADOW_KIND_EXPORT)
                .expect("runtime registry importing shadow must register core shadow kind"),
            crate::namerena::MinionKind::Summon => registry
                .player_kind_id_by_export_name(DEFAULT_CORE_SUMMON_KIND_EXPORT)
                .expect("runtime registry importing summon must register core summon kind"),
            crate::namerena::MinionKind::Zombie => registry
                .player_kind_id_by_export_name(DEFAULT_CORE_ZOMBIE_KIND_EXPORT)
                .expect("runtime registry importing zombie must register core zombie kind"),
        };
        let mut template = Self::template_from_namerena_player(&blueprint.player, 0, team, skills, PlayerKindFlags::NONE);
        template.kind = kind;
        template.reserved_player_ids_before_spawn = blueprint
            .reserved_player_ids_before_spawn
            .try_into()
            .expect("runtime minion reserved player id count overflow");
        template.clone_build = Some(
            CloneBuildData::from_legacy(
                blueprint.player.attrs,
                blueprint.player.weapon_attr_bonus,
                blueprint.player.name_factor,
                &blueprint.player.status,
            )
            .with_child_name_factor(child_clone_name_factor),
        );
        template.reuse_skills_on_recast = blueprint.reuse_skills_on_recast;
        template.reuse_stats_on_recast = blueprint.reuse_stats_on_recast;
        template.inherit_owner_def_res = blueprint.inherit_owner_def_res;
        template
    }

    /// 计算子分身名字系数：战斗名与队伍名的评估值取较大者，队伍值先减 6。
    fn namerena_child_clone_name_factor(player: &crate::namerena::PreparedPlayer, eval_rq: f64) -> f64 {
        let factor_name = crate::namerena::eval_name::eval_str_common_with_rq(player.combat_name(), true, eval_rq);
        let factor_team = crate::namerena::eval_name::eval_str_common_with_rq(&player.clan_name, true, eval_rq);
        factor_name.max(factor_team - 6.0)
    }

    /// 由准备玩家构造基础模板：身份名、八围、行动点、技能与永久蓄力等逐项落地。
    fn template_from_namerena_player(
        player: &crate::namerena::PreparedPlayer,
        id: PlrId,
        team: usize,
        skills: SkillLoadout,
        flags: PlayerKindFlags,
    ) -> PlayerTemplate {
        let status = &player.status;
        let mut template = PlayerTemplate::from_namerena_base(player, id, team, flags)
            .with_magic_point(status.magic_point)
            .with_wisdom(status.wisdom)
            .with_speed(status.speed)
            .with_def_res(status.defense, status.resistance)
            .with_agility(status.agility)
            .with_at_boost(status.at_boost)
            .with_target_score_stats(status.attr_sum, status.atk_sum, status.attract)
            .with_speed_points(status.move_point)
            .with_skill_loadout(skills)
            .with_permanent_charge(player.permanent_charge);
        template.covid_mask = player.covid_mask;
        template
    }

    /// 生成普通召唤物名字对应的 RC4 状态和 128 项名字底数。
    ///
    /// 召唤物不会继承 `!` / `\x02` profile 的特殊变换，因此这里直接复刻
    /// 名字竞技场的普通召唤物路径，并避免临时 Vec。
    pub fn plain_minion_name_base(team: &str, name: &str) -> ([u8; 128], RC4) {
        let mut rand = crate::namerena::score_profile_team_rng(team);
        rand.update_prefixed(name.as_bytes(), 2);

        let mut name_base = [0u8; 128];
        let mut output = 0usize;
        for &value in &rand.main_val {
            let mapped = ((u32::from(value) * 181) + 160) & 255;
            if (89..217).contains(&mapped) {
                name_base[output] = (mapped & 63) as u8;
                output += 1;
            }
        }
        assert_eq!(output, 128, "召唤物名字底数必须包含 128 项");
        (name_base, rand)
    }

    /// 从普通名字底数推导无武器、无 overlay 的原始八围。
    fn plain_minion_attrs(name_base: &[u8; 128]) -> [u32; 8] {
        let mut sorted_head: [u8; 10] = name_base[..10].try_into().expect("召唤物名字头长度固定");
        sorted_head.sort_unstable();
        let mut attrs = [0u32; 8];
        for (attr, offset) in attrs[..7].iter_mut().zip((10..31).step_by(3)) {
            *attr = u32::from(crate::namerena::median(
                name_base[offset],
                name_base[offset + 1],
                name_base[offset + 2],
            ));
        }
        attrs[7] =
            154 + u32::from(sorted_head[3]) + u32::from(sorted_head[4]) + u32::from(sorted_head[5]) + u32::from(sorted_head[6]);
        attrs
    }

    /// 按名字密度缩放后的召唤物状态；`name_factor` 与主名单的 nameDens 同源。
    ///
    /// 原版在 `updateStates()` 里对七围做 `round(v * (1 - nameDens / 128))`，
    /// 智力额外用 `/80`；体力不缩放。
    pub fn plain_minion_status_with_factor(attrs: [u32; 8], name_factor: f64) -> PlayerStats {
        crate::namerena::status_from_attrs(attrs, name_factor, true)
    }

    pub fn plain_minion_status(attrs: [u32; 8]) -> PlayerStats {
        let attack = attrs[0] as i32;
        let defense = attrs[1] as i32;
        let speed_attr = attrs[2] as i32;
        let agility = attrs[3] as i32;
        let magic = attrs[4] as i32;
        let resistance = attrs[5] as i32;
        let wisdom = attrs[6] as i32;
        let max_hp = attrs[7] as i32;
        let attr_sum = attrs[..7].iter().sum();
        let atk_sum = (attack - defense + speed_attr + magic - resistance) * 2 + agility + wisdom;
        PlayerStats {
            hp: max_hp,
            max_hp,
            attack,
            defense,
            speed: speed_attr + 160,
            agility,
            magic,
            magic_point: wisdom >> 1,
            resistance,
            wisdom,
            attr_sum,
            atk_sum,
            all_sum: attr_sum * 3 + attrs[7],
            ..PlayerStats::default()
        }
    }

    /// 冻结时解析玩家类型，之后生成模板不再依赖注册表的生命周期。
    pub fn plain_minion_kind_id(registry: &ExtensionRegistry, kind: crate::namerena::MinionKind) -> Option<PlayerKindId> {
        use crate::namerena::MinionKind;
        registry.player_kind_id_by_export_name(match kind {
            MinionKind::Shadow => DEFAULT_CORE_SHADOW_KIND_EXPORT,
            MinionKind::Summon => DEFAULT_CORE_SUMMON_KIND_EXPORT,
            MinionKind::Zombie => DEFAULT_CORE_ZOMBIE_KIND_EXPORT,
        })
    }

    /// 直接构造普通 score profile 的召唤物模板。
    pub fn build_plain_score_minion_blueprint(
        base_name: &str,
        clan_name: &str,
        owner_attrs: [u32; 8],
        at_boost: f64,
        team: usize,
        player_kind: PlayerKindId,
        skill_import: &BuiltinSkillImportMap,
        child_clone_name_factor: f64,
        kind: crate::namerena::MinionKind,
    ) -> PlayerTemplate {
        use crate::namerena::MinionKind;

        let suffix = match kind {
            MinionKind::Shadow => "shadow",
            MinionKind::Summon => "summon",
            MinionKind::Zombie => "zombie",
        };
        let name = format!("{base_name}?{suffix}");
        let (name_base, mut rand) = Self::plain_minion_name_base(clan_name, &name);
        let mut attrs = Self::plain_minion_attrs(&name_base);

        let (display_name, skills, speed_points) = match kind {
            MinionKind::Shadow => {
                attrs[7] /= 2;
                let raw = name_base[64..68].iter().copied().min().unwrap_or(0);
                let possess_level = ((i32::from(raw) - 10) / 2 + 36).max(0) as u32;
                let skills = skill_import.import_score_shadow_minion(possess_level);
                ("幻影", skills, if at_boost >= 3.0 { 2048 } else { -2048 })
            }
            MinionKind::Summon => {
                attrs[7] = (attrs[7] / 3).max(1);
                attrs[0] = 0;
                attrs[1] = owner_attrs[1];
                attrs[4] = 0;
                attrs[5] = owner_attrs[5];
                let levels = std::array::from_fn(|slot| {
                    let offset = 64 + slot * 4;
                    u32::from(name_base[offset..offset + 4].iter().copied().min().unwrap_or(0).saturating_sub(10))
                });
                let mut action_order = [0usize, 1, 2];
                rand.sort_list(&mut action_order);
                let skills = skill_import.import_score_summon_minion(levels, action_order);
                ("使魔", skills, 0)
            }
            MinionKind::Zombie => {
                attrs[0] = 0;
                attrs[6] = 0;
                attrs[7] = (attrs[7] >> 1).max(1);
                ("丧尸", SkillLoadout::default(), 0)
            }
        };

        let status = Self::plain_minion_status(attrs);
        let id_key_name = if clan_name.is_empty() || clan_name == name {
            name.clone()
        } else {
            format!("{name}@{clan_name}")
        };
        let mut template = PlayerTemplate::new(0, name.clone(), team, status.max_hp, status.attack)
            .with_identity_names(id_key_name, clan_name.to_owned())
            .with_display_name(display_name)
            .with_magic(status.magic)
            .with_magic_point(status.magic_point)
            .with_wisdom(status.wisdom)
            .with_speed(status.speed)
            .with_def_res(status.defense, status.resistance)
            .with_agility(status.agility)
            .with_at_boost(status.at_boost)
            .with_target_score_stats(status.attr_sum, status.atk_sum, status.attract)
            .with_speed_points(speed_points)
            .with_skill_loadout(skills);
        template.kind = player_kind;
        template.clone_build =
            Some(CloneBuildData::from_legacy(attrs, [0; 8], 0.0, &status).with_child_name_factor(child_clone_name_factor));
        if matches!(kind, MinionKind::Summon | MinionKind::Zombie) {
            template.reserved_player_ids_before_spawn = 1;
        }
        if kind == MinionKind::Summon {
            template.reuse_skills_on_recast = true;
            template.reuse_stats_on_recast = true;
            template.inherit_owner_def_res = true;
        }
        template
    }

    pub fn base_names_sorted(raw_groups: &[Vec<String>]) -> Vec<String> {
        let mut names = Vec::new();
        Self::refill_base_names_sorted(raw_groups, &mut names);
        names
    }

    pub fn refill_base_names_sorted(raw_groups: &[Vec<String>], names: &mut Vec<String>) {
        let player_count = raw_groups.iter().flatten().filter(|raw| !is_seed_line(raw)).count();
        names.resize_with(player_count, String::new);
        let mut index = 0usize;
        for raw in raw_groups.iter().flatten().filter(|raw| !is_seed_line(raw)) {
            let name = &mut names[index];
            raw_namerena_to_id_name_into(raw, name);
            if let Some(combat_identity) = boss_combat_identity_override(name) {
                name.replace_range(.., combat_identity);
            }
            index += 1;
        }
        names.truncate(index);
        names.sort();
        names.dedup();
    }

    pub fn refill_rc4_key_with_seed(base_names_sorted: &[String], seed: &[String], output: &mut String) {
        output.clear();
        if seed.is_empty() {
            for (index, name) in base_names_sorted.iter().enumerate() {
                if index > 0 {
                    output.push('\r');
                }
                output.push_str(name);
            }
            return;
        }

        if let [seed_name] = seed {
            let mut first = true;
            let mut seed_written = false;
            for name in base_names_sorted {
                if !seed_written && seed_name < name {
                    Self::push_rc4_key_name(output, &mut first, seed_name);
                    seed_written = true;
                } else if seed_name == name {
                    seed_written = true;
                }
                Self::push_rc4_key_name(output, &mut first, name);
            }
            if !seed_written {
                Self::push_rc4_key_name(output, &mut first, seed_name);
            }
            return;
        }

        let mut names = base_names_sorted.iter().chain(seed).collect::<smallvec::SmallVec<[&String; 8]>>();
        names.sort_unstable();
        names.dedup();
        for (index, name) in names.into_iter().enumerate() {
            if index > 0 {
                output.push('\r');
            }
            output.push_str(name);
        }
    }

    #[inline]
    fn push_rc4_key_name(output: &mut String, first: &mut bool, name: &str) {
        if !*first {
            output.push('\r');
        }
        output.push_str(name);
        *first = false;
    }

    /// 为批量胜率的连续数字 seed 预计算第一轮 KSA 的稳定前缀。
    ///
    /// 实际密钥每轮仍会逐字节校验前缀；名字排序位置发生变化时自动回退完整 KSA。
    pub fn profile_seed_rc4_prefix(base_names_sorted: &[String]) -> Option<Rc4KeySchedulePrefix> {
        let seed = format!("seed:{}@!", crate::runtime::PROFILE_START as usize + 1);
        let mut key = String::new();
        Self::refill_rc4_key_with_seed(base_names_sorted, std::slice::from_ref(&seed), &mut key);
        let seed_offset = key.find(&seed)?;
        let prefix_len = (seed_offset + "seed:".len()).min(crate::rc4::VAL_LEN);
        (prefix_len != 0).then(|| Rc4KeySchedulePrefix::new(&key.as_bytes()[..prefix_len]))
    }

    pub fn cmp_player_keys(sort_ints: &[i32], id_key_names: &[String], left: PlrId, right: PlrId) -> std::cmp::Ordering {
        sort_ints[left]
            .cmp(&sort_ints[right])
            .then_with(|| id_key_names[left].cmp(&id_key_names[right]))
            .then_with(|| left.cmp(&right))
    }

    pub fn two_score_profiles_mut(
        players: &mut [ScoreProfileBuild],
        left: usize,
        right: usize,
    ) -> (&mut ScoreProfileBuild, &mut ScoreProfileBuild) {
        assert_ne!(left, right, "runtime score upgrade requested the same profile twice");
        if left < right {
            let (before_right, from_right) = players.split_at_mut(right);
            (&mut before_right[left], &mut from_right[0])
        } else {
            let (before_left, from_left) = players.split_at_mut(left);
            (&mut from_left[0], &mut before_left[right])
        }
    }

    pub fn entity_order(players: &[PlrId]) -> Vec<EntityIdx> { players.iter().copied().map(Self::entity_idx).collect() }

    pub fn entity_idx(player: PlrId) -> EntityIdx {
        EntityIdx(player.try_into().expect("runtime prepared player id overflowed entity index"))
    }
}

#[cfg(test)]
mod score_profile_tests {
    use super::*;

    #[test]
    fn single_seed_rc4_key_merge_matches_sorted_reference() {
        let base_names = vec!["alpha".to_owned(), "middle".to_owned(), "zulu".to_owned()];
        for seed_name in ["0", "alpha", "seed:33554432@!", "zzzz"] {
            let seed = vec![seed_name.to_owned()];
            let mut actual = String::new();
            PreparedBattleInit::refill_rc4_key_with_seed(&base_names, &seed, &mut actual);

            let mut expected_names = base_names.iter().chain(&seed).map(String::as_str).collect::<Vec<_>>();
            expected_names.sort_unstable();
            expected_names.dedup();
            assert_eq!(actual, expected_names.join("\r"), "seed={seed_name:?}");
        }
    }

    #[test]
    fn accelerated_score_name_base_matches_scalar_filter() {
        for key in [b"!".as_slice(), b"33554431".as_slice(), b"score-profile-key".as_slice()] {
            let rng = RC4::new(key, 3);
            assert_eq!(score_name_base(&rng.main_val), score_name_base_scalar(&rng.main_val));
        }
    }

    #[test]
    fn rinick_cold_payload_import_preserves_independent_snapshots() {
        let config = default_custom_runtime_import_config().unwrap();
        let skill_import = BuiltinSkillImportMap::new(&config.registry);
        let eval_rq = crate::namerena::eval_name::DEFAULT_EVAL_RQ;
        let input = crate::namerena::NamerenaInput::parse("alice").unwrap();
        let roster = crate::namerena::PreparedRoster::build(&input, eval_rq).unwrap();
        let original = &roster.players[0];
        let raw = [80, 80, 80, 80, 80, 80, 80, 400];
        let source_skills = original.skills.clone();
        let expected_skills = skill_import.import_namerena(&source_skills);
        for (revive_attrs, clone_skills) in [
            (None, None),
            (Some(raw), None),
            (None, Some(source_skills.clone())),
            (Some(raw), Some(source_skills)),
        ] {
            let has_skills = clone_skills.is_some();
            let mut player = original.clone();
            player.rinick = Some(Box::new(crate::namerena::PreparedRinickData {
                revive_attrs,
                clone_skills,
            }));
            let imported =
                PreparedBattleInit::prepare_namerena_player(&player, 0, &config.registry, &skill_import, eval_rq, true);
            let payload = imported.template.rinick.as_ref().unwrap();
            assert_eq!(payload.revive_attrs, revive_attrs);
            assert_eq!(payload.clone_skills.as_ref(), has_skills.then_some(&expected_skills));
        }
        let imported = PreparedBattleInit::prepare_namerena_player(original, 0, &config.registry, &skill_import, eval_rq, true);
        assert!(imported.template.rinick.is_none());
    }

    #[test]
    fn compact_score_profiles_match_full_native_builds() {
        let config = default_custom_runtime_import_config().expect("runtime profile should build");
        let skill_import = BuiltinSkillImportMap::new(&config.registry);
        let eval_rq = crate::namerena::eval_name::WIN_RATE_EVAL_RQ;
        for modifier in ["!", "\u{0002}"] {
            let first_base = crate::runtime::PROFILE_START as usize;
            let first_groups = vec![
                vec!["mario".to_owned(), format!("{first_base}@{modifier}")],
                vec![
                    format!("{}@{modifier}", first_base + 1),
                    format!("{}@{modifier}", first_base + 2),
                ],
            ];
            let cached = PreparedBattleRoster::from_groups_with_eval_rq_and_skill_import(
                &first_groups,
                eval_rq,
                &config.registry,
                &skill_import,
            )
            .expect("score target cache should build");
            let profile_ids = [1usize, 2, 3];
            let team_rng = crate::namerena::score_profile_team_rng(modifier);

            for round in 0..64 {
                let base = first_base + round * profile_ids.len();
                let groups = vec![
                    vec!["mario".to_owned(), format!("{base}@{modifier}")],
                    vec![format!("{}@{modifier}", base + 1), format!("{}@{modifier}", base + 2)],
                ];
                let expected = PreparedBattleRoster::from_groups_with_eval_rq_and_skill_import_selected(
                    &groups,
                    eval_rq,
                    &config.registry,
                    &skill_import,
                    &profile_ids,
                )
                .expect("full score profile should build");
                let actual = PreparedBattleRoster::from_score_groups_with_cached_targets(
                    &groups,
                    eval_rq,
                    &config.registry,
                    &skill_import,
                    &profile_ids,
                    modifier,
                    &team_rng,
                    &cached,
                    &mut [],
                    &mut [],
                    &mut ScoreRoundScratch::default(),
                    &mut ScoreRosterBuffers::default(),
                )
                .expect("compact score profile should build");

                for id in profile_ids {
                    assert_eq!(
                        actual.players[id], expected.players[id],
                        "modifier={modifier:?}, round={round}, id={id}"
                    );

                    let template = &actual.players[id].as_ref().expect("数字 profile 必须存在").template;
                    let clone_build = template.clone_build.as_ref().expect("数字 profile 必须含分身数据");
                    let owner_attrs = clone_build.attrs();
                    let factor_name = crate::namerena::eval_name::eval_str_common_with_rq(&template.name, true, eval_rq);
                    let factor_team = crate::namerena::eval_name::eval_str_common_with_rq(&template.clan_name, true, eval_rq);
                    let child_factor = factor_name.max(factor_team - 6.0);
                    assert_eq!(
                        clone_build.child_name_factor().to_bits(),
                        child_factor.to_bits(),
                        "数字 profile 的分身名字系数不能复用同长度名字的值"
                    );
                    for kind in [
                        crate::namerena::MinionKind::Shadow,
                        crate::namerena::MinionKind::Summon,
                        crate::namerena::MinionKind::Zombie,
                    ] {
                        let compact = PreparedBattleInit::build_plain_score_minion_blueprint(
                            &template.name,
                            &template.clan_name,
                            owner_attrs,
                            f64::from_bits(template.at_boost_bits),
                            template.team,
                            PreparedBattleInit::plain_minion_kind_id(&config.registry, kind).unwrap(),
                            &skill_import,
                            child_factor,
                            kind,
                        );
                        assert!(compact.max_hp > 0);
                        assert!(compact.clone_build.is_some());
                    }
                }
                assert_eq!(actual.player_alive, expected.player_alive);
                assert_eq!(actual.input_groups, expected.input_groups);
                assert_eq!(actual.base_names_sorted, expected.base_names_sorted);
                assert_eq!(actual.id_key_names, expected.id_key_names);
                assert_eq!(actual.sorted_by_id_name, expected.sorted_by_id_name);
            }
        }
    }

    #[test]
    fn compact_score_profiles_match_full_multi_name_groups() {
        let config = default_custom_runtime_import_config().expect("runtime profile should build");
        let skill_import = BuiltinSkillImportMap::new(&config.registry);
        for modifier in ["!", "\u{0002}"] {
            let team_rng = crate::namerena::score_profile_team_rng(modifier);
            for eval_rq in [4.0, 6.0] {
                for count in [1usize, 2, 3, 4, 5, 6, 7, 8, 9, 16] {
                    let targets = (0..count).map(|index| format!("测试选手{index}@测试队")).collect::<Vec<_>>();
                    let profile_ids = (count..count * 2).collect::<Vec<_>>();
                    let make_groups = |base: usize| {
                        vec![
                            targets.clone(),
                            (0..count).map(|offset| format!("{}@{modifier}", base + offset)).collect(),
                        ]
                    };
                    let mut scratch = ScoreRoundScratch::default();
                    // 覆盖相邻 profile 名称跨十进制位数边界时的字典序。
                    for base in [crate::runtime::PROFILE_START as usize, 99_999_995, 100_000_005] {
                        let groups = make_groups(base);
                        // 此处只对比同一布局，跨轮缓存顺序的既有行为另有特征测试。
                        let cached = PreparedBattleRoster::from_groups_with_eval_rq_and_skill_import(
                            &groups,
                            eval_rq,
                            &config.registry,
                            &skill_import,
                        )
                        .unwrap();
                        let expected = PreparedBattleRoster::from_groups_with_eval_rq_and_skill_import_selected(
                            &groups,
                            eval_rq,
                            &config.registry,
                            &skill_import,
                            &profile_ids,
                        )
                        .unwrap();
                        let actual = PreparedBattleRoster::from_score_groups_with_cached_targets(
                            &groups,
                            eval_rq,
                            &config.registry,
                            &skill_import,
                            &profile_ids,
                            modifier,
                            &team_rng,
                            &cached,
                            &mut [],
                            &mut [],
                            &mut scratch,
                            &mut ScoreRosterBuffers::default(),
                        )
                        .unwrap();
                        for &id in &profile_ids {
                            assert_eq!(
                                actual.players[id], expected.players[id],
                                "modifier={modifier:?}, count={count}, base={base}"
                            );
                        }
                        assert_eq!(actual.player_alive, expected.player_alive);
                        assert_eq!(actual.input_groups, expected.input_groups);
                        assert_eq!(actual.base_names_sorted, expected.base_names_sorted);
                        assert_eq!(actual.id_key_names, expected.id_key_names);
                        assert_eq!(actual.sorted_by_id_name, expected.sorted_by_id_name);
                    }
                }
            }
        }
    }

    #[test]
    fn score_cached_layout_retains_initial_order_across_decimal_boundary() {
        let config = default_custom_runtime_import_config().unwrap();
        let skill_import = BuiltinSkillImportMap::new(&config.registry);
        let modifier = "!";
        let make_groups = |base: usize| {
            vec![
                vec!["mario".to_owned()],
                (0..6).map(|offset| format!("{}@!", base + offset)).collect(),
            ]
        };
        let cached = PreparedBattleRoster::from_groups_with_eval_rq_and_skill_import(
            &make_groups(crate::runtime::PROFILE_START as usize),
            6.0,
            &config.registry,
            &skill_import,
        )
        .unwrap();
        let groups = make_groups(99_999_995);
        let ids = [1, 2, 3, 4, 5, 6];
        let actual = PreparedBattleRoster::from_score_groups_with_cached_targets(
            &groups,
            6.0,
            &config.registry,
            &skill_import,
            &ids,
            modifier,
            &crate::namerena::score_profile_team_rng(modifier),
            &cached,
            &mut [],
            &mut [],
            &mut ScoreRoundScratch::default(),
            &mut ScoreRosterBuffers::default(),
        )
        .unwrap();
        let fresh = PreparedBattleRoster::from_groups_with_eval_rq_and_skill_import_selected(
            &groups,
            6.0,
            &config.registry,
            &skill_import,
            &ids,
        )
        .unwrap();
        // 特征测试：现有缓存路径保留首轮顺序，并非跨长度时与完整重建完全等价。
        // 本次仅优化 KSA/无效升级，不顺带更改这项可能影响历史评分的运行语义。
        assert_eq!(actual.input_groups, cached.input_groups);
        assert_eq!(actual.input_groups[1], [1, 2, 3, 4, 5, 6]);
        assert_eq!(fresh.input_groups[1], [6, 1, 2, 3, 4, 5]);
        for id in ids {
            assert_eq!(actual.players[id], fresh.players[id]);
        }
    }
}
