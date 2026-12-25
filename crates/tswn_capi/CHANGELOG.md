# 更新日志

## 未发布

- ABI 从 4 升至 5。`tswn_update_snapshot_t.score` 改为 `int32_t`，`param` 仍为 `uint32_t`。按新版头文件重新编译并链接；归一化 JSON 的原始 `total_score` 是有符号 64 位整数。
- 胜率与分组胜率接口改按[清洗后的实际队伍](../../docs/reference/namerena-input.md)校验输入，排除 seed 和无名项；C ABI 签名不变。
- raw 文本构造与胜率/分组胜率等 C ABI 入口改用严格 seed 拆分：只有 `seed:<非空字符串>@!` 行被识别为 seed，且最多一条；多条 seed 返回 `TSWN_ERR_RUNNER`，战队名不是 `!` 的 `seed:` 开头行按普通玩家处理。

## [0.8.0] - 2026-12-08

- 新增 `tswn_rank_distribution_json` 和 `tswn_rank_distribution_json_with_eval_rq`。返回的 JSON 按输入顺序列出所有队伍的各名次场数和百分比，并给出总场数和未决场数。调用方使用 `tswn_str_free` 释放结果。
- 新增默认开启的 `new_skills` Cargo feature（转发 `tswn_core/new_skills`），将陷阱与衰亡技能纳入默认 C ABI 构建；`tswn_core` 依赖改为 `default-features = false` 并显式启用 `no_debug`、`mimalloc_alloc`、`png_render`。
- 跟进 `tswn_core 0.9.0`，ABI 4 保持不变；同步整理 `examples/README.md` 与 Windows C/C++ 构建指南的引用说明。

## [0.7.0] - 2026-11-26

### 破坏性变更

- 战斗会话与回放的规范 JSON 玩家状态中，`source_id` 字段随 core DTO 更名为 `root_owner_id`（serde 自动序列化生效，C 函数签名、定长快照结构与 ABI 4 均不变）；解析该 JSON 的调用方需改读 `root_owner_id`，不保留旧键。

### 修复与兼容性

- `tswn_name_to_png_base64()` 复用统一 FFI 错误边界：非法 UTF-8 / 空指针保留各自稳定错误码，成功时清除当前线程旧错误；成功返回的 data URL 仍由调用方用 `tswn_str_free()` 释放。
- 战斗会话与回放的规范 JSON 玩家状态随 core 增加 `shield` / `max_shield`，分别表示实际剩余护盾与当前熟练度展示上限；C 函数签名、定长快照结构和 ABI 4 不变。

- 补充句柄、输出缓冲所有权、选项前缀及失败状态的接入文档；panic 可恢复保证维持现有范围。

### 内部整理

- 14 个 crate 内部 FFI 辅助项（`FfiError`、`FfiResult`、`ffi_error`、`set_last_error`、`into_tswn_str`、`read_utf8`、`write_json_result` 等）的可见性由 `pub(crate)` 改为 `pub`，统一按 AGENTS.md 的 `pub` 约定。这些项此前不可从 crate 外寻址，现已出现在 `tswn_capi::` 命名空间下；C ABI 的函数签名、错误码与所有权契约完全不变。

### 文档

- 新增「分配器与所有权边界」一节：本库默认以 `mimalloc_alloc` 作为全局分配器，其堆与调用方进程的 `malloc` / `free` 不共享，`tswn_str_t` / `tswn_bytes_t` / 句柄只能交给同一份库的 `*_free`，错分配器释放会直接终止进程；头注释同步补充「多制品共存不得跨库转移资源」与「不提供所有权移交接口」两条边界。C 导出签名、ABI 4 与错误码不变。

## [0.6.3] - 2026-09-30

### 变更

- 跟进 `tswn_core 0.7.0`，同步核心调度与实现更新；C 导出签名、JSON 契约及 ABI 4 保持不变。
- core 的 CLI 迁移与实验性 encoder 未新增 C 导出，调用方继续使用现有 C 接口。

## [0.6.2] - 2026-09-08

### 新增

- 新增 `tswn_batch_rate_factored_json()` 与 `tswn_pair_rate_factored_json()`；调用方通过 `double` 权重数组传入带权靶子组。
- ABI 4 新增 BattleSession opaque handle、版本化 options、逐帧/快照/result JSON 与状态查询；`is_failed()` 可区分粘性 Runtime failure 与尚未完成的正常会话。

### 修复

- 永久冻结 BattleOptions V1 prefix：按非对齐前缀读取已知字段，未知未来尾部忽略，V1 tail padding 不再复用；旧 options 初始化函数只写 V1，未来扩展不会向旧 caller 的小缓冲区越界。现有布局和 ABI 4 不变。
- 同步 core 的批量判胜修复：队伍被清空后重新复活时，`tswn_batch_rate_json()`、`tswn_pair_rate_json()` 及带权变体不再沿用粘性存活组计数误判胜者。
- 同步公共 replay view 的苏生 HP 与亡灵转化文本修复；BattleSession result JSON 和 `tswn_battle_replay_json()` 返回一致的玩家 part 与血量推演。

## [0.6.1] - 2026-08-31

