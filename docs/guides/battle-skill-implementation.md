# 从技能模板到战斗代码

[返回使用指南](README.md)

收到技能模板后，先把自然语言整理成能直接实现的技能规格，把补充的规则随规格一起发给设计者。由设计者确认这版规格后，再写 Rust 代码。

## 解析模板并回传规格

设计者可以按下面的格式描述技能。

```text
技能 ID：Fire
技能名：火球术
技能发动：[1]发动火球术，[2]受到 x 点伤害
发动判定：标准主动判定，选一名存活敌人
smart 判定：沿用普通敌方目标的 smart 评分
技能效果：造成 (150 + n × 50)% 法术伤害，n 为已有火焰标记层数。
          获得一层火焰标记，目标阵亡时清零。
蓄力效果：留空时按 3 倍处理
其他说明：可选
```

「发动判定」写触发阶段、熟练度或其他概率、法力门槛和基础选人条件。「smart 判定」单独写智慧判定通过后改变的门槛、候选数、筛选与评分。两种模式规则相同时写「沿用同一判定」，被动没有 smart 分支时写 `—`。命中、伤害、状态与先后顺序写在「技能效果」里。可以从同类技能推断的规则，直接补进规格并标明是本次补充。仍有多个合理解释时，给出倾向和它对对局的影响，交给设计者一起确认。 [现有技能示例](../reference/battle-skills.md)

例如，收到上面的模板后，可以回传这份规格。

| 项目 | 火球术的实现规格 |
| --- | --- |
| 发动判定 | 普通主动技，沿用熟练度判定和单体选敌，选择一名存活敌人。 |
| smart 判定 | 常规行动通过 `智慧 > rng.r63()` 时，按普通 smart 敌方评分从抽中的候选里取一人。火焰标记不改变选敌。 |
| 威力 | 读取选定目标结算前的火焰标记层数 `n`，用施法者的基础法术威力乘 `1.5 + 0.5 × n`。走普通魔法受击流程。 |
| 叠层 | 命中并造成正伤害后，若受击者存活且未免疫火焰，给受击者加一层。多名施法者命中同一目标时共享该目标的层数。 |
| 清除 | 目标确认阵亡时清零，任何来源的击杀都适用。挡住致死、继续存活时保留标记，实际阵亡后复活从零层开始。沿用现有火焰状态可被治愈清除的规则。 |
| 蓄力 | 沿用普通蓄力，攻击威力乘 3，标记仍按同一条件增加一层。 |
| 战报 | 发动事件显示「施法者发动火球术」。受击事件显示「受击者受到 x 点伤害」，`x` 用通用伤害事件的结算值。 |

