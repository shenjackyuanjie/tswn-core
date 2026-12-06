//! 战场索引视图：行动顺序、各队 roster、存活列表和胜者。
//!
//! [`WorldArena`] 保存索引，实体本体与数值由 [`EntityArena`] 保存。
//! `round_order`、`team_roster` 与 `team_alive` 各有生命周期，死亡、复活和召唤通过
//! Runtime 的对应效果同时维护实体与视图。输入队伍由 runner 记录，学习胜者标签
//! 使用输入队伍映射，运行时 team 表达当前机制队伍。

use crate::runtime::entity::{EntityArena, EntityIdx};

/// 战斗世界的索引视图：行动顺序、各队 roster、存活列表与胜者判定。
///
/// 只保存索引，实体本体与数值由 [`EntityArena`] 保存。
#[derive(Debug, Clone)]
pub struct WorldArena {
    round_order: Vec<EntityIdx>,
    team_roster: Vec<Vec<EntityIdx>>,
    team_alive: Vec<Vec<EntityIdx>>,
    flat_alive: Vec<EntityIdx>,
    // 纯派生索引：team_alive 中首次出现的位置；usize::MAX 表示未出现。
    alive_team_by_entity: Vec<usize>,
    roster_count: usize,
    alive_group_count: usize,
    round_pos: i32,
    winner_team: Option<usize>,
    winner_declared: bool,
    // 实体扫描保存的胜者可能与存活视图不同，此时也需要重算。
    winner_views_dirty: bool,
    // 仅封闭的内置双队胜率 worker 开启。准备、死亡、复活、召唤都维持同队在 flat_alive 中连续。
    builtin_duel_views: bool,
    // 仅名次采样启用。序号随每次清空递增，复活后再次清空覆盖该队的旧序号。
    eliminations: Option<Box<TeamEliminations>>,
}

#[derive(Debug, Clone, Default)]
struct TeamEliminations {
    sequence: usize,
    last: Vec<usize>,
}

/// 一次只读席位选目暂时移出的其他存活队伍及原有的跨队顺序。
pub struct TargetingView {
    hidden: smallvec::SmallVec<[(usize, Vec<EntityIdx>); 4]>,
    flat: smallvec::SmallVec<[EntityIdx; 16]>,
    groups: usize,
}
impl PartialEq for WorldArena {
    /// 按战斗语义判定相等：比较行动顺序、各队 roster/存活、扁平顺序、存活队计数、游标与胜者状态；
    /// 忽略派生缓存、瞬态 `winner_views_dirty` 和采样用的淘汰记录。
    fn eq(&self, other: &Self) -> bool {
        self.round_order == other.round_order
            && self.team_roster == other.team_roster
            && self.team_alive == other.team_alive
            && self.flat_alive == other.flat_alive
            && self.alive_group_count == other.alive_group_count
            && self.round_pos == other.round_pos
            && self.winner_team == other.winner_team
            && self.winner_declared == other.winner_declared
    }
}

impl Eq for WorldArena {}

impl WorldArena {
    /// 克隆当前索引视图为 `ModelWorld` 快照，供 model_state 导出或外部核对。
    pub fn model_state(&self) -> super::model_state::ModelWorld {
        super::model_state::ModelWorld {
            round_order: self.round_order.clone(),
            team_roster: self.team_roster.clone(),
            team_alive: self.team_alive.clone(),
            flat_alive: self.flat_alive.clone(),
            alive_group_count: self.alive_group_count,
            round_pos: self.round_pos,
            winner_team: self.winner_team,
        }
    }

    /// 从实体表构建初始世界视图，按实体遍历顺序填充行动顺序、各队 roster 与存活列表。
    pub fn from_entities(entities: &EntityArena) -> Self {
        let round_order = entities.iter().map(|(idx, _)| idx).collect();
        let team_count = entities.iter().map(|(_, entity)| entity.runtime.team).max().map_or(0, |team| team + 1);
        let mut team_roster = vec![Vec::new(); team_count];
        let mut team_alive = vec![Vec::new(); team_count];
        let mut flat_alive = Vec::new();
        for (idx, entity) in entities.iter() {
            team_roster[entity.runtime.team].push(idx);
            if !entity.runtime.alive {
                continue;
            }
            team_alive[entity.runtime.team].push(idx);
            flat_alive.push(idx);
        }
        let alive_group_count = team_alive.iter().filter(|team| !team.is_empty()).count();
        let roster_count = team_roster.iter().map(Vec::len).sum();
        let mut world = Self {
            round_order,
            team_roster,
            team_alive,
            flat_alive,
            alive_team_by_entity: Vec::new(),
            roster_count,
            alive_group_count,
            round_pos: -1,
            winner_team: None,
            winner_declared: false,
            winner_views_dirty: alive_group_count == 1,
            eliminations: None,
            builtin_duel_views: false,
        };
        world.rebuild_alive_team_cache(entities.len());
        world
    }

    /// 用给定的初始顺序覆盖世界视图，并在调试构建中断言其与实体表一致。
    pub fn sync_initial_views(
        &mut self,
        entities: &EntityArena,
        round_order: Vec<EntityIdx>,
        team_roster: Vec<Vec<EntityIdx>>,
        team_alive: Vec<Vec<EntityIdx>>,
        flat_alive: Vec<EntityIdx>,
    ) {
        Self::assert_initial_views(entities, &round_order, &team_roster, &team_alive, &flat_alive);

        self.round_order = round_order;
        self.team_roster = team_roster;
        self.team_alive = team_alive;
        self.flat_alive = flat_alive;
        self.finish_initial_views(entities.len());
    }

