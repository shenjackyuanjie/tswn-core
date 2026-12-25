use tswn_core::cli_api::battle::{BattleOptions, BattleSession};

const RAW: &str = include_str!("../cases/runtime_stress/absorb-overheal-reraise-5.txt");

#[test]
fn absorb_after_overmax_reraise_keeps_signed_score() {
    let mut session = BattleSession::new(RAW, BattleOptions::default()).unwrap();
    let mut total = 0i64;
    let mut heals = Vec::new();
    while let Some(frame) = session.next_frame().unwrap() {
        for u in &frame.updates {
            total += i64::from(u.score);
            if u.caster_id == Some(2) && u.tone == "recover" && [61, 89, 90].contains(&frame.round_index) {
                let actor = frame.states.iter().find(|s| s.id == 2).unwrap();
                heals.push((frame.round_index, i64::from(u.score), actor.hp, actor.max_hp));
                if frame.round_index == 90 {
                    assert_eq!(u.message_rendered, "犯罪心理学回复体力-1点");
                    assert_eq!(u.hp_delta, Some(-1));
                }
            }
        }
    }
    // 护符令当前 HP 高于上限；对齐 md5.js SklAbsorb.onDamage (`a.fx = r + s`)，吸血会强制扣回 max_hp 并保留负播报与事件分。
    assert_eq!(heals, [(61, 41, 56, 56), (89, 0, 15, 14), (90, -1, 14, 14)]);
    assert_eq!(total, 9514);
}
