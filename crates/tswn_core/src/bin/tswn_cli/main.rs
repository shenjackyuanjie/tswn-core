//! tswn-cli 的主入口与命令分发。
//!
//! 这个文件本身只负责三件事：
//! - 调用 `args::parse()` 解析并归一化命令行输入；
//! - 为交互式命令打印欢迎 banner；
//! - 把解析结果分发到 `fight`、`bench`、`icon`、`to_diy` 等实现模块。
//!
//! 相关模块概览：
//! - `tswn_cli/args/`: `clap` 参数定义、输入来源统一、子命令映射。
//! - `tswn_cli/fight/`: 普通对战、diff 输出。
//! - `tswn_cli/bench/`: 评分 / 胜率基准测试、批量评估、`namer-pf`。
//! - `tswn_cli/icon.rs`: 图标预览、base64 导出、文件保存。
//! - `tswn_cli/to_diy.rs`: DIY / OL 覆盖文本导出。
//!
//! 现在入口改成目录下的 `main.rs`，门面模块改成各自目录里的 `mod.rs`，
//! 编译器会按 Rust 默认模块规则自动解析子模块，因此不再需要 `#[path = ...]`。
//!
//! 顶层命令概览：
//! - `fight`: 使用 BattleSession 运行对战，支持 `--jsonl` 和 `--max-rounds`。
//! - `runtime diff`: 用主 Runtime 按 runner diff 格式输出。
//! - `runtime normalized-run`: 输出主 Runtime 的 normalized run。
//! - `bench auto`: 按输入组数自动切换评分基准测试或胜率基准测试。
//! - `bench win-rate`: 显式比较两队胜率。
//! - `bench rank-distribution`：统计同场混战各支队伍的名次概率。
//! - `bench group-win-rate`: 目标组对多个对手组逐个统计并汇总平均胜率。
//! - `bench batch-rate` / `bench cqp`: 批量计算选手组对靶子组列表的平均胜率。
//! - `bench pair`: 评估选手与队友二人组的 top-head 胜率和。
//! - `namer-pf`: 输出与 ica-plugin `/namer-pf` 对齐的五项评分（pp/pd/qp/qd/sum）；
//!   `--metric` 逐项配置屏幕阈值与输出文件，`--skill-board` 输出技能榜。
//! - `icon show|b64|save`: 预览、导出或保存玩家图标。
//! - `to-diy`: 将名字导出为 DIY/OL overlay 格式。
//!
//! 输出约定：
//! - 默认会打印欢迎 banner，便于交互式使用。
//! - `fight --jsonl`、`runtime`、`namer-pf` 会跳过 banner，避免污染机器可读输出。
//!
//! 输入约定：
//! - 原始对战/benchmark 输入使用 namerena raw 文本，组与组之间用空行分隔。
//! - `bench batch-rate` / `bench cqp` 使用文件列表时，每行一组，组内默认用 `+` 分隔多个名字；带权靶子可用 TOML。
//! - `bench pair` 的选手和队友文件每行一个组合，选手默认用 `+`，队友默认用 `++`，可分别切换。
//! - `to-diy` 单号模式接收一个名字，文件模式按行批量处理。
//!
//! 示例：
//! ```bash
//! tswn-cli fight -r "mario\nluigi\n\npeach\nbowser"
//! tswn-cli runtime diff -r "mario\nluigi\n\npeach\nbowser"
//! tswn-cli bench auto -r "mario" -n 10000 --perf
//! tswn-cli bench win-rate -r "mario\nluigi" -n 10000 -t 4
//! tswn-cli bench group-win-rate -l "mario" -a "luigi" -a "peach" -n 10000
//! tswn-cli bench cqp -l targets.txt -p players.txt --min-screen 60.5
//! tswn-cli bench pair -l targets.txt -p players.txt --teammate-list teammates.txt --head 3
//! tswn-cli namer-pf -r "mario\nluigi"
//! tswn-cli namer-pf -r "mario\nluigi" --metric pp:8000 --metric sum
//! tswn-cli namer-pf -f names.txt --skill-board score_now.toml
//! tswn-cli to-diy -r "mario@team+fire" -o diy.txt
//! tswn-cli icon show mario luigi
//! ```

// 批量与评分热路径与 lib 一致，刻意以多个 `&mut` 缓冲参数复用分配，避免每局重新分配；
// 为此放宽 clippy 的参数数量上限。参见 bench 批量入口。
#![allow(clippy::too_many_arguments)]

/// CLI 参数解析与命令表示。
mod args;
/// benchmark 子命令实现。
mod bench;
/// fight 与 runtime 诊断子命令实现。
mod fight;
/// icon 子命令实现。
mod icon;
/// to-diy 导出子命令实现。
mod to_diy;

use args::ParsedCommand;

/// 打印启动横幅与版本信息。
fn print_banner() {
    println!("欢迎来到 tswn - {}, 使用 --help/-h 获取帮助信息谢谢喵", tswn_core::version());
    println!("WARNING: ALPHA 版本, 仅供测试使用, 已知有 bug, 暂未实现: 天卫、Boss、武器");
    println!("发现行为不一致请不要惊慌, 呼叫 shenjack 即可 (qq: 3695888)（欢迎入群 hack: 935216900）");
}

