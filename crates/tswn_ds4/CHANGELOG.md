# 更新日志

## [0.2.3] - 2026-12-08

### 构建与特性

- 新增默认开启的 `new_skills` feature，转发至 `tswn_openbox_backend/new_skills`；`tswn_openbox_backend` 依赖改为 `default-features = false`。
- 跟进 `tswn_core 0.9.0` / `tswn_openbox_backend 0.5.6`，并润色 `README.md` 文档表述。

## [0.2.2] - 2026-11-26

### 修复

- 单文件输出提交改为同目录重命名替换，不再预先删除旧目标；替换失败保留旧内容，未提交临时文件由 Drop 尽力清理；多文件输出与追加写入不是事务操作。
- `tests/fixtures/basic/expected/new/new.txt` 同步为单份去重输入。`1598d6bb` 移除 `copy_to_new_store` 对 `tmp/new_dup.txt` 的重复追加（该重复自 `23483469` 的 DS3 初始代码起即存在，属生成期复制粘贴残留）后遗漏更新本 fixture，使其停留在修复前聚合输入翻倍的产出。同一 fixture 的 `tmp/new_dup.txt`、各 `new/new_*.txt` 与 `file/old.txt` 本就是单份口径，唯独 `new/new.txt` 与之矛盾；`new/` 是按轮追加的历史归档，全新工作目录单轮运行下它等于 `tmp/new_dup.txt`。

### 内部整理

- 单字与配对流程共用五套模型系数，删除重复的配对系数副本；五套单侧模型和六套 SP1 系数按模型分文件，原始数值、顺序和 f64 位表示保持不变。
- `model/coeffs.rs` 与 `sp1_coeffs.rs` 改为 `coeffs/mod.rs` 与 `sp1_coeffs/mod.rs`，与工作区其余 crate 的目录风格统一。
- `model/engine.rs` 的 `get_43` 改名 `compute_feature_x`。原名三重失效：`get_` 前缀与实际行为不符（函数重算 `self.x` 并派生 `cfz`、`freq` 与影子修正，是 compute 而非读取）、数字 43 是无意义魔数、与自身 doc「由 name_base 计算 46 维特征 x」对不上。新名与 doc 的动词「计算」和宾语「特征 x」逐字对应。
- 2026-10-13 系数整理时 `cargo test -p tswn_ds4` 全部通过。同日的 `ds4_preview` C++ 对拍在首轮报告 `out/WC.txt`、`file/WC_old.txt` 两处差异；同输入的改动前后 Rust 文本记录一致，差异属于既有 C++ 对齐问题；全流程对拍尚未通过，golden 基线保持原样。

### 验证边界

- 2026-10-29 基线与性能分支复测均有 5 项 DS4 golden 失败，golden 基线未改写，详见[无武器路径成本简报](../../docs/perf/reports/performance-branch-2026-10-29.md)。

## [0.2.1] - 2026-09-30

### 变更

- 跟进 `tswn_openbox_backend 0.4.6` 与 `tswn_core 0.7.0`；Rust API、阶段回调、配置格式
  和输出文件保持不变，ABCP5 外部资源与全流程取消的边界与 `0.2.0` 一致。

## [0.2.0] - 2026-09-30

> 跟进 2026-09-30 的 Data_Structure4.0，提供 Rust API 与统一 CLI

- Openbox 新增 DS4 页面，直接调用 Rust API；提供彩色分区、配置 tooltip 与可固定流程帮助；新增 `run_with_progress` 阶段回调，共用后端提取为 `tswn_openbox_backend`。
- 提取公开 Rust API，统一 CLI 复用 library，为 tswn 体系中的宿主集成提供配置、执行与报告接口。
- 公开 `Config::from_json`、`run`、`run_with_progress`、`RunStage` 与 `FullRunReport`；错误通过
  `Ds4Error` 返回给宿主，库内不退出进程。阶段回调在执行线程同步调用；全流程取消尚未支持，同一工作目录只支持串行运行。
- 队伍名按前缀接收并截断尾缀；新增二人和三人流程 ABCP5 历史缓存，重复运行保留历史预测结果。
- 新增默认关闭的 Openbox 三轮实战筛选及独立 `openbox-cqp` 命令，直接调用
  `tswn_openbox_backend` 和工作目录内的带权预设，运行时只依赖这两者。
- 实战筛选按 100／1000／10000 局推进，阈值依次为 `three.pair_abcp_sieve / 100 + 1`、
  `+2`、`+2`（整数除法）；末轮追加到 `file/real_two.txt`，成功归档后清空 ABCP5 中间输入／结果，失败保留现场。
- ABCP5 调用支持降线程重试与失败诊断；新增增量、失败保留、Rust API 与 Openbox library 回归测试。
- ABCP5 目录支持 `TSWN_DS4_ABCP_DIR` 覆盖；外部程序、模型和运行库由使用方自行提供，
  线程重试依次降为请求值的一半、四分之一和 1，并保留 `*.failure.txt` 诊断。

## [0.1.0] - 2026-09-30

> 适配前的首个正式版，代码对应 `7a51f125`，跟进 20260824 版本 ds4preview

- crate 从 `tswn_ds3` 更名为 `tswn_ds4`，支持 DS4 `config.json` 与 `team_name` 输入筛选。
- 新增 QP、QD、PP、PD、CQD 五类 SP1 评分与技能筛选。
- 二人配对遍历左右候选全集；新增 ABCP5 分类、八类三人评分及历史结果增量归档。
- 合并、筛选、评分与 ABCP5 中间输出改为流式或分块写出，二人和三人结果按有界块输出。
- 增加 DS4 C++ 对拍样例及脚本；保留旧配置格式供原有局部流程使用。