// 点 0 是开局，点 n 对应第 n 个可见帧的末尾。空回合只影响横轴。
export function revealedFrames(frames, cursor) {
  if (cursor === 0) return 0;
  let left = 0;
  let right = frames.length;
  while (left < right) {
    const mid = Math.floor((left + right) / 2);
    if (frames[mid].end <= cursor) left = mid + 1;
    else right = mid;
  }
  return left;
}

/** 按播放进度向同一 Worker 顺序索取边界；后退只改变可见区间。 */
export function startLiveRate(source, samples, worker, render) {
  const points = [];
  let frames = [];
  let visible = 0;
  let complete = false;
  let requested = -1;
  let busy = false;
  let pending = null;
  let closed = false;
  let error = "";

  function draw() {
    render(points, Math.min(visible + 1, points.length), error, requested <= visible ? pending : null);
  }
  function dispose() {
    if (closed) return;
    closed = true;
    worker.terminate();
  }
  function request() {
    if (closed || busy) return;
    if (requested >= visible) {
      if (complete && requested === frames.length) dispose();
      return;
    }
    busy = true;
    requested++;
    const frameIndex = requested - 1;
    worker.postMessage(frameIndex < 0
      ? { frameIndex, rawInput: source.raw_input, sessionOptions: source.sessionOptions, wasmFiles: source.wasmFiles, samples,
          ...(source.teamCount > 2 ? { teamCount: source.teamCount } : {}) }
      : { frameIndex, roundIndex: frames[frameIndex].frame.round_index });
  }
  function fail(message) {
    error = message;
    pending = null;
    dispose();
    draw();
  }
  worker.onerror = event => { if (!closed) fail(event.message || "胜率 Worker 运行失败"); };
  worker.onmessage = ({ data }) => {
    if (closed) return;
    if (data.error) { fail(data.error); return; }
    if (!busy || data.frameIndex !== requested - 1) { fail("胜率采样边界错位"); return; }
    // 分批报告只更新场数。采样完成后才把该回合写入可回看、可导出的节点历史。
    if (data.done) {
      const frame = frames[data.frameIndex];
      const point = { ...data, cursor: frame?.end ?? 0 };
      if (source.teamCount > 2) {
        // 用播放端同一帧的快照计算存活队伍，采样 Worker 只提供续局统计。
        const states = frame ? frame.frame.states : source.initialStates;
        point.aliveTeams = new Set(states.filter(state => state.alive).map(state => state.team_index)).size;
      }
      points.push(point);
      pending = null;
      busy = false;
    } else {
      pending = data;
    }
    if (requested <= visible) draw();
    if (data.done) request();
  };
  draw();
  request();
  return {
    dispose,
    seek(plan, cursor) {
      frames = plan.frames;
      complete = plan.complete;
      const next = revealedFrames(frames, cursor);
      if (next !== visible) {
        visible = next;
        draw();
      }
      request();
    },
  };
}
