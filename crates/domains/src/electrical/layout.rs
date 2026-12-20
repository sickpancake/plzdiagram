//! Series-parallel layout on a fixed grid, with right-angle wires and the battery
//! upright on the left. A plain series loop goes clockwise around a rectangle. With
//! parallel branches it becomes a ladder: rungs between an upper and a lower rail.

#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::unreachable)
)]

use std::collections::{BTreeMap, BTreeSet};

use plzdiagram_core::{
    DiagramSpec, Geometry, Issue, Placement, ResolvedLayout, Scene, Version, validate_with_catalog,
};

use super::{CATALOG, LABEL_GAP, label_width};

const GRID: f64 = 20.0;
/// A part is 40 x 20 (20 x 40 when upright): half its long and short sides.
const HALF_LONG: f64 = GRID;
const HALF_SHORT: f64 = GRID / 2.0;
/// Room for one part and the wire after it along a side of the loop.
const SLOT: f64 = 4.0 * GRID;
const SOURCE: &str = "battery";
const HINT: &str = "Only series-parallel circuits are supported for now: at least one battery, two-pin \
                    parts with every pin wired, joined in series or in parallel between the \
                    reference battery's pins.";
/// Direction of travel on each side, clockwise: left (going up), top, right, bottom.
const TRAVEL: [Point; 4] = [[0.0, -1.0], [1.0, 0.0], [0.0, 1.0], [-1.0, 0.0]];

mod grounds;

type Point = [f64; 2];
/// A pin as (node index, catalog port index or anonymous box end).
type Pin = (usize, usize);

pub(super) struct Circuit {
    ports: Vec<&'static [String]>,
    /// The two pins of each spec edge, `from` first.
    wires: Vec<[Pin; 2]>,
    battery: usize,
    /// The net of each pin, at index `2 * node + port`.
    nets: Vec<usize>,
}

impl Circuit {
    pub(super) fn net(&self, (node, port): Pin) -> usize {
        self.nets[2 * node + port]
    }
}

/// A two-terminal block of parts, oriented from its first net to its second.
#[derive(Clone)]
pub(super) enum Tree {
    /// A part and its port on the block's first net.
    Part(usize, usize),
    Series(Vec<Tree>),
    Parallel(Vec<Tree>),
}

impl Tree {
    fn flip(self) -> Tree {
        match self {
            Tree::Part(node, entry) => Tree::Part(node, 1 - entry),
            Tree::Series(items) => Tree::Series(items.into_iter().rev().map(Tree::flip).collect()),
            Tree::Parallel(items) => Tree::Parallel(items.into_iter().map(Tree::flip).collect()),
        }
    }

    /// Join two blocks, flattening nested blocks of the same kind.
    fn join(self, other: Tree, parallel: bool) -> Tree {
        let mut items = Vec::new();
        for tree in [self, other] {
            match tree {
                Tree::Parallel(more) if parallel => items.extend(more),
                Tree::Series(more) if !parallel => items.extend(more),
                tree => items.push(tree),
            }
        }
        if parallel {
            Tree::Parallel(items)
        } else {
            Tree::Series(items)
        }
    }

    pub(super) fn parts(&self, out: &mut Vec<Pin>) {
        match self {
            &Tree::Part(node, entry) => out.push((node, entry)),
            Tree::Series(items) | Tree::Parallel(items) => items.iter().for_each(|t| t.parts(out)),
        }
    }

    /// Reduction flattens consecutive series groups. Split around the outermost
    /// parallel blocks once so a plain loop never enters the ladder placer.
    fn ladder_sections(&self) -> Option<(&[Tree], &[Tree], &[Tree])> {
        let items = match self {
            Tree::Series(items) => items.as_slice(),
            tree => std::slice::from_ref(tree),
        };
        let parallel = |t: &Tree| matches!(t, Tree::Parallel(_));
        let first = items.iter().position(parallel)?;
        let last = items.iter().rposition(parallel)?;
        Some((&items[..first], &items[first..=last], &items[last + 1..]))
    }

    /// Height when drawn upright.
    fn height(&self) -> f64 {
        match self {
            Tree::Part(..) => SLOT,
            Tree::Series(items) => items.iter().map(Tree::height).sum(),
            Tree::Parallel(items) => items.iter().map(Tree::height).fold(0.0, f64::max),
        }
    }

    fn rung_width(&self, spec: &DiagramSpec) -> f64 {
        match self {
            &Tree::Part(i, _) => column_width(spec, i),
            Tree::Series(items) => items.iter().map(|t| t.rung_width(spec)).fold(0.0, f64::max),
            Tree::Parallel(items) => items.iter().map(|t| t.rung_width(spec)).sum(),
        }
    }
}

