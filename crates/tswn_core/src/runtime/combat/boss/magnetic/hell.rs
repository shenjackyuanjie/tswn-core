//! 地狱剑技、战神召唤及双方普攻后的协同追击。
use crate::runtime::combat::{
    CombatRuntime, DEFAULT_CORE_COUNTER_SKILL_EXPORT, DEFAULT_CORE_PROTECT_SKILL_EXPORT, EntityIdx, PLAIN_FIRE_STATE_KEY,
    PlainAttackOnDamage, RunUpdates, SkillLoadout,
};
#[tswn_skill_capture::capture_skills(magnetic_hell)]
impl CombatRuntime {
    pub fn magnetic_hell_cast(&mut self, actor: EntityIdx, skill: usize, updates: &mut RunUpdates) {
        if skill == 0 {
            self.magnetic_summon_wargod(actor, updates);
            return;
        }
        if matches!(skill, 3 | 4) {
            if let Some(t) = self.ros_enemies(actor, 1).first().copied() {
                self.magnetic_hell_direct(actor, t, skill, updates);
            }
            return;
        }
        let text = match skill {
            1 => "[0]使用[地狱之剑]",
            3 => "[0]使用[地狱穿心剑]",
            4 => "[0]使用[地狱日蚀剑]",
            6 => "[0]使用[地狱之火]",
            7 => "[0]使用[地狱风暴剑]",
            8 => "[0]使用[地狱分割]",
            _ => "[0]使用[地狱断头]",
        };
        self.rosmontic_message(actor, text, updates);
        match skill {
            1 => self.magnetic_area(actor, 11, 1.2, PlainAttackOnDamage::None, updates),
            7 => self.magnetic_area(actor, 6, 1.1, PlainAttackOnDamage::None, updates),
            _ => {
                let Some(t) = self.ros_enemies(actor, 1).first().copied() else {
                    return;
                };
                match skill {
                    // 穿心与日蚀也可由战神联动，统一走指定目标入口。
                    6 => {
                        let fire = self.entities.get(t).unwrap().states.fire_mag(PLAIN_FIRE_STATE_KEY);
                        let atp = self.ros_atp(actor, true) * 1.25 * (1.5 + fire);
                        self.ros_hit(
                            actor,
                            t,
                            true,
                            atp,
                            false,
                            PlainAttackOnDamage::Fire(PLAIN_FIRE_STATE_KEY),
                            updates,
                        );
                    }
                    8 => self.magnetic_combo(actor, t, 6, 0.99, 0.33, true, updates),
                    9 => {
                        let instant = self.rng.r127() < 7
                            || (self.rng.r127() < 30 && {
                                let e = self.entities.get(t).unwrap();
                                e.runtime.hp * 2 < e.template.max_hp || e.runtime.hp <= 200
                            });
                        if instant && !self.is_restaurant(t) {
                            let hp = self.entities.get(t).unwrap().runtime.hp;
                            self.record_magnetic_damage(actor, t, hp);
                            self.entities.get_mut(t).unwrap().runtime.hp = 0;
                            self.drain_plain_lethal_damage_into(actor, t, updates);
                        } else {
                            let atp = self.ros_atp(actor, false) * 1.7;
                            self.ros_hit(actor, t, false, atp, false, PlainAttackOnDamage::None, updates);
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    /// 联动追击固定沿用本次普攻目标，不在多敌人场景重新随机选敌。
    fn magnetic_hell_direct(&mut self, actor: EntityIdx, target: EntityIdx, skill: usize, updates: &mut RunUpdates) {
        if skill == 3 {
            self.ros_message(actor, target, "[0]使用[地狱穿心剑]", updates);
            let atp = self.ros_atp(actor, false) * 3.0;
            if self.ros_hit(actor, target, false, atp, false, PlainAttackOnDamage::None, updates) > 0
                && self.entities.get(target).unwrap().runtime.hp > 0
            {
                self.magnetic_heartbreak(actor, target, updates);
            }
        } else {
            self.ros_message(actor, target, "[0]使用[地狱日蚀剑]", updates);
            let count = 5 + (self.rng.next_u8() & 3);
            self.magnetic_combo(actor, target, count, 0.33, 0.33, false, updates);
        }
    }
    /// 穿心剑永久修改基础属性；速度先移除 +160，当前体力不被强行截断。
    fn magnetic_heartbreak(&mut self, actor: EntityIdx, target: EntityIdx, updates: &mut RunUpdates) {
        if self.is_restaurant(target) {
            return;
        }
        let e = self.entities.get_mut(target).unwrap();
        // 同步分身构造数据，受创者之后召唤或分身时也沿用削弱后的八围。
        e.template.attack = (f64::from(e.template.attack) * 0.7) as i32;
        e.template.defense = (f64::from(e.template.defense) * 0.7) as i32;
        e.template.speed = (f64::from(e.template.speed - 160) * 0.7) as i32 + 160;
        e.template.agility = (f64::from(e.template.agility) * 0.7) as i32;
        e.template.magic = (f64::from(e.template.magic) * 0.7) as i32;
        e.template.resistance = (f64::from(e.template.resistance) * 0.7) as i32;
        e.template.wisdom = (f64::from(e.template.wisdom) * 0.7) as i32;
        e.template.max_hp = (f64::from(e.template.max_hp) * 0.7).max(1.0) as i32;
        // 汇总数值及分身构造参数在下方统一重建。
        e.runtime.magic_point = -40;
        e.runtime.move_state.speed_points = -1024;
        Self::magnetic_sync_template(&mut e.template);
        e.refresh_runtime_stats_from_template();
        self.ros_message(actor, target, "[1]的基础属性与体力上限减少[30%]", updates);
    }
    fn magnetic_summon_wargod(&mut self, actor: EntityIdx, updates: &mut RunUpdates) {
        self.ros_state(actor).levels[0] = 0;
        self.magnetic_state(actor).upgraded = true;
        self.rosmontic_message(actor, "[0]使用[地狱战神]", updates);
        let e = self.entities.get(actor).unwrap();
        let attrs = [
            e.template.max_hp,
            e.template.attack,
            e.template.defense,
            e.template.speed,
            e.template.agility,
            e.template.magic,
            e.template.resistance,
            e.template.wisdom,
        ];
        let child = self.pcb_spawn(actor, 40, "战神", attrs, 2048, 32768.0, updates);
        // 反击与守护复用原生被动；两种主动拳技由协同逻辑调用。
        let skills = [(DEFAULT_CORE_COUNTER_SKILL_EXPORT, 78), (DEFAULT_CORE_PROTECT_SKILL_EXPORT, 90)]
            .map(|(name, level)| (self.registry.skill_id_by_export_name(name).unwrap(), level));
        self.entities.get_mut(child).unwrap().template.skills = SkillLoadout::from_skill_levels(skills);
        self.ros_state(child).levels = vec![78, 35, 50, 90];
        self.ros_state(actor).child = Some(child);
    }
    pub fn magnetic_wargod_action(&mut self, actor: EntityIdx, updates: &mut RunUpdates) {
        let cost = 8 + i32::from(self.rng.next_u8() & 15);
        if self.entities.get(actor).unwrap().runtime.magic_point >= cost {
            if self.rng.r127() < 35
                && let Some(t) = self.ros_enemies(actor, 1).first().copied()
            {
                self.entities.get_mut(actor).unwrap().runtime.magic_point -= cost;
                self.magnetic_wargod_critical(actor, t, updates);
                return;
            }
            if self.rng.r127() < 50 {
                self.entities.get_mut(actor).unwrap().runtime.magic_point -= cost;
                self.magnetic_wargod_sweep(actor, updates);
                return;
            }
        }
        let Some(t) = self.select_plain_default_attack_target(actor, true) else {
            return;
        };
        // 战神普攻及地狱追击使用同一目标。
        let r = &mut self.entities.get_mut(actor).unwrap().runtime;
        let cost = (r.magic - r.attack).max(0) / 4;
        let magic = r.magic > r.attack && r.magic_point >= cost;
        if magic {
            r.magic_point -= cost;
        }
        let atp = self.ros_atp(actor, magic);
        self.ros_message(
            actor,
            t,
            if magic {
                "[0]发起魔法攻击"
            } else {
                "[0]发起物理攻击"
            },
            updates,
        );
        self.ros_hit(actor, t, magic, atp, false, PlainAttackOnDamage::None, updates);
        let owner = self.entities.get(actor).unwrap().runtime.owner;
        if !self.entities.get(owner).is_some_and(|e| e.is_active()) || self.entities.get(t).unwrap().runtime.hp <= 0 {
            return;
        }
        let hp_low = {
            let e = self.entities.get(t).unwrap();
            f64::from(e.runtime.hp) <= f64::from(e.template.max_hp) * 0.65
        };
        if hp_low && (self.rng.next_u8() & 63) < 40 && self.entities.get(owner).unwrap().runtime.magic_point > 0 {
            self.magnetic_hell_direct(owner, t, 4, updates);
        } else if hp_low && (self.rng.next_u8() & 63) < 20 && self.entities.get(owner).unwrap().runtime.magic_point > 0 {
            self.magnetic_hell_direct(owner, t, 3, updates);
        } else if (self.rng.next_u8() & 63) < 48 && self.entities.get(owner).unwrap().runtime.magic_point > 0 {
            self.ros_message(owner, t, "[0]使用[地狱之剑]", updates);
            let atp = self.ros_atp(owner, true) * 2.5 / 1.5 * 1.7;
            self.ros_hit(owner, t, true, atp, false, PlainAttackOnDamage::None, updates);
        } else {
            let atp = self.ros_atp(owner, true);
            self.ros_hit(owner, t, true, atp, false, PlainAttackOnDamage::None, updates);
        }
    }
    pub fn magnetic_wargod_assist(&mut self, actor: EntityIdx, target: EntityIdx, updates: &mut RunUpdates) {
        if self.entities.get(target).unwrap().runtime.hp <= 0 {
            return;
        }
        let Some(child) = self
            .ros_state(actor)
            .child
            .filter(|id| self.entities.get(*id).is_some_and(|e| e.is_active()))
        else {
            return;
        };
        let low = {
            let e = self.entities.get(target).unwrap();
            f64::from(e.runtime.hp) <= f64::from(e.template.max_hp) * 0.65
        };
        let has_mp = self.entities.get(child).unwrap().runtime.magic_point > 0;
        if low && (self.rng.next_u8() & 63) < 35 && has_mp {
            self.magnetic_wargod_critical(child, target, updates);
        } else if (self.rng.next_u8() & 63) < 35 && has_mp {
            self.magnetic_wargod_sweep(child, updates);
        } else {
            let atp = self.ros_atp(child, true);
            self.ros_hit(child, target, true, atp, false, PlainAttackOnDamage::None, updates);
        }
    }
    fn magnetic_wargod_critical(&mut self, actor: EntityIdx, target: EntityIdx, updates: &mut RunUpdates) {
        self.ros_message(actor, target, "[0]使用[战神灭世拳]", updates);
        let atp = self.ros_atp(actor, false) * 1.1;
        self.ros_hit(actor, target, false, atp, false, PlainAttackOnDamage::None, updates);
    }
    fn magnetic_wargod_sweep(&mut self, actor: EntityIdx, updates: &mut RunUpdates) {
        self.rosmontic_message(actor, "[0]使用[战神毁天拳]", updates);
        self.magnetic_area(actor, 4, 1.0, PlainAttackOnDamage::None, updates);
    }
}