### 新增

- 新增 `tswn_battle_replay_json()`、`tswn_last_error_code()`，并在公共头文件补齐此前遗漏的 `tswn_default_custom_runtime_normalized_run_json()` 声明。

### 修复

- PreparedRunner 的显式 `eval_rq` 现在验证创建值，不再静默忽略；`batch_rate` 区分未提供与显式空 labels。

## [0.6.0] - 2026-07-18

### ⚠️ Breaking Changes

- crate 版本进入 `0.6.0`，`tswn_capi_abi_version()` 从 `3` 升为 `4`；调用方必须重新编译并重新链接。

### 变更

- opaque runner、prepared、updates、snapshot、score 与 win-rate 接口改由主 Runtime 驱动，函数签名和结构体布局保持不变；无显式 guard 的 completion 统一限制为 20,000 主回合。
- 删除仅用于旧/主引擎对账的 `tswn_default_custom_runtime_parity_json` 导出。

## [0.5.0] - 2026-07-14

### ⚠️ Breaking Changes

- C ABI 函数签名与结构体布局不变，但无 runtime 参数的评分、胜率、批量与配队高层导出默认改用 Runtime；依赖 legacy 执行副作用或错误分类的调用方需要重新验证。

### 新增

- 补齐与 `tswn-cli` / `tswn_py` 对齐的高层 C API：
  - 胜率摘要：`tswn_win_rate_summary_json()`、`tswn_team_win_rate_summary_json()`、`tswn_group_win_rate_summary_json()`
  - 评分与 namer-pf：`tswn_score_json()`、`tswn_namer_pf_json()`
  - 批量胜率与配队：`tswn_batch_rate_json()`、`tswn_pair_rate_json()`
  - DIY / 图标 / 列表解析：`tswn_to_diy()`、`tswn_to_diy_batch_json()`、`tswn_icon_info_json()`、`tswn_parse_group_lines_json()`
- 为上述高层导出补充 `*_with_eval_rq` 变体，保持与其他包装层一致的可配置胜率评估接口。

### 变更

- 高层 JSON / 字符串导出改为统一复用 `tswn_core::cli_api` 共享逻辑层，减少 C 包装层与 CLI / Python / WASM 之间的语义漂移。
- 更新 `tswn_capi.h` 与 README，补充新高层导出的所有权与调用说明。

## [0.4.0] - 2026-05-19

### ⚠️ Breaking Changes

- 移除 `tswn_version()` 兼容导出；版本查询现在明确拆分为：
  - `tswn_capi_version()`：返回 `tswn_capi` 包装层版本
  - `tswn_core_version()`：返回 `tswn_core` 版本
- `tswn_player_snapshot_t` 头文件不再提供 `mp` 字段别名，调用方应统一改用 `magic_point`。
- `tswn_capi_abi_version()` 返回值从 `2` 升为 `3`，用于标记这次 ABI 不兼容变更。

### 新增

- 新增版本查询接口：
  - `tswn_capi_version()`：返回 `tswn_capi` 包装层版本
  - `tswn_core_version()`：返回 `tswn_core` 版本

### 修复

- 修复 `tswn_capi.h` / `dist/capi/include/tswn_capi.h` 中 `tswn_player_snapshot_t` 字段名与实现不一致的问题：头文件字段名现在与实现统一为 `magic_point`。
- 同步更新 C 示例与 dist 示例，统一改用 `magic_point` 和新的版本查询接口。

## [0.3.0] - 2026-05-07

### ⚠️ Breaking Changes

- **`tswn_player_snapshot_t.mp` 字段重命名为 `magic_point`**：C API 结构体字段名变更，调用方需要重新编译并更新源码中的字段访问。
- **ABI 版本号未变**（仍为 `2`）：字段名变更不涉及布局与偏移，源码级别需要更新字段访问处。

### 变更

- `tswn_player_snapshot_t` 结构体：`mp: i32` → `magic_point: i32`
- `player_snapshot()` 构造函数：`mp: status.magic_point` → `magic_point: status.magic_point`

## [0.2.1] - 2026-04-08

### 重构

- `tswn_capi` 内部不再维护独立的 prepared 胜率多线程实现，改为直接复用 `tswn_core::win_rate` 的统一逻辑。
- 胜率相关 C-API 的外部签名与 ABI 保持不变，版本步进跟随内部实现重构。

## [0.2.0] - 2026-04-07

### 破坏性变更

- 为高层胜率接口新增 `thread: u32` 参数，统一支持 `0=自动线程数`、`1=单线程`、`n=指定多线程数量`：
  - `tswn_win_rate(...)`
  - `tswn_win_rate_with_eval_rq(...)`
  - `tswn_group_win_rate(...)`
  - `tswn_group_win_rate_with_eval_rq(...)`
  - `tswn_prepared_win_rate(...)`
  - `tswn_prepared_win_rate_with_eval_rq(...)`
- 上述函数签名变化会影响现有 C 调用方，属于 breaking API / ABI change；调用方需要按新参数列表重新编译并重新链接。
- `tswn_capi_abi_version()` 返回值从 `1` 升为 `2`，用于标记这次 ABI 不兼容变更。

