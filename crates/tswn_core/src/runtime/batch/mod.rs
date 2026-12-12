//! Runtime 批量评分与胜率执行层。
//!
//! 胜率路径复用 [`PreparedRuntimeRunner`]，每局只重建 seed 相关状态；评分路径的
//! profile 名字每轮都会变化，因此复用 registry 配置并按轮构造 roster。两条路径都
//! 使用不保留逐回合帧的 completion runner，避免 benchmark 热路径积累回放向量。
//! 胜率按小批交错准备初始随机状态，再按原轮次逐场复位和推进战斗。
//!
//! # 轮次、分片与统计
//!
//! 胜率轮次从 0 开始：第 0 轮不附加 seed，后续轮次使用
//! `seed:{PROFILE_START + round}@!`。区间入口按原始 `[start, end)` 编号执行，
//! 不会在每个分片重新从 0 编号；并行调度只影响完成顺序，不改变每轮输入。
//! 评分则以轮次推进数字 profile 名字，并使用空的额外 seed；不要混用这两种编号规则。
//!
//! 每局最多推进 100,000 回合。`total` 计入成功初始化的对局，达到保护上限的局
//! 仍计入 `total` 并累加 `guard_exhausted`；`wins` 按第一输入组与最终胜者 roster
//! 是否相交判定。评分的逐轮初始化失败累加 `errors`，不计入 `total`；
//! 固定阵容胜率的初始化错误直接返回 `Err`。普通入口不逐局计时，`timing` 保持零值。

use std::fmt::Write as _;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::rc4::RC4;
use crate::time::Stopwatch;
use crate::win_rate::{WinRateTiming, resolve_win_rate_workers};

use super::prepared_init::PreparedBattleSeed;
use super::{
    CustomRuntimeImportError, DefaultCustomRuntimeProfileError, PreparedRuntimeRunner, RuntimeRunner, ScoreIdentityBuffer,
    ScoreRosterBuffers, ScoreRoundScratch, SkillLoadout, default_custom_runtime_import_config,
};

mod rank;
mod score_session;
pub use rank::{RankCounts, prepared_rank_counts};
pub use score_session::{SCORE_TEST_TOTAL, ScoreSkillFrequency, ScoreTestError, ScoreTestProgress, ScoreTestSession};

/// 胜率并行阈值：轮次总数低于该值时即使有 worker 预算也串行执行，避免线程创建与争用开销。
const BATCH_PARALLEL_THRESHOLD: usize = 100;
/// 单场对局的最大推进回合数；达到上限按保护上限耗尽处理，计入 `guard_exhausted`。
const BATCH_MAX_ROUNDS: usize = 100_000;
/// 胜率 seed 的交错批大小：一次准备 4 个轮次的 RC4 初始随机状态，再按原轮次逐场使用。
const WIN_RATE_SEED_BATCH: usize = 4;

/// 胜率执行复用的 seed 缓冲：seed 文本、每批 4 份密钥与可选的数字槽位快速改写模板。
struct WinRateSeedScratch {
    seed: String,
    keys: [String; WIN_RATE_SEED_BATCH],
    profile_keys: Option<ProfileSeedKeys>,
    small_team_seeds: Option<Box<[PreparedBattleSeed; WIN_RATE_SEED_BATCH]>>,
}

impl WinRateSeedScratch {
    /// 按准备模板与待执行轮次数构造；轮次足够时启用 [`ProfileSeedKeys`] 数字槽位快路径。
    fn new(prepared: &PreparedRuntimeRunner, rounds: usize) -> Self {
        let profile_keys = if rounds >= WIN_RATE_SEED_BATCH {
            prepared
                .battle_roster
                .profile_seed_key_template()
                .map(|(digit_start, template)| ProfileSeedKeys {
                    digit_start,
                    keys: std::array::from_fn(|_| template.clone()),
                })
        } else {
            None
        };
        Self {
            seed: String::new(),
            keys: Default::default(),
            profile_keys,
            small_team_seeds: (rounds >= WIN_RATE_SEED_BATCH && prepared.battle_roster.has_small_team_identity_keys())
                .then(|| Box::new(std::array::from_fn(|_| prepared.battle_roster.new_seed_state()))),
        }
    }

    /// 为从 `start` 开始的 [`WIN_RATE_SEED_BATCH`] 个轮次准备 RC4；可整体改写编号槽位时优先走快路径。
    fn prepare_rngs(&mut self, prepared: &PreparedRuntimeRunner, start: usize) -> [RC4; WIN_RATE_SEED_BATCH] {
        let roster = &prepared.battle_roster;
        if let Some(keys) = &mut self.profile_keys
            && let Some(keys) = keys.refill(start)
        {
            return roster.prepare_seed_rngs(keys);
        }

        for (key, round) in self.keys.iter_mut().zip(start..) {
            roster.refill_seed_key(profile_seed_for_round(&mut self.seed, round), key);
        }
        roster.prepare_seed_rngs(self.keys.each_ref().map(|key| key.as_bytes()))
    }
}

/// 每个 worker 复用完整的密钥字节；常见的八位编号只覆盖数字槽位。
struct ProfileSeedKeys {
    digit_start: usize,
    keys: [Vec<u8>; WIN_RATE_SEED_BATCH],
}

impl ProfileSeedKeys {
    /// 就地改写 4 份密钥中的八位编号槽位；第 0 轮或编号超过 `100_000_000` 上限时返回 `None`，退回逐轮 seed 文本路径。
    fn refill(&mut self, start: usize) -> Option<[&[u8]; WIN_RATE_SEED_BATCH]> {
        let first = crate::runtime::PROFILE_START.checked_add(u32::try_from(start).ok()?)?;
        if start == 0 || first > 100_000_000 - WIN_RATE_SEED_BATCH as u32 {
            return None;
        }

        let digit_range = self.digit_start..self.digit_start + 8;
        for (key, id) in self.keys.iter_mut().zip(first..) {
            let digits = &mut key[digit_range.clone()];
            let pairs = [id / 1_000_000, id / 10_000 % 100, id / 100 % 100, id % 100];
            for (bytes, pair) in digits.as_chunks_mut::<2>().0.iter_mut().zip(pairs) {
                *bytes = [b'0' + (pair / 10) as u8, b'0' + (pair % 10) as u8];
            }
        }
        Some(self.keys.each_ref().map(Vec::as_slice))
    }
}

