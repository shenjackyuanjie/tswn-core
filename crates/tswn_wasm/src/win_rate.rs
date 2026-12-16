//! WASM 胜率计算逻辑。
//!
//! 提供 `WinRateSession`（分批次步进执行，支持进度轮询）及 `run_win_rate_sync`
//! 一次性同步函数，计算第一组玩家对其余组的胜率百分比。
//! 会话复用准备后的阵容并按试验索引累计；step 只拆计算批次，不负责事件循环调度。
//! JS 端显式 free 释放模板；progress/result 返回独立快照，可在完成前读取。

use tsify::Ts;
use tswn_core::Runner;
use tswn_core::runtime::{PreparedRuntimeRunner, default_custom_runtime_import_config, prepared_runtime_win_rate_range_timed};
use wasm_bindgen::prelude::*;

use crate::convert::{ts_in, ts_out};
use crate::error::{WasmResult, invalid_input, runner_init_failed, unsupported_option, win_rate_invalid_groups};
use crate::model::{WinRateOptions, WinRateProgress, WinRateResult, WinRateTiming};

/// 多队名次表的分批采样会话，每次 step 返回全部已采样对局的累计表。
#[wasm_bindgen]
pub struct RankDistributionSession {
    inner: tswn_core::cli_api::RankDistributionSession,
}

#[wasm_bindgen]
impl RankDistributionSession {
    #[wasm_bindgen(constructor)]
    pub fn new(raw_input: String, eval_rq: Option<f64>) -> WasmResult<RankDistributionSession> {
        crate::install_panic_hook();
        let inner = tswn_core::cli_api::RankDistributionSession::new(&raw_input, eval_rq).map_err(crate::error::cli_api_error)?;
        Ok(Self { inner })
    }

    /// 从下一局开始追加 count 场，可在 Worker 中按需读取中途结果。
    #[wasm_bindgen(unchecked_return_type = "RankDistribution")]
    pub fn step(&mut self, count: usize) -> WasmResult<JsValue> {
        self.inner.step(count, 1).map_err(crate::error::cli_api_error)?;
        crate::battle::dto_to_js(&self.inner.result())
    }
}

/// 校验输入并构建预备 runner：至少需要两支非空队伍。
fn build_prepared_runner(raw_input: String, eval_rq: f64) -> WasmResult<PreparedRuntimeRunner> {
    if raw_input.trim().is_empty() {
        return Err(invalid_input("rawInput is empty"));
    }

    let (groups, _) = Runner::try_split_namerena_into_groups(raw_input)
        .map_err(|error| invalid_input(error.to_string()))?;
    let group_count = groups.iter().filter(|group| !group.is_empty()).count();
    if group_count < 2 {
        return Err(win_rate_invalid_groups());
    }

    let config = default_custom_runtime_import_config().map_err(|error| runner_init_failed(format!("{error:?}")))?;
    PreparedRuntimeRunner::from_custom_mixed_roster_with_eval_rq(&groups, eval_rq, config)
        .map_err(|error| runner_init_failed(format!("{error:?}")))
}

/// 把纳秒计数收敛到 u64，溢出取最大值。
fn nanos_to_u64(value: u128) -> u64 { u64::try_from(value).unwrap_or(u64::MAX) }

#[wasm_bindgen]
/// 保存准备阵容与累计统计的分批胜率对象，不自行创建 Worker 或异步调度。
///
/// 宿主在 step 之间让出事件循环，并在结束或失败后 free；total_rounds=0 时立即完成。
/// 只有 thread=0/1 可用，其他值返回 UNSUPPORTED_OPTION。
pub struct WinRateSession {
    prepared: PreparedRuntimeRunner,
    total_rounds: usize,
    next_round: usize,
    wins: usize,
    eval_rq: f64,
    init_nanos: u64,
    fight_nanos: u64,
}

