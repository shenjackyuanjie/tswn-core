use std::cmp::Ordering;

use crate::rc4::RC4;

use super::weapon::{WeaponBuild, WeaponKind};
use super::{
    NAME_MAX_LEN, NamerenaInput, PlayerClass, PlayerOverlay, PlayerSpec, PlayerStats, SkillBoost, SkillLoadoutSpec, TEAM_MAX_LEN,
    boss_append_attr, boss_combat_identity_override, boss_combat_name, boss_default_skill_levels, boss_display_name, median,
};

/// 属性修改器身份的冷数据；普通构建结果不分配此载荷。
/// 两个快照独立可选，保留自定义构建只提供其中一项的语义。
#[derive(Debug, Clone, Default)]
pub struct PreparedRinickData {
    /// 复活时重建八围的原始属性 `q[0..8]`。
    pub revive_attrs: Option<[u32; 8]>,
    /// 复活后生成分身所用的独立技能表快照。
    pub clone_skills: Option<SkillLoadoutSpec>,
}

/// 一名玩家的完整构建结果：身份、八围、状态、技能表与各类机制标记。
/// 不含本场战斗 RNG，可重复用于初始化多个对局。
#[derive(Debug, Clone)]
pub struct PreparedPlayer {
    pub id: usize,
    pub name: String,
    pub clan_name: String,
    pub id_key_name: String,
    pub display_name: String,
    pub class: PlayerClass,
    pub attrs: [u32; 8],
    pub status: PlayerStats,
    pub skills: SkillLoadoutSpec,
    /// 0.5.5 桂月奖杯注入的常驻 `charge` 标记：存在但不提供攻击倍率、也无法解除。
    pub permanent_charge: bool,
    pub covid_mask: bool,
    pub name_factor: f64,
    pub weapon_attr_bonus: [i32; 8],
    pub name_base: [u8; 128],
    pub raw_name_base: [u8; 128],
    pub clone_initially_boosted_mask: Option<u64>,
    pub clone_slot_boosts: [Option<(u8, u8)>; 2],
    /// 0.5.5 `l.e == "Rinick"`：属性修改器身份分支标记。
    pub rinick_identity: bool,
    /// 属性修改器身份的复活属性与分身技能快照；仅需要时分配。
    pub rinick: Option<Box<PreparedRinickData>>,
    pub overlay: Option<PlayerOverlay>,
}

/// 完成名字推导与同阵营团队强化的构建结果，不包含本场战斗 RNG。
///
/// `players` 仍以输入时分配的连续 ID 索引，`groups` 保存这些 ID；
/// 组内顺序会按构建规则排序以应用团队强化，不等于 Runtime 的随机行动顺序。
/// 同一构建结果可重复导入，不会因之后的战斗自动改变。
#[derive(Debug, Clone)]
pub struct PreparedRoster {
    pub players: Vec<PreparedPlayer>,
    pub groups: Vec<Vec<usize>>,
}

/// 召唤物种类：幻影、使魔与丧尸。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MinionKind {
    Shadow,
    Summon,
    Zombie,
}

/// 召唤物蓝图：按主人单独构建的玩家数据，外加召唤语义标记
/// （预留 ID 数、重铸时是否复用技能/状态、是否继承主人 DEF/RES）。
#[derive(Debug, Clone)]
pub struct PreparedMinionBlueprint {
    pub player: PreparedPlayer,
    pub kind: MinionKind,
    pub reserved_player_ids_before_spawn: usize,
    pub reuse_skills_on_recast: bool,
    pub reuse_stats_on_recast: bool,
    pub inherit_owner_def_res: bool,
}

/// 构建阵容的错误类型；当前没有可构造变体，Result 仅为保留既有接口形状。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PreparedRosterError {}

/// 单个玩家的构建中间态：名字、类别、名字基串与武器等，finish 后产出 `PreparedPlayer`。
#[derive(Debug, Clone)]
struct PlayerBuild {
    id: usize,
    name: String,
    clan_name: String,
    id_key_name: String,
    display_name: String,
    class: PlayerClass,
    name_base: [u8; 128],
    raw_name_base: [u8; 128],
    normal_raw_name_base: [u8; 128],
    action_order: [u32; 40],
    name_factor: f64,
    weapon: Option<WeaponBuild>,
    covid_mask: bool,
    overlay: Option<PlayerOverlay>,
}

impl PreparedRoster {
    /// 使用指定名字评估口径构建属性、技能与团队强化，不推进战斗。
    ///
    /// `input.seed` 不参与属性构建，仅在后续战斗初始化时使用；空阵容返回空结果。
    /// 输入解析的长度约束应已成立，`eval_rq` 沿用底层评估函数的参数语义。
    /// 当前 `PreparedRosterError` 没有可构造变体，Result 保留既有接口形状。
    pub fn build(input: &NamerenaInput, eval_rq: f64) -> Result<Self, PreparedRosterError> {
        Self::build_with_team_upgrades(input, eval_rq, true)
    }

    /// 控制初始输入角色的同组同 clan 强化；不影响名字系数、分组或派生单位规则。
    pub fn build_with_team_upgrades(
        input: &NamerenaInput,
        eval_rq: f64,
        team_upgrades: bool,
    ) -> Result<Self, PreparedRosterError> {
        let mut builds = Vec::new();
        let mut groups = Vec::with_capacity(input.groups.len());
        for raw_group in &input.groups {
            let mut group = Vec::with_capacity(raw_group.len());
            for spec in raw_group {
                let id = builds.len();
                builds.push(PlayerBuild::new(id, spec, eval_rq));
                group.push(id);
            }
            if !group.is_empty() {
                groups.push(group);
            }
        }
        apply_team_upgrades(&mut builds, &mut groups, team_upgrades);
        let mut build_order = (0..builds.len()).collect::<Vec<_>>();
        build_order.sort_by(|left, right| builds[*left].id_key_name.cmp(&builds[*right].id_key_name));
        let mut players = vec![None; builds.len()];
        for id in build_order {
            players[id] = Some(builds[id].clone().finish());
        }
        Ok(Self {
            players: players.into_iter().map(Option::unwrap).collect(),
            groups,
        })
    }
}

impl PreparedPlayer {
    /// Boss 的战斗名（归一化后），其余返回原名。
    pub fn combat_name(&self) -> &str {
        if self.class == PlayerClass::Boss {
            boss_combat_name(&self.name)
        } else {
            &self.name
        }
    }

