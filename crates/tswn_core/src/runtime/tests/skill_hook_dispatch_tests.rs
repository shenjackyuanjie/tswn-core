use super::*;

#[test]
fn run_skill_hooks_dispatches_registered_skill_handlers() {
    let mut builder = ExtensionRegistryBuilder::default();
    let marker = builder
        .register_skill_with_hooks(
            "custom",
            "marker",
            "custom.marker",
            ProcMask::PRE_ACTION,
            TargetPolicy::Enemy,
            SkillPriority(0),
        )
        .expect("skill should register");
    let registry = builder.build();
    let mut runtime = CombatRuntime::from_template(PreparedCombatTemplate::with_registry(
        vec![PlayerTemplate::new(1, "left", 0, 10, 3).with_skills([marker])],
        registry,
    ));
    runtime.set_skill_handler(marker, skill_marks_update);

    let frame = runtime
        .run_skill_hooks(EntityIdx(0), ProcMask::PRE_ACTION)
        .expect("skill handler should emit update");

    assert_eq!(frame.updates.updates[0].message, "skill mark");
    assert_eq!(frame.updates.updates[0].score, marker.0 as i32);
}

#[test]
fn run_skill_hooks_exposes_controlled_rng_to_skill_handlers() {
    let mut builder = ExtensionRegistryBuilder::default();
    let skill = builder
        .register_skill_with_hooks(
            "custom",
            "rng-skill",
            "custom.rng_skill",
            ProcMask::PRE_ACTION,
            TargetPolicy::None,
            SkillPriority(0),
        )
        .expect("skill should register");
    let registry = builder.build();
    let mut runtime = CombatRuntime::from_template(PreparedCombatTemplate::with_registry(
        vec![PlayerTemplate::new(1, "left", 0, 10, 3).with_skills([skill])],
        registry,
    ));
    runtime.set_skill_handler(skill, skill_consumes_rng);
    let mut expected_rng = RC4::default();
    let expected_value = expected_rng.next_i32(10);
    let expected_byte = expected_rng.next_u8();

    let frame = runtime
        .run_skill_hooks(EntityIdx(0), ProcMask::PRE_ACTION)
        .expect("skill rng handler should emit update");

    assert_eq!(
        frame.updates.updates[0].message,
        format!("skill-rng:{expected_value}:{expected_byte}")
    );
    assert_eq!(frame.updates.updates[0].score, expected_value as i32);
    assert_eq!(runtime.rng.i, expected_rng.i);
    assert_eq!(runtime.rng.j, expected_rng.j);
    assert_eq!(runtime.rng.main_val, expected_rng.main_val);
}

#[test]
fn run_skill_hooks_flushes_nested_effects() {
    let mut builder = ExtensionRegistryBuilder::default();
    let skill = builder
        .register_skill_with_hooks(
            "custom",
            "damage",
            "custom.damage",
            ProcMask::PRE_ACTION,
            TargetPolicy::Enemy,
            SkillPriority(0),
        )
        .expect("skill should register");
    let registry = builder.build();
    let mut runtime = CombatRuntime::from_template(PreparedCombatTemplate::with_registry(
        vec![
            PlayerTemplate::new(1, "left", 0, 10, 3).with_skills([skill]),
            PlayerTemplate::new(2, "right", 1, 10, 3),
        ],
        registry,
    ));
    runtime.set_skill_handler(skill, skill_pushes_nested_damage);

    let frame = runtime
        .run_skill_hooks(EntityIdx(0), ProcMask::PRE_ACTION)
        .expect("nested damage should emit update");

    assert_eq!(runtime.entities.get(EntityIdx(1)).unwrap().runtime.hp, 8);
    assert_eq!(frame.updates.updates[0].message, "[0]攻击[1]");
    assert_eq!(frame.updates.updates[0].score, 2);
}

#[test]
fn run_skill_hooks_disperse_without_selected_target_noops() {
    let mut builder = ExtensionRegistryBuilder::default();
    let disperse = builder
        .register_skill_with_hooks(
            "core",
            "disperse",
            "core.disperse",
            ProcMask::PRE_ACTION,
            TargetPolicy::Enemy,
            SkillPriority(0),
        )
        .expect("disperse skill should register");
    let registry = builder.build();
    let mut runtime = CombatRuntime::from_template(PreparedCombatTemplate::with_registry(
        vec![
            PlayerTemplate::new(1, "left", 0, 10, 3).with_skills([disperse]),
            PlayerTemplate::new(2, "right", 1, 10, 3),
        ],
        registry,
    ));
    runtime.set_skill_handler(disperse, run_disperse_skill);

    let frame = runtime.run_skill_hooks(EntityIdx(0), ProcMask::PRE_ACTION);

    assert!(frame.is_none());
    assert_eq!(runtime.entities.get(EntityIdx(1)).unwrap().runtime.hp, 10);
}

