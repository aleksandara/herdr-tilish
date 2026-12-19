use herdr_tilish::config::{parse_simple_toml, should_skip_pane, Config};
use herdr_tilish::layout::{
    build_layout_tree, extract_pane_ids, layout_matches, plan_splits, LayoutKind, LayoutNode,
    SplitOp,
};
use serde_json::json;

#[test]
fn main_vertical_three_panes() {
    let panes = vec!["p1".into(), "p2".into(), "p3".into()];
    let tree = build_layout_tree(LayoutKind::MainVertical, &panes, 0.6).unwrap();
    assert_eq!(
        plan_splits(&tree),
        vec![
            SplitOp {
                anchor: "p1".into(),
                incoming: "p2".into(),
                direction: "right",
                ratio: 0.6
            },
            SplitOp {
                anchor: "p2".into(),
                incoming: "p3".into(),
                direction: "down",
                ratio: 0.5
            },
        ]
    );
}

#[test]
fn main_horizontal_three_panes() {
    let panes = vec!["p1".into(), "p2".into(), "p3".into()];
    let tree = build_layout_tree(LayoutKind::MainHorizontal, &panes, 0.55).unwrap();
    assert_eq!(
        plan_splits(&tree),
        vec![
            SplitOp {
                anchor: "p1".into(),
                incoming: "p2".into(),
                direction: "down",
                ratio: 0.55
            },
            SplitOp {
                anchor: "p2".into(),
                incoming: "p3".into(),
                direction: "right",
                ratio: 0.5
            },
        ]
    );
}

#[test]
fn even_horizontal_three_panes() {
    let panes = vec!["p1".into(), "p2".into(), "p3".into()];
    let tree = build_layout_tree(LayoutKind::EvenHorizontal, &panes, 0.5).unwrap();
    assert_eq!(
        plan_splits(&tree),
        vec![
            SplitOp {
                anchor: "p1".into(),
                incoming: "p2".into(),
                direction: "right",
                ratio: 0.3333
            },
            SplitOp {
                anchor: "p2".into(),
                incoming: "p3".into(),
                direction: "right",
                ratio: 0.5
            },
        ]
    );
}

#[test]
fn even_vertical_three_panes() {
    let panes = vec!["p1".into(), "p2".into(), "p3".into()];
    let tree = build_layout_tree(LayoutKind::EvenVertical, &panes, 0.5).unwrap();
    assert_eq!(
        plan_splits(&tree),
        vec![
            SplitOp {
                anchor: "p1".into(),
                incoming: "p2".into(),
                direction: "down",
                ratio: 0.3333
            },
            SplitOp {
                anchor: "p2".into(),
                incoming: "p3".into(),
                direction: "down",
                ratio: 0.5
            },
        ]
    );
}

#[test]
fn tiled_four_panes_grid() {
    let panes = vec!["p1".into(), "p2".into(), "p3".into(), "p4".into()];
    let tree = build_layout_tree(LayoutKind::Tiled, &panes, 0.5).unwrap();
    assert_eq!(
        plan_splits(&tree),
        vec![
            SplitOp {
                anchor: "p1".into(),
                incoming: "p3".into(),
                direction: "right",
                ratio: 0.5
            },
            SplitOp {
                anchor: "p1".into(),
                incoming: "p2".into(),
                direction: "down",
                ratio: 0.5
            },
            SplitOp {
                anchor: "p3".into(),
                incoming: "p4".into(),
                direction: "down",
                ratio: 0.5
            },
        ]
    );
}

#[test]
fn parse_config_toml() {
    let cfg = parse_simple_toml(
        r#"
        # comment
        default_layout = "tiled"
        main_ratio = 0.65
        auto_tile = false
        skip_commands = ["lazygit sidebar", "htop"]
        "#,
    );
    assert_eq!(cfg.default_layout, LayoutKind::Tiled);
    assert_eq!(cfg.main_ratio, 0.65);
    assert!(!cfg.auto_tile);
    assert_eq!(cfg.skip_commands, vec!["lazygit sidebar", "htop"]);
}

