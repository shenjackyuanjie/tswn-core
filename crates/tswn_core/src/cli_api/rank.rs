use crate::namerena::eval_name::WIN_RATE_EVAL_RQ;
use crate::runtime::{
    PreparedRuntimeRunner, RankCounts, RuntimeRunner, default_custom_runtime_import_config, prepared_rank_counts,
};

use super::{
    CliApiError, CliApiResult, custom_runtime_import_error, default_custom_runtime_profile_error, ensure_win_rate_group_count,
    invalid_input,
};

/// 每行对应一支输入队伍，从左到右依次为第一名到末名。百分比以全部模拟场数为分母。
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct RankDistribution {
    pub teams: Vec<Vec<String>>,
    pub counts: Vec<Vec<usize>>,
    pub percentages: Vec<Vec<f64>>,
    pub total: usize,
    pub unresolved: usize,
}

/// 分批采样同一阵容，每次从下一局开始，使用与胜率接口一致的 seed 序列。
pub struct RankDistributionSession {
    teams: Vec<Vec<String>>,
    prepared: PreparedRuntimeRunner,
    tally: RankCounts,
}

impl RankDistributionSession {
    /// 输入按普通对局规则分队，采样使用固定阵容胜率的 seed 序列。
    pub fn new(raw: &str, eval_rq: Option<f64>) -> CliApiResult<Self> {
        let (teams, _) =
            RuntimeRunner::try_split_namerena_roster(raw.to_owned()).map_err(|error| invalid_input(error.to_string()))?;
        ensure_win_rate_group_count(&teams)?;
        let config = default_custom_runtime_import_config().map_err(default_custom_runtime_profile_error)?;
        let prepared =
            PreparedRuntimeRunner::from_custom_mixed_roster_with_eval_rq(&teams, eval_rq.unwrap_or(WIN_RATE_EVAL_RQ), config)
                .map_err(custom_runtime_import_error)?;
        Ok(Self {
            tally: RankCounts::new(teams.len()),
            teams,
            prepared,
        })
    }

    /// 追加 count 场，整批成功后才合并计数。thread 为 0 时自动选择线程数。
    pub fn step(&mut self, count: usize, thread: u32) -> CliApiResult<()> {
        let start = self.tally.total;
        let end = start
            .checked_add(count)
            .ok_or_else(|| CliApiError::InvalidArgument("累计采样场数超出范围".into()))?;
        let part = prepared_rank_counts(&self.prepared, start..end, thread).map_err(custom_runtime_import_error)?;
        self.tally.merge(part);
        Ok(())
    }

    /// 返回当前累计结果的独立快照。无样本时各格为零。
    pub fn result(&self) -> RankDistribution {
        let denominator = self.tally.total.max(1) as f64;
        let percentages = self
            .tally
            .counts
            .iter()
            .map(|row| row.iter().map(|&n| n as f64 * 100.0 / denominator).collect())
            .collect();
        RankDistribution {
            teams: self.teams.clone(),
            counts: self.tally.counts.clone(),
            percentages,
            total: self.tally.total,
            unresolved: self.tally.unresolved,
        }
    }
}

/// 在同一批 n 场对局里统计全部输入队伍的名次。未决局计入 total 和 unresolved，各名次不计数。
pub fn rank_distribution(raw: &str, n: usize, eval_rq: Option<f64>, thread: u32) -> CliApiResult<RankDistribution> {
    let mut session = RankDistributionSession::new(raw, eval_rq)?;
    session.step(n, thread)?;
    Ok(session.result())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rank_distribution_uses_one_shared_sample_across_teams_threads_and_steps() {
        let raw = "甲\n丁\n\n乙\n\n丙";
        let serial = rank_distribution(raw, 128, None, 1).unwrap();
        assert_eq!(serial.teams, [vec!["甲", "丁"], vec!["乙"], vec!["丙"]]);
        assert_eq!(serial, rank_distribution(raw, 128, None, 4).unwrap());
        assert_eq!(
            serial.counts[0][0],
            super::super::win_rate_summary(raw, 128, None, 1).unwrap().wins
        );
        assert_eq!((serial.total, serial.unresolved), (128, 0));
        for rank in 0..3 {
            assert_eq!(serial.counts.iter().map(|row| row[rank]).sum::<usize>(), 128);
        }
        for (row, percentages) in serial.counts.iter().zip(&serial.percentages) {
            assert_eq!(row.iter().sum::<usize>(), 128);
            for (count, percent) in row.iter().zip(percentages) {
                assert_eq!(*percent, *count as f64 * 100.0 / 128.0);
            }
        }
        let mut session = RankDistributionSession::new(raw, None).unwrap();
        session.step(3, 1).unwrap();
        let prefix = session.result();
        session.step(125, 4).unwrap();
        assert_eq!(prefix.total, 3);
        assert_eq!(session.result(), serial);
    }

    #[test]
    fn rank_distribution_validates_real_teams_and_handles_empty_samples() {
        assert!(rank_distribution("甲\nseed:7@!", 1, None, 1).is_err());
        let empty = rank_distribution("甲\nseed:7@!\n乙", 0, None, 0).unwrap();
        assert_eq!(empty.teams, [vec!["甲"], vec!["乙"]]);
        assert_eq!((empty.total, empty.unresolved), (0, 0));
        assert_eq!(empty.counts, [[0, 0], [0, 0]]);
        assert_eq!(empty.percentages, [[0.0, 0.0], [0.0, 0.0]]);
    }

    #[test]
    fn invisible_seed_is_not_a_team_or_score_target() {
        use super::super::{score, win_rate_summary};

        let seed = "\u{200b}se\u{2060}ed:7@!";
        let raw = format!("{seed}\n甲");
        assert!(rank_distribution(&raw, 1, None, 1).is_err());
        assert!(win_rate_summary(&raw, 1, None, 1).is_err());
        assert!(score(seed, 1, "normal", None, 1).is_err());
        let actual = score(&raw, 64, "normal", None, 1).unwrap();
        let expected = score("甲", 64, "normal", None, 1).unwrap();
        assert_eq!((actual.wins, actual.total, actual.errors), (expected.wins, 64, 0));
    }
}
