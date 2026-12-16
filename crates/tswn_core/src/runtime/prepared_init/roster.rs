use super::*;

impl PreparedBattleRoster {
    /// 用默认 eval_rq 从原始分组构建 roster。
    pub fn from_groups(raw_groups: &[Vec<String>], registry: &ExtensionRegistry) -> Result<Self, RuntimeBattleInitError> {
        Self::from_groups_with_eval_rq(raw_groups, crate::namerena::eval_name::DEFAULT_EVAL_RQ, registry)
    }

    /// 按指定 eval_rq 从原始分组构建 roster。
    pub fn from_groups_with_eval_rq(
        raw_groups: &[Vec<String>],
        eval_rq: f64,
        registry: &ExtensionRegistry,
    ) -> Result<Self, RuntimeBattleInitError> {
        let skill_import = BuiltinSkillImportMap::new(registry);
        Self::from_groups_with_eval_rq_and_skill_import(raw_groups, eval_rq, registry, &skill_import)
    }

    /// 复用调用方提供的内置技能导入表构建 roster，避免重复注册表扫描。
    pub fn from_groups_with_eval_rq_and_skill_import(
        raw_groups: &[Vec<String>],
        eval_rq: f64,
        registry: &ExtensionRegistry,
        skill_import: &BuiltinSkillImportMap,
    ) -> Result<Self, RuntimeBattleInitError> {
        Self::from_groups_with_eval_rq_and_skill_import_selected(raw_groups, eval_rq, registry, skill_import, &[])
    }

    pub fn from_groups_with_team_upgrades(
        raw_groups: &[Vec<String>],
        eval_rq: f64,
        registry: &ExtensionRegistry,
        skill_import: &BuiltinSkillImportMap,
        team_upgrades: bool,
    ) -> Result<Self, RuntimeBattleInitError> {
        Self::from_groups_with_options(raw_groups, eval_rq, registry, skill_import, &[], team_upgrades)
    }

