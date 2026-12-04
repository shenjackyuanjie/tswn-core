use super::*;
use crate::runtime::update::PendingTrap;

impl CombatRuntime {
    #[cfg(feature = "new_skills")]
    pub fn arm_trap_into(&mut self, actor: EntityIdx, updates: &mut RunUpdates) {
        let owner = &mut self.entities.get_mut(actor).unwrap().runtime;
        if owner.trap_durability > 0 {
            return;
        }
        let atp = owner.get_at(true, &mut self.rng);
        let multiplier = if owner.charge.active { 3 } else { 1 };
        owner.trap_durability = Self::plain_heal_amount_from_atp(atp).saturating_mul(multiplier);
        updates.add_with(|| RuntimeFrame::replay_update(actor.0 as usize, actor.0 as usize, "[0]布下陷阱", 1));
    }

    /// 扣血前记录陷阱资格，同一击稍后附加的冰冻不会阻止这次触发。
    pub fn trap_hit_amount(caster: EntityIdx, target: EntityIdx, victim: &EntityRecord, amount: i32) -> i32 {
        if !cfg!(feature = "new_skills")
            || victim.runtime.trap_durability <= 0
            || amount <= 0
            || caster == target
            || !victim.is_active()
        {
            return 0;
        }
        amount
    }

    pub fn settle_trap_after_hit_into(
        &mut self,
        caster: EntityIdx,
        target: EntityIdx,
        amount: i32,
        lethal: bool,
        updates: &mut RunUpdates,
    ) {
        if amount == 0 {
            return;
        }
        if lethal {
            updates.lethal_traps.push(PendingTrap {
                owner: target,
                source: caster,
                amount,
                wait_for_death: target,
            });
        } else if self.entities.get(target).is_some_and(|entity| entity.runtime.trap_durability > 0) {
            self.trigger_trap_into(target, caster, amount, updates);
        }
    }

    pub fn resolve_lethal_trap_into(&mut self, target: EntityIdx, updates: &mut RunUpdates) {
        while let Some(index) = updates.lethal_traps.iter().position(|entry| entry.wait_for_death == target) {
            let hit = updates.lethal_traps.remove(index);
            self.trigger_trap_into(hit.owner, hit.source, hit.amount, updates);
        }
    }

    fn trigger_trap_into(&mut self, owner: EntityIdx, source: EntityIdx, amount: i32, updates: &mut RunUpdates) {
        if self.entities.get(source).is_some_and(|entity| entity.runtime.active()) && !self.plain_battle_has_ended() {
            self.drain_trap_damage_into(owner, source, f64::from(amount), PlainAttackOnDamage::Trap, updates);
        }
    }

    /// 陷阱跳过回避判定，按防御和减伤结果结算伤害。
    pub fn drain_trap_damage_into(
        &mut self,
        caster: EntityIdx,
        target: EntityIdx,
        amount: f64,
        on_damage: PlainAttackOnDamage,
        updates: &mut RunUpdates,
    ) -> i32 {
        if !self.entities.get(target).is_some_and(|entity| entity.runtime.active()) {
            return 0;
        }
        let batch = self.control.begin_damage_batch(caster.0 as PlrId, target.0 as PlrId);
        let mut incoming = RuntimeDefendValue::Atp {
            value: amount,
            caster,
            target,
            is_magic: true,
            kind: DamageKind::Default,
        };
        self.drain_pre_defend_hooks_with_on_damage_into(target, updates, &mut incoming, on_damage);
        let amount = incoming.atp().unwrap().ceil() as i32;
        let damage = if amount > 0 {
            self.settle_trap_damage_into(caster, target, amount, on_damage, updates)
        } else {
            0
        };
        self.control.finish_damage_batch(batch);
        damage
    }

    pub fn settle_trap_damage_into(
        &mut self,
        caster: EntityIdx,
        target: EntityIdx,
        amount: i32,
        on_damage: PlainAttackOnDamage,
        updates: &mut RunUpdates,
    ) -> i32 {
        let mut damage = RuntimeDefendValue::Damage {
            value: amount,
            caster,
            target,
            kind: DamageKind::Default,
        };
        self.drain_post_defend_hooks_into(target, updates, &mut damage);
        let amount = damage.damage().expect("runtime trap post-defend hooks must leave a damage value");
        self.apply_wheel_post_defend_spsum(target, amount);
        if self.apply_plain_attack_damage_with_covid_and_on_damage_into(caster, target, amount, None, on_damage, updates) {
            self.drain_plain_lethal_damage_into(caster, target, updates);
        }
        amount
    }
}

