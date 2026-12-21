//! Deterministic layered flowchart layout. Forward transitions flow downward;
//! feedback transitions leave on the right so cyclic flowcharts still resolve.

use std::collections::{BTreeMap, VecDeque};

use plzdiagram_core::{DiagramSpec, Geometry, Issue, Placement, ResolvedLayout, Scene, Version};

use super::endpoint_id;

pub(crate) const FONT: f64 = 13.0;
pub(crate) const LINE_HEIGHT: f64 = 18.0;
pub(crate) const CHARACTER_WIDTH: f64 = 7.0;
pub(crate) const TEXT_PADDING: f64 = 32.0;
const X_GAP: f64 = 56.0;
const Y_GAP: f64 = 88.0;

pub(crate) fn node_label(node: &plzdiagram_core::Node) -> String {
    node.label
        .clone()
        .filter(|label| !label.trim().is_empty())
        .unwrap_or_else(|| node.id.clone())
}

pub(crate) fn node_size(node: &plzdiagram_core::Node) -> [f64; 2] {
    let label = node_label(node);
    let lines: Vec<&str> = label.lines().collect();
    let characters = lines
        .iter()
        .map(|line| line.chars().count())
        .max()
        .unwrap_or(1) as f64;
    let mut width = (characters * CHARACTER_WIDTH + TEXT_PADDING).max(96.0);
    let mut height = 44.0 + LINE_HEIGHT * lines.len().saturating_sub(1) as f64;
    if node.kind == "decision" {
        width += 36.0;
        height += 20.0;
    }
    if matches!(node.kind.as_str(), "process" | "decision") {
        width = width.max(120.0);
    }
    [(width / 4.0).ceil() * 4.0, height]
}

fn graph(spec: &DiagramSpec) -> (Vec<Vec<usize>>, Vec<Vec<usize>>) {
    let indices: BTreeMap<_, _> = spec
        .nodes
        .iter()
        .enumerate()
        .map(|(index, node)| (node.id.as_str(), index))
        .collect();
    let mut outgoing = vec![Vec::new(); spec.nodes.len()];
    let mut incoming = vec![Vec::new(); spec.nodes.len()];
    for edge in &spec.edges {
        let Some(&from) = indices.get(endpoint_id(&edge.from)) else {
            continue;
        };
        let Some(&to) = indices.get(endpoint_id(&edge.to)) else {
            continue;
        };
        outgoing[from].push(to);
        incoming[to].push(from);
    }
    (outgoing, incoming)
}

/// A deterministic ordering with cycle-breaking edges chosen in spec order.
fn topological_order(incoming: &[Vec<usize>], outgoing: &[Vec<usize>]) -> Vec<usize> {
    let count = incoming.len();
    let mut degree: Vec<usize> = incoming.iter().map(Vec::len).collect();
    let mut ready: VecDeque<usize> = (0..count).filter(|&node| degree[node] == 0).collect();
    let mut emitted = vec![false; count];
    let mut order = Vec::with_capacity(count);
    while order.len() < count {
        let node = loop {
            if let Some(node) = ready.pop_front()
                && !emitted[node]
            {
                break node;
            }
            if ready.is_empty()
                && let Some(node) = (0..count).find(|&node| !emitted[node])
            {
                break node;
            }
        };
        emitted[node] = true;
        order.push(node);
        for &target in &outgoing[node] {
            degree[target] = degree[target].saturating_sub(1);
            if degree[target] == 0 {
                ready.push_back(target);
            }
        }
    }
    order
}

fn ranks(outgoing: &[Vec<usize>], order: &[usize]) -> Vec<usize> {
    let mut position = vec![0; order.len()];
    for (index, &node) in order.iter().enumerate() {
        position[node] = index;
    }
    let mut rank = vec![0; order.len()];
    for &source in order {
        for &target in &outgoing[source] {
            if position[target] > position[source] {
                rank[target] = rank[target].max(rank[source] + 1);
            }
        }
    }
    rank
}

fn positions(groups: &[Vec<usize>], count: usize) -> Vec<usize> {
    let mut position = vec![0; count];
    for group in groups {
        for (index, &node) in group.iter().enumerate() {
            position[node] = index;
        }
    }
    position
}

fn reorder(group: &mut [usize], position: &[usize], neighbors: &[Vec<usize>]) {
    let key = |node: usize| {
        let neighbors = &neighbors[node];
        if neighbors.is_empty() {
            return position[node] as f64;
        }
        neighbors
            .iter()
            .map(|&neighbor| position[neighbor] as f64)
            .sum::<f64>()
            / neighbors.len() as f64
    };
    group.sort_by(|&a, &b| key(a).total_cmp(&key(b)));
}

fn ordered_ranks(
    count: usize,
    ranks: &[usize],
    order: &[usize],
    outgoing: &[Vec<usize>],
    incoming: &[Vec<usize>],
) -> Vec<Vec<usize>> {
    let depth = ranks.iter().copied().max().map_or(0, |rank| rank + 1);
    let mut groups = vec![Vec::new(); depth.max(1)];
    for &node in order {
        groups[ranks[node]].push(node);
    }
    for _ in 0..4 {
        let mut position = positions(&groups, count);
        for group in groups.iter_mut().skip(1) {
            reorder(group, &position, incoming);
            for (index, &node) in group.iter().enumerate() {
                position[node] = index;
            }
        }
        let mut position = positions(&groups, count);
        for group in groups.iter_mut().rev().skip(1) {
            reorder(group, &position, outgoing);
            for (index, &node) in group.iter().enumerate() {
                position[node] = index;
            }
        }
    }
    groups
}