/// 单场对局的 seed 来源：文本 seed（第 0 轮为空）或预准备的 RC4 初始随机状态。
enum WinRateSeed<'a> {
    Text(&'a [String]),
    PreparedRng(&'a crate::rc4::RC4),
    PreparedState(&'a mut PreparedBattleSeed),
}

/// 一批对局的累计统计；比例以 `total` 为分母，不包含初始化失败的轮次。
///
/// 空统计的胜率和万分制评分为 0；比例计算将分母至少按 1 处理。保护上限耗尽不属于初始化错误，
/// 可用 `guard_exhausted` 单独识别；合并统计时各计数与计时相加。
#[derive(Debug, Clone, Copy, Default)]
pub struct RuntimeBatchSummary {
    pub wins: usize,
    pub total: usize,
    pub errors: usize,
    pub guard_exhausted: usize,
    pub timing: WinRateTiming,
}

impl RuntimeBatchSummary {
    /// 胜率百分比；分母为 `total`，空统计按 0 处理。
    pub fn win_rate_percent(self) -> f64 { self.wins as f64 * 100.0 / self.total.max(1) as f64 }

    /// 万分制评分（胜率乘以 10000）；分母口径与 [`Self::win_rate_percent`] 相同。
    pub fn score_10000(self) -> f64 { self.wins as f64 * 10_000.0 / self.total.max(1) as f64 }

    /// 把 `other` 的计数与计时累加到自身，用于合并分片或 worker 的部分统计。
    pub fn merge(&mut self, other: Self) {
        self.wins += other.wins;
        self.total += other.total;
        self.errors += other.errors;
        self.guard_exhausted += other.guard_exhausted;
        self.timing.merge(other.timing);
    }
}

/// 批量评分或胜率执行失败的顶层错误。
///
/// `DefaultProfile` 表示默认自定义 profile 构建失败，`Import` 表示阵容导入失败；
/// 逐轮初始化失败不经过该错误，而是计入 [`RuntimeBatchSummary::errors`]。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuntimeBatchError {
    DefaultProfile(DefaultCustomRuntimeProfileError),
    Import(CustomRuntimeImportError),
}

impl std::fmt::Display for RuntimeBatchError {
    /// 显示批量错误：区分默认 profile 构建失败与阵容导入失败两类，均附内部错误的调试信息。
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::DefaultProfile(error) => write!(f, "runtime default profile failed: {error:?}"),
            Self::Import(error) => write!(f, "runtime batch import failed: {error:?}"),
        }
    }
}

impl std::error::Error for RuntimeBatchError {}

impl From<DefaultCustomRuntimeProfileError> for RuntimeBatchError {
    /// 把默认自定义 profile 错误转换为 [`RuntimeBatchError::DefaultProfile`] 变体。
    fn from(error: DefaultCustomRuntimeProfileError) -> Self { Self::DefaultProfile(error) }
}

impl From<CustomRuntimeImportError> for RuntimeBatchError {
    /// 把阵容导入错误转换为 [`RuntimeBatchError::Import`] 变体。
    fn from(error: CustomRuntimeImportError) -> Self { Self::Import(error) }
}

/// 预构建固定阵容并执行 `0..n` 轮胜率，统计第一输入组是否获胜。
///
/// `n == 0` 仍校验和构建阵容，但不推进对局；`thread` 的 worker 预算由
/// 胜率调度策略解析，小批量直接串行执行。构建或复位失败通过错误通道返回。
pub fn runtime_groups_win_rate(
    groups: &[Vec<String>],
    n: usize,
    eval_rq: f64,
    thread: u32,
) -> Result<RuntimeBatchSummary, RuntimeBatchError> {
    runtime_groups_win_rate_with_timing::<false>(groups, n, eval_rq, thread)
}

/// 与 [`runtime_groups_win_rate`] 相同，但额外统计每场的 init / fight 耗时。
///
/// 计时覆盖准备 seed 批次、每场初始化和战斗完成路径，不包含预构建阵容、线程创建或结果合并。
/// 多 worker 的时间直接求和，不等于整批的墙钟耗时；不需要计时的调用方使用普通入口。
pub fn runtime_groups_win_rate_timed(
    groups: &[Vec<String>],
    n: usize,
    eval_rq: f64,
    thread: u32,
) -> Result<RuntimeBatchSummary, RuntimeBatchError> {
    runtime_groups_win_rate_with_timing::<true>(groups, n, eval_rq, thread)
}

/// 仅由本模块在取得内置配置后构造。该批次内没有外部调用者能在行动间改写实体所属队伍。
pub struct BuiltinWinRateBatch(());

/// [`runtime_groups_win_rate`] 与 [`runtime_groups_win_rate_timed`] 的 const 泛型实现：构建默认配置与准备 runner 后转交 prepared 路径。
fn runtime_groups_win_rate_with_timing<const TIMED: bool>(
    groups: &[Vec<String>],
    n: usize,
    eval_rq: f64,
    thread: u32,
) -> Result<RuntimeBatchSummary, RuntimeBatchError> {
    let config = default_custom_runtime_import_config()?;
    let mut prepared = PreparedRuntimeRunner::from_custom_mixed_roster_with_eval_rq(groups, eval_rq, config)?;
    prepared.use_builtin_duel_views(BuiltinWinRateBatch(()));
    if n >= WIN_RATE_SEED_BATCH {
        prepared.battle_roster.prepare_small_team_seed_views();
    }
    prepared_runtime_win_rate_with_timing::<TIMED>(&prepared, n, thread)
}

/// 对已有准备模板执行 `0..n` 轮胜率，各 worker 独占一个可复位的 runner。
///
/// 阵容、注册表和 `eval_rq` 来自 `prepared`；只有每轮 seed 和可变战斗状态重建。
/// `n == 0` 返回空统计。轮次 seed、保护上限和计数口径见本模块说明。
pub fn prepared_runtime_win_rate(
    prepared: &PreparedRuntimeRunner,
    n: usize,
    thread: u32,
) -> Result<RuntimeBatchSummary, RuntimeBatchError> {
    prepared_runtime_win_rate_with_timing::<false>(prepared, n, thread)
}

/// 与 [`prepared_runtime_win_rate`] 相同，但额外统计每场的 init / fight 耗时。
pub fn prepared_runtime_win_rate_timed(
    prepared: &PreparedRuntimeRunner,
    n: usize,
    thread: u32,
) -> Result<RuntimeBatchSummary, RuntimeBatchError> {
    prepared_runtime_win_rate_with_timing::<true>(prepared, n, thread)
}

/// 批量胜率核心：按 worker 预算与 [`BATCH_PARALLEL_THRESHOLD`] 决定串行或并行；并行时按小区间动态领取，结束后合并各 worker 统计。
fn prepared_runtime_win_rate_with_timing<const TIMED: bool>(
    prepared: &PreparedRuntimeRunner,
    n: usize,
    thread: u32,
) -> Result<RuntimeBatchSummary, RuntimeBatchError> {
    let workers = resolve_win_rate_workers(thread, n);
    if workers <= 1 || n < BATCH_PARALLEL_THRESHOLD {
        return run_prepared_range::<TIMED>(prepared, 0, n).map_err(Into::into);
    }

    let next = AtomicUsize::new(0);
    // 小区间动态领取，减少逐场原子争用，同时为每个 worker 留出多次领取机会。
    let chunk_size = n.div_ceil(workers.saturating_mul(8)).clamp(1, 128);
    std::thread::scope(|scope| {
        let mut handles = Vec::with_capacity(workers);
        for _ in 0..workers {
            handles.push(scope.spawn(|| run_prepared_worker::<TIMED>(prepared, &next, n, chunk_size)));
        }
        let mut merged = RuntimeBatchSummary::default();
        for handle in handles {
            let part = handle.join().expect("runtime win-rate worker thread panicked")?;
            merged.merge(part);
        }
        Ok(merged)
    })
}

/// 串行执行准备模板的原始轮次区间 `[start, end)`，适合外部任务分片。
///
/// 使用与完整胜率入口相同的轮次 seed；`start >= end` 返回空统计。
/// 相邻不重叠区间的计数可以合并，重叠区间会重复计数。
pub fn prepared_runtime_win_rate_range(
    prepared: &PreparedRuntimeRunner,
    start: usize,
    end: usize,
) -> Result<RuntimeBatchSummary, RuntimeBatchError> {
    run_prepared_range::<false>(prepared, start, end).map_err(Into::into)
}

