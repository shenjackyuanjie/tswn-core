//! 胜率 benchmark 的入口与调度。
//!
//! 这一层处理的是“给定一份已经读好的输入，应该跑哪一种胜率相关 benchmark”：
//! - 自动模式如何根据输入组数分流；
//! - 普通 win-rate 与 group-win-rate 的打印方式；
//! - 分段 buckets 输出的累积统计。

use std::time::{Duration, Instant};

use tswn_core::namerena::eval_name::WIN_RATE_EVAL_RQ;
use tswn_core::runtime::{
    PreparedRuntimeRunner, RuntimeRunner, default_custom_runtime_import_config, prepared_runtime_win_rate_range,
    prepared_runtime_win_rate_range_timed, runtime_groups_win_rate, runtime_groups_win_rate_timed,
};
use tswn_core::win_rate::WinRateTiming;

use crate::args::BenchThreadMode;

use super::common::BenchSummary;
use super::output::{display_group, print_perf_lines};
use super::score::run_bench_score;

/// 把拆开的 groups 重新拼回 namerena raw。
fn groups_to_raw(groups: &[Vec<String>]) -> String {
    groups
        .iter()
        .filter(|group| !group.is_empty())
        .map(|group| group.join("\n"))
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// 自动 benchmark 入口。
pub fn run_benchmark(
    raw: &str,
    n: usize,
    mode: BenchThreadMode,
    threads: Option<usize>,
    perf: bool,
    buckets_step: Option<usize>,
) {
    let (groups, _) = match RuntimeRunner::try_split_namerena_roster(raw.to_owned()) {
        Ok(split) => split,
        Err(error) => return eprintln!("benchmark: {error}"),
    };
    match groups.as_slice() {
        [] => eprintln!("benchmark: 输入为空或无有效玩家"),
        [team] => run_bench_score(team, n, mode, threads, perf, buckets_step),
        _ => run_bench_win_rate(&groups_to_raw(&groups), n, mode, threads, WIN_RATE_EVAL_RQ, perf, buckets_step),
    }
}

/// 普通胜率 benchmark 入口。
pub fn run_bench_win_rate(
    raw: &str,
    n: usize,
    mode: BenchThreadMode,
    threads: Option<usize>,
    eval_rq: f64,
    perf: bool,
    buckets_step: Option<usize>,
) {
    println!("=== 对战胜率测试 ({n} 场) ===");
    print_bench_win_rate_matchup(raw);

    if let Some(step) = buckets_step {
        let summary = bench_win_rate_with_buckets(raw, n, step, eval_rq, perf);
        print_bench_win_rate_summary(summary, perf);
    } else {
        let summary = bench_win_rate_summary(raw, n, mode, threads, eval_rq, perf);
        print_bench_win_rate_summary(summary, perf);
    }
}

/// 打印对阵信息：恰好两队时逐队显示，多组时按序号列出全部组。
fn print_bench_win_rate_matchup(raw: &str) {
    let (groups, _) = RuntimeRunner::split_namerena_into_groups(raw.to_string());
    let groups: Vec<_> = groups.into_iter().filter(|group| !group.is_empty()).collect();

    match groups.as_slice() {
        [team1, team2] => {
            println!("队伍 1: {}", format_group(team1));
            println!("队伍 2: {}", format_group(team2));
        }
        _ => {
            for (index, group) in groups.iter().enumerate() {
                println!("队伍 {}: {}", index + 1, format_group(group));
            }
        }
    }
}

/// 把一组玩家名单规整为展示文本。
fn format_group(group: &[String]) -> String { display_group(&group.join("\n")) }

/// 表头按名次排列，队员名放在最后一列，长队名不会挤开概率列。
pub fn run_rank_distribution(raw: &str, n: usize, thread: u32) {
    let result = tswn_core::cli_api::rank_distribution(raw, n, None, thread).unwrap_or_else(|err| {
        eprintln!("名次统计失败：{err}");
        std::process::exit(1);
    });
    println!("混战名次概率（共 {} 场，未决 {} 场）", result.total, result.unresolved);
    print!("队伍");
    for rank in 1..=result.teams.len() {
        print!("\t第{rank}名");
    }
    println!("\t成员");
    for (index, (team, row)) in result.teams.iter().zip(&result.percentages).enumerate() {
        print!("{}", index + 1);
        for percent in row {
            print!("\t{percent:.2}%");
        }
        println!("\t{}", format_group(team));
    }
}

/// 目标组对多个对手组的逐组胜率测试。
pub fn run_bench_group_win_rate(
    target: &str,
    against: &[String],
    n: usize,
    mode: BenchThreadMode,
    threads: Option<usize>,
    eval_rq: f64,
    perf: bool,
) {
    println!("=== 对组列表胜率测试 ({n} 场) ===");
    println!("target: {}", display_group(target));

    let overall_started = Instant::now();
    let mut accumulated_rate = 0.0;
    let mut accumulated_wins = 0usize;
    let mut accumulated_total = 0usize;
    let mut accumulated_timing = WinRateTiming::default();

    for (index, opponent) in against.iter().enumerate() {
        println!();
        println!("[{}/{}] vs {}", index + 1, against.len(), display_group(opponent));
        let raw = format!("{target}\n\n{opponent}");
        let summary = bench_win_rate_summary(&raw, n, mode, threads, eval_rq, perf);
        println!("胜率: {:.2}%  ({}/{})", summary.win_rate_percent(), summary.wins, summary.total);
        if perf {
            print_perf_lines(summary.elapsed, summary.timing, summary.total);
        }
        accumulated_rate += summary.win_rate_percent();
        accumulated_wins += summary.wins;
        accumulated_total += summary.total;
        accumulated_timing.merge(summary.timing);
    }

    println!();
    println!("平均胜率: {:.2}%", accumulated_rate / against.len().max(1) as f64);
    println!(
        "汇总胜率: {:.2}%  ({}/{})",
        accumulated_wins as f64 * 100.0 / accumulated_total.max(1) as f64,
        accumulated_wins,
        accumulated_total
    );
    if perf {
        print_perf_lines(overall_started.elapsed(), accumulated_timing, accumulated_total);
    }
}

/// 普通 win-rate 的实际执行器。
pub fn bench_win_rate_summary(
    raw: &str,
    n: usize,
    mode: BenchThreadMode,
    threads: Option<usize>,
    eval_rq: f64,
    timed: bool,
) -> BenchSummary {
    let groups = match RuntimeRunner::try_split_namerena_roster(raw.to_owned()) {
        Ok((groups, _)) if groups.len() >= 2 => groups,
        result => {
            match result {
                Err(err) => eprintln!("执行胜率测试失败: {err}"),
                Ok(_) => eprintln!("执行胜率测试失败: 至少需要两支非空队伍"),
            }
            return BenchSummary {
                wins: 0,
                total: 0,
                timing: WinRateTiming::default(),
                elapsed: Duration::default(),
            };
        }
    };
    let started_at = Instant::now();

    let thread = match mode {
        BenchThreadMode::SingleThread => 1,
        BenchThreadMode::Parallel => threads.and_then(|x| u32::try_from(x).ok()).unwrap_or(0),
    };
    let computed = if timed {
        runtime_groups_win_rate_timed(&groups, n, eval_rq, thread)
    } else {
        runtime_groups_win_rate(&groups, n, eval_rq, thread)
    };
    let summary = match computed {
        Ok(summary) => summary,
        Err(err) => {
            eprintln!("执行胜率测试失败: {err}");
            return BenchSummary {
                wins: 0,
                total: 0,
                timing: WinRateTiming::default(),
                elapsed: Duration::default(),
            };
        }
    };

    let mut summary = BenchSummary {
        wins: summary.wins,
        total: summary.total,
        timing: summary.timing,
        elapsed: Duration::default(),
    };

    summary.elapsed = started_at.elapsed();
    summary
}

/// 分段累积胜率测试。按 `step` 将 `n` 场分块，每块结束后输出一次累积胜率。
/// 强制单线程以保证顺序正确。
fn bench_win_rate_with_buckets(raw: &str, n: usize, step: usize, eval_rq: f64, timed: bool) -> BenchSummary {
    let step = step.max(1);
    let (groups, _) = RuntimeRunner::split_namerena_into_groups(raw.to_string());
    let prepared = match (|| -> Result<_, tswn_core::runtime::RuntimeBatchError> {
        let config = default_custom_runtime_import_config()?;
        Ok(PreparedRuntimeRunner::from_custom_mixed_roster_with_eval_rq(
            &groups, eval_rq, config,
        )?)
    })() {
        Ok(prepared) => prepared,
        Err(err) => {
            eprintln!("构建胜率模板失败: {err}");
            return BenchSummary {
                wins: 0,
                total: 0,
                timing: WinRateTiming::default(),
                elapsed: Duration::default(),
            };
        }
    };

    let started_at = Instant::now();
    let mut cumulative_wins = 0usize;
    let mut cumulative_total = 0usize;
    let mut cumulative_timing = WinRateTiming::default();

    let mut offset = 0usize;
    while offset < n {
        let chunk_end = (offset + step).min(n);
        let range = if timed {
            prepared_runtime_win_rate_range_timed(&prepared, offset, chunk_end)
        } else {
            prepared_runtime_win_rate_range(&prepared, offset, chunk_end)
        };
        let chunk = match range {
            Ok(chunk) => chunk,
            Err(err) => {
                eprintln!("分段 [{offset}, {chunk_end}) 胜率测试失败: {err}");
                break;
            }
        };
        cumulative_wins += chunk.wins;
        cumulative_total += chunk.total;
        cumulative_timing.merge(chunk.timing);
        println!(
            "胜率(分段): {:.2}%  ({}/{})",
            cumulative_wins as f64 * 100.0 / cumulative_total.max(1) as f64,
            cumulative_wins,
            cumulative_total,
        );
        offset = chunk_end;
    }

    let mut summary = BenchSummary {
        wins: cumulative_wins,
        total: cumulative_total,
        timing: cumulative_timing,
        elapsed: Duration::default(),
    };
    summary.elapsed = started_at.elapsed();
    summary
}

/// 打印统一风格的 win-rate 摘要。
fn print_bench_win_rate_summary(summary: BenchSummary, perf: bool) {
    let elapsed_secs = summary.elapsed.as_secs_f64();
    let throughput = if elapsed_secs > 0.0 {
        summary.total as f64 / elapsed_secs
    } else {
        0.0
    };
    println!("胜率: {:.2}%  ({}/{})", summary.win_rate_percent(), summary.wins, summary.total);
    println!(
        "耗时: {:.3}s  ({:.1}µs/场, {:.0} 场/s)",
        elapsed_secs,
        summary.elapsed.as_micros() as f64 / summary.total.max(1) as f64,
        throughput
    );
    if perf {
        print_perf_lines(summary.elapsed, summary.timing, summary.total);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn benchmark_preserves_all_input_groups_without_magic_routing() {
        let raw = "!test!\n\naaaa\n\nbbbb@!";
        let (groups, _) = RuntimeRunner::split_namerena_into_groups(raw.into());
        assert_eq!(groups.len(), 3);
        assert_eq!(groups_to_raw(&groups), raw);
    }
}
