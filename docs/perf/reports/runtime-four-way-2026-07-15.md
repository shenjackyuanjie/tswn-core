# Node.js / Bun / legacy Runtime / runtime 四方性能报告

> 日期：2026-07-15
>
> Runtime 实现锚点：`6bc60cb`
>
> 基准工具锚点：`88cb3eb`
>
> Rust crate：`tswn_core 0.4.2`
>
> JavaScript 基线：`md5.js 0.5.2`

本报告统一复测 Node.js、Bun、当前源码内的 legacy Runtime 和 Runtime。这里的“legacy”是 `tswn_core 0.4.2` 同一份源码中保留的 legacy runtime，不是历史发布版 `0.3.10`；历史 `0.3.10` 只在单独一节中作近似参考。

原始 JSON 保存在本机 `target/four_runtime_890a74b/`，不纳入 Git。四方基准工具提交之后没有再修改 runtime 实现，因此被测 Runtime 仍以 `6bc60cb` 为锚点。

## 1. 总结

Runtime 相对当前 legacy Runtime 的主指标全部超过“节省 30% wall time”的目标：最小提升是普通 win-rate 的 **40.54%**，最大提升是 CQP 双人 score 的 **55.52%**。与 Bun 相比，runtime 在单线程公开接口上快 **10.54～18.85 倍**，在自动多线程 CQP/CQD 矩阵上快 **25.69～127.46 倍**。

| 工作负载 | 规模与计时单位 | Node.js | Bun | legacy Runtime | Runtime | runtime / Node | runtime / Bun | runtime / legacy | runtime 相对 legacy 节省 |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| fixed 双队子集 | 17 case × 1000，µs/场 | 360.136 | 266.079 | 33.250 | **16.067** | 22.41x | 16.56x | 2.07x | **51.67%** |
| 普通 win-rate | 1 case × 13000，总 wall | 2.758 s | 1.819 s | 0.162 s | **0.096 s** | 28.59x | 18.85x | 1.68x | **40.54%** |
| score：mario | 1 组 × 13000，总 wall | 6.228 s | 5.082 s | 0.885 s | **0.482 s** | 12.92x | 10.54x | 1.84x | **45.53%** |
| score：CQP 单人 | 20 组 × 1000，总 wall | 9.894 s | 8.225 s | 1.373 s | **0.757 s** | 13.07x | 10.86x | 1.81x | **44.86%** |
| score：CQP 双人 | 32 组 × 1000，总 wall | 16.141 s | 13.070 s | 2.298 s | **1.022 s** | 15.79x | 12.79x | 2.25x | **55.52%** |
| CQP 单人 1% | 700 × 100，总 wall | 5.807 s | 14.482 s | 0.194 s | **0.114 s** | 51.11x | 127.46x | 1.71x | **41.47%** |
| CQP 单人 10% | 700 × 1000，总 wall | 36.111 s | 70.460 s | 1.860 s | **0.992 s** | 36.39x | 71.01x | 1.87x | **46.65%** |
| CQP 单人 100% | 700 × 10000，总 wall | 287.080 s | 401.856 s | 18.514 s | **9.680 s** | 29.66x | 41.52x | 1.91x | **47.72%** |
| CQD 双人 1% | 1309 × 100，总 wall | 14.982 s | 30.458 s | 0.886 s | **0.485 s** | 30.91x | 62.84x | 1.83x | **45.31%** |
| CQD 双人 10% | 1309 × 1000，总 wall | 112.529 s | 208.383 s | 8.576 s | **4.409 s** | 25.52x | 47.26x | 1.95x | **48.58%** |
| CQD 双人 100% | 1309 × 10000，总 wall | 1016.742 s | 1131.328 s | 89.257 s | **44.044 s** | 23.08x | 25.69x | 2.03x | **50.65%** |

需要同时注意两点：

- Bun 的单线程执行始终比 Node.js 快，但 Bun 的 `worker_threads` 动态矩阵明显比 Node.js 慢；1% 短任务尤其容易被线程通信和任务领取成本放大。
- score、普通 win-rate 和 CQP 单人结果完全一致；CQD 双人在大样本下发现少量逐 matchup 差异，100% 档还有 1 场触发 runtime 的行动保护上限。因此这组结果只证明“性能目标已达”，还不能得出“四方结果完全一致”的结论。

