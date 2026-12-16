//! 对局文本的唯一清洗边界。保留能参与排版的字符，不做 NFC/NFKC 或全局空白折叠：
//! 名字、阵营和 seed 的 UTF-8 字节都会参与随机流。

use std::borrow::Cow;

use unicode_properties::{GeneralCategory, UnicodeEmoji, UnicodeGeneralCategory};

use super::{is_js_regex_space, trim_js_line_end};

/// 只保留有实际基字的变体选择符，不能用连续的选择符携带任意隐藏数据。
fn valid_selector(base: char, selector: char, next: Option<char>) -> bool {
    if base.is_ascii() {
        // 数字、# 和 * 也有 Emoji 属性，但只有键帽序列才需要 VS16，不能让 5<VS16>2 变成另一条 seed。
        return matches!(base, '0'..='9' | '#' | '*') && selector == '\u{fe0f}' && next == Some('\u{20e3}');
    }
    let han = matches!(base as u32, 0x3400..=0x4dbf | 0x4e00..=0x9fff | 0xf900..=0xfaff | 0x20000..=0x3347f);
    match selector as u32 {
        0x180b..=0x180d | 0x180f => matches!(base as u32, 0x1820..=0x18aa),
        0xfe0e | 0xfe0f => base.is_emoji_char(),
        0xfe00..=0xfe0d => han || base.general_category() == GeneralCategory::MathSymbol,
        0xe0100..=0xe01ef => han,
        _ => false,
    }
}

/// ZWJ/ZWNJ 在连写文字和 emoji 中有排版意义，不能作为普通名字、分隔符或 seed 的隐形前后缀。
fn valid_joiner(left: char, joiner: char, right: char) -> bool {
    if joiner == '\u{200d}' && !right.is_ascii() && right.is_emoji_char() {
        return !left.is_ascii() && (left.is_emoji_char() || matches!(left, '\u{fe0e}' | '\u{fe0f}'));
    }
    let joining_script = |ch: char| matches!(ch as u32, 0x600..=0xdff | 0xf00..=0x109f | 0x1780..=0x18af | 0x11000..=0x11fff);
    joining_script(left) && joining_script(right) && right.is_alphabetic() && kind(right) == Kind::Base
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Drop,
    Base,
    Joiner,
    Selector,
    Mark,
}

/// 除格式控制符外还要覆盖不属于 Cf 的默认可忽略码点、空白填充符和 Unicode 非字符。
/// 依赖相邻字符的排版符单独标记，等确定要删除的字符被跳过后再判断。
fn kind(ch: char) -> Kind {
    if ch.is_ascii() {
        return if ch == '\t' || !ch.is_ascii_control() {
            Kind::Base
        } else {
            Kind::Drop
        };
    }
    match ch as u32 {
        0x200c..=0x200d => return Kind::Joiner,
        0x180b..=0x180d | 0x180f | 0xfe00..=0xfe0f | 0xe0100..=0xe01ef => return Kind::Selector,
        0x034f
        | 0x115f..=0x1160
        | 0x17b4..=0x17b5
        | 0x2065
        | 0x2800
        | 0x3164
        | 0xffa0
        | 0xfff0..=0xfff8
        | 0xfdd0..=0xfdef
        | 0xe0000..=0xe0fff => return Kind::Drop,
        cp if cp & 0xffff >= 0xfffe => return Kind::Drop,
        _ => {}
    }
    match ch.general_category() {
        GeneralCategory::Control
        | GeneralCategory::Format
        | GeneralCategory::LineSeparator
        | GeneralCategory::ParagraphSeparator => Kind::Drop,
        GeneralCategory::NonspacingMark | GeneralCategory::EnclosingMark => Kind::Mark,
        _ => Kind::Base,
    }
}