#[test]
fn skip_pane_matches_foreground_process() {
    let pinfo = json!({
        "foreground_processes": [
            { "name": "lazygit", "argv": ["lazygit", "sidebar"] }
        ]
    });
    assert!(should_skip_pane(&pinfo, &["lazygit sidebar".into()]));
    assert!(should_skip_pane(&pinfo, &["LAZYGIT".into()]));
    assert!(!should_skip_pane(&pinfo, &["nvim".into()]));
    assert!(!should_skip_pane(&pinfo, &[]));
}

#[test]
fn layout_kind_roundtrip_and_cycle() {
    let all = LayoutKind::ORDER;
    for (idx, &kind) in all.iter().enumerate() {
        let s = kind.to_string();
        assert_eq!(s.parse::<LayoutKind>(), Ok(kind));
        assert_eq!(kind.next(), all[(idx + 1) % all.len()]);
    }
    assert!("unknown-layout".parse::<LayoutKind>().is_err());
}

#[test]
fn build_layout_tree_edge_cases() {
    assert!(build_layout_tree(LayoutKind::MainVertical, &[], 0.5).is_err());

    let single = vec!["p1".to_string()];
    let node = build_layout_tree(LayoutKind::Tiled, &single, 0.5).unwrap();
    assert_eq!(node, LayoutNode::Pane("p1".to_string()));
    assert!(plan_splits(&node).is_empty());
}

#[test]
fn tiled_three_and_five_panes_cover_all_panes() {
    for count in [2, 3, 5, 6] {
        let panes: Vec<String> = (1..=count).map(|i| format!("p{i}")).collect();
        let tree = build_layout_tree(LayoutKind::Tiled, &panes, 0.5).unwrap();
        let ops = plan_splits(&tree);
        assert_eq!(ops.len(), count - 1);
    }
}

#[test]
fn extract_pane_ids_preserves_tree_order() {
    let exported = json!({
        "type": "split",
        "first": { "type": "pane", "pane_id": "p1" },
        "second": {
            "type": "split",
            "first": { "type": "pane", "pane_id": "p2" },
            "second": { "type": "pane", "pane_id": "p3" }
        }
    });
    assert_eq!(extract_pane_ids(&exported), vec!["p1", "p2", "p3"]);
    assert!(extract_pane_ids(&json!({})).is_empty());
}

#[test]
fn parse_config_toml_handles_clamping_quotes_and_comments() {
    let cfg = parse_simple_toml(
        r#"
        default_layout = 'even-vertical' # inline comment
        main_ratio = 0.99
        auto_tile = invalid_bool
        skip_commands = ['htop', "vim # note"]
        "#,
    );
    assert_eq!(cfg.default_layout, LayoutKind::EvenVertical);
    assert_eq!(cfg.main_ratio, 0.85);
    assert!(cfg.auto_tile);
    assert_eq!(cfg.skip_commands, vec!["htop", "vim # note"]);

    let low = parse_simple_toml("main_ratio = 0.01\ndefault_layout = \"bogus\"");
    assert_eq!(low.main_ratio, 0.15);
    assert_eq!(low.default_layout, Config::default().default_layout);
}

#[test]
fn layout_matches_detects_matching_and_mismatched_trees() {
    let panes = vec!["p1".to_string(), "p2".to_string(), "p3".to_string()];
    let desired = build_layout_tree(LayoutKind::MainVertical, &panes, 0.5).unwrap();

    let matching = json!({
        "type": "split",
        "direction": "right",
        "ratio": 0.5,
        "first": { "type": "pane", "pane_id": "p1" },
        "second": {
            "type": "split",
            "direction": "down",
            "ratio": 0.5,
            "first": { "type": "pane", "pane_id": "p2" },
            "second": { "type": "pane", "pane_id": "p3" }
        }
    });
    assert!(layout_matches(&matching, &desired));

    let wrong_direction = json!({
        "type": "split",
        "direction": "right",
        "ratio": 0.5,
        "first": { "type": "pane", "pane_id": "p1" },
        "second": {
            "type": "split",
            "direction": "right",
            "ratio": 0.5,
            "first": { "type": "pane", "pane_id": "p2" },
            "second": { "type": "pane", "pane_id": "p3" }
        }
    });
    assert!(!layout_matches(&wrong_direction, &desired));
}
