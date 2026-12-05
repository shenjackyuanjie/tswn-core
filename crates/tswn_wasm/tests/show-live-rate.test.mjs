import test from "node:test";
import assert from "node:assert/strict";
import { startLiveRate } from "../examples/show-live-rate.js";
import { chartSvg, createRateChart } from "../examples/show-rate-chart.js";
import { rateTeams } from "../examples/show-rate-summary.js";
import { createMultiRateChart, multiRateRadar, multiRateRows } from "../examples/show-rate-multi.js";
import { multiRateLineSvg } from "../examples/show-rate-lines.js";

function fixture() {
  const requests = [];
  const views = [];
  let terminated = 0;
  const worker = { postMessage: msg => requests.push(msg), terminate: () => terminated++ };
  const source = { raw_input: "a\n\nb", sessionOptions: { max_rounds: 300 }, wasmFiles: { moduleUrl: "/pkg/core.js?v=1", wasmUrl: "/pkg/core.wasm?v=1" } };
  const rate = startLiveRate(source, 75, worker, (points, length, error, pending) => {
    views.push({ points: points.slice(0, length), error, pending });
  });
  const plan = { complete: false, frames: [
    { end: 3, frame: { round_index: 2 } },
    { end: 8, frame: { round_index: 6 } },
  ] };
  const deliver = (frameIndex, round, done = true, counts = done ? [43, 30, 2] : [20, 10, 2]) =>
    worker.onmessage({ data: { frameIndex, round, counts, done } });
  return { source, rate, requests, views, deliver, plan, worker, terminated: () => terminated };
}

test("一次启动后台就能算到终局，尚未播完的帧不会提前显示", () => {
  const { source, rate, requests, views, deliver, plan, worker, terminated } = fixture();
  assert.deepEqual(requests, [{ frameIndex: -1, rawInput: source.raw_input, sessionOptions: source.sessionOptions, wasmFiles: source.wasmFiles, samples: 75 }]);
  deliver(-1, 0, false);
  assert.deepEqual(views.at(-1).points, []);
  assert.equal(views.at(-1).pending.round, 0);
  deliver(-1, 0);
  assert.equal(views.at(-1).points[0].cursor, 0);
  deliver(0, 3);
  deliver(1, 7);
  worker.onmessage({ data: { complete: true } });
  assert.equal(terminated(), 1);
  assert.equal(requests.length, 1);
  rate.seek(plan, 2);
  assert.equal(views.at(-1).points.length, 1);
  rate.seek(plan, 3);
  assert.deepEqual(views.at(-1).points.map(p => [p.round, p.cursor]), [[0, 0], [3, 3]]);
  rate.seek(plan, 8);
  assert.deepEqual(views.at(-1).points.map(p => [p.round, p.cursor]), [[0, 0], [3, 3], [7, 8]]);
});

test("后退裁剪图表，迟到的采样和回看的缓存都服从播放游标", () => {
  const { rate, requests, views, deliver, plan, worker, terminated } = fixture();
  deliver(-1, 0);
  rate.seek(plan, 8);
  deliver(0, 3);
  deliver(1, 7, false);
  assert.deepEqual(views.at(-1).points.map(p => p.round), [0, 3]);
  assert.equal(views.at(-1).pending.round, 7);
  rate.seek(plan, 7);
  assert.deepEqual(views.at(-1).points.map(p => p.round), [0, 3]);
  assert.equal(views.at(-1).pending, null);
  rate.seek(plan, 0);
  deliver(1, 7);
  assert.deepEqual(views.at(-1).points.map(p => p.round), [0]);
  worker.onmessage({ data: { complete: true } });
  rate.seek(plan, 8);
  assert.deepEqual(views.at(-1).points.map(p => p.round), [0, 3, 7]);
  assert.deepEqual(requests.map(r => r.frameIndex), [-1]);
  assert.equal(terminated(), 1);
  rate.seek(plan, 0);
  assert.equal(views.at(-1).points.length, 1);
  const before = views.length;
  deliver(1, 7);
  assert.equal(views.length, before);
});

function chartFixture() {
  const coords = [];
  const points = {
    get numberOfItems() { return coords.length; },
    appendItem(point) { coords.push(point); },
    removeItem(index) { coords.splice(index, 1); },
    clear() { coords.length = 0; },
  };
  const series = { querySelector: () => ({ points }), setAttribute(name, value) { this[name] = value; } };
  const markers = {}, ticks = {}, caption = {};
  const parts = { ".rate-series": series, ".rate-markers": markers, ".rate-ticks": ticks };
  const svg = { querySelector: key => parts[key], createSVGPoint: () => ({}) };
  const teams = ["甲", "乙"].map(name => [{ name, icon: "" }]);
  const badges = teams.map(() => ({ style: { setProperty() {}, removeProperty() {} }, classList: { toggle() {} } }));
  const progress = {}, unresolved = {};
  const summary = { querySelector: key => key === "small" ? unresolved : progress, querySelectorAll: () => badges };
  const elements = { ".rate-plot": { firstElementChild: svg }, ".rate-caption": caption, ".rate-save": {},
    ".rate-chart-nav input": {}, ".rate-follow": {}, ".rate-chart-window": {}, ".rate-summary": summary };
  const chart = createRateChart({ querySelector: key => elements[key] }, 75, () => {}, teams);
  return { chart, markers, caption, coords, series, ticks, badges, progress, unresolved };
}

