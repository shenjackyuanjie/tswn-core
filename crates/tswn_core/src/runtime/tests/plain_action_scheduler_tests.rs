//! 行动调度：pre-action 隐藏/刺杀、合并恢复与狂暴 pacing；含终局回合裁剪。
use super::*;

/// 构造注册了暗杀等 pre-action 技能的 CombatRuntime，初始行动顺序由 pre_action_order 指定。
fn pre_action_runtime(pre_action_order: [usize; 2]) -> CombatRuntime {
    let mut builder = ExtensionRegistryBuilder::default();
    let assassinate = builder
        .register_skill(
            "core",
            "assassinate",
            BuiltinActiveSkill::Assassinate.export_name(),
            TargetPolicy::Enemy,
            SkillPriority(21),
        )
        .expect("assassinate skill should register");
    let hide = builder
        .register_skill(
            "core",
            "hide",
            DEFAULT_CORE_HIDE_SKILL_EXPORT,
            TargetPolicy::None,
            SkillPriority(34),
        )
        .expect("hide skill should register");
    let registry = builder.build();
    let loadout = SkillLoadout::from_skill_levels([(assassinate, 64), (hide, 64)]).with_pre_action_order(pre_action_order);
    let mut runtime = CombatRuntime::from_template(PreparedCombatTemplate::with_registry(
        vec![
            PlayerTemplate::new(1, "caster", 0, 100, 3).with_skill_loadout(loadout),
            PlayerTemplate::new(2, "target", 1, 100, 3),
        ],
        registry,
    ));
    runtime.entities.get_mut(EntityIdx(0)).unwrap().runtime.assassinate = Some(AssassinateRuntime {
        fixed_lane: 0,
        target: EntityIdx(1),
        break_on_damage: true,
    });
    runtime
}

#[test]
fn activating_a_zero_level_skill_preserves_action_order_and_rng_after_reset() {
    let registry = default_custom_runtime_import_config().unwrap().registry;
    let fire = registry.skill_id_by_export_name(BuiltinActiveSkill::Fire.export_name()).unwrap();
    let ice = registry.skill_id_by_export_name(BuiltinActiveSkill::Ice.export_name()).unwrap();
    let mut runtime = CombatRuntime::from_template(PreparedCombatTemplate::with_registry(
        vec![
            PlayerTemplate::new(1, "caster", 0, 100, 3)
                .with_skill_loadout(SkillLoadout::from_skill_levels([(fire, 0), (ice, 128)])),
            PlayerTemplate::new(2, "enemy", 1, 100, 3),
        ],
        registry,
    ));
    let actor = EntityIdx(0);
    let baseline = runtime.entities.get(actor).unwrap().template.skills.clone();
    let initial_rng = runtime.rng.clone();
    let first = runtime.scan_plain_action_skill_probabilities(actor, false).unwrap();
    assert_eq!(first.selected.skill, BuiltinActiveSkill::Ice);
    let after_ice = runtime.rng.clone();

    // 运行期把第一槽从零级升起，必须优先于第二槽参与抽样。
    assert!(runtime.entities.get_mut(actor).unwrap().template.skills.set_level_at(0, 128));
    let enabled = runtime.scan_plain_action_skill_probabilities(actor, false).unwrap();
    assert_eq!(enabled.selected.skill, BuiltinActiveSkill::Fire);
    runtime
        .entities
        .get_mut(actor)
        .unwrap()
        .template
        .skills
        .reset_battle_fields_from(&baseline);
    runtime.rng = initial_rng;
    assert_eq!(runtime.scan_plain_action_skill_probabilities(actor, false), Some(first));
    assert_rng_state_eq(&runtime.rng, &after_ice);
}

#[test]
fn plain_pre_action_hide_before_assassinate_keeps_forced_backstab() {
    let mut runtime = pre_action_runtime([1, 0]);

    let outcome = runtime.run_plain_skill_pre_action_accumulator(EntityIdx(0));

    assert_eq!(
        outcome.forced_skill.unwrap().selected,
        SelectedBuiltinSkill {
            skill: BuiltinActiveSkill::Assassinate,
            fixed_lane: 0,
        }
    );
    assert!(!outcome.clear_forced_action);
}

