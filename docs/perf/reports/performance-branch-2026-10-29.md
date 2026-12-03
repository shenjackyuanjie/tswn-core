# 无武器路径成本简报（2026-10-29）

## 同步与改动

该分支合入了 main `3eea3322`（包含 `25865902` 的属性修改器技能改写以及身份复活、分身逻辑），同时保留了此前非 PGO 的优化，未改动 main 分支与上游武器规则。

**这次调整确实降低了常驻内存占用并减少了无效扫描，但端到端是否能稳定提速尚未得到证实，也还做不到绝对零开销。**

分支保留了两项结构优化：
- Rinick 分身的大技能快照按需 `Box`，没有该装备就不分配快照；不再让所有普通角色内嵌整张技能表。
- 普通反击结算后，仅在玄月确有本批次待发反击时扫描对应技能。保留反击顺序、RNG 与寄存器清理行为。

| 64位本机构建的类型大小 | 新 main 合入后 | 冷数据候选 |
|---|---:|---:|
| PreparedPlayer | 1216 B | 1080 B |
| PlayerTemplate | 2144 B | 1280 B |
| EntityRecord | 3776 B | 2912 B |

这两项改动主要消除了已知的常驻空间浪费与无效扫描，但 S11 初始化查找、小型运行态字段和部分分支的开销依然存在。API 方面，两个公开字段 `rinick_clone_skills` 从 `Option<T>` 改成了 `Option<Box<T>>`，构造时需要套一层 `Box::new`；`PlayerRuntime` 的字段和序列化格式保持不变，也没有引入 `unsafe`。

## 实测与限制

测试环境为 Xeon Platinum 8573C、Rust 1.99.1，采用 release + fat LTO、默认 mimalloc 和 `no_debug`，不开启 PGO 或额外 RUSTFLAGS。每个版本使用独立的 target 目录并核对源码与二进制 SHA；测试进程串行绑定单核 CPU，预热不计入时间，相邻轮次交替顺序执行，并校对输出与统计结果一致。此前因共享 target 目录误复用编译产物的一组数据已剔除，不纳入版本对比。

在有效的历史版本对照中，早期的武器运行态扩展（`3c540d41 → 7f6a7b17`）未见稳定的全局降速；而最近两次身份移植（`e94a0f47 → 合入3eea`）在 16 个普通用例上测得吞吐中位下降 3.79%，不过同版本自己跑 A/A 对照也会出现约 2% 的波动，还不能直接当成固定的回退幅度。

下表 Runtime 使用 API 墙钟（含初始化/战斗，不含输入读取/JSON输出），namer-pf 使用完整 CLI 墙钟；CPU时间另行标注。

| 组合改动相对最新合并基线 | 吞吐中位变化 | 说明 |
|---|---:|---|
| 普通主集16例，5轮 | +1.31% | MAD 约 4.5 个百分点，难以确认是稳定收益 |
| 独立留出8例，3轮 | −17.67% | 存在下降现象，结果保留观察 |
| 同8例五方平衡分解，5轮 | +0.20% | 组合 CPU 约 +0.28%、MAD 约 7.6 个百分点，未稳定复现上面的下降 |
| namer-pf 12配置，5轮 | +2.19% | 各分项有涨有跌，并非全部加速 |

五方拆解对比同时跑了基线、仅 Box、仅 guard、两者组合以及一份**同源码的基线副本**；结果同源码副本自己的 CPU 时间都出现了 −4.17% 的中位假差异，说明这台机器上的测试精度不足以分辨几个百分点的微小提速。单看 Box 或 guard 时的 CPU 中位变化约 −1.33% 和 −4.90%，同样很难与机器噪声区分。因此这里拿得准的收益是实打实的内存与扫描开销减少，而不是端到端提速达标。

主测集包含 16 个普通无武器布局（覆盖 FFA 4/6/8/12/16 及团队模式），另留出 8 个新 roster 做独立验证，每个用例跑 13000 场；namer-pf 测试取 1/4/8 名与 pp/pd/qp/qd 共 12 个配置，每个配置跑 5000 次。此外还有 3 个 Generic 武器用例，但它们并不能代表全部特殊武器。这里的统计给的是中位数和 MAD，并非严格置信区间，出现下降的用例也如实保留。从 PC 采样来看，耗时大头仍在回合推进、目标选择、初始化和 hook 调度上，只是有效样本偏少，还无法给出精确的占比拆解。

## 验证与上游缺口