    /// 按类型为该玩家生成召唤物蓝图：名字追加 `?<kind>` 后缀、按 Normal 类重新构建，
    /// 名字系数归零；使魔在 overlay 要求时继承主人的 DEF 与 RES。
    pub fn minion_blueprint(&self, kind: MinionKind, eval_rq: f64) -> PreparedMinionBlueprint {
        let (suffix, display_name) = match kind {
            MinionKind::Shadow => ("shadow", "幻影"),
            MinionKind::Summon => ("summon", "使魔"),
            MinionKind::Zombie => ("zombie", "丧尸"),
        };
        let name = format!("{}?{suffix}", self.combat_name());
        let spec = PlayerSpec {
            raw: format!("{name}@{}", self.clan_name),
            name: name.clone(),
            team: Some(self.clan_name.clone()),
            weapon: None,
            overlay: None,
            class: PlayerClass::Normal,
        };
        let mut build = PlayerBuild::new(0, &spec, eval_rq);
        build.name_factor = 0.0;
        build.weapon = None;
        let mut player = build.finish();
        let overlay = self.minion_overlay(kind);

        if let Some(attrs) = overlay.and_then(|overlay| overlay.attrs) {
            player.attrs = attrs.map(|value| value.max(0) as u32);
            if kind == MinionKind::Summon && overlay.is_some_and(|overlay| overlay.inherit_owner_def_res) {
                player.attrs[1] = self.attrs[1];
                player.attrs[5] = self.attrs[5];
            }
        } else {
            match kind {
                MinionKind::Shadow => player.attrs[7] /= 2,
                MinionKind::Summon => {
                    player.attrs[7] = (player.attrs[7] / 3).max(1);
                    player.attrs[0] = 0;
                    player.attrs[1] = self.attrs[1];
                    player.attrs[4] = 0;
                    player.attrs[5] = self.attrs[5];
                }
                MinionKind::Zombie => {
                    player.attrs[0] = 0;
                    player.attrs[6] = 0;
                    player.attrs[7] = (player.attrs[7] >> 1).max(1);
                }
            }
        }
        player.status = status_from_attrs(player.attrs, 0.0, true);
        player.class = PlayerClass::Clone;
        player.display_name = display_name.to_owned();
        player.name_factor = 0.0;
        player.weapon_attr_bonus = [0; 8];
        player.overlay = overlay.and_then(|overlay| overlay.child_player_overlay());

        player.skills = match (kind, overlay.and_then(|overlay| overlay.skills.as_ref())) {
            (MinionKind::Shadow | MinionKind::Zombie, Some(skills)) => SkillLoadoutSpec::generic_minion_overlay(skills),
            (MinionKind::Summon, Some(skills)) => SkillLoadoutSpec::summon_overlay(skills, true),
            (MinionKind::Shadow, None) => {
                let raw = player.name_base[64..68].iter().copied().min().unwrap_or(0);
                SkillLoadoutSpec::shadow_default(((i32::from(raw) - 10) / 2 + 36).max(0) as u32)
            }
            (MinionKind::Summon, None) => {
                let levels = std::array::from_fn(|slot| {
                    let offset = 64 + slot * 4;
                    u32::from(player.name_base[offset..offset + 4].iter().copied().min().unwrap_or(0).saturating_sub(10))
                });
                let mut order = [0usize, 1, 2];
                name_rng(&self.clan_name, &name).sort_list(&mut order);
                SkillLoadoutSpec::summon_default(levels, order)
            }
            (MinionKind::Zombie, None) => SkillLoadoutSpec::default(),
        };
        if kind == MinionKind::Shadow {
            player.status.move_point = if self.status.at_boost >= 3.0 { 2048 } else { -2048 };
        }

        let has_overlay_attrs = overlay.is_some_and(|overlay| overlay.attrs.is_some());
        PreparedMinionBlueprint {
            player,
            kind,
            reserved_player_ids_before_spawn: usize::from(matches!(kind, MinionKind::Summon | MinionKind::Zombie)),
            reuse_skills_on_recast: kind == MinionKind::Summon && overlay.is_none_or(|overlay| overlay.reuse_skills_on_recast),
            reuse_stats_on_recast: kind == MinionKind::Summon && !has_overlay_attrs,
            inherit_owner_def_res: kind == MinionKind::Summon
                && (!has_overlay_attrs || overlay.is_some_and(|overlay| overlay.inherit_owner_def_res)),
        }
    }

    /// 按小兵类型取对应 overlay，不存在返回 None。
    fn minion_overlay(&self, kind: MinionKind) -> Option<&crate::namerena::MinionOverlay> {
        let overlay = self.overlay.as_ref()?;
        match kind {
            MinionKind::Shadow => overlay.shadow.as_ref(),
            MinionKind::Summon => overlay.summon.as_ref(),
            MinionKind::Zombie => overlay.zombie.as_ref(),
        }
    }
}

/// 预先计算 score profile 共用的队名 KSA 状态。
pub fn score_profile_team_rng(team: &str) -> RC4 {
    assert!(team.len() <= TEAM_MAX_LEN, "score profile team name is too long");
    let mut key = [0u8; TEAM_MAX_LEN + 1];
    key[1..1 + team.len()].copy_from_slice(team.as_bytes());
    RC4::new(&key[..1 + team.len()], 1)
}