/// CLI 入口：解析参数，非 jsonl 场景打印横幅，并按 `ParsedCommand` 分派到各子命令。
fn main() {
    let cli = args::parse().unwrap_or_else(|err| err.exit());

    if !matches!(
        cli.command,
        ParsedCommand::Fight { jsonl: true, .. }
            | ParsedCommand::RuntimeDiff { .. }
            | ParsedCommand::RuntimeNormalizedRun { .. }
            | ParsedCommand::NamerPf { .. }
    ) {
        print_banner();
    }

    match cli.command {
        ParsedCommand::Fight { raw, jsonl, max_rounds } => fight::run(raw, jsonl, max_rounds),
        ParsedCommand::RuntimeDiff { raw } => fight::run_diff(raw),
        ParsedCommand::RuntimeNormalizedRun { raw, max_rounds } => fight::run_runtime_normalized(raw, max_rounds),
        ParsedCommand::BenchAuto {
            raw,
            n,
            mode,
            threads,
            perf,
            buckets_step,
        } => bench::run_benchmark(&raw, n, mode, threads, perf, buckets_step),
        ParsedCommand::BenchRankDistribution { raw, n, thread } => bench::run_rank_distribution(&raw, n, thread),
        ParsedCommand::BenchWinRate {
            team1,
            team2,
            n,
            mode,
            threads,
            perf,
            keep_rq,
            buckets_step,
        } => {
            let eval_rq = if keep_rq {
                tswn_core::namerena::eval_name::DEFAULT_EVAL_RQ
            } else {
                tswn_core::namerena::eval_name::WIN_RATE_EVAL_RQ
            };
            let raw = format!("{team1}\n\n{team2}");
            bench::run_bench_win_rate(&raw, n, mode, threads, eval_rq, perf, buckets_step);
        }
        ParsedCommand::BenchGroupWinRate {
            target,
            against,
            n,
            mode,
            threads,
            perf,
            keep_rq,
        } => {
            let eval_rq = if keep_rq {
                tswn_core::namerena::eval_name::DEFAULT_EVAL_RQ
            } else {
                tswn_core::namerena::eval_name::WIN_RATE_EVAL_RQ
            };
            bench::run_bench_group_win_rate(&target, &against, n, mode, threads, eval_rq, perf);
        }
        ParsedCommand::BenchBatchRate {
            target_groups,
            target_factors,
            target_factored,
            player_groups,
            player_labels,
            n,
            mode,
            threads,
            perf,
            keep_rq,
            verbose,
            out_file,
            force,
            log,
            pure,
            min_screen,
            min_file,
            wr_precision,
            show_matchups,
            sort,
            clean_label,
        } => {
            let eval_rq = if keep_rq {
                tswn_core::namerena::eval_name::DEFAULT_EVAL_RQ
            } else {
                tswn_core::namerena::eval_name::WIN_RATE_EVAL_RQ
            };
            bench::run_bench_batch_rate(
                &target_groups,
                &target_factors,
                target_factored,
                &player_groups,
                &player_labels,
                n,
                mode,
                threads,
                eval_rq,
                verbose,
                perf,
                out_file.as_deref(),
                force,
                log,
                pure,
                min_screen,
                min_file,
                wr_precision,
                show_matchups,
                bench::ScoreOutputOptions { sort, clean_label },
            );
        }
        ParsedCommand::BenchPair {
            target_groups,
            target_factors,
            target_factored,
            teammate_factored,
            teammate_factors,
            players,
            player_labels,
            teammates,
            teammate_labels,
            head,
            n,
            mode,
            threads,
            perf,
            keep_rq,
            verbose,
            detail,
            detail_min,
            out_file,
            force,
            log,
            pure,
            min_screen,
            min_file,
            wr_precision,
            sort,
            clean_label,
        } => {
            let eval_rq = if keep_rq {
                tswn_core::namerena::eval_name::DEFAULT_EVAL_RQ
            } else {
                tswn_core::namerena::eval_name::WIN_RATE_EVAL_RQ
            };
            bench::run_bench_pair(
                &target_groups,
                &target_factors,
                target_factored,
                &players,
                &player_labels,
                &teammates,
                &teammate_labels,
                head,
                n,
                mode,
                threads,
                eval_rq,
                verbose,
                perf,
                out_file.as_deref(),
                force,
                log,
                pure,
                min_screen,
                min_file,
                wr_precision,
                bench::PairOptions {
                    teammate_factored,
                    teammate_factors,
                    detail,
                    detail_min,
                },
                bench::ScoreOutputOptions { sort, clean_label },
            );
        }
        ParsedCommand::NamerPf {
            raw,
            n,
            threads,
            keep_rq,
            precision,
            metrics,
            no_screen,
            skill_board_config,
            skill_board_output,
        } => {
            let eval_rq = if keep_rq {
                tswn_core::namerena::eval_name::DEFAULT_EVAL_RQ
            } else {
                tswn_core::namerena::eval_name::WIN_RATE_EVAL_RQ
            };
            bench::run_namer_pf(
                &raw,
                n,
                threads,
                eval_rq,
                precision,
                &metrics,
                bench::NamerPfOutputOptions {
                    no_screen,
                    skill_board_config,
                    skill_board_output,
                },
            );
        }
        ParsedCommand::IconShow { names } => icon::print_icons(&names),
        ParsedCommand::IconB64 { names } => {
            if let Err(err) = icon::print_icon_b64(&names) {
                eprintln!("{err}");
                std::process::exit(1);
            }
        }
        ParsedCommand::IconSave { dir, names } => {
            if let Err(err) = icon::save_icons(&dir, &names) {
                eprintln!("{err}");
                std::process::exit(1);
            }
        }
        ParsedCommand::ToDiy {
            names,
            from_file,
            out_file,
            old,
            minions,
            details,
        } => to_diy::run(&names, from_file, out_file.as_deref(), old, minions, details),
    }
}