#[cfg(all(test, feature = "new_skills"))]
mod tests {
    use super::*;

    const SOURCE: EntityIdx = EntityIdx(0);
    const OWNER: EntityIdx = EntityIdx(1);
    const TRAP_DAMAGE: &str = "[0]的陷阱生效，[1]受到[2]点伤害";

    fn from_raw(raw: &str) -> RuntimeRunner {
        RuntimeRunner::from_custom_mixed_namerena_raw(raw.to_owned(), default_custom_runtime_import_config().unwrap()).unwrap()
    }

    fn duel() -> RuntimeRunner {
        from_raw(concat!(
            "source@red+ol:{\"attrs\":[86,86,86,86,86,86,86,300],\"skills\":{}}\n\n",
            "owner@blue+ol:{\"attrs\":[86,86,86,86,86,86,86,300],\"skills\":{\"skltrap\":128}}"
        ))
    }

    fn act(runner: &mut RuntimeRunner, actor: EntityIdx) -> RunUpdates {
        let runtime = runner.runtime_mut();
        for idx in (0..runtime.entities.len()).map(|index| EntityIdx(index as u32)) {
            if let Some(entity) = runtime.entities.get_mut(idx) {
                entity.runtime.move_state.speed_points = if idx == actor {
                    MOVE_POINT_THRESHOLD + 1
                } else {
                    -100 * MOVE_POINT_THRESHOLD
                };
            }
        }
        let outcome = runner.run_round();
        assert_eq!(outcome.action.unwrap().actor, actor);
        outcome.frame.unwrap().updates
    }

    fn hit(runtime: &mut CombatRuntime, amount: i32, updates: &mut RunUpdates) {
        if runtime.apply_plain_legacy_damage_into(SOURCE, OWNER, amount, updates) {
            runtime.drain_plain_lethal_damage_into(SOURCE, OWNER, updates);
        }
    }

    #[test]
    fn diy_trap_is_selected_and_does_not_expire_over_actions() {
        let mut runner = from_raw(concat!(
            "source@red+ol:{\"attrs\":[86,86,86,86,86,86,86,900],\"skills\":{}}\n\n",
            "owner@blue+diy[86,86,86,86,86,86,86,900]{\"skltrap\":128}"
        ));
        runner.runtime_mut().entities.get_mut(OWNER).unwrap().runtime.magic_point = 100;
        let messages = act(&mut runner, OWNER);
        assert!(messages.updates.iter().any(|update| update.message == "[0]布下陷阱"));
        let durability = runner.runtime().entities.get(OWNER).unwrap().runtime.trap_durability;
        assert!(durability > 0);
        for _ in 0..4 {
            let messages = act(&mut runner, OWNER);
            assert!(messages.updates.iter().all(|update| update.message != "[0]布下陷阱"));
            assert_eq!(
                runner.runtime().entities.get(OWNER).unwrap().runtime.trap_durability,
                durability
            );
        }
    }

    #[test]
    fn trap_samples_heal_power_once_and_charge_triples_durability() {
        for (charged, multiplier) in [(false, 1), (true, 3)] {
            let mut runner = duel();
            let runtime = runner.runtime_mut();
            let owner = &mut runtime.entities.get_mut(OWNER).unwrap().runtime;
            owner.charge.active = charged;
            let mut rng = runtime.rng.clone();
            let heal = ((owner.get_at(true, &mut rng) / 60.0).ceil() as i32).max(1);
            runtime.arm_trap_into(OWNER, &mut RunUpdates::new());
            assert_eq!(runtime.entities.get(OWNER).unwrap().runtime.trap_durability, heal * multiplier);
            assert_eq!((runtime.rng.i, runtime.rng.j), (rng.i, rng.j));
        }
    }

