use std::borrow::Cow;

use crate::replay_view::ReplayState;
use crate::runtime::{BINDING_COMPLETION_MAX_ROUNDS, PassiveDecision, PlrId};
use serde::Serialize;

/// 面向用户的完整战斗回放选项。
#[derive(Debug, Clone, PartialEq)]
pub struct BattleOptions {
    /// 主动暂停时展示行动前处理后的预览，兼容 Python 手动对战的面板与回合计数。
    /// 默认关闭：增量卡牌会话继续展示尚未提交的回合前状态，药水等效果不会提前消失。
    pub preview_controlled_pause: bool,
    /// 是否对初始输入角色应用同组同 clan 强化，默认开启。
    pub team_upgrades: bool,
    /// 有限的名字评估参数，默认普通 fight 口径。
    pub eval_rq: f64,
    /// 是否在快照中附 PNG Base64；默认关闭以减少计算和载荷。
    ///
    /// 展示会话需要 `png_render` feature，否则请求 true 返回 `UnsupportedOption`；
    /// 模型会话不构造图标，始终忽略此选项。
    pub include_icons: bool,
    /// 正整数的 Runtime 推进回合上限，包含空回合；默认 20,000。
    pub max_rounds: usize,
    /// 是否在快照中附技能熟练度；默认关闭以保持既有载荷与 DTO 形状不变。
    ///
    /// 开启后每个 [`BattlePlayerState`] 都带当前熟练度，等同于每帧多一份技能表。
    pub include_skills: bool,
    /// 由外部驱动的队伍编号；`None` 表示完全自动执行。
    ///
    /// 设定后，该队伍的本体与分身在没有排好的指令时会逼停回放并给出 [`BattleReplay::paused_actor`]，
    /// 召唤物仍按 tswn 规则自动行动。只有 LegacyStep 调度方式支持这种暂停。
    pub controlled_team: Option<usize>,
    /// 由外部驱动的多支队伍；与 [`Self::controlled_team`] 合并去重。
    ///
    /// 列表中所有队伍的本体与分身都会在没有排好的指令时逼停回放。
    pub controlled_teams: Vec<usize>,
    /// 是否允许脚本引用会话创建时还不存在的实体 ID。
    ///
    /// 分身/召唤物会在战斗中途创建，前端按“先有脚本、后出现实体”的方式重放时
    /// 需要打开这个选项；默认关闭以保留“actor 必须已存在”的旧校验。
    pub allow_future_actors: bool,
    /// 被动触发决策脚本，按引擎触发顺序消费。
    pub passive_decisions: Vec<PassiveDecision>,
    /// 是否在被动 hook 处暂停等待玩家决策；关闭时保持原自动行为。
    pub passive_decision_mode: bool,
    /// 是否让召唤物也按玩家指令暂停；预览/日志重建应关闭。
    pub controlled_minions: bool,
    /// 即时对战技能倍率；外部累计概率由调用方计算，核心用于自动护符和垂死。
    pub skill_multiplier: f64,
    /// 开局体力倍率（如 1.25 表示以 125% 体力开场）；只作用于受控队伍。
    pub start_hp_pct: Option<f64>,
}

