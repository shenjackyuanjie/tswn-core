//! Runtime corpus 的冻结基线读取与严格比较。
//!
//! 输入和 JSON 在编译时嵌入；按换行规范化后的 SHA-256 与 eval_rq 查找 case。
//! 重放比较胜者、推进次数、积分和最终 RC4；按基线记录比较可见帧数或逐轮摘要。
//! 本模块只断言，不生成或覆写基线；未知输入、清单不符、运行超限或任一差异都会 panic。

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tswn_core::runtime::{RuntimeRunner, default_custom_runtime_import_config};

use crate::{EngineAdapter, EventSnapshot, RuntimeEngine, SnapshotKind};

/// 冻结 stress 基线的 schema 版本。
pub const STRESS_GOLDEN_SCHEMA_VERSION: u32 = 1;
/// 逐轮精确追踪的 case 数：87。
pub const EXACT_TRACE_CASE_COUNT: usize = 87;
/// stress case 总数：39。
pub const STRESS_CASE_COUNT: usize = 39;
/// golden 比对允许的最大轮数：20000；超过即失败。
pub const MAX_GOLDEN_ROUNDS: usize = 20_000;
/// 逐轮摘要的规范化摘要格式（字段与顺序）。
pub const CANONICAL_DIGEST_FORMAT: &str =
    "sha256-v1(round-index,event-kind,message,caster-name,score,post-round-rc4,winner-team)";

/// 内嵌的冻结 Runtime stress golden JSON。
const STRESS_GOLDEN_JSON: &str = include_str!("../cases/runtime_stress/golden.json");

#[derive(Debug, Clone, Copy)]
/// 一份内嵌输入及其评估参数，所有文本借用静态资源。
///
/// unescape_x02 只把字面量反斜杠 x02 转成控制字节，不执行其他转义；eval_rq 也是基线身份的一部分。
pub struct StressCaseSpec {
    pub file_name: &'static str,
    pub input: &'static str,
    pub eval_rq: f64,
    pub unescape_x02: bool,
}

impl StressCaseSpec {
    /// 返回调用方拥有的实际战斗文本，必要时仅展开历史样例中的 x02 标记。
    ///
    /// 换行不在此处处理：战斗输入解析与输入哈希分别将 CRLF/CR 规范为 LF。
    pub fn effective_input(self) -> String {
        if self.unescape_x02 {
            self.input.replace("\\x02", "\x02")
        } else {
            self.input.to_string()
        }
    }
}

macro_rules! stress_case {
    ($file_name:literal) => {
        StressCaseSpec {
            file_name: $file_name,
            input: include_str!(concat!("../cases/runtime_stress/", $file_name)),
            eval_rq: tswn_core::namerena::eval_name::DEFAULT_EVAL_RQ,
            unescape_x02: false,
        }
    };
    ($file_name:literal, eval_rq = $eval_rq:expr) => {
        StressCaseSpec {
            file_name: $file_name,
            input: include_str!(concat!("../cases/runtime_stress/", $file_name)),
            eval_rq: $eval_rq,
            unescape_x02: false,
        }
    };
    ($file_name:literal, unescape_x02) => {
        StressCaseSpec {
            file_name: $file_name,
            input: include_str!(concat!("../cases/runtime_stress/", $file_name)),
            eval_rq: tswn_core::namerena::eval_name::DEFAULT_EVAL_RQ,
            unescape_x02: true,
        }
    };
}

