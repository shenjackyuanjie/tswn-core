//! 对齐 core CLI 的同步高层 C 接口：校验输入，再返回 JSON 或 DIY 文本。
//!
//! 返回 `TSWN_OK` 时输出才可读取；失败不保证改写输出，建议调用前设为 `{NULL, 0}`。
//! 所有输出均不保证 NUL 结尾，必须按 `len` 读取并交由本库释放。每次状态型调用
//! 清除当前线程的旧错误，并将领域错误或可捕获的 panic 写入 last_error；内存耗尽、
//! 失效指针及 `panic=abort` 不属于可恢复错误。数组及字符串在调用后不再借用。
//! 胜率和评分的 `n` 表示试验次数，`thread=0/1/n` 表示自动/单线程/指定线程。

use std::ffi::c_char;

use serde::Serialize;
use tswn_core::cli_api::{self as core_cli_api, CliApiError, JsonRuntimeNormalizedRun};

use crate::{
    FfiError, ffi_boundary, ffi_error_with_code, read_f64_array, read_utf8, read_utf8_array, tswn_status_t, tswn_str_t,
    write_json_result, write_string_result,
};

/// 胜率统计的 JSON 输出结构：胜/负场数、胜率与初始化、战斗耗时（纳秒）。
#[derive(Serialize)]
struct JsonWinRateResult {
    wins: usize,
    total: usize,
    win_rate: f64,
    init_nanos: u64,
    fight_nanos: u64,
}

/// 分组胜率的 JSON 输出：对手组文本与对应的 `JsonWinRateResult`。
#[derive(Serialize)]
struct JsonGroupWinRateResult {
    opponent: String,
    result: JsonWinRateResult,
}

/// 分数 bench 的 JSON 输出：分数、胜负数、错误数与耗时。
#[derive(Serialize)]
struct JsonScoreResult {
    score: f64,
    wins: usize,
    total: usize,
    errors: usize,
    init_nanos: u64,
    fight_nanos: u64,
}

/// namer pf 的 JSON 输出：组内玩家、指标标签、各指标得分与总分。
#[derive(Serialize)]
struct JsonNamerPfResult {
    group: Vec<String>,
    modes: Vec<String>,
    scores: Vec<f64>,
    total_score: f64,
}

/// 批量胜率的 JSON 输出：标签、平均与聚合胜率、有效/跳过对阵数与耗时。
#[derive(Serialize)]
struct JsonBatchRateResult {
    label: String,
    avg_win_rate: f64,
    aggregate_win_rate: f64,
    wins: usize,
    total: usize,
    valid_matchups: usize,
    skipped_matchups: usize,
    init_nanos: u64,
    fight_nanos: u64,
}

/// pair 胜率榜单单项：玩家名与胜率。
#[derive(Serialize)]
struct JsonPairRateEntry {
    name: String,
    rate: f64,
}

/// pair 胜率的 JSON 输出：榜单入选数、top 列表、聚合胜率与耗时等汇总。
#[derive(Serialize)]
struct JsonPairRateResult {
    label: String,
    final_score: f64,
    head: usize,
    selected: usize,
    top_pairs: Vec<JsonPairRateEntry>,
    aggregate_win_rate: f64,
    wins: usize,
    total: usize,
    valid_matchups: usize,
    skipped_matchups: usize,
    init_nanos: u64,
    fight_nanos: u64,
}

/// 图标结构化信息：边框样式、形状列表、背景/前景颜色索引与 RGB、消耗颜色数，供 FFI 以 JSON 暴露。
#[derive(Serialize)]
struct JsonIconInfo {
    border_style: usize,
    shapes: Vec<usize>,
    bg_color_idx: usize,
    bg_color: [u8; 3],
    fg_color_indices: Vec<usize>,
    fg_colors: Vec<[u8; 3]>,
    colors_consumed: usize,
}

/// 把 `u128` 纳秒计时饱和转换为 `u64`，超出 `u64::MAX` 时截断为最大值，避免 JSON 序列化失败。
fn nanos_to_u64(value: u128) -> u64 { u64::try_from(value).unwrap_or(u64::MAX) }

/// 把 `CliApiError` 映射为 FFI 错误：输入/参数/不支持项映射 `TSWN_ERR_INVALID_ARGUMENT`，其余映射 `TSWN_ERR_RUNNER`，并保留 core 稳定错误码。
pub fn cli_api_error(err: CliApiError) -> FfiError {
    let status = match &err {
        CliApiError::InvalidInput(_) | CliApiError::InvalidArgument(_) | CliApiError::UnsupportedOption(_) => {
            tswn_status_t::TSWN_ERR_INVALID_ARGUMENT
        }
        _ => tswn_status_t::TSWN_ERR_RUNNER,
    };
    ffi_error_with_code(status, err.code().as_str(), err.to_string())
}

