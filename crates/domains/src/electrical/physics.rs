//! Idealized DC operating-point checks for one-battery series-parallel circuits.
//!
//! These are nominal textbook calculations, not a SPICE simulation. Unknown or
//! nonlinear parts only skip the exact checks; explicitly supplied ratings are
//! still checked whenever the linear circuit can be solved.

use std::collections::{BTreeMap, BTreeSet};

use plzdiagram_core::{DiagramSpec, Issue, Node};

use super::{
    issue,
    layout::{Circuit, Tree, connect, reduce},
};

const EPSILON: f64 = 1e-9;
const TOLERANCE: f64 = 1e-3;

#[derive(Clone, Copy, Debug)]
enum Load {
    Unknown,
    Open,
    Ohms(f64),
}

impl Load {
    fn series(self, other: Self) -> Self {
        match (self, other) {
            (Self::Open, _) | (_, Self::Open) => Self::Open,
            (Self::Ohms(a), Self::Ohms(b)) => Self::Ohms(a + b),
            _ => Self::Unknown,
        }
    }

    fn parallel(self, other: Self) -> Self {
        match (self, other) {
            (Self::Ohms(a), _) if a.abs() <= EPSILON => Self::Ohms(0.0),
            (_, Self::Ohms(b)) if b.abs() <= EPSILON => Self::Ohms(0.0),
            (Self::Open, Self::Open) => Self::Open,
            (Self::Open, load) | (load, Self::Open) => load,
            (Self::Ohms(a), Self::Ohms(b)) => Self::Ohms(a * b / (a + b)),
            _ => Self::Unknown,
        }
    }
}

#[derive(Clone, Copy)]
struct PartState {
    voltage: f64,
    current: Option<f64>,
    entry: usize,
}

#[derive(Default)]
struct Analysis {
    voltages: BTreeMap<usize, f64>,
    parts: BTreeMap<usize, PartState>,
}

enum OperatingPoint {
    Incomplete,
    Short {
        battery: usize,
    },
    Complete {
        analysis: Analysis,
        circuit: Circuit,
    },
}

fn number(node: &Node, key: &str) -> Option<f64> {
    node.props.get(key)?.as_f64()
}

fn lamp_resistance(node: &Node) -> Option<f64> {
    number(node, "resistance_ohm").or_else(|| {
        let voltage = number(node, "voltage_v")?;
        let power = number(node, "power_w")?;
        (voltage > 0.0 && power > 0.0).then_some(voltage * voltage / power)
    })
}

fn part_load(node: &Node) -> Load {
    let ohms = |value: Option<f64>| value.map_or(Load::Unknown, Load::Ohms);
    match node.kind.as_str() {
        "resistor" => ohms(number(node, "resistance_ohm")),
        "ammeter" => Load::Ohms(number(node, "internal_resistance_ohm").unwrap_or(0.0)),
        "voltmeter" => number(node, "input_resistance_ohm").map_or(Load::Open, Load::Ohms),
        "switch" => {
            if node.props.get("state").and_then(|v| v.as_str()) == Some("closed") {
                Load::Ohms(0.0)
            } else {
                Load::Open
            }
        }
        "capacitor" => Load::Open,
        "inductor" => Load::Ohms(number(node, "resistance_ohm").unwrap_or(0.0)),
        "lamp" => lamp_resistance(node).map_or(Load::Unknown, Load::Ohms),
        _ => Load::Unknown,
    }
}

fn load(tree: &Tree, spec: &DiagramSpec) -> Load {
    match tree {
        Tree::Part(index, _) => part_load(&spec.nodes[*index]),
        Tree::Series(items) => items
            .iter()
            .map(|item| load(item, spec))
            .reduce(Load::series)
            .unwrap_or(Load::Ohms(0.0)),
        Tree::Parallel(items) => items
            .iter()
            .map(|item| load(item, spec))
            .reduce(Load::parallel)
            .unwrap_or(Load::Open),
    }
}

