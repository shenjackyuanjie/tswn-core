//! # 运行更新帧 (update)
//!
//! 本模块定义战斗过程中产生的事件消息结构体。
//!
//! ## 设计说明
//!
//! 每一次战斗事件（发动技能、造成伤害、角色死亡等）都会生成一个 [`RunUpdate`]，
//! 并被追加到当前回合的 [`RunUpdates`] 集合中。
//!
//! 消息模板中使用三种占位符（与 JS 产物一致）：
//! - `[0]` — 施法者的显示名
//! - `[1]` — 目标的显示名
//! - `[2]` — 参数值（数值 或 多目标 ID 拼接字符串）
//!
//! 调用 [`RunUpdate::msg()`] 可将 caster/target ID 及 param 替换进模板后得到最终字符串。
//!
//! ## 推荐用法
//!
//! ```rust,ignore
//! // 直接使用硬编码字符串（向后兼容）
//! RunUpdate::new("[0]使用[火球术]", caster, target, 1)
//!
//! // 推荐：使用语言包键（便于维护多语言）
//! RunUpdate::new_lang(lang::keys::SKL_FIRE, caster, target, 1)
//! ```

use super::{EntityIdx, PlrId};
use std::borrow::Cow;
#[cfg(feature = "no_debug")]
use std::cell::Cell;
#[cfg(not(feature = "no_debug"))]
use std::sync::atomic::{AtomicU64, Ordering};

/// 可见 update 渲染前的默认等待时间，对齐混淆版 `md5.js` 的 `RunUpdate`。
pub const DEFAULT_DELAY0_MS: i32 = 1000;
/// 传递给下一条可见 update 的默认最小等待时间，对齐混淆版 `md5.js` 的 `RunUpdate`。
pub const DEFAULT_DELAY1_MS: i32 = 100;

/// 全局自增 ID，用于为每批 [`RunUpdates`] 分配唯一标识。
/// 主要用于调试时区分不同回合的更新批次。
#[cfg(not(feature = "no_debug"))]
static RUN_UPDATES_ID: AtomicU64 = AtomicU64::new(1);

#[cfg(feature = "no_debug")]
thread_local! {
    static RUN_UPDATES_ID: Cell<u64> = const { Cell::new(1) };
}

/// 领取下一批 `RunUpdates` 的唯一自增 ID；no_debug 下走线程局部计数器，否则走全局原子计数器。
#[inline]
fn next_run_updates_id() -> u64 {
    #[cfg(feature = "no_debug")]
    {
        RUN_UPDATES_ID.with(|counter| {
            let id = counter.get();
            counter.set(id.wrapping_add(1));
            id
        })
    }

    #[cfg(not(feature = "no_debug"))]
    {
        RUN_UPDATES_ID.fetch_add(1, Ordering::Relaxed)
    }
}

/// 战斗事件类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateType {
    /// 胜负已分（某队伍获胜）。
    Win,
    /// 无实际内容的占位帧（跳过渲染）。
    None,
    /// 换行分隔符，用于战斗日志分段。
    NextLine,
}

/// Legacy runtime 在一次 `main_round` 批次内实际提交的主体行动边界。
///
/// 仅用于 legacy/runtime strict-diff。`amount` 表示行动决策时的基础威力：
/// 默认/强制攻击使用对应攻击属性，技能和状态劫持使用 `0`，避免把后续伤害链
/// 的随机浮动错误地当成 scheduler 决策。
#[cfg(not(feature = "no_debug"))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LegacyActionBoundary {
    pub actor: PlrId,
    pub target: PlrId,
    pub amount: i32,
}

/// 单个事件精确记录的 HP 前后值；展示回放不必从整批快照逆推。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunUpdateHp {
    pub player: PlrId,
    pub before: i32,
    pub after: i32,
}