    /// 复用现有世界视图的向量容量，同步一局新的初始顺序。
    pub fn sync_initial_views_reusing(
        &mut self,
        entities: &EntityArena,
        round_order: &[EntityIdx],
        team_roster: &[Vec<EntityIdx>],
        team_alive: &[Vec<EntityIdx>],
        flat_alive: &[EntityIdx],
    ) {
        Self::assert_initial_views(entities, round_order, team_roster, team_alive, flat_alive);

        Self::clone_slice_reusing(&mut self.round_order, round_order);
        Self::clone_nested_reusing(&mut self.team_roster, team_roster);
        Self::clone_nested_reusing(&mut self.team_alive, team_alive);
        Self::clone_slice_reusing(&mut self.flat_alive, flat_alive);
        self.finish_initial_views(entities.len());
    }

    /// 接收本局的初始视图，把上一局的向量交还给 seed 缓冲区。
    pub fn swap_initial_views(
        &mut self,
        entities: &EntityArena,
        round_order: &mut Vec<EntityIdx>,
        team_roster: &mut Vec<Vec<EntityIdx>>,
        team_alive: &mut Vec<Vec<EntityIdx>>,
        flat_alive: &mut Vec<EntityIdx>,
    ) {
        Self::assert_initial_views(entities, round_order, team_roster, team_alive, flat_alive);
        std::mem::swap(&mut self.round_order, round_order);
        std::mem::swap(&mut self.team_roster, team_roster);
        std::mem::swap(&mut self.team_alive, team_alive);
        std::mem::swap(&mut self.flat_alive, flat_alive);
        self.finish_initial_views(entities.len());
    }

    /// 调试断言：校验初始视图与实体表一致——所有索引存在、队伍归属正确、存活标记匹配。
    #[inline]
    fn assert_initial_views(
        entities: &EntityArena,
        round_order: &[EntityIdx],
        team_roster: &[Vec<EntityIdx>],
        team_alive: &[Vec<EntityIdx>],
        flat_alive: &[EntityIdx],
    ) {
        debug_assert!(round_order.iter().all(|idx| entities.get(*idx).is_some()));
        debug_assert!(team_roster.iter().enumerate().all(|(team, roster)| {
            roster
                .iter()
                .all(|idx| entities.get(*idx).is_some_and(|entity| entity.runtime.team == team))
        }));
        debug_assert!(flat_alive.iter().all(|idx| entities.get(*idx).is_some_and(|entity| entity.runtime.alive)));
        debug_assert!(team_alive.iter().enumerate().all(|(team, alive)| alive.iter().all(|idx| {
            entities
                .get(*idx)
                .is_some_and(|entity| entity.runtime.alive && entity.runtime.team == team)
        })));
    }

    /// 初始视图落地后重算派生字段：存活队计数、alive_team 缓存、roster 计数，并复位游标与胜者；仅一队存活时置脏胜者视图。
    #[inline]
    fn finish_initial_views(&mut self, entity_slots: usize) {
        self.alive_group_count = self.team_alive.iter().filter(|team| !team.is_empty()).count();
        self.rebuild_alive_team_cache(entity_slots);
        self.roster_count = self.team_roster.iter().map(Vec::len).sum();
        self.round_pos = -1;
        self.winner_team = None;
        self.winner_declared = false;
        if let Some(history) = &mut self.eliminations {
            history.sequence = 0;
            history.last.clear();
        }
        // 场前刚按视图统计过存活队，只有恰好一队时需要下次同步补上胜者。
        self.winner_views_dirty = self.alive_group_count == 1;
    }

    /// 复用 target 容量，用 source 内容整体覆盖（先 clear 再 extend）。
    fn clone_slice_reusing<T: Copy>(target: &mut Vec<T>, source: &[T]) {
        target.clear();
        target.extend_from_slice(source);
    }

    /// 复用双层 Vec 容量，把 target 调整到 source 长度后逐层覆盖内层 Vec。
    fn clone_nested_reusing<T: Copy>(target: &mut Vec<Vec<T>>, source: &[Vec<T>]) {
        target.truncate(source.len());
        target.resize_with(source.len(), Vec::new);
        for (target, source) in target.iter_mut().zip(source) {
            Self::clone_slice_reusing(target, source);
        }
    }

    /// 沿行动顺序返回下一个存活实体，跳过空槽与已死亡实体；一轮无可用行动时返回 `None`。
    pub fn next_actor(&mut self, entities: &EntityArena) -> Option<EntityIdx> {
        self.next_round_actor_with(|actor| entities.get(actor).filter(|entity| entity.runtime.alive).map(|_| actor))
    }

    /// 沿行动序列访问第一个可以推进的实体，跳过空槽和已死亡的实体。
    #[inline]
    pub fn next_round_actor_with<T>(&mut self, mut visit: impl FnMut(EntityIdx) -> Option<T>) -> Option<T> {
        let len = self.round_order.len() as i32;
        for _ in 0..len {
            let next = self.round_pos + 1;
            self.round_pos = if (0..len).contains(&next) {
                next
            } else if next == len {
                0
            } else {
                next.rem_euclid(len)
            };
            let actor = self.round_order[self.round_pos as usize];
            if let Some(result) = visit(actor) {
                #[cfg(not(feature = "no_debug"))]
                if crate::debug::debug_tick_order().is_some() {
                    eprintln!(
                        "[runtime_tick_order] round_pos={} actor={} order={:?}",
                        self.round_pos,
                        actor.0,
                        self.round_order.iter().map(|idx| idx.0).collect::<Vec<_>>()
                    );
                }
                return Some(result);
            }
        }
        None
    }

