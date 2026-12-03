//! MD5大作战 Boss：复刻 SWF/网页版的八技能优先级链与反应判定。
//!
//! 数值来自 `md5war-skills-reference.md`。展示属性固定为
//! 体力 389 / 攻 100 / 防 87 / 速 93 / 技 0.99 / 运 1.00；引擎八围仍是
//! 106（HP 389、实战速度 266）。版本分歧按文档 §8 取舍：
//! - 发怒采用网页版 7 段（展示属性本身就是网页比例）；
//! - 防御采用网页版 `伤害÷2−10`（原版除法会被“防御成功置 0”覆盖）；
//! - 连击沿用文档 §5.2 的 40/8/1 速差阈值。
use crate::runtime::combat::{CombatRuntime, EntityIdx, RunUpdate, RunUpdates};

/// Boss 名字。
#[allow(dead_code)] // 供测试与按名字检索的调用方引用。
pub const ID: &str = "md5";
/// 八项技能全部拥有，熟练度统一记为 106。
pub const SKILL_LEVEL: u32 = 106;
/// MD5 的八项技能名；结算全部在本模块内实现。
#[allow(dead_code)] // 技能表随档案导出，运行时由优先级链直接选择。
pub const SKILLS: [&str; 8] = ["防御", "发狂", "投毒", "垂死抗争", "诅咒", "绊倒", "发怒", "打晕"];
/// 网页版发怒段数。
const FLURRY_SEGMENTS: usize = 7;
/// 魔法追加判定系数。
const MAGIC_COEFFICIENTS: [f64; 8] = [52.0, 48.0, 46.0, 44.0, 42.0, 40.0, 38.0, 35.0];
/// 连击递归上限，避免极端随机下的无限连击。
const COMBO_DEPTH_LIMIT: u8 = 8;

#[derive(Clone, Copy)]
struct Md5Fighter {
    atk: f64,
    def: f64,
    spd: f64,
    acr: f64,
    luk: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Md5Action {
    Bite,
    Flurry,
    Curse,
    Poison,
    Magic,
    Plain,
}

impl CombatRuntime {
    /// MD5 Boss 每个回合的专属入口：按优先级链选择行动并结算。
    pub fn drain_md5_action_into(&mut self, actor: EntityIdx, updates: &mut RunUpdates) {
        if !self.entities.get(actor).is_some_and(|e| e.runtime.active()) {
            return;
        }
        let Some(state) = self
            .entities
            .get_mut(actor)
            .and_then(|e| e.runtime.boss.as_deref_mut().and_then(|b| b.md5.as_mut()))
        else {
            return;
        };
        state.turn = state.turn.saturating_add(1);

        let action = self.md5_choose_action(actor);
        let Some(target) = self.md5_pick_enemy(actor) else {
            return;
        };
        match action {
            Md5Action::Bite => self.md5_bite(actor, target, updates),
            Md5Action::Flurry => self.md5_flurry(actor, target, updates),
            Md5Action::Curse => self.md5_curse(actor, target, updates),
            Md5Action::Poison => self.md5_poison(actor, target, updates),
            Md5Action::Magic => self.md5_magic(actor, target, updates),
            Md5Action::Plain => self.md5_plain_attack(actor, target, updates, 0),
        }
    }

    fn md5_choose_action(&mut self, actor: EntityIdx) -> Md5Action {
        // 八技能全部拥有，按 MD5 的互斥优先级依次判定。
        if self.rng.next_u8().is_multiple_of(8) {
            return Md5Action::Bite;
        }
        let damaged = self.entities.get(actor).is_some_and(|e| e.runtime.hp < e.template.max_hp);
        if damaged && self.rng.next_u8().is_multiple_of(8) {
            return Md5Action::Flurry;
        }
        if self.rng.next_u8().is_multiple_of(8) {
            return Md5Action::Curse;
        }
        if self.rng.next_u8().is_multiple_of(8) {
            return Md5Action::Poison;
        }
        if usize::from(self.rng.next_u8()) % 8 < 3 {
            return Md5Action::Magic;
        }
        Md5Action::Plain
    }

    fn md5_enemies(&self, actor: EntityIdx) -> Vec<EntityIdx> {
        let team = self.plain_effective_team(actor);
        self.world
            .flat_alive()
            .iter()
            .copied()
            .filter(|idx| self.plain_effective_team(*idx) != team)
            .collect()
    }

