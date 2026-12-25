# tswn_capi

`tswn_capi` 提供基于 `tswn_core` 的 C API，支持动态库与静态库链接。

- 头文件：`include/tswn_capi.h`
- 输出形式：`cdylib` + `staticlib`
- 字符串输入统一为 UTF-8 `const char*`
- 动态输出统一使用 `tswn_str_t` / `tswn_bytes_t`，并由库侧 `*_free` 释放
- Windows 下通常会同时产出：
  - `tswn_capi.dll`
  - `tswn_capi.dll.lib`（导入库，供动态链接使用）
  - `tswn_capi.lib`（staticlib，供静态链接使用）
- Linux/macOS 下仍以 `libtswn_capi.so` / `libtswn_capi.dylib` 等动态库产物为主

当前版本已覆盖：

- 正式 `BattleSession` 增量对局与 JSON DTO
- Advanced `Runner` / `PreparedRunner` 生命周期
- `RunUpdates` 基本读取
- `win_rate` / `group_win_rate` / `prepared_win_rate`
- `tswn-cli` 对齐的高层 helper（`*_json` / `tswn_to_diy`）
- 图标 RGBA 字节、PNG 文件字节和 PNG data URL（`tswn_name_to_png_base64` 返回带 `data:image/png;base64,` 前缀的地址，不是裸 Base64）

推荐使用 [跨语言高层 API 约定](../../docs/reference/public-api.md) 中的 JSON helper；`Runner` 句柄和基础 `win_rate` 仍保留为 Advanced API。

## 分配器与所有权边界

本库默认开启 `mimalloc_alloc`，整个制品以 mimalloc 作为全局分配器。它的堆与调用方进程的
`malloc` / `free` 不共享，所以指针的归属只有一处：**本库分配的，必须由本库的 `*_free` 归还**。

- 释放：`tswn_str_t` 用 `tswn_str_free()`，`tswn_bytes_t` 用 `tswn_bytes_free()`，句柄用各自的 `*_free`。
- 禁止：`free()` / `delete` / 其他分配器 / 另一份 tswn 制品的 `*_free`。错分配器释放会破坏堆并**直接终止调用方进程**，不会以 `tswn_status_t` 或 last_error 的形式失败。
- 输入：库只在调用期间借用调用方内存，不接管所有权；需要长期持有时由调用方自己复制。
- 多制品共存：同一进程可以同时装载 `tswn_capi.dll` 与 `tswn_py` 扩展（`scripts/verify_battle_cross_binding.py` 就是这么用的），但**资源不得跨制品转移**：由 A 创建的句柄或缓冲不能交给 B 释放。两份制品各持有一份 mimalloc，互不感知对方的堆。

Rust 嵌入方注意：`mimalloc_alloc` 在**同一个 crate graph 内**会让 rustc 直接拒绝第二个
`#[global_allocator]` 并指出冲突的 crate，所以静态链接场景有编译期保护；**动态库边界没有这种
检查**，上面几条只能靠调用方遵守。如果宿主自带分配器、又要跨边界转移所有权，请在构建时关掉
`tswn_core` 的默认 feature（`default-features = false`），代价是失去 mimalloc 的吞吐收益，
见 [分配器快照](../../docs/perf/reports/runtime-0.4.2-1ed1258-allocator-snapshot.md)。

## 构建与打包

从仓库根目录执行：

```powershell
uv run scripts/build_capi.py --release
# 可选：同时编译 C 示例，需要当前环境提供 C 编译器
uv run scripts/build_capi.py --release --with-example-build
```

默认输出 `crates/tswn_capi/dist/capi/`，包含 `include/`、`lib/` 和 `examples/`；手动编译和动态库搜索路径说明见 [C 示例](examples/README.md)。

## BattleSession（ABI 5）

发生 Runtime error 后，会话进入 sticky failure（poisoned）状态：`is_failed()` 为 `true`，`is_done()` 为 `false`，`result()` 与 `stop_reason()` 为空，`status()` 仍保持 `running`（不会变为 `truncated`）。`is_done()` 仅在产生正常的终局 `BattleResult` 时为 `true`；后续再调用 `next_frame()` 会返回同样的错误 code 和 message。此时调用方应停止推进并释放 session；`is_failed()` 只是查询方法，不增加 DTO 字段或 `BattleStatus` 枚举值。C 接口 `tswn_battle_session_is_failed()` 返回 `uint8_t`（`0`/`1`），传入 `NULL` 时返回 `0` 且不修改 `last_error`；此时 `result` 的 `has=0`，`stop_reason=TSWN_BATTLE_STOP_NONE`。

`tswn_battle_options_default()` 初始化包含 `struct_size` 的 options，默认 include_icons=0、max_rounds=20,000。`tswn_battle_session_new()` 也接受 NULL options。尺寸小于永久冻结的 V1 最小尺寸、零轮数、非有限 eval_rq 或非 0/1 图标开关会拒绝。

