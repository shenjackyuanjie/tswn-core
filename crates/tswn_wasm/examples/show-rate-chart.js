const WINDOW = 10;
const WIDTH = 360;
const HEIGHT = 145;
const sum = counts => counts.reduce((a, b) => a + b, 0);
const percent = (point, i) => point.counts[i] * 100 / sum(point.counts);

function describe(point, samples) {
  const when = point.round === 0 ? "开局" : `第 ${point.round} 回合`;
  const rates = ["第一队", "第二队"].map((name, i) => `${name} ${percent(point, i).toFixed(2)}%`);
  if (point.counts[2]) rates.push(`未决 ${percent(point, 2).toFixed(2)}%`);
  const progress = point.terminal ? "实战结果" : `${sum(point.counts)}/${samples} 场`;
  return [when, ...rates, progress].join(" · ");
}

// 横坐标按引擎回合等比例排布，跳过的空回合仍占据对应距离。
export function chartSvg(points, samples, { ink, line, paper }, interactive) {
  const first = points[0].round;
  const last = points.at(-1).round;
  const x = round => 39 + 300 * (round - first) / Math.max(1, last - first);
  const y = point => 106 - 0.9 * percent(point, 0);
  const coords = points.map(p => `${x(p.round)},${y(p)}`).join(" ");
  let previousLabel = -Infinity;
  const ticks = [];
  const nodes = [];
  for (const p of points) {
    const cx = x(p.round);
    if (p.round === first || p.round === last || (cx - previousLabel > 38 && x(last) - cx > 38)) {
      ticks.push(`<text x="${cx}" y="123" text-anchor="middle">${p.round}</text>`);
      previousLabel = cx;
    }
    if (interactive) {
      const label = describe(p, samples);
      nodes.push(`<g data-cursor="${p.cursor}" tabindex="0" role="button" aria-label="${label}"><title>${label}</title><circle cx="${cx}" cy="${y(p)}" r="11" fill="transparent"/><circle cx="${cx}" cy="${y(p)}" r="3.5" fill="${line}"/></g>`);
    }
  }
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${WIDTH} ${HEIGHT}" role="group" aria-label="第一队胜率，横轴为引擎回合" font-family="sans-serif" font-size="11" fill="${ink}">
    <rect width="100%" height="100%" fill="${paper}"/>
    <path d="M39 16H340 M39 61H340 M39 106H340" stroke="${ink}" stroke-opacity=".25" stroke-dasharray="3 3"/>
    <text x="3" y="20">100%</text><text x="8" y="65">50%</text><text x="13" y="110">0%</text>
    <polyline fill="none" stroke="${line}" stroke-width="2.5" points="${coords}"/>
    ${interactive ? nodes.join("") : `<circle cx="${x(last)}" cy="${y(points.at(-1))}" r="3" fill="${line}"/>`}
    ${ticks.join("")}<text x="190" y="140" text-anchor="middle">回合</text></svg>`;
}

export function createRateChart(host, samples, seek) {
  const plot = host.querySelector(".rate-plot");
  const caption = host.querySelector(".rate-caption");
  const slider = host.querySelector("input");
  const follow = host.querySelector(".rate-follow");
  const save = host.querySelector(".rate-save");
  let history = [];
  let length = 0;
  let manualStart = null;
  let error = "";
  let windowLabel = "";
  let disposed = false;

  const colors = () => {
    const css = getComputedStyle(host);
    return { ink: css.color, paper: css.backgroundColor, line: css.getPropertyValue("--rate-line").trim() };
  };
  function draw() {
    const max = Math.max(0, length - WINDOW);
    if (manualStart !== null) manualStart = Math.min(manualStart, max);
    const start = manualStart ?? max;
    slider.max = String(max);
    slider.value = String(start);
    slider.disabled = max === 0;
    follow.disabled = manualStart === null;
    save.disabled = length === 0;
    const points = history.slice(start, Math.min(start + WINDOW, length));
    const theme = { ink: "currentColor", paper: "var(--paper)", line: "var(--rate-line)" };
    plot.innerHTML = points.length ? chartSvg(points, samples, theme, true) : "";
    windowLabel = error || (points.length ? describe(points.at(-1), samples) : "正在采样开局胜率…");
    caption.textContent = windowLabel;
  }
  slider.oninput = () => { manualStart = Number(slider.value); draw(); };
  follow.onclick = () => { manualStart = null; draw(); };
  const nodeFrom = event => event.target.closest("[data-cursor]");
  function inspect(event) {
    const node = nodeFrom(event);
    if (node && !error) caption.textContent = node.getAttribute("aria-label");
  }
  plot.onpointerover = plot.onfocusin = inspect;
  plot.onpointerleave = plot.onfocusout = () => { caption.textContent = windowLabel; };
  plot.onclick = event => {
    const node = nodeFrom(event);
    if (node) seek(Number(node.dataset.cursor));
  };
  plot.onkeydown = event => {
    if (nodeFrom(event) && (event.key === "Enter" || event.key === " ")) {
      event.preventDefault();
      plot.onclick(event);
    }
  };
  save.onclick = async () => {
    // 导出点击时已经揭示的历史，图片包含当前样本进度和胜率口径。
    const points = history.slice(0, length);
    if (!points.length) return;
    try {
      const theme = colors();
      const svg = chartSvg(points, samples, theme, false);
      const img = new Image();
      img.src = "data:image/svg+xml;charset=utf-8," + encodeURIComponent(svg);
      await img.decode();
      const canvas = document.createElement("canvas");
      canvas.width = 960;
      canvas.height = 470;
      const ctx = canvas.getContext("2d");
      ctx.fillStyle = theme.paper;
      ctx.fillRect(0, 0, canvas.width, canvas.height);
      ctx.fillStyle = theme.ink;
      ctx.font = "bold 22px sans-serif";
      ctx.fillText("第一队实时胜率", 22, 30);
      ctx.drawImage(img, 0, 37, 960, 386);
      ctx.font = "18px sans-serif";
      ctx.fillText(describe(points.at(-1), samples), 22, 450);
      const blob = await new Promise(resolve => canvas.toBlob(resolve));
      if (!blob) throw new Error("浏览器无法生成 PNG");
      if (disposed) return;
      const url = URL.createObjectURL(blob);
      const a = document.createElement("a");
      a.href = url;
      a.download = "实时胜率.png";
      a.click();
      setTimeout(() => URL.revokeObjectURL(url), 60_000);
    } catch (e) { if (!disposed) caption.textContent = `导出失败 · ${e.message}`; }
  };
  return {
    render(points, count, problem) {
      if (count < length) manualStart = null;
      history = points;
      length = count;
      error = problem;
      draw();
    },
    dispose() {
      disposed = true;
      history = [];
      plot.replaceChildren();
      slider.oninput = follow.onclick = save.onclick = null;
      plot.onpointerover = plot.onpointerleave = plot.onfocusin = plot.onfocusout = plot.onclick = plot.onkeydown = null;
    },
  };
}
