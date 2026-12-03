# tswn_arena2

名字竞技场 2.0 的独立名字构建、技能熟练度与战斗原型 crate。生产依赖仅包含 `serde`，不链接 `tswn_core`，不含原版 Boss 注册表、Boss 模板、专属技能或状态机。

规则设计背景见 [2.0 初始规则说明](../../docs/arena2.md)。

## 职责与规则边界

- **独立随机流与名字构建**：`Character::from_name(raw)` 按 `name@team` 派生基础八围 `attrs: [u32; 8]`（顺序为攻、防、速、敏、魔、抗、智、HP）、初始 `hp`/`mp` 与 70 槽技能表；包括 `@!` 在内的所有后缀只作为普通队伍字符串参与派生。
- **70 槽技能容量与洗牌池**：`skills::SKILL_CAPACITY` 为 `70`。编号 `0..35` 保留原版 35 个技能名称，`35`（`skills::SACRIFICE`）为「舍身攻击」，`36..70` 预留为空；洗牌池由已注册项加 5 个空位组成。
- **舍身攻击原型结算**：`combat::sacrifice(actor, target, rng)` 检查使用者和目标存活且已学会舍身攻击；先按原版物理威力公式与自身防御计算自伤（上限为 `actor.hp - 1`），再以实际扣除量的 3 倍作为目标基础伤害并执行普通物理命中判定。

## 主要公开接口

| 模块 / 符号 | 说明 |
| --- | --- |
| `Character::from_name(raw)` | 从输入字符串构造 2.0 角色（`name` / `team` ≤ 255 字节） |
| `rng::Random` | 独立 RC4 流（`new`、`update`、`byte`、`range`、`shuffle`） |
| `skills::{SKILL_CAPACITY, SACRIFICE, NAMES, is_active, catalog, SkillDefinition, SkillSet}` | 70 槽目录、熟练度生成与 `SkillSet::select` 选招逻辑 |
| `combat::{physical_power, sacrifice, SacrificeOutcome}` | 物理威力计算与舍身攻击独立结算 |

## Workspace 调用方

- [tswn_wasm](../tswn_wasm/README.md)（`crates/tswn_wasm/src/arena2.rs`）：导出 `arena2_skill_capacity()`、`arena2_skill_catalog()`、`arena2_name_profile(raw)` 与 `arena2_sacrifice_preview(actor, target, seed)`。

## 验证

```powershell
cargo test -p tswn_arena2
```
