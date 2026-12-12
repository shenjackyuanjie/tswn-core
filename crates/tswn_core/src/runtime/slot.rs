//! 扩展数据槽：按注册表 ID 访问，不以字符串 map 进入战斗热路径。
//!
//! | 存储 | 作用域 | 常见内容 |
//! | --- | --- | --- |
//! | [`TemplateSlotStorage`] | 准备模板 / 配置 | 供构造或召唤读取的模板 |
//! | [`BattleSlotStorage`] | 一局战斗 | 全局机制数据 |
//! | [`EntitySlotStorage`] | 单个实体 | 召唤蓝图、已生成实体引用、计数 |
//!
//! [`SlotValue`] 提供明确的值类型。先注册槽位，再按相同 registry 分配 storage；
//! 越界写入返回 [`SlotError`]。prepared runner 复位会恢复槽基线。
//! 学习状态使用经过审计的槽语义，文本槽需另行审计接入。
//! 模板槽在 handler 上下文中按只读配置使用，构造期可通过 storage 设置。

use crate::runtime::entity::PlayerTemplate;
use crate::runtime::{BattleSlotId, EntitySlotId, ExtensionRegistry, TemplateSlotId};
use smallvec::SmallVec;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

/// 全局自增计数器，为每个 slot storage 分配唯一 baseline_id，用于复位时识别是否同源。
static NEXT_SLOT_BASELINE_ID: AtomicU64 = AtomicU64::new(1);

/// 领取全局唯一的槽位基线 ID（原子自增，Relaxed 顺序）；同源 storage 共享 baseline 以支持精细化复位。
fn next_slot_baseline_id() -> u64 { NEXT_SLOT_BASELINE_ID.fetch_add(1, Ordering::Relaxed) }

/// 扩展数据槽的取值类型。
///
/// [`PlayerTemplate`] 变体装箱存储，以缩小枚举体积。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlotValue {
    Bool(bool),
    I64(i64),
    U64(u64),
    Text(String),
    PlayerTemplate(Box<PlayerTemplate>),
}

/// 扩展槽访问错误：给定的注册表 ID 超出对应 storage 的已分配长度。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotError {
    InvalidTemplateSlot(TemplateSlotId),
    InvalidBattleSlot(BattleSlotId),
    InvalidEntitySlot(EntitySlotId),
}

/// 按 [`TemplateSlotId`] 索引的模板期扩展槽存储，容量来自 registry 的 template_slots。
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct TemplateSlotStorage {
    values: Vec<Option<SlotValue>>,
}

impl TemplateSlotStorage {
    /// 按 registry 的 template_slots 数量分配等长空存储。
    pub fn from_registry(registry: &ExtensionRegistry) -> Self { Self::with_len(registry.template_slots().len()) }

    /// 分配指定长度的空存储。
    pub fn with_len(len: usize) -> Self { Self { values: vec![None; len] } }

    /// 写入指定槽位；ID 越界返回 [`SlotError::InvalidTemplateSlot`]。
    pub fn set(&mut self, id: TemplateSlotId, value: SlotValue) -> Result<(), SlotError> {
        let Some(slot) = self.values.get_mut(id.0 as usize) else {
            return Err(SlotError::InvalidTemplateSlot(id));
        };
        *slot = Some(value);
        Ok(())
    }

    /// 读取指定槽位；未设置或越界返回 `None`。
    pub fn get(&self, id: TemplateSlotId) -> Option<&SlotValue> { self.values.get(id.0 as usize).and_then(Option::as_ref) }

    /// 按索引顺序遍历已设置的 (槽位 ID, 值) 对。
    pub fn iter(&self) -> impl Iterator<Item = (TemplateSlotId, &SlotValue)> {
        self.values
            .iter()
            .enumerate()
            .filter_map(|(idx, value)| value.as_ref().map(|value| (TemplateSlotId(idx as u32), value)))
    }

    /// 返回已分配的槽位数量（含未设置槽）。
    pub fn len(&self) -> usize { self.values.len() }

    /// 是否没有任何已分配槽位。
    pub fn is_empty(&self) -> bool { self.values.is_empty() }
}

/// 按 [`BattleSlotId`] 索引的单局战斗扩展槽存储，记录 prepared runner 的全局槽基线以便复位。
#[derive(Debug, Clone)]
pub struct BattleSlotStorage {
    values: Vec<Option<SlotValue>>,
    baseline_id: u64,
    battle_dirty: bool,
}