    /// 复用首轮已经准备好的固定 target，只重建位于尾部的动态 profile。
    ///
    /// score 的玩家编号布局始终是“固定 target 在前、动态 profile 在后”。固定
    /// target 的名字、技能与召唤物蓝图不会随轮次变化，因此无需再次解析和 build。
    /// 如果遇到非标准布局，或 profile 与同组固定 target 同 clan、需要跨边界升级，
    /// 则回退到完整构造，保证公共 score 入口对任意合法输入仍保持原语义。
    pub fn from_score_groups_with_cached_targets(
        raw_groups: &[Vec<String>],
        eval_rq: f64,
        registry: &ExtensionRegistry,
        skill_import: &BuiltinSkillImportMap,
        profile_player_ids: &[PlrId],
        profile_team: &str,
        profile_team_rng: &RC4,
        cached: &Self,
        skill_buffers: &mut [SkillLoadout],
        identity_buffers: &mut [ScoreIdentityBuffer],
        scratch: &mut ScoreRoundScratch,
        roster_buffers: &mut ScoreRosterBuffers,
    ) -> Result<Self, RuntimeBattleInitError> {
        let player_count = raw_groups.iter().flatten().filter(|raw| !is_seed_line(raw)).count();
        let fixed_count = profile_player_ids.first().copied().unwrap_or(player_count);
        let suffix_layout = player_count == cached.players.len()
            && fixed_count <= player_count
            && profile_player_ids.iter().copied().eq(fixed_count..player_count);
        if !suffix_layout {
            return Self::from_groups_with_eval_rq_and_skill_import_selected(
                raw_groups,
                eval_rq,
                registry,
                skill_import,
                profile_player_ids,
            );
        }
        if !matches!(profile_team, "!" | "\u{0002}") {
            return Self::from_groups_with_eval_rq_and_skill_import_selected(
                raw_groups,
                eval_rq,
                registry,
                skill_import,
                profile_player_ids,
            );
        }

        scratch.dynamic_inputs.clear();
        scratch.dynamic_groups.resize_with(raw_groups.len(), Vec::new);
        scratch.dynamic_groups.truncate(raw_groups.len());
        for group in &mut scratch.dynamic_groups {
            group.clear();
        }
        let mut next_player_id = 0usize;

        for (team_index, raw_group) in raw_groups.iter().enumerate() {
            for (player_index, raw) in raw_group.iter().enumerate() {
                if is_seed_line(raw) {
                    continue;
                }
                let id = next_player_id;
                next_player_id += 1;
                if id < fixed_count {
                    continue;
                }
                scratch.dynamic_groups[team_index].push(id - fixed_count);
                scratch.dynamic_inputs.push((team_index, player_index, id));
            }
        }

        // 标准 score profile 都使用同一个 modifier 作为 clan；若与同组固定 target
        // 相同，就必须让双方共同参与 upgrade，因此回退完整 roster 构造。
        for group in &cached.input_groups {
            if group.iter().any(|id| *id >= fixed_count)
                && group.iter().filter(|id| **id < fixed_count).any(|id| {
                    cached.players[*id]
                        .as_ref()
                        .expect("runtime score target cache must contain fixed players")
                        .template
                        .clan_name
                        == profile_team
                })
            {
                return Self::from_groups_with_eval_rq_and_skill_import_selected(
                    raw_groups,
                    eval_rq,
                    registry,
                    skill_import,
                    profile_player_ids,
                );
            }
        }
        let reuse = !scratch.block.profiles.is_empty();
        if !reuse {
            scratch.name_keys.clear();
            scratch.name_keys.resize(scratch.dynamic_inputs.len(), [0u8; crate::rc4::VAL_LEN]);
            scratch.name_lengths.clear();
        }
        for (index, &(team_index, player_index, _)) in scratch.dynamic_inputs.iter().enumerate() {
            let raw = &raw_groups[team_index][player_index];
            let Some((name, _)) = raw.split_once('@').filter(|(name, team)| {
                *team == profile_team
                    && !team.contains('+')
                    && !(*team == "!" && *name == SAITAMA_RETIREMENT_WINNER)
                    && raw != RINICK_MODIFIER_BOSS_ALIAS
            }) else {
                return Self::from_groups_with_eval_rq_and_skill_import_selected(
                    raw_groups,
                    eval_rq,
                    registry,
                    skill_import,
                    profile_player_ids,
                );
            };
            if !reuse {
                let key_len = crate::rc4::write_prefixed_key(&mut scratch.name_keys[index], name.as_bytes()).len();
                scratch.name_lengths.push(key_len);
            }
        }
        if !reuse {
            let key_refs = scratch
                .name_keys
                .iter()
                .zip(&scratch.name_lengths)
                .map(|(key, &key_len)| &key[..key_len])
                .collect::<smallvec::SmallVec<[_; 4]>>();
            scratch.profile_rngs.resize_with(scratch.dynamic_inputs.len(), RC4::default);
            for rng in &mut scratch.profile_rngs {
                rng.clone_from(profile_team_rng);
            }
            // 仅为超过四个 profile 的组启用分块，保留常见小组的原调用路径。
            if scratch.profile_rngs.len() > 4 {
                for (states, keys) in scratch.profile_rngs.chunks_mut(4).zip(key_refs.chunks(4)) {
                    RC4::update_interleaved(states, keys, 2);
                }
            } else {
                RC4::update_interleaved(&mut scratch.profile_rngs, &key_refs, 2);
            }
        }
        scratch.dynamic_profiles.clear();
        for (index, &(team_index, player_index, id)) in scratch.dynamic_inputs.iter().enumerate() {
            let (name, team) = raw_groups[team_index][player_index]
                .split_once('@')
                .expect("已经验证的 score profile 必须包含队名分隔符");
            let (mut name_buffer, mut team_buffer) = if let Some(identity) = identity_buffers.get_mut(index) {
                (std::mem::take(&mut identity.name), std::mem::take(&mut identity.clan_name))
            } else {
                (String::new(), String::new())
            };
            name_buffer.clear();
            name_buffer.push_str(name);
            team_buffer.clear();
            team_buffer.push_str(team);
            let raw = if reuse {
                scratch.block.profiles[index]
            } else {
                let raw = ScoreProfileRaw::from_rng(std::mem::take(&mut scratch.profile_rngs[index]));
                if scratch.block.capture {
                    scratch.block.profiles.push(raw);
                }
                raw
            };
            scratch
                .dynamic_profiles
                .push(ScoreProfileBuild::from_raw(id, name_buffer, team_buffer, raw));
        }
        for group in &mut scratch.dynamic_groups {
            group.sort_by(|left, right| {
                scratch.dynamic_profiles[*left]
                    .name
                    .cmp(&scratch.dynamic_profiles[*right].name)
                    .then_with(|| scratch.dynamic_profiles[*left].id.cmp(&scratch.dynamic_profiles[*right].id))
            });
            for left_index in 0..group.len() {
                for right_index in (left_index + 1)..group.len() {
                    let (left, right) = PreparedBattleInit::two_score_profiles_mut(
                        &mut scratch.dynamic_profiles,
                        group[left_index],
                        group[right_index],
                    );
                    left.upgrade_from(right);
                    right.upgrade_from(left);
                }
            }
        }
        scratch.team_by_player.clear();
        scratch.team_by_player.resize(player_count, 0);
        for (team, group) in cached.input_groups.iter().enumerate() {
            for &player in group {
                scratch.team_by_player[player] = team;
            }
        }
        let mut players = std::mem::take(&mut roster_buffers.players);
        players.clear();
        players.resize_with(player_count, || None);
        let mut player_alive = std::mem::take(&mut roster_buffers.player_alive);
        player_alive.resize(player_count, false);
        player_alive[..fixed_count].copy_from_slice(&cached.player_alive[..fixed_count]);
        let mut id_key_names = std::mem::take(&mut roster_buffers.id_key_names);
        id_key_names.resize_with(player_count, String::new);
        for (target, source) in id_key_names[..fixed_count].iter_mut().zip(&cached.id_key_names[..fixed_count]) {
            target.clone_from(source);
        }
        for (profile_index, profile) in scratch.dynamic_profiles.drain(..).enumerate() {
            let id = profile.id;
            id_key_names[id].clear();
            id_key_names[id].push_str(&profile.name);
            id_key_names[id].push('@');
            id_key_names[id].push_str(&profile.clan_name);
            let skills = skill_buffers.get_mut(profile_index).map(std::mem::take).unwrap_or_default();
            let (id_key_name, display_name) = if let Some(identity) = identity_buffers.get_mut(profile_index) {
                (
                    std::mem::take(&mut identity.id_key_name),
                    std::mem::take(&mut identity.display_name),
                )
            } else {
                (String::new(), String::new())
            };
            let prepared = profile.into_prepared(
                scratch.team_by_player[id],
                eval_rq,
                None,
                skill_import,
                skills,
                id_key_name,
                display_name,
            );
            player_alive[id] = prepared.alive;
            players[id] = Some(prepared);
        }
        let mut sorted_by_id_name = std::mem::take(&mut roster_buffers.sorted_by_id_name);
        sorted_by_id_name.clear();
        sorted_by_id_name.extend(0..player_count);
        sorted_by_id_name.sort_by(|left, right| id_key_names[*left].cmp(&id_key_names[*right]));
        let mut input_groups = std::mem::take(&mut roster_buffers.input_groups);
        Self::clone_player_groups_reusing(&mut input_groups, &cached.input_groups);
        let mut base_names_sorted = std::mem::take(&mut roster_buffers.base_names_sorted);
        PreparedBattleInit::refill_base_names_sorted(raw_groups, &mut base_names_sorted);
        Ok(Self {
            players,
            player_alive,
            input_groups,
            base_names_sorted,
            profile_seed_rc4_prefix: None,
            small_team_identity_keys: None,
            small_team_seed_views: None,
            id_key_names,
            sorted_by_id_name,
            squad_leaders: cached.squad_leaders.clone(),
            recycle_score_buffers: true,
        })
    }

