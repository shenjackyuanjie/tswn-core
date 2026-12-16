use std::borrow::Cow;
use std::fmt;

use super::{BOOST_NAMES, BOSS_NAMES, PlayerOverlay};

mod normalize;
use normalize::missing_name;
pub use normalize::{normalize_player_line, normalized_namerena_lines};

/// 单个名字的最大字节数（UTF-8）。
pub const NAME_MAX_LEN: usize = 256;
/// 单个阵营名的最大字节数（UTF-8）。
pub const TEAM_MAX_LEN: usize = 256;
/// seed 行前缀；完整格式为 `seed:<非空字符串>@!`，匹配区分大小写。
pub const SEED_PREFIX: &str = "seed:";
/// Rinick 属性修改器的 Boss 别名输入。
pub const RINICK_MODIFIER_BOSS_ALIAS: &str = "Rinick属性修改器@!";

/// 名字的身份分类：普通、分身、Boss、加成、seed 与各类测试身份。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayerClass {
    Normal,
    Clone,
    Boss,
    Boost,
    Seed,
    Test1,
    Test2,
    TestEx,
}

/// 已解析的单个名字输入，分别保留清洗后的行、身份、阵营、武器与覆盖配置。
///
/// 身份与展示名不是战斗实体主键。构建阶段使用这里的阵营参与名字推导，
/// 对战分组则由 [`NamerenaInput`] 单独保存；同阵营不等于同一输入队伍。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerSpec {
    pub raw: String,
    pub name: String,
    pub team: Option<String>,
    pub weapon: Option<String>,
    pub overlay: Option<PlayerOverlay>,
    pub class: PlayerClass,
}

/// 单个名字输入解析错误：名字或阵营超长、`effective_skills` overlay 非法、seed 行数量超过一条。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlayerSpecError {
    NameTooLong { len: usize, max: usize },
    TeamTooLong { len: usize, max: usize },
    InvalidEffectiveSkillOverlay,
    MultipleSeeds { count: usize },
}

impl fmt::Display for PlayerSpecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NameTooLong { len, max } => write!(f, "player name is too long: {len} bytes (max {max})"),
            Self::TeamTooLong { len, max } => write!(f, "team name is too long: {len} bytes (max {max})"),
            Self::InvalidEffectiveSkillOverlay => write!(
                f,
                "invalid effective_skills overlay: expected a boolean or skill weight map with a valid adjustment and redistribution"
            ),
            Self::MultipleSeeds { count } => write!(f, "multiple seed lines are not allowed: found {count}"),
        }
    }
}

impl std::error::Error for PlayerSpecError {}

/// 保留输入队伍顺序的已解析对局材料，seed 行不占玩家位置。
///
/// `groups` 与 `seed` 各自拥有文本数据，可独立传给构建与战斗初始化；
/// 此类型本身不生成随机流或推进对局。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamerenaInput {
    pub groups: Vec<Vec<PlayerSpec>>,
    pub seed: Vec<String>,
}

