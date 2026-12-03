# Clever 同步上游 main（2026-12-03）
上游来源：shenjackyuanjie/tswn-core，main 提交 7b881eb2751b753bb8b0a970de56346c8b9424e3。
同步前 Clever main：6139257375d64c42fd7f2d75ee67190fe259b3da。

## 合入内容
- 普通对局的技能/状态 hook 绑定、空 hook 跳过、普攻与死亡链优化。
- 分身共享技能布局、构建等级与强化记录；召唤蓝图和双队开局名单复用。
- Boss 运行态按需分配，普通角色不分配空 Boss 状态。
- 对局边界的双队胜率、多队名次采样接口与整场后台采样 Worker。
- 新版可收起设置栏、实时统计面板、曲线与多队统计展示，以及 PGO 构建工具。

## Clever 兼容
保留混合 v3 模型、技能储备倍率和评分验证、Clever 专属 Boss（含 MD5大作战、故障AI、餐厅和磁场四 Boss）、其原图标、Squall 隐藏台词以及属性顶栏。实时统计采用上游后台采样，与 Clever 策略互斥。上游普通评分/名次模块和 Clever 评分模块分别维护，避免相互覆盖。

Boss 状态使用上游 BossRuntimeExt。Clever 既有字段访问通过兼容访问器落到同一份按需分配状态；探测可变状态时只读取已有 Option，只有确实写入专属状态才分配。磁场阶段初始化、速度和威力修正保留。

## 验证
- 工作区 cargo check --workspace。
- 核心库、WASM crate 和网页回归。
- 浏览器检查后台胜率、属性顶栏、Clever 开战和策略互斥，无控制台错误。
- 前端与 WASM 继续由 Pages 从同一 Clever main 提交构建。

同步前的未提交故障AI和解码文档改动独立暂存，合并提交后恢复；训练压缩包及 exports 不纳入合并提交。

## 架构整理与主线重构对齐

在保留上述合并与功能边界的基础上，`sync/kodu-refactor-20261203` 分支对代码目录结构与仓库文档索引进行了对齐整理：

- **模块目录化对齐**：将 `tswn_core` 的战斗主循环拆入 `runtime/combat/round/`（`mod.rs` 与 `search.rs`）、神经网络估值拆入 `runtime/nn_eval/`（`mod.rs` 与 `nn_weights.rs`），并将多文件 Boss 家族归入 `runtime/combat/boss/` 子目录（`magnetic/`、`remaining/`、`restaurant/`、`touhou/`），与上游 `main` 的模块组织方式保持一致。
- **Workspace 与扩展 crate 文档补全**：为新增成员 [`tswn_arena2`](../crates/tswn_arena2/README.md) 与 [`tswn_skill_capture`](../crates/tswn_skill_capture/README.md) 补充说明文档，同步更新根 `README.md`、`docs/README.md`、`docs/core-guide/project-map.md`、`docs/mechanics/README.md` 与 `crates/tswn_core/README.md`。
- **CLI 与 WASM 入口补齐**：在 `crates/tswn_core/src/bin/README.md` 补充 `clever-search`、`clever-score-compare`、`selfplay-dump` 三个二进制的使用说明；在 `crates/tswn_wasm/README.md` 与 `crates/tswn_wasm/examples/README.md` 同步 `arena2_*`、`clever_model_info`、`clever_policy_logits`、`ScoreTestSession` 扩展签名、手机端设置栏及 `show-arena2.js` / `show-boss-picker.js` / `show-clever-score-test.js` 等展示模块说明。
