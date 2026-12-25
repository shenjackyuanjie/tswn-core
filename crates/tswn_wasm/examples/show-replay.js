/**
 * @fileoverview tswn_wasm 战斗回放展示页 — 回放播放辅助
 *
 * 提供回放介绍渲染、速度按钮状态更新、帧延迟计算、获胜者文本等辅助函数。
 * playReplay 主循环因需要频繁读写全局状态（playbackToken 等），保留在 show.js 中。
 */

import { renderPlayers, buildFrameRows } from './show-render.js?v=20261119-id-prefix';
import { actorHpMetrics, escapeHtml, replayDisplayName, renderIconSprite } from './show-utils.js?v=20261119-id-prefix';

/** 显示计划随收到的规范帧增长。现有块保持不变。 */
export function createReplayPlan(initialStates) {
    return { initialStates, frames: [], flatChunks: [], totalChunks: 0, complete: false, result: null };
}

export function appendFrameToReplayPlan(plan, frame, previousStates, playersById) {
    if (plan.complete) throw new Error("cannot append to a completed replay plan");
    const frameIndex = plan.frames.length;
    if (frame.frame_index != null && frame.frame_index !== frameIndex) {
        throw new Error("replay plan frame_index must be consecutive");
    }
    const chunks = buildFrameRows(frame, (frame.round_index ?? frameIndex) + 1, previousStates, playersById);
    const framePlan = {
        frameIndex, frame, previousStates, chunks,
        start: plan.flatChunks.length,
        end: plan.flatChunks.length + chunks.length,
        frameVisibleCount: chunks.filter(chunk => chunk.target !== "delay").length,
    };
    for (const chunk of chunks) {
        plan.flatChunks.push({ ...chunk, frameIndex, visible: chunk.target !== "delay" });
    }
    plan.frames.push(framePlan);
    plan.totalChunks = plan.flatChunks.length;
    return framePlan;
}

export function markReplayPlanComplete(plan, result) {
    plan.complete = true;
    plan.result = result;
}

// ============================================================================
// 回放介绍与速度控制
// ============================================================================

/**
 * 渲染回放开始前的介绍信息（角色数量、队伍数、帧数等）。
 *
 * @param {FightReplay} replay
 * @param {SpeedMode} speedMode — 当前播放速度
 * @param {HTMLElement} playerList
 * @param {HTMLElement} battleRows
 * @param {HTMLElement} plistMeta
 * @param {HTMLElement} headerMeta
 * @param {Map<number, FightPlayer>} playersById — 会被 rememberPlayers 覆写
 * @param {(players: FightPlayer[]) => void} rememberPlayers — 更新 playersById 的回调
 */
export function renderReplayIntro(replay, speedMode, playerList, battleRows, plistMeta, headerMeta, playersById, rememberPlayers) {
    // 统计队伍数（去重）
    const teamCount = new Set(replay.players.map((player) => player.team_index)).size;
    // 将玩家列表写入全局映射
    rememberPlayers(replay.players);
    // 将种子信息保存到 dataset 供后续使用
    if (replay.seed_line) {
        playerList.dataset.seedLine = replay.seed_line;
    } else {
        delete playerList.dataset.seedLine;
    }
    // 更新角色列表上方的概要信息
    plistMeta.textContent = `${replay.players.length} 名角色 · ${teamCount} 支队伍 · 已接收 ${replay.frames.length} 帧。`;
    const labels = { normal: '正常速度', fast: '快进模式', turbo: '极速模式（无延时）' };
    // 更新顶部抬头，标明当前播放速度与总帧数
    headerMeta.textContent = `当前是${labels[speedMode]}，正在逐帧推进战斗。`;
    battleRows.innerHTML = `
        <div class="welcome">
            <div><strong>战斗已经开始。</strong></div>
            <div>下面会按回合逐段追加战斗事件，左侧状态栏会同步刷新 HP、MP 与存活状态。</div>
            <div>右下角两个速度按钮可切换快进或极速模式。</div>
            ${replay.seed_line ? `<div>种子：${escapeHtml(replay.seed_line)}</div>` : ''}
        </div>
    `;
    renderPlayers(replay.players, replay.initial_states, replay.initial_states, null, playerList, playersById);
}

