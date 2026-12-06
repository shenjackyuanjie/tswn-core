# 疾走加速的待生效倍率

对局里经常能看到这样的画面：刚给一个号挂上蓄力加速（或者在已有疾走上再叠一层蓄力加速），面板标签已经写着「疾走 +4」，但它的实际速度和行动条却纹丝不动；直到随后一件看起来毫不相关的事发生——被冰冻、被诅咒、开了铁壁、隐匿触发，甚至只是自己的蓄力到期——那一瞬间速度才从 ×2 跳到 ×4，行动顺序随之改变。

这不是显示 bug，也不是随机抖动。疾走状态里存了两个倍率字段，**只有其中一个参与有效速度计算**，另一个要等一次「完整重算」才会被提交。

本文按当前 Runtime 源码说明这套机制。加速状态的载荷定义见 [state/mod.rs](../../crates/tswn_core/src/runtime/entity/state/mod.rs)，待生效倍率的提交见 [store.rs](../../crates/tswn_core/src/runtime/entity/state/store.rs) 与 [runtime.rs](../../crates/tswn_core/src/runtime/entity/runtime.rs)。

[返回机制索引](README.md)

---

## 1. 数据模型

`StatePayload::Haste { faster, effective_faster, step }`：

| 字段 | 含义 | 谁读它 |
| --- | --- | --- |
| `faster` | 累计倍率（2、4、6…） | 状态标签、提交时的来源 |
| `effective_faster` | 当前真正生效的倍率 | `effective_speed`、调度器 |
| `step` | 还剩几次自己的行动 | POST_ACTION 递减 |

有效速度（[store.rs `effective_speed`](../../crates/tswn_core/src/runtime/entity/state/store.rs)）：

```text
effective_speed = template.speed × effective_faster ÷ 2（迟缓）÷ 2（懒感染）… + 20（垂死）
```

几个容易误解的点：

- 倍率是**乘算**：`faster = 4` 表示 ×4，不是 +4。标签里的「疾走 +4」只是把字段值原样打印出来。
- 同一实体只有一条疾走条目（legacy key 77），所以叠层只是把 `faster` 累加，最终只乘一次。
- 乘除顺序会参与整数截断：基础速度 81 时，先迟缓再疾走得到 80，先疾走再迟缓得到 81（回归测试 `haste_effective_speed_preserves_slow_registration_order`）。
- 提交只改 `effective_faster`，不动 `faster`。

---

## 2. 加速术怎么写这两个字段

`drain_plain_haste_skill_into`（[offense.rs](../../crates/tswn_core/src/runtime/combat/skills/offense.rs)）：

| 情形 | `faster` | `effective_faster` | `step` |
| --- | --- | --- | --- |
| 新挂，施法者未蓄力 | 2 | **2** | 3 |
| 新挂，施法者蓄力 | 4 | **2** | 5 |
| 叠加，施法者未蓄力 | 不变 | 不变 | +2 |
| 叠加，施法者蓄力 | +2 | 不变 | +4 |

由此可以推出：

- **普通加速术新挂时立即生效**（`faster == effective_faster == 2`）。
- **普通加速术叠加只续时长，不加倍率**：`step +2`，`faster` 与 `effective_faster` 都不变（判定看的是 `charge.active`，不是攻击倍率 `at_boost >= 3`）。
- **蓄力加速术新挂时只立即 ×2**：`faster` 已经写成 4，但 `effective_faster` 仍是 2，要等下一次重算才变 ×4。面板会立刻显示「疾走 +4」。
- **蓄力加速术叠加也不会立即提速**：`faster +2`、`step +4`，但 `effective_faster` 原样保留，同样要等下一次重算才生效。
- 无论是否蓄力，施法者自己都会先获得 `+自身有效速度` 的行动点。

---

## 3. 什么时候提交

提交只有一条路径（[runtime.rs `apply_runtime_stats_from_template`](../../crates/tswn_core/src/runtime/entity/runtime.rs)）：

```text
apply_runtime_stats_from_template(true)
  → StateStore::refresh_effective_haste_faster()   // effective_faster = faster
  → StateStore::refresh_effective_charm_team()      // 顺带提交魅惑队伍
  → 重算八围、atk_sum、attract …
```

`commit_update_hooks = false` 的调用（部分 Boss 专用路径）不提交挂起倍率；它仍会重算八围等派生数值，只是跳过提交这一步。默认规则里 `refresh_runtime_stats_from_template()` 等价于 `true`。

**会提交的典型事件：**

| 事件 | 入口 |
| --- | --- |
| 首次被冰冻、首次被迟缓、首次被魅惑、首次被诅咒 | 各自首次写入状态后的重算 |
| 冰冻自然解除 | 调度器摘除冰状态后重算 |
| 蓄力激活 / 到期、聚气激活 / 清除、垂死激活 | `runtime/entity/runtime.rs` 的对应方法 |
| 铁壁发动 | 发动后的重算 |
| 铁壁被打消 | `clear_owner_state` |
| 铁壁自然到期 | 行动后链末尾的延后清理刷新 |
| 疾走 / 迟缓 / 魅惑自身到期被移除 | 同上 |
| 净化清掉疾走、铁壁或蘑菇 | `clear_positive_state_messages` 的 `commit_update_hooks` |
| 隐匿触发、隐匿清除 | `passive.rs` |
| 吞噬、分身派生属性、武器效果等 | 各 effect / skill 的显式重算 |
| 自定义扩展调用 `set_owner_state_payload` / `clear_owner_state` | 带刷新的上下文方法 |

**不会提交的典型事件：**