impl WinRateSession {
    /// 计算当前进度与累计统计快照。
    fn progress_value(&self) -> WinRateProgress {
        let rounds_done = self.next_round;
        let percent = if rounds_done == 0 {
            0.0
        } else {
            self.wins as f64 * 100.0 / rounds_done as f64
        };

        WinRateProgress {
            done: rounds_done >= self.total_rounds,
            rounds_done,
            total_rounds: self.total_rounds,
            wins: self.wins,
            percent,
        }
    }

    /// 取当前胜率结果快照。
    pub fn result_value(&self) -> WinRateResult {
        let progress = self.progress_value();
        WinRateResult {
            done: progress.done,
            rounds_done: progress.rounds_done,
            total_rounds: progress.total_rounds,
            wins: progress.wins,
            percent: progress.percent,
            timing: Some(WinRateTiming {
                init_nanos: self.init_nanos,
                fight_nanos: self.fight_nanos,
            }),
        }
    }

    /// 推进一批回合并累加胜场与耗时。
    fn step_internal(&mut self, batch_size: usize) -> WasmResult<WinRateProgress> {
        let batch_size = batch_size.max(1);
        let batch_end = self.total_rounds.min(self.next_round.saturating_add(batch_size));
        let summary = prepared_runtime_win_rate_range_timed(&self.prepared, self.next_round, batch_end)
            .map_err(|error| runner_init_failed(error.to_string()))?;
        self.wins += summary.wins;
        self.init_nanos = self.init_nanos.saturating_add(nanos_to_u64(summary.timing.init_nanos));
        self.fight_nanos = self.fight_nanos.saturating_add(nanos_to_u64(summary.timing.fight_nanos));

        self.next_round = batch_end;
        Ok(self.progress_value())
    }

    /// 内部构造：创建胜率会话并校验线程选项。
    pub fn new_internal(raw_input: String, total_rounds: usize, options: WinRateOptions) -> WasmResult<Self> {
        let eval_rq = options.resolved_eval_rq();
        let _thread = options.resolved_thread().map_err(unsupported_option)?;
        let prepared = build_prepared_runner(raw_input, eval_rq)?;
        Ok(Self {
            prepared,
            total_rounds,
            next_round: 0,
            wins: 0,
            eval_rq,
            init_nanos: 0,
            fight_nanos: 0,
        })
    }
}

/// 同步跑完全部轮数并返回胜率结果。
pub fn run_win_rate_sync(raw_input: String, total_rounds: usize, options: WinRateOptions) -> WasmResult<WinRateResult> {
    let mut session = WinRateSession::new_internal(raw_input, total_rounds, options)?;
    let _ = session.step_internal(total_rounds.max(1))?;
    Ok(session.result_value())
}

#[wasm_bindgen]
impl WinRateSession {
    /// JS 构造函数：创建胜率会话并安装 panic hook。
    #[wasm_bindgen(constructor)]
    pub fn new(raw_input: String, total_rounds: usize, options: Option<Ts<WinRateOptions>>) -> WasmResult<WinRateSession> {
        crate::install_panic_hook();
        let options = ts_in(options)?;
        Self::new_internal(raw_input, total_rounds, options)
    }

    /// 是否已完成全部轮数。
    pub fn is_finished(&self) -> bool { self.next_round >= self.total_rounds }

    /// 当前进度快照。
    pub fn progress(&self) -> WasmResult<Ts<WinRateProgress>> { ts_out(&self.progress_value()) }

    /// 同步执行至多 batch_size 次剩余试验；省略为 100，0 按 1 处理，完成后不再新增试验。
    pub fn step(&mut self, batch_size: Option<usize>) -> WasmResult<Ts<WinRateProgress>> {
        self.step_internal(batch_size.unwrap_or(100)).and_then(|progress| ts_out(&progress))
    }

    /// 复制当前累计结果，不要求已完成；宿主应检查 done，percent 的分母是 rounds_done。
    pub fn result(&self) -> WasmResult<Ts<WinRateResult>> { ts_out(&self.result_value()) }

    /// 会话使用的评估口径。
    pub fn eval_rq(&self) -> f64 { self.eval_rq }
}