impl Default for BattleSlotStorage {
    fn default() -> Self { Self::with_len(0) }
}

impl PartialEq for BattleSlotStorage {
    /// 仅按槽位内容判定相等；baseline_id 与 battle_dirty 不参与，便于复位后与基线比较。
    fn eq(&self, other: &Self) -> bool { self.values == other.values }
}

impl Eq for BattleSlotStorage {}

impl BattleSlotStorage {
    /// 按 registry 的 battle_slots 数量分配等长存储。
    pub fn from_registry(registry: &ExtensionRegistry) -> Self { Self::with_len(registry.battle_slots().len()) }

    /// 分配指定长度的空存储，并领取新的基线 ID。
    pub fn with_len(len: usize) -> Self {
        Self {
            values: vec![None; len],
            baseline_id: next_slot_baseline_id(),
            battle_dirty: false,
        }
    }

    /// 写入指定槽位并标记本局已改动；ID 越界返回 [`SlotError::InvalidBattleSlot`]。
    pub fn set(&mut self, id: BattleSlotId, value: SlotValue) -> Result<(), SlotError> {
        let Some(slot) = self.values.get_mut(id.0 as usize) else {
            return Err(SlotError::InvalidBattleSlot(id));
        };
        *slot = Some(value);
        self.battle_dirty = true;
        Ok(())
    }

    /// 读取指定槽位；未设置或越界返回 `None`。
    pub fn get(&self, id: BattleSlotId) -> Option<&SlotValue> { self.values.get(id.0 as usize).and_then(Option::as_ref) }

    /// 清空所有槽位为未设置，保留容量。
    pub fn clear(&mut self) {
        let mut changed = false;
        for value in &mut self.values {
            changed |= value.is_some();
            *value = None;
        }
        self.battle_dirty |= changed;
    }

    /// 封存 prepared runner 的全局槽位基线。
    pub fn mark_battle_baseline(&mut self) { self.battle_dirty = false; }

    /// 仅在本局写过全局槽位时恢复内容，常见只读路径不再克隆 Vec。
    pub fn reset_battle_state_from(&mut self, prepared: &Self) {
        if self.baseline_id != prepared.baseline_id {
            self.clone_from(prepared);
            return;
        }
        if !self.battle_dirty {
            return;
        }
        self.values.clone_from(&prepared.values);
        self.battle_dirty = false;
    }

    /// 返回已分配的槽位数量（含未设置槽）。
    pub fn len(&self) -> usize { self.values.len() }

    /// 是否没有任何已分配槽位。
    pub fn is_empty(&self) -> bool { self.values.is_empty() }
}

/// 实体槽脏位标记：蓝图 team 字段发生变化。
const ENTITY_SLOT_DIRTY_TEAM: u64 = 1;
/// 实体槽脏位标记：完整值写入或移除。
const ENTITY_SLOT_DIRTY_VALUE: u64 = 2;
/// 每个脏位字覆盖的实体槽数量；每槽占 2 bit（team/value 各 1 bit）。
const ENTITY_SLOTS_PER_DIRTY_WORD: usize = 32;

/// 构造器只捕获不可变输入，和结果缓存共用一次分配。槽存储不依赖具体的召唤规则。
struct DeferredTemplate<F: ?Sized> {
    cached: OnceLock<SlotValue>,
    build: F,
}

#[derive(Clone)]
enum TemplateSource {
    Ready(Arc<SlotValue>),
    Deferred(Arc<DeferredTemplate<dyn Fn() -> PlayerTemplate + Send + Sync + std::panic::RefUnwindSafe>>),
}

/// 供分身继承的蓝图快照。写入任一实体槽时按需分离副本。
#[derive(Clone)]
pub struct SharedPlayerTemplateSlot(TemplateSource);

impl SharedPlayerTemplateSlot {
    fn ready(value: SlotValue) -> Self { Self(TemplateSource::Ready(Arc::new(value))) }

    /// 构造器只应捕获冻结的不可变输入；只读预览可能重复调用，不能依赖战斗 RNG 或产生副作用。
    pub fn deferred(build: impl Fn() -> PlayerTemplate + Send + Sync + std::panic::RefUnwindSafe + 'static) -> Self {
        Self(TemplateSource::Deferred(Arc::new(DeferredTemplate {
            cached: OnceLock::new(),
            build,
        })))
    }

