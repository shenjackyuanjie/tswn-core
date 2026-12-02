# 性能文档与数据

[返回文档中心](../README.md)

报告中的数字按采样时的版本、提交与机器环境解读，不同口径之间不能直接横向比较。旧执行器与临时 harness 的命令可能已不可用，当前发布约束见 [性能准则](guides/performance.md)。

## 方法与追踪

- [性能优化与验证准则](guides/performance.md)：构建口径、行为回归、同机 A/B、PGO 与采样。
- [性能追踪与历史比较](benchmark-history.md)：含当前 `perf_runtime` 复测入口。
- [AMD uProf 采样指南](guides/amd-uprof.md)。
- [fixed30 固定输入与历史工具口径](guides/fixed30-benchmark.md)。
- [OpenBox pair 并行基准（`openbox_pair_probe`）](guides/openbox-pair-probe.md)：
  headless 复测 OpenBox `pair` 后端的入口、参数、输出约定与同机 A/B 流程。

## 调查报告

- [普通双队胜率的分身、主动技能判定与开局名单复测（2026-12-02）](reports/ordinary-win-rate-followup-2026-12-02.md)
- [普通双队选敌、自动回合与分身优化的八线程复测（2026-12-02）](reports/ordinary-win-rate-duel-2026-12-02.md)
- [普通 1v1、2v2 胜率 CLI 的八线程 PGO 复测（2026-12-01）](reports/ordinary-win-rate-pgo-2026-12-01.md)
- [普通 1v1、2v2 的回合开销与候选优化复测（2026-12-01）](reports/ordinary-round-cost-2026-12-01.md)
- [可见战斗片段的侧栏快照优化（2026-11-23）](reports/replay-sidebar-2026-11-23.md)：快照去重、会话端到端配对基准和逐帧对拍。
- [无武器路径成本简报与主线同步（2026-10-29）](reports/performance-branch-2026-10-29.md)：保留核心优化结论、边界、验证及复现入口，不在分支顶层堆积逐轮数据。

- [维护前后完整性能与正确性复测（2026-10-24）](reports/maintenance-2026-10-24.md)：34配置五轮A/B、三组七轮独立确认、绑定长尾与17项正确性门禁；明确记录PWP真实校准缺口。
- [Openbox 实时通路基线（2026-09-29）](reports/openbox-live-2026-09-29.md)：LiveFeed、首条结果延迟与实时输出。
- [Openbox 全面检查报告（2026-09-29）](reports/openbox-review-2026-09-29.md)：缓存、文件排序、矩阵有界窗口与 GUI 通路。

- [OpenBox pair 并行修复复测（2026-09-15）](reports/openbox-pair-parallelism-2026-09-15.md)：
  fixed30 / CQP / CQD / pair 的同机交替 A/B，含仪表伪影排查与原始样本。
- [winprob 数据集生成规模基线](reports/winprob-dataset-scale-baseline.md)：10k/100k 局生成的吞吐、存储、内存与校验开销，含 Parquet 行组缺陷的修复前后对比。
- [胜率数据集 HP-only 基线（100k 局）](reports/winprob-hp-baseline.md)：只用队伍血量比例的无参数基线，含九维容量溢出与 104 字段标量校准结果，作为后续模型的对照下界。
- [Web Streaming 基线](reports/web-streaming-baseline.md)。
- [Python BattleSession DTO 转换基线](reports/python-battle-session-baseline.md)。
- [RC4 热点与优化调查（2026-09-05）](reports/rc4-profile-2026-09-05.md)。
- [0.5.3 优化机会](reports/optimization-opportunities-0.5.3.md)。
- [目标选择优化](reports/target-selection-optimization.md)。
- [UB 与 no_debug 修复性能记录](reports/ub-fix-no-debug.md)。

## Runtime 基准与快照

- [下游固定小队初始化 fixed30 对照](reports/runtime-0.7.2-kodu-teams-fixed30-benchmark.md)：RC4 字节混入与四局交错初始化的三轮同机 A/B。
- [下游 RC4 字节混入 fixed30 对照](reports/runtime-0.7.2-kodu-rc4-fixed30-benchmark.md)：基线与优化各 3 轮，差异处于本次测量波动范围。