/// 单条战斗事件消息帧。
///
/// 对应 JS 产物中的 `RunUpdate` 对象，携带：
/// - 消息模板字符串（含占位符 `[0]`/`[1]`/`[2]`）
/// - 施法者与目标的 [`PlrId`]
/// - 分值（用于 UI 评分展示）
/// - 延迟时间（用于 web 端动画）
#[derive(Debug, Clone)]
pub struct RunUpdate {
    /// 纯台词事件；发动、伤害和状态效果均为 false。
    pub dialogue: bool,
    /// 事件分值；超上限吸血时可为负，区别于实际 HP 变化量。
    pub score: i32,
    /// 可选数值参数，对应消息中 `[2]` 的纯数字情形（优先于 targets 列表）。
    pub param: Option<u32>,
    /// 动画延迟 0（毫秒，JS 端使用）。
    pub delay0: i32,
    /// 动画延迟 1（毫秒，JS 端使用）。
    pub delay1: i32,
    /// 消息模板字符串，可包含 `[0]`/`[1]`/`[2]` 占位符。
    pub message: Cow<'static, str>,
    /// 施法者 PlrId（替换 `[0]`）。
    pub caster: PlrId,
    /// 目标 PlrId（替换 `[1]`）。
    pub target: PlrId,
    /// 多目标列表（替换 `[2]`，与 `param` 二选一）。
    pub targets: smallvec::SmallVec<[PlrId; 2]>,
    /// 事件类型标记。
    pub update_type: UpdateType,
    /// 原版无施法者的事件保留旧 `caster` 数值，但在规范回放中投影为 None。
    pub has_caster: bool,
    /// 旧兼容投影是否携带单体目标。
    pub has_target: bool,
    /// 在规范回放中隐藏旧兼容投影仍需要的目标占位值。
    pub hide_replay_target: bool,
    /// 原版群体动画目标（Vite `targets2`），不用于替换占位符 `[2]`。
    pub animation_targets: Option<Box<[PlrId]>>,
    /// 只对需要精确裁切的展示事件取值；普通事件仍按现有规则投影。
    pub hp_changes: Option<Box<[RunUpdateHp]>>,
    /// 是否将目标的精确 HP 变化同时投影为原版的对象形伤害参数。
    pub has_damage_param: bool,
}

impl RunUpdate {
    /// 标记纯台词，由显示层使用独立背景，不改变结算与计分。
    pub fn as_dialogue(mut self) -> Self {
        self.dialogue = true;
        self
    }

    /// 创建一个空白占位帧（`UpdateType::None`）。
    pub fn new_dummy() -> RunUpdate {
        RunUpdate {
            dialogue: false,
            score: 0,
            param: None,
            delay0: 0,
            delay1: 0,
            message: Cow::Borrowed("\n"),
            caster: 0,
            target: 0,
            targets: smallvec::SmallVec::new(),
            update_type: UpdateType::None,
            has_caster: true,
            has_target: true,
            hide_replay_target: false,
            animation_targets: None,
            hp_changes: None,
            has_damage_param: false,
        }
    }

    /// 创建一个换行分隔帧（`UpdateType::NextLine`）。
    ///
    /// 用于在战斗日志中插入视觉换行，对应 JS 的 `RunUpdate_init(null, ...)` 形式。
    pub fn new_newline() -> RunUpdate {
        RunUpdate {
            dialogue: false,
            score: 0,
            param: None,
            delay0: 0,
            delay1: 0,
            message: Cow::Borrowed("\n"),
            caster: 0,
            target: 0,
            targets: smallvec::SmallVec::new(),
            update_type: UpdateType::NextLine,
            has_caster: false,
            has_target: false,
            hide_replay_target: false,
            animation_targets: None,
            hp_changes: None,
            has_damage_param: false,
        }
    }