impl PlayerBuild {
    /// 从 `PlayerSpec` 构造构建态：校验长度上限、准备名字键与 RNG。
    fn new(id: usize, spec: &PlayerSpec, eval_rq: f64) -> Self {
        debug_assert!(spec.name.len() <= NAME_MAX_LEN);
        debug_assert!(spec.team.as_ref().is_none_or(|team| team.len() <= TEAM_MAX_LEN));
        let clan_name = spec.team.clone().unwrap_or_else(|| spec.name.clone());
        let combat_name = if spec.class == PlayerClass::Boss {
            boss_combat_name(&spec.name)
        } else {
            &spec.name
        };
        let mut name_key = [0u8; NAME_MAX_LEN + 1];
        name_key[1..1 + combat_name.len()].copy_from_slice(combat_name.as_bytes());
        let mut team_key = [0u8; TEAM_MAX_LEN + 1];
        team_key[1..1 + clan_name.len()].copy_from_slice(clan_name.as_bytes());
        let mut rand = RC4::new(&team_key[..1 + clan_name.len()], 1);
        rand.update(&name_key[..1 + combat_name.len()], 2);
        let mut name_base = map_name_base(&rand);
        let normal_raw_name_base = name_base;
        let mut raw_name_base = name_base;
        match spec.class {
            PlayerClass::Test1 => {
                for value in &mut name_base[..50] {
                    if *value < 12 {
                        *value = 63 - *value;
                    }
                }
            }
            PlayerClass::Test2 => {
                for value in &mut name_base[..50] {
                    if *value < 32 {
                        *value = 63 - *value;
                    }
                }
            }
            PlayerClass::TestEx => {
                for value in &mut name_base[6..50] {
                    if *value < 41 {
                        *value = (*value & 15) + 41;
                    }
                }
                for value in &mut name_base[50..] {
                    if *value < 16 {
                        *value += 32;
                    }
                }
                raw_name_base = name_base;
            }
            _ => {}
        }
        let mut action_order = std::array::from_fn(|index| index as u32);
        if spec
            .overlay
            .as_ref()
            .is_none_or(|overlay| overlay.skills.is_none() && overlay.effective_skills.is_none())
        {
            rand.sort_list(&mut action_order);
        }
        let name_factor = match spec.class {
            PlayerClass::Test1 | PlayerClass::Test2 | PlayerClass::TestEx => 0.0,
            _ if spec.overlay.as_ref().is_some_and(|overlay| !overlay.name_factor_enabled) => 0.0,
            _ => {
                let name = crate::namerena::eval_name::eval_str_common_with_rq(combat_name, true, eval_rq);
                let team = crate::namerena::eval_name::eval_str_common_with_rq(&clan_name, true, eval_rq);
                name.max(team - 6.0)
            }
        };
        let id_key_name = if clan_name.is_empty() || clan_name == spec.name {
            spec.name.clone()
        } else {
            format!("{}@{clan_name}", spec.name)
        };
        let display_name = if spec.class == PlayerClass::Boss {
            boss_display_name(&spec.name).to_owned()
        } else {
            spec.name.split(' ').next().unwrap_or_default().to_owned()
        };
        let has_diy = spec
            .overlay
            .as_ref()
            .is_some_and(|overlay| overlay.attrs.is_some() || overlay.skills.is_some() || overlay.effective_skills.is_some());
        let weapon_name = spec
            .weapon
            .as_deref()
            .or_else(|| spec.overlay.as_ref().and_then(|overlay| overlay.weapon.as_deref()));
        let combat_identity = boss_combat_identity_override(&id_key_name).unwrap_or(&id_key_name);
        let weapon = (!has_diy)
            .then(|| weapon_name.and_then(|name| WeaponBuild::parse(name, &clan_name, combat_identity)))
            .flatten();
        // 原版从武器名判断口罩，不要求命中特殊武器表。
        let covid_mask = weapon.is_some() && weapon_name.is_some_and(|name| name.ends_with("mask") || name.ends_with("口罩"));
        Self {
            id,
            name: spec.name.clone(),
            clan_name,
            id_key_name,
            display_name,
            class: spec.class,
            name_base,
            raw_name_base,
            normal_raw_name_base,
            action_order,
            name_factor,
            weapon,
            covid_mask,
            overlay: spec.overlay.clone(),
        }
    }

    /// 按另一玩家的 raw 名字基串强化自身名字基串；TestEx 不参与强化。
    fn upgrade(&mut self, other: &Self) {
        if self.class == PlayerClass::TestEx {
            return;
        }
        for index in 7..128 {
            if other.raw_name_base[index - 1] == self.raw_name_base[index] && other.raw_name_base[index] > self.name_base[index] {
                self.name_base[index] = other.raw_name_base[index];
            }
        }
        if self.name == self.clan_name {
            for index in 5..128 {
                if other.raw_name_base[index - 2] == self.raw_name_base[index]
                    && other.raw_name_base[index] > self.name_base[index]
                {
                    self.name_base[index] = other.raw_name_base[index];
                }
            }
        }
    }

