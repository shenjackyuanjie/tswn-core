# tswn_py

`tswn_core` 的 Python 绑定（PyO3）。

## 安装

```bash
pip install tswn_py
```

或从本地 wheel 安装（构建方式见 [构建](#构建)）：

```bash
python -m pip install crates/tswn_py/dist/<匹配当前解释器和平台的-wheel-文件名>.whl
```

## 分配器与跨制品指针

扩展的 `tswn_core` 固定启用 `mimalloc_alloc`，所以本模块内部用 mimalloc，而 Python 对象由
CPython 的分配器管理，两者不共享堆。正常通过 PyO3 接口使用不会有跨堆问题：`bytes` / `str`
返回值都是复制到 Python 内存里的，本模块也不导出裸指针或 buffer protocol。

需要注意的只有跨制品场景：如果同一进程同时用 `ctypes` 装载了 `tswn_capi.dll`，**不要把任何一方
的句柄或缓冲交给另一方释放**。两边的 `*_free` 只认自己那份 mimalloc 的堆，错的释放会直接终止
解释器进程，不会有 Python 异常。C ABI 侧的完整约定见
[`tswn_capi` 的分配器与所有权边界](../tswn_capi/README.md#分配器与所有权边界)。

## 快速开始

```python
import tswn_py

# 版本查询
print(tswn_py.wrapper_version_str(), tswn_py.core_version_str())

# 图标渲染：返回带 data:image/png;base64, 前缀的 data URL，可直接用作图片地址。
icon_url = tswn_py.name_to_png_base64("某个玩家名")

# 正式增量对局接口
raw_input = "alpha\n\nbeta"
session = tswn_py.BattleSession(raw_input, max_rounds=20_000)
for frame in session:
    print(frame["frame_index"], frame["round_index"])
result = session.result()

# PreparedRunner 复用胜率
groups, _ = tswn_py.Runner.split_namerena_into_groups(raw_input)
prepared = tswn_py.Runner.prepare_groups(groups)
rate = prepared.win_rate(1000)
```

## BattleSession

发生 Runtime error 后，会话会进入 sticky failure（poisoned）状态：`is_failed()` 返回 `True`，`is_done()` 为 `False`，`result()` 与 `stop_reason()` 均为 `None`，`status()` 保持为 `running`（不会变为 `truncated`）。`is_done()` 仅在产生正常的终局 `BattleResult` 时为 `True`；后续再调用 `next_frame()` 会抛出同样的错误码和错误信息。此时调用方应停止推进并释放 session；`is_failed()` 只是查询方法，不会增加 DTO 字段或 `BattleStatus` 枚举值。

`BattleSession(raw, eval_rq=None, include_icons=False, max_rounds=None)` 支持迭代器和 `next_frame()`；初始/当前快照用 `initial_states()` / `current_states()` 获取。`status()`、`stop_reason()`、完成标记、轮次/帧计数和 `result()` 与 [公共 API](../../docs/reference/public-api.md) 一致。终止后 `next_frame()` 返回 None；运行中没有 result。

`BattleSession(..., team_upgrades=True)` 的 `team_upgrades` 是仅关键字参数，默认开启。
传 `False` 时跳过初始输入角色之间同一输入组、相同 clan 的相互强化，但保持输入分组、
组内排序、名字系数 `name_factor`、身份与召唤物/分身派生规则不变。它是可信会话配置，
不能被名字内的 `+ol:` 字段覆盖；重新构造会话做脚本回放或预览时必须传同一个值。
`battle_replay()` 等其他入口继续使用默认行为。

`max_rounds` 默认 20,000，统计真实 Runtime round，包括空轮；frame_index / round_index 均从零开始。正式 `BattleReplay` / `BattleResult` 等 TypedDict 位于 `_types_battle.pyi`。错误异常携带 core 的稳定 `.code`。

## 主要 API

### 顶层函数

| 函数                                                  | 说明                           |
| ----------------------------------------------------- | ------------------------------ |
| `core_version_str()`                                  | tswn_core 版本                 |
| `wrapper_version_str()`                               | tswn_py 版本                   |
| `name_to_png_base64(name)`                            | 名称 → PNG data URL（带 Base64 前缀）              |
| `name_to_png_bytes(name)`                             | 名称 → PNG 字节                |
| `name_to_icon_rgba(name)`                             | 名称 → 16×16 RGBA              |
| `win_rate(raw, n, eval_rq, thread)`                   | 胜率统计                       |
| `group_win_rate(target, against, n, eval_rq, thread)` | 分组胜率                       |
| `prepared_win_rate(prepared, n, eval_rq, thread)`     | 基于 PreparedRunner 的胜率统计 |
| `win_rate_summary(raw, n, eval_rq, thread)`           | 胜率统计，返回胜场/总场次/耗时 |
| `team_win_rate_summary(team1, team2, n, ...)`         | 对齐 `bench win-rate` 的两队胜率 |
| `rank_distribution(raw, n, eval_rq=None, thread=0)`   | 同场混战各队的名次表，`counts[i][0]`、`percentages[i][0]` 对应第 i 队的冠军次数和百分比 |
| `group_win_rate_summary(target, against, n, ...)`     | 对齐 `bench group-win-rate` 的多对手胜率 |
| `score(raw, n, mode, eval_rq, thread)`                | 对齐 `bench auto` 单组输入的普通/`!` 评分 |
| `namer_pf(raw, n, modes, keep_rq, thread)`            | 对齐 `namer-pf` 的 pp/pd/qp/qd 评分 |
| `batch_rate(target_groups, player_groups, n, ...)`    | 对齐 `bench batch-rate` 的批量平均胜率 |
| `pair_rate(target_groups, players, teammates, ...)`   | 对齐 `bench pair` 的配队评分 |
| `to_diy(name, old, minions)`                          | 对齐 `to-diy` 的 DIY/OL overlay 导出 |
| `to_diy_batch(names, old, minions)`                   | 批量导出 DIY/OL overlay |
| `icon_info(name)`                                     | 对齐 `icon show` 的图标结构信息 |
| `parse_group_lines(content, double_plus)`             | 对齐 batch 列表文件的组解析 |
| `battle_replay(raw, ...)`                              | 推荐的一次性完整 UI 回放     |
| `compute_show_timeline(updates, player_count, scale)` | 按 show.html 语义计算事件播放延迟 |

CLI 对齐 helper 返回结构化对象，方便脚本继续处理：

- `WinRateResult`: `wins`、`total`、`win_rate`、`init_nanos`、`fight_nanos`
- `ScoreResult`: `score`、`wins`、`total`、`init_nanos`、`fight_nanos`
- `NamerPfResult`: `group`、`modes`、`scores`、`total_score`，以及 `as_line(precision)`
- `BatchRateResult`: `label`、`avg_win_rate`、`aggregate_win_rate`、`wins`、`total`、`valid_matchups`、`skipped_matchups`
- `PairRateResult`: `label`、`final_score`、`head`、`selected`、`top_pairs`、`aggregate_win_rate`、`wins`、`total`
- `IconInfo`: `border_style`、`shapes`、`bg_color`、`fg_colors` 等图标生成信息

示例：

```python
import tswn_py

wr = tswn_py.team_win_rate_summary("mario", "luigi", 1000, thread=1)
print(wr.win_rate, wr.wins, wr.total)

rows = tswn_py.namer_pf("mario+luigi\npeach", 1000, modes=["pp", "qd"], thread=1)
for row in rows:
    print(row.group, row.as_line(0))

targets = ["peach", "bowser"]
players = ["mario", "luigi"]
for result in tswn_py.batch_rate(targets, players, 1000, thread=1):
    print(result.label, result.avg_win_rate, result.skipped_matchups)

overlay = tswn_py.to_diy("mario@red+fire", minions=True)
```

注意：`to_diy(old=True, minions=True)` 与 CLI 的 `--old` / `--minions` 一样互斥，会抛出 `ValueError`。

`battle_replay(raw, eval_rq=None, include_icons=False, max_rounds=None)` 返回跨语言统一的 dict：包含初始/最终状态、`frames[].updates`、`frames[].rows[].clips[]`、赢家和完成状态；达到 `max_rounds` 或 `no_progress` 时返回 `truncated=True`，原因见 `stop_reason`。

`Runner`、`PreparedRunner`、RC4 与基础 `win_rate` 是 Advanced API。`PreparedRunner.eval_rq` 在创建时固定；`win_rate(..., eval_rq=...)` 只能省略或传入该相同值。

原始输入中的 seed 行只接受完整格式 `seed:<非空字符串>@!`，且每条输入最多一条；
`seed:demo@red` 等战队名不是 `!` 的行按普通玩家解析。需要显式捕获多条 seed 错误时
使用 `Runner.try_split_namerena_into_groups(raw)`（多条时抛出 `RunnerError`）；
`Runner.split_namerena_into_groups(raw)` 保留原有返回形态以兼容调用方。

### 直播回放辅助

`Runner` 提供面向服务端直播/回放的高层接口：

```python
runner = tswn_py.Runner.new_from_namerena_raw(raw_input)

# 核心侧给出的胜利输入队伍，不需要从 winner player ids 反推。
winner_team = runner.winner_team_index()

# 标准玩家快照，包含原始玩家以及分身、召唤物等运行时实体。
states = runner.snapshot_players()

# 跑完整局并生成可直接广播给前端的 replay timeline。
replay = runner.build_replay()
for item in replay["events"]:
    event = item["event"]
    print(item["delay_ms"], event["tone"], event["message_rendered"])

# 新的 frames[].rows 可直接用于前端 replay view 渲染。
for frame in replay["frames"]:
    for row in frame["rows"]:
        for clip in row["clips"]:
            print(clip["delay"], clip["parts"])

# 已有 RunUpdates 也可以单独计算 show.html 风格的延迟。
timeline = tswn_py.compute_show_timeline(updates, player_count=len(states))
```

`RunUpdate.to_dict(rendered=True)` 会返回结构化事件字段，包括 `type`、`tone`、
`message_template`、`message_rendered`、`caster_id`、`target_id`、`target_ids`、
`param`、`score`、`delay0`、`delay1`、`is_win` 和 `is_next_line`。

`RunUpdate.score` 和回放事件的 `score` 是有符号整数，可为负；可选的 `param` 仍是无符号值或 `None`。`default_custom_runtime_normalized_run()` 的每回合及整场 `total_score` 都累加原始事件分（包括负值），与只累计正分的结算表不同。

`build_replay()` 返回 `initial_states`、`events`、`frames`、`final_states`、`winner_team_index`、
`winner_team_indices`、`winner_ids` 和 `winner_names`。`events` 保留兼容旧 timeline 消费方式；
`frames[].rows[].clips[]` 是与 WASM 共用的 replay view 结构，clip 包含 `delay`、`parts`、`color`
（`[]` 高亮文字色号）、`tone`、关联玩家 id、侧栏状态快照和胜利片段标记；文本、玩家、数值、血条前后值、死亡特效标记和 emoji 占位字段都在 `parts[]` 内。调用方可以直接渲染这些结构化字段，
无需再根据事件文本模拟扣血、召唤、复活或状态变化。事件快照仍使用每个 tick 前后的真实引擎状态
（`state_granularity == "tick"`）。

Boss 台词使用 `tone="dialogue"`。完整回放中，Core 已将台词放在单独一行，渲染器可沿用 `rows[].clips[]` 的顺序和角色引用。

`Runner.build_replay(limit=None)` 从 runner 的当前位置推进，不重新开局。`limit` 按可见事件数计量，不是帧数；`frames` 总是收录完整回合，所以同一末回合的帧内容可能比已截断的扁平 `events` 多。无论是否显式传入 limit，仍受 20,000 主回合与无进展保护；如需查询标准的停止原因和粘性错误状态，请使用 `BattleSession` 或 `battle_replay`。

玩家快照中的 `display_index` 用于展示同名分身序号：本体为 `0`，后续分身为 `1`、`2`……。
replay view 中的玩家文本会使用该序号，而唯一对象编号仍保留在 `id` 字段中。

### 类

| 类               | 说明                                          |
| ---------------- | --------------------------------------------- |
| `BattleSession`  | 正式增量对局接口，返回跨语言统一的帧与结果 |
| `Runner`         | 主 Runtime 对战会话，支持逐回合推进或一次跑完 |
| `PreparedRunner` | 预处理后的复用模板，支持 `win_rate(...)`      |
| `RunUpdates`     | 回合更新容器                                  |
| `RunUpdate`      | 单条结构化更新                                |
| `RC4`            | RC4 状态与算法                                |

0.5.0 不再暴露 `Storage`、`WorldState`、`Player` 或 `Runner.round_tick*`。状态查询改用
`snapshot_players()`、`winner_team_index()` / `winner_team_indices()`、`alives*()` 与
`rc4`；逐回合推进统一使用 `main_round()`。

## 构建

本包要求 Python ≥ 3.12（见 [pyproject.toml](./pyproject.toml)）与 Rust（全功能 workspace 依赖要求 Rust ≥ 1.95），使用 `pyproject.toml + setuptools-rust` 走 PEP 517 流程，不再使用旧的 `setup.py` 或手动改名 `tswn_py.pyd/tswn_py.so`（会丢失多版本 ABI tag）。

> **线上发布配置**：wheel 必须使用 `--release`，且 `tswn_py` 的依赖已固定启用 `tswn_core` 的 `no_debug,mimalloc_alloc`。直接运行 `cargo build --release -p tswn_py --features "no_debug,mimalloc_alloc"` 可在 `target/release/` 产出扩展库；对外分发应打包成 wheel。

### 常用脚本（从仓库根目录执行）

```powershell
# 构建 wheel（默认输出到 crates/tswn_py/dist/）
uv run scripts/build_py.py

# 清空输出目录，构建后安装到当前 Python 环境并验证
uv run scripts/build_py.py --clean --verify

# 验证 CLI 对齐的 Python helper
python scripts/verify_py_cli_api.py
```

`--clean` 会清空 `crates/tswn_py/dist/`；多解释器或跨平台汇总 wheel 时只在首轮加 `--clean`。

### PEP 517 与多版本 wheel 构建

在 `crates/tswn_py` 目录下直接使用 `build`（当前按解释器 ABI 分发，用哪个版本的 Python 执行就产出对应 ABI tag，如 `cp312`、`cp313`）：

```bash
# 隔离构建依赖：setuptools>=84.2.1、setuptools-rust>=1.13.0、wheel>=0.48.0
python -m pip install -U pip build "setuptools>=84.2.1" "setuptools-rust>=1.13.0" "wheel>=0.48.0"
python -m build --wheel -o dist

# 安装验证
python -m pip install --force-reinstall dist/<匹配的-wheel-文件名>.whl
python -c "import tswn_py; print(tswn_py.wrapper_version_str(), tswn_py.core_version_str())"
```

Windows 可用 `py -3.12 -m build --wheel -o dist`、`py -3.13 -m build --wheel -o dist` 分别产出多版本 wheel；Linux/macOS 使用对应版本的 `python3.12` / `python3.13`。若本机导入报 `ImportError: DLL load failed`，优先核对 Python 版本/架构与 wheel tag 是否匹配，以及 Windows MSVC 运行库是否齐全。

## 版本

当前版本见 [CHANGELOG.md](./CHANGELOG.md)。

### 即时对战按玩家席位索敌

创建 `BattleSession` 并传入完整 `actions` 后，可在首次推进前调用
`set_action_target_teams(teams, turn_wisdom)`。两个列表均按指令顺序排列。席位为从 0 开始的输入组编号，
治愈、加速和苏生的席位传 `None`。对这三种友方技能和已选定席位的攻击，将该指令的智慧标志设为 `True`，沿用行动开始时的智慧判定。
没有使用智慧的旧指令可省略智慧列表，或将对应标志设为 `False`。
暂停后用 `preview_targets_for_team(actor, skill, team, use_turn_wisdom=True)` 预览选定席位的攻击，
用 `preview_targets(actor, skill, use_turn_wisdom=True)` 预览友方目标，其中 `skill` 为 `core.skill.heal`、`core.skill.haste` 或 `core.skill.revive`。预览使用同一判定并恢复随机流。

首目标在指定双队视图下按原技能和嘲讽评分选出。地裂、连击的后续候选从全场敌方抽取，
使用同一次智慧结果及全场的队伍数评分。智慧成功／失败时，地裂最多抽 6／5 人，连击最多抽 5／3 人。
地裂另掷 4 或 5 个攻击目标，连击从排名前三的候选中执行 2 或 3 段。
强制狂暴和潜行后的强制背刺由核心接管。

重放曾经只在首目标使用智慧的地裂或连击时，传入与脚本等长的关键字参数 `include_followups`，
把对应项设为 `False`。新行动的对应项设为 `True`。整份脚本都用新规则时可省略该列表。
预览这类旧指令时，调用 `preview_targets_for_team(actor, skill, team, use_turn_wisdom=True, include_followups=False)`。
省略预览的 `include_followups` 时，地裂和连击的后续候选沿用本回合智慧。
