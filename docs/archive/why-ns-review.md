# why_ns：JS 机制与兼容排查复盘

[返回历史索引](README.md)

这里整理了 2026-05-18 那批 JS/profile 兼容分析，保留了构造序号机制和该批差异的定位经验。当时排查基于旧 Rust 对象模型阶段；现行角色构建与实体生命周期见 [角色构建](../core-guide/name-to-player.md) 和 [状态与召唤物](../core-guide/statuses-and-minions.md)。

## JS 构造序号的生命周期

`why_ns` 是当时 `md5.js` 里的构造序号计数器，涉及的入口如下：

| JS 入口 | 对计数器的操作 | 意义 |
| --- | --- | --- |
| `Plr.a1()` | 读取构造前的值，然后加 1 | 为这次构造取得 slot |
| `Grp.aZ()` | 首次挂入 roster 时减 1 | 与构造配对的“退款” |
| `Engine.O()` / `bE()` | 胜负输出时归零 | 对局结束的重置 |
| `ProfileMain.dZ()` / `ProfileWinChance.dY()` | 真正开打前预构造角色 | 预构造影响首场实际构造的起点 |

名字混入玩家 RC4 前，JS 使用以下门控：

```text
slot = why_ns
why_ns += 1
若 abs(slot) >= 2048：交换玩家 RC4 排列的前两个字节
随后混入名字
```

实际影响取决于**构造前 slot、2048 阈值和完整生命周期**。正常 roster 的构造与退款会相互抵消，普通对局和少量 profile 预构造下，计数器通常维持在较低范围。稳定复现阈值路径时，应连同预构造、首次挂入、复用和终局重置一起记录。

实体编号用于运行时引用，构造序号则影响名字构建时的随机初始化，排查时需要分开跟踪；PreparedRunner 的模板复用也要结合原始构造上下文来理解。

## 当时已解决的差异

那批 profile / namer-pf 差异当时通过修正具体语义得到了解决。保留下表方便遇到类似症状时区分来源：

| 差异来源 | 当时修正的行为 | 现行阅读入口 |
| --- | --- | --- |
| score 计分 | 目标队任一赢家都计入该队胜场 | [胜率与评分](../core-guide/datasets-and-extension.md#胜率profile-评分和组合评估)、[判胜语义](../mechanics/winner.md) |
| ProfileMain 输入形状 | 单目标是 1 vs 3，重复双名 collapse 为 1 vs 1 | [评分入口](../../crates/tswn_core/src/cli_api/bench.rs) |
| TestEx 同队升级 | 对齐 JS `PlrEx.cA()` 的 no-op 路径 | [构建链](../../crates/tswn_core/src/namerena/build.rs) |
| clone 原始底板 | 保存普通构造底板，再重放相应变换与加成 | [分身机制](../mechanics/clone.md) |
| summon 重施 | 复用死亡使魔时重置运行状态，并复活原实体 | [skills/summon.rs](../../crates/tswn_core/src/runtime/combat/skills/summon.rs) |
| Iron 清理时机 | 防御链中击破后即时清理，使后续 hook 读取更新后的状态 | [受击结算](../core-guide/battle-flow.md)、[defense.rs](../../crates/tswn_core/src/runtime/combat/defense.rs) |

当时 Rust 侧也按这些输入、构建、复用和结算语义做了修复。后续判断是否需要为构造序号额外建模，应以能实际命中它门控和生命周期的差分样例为准。

## 排查方法

1. 保存完整输入、队伍边界、rq、seed，以及 profile 是否经过预构造。
2. 从第一处分叉判断阶段：构建属性、行动随机、目标选择、伤害、状态清理或计分。
3. 对召唤物分别记录首次构造、死亡重施、复用和重新挂入场上的过程。
4. 针对命中的机制补实际行为回归，使用相同输入继续对拍。

现行复现与源码定位方法见 [随机与兼容](../core-guide/randomness-and-compatibility.md) 和 [开发与排查](../core-guide/contributing-and-debugging.md)。

## 历史来源

这一页合并了早期的机制概览、问题分析和修复复盘。完整推理过程与旧源码定位可在 [整理前的 Git 快照](https://github.com/shenjackyuanjie/tswn-core/tree/821e3d47439983099e256bc2a07898a8b999bef8/docs/archive) 查阅。
