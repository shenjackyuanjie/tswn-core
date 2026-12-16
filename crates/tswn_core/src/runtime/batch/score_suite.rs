//! 同一 modifier 的两种队形按陪测编号配对，不按战斗轮次配对。

use super::*;
use crate::runtime::prepared_init::ScoreProfileBlock;

/// 按请求顺序返回各项独立的统计或准备错误。每项参数为（修饰符，是否将目标组复制一遍）。
/// 相邻的普通/复制两项可共享数字陪测原料；单项、非标准输入仍独立运行。
pub fn runtime_score_suite(
    base_group: &[String],
    mut modes: &[(&str, bool)],
    n: usize,
    eval_rq: f64,
    thread: u32,
) -> Vec<Result<RuntimeBatchSummary, RuntimeBatchError>> {
    let normalized = crate::namerena::normalize_player_group(base_group);
    let base_group = normalized.as_ref();
    let doubled = std::cell::LazyCell::new(|| [base_group, base_group].concat());
    let mut results = Vec::with_capacity(modes.len());
    while let Some((&(modifier, duplicate), rest)) = modes.split_first() {
        modes = rest;
        if !duplicate
            && rest.first() == Some(&(modifier, true))
            && !base_group.is_empty()
            && ordinary_score_inputs(base_group, modifier)
            && let (Ok(base), Ok(twice)) = (
                prepare_score_batch(base_group, modifier, eval_rq),
                prepare_score_batch(&doubled, modifier, eval_rq),
            )
        {
            let suite = PreparedScoreSuite {
                primary: (base_group, &base),
                secondary: Some((&doubled, &twice)),
                modifier,
                eval_rq,
            };
            results.extend(suite.run::<false>(0..n, thread).map(Ok));
            modes = &rest[1..];
            continue;
        }
        let targets = if duplicate { doubled.as_slice() } else { base_group };
        results.push(runtime_score(targets, modifier, n, eval_rq, thread));
    }
    results
}

/// 单项与联合评分共用 worker；分片入口保留绝对轮号。
pub fn run_score_range<const TIMED: bool>(
    targets: &[String],
    modifier: &str,
    rounds: std::ops::Range<usize>,
    eval_rq: f64,
    thread: u32,
) -> Result<RuntimeBatchSummary, RuntimeBatchError> {
    let normalized = crate::namerena::normalize_player_group(targets);
    let targets = normalized.as_ref();
    let prepared = prepare_score_batch(targets, modifier, eval_rq)?;
    let suite = PreparedScoreSuite {
        primary: (targets, &prepared),
        secondary: None,
        modifier,
        eval_rq,
    };
    Ok(suite.run::<TIMED>(rounds, thread)[0])
}

type ScoreLayout<'a> = (&'a [String], &'a PreparedRuntimeRunner);

/// 按修饰符准备的一批评分。以每轮陪测更多的一侧为主，每个 worker 在本地执行完整编号块。
struct PreparedScoreSuite<'a> {
    primary: ScoreLayout<'a>,
    secondary: Option<ScoreLayout<'a>>,
    modifier: &'a str,
    eval_rq: f64,
}