/// 内嵌的 stress case 列表；输入在编译期嵌入。
pub const STRESS_CASES: &[StressCaseSpec] = &[
    stress_case!("1v1-0f92cb76cc37fdc5.txt"),
    stress_case!("2v2-554f4128af707167.txt"),
    stress_case!("2v2-a47d6d806a77e593.txt"),
    stress_case!("3v3v3-0ace5df17b84e26a.txt"),
    stress_case!("3v3v3-0f20f33db97a2e10.txt"),
    stress_case!("3v3v3-35070658d93637e1.txt"),
    stress_case!("3v3v3-3d4a0f9a1de8fa32.txt"),
    stress_case!("3v3v3-42186ce5db28b886.txt"),
    stress_case!("3v3v3-59f9ed82b34e7760.txt"),
    stress_case!("3v3v3-5e1dd340fc7876ac.txt"),
    stress_case!("3v3v3-6c9aabe2aa79d92f.txt"),
    stress_case!("3v3v3-711d7e09df7b7da3.txt"),
    stress_case!("3v3v3-7dfb2a54a1cd12d7.txt"),
    stress_case!("3v3v3-908ecb326213b7aa.txt"),
    stress_case!("3v3v3-947fbfff2b995a89.txt"),
    stress_case!("3v3v3-d6dc36b3d836cf28.txt"),
    stress_case!("3v3v3-db3944e8cf92d8d9.txt"),
    stress_case!("3v3v3-e1541883a7613633.txt"),
    stress_case!("3v3v3-ea03011602664398.txt"),
    stress_case!("cqd-p06-t26-r0135.txt"),
    stress_case!("cqd-p19-t26-r0336.txt"),
    stress_case!("cqd-p21-t31-r5997-guard.txt"),
    stress_case!("cqd-p21-t39-r0107.txt"),
    stress_case!("cqd-p28-t26-r0447.txt"),
    stress_case!("ffa_4-37fc802e0ef650a3.txt"),
    stress_case!("ffa_4-4cdab500cdcdd9bf.txt"),
    stress_case!("ffa_4-b9ba9b639670ceb3.txt"),
    stress_case!("ffa_6-3ae9dd4b7b788849.txt"),
    stress_case!("ffa_6-9af1d802c0fc1ad4.txt"),
    stress_case!("ffa_8-16d11de1ebe1df41.txt"),
    stress_case!("ffa_8-3d155c15a9d6ec4b.txt"),
    stress_case!("ffa_8-76f0580bd07d1405.txt"),
    stress_case!("ffa_8-b9a9c7882f4f1f99.txt"),
    stress_case!("ffa_8-cce83cebc69761de.txt"),
    stress_case!("ffa_8-fee2c41a2508ad16.txt"),
    stress_case!("score_round_7.txt", eval_rq = tswn_core::namerena::eval_name::WIN_RATE_EVAL_RQ),
    stress_case!("score-mario-r11350.txt", unescape_x02),
    stress_case!("yuri-d.txt"),
    stress_case!("yuri-charm-52.txt"),
];

/// 冻结的 RC4 状态：i 与 j。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rc4Golden {
    pub i: u64,
    pub j: u64,
}

/// 单个 case 的冻结基线：输入哈希、eval_rq、胜者、轮数、总分、最终 RC4 与逐轮摘要。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StressCaseGolden {
    pub file_name: String,
    pub input_sha256: String,
    pub eval_rq: f64,
    pub winner_team_index: usize,
    /// 含空推进的调用次数；对 JS oracle 条目，这是 Rust 侧的哨兵。
    pub rounds: usize,
    /// JS oracle 的可见帧数，不含空推进和单独的终局胜利播报。
    #[serde(default)]
    pub visible_rounds: Option<u64>,
    pub total_score: i64,
    pub final_rc4: Rc4Golden,
    pub round_digests: Vec<String>,
}

/// 整套 stress 基线：schema 版本、计数与全部 case 条目。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StressGoldenSet {
    pub schema_version: u32,
    pub exact_trace_case_count: usize,
    pub stress_case_count: usize,
    pub canonical_digest_format: String,
    pub cases: Vec<StressCaseGolden>,
}

/// 计算字节序列的 SHA-256 十六进制字符串。
fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut output = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write;
        write!(&mut output, "{byte:02x}").expect("writing into String cannot fail");
    }
    output
}

/// 按规范化换行后的输入计算 SHA-256，屏蔽 CRLF 差异。
fn input_sha256_hex(raw: &str) -> String {
    if raw.as_bytes().contains(&b'\r') {
        let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
        sha256_hex(normalized.as_bytes())
    } else {
        sha256_hex(raw.as_bytes())
    }
}

/// 按小端长度前缀加字节喂入哈希，避免字段拼接歧义。
fn feed_string(hasher: &mut Sha256, value: &str) {
    hasher.update((value.len() as u64).to_le_bytes());
    hasher.update(value.as_bytes());
}

/// 把快照类型映射为摘要用的单字节标签。
fn snapshot_kind_tag(kind: SnapshotKind) -> u8 {
    match kind {
        SnapshotKind::Event => 0,
        SnapshotKind::NextLine => 1,
        SnapshotKind::Win => 2,
    }
}