fn solve(spec: &DiagramSpec, issues: &mut Vec<Issue>) -> OperatingPoint {
    let batteries: Vec<_> = spec
        .nodes
        .iter()
        .enumerate()
        .filter_map(|(index, node)| (node.kind == "battery").then_some(index))
        .collect();
    let [battery] = batteries[..] else {
        return OperatingPoint::Incomplete;
    };
    let Some(source_voltage) = number(&spec.nodes[battery], "voltage_v") else {
        return OperatingPoint::Incomplete;
    };
    if source_voltage <= EPSILON {
        return OperatingPoint::Incomplete;
    }
    let Ok(circuit) = connect(spec) else {
        return OperatingPoint::Incomplete;
    };
    let Ok(tree) = reduce(spec, &circuit) else {
        return OperatingPoint::Incomplete;
    };
    check_diode_protection(spec, &tree, issues);
    let Load::Ohms(load_resistance) = load(&tree, spec) else {
        return OperatingPoint::Incomplete;
    };
    if load_resistance.abs() <= EPSILON {
        return OperatingPoint::Short { battery };
    }

    let internal = number(&spec.nodes[battery], "internal_resistance_ohm").unwrap_or(0.0);
    let total = load_resistance + internal;
    if total <= EPSILON {
        return OperatingPoint::Incomplete;
    }
    let current = source_voltage / total;
    let terminal_voltage = current * load_resistance;
    let mut analysis = Analysis::default();
    analysis
        .voltages
        .insert(circuit.net((battery, 0)), terminal_voltage);
    analysis.voltages.insert(circuit.net((battery, 1)), 0.0);
    assign(
        &tree,
        spec,
        &circuit,
        terminal_voltage,
        0.0,
        Some(current),
        &mut analysis,
    );
    OperatingPoint::Complete { analysis, circuit }
}

fn assign(
    tree: &Tree,
    spec: &DiagramSpec,
    circuit: &Circuit,
    high: f64,
    low: f64,
    current: Option<f64>,
    analysis: &mut Analysis,
) {
    match tree {
        Tree::Part(index, entry) => {
            let up = circuit.net((*index, *entry));
            let down = circuit.net((*index, 1 - entry));
            analysis.voltages.insert(up, high);
            analysis.voltages.insert(down, low);
            analysis.parts.insert(
                *index,
                PartState {
                    voltage: high - low,
                    current,
                    entry: *entry,
                },
            );
        }
        Tree::Series(items) => {
            let mut start = high;
            for (position, item) in items.iter().enumerate() {
                let end = if position + 1 == items.len() {
                    low
                } else {
                    let drop = match (current, load(item, spec)) {
                        (Some(current), Load::Ohms(resistance)) => current * resistance,
                        _ => 0.0,
                    };
                    start - drop
                };
                assign(item, spec, circuit, start, end, current, analysis);
                start = end;
            }
        }
        Tree::Parallel(items) => {
            let voltage = high - low;
            for item in items {
                let branch_current = match load(item, spec) {
                    // Only a single open part keeps a well-defined probe voltage.
                    // Nodes inside an open series chain float, so do not invent them.
                    Load::Open if matches!(item, Tree::Part(..)) => Some(0.0),
                    Load::Open => continue,
                    Load::Ohms(resistance) if resistance > EPSILON => Some(voltage / resistance),
                    _ => None,
                };
                assign(item, spec, circuit, high, low, branch_current, analysis);
            }
        }
    }
}

fn text(value: f64) -> String {
    let fixed = format!("{value:.9}");
    fixed.trim_end_matches('0').trim_end_matches('.').into()
}

fn close(actual: f64, expected: f64) -> bool {
    (actual - expected).abs() <= EPSILON + TOLERANCE * actual.abs().max(expected.abs())
}

fn exceeds(actual: f64, limit: f64) -> bool {
    actual > limit + EPSILON + TOLERANCE * limit.abs()
}