    /// 在一份不变的行动序列内推进多个 tick。空槽和已死亡实体不占预算。
    #[cfg(feature = "no_debug")]
    pub(super) fn advance_round_ticks<T>(
        &mut self,
        mut ticks: usize,
        mut visit: impl FnMut(EntityIdx) -> Option<std::ops::ControlFlow<T>>,
    ) -> Option<T> {
        use std::ops::ControlFlow;

        let len = self.round_order.len() as i32;
        if len <= 0 || ticks == 0 {
            return None;
        }
        let next = self.round_pos + 1;
        let mut pos = if (0..len).contains(&next) {
            next
        } else if next == len {
            0
        } else {
            next.rem_euclid(len)
        };
        let mut skipped = 0;
        loop {
            self.round_pos = pos;
            match visit(self.round_order[pos as usize]) {
                Some(ControlFlow::Break(result)) => return Some(result),
                Some(ControlFlow::Continue(())) => {
                    ticks -= 1;
                    if ticks == 0 {
                        return None;
                    }
                    skipped = 0;
                }
                None => {
                    skipped += 1;
                    if skipped == len {
                        return None;
                    }
                }
            }
            pos += 1;
            if pos == len {
                pos = 0;
            }
        }
    }

    /// 返回给定实体在扁平存活列表中遇到的第一个敌对队伍存活实体。
    pub fn first_alive_enemy(&self, actor: EntityIdx, entities: &EntityArena) -> Option<EntityIdx> {
        self.first_alive_enemy_from_team(entities.get(actor)?.runtime.team, entities)
    }

    /// 行动者已读出队伍时，直接按同一扁平次序查找敌人。
    pub fn first_alive_enemy_from_team(&self, actor_team: usize, entities: &EntityArena) -> Option<EntityIdx> {
        if self.builtin_duel_views && actor_team < 2 {
            return self.team_alive[actor_team ^ 1].first().copied();
        }
        self.flat_alive
            .iter()
            .copied()
            .find(|idx| entities.get(*idx).is_some_and(|entity| entity.runtime.team != actor_team))
    }

    /// 把实体追加到行动顺序末尾（不去重）。
    pub fn append_round_actor(&mut self, actor: EntityIdx) { self.round_order.push(actor); }

    /// 登记一个召唤生成的实体：加入 team_roster、行动顺序与存活列表。
    pub fn add_spawned_alive(&mut self, actor: EntityIdx, team: usize) {
        if self.team_roster.len() <= team {
            self.team_roster.resize_with(team + 1, Vec::new);
        }
        if !self.team_roster[team].contains(&actor) {
            self.team_roster[team].push(actor);
            self.roster_count += 1;
        }
        self.append_round_actor(actor);
        self.revive_alive(actor, team);
    }

    /// 从行动顺序移除实体并相应调整游标；返回是否确实发生了移除。
    pub fn remove_round_actor(&mut self, actor: EntityIdx) -> bool {
        let Some(pos) = self.round_order.iter().position(|idx| *idx == actor) else {
            return false;
        };
        #[cfg(not(feature = "no_debug"))]
        let debug_order = crate::debug::debug_tick_order().is_some();
        #[cfg(not(feature = "no_debug"))]
        if debug_order {
            eprintln!(
                "[runtime_round_remove:before] actor={} idx={} round_pos={} order={:?}",
                actor.0,
                pos,
                self.round_pos,
                self.round_order.iter().map(|idx| idx.0).collect::<Vec<_>>()
            );
        }
        if pos as i32 >= self.round_pos {
            self.round_pos -= 1;
        }
        self.round_order.remove(pos);
        if self.round_order.is_empty() {
            self.round_pos = -1;
        }
        #[cfg(not(feature = "no_debug"))]
        if debug_order {
            eprintln!(
                "[runtime_round_remove:after] actor={} round_pos={} order={:?}",
                actor.0,
                self.round_pos,
                self.round_order.iter().map(|idx| idx.0).collect::<Vec<_>>()
            );
        }
        true
    }

    /// 把实体重新加入行动顺序；已在顺序中则返回 `false`。
    pub fn revive_round_actor(&mut self, actor: EntityIdx) -> bool {
        if self.round_order.contains(&actor) {
            return false;
        }
        self.round_order.push(actor);
        true
    }

    /// 找不到行动者时按原版语义让游标继续后退（用 -1 参与比较）。
    pub fn repeat_round_actor_removal(&mut self) {
        // 原版找不到行动者时用 -1 参与游标比较。
        if self.round_pos < 0 {
            self.round_pos -= 1;
        }
    }

    /// 返回当前行动顺序切片。
    pub fn round_order(&self) -> &[EntityIdx] { &self.round_order }

    /// 返回 legacy `WorldState::all_plr_len()` 对应的世界 roster 实体数。
    /// 已死亡实体仍保留在 roster 中，EntityArena 的空 ID 槽则不计入。
    pub fn roster_entity_count(&self) -> usize { self.roster_count }

    /// 返回当前行动游标位置；`-1` 表示尚未开始或行动顺序为空。
    pub const fn round_position(&self) -> i32 { self.round_pos }

    /// 返回指定队的完整 roster 切片（含已死亡实体）；队索引越界返回 `None`。
    pub fn team_roster(&self, team: usize) -> Option<&[EntityIdx]> { self.team_roster.get(team).map(Vec::as_slice) }

    /// 返回指定队的存活实体切片；队索引越界返回 `None`。
    pub fn team_alive(&self, team: usize) -> Option<&[EntityIdx]> { self.team_alive.get(team).map(Vec::as_slice) }

    /// 从当前时刻记录全队离场的次序。复用战场时，新一局自动从零开始。
    pub fn track_team_eliminations(&mut self) { self.eliminations.get_or_insert_with(Default::default); }

    /// 该运行时队伍最后一次被清空的序号，从 1 起算；未发生或未开启记录时为 0。
    pub fn last_team_elimination(&self, team: usize) -> usize {
        self.eliminations
            .as_ref()
            .and_then(|history| history.last.get(team))
            .copied()
            .unwrap_or(0)
    }