    /// 收尾构建：武器前置强化、属性中位数换算与技能装载，产出 `PreparedPlayer`。
    fn finish(mut self) -> PreparedPlayer {
        if let Some(weapon) = &mut self.weapon {
            weapon.pre_upgrade(&self.raw_name_base, &mut self.name_base);
        }
        let mut head: [u8; 10] = self.name_base[..10].try_into().expect("name head has fixed size");
        head.sort_unstable();
        let mut attrs = [0u32; 8];
        for (attr, offset) in attrs[..7].iter_mut().zip((10..31).step_by(3)) {
            *attr = u32::from(median(
                self.name_base[offset],
                self.name_base[offset + 1],
                self.name_base[offset + 2],
            ));
        }
        attrs[7] = 154 + u32::from(head[3]) + u32::from(head[4]) + u32::from(head[5]) + u32::from(head[6]);
        if let Some(overlay_attrs) = self.overlay.as_ref().and_then(|overlay| overlay.attrs) {
            attrs = overlay_attrs.map(|value| value.max(0) as u32);
        } else if self.class == PlayerClass::Boss {
            for (attr, bonus) in attrs.iter_mut().zip(boss_append_attr(&self.name)) {
                *attr = (*attr as i32 + bonus).max(0) as u32;
            }
        }

        let mut levels = [0u32; 40];
        let mut boosted = [false; 40];
        let mut boosts: [Option<SkillBoost>; 40] = std::array::from_fn(|_| None);
        let mut slot_skill_keys = [None; 16];
        let effective_skills = self.overlay.as_ref().and_then(|overlay| overlay.effective_skills.as_deref());
        let overlay_skills = self
            .overlay
            .as_ref()
            .and_then(|overlay| overlay.skills.as_deref())
            .or_else(|| effective_skills.map(|_| &[][..]));
        if overlay_skills.is_none() && self.class != PlayerClass::Boss {
            for (slot, offset) in (64..128).step_by(4).enumerate() {
                let small = self.name_base[offset..offset + 4].iter().copied().min().unwrap();
                let key = self.action_order[slot] as usize;
                if small <= 10 || key >= 35 {
                    continue;
                }
                levels[key] = u32::from(small - 10);
                boosted[key] = self.raw_name_base[offset..offset + 4].iter().copied().min().unwrap() <= 10;
                slot_skill_keys[slot] = Some(key);
            }
        }
        if overlay_skills.is_none() && self.class == PlayerClass::Boss {
            // 对应 0.5.5 中位于武器 preUpgrade 之后、postUpgrade 之前的 `ac()`。
            for &(key, level) in boss_default_skill_levels(&self.name) {
                levels[key] = level;
            }
        }
        // Clever Boss 使用全部原版三十五项技能，不受名字推导或槽位翻倍影响。
        if overlay_skills.is_none() && self.class == PlayerClass::Boss && self.name == "clever" {
            levels[..35].fill(106);
        }
        let rinick_identity = self.weapon.as_ref().is_some_and(|weapon| weapon.is_rinick_identity());
        let mut rinick_revive_attrs = None;
        let mut rinick_clone_skills = None;
        if let Some(weapon) = &self.weapon {
            if rinick_identity {
                rinick_revive_attrs = Some(attrs);
                // 分身 `az()` 会重新解析武器并走非身份分支的 `b6()`（0 级抬到 4、其余翻倍），
                // 但它的 `E` 列表为空，`bs()` 里所有强化标记都视为未强化；随后才做末位翻倍
                // 与槽位强化。这里按同一顺序生成快照。
                let mut clone_levels = levels;
                for &key in &self.action_order {
                    let key = key as usize;
                    clone_levels[key] = if clone_levels[key] == 0 {
                        4
                    } else {
                        clone_levels[key].saturating_mul(2)
                    };
                }
                let mut clone_boosted = [false; 40];
                let mut clone_boosts: [Option<SkillBoost>; 40] = std::array::from_fn(|_| None);
                apply_plain_last_doubling(&mut clone_levels, &mut clone_boosted, &mut clone_boosts, &self.action_order);
                apply_plain_slot_boosts(
                    &mut clone_levels,
                    &mut clone_boosted,
                    &mut clone_boosts,
                    &self.action_order,
                    &self.name_base,
                );
                rinick_clone_skills = Some(SkillLoadoutSpec::standard(
                    &clone_levels,
                    &clone_boosted,
                    &clone_boosts,
                    &self.action_order,
                ));
            }
            weapon.post_upgrade(&mut attrs, &mut levels, &mut boosted, &self.action_order);
        }
        let clone_initially_boosted_mask = (overlay_skills.is_none()
            && self.weapon.is_none()
            && matches!(self.class, PlayerClass::Test1 | PlayerClass::Test2 | PlayerClass::TestEx))
        .then(|| {
            let mut mask = 0u64;
            for (slot, offset) in (64..128).step_by(4).enumerate() {
                let Some(key) = slot_skill_keys[slot] else {
                    continue;
                };
                if self.normal_raw_name_base[offset..offset + 4].iter().copied().min().unwrap() <= 10 {
                    mask |= 1u64 << key;
                }
            }
            mask
        });
        let clone_slot_boosts = [(14usize, 60usize, 61usize), (15, 62, 63)].map(|(slot, left, right)| {
            slot_skill_keys[slot].map(|key| {
                (
                    key.try_into().expect("clone skill key must fit u8"),
                    self.name_base[left].min(self.name_base[right]),
                )
            })
        });
        // 0.5.5 的 Boss 技能装配只调用 `W()`，不参与末位翻倍与槽位强化；属性修改器身份分支
        // 已在 `b6()` 中追加技能并由 `bs()` 的末位翻倍强化 `SklYuriControl`，这里不再重复。
        if overlay_skills.is_none() && self.class != PlayerClass::Boss && !rinick_identity {
            apply_plain_last_doubling(&mut levels, &mut boosted, &mut boosts, &self.action_order);
        }
        // 0.5.5 `BoostPassive(k2[14]/k2[15])` 按洗牌后位置生效，与键是否为被动无关。
        if overlay_skills.is_none() && self.class != PlayerClass::Boss {
            apply_plain_slot_boosts(&mut levels, &mut boosted, &mut boosts, &self.action_order, &self.name_base);
        }

        let scale = |value: i32, factor: i32| (value as f64 * (1.0 - self.name_factor / factor as f64)).round() as i32;
        let attr_sum = attrs[..7].iter().sum();
        let atk_sum = (attrs[0] as i32 - attrs[1] as i32 + attrs[2] as i32 + attrs[4] as i32 - attrs[5] as i32) * 2
            + attrs[3] as i32
            + attrs[6] as i32;
        let mut status = PlayerStats {
            alive: self.class != PlayerClass::Seed,
            hp: attrs[7] as i32,
            max_hp: attrs[7] as i32,
            attack: scale(attrs[0] as i32, 128),
            defense: scale(attrs[1] as i32, 128),
            speed: scale(attrs[2] as i32, 128) + 160,
            agility: scale(attrs[3] as i32, 128),
            magic: scale(attrs[4] as i32, 128),
            magic_point: scale(attrs[6] as i32, 80) >> 1,
            resistance: scale(attrs[5] as i32, 128),
            wisdom: scale(attrs[6] as i32, 80),
            attr_sum,
            atk_sum,
            all_sum: attr_sum * 3 + attrs[7],
            ..PlayerStats::default()
        };
        // 实验体是正式 Boss，但名字不派生属性：固定七围 80、体力 100、初始 MP 1000。
        // 这是它第一阶段的冷快照，二、三阶段由异常再生在 Runtime 内爬升
        // （120/200 与 160/300），因此这里只负责起始值；替换同样要落到复制到
        // Runtime 模板中的可观察冷快照上。
        if self.class == PlayerClass::Boss && self.name == "testsubject" {
            self.name_factor = 0.0;
            attrs = [80, 80, 80, 80, 80, 80, 80, 100];
            status = status_from_attrs(attrs, self.name_factor, true);
            status.magic_point = 1000;
        }
        // Squall 与 smdd 的 106 只是外显值；实际战斗速度按普通公式补上 160。
        if self.class == PlayerClass::Boss
            && matches!(
                self.name.as_str(),
                "robot" | "Squall" | "smdd" | "新纪元" | "TigerStar" | "Shabby_fish" | "rc" | "ReturnVoid"
            )
        {
            self.name_factor = 0.0;
            attrs = [106, 106, 106, 106, 106, 106, 106, 360];
            status = status_from_attrs(attrs, 0.0, true);
            status.speed = 266;
        }
        // MD5大作战：引擎八围固定 106、HP 389，实战速度 266；MD5 公式使用独立的展示数值。
        if self.class == PlayerClass::Boss && self.name == "md5" {
            self.name_factor = 0.0;
            attrs = [106, 106, 106, 106, 106, 106, 106, 389];
            status = status_from_attrs(attrs, 0.0, true);
            status.speed = 266;
        }
        // 咦：固定属性，外显速度 89，实战速度 249。
        if self.class == PlayerClass::Boss && self.name == "咦" {
            self.name_factor = 0.0;
            attrs = [99, 87, 89, 82, 98, 89, 56, 487];
            status = status_from_attrs(attrs, 0.0, true);
            status.attack = 99;
            status.defense = 87;
            status.speed = 249;
            status.agility = 82;
            status.magic = 98;
            status.resistance = 89;
            status.wisdom = 89;
            status.hp = 487;
            status.max_hp = 487;
        }
        // 琪露诺：从固定参考版本初始化得到的属性，速度另补行动条基值。
        if self.class == PlayerClass::Boss && self.name == "cirno" {
            self.name_factor = 0.0;
            attrs = [44, 39, 54, 44, 45, 54, 63, 810];
            status = status_from_attrs(attrs, 0.0, true);
            status.speed = 214;
        }
        // 冴月麟的负攻击属性保留在有符号 status 中，避免转为 u32 后溢出。
        if self.class == PlayerClass::Boss && matches!(self.name.as_str(), "rin" | "megia") {
            self.name_factor = 0.0;
            attrs = if self.name == "rin" {
                [0, 963, 14, 963, 0, 963, 63, 1000]
            } else {
                [63, 63, 63, 63, 63, 63, 63, 399]
            };
            status = status_from_attrs(attrs, 0.0, true);
            status.speed = attrs[2] as i32 + 160;
            if self.name == "rin" {
                status.attack = -26;
                status.magic = -26;
                status.attr_sum = 2914;
                status.atk_sum = -2902;
                status.all_sum = 9742;
            }
        }
        // 露米娅的固定八围来自参考角色初始化。
        if self.class == PlayerClass::Boss && self.name == "rumia" {
            self.name_factor = 0.0;
            attrs = [49, 64, 44, 39, 44, 64, 44, 1000];
            status = status_from_attrs(attrs, 0.0, true);
            status.speed = 204;
        }
        // 东方角色采用固定八围；行动速度保留原版 +160 基值。
        if self.class == PlayerClass::Boss
            && let Some(fixed) = match boss_combat_name(&self.name) {
                // Huaji 原站初始化后的内部八围，速度仍加 160。
                "tigershark" => Some([80, 79, 129, 107, 115, 106, 59, 360]),
                "dark" => Some([100, 102, 73, 72, 97, 92, 59, 425]),
                "hell" => Some([73, 69, 99, 102, 67, 57, 112, 369]),
                "ironbird" => Some([63, 63, 63, 63, 63, 63, 63, 500]),
                "reimu" => Some([44, 59, 35, 44, 54, 59, 59, 1000]),
                "marisa" => Some([44, 39, 57, 49, 64, 54, 63, 860]),
                "daiyousei" => Some([30, 44, 46, 49, 41, 49, 54, 1200]),
                "hong" => Some([50, 72, 39, 49, 24, 39, 44, 1018]),
                "koakuma" => Some([39, 44, 46, 45, 44, 76, 44, 953]),
                "patchouli" => Some([30, 34, 36, 41, 84, 59, 83, 720]),
                "sakuya" => Some([45, 31, 54, 78, 54, 55, 61, 780]),
                "remilia" => Some([61, 46, 63, 44, 53, 54, 46, 1100]),
                "flandre" => Some([83, 49, 49, 44, 34, 54, 45, 1050]),
                "letty" => Some([27, 49, 55, 41, 62, 62, 58, 740]),
                "chen" => Some([39, 39, 75, 68, 14, 54, 39, 820]),
                "alice" => Some([24, 64, 59, 54, 74, 64, 83, 1200]),
                "phantom" => Some([30, 44, 41, 44, 44, 44, 44, 1497]),
                "youmu" => Some([51, 39, 80, 61, 34, 39, 47, 790]),
                "yuyuko" => Some([36, 54, 49, 63, 66, 36, 60, 736]),
                "ran" => Some([44, 44, 54, 54, 58, 62, 79, 800]),
                "yukari" => Some([63, 54, 45, 43, 71, 54, 72, 900]),
                "AL1S" => Some([54, 54, 34, 49, 84, 59, 64, 800]),
                "fox1" => Some([59, 49, 54, 54, 44, 44, 54, 660]),
                "fox2" => Some([39, 49, 44, 64, 59, 64, 64, 670]),
                "fox3" => Some([44, 74, 57, 44, 34, 39, 54, 730]),
                "fox4" => Some([64, 34, 39, 54, 39, 44, 49, 550]),
                "ribbit1" => Some([44, 59, 49, 59, 44, 59, 59, 670]),
                "ribbit2" => Some([59, 54, 54, 59, 34, 44, 54, 720]),
                "ribbit3" => Some([74, 44, 44, 39, 44, 44, 59, 540]),
                "ribbit4" => Some([59, 39, 49, 69, 54, 59, 54, 530]),
                _ => None,
            }
        {
            self.name_factor = 0.0;
            attrs = fixed;
            // 只调整兔狐普通入口，隐藏备份仍使用完整参考八围。
            if let Some(balance) = super::boss_squad_balance(&self.name) {
                for attr in &mut attrs {
                    *attr = (f64::from(*attr) * balance.attr_scale).round().max(1.0) as u32;
                }
            }
            status = status_from_attrs(attrs, 0.0, true);
            status.speed = attrs[2] as i32 + 160;
        }
        // 被子是后排 Boss：1000 HP、其余 100，速度同样不追加 160 点。
        if self.class == PlayerClass::Boss && self.name == "quilt" {
            self.name_factor = 0.0;
            attrs = [100, 100, 100, 100, 100, 100, 100, 1000];
            status = status_from_attrs(attrs, 0.0, true);
            status.speed = 100;
        }
        // Clever Boss 固定外显90七围，速度按普通公式还原，内部其余属性为54。
        if self.class == PlayerClass::Boss && self.name == "clever" {
            self.name_factor = 0.0;
            attrs = [54, 54, 54, 54, 54, 54, 54, 360];
            status = status_from_attrs(attrs, 0.0, true);
        }
        // 餐厅按外显七围减去 36，实际速度 160 单独保留，显示层固定显示 14。
        if self.class == PlayerClass::Boss && self.name == "会员制餐厅" {
            self.name_factor = 0.0;
            attrs = [11, 45, 14, 19, 19, 8, 10, 114];
            status = status_from_attrs(attrs, 0.0, true);
            status.speed = 160;
            status.attack -= 36;
            status.defense -= 36;
            status.agility -= 36;
            status.magic -= 36;
            status.resistance -= 36;
            status.wisdom -= 36;
        }
        // RC 保留极低但非零的选敌权重，召唤物不在场时仍可被正常攻击。
        if self.class == PlayerClass::Boss && self.name == "rc" {
            status.attract = 0.000001;
        }
        let mut skills = overlay_skills.map_or_else(
            || SkillLoadoutSpec::standard(&levels, &boosted, &boosts, &self.action_order),
            |skills| SkillLoadoutSpec::player_overlay(skills, effective_skills),
        );
        if let Some(overlay) = &self.overlay {
            if overlay.auto_effective_skills && self.class != PlayerClass::Boss {
                skills.enable_auto_effective_skills();
                if let Some(clone) = &mut rinick_clone_skills {
                    clone.enable_auto_effective_skills();
                }
            }
            if skills.effective_skill_weights.is_some() {
                skills.effective_skill_redistribution = overlay.effective_skill_redistribution;
                if let Some(adjustment) = &overlay.effective_skill_adjustment {
                    skills.effective_skill_adjustment = Some(adjustment.clone());
                }
            }
        }
        let mut permanent_charge = false;
        if let Some(weapon) = &self.weapon {
            let kind = weapon.kind();
            skills.append_weapon_skills(kind, rinick_identity);
            permanent_charge = kind == WeaponKind::GuiYue;
        }
        let weapon_attr_bonus = self.weapon.as_ref().map_or([0; 8], |weapon| weapon.attr_bonus);
        PreparedPlayer {
            id: self.id,
            name: self.name,
            clan_name: self.clan_name,
            id_key_name: self.id_key_name,
            display_name: self.display_name,
            class: self.class,
            attrs,
            status,
            skills,
            permanent_charge,
            covid_mask: self.covid_mask,
            name_factor: self.name_factor,
            weapon_attr_bonus,
            name_base: self.name_base,
            raw_name_base: self.raw_name_base,
            clone_initially_boosted_mask,
            clone_slot_boosts,
            rinick_identity,
            rinick: (rinick_revive_attrs.is_some() || rinick_clone_skills.is_some()).then(|| {
                Box::new(PreparedRinickData {
                    revive_attrs: rinick_revive_attrs,
                    clone_skills: rinick_clone_skills,
                })
            }),
            overlay: self.overlay,
        }
    }
}