/// The layout and drawing must reserve space for exactly the same text.
pub(super) fn part_label(node: &plzdiagram_core::Node) -> String {
    let id = &node.id;
    let quantity = |key: &str, unit: &str| {
        let value = node.props.get(key)?.as_f64()?;
        let (scale, prefix) = match value.abs() {
            0.0 => (1., ""),
            n if n >= 1e6 => (1e6, "M"),
            n if n >= 1e3 => (1e3, "k"),
            n if n >= 1. => (1., ""),
            n if n >= 1e-3 => (1e-3, "m"),
            n if n >= 1e-6 => (1e-6, "µ"),
            n if n >= 1e-9 => (1e-9, "n"),
            n if n >= 1e-12 => (1e-12, "p"),
            _ => return Some(format!("{value:e} {unit}")),
        };
        let number = format!("{:.6}", value / scale);
        Some(format!(
            "{} {prefix}{unit}",
            number.trim_end_matches('0').trim_end_matches('.')
        ))
    };
    let value = node
        .label
        .clone()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| match node.kind.as_str() {
            "resistor" => quantity("resistance_ohm", "Ω"),
            "battery" => quantity("voltage_v", "V"),
            "capacitor" => quantity("capacitance_f", "F"),
            "inductor" => quantity("inductance_h", "H"),
            "lamp" => quantity("power_w", "W").or_else(|| quantity("voltage_v", "V")),
            "diode" | "led" => quantity("forward_voltage_v", "V")
                .or_else(|| node.props.get("color")?.as_str().map(String::from)),
            "ammeter" => quantity("reading_a", "A")
                .or_else(|| quantity("range_a", "A").map(|v| format!("{v} range"))),
            "voltmeter" => quantity("reading_v", "V")
                .or_else(|| quantity("range_v", "V").map(|v| format!("{v} range"))),
            "switch" => node.props.get("state")?.as_str().map(String::from),
            _ => None,
        });
    match value {
        None => id.clone(),
        Some(text)
            if node.kind == SOURCE || text.split_whitespace().next() == Some(id.as_str()) =>
        {
            text
        }
        Some(text) => format!("{id} {text}"),
    }
}

fn column_width(spec: &DiagramSpec, index: usize) -> f64 {
    let node = &spec.nodes[index];
    let width = label_width(&part_label(node));
    let required = 2.0 * (HALF_SHORT + LABEL_GAP) + width;
    SLOT.max((required / GRID).ceil() * GRID)
}

/// Lay out a series-parallel circuit around a reference battery.
pub fn layout(spec: &DiagramSpec) -> Result<ResolvedLayout, Vec<Issue>> {
    let mut issues = validate_with_catalog(spec, Some(CATALOG.as_slice()));
    super::validate_structure(spec, &mut issues);
    if !issues.is_empty() {
        return Err(issues);
    }
    let circuit = connect(spec)?;
    let tree = reduce(spec, &circuit)?;
    let scene = grounds::place_with_references(spec, circuit, &tree).map_err(|err| vec![err])?;
    Ok(ResolvedLayout {
        version: Version::Draft1,
        spec: spec.clone(),
        geometry: Geometry::Plane(scene),
    })
}

fn unsupported(path: String, message: String, fix: &str) -> Issue {
    let hint = format!("{fix} {HINT}");
    let code = "unsupported_topology";
    Issue {
        code,
        path,
        message,
        hint,
    }
}