fn meter_issue(
    node: &Node,
    path: String,
    actual: f64,
    limit: f64,
    unit: &str,
    range: &str,
) -> Issue {
    issue(
        "meter_out_of_range",
        path,
        format!(
            "Meter '{}' has {} {} outside its {} {} range.",
            node.id,
            text(actual),
            unit,
            text(limit),
            unit
        ),
        format!(
            "Increase {range} or change the circuit so the value stays inside the meter range."
        ),
    )
}

fn check_stated_meter_ranges(spec: &DiagramSpec, issues: &mut Vec<Issue>) {
    for (index, node) in spec.nodes.iter().enumerate() {
        let (reading_key, range_key, unit) = match node.kind.as_str() {
            "ammeter" => ("reading_a", "range_a", "A"),
            "voltmeter" => ("reading_v", "range_v", "V"),
            _ => continue,
        };
        let (Some(reading), Some(range)) = (number(node, reading_key), number(node, range_key))
        else {
            continue;
        };
        if exceeds(reading.abs(), range) {
            issues.push(meter_issue(
                node,
                format!("/nodes/{index}/props/{reading_key}"),
                reading.abs(),
                range,
                unit,
                range_key,
            ));
        }
    }
}

fn rating_issue(
    node: &Node,
    index: usize,
    property: &str,
    actual: f64,
    limit: f64,
    fix: &str,
) -> Issue {
    let (unit, what) = match property {
        "power_w" => ("W", "Resistor"),
        "rated_voltage_v" => ("V", "Capacitor"),
        _ => ("V", "Lamp"),
    };
    issue(
        "exceeds_component_rating",
        format!("/nodes/{index}/props/{property}"),
        format!(
            "{} '{}' reaches about {} {}, above its {} {} rating.",
            what,
            node.id,
            text(actual),
            unit,
            text(limit),
            unit
        ),
        fix,
    )
}

fn check_ratings(spec: &DiagramSpec, analysis: &Analysis, issues: &mut Vec<Issue>) {
    for (index, node) in spec.nodes.iter().enumerate() {
        let Some(state) = analysis.parts.get(&index) else {
            continue;
        };
        let voltage = state.voltage.abs();
        match node.kind.as_str() {
            "resistor" => {
                let (Some(resistance), Some(limit)) =
                    (number(node, "resistance_ohm"), number(node, "power_w"))
                else {
                    continue;
                };
                let power = state.current.map_or_else(
                    || {
                        if resistance > EPSILON {
                            voltage * voltage / resistance
                        } else {
                            0.0
                        }
                    },
                    |current| current * current * resistance,
                );
                if exceeds(power, limit) {
                    issues.push(rating_issue(
                        node,
                        index,
                        "power_w",
                        power,
                        limit,
                        "Use a higher power rating, more resistance or a lower supply voltage.",
                    ));
                }
            }
            "capacitor" => {
                if let Some(limit) = number(node, "rated_voltage_v")
                    && exceeds(voltage, limit)
                {
                    issues.push(rating_issue(
                        node,
                        index,
                        "rated_voltage_v",
                        voltage,
                        limit,
                        "Use a capacitor with a higher voltage rating or reduce the voltage across it.",
                    ));
                }
            }
            "lamp" => {
                if let Some(limit) = number(node, "voltage_v")
                    && limit > 0.0
                    && exceeds(voltage, limit)
                {
                    issues.push(rating_issue(
                        node,
                        index,
                        "voltage_v",
                        voltage,
                        limit,
                        "Use a lamp rated for the supply voltage or add a suitable series part.",
                    ));
                }
            }
            _ => {}
        }
    }
}

fn reading_issue(
    node: &Node,
    index: usize,
    key: &str,
    reading: f64,
    expected: f64,
    unit: &str,
    meter: &str,
) -> Issue {
    issue(
        "incorrect_reading",
        format!("/nodes/{index}/props/{key}"),
        format!(
            "{} '{}' reads {} {}, but the nominal ideal circuit gives {} {}.",
            meter,
            node.id,
            text(reading),
            unit,
            text(expected),
            unit
        ),
        format!(
            "Update {key} or the component values. The calculation uses nominal values, ideal wires and DC steady state."
        ),
    )
}

