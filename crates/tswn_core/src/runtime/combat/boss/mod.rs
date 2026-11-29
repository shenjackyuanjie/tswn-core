//! Boss 专属机制族：每只 Boss 一个文件，文件名表达具体 Boss 对象。
//!
//! 与 [`super::skills::boss`]（Boss 技能的三个 match 派发）是不同层次：这里是单只
//! Boss 的专属实现，`skills/boss.rs` 是「技能 → Boss 技能」的派发逻辑。

pub mod alice_ran;
pub mod cirno;
#[cfg(test)]
pub mod cirno_tests;
pub mod conan;
pub mod fish;
#[cfg(test)]
pub mod fish_tests;
pub mod flandre_letty_chen;
pub mod mario;
pub mod pcb_hooks;
pub mod pcb_summons;
#[cfg(test)]
pub mod pcb_tests;
pub mod phantom_youmu_yuyuko;
pub mod quilt;
#[cfg(test)]
pub mod quilt_tests;
pub mod rc;
#[cfg(test)]
pub mod rc_tests;
pub mod reimu_marisa;
pub mod return_void;
#[cfg(test)]
pub mod return_void_tests;
pub mod rosmontic;
#[cfg(test)]
pub mod rosmontic_tests;
pub mod rumia;
pub mod scarlet_mansion;
pub mod scarlet_support;
pub mod slime;
pub mod smdd;
#[cfg(test)]
pub mod smdd_tests;
pub mod squall;
#[cfg(test)]
pub mod squall_tests;
pub mod testsubject;
pub mod thanos;
pub mod tiger;
#[cfg(test)]
pub mod tiger_tests;
// 最后一批角色与小队共享状态、支援和防御钩子。
pub mod remaining;
pub mod remaining_children;
pub mod remaining_hooks;
pub mod remaining_skills;
#[cfg(test)]
pub mod remaining_tests;
pub mod touhou;
#[cfg(test)]
pub mod touhou_tests;
pub mod wheel;
pub mod xjy;
#[cfg(test)]
pub mod xjy_tests;
pub mod yi;
#[cfg(test)]
pub mod yi_tests;
pub mod yuri;

use super::{CombatRuntime, EntityIdx, RunUpdate, RunUpdates};

impl CombatRuntime {
    /// Boss 台词自成一行，状态、伤害和下一次行动各自沿用战报的分行规则。
    pub fn boss_dialogue(
        &self,
        actor: EntityIdx,
        target: Option<EntityIdx>,
        text: &'static str,
        score: u32,
        updates: &mut RunUpdates,
    ) {
        if updates.segment_had_updates() {
            updates.add_newline();
        }
        updates.add_with(|| {
            let event = RunUpdate::new(text, actor.0 as usize, target.unwrap_or(actor).0 as usize, score).as_dialogue();
            if target.is_some() {
                event
            } else {
                event.without_replay_target()
            }
        });
        updates.add_newline();
    }
}
