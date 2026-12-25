//! 普攻与主动技能静态分发：回避/反射/守护顺序、雷系决策与多段 RNG。
use super::*;

/// 用默认 profile 构造含反击/防御技能的 CombatRuntime，用于被动伤害顺序测试。
fn passive_damage_order_runtime() -> CombatRuntime {
    let config = default_custom_runtime_import_config().expect("default runtime profile should build");
    let reflect = config
        .registry
        .skill_id_by_export_name(DEFAULT_CORE_REFLECT_SKILL_EXPORT)
        .expect("default profile should register reflect skill");
    let defend = config
        .registry
        .skill_id_by_export_name(DEFAULT_CORE_DEFEND_SKILL_EXPORT)
        .expect("default profile should register defend skill");
    let CustomRuntimeImportConfig {
        registry,
        skill_handlers,
        ..
    } = config;
    let mut runtime = CombatRuntime::from_template(PreparedCombatTemplate::with_registry(
        vec![
            PlayerTemplate::new(1, "attacker", 0, 100, 3),
            PlayerTemplate::new(2, "target", 1, 100, 3)
                .with_skill_loadout(SkillLoadout::from_skill_levels([(reflect, 64), (defend, 64)])),
            PlayerTemplate::new(3, "protector", 1, 100, 3).with_magic_point(1_000),
        ],
        registry,
    ));
    for binding in skill_handlers {
        runtime.set_skill_handler_with_capabilities(binding.skill_id, binding.handler, &binding.capabilities);
    }
    runtime.control.set_passive_decision_mode(true);
    let target = runtime.entities.get_mut(EntityIdx(1)).unwrap();
    target.runtime.protect_pre_defend_skill_count = Some(1);
    target.runtime.protect_from.push(ProtectLinkRuntime {
        owner: EntityIdx(2),
        level: 64,
    });
    runtime.entities.get_mut(EntityIdx(2)).unwrap().runtime.protect_to = Some(EntityIdx(1));
    runtime
}

/// 构造一份 PassiveDecision（默认 success=false、无目标），供被动决策测试使用。
fn passive_decision(actor: usize, skill: &str, activate: bool) -> crate::runtime::PassiveDecision {
    crate::runtime::PassiveDecision {
        actor,
        skill: skill.to_owned(),
        activate,
        success: false,
        target: None,
    }
}

#[test]
fn plain_attack_pause_carries_evade_damage_batch_metadata() {
    let mut runtime = CombatRuntime::from_template(PreparedCombatTemplate::new(vec![
        PlayerTemplate::new(1, "attacker", 0, 100, 3),
        PlayerTemplate::new(2, "target", 1, 100, 3),
    ]));
    runtime.control.set_passive_decision_mode(true);
    let mut updates = RunUpdates::new();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        runtime.drain_plain_attack_with_atp_into(EntityIdx(0), EntityIdx(1), false, 64.0, &mut updates);
    }));
    assert!(result.is_err());
    let batch = runtime.control.damage_batch().expect("plain attack should create a damage batch");
    assert_eq!((batch.attacker, batch.target), (0, 1));
    let request = runtime.control.pending_passive().expect("plain attack should pause for evade choice");
    assert_eq!(request.actor, 1);
    assert_eq!(request.batch_id, Some(batch.id));
    assert_eq!(request.phase, Some(crate::runtime::DamageDecisionPhase::Evade));
}

#[test]
fn plain_attack_asks_evade_before_reflect_and_protect() {
    let cases = [
        (vec![], "evade", 1, Some(crate::runtime::DamageDecisionPhase::Evade)),
        (
            vec![passive_decision(1, "evade", false)],
            DEFAULT_CORE_REFLECT_SKILL_EXPORT,
            1,
            Some(crate::runtime::DamageDecisionPhase::Reflect),
        ),
        (
            vec![
                passive_decision(1, "evade", false),
                passive_decision(1, DEFAULT_CORE_REFLECT_SKILL_EXPORT, false),
            ],
            DEFAULT_CORE_PROTECT_SKILL_EXPORT,
            2,
            Some(crate::runtime::DamageDecisionPhase::Protect),
        ),
        (
            vec![
                passive_decision(1, "evade", false),
                passive_decision(1, DEFAULT_CORE_REFLECT_SKILL_EXPORT, false),
                passive_decision(2, DEFAULT_CORE_PROTECT_SKILL_EXPORT, false),
            ],
            DEFAULT_CORE_DEFEND_SKILL_EXPORT,
            1,
            Some(crate::runtime::DamageDecisionPhase::Defend),
        ),
    ];

    for (decisions, expected_skill, expected_actor, expected_phase) in cases {
        let mut runtime = passive_damage_order_runtime();
        runtime.control.set_passive_decisions(decisions);
        let mut updates = RunUpdates::new();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            runtime.drain_plain_attack_with_atp_into(EntityIdx(0), EntityIdx(1), false, 64.0, &mut updates);
        }));

        assert!(result.is_err());
        let request = runtime.control.pending_passive().expect("attack should pause at the next decision");
        assert_eq!(request.skill, expected_skill);
        assert_eq!(request.actor, expected_actor);
        assert_eq!(request.phase, expected_phase);
    }
}