/**
 * 根据当前 speedMode 更新播放/快进/暂停按钮的激活样式。
 * 极速是一次性按钮，不参与互斥高亮。
 *
 * @param {HTMLButtonElement} normalBtn
 * @param {HTMLButtonElement} fastBtn
 * @param {HTMLButtonElement} pauseBtn
 * @param {boolean} playbackPaused
 * @param {SpeedMode} speedMode
 * @param {FightReplay|null} currentReplay
 * @param {HTMLElement} headerMeta
 */
export function updateSpeedButtons(normalBtn, fastBtn, pauseBtn, playbackPaused, speedMode, currentReplay, headerMeta) {
    // 三态互斥：暂停 / 播放(normal) / 快进(fast)
    normalBtn.classList.toggle("is-active", speedMode === 'normal' && !playbackPaused);
    fastBtn.classList.toggle("is-active", (speedMode === 'fast' || speedMode === 'turbo') && !playbackPaused);
    pauseBtn.classList.toggle("is-active", playbackPaused);
    if (currentReplay) {
        const labels = { normal: '正常速度', fast: '快进模式', turbo: '极速模式（无延时）' };
        // 同步更新顶部抬头的速度提示
        headerMeta.textContent = `当前是${labels[speedMode]}，已接收 ${currentReplay.frames.length} 帧。`;
    }
}

/**
 * 根据当前速度模式和帧的延迟配置，计算本帧应等待的毫秒数。
 * turbo 模式返回 0；fast 模式固定 40ms；normal 使用 WASM 预计算的原始 total_delay。
 *
 * @param {FrameUpdate} frame
 * @param {SpeedMode} speedMode
 * @returns {number} 等待毫秒数
 */
export function playbackDelay(frame, speedMode) {
    // 极速模式：零延迟
    if (speedMode === 'turbo') {
        return 0;
    }
    // 快进模式：固定 40ms 保证视觉可感
    if (speedMode === 'fast') {
        return 40;
    }
    // 正常模式：使用 WASM 预计算的延迟值
    return frame.total_delay ?? 0;
}

/**
 * 根据回放中的 winner_ids 拼接获胜者名字。
 *
 * @param {FightReplay} replay
 * @returns {string} 如 "张三#0、李四#1" 或 "未分出胜负"
 */
export function winnerNamesText(replay) {
    // 构建玩家 id → 玩家对象的索引
    const playersById = new Map(replay.players.map((player) => [player.id, player]));
    // 构建最终状态 id → 展示名的索引（用于召唤物等非玩家单元）
    const finalStateNames = new Map(replay.final_states.map((state) => [state.id, replayDisplayName(state)]));
    // 解析每个 winner_id 对应的可读名字，兜底显示 #id
    const names = replay.winner_ids.map((winnerId) => finalStateNames.get(winnerId) ?? replayDisplayName(playersById.get(winnerId), winnerId));
    return names.length ? names.join("、") : "未分出胜负";
}

/**
 * 收集回放中所有出现过的战斗单元状态（initial + 每帧 + final），按 id 索引。
 *
 * @param {FightReplay} replay
 * @returns {Map<number, FightState>}
 */
function collectKnownStates(replay) {
    const statesById = new Map();
    // 收集初始状态
    for (const state of replay.initial_states) {
        statesById.set(state.id, state);
    }
    // 逐帧收集过程中的状态变更
    for (const frame of replay.frames) {
        for (const state of frame.states) {
            statesById.set(state.id, state);
        }
    }
    // 收集最终状态（覆盖前面的旧状态）
    for (const state of replay.final_states) {
        statesById.set(state.id, state);
    }
    return statesById;
}

/**
 * 构建每个战斗单元 → 根拥有者（玩家）的映射。
 * 用于将召唤物/分身的得分与击杀归属到其主人。
 *
 * @param {FightReplay} replay
 * @param {Map<number, FightState>} statesById
 * @returns {Map<number, number|null>}
 */
function buildRootOwnerMap(replay, statesById) {
    // 玩家自身即根拥有者
    const rootOwnerById = new Map(replay.players.map((player) => [player.id, player.id]));
    // 旧回放只有直接主人。沿链查到玩家后缓存整条路径，断链和循环均不记入玩家。
    for (const id of statesById.keys()) {
        if (rootOwnerById.has(id)) continue;
        const path = new Set();
        let current = id;
        while (current != null && !rootOwnerById.has(current) && !path.has(current)) {
            path.add(current);
            const state = statesById.get(current);
            current = state?.root_owner_id ?? state?.owner_id;
        }
        const root = rootOwnerById.get(current) ?? null;
        for (const unit of path) rootOwnerById.set(unit, root);
    }
    return rootOwnerById;
}