/// Resolve every wire to two catalog pins, check each pin has a wire, and group pins into nets.
pub(super) fn connect(spec: &DiagramSpec) -> Result<Circuit, Vec<Issue>> {
    let mut issues = Vec::new();
    let (mut ports, mut batteries) = (Vec::new(), Vec::new());
    for (i, node) in spec.nodes.iter().enumerate() {
        let (kind, path) = (&node.kind, format!("/nodes/{i}/type"));
        let part = CATALOG.iter().find(|part| &part.kind == kind);
        match part.map(|part| part.ports.len()) {
            Some(0) if kind == "custom" => {}
            None => {
                let kinds: Vec<_> = CATALOG.iter().map(|part| part.kind.as_str()).collect();
                let message = format!("Part type '{kind}' is not in the electrical catalog.");
                let hint = format!("Use one of these types: {}.", kinds.join(", "));
                issues.push(Issue {
                    code: "unknown_component",
                    path,
                    message,
                    hint,
                });
            }
            Some(1) if kind == "ground" => {}
            Some(2) => {}
            Some(n) => {
                let message =
                    format!("'{kind}' has {n} pins; the layout places two-pin parts only.");
                issues.push(unsupported(path, message, "Use a two-pin part here."));
            }
        }
        if kind == SOURCE {
            batteries.push(i);
        }
        ports.push(part.map(|part| part.ports.as_slice()).unwrap_or_default());
    }

    let mut wired = BTreeSet::new();
    let mut box_ends = BTreeMap::<usize, usize>::new();
    let nodes: BTreeMap<_, _> = spec
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.id.as_str(), i))
        .collect();
    let mut seen = BTreeMap::new();
    let mut wires = Vec::new();
    for (e, edge) in spec.edges.iter().enumerate() {
        let mut endpoints = [edge.from.as_str(), edge.to.as_str()];
        endpoints.sort_unstable();
        if endpoints[0] == endpoints[1] {
            issues.push(unsupported(
                format!("/edges/{e}/to"),
                format!("Wire starts and ends on '{}'.", edge.from),
                "Connect two different pins or remove this wire.",
            ));
            continue;
        }
        if let Some(first) = seen.get(&endpoints) {
            issues.push(unsupported(
                format!("/edges/{e}"),
                format!("This wire repeats the connection at /edges/{first}."),
                "Remove the repeated wire.",
            ));
            continue;
        }
        seen.insert(endpoints, e);
        let mut wire = [(0, 0); 2];
        for (end, field, endpoint) in [(0, "from", &edge.from), (1, "to", &edge.to)] {
            let path = format!("/edges/{e}/{field}");
            // Validation has already checked the node and any named port.
            let (id, port) = endpoint.split_once('.').unwrap_or((endpoint, ""));
            let Some(&node) = nodes.get(id) else {
                issues.push(unsupported(
                    path,
                    format!("Cannot wire missing part '{id}'."),
                    "Use an existing part ID or add the missing part.",
                ));
                continue;
            };
            // A custom box has no catalog pins. Map its two whole-node
            // connections to opposite ends without inventing public ports.
            if spec.nodes[node].kind == "custom" {
                let end_index = box_ends.entry(node).or_default();
                wire[end] = (node, *end_index);
                *end_index += 1;
                continue;
            }
            let Some(p) = ports[node].iter().position(|name| name == port) else {
                if !ports[node].is_empty() {
                    let message = format!("Endpoint '{endpoint}' does not name a pin of '{id}'.");
                    let pins: Vec<_> = ports[node].iter().map(|p| format!("{id}.{p}")).collect();
                    let hint = format!("Use one of these endpoints: {}.", pins.join(", "));
                    issues.push(Issue {
                        code: "missing_port",
                        path,
                        message,
                        hint,
                    });
                }
                continue;
            };
            wire[end] = (node, p);
            wired.insert((node, p));
        }
        wires.push(wire);
    }
    for (i, node) in spec.nodes.iter().enumerate() {
        if node.kind == "custom" {
            let count = box_ends.get(&i).copied().unwrap_or(0);
            if count != 2 {
                let id = &node.id;
                let message = format!("Custom part '{id}' needs two wires but has {count}.");
                let fix = format!("Use '{id}' on exactly two wires. Branch at a neighbouring pin.");
                issues.push(unsupported(format!("/nodes/{i}"), message, &fix));
            }
        }
        for (p, port) in ports[i].iter().enumerate() {
            if !wired.contains(&(i, p)) {
                let id = &node.id;
                let message = format!("Pin '{id}.{port}' has no wire, so '{id}' is dangling.");
                let fix = format!("Wire '{id}.{port}' to the next part to close the loop.");
                issues.push(unsupported(format!("/nodes/{i}"), message, &fix));
            }
        }
    }
    let Some(&first_battery) = batteries.first() else {
        issues.insert(
            0,
            unsupported(
                "/nodes".into(),
                "The circuit has no battery to start the loop from.".into(),
                "Add a 'battery' node to the loop.",
            ),
        );
        return Err(issues);
    };
    if !issues.is_empty() {
        return Err(issues);
    }
    // Pins joined by wires are one electrical point, a net, named after its lowest pin.
    fn root(parent: &[usize], mut pin: usize) -> usize {
        while parent[pin] != pin {
            pin = parent[pin];
        }
        pin
    }
    let mut parent: Vec<usize> = (0..2 * spec.nodes.len()).collect();
    for [a, b] in &wires {
        let [a, b] = [a, b].map(|&(node, port)| root(&parent, 2 * node + port));
        parent[a.max(b)] = a.min(b);
    }
    let nets: Vec<_> = (0..parent.len()).map(|pin| root(&parent, pin)).collect();
    // Additional sources are ordinary oriented two-pin elements during
    // reduction. Keep the first source on the left unless the drawing
    // explicitly grounds a different battery's negative terminal.
    let battery = spec
        .nodes
        .iter()
        .position(|n| n.kind == "ground")
        .and_then(|g| {
            batteries
                .iter()
                .copied()
                .find(|&i| nets[2 * i + 1] == nets[2 * g])
        })
        .unwrap_or(first_battery);
    Ok(Circuit {
        ports,
        wires,
        battery,
        nets,
    })
}

type Link = ([usize; 2], Tree);

struct ReductionLink {
    ends: [usize; 2],
    tree: Tree,
    /// Position in the vector reduction would have kept, for deterministic ordering.
    rank: usize,
    active: bool,
}