#[test]
fn plain_pre_action_late_hide_clears_forced_backstab_without_dropping_pending() {
    let mut runtime = pre_action_runtime([0, 1]);

    let outcome = runtime.run_plain_skill_pre_action_accumulator(EntityIdx(0));

    assert!(outcome.forced_skill.is_none());
    assert!(!outcome.clear_forced_action);
    assert!(runtime.entities.get(EntityIdx(0)).unwrap().runtime.assassinate.is_some());
}

#[test]
fn plain_pending_assassinate_can_be_selected_normally_after_late_hide_clears_forced() {
    let mut runtime = pre_action_runtime([0, 1]);
    assert!(runtime.entities.get_mut(EntityIdx(0)).unwrap().template.skills.set_level_at(0, 128));
    let pre_action = runtime.run_plain_skill_pre_action_accumulator(EntityIdx(0));
    assert!(pre_action.forced_skill.is_none());

    let prepared = runtime
        .scan_plain_action_skill_probabilities(EntityIdx(0), false)
        .expect("pending assassinate should remain eligible in the normal skill scan");

    assert_eq!(prepared.selected.skill, BuiltinActiveSkill::Assassinate);
    assert!(prepared.targets.is_empty());
    let mut updates = RunUpdates::new();
    runtime.drain_plain_builtin_skill_into(EntityIdx(0), prepared, &mut updates);
    assert_eq!(updates.updates[0].message.as_ref(), "[0]发动[背刺]");
    assert!(runtime.entities.get(EntityIdx(0)).unwrap().runtime.assassinate.is_none());
}

#[test]
fn plain_merge_restores_newly_enabled_hide_pre_action_lane() {
    let mut builder = ExtensionRegistryBuilder::default();
    let hide = builder
        .register_skill(
            "core",
            "hide",
            DEFAULT_CORE_HIDE_SKILL_EXPORT,
            TargetPolicy::None,
            SkillPriority(34),
        )
        .expect("hide skill should register");
    let registry = builder.build();
    let mut runtime = CombatRuntime::from_template(PreparedCombatTemplate::with_registry(
        vec![
            PlayerTemplate::new(1, "owner", 0, 100, 3)
                .with_skill_loadout(SkillLoadout::from_skill_levels([(hide, 0)]).with_pre_action_order([])),
            PlayerTemplate::new(2, "target", 1, 100, 3)
                .with_skill_loadout(SkillLoadout::from_skill_levels([(hide, 64)]).with_pre_action_order([0])),
        ],
        registry,
    ));
    let mut updates = RunUpdates::new();

    assert!(runtime.apply_plain_merge_into(EntityIdx(0), EntityIdx(1), &mut updates));

    let owner = runtime.entities.get_mut(EntityIdx(0)).unwrap();
    assert_eq!(owner.template.skills.level_at(0), Some(64));
    assert_eq!(owner.template.skills.pre_action_order(), &[0]);
    owner.states.add_entry(StateEntry::berserk(PLAIN_BERSERK_STATE_KEY, 2));
    let outcome = runtime.run_plain_skill_pre_action_accumulator(EntityIdx(0));
    assert!(outcome.forced_skill.is_none());
    // 隐匿的 pre-action 是否置 clear_forced_action 由 hide_berserk_compat 决定。
    assert_eq!(outcome.clear_forced_action, !cfg!(feature = "hide_berserk_compat"));
}

#[test]
fn plain_skill_only_merge_refreshes_pending_haste_multiplier() {
    let mut builder = ExtensionRegistryBuilder::default();
    let merged_skill = builder
        .register_skill("test", "merged", "test.skill.merged", TargetPolicy::None, SkillPriority(10))
        .expect("merged skill should register");
    let haste = builder
        .register_state(
            "core",
            "haste",
            DEFAULT_CORE_HASTE_STATE_EXPORT,
            ProcMask::POST_ACTION,
            SkillPriority(210),
        )
        .expect("haste state should register");
    let registry = builder.build();
    let mut runtime = CombatRuntime::from_template(PreparedCombatTemplate::with_registry(
        vec![
            PlayerTemplate::new(1, "owner", 0, 100, 3)
                .with_speed(100)
                .with_skill_loadout(SkillLoadout::from_skill_levels([(merged_skill, 0)])),
            PlayerTemplate::new(2, "target", 1, 100, 3).with_skill_loadout(SkillLoadout::from_skill_levels([(merged_skill, 64)])),
        ],
        registry,
    ));
    runtime
        .entities
        .get_mut(EntityIdx(0))
        .unwrap()
        .states
        .add_entry(StateEntry::haste_with_effective_faster(77, haste, 4, 2, 9, SkillPriority(210)));
    let mut updates = RunUpdates::new();

    assert!(runtime.apply_plain_merge_into(EntityIdx(0), EntityIdx(1), &mut updates));

    let owner = runtime.entities.get(EntityIdx(0)).unwrap();
    assert_eq!(owner.template.skills.level_at(0), Some(64));
    assert_eq!(
        owner.states.entry(77).and_then(StateEntry::haste_runtime_value),
        Some((4, 4, 9))
    );
    assert_eq!(owner.effective_speed(), 400);
}