/// 计算单轮规范化摘要：事件、RC4 游标与胜者队伍。
fn canonical_round_digest(
    round_index: usize,
    events: &[EventSnapshot],
    rc4: Option<(usize, usize)>,
    winner_team_index: Option<usize>,
) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"tswn-runtime-stress-round\0v1\0");
    hasher.update((round_index as u64).to_le_bytes());
    hasher.update((events.len() as u64).to_le_bytes());
    for event in events {
        hasher.update([snapshot_kind_tag(event.kind)]);
        feed_string(&mut hasher, &event.message);
        feed_string(&mut hasher, &event.caster_name);
        hasher.update(event.score.to_le_bytes());
    }
    match rc4 {
        Some((i, j)) => {
            hasher.update([1]);
            hasher.update((i as u64).to_le_bytes());
            hasher.update((j as u64).to_le_bytes());
        }
        None => hasher.update([0]),
    }
    match winner_team_index {
        Some(team) => {
            hasher.update([1]);
            hasher.update((team as u64).to_le_bytes());
        }
        None => hasher.update([0]),
    }
    sha256_hex(&hasher.finalize())
}

/// 执行一个用例直到产生胜者，采集逐轮摘要、总分、终态 RC4 与胜者队伍；超出轮数上限即断言失败。
fn capture_case<E: EngineAdapter>(mut runner: E::Runner, spec: StressCaseSpec) -> StressCaseGolden {
    let input = spec.effective_input();
    let mut round_digests = Vec::new();
    let mut visible_rounds = 0;
    let mut total_score = 0i64;

    while !E::have_winner(&runner) && round_digests.len() < MAX_GOLDEN_ROUNDS {
        let events = E::main_round(&mut runner);
        if !events.is_empty() {
            visible_rounds += 1;
        }
        total_score += events
            .iter()
            .filter(|event| !matches!(event.kind, SnapshotKind::NextLine))
            .map(|event| i64::from(event.score))
            .sum::<i64>();
        round_digests.push(canonical_round_digest(
            round_digests.len(),
            &events,
            E::rc4_state(&runner),
            E::winner_team_index(&runner),
        ));
    }

    assert!(
        round_digests.len() < MAX_GOLDEN_ROUNDS,
        "{} did not finish within {MAX_GOLDEN_ROUNDS} rounds",
        spec.file_name
    );
    let winner_team_index =
        E::winner_team_index(&runner).unwrap_or_else(|| panic!("{} finished without a winner team", spec.file_name));
    let (i, j) = E::rc4_state(&runner).unwrap_or_else(|| panic!("{} did not expose final RC4 state", spec.file_name));

    StressCaseGolden {
        file_name: spec.file_name.to_string(),
        input_sha256: input_sha256_hex(&input),
        eval_rq: spec.eval_rq,
        winner_team_index,
        rounds: round_digests.len(),
        visible_rounds: Some(visible_rounds),
        total_score,
        final_rc4: Rc4Golden {
            i: i as u64,
            j: j as u64,
        },
        round_digests,
    }
}

/// 按 golden profile 构建 RuntimeRunner；失败直接 panic（视为 fixture 数据问题）。
fn build_runtime_runner(spec: StressCaseSpec) -> RuntimeRunner {
    let config = default_custom_runtime_import_config()
        .unwrap_or_else(|error| panic!("Runtime golden profile failed to build: {error:?}"));
    RuntimeRunner::from_custom_mixed_namerena_raw_with_eval_rq(spec.effective_input(), spec.eval_rq, config)
        .unwrap_or_else(|error| panic!("Runtime golden input {} failed to build: {error:?}", spec.file_name))
}

/// 解析内嵌 golden JSON；格式损坏直接 panic。
fn parse_frozen_goldens() -> StressGoldenSet {
    serde_json::from_str(STRESS_GOLDEN_JSON).expect("frozen Runtime stress golden JSON must be valid")
}

/// 核对 golden 与编译期用例清单的 schema、数量与文件名完全一致。
fn assert_inventory(goldens: &StressGoldenSet) {
    assert_eq!(
        goldens.schema_version, STRESS_GOLDEN_SCHEMA_VERSION,
        "stress golden schema changed"
    );
    assert_eq!(
        goldens.exact_trace_case_count, EXACT_TRACE_CASE_COUNT,
        "JS exact trace inventory changed"
    );
    assert_eq!(goldens.stress_case_count, STRESS_CASE_COUNT, "stress golden inventory changed");
    assert_eq!(goldens.cases.len(), STRESS_CASE_COUNT, "stress golden case count changed");
    assert_eq!(STRESS_CASES.len(), STRESS_CASE_COUNT, "compiled stress case inventory changed");
    assert_eq!(goldens.canonical_digest_format, CANONICAL_DIGEST_FORMAT);

    let golden_files = goldens.cases.iter().map(|case| case.file_name.as_str()).collect::<HashSet<_>>();
    let compiled_files = STRESS_CASES.iter().map(|case| case.file_name).collect::<HashSet<_>>();
    assert_eq!(
        golden_files.len(),
        STRESS_CASE_COUNT,
        "stress golden contains duplicate file names"
    );
    assert_eq!(
        compiled_files.len(),
        STRESS_CASE_COUNT,
        "compiled stress inventory contains duplicate file names"
    );
    assert_eq!(
        golden_files, compiled_files,
        "stress golden and compiled input inventories differ"
    );
}

