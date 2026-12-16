use std::fmt;

use super::{BOOST_NAMES, BOSS_NAMES, PlayerOverlay};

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

/// 已解析的单个名字输入，分别保留原文、身份、阵营、武器与覆盖配置。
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
        let raw = trim_js_line_end(raw);
        let input = canonical_player_input(raw);
        let (identity, suffix) = input.split_once('+').map_or((input, None), |(identity, suffix)| (identity, Some(suffix)));
        let (name, team) = identity
            .split_once('@')
            .map_or((identity, None), |(name, team)| (name, Some(trim_js_line_end(team))));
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
                let segment = trim_js_name_like(&segment);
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
        let class = if is_seed_line(raw) {
            PlayerClass::Seed
        } else {
            classify(&name, team.as_deref())
        };
        Ok(Self {
            raw: raw.to_owned(),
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
        let normalized = raw_input.replace("\r\n", "\n").replace('\r', "\n");
        let mut lines = normalized.split('\n').map(trim_js_line_end).map(str::to_owned).collect::<Vec<_>>();
        while lines.last().is_some_and(String::is_empty) {
            lines.pop();
        }
        let seed = lines.iter().filter(|line| is_seed_line(line)).cloned().collect::<Vec<_>>();

        let raw_groups = if lines.iter().any(String::is_empty) {
            split_blank_line_groups(lines)
        } else {
            lines.into_iter().map(|line| vec![line]).collect()
        };
        Self::from_raw_groups_with_seed(&raw_groups, seed)
    }

    /// 从已按空行分组的 raw 行构建输入，并从中提取 seed 行；
    /// 只含 seed 的组会被丢弃，任一玩家长度超限或出现多条 seed 行返回错误。
    pub fn from_raw_groups(raw_groups: &[Vec<String>]) -> Result<Self, PlayerSpecError> {
        let seed = raw_groups.iter().flatten().filter(|line| is_seed_line(line)).cloned().collect();
        Self::from_raw_groups_with_seed(raw_groups, seed)
    }

    /// 从 raw 组与种子行构造 `NamerenaInput`：seed 行不进入玩家组，空组丢弃。
    /// 显式 seed 列表最多包含一条；多个 seed 会返回错误。
    fn from_raw_groups_with_seed(raw_groups: &[Vec<String>], seed: Vec<String>) -> Result<Self, PlayerSpecError> {
        if seed.len() > 1 {
            return Err(PlayerSpecError::MultipleSeeds { count: seed.len() });
        }
        // 小队别名在分组内展开，四名成员保留同一战斗队伍。
        let expanded = expand_boss_squads(raw_groups);
        let raw_groups = expanded.as_ref();
        let mut groups = Vec::with_capacity(raw_groups.len());
        for raw_group in raw_groups {
            let mut group = Vec::with_capacity(raw_group.len());
            for raw in raw_group {
                if !is_seed_line(raw) {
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

/// 兔狐成员始终整队加入；重复解析已展开的队伍不会产生重复成员。
pub fn expand_boss_squads(groups: &[Vec<String>]) -> std::borrow::Cow<'_, [Vec<String>]> {
    fn squad_identity(identity: &str) -> Option<(&'static str, &'static str, usize)> {
        match identity {
            "fox@!" | "fox1@!" | "fox2@!" | "fox3@!" | "fox4@!" => Some(("fox", "", 0)),
            "ribbit@!" | "ribbit1@!" | "ribbit2@!" | "ribbit3@!" | "ribbit4@!" => Some(("ribbit", "", 1)),
            "fox_@!" | "fox1_@!" | "fox2_@!" | "fox3_@!" | "fox4_@!" => Some(("fox", "_", 2)),
            "ribbit_@!" | "ribbit1_@!" | "ribbit2_@!" | "ribbit3_@!" | "ribbit4_@!" => Some(("ribbit", "_", 3)),
            _ => None,
        }
    }
    if !groups
        .iter()
        .flatten()
        .any(|raw| squad_identity(raw.trim_end().split('+').next().unwrap_or("")).is_some())
    {
        return std::borrow::Cow::Borrowed(groups);
    }
    std::borrow::Cow::Owned(
        groups
            .iter()
            .map(|group| {
                let mut expanded = Vec::new();
                // 普通与下划线备份分别去重，允许两种难度同时出战。
                let mut emitted = [false; 4];
                for raw in group {
                    let identity = raw.trim_end().split('+').next().unwrap_or("");
                    let squad = squad_identity(identity);
                    if let Some((squad, suffix, index)) = squad {
                        if emitted[index] {
                            continue;
                        }
                        emitted[index] = true;
                        for i in 1..=4 {
                            let member = format!("{squad}{i}{suffix}@!");
                            let original = group.iter().find(|line| line.trim_end().split('+').next() == Some(member.as_str()));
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
pub fn is_seed_line(raw: &str) -> bool {
    let raw = trim_js_line_end(raw);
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
    let raw = canonical_player_input(raw);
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

/// 名字 trim 使用的空白字符集（与行尾 trim 的差别在 NEL 处理）。
fn is_js_trim_name_char(ch: char) -> bool {
    matches!(ch as u32, 9..=13 | 32 | 133 | 160 | 5760 | 8192..=8202 | 8232..=8233 | 8239 | 8287 | 12288 | 65279)
}

/// 按 JS 行尾空白语义 trim 行尾。
pub fn trim_js_line_end(value: &str) -> &str { value.trim_end_matches(is_js_regex_space) }

/// 按 JS 名字 trim 语义 trim 两端，并处理 NEL 边界字符。
fn trim_js_name_like(value: &str) -> &str {
    let trimmed = value.trim_matches(is_js_regex_space);
    let start = if trimmed.starts_with('\u{0085}') {
        trimmed
            .char_indices()
            .find_map(|(index, ch)| (!is_js_trim_name_char(ch)).then_some(index))
            .unwrap_or(trimmed.len())
    } else {
        0
    };
    let trimmed = &trimmed[start..];
    if trimmed.ends_with('\u{0085}') {
        let end = trimmed
            .char_indices()
            .rev()
            .find_map(|(index, ch)| (!is_js_trim_name_char(ch)).then_some(index + ch.len_utf8()))
            .unwrap_or(0);
        &trimmed[..end]
    } else {
        trimmed
    }
}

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