impl PreparedScoreSuite<'_> {
    fn run<const TIMED: bool>(mut self, rounds: std::ops::Range<usize>, thread: u32) -> [RuntimeBatchSummary; 2] {
        let mut swap = false;
        if let Some(second) = &mut self.secondary
            && js_score_profiles_per_round(second.0) > js_score_profiles_per_round(self.primary.0)
        {
            std::mem::swap(&mut self.primary, second);
            swap = true;
        }
        let workers = resolve_win_rate_workers(thread, rounds.len());
        let mut results = if workers <= 1 || rounds.len() < BATCH_PARALLEL_THRESHOLD {
            self.worker::<TIMED>(rounds.end, std::iter::once(rounds))
        } else {
            let next = AtomicUsize::new(rounds.start);
            let chunk = rounds.len().div_ceil(workers.saturating_mul(8)).clamp(1, 32);
            std::thread::scope(|scope| {
                let mut handles = Vec::with_capacity(workers);
                for _ in 0..workers {
                    handles.push(scope.spawn(|| {
                        let chunks = std::iter::from_fn(|| {
                            let start = next.fetch_add(chunk, Ordering::Relaxed);
                            (start < rounds.end).then(|| start..start.saturating_add(chunk).min(rounds.end))
                        });
                        self.worker::<TIMED>(rounds.end, chunks)
                    }));
                }
                let mut merged = [RuntimeBatchSummary::default(); 2];
                for handle in handles {
                    let part = handle.join().expect("runtime score worker thread panicked");
                    for (total, part) in merged.iter_mut().zip(part) {
                        total.merge(part);
                    }
                }
                merged
            })
        };
        if swap {
            results.swap(0, 1);
        }
        results
    }

    fn worker<const TIMED: bool>(
        &self,
        n: usize,
        chunks: impl Iterator<Item = std::ops::Range<usize>>,
    ) -> [RuntimeBatchSummary; 2] {
        let mut main = ScoreWorker::new(self.primary, self.modifier);
        let Some(layout) = self.secondary else {
            for round in chunks.flatten() {
                main.run::<TIMED>(round, self.eval_rq);
            }
            return [main.summary, RuntimeBatchSummary::default()];
        };
        let mut other = ScoreWorker::new(layout, self.modifier);
        // 单名 3:1，重复双名 4:1，普通多人 2k:k。末块只执行仍在 0..n 的小队形轮次。
        let width = main.groups.profile_slots.len();
        let step = other.groups.profile_slots.len();
        assert!(width.is_multiple_of(step));
        let ratio = width / step;
        for round in chunks.flatten() {
            let first = round.saturating_mul(ratio);
            ScoreProfileBlock::begin(&mut main.groups.round_scratch, first < n);
            main.run::<TIMED>(round, self.eval_rq);
            for index in first..first.saturating_add(ratio).min(n) {
                let offset = (index - first) * step;
                ScoreProfileBlock::copy_round(
                    &main.groups.round_scratch,
                    &mut other.groups.round_scratch,
                    offset..offset + step,
                );
                other.run::<TIMED>(index, self.eval_rq);
            }
        }
        [main.summary, other.summary]
    }
}

struct ScoreWorker<'a> {
    prepared: &'a PreparedRuntimeRunner,
    runner: RuntimeRunner,
    groups: ScoreMatchGroups,
    summary: RuntimeBatchSummary,
}

impl<'a> ScoreWorker<'a> {
    fn new((targets, prepared): ScoreLayout<'a>, modifier: &str) -> Self {
        Self {
            prepared,
            runner: prepared.new_reusable_runner(),
            groups: ScoreMatchGroups::new(targets, modifier),
            summary: RuntimeBatchSummary::default(),
        }
    }