/// 0.5.5 `bs()` 的末位翻倍：`k2` 顺序里最后一个未强化的 `ActionSkill` 等级翻倍。
fn apply_plain_last_doubling(
    levels: &mut [u32; 40],
    boosted: &mut [bool; 40],
    boosts: &mut [Option<SkillBoost>; 40],
    action_order: &[u32; 40],
) {
    for &key in action_order.iter().rev() {
        let key = key as usize;
        if key >= 25 || levels[key] == 0 || boosted[key] {
            continue;
        }
        let base = levels[key];
        levels[key] = base.saturating_mul(2);
        boosted[key] = true;
        boosts[key] = Some(SkillBoost::LastBoost(base));
        break;
    }
}

/// 0.5.5 `bs()` 的 `BoostPassive(k2[14]/k2[15])`：按洗牌后位置追加与名字表相关的小额等级。
fn apply_plain_slot_boosts(
    levels: &mut [u32; 40],
    boosted: &mut [bool; 40],
    boosts: &mut [Option<SkillBoost>; 40],
    action_order: &[u32; 40],
    name_base: &[u8; 128],
) {
    for (slot, left, right) in [(14usize, 60usize, 61usize), (15, 62, 63)] {
        let key = action_order[slot] as usize;
        if key >= 35 || levels[key] == 0 || boosted[key] {
            continue;
        }
        let base = levels[key];
        let amount = u32::from(name_base[left].min(name_base[right])).min(base);
        levels[key] = base.saturating_add(amount);
        boosted[key] = true;
        boosts[key] = Some(SkillBoost::SlotBoost { base, boost: amount });
    }
}