    /// 仅供目标预选使用的双队视图；不提交到真实战场，也不推进战斗。
    pub fn targeting_duel(&self, actor_team: usize, target_team: usize) -> Self {
        let mut view = self.clone();
        for (team, alive) in view.team_alive.iter_mut().enumerate() {
            if team != actor_team && team != target_team {
                alive.clear();
            }
        }
        view.flat_alive.retain(|id| view.team_alive.iter().any(|team| team.contains(id)));
        view.alive_group_count = view.team_alive.iter().filter(|team| !team.is_empty()).count();
        view.winner_views_dirty = true;
        view
    }

    /// 在当前战场内短暂切到双队只读视图，只移动其他队的存活列表。调用方选目后恢复。
    pub fn begin_targeting_duel(&mut self, actor: usize, target: usize) -> TargetingView {
        let mut view = TargetingView {
            hidden: smallvec::SmallVec::new(),
            flat: smallvec::SmallVec::new(),
            groups: self.alive_group_count,
        };
        let mut visible = 0;
        for (i, team) in self.team_alive.iter_mut().enumerate() {
            if team.is_empty() {
                continue;
            }
            if i == actor || i == target {
                visible += 1;
            } else {
                view.hidden.push((i, std::mem::take(team)));
            }
        }
        if !view.hidden.is_empty() {
            view.flat.extend_from_slice(&self.flat_alive);
            let first = self.team_alive.get(actor).map_or(&[][..], Vec::as_slice);
            let second = self.team_alive.get(target).map_or(&[][..], Vec::as_slice);
            self.flat_alive.retain(|id| first.contains(id) || second.contains(id));
        }
        self.alive_group_count = visible;
        view
    }
    /// 归还 [`Self::begin_targeting_duel`] 暂时移出的队伍存活列表与跨队顺序。
    pub fn end_targeting_duel(&mut self, view: TargetingView) {
        self.alive_group_count = view.groups;
        if view.hidden.is_empty() {
            return;
        }
        self.flat_alive.clear();
        self.flat_alive.extend_from_slice(&view.flat);
        for (index, team) in view.hidden {
            self.team_alive[index] = team;
        }
    }

    /// 返回跨队扁平存活顺序切片。
    pub fn flat_alive(&self) -> &[EntityIdx] { &self.flat_alive }

    pub fn use_builtin_duel_views(&mut self, _batch: super::batch::BuiltinWinRateBatch) { self.builtin_duel_views = true; }

    pub const fn uses_builtin_duel_views(&self) -> bool { self.builtin_duel_views }

    /// 直接从双队存活列表取得抽样的排除区间。整队消灭后再复活时，两队的前后顺序可能翻转。
    #[inline]
    pub fn builtin_duel_ally_span(&self, team: usize) -> Option<crate::rc4::PickSkipRange> {
        if !self.builtin_duel_views {
            return None;
        }
        let allies = self.team_alive(team).unwrap_or_default();
        let start = if self.flat_alive.first() == allies.first() {
            0
        } else {
            self.flat_alive.len() - allies.len()
        };
        Some((start..start + allies.len()).collect())
    }

    /// 返回按 legacy 语义维护的存活队伍计数；队伍被清空后复活不会补回该计数。
    pub fn alive_group_count(&self) -> usize { self.alive_group_count }

    /// 返回包含给定实体的存活队伍长度；实体不在任何存活队时返回 `0`。
    pub fn alive_group_len_containing(&self, actor: EntityIdx) -> usize {
        if let Some(&team) = self.alive_team_by_entity.get(actor.0 as usize) {
            return self.team_alive.get(team).map_or(0, Vec::len);
        }
        self.team_alive.iter().find(|team| team.contains(&actor)).map_or(0, Vec::len)
    }

    /// 全量重建 `alive_team_by_entity` 缓存：清空并扩展到实体数、填 `usize::MAX` 后再从 team_alive 填充。
    fn rebuild_alive_team_cache(&mut self, entity_slots: usize) {
        self.alive_team_by_entity.clear();
        self.alive_team_by_entity.resize(entity_slots, usize::MAX);
        self.fill_alive_team_cache_from(0);
    }

    /// 从 start 起的实体，按其在 team_alive 中首次出现的队伍号写入缓存（取最小值）。
    fn fill_alive_team_cache_from(&mut self, start: usize) {
        for (team, alive) in self.team_alive.iter().enumerate() {
            for actor in alive {
                let index = actor.0 as usize;
                if index >= start
                    && let Some(cached) = self.alive_team_by_entity.get_mut(index)
                {
                    *cached = (*cached).min(team);
                }
            }
        }
    }

    /// 更新复活实体的队伍缓存：索引在缓存范围内就地取最小值；稀疏越界时仅在缺口 <64 才扩容并回填已覆盖范围。
    fn cache_revived_actor(&mut self, actor: EntityIdx, team: usize) {
        let index = actor.0 as usize;
        if let Some(cached) = self.alive_team_by_entity.get_mut(index) {
            *cached = (*cached).min(team);
        } else {
            let previous_len = self.alive_team_by_entity.len();
            // 常规 spawn 有界扩容；极稀疏公开 ID 沿用扫描，不引入巨额分配。
            if index.saturating_sub(previous_len) < 64 {
                self.alive_team_by_entity.resize(index + 1, usize::MAX);
                // 新覆盖范围可能已有实体，不能只填本次复活者。
                self.fill_alive_team_cache_from(previous_len);
            }
        }
    }

