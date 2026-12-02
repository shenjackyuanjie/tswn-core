//! 2.0 名字构建和新技能的独立绑定；空白界面阶段不启动原版战斗会话。
use crate::{
    battle::dto_to_js,
    error::{WasmResult, invalid_argument},
};
use tswn_arena2::{Character, combat, rng::Random, skills};
use wasm_bindgen::prelude::*;
#[wasm_bindgen]
pub fn arena2_skill_capacity() -> usize { skills::SKILL_CAPACITY }
/// 返回已注册技能和保留槽，编号不会受 JS 位宽或原版 35 项数组限制。
#[wasm_bindgen]
pub fn arena2_skill_catalog() -> WasmResult<JsValue> { dto_to_js(&skills::catalog()) }

/// 返回固定 70 槽及名字确定的技能熟练度，特殊后缀只作为队名参与生成。
#[wasm_bindgen]
pub fn arena2_name_profile(raw: String) -> WasmResult<JsValue> {
    dto_to_js(&Character::from_name(&raw).map_err(invalid_argument)?)
}
/// 供后续 2.0 界面检查已学会技能的结算；与原版 BattleSession 没有状态共享。
#[wasm_bindgen]
pub fn arena2_sacrifice_preview(actor: String, target: String, seed: String) -> WasmResult<JsValue> {
    let mut actor = Character::from_name(&actor).map_err(invalid_argument)?;
    let mut target = Character::from_name(&target).map_err(invalid_argument)?;
    let key = if seed.is_empty() { &[0][..] } else { seed.as_bytes() };
    let mut rng = Random::new(key);
    dto_to_js(&combat::sacrifice(&mut actor, &mut target, &mut rng).map_err(invalid_argument)?)
}