test("胜率名单和队首头像按输入队伍对应 Core 的胜场数组", () => {
  const players = [[1, "乙"], [0, "甲"], [1, "丙"]].map(([group, name]) => ({
    input_team_index: group, team_index: 1 - group, id_name: name, display_name: "简称", icon_key: name,
  }));
  const display = { state: p => p, iconBase64: new Map(players.map(p => [p.icon_key, p.id_name])) };
  const teams = rateTeams(players, display);
  assert.deepEqual(teams.map(t => t.map(p => p.name)), [["甲"], ["乙", "丙"]]);
  assert.deepEqual(teams.map(t => t[0].icon), ["data:image/png;base64,甲", "data:image/png;base64,乙"]);
  const multi = [...players, { input_team_index: 2, id_name: "丁", display_name: "简称", icon_key: "丁" }];
  display.iconBase64.set("丁", "丁");
  assert.deepEqual(rateTeams(multi, display).map(team => team.map(p => p.name)), [["甲"], ["乙", "丙"], ["丁"]]);
});

test("多队条形图分别按获胜概率和期望名次排序，未决场次不产生名次", () => {
  const teams = [[{ name: "甲" }], [{ name: "乙" }], [{ name: "丙" }]];
  const point = { completed: 10, unresolved: 2, wins: [3, 4, 1], rankSums: [13, 16, 19] };
  const win = multiRateRows(teams, point, "win");
  assert.deepEqual(win.map(row => row.index), [1, 0, 2]);
  assert.deepEqual(win.map(row => row.value), [40, 30, 10]);
  const rank = multiRateRows(teams, point, "rank");
  assert.deepEqual(rank.map(row => row.index), [0, 1, 2]);
  assert.deepEqual(rank.map(row => row.value), [1.625, 2, 2.375]);
  const unresolved = { completed: 2, unresolved: 2, wins: [0, 0, 0], rankSums: [0, 0, 0] };
  assert.deepEqual(multiRateRows(teams, unresolved, "rank").map(row => row.value), [null, null, null]);
});

test("多队采样从回放帧读取存活队伍数，快退恢复开局刻度", () => {
  const requests = [];
  const worker = { postMessage: message => requests.push(message), terminate() {} };
  const initialStates = [0, 1, 2, 3].map(team_index => ({ team_index, alive: true }));
  const source = { raw_input: "1\n\n2\n\n3\n\n4", sessionOptions: {}, wasmFiles: {}, teamCount: 4, initialStates };
  let displayed;
  const rate = startLiveRate(source, 100, worker, (points, length) => { displayed = points[length - 1]; });
  assert.equal(requests[0].teamCount, 4);
  worker.onmessage({ data: { frameIndex: -1, round: 0, done: true } });
  assert.equal(displayed.aliveTeams, 4);
  const states = initialStates.map(state => state.team_index === 1 ? { ...state, alive: false } : state);
  states.push({ team_index: 1, alive: false }); // 使魔随第二队最后一名角色离场。
  const plan = { frames: [{ end: 3, frame: { round_index: 15, states } }] };
  worker.onmessage({ data: { frameIndex: 0, round: 16, done: true } });
  assert.equal(displayed.aliveTeams, 4);
  rate.seek(plan, 3);
  assert.equal(displayed.aliveTeams, 3);
  rate.seek(plan, 0);
  assert.equal(displayed.aliveTeams, 4);
  rate.seek(plan, 3);
  assert.equal(displayed.aliveTeams, 3);
  assert.equal(requests.length, 1);
});