    #[test]
    fn trap_spends_durability_and_its_last_hit_does_full_damage() {
        let mut runner = duel();
        let runtime = runner.runtime_mut();
        let mut updates = RunUpdates::new();
        runtime.entities.get_mut(SOURCE).unwrap().runtime.trap_durability = 100;
        runtime.entities.get_mut(OWNER).unwrap().runtime.trap_durability = 30;
        runtime.entities.get_mut(SOURCE).unwrap().runtime.agility = 10_000;
        let before = (runtime.rng.i, runtime.rng.j);
        hit(runtime, 0, &mut updates);
        assert_eq!(runtime.entities.get(OWNER).unwrap().runtime.trap_durability, 30);
        hit(runtime, 18, &mut updates);
        assert_eq!(runtime.entities.get(OWNER).unwrap().runtime.trap_durability, 12);
        hit(runtime, 32, &mut updates);
        hit(runtime, 15, &mut updates);
        assert_eq!(runtime.entities.get(SOURCE).unwrap().runtime.hp, 250);
        assert_eq!(runtime.entities.get(OWNER).unwrap().runtime.hp, 235);
        assert_eq!(runtime.entities.get(OWNER).unwrap().runtime.trap_durability, 0);
        let damage = updates
            .updates
            .iter()
            .filter_map(|update| (update.message == TRAP_DAMAGE).then_some(update.param.unwrap_or_default()));
        assert_eq!(damage.collect::<Vec<_>>(), [18, 32]);
        assert_eq!((runtime.rng.i, runtime.rng.j), before);
        runtime.arm_trap_into(OWNER, &mut updates);
        assert!(runtime.entities.get(OWNER).unwrap().runtime.trap_durability > 0);
    }

    #[test]
    fn trap_spends_only_the_damage_left_after_defend_iron_or_shield() {
        for (defend_level, iron, shield, expected_damage) in [(256, false, 0, 20), (0, true, 0, 1), (0, false, 100, 0)] {
            let mut runner = from_raw(&format!(
                "source@red+ol:{{\"attrs\":[86,86,86,86,86,86,86,300],\"skills\":{{\"skldefend\":{defend_level}}}}}\n\n\
                 owner@blue+ol:{{\"attrs\":[86,86,86,86,86,86,86,300],\"skills\":{{}}}}"
            ));
            let runtime = runner.runtime_mut();
            let mut updates = RunUpdates::new();
            let source = &mut runtime.entities.get_mut(SOURCE).unwrap().runtime;
            source.magic_point = 100;
            source.shield = shield;
            if iron {
                runtime.drain_plain_iron_skill_into(SOURCE, &mut updates);
            }
            runtime.entities.get_mut(OWNER).unwrap().runtime.trap_durability = 100;
            hit(runtime, 40, &mut updates);
            let source = &runtime.entities.get(SOURCE).unwrap().runtime;
            assert_eq!(source.hp, 300 - expected_damage);
            assert_eq!(
                runtime.entities.get(OWNER).unwrap().runtime.trap_durability,
                100 - expected_damage
            );
            assert_eq!(source.shield, if shield > 0 { 60 } else { 0 });
            assert_eq!(
                updates.updates.iter().any(|update| update.message == "[0][防御]"),
                defend_level > 0
            );
            assert!(
                updates
                    .updates
                    .iter()
                    .any(|update| { update.message == TRAP_DAMAGE && update.param == Some(expected_damage as u32) })
            );
        }
    }

    #[test]
    fn trap_cannot_be_evaded_by_boss_first_attack_evasion() {
        let mut runner = from_raw("ribbit@!\n\nowner");
        let runtime = runner.runtime_mut();
        let boss = runtime.entities.iter().find(|(_, entity)| entity.template.name == "ribbit1").unwrap().0;
        let owner = runtime.entities.iter().find(|(_, entity)| entity.template.name == "owner").unwrap().0;
        let hp = runtime.entities.get(boss).unwrap().runtime.hp;
        let mut updates = RunUpdates::new();
        runtime.drain_trap_damage_into(owner, boss, 40.0, PlainAttackOnDamage::Trap, &mut updates);
        assert_eq!(runtime.entities.get(boss).unwrap().runtime.hp, hp - 40);
        assert!(!runtime.ros_state(boss).resolve_used);
        assert!(updates.updates.iter().all(|update| update.message != "[0]回避首次攻击"));
    }

