# tswn_arena2

名字竞技场 2.0 的独立名字构建、技能熟练度、天气与战斗原型 crate。生产依赖仅包含 `serde`，不链接 `tswn_core`，不含原版 Boss 注册表、Boss 模板、专属技能或状态机。

规则设计背景见 [2.0 初始规则说明](../../docs/arena2.md)。

## 职责与规则边界

- **独立随机流与 9 项属性构建**：`Character::from_name(raw)` 按 `name@team` 派生 9 项属性 `attrs: [u32; 9]`（顺序为攻、防、速、敏、魔、抗、智、势、HP；其中「势」取自智后三数中位数，经 `momentum_from_raw` 换算为 `36..=255` 原生显示值并记录在 `momentum` 字段）与 70 槽技能表；**已移除 MP 字段与门槛限制**，增益状态记录于 `positive: PositiveEffects`；包括 `@!` 在内的所有后缀只作为普通队伍字符串参与派生。
- **通用武器**：`weapon` 使用统一RC4规则派生属性与熟练度加成，所有武器均强制跟随持有者战队，提供未装备基准与当前属性差值；不包含命名武器、Boss或身份特判。
- **70 槽技能容量与洗牌池**：`skills::SKILL_CAPACITY` 为 `70`。编号 `0..35` 保留原版 35 个技能名称，`35`（`skills::SACRIFICE`）为「舍身攻击」，`36..=41` 为陷阱、穿刺、混沌炸弹、横斩、激怒、强袭，`42..70`预留为空；洗牌池由已注册项加 5 个空位组成，目录另标注物理 / 法术 `DamageType`。`SkillSet::select` / `select_where` 仅按名字顺序、熟练度与合法性抽选，不消耗资源。
- **主动技能执行**：`actions`、`active_skills` 与 `status` 接通0～24号原版主动技能、35号舍身攻击及五项新增主动技能，激怒和反击使用受伤反应钩子，统一处理合法目标、命中、控制、恢复、多段攻击及召唤。技能只按原有熟练度扫描；25～34号被动槽不参与此扫描，其中反击已接入，其余被动钩子尚待迁移。
- **物法伤害链、确定性天气、净化与逐回合执行**：
  - `damage::{DamageType, DamageCause, DamageRequest, apply}` 统一物理与法术两类实际伤害入口，并在天气条件满足时结算冰冻或回避；
  - `weather::{WEATHER_CAPACITY, WeatherKind, WeatherPlan, catalog}` 基于规范排序的初始参战阵容、固定 seed 与最高势预生成沙尘暴 / 暴雪 / 飓风 / 暴雨排程；全体阵容单独决定本局天气池与占比，seed不影响这些占比，最高势仅控制天气频率；
  - 飓风在每段天气中固定选择物理或法术伤害加倍，暴雨期间禁止技能并改用普攻；天气种类、持续时长和飓风类别均由开局随机流生成。
  - `purify::resolve` 保留命中后驱散 `PositiveEffects` 增益，取消减 MP 并以 `DAMAGE_MULTIPLIER`（`1.5`）补偿法术伤害；
  - `battle::Battle` 与 `runner::{Event, Step}` 提供 2.0 独立逐回合自动/手动执行上下文（`step()`、`is_done()`、`winner_team()`、行动机会消耗冰冻、天气命中校验、伤害结算、`purify` 与 `sacrifice`）；`combat::sacrifice` 检查使用者和目标存活且已学会舍身攻击，自伤至多扣到 1 HP，再以实际扣除量的 3 倍对目标结算物理伤害。

## 主要公开接口

| 模块 / 符号 | 说明 |
| --- | --- |
| `Character::from_name(raw)` / `PositiveEffects` / `momentum_from_raw` | 构造 2.0 角色（无 MP，带 `positive` 增益态）与势值换算 |
| `rng::Random` | 独立 RC4 流（`new`、`update`、`byte`、`range`、`shuffle`） |
| `skills::{SKILL_CAPACITY, SACRIFICE, NAMES, is_active, catalog, SkillDefinition, SkillSet}` | 70 槽目录（含 `damage_type`）、熟练度生成与无 MP `SkillSet::select` / `select_where` |
| `damage::{DamageType, DamageCause, DamageRequest, DamageResult, skill_can_hit, apply}` | 物理 / 法术两类伤害结算与天气效果入口 |
| `weather::{WEATHER_CAPACITY, WeatherKind, WeatherSlot, WeatherSegment, WeatherPlan, catalog}` | 35 槽天气目录（沙尘暴 / 暴雪 / 飓风 / 暴雨）与开局确定性天气排程 |
| `actions` / `active_skills` / `status` | 主动技能、逐段HP事件、召唤实体和控制状态；冰冻日志以本次伤害结果为准 |
| `purify::{SKILL_ID, DAMAGE_MULTIPLIER, PurifyOutcome, resolve}` | 净化（1.5 倍法术威力补偿与驱散增益）独立结算 |
| `battle::{Battle, Snapshot, Member}` 与 `runner::{Event, Step}` | 2.0 独立战斗上下文与 `step()` / `is_done()` 逐回合推进（按有效速度直接抽取行动者，无 MP/SP） |
| `combat::{physical_power, dodged, sacrifice, sacrifice_with_weather, SacrificeOutcome}` | 物理威力计算、回避判定与舍身攻击结算 |

## Workspace 调用方

- [tswn_wasm](../tswn_wasm/README.md)（`crates/tswn_wasm/src/arena2.rs`）：导出 `arena2_skill_capacity()`、`arena2_skill_catalog()`、`arena2_attribute_order()`、`arena2_weather_capacity()`、`arena2_weather_catalog()`、`arena2_weather_schedule(...)`、`Arena2Battle`（含 `step()`、`is_done()`、`purify()`）、`arena2_name_profile(raw)` 与 `arena2_sacrifice_preview(actor, target, seed)`。

## 验证

```powershell
cargo test -p tswn_arena2
```
