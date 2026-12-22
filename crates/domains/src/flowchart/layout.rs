//! Deterministic layered flowchart layout. Forward transitions flow downward;
//! feedback transitions leave on the right so cyclic flowcharts still resolve.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use plzdiagram_core::{DiagramSpec, Geometry, Issue, Placement, ResolvedLayout, Scene, Version};

use super::endpoint_id;

pub(crate) const FONT: f64 = 13.0;
pub(crate) const EDGE_FONT: f64 = 11.0;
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

/// A deterministic ordering with cycle-breaking edges chosen in spec order.
fn topological_order(incoming: &[Vec<usize>], outgoing: &[Vec<usize>]) -> Vec<usize> {
    let count = incoming.len();
    let mut degree: Vec<usize> = incoming.iter().map(Vec::len).collect();
    let mut ready: VecDeque<usize> = (0..count).filter(|&node| degree[node] == 0).collect();
    let mut emitted = vec![false; count];
    let mut restart = 0..count;
    let mut order = Vec::with_capacity(count);
    while order.len() < count {
        let node = loop {
            if let Some(node) = ready.pop_front()
                && !emitted[node]
            {
                break node;
            }
            if ready.is_empty()
                && let Some(node) = restart.find(|&node| !emitted[node])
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

type Point = [f64; 2];
const TRACK: f64 = 28.0;

fn port(node: &Placement<Point>, decision: bool, dx: f64, bottom: bool) -> Point {
    let [x, y] = node.min;
    let w = node.max[0] - x;
    let inset = if decision {
        dx.abs() * (node.max[1] - y) / w
    } else {
        0.0
    };
    [
        x + w / 2.0 + dx,
        if bottom {
            node.max[1] - inset
        } else {
            y + inset
        },
    ]
}

#[derive(Clone, Copy, Default)]
enum Lane {
    #[default]
    Forward,
    Side(f64),
    Detour(f64),
}

#[derive(Default)]
struct Link {
    ends: [usize; 2],
    label_width: f64,
    lane: Lane,
    offsets: [f64; 2],
    turns: [f64; 2],
}

fn anchors(
    spec: &DiagramSpec,
    groups: &[Vec<usize>],
    ranks: &[usize],
    columns: &[usize],
    links: &mut [Link],
) -> Vec<Point> {
    let mut used_right = vec![false; ranks.len()];
    let mut attachments = vec![[Vec::new(), Vec::new()]; ranks.len()];
    let mut lane_x = 12.0;
    for (i, link) in links.iter_mut().enumerate() {
        let [from, to] = link.ends;
        if ranks[to] != ranks[from] + 1 {
            let width = (link.label_width + 16.0).max(48.0);
            let x = lane_x + width / 2.0;
            lane_x += width;
            if from != to
                && link
                    .ends
                    .iter()
                    .all(|&n| columns[n] + 1 == groups[ranks[n]].len() && !used_right[n])
            {
                link.lane = Lane::Side(x);
                used_right[from] = true;
                used_right[to] = true;
                continue;
            }
            link.lane = Lane::Detour(x);
        }
        attachments[from][0].push(i);
        attachments[to][1].push(i);
    }

    // Order anchors by the opposite column, with outside lanes on the right.
    let mut sizes: Vec<_> = spec.nodes.iter().map(node_size).collect();
    for (node, sides) in attachments.iter_mut().enumerate() {
        for (side, edges) in sides.iter_mut().enumerate() {
            if edges.is_empty() || edges.len() == 1 && spec.nodes[node].kind != "end" {
                continue;
            }
            edges.sort_by_key(|&i| match links[i].lane {
                Lane::Forward => columns[links[i].ends[1 - side]],
                _ => usize::MAX,
            });
            let step = edges
                .iter()
                .filter(|&&i| matches!(links[i].lane, Lane::Forward))
                .map(|&i| links[i].label_width + 12.0)
                .fold(24.0, f64::max);
            let span = step * (edges.len() - 1) as f64;
            let [width, height] = sizes[node];
            let padding = match spec.nodes[node].kind.as_str() {
                "start" | "end" => height + 20.0,
                "decision" => span + 20.0,
                _ => 40.0,
            };
            sizes[node][0] = width.max(span + padding);
            for (index, &i) in edges.iter().enumerate() {
                links[i].offsets[side] = index as f64 * step - span / 2.0;
            }
        }
    }
    sizes
}

fn reserve_tracks(links: &mut [Link], ranks: &[usize], x: &[f64], rows: usize) -> Vec<f64> {
    // Stems from opposite rows can coincide even when their elbows are distinct.
    let mut departures = BTreeSet::new();
    for link in links.iter() {
        let [from, to] = link.ends;
        let start = x[from] + link.offsets[0];
        if matches!(link.lane, Lane::Detour(_))
            || matches!(link.lane, Lane::Forward) && start != x[to] + link.offsets[1]
        {
            departures.insert((ranks[from] + 1, start.to_bits()));
        }
    }

    // Track zero is below straight-edge labels. Each gap belongs to the row below it.
    let mut gaps = vec![0.0; rows + 1];
    let mut occupied = vec![None; rows + 1];
    let mut reserve = |gap: usize, left: f64, right: f64| {
        if let Some((lo, hi)) = occupied[gap]
            && (right < lo || left > hi)
        {
            occupied[gap] = Some((left.min(lo), right.max(hi)));
            return gaps[gap] - TRACK;
        }
        occupied[gap] = Some((left, right));
        let offset = gaps[gap];
        gaps[gap] += TRACK;
        offset
    };
    for link in links {
        let [from, to] = link.ends;
        if departures.contains(&(ranks[to], (x[to] + link.offsets[1]).to_bits())) {
            link.offsets[1] += 10.0;
        }
        let a = x[from] + link.offsets[0];
        let b = x[to] + link.offsets[1];
        match link.lane {
            Lane::Detour(_) => {
                link.turns = [
                    reserve(ranks[from] + 1, a, f64::INFINITY),
                    reserve(ranks[to], b, f64::INFINITY),
                ]
            }
            Lane::Forward if a != b => {
                let half = ((a - b).abs() + 40.0).max(link.label_width + 12.0) / 2.0;
                let center = (a + b) / 2.0;
                link.turns[0] = reserve(ranks[to], center - half, center + half);
            }
            _ => (),
        }
    }
    gaps
}

fn place(
    spec: &DiagramSpec,
    groups: &[Vec<usize>],
    ranks: &[usize],
    links: &mut [Link],
) -> Scene<Point> {
    let columns = positions(groups, ranks.len());
    let sizes = anchors(spec, groups, ranks, &columns, links);
    let mut spans: Vec<_> = sizes.iter().map(|size| size[0]).collect();
    for link in links
        .iter()
        .filter(|link| matches!(link.lane, Lane::Forward))
    {
        for (node, offset) in link.ends.into_iter().zip(link.offsets) {
            spans[node] = spans[node].max(2.0 * offset.abs() + link.label_width);
        }
    }
    let slot = spans.iter().copied().fold(120.0, f64::max) + X_GAP;
    let x: Vec<_> = columns
        .iter()
        .enumerate()
        .map(|(n, &col)| (col as f64 - (groups[ranks[n]].len() - 1) as f64 / 2.0) * slot)
        .collect();
    let right = x
        .iter()
        .zip(spans)
        .map(|(x, span)| x + span / 2.0)
        .fold(0.0, f64::max);
    let gaps = reserve_tracks(links, ranks, &x, groups.len());
    let mut nodes = BTreeMap::new();
    let mut y = 0.0;
    let mut first_track = Vec::new();
    for (rank, group) in groups.iter().enumerate() {
        let extra = (gaps[rank] - TRACK).max(0.0);
        if rank != 0 {
            y += Y_GAP + extra;
        }
        first_track.push(y - 32.0 - extra);
        let height = group.iter().map(|&n| sizes[n][1]).fold(44.0, f64::max);
        for &n in group {
            let [w, h] = sizes[n];
            let top = y + (height - h) / 2.0;
            nodes.insert(
                spec.nodes[n].id.clone(),
                Placement {
                    min: [x[n] - w / 2.0, top],
                    max: [x[n] + w / 2.0, top + h],
                    ports: BTreeMap::new(),
                },
            );
        }
        y += height;
    }
    first_track.push(y + 32.0);
    let routes = links
        .iter()
        .map(|link| {
            let [from, to] = link.ends;
            let source = &nodes[&spec.nodes[from].id];
            let target = &nodes[&spec.nodes[to].id];
            if let Lane::Side(lane) = link.lane {
                let side = |p: &Placement<Point>| [p.max[0], (p.min[1] + p.max[1]) / 2.0];
                let (a, b) = (side(source), side(target));
                return vec![a, [right + lane, a[1]], [right + lane, b[1]], b];
            }
            let start = port(
                source,
                spec.nodes[from].kind == "decision",
                link.offsets[0],
                true,
            );
            let end = port(
                target,
                spec.nodes[to].kind == "decision",
                link.offsets[1],
                false,
            );
            let y1 = first_track[ranks[from] + 1] + link.turns[0];
            if let Lane::Detour(lane) = link.lane {
                let y2 = first_track[ranks[to]] + link.turns[1];
                return vec![
                    start,
                    [start[0], y1],
                    [right + lane, y1],
                    [right + lane, y2],
                    [end[0], y2],
                    end,
                ];
            }
            if start[0] == end[0] {
                vec![start, end]
            } else {
                vec![start, [start[0], y1], [end[0], y1], end]
            }
        })
        .collect();
    Scene { nodes, routes }
}

/// Lay out every valid flowchart, including disconnected parts and feedback loops.
pub fn layout(spec: &DiagramSpec) -> Result<ResolvedLayout, Vec<Issue>> {
    let issues = crate::validate(spec);
    if !issues.is_empty() {
        return Err(issues);
    }
    let count = spec.nodes.len();
    let indices: BTreeMap<_, _> = spec
        .nodes
        .iter()
        .enumerate()
        .map(|(index, node)| (node.id.as_str(), index))
        .collect();
    let mut outgoing = vec![Vec::new(); count];
    let mut incoming = vec![Vec::new(); count];
    let mut links = Vec::with_capacity(spec.edges.len());
    for edge in &spec.edges {
        let from = indices[endpoint_id(&edge.from)];
        let to = indices[endpoint_id(&edge.to)];
        outgoing[from].push(to);
        incoming[to].push(from);
        links.push(Link {
            ends: [from, to],
            label_width: edge.label.as_deref().map_or(0.0, |label| {
                crate::svg::text_width(label.trim(), (EDGE_FONT * 1.4).round())
            }),
            ..Link::default()
        });
    }
    let order = topological_order(&incoming, &outgoing);
    let ranks = ranks(&outgoing, &order);
    let groups = ordered_ranks(count, &ranks, &order, &outgoing, &incoming);
    let scene = place(spec, &groups, &ranks, &mut links);
    Ok(ResolvedLayout {
        version: Version::Draft1,
        spec: spec.clone(),
        geometry: Geometry::Plane(scene),
    })
}
