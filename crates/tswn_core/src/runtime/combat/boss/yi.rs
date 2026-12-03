//! 咦 Boss 与衍生物拜谢：闪避反击、猴咦射日与 MP 压制。
use crate::runtime::combat::{
    CombatRuntime, DEFAULT_CORE_SUMMON_KIND_EXPORT, EntityIdx, PlayerTemplate, QueuedEffect, RunUpdate, RunUpdates,
};
use crate::runtime::entity::BaixieRuntime;

/// Boss 名字。
pub const ID: &str = "咦";
/// 衍生物名字。
pub const BAIXIE: &str = "拜谢";

// 自动记录实际技能入口，菜品直接重用此处实现。
#[tswn_skill_capture::capture_skills(yi)]
impl CombatRuntime {
    pub fn yi_enemies(&self, actor: EntityIdx) -> Vec<EntityIdx> {
        // 菜品固定作用于食客，避免原技能再次随机选中其他角色。
        if let Some(target) = self.captured_skill_target(actor) {
            return vec![target];
        }
        let team = self.plain_effective_team(actor);
        self.world
            .flat_alive()
            .iter()
            .copied()
            .filter(|idx| self.plain_effective_team(*idx) != team)
            .collect()
    }

    fn yi_say(&self, actor: EntityIdx, message: &'static str, updates: &mut RunUpdates) {
        updates.add_newline();
        updates.add(RunUpdate::new(message, actor.0 as usize, actor.0 as usize, 1).without_replay_target());
        updates.add_newline();
    }

    pub fn drain_yi_action_into(&mut self, actor: EntityIdx, updates: &mut RunUpdates) {
        if !self.entities.get(actor).is_some_and(|e| e.runtime.active()) {
            return;
        }
        let turn = {
            let Some(state) = self
                .entities
                .get_mut(actor)
                .and_then(|e| e.runtime.boss.as_deref_mut().and_then(|b| b.yi.as_mut()))
            else {
                return;
            };
            state.turn = state.turn.saturating_add(1);
            state.turn
        };
        if turn == 1 {
            self.yi_say(actor, "[0]使用[咦拜涂地]", updates);
            self.yi_spawn_baixie(actor, updates);
            self.yi_spawn_baixie(actor, updates);
            return;
        }
        // 场上拜谢最多保留十个；不足十个且掷中时才再召唤，其余回合改为猴咦射日或普攻。
        let alive_baixie = self
            .entities
            .iter()
            .filter(|(_, entity)| {
                entity.runtime.alive
                    && entity.template.name == BAIXIE
                    && entity.runtime.owner == actor
                    && entity.runtime.is_minion()
            })
            .count();
        if alive_baixie < 10 && self.rng.next_u8().is_multiple_of(4) {
            self.yi_say(actor, "[0]使用[咦拜涂地]", updates);
            self.yi_spawn_baixie(actor, updates);
        } else if self.rng.next_u8().is_multiple_of(2) {
            self.yi_sun(actor, updates);
        } else {
            // 咦也会使用普通攻击，猴咦射日的永久加攻对普攻同样生效。
            self.yi_plain_attack(actor, updates);
        }
    }

    fn yi_spawn_baixie(&mut self, actor: EntityIdx, updates: &mut RunUpdates) {
        let Some(owner) = self.entities.get(actor) else {
            return;
        };
        let team = owner.runtime.team;
        let kind = self
            .registry
            .player_kind_id_by_export_name(DEFAULT_CORE_SUMMON_KIND_EXPORT)
            .expect("core summon kind missing");
        let mut template = PlayerTemplate::with_kind(0, BAIXIE, kind, team, 356, 76);
        template.speed = 68;
        template.agility = 69;
        template.defense = 99;
        template.magic = 78;
        template.resistance = 98;
        template.wisdom = 56;
        template.magic_point = 40;
        template.clone_build = self.entities.get(actor).and_then(|e| e.template.clone_build.clone());
        template.id_key_name = "yi-baixie".to_owned();
        // 拜谢自带 70 级反弹熟练度（召唤流程会重建技能表，放到生成后再写）。
        let reflect = self.registry.skill_id_by_export_name("core.skill.reflect");
        template.display_name = BAIXIE.to_owned();
        let idx = self.entities.next_spawn_idx(&template);
        self.effects.push(QueuedEffect::SpawnWithMessage {
            caster: actor,
            template: Box::new(template),
            message: std::borrow::Cow::Owned(format!("{BAIXIE}从虚空中出现了")),
        });
        self.drain_effects_into(updates);
        if let Some(spawned) = self.entities.get_mut(idx) {
            spawned.template.id_key_name = "yi-baixie".to_owned();
            spawned.runtime.boss_mut().baixie = Some(Box::new(BaixieRuntime::default()));
            // 拜谢的嘲讽值必须高于咦本体，保证敌方优先打拜谢。
            spawned.runtime.attract_bits = 1.0e12_f64.to_bits();
            // 拜谢自带 70 级反弹熟练度。
            if let Some(reflect) = reflect {
                spawned.template.skills = crate::runtime::entity::SkillLoadout::from_skill_levels([(reflect, 70)]);
            }
        }
    }