impl Default for BattleOptions {
    fn default() -> Self {
        Self {
            preview_controlled_pause: false,
            team_upgrades: true,
            eval_rq: crate::namerena::eval_name::DEFAULT_EVAL_RQ,
            include_icons: false,
            max_rounds: BINDING_COMPLETION_MAX_ROUNDS,
            include_skills: false,
            controlled_team: None,
            controlled_teams: Vec::new(),
            allow_future_actors: false,
            passive_decisions: Vec::new(),
            passive_decision_mode: false,
            controlled_minions: false,
            skill_multiplier: 1.0,
            start_hp_pct: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
/// 完整收集同一 [`super::BattleSession`] 的规范回放。
pub struct BattleReplay {
    /// 受控单位把回放逼停时，这里是等待指令的实体 ID；否则为 `None` 且不序列化。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paused_actor: Option<PlrId>,
    pub status: BattleStatus,
    pub stop_reason: BattleStopReason,
    pub rounds_advanced: usize,
    pub frames_emitted: usize,
    pub finished: bool,
    pub truncated: bool,
    pub initial_states: Vec<BattlePlayerState>,
    pub frames: Vec<BattleReplayFrame>,
    pub final_states: Vec<BattlePlayerState>,
    pub winner_ids: Vec<usize>,
    pub winner_team_indices: Vec<usize>,
    pub state_granularity: &'static str,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
/// 面向界面的只读投影；整理角色显示属性、关系和人类可读状态标签。
pub struct BattlePlayerState {
    /// 本场实体 ID；允许预留空洞，适合作为状态映射的主键。
    pub id: usize,
    /// 当前运行时队伍编号。
    pub team_index: usize,
    /// 对应原输入队伍，召唤物按根主人映射。
    pub input_team_index: Option<usize>,
    /// 直接主人实体 ID，无主人时为 None。
    pub owner_id: Option<usize>,
    /// 根来源实体 ID；与直接 owner 可能不同。
    pub root_owner_id: Option<usize>,
    /// 面向兼容接口的身份名，不作为本场主键。
    pub id_name: String,
    /// 名字推导使用的身份键。
    pub id_key_name: String,
    /// 图标生成键；昵称编辑时继续使用此身份键。
    pub icon_key: String,
    /// 展示名，可能与其他实体重复。
    pub display_name: String,
    /// 分身等同名实体的展示序号。
    pub display_index: usize,
    pub base_name: String,
    pub player_type: String,
    pub minion_kind: Option<&'static str>,
    pub icon_png_base64: Option<String>,
    /// 当前体力，死亡状态可能保留非正数。
    pub hp: i32,
    /// 当前模板体力上限，吞噬等机制后可能变化。
    pub max_hp: i32,
    /// 剩余吸收护盾，合计常规蓄盾与 ShieldValue；不含铁壁，死亡时为 0。
    pub shield: i32,
    /// 当前护盾技能熟练度，随吞噬等技能变化更新；不是实际盾值的硬上限。
    pub max_shield: u32,
    pub magic_point: i32,
    pub move_point: i32,
    pub attack: i32,
    pub defense: i32,
    pub speed: i32,
    pub agility: i32,
    pub magic: i32,
    pub resistance: i32,
    pub wisdom: i32,
    pub point: u32,
    pub all_sum: u32,
    pub name_factor: f64,
    pub at_boost: f64,
    pub attract: f64,
    pub frozen: bool,
    /// Runtime 的存活登记标记。
    pub alive: bool,
    /// 当前是否存活且体力大于 0。
    pub active: bool,
    /// 人类可读的状态描述；完整载荷可从机制状态查阅。
    pub status_labels: Vec<String>,
    /// 当前技能熟练度；仅在 [`BattleOptions::include_skills`] 时填充。
    ///
    /// 同名技能只出现一次并取最高等级；分身等派生单位给的是衰减后的值。
    /// 未开启时为空，序列化时省略该键，既有消费者看到的载荷不变。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub skills: Vec<SkillSnapshot>,
    /// 当前主动技能及其行动顺序；仅在 [`BattleOptions::include_skills`] 时填充。
    ///
    /// 顺序与运行时行动扫描一致，前端据此计算“按顺序判定时每个技能实际被选中的概率”。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub active_skills: Vec<SkillSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
/// 单个技能的熟练度投影。
pub struct SkillSnapshot {
    /// 技能导出名，例如 `sklfire`、`summon:sklfire1`；与 overlay 导出的键一致。
    pub export_name: String,
    /// 当前熟练度等级；0 级技能不出现。
    pub level: u32,
}

impl ReplayState for BattlePlayerState {
    /// 取玩家 id。
    fn id(&self) -> PlrId { self.id }

    /// 取当前 HP。
    fn hp(&self) -> i32 { self.hp }

    /// 取最大 HP。
    fn max_hp(&self) -> i32 { self.max_hp }

    /// 是否存活。
    fn alive(&self) -> bool { self.alive }

    /// 取当前护盾值。
    fn shield(&self) -> i32 { self.shield }

    /// 返回设置护盾后的副本：死亡时护盾归零，负数截断为 0。
    fn with_shield(&self, shield: i32) -> Self {
        Self {
            shield: if self.alive { shield.max(0) } else { 0 },
            skills: self.skills.clone(),
            ..self.clone()
        }
    }

    /// 返回设置 HP 与存活状态后的副本，并联动更新 active 与护盾。
    fn with_hp_alive(&self, hp: i32, alive: bool) -> Self {
        Self {
            hp,
            alive,
            active: alive && hp > 0 && !self.frozen,
            shield: if alive { self.shield } else { 0 },
            ..self.clone()
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
/// 一次可见回合的消息、展示行和帧末快照。
pub struct BattleReplayFrame {
    /// 从 0 开始的可见帧索引。
    pub frame_index: usize,
    /// 从 0 开始的 Runtime 回合索引；包含空回合造成的间隔。
    pub round_index: usize,
    pub finished: bool,
    pub winner_ids: Vec<usize>,
    pub updates: Vec<BattleUpdate>,
    pub rows: Vec<BattleReplayRow>,
    pub states: Vec<BattlePlayerState>,
    pub total_delay: i32,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
/// 已执行事件的展示消息；模板、替换文本、参与实体和播放延时分开保存。
pub struct BattleUpdate {
    pub update_type: &'static str,
    pub tone: &'static str,
    pub message_template: String,
    pub message_rendered: String,
    pub caster_id: Option<usize>,
    pub target_id: Option<usize>,
    /// 替换消息占位符 \[2\] 的实体列表，不包含只参与动画的实体。
    pub target_ids: Vec<usize>,
    /// 原版群体动画的有序参与者，不是单体目标。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub animation_target_ids: Option<Vec<usize>>,
    pub param: Option<u32>,
    /// 已经精确采样的原版对象形参数；旧数值 param 保持不变。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub param_payload: Option<BattleUpdateParamPayload>,
    /// 原始事件分，可能为负；网页排行榜另行过滤非正分。
    pub score: i32,
    pub delay0: i32,
    pub delay1: i32,
    pub hp_delta: Option<i32>,
    pub is_win: bool,
    pub is_next_line: bool,
    #[serde(skip)]
    pub legacy_ids: (usize, usize),
    #[serde(skip)]
    pub legacy_hp_delta: Option<i32>,
    #[serde(skip)]
    pub legacy_display: Option<(Cow<'static, str>, i32)>,
}

impl BattleUpdate {
    /// 兼容旧 WASM 数值 ID：缺失单体目标时沿用旧占位口径。
    pub fn legacy_ids(&self) -> (usize, usize) { self.legacy_ids }

    /// 兼容旧 WASM 的文本语气 HP 差值，不混入原版对象形参数。
    pub fn legacy_hp_delta(&self) -> Option<i32> { self.legacy_hp_delta }

    /// 恢复旧 WASM 的消息模板和等待时间，不改变已经渲染的文字。
    pub fn into_legacy_display(mut self) -> Self {
        if let Some((template, delay1)) = self.legacy_display.take() {
            self.message_template = template.into_owned();
            self.delay1 = delay1;
        }
        self
    }
}

/// 原版对象形参数的已精确采样部分。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum BattleUpdateParamPayload {
    Damage { damage: u32 },
}

#[derive(Debug, Clone, PartialEq, Serialize)]
/// 一行展示内容，按 clips 顺序播放。
pub struct BattleReplayRow {
    pub indent: bool,
    pub clips: Vec<BattleReplayClip>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
/// 播放片段及 sidebar 前后值；部分数值由消息与边界快照投影。
pub struct BattleReplayClip {
    /// 毫秒级的播放等待时间。
    pub delay: i32,
    pub color: String,
    pub tone: &'static str,
    pub parts: Vec<BattleReplayTextPart>,
    pub caster_ids: Vec<usize>,
    pub target_ids: Vec<usize>,
    pub sidebar_states: Vec<BattlePlayerState>,
    pub sidebar_previous_states: Vec<BattlePlayerState>,
    pub winner: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
/// 已拆分的文字、玩家引用与数值片段；前端按 player_id 关联实体。
pub struct BattleReplayTextPart {
    pub kind: &'static str,
    pub text: String,
    pub player_id: Option<usize>,
    pub show_hp: bool,
    pub hp_before: i32,
    pub hp_after: i32,
    pub death_effect: bool,
    pub emoji: Option<String>,
}

/// [`BattleOptions`] 的旧名，仅为兼容保留；新代码请改用 [`BattleOptions`]。
#[deprecated(note = "use BattleOptions")]
pub type BattleReplayOptions = BattleOptions;
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
/// 正常会话状态；sticky Runtime failure 使用独立的 is_failed 查询。
pub enum BattleStatus {
    Running,
    Finished,
    Truncated,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[derive(serde::Deserialize)]
/// 回放截断与正常终止原因；`Paused` 只出现在回放里，不是会话的终局。
///
/// Winner 表示胜利，MaxRounds 和 NoProgress 表示安全截断；Paused 表示受控单位
/// 在等指令，此时 `BattleReplay.status` 仍是 running、`finished`/`truncated` 都是 false。
pub enum BattleStopReason {
    Winner,
    MaxRounds,
    NoProgress,
    Paused,
}
#[derive(Debug, Clone, PartialEq, Serialize)]
/// 正常 terminal 结果，包含胜利或截断信息；调用失败通过错误通道处理。
pub struct BattleResult {
    pub status: BattleStatus,
    pub stop_reason: BattleStopReason,
    pub finished: bool,
    pub truncated: bool,
    pub rounds_advanced: usize,
    pub frames_emitted: usize,
    pub winner_ids: Vec<usize>,
    pub winner_team_indices: Vec<usize>,
    pub final_states: Vec<BattlePlayerState>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli_api::CliApiError;

    #[test]
    fn public_enum_values_and_error_codes_are_stable() {
        for (value, expected) in [
            (BattleStatus::Running, "running"),
            (BattleStatus::Finished, "finished"),
            (BattleStatus::Truncated, "truncated"),
        ] {
            assert_eq!(serde_json::to_value(value).unwrap(), expected);
        }
        for (value, expected) in [
            (BattleStopReason::Winner, "winner"),
            (BattleStopReason::MaxRounds, "max_rounds"),
            (BattleStopReason::NoProgress, "no_progress"),
        ] {
            assert_eq!(serde_json::to_value(value).unwrap(), expected);
        }
        for (error, expected) in [
            (CliApiError::InvalidInput("input".into()), "INVALID_INPUT"),
            (CliApiError::InvalidArgument("argument".into()), "INVALID_ARGUMENT"),
            (CliApiError::UnsupportedOption("option".into()), "UNSUPPORTED_OPTION"),
            (CliApiError::RunnerInit("init".into()), "RUNNER_INIT_FAILED"),
            (CliApiError::Runtime("runtime".into()), "RUNTIME_FAILED"),
            (CliApiError::Internal("internal".into()), "INTERNAL_ERROR"),
        ] {
            assert_eq!(error.code().as_str(), expected);
            assert_eq!(serde_json::to_value(error.code()).unwrap(), expected);
            assert!(!error.to_string().is_empty());
        }
    }

    #[test]
    fn battle_options_defaults_match_binding_contract() {
        let options = BattleOptions::default();
        assert_eq!(options.max_rounds, 20_000);
        assert!(!options.include_icons);
        assert_eq!(options.eval_rq, crate::namerena::eval_name::DEFAULT_EVAL_RQ);
    }
}
