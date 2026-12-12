# tswn_core

名字竞技场的 Rust 核心引擎。当前版本为 [0.8.0](CHANGELOG.md#080---2026-11-26)。

熟悉 namerena 的读者可以从 [项目与 core 原理指南](../../docs/core-guide/README.md) 开始，
按角色构建、Runtime、战斗流程、hook 与交互层理解实现。Rust API 可通过
`cargo doc -p tswn_core --no-deps --open` 按类型查阅；全 workspace 文档与内部模块的
生成方式见 [Cargo doc 阅读入口](../../docs/core-guide/README.md#在本机看-api-文档)。

## 功能

在战斗输入中，`yukari@!`、`AL1S@!`、`rc@!`、`ReturnVoid@!` 分别召唤八云紫、天童爱丽丝、RC 和涵虚。`fox@!` 和 `ribbit@!` 各自展开为四名队员，指定单个成员也会补齐队伍。同组重复输入会合并。`fox_@!` 和 `ribbit_@!` 使用下游保留的原始难度。可以用下面的输入让两队交战。

```text
fox@!

ribbit@!
```

- **战斗模拟**：解析 namerena 输入格式，完整模拟回合制对战
- **胜率统计**：支持单线程/多线程批量胜率计算，含 JS profile seed 调度
- **CLI 工具**：`tswn-cli` 提供 bench、win-rate、fight 等子命令
- **DIY 转换**：`tswn-cli to-diy -r NAME` 默认输出 `+ol`，加 `--old` 输出 `+diy`，也支持 `-f/--file` 和 `-o/--out-file`
- **图标渲染**：玩家名称 → 像素头像（PNG / Base64 / RGBA），通常为 16×16，咦的徽章为 32×32。
- **结构化回放视图**：`replay_view` 提供跨 WASM / Python / C 等包装层复用的分行、分帧、延迟、文本片段、血条和死亡特效规则
- **DS4 流程**：通过 `tswn_ds4` crate 执行 DS4 评分、配对与实战筛选，流程版本和外部模型要求见 [tswn_ds4](../tswn_ds4/README.md)

## 快速开始

### CLI

```powershell
# 构建（线上/发布口径，必须带 no_debug,mimalloc_alloc）
cargo build -p tswn_core --bin tswn-cli --release --features "no_debug,mimalloc_alloc"

# 固定 8 线程计算胜率，每个阵容跑 100,000 局
./target/release/tswn-cli bench win-rate -f teams.txt -n 100000 --thread 8

# 单局对战（stdin 输入）
echo '<your raw input>' | ./target/release/tswn-cli fight

# fight 使用 BattleSession，诊断与 bench 使用主 Runtime
./target/release/tswn-cli fight -f input.txt
./target/release/tswn-cli runtime diff -f input.txt
./target/release/tswn-cli fight --jsonl -f input.txt
./target/release/tswn-cli runtime normalized-run -f input.txt --max-rounds 20000

# DIY/OL 导出
./target/release/tswn-cli to-diy -r "mario@team+fire"
./target/release/tswn-cli to-diy -r "mario@team+fire" --old
./target/release/tswn-cli to-diy -f names.txt -o diy.txt
./target/release/tswn-cli to-diy -f names.txt --minions -o diy.txt

# 批量胜率输出筛选与导出格式
./target/release/tswn-cli bench batch-rate -l targets.txt -p players.txt --min-screen 60
./target/release/tswn-cli bench batch-rate -l targets.txt -p players.txt -o out.txt --min-file 65
./target/release/tswn-cli bench batch-rate -l targets.txt -p players.txt -o out.jsonl --log
./target/release/tswn-cli bench batch-rate -l targets.txt -p players.txt -o names.txt --pure
./target/release/tswn-cli bench batch-rate -l targets.txt -p players.txt --wr-precision 5
./target/release/tswn-cli bench batch-rate -l weighted-targets.toml -p players.txt --target-factored

# namer-pf 五项评分；--metric 逐项配置阈值/输出文件，--precision 控制小数位数
./target/release/tswn-cli namer-pf -r "mario\nluigi" --precision 2
./target/release/tswn-cli namer-pf -f names.txt --metric sum --metric pp:8000
./target/release/tswn-cli namer-pf -f names.txt --metric pp:8000:pp.txt:7500 --no-screen
./target/release/tswn-cli namer-pf -f names.txt --skill-board score_now.toml --skill-board-out board.txt

# 二人组队友筛选；player-list 和 teammate-list 都是每行一个组合
./target/release/tswn-cli bench pair -l targets.txt -p players.txt --teammate-list teammates.txt --head 3
./target/release/tswn-cli bench pair -l targets.txt -p players.txt --teammate-list teammates.txt --head 5 -o pair.txt --min-file 250
./target/release/tswn-cli bench pair -l weighted-targets.toml -p players.txt --teammate-list teammates.txt --head 3 --target-factored
./target/release/tswn-cli bench pair -l targets.txt -p players.txt --teammate-list weighted-mates.toml --teammate-factored --head 4 --detail top
```

`tswn-cli` 读取文本文件或 stdin 时，默认整行跳过无法按 UTF-8 解码的内容，并在 stderr 报告跳过的行数。合法行保留原文和换行。

`teams.txt` 每行一队，队内默认用 `+` 分隔，例如第一行写 `mario+luigi`，第二行写
`peach+toad`。固定同一阵容和 `-n` 时，`--single-thread` 和 `--thread 8` 使用
同一批 seed，输出胜场数、计入统计的局数和胜率。对比不同构建的总耗时，使用同一份输入、
场数和固定线程数。需要拆分初始化和战斗耗时时，再用 `--perf` 单独采集。

针对普通 1v1、2v2 的固定八线程胜率计算，可在仓库根目录用 `python scripts/pgo_build.py --kind win-rate` 构建 CLI。脚本用 16 组独立阵容训练，再编译实际使用的可执行文件。[构建与运行命令](../../docs/perf/guides/performance.md#pgo-构建)

默认构建和 `no_debug` 共用[连续 tick 推进循环](../../docs/core-guide/battle-flow.md#普通角色的行动条)，`no_debug` 选敌时同步收集需要跳过的位置。分身和幻术遇到空效果队列时直接入场。行动和死亡阶段按需构造钩子计划，待结算效果仍在对应钩子处提交。固定 8 线程的测速与逐 seed 对照见[核心更新日志](CHANGELOG.md#胜率批处理与热路径优化)。

### 用 DIY/OL 装备陷阱与衰亡

`new_skills` 默认开启。在 `skills` 内填写技能名和熟练度，把下列内容保存为 `input.txt`，空行隔开双方。

```text
守卫@red+diy[86,86,86,86,86,86,86,300]{"skltrap":128}

术士@blue+ol:{"attrs":[86,86,86,86,86,86,86,300],"skills":{"sklwither":128}}
```

```powershell
cargo run -p tswn_core --bin tswn-cli -- fight -f input.txt
uv run scripts/serve_wasm.py
```

陷阱受伤后以强命回击，按结算伤害消耗耐久。衰亡给敌人施加可由治愈解除的标记。完整效果和蓄力规则见 [DIY/OL 普通玩家技能](../../docs/reference/diy-overlay.md#普通玩家技能)。

要关闭这两个技能，CLI 构建使用 `--no-default-features --features "png_render,mimalloc_alloc"`，本地网页使用 `uv run scripts/serve_wasm.py --no-default-features`。

### 单挑 Rinick

`Rinick属性修改器@!` 与 `Rinick+属性修改器` 使用相同的战斗身份。批量胜率命令默认用 `+` 拆分队内成员，可用下面的别名直接测试。若使用带武器的写法，则加 `--double-plus`。

```powershell
cargo run -p tswn_core --bin tswn-cli -- bench win-rate -s -n 1000 -r 'Stupefy #mlMUWL12@Shabby_fish\nRinick属性修改器@!'
```

该命令按原版胜率模式使用 `rq=6`，名字一方胜率为 4.6%。加 `--keep-rq` 使用 `rq=4`，结果为 4.5%。Openbox 的「不低估短号」对应 `--keep-rq`，与 10% 档的 1,000 场样本量独立。更多实测见 [Rinick 胜率模式](../../docs/reviews/2026-11-vite-boss-parity.md#rinick-胜率模式)。

### namer-pf 联合评分

`tswn-cli namer-pf -r "mario"` 默认按 `pp`、`pd`、`qp`、`qd`、`sum` 的顺序输出。满场时前四项各跑 10,000 局，`sum` 是四项之和，不另跑一批。只要普通评分和对应的复制组评分，可传 `--metric pp --metric pd`。CLI 只计算有屏幕或文件输出的指标及其依赖；输出 `sum` 或启用技能榜需要全部四项。

同一修饰符下的两种队形可自动复用数字陪测的构建原料，无需额外开关。各项仍独立对战；单项准备失败时，CLI 在 stderr 报错，该项按 0 计。诊断日志可能在两项间交错。排查单项时可用 `--metric pp -t 1`。详见[联合评分接口与回退条件](../../docs/reference/public-api.md#联合评分)和[满场性能报告](../../docs/perf/reports/namer-pf-2026-12-12.md)。

### 战报与批量入口

`fight --jsonl` 逐行输出 initial/frame/result 并立即 flush；评分和胜率使用明确的 `bench` 子命令。CLI 不再提供 `--runtime` 执行器选择器或 `runtime parity`。

旧 `raw`、顶层 `diff` 与 `fight --out-raw` 已移除；诊断使用 `runtime diff`。`namer-pf` 的评分项通过 `--metric` 指定，不再接受旧 `--mode` 参数。这些变更说明保留在文档中作为参考，未专门为其编写防回归测试来锁定命令面。

`to-diy --minions` 会额外导出 shadow / summon / zombie 模板。OL/DIY 的 `attrs` 都使用前七围 +36、HP 原样的编码；summon 的两个火球分别用 `sklfire1`、`sklfire2` 表示，自爆用 `sklexplode`，`skills` 保持普通 JSON object 形态，字段顺序就是行动顺序。0 熟练度技能会省略输出，解析时未带前缀的 `summon.skills` 只接受这三个 `skl` 槽位名。

OL 召唤物模板支持继续嵌套 `shadow` / `summon` / `zombie` 子模板，用于配置“召唤物的召唤物”。给使魔模板配置普通玩家技能时需要显式写 `normal:` 前缀，例如 `{"normal:sklsummon":255,"sklfire1":9}`；这样普通技能、使魔固定技能和幻影附体会保留在不同技能编号通道中，吞噬时也不会互相串槽。使魔召唤出的子使魔会按直接来源链路传导伤害；使魔分身仍沿用 root owner 命名/清理规则，但伤害分摊会直接传到主名字。

`bench pair` 会为每个选手组合与每个队友组合组成对局，分别计算 batch rate，并取最高的 `--head <N>` 个 batch rate 求和作为最终分数。选手每行默认按 `+` 分隔，使用 `--player-list-double-plus` 时改按 `++`；队友每行默认按 `++` 分隔，使用 `--teammate-list-single-plus` 时改按 `+`。选中带权靶子时加 `--target-factored`，即可按 TOML 中的 `factor` 计算加权平均。`--teammate-factored` 则把 teammate-list 按同格式带权 TOML 解析：每个队友组合先按靶子权重得到平均胜率，再乘该队友组的 `factor`，然后按 `--head` 取高分求和，队友权重会影响排名与最终分数。`--detail none|every|top` 控制 cqp 详情：`every` 按 `--detail-min` 过滤队友组合，`top` 只输出最终取分的组合。选手与队友都会先按“逐个成员单独构建”冻结成 `+ol` 再组队，同公会（`@队名` 相同）成员之间的组队加成不计入 cqp；已经带 `+diy` / `+ol` 的输入原样保留，输出里的队友标签仍是原始输入行。

`namer-pf` 默认输出 `名字组合 指标:分数` 五行屏幕文本（pp/pd/qp/qd/sum）。`--metric NAME[:MIN_SCREEN[:FILE[:MIN_FILE]]]` 可重复传入，逐项配置屏幕阈值与输出文件，指标固定按 pp/pd/qp/qd/sum 顺序输出；`--no-screen` 只写文件。`--skill-board FILE` 开启技能榜：FILE 是阈值 TOML（`[sklfire]` 等小节写 pp/qp/qd/all，`[lessskl]` 写白板号阈值），按名字最高熟练度技能筛选输出 `技能名指标 分数 名字`。`bench batch-rate` 的 `--show-matchups` 输出逐个靶子的块状胜率明细，`--sort` 让输出文件按分数降序重排，`--clean-label` 剥掉标签里的 `+ol:` / `+diy[` 后缀（默认保持原有行为，显式开启才生效）。

### 作为库使用

```toml
[dependencies]
tswn_core = { path = "crates/tswn_core" }
```

```rust
use tswn_core::Runner;

let raw_input = "alpha\n\nbeta".to_owned();
let mut runner = Runner::new_from_namerena_raw(raw_input).unwrap();
let summary = runner.run_to_completion(20_000);
```

`cli_api::BattleOptions.team_upgrades` 默认开启同组同 clan 初始角色强化；显式关闭仅
跳过该强化，仍维持组内排序、名字系数与单位派生规则。`PreparedRoster::build` 保持
原有默认，`build_with_team_upgrades` 可显式选择；外部战斗脚本重放应沿用同一选项。

根级 `Runner` / `PreparedRunner` 是主 Runtime 的稳定入口。0.5.0 已删除旧
`engine` / `player` 对象模型及其兼容别名；名字解析、属性与 overlay 数据位于
`namerena`，运行期实体、调度和更新类型位于 `runtime`。

`tswn_core::replay_view` 暴露公共的 replay view 构建结构：一个 frame 包含多行 `ReplayRow`，
一行包含多个 `ReplayClip`。clip 只承载播放与布局信息：展示前 `delay`、结构化文本 `parts`、`[]`
高亮文字颜色码 `color`、语义分类 `tone`、关联玩家 id、侧栏状态快照和胜利片段标记。
文本、玩家、数值、HP 条、死亡特效与 emoji 占位字段都下沉到 `ReplayTextPart`。包装层只需要把
自己的玩家快照类型实现 `ReplayState`，即可复用同一套回放推演规则。
同一句包含多个玩家时，每个玩家 part 独立携带 HP 前后值；生命之轮互换会强制双方都展示血条，即使某一方或双方 HP 没有变化。
复活提示会先将目标的回放状态重置为 `0`，因此“复活”句为 `0 -> 0`，紧随其后的回复句才产生
`0 -> x` 的血条变化，即使运行时帧快照仍携带此前动作的 HP。“`[2]变成了[1]`”等实体转化句会将
旧对象和新对象都输出为 `player` part，调用方可对旧对象继续应用普通名字、头像和编号显示。

当前 delay 规则按优先级依次为：frame 首句 `900ms`，雷击/地裂行首句 `150ms`，展示血条的句子
`600ms`，其他句子 `500ms`。血条只在帧前后 HP 不同且该玩家 part 没有死亡特效时展示；死亡特效只在“被击倒”或“消失”等死亡句且该句后 HP 为 `0`
时渲染，所有带死亡特效的句子都不展示血条；附体、自爆、owner 死亡牵连等机制死亡会在死亡句同步为 `0`。分身展示序号由 Runtime minion handler 提供：本体为 `0`，
后续同名分身为 `1`、`2`……，供上层在名字内展示；唯一对象编号仍使用玩家 id。
默认 `[]` 高亮文字颜色为 `0077BB`；解除、识破、中止、打消等状态离开消息使用 `bb7700`。普通文本不使用该颜色码。

## 内部结构

- `namerena/`：名字解析、属性和技能模板构建；`runtime/`：实体、状态、调度和战斗执行。
- `runtime/entity/state/mod.rs` 定义载荷与状态条目；`state/store.rs` 管理状态存储、运行期注册序和查询缓存。
- `cli_api/battle/`：共享会话、DTO、回放与实验状态接口；CLI 和绑定从这里消费战斗结果。
- `encoder/encode/mod.rs` 保留 FeatureEncoder 公共入口和批写入编排；`encode/` 按字段登记、引用重映射、校验及张量族写入拆分。公共类型和张量布局不因内部拆分改变。
- `encoder/encode/tests/mod.rs` 共享测试夹具，`tests/` 按张量输出、非法状态、批缓冲和联合映射组织行为回归。

## 构建配置

| feature      | 默认 | 说明                            |
| ------------ | ---- | ------------------------------- |
| `png_render` | ✅   | PNG 图标渲染支持                |
| `mimalloc_alloc` | ✅ | 使用 mimalloc 分配器；嵌入动态库时不得跨边界转移分配所有权 |
| `no_debug`   | ❌   | 关闭调试输出，用于 release 分发 |
| `aux_bins`   | ❌   | 启用 `track_test` 辅助二进制     |
| `battle-test-support` | ❌ | 供绑定测试注入 Runtime 校验故障 |
| `cards`      | ❌   | 卡牌能力卡子系统（减耗、独立乘区、幻术等级上限）；关闭时相关代码不参与编译 |
| `hide_berserk_compat` | ❌ | Rinick 语义补丁：隐匿 pre-action 不再取消狂暴强制行动；关闭时沿用上游默认行为 |
| `curse_caster_charge` | ❌ | Rinick 语义补丁：诅咒的蓄力加成按施法者判定；关闭时沿用上游「按目标判定」的规则 |

## 测试与辅助工具

```powershell
cargo test -p tswn_core
python scripts/check_runtime_release.py --corpus
```

第二条命令运行 release/no_debug 主 Runtime、release CLI 与完整冻结 corpus；旧 API 的迁移说明见 [迁移指南](../../docs/guides/runtime-0.5-migration.md)。

除 `tswn-cli` 外，crate 内还保留两个测试追踪入口：`track`（默认可用，提供 `track test` 转发）和 `track_test`（需启用 `aux_bins`，维护测试失败集 checkpoint）：

```powershell
cargo build -p tswn_core --features aux_bins --bin track --bin track_test
./target/debug/track test --help
```

## 版本

当前版本见 [CHANGELOG.md](./CHANGELOG.md)。
