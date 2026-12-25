# 公共 API 与跨语言契约

`BattleSession` 是 Rust、Python、WASM、C 的正式增量对局 API；`battle_replay` 收集同一个 session 的完整结果。`Runner`、`PreparedRunner`、WASM `FightSession` 和 `WinRateSession` 属于 Advanced / Compatibility API。

## 入口选择

| 场景 | 入口 | 说明 |
| --- | --- | --- |
| 逐帧播放、交互、跨语言 UI | `cli_api::BattleSession` | 正式增量 API，四端一致；结果由 `result()` / `battle_replay` 收集 |
| 一次性跑完、胜率评分 | 根级 `Runner`（即 `RuntimeRunner`） | `run_to_completion(max_rounds)`，不收集逐回合结果 |
| 数据集生成、训练样本导出（Experimental） | `cli_api::battle::BattleModelSession` | 生成器在 `PreparedRunner` 之上以相同 seed 两遍运行；`next_frame()` 给可见帧边界，`model_state()` 导出当前机制状态 |
| 同一模板按 seed 大批量复用 | 根级 `PreparedRunner` | 批量热路径用 `run_to_completion_prevalidated`，跳过 immutable handler 就绪扫描 |

需要自行管理 seed 行格式、模板复用、生命周期或批量并行策略时，可以使用 `Advanced / Compatibility` 入口。根级 `Runner` / `PreparedRunner` 是底层的执行内核，CLI 战斗经由 `BattleSession` 调用它，胜率与评分接口则直接复用它；数据集生成会在 prepared 阵容上通过 `BattleModelSession` 执行两遍对局并采集状态。分层原因见 [会话设计](../design/battle-session.md)，旧版本替代关系见 [Runtime 迁移指南](../guides/runtime-0.5-migration.md)。

原始输入先[清洗不可见字符并解析缩进](namerena-input.md)，再识别 seed。Rust 调用方需要按实际玩家统计队伍时，用 `RuntimeRunner::try_split_namerena_roster` 返回剔除 seed 的组和独立 seed 列表；清洗后没有玩家时，战斗初始化返回 `RuntimeBattleInitError::EmptyRoster`。