    /// 猴咦射日：一次 150% 魔攻，之后攻击力永久 +50%。
    fn yi_sun(&mut self, actor: EntityIdx, updates: &mut RunUpdates) {
        // 此 Boss 由 KODU16 fork 新增，Legacy 的 md5.js 没有对应的 aa 实现。
        // 上游固定传 true；保持移植行为，不跟随本次行动的智慧检定。
        let Some(target) = self.select_plain_default_attack_target(actor, true) else {
            return;
        };
        self.yi_say(actor, "[0]使用[猴咦射日]", updates);
        let atp = self.entities.get(actor).map_or(0.0, |entity| entity.runtime.get_at(true, &mut self.rng)) * 1.5;
        self.drain_plain_attack_with_atp_into(actor, target, true, atp, updates);
        if let Some(entity) = self.entities.get_mut(actor) {
            // 长战斗或菜品重复施法可能持续叠加，放大后限制在属性可表示范围内。
            let increase = |attack: i32| (i64::from(attack) * 3 / 2).clamp(i64::from(i32::MIN), i64::from(i32::MAX - 64)) as i32;
            entity.runtime.attack = increase(entity.runtime.attack);
            entity.template.attack = increase(entity.template.attack);
        }
        updates.add(RunUpdate::new("[0]攻击力永久上升50%", actor.0 as usize, actor.0 as usize, 0));
    }

    /// 咦的普通攻击：使用当前攻击力（含猴咦射日的永久加成）。
    fn yi_plain_attack(&mut self, actor: EntityIdx, updates: &mut RunUpdates) {
        // 此 Boss 由 KODU16 fork 新增，Legacy 的 md5.js 没有对应的 aa 实现。
        // 上游固定传 true；保持移植行为，不跟随本次行动的智慧检定。
        let Some(target) = self.select_plain_default_attack_target(actor, true) else {
            return;
        };
        self.drain_plain_default_attack_into(actor, target, false, updates);
    }

    /// 咦？：成功闪避后对 1~x-2 名敌人反击。
    pub fn yi_dodge_counter(&mut self, actor: EntityIdx, updates: &mut RunUpdates) {
        let enemies = self.yi_enemies(actor);
        let x = enemies.len();
        if x <= 2 {
            return;
        }
        let count = 1 + usize::from(self.rng.next_u8()) % (x - 2);
        self.yi_say(actor, "[0]说了一声[咦]", updates);
        for _ in 0..count {
            let enemies = self.yi_enemies(actor);
            if enemies.is_empty() {
                break;
            }
            let target = enemies[usize::from(self.rng.next_u8()) % enemies.len()];
            let atp = self.entities.get(actor).map_or(0.0, |entity| f64::from(entity.runtime.magic) * 0.6);
            self.drain_plain_attack_with_atp_into(actor, target, true, atp, updates);
        }
    }

