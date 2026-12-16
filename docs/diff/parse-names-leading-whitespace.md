# JS `parse_names` 前导空白与 U+2028 对局差分

[返回差分报告](README.md) · [现行输入规则与迁移示例](../reference/namerena-input.md)

## 2026-12-16 修复与复验

在 30 组固定对局中，给所有非空行加上 U+2028 前缀，修复前有 19 组胜方改变，修复后为 **0 组**。修复后这 30 组的 Rust 完整事件也与不加前缀时一致。

### 输入规则

对局文本先[按字符和上下文清洗](../../crates/tswn_core/src/namerena/input/normalize.rs)，再[识别队伍、玩家与 seed](../../crates/tswn_core/src/namerena/input.rs)。过滤不是把所有不可见码点一概删除：

- **直接删除**：NUL、其他非协议 C0/C1 控制符、DEL、U+2028/U+2029、BOM、双向控制符、软连字符、零宽空格、其他格式控制符、Unicode 标签、空白填充符（含盲文空格）、非字符和没有基字的组合附标。不会把 U+2028/U+2029 当作物理换行。危险空白单独出现于行首时不触发阵营继承，但仍按 JS 规则消去紧随的 `:` / `@` 标记，避免把 `\u2028:` 变成玩家 `:`。
- **保留**：CRLF、CR、LF 用来分行；普通空格、Tab、NBSP、全角空格等在名字内部保留，行首按 JS 缩进和标记规则处理，行尾和 `+` 前裁去空白。缩进成员可继承阵营，显式 `@` 只覆盖该行，空行重置。保留有基字的普通组合附标，以及符合上下文的连写符、异体选择符和 emoji 序列。只在完整评分阵营 `@\x02` / `@\x03` 中保留协议控制符。不做 NFC/NFKC，也不折叠内部空格，避免改变参与随机流的字节。
- **清洗后再计数**：空名、只有阵营或后缀的项不生成玩家；空阵容不能开局。合法 seed 不占玩家、队伍或评分陪测位置，原始对局遇到多条合法 seed 会报错。已分组的名单不会因删除成员而重新分队。评分小队的实体编号按展开、去重后的实际人数计算。
- **桌面端与 CLI**：两端共用名单、标签、重名和带权对局的身份比较逻辑。命配按物理换行和成员分隔符拆分，每个成员单独处理行首标记及评分阵营；覆盖配置中的加号不拆分成员。判断连写符和键帽选择符时，向右跳过必删字符，避免删掉干扰字符时连带破坏合法文字。

### 验证口径

遍历全部 **1,112,064** 个 Unicode 标量值（不含代理码点）。Node 的 Unicode 16 字符属性筛出 4,337 个风险候选（含有条件保留的字符）与 1,770 个普通 `Mn` / `Me` 附标。候选按批次插入对局，并非为每个码点单独运行一局。共 **553 组**：

| 组数 | 对照方式 | 结果 |
| ---: | --- | --- |
| 180 | 直接调用 legacy JS `parse_names` / `fight_log` 与 Rust `fight --jsonl`，比对玩家 ID、分队、胜方、伤害数值序列；含前述 30 组、23 种行首空白、缩进、组合文字和附标 | 180 通过 |
| 109 | 在名字、阵营、武器、seed、空行插入风险字符，比较 Rust 清洗后与干净输入的完整 JSON 事件 | 109 通过 |
| 256 | 从风险候选剔除连写符和选择符后，将剩余 4,075 个码点按每批最多 64 个插入 emoji 连写、键帽、波斯文和天城文序列，分别与干净输入对比 Rust 完整 JSON 事件 | 256 通过 |
| 8 | 全是不可见字符、只有 seed 或没有姓名等非法空局 | 8 组均正常报错，无崩溃 |

180 组 JS 对照共 5,014 条非分隔事件，含 1,667 条伤害消息。逐条比对去掉样式后的事件模板，只有「从铁壁中解除」8 次和「攻击力上升」15 次使用不同的角色占位符；核对实际角色（含两个战斗中生成的分身）后指向相同。对局一致不代表渲染文本逐字一致：两端的召唤物命名、样式标记和部分空白、连写符的显示处理有差异。