impl From<core_cli_api::WinRateResult> for JsonWinRateResult {
    fn from(value: core_cli_api::WinRateResult) -> Self {
        Self {
            wins: value.wins,
            total: value.total,
            win_rate: value.win_rate,
            init_nanos: nanos_to_u64(value.init_nanos),
            fight_nanos: nanos_to_u64(value.fight_nanos),
        }
    }
}

impl From<core_cli_api::GroupWinRateResult> for JsonGroupWinRateResult {
    fn from(value: core_cli_api::GroupWinRateResult) -> Self {
        Self {
            opponent: value.opponent,
            result: value.result.into(),
        }
    }
}

impl From<core_cli_api::ScoreResult> for JsonScoreResult {
    fn from(value: core_cli_api::ScoreResult) -> Self {
        Self {
            score: value.score,
            wins: value.wins,
            total: value.total,
            errors: value.errors,
            init_nanos: nanos_to_u64(value.init_nanos),
            fight_nanos: nanos_to_u64(value.fight_nanos),
        }
    }
}

impl From<core_cli_api::NamerPfResult> for JsonNamerPfResult {
    fn from(value: core_cli_api::NamerPfResult) -> Self {
        Self {
            group: value.group,
            modes: value.modes,
            scores: value.scores,
            total_score: value.total_score,
        }
    }
}

impl From<core_cli_api::BatchRateResult> for JsonBatchRateResult {
    fn from(value: core_cli_api::BatchRateResult) -> Self {
        Self {
            label: value.label,
            avg_win_rate: value.avg_win_rate,
            aggregate_win_rate: value.aggregate_win_rate,
            wins: value.wins,
            total: value.total,
            valid_matchups: value.valid_matchups,
            skipped_matchups: value.skipped_matchups,
            init_nanos: nanos_to_u64(value.init_nanos),
            fight_nanos: nanos_to_u64(value.fight_nanos),
        }
    }
}

impl From<core_cli_api::PairRateEntry> for JsonPairRateEntry {
    fn from(value: core_cli_api::PairRateEntry) -> Self {
        Self {
            name: value.name,
            rate: value.rate,
        }
    }
}

impl From<core_cli_api::PairRateResult> for JsonPairRateResult {
    fn from(value: core_cli_api::PairRateResult) -> Self {
        Self {
            label: value.label,
            final_score: value.final_score,
            head: value.head,
            selected: value.selected,
            top_pairs: value.top_pairs.into_iter().map(Into::into).collect(),
            aggregate_win_rate: value.aggregate_win_rate,
            wins: value.wins,
            total: value.total,
            valid_matchups: value.valid_matchups,
            skipped_matchups: value.skipped_matchups,
            init_nanos: nanos_to_u64(value.init_nanos),
            fight_nanos: nanos_to_u64(value.fight_nanos),
        }
    }
}

impl From<core_cli_api::IconInfo> for JsonIconInfo {
    fn from(value: core_cli_api::IconInfo) -> Self {
        Self {
            border_style: value.border_style,
            shapes: value.shapes,
            bg_color_idx: value.bg_color_idx,
            bg_color: value.bg_color,
            fg_color_indices: value.fg_color_indices,
            fg_colors: value.fg_colors,
            colors_consumed: value.colors_consumed,
        }
    }
}

/// # Safety
///
/// `raw_text_utf8` 必须是有效的 UTF-8 C 字符串；`out_json` 必须指向可写输出位置。
/// 返回的 JSON 字符串需要由调用方使用 `tswn_str_free` 释放。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tswn_win_rate_summary_json(
    raw_text_utf8: *const c_char,
    n: usize,
    thread: u32,
    out_json: *mut tswn_str_t,
) -> tswn_status_t {
    unsafe { tswn_win_rate_summary_json_with_eval_rq(raw_text_utf8, n, thread, crate::tswn_win_rate_eval_rq(), out_json) }
}

/// 按显式评估口径计算第一组的胜率摘要 JSON，包含 wins/total、百分比和纳秒耗时。
///
/// # Safety
///
/// `raw_text_utf8` 是 NUL 结尾的队伍文本；非空 `out_json` 必须对齐且可写。
/// 所有输入仅在调用期间借用，输出不得与输入重叠或覆盖未释放的库资源。
/// 成功结果归调用方所有，需用 `tswn_str_free` 释放；错误处理遵循本模块约定。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tswn_win_rate_summary_json_with_eval_rq(
    raw_text_utf8: *const c_char,
    n: usize,
    thread: u32,
    eval_rq: f64,
    out_json: *mut tswn_str_t,
) -> tswn_status_t {
    ffi_boundary(|| {
        let raw = unsafe { read_utf8(raw_text_utf8, "raw_text_utf8")? };
        let result = core_cli_api::win_rate_summary(&raw, n, Some(eval_rq), thread).map_err(cli_api_error)?;
        write_json_result(out_json, &JsonWinRateResult::from(result))
    })
}