#[test]
fn plain_merge_restores_hide_pre_action_for_minion_lane() {
    let mut builder = ExtensionRegistryBuilder::default();
    let minion_kind = builder
        .register_player_kind_with_policies(
            "core",
            "clone",
            DEFAULT_CORE_CLONE_KIND_EXPORT,
            PlayerKindFlags::MINION,
            PlayerKindPolicies::default(),
        )
        .expect("clone kind should register");
    let hide = builder
        .register_skill(
            "core",
            "hide",
            DEFAULT_CORE_HIDE_SKILL_EXPORT,
            TargetPolicy::None,
            SkillPriority(34),
        )
        .expect("hide skill should register");
    let registry = builder.build();
    let mut runtime = CombatRuntime::from_template(PreparedCombatTemplate::with_registry(
        vec![
            PlayerTemplate::new(1, "owner", 0, 100, 3),
            PlayerTemplate::with_kind(2, "owner?0", minion_kind, 0, 100, 3)
                .with_skill_loadout(SkillLoadout::from_skill_levels([(hide, 0)]).with_pre_action_order([])),
            PlayerTemplate::new(3, "target", 1, 100, 3)
                .with_skill_loadout(SkillLoadout::from_skill_levels([(hide, 64)]).with_pre_action_order([0])),
        ],
        registry,
    ));
    let minion = EntityIdx(1);
    runtime.entities.get_mut(minion).unwrap().runtime.owner = EntityIdx(0);
    runtime.entities.get_mut(minion).unwrap().runtime.root_owner = EntityIdx(0);
    let mut updates = RunUpdates::new();

    assert!(runtime.apply_plain_merge_into(minion, EntityIdx(2), &mut updates));

    let minion_entity = runtime.entities.get(minion).unwrap();
    assert_eq!(minion_entity.template.skills.level_at(0), Some(64));
    assert_eq!(minion_entity.template.skills.pre_action_order(), &[0]);
    runtime
        .entities
        .get_mut(minion)
        .unwrap()
        .states
        .add_entry(StateEntry::berserk(PLAIN_BERSERK_STATE_KEY, 2));
    let outcome = runtime.run_plain_skill_pre_action_accumulator(minion);
    // 默认上游语义下隐匿会置 clear_forced_action；`hide_berserk_compat` 打开后不会。
    assert_eq!(outcome.clear_forced_action, !cfg!(feature = "hide_berserk_compat"));
}

#[test]
fn plain_clone_rebuild_drops_runtime_merge_hide_pre_action_when_level_clamps_to_zero() {
    let mut builder = ExtensionRegistryBuilder::default();
    let hide = builder
        .register_skill(
            "core",
            "hide",
            DEFAULT_CORE_HIDE_SKILL_EXPORT,
            TargetPolicy::None,
            SkillPriority(34),
        )
        .expect("hide skill should register");
    let registry = builder.build();
    let mut runtime = CombatRuntime::from_template(PreparedCombatTemplate::with_registry(
        vec![
            PlayerTemplate::new(1, "owner", 0, 100, 3)
                .with_skill_loadout(SkillLoadout::from_skill_levels([(hide, 0)]).with_pre_action_order([])),
            PlayerTemplate::new(2, "target", 1, 100, 3)
                .with_skill_loadout(SkillLoadout::from_skill_levels([(hide, 64)]).with_pre_action_order([0])),
        ],
        registry,
    ));
    let mut updates = RunUpdates::new();

    assert!(runtime.apply_plain_merge_into(EntityIdx(0), EntityIdx(1), &mut updates));
    let owner_skills = &runtime.entities.get(EntityIdx(0)).unwrap().template.skills;
    assert_eq!(owner_skills.level_at(0), Some(64));
    assert_eq!(owner_skills.pre_action_order(), &[0]);

    let clone_skills = owner_skills.rebuilt_for_clone();

    assert_eq!(clone_skills.level_at(0), Some(0));
    assert!(clone_skills.pre_action_order().is_empty());
}