- [0.7.0 fixed30 快照 · 9888bebc](reports/runtime-0.7.0-9888bebc-fixed30-benchmark.md)：20 轮完整 fixed30（单线程 / 自动线程各 10 轮）、噪声与突发负载记录。
- [0.5.0 发版基准 · 749fcd1](reports/runtime-0.5.0-749fcd1-release-benchmark.md)。
- [0.4.3 发版基准 · 9d3a3b9](reports/runtime-0.4.3-9d3a3b9-release-benchmark.md)。
- [0.4.2 分配器快照 · 1ed1258](reports/runtime-0.4.2-1ed1258-allocator-snapshot.md)。
- [0.4.2 完整快照 · d813e5f](reports/runtime-0.4.2-d813e5f-snapshot.md)。
- [Node / Bun / legacy / Runtime 四方比较（2026-07-15）](reports/runtime-four-way-2026-07-15.md)。
- [0.4.0 基线](reports/runtime-0.4.0-baseline.md)。
- [CQP / CQD Runtime 基线](reports/cqp-runtime-baseline.md)。

## 固定输入与原始结果

下游 RC4 对照的逐轮和逐 case 数据见 [基线 JSON](fixed30_2026-11-29_kodu_rc4_base_runs.json) 与 [优化 JSON](fixed30_2026-11-29_kodu_rc4_optimized_runs.json)。
固定小队组合优化见 [基线 JSON](fixed30_2026-11-29_kodu_teams_base_runs.json) 与 [优化 JSON](fixed30_2026-11-29_kodu_teams_optimized_runs.json)。

下列文件保留原命名和路径，供现有脚本及历史复现使用。`reports/` 中的手写报告通过相对链接关联原始数据，不要求与 JSON 同名。

| 路径 | 内容 |
| --- | --- |
| [fixed_cases_30/](fixed_cases_30/) | 30 个固定输入，文件顺序与内容保持不变 |
| [fixed_cases_30_results/](fixed_cases_30_results/) | 工具生成的 [初始](fixed_cases_30_results/perf_cases.md)、[0.3.8](fixed_cases_30_results/perf_cases_0.3.8.md)、[0.3.10](fixed_cases_30_results/perf_cases_0.3.10.md) 报告与同名 JSON |
| [score/](score/)、[cqp/](cqp/)、[win_rate/](win_rate/)、[pgo_training/](pgo_training/) | score、CQP、胜率与 PGO 输入 |
| `runtime_*.json` | 对应 Runtime 报告的原始结果；从报告内链接进入 |
| [reports/openbox-live-2026-09-29.json](reports/openbox-live-2026-09-29.json)、[reports/openbox-review-2026-09-29.json](reports/openbox-review-2026-09-29.json) | 对应 OpenBox 报告的逐轮原始数据 |
| [openbox_pair_parallelism_9b07a04e_ab_samples.json](openbox_pair_parallelism_9b07a04e_ab_samples.json) | OpenBox pair 并行修复复测的逐轮样本与输入哈希 |
| [maintenance_2026-10-24_benchmark.json](maintenance_2026-10-24_benchmark.json) | 维护前后逐轮统计、独立确认、原始样本合并分位数、哈希及正确性状态 |
| [fixed30_2026-11-18_9888bebc_runs.json](fixed30_2026-11-18_9888bebc_runs.json) | 0.7.0 `9888bebc` 的 fixed30 逐轮统计、分组中位数与逐 case 离散度 |
| [maintenance_2026-10-24_raw.zip](archives/maintenance_2026-10-24_raw.zip) | 原始测量/监测证据、失败和污染现场及执行脚本；不受 cargo clean 影响 |
| [rc4_20260905_profile.json](rc4_20260905_profile.json) | RC4 调查数据 |
| [python_battle_session_samples.json](python_battle_session_samples.json) | Python BattleSession DTO 转换基线的逐次样本 |
| [web_streaming_result.png](web_streaming_result.png) | Web Streaming 页面截图 |

胜率数据集的设计与读取契约见 [设计索引](../design/README.md) 和 [`tswn_pwp` README](../../crates/tswn_pwp/README.md)；其中 encoder 容量测量直接为 [FeatureEncoder 规格](../design/feature-encoder-spec.md) 提供依据。