    fn value(&self) -> &SlotValue {
        match &self.0 {
            TemplateSource::Ready(value) => value,
            TemplateSource::Deferred(source) => {
                source.cached.get_or_init(|| SlotValue::PlayerTemplate(Box::new((source.build)())))
            }
        }
    }

    fn value_mut(&mut self) -> &mut SlotValue {
        if let TemplateSource::Deferred(_) = self.0 {
            *self = Self::ready(self.value().clone());
        }
        let TemplateSource::Ready(value) = &mut self.0 else {
            unreachable!()
        };
        Arc::make_mut(value)
    }

    fn into_value(self) -> SlotValue {
        match self.0 {
            TemplateSource::Ready(value) => Arc::unwrap_or_clone(value),
            TemplateSource::Deferred(_) => self.value().clone(),
        }
    }
}

impl std::fmt::Debug for SharedPlayerTemplateSlot {
    // 调试时仍显示蓝图的值，而不是构造参数或缓存状态。
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("SharedPlayerTemplateSlot").field(self.value()).finish()
    }
}

#[derive(Debug)]
enum EntitySlotValue {
    Inline(SlotValue),
    Shared(SharedPlayerTemplateSlot),
}

impl EntitySlotValue {
    fn from_value(value: SlotValue) -> Self {
        if matches!(value, SlotValue::PlayerTemplate(_)) {
            Self::Shared(SharedPlayerTemplateSlot::ready(value))
        } else {
            Self::Inline(value)
        }
    }

    /// 仅冻结构造器保证产出模板；get_mut 可以改写现成值的变体，不能仅按存储形式判断。
    fn is_player_template(&self) -> bool {
        matches!(self, Self::Shared(SharedPlayerTemplateSlot(TemplateSource::Deferred(_))))
            || matches!(self.value(), SlotValue::PlayerTemplate(_))
    }

    fn value(&self) -> &SlotValue {
        match self {
            Self::Inline(value) => value,
            Self::Shared(value) => value.value(),
        }
    }

    fn value_mut(&mut self) -> &mut SlotValue {
        match self {
            Self::Inline(value) => value,
            Self::Shared(value) => value.value_mut(),
        }
    }

    fn into_value(self) -> SlotValue {
        match self {
            Self::Inline(value) => value,
            Self::Shared(value) => value.into_value(),
        }
    }
}

impl Clone for EntitySlotValue {
    // 原型与各 worker 的首发蓝图独立持有。跨局复位后通常可原地调整队伍。
    fn clone(&self) -> Self {
        match self {
            Self::Shared(shared @ SharedPlayerTemplateSlot(TemplateSource::Deferred(_))) => Self::Shared(shared.clone()),
            _ => Self::from_value(self.value().clone()),
        }
    }
}

impl PartialEq for EntitySlotValue {
    fn eq(&self, other: &Self) -> bool { self.value() == other.value() }
}

impl Eq for EntitySlotValue {}

/// 按 [`EntitySlotId`] 索引的单实体扩展槽存储，用脏位标记本局改动以支持精细化复位。
#[derive(Debug, Clone)]
pub struct EntitySlotStorage {
    values: Vec<Option<EntitySlotValue>>,
    baseline_id: u64,
    /// 每槽 2 bit 区分蓝图 team-only 与完整值写入；默认 core 槽位只占一个栈内 word。
    battle_dirty_words: SmallVec<[u64; 1]>,
}

impl Default for EntitySlotStorage {
    fn default() -> Self { Self::with_len(0) }
}

impl PartialEq for EntitySlotStorage {
    /// 仅按槽位内容判定相等；baseline_id 与脏位不参与，便于复位后与基线比较。
    fn eq(&self, other: &Self) -> bool { self.values == other.values }
}

impl Eq for EntitySlotStorage {}

impl EntitySlotStorage {
    /// 按 registry 的 entity_slots 数量分配等长存储。
    pub fn from_registry(registry: &ExtensionRegistry) -> Self { Self::with_len(registry.entity_slots().len()) }

    /// 分配指定长度的空存储与脏位字。基线编号在封存时领取。
    pub fn with_len(len: usize) -> Self {
        Self {
            values: vec![None; len],
            baseline_id: 0,
            battle_dirty_words: std::iter::repeat_n(0, len.div_ceil(ENTITY_SLOTS_PER_DIRTY_WORD)).collect(),
        }
    }