## 2. 环境与计时方式

| 项目 | 值 |
| --- | --- |
| CPU | AMD Ryzen 7 5800X，8 核 16 逻辑处理器 |
| 系统 | Windows，`x86_64-pc-windows-msvc` |
| Node.js | `runtime2.23.1` |
| Bun | `1.4.0` |
| Rust | `rustc 1.99.0-nightly (da80ed070 2026-07-14)`，LLVM 22.1.8 |
| Cargo | `1.99.0-nightly (59800466c 2026-07-07)` |
| sccache | `0.15.0`；只影响编译，不进入运行计时 |
| Rust 构建 | workspace release profile、`no_debug`、原生默认 mimalloc |
| Rust noalias | 新 nightly 已移除 `-Z mutable-noalias`，本次构建未传入该参数 |
| CQP 自动 worker | 每 matchup 100 场使用 24 worker；1000/10000 场使用 32 worker |

计时边界如下：

- Node.js/Bun 单线程项排除进程启动、`md5.js` 加载、通用预热、输入读取和 JSON 序列化；score 保留公开 API 的事件回调与 `raw_data` 累积成本。
- Node.js/Bun 矩阵在全部 worker 完成模块加载和预热之后才开始计时，因此排除了 worker 启动；Rust 矩阵 wall 包含 worker 创建和 profile 准备。这个差异偏向 JavaScript 侧，不会夸大 Rust 的优势。
- fixed、score 和普通 win-rate 采用独立进程多轮中位数。CQP/CQD 的 1% 档四方均取 3 次中位数；10% 档 Node.js/Bun 各 1 次、Rust 各 3 次中位数；100% 档四方各 1 次完整实测，表中没有外推值。
- Node.js/Bun 使用官方 `md5.js` 胜率语义，默认 `rq=6`；OpenBox/CLI 的 Rust CQP 路径按产品现状使用 `keep_rq=true`，即 `rq=4`。后文单列了语义差异诊断。

固定输入为：

- CQP 单人：`docs/perf/cqp/sqp6000_first20.txt` 的 20 组输入，对 `target1.txt` 的 35 组靶子，共 700 个 matchup；
- CQD 双人：`cqp_double_target.txt` 的 32 组输入，对 `target2.txt` 的 41 组靶子。三组 matchup 因左右存在相同 ID/name 被四方统一跳过，实际为 1309 个；
- score：mario、上述 20 组 CQP 单人输入和 32 组 CQD 双人输入；
- fixed：`docs/perf/fixed_cases_30`。官方 `md5.js` 的 `win_rate` 只接受左右两个分组，所以四方 fixed 比较只能使用其中 17 个 1v1/2v2 case；Rust 另外完整运行全部 30 case。

## 3. fixed30

### 3.1 四方可比的 1v1/2v2 子集

每个 case 1000 场，3 次独立运行取中位数。Node.js/Bun 与 runtime 的汇总胜场完全一致；legacy 在 2v2 中多 2 胜。

| 分组 | 场数 | Node.js µs/场 | Bun µs/场 | legacy µs/场 | runtime µs/场 | Node/Bun/legacy/runtime 胜场 |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| 1v1 | 11000 | 280.440 | 197.080 | 21.847 | **10.305** | 5441 / 5441 / 5441 / 5441 |
| 2v2 | 6000 | 510.275 | 391.330 | 54.282 | **26.516** | 3311 / 3311 / 3313 / 3311 |
| 双队合计 | 17000 | 360.136 | 266.079 | 33.250 | **16.067** | 8752 / 8752 / 8754 / 8752 |

### 3.2 Rust 全部 30 case，单线程

每个 case 13000 场，3 次中位数。wall/init/fight 的单位均为 µs/场。