test("多队雷达图按输入队伍排列，以当前最优值为外圈", () => {
  const teams = [[{ name: "a" }], [{ name: "b" }], [{ name: "c" }]];
  const point = { completed: 10, unresolved: 2, wins: [0, 6, 2], rankSums: [16, 14, 18] };
  const win = multiRateRadar(multiRateRows(teams, point, "win", true), "win");
  assert.match(win.caption, /中心 0\.00%，外圈 60\.00%/);
  assert.match(win.svg, /<polygon points="180\.00,180\.00 288\.25,242\.50 143\.92,200\.83" fill="#2484e4"/);
  const rank = multiRateRadar(multiRateRows(teams, point, "rank", true), "rank", { aliveTeams: 3 });
  assert.match(rank.caption, /中心 3（存活队伍数），外圈 1\.75/);
  assert.match(rank.svg, /<polygon points="180\.00,80\.00 288\.25,242\.50 115\.05,217\.50" fill="#2484e4"/);
  const eliminated = { ...point, rankSums: [15, 9, 24] };
  const afterElimination = multiRateRadar(multiRateRows(teams, eliminated, "rank", true), "rank", { aliveTeams: 2 });
  assert.match(afterElimination.caption, /中心 2（存活队伍数），外圈 1\.13/);
  assert.match(afterElimination.svg, /<polygon points="180\.00,162\.14 288\.25,242\.50 180\.00,180\.00" fill="#2484e4"/);
  const terminal = { completed: 1, unresolved: 0, rankSums: [2, 1, 3] };
  const finalRank = multiRateRadar(multiRateRows(teams, terminal, "rank", true), "rank", { aliveTeams: 1 });
  assert.match(finalRank.caption, /中心 1（存活队伍数），外圈 1\.00/);
  assert.match(finalRank.svg, /<polygon points="180\.00,180\.00 288\.25,242\.50 180\.00,180\.00" fill="#2484e4"/);
  const tied = multiRateRadar(multiRateRows(teams, { ...point, rankSums: [16, 16, 16] }, "rank", true), "rank", { aliveTeams: 3 });
  assert.match(tied.caption, /中心 3（存活队伍数），外圈 2\.00/);
  assert.match(tied.svg, /<polygon points="180\.00,55\.00 288\.25,242\.50 71\.75,242\.50" fill="#2484e4"/);
  const unresolved = { ...point, unresolved: 10, wins: [0, 0, 0] };
  const unavailable = multiRateRadar(multiRateRows(teams, unresolved, "rank", true), "rank");
  assert.match(unavailable.caption, /暂无名次/);
  assert.equal(unavailable.svg, "");
  const zero = multiRateRadar(multiRateRows(teams, unresolved, "win", true), "win");
  assert.match(zero.svg, /<polygon points="180\.00,180\.00 180\.00,180\.00 180\.00,180\.00" fill="#2484e4"/);
});

