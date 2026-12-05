//! Boss 专属机制族：单只 Boss 独立成文件，多文件家族按子目录归类。
//!
//! 与 [`super::skills::boss`]（Boss 技能的三个 match 派发）是不同层次：这里是单只
//! Boss 或机制家族的专属实现，`skills/boss.rs` 是「技能 → Boss 技能」的派发逻辑。
//!
//! # 普通对局隔离约定
//!
//! 新增或移植 Boss 机制时，必须遵守以下四条边界，避免影响非 Boss 对战或同名普通角色：
//!
//! 1. **身份判定不唯名字**：Boss 专属行动、防御、免伤、状态修正和模型投影必须同时校验
//!    [`crate::runtime::PlayerKindFlags::BOSS`]；Boss 召唤物／衍生物必须校验
//!    [`crate::runtime::PlayerRuntime::is_minion`] 与归属 Boss 身份或专属运行态（如 `baixie`、
//!    `quilt_minion`、`rosmontic`、`root_owner`），严禁只用 `template.name == ...` 或裸
//!    `id_key_name` 判断。[`CombatRuntime::compute_has_boss_entities`] 同样只看 `BOSS` 标记与
//!    `runtime.boss.is_some()`。
//! 2. **热路径由 `has_boss_entities` 守卫**：共享执行链（`round/mod.rs`、`attack.rs`、
//!    `defense.rs`、`passive.rs` 等）在进入 Boss 钩子前应先检查 `self.has_boss_entities`，
//!    确保纯普通对局零额外遍历、零额外随机数消耗。
//! 3. **禁止对任意目标触发懒分配探查**：[`crate::runtime::PlayerRuntime::boss_mut`] 与
//!    `PlayerRuntime` 的 `DerefMut` 都会懒分配 `Box<BossRuntimeExt>`。行动前后、受击、驱散、
//!    净化、死亡等跨实体钩子若只是检查或修改已有状态，必须显式使用
//!    `entity.runtime.boss.as_deref_mut()`，防止在含 Boss 的混合对局里给普通角色分配空扩展。
//! 4. **不改写普通对局共享基线**：普通技能的数值上限（例如蓄力固定 +32 MP 与行动后恢复 +16 MP
//!    无 100 封顶、能量药水封顶 [`crate::runtime::MAGIC_POINT_CAP`]）、名字图标的 `@!` 修饰符规则以及
//!    `BattleModelState` 投影语义都属于主线基线，移植或新增 Boss 时必须逐项核对，不得顺带覆盖。

// 故障 AI 按实际操作日志反应。
pub mod cirno;
#[cfg(test)]
pub mod cirno_tests;
pub mod conan;
pub mod fish;
#[cfg(test)]
pub mod fish_tests;
// 磁场 Boss 共用状态钩子，剑技与模拟实现按子目录拆分维护。
pub mod magnetic;
pub mod mario;
pub mod md5;
#[cfg(test)]
pub mod md5_tests;
pub mod quilt;
#[cfg(test)]
pub mod quilt_tests;
// 涵虚状态与技能独立实现，伤害钩子接入共用链。
pub mod rc;
#[cfg(test)]
pub mod rc_tests;
// 最后一批角色与小队共享状态、支援和防御钩子。
pub mod remaining;
// 餐厅的免疫、食材记录与两回合做菜流程。
pub mod restaurant;
pub mod return_void;
#[cfg(test)]
pub mod return_void_tests;
pub mod robot;
#[cfg(test)]
pub mod robot_tests;
pub mod rosmontic;
#[cfg(test)]
pub mod rosmontic_tests;
pub mod rumia;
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
// 东方角色共用召唤与状态钩子，招式按机制族拆分在子目录中。
pub mod touhou;
pub mod wheel;
pub mod xjy;
#[cfg(test)]
pub mod xjy_tests;
pub mod yi;
#[cfg(test)]
pub mod yi_tests;
pub mod yuri;

use crate::runtime::combat::{CombatRuntime, EntityIdx, RunUpdate, RunUpdates};

impl CombatRuntime {
    /// 将独立台词投影成带角色引用和语气的单独战报行。
    pub fn boss_structured_dialogue(
        &self,
        actor: EntityIdx,
        target: Option<EntityIdx>,
        text: &'static str,
        updates: &mut RunUpdates,
    ) {
        if updates.segment_had_updates() {
            updates.add_newline();
        }
        let event = RunUpdate::new(text, actor.0 as usize, target.unwrap_or(actor).0 as usize, 1).as_dialogue();
        updates.add(if target.is_some() {
            event
        } else {
            event.without_replay_target()
        });
        updates.add_newline();
    }
}