impl PlayerSpec {
    /// 拆分单个名字的 `@` 阵营与引号外 `+` 后缀，并按 UTF-8 字节数校验长度。
    ///
    /// 名字与有效阵营各最多 256 字节，超限返回错误；空阵营或含 `:` 的阵营
    /// 按无阵营处理。此入口不拒绝空名字，也不将普通武器后缀当作非法输入；
    /// 对局级空输入检查由高层 API 负责。
    pub fn parse(raw: &str) -> Result<Self, PlayerSpecError> {
        let raw = normalize_player_line(raw);
        let input = canonical_player_input(&raw);
        let (identity, suffix) = input.split_once('+').map_or((input, None), |(identity, suffix)| (identity, Some(suffix)));
        let (name, team) = identity.split_once('@').map_or((identity, None), |(name, team)| (name, Some(team)));
        // JS `parse_names` 将带 `:` 的 `@` 后缀当作无队名处理；这类形式常被
        // `/namer-pf` 输入附带的元数据使用，不能参与 clan 的 RC4 与属性构造。
        let team = team.filter(|team| !team.is_empty() && !team.contains(':'));

        if name.len() > NAME_MAX_LEN {
            return Err(PlayerSpecError::NameTooLong {
                len: name.len(),
                max: NAME_MAX_LEN,
            });
        }
        if let Some(team) = team
            && team.len() > TEAM_MAX_LEN
        {
            return Err(PlayerSpecError::TeamTooLong {
                len: team.len(),
                max: TEAM_MAX_LEN,
            });
        }

        let mut weapon = None::<String>;
        let mut overlay = None;
        if let Some(suffix) = suffix {
            for segment in split_by_plus_outside_quotes(suffix) {
                let segment = segment.trim_matches(is_js_regex_space);
                if segment.is_empty() {
                    continue;
                }
                if let Some(parsed) = PlayerOverlay::parse_inline(segment) {
                    overlay = Some(parsed);
                } else if (segment.starts_with("diy[") || segment.starts_with("ol:"))
                    && [
                        "\"effective_skills\"",
                        "\"effective_skill_redistribution\"",
                        "\"effective_skill_priority\"",
                        "\"effective_skill_adjustment\"",
                    ]
                    .into_iter()
                    .any(|field| {
                        segment
                            .match_indices(field)
                            .any(|(index, key)| segment[index + key.len()..].trim_start().starts_with(':'))
                    })
                {
                    return Err(PlayerSpecError::InvalidEffectiveSkillOverlay);
                } else if let Some(existing) = &mut weapon {
                    existing.push('+');
                    existing.push_str(segment);
                } else {
                    weapon = Some(segment.to_owned());
                }
            }
        }

        let name = name.to_owned();
        let team = team.map(str::to_owned);
        let class = if is_normalized_seed_line(&raw) {
            PlayerClass::Seed
        } else {
            classify(&name, team.as_deref())
        };
        Ok(Self {
            raw: raw.into_owned(),
            name,
            team,
            weapon,
            overlay,
            class,
        })
    }

    /// 把本条目的 raw 归一为 ID 名：去掉武器与 overlay 后缀、按规则处理阵营。
    pub fn id_name(&self) -> String { raw_namerena_to_id_name(&self.raw) }
}

impl NamerenaInput {
    /// 规范化换行后解析整个对局，按空行决定输入队伍并提取 seed 行。
    ///
    /// 移除末尾空行后，存在空行则按连续块组队，否则每行独立成队；
    /// 只有 `seed:<非空字符串>@!` 形式的行才会被提取为 seed，且最多允许一条；
    /// 前缀匹配区分大小写，其他 `seed:` 开头的行按普通玩家处理。
    /// 任一玩家长度超限或出现多条 seed 行则返回错误；全空或只有 seed 的输入可得到空阵容。
    pub fn parse(raw_input: &str) -> Result<Self, PlayerSpecError> {
        let (raw_groups, _) = Self::split_raw(raw_input);
        Self::from_raw_groups(&raw_groups)
    }

    /// 共享文本分组规则。旧拆分 API 仍返回含 seed 的组；若按空行分队，孤立的 seed 附在相邻队伍。
    /// 多条 seed 留给上层一次性报错，不对无效输入反复移除和搜索队伍。
    pub fn split_raw(raw: &str) -> (Vec<Vec<String>>, Vec<String>) {
        let lines = normalized_namerena_lines(raw);
        let seed = lines.iter().filter(|line| is_normalized_seed_line(line)).cloned().collect::<Vec<_>>();
        if !lines.iter().any(String::is_empty) {
            return (lines.into_iter().map(|line| vec![line]).collect(), seed);
        }
        let mut groups = split_blank_line_groups(lines);
        if seed.len() == 1
            && groups.len() > 1
            && let Some(index) = groups.iter().position(|group| group == &seed)
        {
            let isolated = groups.remove(index);
            if index == 0 {
                groups[0].splice(..0, isolated);
            } else {
                groups[index - 1].extend(isolated);
            }
        }
        (groups, seed)
    }