    /// 把实体重新加入存活视图，插在同队最后一个存活实体之后，并维护扁平顺序与派生缓存。
    pub fn revive_alive(&mut self, actor: EntityIdx, team: usize) {
        if self.flat_alive.contains(&actor) {
            return;
        }
        let new_team = self.team_alive.len() <= team;
        if self.team_alive.len() <= team {
            self.team_alive.resize_with(team + 1, Vec::new);
        }
        let last_teammate_pos = self.team_alive[team]
            .iter()
            .rev()
            .find_map(|idx| self.flat_alive.iter().position(|alive| alive == idx));
        self.winner_views_dirty |= self.team_alive[team].is_empty();
        self.team_alive[team].push(actor);
        self.cache_revived_actor(actor, team);
        if let Some(pos) = last_teammate_pos {
            self.flat_alive.insert(pos + 1, actor);
        } else {
            self.flat_alive.push(actor);
        }
        if new_team {
            self.alive_group_count += 1;
        }
    }

    /// 从存活视图移除实体，同步扁平顺序、队伍列表与存活队计数；返回此前是否在扁平存活中。
    pub fn remove_alive(&mut self, actor: EntityIdx, team: usize) -> bool {
        let was_flat_alive = if let Some(pos) = self.flat_alive.iter().position(|idx| *idx == actor) {
            self.flat_alive.remove(pos);
            true
        } else {
            false
        };
        if let Some(team_alive) = self.team_alive.get_mut(team) {
            let was_team_alive = team_alive.contains(&actor);
            team_alive.retain(|idx| *idx != actor);
            if was_team_alive && team_alive.is_empty() {
                self.winner_views_dirty = true;
                self.alive_group_count = self.alive_group_count.saturating_sub(1);
                if let Some(history) = &mut self.eliminations {
                    if history.last.len() <= team {
                        history.last.resize(team + 1, 0);
                    }
                    history.sequence += 1;
                    history.last[team] = history.sequence;
                }
            }
        }
        if let Some(cached) = self.alive_team_by_entity.get_mut(actor.0 as usize) {
            // 错队删除或重复视图可能仍在别队保留实体，必须重找首次匹配。
            *cached = self.team_alive.iter().position(|alive| alive.contains(&actor)).unwrap_or(usize::MAX);
        }
        was_flat_alive
    }

    /// 标记实体死亡：移出存活视图与行动顺序；返回此前是否存活。
    pub fn mark_dead(&mut self, actor: EntityIdx, team: usize) -> bool {
        let was_alive = self.remove_alive(actor, team);
        self.remove_round_actor(actor);
        was_alive
    }

    /// 通过扫描实体表判定唯一存活队伍；仍有多个队存活时返回 `None`。已声明胜者后返回缓存结果。
    pub fn sync_winner(&mut self, entities: &EntityArena) -> Option<usize> {
        if self.winner_declared {
            return self.winner_team;
        }
        self.winner_views_dirty = true;
        let mut alive_team = None;
        for (_, entity) in entities.iter() {
            if !entity.runtime.alive {
                continue;
            }
            match alive_team {
                None => alive_team = Some(entity.runtime.team),
                Some(team) if team == entity.runtime.team => {}
                Some(_) => {
                    self.winner_team = None;
                    return None;
                }
            }
        }
        self.winner_team = alive_team;
        self.winner_team
    }

    /// 使用战斗过程中持续维护的存活视图判定胜者。
    ///
    /// prepared 批量路径的死亡、复活和召唤都会同步更新 `team_alive`，因此无需在
    /// 每个行动前后重新扫描完整实体表；普通可交互路径仍保留 `sync_winner` 的防御性扫描。
    ///
    /// 判据必须按 `team_alive` 的非空槽位数来数，不能复用 `alive_group_count`：后者保留
    /// legacy 语义，队伍被清空后复活不会把计数加回来（见 [`Self::revive_alive`]），
    /// 直接用它判胜会把“某队被清空又被复活”的残局误判为已经分出胜负。
    pub fn sync_winner_from_alive_views(&mut self) -> Option<usize> {
        if self.winner_views_dirty && !self.winner_declared {
            self.recompute_winner_from_alive_views();
        }
        self.winner_team
    }

    /// 冷路径：按 team_alive 非空槽位数重算胜者，仅当恰好一队存活时锁定胜者，并清除脏标记。
    #[cold]
    #[inline(never)]
    fn recompute_winner_from_alive_views(&mut self) {
        let mut alive_teams = self.team_alive.iter().enumerate().filter(|(_, alive)| !alive.is_empty());
        self.winner_team = alive_teams.next().and_then(|(first, _)| alive_teams.next().is_none().then_some(first));
        self.winner_views_dirty = false;
    }

    /// 返回当前判定的胜者队伍；尚未分胜负返回 `None`。
    pub fn winner_team(&self) -> Option<usize> { self.winner_team }

    /// 强制判定胜者队伍并锁定，之后的胜者同步返回缓存结果。
    pub fn declare_winner(&mut self, team: usize) {
        self.winner_team = Some(team);
        self.winner_declared = true;
    }

    /// 是否已通过 `declare_winner` 强制锁定胜者。
    pub fn has_declared_winner(&self) -> bool { self.winner_declared }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::{EntityArena, PlayerTemplate};

    #[test]
    fn temporary_target_view_preserves_interleaved_order_and_restores_world() {
        let entities = EntityArena::from_templates(vec![
            PlayerTemplate::new(1, "a", 2, 10, 3),
            PlayerTemplate::new(2, "b", 0, 10, 3),
            PlayerTemplate::new(3, "c", 1, 10, 3),
            PlayerTemplate::new(4, "d", 0, 10, 3),
        ]);
        let mut world = WorldArena::from_entities(&entities);
        let before = world.clone();
        for (actor, target) in [(0, 2), (1, 0), (1, 2), (0, 9)] {
            let expected = before.targeting_duel(actor, target);
            let saved = world.begin_targeting_duel(actor, target);
            assert_eq!(world, expected);
            world.end_targeting_duel(saved);
            assert_eq!(world, before);
        }
    }