#[test]
fn precomputed_evade_is_consumed_once_and_discarded_when_covered() {
    let mut runtime = passive_damage_order_runtime();
    runtime.control.set_passive_decisions([
        crate::runtime::PassiveDecision {
            actor: 1,
            skill: "evade".to_owned(),
            activate: true,
            success: true,
            target: None,
        },
        crate::runtime::PassiveDecision {
            actor: 1,
            skill: DEFAULT_CORE_REFLECT_SKILL_EXPORT.to_owned(),
            activate: false,
            success: false,
            target: None,
        },
        crate::runtime::PassiveDecision {
            actor: 2,
            skill: DEFAULT_CORE_PROTECT_SKILL_EXPORT.to_owned(),
            activate: true,
            success: true,
            target: None,
        },
    ]);
    let target_hp = runtime.entities.get(EntityIdx(1)).unwrap().runtime.hp;
    let protector_hp = runtime.entities.get(EntityIdx(2)).unwrap().runtime.hp;
    let mut updates = RunUpdates::new();

    runtime.drain_plain_attack_with_atp_into(EntityIdx(0), EntityIdx(1), false, 64_000.0, &mut updates);

    assert_eq!(runtime.entities.get(EntityIdx(1)).unwrap().runtime.hp, target_hp);
    assert!(runtime.entities.get(EntityIdx(2)).unwrap().runtime.hp < protector_hp);
    assert!(!updates.updates.iter().any(|update| update.message.as_ref() == "[0][回避]了攻击"));
    assert_eq!(runtime.control.damage_batch(), None);
    assert_eq!(runtime.control.evade_result(0), Some(false), "守护覆盖后返还预留的回避资格");
}

#[test]
fn plain_attack_asks_target_to_hide_after_damage() {
    let config = default_custom_runtime_import_config().expect("default runtime profile should build");
    let hide = config
        .registry
        .skill_id_by_export_name(DEFAULT_CORE_HIDE_SKILL_EXPORT)
        .expect("default profile should register hide skill");
    let CustomRuntimeImportConfig {
        registry,
        skill_handlers,
        ..
    } = config;
    let mut runtime = CombatRuntime::from_template(PreparedCombatTemplate::with_registry(
        vec![
            PlayerTemplate::new(1, "attacker", 0, 100, 3),
            PlayerTemplate::new(2, "target", 1, 100, 3).with_skill_loadout(SkillLoadout::from_skill_levels([(hide, 255)])),
            PlayerTemplate::new(3, "ally", 1, 100, 3),
        ],
        registry,
    ));
    for binding in skill_handlers {
        runtime.set_skill_handler_with_capabilities(binding.skill_id, binding.handler, &binding.capabilities);
    }
    runtime.control.set_passive_decision_mode(true);
    runtime.control.set_passive_decisions([crate::runtime::PassiveDecision {
        actor: 1,
        skill: "evade".to_owned(),
        activate: false,
        success: false,
        target: None,
    }]);

    let mut updates = RunUpdates::new();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        runtime.drain_plain_attack_with_atp_into(EntityIdx(0), EntityIdx(1), false, 64.0, &mut updates);
    }));

    assert!(result.is_err());
    let request = runtime.control.pending_passive().expect("damaged target should be asked about hide");
    assert_eq!(request.skill, DEFAULT_CORE_HIDE_SKILL_EXPORT);
    assert_eq!(request.actor, 1);
    assert_eq!(request.target, Some(0));
    assert_eq!(request.batch_id, runtime.control.damage_batch().map(|batch| batch.id));
}

