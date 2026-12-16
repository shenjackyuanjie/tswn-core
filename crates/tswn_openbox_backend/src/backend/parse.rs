//! 桌面端与 CLI 共用名单、分组和重名检查，避免显示标签与实际参与对局的身份不一致。

use serde::Deserialize;
#[cfg(test)]
pub use tswn_core::cli_api::groups_have_same_players;
pub use tswn_core::cli_api::{
    first_duplicate_name_in_matchup, normalized_group_players, parse_group_lines as parse_target_groups, parse_line_list,
    parse_player_groups_with_labels, parse_plus_separated_groups as parse_namer_pf_groups,
};

#[derive(Debug, Deserialize)]
/// 带权靶子 TOML 的顶层结构。
struct FactoredTargetFile {
    targets: Vec<FactoredTarget>,
}

#[derive(Debug, Deserialize)]
/// 单个带权靶子：权重与成员列表。
struct FactoredTarget {
    factor: f64,
    players: Vec<String>,
}

/// 解析带权靶子 TOML，返回分组与权重；targets 为空时返回中文错误。
pub fn parse_factored_target_groups(content: &str) -> Result<(Vec<String>, Vec<f64>), String> {
    let parsed: FactoredTargetFile = toml::from_str(content).map_err(|err| format!("解析带权靶子 TOML 失败: {err}"))?;
    if parsed.targets.is_empty() {
        return Err("带权靶子 TOML 中的 targets 不能为空。".to_string());
    }

    let mut groups = Vec::with_capacity(parsed.targets.len());
    let mut factors = Vec::with_capacity(parsed.targets.len());
    for (index, target) in parsed.targets.into_iter().enumerate() {
        if !target.factor.is_finite() || target.factor <= 0.0 {
            return Err(format!("带权靶子 targets[{}].factor 必须是有限正数。", index));
        }
        let players = tswn_core::namerena::normalize_player_group(&target.players);
        if players.is_empty() || players.len() != target.players.len() {
            return Err(format!("带权靶子 targets[{}].players 不能为空或包含空名字。", index));
        }
        groups.push(players.join("\n"));
        factors.push(target.factor);
    }
    Ok((groups, factors))
}

#[cfg(test)]
mod tests {
    use super::{
        groups_have_same_players, parse_factored_target_groups, parse_namer_pf_groups, parse_player_groups_with_labels,
        parse_target_groups,
    };

    #[test]
    fn invisible_desktop_lists_use_actual_members_and_labels() {
        let raw = "\u{2028}@al\u{200b}ice+\u{2060}+  @bob@red\r\nse\u{200b}ed:7@!\n\u{2800}\ncarol";
        let (groups, labels) = parse_player_groups_with_labels(raw, false);
        assert_eq!(groups, ["alice\nbob@red", "carol"]);
        assert_eq!(labels, ["alice+bob@red", "carol"]);
        assert_eq!(parse_target_groups(raw, false), groups);
        assert_eq!(parse_namer_pf_groups(raw), [vec!["alice", "bob@red"], vec!["carol"]]);
        assert_eq!(super::parse_line_list("\u{200b}\r\u{2028}@a\r\nb"), ["a", "b"]);
        assert!(parse_factored_target_groups("[[targets]]\nfactor = 1\nplayers = [\"\u{200b}\"]").is_err());
        assert!(groups_have_same_players("red\n  @a\nseed:7@!", "a@red"));
        assert_eq!(
            super::first_duplicate_name_in_matchup(&["red\n  @a", "a@red"]),
            Some("a@red".into())
        );
    }

    #[test]
    fn namer_pf_keeps_overlay_suffix() {
        let raw = "mario+ol:{\"attrs\":[58,87,82,78,89,93,99,343],\"skills\":{\"skldefend\":13,\"sklheal\":\"40+30\"},\"name_factor_enabled\":true}+fire";
        let groups = parse_namer_pf_groups(raw);
        assert_eq!(groups, vec![vec![raw[..raw.len() - 5].to_string(), "fire".to_string()]]);
    }

    #[test]
    fn double_plus_player_list_preserves_overlay_plus() {
        let (groups, labels) = parse_player_groups_with_labels("mario++ol:{\"skills\":\"40+30\"}", true);
        assert_eq!(labels, vec!["mario++ol:{\"skills\":\"40+30\"}".to_string()]);
        assert_eq!(groups, vec!["mario\nol:{\"skills\":\"40+30\"}".to_string()]);
    }

    #[test]
    fn double_plus_target_list_preserves_overlay_plus() {
        let groups = parse_target_groups("mario++ol:{\"skills\":\"40+30\"}", true);
        assert_eq!(groups, vec!["mario\nol:{\"skills\":\"40+30\"}".to_string()]);
    }

    #[test]
    fn normal_target_list_still_splits_single_plus() {
        let groups = parse_target_groups("mario+luigi", false);
        assert_eq!(groups, vec!["mario\nluigi".to_string()]);
    }

    #[test]
    fn labeled_groups_support_independent_single_and_double_plus_separators() {
        let (players, player_labels) = parse_player_groups_with_labels("mario+luigi", false);
        let (teammates, teammate_labels) = parse_player_groups_with_labels("peach++daisy", true);
        assert_eq!(players, vec!["mario\nluigi"]);
        assert_eq!(player_labels, vec!["mario+luigi"]);
        assert_eq!(teammates, vec!["peach\ndaisy"]);
        assert_eq!(teammate_labels, vec!["peach++daisy"]);
    }

    #[test]
    fn parses_factored_target_toml() {
        let raw = r#"
            [[targets]]
            factor = 1.5
            players = ["mario", "luigi"]

            [[targets]]
            factor = 0.25
            players = ["peach", "fire"]
        "#;
        let (groups, factors) = parse_factored_target_groups(raw).expect("valid factored targets");
        assert_eq!(groups, vec!["mario\nluigi", "peach\nfire"]);
        assert_eq!(factors, vec![1.5, 0.25]);
    }

    #[test]
    fn rejects_non_positive_target_factor() {
        let raw = "[[targets]]\nfactor = 0\nplayers = [\"mario\", \"luigi\"]";
        assert!(parse_factored_target_groups(raw).is_err());
    }

    #[test]
    fn same_players_ignores_team_order() {
        assert!(groups_have_same_players("mario\nluigi", "luigi\nmario"));
        assert!(!groups_have_same_players("mario\nluigi", "mario\npeach"));
    }
}