/// 与 [`prepared_runtime_win_rate_range`] 相同，但额外统计每场的 init / fight 耗时。
pub fn prepared_runtime_win_rate_range_timed(
    prepared: &PreparedRuntimeRunner,
    start: usize,
    end: usize,
) -> Result<RuntimeBatchSummary, RuntimeBatchError> {
    run_prepared_range::<true>(prepared, start, end).map_err(Into::into)
}

/// 按数字 profile 轮次执行目标组的万分制评分，`modifier` 参与 profile 阵营构建。
///
/// 单目标、重复二人组与普通多目标沿用各自的 profile 数量及组队布局；
/// 不把每个目标都独立重建成一场对局。初始配置错误返回 `Err`，逐轮构建失败
/// 记录在 `errors` 中；有效评分使用成功初始化的 `total` 作为分母。
pub fn runtime_score(
    target_group: &[String],
    modifier: &str,
    n: usize,
    eval_rq: f64,
    thread: u32,
) -> Result<RuntimeBatchSummary, RuntimeBatchError> {
    runtime_score_with_timing::<false>(target_group, modifier, n, eval_rq, thread)
}

/// 与 [`runtime_score`] 相同，但额外统计每场的 init / fight 耗时。
pub fn runtime_score_timed(
    target_group: &[String],
    modifier: &str,
    n: usize,
    eval_rq: f64,
    thread: u32,
) -> Result<RuntimeBatchSummary, RuntimeBatchError> {
    runtime_score_with_timing::<true>(target_group, modifier, n, eval_rq, thread)
}

/// 封闭的批量评分只借首轮阵容判断双队资格；动态陪测仍逐轮重建身份和随机流。
fn prepare_score_batch(
    target_group: &[String],
    modifier: &str,
    eval_rq: f64,
) -> Result<PreparedRuntimeRunner, RuntimeBatchError> {
    use crate::namerena::{BOOST_NAMES, BOSS_NAMES, PlayerClass, PlayerSpec, is_seed_line};

    let first_groups = ScoreMatchGroups::new(target_group, modifier).groups;
    let config = default_custom_runtime_import_config()?;
    let mut prepared = PreparedRuntimeRunner::from_custom_mixed_roster_with_eval_rq(&first_groups, eval_rq, config)?;
    // set_round 只生成十进制编号。若特殊名表出现纯数字，不能仅凭首轮断定后续 @! 都是普通陪测。
    let ordinary_profiles = match modifier {
        "\u{0002}" => true,
        "!" => !BOSS_NAMES.iter().chain(&BOOST_NAMES).any(|name| name.bytes().all(|b| b.is_ascii_digit())),
        _ => false,
    };
    if ordinary_profiles
        && target_group.iter().all(|raw| {
            !is_seed_line(raw)
                && PlayerSpec::parse(raw)
                    .is_ok_and(|spec| spec.class == PlayerClass::Normal && spec.weapon.is_none() && spec.overlay.is_none())
        })
    {
        prepared.use_builtin_duel_views(BuiltinWinRateBatch(()));
    }
    Ok(prepared)
}

/// 评分核心：先按第一轮分队构建准备 runner，再按 worker 预算串行或并行逐轮执行；并行 worker 只合并计数。
fn runtime_score_with_timing<const TIMED: bool>(
    target_group: &[String],
    modifier: &str,
    n: usize,
    eval_rq: f64,
    thread: u32,
) -> Result<RuntimeBatchSummary, RuntimeBatchError> {
    let prepared = Arc::new(prepare_score_batch(target_group, modifier, eval_rq)?);
    let workers = resolve_win_rate_workers(thread, n);
    if workers <= 1 || n < BATCH_PARALLEL_THRESHOLD {
        return Ok(run_score_range::<TIMED>(
            target_group,
            modifier,
            0,
            n,
            eval_rq,
            prepared.as_ref(),
        ));
    }

    let next = Arc::new(AtomicUsize::new(0));
    // 小区间动态领取，减少逐场原子争用，同时为每个 worker 留出多次领取机会。
    let chunk_size = n.div_ceil(workers.saturating_mul(8)).clamp(1, 32);
    let mut handles = Vec::with_capacity(workers);
    for _ in 0..workers {
        let target_group = target_group.to_vec();
        let modifier = modifier.to_owned();
        let next = Arc::clone(&next);
        let prepared = Arc::clone(&prepared);
        handles.push(std::thread::spawn(move || {
            run_score_worker::<TIMED>(
                &target_group,
                &modifier,
                next.as_ref(),
                n,
                eval_rq,
                prepared.as_ref(),
                chunk_size,
            )
        }));
    }

    let mut merged = RuntimeBatchSummary::default();
    for handle in handles {
        merged.merge(handle.join().expect("runtime score worker thread panicked"));
    }
    Ok(merged)
}

/// 串行执行原始评分轮次区间 `[start, end)`，数字 profile 不因分片而重新编号。
///
/// `start >= end` 仍执行初始配置与阵容校验，但返回空统计；其他错误与计数口径
/// 与 [`runtime_score`] 一致。外部分片时应合并计数后再计算评分，不直接平均各分片比例。
pub fn runtime_score_range(
    target_group: &[String],
    modifier: &str,
    start: usize,
    end: usize,
    eval_rq: f64,
) -> Result<RuntimeBatchSummary, RuntimeBatchError> {
    runtime_score_range_with_timing::<false>(target_group, modifier, start, end, eval_rq)
}

/// 与 [`runtime_score_range`] 相同，但额外统计每场的 init / fight 耗时。
pub fn runtime_score_range_timed(
    target_group: &[String],
    modifier: &str,
    start: usize,
    end: usize,
    eval_rq: f64,
) -> Result<RuntimeBatchSummary, RuntimeBatchError> {
    runtime_score_range_with_timing::<true>(target_group, modifier, start, end, eval_rq)
}

/// [`runtime_score_range`] 与 [`runtime_score_range_timed`] 的实现：构建准备 runner 后串行执行原始区间。
fn runtime_score_range_with_timing<const TIMED: bool>(
    target_group: &[String],
    modifier: &str,
    start: usize,
    end: usize,
    eval_rq: f64,
) -> Result<RuntimeBatchSummary, RuntimeBatchError> {
    let prepared = prepare_score_batch(target_group, modifier, eval_rq)?;
    Ok(run_score_range::<TIMED>(target_group, modifier, start, end, eval_rq, &prepared))
}

/// 串行执行准备模板的原始区间 `[start, end)`：准备 seed scratch 与可复用 runner 后按 chunk 推进。
fn run_prepared_range<const TIMED: bool>(
    prepared: &PreparedRuntimeRunner,
    start: usize,
    end: usize,
) -> Result<RuntimeBatchSummary, CustomRuntimeImportError> {
    let mut summary = RuntimeBatchSummary::default();
    let mut seed_scratch = WinRateSeedScratch::new(prepared, end.saturating_sub(start));
    let mut runner = prepared.new_reusable_runner();
    #[cfg(feature = "effective-skill-stats")]
    super::effective_skill_stats::set_first_group(prepared.input_groups().first().map_or(&[], Vec::as_slice));
    run_prepared_chunk::<TIMED>(prepared, &mut runner, &mut seed_scratch, start..end, &mut summary)?;
    Ok(summary)
}