    /// 写入指定槽位并标记值脏位；ID 越界返回 [`SlotError::InvalidEntitySlot`]。
    pub fn set(&mut self, id: EntitySlotId, value: SlotValue) -> Result<(), SlotError> {
        let index = id.0 as usize;
        if index >= self.values.len() {
            return Err(SlotError::InvalidEntitySlot(id));
        }
        self.mark_battle_dirty(index, ENTITY_SLOT_DIRTY_VALUE);
        self.values[index] = Some(EntitySlotValue::from_value(value));
        Ok(())
    }

    /// 读取指定槽位；未设置或越界返回 None。首次读取冻结槽时填充共享缓存，不改变脏位。
    pub fn get(&self, id: EntitySlotId) -> Option<&SlotValue> {
        self.values.get(id.0 as usize)?.as_ref().map(EntitySlotValue::value)
    }

    /// 仅检查类型，不求值：未设置或越界返回 None，已有蓝图（包括冻结源）返回 Some(true)。
    pub fn is_player_template(&self, id: EntitySlotId) -> Option<bool> {
        self.values.get(id.0 as usize)?.as_ref().map(EntitySlotValue::is_player_template)
    }

    fn player_template_slot(&self, id: EntitySlotId) -> Option<&EntitySlotValue> {
        let stored = self.values.get(id.0 as usize)?.as_ref()?;
        assert!(
            stored.is_player_template(),
            "runtime core minion blueprint slot has invalid value"
        );
        Some(stored)
    }

    /// 只读投影：可复用已构造的值，但不填充共享缓存。
    pub fn preview_player_template(&self, id: EntitySlotId) -> Option<PlayerTemplate> {
        let stored = self.player_template_slot(id)?;
        if let EntitySlotValue::Shared(SharedPlayerTemplateSlot(TemplateSource::Deferred(source))) = stored
            && source.cached.get().is_none()
        {
            return Some((source.build)());
        }
        let SlotValue::PlayerTemplate(template) = stored.value() else {
            unreachable!()
        };
        Some((**template).clone())
    }

    /// 取得蓝图快照，供同一局中新建的分身继承。
    pub fn share_player_template(&self, id: EntitySlotId) -> Option<SharedPlayerTemplateSlot> {
        Some(match self.player_template_slot(id)? {
            EntitySlotValue::Shared(shared) => shared.clone(),
            EntitySlotValue::Inline(value) => SharedPlayerTemplateSlot::ready(value.clone()),
        })
    }

    /// 将继承的蓝图装入分身槽位，保留独立的写入语义。
    pub fn set_shared_player_template(&mut self, id: EntitySlotId, value: SharedPlayerTemplateSlot) -> Result<(), SlotError> {
        let index = id.0 as usize;
        let slot = self.values.get_mut(index).ok_or(SlotError::InvalidEntitySlot(id))?;
        *slot = Some(EntitySlotValue::Shared(value));
        self.mark_battle_dirty(index, ENTITY_SLOT_DIRTY_VALUE);
        Ok(())
    }

    /// 取得指定槽位的可变引用并标记值脏位；未设置或越界返回 `None`。
    pub fn get_mut(&mut self, id: EntitySlotId) -> Option<&mut SlotValue> {
        let index = id.0 as usize;
        if !self.values.get(index).is_some_and(Option::is_some) {
            return None;
        }
        self.mark_battle_dirty(index, ENTITY_SLOT_DIRTY_VALUE);
        self.values[index].as_mut().map(EntitySlotValue::value_mut)
    }

    /// 仅在蓝图队伍确实变化时写入并标脏，避免种子复位的只读命中触发整槽深拷贝。
    pub fn update_player_template_team(&mut self, id: EntitySlotId, team: usize) {
        let Some(Some(slot)) = self.values.get_mut(id.0 as usize) else {
            return;
        };
        if matches!(slot.value(), SlotValue::PlayerTemplate(template) if template.team != team) {
            let SlotValue::PlayerTemplate(template) = slot.value_mut() else {
                unreachable!()
            };
            template.team = team;
            self.mark_battle_dirty(id.0 as usize, ENTITY_SLOT_DIRTY_TEAM);
        }
    }

    /// 取出并清空指定槽位，若原先有值则标记值脏位；越界返回 `None`。
    pub fn remove(&mut self, id: EntitySlotId) -> Option<SlotValue> {
        let index = id.0 as usize;
        let removed = self.values.get_mut(index).and_then(Option::take);
        if removed.is_some() {
            self.mark_battle_dirty(index, ENTITY_SLOT_DIRTY_VALUE);
        }
        removed.map(EntitySlotValue::into_value)
    }