#[test]
fn idle_ticks_count_dead_roster_members_but_skip_dead_and_empty_slots() {
    let mut runtime = CombatRuntime::from_template(PreparedCombatTemplate::new(vec![
        PlayerTemplate::new(1, "left", 0, 100, 3).with_speed(1),
        PlayerTemplate::new(2, "dead", 1, 100, 3).with_speed(1),
        PlayerTemplate::new(3, "right", 1, 100, 3).with_speed(1),
    ]));
    runtime.entities.get_mut(EntityIdx(1)).unwrap().runtime.alive = false;
    runtime.world.append_round_actor(EntityIdx(99));
    let mut expected = runtime.rng.clone();
    let mut points = [0, 0];
    for tick in 0..12 {
        points[tick % 2] += i32::from(expected.next_u8() & 3);
    }
    let outcome = runtime.run_minimal_round_once().unwrap();
    assert!(outcome.action.is_none() && outcome.frame.is_none());
    assert_eq!(runtime.round, 1);
    assert_eq!(runtime.world.round_position(), 2);
    assert_eq!(
        runtime.entities.get(EntityIdx(0)).unwrap().runtime.move_state.speed_points,
        points[0]
    );
    assert_eq!(
        runtime.entities.get(EntityIdx(2)).unwrap().runtime.move_state.speed_points,
        points[1]
    );
    assert_rng_state_eq(&runtime.rng, &expected);
}

#[test]
fn thaw_batches_keep_round_rng_and_action_trace_with_or_without_frames() {
    for saved in [MOVE_POINT_THRESHOLD, MOVE_POINT_THRESHOLD + 1] {
        let mut captured = CombatRuntime::from_template(PreparedCombatTemplate::new(vec![
            PlayerTemplate::new(1, "frozen", 0, 100, 3).with_speed(50).with_speed_points(saved),
            PlayerTemplate::new(2, "other", 1, 100, 3).with_speed(1),
        ]));
        captured
            .entities
            .get_mut(EntityIdx(0))
            .unwrap()
            .states
            .add_entry(StateEntry::ice(PLAIN_ICE_STATE_KEY, 0));
        while captured.rng.peek_next_u8() & 3 == 0 {
            captured.rng.next_u8();
        }
        #[cfg(not(feature = "no_debug"))]
        captured.enable_trace();
        let mut batch = captured.clone();
        let mut after_tick = captured.rng.clone();
        after_tick.next_u8();
        let outcome = captured.run_minimal_round_once().unwrap();
        assert_eq!(batch.run_active_round_no_capture(), outcome.winner_team);
        assert_eq!(captured.round, 1);
        assert_eq!(batch.round, captured.round);
        assert_eq!(batch.entities, captured.entities);
        assert_eq!(batch.world, captured.world);
        assert_rng_state_eq(&batch.rng, &captured.rng);
        assert_eq!(outcome.action.is_some(), saved > MOVE_POINT_THRESHOLD);
        let events = outcome.frame.unwrap().updates.updates;
        assert_eq!(events[0].update_type, crate::runtime::update::UpdateType::NextLine);
        assert_eq!(events[1].message, "[1]从[冰冻]中解除");
        if saved == MOVE_POINT_THRESHOLD {
            assert_eq!(events.len(), 2);
            assert_rng_state_eq(&captured.rng, &after_tick);
        }
        #[cfg(not(feature = "no_debug"))]
        {
            assert_eq!(batch.trace().unwrap().actions, captured.trace().unwrap().actions);
            assert!(batch.trace().unwrap().frames.is_empty());
            assert_eq!(captured.trace().unwrap().frames.len(), 1);
        }
    }
}