#[test]
fn run_minimal_round_dispatches_pre_action_skill_before_attack() {
    let mut builder = ExtensionRegistryBuilder::default();
    let marker = builder
        .register_skill_with_hooks(
            "custom",
            "marker",
            "custom.marker",
            ProcMask::PRE_ACTION,
            TargetPolicy::Enemy,
            SkillPriority(0),
        )
        .expect("skill should register");
    let registry = builder.build();
    let mut runtime = CombatRuntime::from_template(PreparedCombatTemplate::with_registry(
        vec![
            PlayerTemplate::new(1, "left", 0, 10, 3).with_skills([marker]),
            PlayerTemplate::new(2, "right", 1, 10, 3),
        ],
        registry,
    ));
    runtime.set_skill_handler(marker, skill_marks_update);

    let outcome = runtime.run_minimal_round();
    let frame = outcome.frame.expect("skill plus attack should emit update");

    assert_eq!(frame.updates.updates.len(), 2);
    assert_eq!(frame.updates.updates[0].message, "skill mark");
    assert_eq!(frame.updates.updates[1].message, "[0]攻击[1]");
    assert_eq!(runtime.entities.get(EntityIdx(1)).unwrap().runtime.hp, 7);
}

#[test]
fn run_minimal_round_flushes_pre_action_skill_effect_before_attack() {
    let mut builder = ExtensionRegistryBuilder::default();
    let skill = builder
        .register_skill_with_hooks(
            "custom",
            "damage",
            "custom.damage",
            ProcMask::PRE_ACTION,
            TargetPolicy::Enemy,
            SkillPriority(0),
        )
        .expect("skill should register");
    let registry = builder.build();
    let mut runtime = CombatRuntime::from_template(PreparedCombatTemplate::with_registry(
        vec![
            PlayerTemplate::new(1, "left", 0, 10, 3).with_skills([skill]),
            PlayerTemplate::new(2, "right", 1, 10, 3),
        ],
        registry,
    ));
    runtime.set_skill_handler(skill, skill_pushes_nested_damage);

    let outcome = runtime.run_minimal_round();
    let frame = outcome.frame.expect("skill damage plus attack should emit update");

    assert_eq!(runtime.entities.get(EntityIdx(1)).unwrap().runtime.hp, 5);
    assert_eq!(frame.updates.updates.len(), 2);
    assert_eq!(frame.updates.updates[0].score, 2);
    assert_eq!(frame.updates.updates[1].score, 3);
}

#[test]
fn run_minimal_round_dispatches_damage_skill_hooks_around_attack() {
    let mut builder = ExtensionRegistryBuilder::default();
    let pre_damage = builder
        .register_skill_with_hooks(
            "custom",
            "pre-damage",
            "custom.pre_damage",
            ProcMask::PRE_DAMAGE,
            TargetPolicy::Enemy,
            SkillPriority(0),
        )
        .expect("pre-damage skill should register");
    let post_damage = builder
        .register_skill_with_hooks(
            "custom",
            "post-damage",
            "custom.post_damage",
            ProcMask::POST_DAMAGE,
            TargetPolicy::Enemy,
            SkillPriority(0),
        )
        .expect("post-damage skill should register");
    let registry = builder.build();
    let mut runtime = CombatRuntime::from_template(PreparedCombatTemplate::with_registry(
        vec![
            PlayerTemplate::new(1, "left", 0, 10, 3).with_skills([pre_damage, post_damage]),
            PlayerTemplate::new(2, "right", 1, 10, 3),
        ],
        registry,
    ));
    runtime.set_skill_handler(pre_damage, skill_marks_update);
    runtime.set_skill_handler(post_damage, skill_marks_update);

    let outcome = runtime.run_minimal_round();
    let frame = outcome.frame.expect("damage skill hooks plus attack should emit update");

    assert_eq!(frame.updates.updates.len(), 3);
    assert_eq!(frame.updates.updates[0].message, "skill mark");
    assert_eq!(frame.updates.updates[0].score, pre_damage.0 as i32);
    assert_eq!(frame.updates.updates[1].message, "[0]攻击[1]");
    assert_eq!(frame.updates.updates[2].message, "skill mark");
    assert_eq!(frame.updates.updates[2].score, post_damage.0 as i32);
    assert_eq!(runtime.entities.get(EntityIdx(1)).unwrap().runtime.hp, 7);
}

#[test]
fn run_minimal_round_dispatches_post_action_skill_before_state() {
    let mut builder = ExtensionRegistryBuilder::default();
    let skill = builder
        .register_skill_with_hooks(
            "custom",
            "post-action-skill",
            "custom.post_action_skill",
            ProcMask::POST_ACTION,
            TargetPolicy::Enemy,
            SkillPriority(0),
        )
        .expect("post-action skill should register");
    let state = builder
        .register_state(
            "custom",
            "post-action-state",
            "custom.post_action_state",
            ProcMask::POST_ACTION,
            SkillPriority(0),
        )
        .expect("post-action state should register");
    let registry = builder.build();
    let mut runtime = CombatRuntime::from_template(PreparedCombatTemplate::with_registry(
        vec![
            PlayerTemplate::new(1, "left", 0, 10, 3).with_skills([skill]),
            PlayerTemplate::new(2, "right", 1, 10, 3),
        ],
        registry,
    ));
    runtime.entities.get_mut(EntityIdx(0)).unwrap().states.add_entry(StateEntry {
        legacy_order_key: 55,
        extension_state_id: Some(state),
        hook_mask: ProcMask::POST_ACTION,
        priority: SkillPriority(0),
        registration_order: RegistrationOrder(0),
        payload: StatePayload::None,
    });
    runtime.set_skill_handler(skill, skill_marks_update);
    runtime.set_state_handler(state, state_marks_update);

    let outcome = runtime.run_minimal_round();
    let frame = outcome.frame.expect("post-action skill and state plus attack should emit update");

    assert_eq!(frame.updates.updates.len(), 3);
    assert_eq!(frame.updates.updates[0].message, "[0]攻击[1]");
    assert_eq!(frame.updates.updates[1].message, "skill mark");
    assert_eq!(frame.updates.updates[1].score, skill.0 as i32);
    assert_eq!(frame.updates.updates[2].message, "state mark");
    assert_eq!(frame.updates.updates[2].score, 55);
}

