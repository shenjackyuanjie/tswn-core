// 规范 core DTO 形状。没有单独的 Rust 绑定 schema。
export type BattleStatus = "running" | "finished" | "truncated";
export type BattleStopReason = "winner" | "max_rounds" | "no_progress" | "paused";
export type BattleMinionKind = "clone" | "summon" | "shadow" | "zombie";
export type BattleUpdateType = "win" | "none" | "next_line";
export type BattleTone = "normal" | "damage" | "recover" | "knockout" | "status_exit" | "dialogue";
export type BattleReplayTextPartKind = "text" | "highlight" | "player" | "data";
export type BattleReplayOptions = BattleOptions;

/** 各队名次的计数与百分比。行按输入队伍排列，第 0 列是第一名。 */
export interface RankDistribution {
    teams: string[][];
    counts: number[][];
    percentages: number[][];
    total: number;
    unresolved: number;
}

export interface BattleReplay {
    /** 受控单位逼停回放时是等待指令的实体 id；非暂停时不出现。 */
    paused_actor?: number | null;
    status: BattleStatus;
    stop_reason: BattleStopReason;
    rounds_advanced: number;
    frames_emitted: number;
    finished: boolean;
    truncated: boolean;
    initial_states: Array<BattlePlayerState>;
    frames: Array<BattleReplayFrame>;
    final_states: Array<BattlePlayerState>;
    winner_ids: Array<number>;
    winner_team_indices: Array<number>;
    state_granularity: "round";
}

export interface BattlePlayerState {
    /** 技能导出名与当前熟练度。 */
    skills: Array<[string, number]>;
    id: number;
    team_index: number;
    input_team_index: number | null;
    owner_id: number | null;
    root_owner_id: number | null;
    id_name: string;
    id_key_name: string;
    icon_key: string;
    display_name: string;
    display_index: number;
    base_name: string;
    player_type: string;
    minion_kind: BattleMinionKind | null;
    icon_png_base64: string | null;
    hp: number;
    max_hp: number;
    /** 剩余吸收护盾，合计常规蓄盾与 ShieldValue；不含铁壁，死亡时为 0。 */
    shield: number;
    /** 当前护盾技能熟练度，随吞噬等技能变化更新；不是实际盾值的硬上限。 */
    max_shield: number;
    magic_point: number;
    move_point: number;
    attack: number;
    defense: number;
    speed: number;
    agility: number;
    magic: number;
    resistance: number;
    wisdom: number;
    point: number;
    all_sum: number;
    name_factor: number;
    at_boost: number;
    attract: number;
    frozen: boolean;
    alive: boolean;
    active: boolean;
    status_labels: Array<string>;
    /** 技能熟练度；仅在选项 include_skills 为 true 时出现，或为空时省略。 */
    skills?: Array<SkillSnapshot>;
    /** 主动技能及其行动扫描顺序；仅在 include_skills 为 true 时出现。 */
    active_skills?: Array<SkillSnapshot>;
}

/** 单个技能的熟练度投影；同名技能合并为最高等级。 */
export interface SkillSnapshot {
    export_name: string;
    level: number;
}

export interface BattleReplayFrame {
    frame_index: number;
    round_index: number;
    finished: boolean;
    winner_ids: Array<number>;
    updates: Array<BattleUpdate>;
    rows: Array<BattleReplayRow>;
    states: Array<BattlePlayerState>;
    total_delay: number;
}

export interface BattleUpdate {
    update_type: BattleUpdateType;
    tone: BattleTone;
    message_template: string;
    message_rendered: string;
    caster_id: number | null;
    target_id: number | null;
    target_ids: Array<number>;
    animation_target_ids?: Array<number>;
    param: number | null;
    param_payload?: { damage: number };
    score: number;
    delay0: number;
    delay1: number;
    hp_delta: number | null;
    is_win: boolean;
    is_next_line: boolean;
}

export interface BattleReplayRow {
    indent: boolean;
    clips: Array<BattleReplayClip>;
}

export interface BattleReplayClip {
    delay: number;
    color: string;
    tone: BattleTone;
    parts: Array<BattleReplayTextPart>;
    caster_ids: Array<number>;
    target_ids: Array<number>;
    sidebar_states: Array<BattlePlayerState>;
    sidebar_previous_states: Array<BattlePlayerState>;
    winner: boolean;
}

export interface BattleReplayTextPart {
    kind: BattleReplayTextPartKind;
    text: string;
    player_id: number | null;
    show_hp: boolean;
    hp_before: number;
    hp_after: number;
    death_effect: boolean;
    emoji: string | null;
}

export interface BattleResult {
    status: BattleStatus;
    stop_reason: BattleStopReason;
    finished: boolean;
    truncated: boolean;
    rounds_advanced: number;
    frames_emitted: number;
    winner_ids: Array<number>;
    winner_team_indices: Array<number>;
    final_states: Array<BattlePlayerState>;
}

