use crate::namerena::{
    BuiltinSkillRef, MinionKind, NamerenaInput, PreparedMinionBlueprint, PreparedPlayer, PreparedRoster, SkillBoost,
    SkillEntrySpec, SkillLoadoutSpec, classified_player_skill_name_for_export, classified_summon_minion_skill_name_for_export,
    normalize_player_line, normalize_player_member, skill_name_for_export,
};

use super::CliApiResult;

/// 导出单个玩家为 diy 文本，默认 `+` 分隔。
pub fn export_player(raw: &str, old: bool, minions: bool) -> CliApiResult<String> {
    export_player_with_separator(raw, old, minions, "+")
}

/// 按指定分隔符导出；old 与 minions 互斥，输入不能为空。
pub fn export_player_with_separator(raw: &str, old: bool, minions: bool, separator: &str) -> CliApiResult<String> {
    if old && minions {
        return Err(super::invalid_input("old and minions are mutually exclusive"));
    }
    let groups = parse_to_diy_groups(raw);
    if groups.is_empty() {
        return Err(super::invalid_input("to_diy requires at least one player"));
    }
    groups
        .iter()
        .map(|group| export_group(group, old, minions, separator))
        .collect::<CliApiResult<Vec<_>>>()
        .map(|lines| lines.join("\n"))
}

/// 把 raw 输入解析为多个 to-diy 组：显式 `++` 或整组都带队伍名时按 `+` 拆分，否则整行视为单个玩家。
fn parse_to_diy_groups(raw: &str) -> Vec<Vec<String>> {
    raw.split(['\r', '\n'])
        .map(|line| {
            let parsed = parse_plus_group_line(line);
            let explicit_double_plus = has_double_plus_outside_quotes(line);
            let unambiguous_teamed_group = parsed.len() > 1 && parsed.iter().all(|player| player_identity_has_team(player));
            if explicit_double_plus || unambiguous_teamed_group {
                parsed
            } else {
                normalize_player_member(line).map(|member| vec![member.into_owned()]).unwrap_or_default()
            }
        })
        .filter(|group| !group.is_empty())
        .collect()
}

/// 判断玩家身份部分是否带 `@队伍`。
fn player_identity_has_team(raw: &str) -> bool { raw.split_once('+').map_or(raw, |(identity, _)| identity).contains('@') }

/// 判断引号外是否存在 `++`。
fn has_double_plus_outside_quotes(raw: &str) -> bool {
    let mut chars = raw.chars().peekable();
    let mut in_string = false;
    let mut escaped = false;
    while let Some(ch) = chars.next() {
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
        } else if ch == '"' {
            in_string = true;
        } else if ch == '+' && chars.peek() == Some(&'+') {
            return true;
        }
    }
    false
}

/// 把一组玩家构建为 roster 并导出为 diy 文本。
fn export_group(group: &[String], old: bool, minions: bool, separator: &str) -> CliApiResult<String> {
    if group.is_empty() {
        return Err(super::invalid_input("to_diy group is empty"));
    }
    let input = NamerenaInput::from_raw_groups(&[group.to_vec()])
        .map_err(|error| super::invalid_input(format!("failed to parse player group: {error}")))?;
    let roster = match PreparedRoster::build(&input, crate::namerena::eval_name::DEFAULT_EVAL_RQ) {
        Ok(roster) => roster,
        Err(error) => match error {},
    };
    Ok(roster
        .players
        .iter()
        .map(|player| export_built_player(player, old, minions))
        .collect::<Vec<_>>()
        .join(separator))
}