V1 prefix 永久兼容，旧调用方搭配新库时仍可正常使用：未提供的新尾字段使用 core 默认值，未知尾部由旧库忽略。实现只读取冻结的 `BattleOptionsV1`，不能随 public struct 的尺寸增长提高最小要求。

未来演进必须遵循：

- 每个版本永久保留冻结的 prefix size（`BATTLE_OPTIONS_V1_SIZE`、V2_SIZE 等）。
- 新字段 offset 必须 >= V1_SIZE，禁止复用 V1 tail padding；必要时增加显式 padding / reserved 区域。
- 按 `struct_size >= field_end_offset` 单独读取每个扩展字段，缺失时使用 `BattleOptions::default()` 对应值。

用 `initial_states_json()` 读取初始状态，反复 `next_frame_json()` 消费 frame，最后 `result_json()` 读取结果。后两者使用 `has` 标志，没有值时输出空字符串结构 `{NULL,0}`。状态/原因可以用 `status()` / `stop_reason()` 查询；计数、赢家与最终状态都包含在结果 JSON 中。所有函数名以 `tswn_battle_session_` 开头。

字符串使用 `tswn_str_free()`，会话使用 `tswn_battle_session_free()` 释放。终止后重复调用 `next_frame` 保持幂等，出错时也不会伪装成 `truncated`。参见 [完整 C 示例](examples/battle_session.c) 与 [跨语言 contract](../../docs/reference/public-api.md)。

`tswn_battle_options_default()` 永久只写入 V1 并将 `struct_size` 设置为 `V1_SIZE`，避免新库覆盖旧调用方的小缓冲区。未来扩展选项需另增带容量参数的初始化接口，不能扩大这个历史函数的写入范围。

## 版本与快照字段

- 版本查询：
  - `tswn_capi_version()`：返回 `tswn_capi` 包装层版本
  - `tswn_core_version()`：返回 `tswn_core` 版本
- `tswn_capi_abi_version()`：当前返回 ABI `5`，请与头文件的 `TSWN_CAPI_ABI_VERSION` 比较。旧调用方应同步更新声明、重新编译并重新链接。
- `tswn_update_snapshot_t.score` 是 `int32_t`（`ctypes.c_int32`），可为负；`param` 仍是 `uint32_t`（`ctypes.c_uint32`）。归一化运行的回合和整场 `total_score` 按 `int64_t` 读取，包括负分；它不是结算表的正分合计。
- `tswn_player_snapshot_t` 的蓝量字段统一使用 `magic_point`；不再提供 `mp` 别名。

## 胜率接口线程参数

`tswn_capi` 的高层胜率接口现在都带有 `thread` 参数：

- `0`：自动线程数
- `1`：单线程
- `n`：指定多线程数量

覆盖接口：

- `tswn_win_rate(...)`
- `tswn_win_rate_with_eval_rq(...)`
- `tswn_group_win_rate(...)`
- `tswn_group_win_rate_with_eval_rq(...)`
- `tswn_prepared_win_rate(...)`
- `tswn_prepared_win_rate_with_eval_rq(...)`

自动线程数策略与 `tswn_cli` 保持一致：优先使用 `available_parallelism()`，再按当前总局数上限收敛。

## CLI 对齐高层接口

为避免在 C ABI 上暴露大量变长结构体，`tswn_capi` 对 `tswn-cli` / `tswn_py` 的高层 helper 统一补了一层字符串/JSON 导出：

- 详细胜率：`tswn_win_rate_summary_json(...)` / `tswn_team_win_rate_summary_json(...)` / `tswn_group_win_rate_summary_json(...)`
- 混战各队名次表可用 `tswn_rank_distribution_json(...)` 读取。输入顺序对应行，每列给出该名次的场数与百分比。
- 评分与命配：`tswn_score_json(...)` / `tswn_namer_pf_json(...)`
- 批量对抗与配对：`tswn_batch_rate_json(...)` / `tswn_pair_rate_json(...)`
- 导出与解析：`tswn_to_diy(...)` / `tswn_to_diy_batch_json(...)` / `tswn_icon_info_json(...)` / `tswn_parse_group_lines_json(...)`
- 完整回放：`tswn_battle_replay_json(...)`，返回可直接渲染的 initial_states / final_states / frames / rows / clips JSON
- 标准化轨迹：`tswn_default_custom_runtime_normalized_run_json(...)`

这些接口返回的 `tswn_str_t` 都需要由调用方使用 `tswn_str_free()` 释放。

图标接口 `tswn_name_to_png_base64` 同样遵守线程局部错误约定：名称指针为 NULL 时返回 `INVALID_ARGUMENT`，非法 UTF-8 返回 `INVALID_INPUT`；成功调用清除该线程的旧错误。返回的 data URL 仍由 `tswn_str_free()` 释放，ABI 与成功输出格式不变。

高层调用失败后，除 status 外还可通过 `tswn_last_error_code()` 与 `tswn_last_error_message()` 获取稳定错误码和可读说明。