    /// 从已按空行分组的 raw 行构建输入，并从中提取 seed 行；
    /// 只含 seed 的组会被丢弃，任一玩家长度超限或出现多条 seed 行返回错误。
    pub fn from_raw_groups(raw_groups: &[Vec<String>]) -> Result<Self, PlayerSpecError> {
        let expanded = expand_boss_squads(raw_groups);
        let raw_groups = expanded.as_ref();
        let seed = raw_groups
            .iter()
            .flatten()
            .filter(|line| is_normalized_seed_line(line))
            .cloned()
            .collect::<Vec<_>>();
        if seed.len() > 1 {
            return Err(PlayerSpecError::MultipleSeeds { count: seed.len() });
        }
        let mut groups = Vec::with_capacity(raw_groups.len());
        for raw_group in raw_groups {
            let mut group = Vec::with_capacity(raw_group.len());
            for raw in raw_group {
                if !is_normalized_seed_line(raw) {
                    group.push(PlayerSpec::parse(raw)?);
                }
            }
            if !group.is_empty() {
                groups.push(group);
            }
        }
        Ok(Self { groups, seed })
    }
}

/// 名单中的成员独立于相邻项，不推断跨行阵营；无名项和 seed 都不是玩家。
pub fn normalize_player_member(raw: &str) -> Option<Cow<'_, str>> {
    let line = normalize_player_line(raw);
    (!missing_name(&line) && !is_normalized_seed_line(&line)).then_some(line)
}

/// 已分组的评分和导入入口只取真实玩家，不允许 seed 占用玩家或陪测槽位。
pub fn normalize_player_group(group: &[String]) -> Cow<'_, [String]> { normalize_group(group, false) }

/// 不重分队；清洗后丢弃无名项，保留其余成员的顺序与重复次数。
fn normalize_group(group: &[String], keep_seed: bool) -> Cow<'_, [String]> {
    let mut result = None::<Vec<String>>;
    for (index, raw) in group.iter().enumerate() {
        let line = normalize_player_line(raw);
        let missing = missing_name(&line) || (!keep_seed && is_normalized_seed_line(&line));
        if missing || line != raw.as_str() {
            result.get_or_insert_with(|| group[..index].to_vec());
        }
        if !missing && let Some(result) = &mut result {
            result.push(line.into_owned());
        }
    }
    result.map_or(Cow::Borrowed(group), Cow::Owned)
}

/// 先统一清洗已分组输入，再识别兔狐小队；模板与初始化 roster 必须看到同一批成员。
pub fn expand_boss_squads(groups: &[Vec<String>]) -> Cow<'_, [Vec<String>]> {
    fn squad_identity(identity: &str) -> Option<(&'static str, &'static str, usize)> {
        match identity {
            "fox@!" | "fox1@!" | "fox2@!" | "fox3@!" | "fox4@!" => Some(("fox", "", 0)),
            "ribbit@!" | "ribbit1@!" | "ribbit2@!" | "ribbit3@!" | "ribbit4@!" => Some(("ribbit", "", 1)),
            "fox_@!" | "fox1_@!" | "fox2_@!" | "fox3_@!" | "fox4_@!" => Some(("fox", "_", 2)),
            "ribbit_@!" | "ribbit1_@!" | "ribbit2_@!" | "ribbit3_@!" | "ribbit4_@!" => Some(("ribbit", "_", 3)),
            _ => None,
        }
    }
    let mut cleaned = Cow::Borrowed(groups);
    for (index, group) in groups.iter().enumerate() {
        if let Cow::Owned(lines) = normalize_group(group, true) {
            cleaned.to_mut()[index] = lines;
        }
    }
    if !cleaned
        .iter()
        .flatten()
        .any(|raw| squad_identity(raw.split('+').next().unwrap_or("")).is_some())
    {
        return cleaned;
    }
    Cow::Owned(
        cleaned
            .iter()
            .map(|group| {
                let mut expanded = Vec::new();
                // 普通与下划线备份分别去重，允许两种难度同时出战。
                let mut emitted = [false; 4];
                for raw in group {
                    let identity = raw.split('+').next().unwrap_or("");
                    let squad = squad_identity(identity);
                    if let Some((squad, suffix, index)) = squad {
                        if emitted[index] {
                            continue;
                        }
                        emitted[index] = true;
                        for i in 1..=4 {
                            let member = format!("{squad}{i}{suffix}@!");
                            let original = group.iter().find(|line| line.split('+').next() == Some(member.as_str()));
                            expanded.push(original.cloned().unwrap_or(member));
                        }
                    } else {
                        expanded.push(raw.clone());
                    }
                }
                expanded
            })
            .collect(),
    )
}