/**
 * 构建结算表中的「致命一击」列所需的角色摘要元信息（id、名字、图标）。
 *
 * @param {number|null} actorId
 * @param {Map<number, FightPlayer>} replayPlayersById
 * @param {Map<number, FightState>} statesById
 * @param {Map<number, number|null>} rootOwnerById
 * @returns {{ id: number, display_name: string, icon_png_base64: string|null, icon_class_id: number }|null}
 */
function actorSummaryMeta(actorId, replayPlayersById, statesById, rootOwnerById) {
    // 无击杀者时返回 null
    if (actorId == null) {
        return null;
    }

    const player = replayPlayersById.get(actorId);
    const state = statesById.get(actorId);
    // 使用最终可见状态的全局标签，缺状态时回退玩家元数据。
    const displayName = replayDisplayName(state ?? player, actorId);
    // 图标可借用根玩家，名字与全局编号始终指向实际击倒者。
    const root = replayPlayersById.get(rootOwnerById.get(actorId));

    return {
        id: actorId,
        display_name: state?.display_name ?? player?.display_name,
        display_label: displayName,
        icon_png_base64: player?.icon_png_base64 ?? state?.icon_png_base64 ?? root?.icon_png_base64 ?? null,
        // 存活状态：有状态则用状态的 alive，否则默认存活
        alive: state?.alive ?? true,
        icon_class_id: player?.icon_class_id ?? state?.icon_class_id ?? root?.icon_class_id ?? root?.id ?? actorId,
    };
}

/**
 * 生成结算表中角色 HP 条的 HTML（仅存活角色显示的紧凑型血条）。
 *
 * @param {{ final_state: FightState|null }|null} actor
 * @param {boolean} showHp
 * @returns {string}
 */
function summaryHpBarHtml(actor, showHp) {
    // 不显示 HP 或角色已死亡时跳过
    if (!showHp || !actor?.final_state?.alive) {
        return '';
    }

    // 从最终状态计算 HP 百分比与血条宽度
    const hpMetrics = actorHpMetrics(actor.final_state);
    if (!hpMetrics) {
        return '';
    }

    return `
        <span class="summary-actor-hp hpwrap compact" style="width:${hpMetrics.totalWidth}px" aria-hidden="true">
            <span class="maxhp"></span>
            <span class="hp" style="width:${hpMetrics.fillWidth}px"></span>
        </span>
    `;
}

/**
 * 生成结算表中单个角色整行的 HTML（头像 + 名字 + 可选 HP 条）。
 *
 * @param {{ id: number, display_name: string, icon_class_id?: number, final_state?: FightState|null }|null} actor
 * @param {{ showHp?: boolean }} [options]
 * @returns {string}
 */
function actorSummaryHtml(actor, { showHp = false } = {}) {
    // 空角色直接返回空字符串
    if (!actor) {
        return '';
    }

    // 确定图标 class id，优先用预设值，其次用角色 id
    const iconClassId = actor.icon_class_id ?? actor.id;
    // 根据 showHp 决定是否渲染 HP 条
    const hpBar = summaryHpBarHtml(actor, showHp);
    const hpClass = hpBar ? ' has-hp' : '';
    // 死亡角色的名字灰色，与侧边栏 .namedie 效果一致
    const nameClass = actor.alive !== false ? 'summary-actor-name' : 'summary-actor-name is-dead';

    return `
        <span class="summary-actor${hpClass}" data-player-id="${actor.id}" title="playerId: ${actor.id}">
            <span class="summary-actor-avatar">
                ${renderIconSprite(iconClassId, 'summary-actor-icon icon-sprite')}
                ${hpBar}
            </span>
            <span class="summary-actor-body">
                <span class="${nameClass}">${escapeHtml(replayDisplayName(actor, actor.id))}</span>
            </span>
        </span>
    `;
}

/**
 * 按原版 renderer 口径统计战斗结算数据：
 * - score：累加正分，召唤物/分身归属到 root owner
 * - kills：每条击倒事件均计一次（含同帧复活），归属到击倒者的 root owner
 * - killed_by：记录原始最后一击单位，用于“致命一击”列显示
 *
 * @param {FightReplay} replay
 * @returns {{ winners: Array<object>, losers: Array<object> }}
 */