test("多队折线按所选队伍和实际回合画点，未决的排名期望留空", () => {
  const points = [
    { round: 0, cursor: 0, completed: 4, unresolved: 0, wins: [2, 1, 1], rankSums: [7, 8, 9] },
    { round: 2, cursor: 4, completed: 4, unresolved: 4, wins: [0, 0, 0], rankSums: [0, 0, 0] },
    { round: 6, cursor: 8, completed: 4, unresolved: 0, wins: [0, 4, 0], rankSums: [8, 4, 12] },
  ];
  const theme = { ink: "black", line: "blue", grid: "gray" };
  const first = multiRateLineSvg(points, 3, 0, "win", 3, theme, true);
  const second = multiRateLineSvg(points, 3, 1, "win", 3, theme, true);
  assert.match(first, /points="44\.00,76\.00 138\.33,136\.00 327\.00,136\.00"/);
  assert.match(second, /points="44\.00,106\.00 138\.33,136\.00 327\.00,16\.00"/);
  const rank = multiRateLineSvg(points, 3, 1, "rank", 3, theme, true);
  assert.deepEqual([...rank.matchAll(/<polyline points="([^"]+)"/g)].map(match => match[1]), ["44.00,76.00", "327.00,16.00"]);
  assert.doesNotMatch(rank, /data-cursor="4"/);
  assert.doesNotMatch(multiRateLineSvg(points, 2, 1, "rank", 3, theme, true), /data-cursor="8"/);
});

test("密集的多人折线悬停到历史回合并高亮，快退后清除失效的提示", () => {
  const marker = { setAttribute(name, value) { this[name] = value; } };
  const svg = {
    querySelector: () => marker,
    createSVGPoint: () => ({ matrixTransform() { return this; } }),
    getScreenCTM: () => ({ inverse() {} }),
  };
  const buttons = ["win-line", "rank-line"].map(mode => ({ dataset: { mode }, setAttribute() {} }));
  const note = {};
  const bars = { querySelector: () => svg, style: { setProperty() {} } };
  const parts = { ".rate-multi-progress": {}, ".rate-multi-axis": {}, ".rate-multi-bars": bars, ".rate-multi-note": note };
  const host = { querySelector: name => name === ".rate-summary" ? {
    querySelector: name => parts[name], querySelectorAll: () => buttons,
  } : {} };
  const seeks = [];
  const teams = ["甲", "乙", "丙"].map(name => [{ name, icon: "" }]);
  const chart = createMultiRateChart(host, 100, teams, cursor => seeks.push(cursor));
  const points = Array.from({ length: 32 }, (_, i) => ({
    cursor: i * 5, round: i * 3, completed: 100, unresolved: i === 6 ? 100 : 0,
    wins: [i + 10, 54, 36 - i], rankSums: [150, 200, 250],
  }));
  const pointer = index => ({ clientX: 44 + 283 * index / 31, clientY: 76, target: {
    closest: selector => selector === ".rate-multi-line svg" ? svg : null,
  } });
  chart.render(points, points.length, "", null);
  buttons[0].onclick();
  assert.equal((bars.innerHTML.match(/data-cursor=/g) ?? []).length, 1);
  bars.onpointermove(pointer(8));
  assert.equal(note.textContent, "第 24 回合 · 获胜概率 18.00%");
  assert.equal(marker.visibility, "visible");
  bars.onclick({ ...pointer(8), detail: 1 });
  assert.deepEqual(seeks, [40]);
  bars.onpointerleave();
  assert.match(note.textContent, /^第 93 回合/);
  assert.equal(marker.visibility, "hidden");

  buttons[1].onclick();
  bars.onpointermove(pointer(6));
  assert.equal(note.textContent, "第 18 回合 · 排名期望 暂无名次");
  assert.equal(marker.visibility, "hidden");
  bars.onpointermove(pointer(22));
  assert.equal(note.textContent, "第 66 回合 · 排名期望 1.50");
  assert.equal(marker.visibility, "visible");
  chart.render(points, 3, "", null);
  assert.match(note.textContent, /^第 6 回合/);
});

test("同一回合先报告进度，采满才画点；旧节点在采样时保持原位", () => {
  const { chart, markers, caption, badges, progress, unresolved } = chartFixture();
  const history = [{ round: 0, cursor: 0, counts: [50, 25, 0] }];
  chart.render(history, 1, "", null);
  const initialSvg = markers.innerHTML;
  let redraws = 0;
  Object.defineProperty(markers, "innerHTML", { set() { redraws++; } });
  for (const counts of [[30, 2, 0], [31, 33, 0]]) {
    chart.render(history, 1, "", { round: 3, counts });
    assert.match(caption.textContent, new RegExp(`第 3 回合.*${counts[0] + counts[1]}/75 场`));
    assert.doesNotMatch(caption.textContent, /%/);
    assert.deepEqual(badges.map(b => b.textContent), ["66.67%", "33.33%"]);
  }
  assert.match(initialSvg, /data-cursor="0"/);
  assert.equal(redraws, 0);
  history.push({ round: 3, cursor: 7, counts: [32, 40, 3] });
  chart.render(history, 2, "", null);
  assert.equal(redraws, 1);
  assert.match(caption.textContent, /第一组 42.67%.*未决 4.00%/);
  assert.equal(progress.textContent, "100% · 75 场");
  assert.deepEqual(badges.map(b => b.textContent), ["42.67%", "53.33%"]);
  assert.equal(unresolved.hidden, false);
  chart.render(history, 1, "", null);
  assert.deepEqual(badges.map(b => b.textContent), ["66.67%", "33.33%"]);
  assert.equal(unresolved.hidden, true);
});

test("长局保留开局到当前的所有折线顶点，进退时按真实回合缩放", () => {
  const { chart, coords, series, ticks } = chartFixture();
  const history = Array.from({ length: 12001 }, (_, i) => ({
    round: i * 3, cursor: i * 5, counts: [i % 76, 75 - i % 76, 0],
  }));
  for (const length of [1, 26, 12001, 735, 1, 12001]) {
    chart.render(history, length, "", null);
    assert.deepEqual(coords.map(p => p.x), history.slice(0, length).map(p => p.round));
    const last = history[length - 1].round;
    assert.equal(series.viewBox, `0 0 ${Math.max(1, last)} 168`);
    assert.match(ticks.innerHTML, />0<\/text>/);
    assert.match(ticks.innerHTML, new RegExp(`>${last}</text>`));
    assert.equal(coords.at(-1).y, 26 + (100 - history[length - 1].counts[0] * 100 / 75) * 1.12);
  }
});

test("采样点达到 15 个时隐藏普通节点，回退后恢复", () => {
  const { chart, markers, coords } = chartFixture();
  const history = Array.from({ length: 15 }, (_, i) => ({
    round: i, cursor: i, counts: [50, 25, 0],
  }));
  for (const [length, markerCount] of [[14, 14], [15, 1], [14, 14]]) {
    chart.render(history, length, "", null);
    assert.equal((markers.innerHTML.match(/class="rate-chart-node/g) ?? []).length, markerCount);
    assert.equal(coords.length, length);
  }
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
  assert.match(svg, /第 4 回合 · 第一组 50.00% · 第二组 30.00% · 未决 20.00% · 10\/10 场/);
});
