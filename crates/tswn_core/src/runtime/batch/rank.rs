use std::ops::Range;

use super::{BATCH_MAX_ROUNDS, BATCH_PARALLEL_THRESHOLD, profile_seed_for_round, resolve_win_rate_workers};
use crate::runtime::{CustomRuntimeImportError, PreparedRuntimeRunner, RuntimeRunner};

/// 同一批对局的名次计数。行按输入队伍排列，第 0 列为第一名。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RankCounts {
    pub total: usize,
    pub unresolved: usize,
    pub counts: Vec<Vec<usize>>,
}

/// 从弱到强排序，机制直接宣告的胜者优先于其他仍存活的队伍。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Finish {
    Eliminated(usize),
    Surviving,
    Winner,
}

impl RankCounts {
    /// 建立有 teams 行、teams 列的空名次表。
    pub fn new(teams: usize) -> Self {
        Self {
            total: 0,
            unresolved: 0,
            counts: vec![vec![0; teams]; teams],
        }
    }

    /// 同一阵容的互不重叠分片逐格累加。
    pub fn merge(&mut self, other: Self) {
        assert_eq!(self.counts.len(), other.counts.len(), "名次表队伍数不同");
        self.total += other.total;
        self.unresolved += other.unresolved;
        for (row, other_row) in self.counts.iter_mut().zip(other.counts) {
            for (count, other_count) in row.iter_mut().zip(other_row) {
                *count += other_count;
            }
        }
    }

    /// 记录一场已经结束的对局，沿用批量名次统计的并列与未决规则。
    pub fn record_battle(&mut self, runner: &RuntimeRunner) {
        let mut finishes = Vec::with_capacity(self.counts.len());
        self.record(runner, &mut finishes);
    }

    fn record(&mut self, runner: &RuntimeRunner, finishes: &mut Vec<(Finish, usize)>) {
        self.total += 1;
        let world = &runner.runtime.world;
        let Some(winner) = world.winner_team() else {
            self.unresolved += 1;
            return;
        };

        finishes.clear();
        for (input_team, members) in runner.input_groups().iter().enumerate() {
            // seed 会重排运行时队号。按本局原始成员映射回输入队伍，召唤物仍计入所属队的存活视图。
            let finish = members
                .iter()
                .filter_map(|&id| runner.runtime.entities.get(id))
                .map(|entity| {
                    let team = entity.runtime.team;
                    if team == winner {
                        Finish::Winner
                    } else if world.team_alive(team).is_some_and(|alive| !alive.is_empty()) {
                        Finish::Surviving
                    } else {
                        Finish::Eliminated(world.last_team_elimination(team))
                    }
                })
                .max()
                .unwrap_or(Finish::Eliminated(0));
            finishes.push((finish, input_team));
        }
        finishes.sort_unstable_by_key(|a| std::cmp::Reverse(a.0));
        let mut previous = None;
        let mut column = 0;
        for (position, &(finish, input_team)) in finishes.iter().enumerate() {
            if previous != Some(finish) {
                column = position;
                previous = Some(finish);
            }
            self.counts[input_team][column] += 1;
        }
    }
}

/// 使用胜率批处理相同的绝对局号与回合上限，每局只运行一次。
/// 名次按最后淘汰顺序计算，并列时跳过占用的名次（如 1、2、2、4）。未决局只计入总数和未决数。
pub fn prepared_rank_counts(
    prepared: &PreparedRuntimeRunner,
    rounds: Range<usize>,
    thread: u32,
) -> Result<RankCounts, CustomRuntimeImportError> {
    let workers = resolve_win_rate_workers(thread, rounds.len());
    if workers == 1 || rounds.len() < BATCH_PARALLEL_THRESHOLD {
        return rank_range(prepared, rounds);
    }
    let chunk = rounds.len().div_ceil(workers);
    std::thread::scope(|scope| {
        let first_end = rounds.start + chunk;
        let mut handles = Vec::with_capacity(workers - 1);
        for start in (first_end..rounds.end).step_by(chunk) {
            let end = start.saturating_add(chunk).min(rounds.end);
            handles.push(scope.spawn(move || rank_range(prepared, start..end)));
        }
        let mut result = rank_range(prepared, rounds.start..first_end)?;
        for handle in handles {
            result.merge(handle.join().expect("名次统计线程异常退出")?);
        }
        Ok(result)
    })
}