export function buildReplayResultSummary(replay) {
    // ---- 初始化索引 ----
    const replayPlayersById = new Map(replay.players.map((player) => [player.id, player]));
    const statesById = collectKnownStates(replay);
    const finalStatesById = new Map(replay.final_states.map((state) => [state.id, state]));
    const rootOwnerById = buildRootOwnerMap(replay, statesById);

    // 为每个玩家初始化结算行（含得分/击杀/存活等统计字段）
    const rowsById = new Map(
        replay.players.map((player, order) => [player.id, {
            id: player.id,
            order,
            display_name: player.display_name,
            display_label: replayDisplayName(finalStatesById.get(player.id) ?? statesById.get(player.id) ?? player, player.id),
            icon_png_base64: player.icon_png_base64,
            icon_class_id: player.icon_class_id ?? player.id,
            final_state: finalStatesById.get(player.id) ?? statesById.get(player.id) ?? null,
            alive: finalStatesById.get(player.id)?.alive ?? statesById.get(player.id)?.alive ?? false,
            score: 0,
            kills: 0,
            killed_by_id: null,
        }]),
    );

    // ---- 帧循环：统计得分与击杀 ----
    for (const frame of replay.frames) {
        for (const update of frame.updates) {
            if (update.caster_id == null) continue;
            const row = rowsById.get(rootOwnerById.get(update.caster_id));
            if (row && update.score > 0) {
                row.score += update.score;
            }
            // knockout 色调还用于胜者公告、消失等；只有击倒事件本身计数。
            if (update.message_template !== '[1]被击倒了' || update.target_id == null) continue;
            if (row) row.kills += 1;
            const target = rowsById.get(update.target_id);
            if (target) target.killed_by_id = update.caster_id;
        }
    }

    // ---- 排序与分组 ----
    const winnerIdSet = new Set(replay.winner_ids);
    // 为每个结算行补充致命一击的元信息
    const rows = [...rowsById.values()].map((row) => ({
        ...row,
        killed_by: actorSummaryMeta(row.killed_by_id, replayPlayersById, statesById, rootOwnerById),
    }));
    // 按得分降序排列，得分相同按原始顺序
    const sortRows = (left, right) => (right.score - left.score) || (left.order - right.order);

    // 有明确胜者时按 winner_ids 分组，否则按存活状态分组
    if (winnerIdSet.size > 0) {
        return {
            winners: rows.filter((row) => winnerIdSet.has(row.id)).sort(sortRows),
            losers: rows.filter((row) => !winnerIdSet.has(row.id)).sort(sortRows),
        };
    }

    return {
        winners: rows.filter((row) => row.alive).sort(sortRows),
        losers: rows.filter((row) => !row.alive).sort(sortRows),
    };
}

/**
 * 生成结算表中一个分组的表格行（标题行 + 数据行）。
 *
 * @param {string} title — 分组名称，如"胜者"、"败者"
 * @param {Array<object>} rows — 该分组内的角色数据
 * @returns {string}
 */
function resultSectionRows(title, rows) {
    // 生成数据行：有数据时逐行渲染，无数据时显示占位横线
    const body = rows.length
        ? rows.map((row) => `
            <tr class="result-row${row.alive ? '' : ' is-loser'}">
                <td class="result-name-cell">${actorSummaryHtml(row, { showHp: true })}</td>
                <td class="result-score-cell">${row.score}</td>
                <td class="result-kill-cell">${row.kills}</td>
                <td class="result-killer-cell">${row.killed_by ? actorSummaryHtml(row.killed_by) : ''}</td>
            </tr>
        `).join('')
        : `
            <tr class="result-row empty-row">
                <td class="result-empty" colspan="4">-</td>
            </tr>
        `;

    // 拼接标题行与数据行
    return `
        <tr class="result-section-row">
            <th class="result-section-title">${title}</th>
            <th class="result-head">得分</th>
            <th class="result-head">击杀</th>
            <th class="result-head">致命一击</th>
        </tr>
        ${body}
    `;
}

/**
 * 生成完整的战斗结算 HTML 表格。
 *
 * @param {FightReplay} replay
 * @returns {string}
 */
export function buildReplayResultTableHtml(replay) {
    // 先计算结算数据，再包裹为完整的表格 HTML
    const summary = buildReplayResultSummary(replay);
    return `
        <div class="result-table-wrap">
            <table class="result-table">
                <tbody>
                    ${resultSectionRows('胜者', summary.winners)}
                    ${resultSectionRows('败者', summary.losers)}
                </tbody>
            </table>
        </div>
    `;
}