    #[test]
    fn user_roster_trap_can_be_absorbed_by_a_shield() {
        let mut runner = from_raw(concat!(
            "魔霄剑剑主.蚍輯傏@四象霄\n\n",
            "席尔娜 nkkP4td@无惨+ol:{\"attrs\":[97,90,98,90,85,92,95,365],",
            "\"skills\":{\"skltrap\":100,\"skldisperse\":8,\"sklhide\":26,\"sklslow\":8,",
            "\"sklcounter\":\"22+22\",\"sklcritical\":\"2*28\"},\"name_factor_enabled\":true}"
        ));
        let mut checked = false;
        for _ in 0..15 {
            let runtime = runner.runtime_mut();
            if runtime.entities.get(OWNER).unwrap().runtime.trap_durability > 0 {
                runtime.entities.get_mut(SOURCE).unwrap().runtime.shield = 1_000;
            }
            let outcome = runner.run_round();
            let Some(frame) = outcome.frame else { continue };
            let Some(trap) = frame.updates.updates.iter().find(|update| update.message == TRAP_DAMAGE) else {
                continue;
            };
            let attack = frame
                .updates
                .updates
                .iter()
                .find(|update| {
                    update.caster == SOURCE.0 as PlrId
                        && update.target == OWNER.0 as PlrId
                        && update.message.starts_with("[1]受到[2]点伤害")
                })
                .unwrap();
            assert!(attack.score > 0);
            assert_eq!(trap.param, Some(0));
            checked = true;
            break;
        }
        assert!(checked, "对局应触发陷阱");
    }

    #[test]
    fn lethal_trap_checks_for_a_winner_before_attacking() {
        for (raw, expected_recoil) in [
            ("source@red\n\nowner@blue", 0),
            ("source@red\n\nowner@blue\nally@blue", 40),
            ("source@red\n\nowner@blue\n\nthird@green", 40),
        ] {
            let mut runner = from_raw(raw);
            let runtime = runner.runtime_mut();
            runtime.entities.get_mut(SOURCE).unwrap().runtime.hp = 300;
            runtime.entities.get_mut(OWNER).unwrap().runtime.hp = 12;
            runtime.entities.get_mut(OWNER).unwrap().runtime.trap_durability = 90;
            let mut updates = RunUpdates::new();
            hit(runtime, 40, &mut updates);
            let owner = runtime.entities.get(OWNER).unwrap();
            assert!(!owner.runtime.alive);
            assert_eq!(owner.runtime.trap_durability, 90 - expected_recoil);
            assert_eq!(runtime.entities.get(SOURCE).unwrap().runtime.hp, 300 - expected_recoil);
            assert_eq!(
                updates.updates.iter().any(|update| update.message == TRAP_DAMAGE),
                expected_recoil > 0
            );
            assert!(updates.lethal_traps.is_empty());
        }
    }

    #[test]
    fn revived_owner_can_keep_using_the_same_trap() {
        const MEDIC: EntityIdx = EntityIdx(2);
        for queued in [false, true] {
            let mut runner = from_raw(concat!(
                "source@red+ol:{\"attrs\":[86,86,86,86,86,86,86,300],\"skills\":{}}\n\n",
                "owner@blue+ol:{\"attrs\":[86,86,86,86,86,86,86,300],\"skills\":{\"skltrap\":128}}\n",
                "medic@blue+ol:{\"skills\":{\"sklrevive\":128}}"
            ));
            let runtime = runner.runtime_mut();
            let owner = &mut runtime.entities.get_mut(OWNER).unwrap().runtime;
            owner.hp = 10;
            owner.trap_durability = 80;
            let mut updates = RunUpdates::new();
            if queued {
                runtime.effects.push(QueuedEffect::Damage {
                    caster: SOURCE,
                    target: OWNER,
                    amount: 20,
                });
                runtime.drain_effects_into(&mut updates);
            } else {
                hit(runtime, 20, &mut updates);
            }
            let owner = &runtime.entities.get(OWNER).unwrap().runtime;
            assert!(!owner.alive);
            assert_eq!(owner.trap_durability, 60);
            assert_eq!(runtime.entities.get(SOURCE).unwrap().runtime.hp, 280);

            runtime.drain_plain_revive_skill_into(MEDIC, BuiltinActiveSkill::Revive.legacy_key(), OWNER, &mut updates);
            let owner = &runtime.entities.get(OWNER).unwrap().runtime;
            assert!(owner.active());
            assert_eq!(owner.trap_durability, 60);
            hit(runtime, 12, &mut updates);
            assert_eq!(runtime.entities.get(OWNER).unwrap().runtime.trap_durability, 48);
            assert_eq!(runtime.entities.get(SOURCE).unwrap().runtime.hp, 268);
        }
    }