/// 判断一行是否为合法 seed 行：`seed:<非空字符串>@!`，且字符串部分不含 `@` 或 `+`。
///
/// 战队名不是 `!`（包括没有 `@!` 后缀）或带武器分隔符的 `seed:` 开头行属于普通玩家，不是 seed。
pub fn is_seed_line(raw: &str) -> bool { raw.contains(':') && is_normalized_seed_line(&normalize_player_line(raw)) }

fn is_normalized_seed_line(raw: &str) -> bool {
    let Some(rest) = raw.strip_prefix(SEED_PREFIX) else {
        return false;
    };
    let Some(seed) = rest.strip_suffix("@!") else {
        return false;
    };
    !seed.is_empty() && !seed.contains('@') && !seed.contains('+')
}

/// 把 raw namerena 文本转换为 ID 名：去武器后缀，无阵营或阵营与名字相同/含 `:` 时只用名字。
pub fn raw_namerena_to_id_name(raw: &str) -> String {
    let mut output = String::new();
    raw_namerena_to_id_name_into(raw, &mut output);
    output
}

/// 把 raw 玩家输入归一化为 `名字@队伍` 形式的 id 名称写入 output。
pub fn raw_namerena_to_id_name_into(raw: &str, output: &mut String) {
    output.clear();
    let line = normalize_player_line(raw);
    if missing_name(&line) {
        return;
    }
    let raw = canonical_player_input(&line);
    let no_weapon = raw.split_once('+').map_or(raw, |(left, _)| left);
    let Some((name, team)) = no_weapon.split_once('@') else {
        output.push_str(no_weapon);
        return;
    };
    if team.is_empty() || team == name || team.contains(':') {
        output.push_str(name);
    } else {
        output.push_str(name);
        output.push('@');
        output.push_str(team);
    }
}

/// 规范化玩家输入：Boss 别名替换为规范写法。
fn canonical_player_input(raw: &str) -> &str {
    match raw {
        RINICK_MODIFIER_BOSS_ALIAS => "Rinick+属性修改器",
        _ => raw,
    }
}

/// 按名字与队伍后缀分类玩家：Boss / Boost / TestEx / Test1 / Test2 / Normal。
///
/// seed 的判定由完整 raw 行决定，在 [`PlayerSpec::parse`] 中单独处理。
fn classify(name: &str, team: Option<&str>) -> PlayerClass {
    match team {
        Some("!") if BOSS_NAMES.contains(&super::boss_combat_name(name)) => PlayerClass::Boss,
        Some("!") if BOOST_NAMES.contains(&name) => PlayerClass::Boost,
        Some("!") => PlayerClass::TestEx,
        Some("\u{0002}") => PlayerClass::Test1,
        Some("\u{0003}") => PlayerClass::Test2,
        _ => PlayerClass::Normal,
    }
}

/// 按空行把行列表切分为多个组。
fn split_blank_line_groups(lines: Vec<String>) -> Vec<Vec<String>> {
    let mut groups = Vec::new();
    let mut current = Vec::new();
    for line in lines {
        if line.is_empty() {
            if !current.is_empty() {
                groups.push(std::mem::take(&mut current));
            }
        } else {
            current.push(line);
        }
    }
    if !current.is_empty() {
        groups.push(current);
    }
    groups
}

/// 按引号外的 `+` 切分字符串。
fn split_by_plus_outside_quotes(raw: &str) -> Vec<String> {
    let mut segments = Vec::new();
    let mut start = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for (index, ch) in raw.char_indices() {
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
        } else if ch == '+' {
            segments.push(raw[start..index].to_owned());
            start = index + ch.len_utf8();
        }
    }
    segments.push(raw[start..].to_owned());
    segments
}