    pub fn from_groups_with_eval_rq_and_skill_import_selected(
        raw_groups: &[Vec<String>],
        eval_rq: f64,
        registry: &ExtensionRegistry,
        skill_import: &BuiltinSkillImportMap,
        lazy_blueprint_players: &[PlrId],
    ) -> Result<Self, RuntimeBattleInitError> {
        Self::from_groups_with_options(raw_groups, eval_rq, registry, skill_import, lazy_blueprint_players, true)
    }

    /// 按原始分组构造准备 roster：逐队解析玩家规格并跳过 seed 行，交给名字竞技场构建；`team_upgrades` 控制队伍升级解析。
    fn from_groups_with_options(
        raw_groups: &[Vec<String>],
        eval_rq: f64,
        registry: &ExtensionRegistry,
        skill_import: &BuiltinSkillImportMap,
        lazy_blueprint_players: &[PlrId],
        team_upgrades: bool,
    ) -> Result<Self, RuntimeBattleInitError> {
        // 与原始输入共用整队展开，保证模板和初始 roster 人数一致。
        let expanded = crate::namerena::expand_boss_squads(raw_groups);
        let raw_groups = expanded.as_ref();
        let mut groups = Vec::with_capacity(raw_groups.len());
        for (team_index, raw_group) in raw_groups.iter().enumerate() {
            let mut group = Vec::with_capacity(raw_group.len());
            for (player_index, raw) in raw_group.iter().enumerate() {
                if crate::namerena::is_seed_line(raw) {
                    continue;
                }
                let spec = crate::namerena::PlayerSpec::parse(raw).map_err(|error| RuntimeBattleInitError::Player {
                    team_index,
                    player_index,
                    raw: raw.clone(),
                    message: error.to_string(),
                })?;
                group.push(spec);
            }
            if !group.is_empty() {
                groups.push(group);
            }
        }
        // 即便调用方传入了 seed，预构建模板也要先用无 seed 状态初始化，不能把空密钥交给 RC4。
        if groups.is_empty() {
            return Err(RuntimeBattleInitError::EmptyRoster);
        }
        let input = crate::namerena::NamerenaInput {
            groups,
            seed: Vec::new(),
        };
        let prepared = match crate::namerena::PreparedRoster::build_with_team_upgrades(&input, eval_rq, team_upgrades) {
            Ok(prepared) => prepared,
            Err(error) => match error {},
        };
        let player_count = prepared.players.len();
        let input_groups = prepared.groups;
        let id_key_names = prepared
            .players
            .iter()
            .map(|player| {
                boss_combat_identity_override(&player.id_key_name)
                    .unwrap_or(&player.id_key_name)
                    .to_owned()
            })
            .collect::<Vec<_>>();
        let mut sorted_by_id_name = (0..player_count).collect::<Vec<_>>();
        sorted_by_id_name.sort_by(|left, right| id_key_names[*left].cmp(&id_key_names[*right]));
        let mut team_by_player = vec![0; player_count];
        for (team, group) in input_groups.iter().enumerate() {
            for player in group {
                team_by_player[*player] = team;
            }
        }
        let players = prepared
            .players
            .iter()
            .map(|player| {
                PreparedBattleInit::prepare_namerena_player(
                    player,
                    team_by_player[player.id],
                    registry,
                    skill_import,
                    eval_rq,
                    lazy_blueprint_players.contains(&player.id),
                )
            })
            .collect::<Vec<_>>();
        let squad_leaders = players
            .iter()
            .filter(|p| {
                matches!(
                    p.template.id_key_name.as_str(),
                    "fox1@!" | "ribbit1@!" | "fox1_@!" | "ribbit1_@!"
                )
            })
            .map(|p| p.template.id)
            .collect();
        let player_alive = players.iter().map(|player| player.alive).collect();
        let players = players.into_iter().map(Some).collect();
        let base_names_sorted = PreparedBattleInit::base_names_sorted(raw_groups);
        let profile_seed_rc4_prefix = PreparedBattleInit::profile_seed_rc4_prefix(&base_names_sorted);
        let small_team_identity_keys = Self::small_team_identity_keys(&input_groups, &id_key_names);
        Ok(Self {
            players,
            player_alive,
            input_groups,
            base_names_sorted,
            profile_seed_rc4_prefix,
            small_team_identity_keys,
            small_team_seed_views: None,
            id_key_names,
            sorted_by_id_name,
            squad_leaders,
            recycle_score_buffers: false,
        })
    }