#[test]
fn run_minimal_round_dispatches_late_post_action_skill_after_state() {
    let mut builder = ExtensionRegistryBuilder::default();
    let early = builder
        .register_skill_with_hooks(
            "custom",
            "early-post-action",
            "custom.early_post_action",
            ProcMask::POST_ACTION,
            TargetPolicy::Enemy,
            SkillPriority(0),
        )
        .expect("early post-action skill should register");
    let late = builder
        .register_skill_with_hooks_and_post_action_phase(
            "custom",
            "late-post-action",
            "custom.late_post_action",
            ProcMask::POST_ACTION,
            TargetPolicy::Enemy,
            SkillPriority(0),
            SkillPostActionPhase::Late,
        )
        .expect("late post-action skill should register");
    let state = builder
        .register_state(
            "custom",
            "post-action-state",
            "custom.post_action_state",
            ProcMask::POST_ACTION,
            SkillPriority(0),
        )
        .expect("post-action state should register");
    let registry = builder.build();
    let mut runtime = CombatRuntime::from_template(PreparedCombatTemplate::with_registry(
        vec![
            PlayerTemplate::new(1, "left", 0, 10, 3).with_skills([late, early]),
            PlayerTemplate::new(2, "right", 1, 10, 3),
        ],
        registry,
    ));
    assert_eq!(state, StateId(0));
    runtime.set_skill_handler(early, |context, entry| {
        skill_marks_update(context, entry);
        context.push_nested(QueuedEffect::AddState {
            target: entry.owner,
            state: StateEntry {
                legacy_order_key: 55,
                extension_state_id: Some(StateId(0)),
                hook_mask: ProcMask::POST_ACTION,
                priority: SkillPriority(0),
                registration_order: RegistrationOrder(0),
                payload: StatePayload::None,
            },
        });
    });
    runtime.set_state_handler(state, |context, entry| {
        state_marks_update(context, entry);
        context.defer_owner_state_clear(entry.legacy_order_key).unwrap();
        assert!(context.owner().unwrap().states.entry(entry.legacy_order_key).is_some());
    });
    runtime.set_skill_handler(late, |context, entry| {
        assert!(context.owner().unwrap().states.entry(55).is_none());
        skill_marks_update(context, entry);
    });

    let outcome = runtime.run_minimal_round();
    let frame = outcome.frame.expect("post-action hooks plus attack should emit update");

    assert_eq!(
        frame
            .updates
            .updates
            .iter()
            .map(|update| (update.message.as_ref(), update.score))
            .collect::<Vec<_>>(),
        vec![
            ("[0]攻击[1]", 3),
            ("skill mark", early.0 as i32),
            ("[1]状态改变", 0),
            ("state mark", 55),
            ("skill mark", late.0 as i32),
        ]
    );
}

#[test]
fn post_action_merges_refresh_deferred_then_late_without_replaying_earlier_skills() {
    let mut builder = ExtensionRegistryBuilder::default();
    let mut register = |name: &str, phase| {
        builder
            .register_skill_with_hooks_and_post_action_phase(
                "custom",
                name,
                format!("custom.{name}"),
                ProcMask::POST_ACTION,
                TargetPolicy::None,
                SkillPriority(0),
                phase,
            )
            .unwrap()
    };
    let early = register("early", SkillPostActionPhase::Early);
    let deferred = register("deferred", SkillPostActionPhase::Early);
    let late = register("late", SkillPostActionPhase::Late);
    let loadout = |a, b, c| SkillLoadout::from_skill_levels([(early, a), (deferred, b), (late, c)]);
    let mut runtime = CombatRuntime::from_template(PreparedCombatTemplate::with_registry(
        vec![
            PlayerTemplate::new(1, "left", 0, 10, 3).with_skill_loadout(loadout(1, 0, 0)),
            PlayerTemplate::new(2, "right", 1, 10, 3).with_skill_loadout(loadout(0, 1, 0)),
            PlayerTemplate::new(3, "other", 1, 10, 3).with_skill_loadout(loadout(0, 0, 1)),
        ],
        builder.build(),
    ));
    // 早段吞噬启用唯一的中段技能；它再吞噬启用末段，两个效果都必须在当前阶段内结算。
    for skill in [early, deferred] {
        runtime.set_skill_handler(skill, |context, entry| {
            skill_marks_update(context, entry);
            context.push_nested(QueuedEffect::Merge {
                caster: entry.owner,
                target: EntityIdx(entry.fixed_lane as u32 + 1),
            });
        });
    }
    runtime.set_skill_handler(late, skill_marks_update);
    let frame = runtime.run_minimal_round().frame.unwrap();
    let marks: Vec<_> = frame
        .updates
        .updates
        .iter()
        .filter(|update| update.message == "skill mark")
        .map(|update| update.score)
        .collect();
    assert_eq!(marks, [early.0 as i32, deferred.0 as i32, late.0 as i32]);
}

