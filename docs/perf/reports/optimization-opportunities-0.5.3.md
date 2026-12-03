# 0.5.3 性能优化评估与落地记录（tswn_core）

> 本文只覆盖 `crates/tswn_core` 的战斗/批量热路径。所有数字都是本机实测，
> 记录**负面结果**和一次**测量方法翻车**的过程，复测时避开同类问题。
> 适用状态：下文 PGO 命令和约 25% 的收益属于 0.5.3 当时的实现与机器。Openbox 资源迁移后，训练路径尚待适配；当前发布流程和同机复测要求见 [PGO 构建](../guides/performance.md#pgo-构建)；第 3 节的聚合命令对应 0.5.3 当时的训练路径。

## 1. 环境与方法

- OS：Windows 11，AMD Ryzen 7 5800X（8C/16T）
- rustc 1.98.0（LLVM 22.1.8），`--release --features no_debug`（fat LTO / codegen-units=1 / mimalloc）
- 测试方法：`tswn-cli bench win-rate -f <input> -n <N> -s`，**同一会话内交替顺序**跑各个二进制，取中位数
- 样本：
  - `aaa` vs `bbb`（简单 1v1）
  - `喘际瞬爆@昀澤` vs `蕾蒂·怀特洛可-65HEZHB264LFPFQ@Squall`（复杂 1v1）
  - `docs/perf/fixed_cases_30` 第 29 号 case 改写成两队格式（2v2）

### 1.1 本机采不了样，改用 PGO 计数

`samply` 底层是 xperf/ETW 内核采样，需要管理员权限；非提权账户下它能跑完，
但产出的 profile 是空的（`threads: []`），`wpr` 同样要提权。

替代方案：用 **PGO instrumentation** 拿函数级执行计数——
`-Cprofile-generate` 构建 → 跑训练输入 → `llvm-profdata show` 统计。
它给的是执行次数而不是时间，但「哪些代码被反复执行」这件事比采样更精确，
而且顺带把 PGO 本身的收益量出来了。

结构体体积用 `cargo +nightly rustc -p tswn_core --release --lib -- -Zprint-type-sizes`。

### 1.2 ⚠️ 噪声带：本机 ±1.5%，不同会话之间可差 3%

这是整个排查过程里最重要的教训。同一个二进制、同一条命令：

- 会话 A（`--perf`）：`5.266 / 5.303 / 5.398` s
- 会话 B（无 `--perf`，计算路径完全相同）：`5.103 / 5.141 / 5.226` s

**同一个二进制在两次会话之间差了约 3%。** 我最初用「先跑旧版三次，再跑新版三次」
的方式量到的 `-2.3% ~ -3.5%`，改成同会话交替 A/B 之后全部塌回 `±0.7%`。

结论：

- 单次比较必须**同会话交替顺序**跑，且至少 4~5 轮取中位数；
- 长期表格与「优化成功」的判定只收录 ≥ **1.5%** 的差异，更小的差异落在噪声带内；
- 只有 PGO 这种 20% 量级的收益才可以用粗糙的方式确认。

## 2. 全量 benchmark 结果

仓库的 benchmark 面不止 `bench win-rate` 一个入口，下面这张表是**全部跑过一遍**的结果。

三个构建，同会话交替顺序，3 轮取中位数，计的是整进程 wall clock（含启动与解析，
因此百分比会比纯 fight 略被稀释）：

- `base` = `d83a1d7`（改动之前）
- `head` = `a23f417`（0.5.3 运行时优化后，未开 PGO）
- `head+PGO` = 同一份源码 + `scripts/pgo_build.py`

| benchmark 入口 | 规模 | 是否在 PGO 训练集内 | base | head | head+PGO |
| --- | --- | --- | ---: | ---: | ---: |
| `bench win-rate` 单线程 `aaa/bbb` | 60 万场 | 否 | `3.353s` | `3.243s`（-3.3%） | `2.287s`（**-31.8%**） |
| `bench win-rate` 单线程 复杂 1v1 | 60 万场 | 否 | `5.059s` | `4.822s`（-4.7%） | `3.687s`（**-27.1%**） |
| `bench win-rate` 单线程 2v2 | 30 万场 | 否 | `6.139s` | `6.049s`（-1.5%） | `4.826s`（**-21.4%**） |
| `bench win-rate` 多线程 复杂 1v1 | 200 万场 | 否 | `2.123s` | `1.995s`（-6.0%） | `1.532s`（**-27.8%**） |
| `bench auto` 评分（普通 + !评分） | 3 万场 | **是** | `2.348s` | `2.278s`（-3.0%） | `2.032s`（-13.5%） |
| `bench batch-rate`（CQP） | 20 选手 × 41 靶 × 300 场 | 否 | `2.797s` | `2.724s`（-2.6%） | `2.230s`（**-20.3%**） |
| `fixed_cases_30` 全 30 case | 每 case 8000 场 | **是** | `6.970s` | `6.755s`（-3.1%） | `5.593s`（-19.8%） |
| `openbox_mem_probe` CQP（探针内部计时） | 20 选手 × 35 靶 × 3000 场 | 否 | `2.897s` | `2.752s`（-5.0%） | `2.262s`（**-21.9%**） |

要点：

- **每一条都变快了，没有任何一条回退。**
- PGO 收益在 `-13.5% ~ -31.8%` 之间。**训练集内的两条反而不是最高的**——
  score 只有 -13.5%，因为它的时间大头在每轮重建 roster 的 init 路径，
  不像纯战斗循环那样受益于分支布局优化。
- `head` vs `base`（纯运行时改动）是 `-1.5% ~ -6.0%`，方向一致但**单项都贴着噪声带**，
  测量分辨率不足以支撑单项归因；合起来可以认为是小幅正收益。
- openbox 的 PGO 用的是独立 profile（`--kind openbox`，训练负载是 CQP 探针），
  和 CLI 的 profile 不通用。

三个 CLI 构建在 13000 场上胜率完全一致（`48.99% (6369/13000)` / `52.41% (6813/13000)`）。

### 2.1 扩大训练集的实验：**没有量级收益**

按「把 benchmark 各种 case 都放进训练集」的思路做了对照实验：

- 默认训练集 = `fixed_cases_30` 30 个 case + `score.txt`；
- 扩展训练集 = 默认集 + 之前的非训练样本（`aaa/bbb`、复杂 1v1、2v2），
  外加两个全新留出样本（不训练）做泛化对照。

两个 PGO 二进制（默认集 vs 扩展集）交替 A/B，3 轮中位数：

| 样本 | 默认训练集 | 扩展训练集 | 变化 |
| --- | ---: | ---: | ---: |
| 留出 1v1（两个集都没训练） | 3.211s | 3.100s | -3.5% |
| 留出 2v2（两个集都没训练） | 3.016s | 3.001s | -0.5% |
| `aaa/bbb`（仅扩展集训练） | 2.353s | 2.316s | -1.6% |
| 复杂 1v1（仅扩展集训练） | 3.797s | 3.716s | -2.1% |
| fixed23（两个集都训练） | 3.088s | 3.118s | +1.0% |

结论：

- 新增训练样本对**新增样本自身**有约 -1.6%~-2.1% 的小幅收益，但留出样本
  -0.5%~-3.5%、已训练样本 ±1%，**全部在噪声带里**，方向也不完全一致；
- 训练样本量已经不是瓶颈：默认的 30 case + score 已经足够有代表性，
  **不建议为了这几个百分点去扩充并维护训练集**；
- 如果以后出现明显偏离现有 case 分布的新玩法（比如大量召唤/感染/多人局），
  再针对性地补那类输入即可，而不是把 benchmark 全量塞进去。

### 2.3 没有覆盖到的

- `bench group-win-rate`、`bench pair`、`namer-pf`：走的是和 `batch-rate` 相同的核心路径，
  没有单独测；
- `tswn_py` / `tswn_capi` / `tswn_wasm` 包装层：没有单独测，也**没有接 PGO**
  （wasm 目标下 PGO 不适用；py/capi 是 cdylib，要接需要单独写训练驱动）；
- `tswn_ladder` / 两个 ranker：没测，同样没接 PGO；
- `--perf` 模式本身仍然逐场计时，那条路径按设计就要付这份开销。

### 2.4 已落地的改动

| 提交 | 内容 | 实测 |
| --- | --- | --- |
| `perf(build)` | `scripts/pgo_build.py` PGO 流水线（cli / openbox 两种训练负载） | **-13.5% ~ -31.8%** |
| `perf(build)` | `build_all.py --pgo` 让发布包直接用 PGO 产物 | 同上 |
| `perf(core)` | 批量胜率/评分默认不再逐场计时（const 泛型 `TIMED` + `_timed` 入口） | 累计项，见上表 |
| `perf(core)` | `state_hook_plan` 不再按 key 反查注册顺序（去掉 O(n²)） | 累计项，属实现缺陷修复 |
| `perf(core)` | `StatePayloadKind` 位图做状态查询的快速否定 | 累计项 |
| `perf(core)` | 丢帧模式 `format!` 消息延迟构造 + 普通防御帧不走字符串比较 | ±1.5% 以内，工程清理 |

> **当前适用说明（`0.8.0` 补充标注）**：本文原始采样数据与基线数字采集于 `0.5.3`，保持原貌未作改写；但第 5 节的 6 项优化建议中，**5.1、5.3、5.4（主装箱部分）、5.6 已合入主线，5.2 大部分已通过 hook mask 与直接分发解决**（详见各小节标注）；第 3 节中的 `--kind openbox` 与 `build_all.py --pgo` 路径现已停用，当前 PGO 入口见 [性能准则](../guides/performance.md#pgo-构建)（含 `--kind win-rate`）。

## 3. PGO：目前唯一的量级收益

```powershell
python scripts/pgo_build.py                       # CLI 全流程
python scripts/pgo_build.py --kind openbox        # Openbox（训练负载走 CQP 探针）
python scripts/pgo_build.py --train-runs 8000     # 加大训练量
python scripts/pgo_build.py --skip-train          # 复用已有 profdata 只重建
python scripts/build_all.py --release --pgo       # 发布包直接用 PGO 产物
```

`--kind` 决定训练负载：`cli` 用 `bench auto` 跑固定 case，`openbox` 用
`openbox_mem_probe` 跑 CQP。两者产出的 profile **不通用**，各自存在
`target/pgo/<kind>/` 下。openbox 之所以能用探针训练，是因为 GUI 和探针链接
同一份 `tswn_core` 热路径，而探针是无界面、可脚本化的入口。

脚本要点：

1. 自动查找 `llvm-profdata`（PATH 或 `rustup component add llvm-tools-preview`），
   并**强制其 LLVM 大版本等于 rustc 的 LLVM 大版本**——版本不匹配会读出坏 profile，
   所以直接报错而不是继续；
2. 训练输入 = `docs/perf/fixed_cases_30` 全部 30 个 case（1v1 / 2v2 / ffa / 3v3v3）
   加 `docs/perf/pgo_training/score.txt`（score 路径），覆盖面比只训练 `aaa/bbb` 好得多；
3. 训练**强制单线程**：LLVM 的 IR 插桩计数器不是原子的，多线程训练会丢计数；
4. PGO 构建默认清掉 `RUSTC_WRAPPER`（插桩产物不该进编译缓存，且 wrapper 在
   `RUSTFLAGS` 变化时容易超时）。

泛化性验证：`aaa/bbb` 和复杂 1v1 都**不在训练集里**，收益仍有 -25% ~ -26.5%，
不是过拟合。用只训练 `aaa/bbb` 的旧 profile 时，非训练输入也有 -18% ~ -22%。

对照：`-Ctarget-cpu=x86-64-v3` 单独用是 ±0% / -1.5%，**不值得**牺牲可移植性。

PGO 能拿到 25% 这个事实本身说明：**当前热路径的瓶颈是代码布局、内联决策和分支
预测，而不是算法**。下面第 5 节剩下的候选大多是在「帮编译器做 PGO 已经在做的事」，
上了 PGO 之后它们的边际收益还会进一步缩水。

## 4. 热点数据（PGO 计数，40 万场合计）

`llvm-profdata show --topn` 的「最大内部基本块计数」。入口即热块的函数≈调用次数，
含循环的函数≈循环体执行次数。

| 函数 | 计数 | ≈每场 |
| --- | ---: | ---: |
| `RC4::new_with_key_schedule_prefix`（KSA 内层） | 98.8M | ~247（=1 次 KSA） |
| `CombatRuntime::scan_plain_action_skill_probabilities` | 37.1M | 93 |
| `StateStore::effective_speed` | 24.4M | 61 |
| `WorldArena::next_actor` / `StateStore::apply_ice_pre_step` | 24.3M | 61 |
| `PhaseScheduler::skill_hook_plan` | 21.1M | 53 |
| `PreparedBattleRoster::refill_seed_state` | 20.4M | 51 |
| `SkillLoadout::cached_hook_entries` | 19.5M | 49 |
| `PhaseScheduler::state_hook_plan` | 19.0M | 48 |
| `RC4::pick_skip_range` / `encrypt_bytes_no_change` | 16.3M / 13.6M | 41 / 34 |
| `CombatRuntime::lazy_boss_at_boost` | 11.6M | 29 |
| `RunUpdates::add` + `drop_glue::<RunUpdate>` | 8.9M + 8.9M | 22 + 22 |
| `SmallVec<[(..,DefendHookPlanEntry);8]>::try_reserve` | 8.7M | 22 |
| `drain_effects_into` | 6.9M | 17 |
| `has_alive_enemy_or_pending_spawn` | 5.8M | 15 |
| `plain_effective_team` | 5.1M | 13 |

关键类型体积：

| 类型 | 大小 | 说明 |
| --- | ---: | --- |
| `QueuedEffect` | 1264 B | 3 个 Spawn 变体内联 `PlayerTemplate`(1232B)；`Damage` 只要 20B |
| `PlayerTemplate` | 1232 B | `skills: SkillLoadout` 872B、`clone_build` 160B |
| `SkillLoadout` | 872 B | 6 个 80B 的顺序表合计 480B |
| `StateStore` | 1208 B | `SmallVec<[StateEntry; 8]>` 内联 1088B |
| `StateEntry` | 136 B | 由 `StatePayload`(104B) 决定 |
| `StatePayload` | 104 B | `SaitamaBoss` 104B、`CovidInfection` 81B；常见的 `Ice`/`Haste`/`LazyBoss` ≤16B |

## 5. 还没做、值得继续评估的

按「预期收益 ÷ 风险」排序。注意第 1.2 节：这些都在 1%~3% 量级，**必须交替 A/B 验证**，
否则量出来的全是噪声。

### 5.1 丢帧模式仍在构造并丢弃 `RunUpdate`（22 次/场）— *（已于 `0.8.0` 落地）*

> 现已采用 `RunUpdates::add_with` 与 `add_plain_defense_with`（`runtime/update.rs`），在无战报模式下跳过消息构造与字符串比较。

批量胜率走 `RunUpdates::new_no_capture()`，但 110 处调用点仍然是
`updates.add(RunUpdate::new(...))`：先把结构体造出来，再在 `add` 里丢掉。
其中 13 处（`attack.rs` 5、`infection.rs` 6、`effects.rs` 2）带 `format!`，
还有 `display_name.clone()`，在丢帧模式下是纯堆分配浪费。

试过只给 `add` 加 `#[inline]`：复杂样本 -1.6%、简单样本 +0.3%，也就是噪声。
原因是 `add` 在 no-capture 分支仍要读 `update.message` 做 `== "[0][防御]"` 比较，
LLVM 消不掉构造。

真正的做法是把消息构造闭包化：`RunUpdates::emit` 这个 API 已经存在但**当前 0 处调用**。
建议补一个 `add_with(caster, target, is_plain_defense, f: impl FnOnce() -> RunUpdate)`，
把 no-capture 需要的语义用显式参数传，并把 `"[0][防御]"` 字符串比较换成枚举标记。

### 5.2 hook plan 每个阶段都重建 — *（大部分已于 `0.8.0` 缓解）*

> 现已为 `SkillLoadout` 增加 `enabled_hook_mask` / `needs_hook_dispatch()` 并在注册期绑定内置处理器，空钩子直接跳过；`StateStore` 仍保留 `hook_mask` 检查。

`skill_hook_plan`(53/场) 与 `state_hook_plan`(48/场) 在每次行动的
PRE_ACTION / PRE_DAMAGE / POST_DAMAGE / POST_ACTION / POST_DEFEND 各重建一次 SmallVec。
`skill_hook_plan` 即使命中 `cached_hook_entries` 也要整表复制，只为过滤
`level_at(fixed_lane) != Some(0)`；可以在 `SkillLoadout` 里缓存「已过滤的 plan」，
用 `hook_generation` + levels 版本号失效。`state_hook_plan` 每次都排序，
可以让 `StateStore` 维持有序。

注意：hook 执行过程中会改写 loadout / 状态表，所以现在是先快照再执行，
改缓存要保证快照语义不变。

### 5.3 `drain_post_defend_hooks_into` 每次防御重建 528B 数组并排序 — *（已于 `0.8.0` 落地）*

> 现已在 `defense.rs` 加入无钩子早退与单条目快路径，跳过 528 B 数组构造与排序。

每次防御事件都新建
`SmallVec<[(SkillPriority, u8, usize, RegistrationOrder, DefendHookPlanEntry); 8]>`（528B），
extend 两次 + `sort_by_key` + `Vec::contains` 去重。绝大多数防御只有 0~1 个 skill hook
+ 0~1 个 state hook + 可选护盾，值得加一条 ≤2 条目的快路径。

### 5.4 `StateEntry` 136B / `StateStore` 1208B — *（`Box` 装箱已于 `0.8.0` 落地）*

> 现已将 `CovidInfection` 与 `SaitamaBoss` 装箱为 `Box<...>`；`Charm` / `Poison` 哨兵值压缩尚未实施。

`StatePayload` 被两个 boss 专用变体撑到 104B。把 `SaitamaBoss`、`CovidInfection` 装箱，
再把 `Charm` 的两个 `Option<usize>`(各 16B) 和 `Poison` 的 `Option<u32>`(各 8B) 换成
哨兵值，`StatePayload` 能压到 ~24B、`StateEntry` 到 ~48B、`StateStore` 到 ~500B，
每场的状态扫描和 `reset_battle_state_from` 拷贝量都会明显下降。

（0.5.3 已经用 `StatePayloadKind` 位图拿掉了「扫描本身」，装箱只影响命中后的遍历成本，
所以优先级降低了。）

### 5.5 190 处 `unwrap_or_else(|| panic!(...))` — *（尚未实施）*

非测试代码里有 190 处，每处都在调用点展开一段 `core::fmt` 格式化代码。
它们永不执行，但会撑大 LLVM 的内联代价估算、挤占 I-cache。建议收敛成
`#[cold] #[inline(never)]` 的统一 helper，或给 `EntityArena` 加
`expect_get(idx)`。这一项和 PGO 是同一类收益，做了 PGO 之后会缩水，
但对不方便上 PGO 的下游构建（wasm、ohos、C API）仍然有效。

### 5.6 init 路径（占总时间约 18%）— *（已于 `0.8.0` 落地）*

> 现已为双队批量胜率路径接入 4 路交错 RC4 KSA 与队名混入（`roster.rs`）。

每场一次 RC4 KSA（256 步）。`Rc4KeySchedulePrefix` 已经做了共享前缀跳过，
但 batch 的 key 形如 `seed:1000@!`，共享前缀很短，实际还是要跑 250 步左右。
`RC4::update_interleaved` 里已经有 2/3/4 路交错 KSA 的实现——如果批量路径愿意
一次准备 2~4 场的 seed 状态（胜率批量各场之间没有依赖），就能把这条串行依赖链
交错起来，这是 init 里唯一的量级机会。

## 6. 实测证伪的优化候选

**把 `QueuedEffect` 的 `Spawn`/`SpawnSilent`/`SpawnWithMessage` 改成 `Box<PlayerTemplate>`。**

理论上很诱人：`QueuedEffect` 从 1264B 降到 ~48B，`VecDeque` 的 stride 缩 26 倍，
`pop_front` 的 move 从 1264B 变 48B。完整改完实测：

| 样本 | 基线 | 装箱后 |
| --- | ---: | ---: |
| 简单 1v1 | `5.303s` | `5.415s`（+2.1%） |
| 复杂 1v1 | `8.086s` | `8.223s`（+1.7%） |
| 2v2 | `3.997s` | `4.005s`（±0） |

没有稳定收益，在常规测试场景下甚至更慢。效果队列每场只 drain 17 次、元素个数很少，
1264B×少量元素仍然待在 L1 里；换来的是多一次间接寻址和潜在分配。

> 补丁在 `target/exp1_boxed_spawn.patch`（`target` 不入库，需要时重做即可），
> 后续如果要在召唤密集场景重新评估可以参考。

**结论：代码里明显的算法和分配问题已经清理得差不多了，「结构体太大」「有额外拷贝」
都不构成充分理由，剩下的候选必须一条条交替 A/B 实测。**