| 分组 | legacy wall | legacy init | legacy fight | runtime wall | runtime init | runtime fight | runtime/legacy 吞吐 | wall 节省 | legacy/runtime 胜场 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| overall | 61.906 | 5.078 | 55.269 | **31.668** | 2.979 | 28.521 | 1.96x | **48.85%** | 150824 / 150858 |
| core_1v1_2v2 | 31.149 | 3.378 | 26.757 | **15.534** | 2.059 | 13.327 | 2.01x | **50.14%** | 112300 / 112305 |
| 1v1 | 20.158 | 2.729 | 16.655 | **9.856** | 1.616 | 8.105 | 2.05x | **51.09%** | 70024 / 70035 |
| 2v2 | 51.533 | 4.592 | 45.480 | **25.689** | 2.826 | 22.697 | 2.01x | **50.15%** | 42276 / 42270 |
| stress_multi | 128.170 | 8.861 | 116.545 | **65.274** | 4.937 | 60.123 | 1.96x | **49.08%** | 23093 / 23119 |

这也回答了 init 的当前基线：完整 fixed30 单线程 overall 中，legacy init 为 **5.078 µs/场**，runtime 为 **2.979 µs/场**，init 时间缩短约 41.34%。

### 3.3 Rust 全部 30 case，自动线程

自动模式使用 20 个内部 worker。下表只比较 wall；init/fight 是 worker 累计 CPU 时间，不能与 wall 相加。

| 分组 | legacy wall µs/场 | runtime wall µs/场 | runtime/legacy 吞吐 | wall 节省 | legacy/runtime 胜场 |
| --- | ---: | ---: | ---: | ---: | --- |
| overall | 6.680 | **3.681** | 1.81x | **44.89%** | 150824 / 150858 |
| core_1v1_2v2 | 3.452 | **1.902** | 1.82x | **44.92%** | 112300 / 112305 |
| 1v1 | 2.306 | **1.298** | 1.78x | **43.72%** | 70024 / 70035 |
| 2v2 | 5.484 | **3.034** | 1.81x | **44.67%** | 42276 / 42270 |
| stress_multi | 13.559 | **7.470** | 1.81x | **44.90%** | 23093 / 23119 |

### 3.4 与历史 `0.3.10` 的近似比较

历史值来自 [`fixed_cases_30_results/perf_cases_0.3.10.md`](../fixed_cases_30_results/perf_cases_0.3.10.md)，不是同一进程下的 A/B 测试，Rust 工具链与代码基线也不同，只能作为版本级近似参考。

| 分组 | 0.3.10 µs/场 | 当前 runtime µs/场 | 约快 | wall 约节省 |
| --- | ---: | ---: | ---: | ---: |
| overall | 68.952 | **31.668** | 2.18x | 54.07% |
| core_1v1_2v2 | 35.354 | **15.534** | 2.28x | 56.07% |
| 1v1 | 22.520 | **9.856** | 2.28x | 56.22% |
| 2v2 | 58.883 | **25.689** | 2.29x | 56.37% |
| stress_multi | 141.170 | **65.274** | 2.16x | 53.76% |

## 4. 普通 win-rate 与 score

### 4.1 普通 win-rate

`left@red` 对 `right@blue`，单线程 13000 场，5 次中位数。

| Runtime | wall | µs/场 | 相对 runtime | 胜场 |
| --- | ---: | ---: | ---: | ---: |
| Node.js | 2.758407 s | 212.185 | runtime 快 28.59x | 7077 |
| Bun | 1.818977 s | 139.921 | runtime 快 18.85x | 7077 |
| legacy Runtime | 0.162270 s | 12.482 | runtime 快 1.68x | 7077 |
| Runtime | **0.096483 s** | **7.422** | — | 7077 |

Rust 细分中，legacy 的 init/fight 分别为 2.097/9.801 µs/场，runtime 为 1.125/6.160 µs/场。

### 4.2 score 单线程裸时间

三种输入均运行 3 次取中位数。所有 Runtime 的胜场逐组一致，Rust legacy/runtime 的 mismatch 均为 0。

