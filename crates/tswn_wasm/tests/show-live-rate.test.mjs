import test from "node:test";
import assert from "node:assert/strict";
import { startLiveRate } from "../examples/show-live-rate.js";
import { chartSvg } from "../examples/show-rate-chart.js";

function fixture() {
  const requests = [];
  const views = [];
  let terminated = 0;
  const worker = { postMessage: msg => requests.push(msg), terminate: () => terminated++ };
  const source = { raw_input: "a\n\nb", sessionOptions: { max_rounds: 300 }, wasmFiles: { moduleUrl: "/pkg/core.js?v=1", wasmUrl: "/pkg/core.wasm?v=1" } };
  const rate = startLiveRate(source, 75, worker, (points, length, error) => {
    views.push({ points: points.slice(0, length), error });
  });
  const plan = { complete: false, frames: [
    { end: 3, frame: { round_index: 2 } },
    { end: 8, frame: { round_index: 6 } },
  ] };
  const deliver = (frameIndex, round, done = true) =>
    worker.onmessage({ data: { frameIndex, round, counts: [20, 10, 2], done } });
  return { source, rate, requests, views, deliver, plan, worker, terminated: () => terminated };
}

test("开局独立采样，预取和播放到半帧都不请求未来节点", () => {
  const { source, rate, requests, views, deliver, plan } = fixture();
  rate.seek(plan, 2);
  assert.deepEqual(requests, [{ frameIndex: -1, rawInput: source.raw_input, sessionOptions: source.sessionOptions, wasmFiles: source.wasmFiles, samples: 75 }]);
  deliver(-1, 0, false);
  assert.equal(views.at(-1).points[0].cursor, 0);
  rate.seek(plan, 3);
  assert.equal(requests.length, 1);
  deliver(-1, 0);
  assert.deepEqual(requests.at(-1), { frameIndex: 0, roundIndex: 2 });
  deliver(0, 3);
  assert.deepEqual(views.at(-1).points.map(p => [p.round, p.cursor]), [[0, 0], [3, 3]]);
});

test("后退裁剪图表，迟到的采样和回看的缓存都服从播放游标", () => {
  const { rate, requests, views, deliver, plan, terminated } = fixture();
  deliver(-1, 0);
  rate.seek(plan, 8);
  deliver(0, 3);
  deliver(1, 7, false);
  rate.seek(plan, 7);
  assert.deepEqual(views.at(-1).points.map(p => p.round), [0, 3]);
  rate.seek(plan, 0);
  deliver(1, 7);
  assert.deepEqual(views.at(-1).points.map(p => p.round), [0]);
  plan.complete = true;
  rate.seek(plan, 8);
  assert.deepEqual(views.at(-1).points.map(p => p.round), [0, 3, 7]);
  assert.deepEqual(requests.map(r => r.frameIndex), [-1, 0, 1]);
  assert.equal(terminated(), 1);
  rate.seek(plan, 0);
  assert.equal(views.at(-1).points.length, 1);
  const before = views.length;
  deliver(1, 7);
  assert.equal(views.length, before);
});

test("采样出错保留已有数据，换场后丢弃旧 Worker 消息", () => {
  const { rate, views, plan, worker, deliver, terminated } = fixture();
  deliver(-1, 0);
  rate.seek(plan, 3);
  worker.onmessage({ data: { error: "采样失败" } });
  assert.equal(views.at(-1).error, "采样失败");
  assert.equal(views.at(-1).points.length, 1);
  rate.dispose();
  assert.equal(terminated(), 1);
  deliver(0, 3);
  assert.equal(views.at(-1).points.length, 1);
});

test("横轴按真实回合间距绘图，未决场数计入分母", () => {
  const points = [0, 1, 4].map((round, cursor) => ({ round, cursor, counts: [5, 3, 2] }));
  const svg = chartSvg(points, 10, { ink: "black", line: "blue", paper: "white" }, true);
  const xs = [...svg.matchAll(/<circle cx="([\d.]+)" cy="[\d.]+" r="3.5"/g)].map(match => Number(match[1]));
  assert.equal(xs.length, 3);
  assert.equal((xs[2] - xs[1]) / (xs[1] - xs[0]), 3);
  assert.match(svg, /第 4 回合 · 第一队 50.00% · 第二队 30.00% · 未决 20.00% · 10\/10 场/);
});