    /// 创建一条标准事件消息帧。
    ///
    /// # 参数
    /// - `msg`：消息模板（可含 `[0]`/`[1]`/`[2]` 占位符），也可直接传入已展开的字符串。
    /// - `caster`：施法者 ID（替换 `[0]`）。
    /// - `target`：目标 ID（替换 `[1]`）。
    /// - `score`：UI 显示分值。
    pub fn new(msg: impl Into<Cow<'static, str>>, caster: PlrId, target: PlrId, score: i32) -> Self {
        RunUpdate {
            dialogue: false,
            score,
            param: None,
            delay0: DEFAULT_DELAY0_MS,
            delay1: DEFAULT_DELAY1_MS,
            message: msg.into(),
            caster,
            target,
            targets: smallvec::SmallVec::new(),
            update_type: UpdateType::None,
            has_caster: true,
            has_target: true,
            hide_replay_target: false,
            animation_targets: None,
            hp_changes: None,
            has_damage_param: false,
        }
    }

    /// 从语言包键创建一条事件消息帧。
    ///
    /// 内部调用 [`crate::runtime::lang::get_lang`] 查找对应的中文模板字符串，
    /// 再转交 [`RunUpdate::new`] 构造。若键不存在，消息为空字符串。
    ///
    /// # 参数
    /// - `key`：语言包键名，建议使用 [`crate::runtime::lang::keys`] 中定义的常量。
    /// - `caster`：施法者 ID。
    /// - `target`：目标 ID。
    /// - `score`：UI 显示分值。
    ///
    /// # 示例
    ///
    /// ```rust,ignore
    /// use tswn_core::runtime::update::RunUpdate;
    /// use tswn_core::runtime::lang::keys;
    ///
    /// let upd = RunUpdate::new_lang(keys::SKL_FIRE, caster_id, target_id, 1);
    /// // upd.message == "[0]使用[火球术]"
    /// ```
    pub fn new_lang(key: &str, caster: PlrId, target: PlrId, score: i32) -> Self {
        Self::new(crate::runtime::lang::get_lang(key), caster, target, score)
    }

    /// 回放中的真实施法者；旧消费者仍可读取 `caster`。
    pub fn caster_id(&self) -> Option<PlrId> {
        (self.has_caster && self.update_type != UpdateType::NextLine).then_some(self.caster)
    }

    /// 旧兼容投影的可空目标；规范回放使用 `replay_target_id`。
    pub fn target_id(&self) -> Option<PlrId> { self.has_target.then_some(self.target) }

    /// 规范回放中的真实单体目标。
    pub fn replay_target_id(&self) -> Option<PlrId> { (self.has_target && !self.hide_replay_target).then_some(self.target) }

    /// 隐藏规范回放中的单体目标；旧兼容投影 `target_id` 仍可见。
    pub fn without_replay_target(mut self) -> Self {
        self.hide_replay_target = true;
        self
    }

    /// 清除“有真实施法者”标记，使 `caster_id` 返回 `None`；legacy `caster` 字段仍可读。
    pub fn without_caster(mut self) -> Self {
        self.has_caster = false;
        self
    }

    /// 收集多目标动画目标并顺带隐藏单体回放目标（多目标动画不暴露单一 replay target）。
    pub fn with_animation_targets(mut self, targets: impl ExactSizeIterator<Item = PlrId>) -> Self {
        self.animation_targets = Some(targets.collect());
        self.without_replay_target()
    }

    /// 记录一次处决/致死伤害：置位伤害参数标记，并为目标登记 before→0 的生命变化。
    pub fn with_execution_damage(mut self, before: i32) -> Self {
        self.has_damage_param = true;
        let player = self.target;
        self.with_hp_changes([RunUpdateHp {
            player,
            before,
            after: 0,
        }])
    }

    /// 由目标的生命变化反推本次伤害值（before-after，饱和到非负）；无伤害参数或找不到对应变化时返回 `None`。
    pub fn damage_param(&self) -> Option<u32> {
        if !self.has_damage_param {
            return None;
        }
        let hp = self.hp_changes.as_deref()?.iter().find(|change| change.player == self.target)?;
        Some(hp.before.saturating_sub(hp.after).max(0) as u32)
    }

    /// 清除目标存在标记，使 `target_id` 与 `replay_target_id` 都返回 `None`。
    pub fn without_target(mut self) -> Self {
        self.has_target = false;
        self
    }