/// Series-parallel reduction with indexes for the nets and endpoint pairs.
/// It follows the same lowest-net merge order as repeated scans, without rebuilding them.
struct Reduction {
    links: Vec<ReductionLink>,
    by_net: BTreeMap<usize, BTreeSet<(usize, usize)>>,
    by_ends: BTreeMap<[usize; 2], BTreeSet<(usize, usize)>>,
    candidates: BTreeSet<usize>,
    terminals: [usize; 2],
}

impl Reduction {
    fn key([a, b]: [usize; 2]) -> [usize; 2] {
        if a <= b { [a, b] } else { [b, a] }
    }

    fn new(links: Vec<Link>, terminals: [usize; 2]) -> Self {
        let count = links.len();
        let mut reduction = Self {
            links: links
                .into_iter()
                .enumerate()
                .map(|(rank, (ends, tree))| ReductionLink {
                    ends,
                    tree,
                    rank,
                    active: true,
                })
                .collect(),
            by_net: BTreeMap::new(),
            by_ends: BTreeMap::new(),
            candidates: BTreeSet::new(),
            terminals,
        };
        for id in 0..count {
            reduction.index_link(id);
        }
        reduction.rebuild_candidates();
        reduction
    }

    fn index_link(&mut self, id: usize) {
        let link = &self.links[id];
        let (ends, rank) = (link.ends, link.rank);
        for net in ends {
            self.by_net.entry(net).or_default().insert((rank, id));
        }
        self.by_ends
            .entry(Self::key(ends))
            .or_default()
            .insert((rank, id));
    }

    fn unindex_link(&mut self, id: usize) {
        let link = &self.links[id];
        let (ends, rank) = (link.ends, link.rank);
        for net in ends {
            if let Some(links) = self.by_net.get_mut(&net) {
                links.remove(&(rank, id));
            }
            if self.by_net.get(&net).is_some_and(BTreeSet::is_empty) {
                self.by_net.remove(&net);
            }
        }
        let key = Self::key(ends);
        if let Some(links) = self.by_ends.get_mut(&key) {
            links.remove(&(rank, id));
        }
        if self.by_ends.get(&key).is_some_and(BTreeSet::is_empty) {
            self.by_ends.remove(&key);
        }
    }

    fn deactivate(&mut self, id: usize) {
        self.unindex_link(id);
        self.links[id].active = false;
    }

    fn other(&self, id: usize, net: usize) -> usize {
        let ends = self.links[id].ends;
        ends[usize::from(ends[0] == net)]
    }

    fn series_eligible(&self, net: usize) -> bool {
        if self.terminals.contains(&net) {
            return false;
        }
        let Some(incident) = self.by_net.get(&net) else {
            return false;
        };
        if incident.len() != 2 {
            return false;
        }
        let mut ids = incident.iter();
        let (Some(&(_, i)), Some(&(_, j))) = (ids.next(), ids.next()) else {
            return false;
        };
        self.other(i, net) != self.other(j, net)
    }

    fn rebuild_candidates(&mut self) {
        self.candidates = self
            .by_net
            .keys()
            .copied()
            .filter(|&net| self.series_eligible(net))
            .collect();
    }

    fn refresh_candidate(&mut self, net: usize) {
        if self.series_eligible(net) {
            self.candidates.insert(net);
        } else {
            self.candidates.remove(&net);
        }
    }

    /// Join every group of blocks between the same pair of nets.
    fn merge_parallel(&mut self) -> bool {
        let groups: Vec<Vec<usize>> = self
            .by_ends
            .values()
            .filter(|links| links.len() > 1)
            .map(|links| links.iter().map(|&(_, id)| id).collect())
            .collect();
        if groups.is_empty() {
            return false;
        }
        let mut affected = BTreeSet::new();
        for ids in groups {
            let Some((&first, rest)) = ids.split_first() else {
                continue;
            };
            let first_start = self.links[first].ends[0];
            for &id in rest {
                let same_direction = self.links[id].ends[0] == first_start;
                let tree = std::mem::replace(&mut self.links[id].tree, Tree::Series(Vec::new()));
                let tree = if same_direction { tree } else { tree.flip() };
                let first_tree =
                    std::mem::replace(&mut self.links[first].tree, Tree::Series(Vec::new()));
                self.links[first].tree = first_tree.join(tree, true);
                affected.extend(self.links[id].ends);
                self.deactivate(id);
            }
        }
        for net in affected {
            self.refresh_candidate(net);
        }
        true
    }