#[test]
fn plain_thunder_static_dispatch_matches_multihit_rng_and_delay() {
    let mut builder = ExtensionRegistryBuilder::default();
    let thunder = builder
        .register_skill(
            "core",
            "thunder",
            BuiltinActiveSkill::Thunder.export_name(),
            TargetPolicy::Enemy,
            SkillPriority(1),
        )
        .expect("thunder skill should register");
    let registry = builder.build();
    let mut runtime = CombatRuntime::from_template(PreparedCombatTemplate::with_registry(
        vec![
            PlayerTemplate::new(1, "caster", 0, 100, 3)
                .with_magic(10_000)
                .with_agility(1_000)
                .with_skill_loadout(SkillLoadout::from_skill_levels([(thunder, 128)])),
            PlayerTemplate::new(2, "target", 1, 1_000_000, 3).with_def_res(0, 0),
        ],
        registry,
    ));
    let prepared = runtime
        .scan_plain_action_skill_probabilities(EntityIdx(0), false)
        .expect("thunder should be selected");
    assert_eq!(prepared.selected.skill, BuiltinActiveSkill::Thunder);
    assert_eq!(prepared.targets.as_slice(), &[EntityIdx(1)]);

    while {
        let mut probe = runtime.rng.clone();
        let count = 3 + probe.r3() as usize;
        let mut accuracy = 100 + runtime.entities.get(EntityIdx(0)).unwrap().runtime.agility;
        (0..count).any(|_| {
            if PlayerRuntime::dodge(
                accuracy,
                runtime.entities.get(EntityIdx(1)).unwrap().runtime.magic_dodge(),
                &mut probe,
            ) {
                return true;
            }
            accuracy -= 10;
            runtime.entities.get(EntityIdx(0)).unwrap().runtime.get_at(true, &mut probe);
            false
        })
    } {
        runtime.rng.next_u8();
    }

    let mut expected_rng = runtime.rng.clone();
    let count = 3 + expected_rng.r3() as usize;
    let mut accuracy = 100 + runtime.entities.get(EntityIdx(0)).unwrap().runtime.agility;
    let mut total_damage = 0;
    for _ in 0..count {
        assert!(!PlayerRuntime::dodge(
            accuracy,
            runtime.entities.get(EntityIdx(1)).unwrap().runtime.magic_dodge(),
            &mut expected_rng,
        ));
        accuracy -= 10;
        let atp = runtime.entities.get(EntityIdx(0)).unwrap().runtime.get_at(true, &mut expected_rng) * 0.36000001430511475;
        total_damage += (atp / runtime.entities.get(EntityIdx(1)).unwrap().runtime.magic_defense() as f64).ceil() as i32;
    }

    let mut updates = RunUpdates::new();
    runtime.drain_plain_builtin_skill_into(EntityIdx(0), prepared, &mut updates);

    assert_rng_state_eq(&runtime.rng, &expected_rng);
    assert_eq!(runtime.entities.get(EntityIdx(1)).unwrap().runtime.hp, 1_000_000 - total_damage);
    assert_eq!(updates.updates.first().unwrap().message, "[0]使用[雷击术]");
    let damage_updates = updates
        .updates
        .iter()
        .filter(|update| update.message.starts_with("[1]受到[2]点伤害"))
        .collect::<Vec<_>>();
    assert_eq!(damage_updates.len(), count);
    assert!(damage_updates.iter().all(|update| update.delay0 == 300));
}

#[test]
fn plain_thunder_dodge_happens_before_attack_rng_and_stops_skill() {
    let mut runtime = CombatRuntime::from_template(PreparedCombatTemplate::new(vec![
        PlayerTemplate::new(1, "caster", 0, 100, 3),
        PlayerTemplate::new(2, "target", 1, 100, 3).with_def_res(0, 10_000).with_agility(10_000),
    ]));
    let mut expected_rng = runtime.rng.clone();
    let _ = expected_rng.r3();
    assert!(PlayerRuntime::dodge(
        100,
        runtime.entities.get(EntityIdx(1)).unwrap().runtime.magic_dodge(),
        &mut expected_rng,
    ));
    let mut updates = RunUpdates::new();

    runtime.drain_plain_thunder_skill_into(EntityIdx(0), EntityIdx(1), &mut updates);

    assert_rng_state_eq(&runtime.rng, &expected_rng);
    assert_eq!(
        updates
            .updates
            .iter()
            .map(|update| (update.message.as_ref(), update.score))
            .collect::<Vec<_>>(),
        vec![("[0]使用[雷击术]", 1), ("\n", 0), ("[0][回避]了攻击", 0)]
    );
}