/// 使用默认胜率口径返回同场混战的队伍名次表。
///
/// # Safety
///
/// 输入为有效 UTF-8 C 字符串，输出指针须可写；成功后使用 `tswn_str_free` 释放。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tswn_rank_distribution_json(
    raw_text_utf8: *const c_char,
    n: usize,
    thread: u32,
    out_json: *mut tswn_str_t,
) -> tswn_status_t {
    unsafe { tswn_rank_distribution_json_with_eval_rq(raw_text_utf8, n, thread, crate::tswn_win_rate_eval_rq(), out_json) }
}

/// 使用指定评估口径返回各队名次的次数与百分比。
///
/// # Safety
///
/// 输入指针须指向 NUL 结尾的 UTF-8 字符串，输出指针须对齐、可写且不与输入重叠。
/// 成功输出归调用方所有，须以 `tswn_str_free` 释放。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tswn_rank_distribution_json_with_eval_rq(
    raw_text_utf8: *const c_char,
    n: usize,
    thread: u32,
    eval_rq: f64,
    out_json: *mut tswn_str_t,
) -> tswn_status_t {
    ffi_boundary(|| {
        let raw = unsafe { read_utf8(raw_text_utf8, "raw_text_utf8")? };
        let result = core_cli_api::rank_distribution(&raw, n, Some(eval_rq), thread).map_err(cli_api_error)?;
        write_json_result(out_json, &result)
    })
}

/// 将两个多行队伍文本组合为对局，使用默认胜率口径返回摘要 JSON。
///
/// # Safety
///
/// 两个队伍指针均指向 NUL 结尾字符串；非空 `out_json` 必须对齐且可写。
/// 所有输入仅在调用期间借用，输出不得与输入重叠或覆盖未释放的库资源。
/// 成功结果归调用方所有，需用 `tswn_str_free` 释放；错误处理遵循本模块约定。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tswn_team_win_rate_summary_json(
    team1_utf8: *const c_char,
    team2_utf8: *const c_char,
    n: usize,
    thread: u32,
    out_json: *mut tswn_str_t,
) -> tswn_status_t {
    unsafe {
        tswn_team_win_rate_summary_json_with_eval_rq(team1_utf8, team2_utf8, n, thread, crate::tswn_win_rate_eval_rq(), out_json)
    }
}

/// 按显式 `eval_rq` 比较两个队伍；`n` 为试验次数，`thread=0/1/n` 表示自动/单线程/指定线程。
///
/// # Safety
///
/// 两个队伍指针均指向 NUL 结尾字符串；非空 `out_json` 必须对齐且可写。
/// 所有输入仅在调用期间借用，输出不得与输入重叠或覆盖未释放的库资源。
/// 成功结果归调用方所有，需用 `tswn_str_free` 释放；错误处理遵循本模块约定。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tswn_team_win_rate_summary_json_with_eval_rq(
    team1_utf8: *const c_char,
    team2_utf8: *const c_char,
    n: usize,
    thread: u32,
    eval_rq: f64,
    out_json: *mut tswn_str_t,
) -> tswn_status_t {
    ffi_boundary(|| {
        let team1 = unsafe { read_utf8(team1_utf8, "team1_utf8")? };
        let team2 = unsafe { read_utf8(team2_utf8, "team2_utf8")? };
        let result = core_cli_api::team_win_rate_summary(&team1, &team2, n, Some(eval_rq), thread).map_err(cli_api_error)?;
        write_json_result(out_json, &JsonWinRateResult::from(result))
    })
}

/// 依次比较 target 与 against 中每个队伍，按输入顺序返回带 opponent 的 JSON 数组。
///
/// # Safety
///
/// `target_utf8` 指向 NUL 结尾字符串；`against_utf8` 包含 `against_len` 个有效字符串指针，长度为零时可为空；非空 `out_json` 对齐且可写。
/// 所有输入仅在调用期间借用，输出不得与输入重叠或覆盖未释放的库资源。
/// 成功结果归调用方所有，需用 `tswn_str_free` 释放；错误处理遵循本模块约定。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tswn_group_win_rate_summary_json(
    target_utf8: *const c_char,
    against_utf8: *const *const c_char,
    against_len: usize,
    n: usize,
    thread: u32,
    out_json: *mut tswn_str_t,
) -> tswn_status_t {
    unsafe {
        tswn_group_win_rate_summary_json_with_eval_rq(
            target_utf8,
            against_utf8,
            against_len,
            n,
            thread,
            crate::tswn_win_rate_eval_rq(),
            out_json,
        )
    }
}