/// JS 正则 `\s` 语义的空白字符判定。
fn is_js_regex_space(ch: char) -> bool {
    matches!(ch as u32, 9..=13 | 32 | 160 | 5760 | 8192..=8202 | 8232..=8233 | 8239 | 8287 | 12288 | 65279)
}

/// 按 JS 行尾空白语义 trim 行尾。
pub fn trim_js_line_end(value: &str) -> &str { value.trim_end_matches(is_js_regex_space) }

#[cfg(test)]
mod tests {
    use super::*;
    use crate::namerena::SkillBoost;

    #[test]
    fn parses_identity_weapon_and_overlay_without_splitting_quoted_plus() {
        let spec = PlayerSpec::parse(r#"alice@red+blade+ol:{"skills":{"fire":"40+30"},"weapon":"x+y"}"#).unwrap();
        assert_eq!(spec.name, "alice");
        assert_eq!(spec.team.as_deref(), Some("red"));
        assert_eq!(spec.weapon.as_deref(), Some("blade"));
        assert_eq!(
            spec.overlay.as_ref().and_then(|overlay| overlay.skills.as_ref()).unwrap()[0].1,
            SkillBoost::SlotBoost { base: 40, boost: 30 }
        );
        assert_eq!(spec.id_name(), "alice@red");
    }

    #[test]
    fn parses_raw_groups_and_extracts_seed_lines() {
        let input = NamerenaInput::parse("seed:7@!\r\na\r\n\r\nb@team\r\n").unwrap();
        assert_eq!(input.seed, ["seed:7@!"]);
        assert_eq!(input.groups.len(), 2);
        assert_eq!(input.groups[0][0].name, "a");
        assert_eq!(input.groups[1][0].id_name(), "b@team");
    }

    #[test]
    fn invisible_js_prefixes_do_not_create_players_or_hide_special_lines() {
        for ch in '\0'..=char::MAX {
            // ECMAScript 空白与 Unicode White_Space 的差别是加 BOM、减 NEL，换行另测。
            if !(ch.is_whitespace() || ch == '\u{feff}') || matches!(ch, '\r' | '\n' | '\u{85}') {
                continue;
            }
            let raw = format!("{ch}seed:52@!\n{ch}@alice@red\n{ch}:@@{ch}\n{ch}yuri@!\n{ch}@");
            let input = NamerenaInput::parse(&raw).unwrap();
            assert_eq!(input.seed, ["seed:52@!"], "U+{:04X}", ch as u32);
            assert_eq!(input.groups.iter().map(Vec::len).collect::<Vec<_>>(), [1, 1]);
            assert_eq!(input.groups[0][0].id_name(), "alice@red");
            assert_eq!(input.groups[1][0].class, PlayerClass::Boss);
        }
    }

    #[test]
    fn invisible_unicode_controls_cannot_split_identity_or_disguise_seed() {
        use unicode_properties::{GeneralCategory, UnicodeGeneralCategory};

        for ch in '\0'..=char::MAX {
            match ch.general_category() {
                GeneralCategory::NonspacingMark | GeneralCategory::EnclosingMark => {
                    assert!(normalize_player_line(&ch.to_string()).is_empty(), "{ch:?}");
                }
                GeneralCategory::Control
                | GeneralCategory::Format
                | GeneralCategory::LineSeparator
                | GeneralCategory::ParagraphSeparator
                    if !matches!(ch, '\t' | '\r' | '\n') =>
                {
                    assert_eq!(
                        normalize_player_line(&format!("a{ch}b@r{ch}d+f{ch}ire")),
                        "ab@rd+fire",
                        "{ch:?}"
                    );
                    assert_eq!(normalize_player_line(&format!("se{ch}ed:5{ch}2@!")), "seed:52@!", "{ch:?}");
                }
                _ => {}
            }
        }
    }

    #[test]
    fn invisible_tolerated_spacing_matches_js_clan_inheritance_and_weapon_boundaries() {
        let raw = "red\n\t:@  a\u{3000}+fire\n\u{a0}b@blue\n\u{2009}c\n\nsolo:\n d\n e@foo\u{3000}bar";
        let input = NamerenaInput::parse(raw).unwrap();
        let ids = input
            .groups
            .iter()
            .map(|g| g.iter().map(PlayerSpec::id_name).collect::<Vec<_>>())
            .collect::<Vec<_>>();
        assert_eq!(ids, [vec!["a@red", "b@blue", "c@red"], vec!["solo:", "d", "e@foo\u{3000}bar"]]);
        assert_eq!(input.groups[0][0].weapon.as_deref(), Some("fire"));
        let solo = NamerenaInput::parse("red\n a\n b\nother").unwrap();
        assert_eq!(solo.groups.len(), 3);
        assert_eq!(solo.groups[1][0].id_name(), "b@red");
        assert_eq!(raw_namerena_to_id_name("  a\u{3000}+fire"), "a");
        let too_long = format!("{}\n a", "读".repeat(120));
        assert!(matches!(
            NamerenaInput::parse(&too_long),
            Err(PlayerSpecError::TeamTooLong { .. })
        ));
    }

    #[test]
    fn invisible_controls_are_filtered_before_identity_length_and_seed_checks() {
        let raw = "\u{2066}al\0i\u{2028}ce@r\u{85}e\u{200b}d+fi\u{ad}re\u{2069}";
        let player = PlayerSpec::parse(raw).unwrap();
        assert_eq!(player, PlayerSpec::parse("alice@red+fire").unwrap());
        assert_eq!(raw_namerena_to_id_name(raw), "alice@red");
        assert!(is_seed_line("\u{200e}se\u{2060}ed:52@!\u{200b}"));
        assert!(!is_seed_line("seed:\u{200b}@!"));
        let raw_groups = [vec!["\u{202e}seed:1@!".into(), "\u{200b}".into(), "f\u{feff}ox@!".into()]];
        let input = NamerenaInput::from_raw_groups(&raw_groups).unwrap();
        assert_eq!(input.seed, ["seed:1@!"]);
        assert_eq!(input.groups[0].len(), 4);
        assert_eq!(input.groups[0][0].id_name(), "fox1@!");
        assert_eq!(
            NamerenaInput::parse("seed:1@!\n\u{200b}seed:2@!"),
            Err(PlayerSpecError::MultipleSeeds { count: 2 })
        );
        let long = "a\u{2060}".repeat(NAME_MAX_LEN);
        assert_eq!(PlayerSpec::parse(&long).unwrap().name, "a".repeat(NAME_MAX_LEN));
        assert!(matches!(
            PlayerSpec::parse(&format!("{long}a")),
            Err(PlayerSpecError::NameTooLong { .. })
        ));
    }

    #[test]
    fn invisible_formatting_requires_a_real_base_or_an_exact_profile_team() {
        for name in [
            "a\tb",
            "a\u{a0}b",
            "a\u{3000}b",
            "e\u{301}",
            "👩\u{200d}💻",
            "❤\u{fe0f}",
            "葛\u{e0100}",
            "می\u{200c}روم",
            "5\u{fe0f}\u{20e3}",
        ] {
            assert_eq!(PlayerSpec::parse(name).unwrap().name, name);
        }
        for ch in [
            '\u{2}',
            '\u{3}',
            '\u{34f}',
            '\u{180e}',
            '\u{200c}',
            '\u{200d}',
            '\u{2063}',
            '\u{2800}',
            '\u{3164}',
            '\u{fe0e}',
            '\u{fe0f}',
            '\u{e0041}',
            '\u{e0100}',
            '\u{10ffff}',
        ] {
            let raw = format!("a{ch}b@r{ch}d");
            assert_eq!(PlayerSpec::parse(&raw).unwrap().id_name(), "ab@rd", "U+{:04X}", ch as u32);
            assert_eq!(normalize_player_line(&format!("seed:5{ch}2@!")), "seed:52@!");
        }
        assert_eq!(PlayerSpec::parse("alpha@\u{2}+fire").unwrap().class, PlayerClass::Test1);
        assert_eq!(PlayerSpec::parse("al\x03pha@\x02").unwrap().class, PlayerClass::Test1);
        assert_eq!(PlayerSpec::parse("alpha@\x02x").unwrap().team.as_deref(), Some("x"));
        assert_eq!(PlayerSpec::parse("alpha@\u{3}").unwrap().class, PlayerClass::Test2);
        assert_eq!(raw_namerena_to_id_name("\u{200b}@red"), "");
        for raw in [
            "\u{2028}@@ se\u{200b}ed:7@!",
            "می\u{200c}\u{17b4}",
            "al\x03pha@\x02",
            "甲\u{e0100}\u{e0101}",
            "a \u{200b}+火",
        ] {
            let clean = normalize_player_line(raw);
            assert_eq!(normalize_player_line(&clean), clean, "{raw:?}");
        }
    }

    #[test]
    fn seed_lines_require_a_non_empty_value_and_exclamation_team() {
        assert!(is_seed_line("seed:7@!"));
        assert!(is_seed_line("seed:2026-03-07 #013595@!"));
        assert!(is_seed_line("seed:7@!   "));
        assert!(!is_seed_line("seed:7"));
        assert!(!is_seed_line("seed:7@red"));
        assert!(!is_seed_line("seed:7@!+fire"));
        assert!(!is_seed_line("seed:7+weapon@!"));
        assert!(!is_seed_line("seed:@!"));
        assert!(!is_seed_line("seed:7@!@extra"));
    }

    #[test]
    fn seed_like_lines_without_exclamation_team_are_regular_players() {
        let input = NamerenaInput::parse("seed:one@red\n\nseed:two").unwrap();
        assert!(input.seed.is_empty());
        assert_eq!(input.groups.len(), 2);
        assert_eq!(input.groups[0][0].name, "seed:one");
        assert_eq!(input.groups[0][0].team.as_deref(), Some("red"));
        assert_eq!(input.groups[0][0].class, PlayerClass::Normal);
        assert_eq!(input.groups[1][0].name, "seed:two");
        assert_eq!(input.groups[1][0].class, PlayerClass::Normal);

        let seed = PlayerSpec::parse("seed:one@!").unwrap();
        assert_eq!(seed.class, PlayerClass::Seed);
        let seed_with_weapon = PlayerSpec::parse("seed:one@!+fire").unwrap();
        assert_ne!(seed_with_weapon.class, PlayerClass::Seed);
    }

    #[test]
    fn multiple_seed_lines_are_rejected() {
        let error = NamerenaInput::parse("alice\n\nseed:one@!\nseed:two@!").unwrap_err();
        assert_eq!(error, PlayerSpecError::MultipleSeeds { count: 2 });

        let error = NamerenaInput::from_raw_groups(&[
            vec!["alice".to_owned()],
            vec!["seed:one@!".to_owned()],
            vec!["seed:two@!".to_owned()],
        ])
        .unwrap_err();
        assert_eq!(error, PlayerSpecError::MultipleSeeds { count: 2 });
    }

    #[test]
    fn parses_trailing_empty_team_as_no_team() {
        let spec = PlayerSpec::parse("宗铭丸 #DCVIDQJX@").unwrap();
        assert_eq!(spec.name, "宗铭丸 #DCVIDQJX");
        assert_eq!(spec.team, None);
        assert_eq!(spec.id_name(), "宗铭丸 #DCVIDQJX");
    }

    #[test]
    fn parses_colon_team_suffix_as_no_team() {
        let spec = PlayerSpec::parse("荧屏上的梦想 NWKm7L_6@dream_on_screen qp:6070").unwrap();
        assert_eq!(spec.name, "荧屏上的梦想 NWKm7L_6");
        assert_eq!(spec.team, None);
        assert_eq!(spec.id_name(), "荧屏上的梦想 NWKm7L_6");
    }

    #[test]
    fn classifies_special_profiles() {
        assert_eq!(PlayerSpec::parse("covid@!").unwrap().class, PlayerClass::Boss);
        assert_eq!(PlayerSpec::parse("云剑狄卡敢@!").unwrap().class, PlayerClass::Boost);
        assert_eq!(PlayerSpec::parse("target@!").unwrap().class, PlayerClass::TestEx);
        assert_eq!(PlayerSpec::parse("target@\u{0002}").unwrap().class, PlayerClass::Test1);
    }
}