#[test]
fn plain_frozen_actor_threshold_action_skips_mp_gate_and_visible_action() {
    let mut runtime = CombatRuntime::from_template(PreparedCombatTemplate::new(vec![
        PlayerTemplate::new(1, "frozen", 0, 100, 3).with_speed(600).with_magic_point(80),
        PlayerTemplate::new(2, "target", 1, 100, 3).with_speed(1),
    ]));
    let actor = EntityIdx(0);
    runtime
        .entities
        .get_mut(actor)
        .unwrap()
        .states
        .add_entry(StateEntry::ice(PLAIN_ICE_STATE_KEY, 1024));
    runtime.entities.get_mut(actor).unwrap().runtime.move_state.speed_points = crate::runtime::MOVE_POINT_THRESHOLD + 1;

    let outcome = runtime.run_minimal_round_once();

    assert!(outcome.is_none());
    let actor = runtime.entities.get(actor).unwrap();
    assert_eq!(actor.runtime.magic_point, 80);
    assert_eq!(actor.runtime.move_state.speed_points, 1);
    assert!(actor.states.is_frozen());
    assert_eq!(runtime.rng.i, 2);
}

#[test]
fn paused_forced_action_distinguishes_berserk_from_pre_action_cancellation() {
    let actor = EntityIdx(0);
    for cancellation in ["none", "hide", "invalid_assassinate"] {
        let mut runtime = pre_action_runtime([0, 1]);
        let entity = runtime.entities.get_mut(actor).unwrap();
        entity.states.add_entry(StateEntry::berserk(PLAIN_BERSERK_STATE_KEY, 2));
        match cancellation {
            "hide" => entity.runtime.assassinate = None,
            "invalid_assassinate" => {
                entity.template.skills.remove_pre_action_lane(1);
                entity.runtime.assassinate.as_mut().unwrap().target = EntityIdx(999);
            }
            _ => {
                entity.template.skills.remove_pre_action_lane(0);
                entity.template.skills.remove_pre_action_lane(1);
                entity.runtime.assassinate = None;
            }
        }
        let pre_action = runtime.run_plain_skill_pre_action_accumulator(actor);
        assert!(pre_action.forced_skill.is_none());
        // 默认保持上游语义（隐匿也会取消强制行动）；`hide_berserk_compat` 打开后只有
        // 无效潜行目标才会取消。
        let cancels_forced_action = if cfg!(feature = "hide_berserk_compat") {
            cancellation == "invalid_assassinate"
        } else {
            cancellation != "none"
        };
        assert_eq!(pre_action.clear_forced_action, cancels_forced_action);
        assert!(runtime.has_plain_berserk_state(actor));
        let mut automatic = runtime.clone();
        runtime.set_controlled_team(Some(0));
        let before = runtime.rng.clone();
        assert_eq!(runtime.prepare_plain_action(actor, false, pre_action.clone()), None);
        assert_eq!(runtime.awaiting_actor(), Some(0));
        let forced = (!cancels_forced_action).then_some(ForcedAction::Berserk);
        for _ in 0..3 {
            assert_eq!(runtime.control.awaiting_forced_action(), forced);
            assert_rng_state_eq(&runtime.rng, &before);
        }
        assert_eq!(runtime.take_awaiting_actor(), Some(0));
        assert_eq!(runtime.control.awaiting_forced_action(), None);

        // basic 仍只为真正狂暴消费节奏；取消强制后必须允许真正的手动攻击。
        runtime.queue_planned_action(PlannedAction {
            target_team: None,
            actor: 0,
            skill: PlannedSkill::BasicAttack,
            magic_cost: Some(0),
            potion: 0,
        });
        let prepared = runtime.prepare_plain_action(actor, false, pre_action.clone()).unwrap();
        assert_eq!(runtime.planned_actions_pending(), 0);
        assert_eq!(runtime.awaiting_actor(), None);
        assert_eq!(runtime.control.awaiting_forced_action(), None);
        if forced.is_some() {
            assert!(matches!(prepared, PreparedPlainAction::ForcedAttack { .. }));
            let auto = automatic.prepare_plain_action(actor, false, pre_action).unwrap();
            assert_eq!(auto, prepared);
            assert_rng_state_eq(&runtime.rng, &automatic.rng);
        } else {
            assert!(matches!(prepared, PreparedPlainAction::BasicAttack { use_magic: false, .. }));
        }
    }
}