/// 把已构建玩家导出为 diy 文本；old 模式会合并 effective_skills 字段。
pub fn export_built_player(player: &PreparedPlayer, old: bool, minions: bool) -> String {
    let skills = skills_to_json(&player.skills, SkillExportContext::Player);
    let effective = effective_skills_to_json(&player.skills);
    if old {
        let skills = if let Some(effective) = effective {
            let separator = if skills == "{}" { "" } else { "," };
            format!("{{{effective}{separator}{}", &skills[1..])
        } else {
            skills
        };
        return format!(
            "{}{}+diy[{}]{}",
            player.name,
            team_name_for_export(player),
            attrs_to_overlay_json(player.attrs),
            skills
        );
    }

    let mut fields = vec![
        format!("\"attrs\":[{}]", attrs_to_overlay_json(player.attrs)),
        format!("\"skills\":{skills}"),
        format!(
            "\"name_factor_enabled\":{}",
            player.overlay.as_ref().is_none_or(|overlay| overlay.name_factor_enabled)
        ),
    ];
    if let Some(effective) = effective {
        fields.push(effective);
    }
    if minions {
        append_minion_export(player, MinionKind::Shadow, "shadow", &mut fields);
        append_minion_export(player, MinionKind::Summon, "summon", &mut fields);
        append_minion_export(player, MinionKind::Zombie, "zombie", &mut fields);
    }
    format!("{}{}+ol:{{{}}}", player.name, team_name_for_export(player), fields.join(","))
}

/// 把有效技能权重序列化为 JSON 字段；无权重时返回 None。
fn effective_skills_to_json(skills: &SkillLoadoutSpec) -> Option<String> {
    let fields = skills
        .effective_skill_weights
        .as_ref()?
        .iter()
        .filter_map(|&(key, weight)| {
            let entry = skills.entries.iter().find(|entry| entry.key == key)?;
            let name = skill_export_name(entry, SkillExportContext::Player);
            Some(format!("\"{name}\":{}", weight.value()))
        })
        .collect::<Vec<_>>();
    let mut serialized = format!("\"effective_skills\":{{{}}}", fields.join(","));
    if let Some(redistribution) = skills.effective_skill_redistribution {
        serialized.push_str(&format!(",\"effective_skill_redistribution\":{}", redistribution.value()));
    }
    if let Some(adjustment) = &skills.effective_skill_adjustment {
        let fields = adjustment
            .iter()
            .filter_map(|&(key, cut)| {
                let entry = skills.entries.iter().find(|entry| entry.key == key)?;
                let name = skill_export_name(entry, SkillExportContext::Player);
                Some(format!("\"{name}\":{}", cut.value()))
            })
            .collect::<Vec<_>>();
        serialized.push_str(&format!(",\"effective_skill_adjustment\":{{{}}}", fields.join(",")));
    }
    Some(serialized)
}

/// 导出用队伍名：与玩家名相同返回空，否则 `@队伍`。
fn team_name_for_export(player: &PreparedPlayer) -> String {
    if player.clan_name == player.name {
        String::new()
    } else {
        format!("@{}", player.clan_name)
    }
}

/// 把 8 项属性转为 overlay JSON 数组；前 7 项加 36 基数。
fn attrs_to_overlay_json(attrs: [u32; 8]) -> String {
    attrs
        .into_iter()
        .enumerate()
        .map(|(index, value)| (if index < 7 { value + 36 } else { value }).to_string())
        .collect::<Vec<_>>()
        .join(",")
}

/// 技能导出上下文：玩家、通用小兵、召唤小兵，影响技能名映射。
#[derive(Clone, Copy)]
enum SkillExportContext {
    Player,
    GenericMinion,
    SummonMinion,
}

/// 按 active_order 序列化技能 JSON；0 级且无有效权重的技能跳过。
fn skills_to_json(skills: &SkillLoadoutSpec, context: SkillExportContext) -> String {
    let mut fields = Vec::new();
    for key in &skills.active_order {
        let Some(entry) = skills.entries.iter().find(|entry| entry.key == *key) else {
            continue;
        };
        if entry.level == 0
            && !skills
                .effective_skill_weights
                .as_ref()
                .is_some_and(|weights| weights.iter().any(|&(key, weight)| key == entry.key && weight.value() > 0.0))
        {
            continue;
        }
        // 武器技能来自装备而非名字解析结果，导出名字表时不回写。
        if matches!(
            entry.skill,
            BuiltinSkillRef::SummonShareDamage
                | BuiltinSkillRef::WeaponS11
                | BuiltinSkillRef::WeaponDeathNote
                | BuiltinSkillRef::WeaponXuanYue
                | BuiltinSkillRef::RinickIceAge
                | BuiltinSkillRef::RinickYuriControl
        ) {
            continue;
        }
        let name = skill_export_name(entry, context);
        if fields.iter().any(|field: &String| field.starts_with(&format!("\"{name}\":"))) {
            continue;
        }
        fields.push(format!("\"{name}\":{}", skill_level_json(entry)));
    }
    format!("{{{}}}", fields.join(","))
}

