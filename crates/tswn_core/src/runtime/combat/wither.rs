use super::*;
use smallvec::SmallVec;

const WITHER_RELEASE_MESSAGE: &str = "[0]的衰亡标记消失了";

impl CombatRuntime {
    /// 从没有衰亡标记的存活敌人中无放回选敌。
    pub fn select_plain_wither_targets(&mut self, actor: EntityIdx) -> PreparedTargetList {
        let actor_team = self.plain_effective_team(actor);
        let count = if self.entities.get(actor).unwrap().runtime.charge.active {
            3
        } else {
            1
        };
        let pool = Self::target_pool(self.has_boss_entities, &self.entities, &self.world);
        let mut candidates: SmallVec<[EntityIdx; 8]> = pool
            .as_ref()
            .iter()
            .copied()
            .filter(|&idx| {
                idx != actor
                    && self.entities.get(idx).is_some_and(|entity| {
                        entity.runtime.team != actor_team && entity.runtime.active() && !entity.runtime.is_withered()
                    })
            })
            .collect();
        let mut targets = PreparedTargetList::new();
        for _ in 0..count {
            let Some(index) = self.rng.pick(&candidates) else { break };
            targets.push(candidates.swap_remove(index));
        }
        targets
    }

    /// 衰亡与迟缓使用相同的基础命中口径，结算时再检查目标是否已有标记。
    pub fn drain_plain_wither_skill_into(&mut self, actor: EntityIdx, targets: PreparedTargetList, updates: &mut RunUpdates) {
        let caster = actor.0 as PlrId;
        let owner = &self.entities.get(actor).unwrap().runtime;
        let magic = owner.magic;
        let multi_target = owner.charge.active;
        let mut announce_cast = multi_target;
        for target in targets {
            let entity = self.entities.get(target).unwrap();
            if !entity.runtime.active() || entity.runtime.is_withered() {
                continue;
            }
            if announce_cast {
                updates.add_with(|| RuntimeFrame::replay_update(caster, caster, "[0]使用[衰亡术]", 1));
                announce_cast = false;
            }
            let defender = target.0 as PlrId;
            let evaded = self.squad_attack_blinded(actor)
                || (entity.is_active() && self.roll_plain_dodge(target, magic, entity.runtime.resistance, false));
            if evaded {
                if !multi_target {
                    updates.add_with(|| RuntimeFrame::replay_update(caster, defender, "[0]使用[衰亡术]", 1));
                }
                updates.add_with(|| RuntimeFrame::replay_update(defender, caster, "[0][回避]了攻击", 20));
                continue;
            }
            self.entities.get_mut(target).unwrap().runtime.wither_actions = 4;
            let message = if multi_target {
                "[1]被打上了衰亡标记"
            } else {
                "[0]使用[衰亡术]，[1]被打上了衰亡标记"
            };
            updates.add_with(|| RuntimeFrame::replay_update(caster, defender, message, 1));
        }
    }

    pub fn tick_wither_after_action_into(&mut self, owner: EntityIdx, updates: &mut RunUpdates) {
        let runtime = &mut self.entities.get_mut(owner).unwrap().runtime;
        if runtime.wither_actions > 0 {
            runtime.wither_actions -= 1;
            if runtime.wither_actions == 0 {
                Self::emit_wither_release_into(owner, updates);
            }
        }
    }

    pub fn clear_wither_into(&mut self, target: EntityIdx, updates: &mut RunUpdates) {
        if std::mem::take(&mut self.entities.get_mut(target).unwrap().runtime.wither_actions) > 0 {
            Self::emit_wither_release_into(target, updates);
        }
    }