#[test]
fn berserk_automatic_and_controlled_pacing_keep_full_round_and_rng_identical() {
    let mut automatic = CombatRuntime::from_template(PreparedCombatTemplate::new(vec![
        PlayerTemplate::new(1, "berserk", 0, 1000, 3).with_speed(600),
        PlayerTemplate::new(2, "target", 1, 1000, 3).with_speed(1),
    ]));
    let actor = automatic.entities.get_mut(EntityIdx(0)).unwrap();
    actor.states.add_entry(StateEntry::berserk(PLAIN_BERSERK_STATE_KEY, 2));
    actor.runtime.move_state.speed_points = MOVE_POINT_THRESHOLD + 1;
    let mut controlled = automatic.clone();
    controlled.set_controlled_team(Some(0));
    controlled.queue_planned_action(PlannedAction {
        target_team: None,
        actor: 0,
        skill: PlannedSkill::BasicAttack,
        magic_cost: Some(0),
        potion: 0,
    });
    let expected = automatic.run_minimal_round_once().unwrap();
    let actual = controlled.run_minimal_round_once().unwrap();
    assert_eq!(actual.action, expected.action);
    assert_eq!(
        format!("{:?}", actual.frame.unwrap().updates.updates),
        format!("{:?}", expected.frame.unwrap().updates.updates)
    );
    assert_eq!(actual.winner_team, expected.winner_team);
    assert_rng_state_eq(&controlled.rng, &automatic.rng);
    assert_eq!(
        controlled.entities.get(EntityIdx(0)).unwrap().states,
        automatic.entities.get(EntityIdx(0)).unwrap().states
    );
    assert_eq!(controlled.planned_actions_pending(), 0);
    assert_eq!(controlled.awaiting_actor(), None);
    assert_eq!(controlled.control.awaiting_forced_action(), None);
}

#[test]
fn plain_hide_berserk_forced_action_follows_compat_feature() {
    let mut builder = ExtensionRegistryBuilder::default();
    let hide = builder
        .register_skill(
            "core",
            "hide",
            DEFAULT_CORE_HIDE_SKILL_EXPORT,
            TargetPolicy::None,
            SkillPriority(34),
        )
        .expect("hide skill should register");
    let registry = builder.build();
    let loadout = SkillLoadout::from_skill_levels([(hide, 64)]).with_pre_action_order([0]);
    let mut runtime = CombatRuntime::from_template(PreparedCombatTemplate::with_registry(
        vec![
            PlayerTemplate::new(1, "owner", 0, 100, 3).with_skill_loadout(loadout),
            PlayerTemplate::new(2, "target", 1, 100, 3),
        ],
        registry,
    ));
    runtime
        .entities
        .get_mut(EntityIdx(0))
        .unwrap()
        .states
        .add_entry(StateEntry::berserk(PLAIN_BERSERK_STATE_KEY, 4));

    let outcome = runtime.run_plain_skill_pre_action_accumulator(EntityIdx(0));
    assert!(outcome.forced_skill.is_none());
    // 默认保持上游语义（隐匿会取消强制行动）；`hide_berserk_compat` 打开后不再取消。
    let cancels = !cfg!(feature = "hide_berserk_compat");
    assert_eq!(
        outcome.clear_forced_action, cancels,
        "隐匿是否取消强制行动由 hide_berserk_compat 决定"
    );

    if cfg!(feature = "hide_berserk_compat") {
        let prepared = runtime.prepare_plain_action(EntityIdx(0), false, outcome);
        assert!(
            matches!(prepared, Some(PreparedPlainAction::ForcedAttack { .. })),
            "开启 hide_berserk_compat 后仍应执行强制攻击，实际为 {prepared:?}"
        );
    }
}