/// 按上下文把技能条目映射为导出用技能名。
fn skill_export_name(entry: &SkillEntrySpec, context: SkillExportContext) -> String {
    match context {
        SkillExportContext::Player => classified_player_skill_name_for_export(entry.key).unwrap_or_else(|| match entry.skill {
            BuiltinSkillRef::Normal(skill_id) => skill_name_for_export(skill_id),
            BuiltinSkillRef::SummonFire => format!("summon:sklfire{}", usize::from(entry.key != 40) + 1),
            BuiltinSkillRef::SummonExplode => "summon:sklexplode".to_owned(),
            BuiltinSkillRef::Possess => "phantom:sklpossess".to_owned(),
            BuiltinSkillRef::SummonShareDamage
            | BuiltinSkillRef::WeaponS11
            | BuiltinSkillRef::WeaponDeathNote
            | BuiltinSkillRef::WeaponXuanYue
            | BuiltinSkillRef::RinickIceAge
            | BuiltinSkillRef::RinickYuriControl => unreachable!(),
        }),
        SkillExportContext::SummonMinion => {
            classified_summon_minion_skill_name_for_export(entry.key).unwrap_or_else(|| match entry.skill {
                BuiltinSkillRef::Normal(skill_id) => format!("normal:{}", skill_name_for_export(skill_id)),
                BuiltinSkillRef::SummonFire => format!("sklfire{}", usize::from(entry.key != 0) + 1),
                BuiltinSkillRef::SummonExplode => "sklexplode".to_owned(),
                BuiltinSkillRef::Possess => "phantom:sklpossess".to_owned(),
                BuiltinSkillRef::SummonShareDamage
                | BuiltinSkillRef::WeaponS11
                | BuiltinSkillRef::WeaponDeathNote
                | BuiltinSkillRef::WeaponXuanYue
                | BuiltinSkillRef::RinickIceAge
                | BuiltinSkillRef::RinickYuriControl => unreachable!(),
            })
        }
        SkillExportContext::GenericMinion => match entry.skill {
            BuiltinSkillRef::Normal(skill_id) => format!("normal:{}", skill_name_for_export(skill_id)),
            BuiltinSkillRef::SummonFire => "summon:sklfire1".to_owned(),
            BuiltinSkillRef::SummonExplode => "summon:sklexplode".to_owned(),
            BuiltinSkillRef::Possess => "phantom:sklpossess".to_owned(),
            BuiltinSkillRef::SummonShareDamage
            | BuiltinSkillRef::WeaponS11
            | BuiltinSkillRef::WeaponDeathNote
            | BuiltinSkillRef::WeaponXuanYue
            | BuiltinSkillRef::RinickIceAge
            | BuiltinSkillRef::RinickYuriControl => unreachable!(),
        },
    }
}

/// 序列化技能等级：槽位加成写成 `base+boost`，末位加成写成 `2*base`。
fn skill_level_json(entry: &SkillEntrySpec) -> String {
    match &entry.boost {
        Some(SkillBoost::SlotBoost { base, boost }) => format!("\"{base}+{boost}\""),
        Some(SkillBoost::LastBoost(base)) => format!("\"2*{base}\""),
        _ => entry.level.to_string(),
    }
}