| 事件 | 原因 |
| --- | --- |
| 中毒跳伤 | 毒 tick 走 `_without_refresh` 路径；`plain_poison_state_tests` 有回归 |
| 狂暴解除 | legacy 的 `BerserkState` 清除不触发 `updateStates` |
| 铁壁每回合 `step - 1` | 显式 `set_owner_state_payload_without_refresh` |
| 疾走自身 `step - 1` | 限时状态统一走不刷新路径 |
| 疾走叠层本身 | 只 `set_payload` |
| 普攻、伤害、护盾、防御、回避 | 不改派生属性 |
| 空净化 / 只清护盾 | `commit_update_hooks` 为 false |
| `apply_runtime_stats_from_template(false)` | Boss 专用路径刻意不提交 |

判断口径很简单：**这次操作调用的是带刷新的方法，还是 `_without_refresh` / `commit_update_hooks = false` 的版本。** legacy 里对应「有没有调用 `updateStates`」，实现逐处对齐。

---

## 4. 数值示例

基础速度 40、没有迟缓：

```text
加速#1（普通施法者新挂）  faster=2  effective=2  step=3   → 有效速度 80
加速#2（普通施法者叠加）  faster=2  effective=2  step=5   → 仍然 80（只续 2 次，倍率不变）
加速#3（蓄力施法者叠加）  faster=4  effective=2  step=9   → 仍然 80（面板已显示「疾走 +4」）
被冰冻（首次）            → 提交 → effective=4           → 160，同时进入冰冻
```

`plain_status_skill_tests` 的用例正是把同样的三步走到 `(faster, step) = (4, 9)`：提交前 `effective_speed() == 80`，手动调用 `refresh_runtime_stats_from_template()` 之后变成 `160`。

如果第一层就是蓄力施法者挂的，那么从挂上开始 `faster` 就是 4（`step = 5`），只是 `effective_faster` 还是 2，同样要等到下一次重算才会变成 ×4。

---

## 5. 为什么面板上看不出来

| 展示位置 | 数据来源 | 是否包含待生效 |
| --- | --- | --- |
| 状态标签「疾走 +N」 | `faster` | **包含**（会提前显示） |
| 快照 `speed` 字段 | `runtime.speed`（模板速度加垂死 +20） | **不包含**任何疾走 / 迟缓 |
| 行动条推进 | `effective_speed()` | 只反映已提交值 |
| 战斗日志 | 无 | 没有任何「倍率生效」提示 |

所以判断真实速度只能看 `effective_speed` 与它驱动的行动点，不能看面板数值。

---

## 6. 已知边角

1. **排队层可能一次都没生效**：叠加之后如果直到 `step` 耗尽都没有发生任何重算，那一层会随状态一起消失。日志里只有一条「从疾走中解除」。
2. **解冻是「多合一」提交点**：自然解冻会同时提交待生效疾走和待生效魅惑队伍，详见 [魅惑到期与解冻](../diff/charm-expiry-and-thaw.md)。
3. **净化在 hp==0 时仍然提交**：目标被这一下打空血时，解除文案会被存活判定抑制，但状态清理与重算照做。
4. **铁壁 tick 不提交是刻意的**：否则铁壁这种每回合都会动一步的状态会不断提前兑现加速，行动顺序会和 legacy 分叉。
5. **叠层没有上限**：每次施法都累加 `faster` 与 `step`，代码里没有封顶。
6. **提交点是「顺带」的**：很多事件本身与速度无关（首次中诅咒、开铁壁、隐匿触发），它们只是碰巧调用了完整重算，于是把排队的倍率一起放出来。

---

## 7. 排查方法

- `TSWN_PROBE_REFRESH=<名字片段>`：每次提交时打印 pending 的 `(faster, effective_faster, step)` 和调用栈（见 [debug.rs](../../crates/tswn_core/src/debug.rs)）。
- 对账时比较 `effective_speed` 或行动点，而不是 `runtime.speed`。
- 相关回归测试：
  - `plain_ice_tests::plain_ice_first_application_refreshes_pending_haste_multiplier`
  - `plain_status_skill_tests`：charm / slow / curse / hide / heal 的 pending 倍率用例
  - `plain_charge_accumulate_tests`：`charge_*` 与 `accumulate_*` 的激活、清除
  - `plain_poison_state_tests::poison_post_action_does_not_refresh_pending_haste_multiplier`
  - `state_hook_dispatch_tests::run_state_hooks_iron_step_does_not_refresh_pending_haste_multiplier`
  - `plain_action_scheduler_tests::plain_skill_only_merge_refreshes_pending_haste_multiplier`

---

## 8. 代码索引

| 内容 | 位置 |
| --- | --- |
| 载荷定义 | [entity/state/mod.rs](../../crates/tswn_core/src/runtime/entity/state/mod.rs) |
| 有效速度 / 提交 | [entity/state/store.rs](../../crates/tswn_core/src/runtime/entity/state/store.rs) |
| 重算入口 | [entity/runtime.rs](../../crates/tswn_core/src/runtime/entity/runtime.rs) |
| 加速术 | [combat/skills/offense.rs](../../crates/tswn_core/src/runtime/combat/skills/offense.rs) |
| 疾走 tick | [handlers/states.rs](../../crates/tswn_core/src/runtime/handlers/states.rs) |
| 延后清理后的刷新 | [combat/lifecycle.rs](../../crates/tswn_core/src/runtime/combat/lifecycle.rs) |
| 解冻提交 | [scheduler.rs](../../crates/tswn_core/src/runtime/scheduler.rs) |
| 净化清除与提交判定 | [entity/runtime.rs](../../crates/tswn_core/src/runtime/entity/runtime.rs) |
| 状态标签 | [session.rs](../../crates/tswn_core/src/runtime/session.rs) |