/// 按输入哈希与 eval_rq 查找冻结用例，找不到即 panic。
fn find_spec_by_input(raw: &str, eval_rq: f64) -> StressCaseSpec {
    let input_sha256 = input_sha256_hex(raw);
    STRESS_CASES
        .iter()
        .copied()
        .find(|spec| spec.eval_rq == eval_rq && input_sha256_hex(&spec.effective_input()) == input_sha256)
        .unwrap_or_else(|| panic!("stress input {input_sha256} with eval_rq={eval_rq} is not frozen"))
}

/// 用默认 eval_rq 比较已冻结输入，case_name 只用于失败诊断，不作为查找键。
///
/// 输入哈希或运行结果未匹配时 panic；此入口不会把当前输出保存成新的期望值。
pub fn assert_runtime_matches_frozen_golden(raw: &str, case_name: &str) {
    assert_runtime_matches_frozen_golden_with_eval_rq(raw, case_name, tswn_core::namerena::eval_name::DEFAULT_EVAL_RQ);
}

/// 按输入哈希与明确的 eval_rq 查找基线并运行严格比较，忽略跨平台换行差异。
///
/// 只有在登记的输入/评估参数上可用；未知输入、无唯一胜者、RC4 不可用或逐轮差异
/// 都会 panic。case_name 仅标识断言上下文，不改变嵌入资源和比较口径。
pub fn assert_runtime_matches_frozen_golden_with_eval_rq(raw: &str, case_name: &str, eval_rq: f64) {
    let goldens = parse_frozen_goldens();
    assert_inventory(&goldens);
    let spec = find_spec_by_input(raw, eval_rq);
    let expected = goldens
        .cases
        .iter()
        .find(|case| case.file_name == spec.file_name)
        .unwrap_or_else(|| panic!("{case_name}: missing frozen golden for {}", spec.file_name));
    assert_eq!(
        expected.input_sha256,
        input_sha256_hex(raw),
        "{case_name}: input SHA-256 changed"
    );
    assert_eq!(expected.eval_rq, eval_rq, "{case_name}: eval_rq changed");

    let actual = capture_case::<RuntimeEngine>(build_runtime_runner(spec), spec);
    assert_eq!(
        actual.winner_team_index, expected.winner_team_index,
        "{case_name}: winner team changed"
    );
    assert_eq!(actual.rounds, expected.rounds, "{case_name}: round count changed");
    if let Some(visible_rounds) = expected.visible_rounds {
        assert_eq!(
            actual.visible_rounds,
            Some(visible_rounds),
            "{case_name}: visible round count changed"
        );
    }
    assert_eq!(actual.total_score, expected.total_score, "{case_name}: total score changed");
    assert_eq!(actual.final_rc4, expected.final_rc4, "{case_name}: final RC4 changed");
    if !expected.round_digests.is_empty() && actual.round_digests != expected.round_digests {
        let mismatch = actual
            .round_digests
            .iter()
            .zip(expected.round_digests.iter())
            .position(|(actual, expected)| actual != expected)
            .unwrap_or_else(|| actual.round_digests.len().min(expected.round_digests.len()));
        panic!(
            "{case_name}: canonical round digest changed at round {mismatch}: actual={:?}, expected={:?}",
            actual.round_digests.get(mismatch),
            expected.round_digests.get(mismatch),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::input_sha256_hex;

    #[test]
    fn input_hash_normalizes_platform_line_endings() {
        let expected = input_sha256_hex("alpha\nbeta\n");
        assert_eq!(input_sha256_hex("alpha\r\nbeta\r\n"), expected);
        assert_eq!(input_sha256_hex("alpha\rbeta\r"), expected);
    }
}