    #[test]
    fn entity_winner_scan_does_not_replace_alive_view_result() {
        let mut entities = EntityArena::from_templates(vec![
            PlayerTemplate::new(1, "left", 0, 10, 3),
            PlayerTemplate::new(2, "right", 1, 10, 3),
        ]);
        let mut world = WorldArena::from_entities(&entities);
        assert_eq!(world.sync_winner_from_alive_views(), None);

        entities.get_mut(EntityIdx(0)).unwrap().runtime.alive = false;
        assert_eq!(world.sync_winner(&entities), Some(1));
        assert_eq!(world.sync_winner_from_alive_views(), None);

        world.remove_alive(EntityIdx(0), 0);
        assert_eq!(world.sync_winner_from_alive_views(), Some(1));
        world.revive_alive(EntityIdx(0), 0);
        assert_eq!(world.sync_winner_from_alive_views(), None);
    }

    #[cfg(feature = "no_debug")]
    #[test]
    fn round_ticks_skip_empty_slots_and_keep_cyclic_position() {
        use std::ops::ControlFlow;

        let entities = EntityArena::from_templates(vec![
            PlayerTemplate::new(1, "left", 0, 10, 3),
            PlayerTemplate::new(2, "right", 1, 10, 3),
        ]);
        let mut world = WorldArena::from_entities(&entities);
        world.append_round_actor(EntityIdx(9));
        world.round_pos = -3;
        let mut visited = Vec::new();
        let selected = world.advance_round_ticks(2, |actor| {
            visited.push(actor);
            match actor {
                EntityIdx(0) => Some(ControlFlow::Break(actor)),
                EntityIdx(1) => Some(ControlFlow::Continue(())),
                _ => None,
            }
        });
        assert_eq!(selected, Some(EntityIdx(0)));
        assert_eq!(visited, [EntityIdx(1), EntityIdx(9), EntityIdx(0)]);
        assert_eq!(world.round_position(), 0);

        visited.clear();
        let selected: Option<()> = world.advance_round_ticks(2, |actor| {
            visited.push(actor);
            None
        });
        assert_eq!(selected, None);
        assert_eq!(visited, [EntityIdx(1), EntityIdx(9), EntityIdx(0)]);
        assert_eq!(world.round_position(), 0);
    }

    #[test]
    fn world_initializes_alive_views_in_team_order() {
        let entities = EntityArena::from_templates(vec![
            PlayerTemplate::new(1, "left", 0, 10, 3),
            PlayerTemplate::new(2, "right", 1, 10, 3),
            PlayerTemplate::new(3, "ally", 0, 10, 3),
        ]);
        let world = WorldArena::from_entities(&entities);

        assert_eq!(world.round_order(), &[EntityIdx(0), EntityIdx(1), EntityIdx(2)]);
        assert_eq!(world.team_roster(0), Some([EntityIdx(0), EntityIdx(2)].as_slice()));
        assert_eq!(world.team_roster(1), Some([EntityIdx(1)].as_slice()));
        assert_eq!(world.team_alive(0), Some([EntityIdx(0), EntityIdx(2)].as_slice()));
        assert_eq!(world.team_alive(1), Some([EntityIdx(1)].as_slice()));
        assert_eq!(world.flat_alive(), &[EntityIdx(0), EntityIdx(1), EntityIdx(2)]);
        assert_eq!(world.alive_group_count(), 2);
    }

    #[test]
    fn world_reports_alive_group_len_containing_entity() {
        let entities = EntityArena::from_templates(vec![
            PlayerTemplate::new(1, "left", 0, 10, 3),
            PlayerTemplate::new(2, "right", 1, 10, 3),
            PlayerTemplate::new(3, "ally", 0, 10, 3),
        ]);
        let mut world = WorldArena::from_entities(&entities);

        assert_eq!(world.alive_group_len_containing(EntityIdx(0)), 2);
        assert_eq!(world.alive_group_len_containing(EntityIdx(1)), 1);
        assert_eq!(world.alive_group_len_containing(EntityIdx(99)), 0);

        assert!(world.remove_alive(EntityIdx(2), 0));

        assert_eq!(world.alive_group_len_containing(EntityIdx(0)), 1);
        assert_eq!(world.alive_group_len_containing(EntityIdx(2)), 0);
    }

    #[test]
    fn world_sync_initial_views_replaces_seed_sorted_orders() {
        let entities = EntityArena::from_templates(vec![
            PlayerTemplate::new(1, "left", 1, 10, 3),
            PlayerTemplate::new(2, "right", 0, 10, 3),
            PlayerTemplate::new(3, "ally", 1, 10, 3),
        ]);
        let mut world = WorldArena::from_entities(&entities);

        world.sync_initial_views(
            &entities,
            vec![EntityIdx(2), EntityIdx(0), EntityIdx(1)],
            vec![vec![EntityIdx(1)], vec![EntityIdx(2), EntityIdx(0)]],
            vec![vec![EntityIdx(1)], vec![EntityIdx(2), EntityIdx(0)]],
            vec![EntityIdx(1), EntityIdx(2), EntityIdx(0)],
        );

        assert_eq!(world.round_order(), &[EntityIdx(2), EntityIdx(0), EntityIdx(1)]);
        assert_eq!(world.team_roster(0), Some([EntityIdx(1)].as_slice()));
        assert_eq!(world.team_roster(1), Some([EntityIdx(2), EntityIdx(0)].as_slice()));
        assert_eq!(world.team_alive(0), Some([EntityIdx(1)].as_slice()));
        assert_eq!(world.team_alive(1), Some([EntityIdx(2), EntityIdx(0)].as_slice()));
        assert_eq!(world.flat_alive(), &[EntityIdx(1), EntityIdx(2), EntityIdx(0)]);
        assert_eq!(world.alive_group_count(), 2);
    }