对危险字符，目标是等同于**删除危险字符后的输入**，不是保留原始 JS 中可能改变身份或随机流的隐藏字节。仓库内可用 `cargo +nightly test --release --locked -p tswn_core -p tswn_openbox_backend invisible_` 复查 20 个解析、对局、评分、CLI 与桌面后端回归用例；未重写历史基线。

---

**以下为修复前的历史记录，涉及“当前”或“后续”的描述均指当时版本。**

记录时间：2026-12-14。JS 侧数据来自相邻仓库 `fast-namerena` 的 `md5.js`（文件头 `_version_ = "0.5.3"`，仓库 HEAD `9db6438`），由 Node v24.11.1 加载并直接调用 `fight_log`；Rust 侧使用本仓库 `tswn-cli 0.8.0` 的 `fight --jsonl` / `runtime diff`。官网结论来自对 `https://deepmess.com/namerena/` 的 headless Edge 实测。

## 结论

- `md5.js::parse_names` 会先把每行行首的 JS `\s` 空白以及紧随其后的可选 `:` / `@` 折叠成单个空格，再在名字仍以空格开头时去掉该空格。Rust 侧当前的 raw 输入解析只裁剪行尾 JS 空白，没有实现这条前导空白语义；[0.2.16 更新说明](../releases/0.2.16.md) 也明确把这件事列在暂缓项里。
- 因此行首的 JS 空白会让 JS 与 Rust 解析出不同的名字、队名或队伍结构。U+2028 不是特例，只是最隐蔽的字符之一；同一机制覆盖 JS `\s` 去掉换行相关字符后的 23 个码点。
- 这不是只影响显示名的边角问题：对 `docs/perf/fixed_cases_30` 的 30 个输入逐个给每个非空行加一个 U+2028 前缀后，**19 个出现胜者队伍翻转**，而原始输入在 JS/Rust 两侧结果一致。
- 官网当前根页面的战斗引擎仍是 legacy JS（加载 `fight.html` / `assets/fight-*.js`，没有 wasm 请求），但 `#n=<url-safe-base64>` 这个 URL 输入入口会先做一次逐行 `trim()` 和换行归一化，把行首 U+2028 等空白在进入 `parse_names` 前删掉。因此**这批 diff 不能通过官网 `#n=` 复现**；它复现的不是原始输入上的 legacy JS 行为。

## 根因

### JS 侧

`md5.js` 的 `parse_names` 位于 6116–6203 行，关键步骤如下：

```js
// 6120：行分割只认 \r?\n，U+2028/U+2029 不会被当作行分隔符
b = C.String.cK(a, $.r_())             // $.r_() == /\r?\n/

for (s = 0; s < b.length; ++s) {
  r = b[s]
  q = $.r0()                           // /^\s+[:@]*\s*/
  r = H.iG(r, q, " ", 0)               // 首个匹配替换成一个空格
  q = $.nq()                           // /\s+$/
  b[s] = H.iG(r, q, "", 0)             // 去行尾空白
}
```

后续在名字解析阶段还会处理“名字以空格开头”的情况（6170–6173 行和 6188 行）：

```js
if (J.m1(h[0], " ")) {
  h[0] = J.nB(h[0], 1)                 // 去掉名字开头的一个空格
}
```

相关正则定义在 21364–21372 行：

```js
lazy_old($, "zE", "r0", () => P.RegExp_RegExp("^\\s+[:@]*\\s*"))
lazy_old($, "zF", "nq", () => P.RegExp_RegExp("\\s+$"))
lazy_old($, "zD", "r_", () => P.RegExp_RegExp("\\r?\\n"))
```

因此 `parse_names` 对一行的处理顺序是：按 `\r?\n` 分行 → 行首空白（含可选 `:` / `@`）折叠成一个空格 → 去掉行尾空白 → 在解析名字时去掉开头空格。

### Rust 侧

修复前，Rust 的 raw 输入解析在 `prepared_init/init.rs` 与 `namerena/input.rs` 各有入口，共同做法是：

