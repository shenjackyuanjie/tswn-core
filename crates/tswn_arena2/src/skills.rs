//! 技能槽容量独立于原版；未注册槽不产生名字技能，也不冒充已实现技能。
use crate::rng::Random;
use serde::Serialize;
pub const SKILL_CAPACITY: usize = 70;
pub const SACRIFICE: usize = 35;
pub const TRAP: usize = 36;
pub const PIERCING: usize = 37;
pub const CHAOS_BOMB: usize = 38;
pub const SWEEP: usize = 39;
pub const ENRAGE: usize = 40;
pub const ASSAULT: usize = 41;
pub const COUNTER: usize = 30;
pub const NAMES: [&str; 42] = [
    "火球术",
    "冰冻术",
    "雷击术",
    "地裂术",
    "吸血攻击",
    "投毒",
    "连击",
    "会心一击",
    "瘟疫",
    "生命之轮",
    "狂暴术",
    "魅惑",
    "加速术",
    "减速术",
    "诅咒",
    "治愈魔法",
    "苏生术",
    "净化",
    "铁壁",
    "蓄力",
    "聚气",
    "背刺",
    "血祭",
    "分身",
    "幻术",
    "防御",
    "守护",
    "伤害反弹",
    "护身符",
    "护盾",
    "反击",
    "吞噬",
    "亡灵复活",
    "垂死",
    "隐匿",
    "舍身攻击",
    "陷阱",
    "穿刺",
    "混沌炸弹",
    "横斩",
    "激怒",
    "强袭",
];
/// 当前原版主动技能与舍身攻击均有独立结算；被动槽不参与行动抽选。
pub fn implemented(id: usize) -> bool { is_active(id) || matches!(id, ENRAGE | COUNTER) }
pub fn is_active(id: usize) -> bool { id < 25 || id == SACRIFICE || (TRAP..=SWEEP).contains(&id) || id == ASSAULT }
/// 沿用原版攻/魔威力来源；反弹由实际反弹的伤害事件继承类型。
pub fn damage_type(id: usize) -> Option<crate::damage::DamageType> {
    use crate::damage::DamageType::{Physical, Spell};
    match id {
        0..=5 | 8 | 9 | 10 | 14 | 17 => Some(Spell),
        6 | 7 | 21 | 30 | 35 | PIERCING | SWEEP | ASSAULT => Some(Physical),
        _ => None,
    }
}
/// 混沌炸弹按每颗炸弹的实际属性校验，其余技能保留固定物法类别。
pub fn accepts_damage_type(id: usize, kind: crate::damage::DamageType) -> bool {
    id == CHAOS_BOMB || damage_type(id) == Some(kind)
}
#[derive(Debug, Clone, Serialize)]
pub struct SkillDefinition {
    pub id: usize,
    pub name: Option<&'static str>,
    pub active: bool,
    /// 未迁移的原版效果不进入当前2.0自动对战，不静默冒充已实现。
    pub implemented: bool,
    /// 非伤害或混合类型技能为空；具体事件携带物法类别与可选火属性标记。
    pub damage_type: Option<crate::damage::DamageType>,
}
/// 固定返回全部 70 槽；未实现项明确为空，不分配虚构技能或熟练度。
pub fn catalog() -> Vec<SkillDefinition> {
    (0..SKILL_CAPACITY)
        .map(|id| SkillDefinition {
            id,
            name: NAMES.get(id).copied(),
            active: is_active(id),
            implemented: implemented(id),
            damage_type: damage_type(id),
        })
        .collect()
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SkillSet {
    /// 始终恰好 70 项，公开序列化时不会截断第 64～70 项。
    levels: Vec<u32>,
    order: Vec<usize>,
}
impl SkillSet {
    /// 名字洗牌后仍取十六组四数最小值，沿用阈值、末位翻倍与槽位强化。
    pub fn from_name(base: &[u8; 128], rng: &mut Random) -> Self { Self::from_name_with_bonus(base, rng, None) }
    /// 武器新增的技能先标记强化，再执行原有末位翻倍和槽位加成。
    pub fn from_name_with_bonus(base: &[u8; 128], rng: &mut Random, bonus: Option<(usize, u32)>) -> Self {
        assert!(NAMES.len() <= SKILL_CAPACITY, "技能注册不能超过70项");
        let mut order: Vec<_> = (0..NAMES.len()).chain(SKILL_CAPACITY..SKILL_CAPACITY + 5).collect();
        rng.shuffle(&mut order);
        let mut levels = vec![0u32; SKILL_CAPACITY];
        let mut boosted = [false; SKILL_CAPACITY];
        for (slot, offset) in (64..128).step_by(4).enumerate() {
            let key = order[slot];
            let small = *base[offset..offset + 4].iter().min().unwrap();
            if key < NAMES.len() && small > 10 {
                levels[key] = u32::from(small - 10);
            }
        }
        if let Some((key, value)) = bonus.filter(|(key, _)| *key < NAMES.len()) {
            if levels[key] == 0 {
                boosted[key] = true;
            }
            levels[key] = levels[key].saturating_add(value);
        }
        for &key in order.iter().rev() {
            if key < NAMES.len() && is_active(key) && levels[key] > 0 {
                levels[key] *= 2;
                boosted[key] = true;
                break;
            }
        }
        for (slot, left, right) in [(14, 60, 61), (15, 62, 63)] {
            let key = order[slot];
            if key < NAMES.len() && levels[key] > 0 && !boosted[key] {
                levels[key] += u32::from(base[left].min(base[right])).min(levels[key]);
                boosted[key] = true;
            }
        }
        order.retain(|&id| id < NAMES.len());
        Self { levels, order }
    }
    /// 生命周期技能可衰减已有熟练度，不改变名字初始生成或技能顺序。
    pub fn set_level(&mut self, id: usize, level: u32) {
        if let Some(value) = self.levels.get_mut(id) {
            *value = level;
        }
    }
    pub fn levels(&self) -> &[u32] { &self.levels }
    pub fn level(&self, id: usize) -> Option<u32> { self.levels.get(id).copied() }
    pub fn order(&self) -> &[usize] { &self.order }
    /// 2.0只按名字顺序、熟练度和技能合法性判定，不抽MP门槛或扣费。
    pub fn select(&self, rng: &mut Random) -> Option<usize> { self.select_where(rng, |_| true) }
    pub fn select_where(&self, rng: &mut Random, mut legal: impl FnMut(usize) -> bool) -> Option<usize> {
        self.order
            .iter()
            .find(|&&id| is_active(id) && self.levels[id] > 0 && legal(id) && u32::from(rng.byte() & 127) < self.levels[id])
            .copied()
    }
}