#[test]
fn terminal_charmed_self_kill_stops_before_recovery_and_batch_end() {
    for (raw, expected_rng) in [
        ("yuri@!\n\nd", (223, 80)),
        ("yuri@!\n\nconan@!", (142, 114)),
        ("mosquito@!\n\nyuri@!", (151, 2)),
    ] {
        let mut runner = RuntimeRunner::new_from_namerena_raw(raw.to_owned()).unwrap();
        let terminal = (0..128).map(|_| runner.run_round()).find(|r| r.winner_team.is_some()).unwrap();
        let actor = terminal.action.unwrap().actor;
        assert_eq!(runner.runtime.entities.get(actor).unwrap().runtime.hp, 0, "{raw}");
        assert_eq!((runner.runtime.rng.i, runner.runtime.rng.j), expected_rng, "{raw}");
    }
}

#[test]
fn terminal_plain_action_skips_recover_newline_and_post_action_chain() {
    let mut builder = ExtensionRegistryBuilder::default();
    let post_action_state = builder
        .register_state(
            "custom",
            "terminal-post-action",
            "custom.terminal_post_action",
            ProcMask::POST_ACTION,
            SkillPriority(0),
        )
        .expect("post-action state should register");
    let registry = builder.build();
    let mut runtime = CombatRuntime::from_template(PreparedCombatTemplate::with_registry(
        vec![
            PlayerTemplate::new(1, "killer", 0, 100, 100)
                .with_speed(1)
                .with_speed_points(crate::runtime::MOVE_POINT_THRESHOLD + 1)
                .with_magic_point(0)
                .with_wisdom(255),
            PlayerTemplate::new(2, "last-enemy", 1, 1, 1).with_speed(1),
        ],
        registry,
    ));
    runtime.set_state_handler(post_action_state, state_consumes_rng);
    assert!(runtime.entities.get_mut(EntityIdx(0)).unwrap().states.add_entry(StateEntry {
        legacy_order_key: 1,
        extension_state_id: Some(post_action_state),
        hook_mask: ProcMask::POST_ACTION,
        priority: SkillPriority(0),
        registration_order: RegistrationOrder(0),
        payload: StatePayload::None,
    }));

    let outcome = runtime.run_minimal_round();

    assert_eq!(outcome.winner_team, Some(0));
    assert_eq!(runtime.entities.get(EntityIdx(0)).unwrap().runtime.magic_point, 0);
    let frame = outcome.frame.expect("terminal attack should emit replay");
    let updates = &frame.updates.updates;
    let knockout = updates
        .iter()
        .position(|update| update.message == "[1]被击倒了")
        .expect("terminal attack should emit knockout");
    assert_eq!(
        knockout + 1,
        updates.len(),
        "terminal knockout must end the visible update batch"
    );
    assert!(
        updates.iter().all(|update| !update.message.starts_with("state-rng:")),
        "terminal action must not run post-action states"
    );
}