    /// 将定长生命变化数组装箱存入 `hp_changes`。
    pub fn with_hp_changes<const N: usize>(mut self, changes: [RunUpdateHp; N]) -> Self {
        self.hp_changes = Some(Box::new(changes));
        self
    }

    /// 将消息模板中的占位符替换为实际值，返回最终显示字符串。
    ///
    /// 替换规则：
    /// - `[0]` → `caster` ID 的字符串形式
    /// - `[1]` → `target` ID 的字符串形式
    /// - `[2]` → `param`（若有）的字符串，否则为 `targets` 列表的逗号拼接
    pub fn msg(&self) -> String {
        let mut msg = self.message.to_string();
        msg = msg.replace("[0]", &self.caster.to_string());
        msg = msg.replace("[1]", &self.target.to_string());
        let param_str = if let Some(p) = self.param {
            p.to_string()
        } else {
            self.targets.iter().map(|x| x.to_string()).collect::<Vec<String>>().join(",")
        };
        msg = msg.replace("[2]", &param_str);
        msg
    }
}

/// 单回合内所有事件消息帧的集合容器。
///
/// 一次主 Runtime 回合可能返回空批次；高层会话负责越过这些空回合直到可见帧或终止。
/// 事件按提交顺序保存，不按施法者或类型重新排序。`id` 用于区分批次，
/// 不等于 Runtime 回合号或可见帧号；无帧模式仍保留机制所需的活动标记。
///
/// ## 特殊字段
///
/// `on_update_end` 保存批次结束时待处理的实体 ID，当前由反击机制登记并逐批排空。
/// 排空过程中可再次登记反击，Runtime 以专用保护上限约束反馈链；
/// 它不是所有持续状态的通用计时器，中毒与冰冻通过各自状态 hook 结算。
#[derive(Debug, Clone)]
pub struct RunUpdates {
    /// 批次唯一 ID（自增，从 1 开始）。
    pub id: u64,
    /// 本批次内所有事件帧，按时间顺序排列。
    /// 常规短事件批次内联两帧；长 replay 批次按需扩容，避免无帧批量路径携带过大的栈对象。
    pub updates: smallvec::SmallVec<[RunUpdate; 2]>,
    /// 本批次结束后需要触发 `on_update_end` 回调的玩家列表。
    pub on_update_end: smallvec::SmallVec<[PlrId; 8]>,
    /// 致命伤害登记的陷阱，等死亡及终局判定后再处理。
    pub lethal_traps: Vec<PendingTrap>,
    /// 本批次内实际提交的主体行动边界。
    #[cfg(not(feature = "no_debug"))]
    action_boundaries: smallvec::SmallVec<[LegacyActionBoundary; 1]>,
    /// 是否缓存详细帧内容（benchmark 高速路径可关闭）。
    pub capture_updates: bool,
    /// 本批次是否出现过事件（无论是否缓存详细帧）。
    has_activity: bool,
    /// 无帧模式只保留铁壁判定所需的最后防御事件身份，避免携带完整 replay 帧。
    uncaptured_plain_defense: Option<(PlrId, PlrId)>,
    /// 最后一个换行分隔帧之后是否出现过事件。
    segment_has_activity: bool,
    /// 最后一个换行分隔帧之后是否出现过玩家主体行动。
    segment_has_primary_action: bool,
}

/// 已登记的陷阱触发及需要先完成的阵亡链。
#[derive(Debug, Clone, Copy)]
pub struct PendingTrap {
    pub owner: EntityIdx,
    pub source: EntityIdx,
    pub amount: i32,
    pub wait_for_death: EntityIdx,
}