/// 并行 worker 循环：从共享计数器领取 chunk，使用本线程的 seed scratch 与 runner 执行并累计统计。
fn run_prepared_worker<const TIMED: bool>(
    prepared: &PreparedRuntimeRunner,
    next: &AtomicUsize,
    end: usize,
    chunk_size: usize,
) -> Result<RuntimeBatchSummary, RuntimeBatchError> {
    let mut summary = RuntimeBatchSummary::default();
    let mut seed_scratch = WinRateSeedScratch::new(prepared, chunk_size);
    let mut runner = prepared.new_reusable_runner();
    loop {
        let start = next.fetch_add(chunk_size, Ordering::Relaxed);
        if start >= end {
            break;
        }
        let rounds = start..start.saturating_add(chunk_size).min(end);
        run_prepared_chunk::<TIMED>(prepared, &mut runner, &mut seed_scratch, rounds, &mut summary)?;
    }
    Ok(summary)
}

/// 执行一段轮次区间：整批部分走 [`WinRateSeedScratch::prepare_rngs`] 快路径，余下逐轮使用文本 seed。
fn run_prepared_chunk<const TIMED: bool>(
    prepared: &PreparedRuntimeRunner,
    runner: &mut RuntimeRunner,
    seed_scratch: &mut WinRateSeedScratch,
    mut rounds: std::ops::Range<usize>,
    summary: &mut RuntimeBatchSummary,
) -> Result<(), CustomRuntimeImportError> {
    while rounds.len() >= WIN_RATE_SEED_BATCH {
        let init_started = TIMED.then(Stopwatch::now);
        let rngs = seed_scratch.prepare_rngs(prepared, rounds.start);
        rounds.start += WIN_RATE_SEED_BATCH;
        if let Some(states) = &mut seed_scratch.small_team_seeds {
            prepared.battle_roster.refill_small_team_seed_batch(states, rngs);
            if let Some(init_started) = init_started {
                summary.timing.init_nanos += init_started.elapsed_nanos();
            }
            for state in states.iter_mut() {
                run_prepared_round::<TIMED>(prepared, runner, summary, WinRateSeed::PreparedState(state))?;
            }
        } else {
            if let Some(init_started) = init_started {
                summary.timing.init_nanos += init_started.elapsed_nanos();
            }
            for rng in &rngs {
                run_prepared_round::<TIMED>(prepared, runner, summary, WinRateSeed::PreparedRng(rng))?;
            }
        }
    }
    for round in rounds {
        let seed = profile_seed_for_round(&mut seed_scratch.seed, round);
        run_prepared_round::<TIMED>(prepared, runner, summary, WinRateSeed::Text(seed))?;
    }
    Ok(())
}

/// 单场胜率对局：按 seed 复位 runner、推进至完成，累计 `total`/`guard_exhausted`/`wins` 与可选计时。
fn run_prepared_round<const TIMED: bool>(
    prepared: &PreparedRuntimeRunner,
    runner: &mut RuntimeRunner,
    summary: &mut RuntimeBatchSummary,
    seed: WinRateSeed<'_>,
) -> Result<(), CustomRuntimeImportError> {
    // 单场只有几微秒，逐场计时在 Windows 上是四次 QPC，占比可达 2%~3%；
    // 只有 `_timed` 入口会把 TIMED 打开，其余批量调用方完全不付这份开销。
    let init_started = TIMED.then(Stopwatch::now);
    match seed {
        WinRateSeed::Text(seed) => prepared.reset_with_seed(runner, seed)?,
        WinRateSeed::PreparedRng(rng) => prepared.reset_with_seed_rng(runner, rng.clone())?,
        WinRateSeed::PreparedState(state) => prepared.reset_with_prepared_seed(runner, state)?,
    }
    if let Some(init_started) = init_started {
        summary.timing.init_nanos += init_started.elapsed_nanos();
    }

    let fight_started = TIMED.then(Stopwatch::now);
    let completion = runner.run_to_completion_prevalidated(BATCH_MAX_ROUNDS);
    if let Some(fight_started) = fight_started {
        summary.timing.fight_nanos += fight_started.elapsed_nanos();
    }
    summary.total += 1;
    summary.guard_exhausted += usize::from(completion.guard_exhausted);
    summary.wins += usize::from(runner.input_group_won(0));
    Ok(())
}

/// 生成第 `round` 轮的附加 seed：第 0 轮为空，之后为 `seed:{PROFILE_START + round}@!`，写入复用缓冲。
fn profile_seed_for_round(seed: &mut String, round: usize) -> &[String] {
    if round == 0 {
        &[]
    } else {
        seed.clear();
        let id = u128::from(crate::runtime::PROFILE_START) + round as u128;
        let _ = write!(seed, "seed:{id}@!");
        std::slice::from_ref(seed)
    }
}

/// 串行执行评分区间：每轮先更新分队中的数字 profile，再逐场执行并累计统计。
fn run_score_range<const TIMED: bool>(
    target_group: &[String],
    modifier: &str,
    start: usize,
    end: usize,
    eval_rq: f64,
    prepared: &PreparedRuntimeRunner,
) -> RuntimeBatchSummary {
    let mut summary = RuntimeBatchSummary::default();
    let mut match_groups = ScoreMatchGroups::new(target_group, modifier);
    let mut runner = prepared.new_reusable_runner();
    #[cfg(feature = "effective-skill-stats")]
    super::effective_skill_stats::set_first_group(prepared.input_groups().first().map_or(&[], Vec::as_slice));
    for round in start..end {
        run_score_round::<TIMED>(round, eval_rq, prepared, &mut runner, &mut match_groups, &mut summary);
    }
    summary
}

/// 评分并行 worker：动态领取轮次区间，使用本线程的分队缓冲与 runner 执行。
fn run_score_worker<const TIMED: bool>(
    target_group: &[String],
    modifier: &str,
    next: &AtomicUsize,
    end: usize,
    eval_rq: f64,
    prepared: &PreparedRuntimeRunner,
    chunk_size: usize,
) -> RuntimeBatchSummary {
    let mut summary = RuntimeBatchSummary::default();
    let mut match_groups = ScoreMatchGroups::new(target_group, modifier);
    let mut runner = prepared.new_reusable_runner();
    loop {
        let start = next.fetch_add(chunk_size, Ordering::Relaxed);
        if start >= end {
            break;
        }
        for round in start..start.saturating_add(chunk_size).min(end) {
            run_score_round::<TIMED>(round, eval_rq, prepared, &mut runner, &mut match_groups, &mut summary);
        }
    }
    summary
}

/// 单场评分对局：按轮次分队复位 runner；复位失败计入 `errors`，否则累计 `total`/`guard_exhausted`/`wins` 与可选计时。
fn run_score_round<const TIMED: bool>(
    round: usize,
    eval_rq: f64,
    prepared: &PreparedRuntimeRunner,
    runner: &mut RuntimeRunner,
    match_groups: &mut ScoreMatchGroups,
    summary: &mut RuntimeBatchSummary,
) {
    match_groups.set_round(round);
    let init_started = TIMED.then(Stopwatch::now);
    if prepared
        .reset_score_groups_with_seed_and_eval_rq(
            runner,
            &match_groups.groups,
            &match_groups.profile_player_ids,
            &match_groups.modifier,
            &match_groups.profile_team_rng,
            &mut match_groups.skill_buffers,
            &mut match_groups.identity_buffers,
            &mut match_groups.round_scratch,
            &mut match_groups.roster_buffers,
            &[],
            eval_rq,
        )
        .is_err()
    {
        summary.errors += 1;
        return;
    }
    if let Some(init_started) = init_started {
        summary.timing.init_nanos += init_started.elapsed_nanos();
    }

    let fight_started = TIMED.then(Stopwatch::now);
    let completion = runner.run_to_completion_prevalidated(BATCH_MAX_ROUNDS);
    if let Some(fight_started) = fight_started {
        summary.timing.fight_nanos += fight_started.elapsed_nanos();
    }
    summary.total += 1;
    summary.guard_exhausted += usize::from(completion.guard_exhausted);
    summary.wins += usize::from(runner.input_group_won(0));
}