### 新增

- `tswn_capi` 胜率统计内部改为支持基于 `PreparedRunner` 的多线程执行，线程分发策略参考 `tswn_cli`：自动线程模式下优先使用 `available_parallelism()`，并按总局数自动收敛。
- 补充了头文件注释、README、examples README 与 C 示例中的 `thread` 参数使用说明。

### 修复

- 修复 `tswn_prepared_win_rate(...)` / `tswn_prepared_win_rate_with_eval_rq(...)` 的 JS profile seed 调度偏移：首局保持无 seed，后续局数改为从 `seed:33554431@! + i` 开始递增，避免 prepared 胜率结果整体错位一局。

## [0.1.1] - 2026-04-06

### 新增

- 新增输入队伍查询辅助接口：可根据 `player_id` 直接查询其对应的原始输入 `group_index`，便于调用方按输入队伍归属判断胜者属于哪一组，省去自行扫描 `input_groups` roster 构造映射。
- 新增基于 `PreparedRunner` 的高层胜率接口：
  - `tswn_prepared_win_rate(...)`
  - `tswn_prepared_win_rate_with_eval_rq(...)`
    便于调用方在已经持有 prepared 模板时，直接复用同一份预处理结果批量统计第一组对其余组的胜率，省去每次从 raw 输入重新计算。
- Windows 构建同时产出 `tswn_capi.lib`（`staticlib`），C / C++ 调用方可以把 `tswn_capi` 静态链接进最终可执行文件；动态链接形式 `tswn_capi.dll` / `tswn_capi.dll.lib` 仍然保留。
- 补充了 `PreparedRunner` 的 seed 使用说明：`tswn_runner_new_from_prepared(...)` 的 seed 参数传入与 raw 文本一致的完整 `seed:...` 行，裸 seed 值不适用。
- 补充了 Windows C++ 编译与链接说明文档，覆盖 `clang++` 动态/静态链接、`g++` 动态链接兼容性、以及运行时 DLL 查找方式等常见问题。
- 新增 `examples/prepared_win_rate.c`，演示如何在 C 层先构造 `PreparedRunner`，再基于它重复构造 runner 并统计胜率。

### 说明

- 该接口返回原始输入顺序对应的队伍索引，语义与 `tswn_runner_input_group_count` / `tswn_runner_input_group_copy` 一致。
- 对 `PreparedRunner`：
  - 不传 seed 时传 `NULL`
  - 传 seed 时传完整字符串，例如 `seed:33554431@!`
  - 只传 `33554431@!` 这类裸 seed 值可能与 raw 路径结果不一致
- `tswn_prepared_win_rate(...)` / `tswn_prepared_win_rate_with_eval_rq(...)` 是高性能复用版胜率接口，面向已持有 `PreparedRunner` 的调用方：
  - 内部复用 prepared 模板，按当前胜率语义批量构造 runner 并统计第一组胜率
- Windows `staticlib` 链接时可能需要补充系统库；已验证 `clang++` 静态链接 `tswn_capi.lib` 时需要显式补 `ntdll.lib`。

## [0.1.0] - 2026-04-06

### 新增

- 新增 `tswn_capi` crate，提供基于 `tswn_core` 的 DLL C-API。
- 新增 C header：`include/tswn_capi.h`。
- 为 `tswn_capi.h` 补充公开注释，明确输入编码、输出所有权和主要接口语义。
- 新增基础 ABI 能力：
  - `tswn_status_t`
  - `tswn_str_t`
  - `tswn_bytes_t`
  - `tswn_win_rate_result_t`
  - `tswn_player_snapshot_t`
  - `tswn_update_snapshot_t`
- 新增 `Runner` / `PreparedRunner` / `RunUpdates` 的 opaque handle 与释放接口。
- 新增基础导出接口：
  - ABI/version 查询
  - 默认 `eval_rq` / win-rate `eval_rq` 查询
  - last-error 查询与清理
- 新增对局相关接口：
  - 从原始 UTF-8 输入构造 `Runner`
  - 从原始 UTF-8 输入构造 `PreparedRunner`
  - 从 `PreparedRunner` + seed 构造 `Runner`
  - `main_round` / `run_to_completion` / `have_winner`
- 新增结果查询接口：
  - `input_groups`
  - `winner`
  - `all_player_ids`
  - `player_snapshot`
  - `updates` / `targets` / message
- 新增高层 helper：
  - `tswn_win_rate`
  - `tswn_win_rate_with_eval_rq`
  - `tswn_group_win_rate`
  - `tswn_group_win_rate_with_eval_rq`
- 新增 icon 导出接口：
  - RGBA
  - PNG bytes
  - PNG Base64
- 新增 `examples/` 目录，补充以下 C 示例：
  - version / error
  - runner fight
  - prepared runner
  - updates round
  - player snapshot
  - win_rate
  - group_win_rate
  - icon

### 说明

- 输入字符串统一使用 UTF-8 `const char*`。
- 动态输出统一由库分配，并通过 `tswn_str_free` / `tswn_bytes_free` 释放。
- 胜率结果统一返回 `wins` / `total`，百分比由调用方自行计算。