    /// 附加 seed 行并生成完整初始状态，保留自身供后续轮次复用。
    pub fn with_seed(&self, seed: &[String]) -> PreparedBattleInit { self.seed_state(seed).into_init(self.players.clone()) }

    /// 消耗自身附加 seed 并生成完整初始状态。
    pub fn into_with_seed(self, seed: &[String]) -> PreparedBattleInit {
        let seed_state = self.seed_state(seed);
        self.into_init_with_seed_state(seed_state)
    }

    /// 用已有 seed 缓冲区生成本轮初始化数据，保留所有小向量的容量。
    pub fn into_with_reused_seed(self, seed: &[String], mut state: PreparedBattleSeed) -> PreparedBattleInit {
        self.refill_seed_state(seed, &mut state);
        self.into_init_with_seed_state(state)
    }

    /// 用已有 seed 状态消耗自身生成初始化数据，并按需回收 score 缓冲。
    fn into_init_with_seed_state(self, state: PreparedBattleSeed) -> PreparedBattleInit {
        let Self {
            squad_leaders: _,
            players,
            player_alive,
            input_groups,
            base_names_sorted,
            profile_seed_rc4_prefix: _,
            small_team_identity_keys: _,
            small_team_seed_views: _,
            id_key_names,
            sorted_by_id_name,
            recycle_score_buffers,
        } = self;
        let score_buffers = recycle_score_buffers.then_some(ScoreRosterBuffers {
            players: Vec::new(),
            player_alive,
            input_groups,
            base_names_sorted,
            id_key_names,
            sorted_by_id_name,
        });
        state.into_init_with_score_buffers(players, score_buffers)
    }

