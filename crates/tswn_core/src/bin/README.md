# tswn_core 二进制入口

当前 crate 提供六个二进制目标（`tswn-cli` 与 `track_test` 在 `Cargo.toml` 中显式声明，其余由 Cargo 自动发现 `src/bin/*.rs`）：

| bin | 用途 | feature |
| --- | --- | --- |
| `tswn-cli` | 对战、评分、胜率、图标与 DIY/OL 导出 | 默认可用 |
| `track` | 将 `track test` 转发到测试 checkpoint 工具 | 默认可用 |
| `track_test` | 记录、比较和维护测试失败集 | `aux_bins` |
| `clever-search` | 批量 Clever 搜索实验与对照（输出 JSONL） | 默认可用 |
| `clever-score-compare` | 被测侧 Clever 对全员原版的配对评分实验（输出 JSONL） | 默认可用 |
| `selfplay-dump` | 自对弈与搜索滚出终点的神经网络状态采样导出 | 默认可用 |

## tswn-cli

```powershell
cargo run -p tswn_core --bin tswn-cli -- --help
cargo run -p tswn_core --bin tswn-cli -- fight -f input.txt
cargo run -p tswn_core --bin tswn-cli -- fight --jsonl -f input.txt --max-rounds 20000
cargo run -p tswn_core --bin tswn-cli -- runtime diff -f input.txt
cargo run -p tswn_core --bin tswn-cli -- bench win-rate -f input.txt -n 10000
cargo run -p tswn_core --bin tswn-cli -- bench rank-distribution -r "甲\n\n乙\n\n丙" -n 1000
cargo run -p tswn_core --bin tswn-cli -- runtime normalized-run -f input.txt --max-rounds 20000
```

`fight` / `fight --jsonl` 使用 BattleSession，`runtime diff` 与 `bench` 使用主 Runtime。旧 raw、顶层 diff、--out-raw 和 !test! 自动路由已移除。CLI 不提供执行器选择器或 parity 子命令。

## track / track_test

```powershell
cargo build -p tswn_core --features aux_bins --bin track --bin track_test
./target/debug/track test --help
cargo run -p tswn_core --features aux_bins --bin track_test -- --help
```

`track test` 优先调用同目录的 `track_test`，因此先按上述命令构建两个二进制；当前 Cargo fallback 不会自动启用 `aux_bins`。也可直接用带 `aux_bins` 的 `cargo run` 调用 `track_test`。`track` 只提供 `test` 转发。主 Runtime 的正式 release 回归不经过该 checkpoint 工具，而统一运行：

```powershell
python scripts/check_runtime_release.py --corpus
```

## clever-search

基于 `CombatRuntime::run_search_round` 的多线程批量搜索实验入口（每个工作线程内部串行搜索，按独立对局并行）。详细策略背景见 [Clever 说明](../../../../docs/clever-search.md#ssh-服务器运行)。

```powershell
cargo run --release -p tswn_core --bin clever-search --features "no_debug,mimalloc_alloc" -- --input roster.txt --matches 256 --workers 8 --samples 16 --horizon 128 --shortlist 4 --seed 1
cargo run --release -p tswn_core --bin clever-search --features "no_debug,mimalloc_alloc" -- --legacy --input roster.txt --matches 256 --workers 8 --seed 1
```

主要参数：`--input <PATH>`（必填，空行分队）、`--search-team <N>`（省略则双方均搜索）、`--legacy`（双方使用原版策略作基线）、`--matches`（默认 `1`）、`--workers`（默认 `1`）、`--samples`（默认 `16`）、`--horizon`（默认 `128`）、`--shortlist`（默认 `4`）、`--max-rounds`（默认 `20000`）、`--seed`（默认 `1`）。每场输出一行 JSON。

## clever-score-compare

使用同一批 profile 序列与空战斗 seed，分别运行“仅被测侧及队友启用 Clever、对手原版”与“全员原版”的配对评分对照（`pp` / `pd` / `qp` / `qd`）。参见 [本机配对评分验收](../../../../docs/clever-search.md#本机配对评分验收)。

```powershell
cargo run --release -p tswn_core --bin clever-score-compare --features "no_debug,mimalloc_alloc" -- --name alpha --rounds 256 --workers 4
cargo run --release -p tswn_core --bin clever-score-compare --features "no_debug,mimalloc_alloc" -- --name alpha --mode qd --rounds 10000 --workers 4
```

主要参数：`--name <NAME>`（必填，可重复传入）、`--mode <pp|pd|qp|qd>`（省略则运行全部四种，可重复）、`--rounds`（`1..=10000`，默认 `10000`）、`--workers`（默认 `1`）、`--samples`（默认 `16`）、`--horizon`（默认 `128`）、`--shortlist`（默认 `4`）。每组 `(name, mode)` 输出一行 JSON，包含双方评分、万分制差值、配对近似 95% 区间、精确双侧 McNemar p 值与截断场数。

## selfplay-dump

用于采集 `nn_eval` 状态特征样本并写入二进制文件（`VERSION=3`，头部为 `[magic u32][version u32][dims u32][samples u64]`，后接 `[特征..., 标签(±1), stage(0/1/2), name_group]`）。

```powershell
# 默认模式：按 pp/pd/qp/qd 四模式采样回合起点特征，以终局胜负标注 ±1
cargo run --release -p tswn_core --bin selfplay-dump --features "no_debug,mimalloc_alloc" -- --names names.txt --out selfplay.bin --max-samples 2000000 --workers 40

# 滚出终点模式：采集搜索估值调用点（需显式设置 TSWN_DUMP_VALUE=1），以蒙特卡洛续战标注 ±1
$env:TSWN_DUMP_VALUE = "1"
cargo run --release -p tswn_core --bin selfplay-dump --features "no_debug,mimalloc_alloc" -- --names names.txt --out rollout.bin --rollout-ends
```

主要参数：`--names <PATH>`（必填，每行 `名字@队伍`）、`--out <PATH>`（必填）、`--max-samples`（默认 `2000000`）、`--workers`（默认 `40`）、`--stride`（默认 `1000`）、`--games-per-job`（`1..=10000`，默认 `4`）、`--every`（每 K 轮采样一次，默认 `1`）、`--rollout-ends`（需 `TSWN_DUMP_VALUE=1`）。
