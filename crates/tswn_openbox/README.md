# tswn_openbox

当前版本为 [`0.5.6`](CHANGELOG.md#056---2026-12-08)。

`tswn_openbox` 是一个带 GUI 的本地交互面板，把常用 `tswn-cli` 工作流做成点击即用的界面。目标是能跑、无使用门槛、界面简洁。

同时提供 `openbox-cli` 无头命令行：与 GUI 共用同一套后端与配置，保留稳定的文本及文件输出，用于把面板工作流脚本化。

当前支持：

- `to-diy`
- `namer-pf`
- `cqd/cqp`，对应原 `bench batch-rate`
- `pair`
- `base`：单个原始名字的 128 字节 roll、属性与技能槽
- `DS4`：工作目录中的评分、增量配对与实战筛选

## 构建配置

部署/线上产物统一用 `--release` 且启用 `no_debug,mimalloc_alloc`；`debug` 和
`release-fast` 只用于本地开发与测试。

- GUI：`cargo build --release -p tswn_openbox --bin tswn_openbox --features "no_debug,mimalloc_alloc"`
- CLI：`cargo build --release -p tswn_openbox --no-default-features --features "no_debug,mimalloc_alloc,new_skills" --bin openbox-cli`

## 运行

在 workspace 根目录运行：

```powershell
cargo run --release -p tswn_openbox --bin tswn_openbox --features "no_debug,mimalloc_alloc"
```

推荐的 release 构建命令：

```powershell
cargo build -p tswn_openbox --bin tswn_openbox --release --features "no_debug,mimalloc_alloc"
```

构建完成后可直接双击：

```text
target\release\tswn_openbox.exe
```

Windows GUI 构建启用 `windows_subsystem = "windows"`，双击启动时不会额外挂出控制台窗口。

上述构建命令生成的 exe 未经 Authenticode 签名。打开下载的副本时，SmartScreen 可能显示「Windows 已保护你的电脑」，提示该文件尚未建立应用信誉。下载来源、文件哈希和签名都会影响信誉检查。 [微软的 SmartScreen 说明](https://learn.microsoft.com/windows/apps/package-and-deploy/smartscreen-reputation)

## openbox-cli（无头 CLI）

```powershell
cargo run --release -p tswn_openbox --no-default-features --features "no_debug,mimalloc_alloc,new_skills" --bin openbox-cli -- --help
```

默认 feature 包含 `gui`；上述无头命令关闭默认 feature，只保留 allocator 与
`no_debug`，从而无需编译 GUI 与 DS4 页面依赖。

`openbox-cli` 复用 GUI 的后端与预设（`tswn_openbox_backend` crate），
因此与面板共用解析、执行、文件输出格式、输出排序、标签清洗，
以及同样的配置约定——靶子/队友预设读 `./setting/settings.toml`（缺失时
自动释放内嵌默认资源），技能榜阈值默认读 `./setting/score_now.toml`。
数据行走 stdout，进度与状态走 stderr，方便管道与重定向。

`to-diy`、`namer-pf`、`cqd`（别名 `cqp`）、`pair` 和 `base` 对应 GUI 工具页。CLI 另有 [名字筛选 `filter`](#名字筛选)，DS4 使用独立的 `tswn_ds4` 命令。

```powershell
# to-diy：-r 单号默认追加详情日志；--no-details 关闭；-f 批量不输出详情；--old / --minions 同 GUI
openbox-cli to-diy -r "mario@team+fire"
openbox-cli to-diy -r "mario@team+fire" --no-details
openbox-cli to-diy -f names.txt --minions -o diy.txt

# namer-pf：默认五项上屏；--metric 逐项阈值/文件；--skill-board 技能榜
openbox-cli namer-pf -f names.txt --metric sum --metric pp:8000
openbox-cli namer-pf -f names.txt --metric pp:8000:pp.txt:7500 --no-screen
openbox-cli namer-pf -f names.txt --skill-board --skill-board-out board.txt
openbox-cli namer-pf -f names.txt --skill-board custom-thresholds.toml

# cqd/cqp：靶子用预设（--target-preset ID）或手动文件；默认输出每组胜率明细
openbox-cli cqd --target-preset 2 -p players.txt -n 10000
openbox-cli cqp -l targets.txt -p players.txt --no-show-matchups --min-screen 60.5

# pair：默认 id=2 靶子预设 + 第一个队友预设（head/factor 一并生效）
openbox-cli pair -p players.txt --teammate-preset 刺评 --head 4
openbox-cli pair -l targets.txt -p players.txt --teammates mates.toml --detail top

# base：单个原始名字的 128 字节 roll 与技能槽（不支持 +diy / +ol / 武器）
openbox-cli base -r "mario@team"

# filter：逐行筛选，同时设定火球熟练度和防御下限
openbox-cli filter -f names.txt -o result.txt --skill-sklfire 60 --addr-def 90
```

与 GUI 的刻意差异（均为 CLI 合理性考虑）：高亮颜色降级为普通行；
未实现“停止”按钮（Ctrl+C 直接终止进程）。预设系统、带权靶子/队友、
技能榜、mirror 50%、重名跳过、输出排序等行为与 GUI 完全一致。

## 界面

左侧是设置区，右侧展示实时日志与结构化结果。常用设置直接展示，低频设置放在“更多设置”弹窗中。顶部主题按钮支持浅色、深色和跟随系统；“关于”弹窗会显示 Openbox 与 Core 的当前版本，并提供 GitHub 项目链接。

设置旁的圆形 `i` 是上下文帮助：鼠标悬浮会显示简要说明，点击后会把说明固定在独立小窗口中，方便对照设置。

普通设置包括：

- 精确度：`1%` / `10%` / `100%`，分别对应 `100` / `1000` / `10000` 场。
- `cqd/cqp` 的“每组胜率”。
- `pair` 的“每组 cqp”和“有效 cqp”。
- 输出文件、输出格式、日志阈值和文件阈值。
- `base` 只有一个名字输入框，右侧日志直接给出原始数据，这一页没有“更多设置”。

更多设置包括：

- 场数和精确度二选一。
- 线程数；默认“系统线程 * 1.5”，显示上等价线程 `0`。
- “不低估短号”，对应 `--keep-rq`。
- `JSONL (--log)`、输出小数位、手动靶子、手动队友等高级选项。
- “高亮超强名字”，用于把超过阈值的屏幕输出行标红。

运行时进度条会显示进度、速度和预计剩余时间。正在运行的任务可以点击“停止”取消。

## 实时日志与结果视图

右侧提供三种可随时切换的展示方式，选项顺序保持“纯文本、卡片、表格”。
`to-diy` 与 `pair` 默认卡片，便于查看属性、技能或队友明细；`namer-pf` 与 `cqd/cqp` 默认表格，便于比较评分与胜率；
只有固定格式文本的 `base` 与 `DS4` 默认纯文本。
各页独立保存视图选择，关闭再打开应用也会恢复。

- **纯文本**：沿用 `9473188ca61068a605ecd64075aebf196052c264` 的结果格式：DIY 导出行和「原始信息」详情块，评分的 `名字 指标:分数`，胜率/配队的 `分数 名字` 和缩进明细；不再逐项插入「预览」「完成」前缀。不同输入组之间另加一行 `=========` 分隔，第一组之前不加。完整结果块完成后追加，组内空行和复制内容保留。
- **卡片**：每个输入组一张卡片，点击标题展开明细；默认左对齐，可在「排版设置」切换左、中、右对齐。DIY 详情按成员分组，八项属性合并为两行，技能每行最多四项，不再逐项重复名字；组队造成的加成只把 `(+N)` / `(-N)` 那一项标红，同一行的其它属性保持正文色。长导出行截断为单行，悬停查看完整内容，不撑坏虚拟列表行高。标题右侧是「复制名字」按钮，只复制这个名字；未完成的组那里显示状态文字。每张展开卡片的右下角都有「复制全部」，只复制这张卡片自己的标题与明细。
- **表格**：展示名字、复制名字与评分列，点击名字查看明细。第二列平时是「复制」按钮，点了把该行名字写进剪贴板；只有还在计算或已停止的行才显示“预览”“已停止 · 结果不完整”这类状态文字。DIY 不显示无意义的空分数列；少量结果时详情紧接表格，避免半屏空白。`namer-pf` 分别展示五项指标；可在「排版设置」逐列调整宽度和左/中/右对齐，也可拖动表头右边界调整列宽；表格高度可拖动表格与明细之间的分隔条调整，默认按可用高度的 55% 自动分配，拖动后按页保存，「排版设置」里可改回自动。表格下方的明细区紧贴分隔条并占满剩余高度，表格调小后会随之变高；分隔条左侧按「名字 分数」标出当前选中行。表头与数据共享横向滚动，避免错列；高分高亮时名字与分数一起标色。
- 卡片与表格里的文字都可以框选复制（名字、分数、明细都行），行选中与文字选择互不冲突；文字使用和纯文本日志相同的等宽字体、字号与行距，三种视图逐行对齐。

界面偏好自动保存到 eframe 的用户应用存储，正常退出时保存，运行期间每 5 秒自动保存一次。
保存范围为主题、当前工具、各工具视图模式、跟随开关、卡片对齐、表格列宽与对齐、表格高度，以及窗口位置/尺寸、输入面板宽度等 egui 布局状态。
不保存输入内容、计算参数、日志或运行状态；清空日志、重新运行都不会重置排版。「恢复默认排版」只重置当前视图的排版。

视图选项旁的“说明”可固定查看预览、并发顺序、筛选与日志复制规则。
行的状态只在未完成时显示：蓝色“预览”、琥珀色“未完成”；完成的组直接显示「复制名字」按钮。
红色表示高亮结果或明确标注的错误，技能榜使用蓝色。
深浅主题分别调整颜色对比度，始终保留状态文字；工具输入、阈值及操作按钮也提供简短说明和悬停提示。

卡片和表格中，`to-diy` 每行完成即显示导出及已启用的属性／技能详情；`namer-pf` 每项指标完成即显示；
`cqd/cqp` 每个靶子的完整胜率计算结束即显示；`pair` 每个队友组合的所有靶子结束后即显示 cqp。
这些更新不等待整批或整个计算窗口结束，但不会逐场战斗刷新。

“每组胜率”和“每组 cqp”的开关及明细阈值仍生效。“有效 cqp”在运行中展示**当前 Top**，
全部队友算完后才确定最终排名和总分。同分按原队友输入顺序排列；加权计算不受线程完成顺序影响。

设置日志阈值时先在卡片／表格预览明细，总分完成后移除未达标名字；纯文本只追加通过筛选的完整结果块。
文件仍严格按文件阈值输出。停止时结构化视图保留已完成明细，未完成组标为
“已停止 · 结果不完整”，不会把部分靶子或部分队友的得分显示为最终分数。

常态约每 100ms 获取一批更新，繁忙时分帧处理，以计算吞吐为优先。三种视图共享结果，
只绘制可见行；纯文本保留最近约 4MiB，结构化结果及后台待消费队列分别限制为 8MiB。
达到上限时裁剪较早内容并显示提示；输出文件不受展示裁剪影响。
“复制日志”复制当前保留的文本流水；卡片与表格里的“复制全部”复制的是当前选中项：表格里是选中行，卡片里是当前卡片（每张展开卡片的右下角也有同样的按钮），内容是该项的标题与明细，不再等同于日志；标题右侧与表格第二列的「复制名字」只复制名字本身；“清空日志”同时清空三种视图。
“跟随最新”控制自动滚动：勾选后立即跳到最新；向上滚动查看历史时会关闭跟随，重新滑到最底部会自动恢复勾选。表格与卡片的列表也会在滑到底部时恢复跟随。

GUI 的纯文本结果格式与 CLI 保持一致；并发任务可能交错到达，显示顺序未必与 CLI 完全一致。
结构化实时预览与文本结果互不混排，输出文件保持原有约定。

### 界面截图校验（可选 feature）

`ui_capture` 默认关闭，不进入普通 GUI 构建。需要复现截图时显式启用：

```powershell
cargo run -p tswn_openbox --bin tswn_openbox --features ui_capture -- --capture-dir target/openbox-captures
```

该命令打开校验窗口，使用内置 pair 输入运行真实任务，自动切换视图、请求停止并退出，
向指定目录写入 `cards.png`、`table.png`、`text.png`、`stopped.png`。

追加 `--capture-diy` 使用 DIY 组合样例校验三种视图及旧版纯文本详情格式。
追加 `--capture-base` 使用 base 参考样例生成 `base.png`，校验新页面的输入区与纯文本输出。
追加 `--capture-light` 可使用浅色主题检查同样的四种状态；默认使用深色主题。
追加 `--capture-align center` 或 `--capture-align right` 可检查非纯文本视图的中／右对齐。DIY 样例关闭自动跟随，从第一个组合块开始显示，便于核对标题及原始信息格式。
截图来自 egui 渲染回传，只包含应用自身画面，不截取桌面或操作其他窗口。
需要本机可用的图形环境；启用 feature 后不传 `--capture-dir` 仍正常启动 GUI。

界面示例：[卡片](../../docs/images/openbox-live/cards.png)、[表格](../../docs/images/openbox-live/table.png)、
[纯文本](../../docs/images/openbox-live/text.png)、[停止状态](../../docs/images/openbox-live/stopped.png)。

## 输入

文本输入支持两种方式：

- 直接在面板中输入。
- 勾选“从文件中读取”后选择文件。

普通文本预览最多显示文件前 16 KiB 内的 10 条完整行。CSV 预览会读取并解析完整文件，展示前 10 行提取结果。运行任务时会重新读取完整文件。多行框支持横向滚动。

Openbox 和 `openbox-cli` 读取文本时会去掉文件开头的 UTF-8 BOM，整行跳过包含无效 UTF-8 的内容。其余行保留原文和换行。界面在文件输入处显示本次预览或读取跳过的行数，`openbox-cli` 将文件路径和跳过的行数写到 stderr。靶子和队友预设也使用相同的读取规则。

选好文件后可打开「高级选项」按 CSV 提取一列：`.csv` 扩展名（不区分大小写）会自动启用，其他文件默认关闭，也可手动切换。点表格列头/单元格或填写「取第几列」选列；「从第 N 行开始」按非空行计数，常见表头填 `2`；「包含第一行/第二行」相对于起始行每两行分组，可只取交替的数据行。关闭 CSV 时仍按整行输入。

CSV 先跳过无效 UTF-8 行，再按剩余的非空行计算起始行与交替行筛选。解析支持单行双引号字段和 `""` 转义。空值及缺少所选列的行会被跳过，非空文件筛选后没有可用内容时提示错误。提取结果按每行一组名字交给后端。

## 输出

`cqd/cqp` 和 `pair` 需要先选择输出文件。输出格式与 CLI 选项对应：

- `分数 名字`：默认格式。
- `JSONL (--log)`：对应 `--log`，在更多设置中展示。
- `名字 (--pure)`：对应 `--pure`。

阈值对应关系：

- `日志阈值` 对应 `--min-screen`，控制右侧日志显示。
- `文件阈值` 对应 `--min-file`，控制写入输出文件的结果。

## 功能说明

### to-diy

支持普通导出（默认 `+ol`）、旧 `+diy` 导出（`--old`）和“召唤物diy”（`--minions`，
与 `--old` 互斥）。

每行输入一个名字或一组名字，输入时可用 `+` 连接同队成员。导出结果使用 `++` 分隔同队成员，可直接粘贴到 Pair 的「DIY选手」输入框。
`单名详情`（更多设置里的复选框，CLI 是 `--no-details` 反向开关）只影响**日志**，
不会写进输出文件，也不会改变导出行本身；它出现与不出现的规则是：

| 场景 | 日志 | 输出文件 |
| --- | --- | --- |
| 勾选详情，未选输出文件 | 导出行 + 该行各成员的详情块 | — |
| 未勾选详情 | 只有导出行 | 同左 |
| 选择了输出文件 | 只有导出行 | 只有导出行 |
| `openbox-cli -f` 批量读文件 | 只有导出行 | 只有导出行 |

勾选详情时，每一行的结果是「导出行 + 该行每个成员的详情块」，
行与行之间、成员块与成员块之间都空一行（空行只属于日志，导出行本身不变）：

```text
1@team+ol:{"attrs":[78,78,58,64,72,60,77,245],"skills":{...},"name_factor_enabled":true}++2@team+ol:{"attrs":[81,83,59,70,71,61,61,271],"skills":{...},"name_factor_enabled":true}

=== 原始信息 ===
1@team
HP 245(+2) 攻 78 防 78 速 58 敏 64 魔 72 抗 60 智 77 八围 568.7 嘲讽281
  守护 19
  加速 14
  诅咒 29
  分身 4
  聚气 2
  反弹 1
  护符 4

=== 原始信息 ===
2@team
HP 271 攻 81 防 83 速 59 敏 70 魔 71 抗 61 智 61 八围 576.3 嘲讽265
  地裂 12
  ...

test+ol:{"attrs":[71,80,59,70,75,56,67,259],"skills":{...},"name_factor_enabled":true}

=== 原始信息 ===
test
HP 259 攻 71 防 80 速 59 敏 70 魔 75 抗 56 智 67 八围 564.3 嘲讽275
  聚气 21
  治愈 4
  魅惑 25
  苏生 1
  血祭 12
  蓄力 1
  铁壁 12
```

- 名字行写该成员的 `名字@队伍`（无队伍时只有名字），与导出行一致。
- **`(+N)` / `(-N)` 标出“组队后与原值的差额”**：详情块按**整行整队**构建（所以拿到的
  属性和技能与导出行完全一致），每个成员再用**单独构建**（去掉队友、保留自己的
  overlay / 武器等后缀）的结果做差，只在该项真的变化时标出。**属性和技能行都会标**：
  - 属性：同队的 `1@team` 单独构队 HP 是 243、同队后 245，于是显示 `HP 245(+2)`；
    `2@team` 没有变化，所以只显示 `271`。
  - 技能：`光 jKLA6V5mirfs@Afterglow` 的护符单独构队是 84、同队后 98，于是显示
    `护符 98(+14)`；没有变化的技能只显示熟练度。
- 八围为 `七围之和 + HP / 3`，四舍五入到一位小数；`1@team` 是 `487 + 81.7 = 568.7`。
- 嘲讽为 `防*2 + 抗*2 - 攻*2 - 魔*2 - 速*2 - 敏 - 智` 的绝对值（公式本身给出负数，
  面板按数值大小显示）；`1@team` 是 `-281`。
- 技能按行动顺序列出 `中文名 熟练度`（与技能榜同一张名字表），跳过 0 熟练度技能；
  `"2*6"` 这类 boost 只体现在熟练度数值里，不会打印成字符串。
- 属性前七围与导出行一样是 DIY/OL 的 +36 编码，HP 原样，所以数值与导出行一致。

### base

`openbox-cli base -r "mario@team"` 输出单个原始名字的 128 字节 roll、HP 区间、
七围的「值 / 值 (原始三元组)」以及按行动顺序排列的 16 个技能槽，与社区 base 工具
一致。只接受单个原始名字，不支持 `+diy` / `+ol` / 武器后缀。

GUI 里是独立的 `base` 页：填入一个名字后点运行，同样的文本直接写进右侧日志
（默认纯文本视图）。两侧共用同一个渲染入口 `tswn_openbox_backend::backend::run_base`，
输出逐字节一致；名字为空、包含多行或带 `+diy` / `+ol` / 武器后缀时，
CLI 打到 stderr、GUI 打到日志的提示也相同。

```text
HP: 327 / 349
(53,50,22,31,30,58,48,44,55,11)
攻: 85 / 86 (49,16,50)
...
#07 铁壁: 88 / 90 (57,55,54,60)
    ↑末尾主动
#15 空技能
```

`↑末尾主动` 标在最后一个主动技能下一行；槽位 14/15 的末尾座位加成会另起一行
`↑末尾座位加成: aa bb`。

### namer-pf

支持 `pp`、`pd`、`qp`、`qd`、`sum` 五项输出。每项可以分别配置：

- 是否输出到屏幕。
- 屏幕阈值。
- 是否输出到文件。
- 文件阈值。
- 高亮超强名字阈值。

GUI 中若五项评分的屏幕/文件输出和技能榜输出全部未选，会把五项评分全部输出到屏幕，阈值按不限处理；启用任一输出后仍按各项设置执行。此回退不改变 CLI 或后端接口。

“不低估短号”默认关闭，对应 `--keep-rq`。“保留小数点后 X 位”在更多设置中配置，默认值为 `0`，对应 CLI `namer-pf --precision`。开启后会保留计算得到的真实小数分数，再统一格式化到普通评分和技能榜的屏幕/文件输出；不会只在整数后补零。

#### 技能榜

`namer-pf` 支持“技能榜”输出。开启后，程序会把名字转为 `+diy` 形式，找到熟练度最高的技能，并按 `setting\score_now.toml` 的阈值筛选输出。若待评名字或组合的全部技能熟练度均小于 30，还会按 `[lessskl]`（白板号）阈值筛选。

屏幕输出为蓝字，格式为：

```text
技能名指标 分数 名字
```

例如：

```text
冰冻qp 6647 某个名字
冰冻全能 32721 某个名字
```

`score_now.toml` 中每个技能可配置：

```toml
[sklice]
pp = 8650
qp = 6647
qd = 8210
all = 32721
```

低熟练度白板号使用单独的 `[lessskl]` 配置：

```toml
[lessskl]
pp = 8542
qp = 6357
qd = 6819
```

字段含义：

- `pp`：普评阈值。
- `qp`：强评阈值。
- `qd`：强单阈值。
- `all`：全能总分阈值。

“全能”除满足对应 `all` 外，还需要同时满足 `pp >= 8000`、`pd >= 9000`、`qp >= 6000`、`qd >= 7000`。
`[lessskl]` 可以只配置需要筛选的指标；默认白板号阈值暂不配置 `all`。

### cqd/cqp

对应原 `bench batch-rate`。普通设置中保留常用选项，更多设置中可以切换手动靶子、`DIYcqp（++分割名字）`、线程数、场数和输出细节。

靶子预设可通过 `factor_enabled = true` 启用带权模式。带权靶子使用 TOML 文件，每个 `[[targets]]` 项包含一个有限正数权重 `factor` 和玩家数组 `players`。最终平均胜率按有效对局的
`sum(胜率 * factor) / sum(factor)` 计算。

带权模式下，如果选手组和靶子组包含完全相同的玩家（不要求顺序相同），该组直接记为 `50%` 并参与加权；只有部分玩家相同时仍正常计算，不会按重名跳过。未启用带权模式时保持原有重名跳过行为。

不勾选“每组胜率”时输出：

```text
平均胜率 名字
```

勾选“每组胜率”时输出：

```text
平均胜率 名字
  胜率 名字
```

### pair

普通设置里不显示靶子选择；默认使用 `settings.toml` 中 `id = 2` 的靶子。靶子选择和手动靶子只在更多设置中展示。

队友默认从 `settings.toml` 的 `teammate` 字段导入。普通设置只显示导入的队友选项，不显示预览；手动输入和从文件读取队友只在更多设置中展示。

`pair` 的 cqp 详情有三个模式：

- 不显示 cqp。
- 每组 cqp：可设置 `cqp阈值`，只显示超过阈值的队友组合。
- 有效 cqp：只显示该名字最高 `head` 个队友组合后的 cqp。

勾选 cqp 详情时输出形如：

```text
最终分数 名字
  cqp 队友名字
```

`pair` 支持带权靶子 TOML，靶子权重会用于每个队友组合的加权平均。选手和队友都支持一行多个玩家；更多设置中可分别勾选 `++` 分割。默认选手按单个 `+` 分割，队友按 `++` 分割。

Pair 把选手与队友组成完整队伍，按 CQP 的规则计算同公会（`@队名` 相同）成员之间的组队加成。成员显式填写的 `+diy` / `+ol` 仍按核心的覆盖规则生效。

输入按“每行一个组合”处理。未启用 `++` 分割时，行内使用单个 `+` 连接成员；启用后使用 `++` 连接成员。两个开关相互独立：选手输入和队友输入可以使用不同的分隔符。例如，选手输入（默认单个 `+`）可以写成：

```text
a@team+b@team
```

队友输入（默认 `++`）可以写成：

```text
c@team++d@team
```

每个组合会把选手组和队友组拼接后，与每个靶子组进行计算。普通文本靶子仍按每行一个靶子组解析；带权 TOML 则按每个 `[[targets]]` 项的 `players` 作为靶子组，靶子 `factor` 只影响靶子组之间的平均值。手动靶子不启用带权 TOML，选择手动靶子时会忽略预设的 `factor_enabled`。

队友预设启用 `factor_enabled` 时，计算顺序是：先按靶子权重得到该队友组合的平均胜率，再乘以队友组的 `factor`，然后按乘权后的分数降序取前 `head` 个并求和。因此，队友权重会影响排名和最终分数，而不是只影响展示的平均胜率。手动输入队友时不会读取队友 TOML 权重。

## 配置文件

面板会从当前目录的 `setting\settings.toml` 读取靶子和队友预设。路径相对于 `setting` 目录解析。

如果文件不存在，启动时会从内嵌资源自动写入默认 `settings.toml` 和默认预设文本；如果文件存在但格式损坏，会在界面中显示警告。

仓库自带的 `setting/settings.toml` 使用已同步的带权预设，GUI 与 `openbox-cli` 共用：

```toml
[[targets]]
id = 1
name = "单人组"
file = "targets/newTarget1.toml"
factor_enabled = true

[[targets]]
id = 2
name = "双人组"
file = "targets/newTarget2.toml"
factor_enabled = true

[[targets]]
id = 3
name = "三人组"
file = "targets/target3.txt"

[[teammate]]
head = 4
name = "刺评"
file = "teammates/teammate_fz.toml"
factor_enabled = true

# 其余四个队友预设（辅评/无刺评/分身评/配件评）结构相同
```

改这份配置会同时影响 GUI 和 `openbox-cli`；手动靶子/队友仍按文本列表解析。一个
使用普通文本列表、不带权的最小示例：

```toml
[[targets]]
id = 1
name = "默认靶子"
file = "targets/default.txt"

[[teammate]]
head = 3
name = "默认队友"
file = "teammates/default.txt"
```

说明：

- `targets[].id` 期望是数字。
- `targets[].file` 是靶子列表文件。
- `targets[].factor_enabled` 可以省略，默认为 `false`；设为 `true` 时，`file` 必须使用下述带权 TOML 格式。
- `teammate[].head` 是 `pair` 的“保留前几”。
- `teammate[].file` 是队友列表文件。
- `teammate[].factor_enabled` 可省略，默认为 `false`；设为 `true` 时，`file` 使用与带权靶子相同的 `[[targets]]` TOML 格式，并按每组 `factor` 调整队友组合分数后再取 `head`。
- 选择“手动队友”后，预设中的 `factor_enabled` 和队友文件权重均不会生效；手动队友始终按文本列表解析。
- `pair` 默认优先选择 `targets` 中 `id = 2` 的靶子；如果不存在，则退回第一个靶子。
- `pair` 的选手和队友分组开关只影响行内分隔，不会改变换行分组；每行仍对应一个待评分的组合。

带权靶子文件示例：

```toml
[[targets]]
factor = 1.5
players = ["mario", "luigi"]

[[targets]]
factor = 0.75
players = ["peach", "fire"]
```

队友预设开启 `factor_enabled = true` 时，队友文件也使用上述 `[[targets]]` TOML 结构；每个队友组的平均胜率先乘以该组 `factor`，再按 `head` 取最高组合求和。

`factor` 必须是大于 `0` 的有限数值，`players` 不得为空或包含空名字。带权 TOML 用于选中的 `cqd/cqp` 或 `pair` 靶子预设；手动靶子仍使用原文本格式。

### 技能榜更新

GUI 每次启动时先检查 `namer-pf` 的技能榜阈值文件 `setting\score_now.toml`，再从[技能榜接口](https://shenjack.top:10007/boards/api/score_now.toml)下载最新榜单，超时为 3 秒。`openbox-cli` 不联网检查更新。

- 本地没有榜单时，优先使用下载的榜单。下载失败或内容无效时，改用内置榜单。
- 本地已有榜单时，下载失败、内容无效或与本地文件逐字节相同，都不改动原文件。
- 内容不同时，GUI 会询问“检测到技能榜更新，是否使用最新技能榜?”。只有选择“是”才会替换本地文件。若要保留自定义阈值，请选择“否”。

## 字体

界面字体内嵌使用：

```text
crates\tswn_openbox\src\SarasaMonoSC-Regular.ttf
```

## DS4 页面

1. 选择包含 `input/` 的工作目录。已有 `config.json` 会自动读取；新目录载入默认配置。
2. 填写输入中 `@` 后的队伍名，设置线程数、二人组类型及阈值。
3. 按需开启 ABCP5、三人组和 Openbox 实战筛选；基础分类、SP1、八类三人阈值及归档选项在“更多设置”中。
4. 点击运行。界面先保存配置，再在后台调用 DS4 Rust API；右侧显示阶段日志和当次统计，底部按钮可打开结果目录。

ABCP5 与三人流程需要工作目录的 `abcp5/` 模型和运行库，实战筛选直接使用内置 Rust 后端。每次运行需等待全流程完成，暂不支持中途取消；请等历史状态归档后再关闭窗口。阶段进度按阶段计数，与各阶段耗时比例无关。

配置读写保留额外字段；手动改换目录后先读取配置：未读取就写入会把另一个目录的设置覆盖进来。默认增量去重会复用 `file/` 中的历史，重新评估模型或阈值时应使用新工作目录。

页面按目录、基础分类、配对、后续筛选和结果使用不同强调色。悬停字段查看对应上游参数说明；点击 ⓘ 可固定流程、阈值、历史、三人组合、模型诊断或实战筛选帮助。基础分类明确按“评分或潜力任一达标”保留，技能参数标为“技能容差”（数值越大越宽松，不是最低分数）。

使用真实 DS4 样例校验深浅主题界面，每次生成主页面、更多设置和固定帮助三张截图：

```powershell
cargo run -p tswn_openbox --bin tswn_openbox --features ui_capture -- --capture-dir target/openbox-ds4-dark --capture-ds4
cargo run -p tswn_openbox --bin tswn_openbox --features ui_capture -- --capture-dir target/openbox-ds4-light --capture-ds4 --capture-light
```

## 实现说明

源码按职责拆分，GUI 与 `openbox-cli` 共用同一套后端与预设：

- `src/lib.rs`、`src/app/mod.rs`、`src/app/`：GUI 的状态、控件与任务启动。
  - `state.rs` 面板状态、`view.rs` 布局与控件、`actions.rs` 启动任务、`widgets.rs` 复用控件、
    `task.rs` 后台任务生命周期、`help.rs` 上下文帮助、`style.rs` 语义配色、`log.rs` 日志缓存、
    `results/mod.rs` 结果模型、`results/view/mod.rs` 结果渲染、`source.rs` 文本输入来源、`ds4.rs` DS4 页面与任务入口、`ds4_help.rs` DS4 参数及流程帮助。
- `../tswn_openbox_backend/src/backend/mod.rs`、`backend/`：解析、执行、输出格式化与文件写入。
  - `to_diy/mod.rs` 导出及属性详情、`namer_pf.rs` 评分入口、`pair/mod.rs` 配队入口、`batch.rs` 批量胜率及有界窗口执行，
    `parse.rs` 输入解析、`format.rs` 输出格式、`output.rs` 文件创建与排序、`score.rs` 评分、
    `pair/matrix.rs` 队友×靶子窗口矩阵、`live.rs` 实时收件箱、`skill_board.rs` 技能榜、`types.rs` 事件与输入类型。
- `../tswn_openbox_backend/src/presets.rs`：靶子/队友预设与默认资源释放，GUI、DS4 与 CLI 共用。
- `src/bin/openbox_cli/`：无头入口（`main.rs` 排空事件通道并按 stdout/stderr 分流、
  `args/mod.rs` 参数解析与执行计划、`input.rs` 输入读取与校验、`plan.rs` 计划类型、`tools.rs` 分发）。

这样后续继续对齐 `tswn-cli` 能力时，可以把 UI 和业务逻辑分开维护。

性能检查、窗口化内存对照与验证范围见 [Openbox 代码检查报告](../../docs/perf/reports/openbox-review-2026-09-29.md)。

## 内存排查

Openbox 后端的批量胜率路径使用 uncached prepared runner，不把高唯一度 matchup 写入全局 prepared 缓存。仓库提供 `openbox_mem_probe` 调试入口，用于复现该路径并采样 RSS，对比改动前后的内存曲线：

```powershell
cargo run -p tswn_openbox --bin openbox_mem_probe -- --players tests/allCO3pure.txt --targets crates/tswn_openbox_backend/assets/targets/target2.txt --limit 10000 --target-limit all --count 1 --threads 8 --report-ms 2000
```

## pair 并行基准

`openbox_pair_probe` 是 `pair` 后端的 headless 基准入口，用于在没有 GUI 的条件下比较两个提交的
pair 路径：

```powershell
cargo run --release -p tswn_openbox --bin openbox_pair_probe -- `
  --players docs/perf/cqp/sqp6000_first20.txt `
  --teammates crates/tswn_openbox_backend/assets/teammates/teammate_fz.txt `
  --targets crates/tswn_openbox_backend/assets/targets/target2.txt `
  --count 100 --threads auto --head 5
```

stdout 是该路径的日志行（可用于新旧输出哈希对账），stderr 是 `elapsed_s` 等摘要。
`--count` 对应 1% / 10% / 100%（100 / 1000 / 10000），`--threads auto` 为自动线程。
参数、输出约定与同机交替 A/B 的完整测试方法见
[`docs/perf/guides/openbox-pair-probe.md`](../../docs/perf/guides/openbox-pair-probe.md)。

### 名字筛选

`filter` 从 UTF-8 文件逐行读取单个名字，所有筛选条件同时满足时将名字写入指定文件；空行跳过，输出文件会覆盖。至少需要一个条件。

`filter` 默认整行跳过非 UTF-8 内容，并在 stderr 报告跳过的行数。升级时请从脚本里删掉原有的 `--skip-invalid-utf8` 参数。

```text
openbox-cli filter -f names.txt -o result.txt --skill-sklfire 60 --addr-def 90
openbox-cli filter -f names.txt -o result.txt --skill-sklice -60 --addr-all8 550
openbox-cli filter -f names.txt -o result.txt --skills-sklfire 32 --skills-ice -64
```

`--skill-skl...` 使用技能导出名，不以 `skl` 开头时按技能名的前缀匹配，不限制长度，如 `--skill-fi` 匹配火球。前缀必须唯一：`char` 同时对应魅惑和蓄力会报错，可分别使用 `--skill-charm` 和 `--skill-charge`。以 `skl` 开头的名称仍须精确匹配。未拥有的技能按熟练度 0 计算。`--addr-` 支持 `atk`（攻）、`def`（防）、`spd`（速）、`agi`（敏）、`mag`（魔）、`res`（抗）、`int`（智）、`hp`、`all7`、`all8`。七围按 36~99 的范围计算；`all7` 是攻到智的和，`all8` 是七围之和加 HP/3。阈值为非负数时要求大于等于阈值，为负数时要求严格小于其绝对值；可重复设置条件，支持小数阈值。

`--skills-skl...` 按主动技能的等效熟练度筛选，同样支持唯一前缀（如 `--skills-fi`）、负阈值和小数阈值，并可与其他条件组合。等效熟练度为发动概率乘以 128：按名字的主动技能发动顺序，当前技能发动概率为 `min(熟练度, 128) / 128` 乘以前面所有主动技能均未发动的概率。例如冰冻64、火球64、雷击128依次得到等效熟练度64、32、32。计算保留小数，未拥有的主动技能为0；被动技能不影响计算，也不能用于此类条件。该计算只考虑熟练度和发动顺序，不涉及战局、目标及状态条件。