| 输入 | 总场数 | Node.js wall / µs | Bun wall / µs | legacy wall / µs | runtime wall / µs | runtime/Bun 吞吐 | runtime/legacy 吞吐 | 胜场 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| mario | 13000 | 6.228 s / 479.103 | 5.082 s / 390.887 | 0.885 s / 68.100 | **0.482 s / 37.096** | 10.54x | 1.84x | 4171 |
| CQP 单人 20 组 | 20000 | 9.894 s / 494.725 | 8.225 s / 411.233 | 1.373 s / 68.648 | **0.757 s / 37.855** | 10.86x | 1.81x | 14513 |
| CQD 双人 32 组 | 32000 | 16.141 s / 504.410 | 13.070 s / 408.443 | 2.298 s / 71.802 | **1.022 s / 31.939** | 12.79x | 2.25x | 30295 |

Rust init/fight 总时间如下：

| 输入 | legacy init | legacy fight | runtime init | runtime fight |
| --- | ---: | ---: | ---: | ---: |
| mario | 0.390 s | 0.476 s | **0.166 s** | **0.313 s** |
| CQP 单人 | 0.611 s | 0.736 s | **0.261 s** | **0.484 s** |
| CQD 双人 | 0.958 s | 1.291 s | **0.325 s** | **0.682 s** |

## 5. CQP/CQD 自动多线程矩阵

### 5.1 性能与吞吐

| 输入 | 档位 | 有效总场数 | worker | Node.js wall | Bun wall | legacy wall | runtime wall | runtime µs/场 | runtime 吞吐 | runtime/legacy |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| CQP 单人 | 1% | 70000 | 24 | 5.807 s | 14.482 s | 0.194 s | **0.114 s** | 1.623 | 616078 场/s | 1.71x |
| CQP 单人 | 10% | 700000 | 32 | 36.111 s | 70.460 s | 1.860 s | **0.992 s** | 1.418 | 705428 场/s | 1.87x |
| CQP 单人 | 100% | 7000000 | 32 | 287.080 s | 401.856 s | 18.514 s | **9.680 s** | 1.383 | 723167 场/s | 1.91x |
| CQD 双人 | 1% | 130900 | 24 | 14.982 s | 30.458 s | 0.886 s | **0.485 s** | 3.703 | 270081 场/s | 1.83x |
| CQD 双人 | 10% | 1309000 | 32 | 112.529 s | 208.383 s | 8.576 s | **4.409 s** | 3.369 | 296865 场/s | 1.95x |
| CQD 双人 | 100% | 13090000 | 32 | 1016.742 s | 1131.328 s | 89.257 s | **44.044 s** | 3.365 | 297203 场/s | 2.03x |

短档中 Bun 的异常劣势不是启动时间：JS 矩阵计时已经排除 worker 启动和模块加载。它反映的是 Bun 1.4.0 在这个细粒度 `worker_threads` 动态任务队列上的实际调度/通信成本。任务变长后该固定成本被摊薄，但 Bun 仍没有追上 Node.js。

### 5.2 结果对账

“差异 matchup”表示该 `player × target` 的汇总胜场不同，不表示有这么多场战斗失败。Node.js 与 Bun 六档逐 matchup 完全一致，因此下表把两者合并为 JS 参考。

| 输入 | 档位 | JS 胜场 | legacy 胜场 / 差异 matchup | runtime 胜场 / 差异 matchup | runtime errors |
| --- | ---: | ---: | ---: | ---: | ---: |
| CQP 单人 | 1% | 20487 | 20487 / 0 | 20487 / 0 | 0 |
| CQP 单人 | 10% | 204526 | 204526 / 0 | 204526 / 0 | 0 |
| CQP 单人 | 100% | 2039817 | 2039817 / 0 | 2039817 / 0 | 0 |
| CQD 双人 | 1% | 62460 | 62458 / 26 | 62460 / 0 | 0 |
| CQD 双人 | 10% | 623330 | 623342 / 112 | 623332 / 4 | 0 |
| CQD 双人 | 100% | 6231102 | 6231227 / 255 | 6231105 / 26 | **1** |