    /// 拜谢的行动：随机对 1~2 名未拜谢过的敌人扣 20 MP 并标记；若场上所有敌方都已被拜谢过，则此次行动为咦回复 20 点生命。
    pub fn drain_baixie_action_into(&mut self, actor: EntityIdx, updates: &mut RunUpdates) {
        if !self.entities.get(actor).is_some_and(|e| e.runtime.active()) {
            return;
        }
        let owner = self.entities.get(actor).map(|e| e.runtime.owner);
        let enemies = self.yi_enemies(actor);
        let mut candidates: Vec<EntityIdx> = enemies
            .into_iter()
            .filter(|target| {
                !self
                    .entities
                    .get(actor)
                    .and_then(|e| e.runtime.boss.as_deref().and_then(|b| b.baixie.as_ref()))
                    .is_some_and(|state| state.thanked.contains(target))
            })
            .collect();
        if candidates.is_empty() {
            // 全场敌方都已被拜谢过：改为给咦回血。
            self.heal_yi_owner(actor, owner, updates);
            return;
        }
        let count = 1 + usize::from(self.rng.next_u8()) % 2;
        self.yi_say(actor, "[0]使用[！？拜拜？！]", updates);
        for _ in 0..count {
            if candidates.is_empty() {
                break;
            }
            let index = usize::from(self.rng.next_u8()) % candidates.len();
            let target = candidates.remove(index);
            if let Some(entity) = self.entities.get_mut(target) {
                entity.runtime.magic_point = (entity.runtime.magic_point - 20).max(0);
            }
            if let Some(state) = self
                .entities
                .get_mut(actor)
                .and_then(|e| e.runtime.boss.as_deref_mut().and_then(|b| b.baixie.as_mut()))
            {
                state.thanked.push(target);
            }
            updates.add(RunUpdate::new(
                "[1]被[0]拜谢，失去20点MP",
                actor.0 as usize,
                target.0 as usize,
                0,
            ));
        }
    }

    /// 场上所有敌方都已被拜谢过时，为咦回复 20 点生命。
    fn heal_yi_owner(&mut self, actor: EntityIdx, owner: Option<EntityIdx>, updates: &mut RunUpdates) {
        let Some(owner) = owner else {
            return;
        };
        if let Some(entity) = self.entities.get_mut(owner) {
            let before = entity.runtime.hp;
            entity.runtime.hp = (before + 20).min(entity.template.max_hp);
            let healed = entity.runtime.hp - before;
            if healed > 0 {
                let mut line = RunUpdate::new("[0]为[1]回复体力[2]点", actor.0 as usize, owner.0 as usize, 0);
                line.param = Some(healed as u32);
                updates.add(line);
            }
        }
    }

    /// 反弹命中后，给被反弹到的敌人也加上拜谢。
    pub fn mark_baixie_on(&mut self, baixie: EntityIdx, target: EntityIdx, updates: &mut RunUpdates) {
        let is_baixie = self
            .entities
            .get(baixie)
            .is_some_and(|e| e.runtime.boss.as_deref().is_some_and(|b| b.baixie.is_some()));
        if !is_baixie || !self.entities.get(target).is_some_and(|e| e.runtime.active()) {
            return;
        }
        let already = self
            .entities
            .get(baixie)
            .and_then(|e| e.runtime.boss.as_deref().and_then(|b| b.baixie.as_ref()))
            .is_some_and(|state| state.thanked.contains(&target));
        if already {
            return;
        }
        if let Some(entity) = self.entities.get_mut(target) {
            entity.runtime.magic_point = (entity.runtime.magic_point - 20).max(0);
        }
        if let Some(state) = self
            .entities
            .get_mut(baixie)
            .and_then(|e| e.runtime.boss.as_deref_mut().and_then(|b| b.baixie.as_mut()))
        {
            state.thanked.push(target);
        }
        updates.add(RunUpdate::new(
            "[1]被[0]反弹并拜谢，失去20点MP",
            baixie.0 as usize,
            target.0 as usize,
            0,
        ));
    }
    /// 目标当前是否被存活的拜谢压低了 MP 恢复。
    pub fn baixie_mp_scale(&self, target: EntityIdx) -> f64 {
        let mut thanked = false;
        for (_, entity) in self.entities.iter() {
            if !entity.runtime.alive {
                continue;
            }
            if let Some(state) = entity.runtime.boss.as_deref().and_then(|b| b.baixie.as_ref())
                && state.thanked.contains(&target)
            {
                thanked = true;
                break;
            }
        }
        if thanked { 0.5 } else { 1.0 }
    }
}
