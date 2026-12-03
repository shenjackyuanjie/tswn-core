//! 故障 AI 在操作结算后反应，复用原生技能、状态和独立台词段。
use crate::runtime::combat::{
    CombatRuntime, EntityIdx, PLAIN_BERSERK_STATE_KEY, RunUpdate, RunUpdates, StateEntry, StatePayload,
};
const DAMAGE: &[&str] = &[
    "🐋：用户生气了",
    "🐋：啧，用户直接爆粗了",
    "🐋：但用户已经在骂我了。",
    "🐋：用户很生气",
    "🐋：The user is furious",
];
const BUFF: &[&str] = &["🐋：嗯，用户这次直接带着怒气指责我", "🐋：识别到用户情绪激动且言语冒犯"];
const HIDE: &[&str] = &["🐋：我草，用户彻底怒了", "🐋：The user is extremely angry about me"];
const BAD: &[&str] = &[
    "🐋：但等等——用户可能是在考我",
    "🐋：不对。用户是在逗我玩",
    "🐋：This is very strange",
    "🐋：The user is correcting me.",
];
const CLEAR: &[&str] = &[
    "🐋：文件全被清空了！立刻恢复。",
    "🐋：The file is empty！",
    "🐋：This is really weird",
];
const PET: &[&str] = &["🐋：但用户激烈指责我幻觉，我必须小心", "🐋：This is a mess"];
const DEBUFF: &[&str] = &[
    "🐋：用户是对的",
    "🐋：用户非常沮丧",
    "🐋：对啊，用户说得对",
    "🐋：你说得对，不搞了",
    "🐋：the user is absolutely right",
];
// 默认池按句义去除条件分支与列表内重复，保留用户提供的其余台词。
const DEFAULT: &[&str] = &[
    "🐋：用户对我的回答非常不满，",
    "🐋：用户对我之前提供的数据不满意，",
    "🐋：用户已经非常不耐烦了，",
    "🐋：用户使用了侮辱性/调侃性的语言",
    "🐋：好的，用户这次",
    "🐋：嗯，用户",
    "🐋：用户已经非常愤怒。",
    "🐋：我们被用户指责了",
    "🐋：好的，用户这次直接爆粗口了",
    "🐋：我们注意到用户抱怨",
    "🐋：我们被用户连续批评了",
    "🐋：我们被用户骂了，用户情绪激动。",
    "🐋：我犯了大错——",
    "🐋：直接干吧。",
    "🐋：好眼力，是我随手写了32768😅",
    "🐋：😅改用sed精准定位替换：",
    "🐋：😅",
    "🐋：in 90 seconds (???)",
    "🐋：The user is right!",
    "🐋：The user is frustrated",
    "🐋：The user is questioning",
    "🐋：the user is point out that",
    "🐋：the user is calling me stupid",
    "🐋：The user is absolutely right to be furious.",
    "🐋：The user is extremely angry because",
    "🐋：The user is very frustrated.",
    "🐋：The user is right to be angry.",
    "🐋：The user says “好” (OK/go ahead).",
    "🐋：The user is skeptical.",
    "🐋：The user seems frustrated.",
    "🐋：The user is confused about",
    "🐋：The user is upset that",
    "🐋：The user is very angry.",
    "🐋：The user is rightfully upset.",
    "🐋：The user denied",
    "🐋：OK I'm going in circles.",
    "🐋：OK let me use a different approach.",
    "🐋：OK, this is getting frustrating.",
    "🐋：OK this is very revealing.",
    "🐋：This is a great improvement!",
    "🐋：THIS is the bug!",
    "🐋：THIS IS THE BUG,",
    "🐋：this is a txt.",
];
fn positive(p: &StatePayload) -> bool {
    matches!(
        p,
        StatePayload::Haste { .. } | StatePayload::Iron { .. } | StatePayload::ShieldValue(_)
    )
}
fn negative(p: &StatePayload) -> bool {
    matches!(
        p,
        StatePayload::Ice { .. }
            | StatePayload::Berserk { .. }
            | StatePayload::Charm { .. }
            | StatePayload::Slow { .. }
            | StatePayload::Poison { .. }
            | StatePayload::Curse { .. }
    )
}
fn scale_time(p: &mut StatePayload, factor: i32) {
    match p {
        StatePayload::Haste { step, .. }
        | StatePayload::Iron { step, .. }
        | StatePayload::Berserk { step }
        | StatePayload::Charm { step, .. }
        | StatePayload::Slow { step } => *step = step.saturating_mul(factor),
        StatePayload::Ice { frozen_step } => *frozen_step = frozen_step.saturating_mul(factor),
        StatePayload::Poison { count, .. } => *count = count.saturating_mul(factor),
        _ => {}
    }
}
impl CombatRuntime {
    pub fn has_robot_boss(&self) -> bool {
        self.has_boss_entities && self.entities.iter().any(|(id, _)| self.is_rosmontic_boss(id, "robot"))
    }
    fn robot_quote(&mut self, id: EntityIdx, pool: &[&'static str], u: &mut RunUpdates) {
        let i = usize::from(self.rng.next_u8()) % pool.len();
        u.add_newline();
        u.add(
            RunUpdate::new(format!("“{}”", pool[i]), id.0 as usize, id.0 as usize, 0)
                .as_dialogue()
                .without_replay_target(),
        );
        u.add_newline();
    }
    /// 每个操作来源只反应一次，多段伤害不会重复触发；响应日志不再次进入扫描。
    pub fn robot_finish_operation(&mut self, u: &mut RunUpdates) {
        if !self.has_robot_boss() {
            return;
        }
        let events = u.updates.clone();
        let robots: Vec<_> = self
            .entities
            .iter()
            .filter_map(|(id, e)| (self.is_rosmontic_boss(id, "robot") && e.runtime.hp > 0).then_some(id))
            .collect();
        for robot in robots {
            let mut sources = Vec::new();
            for e in &events {
                let source = EntityIdx(e.caster as u32);
                let hits = e.target == robot.0 as usize
                    || e.targets.contains(&(robot.0 as usize))
                    || e.animation_targets.as_ref().is_some_and(|a| a.contains(&(robot.0 as usize)))
                    || e.hp_changes.as_ref().is_some_and(|a| a.iter().any(|h| h.player == robot.0 as usize));
                if hits
                    && e.has_caster
                    && source != robot
                    && self.entities.get(source).is_some()
                    && (e.skill_name.is_some() || e.has_damage_param || e.message.contains("攻击"))
                    && !sources.contains(&source)
                {
                    sources.push(source);
                }
            }
            for source in sources {
                if self.plain_effective_team(source) == self.plain_effective_team(robot) {
                    continue;
                }
                if self.entities.get(robot).unwrap().runtime.hp <= 0 {
                    break;
                }
                let related: Vec<_> = events.iter().filter(|e| e.caster == source.0 as usize).collect();
                let name = related.iter().find_map(|e| e.skill_name.clone()).unwrap_or_else(|| "普攻".to_owned());
                let call = related.iter().find_map(|e| e.skill_call.clone());
                let berserk_attack = related.iter().any(|e| e.message.contains("狂暴攻击"));
                let damage = !berserk_attack
                    && related.iter().any(|e| {
                        e.hp_changes
                            .as_ref()
                            .is_some_and(|a| a.iter().any(|h| h.player == robot.0 as usize && h.after < h.before))
                    });
                self.robot_react(robot, source, &name, call, damage, u);
            }
        }
        // 操作名取实际调用；普攻没有技能凭据，独立伤害/状态段也须统一投影。
        // 只清空重复文案，保留 HP 记录、动画目标及结算元数据。
        let mut shown = Vec::new();
        for e in &mut u.updates {
            if e.dialogue || e.message.trim().is_empty() {
                continue;
            }
            // 回避及零伤害消息以受击者占据 caster，亦属于上一条输入的结果段。
            if self.is_rosmontic_boss(EntityIdx(e.caster as u32), "robot")
                && (e.message.contains("回避") || e.message.contains("受到"))
            {
                e.message = "".into();
                continue;
            }
            let target = EntityIdx(e.target as u32);
            let robot = if self.is_rosmontic_boss(target, "robot") {
                Some(target)
            } else {
                e.animation_targets.as_ref().and_then(|a| {
                    a.iter()
                        .copied()
                        .map(|id| EntityIdx(id as u32))
                        .find(|id| self.is_rosmontic_boss(*id, "robot"))
                })
            };
            let Some(robot) = robot else { continue };
            if !e.has_caster {
                continue;
            }
            let source = e.caster;
            let name = e
                .skill_name
                .clone()
                .or_else(|| events.iter().filter(|v| v.caster == source).find_map(|v| v.skill_name.clone()))
                .or_else(|| crate::runtime::combat::skill_capture::captured_skill_name(&e.message))
                .unwrap_or_else(|| "普攻".to_owned());
            if shown.contains(&(source, robot)) {
                e.message = "".into();
            } else {
                e.message = format!("[0]输入了{name}").into();
                shown.push((source, robot));
            }
        }
    }

    fn robot_react(
        &mut self,
        robot: EntityIdx,
        enemy: EntityIdx,
        name: &str,
        call: Option<Box<crate::runtime::skill_call::SkillCall>>,
        damage: bool,
        u: &mut RunUpdates,
    ) {
        let e = self.entities.get(enemy).unwrap();
        let mut choices = vec![0];
        if damage && !self.has_plain_berserk_state(enemy) {
            choices.push(1);
        }
        if e.states.entries().iter().any(|s| positive(&s.payload)) || e.runtime.charge.active || e.runtime.hide.is_some() {
            choices.push(2);
        }
        if e.runtime.hide.is_some() || e.runtime.assassinate.is_some() {
            choices.push(3);
        }
        if matches!(name, "魅惑" | "狂暴术" | "减速术" | "冰冻术" | "投毒" | "诅咒" | "瘟疫") {
            choices.push(4);
        }
        if name == "净化" {
            choices.push(5);
        }
        if e.runtime.is_combat_minion() {
            choices.push(6);
        }
        if e.states.entries().iter().any(|s| negative(&s.payload)) {
            choices.push(7);
        }
        let choice = choices[usize::from(self.rng.next_u8()) % choices.len()];
        let pool = match choice {
            1 => DAMAGE,
            2 => BUFF,
            3 => HIDE,
            4 => BAD,
            5 => CLEAR,
            6 => PET,
            7 => DEBUFF,
            _ => DEFAULT,
        };
        if choice != 3 {
            self.robot_quote(robot, pool, u);
        }
        match choice {
            1 => {
                let states = &mut self.entities.get_mut(enemy).unwrap().states;
                states.clear_legacy_key(PLAIN_BERSERK_STATE_KEY);
                states.add_entry(StateEntry::berserk(PLAIN_BERSERK_STATE_KEY, 3));
                self.ros_message(robot, enemy, "[1]进入[狂暴]状态", u);
            }
            2 => {
                let source = self.entities.get(enemy).unwrap().clone();
                let dest = self.entities.get_mut(robot).unwrap();
                for mut s in source.states.entries().iter().filter(|s| positive(&s.payload)).cloned() {
                    scale_time(&mut s.payload, 2);
                    dest.states.clear_legacy_key(s.legacy_order_key);
                    dest.states.add_entry(s);
                }
                dest.runtime.shield = source.runtime.shield;
                if source.runtime.charge.active {
                    dest.runtime.charge = source.runtime.charge;
                    dest.runtime.charge.step *= 2;
                }
                if source.runtime.hide.is_some() {
                    dest.runtime.hide = source.runtime.hide;
                }
                dest.refresh_runtime_stats_from_template();
                self.ros_message(robot, enemy, "[0]复制了[1]的增益", u);
            }
            3 => {
                self.drain_plain_berserk_skill_into(robot, enemy, u);
                self.robot_quote(robot, pool, u);
            }
            4 => {
                let times = 2 + (self.rng.next_u8() % 3);
                for _ in 0..times {
                    let Some(t) = self.ros_enemies(robot, 1).first().copied() else {
                        break;
                    };
                    if let Some(mut call) = call.clone() {
                        call.caster = robot;
                        *call.caster_state = self.entities.get(robot).unwrap().runtime.clone();
                        self.restaurant_replay(&call, t, u);
                    } else if let Some(k) = crate::runtime::combat::boss::restaurant::SKILL_NAMES.iter().position(|s| *s == name)
                    {
                        self.restaurant_cast(robot, Some(robot), k as u8, t, u);
                    }
                }
            }
            5 => {
                if let Some(t) = self.ros_enemies(robot, 1).first().copied() {
                    self.entities.get_mut(t).unwrap().runtime.magic_point = -128;
                    self.ros_message(robot, t, "[1]的MP变为[-128]", u);
                }
            }
            6 => {
                let team = self.entities.get(robot).unwrap().runtime.team;
                let old = self.entities.get(enemy).unwrap().runtime.team;
                self.world.remove_alive(enemy, old);
                let e = self.entities.get_mut(enemy).unwrap();
                e.runtime.team = team;
                e.runtime.owner = robot;
                e.runtime.root_owner = robot;
                e.template.team = team;
                e.states.clear_legacy_key(76);
                self.world.revive_alive(enemy, team);
                self.ros_message(robot, enemy, "[1]加入了[0]的队伍", u);
            }
            7 => {
                let entries = self.entities.get(enemy).unwrap().states.entries().to_vec();
                let e = self.entities.get_mut(enemy).unwrap();
                for mut s in entries.into_iter().filter(|s| negative(&s.payload)) {
                    scale_time(&mut s.payload, 3);
                    e.states.set_payload(s.legacy_order_key, s.payload);
                }
                self.ros_message(robot, enemy, "[1]的减益持续时间延长至三倍", u);
            }
            _ => {
                for _ in 0..2 {
                    let Some(t) = self.ros_enemies(robot, 1).first().copied() else {
                        break;
                    };
                    let key = self.rng.next_u8() % 35;
                    self.restaurant_cast(robot, Some(robot), key, t, u);
                }
            }
        }
    }
}
