use std::borrow::Cow;
use std::collections::BTreeMap;

use serde::Serialize;

use super::{BATCH_MAX_ROUNDS, ScoreMatchGroups};
use crate::namerena::eval_name::WIN_RATE_EVAL_RQ;
use crate::namerena::{is_seed_line, normalized_namerena_lines};
use crate::runtime::{PreparedRuntimeRunner, RunUpdate, RuntimeRunner, default_custom_runtime_import_config};

/// 评分测试会话的错误：输入非法、runner 初始化失败与运行时推进失败三类。
///
/// 位于 runtime 机制层，不依赖适配层的 CliApiError；对外形态由 cli_api 边界的
/// `From<ScoreTestError>` 转换还原，错误码与信息保持不变。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScoreTestError {
    /// 输入不是单队名字集合（分队、空行或指定 seed）。
    InvalidInput(String),
    /// 默认配置或预构建 runner 初始化失败。
    RunnerInit(String),
    /// 单场对局初始化或推进失败。
    Runtime(String),
}

impl std::fmt::Display for ScoreTestError {
    /// 显示评分测试错误：区分输入、初始化与运行时三类。
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidInput(message) => f.write_str(message),
            Self::RunnerInit(message) => write!(f, "runtime runner init failed: {message}"),
            Self::Runtime(message) => write!(f, "runtime failed: {message}"),
        }
    }
}

impl std::error::Error for ScoreTestError {}

/// 评分测试固定的样本局数（10,000 场）。
pub const SCORE_TEST_TOTAL: usize = 10_000;

/// 一条技能消息在样本中的出现次数与占比。
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ScoreSkillFrequency {
    pub message: String,
    pub count: u64,
    pub frequency: f64,
}

/// 评分测试的进度快照：完成局数、得分、截断数与技能频率分布。
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ScoreTestProgress {
    pub completed: usize,
    pub total: usize,
    pub wins: usize,
    pub score: f64,
    pub truncated: usize,
    pub done: bool,
    pub skills: Vec<ScoreSkillFrequency>,
}

/// 固定样本的交互评分；逐帧累计被测本体的消息，不保留回放或改动普通批量评分路径。
pub struct ScoreTestSession {
    prepared: PreparedRuntimeRunner,
    runner: RuntimeRunner,
    groups: ScoreMatchGroups,
    subject_count: usize,
    completed: usize,
    wins: usize,
    truncated: usize,
    skills: BTreeMap<Cow<'static, str>, u64>,
    failure: Option<ScoreTestError>,
}

impl ScoreTestSession {
    /// 接收剥掉网页指令后的单队文本。强化仅切换陪测 profile 的修饰符。
    pub fn new(raw: &str, enhanced: bool) -> Result<Self, ScoreTestError> {
        let targets = normalized_namerena_lines(raw)
            .into_iter()
            .skip_while(String::is_empty)
            .collect::<Vec<_>>();
        if targets.is_empty()
            || targets
                .iter()
                .any(|name| matches!(name.as_str(), "" | "!" | "!test!") || is_seed_line(name))
        {
            return Err(ScoreTestError::InvalidInput("评分需要一组名字；不能分队或指定 seed。".into()));
        }

        let groups = ScoreMatchGroups::new(&targets, if enhanced { "!" } else { "\u{0002}" });
        let config = default_custom_runtime_import_config().map_err(|error| ScoreTestError::RunnerInit(format!("{error:?}")))?;
        let prepared = PreparedRuntimeRunner::from_custom_mixed_roster_with_eval_rq(&groups.groups, WIN_RATE_EVAL_RQ, config)
            .map_err(|error| ScoreTestError::RunnerInit(format!("{error:?}")))?;
        let runner = prepared.new_reusable_runner();
        Ok(Self {
            prepared,
            runner,
            // 小队别名可能展开为多名玩家，首个陪测实体之前才是被测成员。
            subject_count: groups.profile_player_ids[0],
            groups,
            completed: 0,
            wins: 0,
            truncated: 0,
            skills: BTreeMap::new(),
            failure: None,
        })
    }

    /// 推进至多 batch_size 场；完成后不再推进，复位失败后不再继续本批评分。
    pub fn step(&mut self, batch_size: usize) -> Result<(), ScoreTestError> {
        if let Some(error) = &self.failure {
            return Err(error.clone());
        }
        let end = self.completed.saturating_add(batch_size).min(SCORE_TEST_TOTAL);
        while self.completed < end {
            if let Err(error) = self.step_match() {
                self.failure = Some(error.clone());
                return Err(error);
            }
        }
        Ok(())
    }