    fn run<const TIMED: bool>(&mut self, round: usize, eval_rq: f64) {
        #[cfg(feature = "effective-skill-stats")]
        crate::runtime::effective_skill_stats::set_first_group(self.prepared.input_groups().first().map_or(&[], Vec::as_slice));
        run_score_round::<TIMED>(
            round,
            eval_rq,
            self.prepared,
            &mut self.runner,
            &mut self.groups,
            &mut self.summary,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::namerena::eval_name::{DEFAULT_EVAL_RQ, WIN_RATE_EVAL_RQ};

    const ALL: [(&str, bool); 4] = [("\u{0002}", false), ("\u{0002}", true), ("!", false), ("!", true)];

    fn compare(targets: &[&str], modes: &[(&str, bool)], n: usize, thread: u32) {
        let base = targets.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let actual = runtime_score_suite(&base, modes, n, WIN_RATE_EVAL_RQ, thread);
        assert_eq!(actual.len(), modes.len());
        let counts = |s: RuntimeBatchSummary| (s.wins, s.total, s.errors, s.guard_exhausted);
        for (result, &(modifier, duplicate)) in actual.into_iter().zip(modes) {
            let mut group = base.clone();
            if duplicate {
                group.extend_from_slice(&base);
            }
            let reference = runtime_score(&group, modifier, n, WIN_RATE_EVAL_RQ, 1);
            assert_eq!(result.map(counts), reference.map(counts), "{group:?}, {modifier:?}, n={n}");
        }
    }

    #[test]
    fn invisible_boss_alias_cannot_shift_profile_ids_after_squad_deduplication() {
        let group = ["f\u{200b}ox@!", "fox1@!", "fox2@!", "fox3@!", "fox4@!"].map(str::to_owned);
        for result in runtime_score_suite(&group, &ALL, 3, WIN_RATE_EVAL_RQ, 1) {
            let result = result.unwrap();
            assert_eq!((result.total, result.errors), (3, 0));
        }
    }

    #[test]
    fn suite_preserves_rounds_across_partial_blocks_and_workers() {
        compare(&["mario"], &ALL, 0, 1);
        compare(&["mario"], &ALL, 1, 1);
        compare(&["mario"], &ALL, 101, 3);
        compare(&["mario", "mario"], &ALL, 7, 1);
        compare(&["mario", "luigi"], &ALL, 5, 1);
        compare(&["mario", "luigi", "peach"], &ALL, 3, 1);
    }

    #[test]
    fn suite_preserves_requested_modes_errors_and_fallbacks() {
        compare(&["alpha"], &[], 1, 1);
        compare(&["alpha"], &[ALL[1], ALL[2]], 5, 1);
        compare(&["alpha"], &[("other", false), ("other", true)], 2, 1);
        compare(&["beta"], &[("!", false), (&"x".repeat(300), true), ("!", true)], 2, 1);
        for name in [
            "!",
            "alpha+diy[58,87,82,78,89,93,99,343]",
            "33554433@!",
            "33554433@\u{0002}",
            "wheel@!",
            "Rinick+属性修改器",
            "hello@Rinick",
        ] {
            compare(&[name], &ALL, 3, 1);
        }
    }

    #[test]
    fn shared_profiles_keep_independent_templates_and_rng_across_decimal_carry() {
        // 六人陪测拆成两组三人：重新排序、升级的队友都不同，且覆盖编号位数变化。
        let targets = ["甲".to_string(), "乙".to_string(), "丙".to_string()];
        let doubled = [targets.as_slice(), targets.as_slice()].concat();
        let carry = (100_000_000 - crate::runtime::PROFILE_START as usize) / 6;
        let rq = DEFAULT_EVAL_RQ;
        for modifier in ["!", "\u{0002}"] {
            let wide = prepare_score_batch(&doubled, modifier, rq).unwrap();
            let narrow = prepare_score_batch(&targets, modifier, rq).unwrap();
            let mut source = ScoreWorker::new((&doubled, &wide), modifier);
            let mut actual = ScoreWorker::new((&targets, &narrow), modifier);
            let mut reference = ScoreWorker::new((&targets, &narrow), modifier);
            for block in [0, carry, carry + 1, 7] {
                ScoreProfileBlock::begin(&mut source.groups.round_scratch, true);
                source.run::<false>(block, rq);
                for (part, range) in [0..3, 3..6].into_iter().enumerate() {
                    let round = block * 2 + part;
                    ScoreProfileBlock::copy_round(&source.groups.round_scratch, &mut actual.groups.round_scratch, range);
                    actual.run::<false>(round, rq);
                    reference.run::<false>(round, rq);
                    let a = actual.runner.runtime();
                    let b = reference.runner.runtime();
                    assert_eq!(actual.summary.errors, 0);
                    assert_eq!(a.round, b.round);
                    assert_eq!(a.world, b.world);
                    assert_eq!((a.rng.i, a.rng.j, a.rng.main_val), (b.rng.i, b.rng.j, b.rng.main_val));
                    #[cfg(not(feature = "no_debug"))]
                    assert_eq!(a.rng.byte_count, b.rng.byte_count);
                    for (id, entity) in a.entities.iter() {
                        assert_eq!(
                            entity.template,
                            b.entities.get(id).unwrap().template,
                            "{modifier:?}, {round}, {id:?}"
                        );
                    }
                }
            }
        }
    }
}