/// 按显式评估口径批量比较 target 与 against；数组结果与对手输入一一对应。
///
/// # Safety
///
/// `target_utf8` 指向 NUL 结尾字符串；`against_utf8` 包含 `against_len` 个有效字符串指针，长度为零时可为空；非空 `out_json` 对齐且可写。
/// 所有输入仅在调用期间借用，输出不得与输入重叠或覆盖未释放的库资源。
/// 成功结果归调用方所有，需用 `tswn_str_free` 释放；错误处理遵循本模块约定。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tswn_group_win_rate_summary_json_with_eval_rq(
    target_utf8: *const c_char,
    against_utf8: *const *const c_char,
    against_len: usize,
    n: usize,
    thread: u32,
    eval_rq: f64,
    out_json: *mut tswn_str_t,
) -> tswn_status_t {
    ffi_boundary(|| {
        let target = unsafe { read_utf8(target_utf8, "target_utf8")? };
        let against = unsafe { read_utf8_array(against_utf8, against_len, "against_utf8")? };
        let result = core_cli_api::group_win_rate_summary(&target, &against, n, Some(eval_rq), thread).map_err(cli_api_error)?;
        let json = result.into_iter().map(JsonGroupWinRateResult::from).collect::<Vec<_>>();
        write_json_result(out_json, &json)
    })
}

/// 使用默认胜率口径执行单项评分；`mode_utf8` 指定评分模式而非任意命令行。
///
/// # Safety
///
/// `raw_text_utf8` 和 `mode_utf8` 均指向 NUL 结尾字符串；非空 `out_json` 对齐且可写。
/// 所有输入仅在调用期间借用，输出不得与输入重叠或覆盖未释放的库资源。
/// 成功结果归调用方所有，需用 `tswn_str_free` 释放；错误处理遵循本模块约定。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tswn_score_json(
    raw_text_utf8: *const c_char,
    n: usize,
    mode_utf8: *const c_char,
    thread: u32,
    out_json: *mut tswn_str_t,
) -> tswn_status_t {
    unsafe { tswn_score_json_with_eval_rq(raw_text_utf8, n, mode_utf8, thread, crate::tswn_win_rate_eval_rq(), out_json) }
}

/// 使用显式评估口径执行单项评分，返回分数、胜场、总场及失败统计的 JSON。
///
/// # Safety
///
/// `raw_text_utf8` 和 `mode_utf8` 均指向 NUL 结尾字符串；非空 `out_json` 对齐且可写。
/// 所有输入仅在调用期间借用，输出不得与输入重叠或覆盖未释放的库资源。
/// 成功结果归调用方所有，需用 `tswn_str_free` 释放；错误处理遵循本模块约定。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tswn_score_json_with_eval_rq(
    raw_text_utf8: *const c_char,
    n: usize,
    mode_utf8: *const c_char,
    thread: u32,
    eval_rq: f64,
    out_json: *mut tswn_str_t,
) -> tswn_status_t {
    ffi_boundary(|| {
        let raw = unsafe { read_utf8(raw_text_utf8, "raw_text_utf8")? };
        let mode = unsafe { read_utf8(mode_utf8, "mode_utf8")? };
        let result = core_cli_api::score(&raw, n, &mode, Some(eval_rq), thread).map_err(cli_api_error)?;
        write_json_result(out_json, &JsonScoreResult::from(result))
    })
}

/// 对输入组执行多模式评分；空 modes 使用默认模式，`keep_rq != 0` 选择普通构建口径。
///
/// # Safety
///
/// `raw_text_utf8` 为 NUL 结尾文本；modes 数组具有 `modes_len` 个有效字符串指针，零长可为空；非空 `out_json` 对齐且可写。
/// 所有输入仅在调用期间借用，输出不得与输入重叠或覆盖未释放的库资源。
/// 成功结果归调用方所有，需用 `tswn_str_free` 释放；错误处理遵循本模块约定。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tswn_namer_pf_json(
    raw_text_utf8: *const c_char,
    n: usize,
    modes_utf8: *const *const c_char,
    modes_len: usize,
    keep_rq: u8,
    thread: u32,
    out_json: *mut tswn_str_t,
) -> tswn_status_t {
    ffi_boundary(|| {
        let raw = unsafe { read_utf8(raw_text_utf8, "raw_text_utf8")? };
        let modes = unsafe { read_utf8_array(modes_utf8, modes_len, "modes_utf8")? };
        let result = core_cli_api::namer_pf(&raw, n, if modes.is_empty() { None } else { Some(modes) }, keep_rq != 0, thread)
            .map_err(cli_api_error)?;
        let json = result.into_iter().map(JsonNamerPfResult::from).collect::<Vec<_>>();
        write_json_result(out_json, &json)
    })
}

