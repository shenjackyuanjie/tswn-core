import { formatError } from "./show-utils.js";

let session;
let samples;
let teamCount = 2;

// 页面每次只请求一个已播到的边界。两个会话从同一输入、seed 和选项开始自动推进。
self.onmessage = async ({ data }) => {
  try {
    let round = 0;
    if (data.frameIndex === -1) {
      // 复用主会话已选中的资源 URL 和缓存版本，兼容平铺与 examples/ 两种部署。
      const api = await import(data.wasmFiles.moduleUrl);
      await api.default({ module_or_path: data.wasmFiles.wasmUrl });
      samples = data.samples;
      if (!Number.isInteger(samples) || samples < 1 || samples > api.BattleSession.state_rate_max_samples()) {
        throw new Error("每回合采样场数超出范围");
      }
      session = new api.BattleSession(data.rawInput, data.sessionOptions);
      teamCount = data.teamCount ?? 2;
      if (teamCount > 2) session.enable_rank_tracking();
    } else {
      const frame = session.next_frame();
      if (frame?.frame_index !== data.frameIndex || frame.round_index !== data.roundIndex) {
        throw new Error("胜率会话与播放回合不一致");
      }
      round = frame.round_index + 1;
    }

    const terminal = session.is_done();
    // 终局的胜负已经确定，一次查询即可得到结论；在界面上明确标为实战结果。
    const total = terminal ? 1 : samples;
    if (teamCount > 2) {
      const wins = Array(teamCount).fill(0);
      const rankSums = Array(teamCount).fill(0);
      let unresolved = 0;
      let reportedAt = 0;
      for (let start = 0; start < total;) {
        const count = Math.min(32, total - start);
        const batch = session.current_rank_batch(start, count);
        unresolved += batch[0];
        for (let team = 0; team < teamCount; team++) {
          wins[team] += batch[1 + team * teamCount];
          for (let rank = 0; rank < teamCount; rank++) {
            rankSums[team] += batch[1 + team * teamCount + rank] * (rank + 1);
          }
        }
        start += count;
        const done = start === total;
        const now = performance.now();
        if (start === count || done || now - reportedAt >= 200) {
          self.postMessage({ frameIndex: data.frameIndex, round, wins, rankSums, unresolved, completed: start, done, terminal });
          reportedAt = now;
        }
      }
      if (terminal) session.free();
      return;
    }
    const counts = [0, 0, 0];
    let reportedAt = 0;
    for (let start = 0; start < total;) {
      const count = Math.min(32, total - start);
      const batch = session.current_win_rate_batch(start, count);
      for (let i = 0; i < counts.length; i++) counts[i] += batch[i];
      start += count;
      const done = start === total;
      const now = performance.now();
      if (start === count || done || now - reportedAt >= 200) {
        self.postMessage({ frameIndex: data.frameIndex, round, counts, done, terminal });
        reportedAt = now;
      }
    }
    if (terminal) session.free();
  } catch (error) {
    session?.free();
    self.postMessage({ error: formatError(error) });
    self.close();
  }
};
