# 性能追踪与历史比较

下游 `c4517f0` 的 RC4 字节混入优化三轮同机对照见 [fixed30 报告](reports/runtime-0.7.2-kodu-rc4-fixed30-benchmark.md)，该对照未确认稳定收益。
同一基线叠加固定小队交错初始化的独立三轮对照见 [固定小队报告](reports/runtime-0.7.2-kodu-teams-fixed30-benchmark.md)。

专项记录：[无武器路径成本简报与主线同步（2026-10-29）](reports/performance-branch-2026-10-29.md)。历史优化数字采集于合入新战斗逻辑之前的代码，当前收益需要按最新代码重新测量。

本文用于长期记录 `tswn_core` 在 `tswn-cli bench win-rate` 路径上的性能结果，方便横向比较：

- Bun / JS 历史参考
- `0.2.12`
- `0.2.13`
- `0.2.14`
- `0.2.20`
- `0.3.1`
- `0.3.2`
- `0.4.0` Runtime

本文按版本记录历史测量结果；当前版本性能以第 2 节复测命令的测量为准，性能约束见 [性能准则](guides/performance.md)。历史记录重点对应：

- `0.2.20` 在一轮结果一致性 / SBY diff 收口后，继续回收 `pre_action` / `Hide` / alive-group 热路径的性能回退
- `0.3.1` 在补齐 WASM 查询接口后，按同口径补跑 benchmark，确认当时版本没有新异常，但相较 `0.2.20` 有一小段性能回退
- `0.3.2` 新增 DIY / overlay 覆盖系统，按同口径补跑确认非 DIY 通路无性能回退
- 历史表格记录至 `0.3.2` 的稳定重跑结果，可直接和 `0.3.1`、`0.2.20`、`0.2.14` 做横向比较
- `0.4.0` 的 fixed30、score、win-rate 与 CQP/CQD 统一结果另见 `docs/perf/reports/runtime-0.4.0-baseline.md`
- `0.5.0` 主 Runtime 独立化后的完整发版结果与 0.4.3 同机交替 A/B 见 `docs/perf/reports/runtime-0.5.0-749fcd1-release-benchmark.md`

---

## 1. 口径

- 编译参数：正式留档使用 `--release --features no_debug`；日常快速试跑可用 `--profile release-fast --features no_debug`；长期表格统一收录 `--release --features no_debug` 口径。`0.4.0` 起原生默认 feature 包含 `mimalloc_alloc`；旧版本未启用 allocator 的历史数据保留原口径，不反向改写。
- CLI：`tswn-cli bench win-rate ... --perf`
- 单线程：追加 `--single-thread`
- 多线程：直接使用 CLI 默认线程策略
- 样本：
  - `aaa` vs `bbb`
  - `喘际瞬爆@昀澤` vs `蕾蒂·怀特洛可-65HEZHB264LFPFQ@Squall`

说明：

- Runtime `0.4.0` 的历史回归基线与 legacy score 硬目标见 [`runtime-0.4.0-baseline.md`](reports/runtime-0.4.0-baseline.md)；
- Runtime `0.5.0` 的发版基准与 3% 回退门禁见 [`runtime-0.5.0-749fcd1-release-benchmark.md`](reports/runtime-0.5.0-749fcd1-release-benchmark.md)；
- Runtime `0.7.0` fixed30 的常规留档（20 轮、单线程与自动线程各 10 轮）见 [`runtime-0.7.0-9888bebc-fixed30-benchmark.md`](reports/runtime-0.7.0-9888bebc-fixed30-benchmark.md)，不含同会话 A/B；

- `Bun` 与 `0.2.12` 的数据来自 `docs/releases/0.2.12.md` 中的同机历史记录；
- `0.2.13` 数据来自 detached worktree：`f9b0e3c`；
- `0.2.14` 数据来自当时主线；
- `0.2.20` 数据来自当时工作树（已步进版本号并继续回收本轮性能回退）；
- `0.3.1` 数据来自当时工作树（2026-05-10 按同口径补跑）；
- `100k` 更适合做快速横向参考；
- `1M` 更适合做当前版本之间的稳定吞吐比较。