/// 真实对局回归：吞噬获得的隐匿 lane 追加在待发背刺之后，吞掉本回合的强制背刺。
///
/// 输入来自 `old.txt` 的对拍样本（未使用 DIY）：
/// 回合 12 潜行标记 sensechat，回合 14 反弹击杀 gpt-4-turbo-preview 触发吞噬并获得隐匿，
/// 回合 16 本应强制背刺却变成普通攻击；回合 17 待发被伤害识破，回合 20-21 重新潜行后恢复。
#[test]
fn plain_merge_gained_hide_swallows_forced_assassinate_in_real_battle() {
    let raw = "Gotta_Say_It #5L07N4HG5@Shabby_fish\nOh_Boy #NRCrWbQks@Shabby_fish\n\n\
               gpt-4-turbo-preview #XZLsy9zJg@Shabby_fish\nsensechat-medical-v4 #IAopfMeSv@Shabby_fish";
    let config = default_custom_runtime_import_config().expect("default runtime profile should build");
    let mut runner = RuntimeRunner::from_custom_mixed_namerena_raw(raw.to_owned(), config)
        .expect("real-battle assassinate regression runner should construct");
    let killer = EntityIdx(0);
    let hidden_victim = 2u32;
    let pending_target = 3u32;

    let mut events: Vec<(String, u32, u32)> = Vec::new();
    let mut merge_state: Option<(bool, bool)> = None;
    let mut rounds = 0u32;
    loop {
        rounds += 1;
        let outcome = runner.run_round();
        if let Some(frame) = &outcome.frame {
            for update in &frame.updates.updates {
                events.push((update.message.to_string(), update.caster as u32, update.target as u32));
                if update.message == "[0][吞噬]了[1]" && update.caster as u32 == killer.0 && update.target as u32 == hidden_victim
                {
                    let runtime = runner.runtime();
                    let entity = runtime.entities.get(killer).expect("killer should exist");
                    let pending_alive = entity.runtime.assassinate.is_some();
                    let order = entity.template.skills.pre_action_order();
                    let lane_position = |export: &str| {
                        order.iter().copied().position(|lane| {
                            entity
                                .template
                                .skills
                                .skills()
                                .get(lane)
                                .and_then(|id| runtime.registry.skill(*id))
                                .is_some_and(|skill| skill.export_name.as_str() == export)
                        })
                    };
                    let assassinate = lane_position(BuiltinActiveSkill::Assassinate.export_name());
                    let hide = lane_position(DEFAULT_CORE_HIDE_SKILL_EXPORT);
                    let hide_after_assassinate =
                        matches!((assassinate, hide), (Some(assassinate), Some(hide)) if hide > assassinate);
                    merge_state = Some((pending_alive, hide_after_assassinate));
                }
            }
        }
        if outcome.winner_team.is_some() {
            break;
        }
        assert!(rounds < 64, "real-battle assassinate regression should end within 64 rounds");
    }

    let mark = events
        .iter()
        .position(|(message, caster, target)| message == "[0][潜行]到[1]身后" && *caster == killer.0 && *target == pending_target)
        .expect("killer should mark the pending target");
    let merge = events
        .iter()
        .position(|(message, caster, target)| message == "[0][吞噬]了[1]" && *caster == killer.0 && *target == hidden_victim)
        .expect("killer should merge the hidden victim");
    assert!(merge > mark, "merge must happen while the marked backstab is still pending");
    assert!(
        !events[mark..merge]
            .iter()
            .any(|(message, caster, _)| message == "[0]发动[背刺]" && *caster == killer.0),
        "the marked backstab must not fire before the merge"
    );

    let (pending_alive, hide_after_assassinate) = merge_state.expect("merge frame should expose killer state");
    assert!(pending_alive, "the merge must leave the assassinate pending record alive");
    assert!(
        hide_after_assassinate,
        "newly merged hide lane must sit after the pending assassinate lane"
    );

    // 吞噬后的第一次行动不是背刺：强制出手被隐匿 lane 吞掉。
    let next_action = events[merge..]
        .iter()
        .position(|(message, caster, _)| {
            *caster == killer.0 && message != "\n" && message != "[0][吞噬]了[1]" && message != "[0]属性上升"
        })
        .expect("killer should act again after the merge");
    assert_eq!(
        events[merge + next_action].0,
        "[0]发起攻击",
        "the swallowed turn should fall back to a normal action"
    );

    // 之后待发被伤害识破；重新潜行时 lane 已回到隐匿之后，强制背刺恢复。
    let broken = events
        .iter()
        .position(|(message, caster, _)| message == "[0]的[潜行]被识破" && *caster == killer.0)
        .expect("damage should break the pending assassinate");
    let rematch = events
        .iter()
        .enumerate()
        .skip(broken)
        .find(|(_, (message, caster, target))| {
            message == "[0][潜行]到[1]身后" && *caster == killer.0 && *target == pending_target
        })
        .map(|(index, _)| index)
        .expect("killer should mark again after the break");
    assert!(
        events[rematch..]
            .iter()
            .any(|(message, caster, _)| message == "[0]发动[背刺]" && *caster == killer.0),
        "the forced backstab should recover after the pending record is cleared"
    );
}

#[test]
fn ordinary_action_does_not_create_empty_boss_state() {
    let mut runtime = CombatRuntime::from_template(PreparedCombatTemplate::with_registry(
        vec![
            PlayerTemplate::new(1, "actor", 0, 100, 3)
                .with_speed(1)
                .with_speed_points(crate::runtime::MOVE_POINT_THRESHOLD + 1),
            PlayerTemplate::new(2, "enemy", 1, 100, 3).with_speed(1),
        ],
        ExtensionRegistry::default(),
    ));

    let round = runtime.run_minimal_round();

    assert_eq!(round.action.map(|action| action.actor), Some(EntityIdx(0)));
    assert!(round.winner_team.is_none());
    assert!(runtime.entities.iter().all(|(_, entity)| entity.runtime.boss.is_none()));
}