/// 每轮跟踪的目标数量：重复二人组按 1 个计，其余取目标组长度。
fn js_score_targets_per_round(target_group: &[String]) -> usize {
    if target_group.len() == 2 && target_group[0] == target_group[1] {
        1
    } else {
        target_group.len()
    }
}

/// 每轮生成的数字 profile 数量：重复二人组为 1，单目标为 3，其余与目标数相同。
fn js_score_profiles_per_round(target_group: &[String]) -> usize {
    if target_group.len() == 2 && target_group[0] == target_group[1] {
        1
    } else if target_group.len() == 1 {
        3
    } else {
        target_group.len()
    }
}

/// 评分执行按轮复用的分队缓冲：目标队、profile 槽位与各轮共享的 skill / identity / roster 缓冲。
struct ScoreMatchGroups {
    groups: Vec<Vec<String>>,
    profile_slots: Vec<(usize, usize)>,
    profile_player_ids: Vec<crate::runtime::PlrId>,
    modifier: String,
    profile_team_rng: crate::rc4::RC4,
    skill_buffers: Vec<SkillLoadout>,
    identity_buffers: Vec<ScoreIdentityBuffer>,
    round_scratch: ScoreRoundScratch,
    roster_buffers: ScoreRosterBuffers,
}

impl ScoreMatchGroups {
    /// 按目标组与 modifier 构造第 0 轮的分队布局，并分配各复用缓冲。
    fn new(target_group: &[String], modifier: &str) -> Self {
        let tracked_targets = js_score_targets_per_round(target_group);
        let profile_count = js_score_profiles_per_round(target_group);
        let mut groups = Vec::with_capacity(2);
        let mut profile_slots = Vec::with_capacity(profile_count);

        if !target_group.is_empty() {
            let mut target_team = target_group.iter().take(tracked_targets).cloned().collect::<Vec<_>>();
            if target_group.len() == 1 {
                target_team.push(String::with_capacity(modifier.len() + 24));
                profile_slots.push((0, target_team.len() - 1));
            }
            groups.push(target_team);

            let mut profile_team = Vec::with_capacity(profile_count - usize::from(target_group.len() == 1));
            for _ in profile_slots.len()..profile_count {
                profile_team.push(String::with_capacity(modifier.len() + 24));
                profile_slots.push((1, profile_team.len() - 1));
            }
            if !profile_team.is_empty() {
                groups.push(profile_team);
            }
        }

        let mut group_offsets = Vec::with_capacity(groups.len());
        let mut offset = 0usize;
        for group in &groups {
            group_offsets.push(offset);
            offset += group.len();
        }
        let profile_player_ids = profile_slots.iter().map(|&(group, player)| group_offsets[group] + player).collect();

        let mut value = Self {
            groups,
            profile_slots,
            profile_player_ids,
            modifier: modifier.to_owned(),
            profile_team_rng: if modifier.len() <= crate::namerena::TEAM_MAX_LEN {
                crate::namerena::score_profile_team_rng(modifier)
            } else {
                // 非法的超长 modifier 会在完整玩家构造路径返回原有错误；这里不能提前 panic。
                crate::rc4::RC4::default()
            },
            skill_buffers: vec![SkillLoadout::default(); profile_count],
            identity_buffers: (0..profile_count).map(|_| ScoreIdentityBuffer::default()).collect(),
            round_scratch: ScoreRoundScratch::default(),
            roster_buffers: ScoreRosterBuffers::default(),
        };
        value.set_round(0);
        value
    }