/// 按小兵类型把 overlay 或固定技能字段追加到导出字段列表。
fn append_minion_export(player: &PreparedPlayer, kind: MinionKind, field: &str, fields: &mut Vec<String>) {
    let overlay_present = player.overlay.as_ref().is_some_and(|overlay| match kind {
        MinionKind::Shadow => overlay.shadow.is_some(),
        MinionKind::Summon => overlay.summon.is_some(),
        MinionKind::Zombie => overlay.zombie.is_some(),
    });
    let skill_id = match kind {
        MinionKind::Shadow => 24,
        MinionKind::Summon => 22,
        MinionKind::Zombie => 32,
    };
    let skill_present = player
        .skills
        .entries
        .iter()
        .any(|entry| entry.skill == BuiltinSkillRef::Normal(skill_id) && entry.level > 0);
    if !overlay_present && !skill_present {
        return;
    }
    let blueprint = player.minion_blueprint(kind, crate::namerena::eval_name::DEFAULT_EVAL_RQ);
    fields.push(format!("\"{field}\":{}", minion_to_json(&blueprint)));
}

/// 把小兵蓝图序列化为 overlay JSON；召唤小兵附带复用技能标记。
fn minion_to_json(blueprint: &PreparedMinionBlueprint) -> String {
    let context = if blueprint.kind == MinionKind::Summon {
        SkillExportContext::SummonMinion
    } else {
        SkillExportContext::GenericMinion
    };
    let mut fields = vec![
        format!("\"attrs\":[{}]", attrs_to_overlay_json(blueprint.player.attrs)),
        format!("\"skills\":{}", skills_to_json(&blueprint.player.skills, context)),
    ];
    if blueprint.kind == MinionKind::Summon {
        fields.push("\"reuse_skills_on_recast\":true".to_owned());
        if blueprint.inherit_owner_def_res {
            fields.push("\"inherit_owner_def_res\":true".to_owned());
        }
    }
    format!("{{{}}}", fields.join(","))
}

/// 命配组合每行独立；在识别 overlay 之前清洗，再剔除无名成员、seed 和空组。
pub fn parse_plus_separated_groups(raw: &str) -> Vec<Vec<String>> {
    raw.split(['\r', '\n'])
        .map(parse_plus_group_line)
        .filter(|group| !group.is_empty())
        .collect()
}

/// 解析单行 `+` 分组：完整引号片段与 diy/ol 后缀中的 `+` 不当分隔符。
/// 普通名字内部的双引号本身是身份的一部分，不能吞掉后续成员。
fn parse_plus_group_line(line: &str) -> Vec<String> {
    let mut group = Vec::new();
    let mut start = 0;
    let mut idx = 0usize;
    let mut quoted = false;
    let mut escaped = false;

    while idx < line.len() {
        // 仅在 ASCII 加号处切片，避免在每个 UTF-8 字符上构造临时字符串。
        let byte = line.as_bytes()[idx];
        if escaped {
            escaped = false;
        } else if quoted && byte == b'\\' {
            escaped = true;
        } else if byte == b'"' && (quoted || idx == start && line[idx + 1..].contains('"')) {
            quoted = !quoted;
        } else if !quoted && byte == b'+' {
            // 覆盖配置与前一个成员一起清洗，配置里的加号（如 7+7 或 1e+2）不是分隔符。
            if let Some(end) = overlay_suffix_end(&line[idx + 1..]) {
                idx += end;
            } else {
                push_group_segment(&mut group, &line[start..idx]);
                start = idx + 1;
            }
        }
        idx += 1;
    }

    push_group_segment(&mut group, &line[start..]);
    group
}

