//! Huaji 磁场角色的逐槽选招与共享连击；伤害继续经过原生防御和死亡链。
pub mod hell;
pub mod hooks;
pub mod ironbird;
#[cfg(test)]
pub mod tests;

use crate::runtime::combat::{CombatRuntime, EntityIdx, PlainAttackOnDamage, PlayerKindFlags, PlayerTemplate, RunUpdates};
use crate::runtime::entity::MagneticRuntime;
#[tswn_skill_capture::capture_skills(magnetic)]
impl CombatRuntime {
    pub fn magnetic_state(&mut self, actor: EntityIdx) -> &mut MagneticRuntime {
        self.ros_state(actor).magnetic.get_or_insert_with(Default::default)
    }
    pub fn magnetic_million(&self, actor: EntityIdx) -> bool {
        self.entities
            .get(actor)
            .and_then(|e| e.runtime.rosmontic.as_ref())
            .and_then(|s| s.magnetic.as_ref())
            .is_some_and(|s| s.million_power)
    }
    /// 永久修改八围后同步子分身构造参数，避免模拟体再次召唤时缺少蓝图。
    pub fn magnetic_sync_template(template: &mut PlayerTemplate) {
        let attrs = [
            template.attack,
            template.defense,
            template.speed - 160,
            template.agility,
            template.magic,
            template.resistance,
            template.wisdom,
            template.max_hp,
        ]
        .map(|v| v.max(0) as u32);
        let mut status = crate::namerena::status_from_attrs(attrs, 0.0, true);
        status.attack = template.attack;
        status.defense = template.defense;
        status.speed = template.speed;
        status.agility = template.agility;
        status.magic = template.magic;
        status.resistance = template.resistance;
        status.wisdom = template.wisdom;
        status.max_hp = template.max_hp;
        status.at_boost = f64::from_bits(template.at_boost_bits);
        status.attract = f64::from_bits(template.attract_bits);
        template.attr_sum = status.attr_sum;
        template.atk_sum = status.atk_sum;
        template.clone_build = Some(crate::runtime::entity::CloneBuildData::from_legacy(attrs, [0; 8], 0.0, &status));
    }
    /// 战神使用自己的行动与联动追击，模拟体则复用其实际复制到的技能表。
    pub fn magnetic_action(&mut self, actor: EntityIdx, updates: &mut RunUpdates) -> bool {
        if self
            .entities
            .get(actor)
            .unwrap()
            .runtime
            .rosmontic
            .as_ref()
            .is_some_and(|s| s.child_kind == 40)
        {
            self.magnetic_wargod_action(actor, updates);
            return true;
        }
        let e = self.entities.get(actor).unwrap();
        if !e.runtime.flags.contains(PlayerKindFlags::BOSS) {
            return false;
        }
        let name = e.template.name.clone();
        let order: &[usize] = match name.as_str() {
            "tigershark" => &[3, 4, 5, 2, 7, 6, 8],
            "dark" => &[3, 4, 1, 2, 5, 6],
            "hell" => &[7, 1, 3, 4, 8, 9, 0, 6],
            "ironbird" => &[4, 5, 3, 0, 1],
            _ => return false,
        };
        let cost = 8 + i32::from(self.rng.next_u8() & 15);
        if self.entities.get(actor).unwrap().runtime.magic_point >= cost {
            for &skill in order {
                let level = self.ros_state(actor).levels[skill];
                if level <= 0 || self.rng.r127() as i32 >= level || !self.magnetic_allowed(actor, skill) {
                    continue;
                }
                self.entities.get_mut(actor).unwrap().runtime.magic_point -= cost;
                self.magnetic_cast(actor, skill, updates);
                return true;
            }
        }
        self.magnetic_default(actor, updates);
        true
    }
    fn magnetic_allowed(&mut self, actor: EntityIdx, skill: usize) -> bool {
        let e = self.entities.get(actor).unwrap();
        let smart = e.runtime.rosmontic.as_ref().unwrap().smart;
        let s = e.runtime.rosmontic.as_ref().unwrap().magnetic.as_ref().unwrap();
        match (e.template.name.as_str(), skill) {
            ("tigershark", 2) | ("dark", 1) => {
                self.captured_skill_target(actor).is_some()
                    || self.world.flat_alive().iter().any(|id| {
                        let t = self.entities.get(*id).unwrap();
                        self.plain_effective_team(*id) == self.plain_effective_team(actor)
                            && t.template.max_hp - t.runtime.hp > if smart { 80 } else { 0 }
                    })
            }
            ("dark", 3) | ("ironbird", 3) => s.iron_turns == 0,
            ("dark", 4) => !smart || (e.runtime.hp >= 60 && (i32::from(s.haste_turns) + 1) * 60 <= e.runtime.hp),
            ("hell", 0) => !smart || e.runtime.hp >= 80,
            ("ironbird", 1) => s.simulate_turns == 0 && s.robots.is_empty(),
            ("ironbird", 4) => s.robots.iter().any(|id| {
                self.entities.get(*id).is_some_and(|e| {
                    e.template.max_hp < 500 || e.template.attack < 92 || e.template.speed < 252 || e.template.wisdom < 92
                })
            }),
            ("ironbird", 5) => s.robots.iter().any(|id| {
                self.entities.get(*id).is_some_and(|e| {
                    !e.runtime
                        .rosmontic
                        .as_ref()
                        .and_then(|s| s.magnetic.as_ref())
                        .is_some_and(|s| s.tiger_curse)
                        && e.template.max_hp - e.runtime.hp > if smart { 80 } else { 0 }
                })
            }),
            _ => true,
        }
    }
    pub fn magnetic_cast(&mut self, actor: EntityIdx, skill: usize, updates: &mut RunUpdates) {
        let name = self.entities.get(actor).unwrap().template.name.clone();
        match name.as_str() {
            "tigershark" => self.magnetic_tiger_cast(actor, skill, updates),
            "dark" => self.magnetic_dark_cast(actor, skill, updates),
            "hell" => self.magnetic_hell_cast(actor, skill, updates),
            "ironbird" => self.magnetic_ironbird_cast(actor, skill, updates),
            _ => {}
        }
    }
    /// 连击各段重新抽取威力，递减命中；首段较强的地狱分割共用同一链。
    pub fn magnetic_combo(
        &mut self,
        actor: EntityIdx,
        target: EntityIdx,
        count: u8,
        first: f64,
        next: f64,
        dodge: bool,
        updates: &mut RunUpdates,
    ) {
        let mut accuracy = 100 + self.entities.get(actor).unwrap().runtime.agility;
        for n in 0..count {
            if !self.entities.get(actor).unwrap().is_active() || self.entities.get(target).unwrap().runtime.hp <= 0 {
                break;
            }
            let t = &self.entities.get(target).unwrap().runtime;
            if dodge && self.roll_plain_dodge(target, accuracy, t.resistance + t.agility, false) {
                self.ros_message(actor, target, "[1]回避了连击", updates);
                break;
            }
            accuracy -= 10;
            let atp = self.ros_atp(actor, true) * if n == 0 { first } else { next };
            self.ros_hit(actor, target, true, atp, true, PlainAttackOnDamage::None, updates);
        }
    }
    pub fn magnetic_area(
        &mut self,
        actor: EntityIdx,
        count: usize,
        scale: f64,
        effect: PlainAttackOnDamage,
        updates: &mut RunUpdates,
    ) {
        let targets = self.ros_enemies(actor, count);
        let atp = self.ros_atp(actor, true) * 2.5 / (targets.len() as f64 + 0.5) * scale;
        for t in targets {
            self.ros_hit(actor, t, true, atp, false, effect, updates);
        }
    }
    pub fn magnetic_heal(&mut self, actor: EntityIdx, scale: f64, slot: usize, updates: &mut RunUpdates) {
        let target = self.captured_skill_target(actor).or_else(|| {
            self.world
                .flat_alive()
                .iter()
                .copied()
                .filter(|id| self.plain_effective_team(*id) == self.plain_effective_team(actor))
                .max_by_key(|id| {
                    let e = self.entities.get(*id).unwrap();
                    e.template.max_hp - e.runtime.hp
                })
        });
        if let Some(t) = target {
            self.ros_message(actor, t, "[0]使用[细胞重组]", updates);
            let heal = (self.ros_atp(actor, true) / 60.0 * scale).ceil() as i32;
            self.apply_plain_absorb_heal_into(actor, t, heal, updates);
            self.ros_cleanse(t);
            if self.ros_state(actor).levels[slot] > 8 {
                self.ros_state(actor).levels[slot] -= 1;
            }
        }
    }
    pub fn magnetic_tiger_cast(&mut self, actor: EntityIdx, skill: usize, updates: &mut RunUpdates) {
        if skill == 2 {
            self.magnetic_heal(actor, 1.0, 2, updates);
            return;
        }
        let upgraded = self.magnetic_state(actor).upgraded;
        let text = match skill {
            3 if upgraded => "[0]使用[冰雪爆破拳]",
            3 => "[0]使用[海虎冰封拳]",
            4 if upgraded => "[0]使用[电动子弹]",
            4 => "[0]使用[极速子弹拳]",
            5 => "[0]使用[暴风杀拳]",
            6 if upgraded => "[0]使用[雷霆天刀]",
            6 => "[0]使用[磁场天刀]",
            7 => "[0]使用[极火爆破腿]",
            _ => "[0]使用[海虎爆破拳]",
        };
        self.rosmontic_message(actor, text, updates);
        match skill {
            3 => self.magnetic_area(actor, 6, if upgraded { 1.5 } else { 1.0 }, PlainAttackOnDamage::Ice, updates),
            4 => {
                if let Some(t) = self.ros_enemies(actor, 1).first().copied() {
                    let n = if upgraded { 8 } else { 4 + (self.rng.next_u8() & 3) };
                    self.magnetic_combo(actor, t, n, 0.45, 0.45, true, updates);
                }
            }
            5 => self.magnetic_area(actor, 11, 1.25, PlainAttackOnDamage::None, updates),
            6 if upgraded => {
                for t in self.ros_enemies(actor, 3) {
                    self.magnetic_combo(actor, t, 3, 0.45, 0.45, true, updates);
                }
            }
            6 => self.magnetic_area(actor, 3, 1.5, PlainAttackOnDamage::None, updates),
            7 => self.magnetic_area(actor, 4, 3.75, PlainAttackOnDamage::None, updates),
            8 => {
                if let Some(t) = self.ros_enemies(actor, 1).first().copied() {
                    let atp = self.ros_atp(actor, false) * if upgraded { 5.0 } else { 3.0 };
                    self.ros_hit(actor, t, false, atp, false, PlainAttackOnDamage::None, updates);
                }
            }
            _ => {}
        }
    }
    pub fn magnetic_dark_cast(&mut self, actor: EntityIdx, skill: usize, updates: &mut RunUpdates) {
        match skill {
            1 => self.magnetic_heal(actor, 1.5, 1, updates),
            2 => {
                if let Some(t) = self.ros_enemies(actor, 1).first().copied() {
                    let high = self.magnetic_state(actor).phase == 3;
                    self.ros_message(
                        actor,
                        t,
                        if high {
                            "[0]使用[无我轮回锁]"
                        } else {
                            "[0]使用[九天轮回锁]"
                        },
                        updates,
                    );
                    if self.ros_immune(t, "disperse") {
                        return;
                    }
                    self.entities.get_mut(t).unwrap().runtime.shield = 0;
                    self.magnetic_break_iron(t, updates);
                    let atp = self.ros_atp(actor, true)
                        * if self.entities.get(t).unwrap().runtime.is_combat_minion() {
                            2.0
                        } else {
                            1.0
                        };
                    if self.ros_hit(actor, t, true, atp, false, PlainAttackOnDamage::None, updates) > 0 {
                        let mp = self.entities.get(t).unwrap().runtime.magic_point;
                        self.apply_disperse_hit_into(actor, t, updates);
                        // 轮回锁固定额外扣 64 MP，不沿用原版净化的分段扣魔。
                        self.entities.get_mut(t).unwrap().runtime.magic_point = mp - 64;
                    }
                }
            }
            3 => {
                self.rosmontic_message(actor, "[0]发动[修罗不死身]", updates);
                let threshold = 240 + self.entities.get(actor).unwrap().runtime.magic * 4;
                let s = self.magnetic_state(actor);
                s.iron_turns = 5;
                s.iron_threshold = threshold;
                self.ros_advance(actor, -256);
                self.entities.get_mut(actor).unwrap().refresh_runtime_stats_from_template();
            }
            4 => {
                self.rosmontic_message(actor, "[0]使用[修罗无踪道]", updates);
                let s = self.magnetic_state(actor);
                s.haste_turns += 5;
                s.haste_factor = if s.haste_factor == 0 { 3 } else { s.haste_factor + 2 };
                self.entities.get_mut(actor).unwrap().refresh_runtime_stats_from_template();
            }
            5 => {
                self.rosmontic_message(actor, "[0]使用[地狱轮回剑]", updates);
                if let Some(t) = self.ros_enemies(actor, 1).first().copied() {
                    let n = 3 + (self.rng.next_u8() & 3);
                    self.magnetic_combo(actor, t, n, 0.4, 0.4, true, updates);
                }
            }
            6 => {
                self.rosmontic_message(actor, "[0]使用[修罗千手破]", updates);
                self.magnetic_area(actor, 6, 1.0, PlainAttackOnDamage::None, updates);
            }
            _ => {}
        }
    }
    /// 普攻先保留同一次威力，黑暗的震禅轮回及地狱／战神互相追击随后结算。
    pub fn magnetic_default(&mut self, actor: EntityIdx, updates: &mut RunUpdates) {
        let Some(t) = self.select_plain_default_attack_target(actor, true) else {
            return;
        };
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
        if self.is_rosmontic_boss(actor, "dark") && self.rng.r127() < 30 && self.entities.get(t).unwrap().runtime.hp > 0 {
            self.ros_message(actor, t, "[0]发动[震禅轮回]", updates);
            self.ros_hit(actor, t, true, atp * 1.5, false, PlainAttackOnDamage::None, updates);
        }
        if self.is_rosmontic_boss(actor, "hell") {
            self.magnetic_wargod_assist(actor, t, updates);
        }
    }
}