#[test]
fn run_minimal_round_interleaves_merge_registered_post_action_skill_between_existing_and_future_states() {
    let mut builder = ExtensionRegistryBuilder::default();
    let initial_skill = builder
        .register_skill_with_hooks(
            "custom",
            "initial-post-action",
            "custom.initial_post_action",
            ProcMask::POST_ACTION,
            TargetPolicy::Enemy,
            SkillPriority(0),
        )
        .expect("initial post-action skill should register");
    let merged_skill = builder
        .register_skill_with_hooks(
            "custom",
            "merged-post-action",
            "custom.merged_post_action",
            ProcMask::POST_ACTION,
            TargetPolicy::Enemy,
            SkillPriority(0),
        )
        .expect("merged post-action skill should register");
    let existing_state = builder
        .register_state(
            "custom",
            "existing-post-action-state",
            "custom.existing_post_action_state",
            ProcMask::POST_ACTION,
            SkillPriority(0),
        )
        .expect("existing post-action state should register");
    let future_state = builder
        .register_state(
            "custom",
            "future-post-action-state",
            "custom.future_post_action_state",
            ProcMask::POST_ACTION,
            SkillPriority(0),
        )
        .expect("future post-action state should register");
    let registry = builder.build();
    let mut runtime = CombatRuntime::from_template(PreparedCombatTemplate::with_registry(
        vec![
            PlayerTemplate::new(1, "left", 0, 10, 3).with_skills([initial_skill, merged_skill]),
            PlayerTemplate::new(2, "right", 1, 10, 3),
        ],
        registry,
    ));
    {
        let owner = runtime.entities.get_mut(EntityIdx(0)).unwrap();
        owner.states.add_entry(StateEntry {
            legacy_order_key: 55,
            extension_state_id: Some(existing_state),
            hook_mask: ProcMask::POST_ACTION,
            priority: SkillPriority(0),
            registration_order: RegistrationOrder(0),
            payload: StatePayload::None,
        });
        // 先登记的大优先级状态仍须晚于吞噬技能。
        owner.states.add_entry(StateEntry {
            legacy_order_key: 77,
            extension_state_id: Some(existing_state),
            hook_mask: ProcMask::POST_ACTION,
            priority: SkillPriority(1),
            registration_order: RegistrationOrder(0),
            payload: StatePayload::None,
        });
        let state_cursor = owner.states.post_action_registration_cursor();
        owner.template.skills.register_post_action_after_states(1, state_cursor);
        owner.states.add_entry(StateEntry {
            legacy_order_key: 66,
            extension_state_id: Some(future_state),
            hook_mask: ProcMask::POST_ACTION,
            priority: SkillPriority(0),
            registration_order: RegistrationOrder(1),
            payload: StatePayload::None,
        });
        // 后登记的小优先级状态仍须早于相同登记位置的吞噬技能。
        owner.states.add_entry(StateEntry {
            legacy_order_key: 88,
            extension_state_id: Some(future_state),
            hook_mask: ProcMask::POST_ACTION,
            priority: SkillPriority(-1),
            registration_order: RegistrationOrder(1),
            payload: StatePayload::None,
        });
    }
    runtime.set_skill_handler(initial_skill, skill_marks_update);
    runtime.set_skill_handler(merged_skill, skill_marks_update);
    runtime.set_state_handler(existing_state, state_marks_update);
    runtime.set_state_handler(future_state, state_marks_update);

    let outcome = runtime.run_minimal_round();
    let frame = outcome.frame.expect("post-action hooks plus attack should emit update");

    assert_eq!(
        frame
            .updates
            .updates
            .iter()
            .map(|update| (update.message.as_ref(), update.score))
            .collect::<Vec<_>>(),
        vec![
            ("[0]攻击[1]", 3),
            ("skill mark", initial_skill.0 as i32),
            ("state mark", 88),
            ("state mark", 55),
            ("skill mark", merged_skill.0 as i32),
            ("state mark", 66),
            ("state mark", 77),
        ]
    );
}

