//! 原版主动技能在2.0中的独立分派；MP/SP分支不进入这里。
use crate::{
    PositiveEffects,
    battle::{Battle, Member},
    damage::{DamageCause, DamageType},
    runner::Event,
    skills,
    status::NegativeEffects,
};
impl Battle {
    pub fn cast_skill(&mut self, a: usize, t: usize, id: usize, events: &mut Vec<Event>) -> Result<(), String> {
        if self.weather() == Some(crate::weather::WeatherKind::Downpour) {
            return Err("暴雨期间无法发动技能".into());
        }
        if !skills::implemented(id) || self.members[a].character.skills.level(id).unwrap_or(0) == 0 {
            return Err("尚未学会此主动技能".into());
        }
        if !self.skill_targets(a, id).contains(&t) {
            return Err("技能目标不合法".into());
        }
        self.announce(a, t, id, events);
        let charged = self.members[a].character.positive.charge;
        match id {
            0 => {
                if self.strike(a, t, id, DamageType::Spell, 1.5, events)? > 0 && self.members[t].character.hp > 0 {
                    self.members[t].character.negative.burn_turns = 2;
                    self.note(a, t, "魔力暂时降低", events);
                }
            }
            1 => {
                if self.strike(a, t, id, DamageType::Spell, 0.7, events)? > 0 && self.members[t].character.hp > 0 {
                    let was = self.members[t].character.frozen_turns;
                    self.members[t].character.frozen_turns = was.max(if charged { 2 } else { 1 });
                    if was == 0 {
                        self.note(a, t, "进入冰冻状态", events);
                    }
                }
            }
            2 => {
                let count = 3 + (self.action_rng.byte() & 3) as usize;
                for hit in 0..count {
                    if self.members[t].character.hp <= 0 || self.members[a].character.hp <= 0 {
                        break;
                    }
                    let power = self.power(a, DamageType::Spell) * 0.36;
                    if self.strike_power(a, t, Some(id), DamageType::Spell, power, 100 - hit as i32 * 10, false, events)? == 0 {
                        break;
                    }
                }
            }
            3 => {
                let mut pool = self.candidates(a, false, true);
                let mut targets = Vec::new();
                let count = 4 + usize::from(self.action_rng.byte() & 1);
                while !pool.is_empty() && targets.len() < count {
                    let i = self.action_rng.range_wide(pool.len());
                    targets.push(pool.remove(i));
                }
                let scale = 2.44 / (targets.len() as f64 + 0.6);
                for target in targets {
                    self.strike(a, target, id, DamageType::Spell, scale, events)?;
                }
            }
            4 => {
                let amount = self.strike(a, t, id, DamageType::Spell, 1.3, events)?;
                self.heal(a, a, (amount + 1) / 2, events);
            }
            5 => {
                let amount = self.strike(a, t, id, DamageType::Spell, 1.0, events)?;
                if amount > 0 && self.members[t].character.hp > 0 {
                    let n = &mut self.members[t].character.negative;
                    n.poison = n.poison.max((amount + 3) / 4);
                    n.poison_turns = n.poison_turns.saturating_add(3);
                    n.poison_owner = Some(a);
                    self.note(a, t, "进入中毒状态", events);
                }
            }
            6 => {
                let mut pool = self.candidates(a, false, true);
                let mut targets = Vec::new();
                while !pool.is_empty() && targets.len() < 3 {
                    let i = self.action_rng.range_wide(pool.len());
                    targets.push(pool.remove(i));
                }
                let rounds = 2 + usize::from(self.action_rng.byte() & 1);
                for repeat in 0..rounds {
                    for &target in &targets {
                        if self.members[a].character.hp <= 0 {
                            break;
                        }
                        if self.members[target].character.hp > 0 {
                            self.strike(a, target, id, DamageType::Physical, 0.75 - 0.15 * repeat as f64, events)?;
                        }
                    }
                }
            }
            7 => {
                let mut power = 0.0f64;
                for scale in [1.15, 1.2, 1.25] {
                    power = power.max(self.power(a, DamageType::Physical) * scale);
                }
                self.strike_power(a, t, Some(id), DamageType::Physical, power, 0, false, events)?;
            }
            8 => {
                let c = &self.members[a].character;
                let target = &self.members[t].character;
                let chance = (c.stat(6) + (360 - target.hp) / 3).max(0);
                let miss = !self.skill_can_hit(a, t, id)?
                    || (!charged && crate::combat::dodged(chance, target.stat(5) + target.stat(3), &mut self.action_rng));
                if miss {
                    self.missed(a, t, events);
                } else {
                    let c = &self.members[a].character;
                    let target = &self.members[t].character;
                    let percent = if charged {
                        c.stat(4) + 50
                    } else {
                        (c.stat(4) - target.stat(5) / 2) / 2 + 47
                    }
                    .clamp(0, 99);
                    let remaining = (f64::from(target.hp) * f64::from(100 - percent) / 100.0).ceil() as i32;
                    let amount = target.hp - remaining;
                    self.inflict(a, t, amount, DamageType::Spell, DamageCause::Skill(id), events)?;
                }
            }
            9 => {
                let c = &self.members[a].character;
                let target = &self.members[t].character;
                let miss = !self.skill_can_hit(a, t, id)?
                    || (!charged
                        && crate::combat::dodged(
                            c.stat(4),
                            target.stat(5) + target.stat(1) + target.stat(3),
                            &mut self.action_rng,
                        ));
                self.decay_skill(a, id, 1, 2);
                if miss {
                    self.missed(a, t, events);
                } else {
                    let own = self.members[a].character.hp;
                    let other = self.members[t].character.hp;
                    self.members[a].character.hp = other.min(self.members[a].character.attrs[8] as i32);
                    if other > own {
                        self.inflict(a, t, other - own, DamageType::Spell, DamageCause::Skill(id), events)?;
                    } else {
                        self.members[t].character.hp = own;
                    }
                    self.note(a, t, "与施法者交换了HP", events);
                }
            }
            10 => {
                if self.strike(a, t, id, DamageType::Spell, 1.0, events)? > 0 && self.members[t].character.hp > 0 {
                    self.members[t].character.negative.berserk_turns = self.members[t]
                        .character
                        .negative
                        .berserk_turns
                        .saturating_add(if charged { 2 } else { 1 });
                    self.note(a, t, "进入狂暴状态", events);
                }
            }
            11 | 13 => {
                let c = &self.members[a].character;
                let target = &self.members[t].character;
                if !self.skill_can_hit(a, t, id)?
                    || crate::combat::dodged(c.stat(4), target.stat(3) + target.stat(5), &mut self.action_rng)
                {
                    self.missed(a, t, events);
                } else if id == 11 {
                    let team = self.effective_team(a);
                    let n = &mut self.members[t].character.negative;
                    n.charm_team = Some(team);
                    n.charm_turns = n.charm_turns.saturating_add(if charged { 4 } else { 2 });
                    self.note(a, t, "进入魅惑状态", events);
                } else {
                    self.members[t].character.negative.slow_turns =
                        self.members[t].character.negative.slow_turns.saturating_add(if charged { 5 } else { 3 });
                    self.note(a, t, "进入迟缓状态", events);
                }
            }
            12 => {
                let c = &mut self.members[t].character;
                let base = c.attrs[2] as i32 + 160;
                c.positive.haste_bonus = base * if charged { 3 } else { 1 };
                c.positive.haste_turns = if c.positive.haste_turns == 0 {
                    if charged { 5 } else { 3 }
                } else {
                    c.positive.haste_turns.saturating_add(if charged { 4 } else { 2 })
                };
                self.note(a, t, "进入疾走状态", events);
            }
            14 => {
                if self.strike(a, t, id, DamageType::Spell, 1.0, events)? > 0 && self.members[t].character.hp > 0 {
                    let extra = if self.members[t].character.positive.charge { 10 } else { 0 };
                    let n = &mut self.members[t].character.negative;
                    n.curse_chance = if n.curse_chance == 0 {
                        42 + extra
                    } else {
                        n.curse_chance.saturating_add(10 + extra)
                    };
                    n.curse_multiplier = n.curse_multiplier.max(2);
                    self.note(a, t, "进入诅咒状态", events);
                }
            }
            15 => {
                let heal = (self.power(a, DamageType::Spell) / 60.0).ceil() as i32;
                self.heal(a, t, heal.max(1), events);
                self.members[t].character.clear_negative();
                self.note(a, t, "负面状态已解除", events);
                let level = self.members[a].character.skills.level(id).unwrap();
                if level > 8 {
                    self.members[a].character.skills.set_level(id, level - 1);
                }
            }
            16 => {
                let heal = (self.power(a, DamageType::Spell) / 75.0).ceil() as i32;
                self.members[t].character.hp = heal.clamp(1, self.members[t].character.attrs[8] as i32);
                self.members[t].character.clear_negative();
                self.note(a, t, "复活了", events);
                self.decay_skill(a, id, 1, 2);
            }
            17 => {
                let r = self.purify(a, t)?;
                if r.dodged {
                    self.missed(a, t, events);
                } else {
                    self.record_damage(a, t, &r.damage, events);
                }
                if r.dispelled {
                    self.note(a, t, "的增益被驱散", events);
                }
            }
            18 => {
                let magic = self.members[a].character.stat(4);
                let p = &mut self.members[a].character.positive;
                p.iron = 110 + magic + if charged { 240 + magic * 4 } else { 0 };
                p.iron_turns = if charged { 7 } else { 3 };
                self.note(a, a, "防御力大幅上升", events);
            }
            19 => {
                self.members[a].character.positive.charge = true;
                self.members[a].character.positive.charge_turns = 1;
                self.note(a, a, "开始蓄力", events);
            }
            20 => {
                self.members[a].character.positive.accumulate = true;
                self.note(a, a, "攻击力上升", events);
            }
            21 => {
                self.members[a].character.pending_backstab = Some(t);
                self.note(a, a, "进入潜行状态，准备背刺", events);
            }
            22..=24 => {
                self.spawn_skill(a, id, events)?;
            }
            35 => {
                let r = self.sacrifice(a, t)?;
                self.record_sacrifice(a, a, r.self_damage, r.self_hp, false, r.self_frozen, events);
                self.record_sacrifice(a, t, r.target_damage, r.target_hp, r.target_dodged, r.target_frozen, events);
            }
            _ => return Err("该槽不是可执行的主动技能".into()),
        }
        Ok(())
    }
    pub fn decay_skill(&mut self, actor: usize, id: usize, numerator: u32, denominator: u32) {
        let level = self.members[actor].character.skills.level(id).unwrap_or(0);
        self.members[actor]
            .character
            .skills
            .set_level(id, level.saturating_mul(numerator).div_ceil(denominator));
    }
    pub fn record_sacrifice(
        &mut self,
        a: usize,
        t: usize,
        amount: i32,
        hp: i32,
        miss: bool,
        freeze: bool,
        events: &mut Vec<Event>,
    ) {
        if miss {
            self.missed(a, t, events);
            return;
        }
        let r = crate::damage::DamageResult {
            damage_type: DamageType::Physical,
            attempted: amount,
            actual: amount,
            hp_after: hp,
            weather_evaded: false,
            freeze_applied: freeze,
        };
        self.record_damage(a, t, &r, events);
    }
    /// 召唤物拥有独立身份和状态，分身继承技能并衰减，幻影不以存活独自支撑终局。
    pub fn spawn_skill(&mut self, a: usize, id: usize, events: &mut Vec<Event>) -> Result<(), String> {
        if self.members.len() >= 1024 {
            return Err("场上实体数量已达上限".into());
        }
        let mut child = self.members[a].character.clone();
        let index = self.members.len();
        child.name = format!("{}?{}", child.name, index);
        child.raw = format!("{}@{}", child.name, child.team);
        if let Some(weapon) = &child.weapon {
            child.raw.push('+');
            child.raw.push_str(&weapon.name);
        }
        child.positive = PositiveEffects::default();
        child.negative = NegativeEffects::default();
        child.pending_backstab = None;
        child.frozen_turns = 0;
        let kind = match id {
            22 => {
                child.scale_combat_attrs(1, 2);
                child.scale_max_hp(1, 2);
                child.hp = child.attrs[8] as i32;
                for skill in 0..skills::SKILL_CAPACITY {
                    child.skills.set_level(skill, 0);
                }
                "summon"
            }
            23 => {
                let charge = self.members[a].character.positive.charge;
                if !charge {
                    let owner = &mut self.members[a].character;
                    owner.hp = (owner.hp + 1) / 2;
                    owner.scale_combat_attrs(3, 4);
                    child.attrs = owner.attrs;
                    child.weapon = owner.weapon.clone();
                    child.hp = owner.hp;
                }
                let level = self.members[a].character.skills.level(id).unwrap_or(1);
                let decay = (u32::from(self.action_rng.byte() & 63) + 64) * level;
                let next = decay.div_ceil(128).max(1);
                self.members[a].character.skills.set_level(id, next);
                child.skills.set_level(id, (f64::from(next).sqrt().ceil() as u32).max(1));
                "clone"
            }
            _ => {
                child.attrs[8] = 1;
                if let Some(weapon) = &mut child.weapon {
                    weapon.base_attrs[8] = 1;
                    weapon.refresh_delta(&child.attrs);
                }
                child.hp = 1;
                for skill in 0..skills::SKILL_CAPACITY {
                    child.skills.set_level(skill, 0);
                }
                self.decay_skill(a, id, 3, 4);
                "phantom"
            }
        };
        self.members.push(Member {
            team_index: self.effective_team(a),
            character: child,
            owner_id: Some(a),
            minion_kind: Some(kind.into()),
        });
        self.note(a, index, "加入战斗", events);
        Ok(())
    }
}
