//! 2.0名字构建、独立逐回合战斗和技能绑定，不启动原版战斗会话。
use crate::{
    battle::dto_to_js,
    error::{WasmResult, invalid_argument},
};
use tswn_arena2::{
    Character,
    battle::Battle,
    combat,
    damage::{DamageCause, DamageType},
    rng::Random,
    skills, weather,
};
use wasm_bindgen::prelude::*;
#[wasm_bindgen]
pub fn arena2_skill_capacity() -> usize { skills::SKILL_CAPACITY }

/// 名字属性的外部顺序，势直接显示36～255，不套用普通面板归一化。
#[wasm_bindgen]
pub fn arena2_attribute_order() -> WasmResult<JsValue> {
    dto_to_js(&["攻", "防", "速", "敏", "魔", "抗", "智", "势", "HP"])
}
#[wasm_bindgen]
pub fn arena2_weather_capacity() -> usize { weather::WEATHER_CAPACITY }
#[wasm_bindgen]
pub fn arena2_weather_catalog() -> WasmResult<JsValue> { dto_to_js(&weather::catalog()) }
/// 查询固定seed的完整排程，不消耗任何正式战斗随机状态。
#[wasm_bindgen]
pub fn arena2_weather_schedule(raw: String, seed: String, max_rounds: u32) -> WasmResult<JsValue> {
    let battle = Battle::from_raw(&raw, &seed, max_rounds).map_err(invalid_argument)?;
    dto_to_js(&battle.weather_plan)
}
/// 2.0 独立战斗上下文，为后续界面保留天气、冰冻和伤害类型的唯一入口。
#[wasm_bindgen]
pub struct Arena2Battle {
    inner: Battle,
}
#[wasm_bindgen]
impl Arena2Battle {
    #[wasm_bindgen(constructor)]
    pub fn new(raw: String, seed: String, max_rounds: u32) -> WasmResult<Arena2Battle> {
        Ok(Self {
            inner: Battle::from_raw(&raw, &seed, max_rounds).map_err(invalid_argument)?,
        })
    }
    /// 仅推进2.0规则，不会调用原版BattleSession。
    pub fn step(&mut self) -> WasmResult<JsValue> { dto_to_js(&self.inner.step().map_err(invalid_argument)?) }
    pub fn is_done(&self) -> bool { self.inner.is_done() }
    pub fn snapshot(&self) -> WasmResult<JsValue> { dto_to_js(&self.inner.snapshot()) }
    pub fn weather_plan(&self) -> WasmResult<JsValue> { dto_to_js(&self.inner.weather_plan) }
    pub fn next_round(&mut self) -> WasmResult<()> { self.inner.advance_round().map_err(invalid_argument) }
    pub fn begin_action(&mut self, actor: u32) -> WasmResult<bool> {
        self.inner.begin_action(actor as usize).map_err(invalid_argument)
    }
    pub fn skill_can_hit(&self, actor: u32, target: u32, skill: u32) -> WasmResult<bool> {
        self.inner
            .skill_can_hit(actor as usize, target as usize, skill as usize)
            .map_err(invalid_argument)
    }
    /// 已命中后的基础伤害入口：0物理、1法术；带技能编号时额外检查天气与类型。
    pub fn apply_damage(&mut self, actor: u32, target: u32, amount: i32, kind: u32, skill: Option<u32>) -> WasmResult<JsValue> {
        let kind = match kind {
            0 => DamageType::Physical,
            1 => DamageType::Spell,
            _ => return Err(invalid_argument("伤害类型只能为0物理或1法术")),
        };
        let cause = skill.map_or(DamageCause::BasicAttack, |id| DamageCause::Skill(id as usize));
        dto_to_js(
            &self
                .inner
                .deal_damage(actor as usize, target as usize, amount, kind, cause)
                .map_err(invalid_argument)?,
        )
    }
    pub fn purify(&mut self, actor: u32, target: u32) -> WasmResult<JsValue> {
        dto_to_js(&self.inner.purify(actor as usize, target as usize).map_err(invalid_argument)?)
    }
    pub fn sacrifice(&mut self, actor: u32, target: u32) -> WasmResult<JsValue> {
        dto_to_js(&self.inner.sacrifice(actor as usize, target as usize).map_err(invalid_argument)?)
    }
}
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
