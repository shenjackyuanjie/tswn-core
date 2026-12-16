# 差分报告

[返回文档中心](../README.md)

- [Bun / tswn 逐局分叉报告](bun-tswn-round-mismatches.md) · [原始分叉结果](bun_tswn_round_mismatches.json)。
- [魅惑到期与自然解冻取证](charm-expiry-and-thaw.md)：对照 `fast-namerena` `d9482ae` `md5.js` 的 `x2` 链、`MList.j` 排序和 `IceState.fo` 解冻重算。
- [不可见字符过滤与 JS `parse_names` 对局差分](parse-names-leading-whitespace.md)：过滤和保留规则、Unicode 扫描及实战复验，附修复前 U+2028 导致胜者变化的原因。

**换行与构建复用说明**：在 `812ab564` 中，[`PreparedBattleInit::split_namerena_raw`](../../crates/tswn_core/src/runtime/prepared_init/init.rs#L3-L20) 与输入哈希都会先把 CRLF/CR 转为 LF，因此工作区换行差异不影响 39 条 `runtime_stress` 语料（如 `3v3v3-711d7e09df7b7da3.txt` 固定为 60 轮、7039 分、胜者队伍 1、最终 RC4 `(203, 151)`）。排查疑似换行差异时，请在同一进程内喂入两份文本，或确保 `include_str!` 测试目标已随 mtime 刷新重编译，避免把旧二进制的结果当成输入差异。

报告与 JSON 数据仅反映采集当时的状态，当前分支是否复现需重新跑一遍验证。原始 JSON 保持文件名和内容不变；验证入口见本地未跟踪的 `tests/` 目录和 [脚本说明](../../scripts/README.md)。