#[test]
fn run_minimal_round_dispatches_post_action_state_after_attack() {
    let mut builder = ExtensionRegistryBuilder::default();
    let state = builder
        .register_state("custom", "marker", "custom.marker", ProcMask::POST_ACTION, SkillPriority(0))
        .expect("state should register");
    let registry = builder.build();
    let mut runtime = CombatRuntime::from_template(PreparedCombatTemplate::with_registry(
        vec![
            PlayerTemplate::new(1, "left", 0, 10, 3),
            PlayerTemplate::new(2, "right", 1, 10, 3),
        ],
        registry,
    ));
    runtime.entities.get_mut(EntityIdx(0)).unwrap().states.add_entry(StateEntry {
        legacy_order_key: 77,
        extension_state_id: Some(state),
        hook_mask: ProcMask::POST_ACTION,
        priority: SkillPriority(0),
        registration_order: RegistrationOrder(0),
        payload: StatePayload::None,
    });
    runtime.set_state_handler(state, state_marks_update);

    let outcome = runtime.run_minimal_round();
    let frame = outcome.frame.expect("attack plus state hook should emit update");

    assert_eq!(frame.updates.updates.len(), 2);
    assert_eq!(frame.updates.updates[0].message, "[0]攻击[1]");
    assert_eq!(frame.updates.updates[1].message, "state mark");
    assert_eq!(frame.updates.updates[1].score, 77);
    assert_eq!(runtime.entities.get(EntityIdx(1)).unwrap().runtime.hp, 7);
}

#[test]
fn run_minimal_round_flushes_post_action_state_effect_after_attack() {
    let mut builder = ExtensionRegistryBuilder::default();
    let state = builder
        .register_state("custom", "regen", "custom.regen", ProcMask::POST_ACTION, SkillPriority(0))
        .expect("state should register");
    let registry = builder.build();
    let mut runtime = CombatRuntime::from_template(PreparedCombatTemplate::with_registry(
        vec![
            PlayerTemplate::new(1, "left", 0, 10, 3),
            PlayerTemplate::new(2, "right", 1, 10, 3),
        ],
        registry,
    ));
    runtime.entities.get_mut(EntityIdx(0)).unwrap().runtime.hp = 4;
    runtime.entities.get_mut(EntityIdx(0)).unwrap().states.add_entry(StateEntry {
        legacy_order_key: 88,
        extension_state_id: Some(state),
        hook_mask: ProcMask::POST_ACTION,
        priority: SkillPriority(0),
        registration_order: RegistrationOrder(0),
        payload: StatePayload::None,
    });
    runtime.set_state_handler(state, state_pushes_nested_heal);

    let outcome = runtime.run_minimal_round();
    let frame = outcome.frame.expect("attack plus state heal should emit update");

    assert_eq!(runtime.entities.get(EntityIdx(0)).unwrap().runtime.hp, 6);
    assert_eq!(runtime.entities.get(EntityIdx(1)).unwrap().runtime.hp, 7);
    assert_eq!(frame.updates.updates.len(), 2);
    assert_eq!(frame.updates.updates[0].message, "[0]攻击[1]");
    assert_eq!(frame.updates.updates[1].message, "[1]回复体力[2]点");
    assert_eq!(frame.updates.updates[1].score, 2);
}

#[test]
fn run_minimal_round_dispatches_damage_state_hooks_around_attack() {
    let mut builder = ExtensionRegistryBuilder::default();
    let pre_damage = builder
        .register_state(
            "custom",
            "pre-damage",
            "custom.pre_damage",
            ProcMask::PRE_DAMAGE,
            SkillPriority(0),
        )
        .expect("pre-damage state should register");
    let post_damage = builder
        .register_state(
            "custom",
            "post-damage",
            "custom.post_damage",
            ProcMask::POST_DAMAGE,
            SkillPriority(0),
        )
        .expect("post-damage state should register");
    let registry = builder.build();
    let mut runtime = CombatRuntime::from_template(PreparedCombatTemplate::with_registry(
        vec![
            PlayerTemplate::new(1, "left", 0, 10, 3),
            PlayerTemplate::new(2, "right", 1, 10, 3),
        ],
        registry,
    ));
    {
        let store = &mut runtime.entities.get_mut(EntityIdx(0)).unwrap().states;
        store.add_entry(StateEntry {
            legacy_order_key: 11,
            extension_state_id: Some(pre_damage),
            hook_mask: ProcMask::PRE_DAMAGE,
            priority: SkillPriority(0),
            registration_order: RegistrationOrder(0),
            payload: StatePayload::None,
        });
        store.add_entry(StateEntry {
            legacy_order_key: 22,
            extension_state_id: Some(post_damage),
            hook_mask: ProcMask::POST_DAMAGE,
            priority: SkillPriority(0),
            registration_order: RegistrationOrder(1),
            payload: StatePayload::None,
        });
    }
    runtime.set_state_handler(pre_damage, state_marks_update);
    runtime.set_state_handler(post_damage, state_marks_update);

    let outcome = runtime.run_minimal_round();
    let frame = outcome.frame.expect("damage state hooks plus attack should emit update");

    assert_eq!(frame.updates.updates.len(), 3);
    assert_eq!(frame.updates.updates[0].message, "state mark");
    assert_eq!(frame.updates.updates[0].score, 11);
    assert_eq!(frame.updates.updates[1].message, "[0]攻击[1]");
    assert_eq!(frame.updates.updates[2].message, "state mark");
    assert_eq!(frame.updates.updates[2].score, 22);
    assert_eq!(runtime.entities.get(EntityIdx(1)).unwrap().runtime.hp, 7);
}