fn place(spec: &DiagramSpec, groups: &[Vec<usize>]) -> BTreeMap<String, Placement<[f64; 2]>> {
    let sizes: Vec<_> = spec.nodes.iter().map(node_size).collect();
    let slot = sizes.iter().map(|size| size[0]).fold(120.0, f64::max) + X_GAP;
    let mut y = 0.0;
    let mut nodes = BTreeMap::new();
    for group in groups {
        let row_height = group
            .iter()
            .map(|&node| sizes[node][1])
            .fold(44.0, f64::max);
        let first = -slot * group.len().saturating_sub(1) as f64 / 2.0;
        for (column, &index) in group.iter().enumerate() {
            let [width, height] = sizes[index];
            let center_x = first + slot * column as f64;
            let center_y = y + row_height / 2.0;
            nodes.insert(
                spec.nodes[index].id.clone(),
                Placement {
                    min: [center_x - width / 2.0, center_y - height / 2.0],
                    max: [center_x + width / 2.0, center_y + height / 2.0],
                    ports: BTreeMap::new(),
                },
            );
        }
        y += row_height + Y_GAP;
    }
    nodes
}

fn center(placement: &Placement<[f64; 2]>) -> [f64; 2] {
    [
        (placement.min[0] + placement.max[0]) / 2.0,
        (placement.min[1] + placement.max[1]) / 2.0,
    ]
}

fn route(
    source: &Placement<[f64; 2]>,
    target: &Placement<[f64; 2]>,
    source_rank: usize,
    target_rank: usize,
    edge_index: usize,
    right_edge: f64,
    side_lane: usize,
) -> Vec<[f64; 2]> {
    let [sx, sy] = center(source);
    let [tx, ty] = center(target);
    if source_rank < target_rank {
        let start = [sx, source.max[1]];
        let end = [tx, target.min[1]];
        if target_rank > source_rank + 1 {
            let start = [source.max[0], sy];
            let end = [target.max[0], ty];
            let lane = right_edge + 36.0 + 16.0 * side_lane as f64;
            return vec![start, [lane, sy], [lane, ty], end];
        }
        if sx == tx {
            return vec![start, end];
        }
        let middle = (start[1] + end[1]) / 2.0;
        return vec![start, [sx, middle], [tx, middle], end];
    }
    if source_rank > target_rank {
        let start = [source.max[0], sy];
        let end = [target.max[0], ty];
        let lane = right_edge + 36.0 + 16.0 * side_lane as f64;
        return vec![start, [lane, sy], [lane, ty], end];
    }

    if source.min == target.min && source.max == target.max {
        let x = source.max[0] + 32.0;
        let y = source.min[1] - 24.0;
        return vec![
            [source.max[0], sy],
            [x, sy],
            [x, y],
            [sx, y],
            [sx, source.min[1]],
        ];
    }
    let forward = sx <= tx;
    let start = if forward {
        [source.max[0], sy]
    } else {
        [source.min[0], sy]
    };
    let end = if forward {
        [target.min[0], ty]
    } else {
        [target.max[0], ty]
    };
    let channel = source.max[1].max(target.max[1]) + 14.0 + 12.0 * (edge_index % 3) as f64;
    vec![start, [start[0], channel], [end[0], channel], end]
}

/// Lay out every valid flowchart, including disconnected parts and feedback loops.
pub fn layout(spec: &DiagramSpec) -> Result<ResolvedLayout, Vec<Issue>> {
    let issues = crate::validate(spec);
    if !issues.is_empty() {
        return Err(issues);
    }
    let (outgoing, incoming) = graph(spec);
    let order = topological_order(&incoming, &outgoing);
    let ranks = ranks(&outgoing, &order);
    let groups = ordered_ranks(spec.nodes.len(), &ranks, &order, &outgoing, &incoming);
    let nodes = place(spec, &groups);
    let right_edge = nodes
        .values()
        .map(|placement| placement.max[0])
        .fold(0.0, f64::max);
    let indices: BTreeMap<_, _> = spec
        .nodes
        .iter()
        .enumerate()
        .map(|(index, node)| (node.id.as_str(), index))
        .collect();
    let mut side_lanes = 0;
    let routes = spec
        .edges
        .iter()
        .enumerate()
        .map(|(index, edge)| {
            let from = indices[endpoint_id(&edge.from)];
            let to = indices[endpoint_id(&edge.to)];
            let side_lane = if ranks[from] > ranks[to] || ranks[to] > ranks[from] + 1 {
                let lane = side_lanes;
                side_lanes += 1;
                lane
            } else {
                0
            };
            route(
                &nodes[spec.nodes[from].id.as_str()],
                &nodes[spec.nodes[to].id.as_str()],
                ranks[from],
                ranks[to],
                index,
                right_edge,
                side_lane,
            )
        })
        .collect();
    Ok(ResolvedLayout {
        version: Version::Draft1,
        spec: spec.clone(),
        geometry: Geometry::Plane(Scene { nodes, routes }),
    })
}
