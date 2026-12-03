//! 亚飞Ⅲ模拟实际角色的技能表，修复和改造始终作用于其自己的模拟名单。
use crate::runtime::combat::{CombatRuntime, DamageSharePolicy, EntityIdx, QueuedEffect, RunUpdates};
use crate::runtime::entity::RosmonticRuntime;
#[tswn_skill_capture::capture_skills(magnetic_ironbird)]
impl CombatRuntime {
    pub fn magnetic_ironbird_cast(&mut self, actor: EntityIdx, skill: usize, updates: &mut RunUpdates) {
        match skill {
            0 => {
                self.rosmontic_message(actor, "[0]使用[镭射炮]", updates);
                for t in self.ros_enemies(actor, 6) {
                    self.magnetic_combo(actor, t, 2, 0.32, 0.32, true, updates);
                }
            }
            1 => {
                self.rosmontic_message(actor, "[0]正在执行[模拟程式]", updates);
                self.magnetic_state(actor).simulate_turns = 3;
                self.ros_state(actor).levels[1] = 0;
            }
            3 => {
                self.rosmontic_message(actor, "[0]使用[力场护盾]", updates);
                let threshold = 10000 + self.entities.get(actor).unwrap().runtime.magic * 4;
                let s = self.magnetic_state(actor);
                s.shield_pool += 100;
                s.iron_turns = 3;
                s.iron_threshold = threshold;
                self.entities.get_mut(actor).unwrap().refresh_runtime_stats_from_template();
            }
            4 => self.magnetic_upgrade_robots(actor, updates),
            5 => self.magnetic_repair_robots(actor, updates),
            _ => {}
        }
    }
    /// 按初始八围总量选择至多四个模板，包含阵亡者；复制 Boss 时重新初始化阶段。
    pub fn magnetic_simulate(&mut self, actor: EntityIdx, updates: &mut RunUpdates) {
        if !self.magnetic_state(actor).robots.is_empty() {
            return;
        }
        let owner = self.entities.get(actor).unwrap();
        let own_identity = owner.template.id_key_name.clone();
        let mut choices: Vec<_> = self
            .entities
            .iter()
            .filter(|(_, e)| {
                // 餐厅厨师是隐藏的结算载体，不属于可被模拟的参战角色。
                e.template.id_key_name != own_identity && e.template.id_key_name != "restaurant-chef"
            })
            .map(|(id, e)| {
                (
                    id,
                    e.template.attr_sum.saturating_mul(3).saturating_add(e.template.max_hp.max(0) as u32),
                )
            })
            .collect();
        choices.sort_by_key(|(id, score)| (std::cmp::Reverse(*score), id.0));
        choices.truncate(4);
        self.rosmontic_message(actor, "[0]模拟成功", updates);
        for (source, _) in choices {
            self.magnetic_copy_robot(actor, source, updates);
        }
        self.ros_state(actor).levels[1] = 0;
        self.ros_state(actor).levels[4] = 40;
        self.ros_state(actor).levels[5] = 70;
    }
    fn magnetic_copy_robot(&mut self, actor: EntityIdx, source: EntityIdx, updates: &mut RunUpdates) {
        let original = self.entities.get(source).unwrap().clone();
        let owner = self.entities.get(actor).unwrap();
        let values = [
            owner.template.attack - 19,
            owner.template.defense - 19,
            owner.template.speed - 179,
            owner.template.agility - 19,
            owner.template.magic - 19,
            owner.template.resistance - 19,
            owner.template.wisdom - 19,
        ];
        let base = self.preview_plain_minion_blueprint(actor, crate::namerena::MinionKind::Shadow).unwrap();
        let minion_flags = self.registry.player_kind(base.kind).unwrap().flags;
        let mut template = original.template.clone();
        template.id = base.id;
        template.reserved_player_ids_before_spawn = base.reserved_player_ids_before_spawn;
        template.team = owner.runtime.team;
        template.id_key_name = format!("{}?robot{}@!", owner.template.name, self.entities.len());
        template.display_name = format!("{}（模拟）", original.template.display_name);
        template.clan_name = owner.template.clan_name.clone();
        // 下层召唤仍需构造八围，下面按模拟体的实际属性重新生成。
        template.clone_build = None;
        template.rinick = None;
        template.permanent_charge = false;
        template.move_state.speed_points = 0;
        template.at_boost_bits = owner.template.at_boost_bits;
        template.at_boost_millionths = owner.template.at_boost_millionths;
        template.max_hp = 330;
        template.attack = values[0];
        template.defense = values[1];
        template.speed = values[2] + 160;
        template.agility = values[3];
        template.magic = values[4];
        template.resistance = values[5];
        template.wisdom = values[6];
        template.magic_point = values[6] / 2;
        // 汇总值与下层召唤蓝图按新的八围统一重建。
        Self::magnetic_sync_template(&mut template);
        let id = self.entities.next_spawn_idx(&template);
        self.effects.push(QueuedEffect::SpawnWithMessage {
            caster: actor,
            template: Box::new(template),
            message: "[0]: [1]已被完全模拟".into(),
        });
        self.drain_effects_into(updates);
        let e = self.entities.get_mut(id).unwrap();
        e.runtime.flags |= minion_flags;
        e.runtime.policies.damage_share = DamageSharePolicy::None;
        // 原版名字复制完整熟练度；Boss 使用该 Boss 初始技能，而非当前受伤阶段。
        if e.runtime.rosmontic.is_none() {
            e.runtime.rosmontic = Some(Box::new(RosmonticRuntime::default()));
        }
        self.magnetic_state(id).robot_owner = Some(actor);
        self.magnetic_state(actor).robots.push(id);
    }
    fn magnetic_upgrade_robots(&mut self, actor: EntityIdx, updates: &mut RunUpdates) {
        let strong = self.rng.next_u8() < 20;
        self.rosmontic_message(
            actor,
            if strong {
                "[0]使用[超级改造]"
            } else {
                "[0]使用[改造]"
            },
            updates,
        );
        let robots = self.magnetic_state(actor).robots.clone();
        let delta = if strong { 20 } else { 10 };
        for id in robots {
            let e = self.entities.get_mut(id).unwrap();
            for value in [
                &mut e.template.attack,
                &mut e.template.defense,
                &mut e.template.agility,
                &mut e.template.magic,
                &mut e.template.resistance,
                &mut e.template.wisdom,
            ] {
                *value = (*value + delta).min(92);
            }
            e.template.speed = (e.template.speed + delta).min(252);
            e.template.max_hp = (e.template.max_hp + if strong { 50 } else { 30 }).min(500);
            // 改造只提高上限，不附赠当前体力。
            Self::magnetic_sync_template(&mut e.template);
            e.refresh_runtime_stats_from_template();
            self.ros_message(actor, id, "[1]全属性提升", updates);
        }
    }
    fn magnetic_repair_robots(&mut self, actor: EntityIdx, updates: &mut RunUpdates) {
        self.rosmontic_message(actor, "[0]使用[修复]", updates);
        let robots = self.magnetic_state(actor).robots.clone();
        for id in robots {
            if self.magnetic_cursed(id) {
                continue;
            }
            let alive = self.entities.get(id).unwrap().runtime.hp > 0;
            let atp = self.ros_atp(actor, true);
            if alive {
                let heal = (atp / 60.0 * 1.2).ceil() as i32;
                self.apply_plain_absorb_heal_into(actor, id, heal, updates);
                self.ros_cleanse(id);
            } else {
                let e = self.entities.get_mut(id).unwrap();
                e.runtime.hp = ((atp / 75.0).ceil() as i32 + 70).min(e.template.max_hp);
                e.runtime.alive = true;
                let team = e.runtime.team;
                self.world.revive_round_actor(id);
                self.world.revive_alive(id, team);
                self.ros_message(actor, id, "[1]被[重新启动]", updates);
            }
        }
    }
}
