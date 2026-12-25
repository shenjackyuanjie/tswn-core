import assert from 'node:assert/strict';
import test from 'node:test';
import { buildReplayResultSummary } from '../examples/show-replay.js';

const actor = (id, extra = {}) => ({ id, display_name: `角色${id}`, alive: true, ...extra });
const players = [actor(0, { icon_class_id: 41 }), actor(1)];
const knockout = (caster_id, target_id) => ({
  caster_id, target_id, message_template: '[1]被击倒了', score: 50, tone: 'knockout',
});

function results(frames) {
  const { winners, losers } = buildReplayResultSummary({
    players, initial_states: players, frames, final_states: frames.at(-1).states, winner_ids: [0],
  });
  return [winners[0], losers[0]];
}

test('旧回放追溯分身链：分数和击杀归根，致命一击保留原始单位', () => {
  const clone = actor(5, { owner_id: 0 });
  const child = actor(14, { owner_id: 5 });
  const [owner, target] = results([
    { states: [...players, child, clone], updates: [
      { caster_id: 0, score: 954 }, { caster_id: 5, score: 1795 },
      { caster_id: 14, score: 994 }, knockout(14, 1),
    ] },
    { states: players, updates: [{ caster_id: 0, score: -1 }, { caster_id: null, score: 20 }] },
  ]);
  assert.equal(owner.score, 3793);
  assert.equal(owner.kills, 1);
  assert.equal(target.killed_by_id, 14);
  assert.equal(target.killed_by.display_label, '#14 角色14');
  assert.equal(target.killed_by.icon_class_id, 41);
});

test('显式根优先，包括 0；缺失间接主人、循环或断链不会误记分', () => {
  const [a, b] = results([{
    states: [...players, actor(2, { owner_id: 1, root_owner_id: 0 }),
      actor(3, { owner_id: 88, root_owner_id: 1 }), actor(4, { owner_id: 5 }),
      actor(5, { owner_id: 4 }), actor(6, { owner_id: 6 }), actor(7, { owner_id: 88 })],
    updates: [knockout(2, 1), { caster_id: 3, score: 123 },
      ...[4, 5, 6, 7].map(caster_id => ({ caster_id, score: 1000 }))],
  }]);
  assert.deepEqual([a.score, a.kills, b.score, b.kills], [50, 1, 123, 0]);
});

test('同帧护符复活仍计击倒，最后一次击倒者不被恢复或后续动作覆盖', () => {
  const [victim, player] = results([{
    states: [...players, actor(9, { owner_id: 1 })],
    updates: [knockout(1, 0), knockout(9, 0),
      { caster_id: 0, target_id: 0, message_template: '[0]使用[护身符]抵挡了一次死亡', score: 80 },
      { caster_id: 0, target_id: 0, tone: 'recover', score: 0 }],
  }]);
  assert.equal(player.kills, 2);
  assert.equal(victim.alive, true);
  assert.equal(victim.killed_by_id, 9);
  assert.equal(victim.score, 80);
});

test('分身被击倒也计击杀，但消失、胜者公告和单纯状态改变不计', () => {
  const [a, b] = results([{
    states: [actor(0), actor(1, { alive: false }), actor(2, { alive: false, owner_id: 1 })],
    updates: [knockout(0, 2),
      { caster_id: 0, target_id: 1, tone: 'damage', score: 12 },
      { caster_id: 0, target_id: 1, tone: 'knockout', message_template: '[1]消失了' },
      { caster_id: 0, target_id: 0, tone: 'knockout', message_template: '[0]获胜', is_win: true }],
  }]);
  assert.deepEqual([a.kills, a.killed_by_id, b.killed_by_id], [1, null, null]);
});