/// 单行不含物理换行。只有完整的 `@\x02` / `@\x03` 阵营是评分协议，其他位置的控制符一律删除。
fn filter_body(raw: &str) -> Cow<'_, str> {
    if raw.bytes().all(|byte| (b' '..=b'~').contains(&byte)) {
        return Cow::Borrowed(raw);
    }
    let profile_index = raw
        .contains(['\x02', '\x03'])
        .then(|| {
            let identity = trim_js_line_end(raw.split_once('+').map_or(raw, |(id, _)| id));
            let (name, team) = identity.split_once('@')?;
            matches!(team, "\x02" | "\x03").then_some(name.len() + 1)
        })
        .flatten();
    let mut output = None::<String>;
    let mut left = None;
    // 先跳过控制符，再向右看一个候选字符。即使连写符后插入大量零宽空格，也只扫描一次。
    let mut chars = raw
        .char_indices()
        .filter_map(|(index, ch)| {
            let class = if profile_index == Some(index) { Kind::Base } else { kind(ch) };
            (class != Kind::Drop).then_some((index, ch, class))
        })
        .peekable();
    let mut end = 0;
    while let Some((index, ch, class)) = chars.next() {
        let mut right = || chars.peek().map(|&(_, next, _)| next);
        let keep = match class {
            Kind::Base => true,
            Kind::Joiner => left.zip(right()).is_some_and(|(l, r)| valid_joiner(l, ch, r)),
            Kind::Selector => left.is_some_and(|base| valid_selector(base, ch, right())),
            Kind::Mark => left.is_some_and(|base| !is_js_regex_space(base) && !matches!(base, '@' | '+' | ':')),
            Kind::Drop => false,
        };
        if !keep {
            continue;
        }
        // 首次出现中间缺口才需要复制；只有尾部被删除时仍可直接借用原文。
        if index != end || output.is_some() {
            output.get_or_insert_with(|| raw[..end].to_owned()).push(ch);
        }
        left = Some(ch);
        end = index + ch.len_utf8();
    }
    match output {
        Some(mut text) => {
            text.truncate(trim_js_line_end(&text).len());
            Cow::Owned(text)
        }
        None => Cow::Borrowed(trim_js_line_end(&raw[..end])),
    }
}

/// JS `^\s+[:@]*\s*` 先于分队和 `@` 解析。行首危险空白也要吞掉紧随的标记，
/// 否则 `U+2028:` 会变成名为 `:` 的玩家；但它们本身不能把上一名玩家变成阵营标题。
fn parse_line(raw: &str) -> (bool, Cow<'_, str>) {
    let mut prefix = false;
    let mut indented = false;
    let skip = |ch| kind(ch) != Kind::Base;
    let mut body = raw.trim_start_matches(|ch| {
        if is_js_regex_space(ch) {
            prefix = true;
            indented |= !skip(ch);
            true
        } else {
            skip(ch)
        }
    });
    if prefix {
        body = body.trim_start_matches(|ch| matches!(ch, ':' | '@') || (!is_js_regex_space(ch) && skip(ch)));
        body = body.trim_start_matches(|ch| is_js_regex_space(ch) || skip(ch));
    }
    let mut line = filter_body(trim_js_line_end(body));
    // parse_names 拆掉 + 后会再裁一次左侧。ID、阵营识别和小队展开必须使用同一份身份串。
    if let Some((identity, _)) = line.split_once('+') {
        let end = identity.len();
        let start = trim_js_line_end(identity).len();
        if start != end {
            line.to_mut().replace_range(start..end, "");
        }
    }
    (indented, line)
}

/// 规范化一个独立的玩家或 seed 行，无需改写时借用原文。已分组输入不再推断跨行缩进。
pub fn normalize_player_line(raw: &str) -> Cow<'_, str> { parse_line(raw).1 }

/// 玩家字段被清空后，不能让孤立的阵营或后缀变成一个无名实体。
pub fn missing_name(raw: &str) -> bool { raw.is_empty() || raw.starts_with(['@', '+']) }

/// 分行并展开 JS 缩进阵营。空行重置继承；显式 @ 只覆盖当前行，并不清空继承的阵营。
pub fn normalized_namerena_lines(raw: &str) -> Vec<String> {
    let normalized = if raw.contains('\r') {
        Cow::Owned(raw.replace("\r\n", "\n").replace('\r', "\n"))
    } else {
        Cow::Borrowed(raw)
    };
    let mut lines = normalized.split('\n').map(parse_line).peekable();
    let mut clan = None::<String>;
    let mut result = Vec::new();
    while let Some((indented, line)) = lines.next() {
        if missing_name(&line) {
            clan = None;
            result.push(String::new());
            continue;
        }
        let identity = line.split_once('+').map_or(line.as_ref(), |(id, _)| id);
        if !identity.contains('@') {
            if indented {
                if let Some(clan) = &clan {
                    let mut member = format!("{identity}@{clan}");
                    member.push_str(&line[identity.len()..]);
                    result.push(member);
                    continue;
                }
            } else if !identity.contains(':') && lines.peek().is_some_and(|(indent, next)| *indent && !missing_name(next)) {
                // 超长标题只需保留到第一个超限字符，避免对每个缩进成员复制整段非法输入。
                let limit = identity.ceil_char_boundary(super::TEAM_MAX_LEN + 1);
                clan = Some(identity[..limit].to_owned());
                continue;
            } else {
                clan = None;
            }
        }
        result.push(line.into_owned());
    }
    while result.last().is_some_and(String::is_empty) {
        result.pop();
    }
    result
}