#[test]
fn plain_quake_static_dispatch_consumes_dead_target_attack_rng() {
    let mut builder = ExtensionRegistryBuilder::default();
    let quake = builder
        .register_skill(
            "core",
            "quake",
            BuiltinActiveSkill::Quake.export_name(),
            TargetPolicy::Enemy,
            SkillPriority(2),
        )
        .expect("quake skill should register");
    let registry = builder.build();
    let mut templates = vec![
        PlayerTemplate::new(1, "caster", 0, 100, 3)
            .with_magic(10_000)
            .with_agility(1_000)
            .with_skill_loadout(SkillLoadout::from_skill_levels([(quake, 128)])),
    ];
    templates.extend(
        (0..12).map(|index| PlayerTemplate::new(index + 2, format!("target-{index}"), 1, 1_000_000, 3).with_def_res(0, 0)),
    );
    let mut runtime = CombatRuntime::from_template(PreparedCombatTemplate::with_registry(templates, registry));
    let prepared = runtime
        .scan_plain_action_skill_probabilities(EntityIdx(0), false)
        .expect("quake should be selected");
    assert_eq!(prepared.selected.skill, BuiltinActiveSkill::Quake);
    assert_eq!(prepared.targets.len(), 5);

    let smart_targets = runtime.select_plain_default_enemy_targets_with_count(EntityIdx(0), true, 6);
    assert_eq!(smart_targets.len(), 6);

    let dead_target = prepared.targets[0];
    {
        let dead = runtime.entities.get_mut(dead_target).unwrap();
        dead.runtime.hp = 0;
        dead.runtime.alive = false;
    }
    while {
        let mut probe = runtime.rng.clone();
        let round = if probe.c50() { 5 } else { 4 };
        prepared.targets[..round.min(prepared.targets.len())].iter().copied().any(|target| {
            runtime.entities.get(EntityIdx(0)).unwrap().runtime.get_at(true, &mut probe);
            if runtime.entities.get(target).unwrap().runtime.hp <= 0 {
                return false;
            }
            PlayerRuntime::dodge(
                runtime.entities.get(EntityIdx(0)).unwrap().runtime.magic_accuracy(),
                runtime.entities.get(target).unwrap().runtime.magic_dodge(),
                &mut probe,
            )
        })
    } {
        runtime.rng.next_u8();
    }

    let mut expected_rng = runtime.rng.clone();
    let round = if expected_rng.c50() { 5 } else { 4 };
    let picked = &prepared.targets[..round.min(prepared.targets.len())];
    let picked_len = picked.len();
    let divisor = picked.len() as f64 + 0.6000000238418579;
    let mut expected_hp = picked
        .iter()
        .map(|target| (*target, runtime.entities.get(*target).unwrap().runtime.hp))
        .collect::<Vec<_>>();
    for (target, hp) in &mut expected_hp {
        let atp =
            runtime.entities.get(EntityIdx(0)).unwrap().runtime.get_at(true, &mut expected_rng) * 2.440000057220459 / divisor;
        if *hp <= 0 {
            continue;
        }
        assert!(!PlayerRuntime::dodge(
            runtime.entities.get(EntityIdx(0)).unwrap().runtime.magic_accuracy(),
            runtime.entities.get(*target).unwrap().runtime.magic_dodge(),
            &mut expected_rng,
        ));
        *hp -= (atp / runtime.entities.get(*target).unwrap().runtime.magic_defense() as f64).ceil() as i32;
    }

    let mut updates = RunUpdates::new();
    runtime.drain_plain_builtin_skill_into(EntityIdx(0), prepared, &mut updates);

    assert_rng_state_eq(&runtime.rng, &expected_rng);
    assert_eq!(runtime.entities.get(dead_target).unwrap().runtime.hp, 0);
    for (target, hp) in expected_hp {
        assert_eq!(runtime.entities.get(target).unwrap().runtime.hp, hp);
    }
    assert_eq!(updates.updates.first().unwrap().message, "[0]使用[地裂术]");
    let damage_updates = updates
        .updates
        .iter()
        .filter(|update| update.message.starts_with("[1]受到[2]点伤害"))
        .collect::<Vec<_>>();
    assert_eq!(damage_updates.len(), picked_len - 1);
    assert!(damage_updates.iter().all(|update| update.delay0 == 1000 + update.score as i32 * 2));
}