    fn md5_pick_enemy(&mut self, actor: EntityIdx) -> Option<EntityIdx> {
        let enemies = self.md5_enemies(actor);
        if enemies.is_empty() {
            return None;
        }
        let index = usize::from(self.rng.next_u8()) % enemies.len();
        Some(enemies[index])
    }

    fn md5_own_stats(&self, actor: EntityIdx) -> Md5Fighter {
        let Some(state) = self.entities.get(actor).and_then(|e| e.runtime.md5.as_ref()) else {
            return Md5Fighter {
                atk: 100.0,
                def: 87.0,
                spd: 93.0,
                acr: 0.99,
                luk: 1.0,
            };
        };
        Md5Fighter {
            atk: f64::from(state.atk),
            def: f64::from(state.def),
            spd: f64::from(state.spd),
            acr: f64::from(state.acr_milli) / 1000.0,
            luk: f64::from(state.luk_milli) / 1000.0,
        }
    }

    /// 目标在 MD5 口径下的防御、速度、技巧与幸运；普通角色用引擎值近似。
    fn md5_target_stats(&self, target: EntityIdx) -> Md5Fighter {
        let Some(entity) = self.entities.get(target) else {
            return Md5Fighter {
                atk: 0.0,
                def: 1.0,
                spd: 0.0,
                acr: 0.0,
                luk: 0.0,
            };
        };
        if entity.runtime.md5.is_some() {
            return self.md5_own_stats(target);
        }
        Md5Fighter {
            atk: f64::from(entity.runtime.attack),
            def: f64::from(entity.runtime.defense.max(1)),
            spd: f64::from((entity.runtime.speed - 160).max(0)),
            acr: f64::from(entity.runtime.agility) / 100.0,
            luk: f64::from(entity.runtime.wisdom) / 100.0,
        }
    }

    fn md5_announce(&self, actor: EntityIdx, target: EntityIdx, message: &'static str, updates: &mut RunUpdates) {
        // 原版公告自带前置换行；后续伤害/状态文案紧接同一行，直到下一条公告换行。
        updates.add_newline();
        updates.add(RunUpdate::new(message, actor.0 as usize, target.0 as usize, 1));
    }

    /// MD5 对局中的回避文案：回避者是 MD5 Boss 时改用 MD5 的「闪开」。
    ///
    /// 通用伤害链在多个入口按「回避者在前」的索引播报 `[0][回避]了攻击`；
    /// 这里只替换文案，不改动回避判定本身。
    pub fn dodge_message_for(&self, dodger: EntityIdx) -> &'static str {
        if self.entities.get(dodger).is_some_and(|e| e.runtime.md5.is_some()) {
            "但是被[0][闪开]了"
        } else {
            "[0][回避]了攻击"
        }
    }

    /// MD5 闪避：命中失败时交换行动权，本回合不再继续。
    fn md5_dodged(&mut self, actor: EntityIdx, target: EntityIdx) -> bool {
        let stats = self.md5_own_stats(actor);
        let defender = self.md5_target_stats(target);
        let ratio7 = f64::from(self.rng.r127()) / 127.0;
        stats.acr + 0.65 - ratio7 * defender.luk < ratio7
    }

    fn md5_deal_damage(&mut self, actor: EntityIdx, target: EntityIdx, damage: i32, updates: &mut RunUpdates) {
        if self.is_restaurant(target) {
            updates.add(RunUpdate::new("[1]免疫了攻击", actor.0 as usize, target.0 as usize, 0));
            return;
        }
        let amount = damage.max(1);
        if self.apply_plain_attack_damage_into(actor, target, amount, updates) {
            self.drain_plain_lethal_damage_into(actor, target, updates);
        }
    }

    fn md5_target_active(&self, target: EntityIdx) -> bool { self.entities.get(target).is_some_and(|e| e.runtime.active()) }

    /// 打晕：本次伤害大于 10 时 1/8 触发，攻方按幸运回血（无跳行动效果）。
    fn md5_stun_roll(&mut self, actor: EntityIdx, target: EntityIdx, damage: i32, updates: &mut RunUpdates) {
        if damage <= 10 || !self.rng.next_u8().is_multiple_of(8) {
            return;
        }
        let stats = self.md5_own_stats(actor);
        let heal = (stats.luk * f64::from(self.rng.r127()) * 0.8).ceil() as i32;
        if heal <= 0 {
            return;
        }
        // 原版「打晕」另起一行。
        updates.add_newline();
        updates.add(RunUpdate::new("[1]被[打晕了],", actor.0 as usize, target.0 as usize, 0));
        let healed = {
            let Some(entity) = self.entities.get_mut(actor) else {
                return;
            };
            let before = entity.runtime.hp;
            entity.runtime.hp = (before + heal).min(entity.template.max_hp);
            entity.runtime.hp - before
        };
        if healed > 0 {
            updates.add(RunUpdate::new(
                format!("[0]趁机恢复了体力{healed}点"),
                actor.0 as usize,
                target.0 as usize,
                0,
            ));
        }
    }

