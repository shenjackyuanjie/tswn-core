import test from "node:test";
import assert from "node:assert/strict";
import { createRateChart, rateChartPoints } from "../examples/show-rate-chart.js";

test("曲线从开局按真实回合绘制，回退收回后续节点", () => {
  const handlers = {};
  const plot = { innerHTML: "", addEventListener() {} };
  const slider = { addEventListener: (name, fn) => { handlers[name] = fn; } };
  const tip = {}, caption = {}, follow = { addEventListener() {} };
  const host = { set innerHTML(value) {}, querySelector(selector) {
    return { ".rate-chart-plot": plot, input: slider, ".rate-chart-tip": tip,
      ".rate-chart-window": caption, button: follow }[selector];
  } };
  const chart = createRateChart(host, () => {});
  const battle = { players: [{ input_team_index: 0, team_index: 1 }, { input_team_index: 1, team_index: 0 }],
    initial_rates: { counts: [2, 8, 0], rounds: 10 } };
  const plan = { frames: Array.from({ length: 16 }, (_, i) => ({
    end: i + 1, frame: { round_index: i * 2, state_rates: { counts: [3, 7, 0], rounds: 10 } },
  })) };
  assert.equal(rateChartPoints(battle, plan)[0].percent, 80);
  chart.update(battle, plan, 13, []);
  assert.equal((plot.innerHTML.match(/data-rate-index/g) ?? []).length, 14);
  chart.update(battle, plan, 14, []);
  assert.equal((plot.innerHTML.match(/data-rate-index/g) ?? []).length, 1);
  assert.match(caption.textContent, /第 0–27 回合/);
  chart.update(battle, plan, 0, []);
  assert.equal((plot.innerHTML.match(/data-rate-index/g) ?? []).length, 1);
  assert.match(tip.textContent, /开局/);
  assert.match(caption.textContent, /第 0–0 回合/);
});