    /// 按轮次重写 profile 槽位中的数字名字 `{PROFILE_START + round * 槽位数 + 序号}@{modifier}`。
    fn set_round(&mut self, round: usize) {
        let profile_base = crate::runtime::PROFILE_START as usize + round * self.profile_slots.len();
        for (offset, &(group, player)) in self.profile_slots.iter().enumerate() {
            let profile = &mut self.groups[group][player];
            profile.clear();
            let _ = write!(profile, "{}@{}", profile_base + offset, self.modifier);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_duel_targets_follow_revival_and_spawn_order() {
        use crate::runtime::{EntityArena, EntityIdx, ExtensionRegistry, PlayerTemplate, WorldArena};

        let mut entities =
            EntityArena::from_templates((0..4).map(|id| PlayerTemplate::new(id + 1, format!("p{id}"), id / 2, 100, 1)).collect());
        let mut world = WorldArena::from_entities(&entities);
        world.use_builtin_duel_views(BuiltinWinRateBatch(()));
        let check = |world: &WorldArena, entities: &EntityArena| {
            let alive = world.flat_alive();
            for team in [0, 1, 2] {
                let teammates = alive.iter().map(|&id| entities.get(id).unwrap().runtime.team == team);
                let first_enemy = teammates.clone().position(|ally| !ally).map(|i| alive[i]);
                assert_eq!(world.first_alive_enemy_from_team(team, entities), first_enemy);
                let skips = teammates.enumerate().filter_map(|(i, ally)| ally.then_some(i)).collect::<Vec<_>>();
                let span = world.builtin_duel_ally_span(team).unwrap();
                let mut reference = RC4::new(b"duel-targets", 1);
                let mut candidate = reference.clone();
                for _ in 0..32 {
                    assert_eq!(candidate.pick_skip_span(alive, span), reference.pick_skip_range(alive, &skips));
                }
                assert_eq!(
                    (candidate.i, candidate.j, candidate.main_val),
                    (reference.i, reference.j, reference.main_val)
                );
            }
        };
        check(&world, &entities);
        for actor in [EntityIdx(0), EntityIdx(1)] {
            entities.get_mut(actor).unwrap().runtime.alive = false;
            assert!(world.mark_dead(actor, 0));
            check(&world, &entities);
        }
        entities.get_mut(EntityIdx(0)).unwrap().runtime.alive = true;
        world.revive_alive(EntityIdx(0), 0);
        let child = entities.spawn_from_template(PlayerTemplate::new(5, "child", 1, 30, 1), &ExtensionRegistry::default());
        world.add_spawned_alive(child, 1);
        assert_eq!(world.flat_alive(), &[EntityIdx(2), EntityIdx(3), child, EntityIdx(0)]);
        check(&world, &entities);
    }

    #[test]
    fn boss_win_rate_matches_vite_for_each_of_the_first_thousand_seeds() {
        let groups = [
            ["aokiji@!", "conan@!", "ikaruga@!", "mario@!", "slime@!", "sonic@!", "yuri@!"].as_slice(),
            ["mosquito@!", "lazy@!", "saitama@!", "covid@!", "thanos@!", "wheel@!"].as_slice(),
        ]
        .map(|group| group.iter().map(|name| (*name).to_owned()).collect());
        let prepared =
            crate::runtime::RuntimeRunner::prepare_groups_with_eval_rq(&groups, crate::namerena::eval_name::WIN_RATE_EVAL_RQ)
                .unwrap();
        let expected_wins = [
            0, 2, 6, 10, 26, 28, 30, 45, 46, 47, 62, 69, 74, 78, 79, 80, 90, 99, 111, 133, 135, 136, 139, 142, 144, 150, 156,
            160, 164, 175, 178, 179, 186, 191, 197, 199, 205, 206, 209, 222, 233, 240, 242, 245, 248, 256, 257, 286, 290, 297,
            300, 310, 312, 313, 332, 335, 340, 356, 364, 365, 369, 376, 383, 389, 390, 392, 397, 411, 413, 429, 442, 454, 457,
            458, 471, 473, 474, 476, 480, 483, 486, 488, 494, 505, 510, 512, 520, 530, 532, 535, 537, 539, 541, 542, 546, 547,
            555, 557, 558, 559, 564, 578, 581, 590, 594, 599, 609, 613, 614, 618, 623, 624, 625, 629, 631, 635, 638, 645, 650,
            660, 665, 680, 682, 683, 684, 689, 692, 697, 699, 700, 703, 706, 719, 723, 732, 738, 740, 756, 759, 768, 779, 781,
            787, 791, 792, 793, 798, 799, 802, 811, 821, 825, 833, 843, 849, 850, 857, 861, 867, 870, 873, 875, 876, 877, 882,
            885, 890, 891, 911, 914, 928, 930, 933, 936, 939, 943, 950, 953, 968, 974, 986, 995, 997,
        ];
        let mut runner = prepared.new_reusable_runner();
        let mut seed_scratch = WinRateSeedScratch::new(&prepared, 1000);
        for start in (0..1000).step_by(WIN_RATE_SEED_BATCH) {
            for (round, rng) in (start..).zip(seed_scratch.prepare_rngs(&prepared, start)) {
                prepared.reset_with_seed_rng(&mut runner, rng).unwrap();
                let result = runner.run_to_completion_prevalidated(BATCH_MAX_ROUNDS);
                assert!(result.winner_team.is_some(), "round={round}");
                assert_eq!(
                    runner.input_group_won(0),
                    expected_wins.binary_search(&round).is_ok(),
                    "round={round}"
                );
            }
        }
    }

    #[test]
    fn boss_duel_regressions_match_vite_on_previously_divergent_seeds() {
        for (name, boss, rounds) in [
            ("致盲自燃巩固渐强伤口迂回@昀澤", "lazy@!", [84, 534, 547, 718]),
            ("Felix CQACSVGRXSAT@nan", "saitama@!", [3, 6, 109, 164]),
        ] {
            let groups = [vec![name.to_owned()], vec![boss.to_owned()]];
            let prepared =
                RuntimeRunner::prepare_groups_with_eval_rq(&groups, crate::namerena::eval_name::WIN_RATE_EVAL_RQ).unwrap();
            let mut runner = prepared.new_reusable_runner();
            let mut seed_buffer = String::new();
            for round in rounds {
                let seed = profile_seed_for_round(&mut seed_buffer, round);
                prepared.reset_with_seed(&mut runner, seed).unwrap();
                let result = runner.run_to_completion_prevalidated(BATCH_MAX_ROUNDS);
                assert!(
                    result.winner_team.is_some() && runner.input_group_won(0),
                    "{boss}, round={round}"
                );
            }
        }
    }

    #[test]
    fn sqp_duels_keep_vite_winners() {
        let cases = [
            ("Grey_Wolf #epkpZwWwb@Shabby_fish", "covid@!", 539, false),
            ("Fearless #Zu1QPc0h9@Shabby_fish", "covid@!", 281, true),
            ("Missing_You #L924fgIXG@Shabby_fish", "lazy@!", 2, true),
            ("Unexpectedly #cYhEli0h0@Shabby_fish", "lazy@!", 754, true),
            ("Queen_G #4jSoehwaO@Shabby_fish", "lazy@!", 266, false),
            ("信浓号 #zmmBPO5n8@Shabby_fish", "lazy@!", 718, false),
            ("男友、左腿，和未来 #ic74mYp6Q@Shabby_fish", "lazy@!", 44, true),
            ("合成机油 #I8PDhrDAp@Shabby_fish", "Rinick+属性修改器", 651, true),
            ("秋风扫落叶 #qz1qR7osY@Shabby_fish", "Rinick+属性修改器", 525, false),
            ("至少你尝试了 #FurATar1i@Shabby_fish", "yuri@!", 347, false),
        ];
        for (name, boss, round, expected) in cases {
            let groups = [vec![name.to_owned()], vec![boss.to_owned()]];
            let prepared =
                RuntimeRunner::prepare_groups_with_eval_rq(&groups, crate::namerena::eval_name::WIN_RATE_EVAL_RQ).unwrap();
            let mut seed_buffer = String::new();
            let mut runner = prepared.new_with_seed(profile_seed_for_round(&mut seed_buffer, round)).unwrap();
            let result = runner.run_to_completion_prevalidated(BATCH_MAX_ROUNDS);
            assert!(result.winner_team.is_some(), "{name} vs {boss}, round={round}");
            assert_eq!(runner.input_group_won(0), expected, "{name} vs {boss}, round={round}");
        }
    }

    /// 测试辅助：以指定目标与轮次执行单场评分对局，返回第一输入组是否获胜。
    fn score_round_target_won(target: &str, round_number: usize) -> bool {
        let target_group = vec![target.to_owned()];
        let modifier = "!";
        let eval_rq = crate::namerena::eval_name::WIN_RATE_EVAL_RQ;
        let first_groups = ScoreMatchGroups::new(&target_group, modifier).groups;
        let config = default_custom_runtime_import_config().unwrap();
        let prepared = PreparedRuntimeRunner::from_custom_mixed_roster_with_eval_rq(&first_groups, eval_rq, config).unwrap();
        let mut match_groups = ScoreMatchGroups::new(&target_group, modifier);
        let mut runner = prepared.new_reusable_runner();
        match_groups.set_round(round_number - 1);
        prepared
            .reset_score_groups_with_seed_and_eval_rq(
                &mut runner,
                &match_groups.groups,
                &match_groups.profile_player_ids,
                &match_groups.modifier,
                &match_groups.profile_team_rng,
                &mut match_groups.skill_buffers,
                &mut match_groups.identity_buffers,
                &mut match_groups.round_scratch,
                &mut match_groups.roster_buffers,
                &[],
                eval_rq,
            )
            .unwrap();

        for _ in 0..BATCH_MAX_ROUNDS {
            let outcome = runner.run_round();
            if outcome.winner_team.is_some() {
                break;
            }
        }

        runner.input_group_won(0)
    }

    /// 与不启用双队视图的原评分路径逐局对照，避免汇总胜场掩盖不同轮次的偏差。
    fn check_score_duel(targets: &[&str], modifier: &str, expect_duel: bool) {
        let targets = targets.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        let rq = crate::namerena::eval_name::WIN_RATE_EVAL_RQ;
        let mut groups = ScoreMatchGroups::new(&targets, modifier);
        let mut reference_groups = ScoreMatchGroups::new(&targets, modifier);
        let prepared = prepare_score_batch(&targets, modifier, rq).unwrap();
        let reference = PreparedRuntimeRunner::from_custom_mixed_roster_with_eval_rq(
            &reference_groups.groups,
            rq,
            default_custom_runtime_import_config().unwrap(),
        )
        .unwrap();
        let mut runner = prepared.new_reusable_runner();
        let mut scalar = reference.new_reusable_runner();
        if expect_duel {
            let target = runner.runtime.entities.get(crate::runtime::EntityIdx(0)).unwrap();
            assert!(target.template.skills.levels().iter().any(|&level| level > 0));
        }
        let carry = (100_000_000 - crate::runtime::PROFILE_START as usize) / groups.profile_slots.len();
        for round in [0, 1, 595, 9888, carry, carry + 1, 7] {
            let mut actual = RuntimeBatchSummary::default();
            let mut expected = RuntimeBatchSummary::default();
            run_score_round::<false>(round, rq, &prepared, &mut runner, &mut groups, &mut actual);
            run_score_round::<false>(round, rq, &reference, &mut scalar, &mut reference_groups, &mut expected);
            let case = format!("{targets:?}, modifier={modifier:?}, round={round}");
            assert_eq!((actual.total, actual.errors, actual.guard_exhausted), (1, 0, 0), "{case}");
            assert_eq!((expected.total, expected.errors, expected.guard_exhausted), (1, 0, 0), "{case}");
            assert_eq!(actual.wins, expected.wins, "{case}");
            let a = runner.runtime();
            let b = scalar.runtime();
            assert_eq!(a.world.uses_builtin_duel_views(), expect_duel, "{case}");
            for (&id, &(group, slot)) in groups.profile_player_ids.iter().zip(&groups.profile_slots) {
                let entity = a.entities.get(crate::runtime::EntityIdx(id as u32)).unwrap();
                assert_eq!(entity.template.id_key_name, groups.groups[group][slot], "{case}");
            }
            assert_eq!(a.round, b.round, "{case}");
            assert_eq!(a.world, b.world, "{case}");
            // 反击只在同一更新批内用绝对序号去重；两场对局领取的序号不同，保留有无记录即可。
            let entities = |runner: &RuntimeRunner| {
                let mut arena = runner.runtime.entities.clone();
                for (id, _) in runner.runtime.entities.iter() {
                    let runtime = &mut arena.get_mut(id).unwrap().runtime;
                    for counter in [&mut runtime.counter, &mut runtime.counter_xuan_yue] {
                        counter.last_updates_id = counter.last_updates_id.map(|_| 0);
                    }
                }
                arena
            };
            assert_eq!(entities(&runner), entities(&scalar), "{case}");
            assert_eq!((a.rng.i, a.rng.j, a.rng.main_val), (b.rng.i, b.rng.j, b.rng.main_val), "{case}");
        }
    }

    #[test]
    fn score_duels_match_general_battles_with_dynamic_profiles() {
        for modifier in ["!", "\u{0002}"] {
            check_score_duel(&["alpha@red", "alpha@red"], modifier, true);
            check_score_duel(&["艾泽莉娅 #IAPBVEKLIO@无惨"], modifier, true);
            check_score_duel(&["alpha@red", "beta@blue"], modifier, true);
        }
    }

    #[test]
    fn score_duel_fallbacks_match_general_battles() {
        // 无显式阵营时名字自身是 clan；单目标与陪测同组同 clan，必须走完整构造。
        check_score_duel(&["!"], "!", false);
        check_score_duel(&["33554434@!"], "!", false);
        check_score_duel(&["quilt@!"], "\u{0002}", false);
        check_score_duel(&["Rinick+属性修改器"], "!", false);
        check_score_duel(&["alpha@red"], "other", false);
        check_score_duel(&["alpha", "beta", "gamma"], "!", false);
    }

    #[test]
    fn same_clan_score_fallback_resets_dynamic_battle_state() {
        let target = ["wheel@!".to_owned()];
        let rq = crate::namerena::eval_name::WIN_RATE_EVAL_RQ;
        let full = runtime_score(&target, "!", 4, rq, 1).unwrap();
        let mut split = runtime_score_range(&target, "!", 0, 3, rq).unwrap();
        split.merge(runtime_score_range(&target, "!", 3, 4, rq).unwrap());
        assert_eq!((full.total, full.errors, full.guard_exhausted), (4, 0, 0));
        assert_eq!(full.wins, split.wins);
    }

    #[test]
    fn score_round_596_matches_legacy_clone_battle_outcome() {
        assert!(score_round_target_won("艾泽莉娅 #IAPBVEKLIO@无惨", 596));
    }

    #[test]
    fn score_round_9889_matches_legacy_heal_haste_outcome() {
        assert!(!score_round_target_won("龟钧募犀红@Hell", 9889));
    }

    #[test]
    fn score_round_6539_matches_legacy_skill_only_merge_haste_outcome() {
        assert!(!score_round_target_won("琉音芽玲亚 #AIBSXOQHSK@无惨", 6539));
    }

    #[test]
    fn score_round_6670_matches_legacy_broken_iron_haste_outcome() {
        assert!(!score_round_target_won("雪萤23848163494498@四象柯", 6670));
    }

    #[test]
    fn reusable_runner_reset_matches_fresh_runner() {
        let groups = vec![
            vec!["Don't_Force_It #f4fMecHe1@Shabby_fish".to_owned()],
            vec!["涵虚不等式 PFVKEUPBU@TigerStar".to_owned()],
        ];
        let config = default_custom_runtime_import_config().unwrap();
        let prepared = PreparedRuntimeRunner::from_custom_mixed_roster_with_eval_rq(
            &groups,
            crate::namerena::eval_name::DEFAULT_EVAL_RQ,
            config,
        )
        .unwrap();
        let mut reusable = prepared.new_reusable_runner();
        let mut seed_buffer = String::with_capacity(24);

        for round in 0..32 {
            let seed = profile_seed_for_round(&mut seed_buffer, round);
            prepared.reset_with_seed(&mut reusable, seed).unwrap();
            let reused = reusable.run_to_completion_prevalidated(BATCH_MAX_ROUNDS);
            let mut fresh = prepared.new_with_seed(seed).unwrap();
            let expected = fresh.run_to_completion_prevalidated(BATCH_MAX_ROUNDS);
            assert_eq!(reused, expected, "round={round}");
            assert_eq!(reusable.input_group_won(0), fresh.input_group_won(0), "round={round}");
        }
    }

    #[test]
    fn parallel_win_rate_and_score_are_deterministic() {
        let groups = vec![vec!["left@red".to_owned()], vec!["right@blue".to_owned()]];
        let single = runtime_groups_win_rate(&groups, 128, crate::namerena::eval_name::WIN_RATE_EVAL_RQ, 1).unwrap();
        let parallel = runtime_groups_win_rate(&groups, 128, crate::namerena::eval_name::WIN_RATE_EVAL_RQ, 4).unwrap();
        assert_eq!(
            (single.wins, single.total, single.errors, single.guard_exhausted),
            (parallel.wins, parallel.total, parallel.errors, parallel.guard_exhausted)
        );

        let targets = vec!["mario".to_owned()];
        let single = runtime_score(&targets, "!", 128, crate::namerena::eval_name::WIN_RATE_EVAL_RQ, 1).unwrap();
        let parallel = runtime_score(&targets, "!", 128, crate::namerena::eval_name::WIN_RATE_EVAL_RQ, 4).unwrap();
        assert_eq!(
            (single.wins, single.total, single.errors, single.guard_exhausted),
            (parallel.wins, parallel.total, parallel.errors, parallel.guard_exhausted)
        );
    }

    #[test]
    fn score_trailing_empty_team_matches_no_team() {
        let with_empty_team = runtime_score(
            &["宗铭丸 #DCVIDQJX@".to_owned()],
            "!",
            256,
            crate::namerena::eval_name::WIN_RATE_EVAL_RQ,
            1,
        )
        .unwrap();
        let without_team = runtime_score(
            &["宗铭丸 #DCVIDQJX".to_owned()],
            "!",
            256,
            crate::namerena::eval_name::WIN_RATE_EVAL_RQ,
            1,
        )
        .unwrap();
        assert_eq!(with_empty_team.wins, without_team.wins);
    }

    #[test]
    fn score_colon_team_suffix_matches_no_team() {
        let modifier = "\u{0002}";
        let eval_rq = crate::namerena::eval_name::WIN_RATE_EVAL_RQ;
        let with_suffix = vec!["荧屏上的梦想 NWKm7L_6@dream_on_screen qp:6070".to_owned(); 2];
        let without_team = vec!["荧屏上的梦想 NWKm7L_6".to_owned(); 2];

        let with_suffix = runtime_score(&with_suffix, modifier, 256, eval_rq, 1).unwrap();
        let without_team = runtime_score(&without_team, modifier, 256, eval_rq, 1).unwrap();

        assert_eq!(with_suffix.wins, without_team.wins);
        assert_eq!(with_suffix.total, without_team.total);
        assert_eq!(with_suffix.errors, without_team.errors);
        assert_eq!(with_suffix.guard_exhausted, without_team.guard_exhausted);
    }

    #[test]
    fn score_target_sharing_profile_team_does_not_panic() {
        let target = vec!["33554433@\u{0002}".to_owned()];
        let summary = runtime_score(&target, "\u{0002}", 2, crate::namerena::eval_name::WIN_RATE_EVAL_RQ, 1).unwrap();

        assert_eq!(summary.total, 2);
        assert_eq!(summary.errors, 0);
    }

    #[test]
    fn score_match_builder_keeps_single_target_shape() {
        let mut groups = ScoreMatchGroups::new(&["mario".to_owned()], "!");
        groups.set_round(2);
        let base = crate::runtime::PROFILE_START as usize + 6;
        assert_eq!(
            groups.groups,
            vec![
                vec!["mario".to_owned(), format!("{base}@!")],
                vec![format!("{}@!", base + 1), format!("{}@!", base + 2)]
            ]
        );
    }
}

#[cfg(test)]
mod chunk_regressions {
    use super::*;

    #[test]
    fn win_rate_seed_batches_match_scalar_battles() {
        let groups = [
            vec!["Don't_Force_It #f4fMecHe1@Shabby_fish".to_owned(), "gamma@red".to_owned()],
            vec!["涵虚不等式 PFVKEUPBU@TigerStar".to_owned(), "delta@blue".to_owned()],
        ];
        let config = default_custom_runtime_import_config().unwrap();
        let prepared = PreparedRuntimeRunner::from_custom_mixed_roster_with_eval_rq(
            &groups,
            crate::namerena::eval_name::WIN_RATE_EVAL_RQ,
            config,
        )
        .unwrap();
        let mut scalar = prepared.new_reusable_runner();
        let mut batch_prepared = prepared.clone();
        batch_prepared.use_builtin_duel_views(BuiltinWinRateBatch(()));
        let mut batched = batch_prepared.new_reusable_runner();
        let mut seed = String::new();
        let mut seed_scratch = WinRateSeedScratch::new(&prepared, WIN_RATE_SEED_BATCH);
        let carry = 100_000_000 - crate::runtime::PROFILE_START as usize;
        for start in [0, 1, 7, carry - WIN_RATE_SEED_BATCH, carry - 1, carry] {
            let rngs = seed_scratch.prepare_rngs(&prepared, start);
            let states = seed_scratch.small_team_seeds.as_deref_mut().expect("2v2 应启用交错开局准备");
            prepared.battle_roster.refill_small_team_seed_batch(states, rngs);
            let mut seeds = states.iter_mut();
            let end = start + WIN_RATE_SEED_BATCH + 3;
            let mut expected = RuntimeBatchSummary::default();
            for round in start..end {
                prepared.reset_with_seed(&mut scalar, profile_seed_for_round(&mut seed, round)).unwrap();
                let batched_result = seeds.next().map(|state| {
                    batch_prepared.reset_with_prepared_seed(&mut batched, state).unwrap();
                    assert_eq!(batched.input_groups(), scalar.input_groups(), "round={round}");
                    let expected_rng = &scalar.runtime().rng;
                    let actual_rng = &batched.runtime().rng;
                    assert_eq!(
                        (actual_rng.i, actual_rng.j, actual_rng.main_val),
                        (expected_rng.i, expected_rng.j, expected_rng.main_val),
                        "round={round}"
                    );
                    batched.run_to_completion_prevalidated(BATCH_MAX_ROUNDS)
                });
                let result = scalar.run_to_completion_prevalidated(BATCH_MAX_ROUNDS);
                expected.wins += usize::from(scalar.input_group_won(0));
                expected.guard_exhausted += usize::from(result.guard_exhausted);
                if let Some(batched_result) = batched_result {
                    assert_eq!(batched_result, result, "round={round}");
                    assert_eq!(batched.input_group_won(0), scalar.input_group_won(0), "round={round}");
                    assert_eq!(
                        batched.runtime().world.flat_alive(),
                        scalar.runtime().world.flat_alive(),
                        "round={round}"
                    );
                    let expected_rng = &scalar.runtime().rng;
                    let actual_rng = &batched.runtime().rng;
                    assert_eq!(
                        (actual_rng.i, actual_rng.j, actual_rng.main_val),
                        (expected_rng.i, expected_rng.j, expected_rng.main_val),
                        "round={round}"
                    );
                }
            }
            let actual = prepared_runtime_win_rate_range(&batch_prepared, start, end).unwrap();
            assert_eq!(
                (actual.total, actual.wins, actual.errors, actual.guard_exhausted),
                (end - start, expected.wins, 0, expected.guard_exhausted)
            );
        }
    }

    #[test]
    fn chunked_schedulers_preserve_counts_at_uneven_boundaries() {
        let groups = vec![vec!["alpha@red".to_owned()], vec!["beta@blue".to_owned()]];
        let targets = vec!["alpha@red".to_owned()];
        let eval = crate::namerena::eval_name::WIN_RATE_EVAL_RQ;
        for n in [99, 100, 101, 257, 1025] {
            let expected_win = runtime_groups_win_rate(&groups, n, eval, 1).unwrap();
            let expected_score = runtime_score(&targets, "!", n, eval, 1).unwrap();
            for threads in [2, 4] {
                for timed in [false, true] {
                    let win = if timed {
                        runtime_groups_win_rate_timed(&groups, n, eval, threads)
                    } else {
                        runtime_groups_win_rate(&groups, n, eval, threads)
                    }
                    .unwrap();
                    let score = if timed {
                        runtime_score_timed(&targets, "!", n, eval, threads)
                    } else {
                        runtime_score(&targets, "!", n, eval, threads)
                    }
                    .unwrap();
                    for (actual, expected) in [(win, expected_win), (score, expected_score)] {
                        assert_eq!(
                            (actual.wins, actual.total, actual.errors, actual.guard_exhausted),
                            (expected.wins, expected.total, expected.errors, expected.guard_exhausted)
                        );
                    }
                }
            }
        }
    }
}