    /// Join the two blocks at the lowest-numbered net with nothing else on it.
    fn merge_series(&mut self) -> bool {
        loop {
            let Some(&net) = self.candidates.iter().next() else {
                return false;
            };
            if !self.series_eligible(net) {
                self.candidates.remove(&net);
                continue;
            }
            let Some(incident) = self.by_net.get(&net) else {
                self.candidates.remove(&net);
                continue;
            };
            let mut ids = incident.iter();
            let (Some(&(_, i)), Some(&(_, j))) = (ids.next(), ids.next()) else {
                self.candidates.remove(&net);
                continue;
            };
            let (ei, ej) = (self.links[i].ends, self.links[j].ends);
            let (u, w) = (self.other(i, net), self.other(j, net));
            let ti = std::mem::replace(&mut self.links[i].tree, Tree::Series(Vec::new()));
            let tj = std::mem::replace(&mut self.links[j].tree, Tree::Series(Vec::new()));
            let ti = if ei[1] == net { ti } else { ti.flip() };
            let tj = if ej[0] == net { tj } else { tj.flip() };
            let tree = ti.join(tj, false);
            let rank = self.links[i].rank;
            self.deactivate(j);
            self.deactivate(i);
            let id = self.links.len();
            self.links.push(ReductionLink {
                ends: [u, w],
                tree,
                rank,
                active: true,
            });
            self.index_link(id);
            for affected in [net, u, w] {
                self.refresh_candidate(affected);
            }
            return true;
        }
    }

    fn into_links(self) -> Vec<Link> {
        let mut links: Vec<_> = self
            .links
            .into_iter()
            .filter(|link| link.active)
            .map(|link| (link.ends, link.tree, link.rank))
            .collect();
        links.sort_by_key(|(_, _, rank)| *rank);
        links
            .into_iter()
            .map(|(ends, tree, _)| (ends, tree))
            .collect()
    }
}

/// Merge parts in series and in parallel until one block joins the battery's two nets.
pub(super) fn reduce(spec: &DiagramSpec, circuit: &Circuit) -> Result<Tree, Vec<Issue>> {
    let battery = circuit.battery;
    let ends = |node: usize| [circuit.net((node, 0)), circuit.net((node, 1))];
    let [pos, neg] = ends(battery);
    let mut issues = Vec::new();
    let mut links = Vec::new();
    for (i, node) in spec.nodes.iter().enumerate() {
        // Ground is a single reference tap, not a load in the circuit.
        if node.kind == "ground" {
            if circuit.net((i, 0)) != neg {
                let source = &spec.nodes[battery].id;
                issues.push(unsupported(
                    format!("/nodes/{i}"),
                    format!("Ground '{}' is off the return net.", node.id),
                    &format!(
                        "Connect '{}.gnd' to '{source}.negative' or another pin on that net.",
                        node.id
                    ),
                ));
            }
            continue;
        }
        let [a, b] = ends(i);
        if a != b {
            links.extend((i != battery).then_some(([a, b], Tree::Part(i, 0))));
            continue;
        }
        let message = format!("Wires join both pins of '{}', so it is shorted.", node.id);
        let fix = "Remove the wire that joins its pins, or put a part between them.";
        issues.push(unsupported(format!("/nodes/{i}"), message, fix));
    }
    if !issues.is_empty() {
        return Err(issues);
    }
    // Every pin is wired, so N wires for N two-pin parts means exactly one wire per pin.
    if circuit.wires.len() == spec.nodes.len() && links.len() + 1 == spec.nodes.len() {
        let mut peer = vec![(0, 0); 2 * spec.nodes.len()];
        for &[a, b] in &circuit.wires {
            peer[2 * a.0 + a.1] = b;
            peer[2 * b.0 + b.1] = a;
        }
        let mut parts = Vec::with_capacity(links.len());
        let mut pin = peer[2 * battery];
        while pin.0 != battery {
            parts.push(Tree::Part(pin.0, pin.1));
            pin = peer[2 * pin.0 + (1 - pin.1)];
        }
        if parts.len() == links.len() {
            return Ok(Tree::Series(parts));
        }
    }
    let mut reduction = Reduction::new(links, [pos, neg]);
    while reduction.merge_parallel() || reduction.merge_series() {}
    let links = reduction.into_links();
    let spans = |e: &[usize; 2]| e.contains(&pos) && e.contains(&neg);
    if let [(e, tree)] = &links[..]
        && spans(e)
    {
        return Ok(if e[0] == pos {
            tree.clone()
        } else {
            tree.clone().flip()
        });
    }
    let mut stuck = Vec::new();
    links
        .iter()
        .filter(|(e, _)| !spans(e))
        .for_each(|(_, tree)| tree.parts(&mut stuck));
    stuck.sort();
    let names: Vec<_> = stuck
        .iter()
        .map(|&(i, _)| spec.nodes[i].id.as_str())
        .collect();
    let id = &spec.nodes[battery].id;
    let message = format!(
        "Parts {} are not in series or in parallel between the battery's pins \
         (a bridge, a dead end or a separate loop).",
        names.join(", ")
    );
    let fix = format!(
        "Rewire them so every path runs from '{id}.positive' to '{id}.negative' through parts in series \
         or in parallel."
    );
    let path = format!("/nodes/{}", stuck.first().map_or(battery, |pin| pin.0));
    Err(vec![unsupported(path, message, &fix)])
}

fn snap(value: f64) -> f64 {
    (value / GRID).round() * GRID
}