    #[test]
    fn an_evaded_original_attack_does_not_trigger_the_trap() {
        let mut runner = duel();
        let runtime = runner.runtime_mut();
        runtime.arm_trap_into(OWNER, &mut RunUpdates::new());
        let source = &runtime.entities.get(SOURCE).unwrap().runtime;
        let owner = &runtime.entities.get(OWNER).unwrap().runtime;
        let accuracy = source.attack + source.agility;
        let dodge = owner.defense + owner.agility;
        while !PlayerRuntime::dodge(accuracy, dodge, &mut runtime.rng.clone()) {
            runtime.rng.next_u8();
        }
        let mut updates = RunUpdates::new();
        let damage = runtime.drain_plain_attack_with_atp_into(SOURCE, OWNER, false, 5000.0, &mut updates);
        assert_eq!(damage, 0);
        assert_eq!(runtime.entities.get(SOURCE).unwrap().runtime.hp, 300);
        assert_eq!(runtime.entities.get(OWNER).unwrap().runtime.hp, 300);
        assert!(updates.updates.iter().any(|update| update.message == "[0][回避]了攻击"));
        assert!(updates.updates.iter().all(|update| update.message != TRAP_DAMAGE));
    }

    #[test]
    fn reflected_trap_damage_does_not_retrigger_either_trap() {
        let mut runner = from_raw(concat!(
            "source@red+ol:{\"attrs\":[86,86,86,86,100,86,86,300],\"skills\":{\"sklreflect\":256}}\n\n",
            "owner@blue+ol:{\"attrs\":[86,86,86,86,86,86,86,300],\"skills\":{}}"
        ));
        let runtime = runner.runtime_mut();
        runtime.entities.get_mut(SOURCE).unwrap().runtime.magic_point = 100;
        runtime.entities.get_mut(SOURCE).unwrap().runtime.trap_durability = 125;
        runtime.entities.get_mut(OWNER).unwrap().runtime.trap_durability = 50;
        while {
            let mut probe = runtime.rng.clone();
            probe.r255();
            !probe.c50()
        } {
            runtime.rng.next_u8();
        }
        let mut updates = RunUpdates::new();
        hit(runtime, 40, &mut updates);
        assert_eq!(runtime.entities.get(SOURCE).unwrap().runtime.hp, 300);
        assert_eq!(runtime.entities.get(OWNER).unwrap().runtime.hp, 220);
        assert_eq!(runtime.entities.get(SOURCE).unwrap().runtime.trap_durability, 125);
        assert_eq!(runtime.entities.get(OWNER).unwrap().runtime.trap_durability, 10);
        assert!(updates.updates.iter().any(|update| update.message == "[0]使用[伤害反弹]"));
        assert!(updates.updates.iter().all(|update| update.message != TRAP_DAMAGE));
    }