```rust
let raw_input = raw_input.replace("\r\n", "\n").replace('\r', "\n");
let mut lines = raw_input
    .split('\n')
    .map(trim_js_line_end)               // 只裁剪行尾 JS 空白
    .map(str::to_owned)
    .collect::<Vec<_>>();
```

JS `\s` 的码点集合在 `is_js_regex_space` 中已经完整列出，`trim_js_line_end` 只把它用于 `trim_end_matches`。行首 U+2028、U+2029、普通空格、Tab 等都会原样进入名字或保留为“非空行”。这才是本次对局差分的直接来源。

## 可触发字符

JS `\s` 共 25 个码点，Rust 的 `is_js_regex_space` 与它一致。排除两个换行相关字符后，其余 23 个都可以让同一行在 JS/Rust 中产生前导空白分叉：

- 行分隔符：`U+2028` LINE SEPARATOR、`U+2029` PARAGRAPH SEPARATOR
- C0 空白：`U+0009` TAB、`U+000B` VT、`U+000C` FF、`U+0020` SPACE
- Unicode 空白：`U+00A0`、`U+1680`、`U+2000`–`U+200A`、`U+202F`、`U+205F`、`U+3000`、`U+FEFF`

补充说明：

- `U+000A` LF 和 `U+000D` CR 不计入上面的 23 个。LF 在两边都会被当行分隔；CR 则是另一条差异，JS 的 `/\r?\n/` 不拆单独的 `\r`，Rust 会把裸 `\r` 先归一成 `\n`（官网 `#n=` 输入层也会把裸 `\r` 归一成 `\n`）。
- `U+0085` NEL 不在 JS `\s` 中。Rust 的 `trim_js_name_like` 对 `133` 有专门处理，但那是 `+weapon` 后缀的 trim 路径，不属于这里的 `^\s+` 前导规则。
- `U+200B`–`U+200D`、`U+2060`、`U+180E` 等零宽字符不在 JS `\s` 中，不能触发这条前导空白语义。
- `U+FEFF` 若出现在整个文件最开头，可能先被 CLI 文本读取的 BOM 处理消费；放在后续行的行首才能稳定触发。
- 普通 ASCII 空格和 Tab 也能触发相同分叉，只是不如 U+2028/U+2029 隐蔽。`U+2029` 是 U+2028 最直接的同级替代品。

## 输入形态与典型结果

对任意上述字符 `w`：

| 输入形态 | legacy JS | 当前 Rust |
| --- | --- | --- |
| `w` + 普通名字 | 行首 `w` 被前导规则去掉，得到原名字 | 名字保留 `w` |
| `w` + `:` / `w` + `@` 单独成行 | 整行归一化成空行，参与分队 | 非空行，变成额外玩家 |
| `w` + `seed:52@!` | 仍解析成 seed 行 | 不再以 `seed:` 开头，变成额外玩家 |
| `w` + `yuri@!` | 仍是 Boss `yuri@!` | 名字变成 `wyuri`，类型降为 `TestEx` |
| `w` + `@alice@red` | 前导 `w@` 被折叠，得到 `alice@red` | 名字变成 `w`，后续 `alice@red` 进入队名 |

本地生成过的具体样例在 `tests/u2028_diff_cases/`（根目录 `tests/` 未纳入版本控制），核对数据在 `tests/u2028_diff_cases/results.json`。主要结果：