fn check_meters(
    spec: &DiagramSpec,
    analysis: &Analysis,
    circuit: &Circuit,
    issues: &mut Vec<Issue>,
) {
    for (index, node) in spec.nodes.iter().enumerate() {
        match node.kind.as_str() {
            "ammeter" => {
                let Some(state) = analysis.parts.get(&index) else {
                    continue;
                };
                let Some(current) = state.current else {
                    continue;
                };
                let expected = if state.entry == 0 { current } else { -current };
                if let Some(range) = number(node, "range_a")
                    && exceeds(expected.abs(), range)
                    && !number(node, "reading_a")
                        .is_some_and(|reading| exceeds(reading.abs(), range))
                {
                    issues.push(meter_issue(
                        node,
                        format!("/nodes/{index}/props/range_a"),
                        expected.abs(),
                        range,
                        "A",
                        "range_a",
                    ));
                }
                if let Some(reading) = number(node, "reading_a") {
                    let already_out_of_range =
                        number(node, "range_a").is_some_and(|range| exceeds(reading.abs(), range));
                    if !already_out_of_range && !close(reading, expected) {
                        issues.push(reading_issue(
                            node,
                            index,
                            "reading_a",
                            reading,
                            expected,
                            "A",
                            "Ammeter",
                        ));
                    }
                }
            }
            "voltmeter" => {
                let positive = analysis.voltages.get(&circuit.net((index, 0))).copied();
                let negative = analysis.voltages.get(&circuit.net((index, 1))).copied();
                let (Some(positive), Some(negative)) = (positive, negative) else {
                    continue;
                };
                let expected = positive - negative;
                if let Some(range) = number(node, "range_v")
                    && exceeds(expected.abs(), range)
                    && !number(node, "reading_v")
                        .is_some_and(|reading| exceeds(reading.abs(), range))
                {
                    issues.push(meter_issue(
                        node,
                        format!("/nodes/{index}/props/range_v"),
                        expected.abs(),
                        range,
                        "V",
                        "range_v",
                    ));
                }
                if let Some(reading) = number(node, "reading_v") {
                    let already_out_of_range =
                        number(node, "range_v").is_some_and(|range| exceeds(reading.abs(), range));
                    if !already_out_of_range && !close(reading, expected) {
                        issues.push(reading_issue(
                            node,
                            index,
                            "reading_v",
                            reading,
                            expected,
                            "V",
                            "Voltmeter",
                        ));
                    }
                }
            }
            _ => {}
        }
    }
}

fn is_diode(node: &Node) -> bool {
    matches!(node.kind.as_str(), "diode" | "led")
}

fn forward_diodes(tree: &Tree, spec: &DiagramSpec, out: &mut Vec<usize>) {
    match tree {
        Tree::Part(index, entry) => {
            if *entry == 0 && is_diode(&spec.nodes[*index]) {
                out.push(*index);
            }
        }
        Tree::Series(items) | Tree::Parallel(items) => {
            for item in items {
                forward_diodes(item, spec, out);
            }
        }
    }
}

fn direct_limiter(tree: &Tree, spec: &DiagramSpec) -> bool {
    let Tree::Part(index, _) = tree else {
        return false;
    };
    let node = &spec.nodes[*index];
    match node.kind.as_str() {
        // Even an unspecified resistor or lamp is a real resistive load. Ideal
        // inductors, closed switches and zero-resistance parts are not.
        "resistor" | "lamp" => number(node, "resistance_ohm").is_none_or(|r| r > EPSILON),
        "inductor" => number(node, "resistance_ohm").is_some_and(|r| r > EPSILON),
        "ammeter" => number(node, "internal_resistance_ohm").is_some_and(|r| r > EPSILON),
        _ => false,
    }
}