impl RunUpdates {
    /// 以给定 capture 开关构造空批次并领取新批次 ID，其余字段取初始值。
    #[inline]
    pub fn new_with_capture(capture_updates: bool) -> RunUpdates {
        RunUpdates {
            id: next_run_updates_id(),
            updates: smallvec::SmallVec::new(),
            on_update_end: smallvec::SmallVec::new(),
            lethal_traps: Vec::new(),
            #[cfg(not(feature = "no_debug"))]
            action_boundaries: smallvec::SmallVec::new(),
            capture_updates,
            has_activity: false,
            uncaptured_plain_defense: None,
            segment_has_activity: false,
            segment_has_primary_action: false,
        }
    }

    /// 创建一个新的空批次，分配唯一 `id`。
    pub fn new() -> RunUpdates { Self::new_with_capture(true) }

    /// 创建不缓存详细事件帧的批次（仍可判断是否发生过事件）。
    pub fn new_no_capture() -> RunUpdates { Self::new_with_capture(false) }

    /// 批量调度没有产生行动或事件，推进批次编号即可。
    #[inline]
    pub fn skip_empty_batch() { next_run_updates_id(); }

    /// 清理批次内容，复用分配。
    pub fn reset(&mut self) {
        self.id = next_run_updates_id();
        self.updates.clear();
        self.on_update_end.clear();
        self.lethal_traps.clear();
        #[cfg(not(feature = "no_debug"))]
        self.action_boundaries.clear();
        self.has_activity = false;
        self.uncaptured_plain_defense = None;
        self.segment_has_activity = false;
        self.segment_has_primary_action = false;
    }

    /// 本批次是否发生过有效事件。
    pub fn had_updates(&self) -> bool { self.has_activity }

    /// 返回完整帧模式中最后一条非换行事件。
    ///
    /// `new_no_capture()` 不保留可渲染帧；需要读取战斗语义的钩子应使用
    /// [`Self::last_update_was_plain_defense`]。
    pub fn last_non_newline_update(&self) -> Option<&RunUpdate> {
        self.updates
            .iter()
            .rev()
            .find(|update| !matches!(update.update_type, UpdateType::NextLine))
    }

    /// 最后一条非换行事件是否为指定双方的普通防御帧。
    pub fn last_update_was_plain_defense(&self, caster: PlrId, target: PlrId) -> bool {
        if self.capture_updates {
            self.last_non_newline_update()
                .is_some_and(|update| update.message == "[0][防御]" && update.caster == caster && update.target == target)
        } else {
            self.uncaptured_plain_defense == Some((caster, target))
        }
    }

    /// 当前段落（最后一个换行之后）是否发生过事件。
    pub fn segment_had_updates(&self) -> bool { self.segment_has_activity }

    /// 当前段落（最后一个换行之后）是否包含玩家主体行动。
    pub fn segment_had_primary_action(&self) -> bool { self.segment_has_primary_action }

    /// 标记当前段落开始了玩家主体行动。
    pub fn mark_primary_action(&mut self) {
        self.segment_has_activity = true;
        self.segment_has_primary_action = true;
    }

    /// 记录 legacy 主体行动的结构化边界。
    ///
    /// `new_no_capture()` 的高速路径不会保存该诊断数据。
    #[cfg(not(feature = "no_debug"))]
    pub fn record_action_boundary(&mut self, actor: PlrId, target: PlrId, amount: i32) {
        if self.capture_updates {
            self.action_boundaries.push(LegacyActionBoundary { actor, target, amount });
        }
    }

    /// 返回本批次记录的 legacy 主体行动边界；[`Self::new_no_capture()`] 高速路径下为空。
    #[cfg(not(feature = "no_debug"))]
    pub fn action_boundaries(&self) -> &[LegacyActionBoundary] { &self.action_boundaries }

    /// 追加一个换行分隔帧。
    #[inline]
    pub fn add_newline(&mut self) { self.record_newline(RunUpdate::new_newline); }

    /// 换行只重置当前段落，不能覆盖最后一条非换行的防御身份。
    #[inline]
    fn record_newline(&mut self, build: impl FnOnce() -> RunUpdate) {
        self.has_activity = true;
        self.segment_has_activity = false;
        self.segment_has_primary_action = false;
        if self.capture_updates {
            self.updates.push(build());
        }
    }