/// 批量比较候选组与目标组，返回每个候选的平均胜率和累计统计。
///
/// # Safety
///
/// 输入数组分别有对应长度个 NUL 结尾字符串指针；零长数组可为空。`player_labels_utf8=NULL` 表示自动标签，否则标签须与候选组对应；非空 `out_json` 对齐且可写。
/// 所有输入仅在调用期间借用，输出不得与输入重叠或覆盖未释放的库资源。
/// 成功结果归调用方所有，需用 `tswn_str_free` 释放；错误处理遵循本模块约定。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tswn_batch_rate_json(
    target_groups_utf8: *const *const c_char,
    target_groups_len: usize,
    player_groups_utf8: *const *const c_char,
    player_groups_len: usize,
    n: usize,
    player_labels_utf8: *const *const c_char,
    player_labels_len: usize,
    keep_rq: u8,
    thread: u32,
    out_json: *mut tswn_str_t,
) -> tswn_status_t {
    ffi_boundary(|| {
        let target_groups = unsafe { read_utf8_array(target_groups_utf8, target_groups_len, "target_groups_utf8")? };
        let player_groups = unsafe { read_utf8_array(player_groups_utf8, player_groups_len, "player_groups_utf8")? };
        let player_labels = unsafe { read_utf8_array(player_labels_utf8, player_labels_len, "player_labels_utf8")? };
        let result = core_cli_api::batch_rate(
            &target_groups,
            &player_groups,
            n,
            (!player_labels_utf8.is_null()).then_some(player_labels),
            keep_rq != 0,
            thread,
        )
        .map_err(cli_api_error)?;
        let json = result.into_iter().map(JsonBatchRateResult::from).collect::<Vec<_>>();
        write_json_result(out_json, &json)
    })
}

/// 按目标权重汇总批量胜率；`target_factors` 与目标组一一对应，而非逐玩家权重。
///
/// # Safety
///
/// 各字符串数组有对应长度个有效 C 字符串指针；权重指针可读取 `target_factors_len` 个对齐的 double，零长可为空。标签可为空以自动生成；非空 `out_json` 对齐且可写。
/// 所有输入仅在调用期间借用，输出不得与输入重叠或覆盖未释放的库资源。
/// 成功结果归调用方所有，需用 `tswn_str_free` 释放；错误处理遵循本模块约定。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tswn_batch_rate_factored_json(
    target_groups_utf8: *const *const c_char,
    target_groups_len: usize,
    target_factors: *const f64,
    target_factors_len: usize,
    player_groups_utf8: *const *const c_char,
    player_groups_len: usize,
    n: usize,
    player_labels_utf8: *const *const c_char,
    player_labels_len: usize,
    keep_rq: u8,
    thread: u32,
    out_json: *mut tswn_str_t,
) -> tswn_status_t {
    ffi_boundary(|| {
        let target_groups = unsafe { read_utf8_array(target_groups_utf8, target_groups_len, "target_groups_utf8")? };
        let target_factors = unsafe { read_f64_array(target_factors, target_factors_len, "target_factors")? };
        let player_groups = unsafe { read_utf8_array(player_groups_utf8, player_groups_len, "player_groups_utf8")? };
        let player_labels = unsafe { read_utf8_array(player_labels_utf8, player_labels_len, "player_labels_utf8")? };
        let result = core_cli_api::batch_rate_factored(
            &target_groups,
            &target_factors,
            &player_groups,
            n,
            (!player_labels_utf8.is_null()).then_some(player_labels),
            keep_rq != 0,
            thread,
        )
        .map_err(cli_api_error)?;
        let json = result.into_iter().map(JsonBatchRateResult::from).collect::<Vec<_>>();
        write_json_result(out_json, &json)
    })
}