    /// 连击：按速度差判定是否立刻再攻击一次。
    fn md5_combo_roll(&mut self, actor: EntityIdx, target: EntityIdx) -> bool {
        let stats = self.md5_own_stats(actor);
        let defender = self.md5_target_stats(target);
        let diff = (stats.spd - defender.spd).round() as i32;
        if diff > 40 {
            return self.rng.next_u8().is_multiple_of(2);
        }
        if diff >= 8 {
            return i32::from(self.rng.next_u8() % 64) < diff - 7;
        }
        if diff >= 1 {
            return self.rng.next_u8().is_multiple_of(64);
        }
        false
    }

    /// 普通攻击：`D = atk²/def − atk·√def/20 + luk·R7 − dluk·R6`。
    pub fn md5_plain_attack(&mut self, actor: EntityIdx, target: EntityIdx, updates: &mut RunUpdates, depth: u8) {
        if !self.md5_target_active(target) {
            return;
        }
        let banner = if depth == 0 {
            "[0]向[1]发起攻击，"
        } else {
            "[0]发动[连击]"
        };
        self.md5_announce(actor, target, banner, updates);
        if self.md5_dodged(actor, target) {
            updates.add(RunUpdate::new("但是被[1][闪开]了", actor.0 as usize, target.0 as usize, 0));
            return;
        }
        let stats = self.md5_own_stats(actor);
        let defender = self.md5_target_stats(target);
        let r7 = f64::from(self.rng.r127());
        let r6 = f64::from(self.rng.r63());
        let damage =
            stats.atk * stats.atk / defender.def - stats.atk * defender.def.sqrt() / 20.0 + stats.luk * r7 - defender.luk * r6;
        let damage = damage.round() as i32;
        self.md5_deal_damage(actor, target, damage, updates);
        if !self.md5_target_active(target) {
            return;
        }
        self.md5_stun_roll(actor, target, damage, updates);
        if depth < COMBO_DEPTH_LIMIT && self.md5_combo_roll(actor, target) {
            self.md5_plain_attack(actor, target, updates, depth + 1);
        }
    }

    /// 发狂：`D = atk·(atk+8)/def + luk·R7·0.8 − dluk·R6·0.8`。
    pub fn md5_bite(&mut self, actor: EntityIdx, target: EntityIdx, updates: &mut RunUpdates) {
        if !self.md5_target_active(target) {
            return;
        }
        self.md5_announce(actor, target, "[0]发狂了 上前[咬]了[1]一口，", updates);
        if self.md5_dodged(actor, target) {
            updates.add(RunUpdate::new("但是被[1][闪开]了", actor.0 as usize, target.0 as usize, 0));
            return;
        }
        let stats = self.md5_own_stats(actor);
        let defender = self.md5_target_stats(target);
        let r7 = f64::from(self.rng.r127());
        let r6 = f64::from(self.rng.r63());
        let damage =
            (stats.atk * (stats.atk + 8.0) / defender.def + stats.luk * r7 * 0.8 - defender.luk * r6 * 0.8).round() as i32;
        self.md5_deal_damage(actor, target, damage, updates);
        if !self.md5_target_active(target) {
            return;
        }
        self.md5_stun_roll(actor, target, damage, updates);
        if self.md5_combo_roll(actor, target) {
            self.md5_plain_attack(actor, target, updates, 1);
        }
    }