    #[test]
    fn reflected_trap_can_be_absorbed_by_the_owners_shield() {
        let mut runner = from_raw(concat!(
            "source@red+ol:{\"attrs\":[86,86,86,86,100,86,86,300],\"skills\":{\"sklreflect\":256}}\n\n",
            "owner@blue+ol:{\"attrs\":[86,86,86,86,86,86,86,300],\"skills\":{}}"
        ));
        let runtime = runner.runtime_mut();
        runtime.entities.get_mut(SOURCE).unwrap().runtime.magic_point = 100;
        runtime.entities.get_mut(OWNER).unwrap().runtime.shield = 100;
        runtime.entities.get_mut(OWNER).unwrap().runtime.trap_durability = 50;
        while {
            let mut probe = runtime.rng.clone();
            probe.r255();
            !probe.c50()
        } {
            runtime.rng.next_u8();
        }
        let mut updates = RunUpdates::new();
        runtime.drain_trap_damage_into(OWNER, SOURCE, 40.0, PlainAttackOnDamage::Trap, &mut updates);
        let owner = runtime.entities.get(OWNER).unwrap();
        assert_eq!(owner.runtime.hp, 300);
        assert_eq!(owner.runtime.shield, 60);
        assert_eq!(owner.runtime.trap_durability, 50);
        assert_eq!(runtime.entities.get(SOURCE).unwrap().runtime.hp, 300);
        assert!(updates.updates.iter().any(|update| update.message == "[0]使用[伤害反弹]"));
        assert!(updates.updates.iter().all(|update| update.message != TRAP_DAMAGE));
    }

    #[test]
    fn guard_can_defend_against_trap_and_return_the_reduced_damage() {
        let mut runner = from_raw(concat!(
            "source@red+ol:{\"attrs\":[86,86,86,86,86,86,86,300],\"skills\":{}}\n",
            "guard@red+ol:{\"attrs\":[86,86,86,86,86,86,86,300],\"skills\":{\"sklprotect\":128,\"skldefend\":256}}\n\n",
            "owner@blue+ol:{\"attrs\":[86,86,86,86,86,86,86,300],\"skills\":{}}"
        ));
        let runtime = runner.runtime_mut();
        let guard = EntityIdx(1);
        let owner = EntityIdx(2);
        let source = &mut runtime.entities.get_mut(SOURCE).unwrap().runtime;
        source.protect_from.push(ProtectLinkRuntime {
            owner: guard,
            level: 128,
        });
        source.protect_pre_defend_skill_count = Some(0);
        let guarded = &mut runtime.entities.get_mut(guard).unwrap().runtime;
        guarded.magic_point = 100;
        let mut updates = RunUpdates::new();
        runtime.entities.get_mut(guard).unwrap().runtime.trap_durability = 100;
        runtime.entities.get_mut(owner).unwrap().runtime.trap_durability = 50;
        runtime.drain_trap_damage_into(owner, SOURCE, 40.0, PlainAttackOnDamage::Trap, &mut updates);
        let guarded = runtime.entities.get(guard).unwrap();
        assert_eq!(guarded.runtime.hp, 290);
        assert_eq!(guarded.runtime.trap_durability, 90);
        assert_eq!(runtime.entities.get(SOURCE).unwrap().runtime.hp, 300);
        assert_eq!(runtime.entities.get(owner).unwrap().runtime.hp, 290);
        assert_eq!(runtime.entities.get(owner).unwrap().runtime.trap_durability, 40);
        assert!(
            updates
                .updates
                .iter()
                .any(|update| update.message == TRAP_DAMAGE && update.caster == guard.0 as usize)
        );
    }

    #[test]
    fn freezing_dispel_and_hp_loss_follow_the_trap_rules() {
        let mut runner = duel();
        let runtime = runner.runtime_mut();
        let mut updates = RunUpdates::new();
        runtime.arm_trap_into(OWNER, &mut updates);
        let durability = runtime.entities.get(OWNER).unwrap().runtime.trap_durability;
        runtime.apply_disperse_hit_into(SOURCE, OWNER, &mut updates);
        assert_eq!(runtime.entities.get(OWNER).unwrap().runtime.trap_durability, durability);
        runtime
            .entities
            .get_mut(OWNER)
            .unwrap()
            .states
            .add_entry(StateEntry::ice(PLAIN_ICE_STATE_KEY, 2));
        hit(runtime, 18, &mut updates);
        assert_eq!(runtime.entities.get(SOURCE).unwrap().runtime.hp, 300);
        runtime.entities.get_mut(OWNER).unwrap().states.clear_legacy_key(PLAIN_ICE_STATE_KEY);
        runtime.entities.get_mut(SOURCE).unwrap().runtime.charge.active = true;
        runtime.drain_plain_half_skill_into(SOURCE, OWNER, &mut updates);
        assert!(runtime.entities.get(OWNER).unwrap().runtime.hp < 282);
        assert_eq!(runtime.entities.get(SOURCE).unwrap().runtime.hp, 300);
    }

