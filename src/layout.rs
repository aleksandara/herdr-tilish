use serde_json::Value;
use std::fmt;
use std::str::FromStr;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutKind {
    MainVertical,
    MainHorizontal,
    EvenHorizontal,
    EvenVertical,
    Tiled,
}

impl LayoutKind {
    pub const ORDER: [LayoutKind; 5] = [
        LayoutKind::MainVertical,
        LayoutKind::MainHorizontal,
        LayoutKind::EvenHorizontal,
        LayoutKind::EvenVertical,
        LayoutKind::Tiled,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::MainVertical => "main-vertical",
            Self::MainHorizontal => "main-horizontal",
            Self::EvenHorizontal => "even-horizontal",
            Self::EvenVertical => "even-vertical",
            Self::Tiled => "tiled",
        }
    }

    pub fn next(self) -> Self {
        let idx = Self::ORDER.iter().position(|&k| k == self).unwrap_or(0);
        Self::ORDER[(idx + 1) % Self::ORDER.len()]
    }
}

impl FromStr for LayoutKind {
    type Err = ();

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "main-vertical" => Ok(Self::MainVertical),
            "main-horizontal" => Ok(Self::MainHorizontal),
            "even-horizontal" => Ok(Self::EvenHorizontal),
            "even-vertical" => Ok(Self::EvenVertical),
            "tiled" => Ok(Self::Tiled),
            _ => Err(()),
        }
    }
}

impl fmt::Display for LayoutKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum LayoutNode {
    Pane(String),
    Split {
        direction: &'static str, // "right" or "down"
        ratio: f64,
        first: Box<LayoutNode>,
        second: Box<LayoutNode>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct SplitOp {
    pub anchor: String,
    pub incoming: String,
    pub direction: &'static str,
    pub ratio: f64,
}

/// Extract pane IDs in left-to-right, top-to-bottom order from an exported layout tree.
pub fn extract_pane_ids(node: &Value) -> Vec<String> {
    match node.get("type").and_then(Value::as_str) {
        Some("pane") => node
            .get("pane_id")
            .and_then(Value::as_str)
            .map(|id| vec![id.to_string()])
            .unwrap_or_default(),
        Some("split") => {
            let mut ids = node.get("first").map(extract_pane_ids).unwrap_or_default();
            if let Some(second) = node.get("second") {
                ids.extend(extract_pane_ids(second));
            }
            ids
        }
        _ => Vec::new(),
    }
}

/// Return true if the exported layout tree already matches `desired`.
pub fn layout_matches(node: &Value, desired: &LayoutNode) -> bool {
    match desired {
        LayoutNode::Pane(id) => {
            node.get("type").and_then(Value::as_str) == Some("pane")
                && node.get("pane_id").and_then(Value::as_str) == Some(id.as_str())
        }
        LayoutNode::Split {
            direction,
            ratio,
            first,
            second,
        } => {
            node.get("type").and_then(Value::as_str) == Some("split")
                && node.get("direction").and_then(Value::as_str) == Some(*direction)
                && node
                    .get("ratio")
                    .and_then(Value::as_f64)
                    .is_some_and(|r| (r - *ratio).abs() < 1e-3)
                && node.get("first").is_some_and(|f| layout_matches(f, first))
                && node
                    .get("second")
                    .is_some_and(|s| layout_matches(s, second))
        }
    }
}

fn round_ratio(val: f64) -> f64 {
    (val * 10_000.0).round() / 10_000.0
}

fn build_even_chain(pane_ids: &[String], direction: &'static str) -> LayoutNode {
    if pane_ids.len() == 1 {
        return LayoutNode::Pane(pane_ids[0].clone());
    }
    let ratio = round_ratio(1.0 / pane_ids.len() as f64);
    LayoutNode::Split {
        direction,
        ratio,
        first: Box::new(LayoutNode::Pane(pane_ids[0].clone())),
        second: Box::new(build_even_chain(&pane_ids[1..], direction)),
    }
}

fn combine_even(nodes: Vec<LayoutNode>, direction: &'static str) -> LayoutNode {
    let mut iter = nodes.into_iter();
    let first = iter.next().expect("combine_even requires non-empty nodes");
    let rest: Vec<LayoutNode> = iter.collect();
    if rest.is_empty() {
        return first;
    }
    let ratio = round_ratio(1.0 / (rest.len() + 1) as f64);
    LayoutNode::Split {
        direction,
        ratio,
        first: Box::new(first),
        second: Box::new(combine_even(rest, direction)),
    }
}

fn build_tiled_tree(pane_ids: &[String]) -> LayoutNode {
    let n = pane_ids.len();
    if n == 1 {
        return LayoutNode::Pane(pane_ids[0].clone());
    }
    let cols = (n as f64).sqrt().ceil() as usize;
    let rows = n.div_ceil(cols);
    let mut columns = Vec::with_capacity(cols);
    let mut idx = 0;
    for c in 0..cols {
        let remaining_panes = n - idx;
        let remaining_cols = cols - c;
        let take = remaining_panes.div_ceil(remaining_cols).min(rows).max(1);
        columns.push(build_even_chain(&pane_ids[idx..idx + take], "down"));
        idx += take;
    }
    combine_even(columns, "right")
}

pub fn build_layout_tree(
    kind: LayoutKind,
    pane_ids: &[String],
    main_ratio: f64,
) -> Result<LayoutNode, &'static str> {
    if pane_ids.is_empty() {
        return Err("pane_ids must not be empty");
    }
    if !main_ratio.is_finite() {
        return Err("main_ratio must be finite");
    }
    let main_ratio = main_ratio.clamp(0.15, 0.85);
    if pane_ids.len() == 1 {
        return Ok(LayoutNode::Pane(pane_ids[0].clone()));
    }

    Ok(match kind {
        LayoutKind::MainVertical => LayoutNode::Split {
            direction: "right",
            ratio: main_ratio,
            first: Box::new(LayoutNode::Pane(pane_ids[0].clone())),
            second: Box::new(build_even_chain(&pane_ids[1..], "down")),
        },
        LayoutKind::MainHorizontal => LayoutNode::Split {
            direction: "down",
            ratio: main_ratio,
            first: Box::new(LayoutNode::Pane(pane_ids[0].clone())),
            second: Box::new(build_even_chain(&pane_ids[1..], "right")),
        },
        LayoutKind::EvenHorizontal => build_even_chain(pane_ids, "right"),
        LayoutKind::EvenVertical => build_even_chain(pane_ids, "down"),
        LayoutKind::Tiled => build_tiled_tree(pane_ids),
    })
}

fn first_pane(mut node: &LayoutNode) -> &str {
    while let LayoutNode::Split { first, .. } = node {
        node = first;
    }
    match node {
        LayoutNode::Pane(id) => id,
        LayoutNode::Split { .. } => unreachable!(),
    }
}

/// Convert a BSP tree into an ordered list of split/move operations starting from the root pane.
pub fn plan_splits(node: &LayoutNode) -> Vec<SplitOp> {
    fn walk(cur: &LayoutNode, ops: &mut Vec<SplitOp>) {
        if let LayoutNode::Split {
            direction,
            ratio,
            first,
            second,
        } = cur
        {
            ops.push(SplitOp {
                anchor: first_pane(first).to_string(),
                incoming: first_pane(second).to_string(),
                direction,
                ratio: *ratio,
            });
            walk(first, ops);
            walk(second, ops);
        }
    }
    let mut ops = Vec::new();
    walk(node, &mut ops);
    ops
}