    /// 只生成 seed 相关的轻量状态，不含玩家模板与技能表。
    pub fn seed_state(&self, seed: &[String]) -> PreparedBattleSeed {
        let mut state = self.new_seed_state();
        self.refill_seed_state(seed, &mut state);
        state
    }

    pub fn new_seed_state(&self) -> PreparedBattleSeed {
        PreparedBattleSeed {
            input_groups: Vec::with_capacity(self.input_groups.len()),
            round_order: Vec::with_capacity(self.players.len()),
            team_roster: Vec::with_capacity(self.input_groups.len()),
            team_alive: Vec::with_capacity(self.input_groups.len()),
            flat_alive: Vec::with_capacity(self.players.len()),
            teams: vec![0; self.players.len()],
            speed_points: vec![0; self.players.len()],
            rng: RC4::default(),
            sort_ints: vec![0; self.players.len()],
            battle_groups: self.input_groups.clone(),
            rc4_key: String::new(),
        }
    }

    /// 原地刷新 seed 状态，供同一 worker 的连续对局复用所有小向量容量。
    pub fn refill_seed_state(&self, seed: &[String], state: &mut PreparedBattleSeed) {
        self.refill_seed_key(seed, &mut state.rc4_key);
        let mut rng = self
            .profile_seed_rc4_prefix
            .as_ref()
            .and_then(|prefix| RC4::new_with_key_schedule_prefix(state.rc4_key.as_bytes(), prefix))
            .unwrap_or_else(|| RC4::new(state.rc4_key.as_bytes(), 1));
        rng.js_xor_str(&state.rc4_key);
        self.refill_seed_state_with_rng(state, rng);
    }

    pub fn refill_seed_key(&self, seed: &[String], key: &mut String) {
        PreparedBattleInit::refill_rc4_key_with_seed(&self.base_names_sorted, seed, key);
    }

    /// 预拼八位 profile 编号的密钥模板，并返回数字起始下标。
    /// 同名或同前缀的固定名字可能改变 seed 的位置，交给逐局排序。
    pub fn profile_seed_key_template(&self) -> Option<(usize, Vec<u8>)> {
        /// 预拼密钥时使用的占位 seed 行；已有 `seed:` 开头名字时放弃模板路径。
        const MARKER: &str = "seed:00000000@!";
        if self.base_names_sorted.iter().any(|name| name.starts_with("seed:")) {
            return None;
        }
        let name_count = self.base_names_sorted.partition_point(|name| name.as_str() < "seed:");
        let digit_start = self.base_names_sorted[..name_count].iter().map(|name| name.len() + 1).sum::<usize>() + "seed:".len();
        let mut key = String::new();
        self.refill_seed_key(&[MARKER.to_owned()], &mut key);
        Some((digit_start, key.into_bytes()))
    }

    pub fn prepare_seed_rngs<const N: usize>(&self, keys: [&[u8]; N]) -> [RC4; N] {
        let mut rngs = RC4::new_interleaved_with_key_schedule_prefix(keys, self.profile_seed_rc4_prefix.as_ref());
        RC4::mix_key_bytes_interleaved(&mut rngs, keys);
        rngs
    }

    /// 两支小队的身份字节只取决于队伍交换和各队成员交换，可在阵容准备时拼接。
    fn small_team_identity_keys(groups: &[Vec<PlrId>], names: &[String]) -> Option<Box<[String]>> {
        let [left, right] = groups else { return None };
        if left.len() != right.len() || !(1..=2).contains(&left.len()) {
            return None;
        }
        let orders = if left.len() == 1 { 2 } else { 8 };
        Some(
            (0..orders)
                .map(|order| {
                    let mut key = String::new();
                    for team in [order & 1, (order & 1) ^ 1] {
                        let group = &groups[team];
                        if order & (2 << team) != 0 {
                            key.push_str(&names[group[1]]);
                            key.push_str(&names[group[0]]);
                        } else {
                            for &id in group {
                                key.push_str(&names[id]);
                            }
                        }
                        key.push('\0');
                    }
                    key
                })
                .collect(),
        )
    }

