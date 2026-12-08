# 更新日志

## [0.1.2] - 2026-12-08

### 文档与维护

- 跟进 `tswn_core 0.9.0`（通过默认 feature 继承 `new_skills` 与核心修复）及兼容依赖更新，并润色 `README.md` 文档表述；crate 自身源码无变动。

## [0.1.1] - 2026-11-26

### 内部整理

- 按职责拆分 SQLite 存储、Raw/Golden 排名、Correct/Python 校准与服务任务模块；SQL、评分公式、求解器脚本与 HTTP 调用契约保持原状。
- `db`、`pairwise`、`ranker`、`service` 四个模块改为 `*/mod.rs`。`pairwise` 与 `service` 内的 `include_str!` 按模块文件所在目录解析，路径相应
- 219 处 `pub(super)` 统一改为 `pub`（`service/compression.rs` 单文件 97 处，含 `InheritedCompressionMetrics` 的全部字段）。该 crate 无 lib target，bin-only，`pub` 不会泄漏到 crate 之外，
- `skill_eq.rs` 的 `get_43` 改名 `compute_feature_x`，与 `tswn_ds4` 同名函数统一。该函数由 `name_base` 重算 50 维特征 x 并派生 `cfz`、`freq` 与影子修正，`get_` 前缀与实际行为不符、数字后缀无语义。Python 校准器里的同名函数是 legacy 严格对照复刻，保留原名以维持可对照性。
- 默认阈值和替换槽位策略留在 README，删除只比较固定返回值的两项测试，保留七项实际行为回归。
- 2026-10-13 使用正常 SQLite/mimalloc 配置执行 `cargo test -p tswn_lane_ranker`，全部通过。

### 依赖更新

- `axum` 升级到 `0.8`、`tower-http` 升级到 `0.7`、`rusqlite` 升级到 `0.40`。
- 路由路径参数改用 axum 0.8 的 `{name}` 语法，前端请求的 URL 保持不变。

### 文档

- 明确边界：任务提交后计算异步完成，同赛道请求各自独立执行，跨步骤不使用全局事务；补充胜率适配层与缓存层职责说明，排名算法与服务行为不变。

### 验证

- 本机 MSVC 工具链无法编译 `libsqlite3-sys`（`D8050`，既有环境故障），`cargo check -p tswn_lane_ranker` 需在 MSVC 正常的环境复跑；本次改动只涉及版本约束与路由语法字符串。

## [0.1.0] - 2026-09-30

### 变更

- 重写 lane ranker 的 SQLite、pairwise、排名和 Web service 实现，保留原有导入、归档、胜率采样、排名计算及管理页面工作流。
- 校准流程改为以已保存的 Raw lane 结果驱动，按 lane 大小选择阈值和 Correct 替换槽位；Rust 端嵌入严格 Python 校准器，支持缺失胜率动态补算、Correct target trace 持久化和结果审计。
- 清理废弃的 Top50 压缩、拟合搜索及未使用数据库辅助接口，保留现行评分、Python 校验端点和兼容数据结构。
- 将胜率评估常量迁移至 `tswn_core::namerena::eval_name`，同步中文化排名器源码与工具注释。

### 验证

- 当前 lane ranker 回归测试覆盖 9 项；校验命令为 `cargo test -p tswn_lane_ranker`、`cargo +nightly fmt --check` 和前端 `node --check`。

### 新增

- 新增 `tswn_lane_ranker` 服务端工具，用于维护 lane 组合、两两对战数据、排名计算和 Web 管理界面。
- 新增 SQLite 存储层，支持组合导入、归档、重新计算、胜率样本记录和排名结果持久化。
- 新增基于 `axum` 的 HTTP 服务与静态前端页面，默认监听 `127.0.0.1:3000`，可通过 `LANE_RANKER_BIND` 配置。
- 新增 `LANE_RANKER_DB` 环境变量，用于指定 SQLite 数据库路径，默认使用 `lane_ranker.sqlite3`。
- 新增 ranking、pairwise、skill equivalence 和 team parsing 模块，用于批量比较 lane 组合、归并等价技能并计算评分排序。
- 新增与 `tswn_core` 胜率计算集成的采样路径，将实际对战胜率纳入 lane ranker 排序流程。
- 新增严格 Python 校准器 `strict_python_calibrator.py`、缺失胜率动态补算、手动胜率录入和校准结果 Web 面板。
- 新增靶子生成工具 `target_milp_solver.py`，支持靶子池阈值、固定主榜数量、约束求解、参考胜率审计和导出。
- 新增文字技能类型、简化主技能类型、胜率分布类型和残差类型等结果字段，用于前端展示、导出和校准质量判断。

### 调整

- ranker 配置支持从环境变量读取预热轮数、总轮数、胜率样本数、并发 worker 和归档组合跳过策略等运行参数。
- pairwise 校准入口按 lane size 使用默认 Raw Score 校准池阈值；lane 结果补充校准分、约束选择、胜率类型、残差类型、置信度、稳定性和诊断指标。
- Web 管理界面增加校准等待、靶子预览与导出、胜率录入、结果质量徽标和更完整的结果表展示。

### 说明

- 该 crate 作为内部 Web 工具加入 workspace，首次封板为 `0.1.0`，不进入默认聚合包。