    /// 清空所有槽位为未设置，保留容量，并标记相关脏位。
    pub fn clear(&mut self) {
        for index in 0..self.values.len() {
            if self.values[index].take().is_some() {
                self.mark_battle_dirty(index, ENTITY_SLOT_DIRTY_VALUE);
            }
        }
    }

    /// 封存 prepared runner 的实体槽位基线。
    pub fn mark_battle_baseline(&mut self) {
        self.baseline_id = next_slot_baseline_id();
        self.battle_dirty_words.fill(0);
    }

    /// 仅恢复本局写过的槽位，计数器变化不再连带深拷贝同表中的 PlayerTemplate。
    pub fn reset_battle_state_from(&mut self, prepared: &Self) {
        if self.baseline_id == 0 || self.baseline_id != prepared.baseline_id {
            self.clone_from(prepared);
            return;
        }
        if !self.has_battle_dirty() {
            return;
        }
        for word_index in 0..self.battle_dirty_words.len() {
            let mut dirty = std::mem::take(&mut self.battle_dirty_words[word_index]);
            while dirty != 0 {
                let local_index = dirty.trailing_zeros() as usize / 2;
                let shift = local_index * 2;
                let flags = (dirty >> shift) & 3;
                let index = word_index * ENTITY_SLOTS_PER_DIRTY_WORD + local_index;
                if flags & ENTITY_SLOT_DIRTY_VALUE != 0 {
                    self.values[index].clone_from(&prepared.values[index]);
                } else if flags & ENTITY_SLOT_DIRTY_TEAM != 0 {
                    let (Some(SlotValue::PlayerTemplate(current)), Some(SlotValue::PlayerTemplate(prepared))) = (
                        self.values[index].as_mut().map(EntitySlotValue::value_mut),
                        prepared.values[index].as_ref().map(EntitySlotValue::value),
                    ) else {
                        unreachable!("team-only 实体槽必须保留玩家蓝图")
                    };
                    current.team = prepared.team;
                }
                dirty &= !(3u64 << shift);
            }
        }
    }

    /// 在脏位字中为指定槽位叠加 flags（team/value），使复位时只恢复本局写过的槽。
    #[inline]
    fn mark_battle_dirty(&mut self, index: usize, flags: u64) {
        let word = index / ENTITY_SLOTS_PER_DIRTY_WORD;
        let shift = (index % ENTITY_SLOTS_PER_DIRTY_WORD) * 2;
        self.battle_dirty_words[word] |= flags << shift;
    }

    /// 是否存在任何被标记为脏的实体槽。
    fn has_battle_dirty(&self) -> bool { self.battle_dirty_words.iter().any(|word| *word != 0) }

    /// 返回已分配的槽位数量（含未设置槽）。
    pub fn len(&self) -> usize { self.values.len() }