    /// 执行单场评分对局：按当前完成局数设置分队轮次并复位 runner，逐帧累计技能消息，更新截断、胜场与完成数。
    fn step_match(&mut self) -> Result<(), ScoreTestError> {
        self.groups.set_round(self.completed);
        self.prepared
            .reset_score_groups_with_seed_and_eval_rq(
                &mut self.runner,
                &self.groups.groups,
                &self.groups.profile_player_ids,
                &self.groups.modifier,
                &self.groups.profile_team_rng,
                &mut self.groups.skill_buffers,
                &mut self.groups.identity_buffers,
                &mut self.groups.round_scratch,
                &mut self.groups.roster_buffers,
                &[],
                WIN_RATE_EVAL_RQ,
            )
            .map_err(|error| ScoreTestError::Runtime(format!("{error:?}")))?;

        for _ in 0..BATCH_MAX_ROUNDS {
            let outcome = self.runner.runtime_mut().run_minimal_round();
            if let Some(frame) = outcome.frame {
                for update in frame.updates.updates {
                    self.count_update(update);
                }
            }
            if outcome.winner_team.is_some() {
                break;
            }
        }
        self.truncated += usize::from(!self.runner.have_winner());
        self.wins += usize::from(self.runner.input_group_won(0));
        self.completed += 1;
        Ok(())
    }

    /// 累计一条帧更新中的被测本体技能消息：只统计施法者为跟踪目标、得分为正且为普通技能（排除 `[s_dmg0]`）的消息。
    fn count_update(&mut self, update: RunUpdate) {
        if update.has_caster
            && update.caster < self.subject_count
            && update.score > 0
            && update.message.contains("[0]")
            && !update.message.contains("[s_dmg0]")
        {
            *self.skills.entry(update.message).or_default() += 1;
        }
    }

    /// 构造当前进度快照；评分与频率以已完成局数为分母。
    pub fn progress(&self) -> ScoreTestProgress {
        let denominator = self.completed.max(1) as f64;
        ScoreTestProgress {
            completed: self.completed,
            total: SCORE_TEST_TOTAL,
            wins: self.wins,
            score: self.wins as f64 * 10_000.0 / denominator,
            truncated: self.truncated,
            done: self.completed == SCORE_TEST_TOTAL,
            skills: self
                .skills
                .iter()
                .map(|(message, &count)| ScoreSkillFrequency {
                    message: message.to_string(),
                    count,
                    frequency: count as f64 * 100.0 / denominator,
                })
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "new_skills")]
    #[test]
    fn score_session_counts_wither_from_the_ol_skill_list() {
        let raw = r#"Tik_Tok #IBxWzGZtr@Shabby_fish+ol:{"attrs":[83,96,84,94,94,93,86,347],"skills":{"sklwither":128},"name_factor_enabled":true}"#;
        let mut session = ScoreTestSession::new(raw, false).unwrap();
        session.step(16).unwrap();
        assert!(
            session
                .progress()
                .skills
                .iter()
                .any(|entry| entry.message.contains("[衰亡术]") && entry.count > 0)
        );
    }
    use crate::runtime::runtime_score;

    #[test]
    fn score_test_checkpoints_match_bulk_scoring_and_stop_at_limit() {
        for raw in ["alpha", "alpha\nalpha"] {
            for enhanced in [false, true] {
                let mut session = ScoreTestSession::new(raw, enhanced).unwrap();
                let targets = raw.lines().map(str::to_owned).collect::<Vec<_>>();
                let modifier = if enhanced { "!" } else { "\u{0002}" };
                for (batch, expected_completed) in [(1_000, 1_000), (usize::MAX, SCORE_TEST_TOTAL)] {
                    session.step(batch).unwrap();
                    let progress = session.progress();
                    let baseline = runtime_score(&targets, modifier, expected_completed, WIN_RATE_EVAL_RQ, 1).unwrap();
                    assert_eq!(progress.completed, expected_completed);
                    assert_eq!(progress.done, expected_completed == SCORE_TEST_TOTAL);
                    assert_eq!(progress.wins, baseline.wins, "{raw:?} enhanced={enhanced}");
                    assert_eq!(progress.score, baseline.score_10000());
                    assert_eq!(progress.truncated, baseline.guard_exhausted);
                    assert!(!progress.skills.is_empty());
                    for skill in progress.skills {
                        assert_eq!(skill.frequency, skill.count as f64 * 100.0 / expected_completed as f64);
                    }
                }
                let final_progress = session.progress();
                session.step(1).unwrap();
                assert_eq!(session.progress(), final_progress);
            }
        }
    }