#[test]
fn plain_absorb_static_dispatch_heals_after_damage_and_preserves_zero_heal_frame() {
    let mut builder = ExtensionRegistryBuilder::default();
    let absorb = builder
        .register_skill(
            "core",
            "absorb",
            BuiltinActiveSkill::Absorb.export_name(),
            TargetPolicy::Enemy,
            SkillPriority(3),
        )
        .expect("absorb skill should register");
    let registry = builder.build();
    let mut runtime = CombatRuntime::from_template(PreparedCombatTemplate::with_registry(
        vec![
            PlayerTemplate::new(1, "caster", 0, 100, 3)
                .with_magic(10_000)
                .with_agility(1_000)
                .with_skill_loadout(SkillLoadout::from_skill_levels([(absorb, 128)])),
            PlayerTemplate::new(2, "target", 1, 1_000_000, 3).with_def_res(0, 0),
        ],
        registry,
    ));
    runtime.entities.get_mut(EntityIdx(0)).unwrap().runtime.hp = 20;
    let prepared = runtime
        .scan_plain_action_skill_probabilities(EntityIdx(0), false)
        .expect("absorb should be selected");
    assert_eq!(prepared.selected.skill, BuiltinActiveSkill::Absorb);

    while {
        let mut probe = runtime.rng.clone();
        runtime.entities.get(EntityIdx(0)).unwrap().runtime.get_at(true, &mut probe);
        PlayerRuntime::dodge(
            runtime.entities.get(EntityIdx(0)).unwrap().runtime.magic_accuracy(),
            runtime.entities.get(EntityIdx(1)).unwrap().runtime.magic_dodge(),
            &mut probe,
        )
    } {
        runtime.rng.next_u8();
    }
    let mut expected_rng = runtime.rng.clone();
    let atp = runtime.entities.get(EntityIdx(0)).unwrap().runtime.get_at(true, &mut expected_rng) * 1.2999999523162842;
    assert!(!PlayerRuntime::dodge(
        runtime.entities.get(EntityIdx(0)).unwrap().runtime.magic_accuracy(),
        runtime.entities.get(EntityIdx(1)).unwrap().runtime.magic_dodge(),
        &mut expected_rng,
    ));
    let damage = (atp / runtime.entities.get(EntityIdx(1)).unwrap().runtime.magic_defense() as f64).ceil() as i32;
    let healed = ((damage + 1) / 2).min(80);
    let mut updates = RunUpdates::new();

    runtime.drain_plain_builtin_skill_into(EntityIdx(0), prepared, &mut updates);

    assert_rng_state_eq(&runtime.rng, &expected_rng);
    assert_eq!(runtime.entities.get(EntityIdx(0)).unwrap().runtime.hp, 20 + healed);
    assert_eq!(
        updates.updates.iter().map(|update| update.message.as_ref()).collect::<Vec<_>>(),
        vec!["[0]发起[吸血攻击]", "[1]受到[2]点伤害[s_dmg160]", "[1]回复体力[2]点"]
    );

    runtime.entities.get_mut(EntityIdx(0)).unwrap().runtime.hp = 90;
    runtime.apply_absorb_on_damage(EntityIdx(0), 5, &mut updates);
    assert_eq!(runtime.entities.get(EntityIdx(0)).unwrap().runtime.hp, 93);
    assert_eq!(updates.updates.last().unwrap().score, 3);

    runtime.entities.get_mut(EntityIdx(0)).unwrap().runtime.hp = 100;
    runtime.apply_absorb_on_damage(EntityIdx(0), 5, &mut updates);
    assert_eq!(runtime.entities.get(EntityIdx(0)).unwrap().runtime.hp, 100);
    assert_eq!(updates.updates.last().unwrap().score, 0);

    // 护身符等机制可能导致 hp > max_hp；对齐 md5.js SklAbsorb.onDamage，把 hp 扣回 max_hp，
    // 并将有符号负数（-1）直接写入 score。
    runtime.entities.get_mut(EntityIdx(0)).unwrap().runtime.hp = 101;
    runtime.apply_absorb_on_damage(EntityIdx(0), 5, &mut updates);
    assert_eq!(runtime.entities.get(EntityIdx(0)).unwrap().runtime.hp, 100);
    assert_eq!(updates.updates.last().unwrap().score, -1);

    runtime.entities.get_mut(EntityIdx(0)).unwrap().runtime.hp = 0;
    let update_count = updates.updates.len();
    runtime.apply_absorb_on_damage(EntityIdx(0), 5, &mut updates);
    assert_eq!(updates.updates.len(), update_count);
}