CQD 100% 的唯一错误位于 `player_index=21, target_index=31`：runtime 在 10000 场中记录 4559 胜、1 个错误；诊断确认是单场达到 100000 action 的保护上限，不是输入解析或 worker 崩溃。这个 case 应加入后续卡住/极长对局回归集。

CQD 10% 的四个 JS/runtime 差异为：

| player index | target index | JS | legacy | runtime |
| ---: | ---: | ---: | ---: | ---: |
| 6 | 26 | 605 | 605 | 604 |
| 19 | 26 | 335 | 335 | 336 |
| 21 | 39 | 532 | 532 | 533 |
| 28 | 26 | 501 | 501 | 502 |

为排除 `rq=6` 与 `rq=4` 的影响，基准工具通过临时 `md5.js` 副本把这四组定点复测为 `rq=4`，结果仍与表中相同，说明这四处差异不是 rq 设置不同造成的。100% 档共有 26 个 JS/runtime 差异；其中上述四处已完成 rq 对齐确认，其余 22 处尚未逐个做 rq=4 定点诊断。

因此，正确的结论是：

- CQP 单人六档结果全等，score 与普通 win-rate 也全等；
- CQD 双人的 runtime 已明显比 legacy 更接近官方 JS，但仍存在边界语义差异和一个极长对局保护上限；
- 在这些差异归零或被明确批准为语义变更前，不应把四方结果描述成“完全正确、逐场等价”。

## 6. 回归测试

性能采集完成后运行：

```powershell
cargo test -p tswn_core --features no_debug
```

结果无失败：

- 核心库：584 通过，2 忽略；
- CLI：59 通过；
- runtime trace/辅助工具：3 通过；
- engine 集成：29 通过；
- doctest：2 通过，13 忽略。

`track_cqp_perf` 自身的 2 个单元测试也通过。这些测试能确认代码层面没有回归，但 CQD 的四方结果差异仍以第 5.2 节记录为准，不会因为 `cargo test` 全绿而被掩盖。

## 7. 复测入口

代表性命令如下；正式留档时每轮使用独立进程并写入不同 JSON。

```powershell
# Rust fixed；legacy/runtime 分别执行，自动线程把 --thread 改为 0
target\release\track_perf_cases.exe `
  --case-dir docs\perf\fixed_cases_30 `
  --out-dir target\four_runtime\fixed_runtime `
  --bench-runs 13000 --thread 1 --engine main -q

# Rust score；input 可替换为 CQP 单人或 CQD 双人文件
target\release\track_score_perf.exe `
  --input docs\perf\score\mario.txt `
  --count 13000 --engine both --first main `
  --out target\four_runtime\score_mario.json

# Rust CQP/CQD 同轮 legacy/runtime 对账
target\release\track_cqp_perf.exe `
  --players docs\perf\cqp\sqp6000_first20.txt `
  --targets crates\tswn_openbox\assets\targets\target1.txt `
  --count 1000 --workers 0 --engine both --first main `
  --out target\four_runtime\rust_cqp_10pct.json

# Node.js；把 node 换成 bun 即执行相同 Bun 基准
node scripts\benchmark_md5_runtime.cjs `
  --mode matrix `
  --input docs\perf\cqp\sqp6000_first20.txt `
  --targets crates\tswn_openbox\assets\targets\target1.txt `
  --count 1000 --workers 32 `
  --out target\four_runtime\node_cqp_10pct.json
```

## 8. 最终判断

从性能来看，当前 runtime 已经稳定越过相对当前 legacy 快 30% 的要求，并且不是只在某一个输入上达标：fixed 单线程、stress_multi、自动线程、普通 win-rate、三种 score，以及 CQP/CQD 六个精度档全部达标。与 Node.js/Bun 相比则已经不是小幅领先，而是一个数量级到两个数量级的差距。

从正确性来看，普通 score、普通 win-rate、fixed 双队的 runtime 与 JS、CQP 单人均已对齐；CQD 大样本仍留下 26 个汇总差异 matchup 和 1 场行动保护上限。后续如果继续优化，性能方面可以以这份数据作为新基线，正确性方面则应优先把这批 CQD 边界 case 固定下来并逐步排查缩小。