    #[test]
    fn damage_shared_to_a_summon_owner_triggers_the_owners_trap() {
        let mut runner = from_raw("source@red\n\nowner@blue\nsummon@blue");
        let runtime = runner.runtime_mut();
        let summoned = EntityIdx(2);
        runtime.entities.get_mut(summoned).unwrap().runtime.owner = OWNER;
        runtime.entities.get_mut(SOURCE).unwrap().runtime.hp = 300;
        let hp = runtime.entities.get(OWNER).unwrap().runtime.hp;
        let mut updates = RunUpdates::new();
        runtime.arm_trap_into(OWNER, &mut updates);
        runtime.drain_plain_summon_share_damage_into(summoned, 1, 33, SOURCE, &mut updates);
        assert_eq!(runtime.entities.get(OWNER).unwrap().runtime.hp, hp - 16);
        assert_eq!(runtime.entities.get(SOURCE).unwrap().runtime.hp, 284);
    }

    #[test]
    fn a_guard_triggers_its_own_trap_on_the_redirected_hit() {
        let mut runner = from_raw("source@red\n\nprotected@blue\nguard@blue+ol:{\"skills\":{\"sklprotect\":128}}");
        let runtime = runner.runtime_mut();
        let guard = EntityIdx(2);
        let protected = &mut runtime.entities.get_mut(OWNER).unwrap().runtime;
        protected.protect_from.push(ProtectLinkRuntime {
            owner: guard,
            level: 128,
        });
        protected.protect_pre_defend_skill_count = Some(0);
        let protected_hp = protected.hp;
        let guarded = &mut runtime.entities.get_mut(guard).unwrap().runtime;
        guarded.magic_point = 100;
        let guard_hp = guarded.hp;
        let atp = f64::from((guarded.resistance + 64) * 40);
        runtime.entities.get_mut(SOURCE).unwrap().runtime.hp = 300;
        let mut updates = RunUpdates::new();
        runtime.arm_trap_into(guard, &mut updates);
        runtime.arm_trap_into(OWNER, &mut updates);
        let mut incoming = RuntimeDefendValue::Atp {
            value: atp,
            caster: SOURCE,
            target: OWNER,
            is_magic: true,
            kind: DamageKind::Default,
        };
        runtime.drain_pre_defend_hooks_into(OWNER, &mut updates, &mut incoming);
        assert_eq!(incoming.atp(), Some(0.0));
        assert_eq!(runtime.entities.get(OWNER).unwrap().runtime.hp, protected_hp);
        assert_eq!(runtime.entities.get(guard).unwrap().runtime.hp, guard_hp - 20);
        assert_eq!(runtime.entities.get(SOURCE).unwrap().runtime.hp, 280);
        assert!(
            updates
                .updates
                .iter()
                .any(|update| update.message == TRAP_DAMAGE && update.caster == guard.0 as usize)
        );
        assert!(
            updates
                .updates
                .iter()
                .all(|update| update.message != TRAP_DAMAGE || update.caster != OWNER.0 as usize)
        );
    }

    #[test]
    fn a_hit_can_trigger_trap_and_register_counterattack() {
        let mut runner = from_raw(concat!(
            "source@red+ol:{\"attrs\":[86,86,86,86,86,86,86,300],\"skills\":{}}\n\n",
            "owner@blue+ol:{\"attrs\":[86,86,86,86,86,86,86,300],\"skills\":{\"skltrap\":128,\"sklcounter\":128}}"
        ));
        let runtime = runner.runtime_mut();
        let mut updates = RunUpdates::new();
        runtime.arm_trap_into(OWNER, &mut updates);
        hit(runtime, 20, &mut updates);
        assert_eq!(runtime.entities.get(SOURCE).unwrap().runtime.hp, 280);
        assert!(runtime.entities.get(OWNER).unwrap().runtime.counter.pending);
        assert!(updates.on_update_end.contains(&(OWNER.0 as PlrId)));
    }
}