/// 对同组玩家按比较序应用互相强化；enabled 为 false 时只排序不强化。
fn apply_team_upgrades(players: &mut [PlayerBuild], groups: &mut [Vec<usize>], enabled: bool) {
    for group in groups {
        group.sort_by(|left, right| compare_builds(&players[*left], &players[*right]));
        if !enabled {
            continue;
        }
        for left_index in 0..group.len() {
            for right_index in (left_index + 1)..group.len() {
                let left_id = group[left_index];
                let right_id = group[right_index];
                if players[left_id].clan_name != players[right_id].clan_name {
                    continue;
                }
                let (left, right) = two_mut(players, left_id, right_id);
                left.upgrade(right);
                right.upgrade(left);
            }
        }
    }
}

/// 构建态排序：Boss 身份优先，其次按 id。
fn compare_builds(left: &PlayerBuild, right: &PlayerBuild) -> Ordering {
    boss_combat_identity_override(&left.id_key_name)
        .unwrap_or(&left.id_key_name)
        .cmp(boss_combat_identity_override(&right.id_key_name).unwrap_or(&right.id_key_name))
        .then_with(|| left.id.cmp(&right.id))
}

/// 同时取两个下标的可变引用（按大小序拆分切片避免借用冲突）。
fn two_mut(values: &mut [PlayerBuild], left: usize, right: usize) -> (&mut PlayerBuild, &mut PlayerBuild) {
    if left < right {
        let (before, after) = values.split_at_mut(right);
        (&mut before[left], &mut after[0])
    } else {
        let (before, after) = values.split_at_mut(left);
        (&mut after[0], &mut before[right])
    }
}

/// 把 RNG 状态映射为可用名字基串（过滤区间并压缩到 0..63）。
fn map_name_base(rand: &RC4) -> [u8; 128] {
    let mut output = [0u8; 128];
    let mut index = 0;
    for &value in &rand.main_val {
        let mapped = ((u32::from(value) * 181) + 160) & 255;
        if (89..217).contains(&mapped) {
            output[index] = (mapped & 63) as u8;
            index += 1;
        }
    }
    assert_eq!(index, output.len());
    output
}

/// 按队伍与名字派生 RC4：先以队伍键初始化，再用名字键更新。
fn name_rng(team: &str, name: &str) -> RC4 {
    let mut team_key = [0u8; TEAM_MAX_LEN + 1];
    team_key[1..1 + team.len()].copy_from_slice(team.as_bytes());
    let mut name_key = [0u8; NAME_MAX_LEN + 1];
    name_key[1..1 + name.len()].copy_from_slice(name.as_bytes());
    let mut rng = RC4::new(&team_key[..1 + team.len()], 1);
    rng.update(&name_key[..1 + name.len()], 2);
    rng
}