    /// 发怒：多段暴打，段间按 `acr·(13−i)/12 + luk攻 − luk守 < ratio7` 挣脱。
    pub fn md5_flurry(&mut self, actor: EntityIdx, target: EntityIdx, updates: &mut RunUpdates) {
        if !self.md5_target_active(target) {
            return;
        }
        self.md5_announce(actor, target, "[0]发怒了，把[1]按在地上一顿暴打，", updates);
        if self.md5_dodged(actor, target) {
            updates.add(RunUpdate::new("但是被[1][闪开]了", actor.0 as usize, target.0 as usize, 0));
            return;
        }
        let stats = self.md5_own_stats(actor);
        let defender = self.md5_target_stats(target);
        let mut last_damage = 0;
        for index in 0..FLURRY_SEGMENTS {
            if !self.md5_target_active(target) {
                return;
            }
            let r6 = f64::from(self.rng.r63());
            let damage = ((stats.atk * stats.atk / defender.def - stats.atk * defender.def.sqrt() / 30.0) / 3.0 + stats.luk * r6
                - defender.luk * r6 * 0.8)
                .round() as i32;
            last_damage = damage;
            // 原版发怒的每一段伤害都另起一行。
            updates.add_newline();
            self.md5_deal_damage(actor, target, damage, updates);
            if !self.md5_target_active(target) {
                return;
            }
            let ratio7 = f64::from(self.rng.r127()) / 127.0;
            let last = index + 1 == FLURRY_SEGMENTS;
            if last || stats.acr * (13.0 - index as f64) / 12.0 + stats.luk - defender.luk < ratio7 {
                updates.add_newline();
                updates.add(RunUpdate::new("[1][挣脱]了", actor.0 as usize, target.0 as usize, 0));
                break;
            }
        }
        self.md5_stun_roll(actor, target, last_damage, updates);
    }

    /// 诅咒：守方攻/防/速/技/运 ×0.8，可叠加。
    pub fn md5_curse(&mut self, actor: EntityIdx, target: EntityIdx, updates: &mut RunUpdates) {
        if !self.md5_target_active(target) {
            return;
        }
        self.md5_announce(actor, target, "[0]诅咒[1]，", updates);
        if self.is_restaurant(target) {
            updates.add(RunUpdate::new("[1]免疫了[诅咒]", actor.0 as usize, target.0 as usize, 0));
            return;
        }
        if let Some(state) = self
            .entities
            .get_mut(target)
            .and_then(|e| e.runtime.boss.as_deref_mut().and_then(|b| b.md5.as_mut()))
        {
            for value in [
                &mut state.atk,
                &mut state.def,
                &mut state.spd,
                &mut state.acr_milli,
                &mut state.luk_milli,
            ] {
                *value = ((*value as f64) * 0.8).round() as i32;
            }
        } else if let Some(entity) = self.entities.get_mut(target) {
            for (runtime, template) in [
                (&mut entity.runtime.attack, &mut entity.template.attack),
                (&mut entity.runtime.defense, &mut entity.template.defense),
                (&mut entity.runtime.speed, &mut entity.template.speed),
                (&mut entity.runtime.agility, &mut entity.template.agility),
                (&mut entity.runtime.wisdom, &mut entity.template.wisdom),
            ] {
                *runtime = ((*runtime as f64) * 0.8).round() as i32;
                *template = ((*template as f64) * 0.8).round() as i32;
            }
        }
        updates.add(RunUpdate::new("[1]所有数值下降", actor.0 as usize, target.0 as usize, 0));
    }

    /// 投毒：守方体力减半；若减半后低于攻方已损失体力且 R2>0，追加一半损失伤害。
    pub fn md5_poison(&mut self, actor: EntityIdx, target: EntityIdx, updates: &mut RunUpdates) {
        if !self.md5_target_active(target) {
            return;
        }
        self.md5_announce(actor, target, "[0]向[1]投毒，", updates);
        if self.is_restaurant(target) {
            updates.add(RunUpdate::new("[1]免疫了[投毒]", actor.0 as usize, target.0 as usize, 0));
            return;
        }
        let lost_atk = self.entities.get(actor).map_or(0, |e| e.template.max_hp - e.runtime.hp);
        let Some(entity) = self.entities.get_mut(target) else {
            return;
        };
        let halved = (entity.runtime.hp + 1) / 2;
        entity.runtime.hp = halved;
        updates.add(RunUpdate::new("[1]体力减半", actor.0 as usize, target.0 as usize, 0));
        if halved < lost_atk && !self.rng.next_u8().is_multiple_of(4) {
            let extra = (lost_atk + 1) / 2;
            self.md5_deal_damage(actor, target, extra, updates);
        }
    }

