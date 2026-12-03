# 开发入口与模块边界

[返回使用指南](README.md)

命令默认从仓库根目录执行。成员与依赖以根 [Cargo.toml](../../Cargo.toml) 为准；各工具的参数和发布说明见对应 crate README，这里不再重复列出。

## 代码放在哪里

| 职责 | 所属模块与说明 |
| --- | --- |
| 名字解析、模板、战斗与 CLI | [tswn_core](../../crates/tswn_core/README.md)：`namerena` 准备数据，`runtime` 执行战斗，`cli_api` 提供共用会话，`encoder` 编码实验状态 |
| 跨语言适配 | [C](../../crates/tswn_capi/README.md)、[Python](../../crates/tswn_py/README.md)、[WASM](../../crates/tswn_wasm/README.md)：消费 core 接口，不维护第二套战斗或编码算法 |
| 界面与共用评分后端 | [Openbox](../../crates/tswn_openbox/README.md)：GUI/CLI 在 `tswn_openbox`，评分、预设与资源在 `tswn_openbox_backend`，DS4 可直接复用后端 |
| DS4 批处理 | [tswn_ds4](../../crates/tswn_ds4/README.md)：流程、输入/历史文件、单人/配对模型与外部 ABCP5 适配 |
| 胜率训练数据 | [tswn_pwp](../../crates/tswn_pwp/README.md)：生成、校验、校准、manifest 与安全离线导出；张量字段映射仍只在 core encoder 内实现 |
| 排名服务 | [lane ranker](../../crates/tswn_lane_ranker/README.md)：SQLite 排名、校准与管理，数据库集成验证和普通单元测试分开 |
| 跨 crate 与冻结回归 | `tswn_test`：集成测试、JS exact trace 与压力 golden；基线维护说明见 [runtime_stress](../../crates/tswn_test/cases/runtime_stress/README.md) |
| 自动化与分析 | [scripts](../../scripts/README.md)：构建打包、差分、真实绑定验收、性能测量与只读数据 loader |

`tswn_name_ranker` 是独立的单号排名服务，自带校准资源与独立构建流程；它在 workspace 的 `exclude` 中，不参与主 workspace 构建与常规验收，源码与数据约定独立维护。

## 验证怎么选

日常修改先运行受影响 crate 的测试；影响 core 行为至少执行 `cargo test -p tswn_core`，跨模块整理再执行整个 workspace：

```powershell
cargo test --workspace
cargo +nightly fmt --check
git diff --check
```

Rust 格式化必须使用 nightly；非测试源文件接近 1000 行时按职责拆分。模块拆分保留入口和行为，不顺带改变协议、数值基线或随机调用顺序。

发布前的 release/no_debug 回归测试和性能标准见 [性能准则](../perf/guides/performance.md)：

```powershell
python scripts/check_runtime_release.py --corpus
```

前端纯模块和脚本行为测试不需要先构建 WASM 包：

```powershell
bun test ./crates/tswn_wasm/tests
node --test crates/tswn_wasm/tests/show-*.test.mjs
uv run --no-project --python 3.12 --with numpy python -m unittest discover -s scripts -p 'test_*.py'
```

真实 C/Python/WASM 调用、文档示例执行和页面 DOM 验证需先准备对应产物或依赖，见 [脚本索引](../../scripts/README.md#battlesession-验收)。Openbox 或 WASM 的可见界面如有改动，需附带截图或录屏；仅拆分测试文件不算界面改动。

## 测试与文档各管什么

- 编写测试应聚焦真实的输入输出、状态变化、边界条件、错误传播、资源释放与公共接口约定；不要仅凭文件大小或断言数量去机械删减已有的对比测试和 golden 用例。
- 目录结构、已移除的旧入口、默认配置和架构决策在文档中写明即可，不要用扫描源码字符串、正则匹配或写死常量清单的测试去卡住后续重构。
- 新增字段时要同步更新映射说明，并测试它的实际取值、存在性与引用关系；只把字段名塞进静态名单不算有效覆盖。
- 做结构重构时，不要靠重生成 `tswn_test/cases`、性能原始 JSON 或历史报告来“凑”通过。

## 产物与提交

构建产物、差分文件和临时诊断输出留在 `target/` 或对应的 `dist/` 下，不要混进源码提交。仓库里原有的本地输入、虚拟环境和个人配置不要随手删掉；测试新生成的临时配置请在确认来源和内容后再清理，切勿用 `git clean -fdx` 一把清空。

按文档、行为变更、内部重构等主题分块提交，提交信息用中文 Conventional Commit。推送规则见 [AGENTS.md](../../AGENTS.md#远程仓库与推送)：同一分支/tag 必须推到 `github` 和 `gitea` 两端。