/// 定位 `ol:` / `diy[...]` 后缀的结束位置，供分组切分时跳过。
fn overlay_suffix_end(rest: &str) -> Option<usize> {
    // 只看本段的前缀。若清洗整行，后续成员的行首标记和评分控制符会丢失。
    let open = rest.find(['+', '{', '['])?;
    if rest.as_bytes()[open] == b'+' {
        return None;
    }
    let prefix = normalize_player_line(&rest[..open]);
    if prefix == "ol:" {
        return consume_balanced_ascii(rest, open, b'{', b'}');
    }
    if prefix == "diy" {
        let mut idx = consume_balanced_ascii(rest, open, b'[', b']')?;
        skip_ascii_ws(rest, &mut idx);
        if rest.as_bytes().get(idx).copied() == Some(b'{') {
            idx = consume_balanced_ascii(rest, idx, b'{', b'}')?;
        }
        return Some(idx);
    }
    None
}

/// 把索引向后跳过连续的 ASCII 空白字符。
fn skip_ascii_ws(raw: &str, idx: &mut usize) {
    let bytes = raw.as_bytes();
    while *idx < bytes.len() && bytes[*idx].is_ascii_whitespace() {
        *idx += 1;
    }
}

/// 从 start 处消费一对平衡定界符（跳过字符串与转义），返回结束后的索引；起始字符不匹配返回 None。
fn consume_balanced_ascii(raw: &str, start: usize, open: u8, close: u8) -> Option<usize> {
    let bytes = raw.as_bytes();
    if bytes.get(start).copied() != Some(open) {
        return None;
    }

    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    let mut idx = start;

    while idx < bytes.len() {
        let byte = bytes[idx];
        if in_string {
            if escaped {
                escaped = false;
            } else {
                match byte {
                    b'\\' => escaped = true,
                    b'"' => in_string = false,
                    _ => {}
                }
            }
        } else {
            match byte {
                b'"' => in_string = true,
                b if b == open => depth += 1,
                b if b == close => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return Some(idx + 1);
                    }
                }
                _ => {}
            }
        }

        idx += 1;
    }

    None
}

