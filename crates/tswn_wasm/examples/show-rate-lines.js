import { escapeHtml } from "./show-utils.js";

const left = 44, right = 327, top = 16, bottom = 136;
const xFor = (round, last) => left + (right - left) * round / Math.max(1, last);
export const metricTitle = metric => metric === "rank" ? "排名期望" : "获胜概率";
export const roundTitle = round => round === 0 ? "开局" : `第 ${round} 回合`;

export function ratePointValue(point, index, metric) {
  if (metric === "win") return point.wins[index] * 100 / point.completed;
  const resolved = point.completed - point.unresolved;
  return resolved ? point.rankSums[index] / resolved : null;
}

export function formatMultiRate(value, metric) {
  if (value == null) return "暂无名次";
  return value.toFixed(2) + (metric === "win" ? "%" : "");
}

export function multiRateLineSvg(points, count, team, metric, teamCount, { ink, grid, line }, interactive = false) {
  const ranking = metric === "rank";
  const last = points[count - 1]?.round ?? 0;
  const yFor = value => top + (bottom - top) * (ranking ? (value - 1) / (teamCount - 1) : (100 - value) / 100);
  const ticks = ranking ? [...new Set([1, Math.round((teamCount + 1) / 2), teamCount])] : [100, 50, 0];
  const guides = ticks.map(value => {
    const y = yFor(value);
    return `<path d="M${left} ${y}H${right}" stroke="${grid}" fill="none" stroke-dasharray="3 3"/>
      <text x="${left - 5}" y="${y + 4}" text-anchor="end">${value}${ranking ? "" : "%"}</text>`;
  }).join("");

  let segments = [];
  let active = [];
  const dots = [];
  for (let i = 0; i < count; i++) {
    const point = points[i];
    const value = ratePointValue(point, team, metric);
    if (value == null) {
      active = [];
      continue;
    }
    if (!active.length) segments.push(active);
    const x = xFor(point.round, last).toFixed(2);
    const y = yFor(value).toFixed(2);
    active.push(`${x},${y}`);
    // 少于 15 个采样点才画普通标记；孤立点始终可见。
    dots.push({ point, value, x, y, current: i === count - 1, segment: active });
  }
  const paths = segments.map(segment => `<polyline points="${segment.join(" ")}" fill="none" stroke="${line}" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"/>`).join("");
  const markers = dots.map(({ point, value, x, y, current, segment }) => {
    if (!current && segment.length > 1 && (count >= 15 || !interactive)) return "";
    const circle = `<circle cx="${x}" cy="${y}" r="${current ? 5 : 3.5}" fill="${line}" stroke="white" stroke-width="1.3"/>`;
    if (!interactive) return circle;
    const label = `${roundTitle(point.round)} · ${formatMultiRate(value, metric)}`;
    return `<g data-cursor="${point.cursor}" tabindex="0" role="button" aria-label="${label}"><title>${label}</title><circle cx="${x}" cy="${y}" r="9" fill="transparent"/>${circle}</g>`;
  }).join("");

  const step = Math.max(1, Math.ceil(last / 5));
  const rounds = [0];
  for (let round = step; round < last && xFor(last, last) - xFor(round, last) >= 38; round += step) rounds.push(round);
  if (last) rounds.push(last);
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 340 168" role="${interactive ? "group" : "img"}" aria-label="${escapeHtml(metricTitle(metric))}走势，横轴为回合" font-size="11" font-family="sans-serif" fill="${ink}">
    ${guides}${paths}${markers}${rounds.map(round => `<text x="${xFor(round, last)}" y="154" text-anchor="middle">${round}</text>`).join("")}
    </svg>`;
}

/** 密集折线可沿横轴点选回放位置，回合间距使用实际引擎回合。 */
export function cursorAtLinePoint(svg, event, points, count) {
  const direct = event.target.closest("[data-cursor]");
  if (direct) return Number(direct.dataset.cursor);
  if (count < 15 || !event.detail || !svg) return null;
  const pos = new DOMPoint(event.clientX, event.clientY).matrixTransform(svg.getScreenCTM().inverse());
  if (pos.x < left || pos.x > right || pos.y < top - 8 || pos.y > bottom + 8) return null;
  const round = points[count - 1].round * (pos.x - left) / (right - left);
  let low = 0, high = count - 1;
  while (low < high) {
    const mid = (low + high) >>> 1;
    if (points[mid].round < round) low = mid + 1;
    else high = mid;
  }
  const closest = low > 0 && round - points[low - 1].round < points[low].round - round ? low - 1 : low;
  return points[closest].cursor;
}