    /// 小队身份串可用于交错准备同一阵容的多局开局。
    pub fn has_small_team_identity_keys(&self) -> bool { self.small_team_identity_keys.is_some() }

    /// 批量计算开始前，为每种开局排列各构造一次名单。所有 worker 共享同一份只读数据。
    pub fn prepare_small_team_seed_views(&mut self) {
        let Some(keys) = &self.small_team_identity_keys else { return };
        if self.small_team_seed_views.is_some() {
            return;
        }
        let mut state = self.new_seed_state();
        let views = (0..keys.len())
            .map(|order| {
                state.battle_groups.clone_from(&self.input_groups);
                for (team, group) in state.battle_groups.iter_mut().enumerate() {
                    if order & (2 << team) != 0 {
                        group.swap(0, 1);
                    }
                }
                if order & 1 != 0 {
                    state.battle_groups.swap(0, 1);
                }
                self.refill_seed_views(&mut state);
                SmallTeamSeedViews {
                    teams: state.teams.clone(),
                    team_roster: state.team_roster.clone(),
                    team_alive: state.team_alive.clone(),
                    flat_alive: state.flat_alive.clone(),
                }
            })
            .collect();
        self.small_team_seed_views = Some(views);
    }

    /// 保持各局的排序和 RC4 状态独立；交错执行等长身份串的反馈混入。
    pub fn refill_small_team_seed_batch<const N: usize>(&self, states: &mut [PreparedBattleSeed; N], mut rngs: [RC4; N]) {
        let identities = self.small_team_identity_keys.as_ref().expect("小队 seed 批次需要预拼身份串");
        let orders: [_; N] = std::array::from_fn(|index| self.refill_seed_order(&mut states[index], &mut rngs[index]));
        RC4::mix_key_bytes_interleaved(&mut rngs, orders.map(|order| identities[order].as_bytes()));
        for ((state, rng), order) in states.iter_mut().zip(rngs).zip(orders) {
            if let Some(views) = &self.small_team_seed_views {
                let views = &views[order];
                state.teams.clone_from(&views.teams);
                state.team_roster.clone_from(&views.team_roster);
                state.team_alive.clone_from(&views.team_alive);
                state.flat_alive.clone_from(&views.flat_alive);
            } else {
                self.refill_seed_views(state);
            }
            self.finish_seed_state(state, rng);
        }
    }

    /// 复用已完成密钥调度和密钥混入的随机状态，继续计算排序和初始移动点。
    pub fn refill_seed_state_with_rng(&self, state: &mut PreparedBattleSeed, mut rng: RC4) {
        let identity_order = self.refill_seed_order(state, &mut rng);
        if let Some(keys) = &self.small_team_identity_keys {
            rng.encrypt_bytes_no_change(&keys[identity_order]);
        } else {
            for group in &state.battle_groups {
                for player in group {
                    rng.encrypt_bytes_no_change(&self.id_key_names[*player]);
                }
                rng.encrypt_bytes(&mut [0]);
            }
        }
        self.refill_seed_views(state);
        self.finish_seed_state(state, rng);
    }