#[test]
fn run_minimal_round_flushes_post_damage_state_effect_before_post_action() {
    let mut builder = ExtensionRegistryBuilder::default();
    let post_damage = builder
        .register_state(
            "custom",
            "post-damage-regen",
            "custom.post_damage_regen",
            ProcMask::POST_DAMAGE,
            SkillPriority(0),
        )
        .expect("post-damage state should register");
    let post_action = builder
        .register_state(
            "custom",
            "post-action-marker",
            "custom.post_action_marker",
            ProcMask::POST_ACTION,
            SkillPriority(0),
        )
        .expect("post-action state should register");
    let registry = builder.build();
    let mut runtime = CombatRuntime::from_template(PreparedCombatTemplate::with_registry(
        vec![
            PlayerTemplate::new(1, "left", 0, 10, 3),
            PlayerTemplate::new(2, "right", 1, 10, 3),
        ],
        registry,
    ));
    runtime.entities.get_mut(EntityIdx(0)).unwrap().runtime.hp = 4;
    {
        let store = &mut runtime.entities.get_mut(EntityIdx(0)).unwrap().states;
        store.add_entry(StateEntry {
            legacy_order_key: 33,
            extension_state_id: Some(post_damage),
            hook_mask: ProcMask::POST_DAMAGE,
            priority: SkillPriority(0),
            registration_order: RegistrationOrder(0),
            payload: StatePayload::None,
        });
        store.add_entry(StateEntry {
            legacy_order_key: 44,
            extension_state_id: Some(post_action),
            hook_mask: ProcMask::POST_ACTION,
            priority: SkillPriority(0),
            registration_order: RegistrationOrder(1),
            payload: StatePayload::None,
        });
    }
    runtime.set_state_handler(post_damage, state_pushes_nested_heal);
    runtime.set_state_handler(post_action, state_marks_update);

    let outcome = runtime.run_minimal_round();
    let frame = outcome.frame.expect("post-damage effect plus post-action state should emit update");

    assert_eq!(runtime.entities.get(EntityIdx(0)).unwrap().runtime.hp, 6);
    assert_eq!(frame.updates.updates.len(), 3);
    assert_eq!(frame.updates.updates[0].message, "[0]攻击[1]");
    assert_eq!(frame.updates.updates[1].message, "[1]回复体力[2]点");
    assert_eq!(frame.updates.updates[2].message, "state mark");
    assert_eq!(frame.updates.updates[2].score, 44);
}

#[test]
fn damage_phases_dispatch_custom_skills_after_unprepared_loadout_replacement() {
    let mut builder = ExtensionRegistryBuilder::default();
    let pre = builder
        .register_skill_with_hooks(
            "custom",
            "before",
            "custom.before",
            ProcMask::PRE_DAMAGE,
            TargetPolicy::None,
            SkillPriority(0),
        )
        .unwrap();
    let post = builder
        .register_skill_with_hooks(
            "custom",
            "after",
            "custom.after",
            ProcMask::POST_DAMAGE,
            TargetPolicy::None,
            SkillPriority(0),
        )
        .unwrap();
    let mut runtime = CombatRuntime::from_template(PreparedCombatTemplate::with_registry(
        vec![
            PlayerTemplate::new(1, "left", 0, 100, 3),
            PlayerTemplate::new(2, "right", 1, 100, 3),
        ],
        builder.build(),
    ));
    runtime.entities.get_mut(EntityIdx(0)).unwrap().template.skills = SkillLoadout::from_skills([pre, post]);
    runtime.set_skill_handler(pre, skill_marks_update);
    runtime.set_skill_handler(post, skill_marks_update);
    let frame = runtime.run_minimal_round().frame.unwrap();
    let marks: Vec<_> = frame
        .updates
        .updates
        .iter()
        .filter(|update| update.message == "skill mark")
        .map(|update| update.score)
        .collect();
    assert_eq!(marks, vec![pre.0 as i32, post.0 as i32]);
}