    /// 魔法：基础 2L，再做 8 次追加判定，每次成功 +L。
    pub fn md5_magic(&mut self, actor: EntityIdx, target: EntityIdx, updates: &mut RunUpdates) {
        if !self.md5_target_active(target) {
            return;
        }
        self.md5_announce(actor, target, "[0]向[1]施放[魔法]，", updates);
        if self.md5_dodged(actor, target) {
            updates.add(RunUpdate::new("但是被[1][闪开]了", actor.0 as usize, target.0 as usize, 0));
            return;
        }
        let level = ((SKILL_LEVEL / 10) as i32).max(1);
        let stats = self.md5_own_stats(actor);
        let mut damage = 2 * level;
        for coefficient in MAGIC_COEFFICIENTS {
            let r6 = f64::from(self.rng.r63());
            if r6 / coefficient < stats.acr.sqrt() {
                damage += level;
            }
        }
        self.md5_deal_damage(actor, target, damage, updates);
        if self.md5_target_active(target) {
            self.md5_stun_roll(actor, target, damage, updates);
        }
    }

    /// 防御反应：MD5 被击中时 1/4 触发，按网页版 `伤害÷2−10` 减伤。
    pub fn md5_defender_reduce(&mut self, caster: EntityIdx, target: EntityIdx, amount: i32, updates: &mut RunUpdates) -> i32 {
        if amount <= 0 || !self.entities.get(target).is_some_and(|e| e.runtime.md5.is_some()) || self.is_restaurant(target) {
            return amount;
        }
        if !self.rng.next_u8().is_multiple_of(4) {
            return amount;
        }
        updates.add(RunUpdate::new("[1][防御]，", caster.0 as usize, target.0 as usize, 0));
        (amount / 2 - 10).max(0)
    }

    /// 命中后的绊倒反伤，在本条伤害行之前结算并紧接攻击公告。
    pub fn record_md5_trip_taken(&mut self, caster: EntityIdx, target: EntityIdx, damage: i32, updates: &mut RunUpdates) {
        if damage <= 0 || !self.entities.get(target).is_some_and(|e| e.runtime.md5.is_some()) {
            return;
        }
        if self.is_restaurant(caster) || !self.rng.next_u8().is_multiple_of(8) {
            return;
        }
        let defender = self.md5_own_stats(target);
        let reflect = (defender.luk * f64::from(self.rng.r127()) * 0.8).ceil() as i32;
        if reflect > 0 {
            updates.add(RunUpdate::new("但是却被[1][绊倒]了，", caster.0 as usize, target.0 as usize, 0));
            if self.apply_plain_attack_damage_into(target, caster, reflect, updates) {
                self.drain_plain_lethal_damage_into(target, caster, updates);
            }
        }
    }

    /// 命中后的垂死抗争判定，在原条伤害行之后结算。
    pub fn record_md5_dying_check(&mut self, target: EntityIdx, damage: i32, updates: &mut RunUpdates) {
        if damage <= 0 || !self.entities.get(target).is_some_and(|e| e.runtime.md5.is_some()) {
            return;
        }
        let (hp, max_hp) = self.entities.get(target).map_or((0, 0), |e| (e.runtime.hp, e.template.max_hp));
        if hp > 0 && hp * 5 < max_hp && self.rng.next_u8().is_multiple_of(2) {
            self.md5_trigger_dying(target, updates);
        }
    }

    /// 垂死抗争：五维 ×1.4，整场一次。
    pub fn md5_trigger_dying(&mut self, actor: EntityIdx, updates: &mut RunUpdates) {
        let Some(state) = self
            .entities
            .get_mut(actor)
            .and_then(|e| e.runtime.boss.as_deref_mut().and_then(|b| b.md5.as_mut()))
        else {
            return;
        };
        if state.dying_used {
            return;
        }
        state.dying_used = true;
        for value in [
            &mut state.atk,
            &mut state.def,
            &mut state.spd,
            &mut state.acr_milli,
            &mut state.luk_milli,
        ] {
            *value = ((*value as f64) * 1.4).round() as i32;
        }
        if let Some(entity) = self.entities.get_mut(actor) {
            for (runtime, template) in [
                (&mut entity.runtime.attack, &mut entity.template.attack),
                (&mut entity.runtime.defense, &mut entity.template.defense),
                (&mut entity.runtime.speed, &mut entity.template.speed),
                (&mut entity.runtime.agility, &mut entity.template.agility),
                (&mut entity.runtime.wisdom, &mut entity.template.wisdom),
            ] {
                *runtime = ((*runtime as f64) * 1.4).round() as i32;
                *template = ((*template as f64) * 1.4).round() as i32;
            }
        }
        // 原版「垂死抗争」另起一行。
        updates.add_newline();
        updates.add(RunUpdate::new(
            "[1]作出[垂死抗争]，所有数值上升",
            actor.0 as usize,
            actor.0 as usize,
            0,
        ));
    }
}