这次补充了主动单体、标记归受击者且共享、正伤害后叠层、火焰免疫，以及致死后存活和阵亡复活的区别。「正伤害」是为了让零伤和闪避都保留原层数，沿用现有火球术的叠层条件。治愈仍然可以清除火焰标记。 [火焰叠层](../../crates/tswn_core/src/runtime/combat/defense.rs#L919) · [治愈清除负面状态](../../crates/tswn_core/src/runtime/combat/skills/team.rs#L520)

## 接入 DIY 和行动分派

`Fire` 已经有公开 DIY 键 `sklfire`、普通技能槽 `0`、运行时注册名 `core.skill.fire` 和分派项 `BuiltinActiveSkill::Fire`。DIY 里的 `128` 是熟练度。标准主动技能用 `rng.r127() < level` 判定，`r127()` 的取值为 `0..=127`，因此 128 会通过这一项判定。选敌和后续命中结算照常执行。 [DIY 技能名映射](../../crates/tswn_core/src/namerena/skill.rs#L613) · [运行时技能名称](../../crates/tswn_core/src/runtime/profile/mod.rs#L301) · [发动判定](../../crates/tswn_core/src/runtime/combat/round.rs#L2104)

新技能要接通 DIY 名称与导出、玩家技能槽、运行时注册和行动分派。普通主动技要接发动与选敌逻辑，受击或回合后生效的技能挂在对应阶段。只在 `skills` 里写一个新键时，当前装载逻辑会跳过未识别的名字。 [DIY 技能装载](../../crates/tswn_core/src/namerena/skill.rs#L246) · [技能与 hook](../core-guide/skills-and-hooks.md)

下面的对局把火球术作为施法者唯一配置的技能。将文本保存为 `input.txt`，从仓库根目录运行 `cargo run -p tswn_core --bin tswn-cli -- fight -f input.txt`。

```text
Caster@red+diy[86,86,86,86,86,86,86,300]{"sklfire":128}

Target@blue+diy[86,86,86,86,86,86,86,300]{}
```

同一个技能也可以通过 OL 装载。

```text
Caster@red+ol:{"attrs":[86,86,86,86,86,86,86,300],"skills":{"sklfire":128}}
```

## 把倍率和随机写进结算

法术用 `get_at(true, &mut self.rng)` 抽取威力，物理攻击用 `get_at(false, &mut self.rng)`。两者都用本场 RNG 取三个 `r127()` 和两个 `r63()`，并乘施法者当前的 `at_boost`。普通蓄力的 3 倍已经包含在 `at_boost`。附加的固定倍率和状态倍率直接乘威力，消耗零个随机字节。 [基础威力和法术防御](../../crates/tswn_core/src/runtime/entity/runtime.rs#L472) · [蓄力倍率](../../crates/tswn_core/src/runtime/entity/runtime.rs#L979)

```rust
// 火焰标记每层已换算为 0.5，先取目标当前的总加成。
let fire_mag = self.entities.get(target).unwrap().states.fire_mag(fire_state_key);
let atp = self.entities.get(caster).unwrap().runtime.get_at(true, &mut self.rng);
let skill_atp = atp * (1.5 + fire_mag);
```

零、一、两层对应 `1.5`、`2.0`、`2.5` 倍法术威力。火球术将 `skill_atp` 交给前置受击处理，接着判定魔法闪避。命中后用 `ceil(atp / (抗性 + 64))` 得到初步整数伤害，再处理后置减伤和扣血。 [火球术结算](../../crates/tswn_core/src/runtime/combat/effects.rs#L4)

如果倍率本身要随机，规格要写清可取的值、分布和抽取时机。例如「发动时等概率从 100%、125%、150%、175% 中取一个，本次所有段共用」，可在发动时计算 `1.0 + 0.25 * f64::from(self.rng.r3())`。`r3()` 取 `0..=3`，消耗一个随机字节。若设计成每段独立，就在各段指定的结算点分别抽取，并写清闪避或提前结束的段是否抽取。 [RC4 取值](../../crates/tswn_core/src/rc4/mod.rs#L1109) · [战斗随机流](../core-guide/randomness-and-compatibility.md)

## 落地状态和战报

- 火球术从目标的状态中取倍率，现有 `apply_fire_on_damage` 在正伤命中后给存活且通过免疫判定的受击者叠一层。阵亡清零要接在死亡确认后的状态清理，覆盖来自其他技能的击杀。现有普通致死链先跑 `DIE` hook，目标仍为零体力才登记死亡，当前这条链还缺火焰标记清理。 [火焰状态应用](../../crates/tswn_core/src/runtime/combat/defense.rs#L1215) · [普通致死链](../../crates/tswn_core/src/runtime/combat/infection/mod.rs#L478)
- 按 `RunUpdate` 的模板规则翻译战报。设计稿的 `[1]` 是施法者，写成 `[0]`。设计稿的 `[2]` 是目标，写成 `[1]`。引擎的 `[2]` 用来显示整数参数。火球术的发动文案按本规格写为 `[0]发动[火球术]`，通用受击流程生成 `[1]受到[2]点伤害` 等对应事件。 [现有发动事件](../../crates/tswn_core/src/runtime/combat/effects.rs#L21) · [通用受击事件](../../crates/tswn_core/src/runtime/effect/frame.rs#L16)