/// 为每个玩家评估搭档组合；`head` 决定参与最终汇总的头部搭档数量。
///
/// # Safety
///
/// 目标、玩家和搭档数组各含对应长度个有效 C 字符串指针；零长数组可为空；非空 `out_json` 对齐且可写。
/// 所有输入仅在调用期间借用，输出不得与输入重叠或覆盖未释放的库资源。
/// 成功结果归调用方所有，需用 `tswn_str_free` 释放；错误处理遵循本模块约定。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tswn_pair_rate_json(
    target_groups_utf8: *const *const c_char,
    target_groups_len: usize,
    players_utf8: *const *const c_char,
    players_len: usize,
    teammates_utf8: *const *const c_char,
    teammates_len: usize,
    head: usize,
    n: usize,
    keep_rq: u8,
    thread: u32,
    out_json: *mut tswn_str_t,
) -> tswn_status_t {
    ffi_boundary(|| {
        let target_groups = unsafe { read_utf8_array(target_groups_utf8, target_groups_len, "target_groups_utf8")? };
        let players = unsafe { read_utf8_array(players_utf8, players_len, "players_utf8")? };
        let teammates = unsafe { read_utf8_array(teammates_utf8, teammates_len, "teammates_utf8")? };
        let result = core_cli_api::pair_rate(&target_groups, &players, &teammates, head, n, keep_rq != 0, thread)
            .map_err(cli_api_error)?;
        let json = result.into_iter().map(JsonPairRateResult::from).collect::<Vec<_>>();
        write_json_result(out_json, &json)
    })
}

/// 带目标权重的搭档评分；返回头部搭档、最终得分及有效/跳过对局统计。
///
/// # Safety
///
/// 各字符串数组有对应长度个有效 C 字符串指针；权重指针可读取 `target_factors_len` 个对齐的 double，零长可为空；非空 `out_json` 对齐且可写。
/// 所有输入仅在调用期间借用，输出不得与输入重叠或覆盖未释放的库资源。
/// 成功结果归调用方所有，需用 `tswn_str_free` 释放；错误处理遵循本模块约定。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tswn_pair_rate_factored_json(
    target_groups_utf8: *const *const c_char,
    target_groups_len: usize,
    target_factors: *const f64,
    target_factors_len: usize,
    players_utf8: *const *const c_char,
    players_len: usize,
    teammates_utf8: *const *const c_char,
    teammates_len: usize,
    head: usize,
    n: usize,
    keep_rq: u8,
    thread: u32,
    out_json: *mut tswn_str_t,
) -> tswn_status_t {
    ffi_boundary(|| {
        let target_groups = unsafe { read_utf8_array(target_groups_utf8, target_groups_len, "target_groups_utf8")? };
        let target_factors = unsafe { read_f64_array(target_factors, target_factors_len, "target_factors")? };
        let players = unsafe { read_utf8_array(players_utf8, players_len, "players_utf8")? };
        let teammates = unsafe { read_utf8_array(teammates_utf8, teammates_len, "teammates_utf8")? };
        let result = core_cli_api::pair_rate_factored(
            &target_groups,
            &target_factors,
            &players,
            &teammates,
            head,
            n,
            keep_rq != 0,
            thread,
        )
        .map_err(cli_api_error)?;
        let json = result.into_iter().map(JsonPairRateResult::from).collect::<Vec<_>>();
        write_json_result(out_json, &json)
    })
}

/// 将单个名字转换为 DIY 文本；`old != 0` 选择旧版格式，`minions != 0` 包含随从。
///
/// # Safety
///
/// `name_utf8` 为 NUL 结尾字符串；非空 `out_result` 对齐且可写。结果为纯文本而非 JSON，同样使用 `tswn_str_free` 释放。
/// 所有输入仅在调用期间借用，输出不得与输入重叠或覆盖未释放的库资源。
/// 成功结果归调用方所有，需用 `tswn_str_free` 释放；错误处理遵循本模块约定。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tswn_to_diy(
    name_utf8: *const c_char,
    old: u8,
    minions: u8,
    out_result: *mut tswn_str_t,
) -> tswn_status_t {
    ffi_boundary(|| {
        let name = unsafe { read_utf8(name_utf8, "name_utf8")? };
        let value = core_cli_api::to_diy(&name, old != 0, minions != 0).map_err(cli_api_error)?;
        write_string_result(out_result, value)
    })
}

/// 按输入顺序批量转换 DIY，返回字符串数组 JSON；任一转换失败则整次调用失败。
///
/// # Safety
///
/// `names_utf8` 含 `names_len` 个有效 C 字符串指针，零长可为空；非空 `out_json` 对齐且可写。
/// 所有输入仅在调用期间借用，输出不得与输入重叠或覆盖未释放的库资源。
/// 成功结果归调用方所有，需用 `tswn_str_free` 释放；错误处理遵循本模块约定。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tswn_to_diy_batch_json(
    names_utf8: *const *const c_char,
    names_len: usize,
    old: u8,
    minions: u8,
    out_json: *mut tswn_str_t,
) -> tswn_status_t {
    ffi_boundary(|| {
        let names = unsafe { read_utf8_array(names_utf8, names_len, "names_utf8")? };
        let value = core_cli_api::to_diy_batch(&names, old != 0, minions != 0).map_err(cli_api_error)?;
        write_json_result(out_json, &value)
    })
}