    fn refill_seed_order(&self, state: &mut PreparedBattleSeed, rng: &mut RC4) -> usize {
        state.sort_ints.clear();
        state.sort_ints.resize(self.players.len(), 0);
        for &id in &self.sorted_by_id_name {
            state.sort_ints[id] = rng.rFFFFFF() as i32;
        }

        let compare = |left, right| PreparedBattleInit::cmp_player_keys(&state.sort_ints, &self.id_key_names, left, right);
        state.battle_groups.clone_from(&self.input_groups);
        state.round_order.clear();
        if let [left, right] = state.battle_groups.as_mut_slice()
            && left.len() == right.len()
            && (1..=2).contains(&left.len())
        {
            // 两队各至多两人，先为输入组排序，再归并两段已有序的行动名单。
            let swap_left = left.len() == 2 && compare(left[0], left[1]).is_gt();
            let swap_right = right.len() == 2 && compare(right[0], right[1]).is_gt();
            if swap_left {
                left.swap(0, 1);
            }
            if swap_right {
                right.swap(0, 1);
            }
            Self::refill_entity_groups(&mut state.input_groups, &state.battle_groups);
            let swap_teams = compare(state.battle_groups[0][0], state.battle_groups[1][0]).is_gt();
            if swap_teams {
                state.battle_groups.swap(0, 1);
            }
            let left = &state.battle_groups[0];
            let right = &state.battle_groups[1];
            let order = match (left.as_slice(), right.as_slice()) {
                (&[a], &[b]) => [a, b, a, b],
                (&[a, b], &[c, d]) if compare(b, c).is_le() => [a, b, c, d],
                (&[a, b], &[c, d]) if compare(b, d).is_le() => [a, c, b, d],
                (&[a, b], &[c, d]) => [a, c, d, b],
                _ => unreachable!("两队的席位数量一致且最多两名"),
            };
            state
                .round_order
                .extend(order[..left.len() * 2].iter().copied().map(PreparedBattleInit::entity_idx));
            usize::from(swap_teams) | usize::from(swap_left) << 1 | usize::from(swap_right) << 2
        } else {
            for group in &mut state.battle_groups {
                group.sort_by(|&left, &right| compare(left, right));
            }
            Self::refill_entity_groups(&mut state.input_groups, &state.battle_groups);
            state.battle_groups.sort_by(|left, right| match (left.first(), right.first()) {
                (Some(&left), Some(&right)) => compare(left, right),
                (None, Some(_)) => std::cmp::Ordering::Less,
                (Some(_), None) => std::cmp::Ordering::Greater,
                (None, None) => std::cmp::Ordering::Equal,
            });
            state
                .round_order
                .extend(state.battle_groups.iter().flatten().copied().map(PreparedBattleInit::entity_idx));
            state.round_order.sort_by(|left, right| compare(left.0 as usize, right.0 as usize));
            0
        }
    }

    fn finish_seed_state(&self, state: &mut PreparedBattleSeed, mut rng: RC4) {
        state.speed_points.clear();
        state.speed_points.resize(self.players.len(), 0);
        for &player in &state.round_order {
            state.speed_points[player.0 as usize] = rng.r255() as i32;
        }
        for &leader in &self.squad_leaders {
            state.speed_points[leader] += 20480;
        }
        state.rng = rng;
    }

    fn refill_seed_views(&self, state: &mut PreparedBattleSeed) {
        state.teams.clear();
        state.teams.resize(self.players.len(), 0);
        for (team, group) in state.battle_groups.iter().enumerate() {
            for &player in group {
                state.teams[player] = team;
            }
        }

        Self::refill_entity_groups(&mut state.team_roster, &state.battle_groups);
        Self::resize_nested_groups(&mut state.team_alive, state.battle_groups.len());
        for (alive, group) in state.team_alive.iter_mut().zip(&state.battle_groups) {
            alive.clear();
            alive.extend(
                group
                    .iter()
                    .copied()
                    .filter(|id| self.player_alive[*id])
                    .map(PreparedBattleInit::entity_idx),
            );
        }
        state.flat_alive.clear();
        state.flat_alive.extend(state.team_alive.iter().flatten().copied());
    }

    /// 复用目标向量容量，把 PlrId 分组改写为 EntityIdx 分组。
    fn refill_entity_groups(target: &mut Vec<Vec<EntityIdx>>, source: &[Vec<PlrId>]) {
        Self::resize_nested_groups(target, source.len());
        for (target, source) in target.iter_mut().zip(source) {
            target.clear();
            target.extend(source.iter().copied().map(PreparedBattleInit::entity_idx));
        }
    }

    /// 复用目标向量容量，从来源整体复制 PlrId 分组。
    fn clone_player_groups_reusing(target: &mut Vec<Vec<PlrId>>, source: &[Vec<PlrId>]) {
        target.truncate(source.len());
        target.resize_with(source.len(), Vec::new);
        for (target, source) in target.iter_mut().zip(source) {
            target.clear();
            target.extend_from_slice(source);
        }
    }

    /// 把嵌套分组裁剪或扩容到指定队数，保留各内层向量的容量。
    fn resize_nested_groups(groups: &mut Vec<Vec<EntityIdx>>, len: usize) {
        groups.truncate(len);
        groups.resize_with(len, Vec::new);
    }