seed 行只接受完整格式 `seed:<非空字符串>@!`（前缀区分大小写，
seed 值不能为空，也不能包含 `@` 或 `+`），且每条输入最多一条。`seed:` 开头但
战队名不是 `!`（例如 `seed:demo@red`）、缺少 `@!` 或带武器分隔符的行按普通玩家
解析，不参与 seed 提取。`NamerenaInput::parse` / `from_raw_groups` 遇到多条 seed
时返回 `PlayerSpecError::MultipleSeeds`；Runtime 构造与
`try_split_namerena_into_groups` 拒绝多条 seed 并返回
`RuntimeBattleInitError::MultipleSeeds`。需要明确校验时使用严格拆分入口；底层
`split_namerena_into_groups` 仍保留原有返回形态，供调用方自行处理拆分结果。详见
[从名字到角色](../core-guide/name-to-player.md#文本里的三种关系)。

两条执行路径的判胜实现不同：`run_until_winner` 走 `sync_winner`（全量扫描实体表），`run_to_completion` / `run_to_completion_prevalidated` 走 `sync_winner_from_alive_views`（只读存活视图）。两者结论必须一致；语义、历史缺陷与回归测试见[判胜语义](../mechanics/winner.md)。任何入口都不要用 `alive_group_count()` 判断胜负；它保留 legacy 计数语义，参与多人目标选择与死亡行动者的 post-action 提前退出。

## 会话与结果

```rust
use tswn_core::cli_api::{BattleOptions, BattleSession};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut session = BattleSession::new("alpha\n\nbeta", BattleOptions::default())?;
    println!("{} players", session.initial_states().len());
    while let Some(frame) = session.next_frame()? {
        println!("frame={} round={}", frame.frame_index, frame.round_index);
    }
    let result = session.result().expect("terminal session");
    assert_eq!(result.frames_emitted, session.frames_emitted());
    Ok(())
}
```

三端方法保持一致：`initial_states()`、`current_states()`、`next_frame()`、`status()`、`stop_reason()`、`is_done()`、`is_failed()`、`is_finished()`、`is_truncated()`、`rounds_advanced()`、`frames_emitted()`、`result()`。C 通过对应的 JSON / enum 输出参数提供这些状态；计数和完成标记包含在 result JSON 中。受控会话的进阶方法按绑定分别暴露：Rust 提供完整集合，包括 `paused_actor()`、`paused_forced_action()`、`pending_passive()`、`pending_thunder()`、`peek_magic_cost()`、`preview_targets()`、`queue_actions()`、`submit_action()`、`set_initial_hp()` 与（`cards` feature）`set_abilities()`；WASM 暴露 `paused_actor()`、`submit_action()`、`set_initial_hp()` 与（`cards` feature）`set_abilities()`；Python 暴露 `queue_actions()`、`paused_actor()`、`paused_forced_action()`、`peek_magic_cost()`、`preview_targets()`、`pending_passive()` 与 `drain_frames()`。

| 参数 | 默认值 | 语义 |
| --- | --- | --- |
| `eval_rq` | `DEFAULT_EVAL_RQ` | 普通对局评分参数，必须有限 |
| `include_icons` | `false` | 是否在状态中带 PNG Base64；关闭时字段为 null |
| `include_skills` | `false` | 是否在状态中带技能熟练度；关闭时该键省略 |
| `controlled_team` | `null` | 由外部驱动的队伍编号；设定后该队伍的本体/分身缺指令时暂停。需要 LegacyStep 调度方式，否则返回 `UNSUPPORTED_OPTION` |
| `controlled_teams` | `[]` | 由外部驱动的多支队伍，与 `controlled_team` 合并去重；`4294967295` 表示双方本体与分身都受控 |
| `controlled_minions` | `false` | 是否让召唤物也按玩家指令暂停；默认只含本体与分身 |
| `allow_future_actors` | `false` | 是否允许脚本引用会话创建时还不存在的实体 ID（分身按需出牌时打开） |
| `passive_decision_mode` | `false` | 是否在被动 hook 处暂停等待决策脚本 |
| `passive_decisions` | `[]` | 被动触发决策脚本，按引擎触发顺序消费 |
| `skill_multiplier` | `1.0` | 即时对战技能倍率，范围 `0.1..=100`，用于自动护符与垂死判定 |
| `start_hp_pct` | `null` | 开局体力倍率（`1.25` = 125%），只作用于受控队伍，必须有限且为正 |
| `team_upgrades` | `true` | 同组同 clan 初始角色强化；关闭可复现旧构建 |
| `max_rounds` | `20_000` | Runtime `main_round()` 的调用次数上限，必须大于零 |

`next_frame()` 会自动跳过空的 round，返回下一可见 frame，或在正常终止后返回 `None` / `null`。空 round 也会消耗 `max_rounds`。`frame_index` 与 `round_index` 都从 0 开始：前者连续编号可见帧，后者记录真实推进轮次，允许跳号。空 updates 的获胜轮仍会生成包含 winner row 的末帧。

| status | stop_reason | finished | truncated | winner |
| --- | --- | --- | --- | --- |
| `running` | null | false | false | result 尚不存在 |
| `finished` | `winner` | true | false | 由 Runtime 给出 |
| `truncated` | `max_rounds` / `no_progress` | false | true | 空数组 |
| `running` | `paused` | false | false | 仅回放：受控单位在等外部指令 |

优先级为 Runtime 错误、winner、max_rounds、no_progress。连续无可见进展的轮次达到 `max(1, 当前实体数) * 16` 时停止；该策略只在 core 实现。终止后重复调用 `next_frame()` 总是返回空；运行中 `result()` 为 null，终止后返回稳定的 `BattleResult`。Runtime 错误以异常/错误码返回，不会当成截断结果。

Runtime error 后会话进入 sticky failure（poisoned）：`is_failed() = true`，`is_done() = false`，`result()` 与 `stop_reason()` 为 None / null，`status()` 仍为 running，不是 truncated。`is_done()` 只表示已产生正常的 terminal BattleResult；后续再调 `next_frame()` 会返回同一错误 code 和 message。调用方应停止推进并释放 session；`is_failed()` 只是查询方法，不会增加 DTO 字段或改变 BattleStatus 枚举值。

Rust 和 WASM 的 `BattleSession.current_win_rate_batch(start, count)` 提供可选的双队自动对战续局采样。可在开局或帧末重复查询，计数按输入顺序分为第一队胜、第二队胜、未决。每批使用相邻的 1～32 个样本编号，编号范围为 0～9,999。前端按播放游标另存结果，普通帧 DTO 沿用相同结构。接口与示例见 [WASM 说明](../../crates/tswn_wasm/README.md#battlesession正式对局-api)。

多队名次采样需要在推进前调用 `BattleSession.enable_rank_tracking()`。之后调用 `current_rank_batch(start, count)`，按输入队伍返回各名次的累计次数及未决数。WASM 返回首项为未决数、后续为逐队逐名次展开计数的 `Uint32Array`。名次沿用最后淘汰顺序和并列规则，未决局不记录名次。

## 规范 DTO

字段统一 snake_case；Python 返回精确 TypedDict 对应的 dict，WASM 返回 plain JS object / array / null，C 返回 UTF-8 JSON。定义见 [Rust DTO](../../crates/tswn_core/src/cli_api/battle/dto.rs)、[Python TypedDict](../../crates/tswn_py/tswn_py/_types_battle.pyi)、[TypeScript DTO](../../crates/tswn_wasm/src/battle_types.d.ts)。

- `BattlePlayerState`：完整身份、归属、队伍、图标 key、属性、HP/MP/体力和状态标签；动态 clone/summon/shadow/zombie 也使用相同 schema。开启 `include_skills` 时另带技能熟练度 `skills`（见下）。
- `BattleReplayFrame`：`frame_index`、`round_index`、`finished`、`winner_ids`、`updates`、`rows`、`states`、`total_delay`。
- `rows[].clips[].parts[]`：文本、玩家、高亮、数值、HP before/after 和 death effect，展示语义由 core 提供。调用方无需再自己解析消息模板或伤害数值来反推展示效果。
- `BattleResult`：`status`、`stop_reason`、`finished`、`truncated`、`rounds_advanced`、`frames_emitted`、`winner_ids`、`winner_team_indices`、`final_states`。
- `BattleReplay`：保留 `initial_states`、`frames`、全部 result 字段和固定为 `round` 的 `state_granularity`。`collect(BattleSession)` 与 `battle_replay` 的帧和结果相同。受控单位等待外部指令而暂停回放时，另带 `paused_actor`（实体 id），其余情况不带该键。Rust 的 `BattleReplayOptions` 是已弃用兼容别名。

## 外部行动脚本

外部脚本用调用方给出的指令替代自动技能选择，入口分两端：

- WASM：`battle_replay_with_actions(raw, actions, options)`，`actions` 是 `[actor, skill, packed]` 扁平三元组数组。
- Python：没有同名函数；脚本经 `BattleSession(raw, ..., actions=[(actor, skill, magic_cost), ...])` 入队，或用 `queue_actions()` 追加，三元组只有 MP 消耗、不含药水字段。

指令语义按 WASM 线格式描述：

- `actor` 是 `BattlePlayerState.id`；指令可以为任意实体排队，不必属于 `controlled_team`。
- `skill` 在 core 是 `PlannedSkill`（`Builtin` / `BasicAttack` / `MagicAttack`）；线格式用 overlay 公开编号 `0..24`，`255` 表示普通攻击。
- `packed` 低字节是抽牌时掷好的 MP 消耗（`0` 表示由引擎现场掷，其余为 `8..=23`），高字节是药水编号（`1..=8` 属性下标加一，`9` 能量药水、`10` 体力药水）；药水不占行动。
- 引擎自身的强制动作（潜行→背刺第二段、狂暴）优先，这期间排好的指令留到该单位的下一次行动。
- 指令无法执行（未装备该技能、MP 不足、选不出目标）会返回 `INVALID_ARGUMENT`，不会静默改成普攻。

脚本用尽后，受控队伍里的本体与分身（不含幻影/使魔/丧尸，`controlled_minions` 打开时例外）会暂停回放，返回 `paused_actor` 与 `stop_reason: "paused"`；`status` 仍是 `running`、`result()` 仍为 `null`。暂停时整个回合已回滚，行动条与随机流都不被消耗。暂停后续跑有两种方式：Rust/WASM 用同一会话的 `submit_action(actor, skill, packed)` 补交指令后继续 `next_frame()`；或带上新脚本重新调用 `battle_replay_with_actions` 从头重放（结果确定）。Python 没有 `submit_action`，`queue_actions()` 也不清除暂停标记，暂停后应重新创建会话并传入合并后的 `actions`。空脚本且未设 `controlled_team` 时，结果与 `battle_replay` 完全一致。

```text
actions = []                         → paused_actor = 0（等玩家出牌）
actions = [0, 21, 0]                 → 玩家 0 用潜行；之后再次暂停
```

护盾字段中，`shield` 是当前剩余吸收量，合计普通蓄盾与 `ShieldValue`，死亡时为 0；铁壁由独立状态表达。`max_shield` 是当前护盾技能熟练度，供展示条计算比例，实际盾值可以超过它。它和 `max_hp` 都随当前模板更新，能反映吞噬等机制的变化。身份字段 `owner_id` 表示直接主人，`root_owner_id` 表示根来源。

技能熟练度默认不导出：`BattleOptions.include_skills`（WASM 选项同名）为 true 时，每个 `BattlePlayerState` 附带 `skills: Array<{ export_name, level }>`。`export_name` 与 overlay 导出的技能键一致，0 级技能不出现；同名技能只保留一项并取最高等级，分身等派生单位给的是衰减后的值。关闭时该键被省略，既有载荷和 DTO 形状不变。

### 能力卡（`cards` feature）

启用 `cards` 时，受控队伍可以带一组独立乘区与 MP 减耗的能力卡：`set_abilities([skill_id, cost, power, ...])` 在开局（未推进、已设受控队伍）配置，`skill_id` 是 overlay 的能力编号，`power` 用万分数（`10000` = 1.0）。能力卡只影响受控队伍，敌方与召唤物读到的是原值；`battle_replay_forced` 等旧入口在关闭 feature 时整体不存在。

调用方应保持 canonical snapshots 不变。昵称、图标 CSS 类、播放计划、检查点都是显示层数据。Python/WASM 拿到的快照与会话持有的 Rust 内存是分离的，修改返回对象不会影响 Runtime 状态。

稳定 TypeScript literal 类型：

- `BattleMinionKind`：`clone | summon | shadow | zombie`，用于 `BattlePlayerState.minion_kind`（另允许 null）。
- `BattleUpdateType`：`win | none | next_line`，用于 `BattleUpdate.update_type`。
- `BattleTone`：`normal | damage | recover | knockout | status_exit | dialogue`，用于 `BattleUpdate.tone` 和 `BattleReplayClip.tone`。
- `BattleReplayTextPartKind`：`text | highlight | player | data`，用于 `BattleReplayTextPart.kind`。

`player_type`、`color`、message 和 `status_labels` 仍使用字符串类型；运行时 DTO shape 不变。

## Python

```python
import tswn_py

session = tswn_py.BattleSession("alpha\n\nbeta", include_icons=False, max_rounds=20_000)
initial = session.initial_states()
frames = list(session)  # 也可 for frame in session 逐帧消费
result = session.result()
assert result["frames_emitted"] == len(frames)
assert session.next_frame() is None
```

`battle_replay(raw, eval_rq=None, include_icons=False, max_rounds=None)` 返回 `BattleReplay` TypedDict。旧 Advanced tick 类型单独保留，不用于正式 battle DTO。

`BattleSession` 另有 `queue_actions([(actor, skill, magic_cost), ...])`、`paused_actor()`、`paused_forced_action()`、`peek_magic_cost()`、`preview_targets(actor, skill)`、`pending_passive()` 与 `drain_frames(start_frame)`；后者按需批量取走尾帧，避免逐帧往返。

## WASM

初始化生成的 wasm-bindgen 模块后：

```js
const session = new wasm.BattleSession("alpha\n\nbeta", {
  include_icons: false,
  max_rounds: 20_000,
});
try {
  const initial = session.initial_states();
  const frames = [];
  for (let frame; (frame = session.next_frame()) !== null;) frames.push(frame);
  const result = session.result();
  console.assert(result.frames_emitted === frames.length);
} finally {
  session.free();
}
```

WASM 对象 handle 必须显式 `free()`。网页 source 在复制 terminal result、abort、重开或错误时释放，不依赖 GC。旧 `FightSession.run_to_end(limit)` 的 limit 只限制本次收集的帧数；未终止时可以继续调用，终止判断使用 `is_done()`。`score` 为有符号 `i32`（超上限吸血等场景可为负，如 `-1`），`total_score` 为有符号 `i64`；网页结算表仅累加正分事件。

受控与脚本入口还提供 `battle_replay_with_actions(raw, actions, options)`（旧名 `battle_replay_forced`，签名相同）与 `forced_hits()` / `forced_taken()` 诊断计数。`actions` 是与 core 相同的 `[actor, skill, packed]` 扁平三元组数组。

## C ABI 5

请先检查 `tswn_capi_abi_version() == TSWN_CAPI_ABI_VERSION`。ABI 5 将 `tswn_update_snapshot_t.score` 从 `uint32_t` 改为 `int32_t`，字段宽度不变但负值解释不同；旧调用方需要更新声明、重编译并重新链接。`param` 仍为 `uint32_t`。事件 JSON 的 `score` 同样可为负，归一化回合及整场的 `total_score` 为有符号 64 位原始事件分之和。

使用 `tswn_battle_options_default(&options)` 初始化版本化 `tswn_battle_options_t` 后修改参数；传 NULL 使用默认值。`struct_size` 小于 V1 最小结构尺寸会拒绝，`include_icons` 只接受 0 / 1。

V1 prefix 的字段顺序、类型和尺寸永久冻结，旧 caller 的已知 prefix 在新 library 中继续有效；新 library 对未提供的新尾字段使用 `BattleOptions::default()` 的默认值，旧 library 忽略未知尾部。未来每个版本都须永久保留其 prefix size 常量；新增字段的 offset 必须至少为 V1_SIZE，禁止复用 V1 tail padding，必要时显式增加 padding / reserved 区域。每个扩展字段按 `struct_size >= field_end_offset` 判断存在性并单独读取，不能读取整个未来 public struct。

`tswn_battle_session_new()` 创建 opaque handle；`tswn_battle_session_initial_states_json()` / `current_states_json()` 返回快照；`next_frame_json()` / `result_json()` 通过 `has` 标志区分有无数据。没有值时输出 `{NULL, 0}`，终止后的重复读取也如此。状态和原因另有 `status()` / `stop_reason()` enum 查询。`tswn_battle_session_is_failed()` 返回 uint8_t（0/1），NULL 返回 0 且不修改 last_error。失败后 result 的 has=0、stop_reason=TSWN_BATTLE_STOP_NONE。

所有成功返回的 JSON 用 `tswn_str_free()` 释放，handle 用 `tswn_battle_session_free()` 释放。调用方不得并发操作同一 handle。完整可编译示例：[battle_session.c](../../crates/tswn_capi/examples/battle_session.c)。

`tswn_str_t` / `tswn_bytes_t` 与 handle 由库以 mimalloc（`mimalloc_alloc`）分配，不属于调用方进程的 C 堆：
只能用同一份库的 `*_free` 归还，`free` / `delete` 或其他分配器会破坏堆并直接终止进程，不会返回 status。
同一进程内的多份 tswn 制品（C 库与 Python 扩展）各自持有一份 mimalloc，资源不得跨制品转移。
完整约定见 [`tswn_capi` 分配器与所有权边界](../../crates/tswn_capi/README.md#分配器与所有权边界)。

`tswn_battle_options_default()` 永久只写入 V1 并将 `struct_size` 设置为 V1_SIZE，避免新 library 覆盖旧 caller 的小缓冲区。未来扩展选项需另增带容量参数的初始化接口；不能扩大此历史函数的写入范围。

## CLI JSONL 输出

```sh
cargo run -p tswn_core --bin tswn-cli -- fight --jsonl -f input.txt --max-rounds 20000
cargo run -p tswn_core --bin tswn-cli -- runtime diff -f input.txt
cargo run -p tswn_core --bin tswn-cli -- runtime normalized-run -f input.txt --max-rounds 20000
```

`fight` 提供人类可读输出，`fight --jsonl` 每行输出 `{ "type": "initial" | "frame" | "result", "data": payload }` 并立即 flush。stdout 没有 banner 或 error event；失败写 stderr 并非零退出。旧 `raw`、顶层 `diff`、`--out-raw` 与 `!test!` 自动路由已删除，评分/胜率使用明确的 `bench` 子命令。

## 网页流式播放

`createBattleStreamSource` 先返回 initial states，`BattleStreamController` 按需拉帧并保留历史，最多预取 2 帧。暂停时停止预取；回退或重播只读取已有历史，切回最新位置后继续消费同一个 session。observer 提供 initial/frame/result/error/disposed，异步 source 接口可替换，当前不使用 Worker。

`?perf=1` 在完整播放结束后打印 TTIS、TTFE、拉帧和渲染统计，不采集原始输入。参见 [浏览器性能基线](../perf/reports/web-streaming-baseline.md)。

## 错误与其他高层 API

core 定义六个稳定错误码：`INVALID_INPUT`、`INVALID_ARGUMENT`、`UNSUPPORTED_OPTION`、`RUNNER_INIT_FAILED`、`RUNTIME_FAILED`、`INTERNAL_ERROR`。Python 异常提供 `.code`，WASM 抛出 `{ code, message }`，C 返回 status 并提供 `tswn_last_error_code()` / `tswn_last_error_message()`。

胜率摘要（`win_rate_summary` / `team_win_rate_summary` / `group_win_rate_summary`）、评分（`score` / `namer_pf` / `batch_rate` / `pair_rate`）、工具（`to_diy` / `to_diy_batch` / `icon_info` / `parse_group_lines`）仍按高层 API 对齐；`default_custom_runtime_normalized_run` 是诊断接口。PreparedRunner 的 `eval_rq` 在创建时固定。

`pair_rate` / `pair_rate_factored` 与 `tswn-cli bench pair` 都先将每个普通名字单独构建成 `+ol` 再组队，以保留各成员单独构建时的属性和技能。已经带 `+diy` / `+ol` 的输入原样保留，返回结果里的队友名沿用调用方传入的原文。Openbox `pair` 按完整队伍构建，同公会成员享受组队加成。

验证入口：[verify_battle_docs.py](../../scripts/verify_battle_docs.py) 提取本页 Rust/Python/WASM 示例执行，依赖已构建的本地 Python 扩展与 Node WASM 产物；[verify_battle_cross_binding.py](../../scripts/verify_battle_cross_binding.py) 使用真实 Rust CLI、Python 扩展、C 动态库和 Node WASM，逐字段精确比较四组输入在完整/限轮两种设置下的 initial、frames、result。

### 联合评分

Rust 的 [`runtime::runtime_score_suite(base_group, modes, n, eval_rq, thread)`](../../crates/tswn_core/src/runtime/batch/score_suite.rs) 接收一组名字 `&[String]` 和一串 `&[(&str, bool)]`。每项指定陪测修饰符和是否将**整组**再拼接一遍。返回 `Vec<Result<RuntimeBatchSummary, RuntimeBatchError>>`，顺序和长度与请求相同，重复项也保留。

| 陪测修饰符 | 原组（`false`） | 复制组（`true`） |
| --- | --- | --- |
| `"\u{0002}"` | `pp` | `pd` |
| `"!"` | `qp` | `qd` |

- **计数**：每项分别执行 `0..n`，`n = 0` 仍校验准备参数，成功则返回空统计。准备失败返回该项的 `Err`；逐局构建失败记入 `errors`，保护上限耗尽记入 `guard_exhausted`，仍计入 `total`。评分为 `wins × 10000 / max(1, total)`。`thread = 0` 自动选择并行度，`1` 强制串行。需按绝对轮号分片时仍用 `runtime_score_range`（左闭右开），合并计数后再算分；需逐场计时用 `runtime_score_timed` 或 `runtime_score_range_timed`。
- **配对**：只尝试相邻、同修饰符、先原组后复制组的两项。目标须为非空普通组，无 seed 行、武器或覆盖配置，数字陪测须能按普通角色处理。单项、反序、非标准修饰符、特殊目标或任一队形准备失败时按单项处理，不重排请求。
- **复用边界**：按相同陪测编号传递组队升级前的名字基数与技能排列，不复用升级结果、最终模板、战斗随机流或胜负。即使已配对，若同队固定目标与陪测同公会、需要共同升级等，也会回到完整阵容构建；没有可传递原料时另一队形自行生成。[编号示例及验证方法](../perf/reports/namer-pf-2026-12-12.md)

高层 `cli_api::namer_pf` 仍将模式去重并按 `pp/pd/qp/qd` 排列，未指定或传空列表时取全部，场数至少为 1。`total_score` 只加总所选项，区别于 [CLI 的 `sum`](../../crates/tswn_core/README.md#namer-pf-联合评分)。同组请求会先算完各项，再按归一化顺序返回首个错误。联合执行时诊断日志可交错，省去的名字洗牌与蓝图构建没有对应日志；比较结果应以指标和原始轮号为准。

### 多方混战名次概率

Rust 和 Python 调用 `rank_distribution(raw, n, eval_rq, thread)`，WASM 调用 `rank_distribution(raw, n, eval_rq?)`，C 调用 `tswn_rank_distribution_json`。命令行可直接运行 `tswn-cli bench rank-distribution -r "甲\n\n乙\n\n丙" -n 1000`。所有参赛队伍共用这 1000 场，组队规则和采样种子与固定阵容胜率一致。

`teams` 按输入顺序列出各队成员。`counts[i][r]` 是输入下标为 `i` 的队伍取得第 `r + 1` 名的场数，`percentages[i][r]` 为该格场数占全部 `total` 场的百分比。达到回合上限仍无胜者的场次记入 `unresolved`，各队在这些场次均无名次。零场采样返回相同形状的全零表。

机制判定的胜者列第一。其他队伍按全队最后一次离场的顺序排名，越晚离场名次越高，即使同一招淘汰多队也按实际结算顺序区分。召唤物计入所属队的存活，复活后再次出局以最后一次为准。特殊机制提前判胜时，其他仍存活的队伍并列，后续名次跳号，如第一、并列第二、并列第二、第四。

## 稳定性边界

长期稳定、可以作为对外契约依赖的部分：

```text
BattleSession 语义与三端方法集
BattleOptions V1（prefix 永久冻结，C ABI 保持 4）
BattlePlayerState / BattleReplayFrame / BattleResult / BattleReplay
CLI JSONL {type,data} 与 stderr 非零退出的错误路径
Python canonical battle dict / WASM canonical battle DTO
Web streaming 架构（BattleStreamSource / BattleStreamController）
```

仍属 Experimental、允许按版本调整的部分（变更时正常 bump 对应 schema 版本，不要为兼容实验数据绑死设计）：

```text
BattleModelState（MODEL_STATE_SCHEMA_VERSION）
BattleModelSession
数据集格式（manifest 的 format_version / state_schema_version）
FeatureEncoder 与 WinProbFeatures（tswn_core::encoder；全八族核心张量、完整
                    manifest、版本 2 流式训练包与只读 NumPy loader 已交付）
模型结构与推理接口
```

当前 [FeatureEncoder](../../crates/tswn_core/src/encoder/encode/mod.rs) 写入 global / entity / template / lane / state / slot / list / extra 八族，完整注册表见 [TENSOR_SPECS](../../crates/tswn_core/src/encoder/batch/mod.rs)。[tswn-pwp encode](../../crates/tswn_pwp/src/encode/mod.rs) 导出版本 2 流式训练包，包含完整 encoder manifest、features/exact/labels/audit 四个通道、逐行源位置和文件摘要；[NumPy loader](../../scripts/read_encoded_batches.py) 校验文件后逐批读取已编码数组。

完整数据格式、支持域和训练包约定见 [FeatureEncoder 规格](../design/feature-encoder-spec.md#14-接口边界)，运行流程见 [PWP README](../../crates/tswn_pwp/README.md#离线张量编码)。在线 Python/WASM 编码绑定、模型训练与推理属于后续目标，继续复用同一核心 encoder 和契约。