#[test]
fn plain_critical_static_dispatch_uses_three_physical_rolls_and_maximum() {
    let mut builder = ExtensionRegistryBuilder::default();
    let critical = builder
        .register_skill(
            "core",
            "critical",
            BuiltinActiveSkill::Critical.export_name(),
            TargetPolicy::Enemy,
            SkillPriority(6),
        )
        .expect("critical skill should register");
    let registry = builder.build();
    let mut runtime = CombatRuntime::from_template(PreparedCombatTemplate::with_registry(
        vec![
            PlayerTemplate::new(1, "caster", 0, 100, 10_000)
                .with_agility(1_000)
                .with_skill_loadout(SkillLoadout::from_skill_levels([(critical, 128)])),
            PlayerTemplate::new(2, "target", 1, 1_000_000, 3).with_def_res(0, 0),
        ],
        registry,
    ));
    let prepared = runtime
        .scan_plain_action_skill_probabilities(EntityIdx(0), false)
        .expect("critical should be selected");
    assert_eq!(prepared.selected.skill, BuiltinActiveSkill::Critical);

    while {
        let mut probe = runtime.rng.clone();
        runtime.entities.get(EntityIdx(0)).unwrap().runtime.get_at(false, &mut probe);
        runtime.entities.get(EntityIdx(0)).unwrap().runtime.get_at(false, &mut probe);
        runtime.entities.get(EntityIdx(0)).unwrap().runtime.get_at(false, &mut probe);
        PlayerRuntime::dodge(
            runtime.entities.get(EntityIdx(0)).unwrap().runtime.attack
                + runtime.entities.get(EntityIdx(0)).unwrap().runtime.agility,
            runtime.entities.get(EntityIdx(1)).unwrap().runtime.defense
                + runtime.entities.get(EntityIdx(1)).unwrap().runtime.agility,
            &mut probe,
        )
    } {
        runtime.rng.next_u8();
    }
    let mut expected_rng = runtime.rng.clone();
    let atp0 = runtime.entities.get(EntityIdx(0)).unwrap().runtime.get_at(false, &mut expected_rng) * 1.149999976158142;
    let atp1 = runtime.entities.get(EntityIdx(0)).unwrap().runtime.get_at(false, &mut expected_rng) * 1.2000000476837158;
    let atp2 = runtime.entities.get(EntityIdx(0)).unwrap().runtime.get_at(false, &mut expected_rng) * 1.25;
    let atp = atp0.max(atp1).max(atp2);
    assert!(!PlayerRuntime::dodge(
        runtime.entities.get(EntityIdx(0)).unwrap().runtime.attack + runtime.entities.get(EntityIdx(0)).unwrap().runtime.agility,
        runtime.entities.get(EntityIdx(1)).unwrap().runtime.defense + runtime.entities.get(EntityIdx(1)).unwrap().runtime.agility,
        &mut expected_rng,
    ));
    let damage = (atp / (runtime.entities.get(EntityIdx(1)).unwrap().runtime.defense + 64) as f64).ceil() as i32;
    let mut updates = RunUpdates::new();

    runtime.drain_plain_builtin_skill_into(EntityIdx(0), prepared, &mut updates);

    assert_rng_state_eq(&runtime.rng, &expected_rng);
    assert_eq!(runtime.entities.get(EntityIdx(1)).unwrap().runtime.hp, 1_000_000 - damage);
    assert_eq!(
        updates.updates.iter().map(|update| update.message.as_ref()).collect::<Vec<_>>(),
        vec!["[0]发动[会心一击]", "[1]受到[2]点伤害[s_dmg160]"]
    );
}

