import assert from "node:assert/strict";
import { test } from "node:test";

import { parseScoreTestInput, rankTableHtml, runRankDistribution, runScoreTest, scoreCheckpointHtml, startScoreWorker } from "../examples/show-score-test.js";

test("识别四种评分输入，不改变普通对局入口", () => {
  assert.equal(parseScoreTestInput("alpha\n\nbeta"), null);
  assert.equal(parseScoreTestInput("!test!alpha\nbeta"), null);
  assert.equal(parseScoreTestInput("alpha\n!test!"), null);
  for (const [body, enhanced, label] of [
    ["alpha", false, "普通评分"],
    ["alpha\nalpha", false, "普通单挑"],
    ["alpha", true, "强化评分"],
    ["alpha\nalpha", true, "强化单挑"],
    ["alpha\nbeta", false, "普通组队评分"],
  ]) {
    const input = `\uFEFF\r\n  !test! \r\n\r\n${enhanced ? "!\r\n\r\n" : ""}${body.replaceAll("\n", "\r\n")}\r\n`;
    assert.deepEqual(parseScoreTestInput(input), { input: body, enhanced, label });
  }
  for (const raw of ["!test!", "!test!\n!", "!test!\n!test!\nalpha", "!test!\nalpha\nseed:1"]) {
    assert.throws(() => parseScoreTestInput(raw), /请输入名字/);
  }
});

test("空行才分队测胜率，连续不同名仍对陪测队伍评分", () => {
  const first = "黄石00426989047203@abruce";
  const second = "Ⅹ q5H2HO5@新纪元";
  assert.deepEqual(parseScoreTestInput(`!test!\n${first}\n${second}`), {
    input: `${first}\n${second}`, enhanced: false, label: "普通组队评分",
  });
  assert.deepEqual(parseScoreTestInput(`!test!\r\n\r\n${first}\r\n \r\n${second}`), {
    input: `${first}\n \n${second}`, groups: [[first], [second]], label: "名次概率",
  });
  assert.deepEqual(parseScoreTestInput("!test!\nalpha\nbeta\n\ngamma\n\ndelta").groups, [
    ["alpha", "beta"], ["gamma"], ["delta"],
  ]);
  assert.throws(() => parseScoreTestInput("!test!\n!\nalpha\n\nbeta"), /仅用于强化陪测/);
});

test("同场统计三队的全部名次，并在两个检查点显示累计概率", () => {
  const groups = [["alpha", "beta"], ["Ⅹ q5H2HO5@新纪元"], ["<delta>"]];
  const inputs = [];
  const steps = [];
  const checkpoints = [];
  let freed = 0;
  class Session {
    total = 0;
    constructor(raw) { inputs.push(raw); }
    step(count) {
      steps.push(count);
      this.total += count;
      const counts = [[this.total - 1, 0, 0], [0, 0, this.total - 1], [0, this.total - 1, 0]];
      return { teams: groups, total: this.total, unresolved: 1, counts,
        percentages: counts.map(row => row.map(n => n * 100 / this.total)) };
    }
    free() { freed++; }
  }
  runRankDistribution({ RankDistributionSession: Session }, groups, progress => checkpoints.push(progress));
  assert.deepEqual(inputs, ["alpha\nbeta\n\nⅩ q5H2HO5@新纪元\n\n<delta>"]);
  assert.deepEqual(steps, [1000, 9000]);
  assert.deepEqual(checkpoints.map(p => [p.table.total, p.done]), [[1000, false], [10000, true]]);
  assert.equal(freed, 1);
  const html = rankTableHtml(checkpoints.at(-1).table);
  assert.match(html, /第1名.*第2名.*第3名/);
  assert.match(html, /99\.99%/);
  assert.match(html, /未决 1 场/);
  assert.match(html, /&lt;delta&gt;/);
});

test("同一会话累计推进两个检查点并释放", () => {
  const steps = [];
  const checkpoints = [];
  let freed = 0;
  class Session {
    completed = 0;
    constructor(input, enhanced) {
      assert.equal(input, "alpha\nalpha");
      assert.equal(enhanced, true);
    }
    step(count) {
      steps.push(count);
      this.completed += count;
    }
    progress() {
      return { completed: this.completed, total: 10000, done: this.completed === 10000 };
    }
    free() { freed++; }
  }
  runScoreTest({ ScoreTestSession: Session }, { input: "alpha\nalpha", enhanced: true }, progress => checkpoints.push(progress.completed));
  assert.deepEqual(steps, [1000, 9000]);
  assert.deepEqual(checkpoints, [1000, 10000]);
  assert.equal(freed, 1);
});

test("评分失败时仍释放 WASM 会话", () => {
  let freed = false;
  class FailingSession {
    step() { throw new Error("runtime failed"); }
    free() { freed = true; }
  }
  assert.throws(() => runScoreTest({ ScoreTestSession: FailingSession }, { input: "alpha" }, assert.fail), /runtime failed/);
  assert.equal(freed, true);
});

test("停止后丢弃旧 Worker 的迟到消息，完成或出错时自动终止", () => {
  const input = { input: "alpha", enhanced: false };
  for (const end of ["cancel", "done", "error"]) {
    const scores = [];
    const errors = [];
    let terminated = 0;
    const worker = {
      postMessage(value) { assert.deepEqual(value, input); },
      terminate() { terminated++; },
    };
    const stop = startScoreWorker(input, { onCheckpoint: progress => scores.push(progress), onError: message => errors.push(message) }, () => worker);
    const first = { completed: 1000, done: false };
    const final = { completed: 10000, done: true };
    worker.onmessage({ data: { type: "checkpoint", progress: first } });
    if (end === "cancel") stop();
    if (end === "done") worker.onmessage({ data: { type: "checkpoint", progress: final } });
    if (end === "error") worker.onerror({ message: "worker failed" });
    worker.onmessage({ data: { type: "checkpoint", progress: final } });
    worker.onerror({ message: "late error" });
    stop();
    assert.equal(terminated, 1);
    assert.deepEqual(scores, end === "done" ? [first, final] : [first]);
    assert.deepEqual(errors, end === "error" ? ["worker failed"] : []);
  }
});

test("检查点展示累计评分、转义的动作文本和每百局频率", () => {
  const html = scoreCheckpointHtml({
    completed: 1000, total: 10000, score: 2450, wins: 245, truncated: 1,
    skills: [
      { message: "[0]发起攻击", count: 1350, frequency: 135 },
      { message: "[0]<img>[s_fire]", count: 400, frequency: 40 },
    ],
  });
  assert.match(html, /10%/);
  assert.match(html, /2450\.00/);
  assert.match(html, /截断：1 场/);
  assert.match(html, /135\.00%/);
  assert.match(html, /&lt;img&gt;/);
  assert.doesNotMatch(html, /<img>|\[s_fire\]/);
});