| 样例 | JS | Rust |
| --- | --- | --- |
| `alice` / `\u2028:` / `bob` 三行 | 2 队，胜者 `alice` | 3 队，胜者是额外玩家 `\u2028:`，24 轮 |
| `alice` / `\u2028@` / `bob` 三行 | 2 队，胜者 `alice` | 3 队，胜者是额外玩家 `\u2028`，15 轮 |
| `\u2028yuri@!` 对 `d` | Boss `yuri@!`，7 个可见回合行 | `\u2028yuri` 为 `TestEx`，9 轮 |
| `\u2028seed:52@!` / `alice` / `bob` | 正常完成，`alice` 胜 | 导入失败：`EntityCountMismatch { prepared: 3, runtime: 2 }` |
| `\u2028@alice@red` 等四行 | 2 队 2v2，胜者队伍 0 | 所有名字都是 `\u2028`，胜者队伍 1，54 轮 |
| `fixed_cases_30` 05（2v2）加前缀 | 原始与加前缀都赢队伍 0 | 原始赢队伍 0；加前缀后赢队伍 1 |
| `fixed_cases_30` 26（1v1）加前缀 | 原始与加前缀都赢队伍 1 | 原始赢队伍 1；加前缀后赢队伍 0 |
| `fixed_cases_30` 27（1v1）加前缀 | 原始与加前缀都赢队伍 0 | 原始赢队伍 0；加前缀后赢队伍 1 |

## 官网 `#n=<base64>` 输入入口

实测当前 `https://deepmess.com/namerena/`：

- 页面战斗 iframe 加载 `fight.html` 与 `assets/fight-*.js`，没有加载 wasm；对 textarea 直接注入原文并点击“开始”时，U+2028 被 legacy JS `parse_names` 正常裁掉，结果与本地 `md5.js` 一致。
- 但 `#n=<url-safe-base64>` 参数不是把解码后的字节直接交给引擎；它作为前端输入入口，会先对每一行做 `trim()` 并归一化换行，然后才填入 textarea 并开战。

实测得到的归一化行为：

| 原始输入（解码后） | 网页 textarea 中的值 |
| --- | --- |
| `alice\r\n\u2028:\r\nbob\r\n` | `alice\n:\nbob` |
| `\u2028alice\nbob`、`\u2029alice\nbob`、`\u3000alice\nbob`、`\u00A0alice\nbob`、` alice\nbob`、`\talice\nbob` | 全部变为 `alice\nbob` |
| `a\u2028b` | `a\u2028b`（内部 U+2028 保留） |
| `1\n\n2` | `1\n\n2`（空行保留） |
| `a\r\nb`、`a\rb` | 都是 `a\nb` |
| `alice \nbob\u3000` | `alice\nbob`（行尾空白也被 trim） |

也就是说，`#n=` 路径的逐行 JS `trim()` 恰好覆盖了所有能命中 `^\s+` 的行首字符，因此这 23 个前导空白字符在进入 `parse_names` 前就都被删掉了。结果：

- `\u2028:` 变成普通的 `:` 行，不再被 JS 当作空行；
- `\u2028seed:...` 变成正常 seed 行；
- `\u2028yuri@!` 变成正常 Boss 行；
- 给 fixed30 输入加的 U+2028 前缀全部消失。

所以用 `#n=` 验证这批样例会得到“没有复现”的结论，原因不是 legacy JS 引擎不一致，而是网页输入层提前消除了触发条件。`#n=MQoy` 这样的普通样例可以正常填入 `1\n2`，说明参数本身是工作的；它只是不适合用来传行首空白。

## 验证与后续

- 验证 JS 侧：直接用本地 `fast-namerena/md5.js`，或把解码后的原始文本手动贴进官网 textarea（绕过 `#n=` 的 URL 解码归一化）；不要把 `#n=` 的结果当作 raw `parse_names` 的 oracle。
- 对比 Rust 侧：用 `tswn-cli fight -f ... --jsonl` 或 `runtime normalized-run` 读取初始实体、胜者与推进轮数。
- 修复方向：在 Rust 的 raw 输入解析入口统一实现 JS `parse_names` 的前导空白语义，并复用现有 `is_js_regex_space` 集合；至少需要在 `PreparedBattleInit::split_namerena_raw` 和 `NamerenaInput::parse` 两处保持一致。注意这次只是前导空白这一条，`parse_names` 还有冒号/缩进分组、`@` 分隔等语义未完全对齐，修复时不要只改一处正则。
- 回归顺序按下项目约定：先把能复现的输入加入测试，再修对齐；不要为了方便比对重新生成 `crates/tswn_test/cases/runtime_stress` 的 golden/corpus 基线。