/// 解析名字的图标构成信息并返回 JSON；结果包含形状与颜色索引，不含 PNG 数据。
///
/// # Safety
///
/// `name_utf8` 为 NUL 结尾字符串；非空 `out_json` 对齐且可写。
/// 所有输入仅在调用期间借用，输出不得与输入重叠或覆盖未释放的库资源。
/// 成功结果归调用方所有，需用 `tswn_str_free` 释放；错误处理遵循本模块约定。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tswn_icon_info_json(name_utf8: *const c_char, out_json: *mut tswn_str_t) -> tswn_status_t {
    ffi_boundary(|| {
        let name = unsafe { read_utf8(name_utf8, "name_utf8")? };
        let value = JsonIconInfo::from(core_cli_api::icon_info(&name));
        write_json_result(out_json, &value)
    })
}

/// 解析分组文本为 JSON 字符串数组；`double_plus != 0` 启用双加号分组语法。
///
/// # Safety
///
/// `content_utf8` 为 NUL 结尾字符串；非空 `out_json` 对齐且可写。
/// 所有输入仅在调用期间借用，输出不得与输入重叠或覆盖未释放的库资源。
/// 成功结果归调用方所有，需用 `tswn_str_free` 释放；错误处理遵循本模块约定。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tswn_parse_group_lines_json(
    content_utf8: *const c_char,
    double_plus: u8,
    out_json: *mut tswn_str_t,
) -> tswn_status_t {
    ffi_boundary(|| {
        let content = unsafe { read_utf8(content_utf8, "content_utf8")? };
        let value = core_cli_api::parse_group_lines(&content, double_plus != 0);
        write_json_result(out_json, &value)
    })
}

/// 以默认 custom Runtime 生成诊断轨迹 JSON；`max_rounds` 是正数回合上限，不是回放帧数。
///
/// # Safety
///
/// `raw_text_utf8` 为 NUL 结尾队伍文本；非空 `out_json` 对齐且可写。完整轨迹保存在内存中，大小随回合数增长。
/// 所有输入仅在调用期间借用，输出不得与输入重叠或覆盖未释放的库资源。
/// 成功结果归调用方所有，需用 `tswn_str_free` 释放；错误处理遵循本模块约定。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tswn_default_custom_runtime_normalized_run_json(
    raw_text_utf8: *const c_char,
    max_rounds: usize,
    out_json: *mut tswn_str_t,
) -> tswn_status_t {
    ffi_boundary(|| {
        let raw = unsafe { read_utf8(raw_text_utf8, "raw_text_utf8")? };
        let value = core_cli_api::default_custom_runtime_normalized_run(&raw, max_rounds).map_err(cli_api_error)?;
        write_json_result(out_json, &JsonRuntimeNormalizedRun::from(value))
    })
}