- 默认核心 703 项、no_debug 核心 698 项、CLI 91 项和 corpus 124 项全部通过，nightly 格式检查也已通过。27 个普通、留出和 Generic 输入的 normalized trace 与基线逐字节一致。
- 整个 workspace 跑完为 1023 通过、5 失败、7 ignored。5 项失败均集中在 DS4 的三组 golden 上，并在上游 `3eea3322` 上稳定复现；对比首个断言的字节数组，按 CRLF 归一化后是完全一致的，这里没有通过修改 golden 来绕过问题。注：上面几轮测试的用例存在重叠，总数不直接相加。
- S11、死亡笔记、玄月以及 Rinick 的公开输入在基线和候选版本上都因缺少 handler 而返回 `NotReady`，目前还没有覆盖这些特殊武器的完整端到端运行。此外，在 `3eea3322` 及合并版本的分步初始化路径里，Rinick 的复活属性与分身快照未复制、生命次数为空，这些上游固有问题暂未补齐，特殊武器的相关行为主要靠既有和新增单元测试覆盖。

## 复现入口

```bash
# 每个源码 worktree 必须有独立 target；先核对 git rev-parse HEAD 与 sha256sum。
CARGO_TARGET_DIR="/tmp/tswn-$REV" cargo build --locked --release -p tswn_core \
  --features no_debug --bin tswn-cli --example perf_runtime
python scripts/compare_perf_runtime.py --a "$BASELINE" --b "$CANDIDATE" \
  --input "$INPUTS" --runs 13000 --rounds 5 --out "$OUT"
cargo +nightly fmt --check
cargo test --locked -p tswn_core
cargo test --locked -p tswn_core --features no_debug
cargo test -p tswn_test --features runtime-corpus --test runtime
```

普通测试矩阵由 `scripts/generate_hook_perf_matrix.py` 的 plain 家族生成；留出集的随机盐为 `tswn-cold-weapon-heldout-20261029`，覆盖 FFA 4/8/16 及 4v4，每种取两个 roster。仓库里仅留档这份简报，不再提交逐轮明细表、环境日志或采样目录。早期在 `9aa6dbc3` / `befd56a7` 留下的性能记录仍可追溯，但不代表当前 main 的实际表现。

## 同日追加：合并剩余 Rinick 快照

在已发布 `43c31234` 上，把构建态/模板的复活属性与分身技能合成一个按需分配的冷载荷；普通角色不再内嵌 `Option<[u32; 8]>`。实测 PreparedPlayer **1080→1048 B**、PlayerTemplate **1280→1240 B**、EntityRecord **2912→2872 B**；PlayerRuntime 仍为360 B。`rinick_reraise_lives` 保留：单独装箱在64位仍占8 B，只会多一次分配；统一整理武器运行态冷载荷的工作不在这批改动范围内。

公开 Rust API：旧字段 `rinick_revive_attrs` / `rinick_clone_skills` 改经 `rinick: Option<Box<PreparedRinickData/RinickTemplateData>>` 的 `revive_attrs` / `clone_skills` 访问，内部两项仍独立可选，技能不再二次装箱。保留深克隆、自定义部分载荷语义、运行态 serde 形状；未顺带修复上文上游武器缺口。

同样在 Rust 1.99.1、release + no_debug、无 PGO 且独立 target（二进制 SHA 不同）的环境下，选取 8 个新普通布局（FFA 4/6/8/12/16、2v2/4v4/3v3v3）各跑 13000 场（1 轮预热 + 5 轮交替配对）：总吞吐中位变化 **+1.30%**（耗时 −1.28%，耗时 MAD 为 0.69 个百分点），其中 FFA **+1.19%**、团队 **−1.20%**，单个用例范围在 **−2.01%～+3.82%**。5 轮里只有 3 轮总体更快，但所有统计签名完全一致；这种幅度同样不能视为稳定提速，真正的确定收益仍是前面提到的内存减少。这组输入由 `generate_hook_perf_matrix.build_cases()` 以盐值 `tswn-rinick-cold-20261029` 生成（取 plain 家族每个布局的第一例），命令同上；前面的旧实验未重跑，保留原始数据。

追加改动后，默认核心 706 项、no_debug 核心 701 项、CLI 91 项、integration 4 项、corpus 124 项与 doctests 6 项均已通过，nightly 格式检查也通过了，并新增了覆盖部分载荷、导入和深克隆的回归测试。完整 workspace 为 1026 通过、5 失败、7 ignored，这 5 项 DS4 失败同样能在基线 `43c31234` 的独立 target 上复现，首个断言的左右字节数组逐项一致（未改 golden）。构建过程中最初因临时盘空间耗尽中断过一次，换到空间充足的目录后已全部重跑完成。