/// 把 8 项属性与名字系数换算为 `PlayerStats`。
pub fn status_from_attrs(attrs: [u32; 8], name_factor: f64, alive: bool) -> PlayerStats {
    let scale = |value: i32, factor: i32| (value as f64 * (1.0 - name_factor / factor as f64)).round() as i32;
    let attr_sum = attrs[..7].iter().sum();
    let atk_sum = (attrs[0] as i32 - attrs[1] as i32 + attrs[2] as i32 + attrs[4] as i32 - attrs[5] as i32) * 2
        + attrs[3] as i32
        + attrs[6] as i32;
    let wisdom = scale(attrs[6] as i32, 80);
    PlayerStats {
        alive,
        hp: attrs[7] as i32,
        max_hp: attrs[7] as i32,
        attack: scale(attrs[0] as i32, 128),
        defense: scale(attrs[1] as i32, 128),
        speed: scale(attrs[2] as i32, 128) + 160,
        agility: scale(attrs[3] as i32, 128),
        magic: scale(attrs[4] as i32, 128),
        magic_point: wisdom >> 1,
        resistance: scale(attrs[5] as i32, 128),
        wisdom,
        attr_sum,
        atk_sum,
        all_sum: attr_sum * 3 + attrs[7],
        ..PlayerStats::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_roster_builds_representative_inputs_deterministically() {
        let raw = concat!(
            "alice@red+剁手刀\n",
            "covid@!\n",
            "target@\u{0002}\n",
            r#"diy@red+diy[72,39,69,76,67,66,36,84]{"sklfire":5,"sklheal":"40+30"}"#,
            "\n\nplain@blue"
        );
        let input = NamerenaInput::parse(raw).unwrap();
        let first = PreparedRoster::build(&input, crate::namerena::eval_name::DEFAULT_EVAL_RQ).unwrap();
        let second = PreparedRoster::build(&input, crate::namerena::eval_name::DEFAULT_EVAL_RQ).unwrap();

        assert_eq!(first.groups, vec![vec![0, 1, 3, 2], vec![4]]);
        assert_eq!(first.players.len(), 5);
        for (id, (left, right)) in first.players.iter().zip(&second.players).enumerate() {
            assert_eq!(left.id, id);
            assert_eq!(left.attrs, right.attrs);
            assert_eq!(left.status, right.status);
            assert_eq!(left.skills, right.skills);
            assert!(left.status.max_hp > 0);
        }
        let diy = &first.players[3];
        assert_eq!(diy.attrs, [36, 3, 33, 40, 31, 30, 0, 84]);
        assert_eq!(diy.skills.entries.iter().find(|entry| entry.key == 0).unwrap().level, 5);
        assert_eq!(diy.skills.entries.iter().find(|entry| entry.key == 15).unwrap().level, 70);
    }

    #[test]
    fn boss_build_installs_default_ac_skills() {
        let input = NamerenaInput::parse("sonic@!\nyuri@!\naokiji@!\nmosquito@!").unwrap();
        let roster = PreparedRoster::build(&input, crate::namerena::eval_name::DEFAULT_EVAL_RQ).unwrap();
        let level = |player: &PreparedPlayer, key: usize| {
            player.skills.entries.iter().find(|entry| entry.key == key).map_or(0, |entry| entry.level)
        };

        let sonic = &roster.players[0];
        assert_eq!(level(sonic, 6), 48);
        assert_eq!(level(sonic, 7), 48);
        assert_eq!(level(sonic, 30), 48);
        assert_eq!(sonic.skills.post_damage_order, vec![30]);

        let yuri = &roster.players[1];
        assert_eq!(level(yuri, 25), 48);
        assert_eq!(level(yuri, 27), 48);

        assert_eq!(level(&roster.players[2], 1), 80);
        assert_eq!(level(&roster.players[3], 4), 100);
    }

    #[test]
    fn native_minion_blueprints_apply_overlay_data() {
        let raw = r#"owner@same+ol:{"attrs":[86,86,86,86,86,86,86,300],"skills":{"sklshadow":10,"sklsummon":10,"sklzombie":10},"shadow":{"attrs":[46,47,48,49,50,51,52,200],"skills":{"phantom:sklpossess":9}},"summon":{"attrs":[50,51,52,53,54,55,56,180],"skills":{"normal:sklrapid":9,"sklfire1":5,"summon:sklexplode":3},"reuse_skills_on_recast":true,"inherit_owner_def_res":true},"zombie":{"attrs":[40,41,42,43,44,45,46,90],"skills":{"normal:sklheal":7}}}"#;
        let input = NamerenaInput::parse(raw).unwrap();
        let owner = PreparedRoster::build(&input, crate::namerena::eval_name::DEFAULT_EVAL_RQ)
            .unwrap()
            .players
            .remove(0);

        let shadow = owner.minion_blueprint(MinionKind::Shadow, crate::namerena::eval_name::DEFAULT_EVAL_RQ);
        let summon = owner.minion_blueprint(MinionKind::Summon, crate::namerena::eval_name::DEFAULT_EVAL_RQ);
        let zombie = owner.minion_blueprint(MinionKind::Zombie, crate::namerena::eval_name::DEFAULT_EVAL_RQ);

        assert_eq!(shadow.player.attrs, [10, 11, 12, 13, 14, 15, 16, 200]);
        assert_eq!(summon.player.attrs, [14, 50, 16, 17, 18, 50, 20, 180]);
        assert_eq!(zombie.player.attrs, [4, 5, 6, 7, 8, 9, 10, 90]);
        assert_eq!(shadow.player.class, PlayerClass::Clone);
        assert_eq!(summon.reserved_player_ids_before_spawn, 1);
        assert!(summon.reuse_skills_on_recast);
        assert!(!summon.reuse_stats_on_recast);
        assert!(summon.inherit_owner_def_res);
        assert_eq!(zombie.reserved_player_ids_before_spawn, 1);
    }

    #[test]
    fn team_upgrade_option_only_changes_matching_initial_players() {
        let rq = crate::namerena::eval_name::DEFAULT_EVAL_RQ;
        for raw in [
            "bob@red\nalice@red\nother@blue\n\nsolo@green",
            "bob@red\nother@blue\n\nalice@red",
            "bob@red\nalice@blue\n\nsolo@green",
        ] {
            let input = NamerenaInput::parse(raw).unwrap();
            let default = PreparedRoster::build(&input, rq).unwrap();
            let enabled = PreparedRoster::build_with_team_upgrades(&input, rq, true).unwrap();
            let disabled = PreparedRoster::build_with_team_upgrades(&input, rq, false).unwrap();
            assert_eq!(default.groups, enabled.groups);
            assert_eq!(enabled.groups, disabled.groups);
            for ((a, b), c) in default.players.iter().zip(&enabled.players).zip(&disabled.players) {
                assert_eq!(a.attrs, b.attrs);
                assert_eq!(a.skills, b.skills);
                assert_eq!(a.name_base, b.name_base);
                assert_eq!(b.raw_name_base, c.raw_name_base);
                assert_eq!(b.name_factor, c.name_factor);
                assert_eq!((b.id, &b.id_key_name), (c.id, &c.id_key_name));
            }
            let changed = enabled
                .players
                .iter()
                .zip(&disabled.players)
                .any(|(a, b)| a.attrs != b.attrs || a.skills != b.skills);
            assert_eq!(changed, raw.starts_with("bob@red\nalice@red"));
            if raw.starts_with("bob@red\nalice@red") {
                assert_eq!(enabled.players[2].attrs, disabled.players[2].attrs);
                assert_eq!(enabled.players[2].skills, disabled.players[2].skills);
                assert_eq!(enabled.players[3].attrs, disabled.players[3].attrs);
            }
        }
    }

    #[test]
    fn native_team_upgrade_keeps_dense_ids_and_group_layout() {
        let input = NamerenaInput::parse("alice@red\nbob@red\n\nsolo").unwrap();
        let roster = PreparedRoster::build(&input, crate::namerena::eval_name::DEFAULT_EVAL_RQ).unwrap();
        assert_eq!(roster.groups, vec![vec![0, 1], vec![2]]);
        assert_eq!(roster.players.iter().map(|player| player.id).collect::<Vec<_>>(), vec![0, 1, 2]);
        assert_eq!(roster.players[0].clan_name, "red");
        assert_eq!(roster.players[1].clan_name, "red");
        assert_eq!(roster.players[2].clan_name, "solo");
    }

    #[test]
    fn ikaruga_wisdom_and_initial_mp_include_the_boss_bonus() {
        let input = NamerenaInput::parse("ikaruga@!").unwrap();
        let roster = PreparedRoster::build(&input, crate::namerena::eval_name::DEFAULT_EVAL_RQ).unwrap();
        let boss = &roster.players[0];
        // 名字底数的最后一组三元组是智慧，斑鸠额外加 0x21。
        let mut triplet = [boss.name_base[28], boss.name_base[29], boss.name_base[30]];
        triplet.sort_unstable();
        let raw_wisdom = u32::from(triplet[1]) + 33;
        let wisdom = (f64::from(raw_wisdom) * (1.0 - boss.name_factor / 80.0)).round() as i32;
        assert_eq!(boss.attrs[6], raw_wisdom);
        assert_eq!(boss.status.wisdom, wisdom);
        assert_eq!(boss.status.magic_point, wisdom >> 1);
    }

    fn skill_entry(player: &PreparedPlayer, key: usize) -> Option<&crate::namerena::SkillEntrySpec> {
        player.skills.entries.iter().find(|entry| entry.key == key)
    }

    #[test]
    fn rinick_identity_weapon_rewrites_skills_and_records_revive_attrs() {
        let input = NamerenaInput::parse("Rinick@Rinick+属性修改器").unwrap();
        let roster = PreparedRoster::build(&input, crate::namerena::eval_name::DEFAULT_EVAL_RQ).unwrap();
        let rinick = &roster.players[0];
        assert!(rinick.rinick_identity);
        let revive_attrs = rinick
            .rinick
            .as_ref()
            .and_then(|data| data.revive_attrs)
            .expect("identity build should record revive attrs");
        assert_eq!(rinick.attrs[..7], [63; 7]);
        assert_eq!(rinick.attrs[7], revive_attrs[7].max(324));

        // `b6()` 身份分支给全部被动（键 25..34）发 16 级或补 16 级。
        for key in 25..35 {
            let entry = skill_entry(rinick, key).unwrap_or_else(|| panic!("passive lane {key} missing"));
            assert!(entry.level >= 16, "passive lane {key} level {}", entry.level);
        }
        let ice_age = skill_entry(rinick, crate::namerena::WEAPON_RINICK_ICE_AGE_SKILL_KEY).expect("ice age lane");
        assert_eq!((ice_age.level, ice_age.boosted, ice_age.boost.clone()), (20, false, None));
        let yuri = skill_entry(rinick, crate::namerena::WEAPON_RINICK_YURI_CONTROL_SKILL_KEY).expect("yuri lane");
        assert_eq!(yuri.level, 20);
        assert!(yuri.boosted);
        assert_eq!(yuri.boost, Some(SkillBoost::LastBoost(10)));
        let tail = &rinick.skills.active_order[rinick.skills.active_order.len() - 2..];
        assert_eq!(
            tail,
            [
                crate::namerena::WEAPON_RINICK_ICE_AGE_SKILL_KEY,
                crate::namerena::WEAPON_RINICK_YURI_CONTROL_SKILL_KEY
            ]
        );
        // 身份分支的末位翻倍已由追加的 `SklYuriControl` 消耗，普通技能不再获得 `LastBoost`。
        assert!(
            rinick
                .skills
                .entries
                .iter()
                .all(|entry| !(entry.key < 25 && matches!(entry.boost, Some(SkillBoost::LastBoost(_)))))
        );
        // 分身重跑非身份 `b6()`：未分配的技能键会被抬到 4 级，且不会追加任何武器技能。
        let clone_skills = rinick
            .rinick
            .as_ref()
            .and_then(|data| data.clone_skills.as_ref())
            .expect("identity build should snapshot clone skills");
        assert!(clone_skills.entries.iter().all(|entry| entry.key < 44));
        assert!(clone_skills.entries.iter().any(|entry| entry.level == 4 && !entry.boosted));
    }

    #[test]
    fn rinick_prepared_snapshot_clone_keeps_original_attrs() {
        let input = NamerenaInput::parse("Rinick@Rinick+属性修改器").unwrap();
        let roster = PreparedRoster::build(&input, crate::namerena::eval_name::DEFAULT_EVAL_RQ).unwrap();
        let original = &roster.players[0];
        let original_attrs = original.rinick.as_ref().unwrap().revive_attrs;
        let mut copied = original.clone();
        copied.rinick.as_mut().unwrap().revive_attrs = Some([1; 8]);
        copied.rinick.as_mut().unwrap().clone_skills = None;
        assert_eq!(original.rinick.as_ref().unwrap().revive_attrs, original_attrs);
        assert!(original.rinick.as_ref().unwrap().clone_skills.is_some());
    }

    #[test]
    fn rinick_non_identity_weapon_rewrites_every_lane_without_appending_skills() {
        let input = NamerenaInput::parse("alice@Rinick+属性修改器").unwrap();
        let roster = PreparedRoster::build(&input, crate::namerena::eval_name::DEFAULT_EVAL_RQ).unwrap();
        let player = &roster.players[0];
        assert!(!player.rinick_identity);
        assert!(player.rinick.as_ref().and_then(|data| data.revive_attrs).is_none());
        assert_eq!(player.attrs[..7], [63; 7]);
        for key in 0..35 {
            let entry = skill_entry(&player, key).unwrap_or_else(|| panic!("lane {key} missing"));
            assert!(entry.level > 0, "lane {key} should be raised above zero");
        }
        assert!(skill_entry(&player, crate::namerena::WEAPON_RINICK_ICE_AGE_SKILL_KEY).is_none());
        assert!(skill_entry(&player, crate::namerena::WEAPON_RINICK_YURI_CONTROL_SKILL_KEY).is_none());
        // 非身份分支仍走普通末位翻倍，落在某个主动技能上。
        assert!(
            player
                .skills
                .entries
                .iter()
                .any(|entry| entry.key < 25 && matches!(entry.boost, Some(SkillBoost::LastBoost(_))))
        );
    }
}