    #[test]
    fn world_appends_spawned_actor_to_round_and_alive_views() {
        let entities = EntityArena::from_templates(vec![PlayerTemplate::new(1, "left", 0, 10, 3)]);
        let mut world = WorldArena::from_entities(&entities);

        world.add_spawned_alive(EntityIdx(1), 0);

        assert_eq!(world.round_order(), &[EntityIdx(0), EntityIdx(1)]);
        assert_eq!(world.team_roster(0), Some([EntityIdx(0), EntityIdx(1)].as_slice()));
        assert_eq!(world.team_alive(0), Some([EntityIdx(0), EntityIdx(1)].as_slice()));
        assert_eq!(world.flat_alive(), &[EntityIdx(0), EntityIdx(1)]);
        assert_eq!(world.alive_group_count(), 1);
    }

    #[test]
    fn world_removes_round_actor_and_keeps_cursor_on_next_actor() {
        let entities = EntityArena::from_templates(vec![
            PlayerTemplate::new(1, "left", 0, 10, 3),
            PlayerTemplate::new(2, "middle", 1, 10, 3),
            PlayerTemplate::new(3, "right", 2, 10, 3),
        ]);
        let mut world = WorldArena::from_entities(&entities);

        assert_eq!(world.next_actor(&entities), Some(EntityIdx(0)));
        assert!(world.remove_round_actor(EntityIdx(0)));
        assert_eq!(world.round_order(), &[EntityIdx(1), EntityIdx(2)]);
        assert_eq!(world.next_actor(&entities), Some(EntityIdx(1)));
    }

    #[test]
    fn world_revives_round_actor_by_entity_order_without_duplicates() {
        let entities = EntityArena::from_templates(vec![
            PlayerTemplate::new(1, "left", 0, 10, 3),
            PlayerTemplate::new(2, "middle", 1, 10, 3),
            PlayerTemplate::new(3, "right", 2, 10, 3),
        ]);
        let mut world = WorldArena::from_entities(&entities);

        assert!(world.remove_round_actor(EntityIdx(1)));
        assert_eq!(world.round_order(), &[EntityIdx(0), EntityIdx(2)]);
        assert!(world.revive_round_actor(EntityIdx(1)));
        assert!(!world.revive_round_actor(EntityIdx(1)));
        assert_eq!(world.round_order(), &[EntityIdx(0), EntityIdx(2), EntityIdx(1)]);
    }

    #[test]
    fn world_removing_future_actor_matches_legacy_round_pos_adjustment() {
        let entities = EntityArena::from_templates(vec![
            PlayerTemplate::new(1, "left", 0, 10, 3),
            PlayerTemplate::new(2, "middle", 1, 10, 3),
            PlayerTemplate::new(3, "right", 2, 10, 3),
        ]);
        let mut world = WorldArena::from_entities(&entities);

        assert_eq!(world.next_actor(&entities), Some(EntityIdx(0)));
        assert!(world.remove_round_actor(EntityIdx(1)));
        assert_eq!(world.round_order(), &[EntityIdx(0), EntityIdx(2)]);
        assert_eq!(world.next_actor(&entities), Some(EntityIdx(0)));
    }

    #[test]
    fn world_revives_alive_after_last_team_member_in_flat_order() {
        let entities = EntityArena::from_templates(vec![
            PlayerTemplate::new(1, "left", 0, 10, 3),
            PlayerTemplate::new(2, "enemy", 1, 10, 3),
            PlayerTemplate::new(3, "ally", 0, 10, 3),
        ]);
        let mut world = WorldArena::from_entities(&entities);

        assert!(world.remove_alive(EntityIdx(2), 0));
        assert_eq!(world.flat_alive(), &[EntityIdx(0), EntityIdx(1)]);
        world.revive_alive(EntityIdx(2), 0);

        assert_eq!(world.team_alive(0), Some([EntityIdx(0), EntityIdx(2)].as_slice()));
        assert_eq!(world.flat_alive(), &[EntityIdx(0), EntityIdx(2), EntityIdx(1)]);
        assert_eq!(world.alive_group_count(), 2);
    }

    #[test]
    fn world_remove_alive_updates_team_flat_and_group_count() {
        let entities = EntityArena::from_templates(vec![
            PlayerTemplate::new(1, "left", 0, 10, 3),
            PlayerTemplate::new(2, "right", 1, 10, 3),
        ]);
        let mut world = WorldArena::from_entities(&entities);

        assert!(world.remove_alive(EntityIdx(1), 1));

        assert_eq!(world.team_roster(1), Some([EntityIdx(1)].as_slice()));
        assert_eq!(world.team_alive(1), Some([].as_slice()));
        assert_eq!(world.flat_alive(), &[EntityIdx(0)]);
        assert_eq!(world.alive_group_count(), 1);
    }

    #[test]
    fn world_revive_does_not_restore_legacy_alive_group_count() {
        let entities = EntityArena::from_templates(vec![
            PlayerTemplate::new(1, "left", 0, 10, 3),
            PlayerTemplate::new(2, "right", 1, 10, 3),
        ]);
        let mut world = WorldArena::from_entities(&entities);

        assert!(world.remove_alive(EntityIdx(1), 1));
        world.revive_alive(EntityIdx(1), 1);

        assert_eq!(world.team_alive(1), Some([EntityIdx(1)].as_slice()));
        assert_eq!(world.alive_group_count(), 1);
    }