    /// 追加已构建的事件帧，保留调用方传入的换行帧内容。
    pub fn add(&mut self, update: RunUpdate) {
        if update.update_type == UpdateType::NextLine {
            self.record_newline(|| update);
        } else {
            if !self.capture_updates {
                self.uncaptured_plain_defense = (update.message == "[0][防御]").then_some((update.caster, update.target));
            }
            self.emit(|| update);
        }
    }

    /// 记录段落活动并按需捕获帧；该入口本身不改动无帧模式的防御身份。
    #[inline]
    pub fn emit(&mut self, build: impl FnOnce() -> RunUpdate) {
        self.has_activity = true;
        self.segment_has_activity = true;
        if self.capture_updates {
            self.updates.push(build());
        }
    }

    /// 延迟构建普通非换行事件。无帧模式仍需清除上一条普通防御标记。
    #[inline]
    pub fn add_with(&mut self, build: impl FnOnce() -> RunUpdate) {
        if !self.capture_updates {
            self.uncaptured_plain_defense = None;
        }
        self.emit(build);
    }

    /// 无帧模式只保存普通防御身份，不构造消息。
    #[inline]
    pub fn add_plain_defense_with(&mut self, caster: PlrId, target: PlrId) {
        if !self.capture_updates {
            self.uncaptured_plain_defense = Some((caster, target));
        }
        self.emit(|| RunUpdate::new("[0][防御]", caster, target, 40));
    }
}

impl Default for RunUpdates {
    fn default() -> Self { Self::new() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(feature = "no_debug"))]
    #[test]
    fn action_boundaries_follow_capture_and_reset_semantics() {
        let mut updates = RunUpdates::new();
        updates.record_action_boundary(1, 2, 37);
        assert_eq!(
            updates.action_boundaries(),
            &[LegacyActionBoundary {
                actor: 1,
                target: 2,
                amount: 37,
            }]
        );

        updates.reset();
        assert!(updates.action_boundaries().is_empty());

        let mut no_capture = RunUpdates::new_no_capture();
        no_capture.record_action_boundary(1, 2, 37);
        assert!(no_capture.action_boundaries().is_empty());
    }

    #[test]
    fn deferred_events_keep_batch_and_segment_semantics_without_building_hidden_frames() {
        for capture in [false, true] {
            let mut updates = RunUpdates::new_with_capture(capture);
            let first = updates.id;
            updates.mark_primary_action();
            updates.add_plain_defense_with(2, 3);
            assert!(updates.segment_had_primary_action());
            updates.add(RunUpdate::new_newline());
            assert!(updates.had_updates());
            assert!(!updates.segment_had_primary_action());
            assert!(!updates.segment_had_updates());
            assert!(updates.last_update_was_plain_defense(2, 3));
            updates.add_with(|| {
                assert!(capture);
                RunUpdate::new("next", 3, 2, 0)
            });
            assert!(updates.segment_had_updates());
            assert!(!updates.last_update_was_plain_defense(2, 3));
            assert_eq!(updates.updates.len(), if capture { 3 } else { 0 });
            assert_eq!(updates.id, first);
            RunUpdates::skip_empty_batch();
            updates.reset();
            assert!(updates.id >= first + 2);
            assert!(!updates.had_updates());
            assert!(!updates.segment_had_updates());
        }
    }

    #[test]
    fn no_capture_keeps_only_plain_defense_semantics_without_frames() {
        let mut updates = RunUpdates::new_no_capture();
        updates.add(RunUpdate::new("[0][防御]", 1, 2, 3));
        updates.add_newline();

        assert!(updates.updates.is_empty());
        assert!(updates.last_update_was_plain_defense(1, 2));
        assert!(!updates.last_update_was_plain_defense(2, 1));

        updates.add(RunUpdate::new("last", 4, 5, 6));
        assert!(!updates.last_update_was_plain_defense(1, 2));

        updates.reset();
        assert!(!updates.last_update_was_plain_defense(1, 2));
    }
}