---

## 2. 30-case 固定 benchmark

`docs/perf/fixed_cases_30` 保留了覆盖 1v1、2v2、多人、队伍、FFA 与复杂状态链的
30 个固定输入。0.5.0 删除旧执行器时，同时删除了依赖双栈对账的 `track_perf_cases`、
`track_score_perf` 等辅助 binary；历史文档中的对应命令不再适用于当前分支。

0.5.0 的 fixed30 与 score 发版测量使用只调用公开主 Runtime API 的临时外部 harness，
构建后未保留源码。被测提交、输入哈希、逐轮中位数和同机 A/B 结果见
[`runtime-0.5.0-749fcd1-release-benchmark.md`](reports/runtime-0.5.0-749fcd1-release-benchmark.md)。
固定输入与 0.4.x 的旧工具输出格式说明继续保存在
[`fixed30-benchmark.md`](guides/fixed30-benchmark.md)，仅作为历史口径。

当前仓库可直接复测的入口包括 `tswn-cli bench win-rate --perf`、OpenBox
`openbox_mem_probe` 和只依赖公开主 Runtime API 的 `perf_runtime` example；命令和发布要求见
[性能准则](guides/performance.md)。`perf_runtime` 支持原始 fixed30 输入的 FFA / 多队语义，并逐文件输出 JSON 行：

```powershell
cargo build -p tswn_core --release --features no_debug --example perf_runtime
target\release\examples\perf_runtime.exe -n 13000 --threads 1 --timed
target\release\examples\perf_runtime.exe -n 13000 --threads 0 --timed
target\release\examples\perf_runtime.exe --mode score -i docs\perf\score\mario.txt -n 13000 --timed
target\release\examples\perf_runtime.exe --mode score -i docs\perf\cqp\sqp6000_first20.txt -n 1000 --timed
```

墙钟包含 Runtime 模板准备和批量执行，排除文件读取与 JSON 序列化；`--timed` 额外输出
逐场 init/fight 计时，采样时应去掉该选项。目录输入按文件名排序，单文件输入可用于 uProf
采样。score 模式对文件中按 namerena 规则拆出的每组分别评分，`-n` 是每组的场数，
默认对手修饰符为 `!`。比较候选改动仍需同会话至少五轮交替 A/B，并检查胜场、errors 和 guard。

管理员态的函数级 CPU 归因统一使用 AMD uProf CLI；其 `report.csv` 可供自动化 agent 读取，
而 `samply` 仅作为人工查看火焰图和时间线的补充。采集命令、报告结构和 A/B 判读约束见
[`amd-uprof.md`](guides/amd-uprof.md)。

2026-09-05 当时版本的 uProf 调查、RC4 实验及受伤被动计划优化的完整 A/B 结果见
[`rc4-profile-2026-09-05.md`](reports/rc4-profile-2026-09-05.md)。

---

## 3. 100k 参考总表

### 3.1 单线程

| 样本           |          Bun 参考 |         `0.2.12` |         `0.2.13` |         `0.2.14` |         `0.2.20` |          `0.3.1` |          `0.3.2` |
| -------------- | ----------------: | ---------------: | ---------------: | ---------------: | ---------------: | ---------------: | ---------------: |
| `aaa` vs `bbb` | `12.674s (1.00x)` | `1.981s (6.40x)` | `1.992s (6.36x)` | `1.825s (6.94x)` | `1.887s (6.72x)` | `1.922s (6.59x)` | `1.901s (6.67x)` |
| `复杂样本`     | `15.524s (1.00x)` | `3.014s (5.15x)` | `3.077s (5.05x)` | `2.792s (5.56x)` | `2.891s (5.37x)` | `2.985s (5.20x)` | `2.951s (5.26x)` |