#[test]
fn plain_fire_uses_builtin_static_dispatch_and_stacks_fire_mag() {
    let mut builder = ExtensionRegistryBuilder::default();
    let fire = builder
        .register_skill(
            "core",
            "fire",
            BuiltinActiveSkill::Fire.export_name(),
            TargetPolicy::Enemy,
            SkillPriority(0),
        )
        .expect("fire skill should register");
    let registry = builder.build();
    let mut runtime = CombatRuntime::from_template(PreparedCombatTemplate::with_registry(
        vec![
            PlayerTemplate::new(1, "caster", 0, 100, 3)
                .with_magic(1_000_000)
                .with_skill_loadout(SkillLoadout::from_skill_levels([(fire, 128)])),
            PlayerTemplate::new(2, "target", 1, 100_000, 3).with_def_res(0, 0),
        ],
        registry,
    ));

    let prepared = runtime
        .scan_plain_action_skill_probabilities(EntityIdx(0), false)
        .expect("fire should be selected");
    assert_eq!(prepared.selected.skill, BuiltinActiveSkill::Fire);
    assert_eq!(prepared.targets.as_slice(), &[EntityIdx(1)]);

    let mut expected_rng = runtime.rng.clone();
    let first_atp = runtime.entities.get(EntityIdx(0)).unwrap().runtime.get_at(true, &mut expected_rng) * 1.5;
    assert!(!PlayerRuntime::dodge(
        runtime.entities.get(EntityIdx(0)).unwrap().runtime.magic_accuracy(),
        runtime.entities.get(EntityIdx(1)).unwrap().runtime.magic_dodge(),
        &mut expected_rng,
    ));
    let first_damage = (first_atp / runtime.entities.get(EntityIdx(1)).unwrap().runtime.magic_defense() as f64).ceil() as i32;
    let mut updates = RunUpdates::new();

    runtime.drain_plain_builtin_skill_into(EntityIdx(0), prepared, &mut updates);

    assert_rng_state_eq(&runtime.rng, &expected_rng);
    assert_eq!(runtime.entities.get(EntityIdx(1)).unwrap().runtime.hp, 100_000 - first_damage);
    assert_eq!(
        runtime.entities.get(EntityIdx(1)).unwrap().states.fire_mag(PLAIN_FIRE_STATE_KEY),
        0.5
    );
    let expected_damage_update = RuntimeFrame::legacy_damage_update(0, 1, first_damage);
    assert_eq!(
        updates.updates.iter().map(|update| update.message.as_ref()).collect::<Vec<_>>(),
        vec!["[0]使用[火球术]", expected_damage_update.message.as_ref()]
    );
    assert_eq!(updates.updates[1].delay0, expected_damage_update.delay0);

    let mut expected_rng = runtime.rng.clone();
    let second_atp = runtime.entities.get(EntityIdx(0)).unwrap().runtime.get_at(true, &mut expected_rng) * 2.0;
    assert!(!PlayerRuntime::dodge(
        runtime.entities.get(EntityIdx(0)).unwrap().runtime.magic_accuracy(),
        runtime.entities.get(EntityIdx(1)).unwrap().runtime.magic_dodge(),
        &mut expected_rng,
    ));
    let second_damage = (second_atp / runtime.entities.get(EntityIdx(1)).unwrap().runtime.magic_defense() as f64).ceil() as i32;

    runtime.drain_plain_fire_skill_into(EntityIdx(0), EntityIdx(1), &mut updates);

    assert_rng_state_eq(&runtime.rng, &expected_rng);
    assert_eq!(
        runtime.entities.get(EntityIdx(1)).unwrap().runtime.hp,
        100_000 - first_damage - second_damage
    );
    assert_eq!(
        runtime.entities.get(EntityIdx(1)).unwrap().states.fire_mag(PLAIN_FIRE_STATE_KEY),
        1.0
    );
}

#[test]
fn plain_fire_lethal_damage_emits_knockout_replay() {
    let mut runtime = CombatRuntime::from_template(PreparedCombatTemplate::new(vec![
        PlayerTemplate::new(1, "caster", 0, 100, 3).with_magic(1_000_000),
        PlayerTemplate::new(2, "target", 1, 3, 3).with_def_res(0, 0),
    ]));
    let mut updates = RunUpdates::new();

    runtime.drain_plain_fire_skill_into(EntityIdx(0), EntityIdx(1), &mut updates);

    assert_eq!(runtime.entities.get(EntityIdx(1)).unwrap().runtime.hp, 0);
    assert!(!runtime.entities.get(EntityIdx(1)).unwrap().runtime.alive);
    assert_eq!(
        updates.updates.iter().map(|update| update.message.as_ref()).collect::<Vec<_>>(),
        vec!["[0]使用[火球术]", "[1]受到[2]点伤害", "\n", "[1]被击倒了"]
    );
    assert_eq!(updates.updates[3].score, 50);
}