fn rank_range(prepared: &PreparedRuntimeRunner, rounds: Range<usize>) -> Result<RankCounts, CustomRuntimeImportError> {
    let mut runner = prepared.new_reusable_runner();
    runner.runtime.world.track_team_eliminations();
    let teams = runner.input_groups().len();
    let mut result = RankCounts::new(teams);
    let mut finishes = Vec::with_capacity(teams);
    let mut seed = String::new();
    for round in rounds {
        prepared.reset_with_seed(&mut runner, profile_seed_for_round(&mut seed, round))?;
        runner.run_to_completion_prevalidated(BATCH_MAX_ROUNDS);
        result.record(&runner, &mut finishes);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rank_range_accepts_the_last_representable_sample() {
        let groups = vec![vec!["甲".into()], vec!["乙".into()]];
        let prepared = RuntimeRunner::prepare_groups(&groups).unwrap();
        let last = prepared_rank_counts(&prepared, usize::MAX - 1..usize::MAX, 1).unwrap();
        assert_eq!((last.total, last.unresolved), (1, 0));
        assert_eq!(last.counts[0][0] + last.counts[1][0], 1);
    }

    #[test]
    fn rank_uses_last_elimination_and_resets_between_games() {
        let groups = vec![
            vec!["甲".into(), "戊".into()],
            vec!["乙".into()],
            vec!["丙".into()],
            vec!["丁".into()],
        ];
        let prepared = RuntimeRunner::prepare_groups(&groups).unwrap();
        let mut runner = prepared.new_with_seed(&[]).unwrap();
        let members = runner.input_groups().to_vec();
        let teams: Vec<_> = members
            .iter()
            .map(|group| runner.runtime.entities.get(group[0]).unwrap().runtime.team)
            .collect();
        let world = &mut runner.runtime.world;
        world.track_team_eliminations();
        world.remove_alive(members[0][0], teams[0]);
        assert_eq!(world.last_team_elimination(teams[0]), 0);
        world.remove_alive(members[1][0], teams[1]);
        world.remove_alive(members[2][0], teams[2]);
        world.revive_alive(members[1][0], teams[1]);
        world.remove_alive(members[0][1], teams[0]);
        world.remove_alive(members[1][0], teams[1]);
        assert_eq!(world.sync_winner_from_alive_views(), Some(teams[3]));

        let mut table = RankCounts::new(4);
        table.record(&runner, &mut Vec::new());
        assert_eq!(table.counts, [[0, 0, 1, 0], [0, 1, 0, 0], [0, 0, 0, 1], [1, 0, 0, 0]]);
        prepared.reset_with_seed(&mut runner, &[]).unwrap();
        assert!(teams.iter().all(|&team| runner.runtime.world.last_team_elimination(team) == 0));
    }

    #[test]
    fn declared_winner_precedes_survivors_and_unresolved_games_have_no_places() {
        let groups = vec![vec!["甲".into()], vec!["乙".into()], vec!["丙".into()], vec!["丁".into()]];
        let mut runner = RuntimeRunner::new_from_groups_with_seed(&groups, &[]).unwrap();
        let mut table = RankCounts::new(4);
        let mut buffer = Vec::new();
        assert!(runner.run_to_completion_prevalidated(0).guard_exhausted);
        table.record(&runner, &mut buffer);
        assert_eq!((table.total, table.unresolved), (1, 1));
        assert!(table.counts.iter().flatten().all(|&count| count == 0));

        let first = runner.input_groups()[0][0];
        let fourth = runner.input_groups()[3][0];
        let winner = runner.runtime.entities.get(first).unwrap().runtime.team;
        let eliminated = runner.runtime.entities.get(fourth).unwrap().runtime.team;
        let world = &mut runner.runtime.world;
        world.track_team_eliminations();
        world.remove_alive(fourth, eliminated);
        world.remove_alive(first, winner);
        world.declare_winner(winner);
        table.record(&runner, &mut buffer);
        assert_eq!((table.total, table.unresolved), (2, 1));
        assert_eq!(table.counts, [[1, 0, 0, 0], [0, 1, 0, 0], [0, 1, 0, 0], [0, 0, 0, 1]]);
    }
}