/// 各成员独立清洗，避免误删后续成员的前导标记及评分阵营。
fn push_group_segment(group: &mut Vec<String>, raw: &str) {
    if let Some(segment) = normalize_player_member(raw) {
        group.push(segment.into_owned());
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn effective_skill_overlay_round_trips_in_both_diy_formats() {
        let raw = r#"owner+ol:{"skills":{"sklclone":"2*32","sklfire":0},"effective_skills":{"sklclone":64.5,"sklfire":44.8,"sklshield":140.5},"effective_skill_redistribution":0.5}"#;
        let prepare = |raw: &str| {
            let input = crate::namerena::NamerenaInput::parse(raw).unwrap();
            crate::namerena::PreparedRoster::build(&input, crate::namerena::eval_name::DEFAULT_EVAL_RQ)
                .unwrap()
                .players
                .remove(0)
                .skills
        };
        let original = prepare(raw);
        assert_eq!(original.entries[0].level, 0);
        assert_eq!(original.entries[29].level, 141);
        for old in [false, true] {
            let exported = crate::cli_api::to_diy(raw, old, false).unwrap();
            let round_tripped = prepare(&exported);
            assert_eq!(round_tripped.effective_skill_weights, original.effective_skill_weights);
            assert_eq!(
                round_tripped.effective_skill_redistribution,
                original.effective_skill_redistribution
            );
            assert_eq!(round_tripped.entries, original.entries);
        }
    }

    #[test]
    fn auto_effective_skills_keep_native_clone_metadata_and_export_explicit_weights() {
        let name = "Accio #LD5MtqO8@Shabby_fish";
        let prepare = |raw: &str| {
            let input = crate::namerena::NamerenaInput::parse(raw).unwrap();
            crate::namerena::PreparedRoster::build(&input, crate::namerena::eval_name::DEFAULT_EVAL_RQ)
                .unwrap()
                .players
                .remove(0)
        };
        let selected = format!(r#"{name}+ol:{{"effective_skills":true}}"#);
        let native = prepare(name);
        let auto = prepare(&selected);
        assert_eq!(auto.attrs, native.attrs);
        assert_eq!(auto.skills.entries, native.skills.entries);
        assert_eq!(auto.skills.active_order, native.skills.active_order);
        assert_eq!(auto.clone_slot_boosts, native.clone_slot_boosts);
        assert_eq!(auto.clone_initially_boosted_mask, native.clone_initially_boosted_mask);
        for old in [false, true] {
            let exported = crate::cli_api::to_diy(&selected, old, false).unwrap();
            let round_tripped = prepare(&exported);
            assert_eq!(
                round_tripped.skills.effective_skill_weights,
                auto.skills.effective_skill_weights
            );
            assert_eq!(
                round_tripped.skills.effective_skill_adjustment,
                auto.skills.effective_skill_adjustment
            );
        }
    }

    #[test]
    fn compact_effective_skill_overlay_validates_adjustment_budget() {
        use crate::namerena::{PlayerSpec, PlayerSpecError};
        let raw = r#"owner+ol:{"skills":{"sklquake":64,"sklclone":60,"sklfire":64,"sklshadow":48},"effective_skills":true}"#;
        let exported = crate::cli_api::to_diy(raw, false, false).unwrap();
        // 地震在传统扫描命中后总是消耗机会，火的权重为 64 × (1 − 64 / 128)。
        assert!(exported.contains(r#""effective_skills":{"sklfire":32,"sklquake":64,"sklclone":60,"sklshadow":48}"#));
        let adjustments = PlayerSpec::parse(&exported).unwrap().overlay.unwrap().effective_skill_adjustment.unwrap();
        assert_eq!(adjustments.len(), 2);
        assert_eq!(adjustments[0].0, 23);
        assert!((adjustments[0].1.value() - (2.0 / 3.0)).abs() < 0.000_01);
        assert_eq!(adjustments[1].0, 24);
        let keys = "fire,ice,thunder,quake,absorb,poison,rapid,critical,half,exchange,berserk";
        let fields = keys.split(',').map(|key| format!(r#""{key}":0.5"#)).collect::<Vec<_>>();
        for count in [10, 11] {
            let raw = format!(
                r#"owner+ol:{{"effective_skills":{{}},"effective_skill_adjustment":{{{}}}}}"#,
                fields[..count].join(",")
            );
            assert_eq!(PlayerSpec::parse(&raw).is_ok(), count == 10);
        }
        for invalid in [
            r#""effective_skill_adjustment":{"sklcounter":0.5}"#,
            r#""effective_skill_adjustment":{"clone":0,"sklclone":0.8}"#,
            r#""effective_skill_adjustment":{"clone":1.01}"#,
            r#""effective_skill_priority":{"clone":1}"#,
            r#""effective_skill_adjustment":{},"effective_skill_redistribution":0.5"#,
        ] {
            let raw = format!(r#"owner+ol:{{"effective_skills":{{}},{invalid}}}"#);
            assert_eq!(PlayerSpec::parse(&raw), Err(PlayerSpecError::InvalidEffectiveSkillOverlay));
        }
        let auto = r#"owner+ol:{"effective_skills":true,"effective_skill_redistribution":0.5}"#;
        assert_eq!(PlayerSpec::parse(auto), Err(PlayerSpecError::InvalidEffectiveSkillOverlay));
    }

    #[test]
    fn effective_skill_overlay_rejects_invalid_weights_and_duplicate_aliases() {
        use crate::namerena::{PlayerSpec, PlayerSpecError};
        for fields in [
            r#"{"sklfire":-1}"#,
            r#"{"sklfire":1e999}"#,
            r#"{"sklfire":"64"}"#,
            r#"{"sklfire":64,"fire":32}"#,
            r#"{"misspelled":4}"#,
        ] {
            for raw in [
                format!("owner+ol:{{\"effective_skills\":{fields}}}"),
                format!("owner+diy[86,86,86,86,86,86,116,300]{{\"effective_skills\":{fields}}}"),
            ] {
                assert_eq!(PlayerSpec::parse(&raw), Err(PlayerSpecError::InvalidEffectiveSkillOverlay));
            }
        }
        let disabled = PlayerSpec::parse(r#"owner+ol:{"skills":{"sklfire":64},"effective_skills":false}"#).unwrap();
        assert!(disabled.overlay.unwrap().effective_skills.is_none());
        let invalid = r#"owner+ol:{"effective_skills":{"sklfire":64},"effective_skill_redistribution":1.5}"#;
        assert_eq!(PlayerSpec::parse(invalid), Err(PlayerSpecError::InvalidEffectiveSkillOverlay));
    }

    use super::{export_player, parse_plus_separated_groups};
    use crate::namerena::{NamerenaInput, PreparedRoster};

    #[test]
    fn prepared_export_matches_raw_export_in_all_supported_formats() {
        for raw in [
            "alice@red",
            "mario@red+fire",
            r#"alice@red+ol:{"skills":{"sklheal":"40+30","sklclone":60,"sklsummon":55}}"#,
        ] {
            let input = NamerenaInput::from_raw_groups(&[vec![raw.to_owned()]]).unwrap();
            let roster = PreparedRoster::build(&input, crate::namerena::eval_name::DEFAULT_EVAL_RQ).unwrap();
            for (old, minions) in [(true, false), (false, false), (false, true)] {
                assert_eq!(
                    crate::cli_api::to_diy_prepared(&roster.players[0], old, minions).unwrap(),
                    crate::cli_api::to_diy(raw, old, minions).unwrap(),
                    "{raw}, old={old}, minions={minions}"
                );
            }
        }
    }

    #[test]
    fn prepared_export_uses_supplied_attributes_without_rebuilding() {
        let input = NamerenaInput::from_raw_groups(&[vec!["alice@red".to_owned()]]).unwrap();
        let mut roster = PreparedRoster::build(&input, crate::namerena::eval_name::DEFAULT_EVAL_RQ).unwrap();
        let player = &mut roster.players[0];
        player.attrs[0] = 1234;
        let exported = crate::cli_api::to_diy_prepared(player, false, false).unwrap();
        let (_, json) = exported.split_once("+ol:").unwrap();
        let value: serde_json::Value = serde_json::from_str(json).unwrap();
        assert_eq!(value["attrs"][0], 1270);
    }

    #[test]
    fn prepared_export_rejects_old_format_with_minions() {
        let input = NamerenaInput::from_raw_groups(&[vec!["alice".to_owned()]]).unwrap();
        let roster = PreparedRoster::build(&input, crate::namerena::eval_name::DEFAULT_EVAL_RQ).unwrap();
        let error = crate::cli_api::to_diy_prepared(&roster.players[0], true, true).unwrap_err();
        assert_eq!(error.code(), crate::cli_api::CliApiErrorCode::InvalidInput);
    }

    #[test]
    fn invisible_each_score_member_has_its_own_prefix_and_profile_marker() {
        let raw = "alice+\u{2028}@bob@red+user@\x02\rcarol+\"x+y\"";
        assert_eq!(
            parse_plus_separated_groups(raw),
            [vec!["alice", "bob@red", "user@\x02"], vec!["carol", "\"x+y\""]]
        );
        let raw = "J\"x+o\u{2060}l:{\"power\":1e+2,\"text\":\"a+b\"}+\u{2028}@bob";
        assert_eq!(
            parse_plus_separated_groups(raw),
            [vec![r#"J"x+ol:{"power":1e+2,"text":"a+b"}"#, "bob"]]
        );
    }

    #[test]
    fn invisible_namer_pf_cleans_labels_and_detects_overlay_before_splitting() {
        let raw = "\u{2028}@al\u{200b}ice+o\u{2060}l:{\"skills\":{\"fire\":\"40+30\"}}+\u{200b}+  @bob@red\n\u{200b}seed:1@!";
        assert_eq!(
            parse_plus_separated_groups(raw),
            [vec![r#"alice+ol:{"skills":{"fire":"40+30"}}"#, "bob@red"]]
        );
    }

    #[test]
    fn parse_plus_groups_keeps_ol_overlay_with_whitespace() {
        let raw = r#"alice+ol: {"attrs":[86,86,86,86,86,86,86,300],"skills":{"sklheal":"40+30"}}+bob"#;

        assert_eq!(
            parse_plus_separated_groups(raw),
            vec![vec![
                r#"alice+ol: {"attrs":[86,86,86,86,86,86,86,300],"skills":{"sklheal":"40+30"}}"#.to_string(),
                "bob".to_string(),
            ]]
        );
    }

    #[test]
    fn parse_plus_groups_keeps_diy_overlay_with_trailing_json() {
        let raw = r#"alice+diy[86,86,86,86,86,86,86,300]{"sklheal":"40+30"}+bob"#;

        assert_eq!(
            parse_plus_separated_groups(raw),
            vec![vec![
                r#"alice+diy[86,86,86,86,86,86,86,300]{"sklheal":"40+30"}"#.to_string(),
                "bob".to_string(),
            ]]
        );
    }

    #[test]
    fn export_player_uses_plus_as_to_diy_group_separator() {
        let exported = export_player("1@a+2@a", true, false).unwrap();
        let groups = parse_plus_separated_groups(&exported);

        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].len(), 2);
        assert!(groups[0][0].starts_with("1@a+diy["));
        assert!(groups[0][1].starts_with("2@a+diy["));
    }

    #[test]
    fn export_player_keeps_overlay_suffix_with_player() {
        let raw = r#"1@a+diy[86,86,86,86,86,86,86,300]{"sklheal":"40+30"}+2@a"#;
        let exported = export_player(raw, true, false).unwrap();
        let groups = parse_plus_separated_groups(&exported);

        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].len(), 2);
        assert!(groups[0][0].starts_with("1@a+diy["));
        assert!(groups[0][1].starts_with("2@a+diy["));
    }

    #[test]
    fn export_player_keeps_single_plus_weapon_suffix_on_one_player() {
        let raw = "mario@red+fire";
        let original_input = NamerenaInput::from_raw_groups(&[vec![raw.to_owned()]]).unwrap();
        let original = PreparedRoster::build(&original_input, crate::namerena::eval_name::DEFAULT_EVAL_RQ).unwrap();

        let exported = export_player(raw, false, true).unwrap();
        assert!(exported.starts_with("mario@red+ol:"));
        assert!(!exported.contains("+fire+ol:"));

        let exported_input = NamerenaInput::from_raw_groups(&[vec![exported]]).unwrap();
        let reparsed = PreparedRoster::build(&exported_input, crate::namerena::eval_name::DEFAULT_EVAL_RQ).unwrap();
        assert_eq!(reparsed.players.len(), 1);
        assert_eq!(reparsed.players[0].attrs, original.players[0].attrs);
        assert_eq!(reparsed.players[0].status, original.players[0].status);
        let original_entries = original.players[0]
            .skills
            .entries
            .iter()
            .filter(|entry| entry.level > 0)
            .cloned()
            .collect::<Vec<_>>();
        let reparsed_entries = reparsed.players[0]
            .skills
            .entries
            .iter()
            .filter(|entry| entry.level > 0)
            .cloned()
            .collect::<Vec<_>>();
        assert_eq!(reparsed_entries, original_entries);
        let original_order = original.players[0]
            .skills
            .active_order
            .iter()
            .filter(|key| original_entries.iter().any(|entry| entry.key == **key))
            .collect::<Vec<_>>();
        let reparsed_order = reparsed.players[0]
            .skills
            .active_order
            .iter()
            .filter(|key| reparsed_entries.iter().any(|entry| entry.key == **key))
            .collect::<Vec<_>>();
        assert_eq!(reparsed_order, original_order);
    }

    #[test]
    fn export_player_accepts_double_plus_for_unteamed_group() {
        let exported = export_player("mario++luigi", true, false).unwrap();
        let groups = parse_plus_separated_groups(&exported);

        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].len(), 2);
        assert!(groups[0][0].starts_with("mario+diy["));
        assert!(groups[0][1].starts_with("luigi+diy["));
    }
}