/// Position of the k-th of `count` parts spread evenly along a side of `length`.
fn spread(k: usize, count: usize, length: f64) -> f64 {
    // Quantize the pitch once, then center the entire row. Rounding
    // each position independently gives alternating short and long gaps.
    let pitch = (length / (count + 1) as f64 / GRID).floor() * GRID;
    let start = snap((length - (count - 1) as f64 * pitch) / 2.0);
    start + k as f64 * pitch
}

fn place(spec: &DiagramSpec, circuit: &Circuit, tree: &Tree) -> Result<Scene<Point>, Issue> {
    let mut sheet = Sheet {
        spec,
        circuit,
        nodes: BTreeMap::new(),
    };
    let routes = if let Some((outgoing, rungs, returning)) = tree.ladder_sections() {
        sheet.ladder(outgoing, rungs, returning)?
    } else {
        let mut parts = Vec::new();
        tree.parts(&mut parts);
        sheet.series_loop(&parts)?
    };
    Ok(Scene {
        nodes: sheet.nodes,
        routes,
    })
}

struct Sheet<'a> {
    spec: &'a DiagramSpec,
    circuit: &'a Circuit,
    nodes: BTreeMap<String, Placement<Point>>,
}

impl Sheet<'_> {
    fn missing_pin(&self, (node, port): Pin) -> Issue {
        let id = &self.spec.nodes[node].id;
        let pin = self.circuit.ports[node]
            .get(port)
            .map_or_else(|| id.clone(), |name| format!("{id}.{name}"));
        unsupported(
            format!("/nodes/{node}"),
            format!("Could not route a wire to '{pin}' because its position is missing."),
            &format!("Connect '{pin}' to a complete path between the battery terminals."),
        )
    }

    /// Place a part centred at `center`, running along `d` from its entry pin.
    /// Returns the entry and exit pin positions.
    fn put(&mut self, (node, entry): Pin, d: Point, center: Point) -> [Point; 2] {
        let along = |t: f64| [center[0] + d[0] * t, center[1] + d[1] * t];
        let [half_x, half_y] = [d[0], d[1]].map(|t| if t == 0.0 { HALF_SHORT } else { HALF_LONG });
        // Only two-pin loads, batteries and anonymous custom boxes reach
        // this step. Single-pin ground taps are placed separately.
        let names = self.circuit.ports[node];
        let [arrive, leave] = [along(-HALF_LONG), along(HALF_LONG)];
        let placement = Placement {
            min: [center[0] - half_x, center[1] - half_y],
            max: [center[0] + half_x, center[1] + half_y],
            ports: match names {
                [first, second] => {
                    let (a, b) = if entry == 0 {
                        (first, second)
                    } else {
                        (second, first)
                    };
                    BTreeMap::from([(a.clone(), arrive), (b.clone(), leave)])
                }
                _ => BTreeMap::new(),
            },
        };
        self.nodes
            .insert(self.spec.nodes[node].id.clone(), placement);
        [arrive, leave]
    }

    /// A plain series loop: parts clockwise over the top, right and bottom sides.
    fn series_loop(&mut self, parts: &[Pin]) -> Result<Vec<Vec<Point>>, Issue> {
        let battery = self.circuit.battery;
        let count = parts.len();
        let right = if count >= 2 { (count / 3).max(1) } else { 0 };
        let top = (count - right).div_ceil(2);
        let bottom = count - right - top;
        // Horizontal labels sit above the wire. Leave a gap between
        // neighbours and keep the bottom row clear of both corner wires.
        let pitch = parts
            .iter()
            .enumerate()
            .filter(|(i, _)| *i < top || *i >= top + right)
            .map(|(_, &(node, _))| {
                label_width(&part_label(&self.spec.nodes[node])) + 2.0 * LABEL_GAP
            })
            .fold(SLOT, f64::max);
        let width = if top.max(bottom) == 1 {
            (pitch / (2.0 * GRID)).ceil() * 2.0 * GRID
        } else {
            (pitch / GRID).ceil() * GRID * (top.max(bottom) + 1) as f64
        };
        let width = width.max(column_width(self.spec, battery) + SLOT);
        let height = SLOT * (right.max(1) + 1) as f64;
        let corners = [[0.0, 0.0], [width, 0.0], [width, height], [0.0, height]];

        // Each pin's position and the loop side it lies on.
        let mut pins = BTreeMap::new();
        let mut put_on = |sheet: &mut Self, pin: Pin, side: usize, center: Point| {
            let [arrive, leave] = sheet.put(pin, TRAVEL[side], center);
            pins.insert(pin, (arrive, side));
            pins.insert((pin.0, 1 - pin.1), (leave, side));
        };
        put_on(self, (battery, 1), 0, [0.0, snap(height / 2.0)]);
        for (i, &pin) in parts.iter().enumerate() {
            let (side, center) = if i < top {
                (1, [spread(i, top, width), 0.0])
            } else if i < top + right {
                (2, [width, spread(i - top, right, height)])
            } else {
                (3, [width - spread(i - top - right, bottom, width), height])
            };
            put_on(self, pin, side, center);
        }
        // The loop ends on the battery's lower pin, after the bottom-left corner.
        pins.entry((battery, 1)).and_modify(|(_, side)| *side = 4);

        // Each net joins the pin the loop leaves to the pin it reaches next.
        let mut by_net = BTreeMap::new();
        let mut from = (battery, 0);
        let placed = |pin| pins.get(&pin).copied().ok_or_else(|| self.missing_pin(pin));
        for &to in parts.iter().chain(&[(battery, 1)]) {
            let (start, start_side) = placed(from)?;
            let (end, end_side) = placed(to)?;
            let mut route = vec![start];
            let bends = corners.get(start_side..end_side).ok_or_else(|| {
                unsupported(
                    format!("/nodes/{}", to.0),
                    format!(
                        "The wire to '{}' would run backwards around the loop.",
                        self.spec.nodes[to.0].id
                    ),
                    "Connect the parts in order around the loop.",
                )
            })?;
            route.extend_from_slice(bends);
            route.push(end);
            by_net.insert(self.circuit.net(from), (from, route));
            from = (to.0, 1 - to.1);
        }
        let route = |&[a, _]: &[Pin; 2]| {
            let (first, route) = by_net
                .get(&self.circuit.net(a))
                .ok_or_else(|| self.missing_pin(a))?;
            let mut route = route.clone();
            if *first != a {
                route.reverse();
            }
            Ok(route)
        };
        self.circuit.wires.iter().map(route).collect()
    }

    /// Place a rail from the battery outwards and return the first free rung axis.
    /// On the bottom rail we visit parts in reverse, with their entry pins on the right.
    fn rail<'a>(
        &mut self,
        pins: &mut BTreeMap<Pin, (Point, Point)>,
        parts: impl Iterator<Item = &'a Tree>,
        direction: Point,
        y: f64,
    ) -> Result<f64, Issue> {
        let mut x = column_width(self.spec, self.circuit.battery);
        for part in parts {
            let &Tree::Part(node, entry) = part else {
                return Err(unsupported(
                    "/edges".into(),
                    "A branch on the battery rail cannot be placed as a single part.".into(),
                    "Connect the ends of each parallel group to a common pair of junctions.",
                ));
            };
            let extra = ((column_width(self.spec, node) - SLOT) / (2.0 * GRID)).ceil() * GRID;
            x += extra;
            let ends = self.put((node, entry), direction, [x, y]);
            x += SLOT + extra;
            pins.insert((node, entry), (ends[0], ends[0]));
            pins.insert((node, 1 - entry), (ends[1], ends[1]));
        }
        Ok(x)
    }

    /// Keep the first through last parallel blocks upright, including any parts
    /// between them. The outer series parts occupy the outgoing and return rails.
    fn ladder(
        &mut self,
        outgoing: &[Tree],
        rungs: &[Tree],
        returning: &[Tree],
    ) -> Result<Vec<Vec<Point>>, Issue> {
        let height = rungs.iter().map(Tree::height).sum();

        // Each pin's position and the point where it meets its net's rail.
        let mut pins = BTreeMap::new();
        let top = self.rail(&mut pins, outgoing.iter(), TRAVEL[1], 0.0)?;
        let bottom = self.rail(&mut pins, returning.iter().rev(), TRAVEL[3], height)?;
        let x = top.max(bottom);
        let mut y = 0.0;
        for block in rungs {
            let end = y + block.height();
            self.upright(&mut pins, block, x, [y, end]);
            y = end;
        }
        let battery = self.circuit.battery;
        let [low, high] = self.put((battery, 1), TRAVEL[0], [0.0, snap(height / 2.0)]);
        pins.insert((battery, 1), (low, [0.0, height]));
        pins.insert((battery, 0), (high, [0.0, 0.0]));

        // Pin, along its stub to the rail, along the rail, and up the other stub.
        let placed = |pin| pins.get(&pin).copied().ok_or_else(|| self.missing_pin(pin));
        let route = |&[a, b]: &[Pin; 2]| {
            let (pa, fa) = placed(a)?;
            let (pb, fb) = placed(b)?;
            let mut route: Vec<Point> = Vec::new();
            for point in [pa, fa, fb, pb] {
                if route.last() == Some(&point) {
                    continue;
                }
                if let [.., p, q] = route[..]
                    && (p[0] == q[0] && q[0] == point[0] || p[1] == q[1] && q[1] == point[1])
                {
                    route.pop();
                }
                route.push(point);
            }
            Ok(route)
        };
        self.circuit.wires.iter().map(route).collect()
    }

    fn vertical_part(
        &mut self,
        pins: &mut BTreeMap<Pin, (Point, Point)>,
        (node, entry): Pin,
        [x, y]: Point,
        [top, bottom]: [f64; 2],
    ) {
        let [arrive, leave] = self.put((node, entry), TRAVEL[2], [x, y]);
        pins.insert((node, entry), (arrive, [x, top]));
        pins.insert((node, 1 - entry), (leave, [x, bottom]));
    }

    /// Draw a block upright on centre line `x`, between rails at `top` and `bottom`.
    fn upright(
        &mut self,
        pins: &mut BTreeMap<Pin, (Point, Point)>,
        tree: &Tree,
        x: f64,
        [top, bottom]: [f64; 2],
    ) {
        match tree {
            &Tree::Part(node, entry) => {
                self.vertical_part(
                    pins,
                    (node, entry),
                    [x, snap((top + bottom) / 2.0)],
                    [top, bottom],
                );
            }
            Tree::Series(items) => {
                // Stretch shorter rungs evenly. Keep the added pitch on
                // the grid and split the remainder between the outer leads.
                let count = items.len() as f64;
                let spare = bottom - top - tree.height();
                let extra = (spare / count / GRID).floor() * GRID;
                let mut y = top + (spare - extra * count) / 2.0;
                for (i, item) in items.iter().enumerate() {
                    let end = y + item.height() + extra;
                    let span = [
                        if i == 0 { top } else { snap(y) },
                        if i + 1 == items.len() {
                            bottom
                        } else {
                            snap(end)
                        },
                    ];
                    if let &Tree::Part(node, entry) = item {
                        self.vertical_part(pins, (node, entry), [x, snap((y + end) / 2.0)], span);
                    } else {
                        self.upright(pins, item, x, span);
                    }
                    y = end;
                }
            }
            Tree::Parallel(items) => {
                // Keep the measured path nearest the source and place
                // probes outside it, even if listed first in the spec.
                let mut rungs: Vec<_> = items.iter().collect();
                rungs.sort_by_key(|item| {
                    matches!(item, Tree::Part(i, _) if self.spec.nodes[*i].kind == "voltmeter")
                });
                let mut axis = x;
                for item in rungs {
                    self.upright(pins, item, axis, [top, bottom]);
                    axis += item.rung_width(self.spec);
                }
            }
        }
    }
}