    /// 是否没有任何已分配槽位。
    pub fn is_empty(&self) -> bool { self.values.is_empty() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::ExtensionRegistryBuilder;

    #[test]
    fn deferred_blueprint_is_shared_until_write_and_released_on_reset() {
        let id = EntitySlotId(0);
        let mut baseline = EntitySlotStorage::with_len(1);
        baseline.mark_battle_baseline();
        let mut owner = baseline.clone();
        let builds = Arc::new(AtomicU64::new(0));
        let source = Arc::downgrade(&builds);
        let slot = SharedPlayerTemplateSlot::deferred(move || {
            builds.fetch_add(1, Ordering::Relaxed);
            PlayerTemplate::new(1, "frozen", 2, 10, 3)
        });
        owner.set_shared_player_template(id, slot).unwrap();
        let mut child = baseline.clone();
        child.set_shared_player_template(id, owner.share_player_template(id).unwrap()).unwrap();
        let mut grandchild = baseline.clone();
        grandchild
            .set_shared_player_template(id, child.share_player_template(id).unwrap())
            .unwrap();
        let count = || source.upgrade().unwrap().load(Ordering::Relaxed);
        assert_eq!(count(), 0);
        assert_eq!(child.preview_player_template(id).unwrap().max_hp, 10);
        assert_eq!(count(), 1);
        let value = grandchild.get(id).unwrap();
        assert!(std::ptr::eq(value, owner.get(id).unwrap()));
        assert_eq!(child.preview_player_template(id).unwrap().max_hp, 10);
        assert_eq!(count(), 2, "预览不填缓存，实际读取仅构造一次");
        let ready = SharedPlayerTemplateSlot::ready(value.clone());
        assert_eq!(format!("{:?}", owner.share_player_template(id).unwrap()), format!("{ready:?}"));

        child.update_player_template_team(id, 4);
        assert!(matches!(child.remove(id), Some(SlotValue::PlayerTemplate(t)) if t.team == 4));
        assert!(matches!(owner.get(id), Some(SlotValue::PlayerTemplate(t)) if t.team == 2));
        owner.reset_battle_state_from(&baseline);
        assert_eq!(owner, baseline);
        assert_eq!(count(), 2);
        grandchild.clear();
        assert!(source.upgrade().is_none());
    }

    #[test]
    fn reset_drops_unread_blueprint_without_building_it() {
        let mut baseline = EntitySlotStorage::with_len(1);
        baseline.mark_battle_baseline();
        let mut current = baseline.clone();
        let token = Arc::new(());
        let source = Arc::downgrade(&token);
        let slot = SharedPlayerTemplateSlot::deferred(move || {
            let _keep_alive = &token;
            panic!("复位不应触发构造")
        });
        current.set_shared_player_template(EntitySlotId(0), slot).unwrap();
        current.reset_battle_state_from(&baseline);
        assert!(source.upgrade().is_none());
        assert_eq!(current, baseline);
    }

    #[test]
    fn sharing_rechecks_blueprint_type_after_mutable_access() {
        // 扩展可跨 catch_unwind 边界借用整个实体，也可单独借用槽表。
        fn check_ref_unwind_safe<T: std::panic::RefUnwindSafe>() {}
        check_ref_unwind_safe::<crate::runtime::EntityRecord>();
        let id = EntitySlotId(0);
        let mut slots = EntitySlotStorage::with_len(1);
        slots
            .set(
                id,
                SlotValue::PlayerTemplate(Box::new(PlayerTemplate::new(1, "test", 2, 10, 3))),
            )
            .unwrap();
        *slots.get_mut(id).unwrap() = SlotValue::U64(0);
        assert!(std::panic::catch_unwind(|| slots.share_player_template(id)).is_err());
        assert_eq!(slots.get(id), Some(&SlotValue::U64(0)));
    }

    #[test]
    fn inherited_blueprint_stays_independent_after_mutation_and_reset() {
        let slot = EntitySlotId(0);
        let blueprint = PlayerTemplate::new(1, "blueprint", 2, 10, 3);
        let mut prepared = EntitySlotStorage::with_len(1);
        prepared.set(slot, SlotValue::PlayerTemplate(Box::new(blueprint.clone()))).unwrap();
        prepared.mark_battle_baseline();

        let mut owner = prepared.clone();
        let mut child = EntitySlotStorage::with_len(1);
        child
            .set_shared_player_template(slot, owner.share_player_template(slot).unwrap())
            .unwrap();
        let mut sibling = EntitySlotStorage::with_len(1);
        sibling
            .set_shared_player_template(slot, owner.share_player_template(slot).unwrap())
            .unwrap();

        owner.update_player_template_team(slot, 3);
        assert!(matches!(owner.get(slot), Some(SlotValue::PlayerTemplate(template)) if template.team == 3));
        assert!(matches!(child.get(slot), Some(SlotValue::PlayerTemplate(template)) if template.team == 2));

        let SlotValue::PlayerTemplate(child_template) = child.get_mut(slot).unwrap() else {
            panic!("child blueprint should exist");
        };
        child_template.max_hp = 14;
        owner.reset_battle_state_from(&prepared);
        assert_eq!(owner.get(slot), prepared.get(slot));
        assert_eq!(sibling.get(slot), prepared.get(slot));
        assert!(
            matches!(child.remove(slot), Some(SlotValue::PlayerTemplate(template)) if template.team == 2 && template.max_hp == 14)
        );
        assert_eq!(owner.remove(slot), Some(SlotValue::PlayerTemplate(Box::new(blueprint))));
    }

    #[test]
    fn slot_storages_size_from_registry_specs() {
        let mut builder = ExtensionRegistryBuilder::default();
        let template = builder
            .reserve_template_slot("custom", "template", "custom.template")
            .expect("template slot should reserve");
        let battle = builder
            .reserve_battle_slot("custom", "battle", "custom.battle")
            .expect("battle slot should reserve");
        let entity = builder
            .reserve_entity_slot("custom", "entity", "custom.entity")
            .expect("entity slot should reserve");
        let registry = builder.build();

        let mut template_slots = TemplateSlotStorage::from_registry(&registry);
        let mut battle_slots = BattleSlotStorage::from_registry(&registry);
        let mut entity_slots = EntitySlotStorage::from_registry(&registry);

        template_slots.set(template, SlotValue::Text("ready".to_owned())).unwrap();
        battle_slots.set(battle, SlotValue::U64(7)).unwrap();
        entity_slots.set(entity, SlotValue::Bool(true)).unwrap();

        assert_eq!(template_slots.get(template), Some(&SlotValue::Text("ready".to_owned())));
        assert_eq!(battle_slots.get(battle), Some(&SlotValue::U64(7)));
        assert_eq!(entity_slots.get(entity), Some(&SlotValue::Bool(true)));
    }

    #[test]
    fn battle_and_entity_slots_clear_without_resizing() {
        let mut battle_slots = BattleSlotStorage::with_len(2);
        let mut entity_slots = EntitySlotStorage::with_len(2);

        battle_slots.set(BattleSlotId(1), SlotValue::I64(-3)).unwrap();
        entity_slots.set(EntitySlotId(1), SlotValue::Bool(true)).unwrap();

        battle_slots.clear();
        entity_slots.clear();

        assert_eq!(battle_slots.len(), 2);
        assert_eq!(entity_slots.len(), 2);
        assert_eq!(battle_slots.get(BattleSlotId(1)), None);
        assert_eq!(entity_slots.get(EntitySlotId(1)), None);
    }

    #[test]
    fn slot_storages_reject_unknown_ids() {
        let mut template_slots = TemplateSlotStorage::with_len(1);
        let mut battle_slots = BattleSlotStorage::with_len(1);
        let mut entity_slots = EntitySlotStorage::with_len(1);

        assert_eq!(
            template_slots.set(TemplateSlotId(1), SlotValue::Bool(true)),
            Err(SlotError::InvalidTemplateSlot(TemplateSlotId(1)))
        );
        assert_eq!(
            battle_slots.set(BattleSlotId(1), SlotValue::Bool(true)),
            Err(SlotError::InvalidBattleSlot(BattleSlotId(1)))
        );
        assert_eq!(
            entity_slots.set(EntitySlotId(1), SlotValue::Bool(true)),
            Err(SlotError::InvalidEntitySlot(EntitySlotId(1)))
        );
    }

    #[test]
    fn unchanged_blueprint_team_does_not_mark_entity_slots_dirty() {
        let slot = EntitySlotId(0);
        let mut slots = EntitySlotStorage::with_len(1);
        slots
            .set(
                slot,
                SlotValue::PlayerTemplate(Box::new(PlayerTemplate::new(1, "blueprint", 2, 10, 3))),
            )
            .unwrap();
        slots.mark_battle_baseline();
        let prepared = slots.clone();

        slots.update_player_template_team(slot, 2);
        assert!(!slots.has_battle_dirty());

        slots.update_player_template_team(slot, 3);
        assert!(slots.has_battle_dirty());
        assert!(matches!(slots.get(slot), Some(SlotValue::PlayerTemplate(template)) if template.team == 3));
        slots.reset_battle_state_from(&prepared);
        assert!(matches!(slots.get(slot), Some(SlotValue::PlayerTemplate(template)) if template.team == 2));
        assert!(!slots.has_battle_dirty());
    }

    #[test]
    fn entity_slots_restore_only_bits_written_in_current_battle() {
        let low = EntitySlotId(0);
        let high = EntitySlotId(65);
        let mut prepared = EntitySlotStorage::with_len(66);
        prepared.set(low, SlotValue::Text("baseline".to_owned())).unwrap();
        prepared.set(high, SlotValue::U64(7)).unwrap();
        prepared.mark_battle_baseline();
        let mut current = prepared.clone();

        current.set(high, SlotValue::U64(9)).unwrap();
        assert_eq!(current.battle_dirty_words.as_slice(), &[0, 0, 8]);
        current.reset_battle_state_from(&prepared);

        assert_eq!(current, prepared);
        assert!(!current.has_battle_dirty());
    }
}
