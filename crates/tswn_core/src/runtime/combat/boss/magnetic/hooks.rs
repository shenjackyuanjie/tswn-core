//! 磁场角色的受击转阶段、复活、反击与可驱散计时。
use crate::runtime::combat::{
    CombatRuntime, DEFAULT_CORE_CLONE_KIND_EXPORT, EntityIdx, PlainAttackOnDamage, RunUpdates, RuntimeDefendValue,
};
// 被动触发同样保存技能入口，餐厅从真实日志重放当前实现。
#[tswn_skill_capture::capture_skills(magnetic_hooks)]
impl CombatRuntime {
    /// 临死反击需要记住真正的攻击者和致死伤害；百万力量同时封印后续复活。
    pub fn record_magnetic_damage(&mut self, caster: EntityIdx, target: EntityIdx, amount: i32) {
        let curse = self.magnetic_million(caster)
            && self.entities.get(target).is_some_and(|e| amount >= e.runtime.hp && e.runtime.hp > 0);
        if curse {
            self.magnetic_state(target).tiger_curse = true;
        }
        if let Some(s) = self
            .entities
            .get_mut(target)
            .and_then(|e| e.runtime.boss.as_deref_mut().and_then(|b| b.rosmontic.as_mut()))
            .and_then(|s| s.magnetic.as_mut())
        {
            s.last_caster = Some(caster);
            s.last_damage = amount;
        }
    }
    pub fn magnetic_set_killer(&mut self, caster: EntityIdx, target: EntityIdx) {
        if self.magnetic_million(caster) {
            self.magnetic_state(target).tiger_curse = true;
        }
        if let Some(s) = self
            .entities
            .get_mut(target)
            .and_then(|e| e.runtime.boss.as_deref_mut().and_then(|b| b.rosmontic.as_mut()))
            .and_then(|s| s.magnetic.as_mut())
        {
            s.last_caster = Some(caster);
        }
    }
    pub fn magnetic_cursed(&self, target: EntityIdx) -> bool {
        self.entities
            .get(target)
            .and_then(|e| e.runtime.rosmontic.as_ref())
            .and_then(|s| s.magnetic.as_ref())
            .is_some_and(|s| s.tiger_curse)
    }
    pub fn magnetic_robot_shielded(&self, target: EntityIdx) -> bool {
        self.entities
            .get(target)
            .and_then(|e| e.runtime.rosmontic.as_ref())
            .and_then(|s| s.magnetic.as_ref())
            .and_then(|s| s.robot_owner)
            .and_then(|owner| self.entities.get(owner))
            .filter(|e| e.is_active())
            .and_then(|e| e.runtime.rosmontic.as_ref())
            .and_then(|s| s.magnetic.as_ref())
            .is_some_and(|s| s.iron_turns > 0)
    }
    /// 太极地狱拳把原威力按七三分给场上随机其他角色和攻击者；标记防止反射递归。
    pub fn magnetic_pre_defend(&mut self, target: EntityIdx, value: &mut RuntimeDefendValue, updates: &mut RunUpdates) {
        let caster = value.caster();
        if !self.is_rosmontic_boss(target, "hell") || self.magnetic_million(caster) {
            return;
        }
        let Some(atp) = value.atp().filter(|v| *v > 0.0) else { return };
        if self.magnetic_state(target).reflecting || !self.entities.get(caster).is_some_and(|e| e.runtime.hp > 0) {
            return;
        }
        let level = self.ros_state(target).levels[2];
        if i32::from(self.rng.next_u8()) >= level
            || self.rng.next_u8() >= 128
            || !self.entities.get(target).unwrap().is_active()
            || !self.entities.get_mut(target).unwrap().runtime.mp_ready(&mut self.rng)
        {
            return;
        }
        let identity = self.entities.get(caster).unwrap().template.id_key_name.clone();
        let mut allies: Vec<_> = self
            .world
            .flat_alive()
            .iter()
            .copied()
            .filter(|id| self.entities.get(*id).unwrap().template.id_key_name != identity)
            .collect();
        self.rng.sort_list(&mut allies);
        self.magnetic_state(target).reflecting = true;
        value.set_atp(0.0);
        self.ros_message(target, caster, "[0]使用[太极地狱拳]", updates);
        if let Some(ally) = allies.first().copied() {
            let part = (atp * 0.7).ceil();
            self.ros_hit(target, ally, true, part, false, PlainAttackOnDamage::None, updates);
            self.ros_hit(target, caster, true, atp - part, false, PlainAttackOnDamage::None, updates);
        } else {
            self.ros_hit(target, caster, true, atp, false, PlainAttackOnDamage::None, updates);
        }
        self.magnetic_state(target).reflecting = false;
    }
    /// 亚飞独立护盾不透支溢出伤害；力场同时保护全部模拟体。
    pub fn magnetic_defend(&mut self, target: EntityIdx, value: &mut RuntimeDefendValue, updates: &mut RunUpdates) -> bool {
        let Some(mut damage) = value.damage() else { return false };
        let million = self.magnetic_million(value.caster());
        if !million && self.magnetic_robot_shielded(target) {
            value.set_damage(0);
            return true;
        }
        if self.is_rosmontic_boss(target, "hell") {
            if let Some(child) = self
                .ros_state(target)
                .child
                .filter(|id| self.entities.get(*id).is_some_and(|e| e.runtime.hp > 0))
            {
                self.entities.get_mut(child).unwrap().runtime.move_state.speed_points = 2048;
            }
            let level = self.ros_state(target).levels[5];
            if i32::from(self.rng.next_u8()) < level
                && !million
                && self.entities.get(target).unwrap().is_active()
                && self.entities.get_mut(target).unwrap().runtime.mp_ready(&mut self.rng)
            {
                damage >>= 6;
            }
            if !million && !self.magnetic_state(target).upgraded && self.entities.get(target).unwrap().runtime.hp - damage <= 184
            {
                self.magnetic_state(target).upgraded = true;
                self.ros_state(target).levels = vec![90, 48, 138, 30, 40, 180, 0, 0, 0, 0, 0];
                self.entities.get_mut(target).unwrap().runtime.move_state.speed_points = 4096;
                self.rosmontic_message(target, "[0]发动[人剑合一]，抵挡所有伤害", updates);
                damage = 0;
            }
            value.set_damage(damage);
        }
        if self.is_rosmontic_boss(target, "tigershark")
            && !self.magnetic_state(target).upgraded
            && self.entities.get(target).unwrap().runtime.hp - damage <= 180
        {
            self.magnetic_state(target).upgraded = true;
            let s = self.ros_state(target);
            s.levels[2] = 80;
            s.levels[5] = 20;
            s.levels[7] = 35;
            for v in s.levels.iter_mut().skip(1) {
                *v += 20;
            }
            self.entities.get_mut(target).unwrap().refresh_runtime_stats_from_template();
        }
        let name = self.entities.get(target).unwrap().template.name.clone();
        if !self.is_rosmontic_boss(target, "dark") && !self.is_rosmontic_boss(target, "ironbird") {
            return false;
        }
        if damage > 0 && self.magnetic_state(target).iron_turns > 0 {
            let threshold = if million {
                0
            } else {
                self.magnetic_state(target).iron_threshold
            };
            if damage <= threshold {
                damage = if name == "dark" { 1 } else { 0 };
            } else {
                damage -= threshold;
                self.magnetic_break_iron(target, updates);
            }
        }
        if name == "ironbird" {
            let s = self.magnetic_state(target);
            if s.shield_pool <= 0 || million {
                s.shield_pool = 0;
            } else {
                s.shield_pool = s.shield_pool.saturating_sub(damage.max(0));
                damage = 0;
            }
            value.set_damage(damage);
            return true;
        }
        value.set_damage(damage);
        false
    }
    pub fn magnetic_break_iron(&mut self, target: EntityIdx, updates: &mut RunUpdates) {
        let Some(s) = self
            .entities
            .get_mut(target)
            .and_then(|e| e.runtime.boss.as_deref_mut().and_then(|b| b.rosmontic.as_mut()))
            .and_then(|s| s.magnetic.as_mut())
        else {
            return;
        };
        if s.iron_turns == 0 {
            return;
        }
        s.iron_turns = 0;
        s.iron_threshold = 0;
        self.entities.get_mut(target).unwrap().refresh_runtime_stats_from_template();
        self.rosmontic_message(target, "[0]的[护体状态]结束了", updates);
    }
    /// 黑暗第三阶段按自身行动消耗七次生命力，死亡复活不能重置此计数。
    pub fn end_magnetic_action(&mut self, actor: EntityIdx, updates: &mut RunUpdates) {
        let Some(s) = self
            .entities
            .get_mut(actor)
            .and_then(|e| e.runtime.boss.as_deref_mut().and_then(|b| b.rosmontic.as_mut()))
            .and_then(|s| s.magnetic.as_mut())
        else {
            return;
        };
        let mut refresh = false;
        if s.haste_turns > 0 {
            s.haste_turns -= 1;
            if s.haste_turns == 0 {
                s.haste_factor = 0;
                refresh = true;
            }
        }
        let iron_expired = s.iron_turns == 1;
        if s.iron_turns > 1 {
            s.iron_turns -= 1;
        }
        let simulated = s.simulate_turns == 1;
        s.simulate_turns = s.simulate_turns.saturating_sub(1);
        let ended = s.super_turns == 1;
        s.super_turns = s.super_turns.saturating_sub(1);
        if ended {
            s.super_ended = true;
            refresh = true;
        }
        if refresh {
            self.entities.get_mut(actor).unwrap().refresh_runtime_stats_from_template();
        }
        if iron_expired {
            self.magnetic_break_iron(actor, updates);
            if self.is_rosmontic_boss(actor, "dark") {
                self.ros_advance(actor, -128);
            }
        }
        if simulated && self.entities.get(actor).unwrap().runtime.hp > 0 {
            self.magnetic_simulate(actor, updates);
        }
        if ended && self.entities.get(actor).unwrap().runtime.hp > 0 {
            self.rosmontic_message(actor, "[0]的[修罗轮回]结束，生命力耗尽", updates);
            self.entities.get_mut(actor).unwrap().runtime.hp = 0;
            self.drain_plain_lethal_damage_into(actor, actor, updates);
        }
    }
    pub fn dispel_magnetic_into(&mut self, target: EntityIdx, updates: &mut RunUpdates) {
        let Some(s) = self
            .entities
            .get_mut(target)
            .and_then(|e| e.runtime.boss.as_deref_mut().and_then(|b| b.rosmontic.as_mut()))
            .and_then(|s| s.magnetic.as_mut())
        else {
            return;
        };
        let simulate = s.simulate_turns > 0;
        let super_end = s.super_turns > 0;
        s.simulate_turns = 0;
        s.haste_turns = 0;
        s.haste_factor = 0;
        s.super_turns = 0;
        if super_end {
            s.super_ended = true;
        }
        self.magnetic_break_iron(target, updates);
        self.entities.get_mut(target).unwrap().refresh_runtime_stats_from_template();
        if simulate && self.entities.get(target).unwrap().runtime.hp > 0 {
            self.magnetic_simulate(target, updates);
        }
        if super_end && self.entities.get(target).unwrap().runtime.hp > 0 {
            self.entities.get_mut(target).unwrap().runtime.hp = 0;
            self.drain_plain_lethal_damage_into(target, target, updates);
        }
    }
    pub fn magnetic_revive(&mut self, target: EntityIdx, updates: &mut RunUpdates) -> bool {
        if self.entities.get(target).unwrap().runtime.hp > 0 || self.magnetic_cursed(target) {
            return false;
        }
        if self.is_rosmontic_boss(target, "dark") {
            let s = self.magnetic_state(target);
            if s.super_ended {
                return false;
            }
            let phase = s.phase;
            if phase == 1 && s.last_damage >= 160 {
                s.phase = 2;
                self.ros_state(target).levels[1..4].copy_from_slice(&[20, 23, 25]);
                self.rosmontic_message(target, "[0]发动[黑暗轮回]", updates);
            } else if phase == 2 {
                let s = self.magnetic_state(target);
                s.phase = 3;
                s.super_turns = 7;
                self.rosmontic_message(target, "[0]发动[修罗轮回]", updates);
            }
            self.entities.get_mut(target).unwrap().runtime.hp = 425;
            self.entities.get_mut(target).unwrap().refresh_runtime_stats_from_template();
            self.rosmontic_message(target, "[0]使用[修罗永生决]", updates);
            return true;
        }
        if !self.is_rosmontic_boss(target, "tigershark") {
            return false;
        }
        let Some(caster) = self.magnetic_state(target).last_caster else {
            return false;
        };
        let dark = self.is_rosmontic_boss(caster, "dark") && self.magnetic_state(caster).phase == 3;
        let level = self.ros_state(target).levels[1];
        if level <= 0 || (self.rng.r127() as i32 >= level && !dark) || caster == target {
            return false;
        }
        self.ros_state(target).levels[1] = 0;
        {
            let s = self.magnetic_state(target);
            s.million_power = true;
            s.million_bonus = dark;
        }
        // 临时保留一点生命使反击走完整攻击管线，结束后统一回复 180 点。
        self.entities.get_mut(target).unwrap().runtime.hp = 1;
        self.entities.get_mut(target).unwrap().refresh_runtime_stats_from_template();
        self.rosmontic_message(target, "[0]: 他妈的磁场转动——[一百万匹]力量！", updates);
        self.rosmontic_message(target, "[0]使用[海虎爆破拳]", updates);
        let killer = self.entities.get(caster).unwrap();
        let root = if killer.runtime.is_combat_minion() {
            killer.runtime.root_owner
        } else {
            caster
        };
        let identity = self.entities.get(root).unwrap().template.id_key_name.clone();
        let clone_kind = self.registry.player_kind_id_by_export_name(DEFAULT_CORE_CLONE_KIND_EXPORT);
        let mut victims = vec![root];
        victims.extend(
            self.entities
                .iter()
                .filter(|(id, e)| {
                    // 原生分身有独立编号，仍应与击杀者本体一起承受百万匹反击。
                    *id != root
                        && *id != target
                        && e.runtime.hp > 0
                        && (e.template.id_key_name == identity
                            || (e.runtime.root_owner == root && Some(e.template.kind) == clone_kind))
                })
                .map(|(id, _)| id),
        );
        for t in victims {
            let atp = self.ros_atp(target, false) * 20.0;
            self.ros_hit(target, t, false, atp, false, PlainAttackOnDamage::None, updates);
        }
        {
            let s = self.magnetic_state(target);
            s.million_power = false;
            s.million_bonus = false;
        }
        self.entities.get_mut(target).unwrap().runtime.hp = 180;
        self.entities.get_mut(target).unwrap().refresh_runtime_stats_from_template();
        self.rosmontic_message(target, "[0]回复体力[180]点", updates);
        true
    }
}