    /// 按实体顺序返回输入分组的下标。
    pub fn input_groups(&self) -> Vec<Vec<EntityIdx>> {
        self.input_groups.iter().map(|group| PreparedBattleInit::entity_order(group)).collect()
    }
}

#[cfg(test)]
mod native_roster_tests {
    use super::*;

    /// 测试辅助：逐字段比对两份 roster，断言消息附上下文。
    fn assert_rosters_equal(actual: &PreparedBattleRoster, expected: &PreparedBattleRoster, context: &str) {
        assert_eq!(actual.players, expected.players, "{context}: players");
        assert_eq!(actual.player_alive, expected.player_alive, "{context}: alive flags");
        assert_eq!(actual.input_groups, expected.input_groups, "{context}: groups");
        assert_eq!(actual.base_names_sorted, expected.base_names_sorted, "{context}: seed names");
        assert_eq!(actual.id_key_names, expected.id_key_names, "{context}: id names");
        assert_eq!(actual.sorted_by_id_name, expected.sorted_by_id_name, "{context}: id order");
        assert_eq!(
            actual.recycle_score_buffers, expected.recycle_score_buffers,
            "{context}: recycle flag"
        );
        assert_eq!(
            actual.profile_seed_rc4_prefix.as_ref().map(Rc4KeySchedulePrefix::len),
            expected.profile_seed_rc4_prefix.as_ref().map(Rc4KeySchedulePrefix::len),
            "{context}: seed prefix"
        );
    }

    #[test]
    fn native_roster_templates_are_deterministic() {
        let config = default_custom_runtime_import_config().expect("runtime profile should build");
        let skill_import = BuiltinSkillImportMap::new(&config.registry);
        let cases = [
            vec![
                vec!["alice@red+剁手刀".to_owned(), "bob@red".to_owned(), "seed:7@!".to_owned()],
                vec![
                    "covid@!".to_owned(),
                    "lazy@!".to_owned(),
                    "saitama@!".to_owned(),
                    "testsubject@!".to_owned(),
                ],
                vec![
                    "云剑狄卡敢@!".to_owned(),
                    "target@!".to_owned(),
                    "target@\u{0002}".to_owned(),
                    "target@\u{0003}".to_owned(),
                ],
            ],
            vec![
                vec![
                    r#"owner@same+ol:{"attrs":[86,86,86,86,86,86,86,300],"skills":{"sklshadow":10,"sklsummon":10,"sklzombie":10},"shadow":{"attrs":[46,47,48,49,50,51,52,200],"skills":{"sklpossess":9}},"summon":{"attrs":[50,51,52,53,54,55,56,180],"skills":{"normal:sklrapid":9,"sklfire1":5,"summon:sklexplode":3},"reuse_skills_on_recast":true,"inherit_owner_def_res":true},"zombie":{"attrs":[40,41,42,43,44,45,46,90],"skills":{"sklrapid":7}}}"#.to_owned(),
                    r#"diy@same+diy[72,39,69,76,67,66,0,84]{"sklfire":5,"sklheal":"40+30"}"#.to_owned(),
                ],
                vec!["plain".to_owned()],
            ],
        ];

        for (case_index, groups) in cases.iter().enumerate() {
            let player_count = groups.iter().flatten().filter(|raw| !crate::namerena::is_seed_line(raw)).count();
            for lazy in [Vec::new(), (player_count > 0).then_some(vec![0]).unwrap_or_default()] {
                let actual = PreparedBattleRoster::from_groups_with_eval_rq_and_skill_import_selected(
                    groups,
                    crate::namerena::eval_name::DEFAULT_EVAL_RQ,
                    &config.registry,
                    &skill_import,
                    &lazy,
                )
                .unwrap();
                let expected = PreparedBattleRoster::from_groups_with_eval_rq_and_skill_import_selected(
                    groups,
                    crate::namerena::eval_name::DEFAULT_EVAL_RQ,
                    &config.registry,
                    &skill_import,
                    &lazy,
                )
                .unwrap();
                assert_rosters_equal(&actual, &expected, &format!("case {case_index}, lazy={lazy:?}"));
                assert_eq!(actual.players.len(), player_count);
                for (id, player) in actual.players.iter().enumerate() {
                    let player = player.as_ref().expect("native roster player must be prepared");
                    assert_eq!(player.template.id, id);
                    assert!(player.template.max_hp > 0);
                    assert_eq!(player.lazy_blueprint_rq_bits.is_some(), lazy.contains(&id));
                }
            }
        }
    }
}