    #[test]
    fn score_test_treats_consecutive_mixed_names_as_one_team() {
        let mut session = ScoreTestSession::new("alpha\r\nbeta", false).unwrap();
        let baseline = runtime_score(&["alpha".into(), "beta".into()], "\u{0002}", 128, WIN_RATE_EVAL_RQ, 1).unwrap();
        let initial = session.progress();
        session.step(0).unwrap();
        assert_eq!(session.progress(), initial);
        session.step(37).unwrap();
        session.step(91).unwrap();
        let progress = session.progress();
        assert_eq!(progress.completed, 128);
        assert_eq!(progress.wins, baseline.wins);
        assert_eq!(progress.truncated, baseline.guard_exhausted);
    }

    #[test]
    fn score_test_counts_only_qualifying_updates_from_subjects() {
        let mut session = ScoreTestSession::new("alpha\nbeta", false).unwrap();
        let mut missing_caster = RunUpdate::new("[0]无来源", 0, 0, 10);
        missing_caster.has_caster = false;
        for update in [
            RunUpdate::new("[0]发起攻击", 0, 2, 10),
            RunUpdate::new("[0]发起攻击", 1, 2, 10),
            RunUpdate::new("[0]陪测动作", 2, 0, 10),
            RunUpdate::new("[0]召唤物动作", 4, 0, 10),
            RunUpdate::new("[0]受到[2]点伤害[s_dmg0]", 0, 0, 10),
            RunUpdate::new("[0]无分值动作", 0, 0, 0),
            RunUpdate::new("没有施法者占位符", 0, 0, 10),
            missing_caster,
        ] {
            session.count_update(update);
        }
        assert_eq!(
            session.progress().skills,
            vec![ScoreSkillFrequency {
                message: "[0]发起攻击".into(),
                count: 2,
                frequency: 200.0,
            }]
        );
    }

    #[test]
    fn score_test_rejects_separate_teams_and_directives() {
        for raw in [
            "",
            "alpha\n \nbeta",
            "alpha\n\u{200b}\nbeta",
            "\u{200d}",
            "\u{2066}!test!\u{2069}\nalpha",
            "alpha\n\u{2028}se\u{2060}ed:123@!",
            "alpha\n\nseed:123",
            "alpha\nseed:123@!",
            "!test!\nalpha",
            "!\nalpha",
        ] {
            assert!(
                matches!(ScoreTestSession::new(raw, false), Err(ScoreTestError::InvalidInput(_))),
                "{raw:?}"
            );
        }
        for raw in ["alpha\nSEED:123", "alpha\nseed:123"] {
            assert!(ScoreTestSession::new(raw, false).is_ok(), "{raw:?}");
        }
    }

    #[test]
    fn invisible_seed_does_not_shift_dynamic_profile_slots() {
        let seed = "\u{200b}seed:7@!".to_owned();
        assert!(runtime_score(std::slice::from_ref(&seed), "!", 1, WIN_RATE_EVAL_RQ, 1).is_err());
        let actual = runtime_score(&[seed, "alpha".into()], "!", 64, WIN_RATE_EVAL_RQ, 1).unwrap();
        let expected = runtime_score(&["alpha".into()], "!", 64, WIN_RATE_EVAL_RQ, 1).unwrap();
        assert_eq!((actual.wins, actual.total, actual.errors), (expected.wins, 64, 0));
    }

    #[test]
    fn invisible_duplicate_targets_use_the_same_score_layout() {
        let raw = ["a\u{200b}lpha".to_owned(), "alpha".to_owned()];
        let clean = ["alpha".to_owned(), "alpha".to_owned()];
        let mut session = ScoreTestSession::new(&raw.join("\n"), false).unwrap();
        session.step(64).unwrap();
        let actual = runtime_score(&raw, "\x02", 64, WIN_RATE_EVAL_RQ, 1).unwrap();
        let expected = runtime_score(&clean, "\x02", 64, WIN_RATE_EVAL_RQ, 1).unwrap();
        assert_eq!(actual.wins, expected.wins);
        assert_eq!(session.progress().wins, expected.wins);
        assert_eq!(actual.errors, 0);
    }
}