fn branch_limiter(tree: &Tree, spec: &DiagramSpec) -> bool {
    match tree {
        Tree::Series(items) => items.iter().any(|item| direct_limiter(item, spec)),
        item => direct_limiter(item, spec),
    }
}

fn walk_diodes(
    tree: &Tree,
    inherited_limiter: bool,
    spec: &DiagramSpec,
    missing: &mut Vec<usize>,
    shared: &mut Vec<Vec<usize>>,
) {
    match tree {
        Tree::Part(index, entry) => {
            if !inherited_limiter && *entry == 0 && is_diode(&spec.nodes[*index]) {
                missing.push(*index);
            }
        }
        Tree::Series(items) => {
            let limited = inherited_limiter || items.iter().any(|item| direct_limiter(item, spec));
            for item in items {
                walk_diodes(item, limited, spec, missing, shared);
            }
        }
        Tree::Parallel(items) => {
            let vulnerable: Vec<Vec<usize>> = items
                .iter()
                .filter_map(|branch| {
                    if branch_limiter(branch, spec) {
                        return None;
                    }
                    let mut diodes = Vec::new();
                    forward_diodes(branch, spec, &mut diodes);
                    (!diodes.is_empty()).then_some(diodes)
                })
                .collect();
            if vulnerable.len() >= 2 {
                shared.push(
                    vulnerable
                        .iter()
                        .take(2)
                        .flat_map(|branch| branch.iter().copied())
                        .collect(),
                );
            } else if let Some(branch) = vulnerable.first()
                && !inherited_limiter
            {
                missing.extend(branch.iter().copied());
            }
            for item in items {
                walk_diodes(item, inherited_limiter, spec, missing, shared);
            }
        }
    }
}

fn check_diode_protection(spec: &DiagramSpec, tree: &Tree, issues: &mut Vec<Issue>) {
    let mut missing = Vec::new();
    let mut shared = Vec::new();
    walk_diodes(tree, false, spec, &mut missing, &mut shared);
    missing.sort_unstable();
    missing.dedup();
    let unbalanced: BTreeSet<_> = shared.iter().flatten().copied().collect();
    missing.retain(|index| !unbalanced.contains(index));
    for group in shared {
        let first = group[0];
        let names: Vec<_> = group
            .iter()
            .map(|&index| format!("'{}'", spec.nodes[index].id))
            .collect();
        issues.push(issue(
            "unbalanced_parallel_diodes",
            format!("/nodes/{first}"),
            format!(
                "Parallel diodes or LEDs {} do not have separate current-limiting parts.",
                names.join(" and ")
            ),
            "Give each parallel diode or LED branch its own series resistor so forward-voltage differences cannot make one part take most of the current.",
        ));
    }
    for first in missing {
        let node = &spec.nodes[first];
        issues.push(issue(
            "missing_current_limit",
            format!("/nodes/{first}"),
            format!(
                "{} '{}' has no series current-limiting part in its forward path.",
                if node.kind == "led" { "LED" } else { "Diode" },
                node.id
            ),
            "Add a resistor in series with it, or use a supply designed for constant-current drive.",
        ));
    }
}

pub(super) fn check(spec: &DiagramSpec, issues: &mut Vec<Issue>) {
    check_stated_meter_ranges(spec, issues);
    match solve(spec, issues) {
        OperatingPoint::Incomplete => {}
        OperatingPoint::Short { battery } => {
            let id = &spec.nodes[battery].id;
            issues.push(issue(
                "short_circuit",
                format!("/nodes/{battery}"),
                format!(
                    "Battery '{id}' is shorted by a path with no resistance in DC steady state."
                ),
                "Add a resistor or another current-limiting part in series, or open the switch.",
            ));
        }
        OperatingPoint::Complete { analysis, circuit } => {
            check_ratings(spec, &analysis, issues);
            check_meters(spec, &analysis, &circuit, issues);
        }
    }
}