    fn emit_wither_release_into(target: EntityIdx, updates: &mut RunUpdates) {
        updates.add_newline();
        updates.add_with(|| RuntimeFrame::replay_update(target.0 as PlrId, target.0 as PlrId, WITHER_RELEASE_MESSAGE, 0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEFT: EntityIdx = EntityIdx(0);
    const RIGHT: EntityIdx = EntityIdx(1);

    fn runner(raw: &str) -> RuntimeRunner {
        RuntimeRunner::from_custom_mixed_namerena_raw(raw.to_owned(), default_custom_runtime_import_config().unwrap()).unwrap()
    }

    fn act(battle: &mut RuntimeRunner, actor: EntityIdx) -> RunUpdates {
        let runtime = battle.runtime_mut();
        for idx in (0..runtime.entities.len()).map(|index| EntityIdx(index as u32)) {
            if let Some(entity) = runtime.entities.get_mut(idx) {
                entity.runtime.move_state.speed_points = if idx == actor {
                    MOVE_POINT_THRESHOLD + 1
                } else {
                    -100 * MOVE_POINT_THRESHOLD
                };
            }
        }
        let outcome = battle.run_round();
        assert_eq!(outcome.action.unwrap().actor, actor);
        outcome.frame.unwrap().updates
    }

    #[test]
    fn wither_can_be_evaded_and_can_only_be_applied_again_after_expiry() {
        let mut battle = runner(concat!(
            "caster@red+ol:{\"attrs\":[86,86,86,86,86,86,86,900],\"skills\":{}}\n\n",
            "target@blue+ol:{\"attrs\":[86,86,86,86,86,86,86,900],\"skills\":{}}"
        ));
        let runtime = battle.runtime_mut();
        let magic = runtime.entities.get(LEFT).unwrap().runtime.magic;
        let resistance = runtime.entities.get(RIGHT).unwrap().runtime.resistance;
        while !PlayerRuntime::dodge(magic, resistance, &mut runtime.rng.clone()) {
            runtime.rng.next_u8();
        }
        let mut updates = RunUpdates::new();
        runtime.drain_plain_wither_skill_into(LEFT, smallvec::smallvec![RIGHT], &mut updates);
        assert_eq!(runtime.entities.get(RIGHT).unwrap().runtime.wither_actions, 0);
        assert!(updates.updates.iter().any(|update| update.message == "[0][回避]了攻击"));

        while PlayerRuntime::dodge(magic, resistance, &mut runtime.rng.clone()) {
            runtime.rng.next_u8();
        }
        runtime.drain_plain_wither_skill_into(LEFT, smallvec::smallvec![RIGHT], &mut updates);
        assert_eq!(runtime.entities.get(RIGHT).unwrap().runtime.wither_actions, 4);
        for remaining in [3, 2, 1] {
            assert!(
                act(&mut battle, RIGHT)
                    .updates
                    .iter()
                    .all(|update| update.message != WITHER_RELEASE_MESSAGE)
            );
            assert_eq!(battle.runtime().entities.get(RIGHT).unwrap().runtime.wither_actions, remaining);
        }
        let runtime = battle.runtime_mut();
        assert!(runtime.select_plain_wither_targets(LEFT).is_empty());
        let rng = (runtime.rng.i, runtime.rng.j);
        let mut rejected = RunUpdates::new();
        runtime.drain_plain_wither_skill_into(LEFT, smallvec::smallvec![RIGHT], &mut rejected);
        assert!(!rejected.had_updates());
        assert_eq!((runtime.rng.i, runtime.rng.j), rng);
        assert_eq!(runtime.entities.get(RIGHT).unwrap().runtime.wither_actions, 1);

        assert!(
            act(&mut battle, RIGHT)
                .updates
                .iter()
                .any(|update| update.message == WITHER_RELEASE_MESSAGE && update.caster == 1)
        );
        assert_eq!(battle.runtime().entities.get(RIGHT).unwrap().runtime.wither_actions, 0);
        assert_eq!(battle.runtime_mut().select_plain_wither_targets(LEFT).as_slice(), &[RIGHT]);
    }

    #[test]
    fn charged_wither_marks_three_distinct_enemies_that_are_not_already_marked() {
        let mut battle = runner("caster@red\nally@red\n\nfirst@blue\nsecond@blue\nthird@blue\nfourth@blue");
        let runtime = battle.runtime_mut();
        runtime.entities.get_mut(LEFT).unwrap().runtime.charge.active = true;
        let marked = EntityIdx(2);
        runtime.entities.get_mut(marked).unwrap().runtime.wither_actions = 2;
        let candidates = runtime.select_plain_wither_targets(LEFT);
        assert_eq!(candidates.len(), 3);
        assert!(candidates.iter().all(|target| target.0 >= 2));
        assert!(!candidates.contains(&marked));
        for &target in &candidates {
            runtime
                .entities
                .get_mut(target)
                .unwrap()
                .states
                .add_entry(StateEntry::ice(PLAIN_ICE_STATE_KEY, 2));
        }
        let mut updates = RunUpdates::new();
        runtime.drain_plain_wither_skill_into(LEFT, candidates, &mut updates);
        assert_eq!(runtime.entities.get(marked).unwrap().runtime.wither_actions, 2);
        assert_eq!(
            runtime.entities.iter().filter(|(_, entity)| entity.runtime.wither_actions == 4).count(),
            3
        );
        assert_eq!(
            updates.updates.iter().filter(|update| update.message == "[0]使用[衰亡术]").count(),
            1
        );
        assert_eq!(
            updates.updates.iter().filter(|update| update.message == "[1]被打上了衰亡标记").count(),
            3
        );
    }

    #[test]
    fn withered_defender_cannot_dodge_or_use_iron_mitigation() {
        let mut battle = runner(concat!(
            "caster@red+ol:{\"attrs\":[86,86,86,86,86,86,86,300],\"skills\":{}}\n\n",
            "target@blue+ol:{\"attrs\":[86,96,86,86,86,96,86,300],\"skills\":{\"skliron\":128}}"
        ));
        let runtime = battle.runtime_mut();
        let defender = &mut runtime.entities.get_mut(RIGHT).unwrap().runtime;
        defender.wither_actions = 2;
        let (defense, resistance) = (defender.defense, defender.resistance);
        let rng = (runtime.rng.i, runtime.rng.j);
        assert!(!runtime.plain_action_skill_probability(RIGHT, BuiltinActiveSkill::Iron, 128, true));
        assert_eq!((runtime.rng.i, runtime.rng.j), rng);
        assert!(runtime.plain_action_skill_probability(RIGHT, BuiltinActiveSkill::Iron, 128, false));

        let mut updates = RunUpdates::new();
        runtime.drain_plain_iron_skill_into(RIGHT, &mut updates);
        let rng = (runtime.rng.i, runtime.rng.j);
        for magic in [false, true] {
            let damage = runtime.drain_plain_attack_with_atp_covid_kind_and_on_damage_into(
                LEFT,
                RIGHT,
                magic,
                640.0,
                None,
                DamageKind::Default,
                PlainAttackOnDamage::None,
                &mut updates,
            );
            assert_eq!(damage, 10);
        }
        assert_eq!((runtime.rng.i, runtime.rng.j), rng);
        let target = runtime.entities.get(RIGHT).unwrap();
        assert_eq!(target.runtime.hp, 280);
        assert_eq!((target.runtime.defense, target.runtime.resistance), (defense, resistance));
        assert!(target.states.entry(PLAIN_IRON_STATE_KEY).is_some());
        runtime.clear_wither_into(RIGHT, &mut updates);
        assert_eq!(
            runtime.drain_plain_attack_from_defense_into(LEFT, RIGHT, false, 640.0, &mut updates),
            1
        );
    }

    #[test]
    fn healing_clears_wither_at_full_hp() {
        let mut battle = runner("healer@red+ol:{\"skills\":{\"sklheal\":128}}\n\nopponent@blue");
        let runtime = battle.runtime_mut();
        runtime.entities.get_mut(LEFT).unwrap().runtime.wither_actions = 2;
        assert_eq!(runtime.select_plain_heal_targets(LEFT, true).as_slice(), &[LEFT]);
        let mut updates = RunUpdates::new();
        runtime.drain_plain_heal_skill_into(LEFT, BuiltinActiveSkill::Heal.legacy_key(), LEFT, &mut updates);
        let target = runtime.entities.get(LEFT).unwrap();
        assert_eq!(target.runtime.hp, target.template.max_hp);
        assert_eq!(target.runtime.wither_actions, 0);
        assert!(updates.updates.iter().any(|update| update.message == WITHER_RELEASE_MESSAGE));
    }

    #[test]
    fn wither_blocks_reraise_on_both_damage_paths_but_allows_revive() {
        for queued in [false, true] {
            let mut battle = runner(concat!(
                "source@red+ol:{\"skills\":{}}\n\n",
                "target@blue+ol:{\"skills\":{\"sklreraise\":128}}\n",
                "medic@blue+ol:{\"skills\":{\"sklrevive\":128}}"
            ));
            let runtime = battle.runtime_mut();
            let target = &mut runtime.entities.get_mut(RIGHT).unwrap().runtime;
            target.wither_actions = 2;
            target.hp = 10;
            let mut updates = RunUpdates::new();
            if queued {
                runtime.effects.push(QueuedEffect::Damage {
                    caster: LEFT,
                    target: RIGHT,
                    amount: 20,
                });
                runtime.drain_effects_into(&mut updates);
            } else {
                assert!(runtime.apply_plain_legacy_damage_into(LEFT, RIGHT, 20, &mut updates));
                runtime.drain_plain_lethal_damage_into(LEFT, RIGHT, &mut updates);
            }
            assert!(!runtime.entities.get(RIGHT).unwrap().runtime.alive);
            assert!(updates.updates.iter().all(|update| !update.message.contains("护身符")));
            runtime.drain_plain_revive_skill_into(EntityIdx(2), BuiltinActiveSkill::Revive.legacy_key(), RIGHT, &mut updates);
            let revived = &runtime.entities.get(RIGHT).unwrap().runtime;
            assert!(revived.active());
            assert_eq!(revived.wither_actions, 0);
        }
    }
}