    /// 队伍被清空后复活会让 `alive_group_count` 残留，胜者判定不能依赖该计数。
    #[test]
    fn world_alive_view_winner_ignores_stale_group_count_after_revive() {
        let mut entities = EntityArena::from_templates(vec![
            PlayerTemplate::new(1, "wiped", 0, 10, 3),
            PlayerTemplate::new(2, "reviver-owner", 1, 10, 3),
            PlayerTemplate::new(3, "bystander", 2, 10, 3),
        ]);
        let mut world = WorldArena::from_entities(&entities);

        // 队伍 0 被清空：计数 3 -> 2。
        entities.get_mut(EntityIdx(0)).unwrap().runtime.alive = false;
        assert!(world.remove_alive(EntityIdx(0), 0));
        assert_eq!(world.alive_group_count(), 2);
        // 复活不会补回计数，仍是 2。
        entities.get_mut(EntityIdx(0)).unwrap().runtime.alive = true;
        world.revive_alive(EntityIdx(0), 0);
        assert_eq!(world.alive_group_count(), 2);

        // 队伍 1 被清空：计数 2 -> 1，但实际存活的是队伍 0 与队伍 2。
        entities.get_mut(EntityIdx(1)).unwrap().runtime.alive = false;
        assert!(world.remove_alive(EntityIdx(1), 1));
        assert_eq!(world.alive_group_count(), 1);

        assert_eq!(world.sync_winner_from_alive_views(), None);
        assert_eq!(world.sync_winner(&entities), None);
    }
}

#[cfg(test)]
mod derived_view_tests {
    use super::*;
    use crate::runtime::PlayerTemplate;

    fn assert_matches_views(world: &WorldArena) {
        assert_eq!(
            world.roster_entity_count(),
            world.team_roster.iter().map(Vec::len).sum::<usize>()
        );
        for actor in (0..80).map(EntityIdx).chain([EntityIdx(u32::MAX)]) {
            let expected = world.team_alive.iter().find(|team| team.contains(&actor)).map_or(0, Vec::len);
            assert_eq!(world.alive_group_len_containing(actor), expected, "actor={actor:?}");
        }
    }

    #[test]
    fn derived_views_track_death_revival_spawn_and_sparse_ids() {
        let entities = EntityArena::from_templates(vec![
            PlayerTemplate::new(1, "first", 0, 10, 3),
            PlayerTemplate::new(2, "second", 1, 10, 3),
            PlayerTemplate::new(3, "third", 0, 10, 3),
        ]);
        let mut world = WorldArena::from_entities(&entities);
        assert_matches_views(&world);
        for mask in 0..8 {
            for (index, team) in [(0, 0), (1, 1), (2, 0)] {
                if mask & (1 << index) == 0 {
                    world.mark_dead(EntityIdx(index), team);
                } else {
                    world.revive_alive(EntityIdx(index), team);
                    world.revive_round_actor(EntityIdx(index));
                }
                assert_matches_views(&world);
            }
        }
        world.add_spawned_alive(EntityIdx(3), 1);
        world.add_spawned_alive(EntityIdx(3), 1);
        assert_eq!(world.roster_entity_count(), 4);
        assert_matches_views(&world);
        let cache_len = world.alive_team_by_entity.len();
        world.revive_alive(EntityIdx(u32::MAX), 1);
        assert_eq!(world.alive_team_by_entity.len(), cache_len);
        assert_matches_views(&world);
        world.remove_alive(EntityIdx(u32::MAX), 1);
        let cloned = world.clone();
        world.remove_alive(EntityIdx(3), 1);
        assert_matches_views(&world);
        assert_matches_views(&cloned);
        assert_eq!(cloned.alive_group_len_containing(EntityIdx(3)), 2);
    }

    #[test]
    fn derived_views_preserve_duplicate_first_match_and_sync_semantics() {
        let entities = EntityArena::from_templates(vec![
            PlayerTemplate::new(1, "first", 0, 10, 3),
            PlayerTemplate::new(2, "second", 1, 10, 3),
        ]);
        let mut world = WorldArena::from_entities(&entities);
        // 错队移除仅删除 flat_alive；公开复活可形成跨队重复，仍取首次匹配。
        world.remove_alive(EntityIdx(1), 0);
        world.revive_alive(EntityIdx(1), 2);
        world.revive_alive(EntityIdx(2), 2);
        assert_eq!(world.alive_group_len_containing(EntityIdx(1)), 1);
        assert_matches_views(&world);
        world.remove_alive(EntityIdx(1), 1);
        assert_eq!(world.alive_group_len_containing(EntityIdx(1)), 2);
        assert_matches_views(&world);
        world.sync_initial_views(
            &entities,
            vec![EntityIdx(0), EntityIdx(1)],
            vec![vec![EntityIdx(0), EntityIdx(0)], vec![EntityIdx(1)]],
            vec![vec![EntityIdx(0), EntityIdx(0)], vec![EntityIdx(1)]],
            vec![EntityIdx(0), EntityIdx(1)],
        );
        assert_eq!(world.alive_group_len_containing(EntityIdx(0)), 2);
        assert_eq!(world.roster_entity_count(), 3);
        assert_matches_views(&world);
        let original = WorldArena::from_entities(&entities);
        world.sync_initial_views_reusing(
            &entities,
            &original.round_order,
            &original.team_roster,
            &original.team_alive,
            &original.flat_alive,
        );
        assert_eq!(world, original);
        assert_matches_views(&world);
        // 覆盖范围是缓存实现细节，不改变世界语义相等性。
        world.alive_team_by_entity.push(usize::MAX);
        assert_eq!(world, original);
        world.add_spawned_alive(EntityIdx(2), 0);
        world.add_spawned_alive(EntityIdx(2), 1);
        assert_eq!(world.roster_entity_count(), 4);
        world.mark_dead(EntityIdx(2), 0);
        assert_eq!(world.roster_entity_count(), 4);
        assert_matches_views(&world);
    }

    #[test]
    fn cache_growth_recovers_previously_uncached_public_entities() {
        let entities = EntityArena::from_templates(vec![]);
        let mut world = WorldArena::from_entities(&entities);
        world.revive_alive(EntityIdx(65), 0);
        world.revive_alive(EntityIdx(63), 1);
        world.revive_alive(EntityIdx(66), 1);
        assert_matches_views(&world);
        assert_eq!(world.alive_group_len_containing(EntityIdx(65)), 1);
    }
}