/// 按 defend 构造注册了防御 hook 的 CombatRuntime，用于雷电决策测试。
fn runtime(defend: bool) -> CombatRuntime {
    let mut builder = ExtensionRegistryBuilder::default();
    let defend_id = builder
        .register_skill_with_hooks(
            "core",
            "defend",
            DEFAULT_CORE_DEFEND_SKILL_EXPORT,
            ProcMask::POST_DEFEND,
            TargetPolicy::None,
            SkillPriority(10),
        )
        .unwrap();
    let target = PlayerTemplate::new(2, "target", 1, 100_000, 3).with_def_res(0, 80).with_agility(40);
    let target = if defend {
        target.with_skill_loadout(SkillLoadout::from_skill_levels([(defend_id, 32)]))
    } else {
        target
    };
    let mut runtime = CombatRuntime::from_template(PreparedCombatTemplate::with_registry(
        vec![PlayerTemplate::new(1, "caster", 0, 100_000, 3).with_magic(10), target],
        builder.build(),
    ));
    runtime.control.set_passive_decision_mode(true);
    runtime
}

/// 构造一份 actor=1 的 evade PassiveDecision。
fn evade(activate: bool, success: bool) -> PassiveDecision {
    PassiveDecision {
        actor: 1,
        skill: "evade".into(),
        activate,
        success,
        target: None,
    }
}

#[test]
fn thunder_pauses_identify_cast_hit_and_previous_chance() {
    let mut previous_level = None;
    for hit in 1..=3 {
        let mut runtime = runtime(false);
        runtime.control.set_passive_decisions((1..hit).map(|_| evade(false, false)));
        let mut updates = RunUpdates::new();
        let paused = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            runtime.drain_plain_thunder_skill_into(EntityIdx(0), EntityIdx(1), &mut updates);
        }));
        assert!(paused.is_err());
        let request = runtime.control.pending_passive().unwrap();
        assert_eq!(request.skill, "evade");
        let context = runtime.control.thunder_context().unwrap();
        assert_eq!((context.id, context.attacker, context.target, context.hit), (1, 0, 1, hit));
        assert!(context.is_evade);
        assert_eq!(context.previous_level, previous_level);
        if let Some(level) = previous_level {
            assert!(request.level >= level);
        }
        previous_level = Some(request.level);
        let partial = runtime.control.take_pending_updates().unwrap();
        assert_eq!(
            partial.updates.iter().filter(|item| item.message.starts_with("[1]受到[2]点伤害")).count(),
            hit as usize - 1
        );
    }
}

#[test]
fn thunder_context_survives_defend_but_is_not_an_evade_request() {
    let mut runtime = runtime(true);
    runtime.control.set_passive_decisions([evade(false, false)]);
    let paused = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        runtime.drain_plain_thunder_skill_into(EntityIdx(0), EntityIdx(1), &mut RunUpdates::new());
    }));
    assert!(paused.is_err());
    assert_eq!(
        runtime.control.pending_passive().unwrap().skill,
        DEFAULT_CORE_DEFEND_SKILL_EXPORT
    );
    let context = runtime.control.thunder_context().unwrap();
    assert_eq!((context.id, context.hit), (1, 1));
    assert!(!context.is_evade);
}

#[test]
fn thunder_success_stops_later_hits_and_clears_context() {
    let mut runtime = runtime(false);
    runtime
        .control
        .set_passive_decisions([evade(false, false), evade(true, true), evade(false, false)]);
    let mut updates = RunUpdates::new();
    runtime.drain_plain_thunder_skill_into(EntityIdx(0), EntityIdx(1), &mut updates);
    assert!(runtime.control.thunder_context().is_none());
    assert_eq!(
        updates.updates.iter().filter(|item| item.message.starts_with("[1]受到[2]点伤害")).count(),
        1
    );
    assert!(runtime.control.next_passive_decision().is_some());
}