/// # Safety
///
/// `raw_text_utf8` 必须是有效的 UTF-8 C 字符串，且 `out_json` 必须可写。
/// 返回的 JSON 字符串必须用 `tswn_str_free` 释放。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tswn_battle_replay_json(
    raw_text_utf8: *const c_char,
    max_rounds: usize,
    eval_rq: f64,
    include_icons: u8,
    out_json: *mut tswn_str_t,
) -> tswn_status_t {
    ffi_boundary(|| {
        let raw = unsafe { read_utf8(raw_text_utf8, "raw_text_utf8")? };
        let result = core_cli_api::battle_replay(
            &raw,
            core_cli_api::BattleOptions {
                eval_rq,
                include_icons: include_icons != 0,
                max_rounds,
                ..core_cli_api::BattleOptions::default()
            },
        )
        .map_err(cli_api_error)?;
        write_json_result(out_json, &result)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_normalized_run_json_matches_default_run_golden_shape() {
        let run = core_cli_api::default_custom_runtime_normalized_run("left@red\n\nright@blue\n", 1)
            .expect("default custom runtime run should execute");
        let json = JsonRuntimeNormalizedRun::from(run);

        assert_eq!(json.rounds.len(), 1);
        assert_eq!(json.winner_team, None);
        assert_eq!(json.guard_exhausted, true);
        assert_eq!(json.total_score, 77);

        let round = &json.rounds[0];
        assert_eq!(round.winner_team, None);
        assert_eq!(round.round, 1);
        assert_eq!(round.total_score, 77);
        assert_eq!(round.rng_i, 74);
        assert_eq!(round.rng_j, 92);
        assert_eq!(round.entity_ids, vec![1, 2]);
        assert_eq!(round.teams, vec![0, 1]);
        assert_eq!(round.hp, vec![262, 288]);
        assert_eq!(round.magic_point, vec![23, 16]);
        assert_eq!(round.defense, vec![6, 56]);
        assert_eq!(round.resistance, vec![52, 25]);
        assert_eq!(round.alive, vec![true, true]);
        assert_eq!(round.round_order, vec![0, 1]);
        assert_eq!(round.flat_alive, vec![0, 1]);
        assert_eq!(round.team_alive, vec![vec![0], vec![1]]);
        assert_eq!(round.alive_group_count, 2);

        assert_eq!(round.actions.len(), 1);
        let action = &round.actions[0];
        assert_eq!(action.round, 1);
        assert_eq!(action.actor, 1);
        assert_eq!(action.target, 0);
        assert_eq!(action.amount, 36);

        assert_eq!(round.frames.len(), 3);
        let frame = &round.frames[0];
        assert_eq!(frame.message, "[0]发起攻击");
        assert_eq!(frame.caster, 1);
        assert_eq!(frame.target, 0);
        assert_eq!(frame.targets, Vec::<usize>::new());
        assert_eq!(frame.param, None);
        assert_eq!(frame.score, 0);
        assert_eq!(frame.delay0, 1000);
        assert_eq!(frame.delay1, 100);
        assert_eq!(frame.update_type, "none");

        let frame = &round.frames[1];
        assert_eq!(frame.message, "[1]受到[2]点伤害");
        assert_eq!(frame.caster, 1);
        assert_eq!(frame.target, 0);
        assert_eq!(frame.targets, Vec::<usize>::new());
        assert_eq!(frame.param, None);
        assert_eq!(frame.score, 77);
        assert_eq!(frame.delay0, 1154);
        assert_eq!(frame.delay1, 100);
        assert_eq!(frame.update_type, "none");

        let frame = &round.frames[2];
        assert_eq!(frame.message, "\n");
        assert_eq!(frame.caster, 0);
        assert_eq!(frame.target, 0);
        assert_eq!(frame.targets, Vec::<usize>::new());
        assert_eq!(frame.param, None);
        assert_eq!(frame.score, 0);
        assert_eq!(frame.delay0, 0);
        assert_eq!(frame.delay1, 0);
        assert_eq!(frame.update_type, "next_line");
    }

    #[test]
    fn runtime_normalized_run_json_rejects_zero_max_rounds() {
        let raw = std::ffi::CString::new("left@red\n\nright@blue\n").unwrap();
        let mut out = tswn_str_t::default();

        let status = unsafe { tswn_default_custom_runtime_normalized_run_json(raw.as_ptr(), 0, &mut out) };

        assert_eq!(status, tswn_status_t::TSWN_ERR_INVALID_ARGUMENT);
        assert_eq!(out.len, 0);
        assert!(out.ptr.is_null());

        let err = crate::tswn_last_error_message();
        let message =
            unsafe { std::str::from_utf8_unchecked(std::slice::from_raw_parts(err.ptr as *const u8, err.len)).to_owned() };
        unsafe { crate::tswn_str_free(err) };
        assert_eq!(message, "runtime max_rounds must be positive");
    }

    #[test]
    fn battle_replay_json_exposes_shared_render_shape() {
        let raw = std::ffi::CString::new("left@red\n\nright@blue\n").unwrap();
        let mut out = tswn_str_t::default();

        let status = unsafe {
            tswn_battle_replay_json(
                raw.as_ptr(),
                tswn_core::runtime::BINDING_COMPLETION_MAX_ROUNDS,
                crate::tswn_default_eval_rq(),
                0,
                &mut out,
            )
        };

        assert_eq!(status, tswn_status_t::TSWN_OK);
        let json = unsafe { std::str::from_utf8(std::slice::from_raw_parts(out.ptr as *const u8, out.len)).unwrap() };
        let value: serde_json::Value = serde_json::from_str(json).unwrap();
        assert_eq!(value["finished"], true);
        assert!(value["frames"].as_array().is_some_and(|frames| !frames.is_empty()));
        assert!(value["initial_states"].as_array().is_some_and(|states| states.len() == 2));
        unsafe { crate::tswn_str_free(out) };
    }

    #[test]
    fn battle_replay_exposes_stable_c_error_code() {
        let raw = std::ffi::CString::new("left\n\nright").unwrap();
        let mut out = tswn_str_t::default();
        let status = unsafe { tswn_battle_replay_json(raw.as_ptr(), 0, crate::tswn_default_eval_rq(), 0, &mut out) };

        assert_eq!(status, tswn_status_t::TSWN_ERR_INVALID_ARGUMENT);
        let code_value = crate::tswn_last_error_code();
        let code = unsafe {
            std::str::from_utf8(std::slice::from_raw_parts(code_value.ptr as *const u8, code_value.len))
                .unwrap()
                .to_owned()
        };
        unsafe { crate::tswn_str_free(code_value) };
        assert_eq!(code, "INVALID_ARGUMENT");
    }
}
