//! Flowchart input checks. Layout and drawing are deterministic and domain-local.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use plzdiagram_core::{Component, DiagramSpec};

use crate::input::{closest_kind, issue, valid_id};
use crate::{Builtin, Engine};

pub mod layout;
pub mod svg;

pub const DOMAIN: Builtin = ENGINE.builtin();

static ENGINE: Engine = Engine {
    id: "flowchart",
    catalog: &CATALOG,
    checks: validate,
    layout: layout::layout,
};

pub const ID_PATTERN: &str = "^[A-Za-z0-9_-]+$";
pub const KINDS: [&str; 4] = ["start", "process", "decision", "end"];

/// Port view for the shared core validator. Flowchart edges use whole nodes.
pub static CATALOG: LazyLock<Vec<Component>> = LazyLock::new(|| {
    KINDS
        .iter()
        .map(|kind| Component {
            kind: (*kind).into(),
            ports: Vec::new(),
        })
        .collect()
});

fn endpoint_id(endpoint: &str) -> &str {
    endpoint.split('.').next().unwrap_or_default()
}

pub(super) fn validate(spec: &DiagramSpec, issues: &mut Vec<plzdiagram_core::Issue>) {
    let mut kinds = BTreeMap::new();
    for (index, node) in spec.nodes.iter().enumerate() {
        // Only ambiguous IDs lack a kind. Other transitions can be repaired independently.
        kinds
            .entry(node.id.as_str())
            .and_modify(|kind| *kind = None)
            .or_insert(Some(node.kind.as_str()));
        if !valid_id(&node.id) {
            issues.push(issue(
                "invalid_id",
                format!("/nodes/{index}/id"),
                format!("Invalid flowchart ID '{}'.", node.id),
                "Use one or more ASCII letters, digits, underscores or hyphens.",
            ));
        }
        if !KINDS.contains(&node.kind.as_str()) {
            let kinds = KINDS.join(", ");
            let hint = match closest_kind(&node.kind, KINDS) {
                Some(kind) => format!("Did you mean '{kind}'? Otherwise choose one of {kinds}."),
                None => format!("Choose one of {kinds}."),
            };
            issues.push(issue(
                "unknown_component",
                format!("/nodes/{index}/type"),
                format!("Unknown flowchart node type '{}'.", node.kind),
                hint,
            ));
        }
        for key in node.props.keys() {
            let escaped = key.replace('~', "~0").replace('/', "~1");
            issues.push(issue(
                "unknown_property",
                format!("/nodes/{index}/props/{escaped}"),
                format!("'{}' does not accept flowchart properties.", node.kind),
                "Remove it. Flowchart nodes use id, type and label only.",
            ));
        }
    }

    let kind = |id: &str| kinds.get(id).copied().flatten();
    let mut branch_labels: BTreeMap<(&str, &str), usize> = BTreeMap::new();
    for (index, edge) in spec.edges.iter().enumerate() {
        let from = edge.from.as_str();
        let to = edge.to.as_str();
        if kind(from) == Some("end") {
            issues.push(issue(
                "invalid_transition",
                format!("/edges/{index}/from"),
                format!("End node '{from}' cannot have an outgoing transition."),
                "Connect from a start, process or decision node, or change this node's type.",
            ));
        }
        if kind(to) == Some("start") {
            issues.push(issue(
                "invalid_transition",
                format!("/edges/{index}/to"),
                format!("Start node '{to}' cannot have an incoming transition."),
                "Connect to a process, decision or end node, or change this node's type.",
            ));
        }
        if kind(from) == Some("decision")
            && let Some(label) = edge
                .label
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
        {
            if let Some(first) = branch_labels.get(&(from, label)) {
                issues.push(issue(
                    "duplicate_branch_label",
                    format!("/edges/{index}/label"),
                    format!(
                        "Decision node '{from}' already has an outgoing transition labelled '{label}' at /edges/{first}/label."
                    ),
                    "Use a distinct label for each branch, such as 'yes' and 'no'.",
                ));
            } else {
                branch_labels.insert((from, label), index);
            }
        }
    }
}
