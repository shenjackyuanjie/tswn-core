# tswn_skill_capture

为 `tswn_core` 的技能捕获与同源重放提供编译期过程宏（`proc-macro = true`），避免为“会员制餐厅”等机制额外维护第二套技能效果实现。

依赖为 `syn`、`quote`、`proc-macro2`。规则与捕获上下文说明见 [会员制餐厅 Boss 文档](../../docs/boss-restaurant.md#技能维护)。

## 公开宏

### `#[tswn_skill_capture::capture_skills(模块名)]`

标注在 `CombatRuntime` 的 `impl` 块上，自动完成两件事：

1. **包装可捕获技能方法**：扫描接收 `&mut self`、首参为 `EntityIdx`、参数列表中包含 `RunUpdates` 可变引用的方法（排除 `replay_skill_*` 及含其余不支持借用参数的方法），在其函数体前后插入 `self.begin_skill_capture(...)` 与 `self.end_skill_capture(...)`；方法的可序列化值参数通过 `serde_json::to_string` 存入 `SkillCall`。
2. **生成同源重放分发函数**：在同一 `impl` 块末尾生成 `pub fn replay_skill_<模块名>(&mut self, call: &crate::runtime::skill_call::SkillCall, target: EntityIdx, updates: &mut RunUpdates) -> bool`，从 `call.arguments` 反序列化参数并将目标实体或 `PreparedBuiltinSkillAction` / `PreparedBossSkillAction` 的 `targets` 替换为 `target` 后调用原函数（保留方法上的 `#[cfg(...)]` 属性）。

## Workspace 调用方

- [tswn_core](../tswn_core/README.md)：在 `runtime/combat/skills/*.rs` 与 `runtime/combat/boss/`（含多文件家族目录）等机制 `impl` 块中使用，配合 `runtime::skill_call` 与 `runtime::combat::boss::restaurant` 完成技能记录与喂菜重放。

## 检查与验证

```powershell
cargo check -p tswn_skill_capture
cargo test -p tswn_core
```