#[test]
fn post_damage_snapshots_duplicate_reactions_before_nested_merge() {
    let mut builder = ExtensionRegistryBuilder::default();
    let mut register = |name: &str, export, hook| {
        builder
            .register_skill_with_hooks("test", name, export, hook, TargetPolicy::None, SkillPriority(0))
            .unwrap()
    };
    let share = register("share", DEFAULT_CORE_SUMMON_SHARE_DAMAGE_SKILL_EXPORT, ProcMask::NONE);
    let hide = register("hide", DEFAULT_CORE_HIDE_SKILL_EXPORT, ProcMask::NONE);
    let counter = register("counter", DEFAULT_CORE_COUNTER_SKILL_EXPORT, ProcMask::NONE);
    let die = register("revive", "test.revive", ProcMask::DIE);
    let assassinate = register("assassinate", BuiltinActiveSkill::Assassinate.export_name(), ProcMask::NONE);
    // 只有第二次隐匿能成功，去重或提前读取吞噬后的等级都会改变结果或随机游标。
    let (rng, level) = (0_u8..=u8::MAX)
        .find_map(|seed| {
            let rng = RC4::new(&[seed], 1);
            let mut rolls = rng.clone();
            let first = rolls.r63();
            let second = rolls.r63();
            (first > second).then_some((rng, first))
        })
        .unwrap();
    let skills = SkillLoadout::from_skill_levels([(share, 1), (hide, level), (counter, 0), (assassinate, 1)])
        .with_post_damage_order([3, 0, 1, 1])
        .with_post_action_after_states([(1, 1), (2, 1)]);
    let mut runtime = CombatRuntime::from_template(PreparedCombatTemplate::with_registry(
        vec![
            PlayerTemplate::new(1, "owner", 0, 5, 1).with_skills([die]),
            PlayerTemplate::new(2, "summon", 0, 100, 1).with_skill_loadout(skills),
            PlayerTemplate::new(3, "caster", 1, 100, 1),
            PlayerTemplate::new(4, "source", 1, 100, 1).with_skill_loadout(SkillLoadout::from_skill_levels([
                (share, 0),
                (hide, 256),
                (counter, 256),
            ])),
        ],
        builder.build(),
    ));
    runtime.rng = rng.clone();
    let summon = EntityIdx(1);
    let entity = runtime.entities.get_mut(summon).unwrap();
    let baseline = entity.template.skills.clone();
    entity.runtime.owner = EntityIdx(0);
    entity.runtime.assassinate = Some(AssassinateRuntime {
        fixed_lane: 3,
        target: EntityIdx(2),
        break_on_damage: true,
    });
    // 分摊触发主人的 DIE，复起并让使魔吞噬。外层受伤链应继续使用两次旧等级的隐匿，不追加反击。
    runtime.set_skill_handler(die, |context, entry| {
        context.reraise_owner(entry, 5).unwrap();
        context.push_nested(QueuedEffect::Merge {
            caster: EntityIdx(1),
            target: EntityIdx(3),
        });
    });
    let mut updates = RunUpdates::new();
    let mut expected_rng = runtime.rng.clone();
    expected_rng.r63();
    expected_rng.r63();
    runtime.drain_plain_post_damage_skill_chain_into(summon, 10, EntityIdx(2), &mut updates);
    let entity = runtime.entities.get(summon).unwrap();
    assert_eq!(entity.template.skills.levels(), &[1, 256, 256, 1]);
    // 潜行最先登记，按受伤优先级却应在隐匿之后才被识破。
    assert_eq!(updates.updates.last().unwrap().message, "[0]的[潜行]被识破");
    assert_eq!(entity.runtime.hide.unwrap().level, level);
    assert!(updates.on_update_end.is_empty());
    assert_rng_state_eq(&runtime.rng, &expected_rng);

    // 下一击读取吞噬后等级。第二次隐匿因已有状态跳过，不消费随机数，反击只登记一次。
    runtime.clear_plain_hide_before_action(summon);
    expected_rng.r63();
    expected_rng.r255();
    runtime.drain_plain_post_damage_skill_chain_into(summon, 2, EntityIdx(2), &mut updates);
    assert_eq!(runtime.entities.get(summon).unwrap().runtime.hide.unwrap().level, 256);
    assert_eq!(updates.on_update_end.as_slice(), &[1]);
    assert_rng_state_eq(&runtime.rng, &expected_rng);

    // 复位后再用旧随机流承受非致死的分摊，下一批不应沿用吞噬后的反击或隐匿等级。
    runtime.clear_plain_hide_before_action(summon);
    runtime
        .entities
        .get_mut(summon)
        .unwrap()
        .template
        .skills
        .reset_battle_fields_from(&baseline);
    runtime.rng = rng;
    let mut next = RunUpdates::new();
    runtime.drain_plain_post_damage_skill_chain_into(summon, 2, EntityIdx(2), &mut next);
    assert_eq!(runtime.entities.get(summon).unwrap().runtime.hide.unwrap().level, level);
    assert!(next.on_update_end.is_empty());
}

#[test]
fn post_damage_rebinds_same_skill_id_after_registry_replacement() {
    let registry = |export: &str| {
        let mut builder = ExtensionRegistryBuilder::default();
        builder
            .register_skill_with_hooks("test", "reaction", export, ProcMask::NONE, TargetPolicy::None, SkillPriority(0))
            .unwrap();
        builder.build()
    };
    let mut runtime = CombatRuntime::from_template(PreparedCombatTemplate::with_registry(
        vec![
            PlayerTemplate::new(1, "owner", 0, 1000, 1).with_skill_loadout(SkillLoadout::from_skill_levels([(SkillId(0), 256)])),
            PlayerTemplate::new(2, "enemy", 1, 1000, 1),
        ],
        registry(DEFAULT_CORE_COUNTER_SKILL_EXPORT),
    ));
    let mut updates = RunUpdates::new();
    let owner = EntityIdx(0);
    runtime.drain_plain_post_damage_skill_chain_into(owner, 1, EntityIdx(1), &mut updates);
    assert!(runtime.entities.get(owner).unwrap().runtime.counter.pending);
    runtime.registry = registry(DEFAULT_CORE_WEAPON_XUAN_YUE_COUNTER_SKILL_EXPORT);
    let before = runtime.rng.clone();
    runtime.drain_plain_update_end_into(&mut updates);
    // 新表已无普通反击槽，旧寄存器保持待发。再次受伤应走不掷骰的玄月分支。
    runtime.drain_plain_post_damage_skill_chain_into(owner, 1, EntityIdx(1), &mut updates);
    let actor = &runtime.entities.get(owner).unwrap().runtime;
    assert!(actor.counter.pending && actor.counter_xuan_yue.pending);
    assert_eq!(updates.on_update_end.as_slice(), &[0]);
    assert_rng_state_eq(&runtime.rng, &before);
}