/// Describe paths in electrical order, including nested branches. Imported
/// scenes may only show isolated symbols, so keep an inventory fallback.
pub(super) fn description(spec: &DiagramSpec) -> String {
    fn part(n: &plzdiagram_core::Node) -> String {
        let kind = if n.kind == "led" { "LED" } else { &n.kind };
        let label = part_label(n);
        if n.kind == SOURCE && label != n.id {
            format!("battery {} ({label})", n.id)
        } else {
            format!("{kind} {label}")
        }
    }
    fn path(tree: &Tree, spec: &DiagramSpec) -> String {
        match tree {
            Tree::Part(i, _) => part(&spec.nodes[*i]),
            Tree::Series(items) => items
                .iter()
                .map(|item| path(item, spec))
                .collect::<Vec<_>>()
                .join(", then "),
            Tree::Parallel(items) => {
                let branches = items
                    .iter()
                    .map(|item| format!("({})", path(item, spec)))
                    .collect::<Vec<_>>()
                    .join(" and ");
                format!("{} parallel branches {branches}", items.len())
            }
        }
    }
    if spec.nodes.is_empty() {
        return "Empty electrical diagram.".into();
    }
    if spec.domain == "electrical"
        && crate::validate(spec).is_empty()
        && let Ok(circuit) = connect(spec)
        && let Ok(tree) = reduce(spec, &circuit)
    {
        let source = part(&spec.nodes[circuit.battery]);
        let mut text = format!(
            "The circuit runs from the positive terminal of {source} through {} to the negative terminal.",
            path(&tree, spec)
        );
        for ground in spec.nodes.iter().filter(|node| node.kind == "ground") {
            text.push_str(&format!(
                " Ground {} connects to the return rail.",
                ground.id
            ));
        }
        return text;
    }
    format!(
        "Electrical diagram containing {}.",
        spec.nodes.iter().map(part).collect::<Vec<_>>().join(", ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn incomplete_reduction_reports_the_unplaced_pin_instead_of_panicking() {
        // Simulate a reduction bug that drops one rung before routing.
        // The original wires still reference the missing LED.
        let spec: DiagramSpec = serde_json::from_str(include_str!(
            "../../../../examples/electrical/parallel.json"
        ))
        .unwrap();
        let circuit = connect(&spec).unwrap();
        let incomplete = Tree::Parallel(vec![
            Tree::Series(vec![Tree::Part(1, 0), Tree::Part(2, 0)]),
            Tree::Series(vec![Tree::Part(4, 0)]),
        ]);
        let issue = place(&spec, &circuit, &incomplete).unwrap_err();
        assert_eq!(issue.code, "unsupported_topology");
        assert_eq!(issue.path, "/nodes/3");
        assert!(issue.message.contains("D2.anode"));
        assert!(issue.hint.contains("D2.anode"));
    }
}
