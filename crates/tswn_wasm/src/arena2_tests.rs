//! 验证两套独立算法在所沿用的基础规则上实际兼容。
use tswn_arena2::{Character, combat, rng::Random};
use tswn_core::{
    namerena::{NamerenaInput, PreparedRoster},
    rc4::RC4,
};
#[test]
fn arena2_name_base_attributes_match_ordinary_names() {
    for raw in ["alpha@red", "名字@普通队", "1", "a@b"] {
        let input = NamerenaInput::parse(raw).unwrap();
        let original = PreparedRoster::build(&input, tswn_core::namerena::eval_name::DEFAULT_EVAL_RQ).unwrap();
        let next = Character::from_name(raw).unwrap();
        assert_eq!(next.attrs[..7], original.players[0].attrs[..7], "{raw}");
        assert_eq!(next.attrs[8], original.players[0].attrs[7], "{raw}");
        let base = &original.players[0].name_base;
        let mut momentum = [base[31], base[32], base[33]];
        momentum.sort_unstable();
        assert_eq!(next.momentum, tswn_arena2::momentum_from_raw(u32::from(momentum[1])));
        assert_eq!(next.attrs[7], u32::from(next.momentum));
    }
}
#[test]
fn arena2_independent_rng_and_shuffle_match_original() {
    for key in [b"Key".as_slice(), "名字竞技场".as_bytes()] {
        let mut original = RC4::new(key, 1);
        let mut next = Random::new(key);
        original.update(&[0, 110, 97, 109, 101], 2);
        next.update(&[0, 110, 97, 109, 101], 2);
        for _ in 0..256 {
            assert_eq!(next.byte(), original.next_u8());
        }
        let mut a: Vec<_> = (0..75).collect();
        let mut b = a.clone();
        original.sort_list(&mut a);
        next.shuffle(&mut b);
        assert_eq!(a, b);
    }
}
#[test]
fn arena2_physical_attack_uses_original_random_power_formula() {
    use tswn_core::runtime::{CombatRuntime, EntityIdx, ExtensionRegistry, PlayerTemplate, PreparedCombatTemplate};
    for attack in [0, 1, 50, 255] {
        let rt = CombatRuntime::from_template(PreparedCombatTemplate::with_registry(
            vec![PlayerTemplate::new(1, "normal", 0, 300, attack)],
            ExtensionRegistry::default(),
        ));
        let actor = &rt.entities.get(EntityIdx(0)).unwrap().runtime;
        let mut a = RC4::new(b"attack", 1);
        let mut b = Random::new(b"attack");
        for _ in 0..64 {
            assert_eq!(f64::from(combat::physical_power(attack, &mut b)), actor.get_at(false, &mut a));
        }
    }
}

#[test]
fn arena2_generic_weapon_attributes_match_original_without_builtin_overrides() {
    for raw in ["alpha@red+saber@red", "名字@普通队+剑@普通队", "1@1+剑@1"] {
        let input = NamerenaInput::parse(raw).unwrap();
        let original = PreparedRoster::build(&input, tswn_core::namerena::eval_name::DEFAULT_EVAL_RQ).unwrap();
        let next = Character::from_name(raw).unwrap();
        assert_eq!(next.attrs[..7], original.players[0].attrs[..7], "{raw}");
        assert_eq!(next.attrs[8], original.players[0].attrs[7], "{raw}");
    }
    assert_eq!(
        crate::arena2_name_icon("1@1+剑@1".into()),
        crate::arena2_name_icon("1@1".into())
    );
}