### 3.2 CLI 多线程

| 样本           |          Bun 参考 |          `0.2.12` |          `0.2.13` |          `0.2.14` |          `0.2.20` |           `0.3.1` |           `0.3.2` |
| -------------- | ----------------: | ----------------: | ----------------: | ----------------: | ----------------: | ----------------: | ----------------: |
| `aaa` vs `bbb` | `12.674s (1.00x)` | `0.269s (47.12x)` | `0.279s (45.43x)` | `0.278s (45.59x)` | `0.291s (43.55x)` | `0.294s (43.11x)` | `0.301s (42.11x)` |
| `复杂样本`     | `15.524s (1.00x)` | `0.411s (37.77x)` | `0.403s (38.52x)` | `0.375s (41.40x)` | `0.471s (32.96x)` | `0.400s (38.81x)` | `0.396s (39.20x)` |

注：`100k` 的多线程 wall-clock 很短，容易受机器瞬时负载和调度抖动影响，因此真正判断版本间稳定差异时，应继续看下面的 `1M` 表。

---

## 4. 1M 长跑表

### 4.1 单线程

| 样本           |  `0.2.13` |  `0.2.14` |  `0.2.20` |   `0.3.1` |   `0.3.2` | `0.3.2` vs `0.3.1` | `0.3.2` vs `0.2.20` |
| -------------- | --------: | --------: | --------: | --------: | --------: | -----------------: | ------------------: |
| `aaa` vs `bbb` | `19.636s` | `18.144s` | `18.438s` | `19.339s` | `19.333s` |              ~持平 |           慢 `4.9%` |
| `复杂样本`     | `30.239s` | `27.851s` | `28.488s` | `30.181s` | `29.437s` |          快 `2.5%` |           慢 `3.3%` |

### 4.2 CLI 多线程

| 样本           | `0.2.13` | `0.2.14` | `0.2.20` |  `0.3.1` |  `0.3.2` | `0.3.2` vs `0.3.1` | `0.3.2` vs `0.2.20` |
| -------------- | -------: | -------: | -------: | -------: | -------: | -----------------: | ------------------: |
| `aaa` vs `bbb` | `2.523s` | `2.516s` | `2.784s` | `2.884s` | `2.800s` |          快 `2.9%` |           慢 `0.6%` |
| `复杂样本`     | `3.859s` | `3.473s` | `3.749s` | `3.811s` | `3.885s` |          慢 `1.9%` |           慢 `3.6%` |

---

## 5. 历史版本 `0.3.2` 快速查看

| 样本           | 单线程 `100k` | 多线程 `100k` | 单线程 `1M` | 多线程 `1M` |
| -------------- | ------------: | ------------: | ----------: | ----------: |
| `aaa` vs `bbb` |      `1.901s` |      `0.301s` |   `19.333s` |    `2.800s` |
| `复杂样本`     |      `2.951s` |      `0.396s` |   `29.437s` |    `3.885s` |

---

## 6. 结论

- **`0.3.2` vs `0.3.1`**：四项 1M 偏差均在 ±3% 以内，属于同机重跑的正常波动。DIY overlay 的修改**没有造成非 DIY 通路的性能回退** —— 所有新增判断都是对 `Option<PlayerOverlay>`（`None`）的指针判空，分支预测器稳定命中，热路径无变化。
- 相较 `0.2.20`，`0.3.2` 在 1M 口径下：
  - 单线程慢约 `3.3%~4.9%`
  - 多线程慢约 `0.6%~3.6%`
- 相较 `0.2.14` 基线仍有一定回退（与 `0.3.1` 基本一致），这部分回退来自 `0.3.0` 引入的 WASM 相关接口层展开，非本次改动引入。
- 综合来看：**`0.3.2` = `0.3.1` 的性能 + overlay 新功能，无额外性能代价。**