#[test]
fn counter_reentry_obeys_fixed_slot_count_and_update_batch_limit() {
    let mut builder = ExtensionRegistryBuilder::default();
    let counter = builder
        .register_skill_with_hooks(
            "test",
            "counter",
            DEFAULT_CORE_COUNTER_SKILL_EXPORT,
            ProcMask::NONE,
            TargetPolicy::None,
            SkillPriority(0),
        )
        .unwrap();
    let retaliate = builder
        .register_skill_with_hooks(
            "test",
            "retaliate",
            "test.retaliate",
            ProcMask::PRE_DEFEND,
            TargetPolicy::None,
            SkillPriority(0),
        )
        .unwrap();
    let skills = SkillLoadout::from_skill_levels([(counter, 256), (counter, 0)])
        .with_active_order([])
        .with_post_damage_order([0]);
    let mut runtime = CombatRuntime::from_template(PreparedCombatTemplate::with_registry(
        vec![
            PlayerTemplate::new(1, "owner", 0, 1000, 1)
                .with_skill_loadout(skills)
                .with_magic_point(10000),
            PlayerTemplate::new(2, "target", 1, 1000, 1).with_skills([retaliate]),
        ],
        builder.build(),
    ));
    runtime.set_skill_handler(retaliate, |context, entry| {
        context.set_defend_atp(0.0);
        context.push_nested(QueuedEffect::Damage {
            caster: entry.owner,
            target: EntityIdx(0),
            amount: 1,
        });
    });
    let mut updates = RunUpdates::new();
    let owner = EntityIdx(0);
    runtime.drain_plain_post_damage_skill_chain_into(owner, 1, EntityIdx(1), &mut updates);
    updates.on_update_end.clear();
    // 每次反击被防御钩子打回一点伤害，重新挂起同批反击。第二个槽即使零级、未登记也要结算。
    runtime.run_plain_counter_update_end_into(owner, &mut updates);
    assert_eq!(runtime.entities.get(owner).unwrap().runtime.hp, 998);
    assert_eq!(updates.on_update_end.as_slice(), &[0, 0]);
    // 外部重装为单槽，队列每轮产生一条新登记，第 64 轮后仍保留下一批。
    runtime.entities.get_mut(owner).unwrap().template.skills = SkillLoadout::from_skill_levels([(counter, 256)]);
    updates.on_update_end.truncate(1);
    runtime.drain_plain_update_end_into(&mut updates);
    assert_eq!(runtime.entities.get(owner).unwrap().runtime.hp, 934);
    assert_eq!(updates.on_update_end.as_slice(), &[0]);
    assert!(runtime.entities.get(owner).unwrap().runtime.counter.pending);
}

/// 技能 hook：向 owner 入队一条同相位 AddState（PRE/POST_DAMAGE）。
fn damage_skill_adds_same_phase_state(context: &mut SkillContext<'_>, entry: &SkillHookPlanEntry) {
    context.push_nested(QueuedEffect::AddState {
        target: entry.owner,
        state: StateEntry {
            legacy_order_key: 77,
            extension_state_id: Some(StateId(0)),
            hook_mask: ProcMask::PRE_DAMAGE | ProcMask::POST_DAMAGE,
            priority: SkillPriority(0),
            registration_order: RegistrationOrder(0),
            payload: StatePayload::None,
        },
    });
}

#[test]
fn damage_phase_reads_state_mask_after_skill_adds_same_phase_state() {
    for hook in [ProcMask::PRE_DAMAGE, ProcMask::POST_DAMAGE] {
        let mut builder = ExtensionRegistryBuilder::default();
        let skill = builder
            .register_skill_with_hooks(
                "custom",
                "add-state",
                "custom.add_state",
                hook,
                TargetPolicy::None,
                SkillPriority(0),
            )
            .unwrap();
        let state = builder
            .register_state(
                "custom",
                "marker",
                "custom.marker",
                ProcMask::PRE_DAMAGE | ProcMask::POST_DAMAGE,
                SkillPriority(0),
            )
            .unwrap();
        assert_eq!(state, StateId(0));
        let mut runtime = CombatRuntime::from_template(PreparedCombatTemplate::with_registry(
            vec![
                PlayerTemplate::new(1, "left", 0, 100, 3).with_skills([skill]),
                PlayerTemplate::new(2, "right", 1, 100, 3),
            ],
            builder.build(),
        ));
        runtime.set_skill_handler(skill, damage_skill_adds_same_phase_state);
        runtime.set_state_handler(state, state_marks_update);
        let frame = runtime.run_minimal_round().frame.unwrap();
        let marks: Vec<_> = frame.updates.updates.iter().filter(|update| update.message == "state mark").collect();
        assert_eq!(marks.len(), if hook == ProcMask::PRE_DAMAGE { 2 } else { 1 });
        assert!(marks.iter().all(|update| update.score == 77));
    }
}
