//! Electrical input checks. Layout is still independent of validation.
pub mod catalog;
mod physics;
pub use physics::{
    NominalOperatingPoint, NominalPartValues, NominalStatus, nominal_operating_point,
};
mod topology;
pub use catalog::CATALOG;
use plzdiagram_core::{DiagramSpec, Issue, Node};
use serde_json::Value;
use std::collections::BTreeSet;

use crate::Builtin;
use catalog::{Argument, PARTS, Part};

pub mod layout;
pub mod svg;

pub const DOMAIN: Builtin = Builtin {
    id: "electrical",
    engine: None,
};

pub const ID_PATTERN: &str = "^[A-Za-z0-9_-]+$";
pub const ENDPOINT_PATTERN: &str = r"^[A-Za-z0-9_-]+(\.[A-Za-z0-9_-]+)?$";

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

fn issue(
    code: &'static str,
    path: String,
    message: impl Into<String>,
    hint: impl Into<String>,
) -> Issue {
    Issue {
        code,
        path,
        message: message.into(),
        hint: hint.into(),
    }
}

pub(super) fn engineering_text(value: f64, unit: &str) -> String {
    let (scale, prefix) = match value.abs() {
        0.0 => (1., ""),
        n if n >= 1e6 => (1e6, "M"),
        n if n >= 1e3 => (1e3, "k"),
        n if n >= 1. => (1., ""),
        n if n >= 1e-3 => (1e-3, "m"),
        n if n >= 1e-6 => (1e-6, "µ"),
        n if n >= 1e-9 => (1e-9, "n"),
        n if n >= 1e-12 => (1e-12, "p"),
        _ => return format!("{value:e} {unit}"),
    };
    let number = format!("{:.6}", value / scale);
    format!(
        "{} {prefix}{unit}",
        number.trim_end_matches('0').trim_end_matches('.')
    )
}

pub(super) fn validate(spec: &DiagramSpec, issues: &mut Vec<Issue>) {
    validate_checks(spec, issues, true);
}

/// Validation needed before geometry, excluding nominal physics plausibility checks.
pub(super) fn validate_structure(spec: &DiagramSpec, issues: &mut Vec<Issue>) {
    validate_checks(spec, issues, false);
}

fn validate_checks(spec: &DiagramSpec, issues: &mut Vec<Issue>, include_physics: bool) {
    for (index, node) in spec.nodes.iter().enumerate() {
        if !valid_id(&node.id) {
            issues.push(issue(
                "invalid_id",
                format!("/nodes/{index}/id"),
                format!("Invalid electrical ID '{}'.", node.id),
                "Use one or more ASCII letters, digits, underscores or hyphens.",
            ));
        }
        if let Some(part) = PARTS.iter().find(|p| p.kind == node.kind) {
            check_props(index, node, part, issues);
        } else {
            let kinds = PARTS.iter().map(|p| p.kind).collect::<Vec<_>>().join(", ");
            let hint = match closest_kind(&node.kind) {
                Some(kind) => format!("Did you mean '{kind}'? Otherwise choose one of {kinds}."),
                None => format!("Choose one of {kinds}."),
            };
            issues.push(issue(
                "unknown_component",
                format!("/nodes/{index}/type"),
                format!("Unknown component '{}'.", node.kind),
                hint,
            ));
        }
    }
    if issues.is_empty() {
        topology::check(spec, issues);
    }
    if include_physics && issues.is_empty() {
        physics::check(spec, issues);
    }
}

/// The catalog type within two edits of `kind`, ignoring case, if exactly one is closest.
fn closest_kind(kind: &str) -> Option<&'static str> {
    let kind = kind.to_ascii_lowercase();
    let mut best: Option<(usize, &'static str)> = None;
    let mut tied = false;
    for part in PARTS {
        let distance = edit_distance(&kind, part.kind);
        match best {
            Some((d, _)) if distance > d => {}
            Some((d, _)) if distance == d => tied = true,
            _ => {
                best = Some((distance, part.kind));
                tied = false;
            }
        }
    }
    best.filter(|&(d, _)| d <= 2 && !tied).map(|(_, kind)| kind)
}

/// Levenshtein distance over characters.
fn edit_distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, &cb) in b.iter().enumerate() {
            let above = row[j + 1];
            row[j + 1] = (above + 1)
                .min(row[j] + 1)
                .min(diagonal + usize::from(ca != cb));
            diagonal = above;
        }
    }
    row[b.len()]
}

fn check_props(index: usize, node: &Node, part: &Part, issues: &mut Vec<Issue>) {
    let base = format!("/nodes/{index}/props");
    for key in node.props.keys() {
        if !part.props.iter().any(|(name, _)| *name == key) {
            let escaped = key.replace('~', "~0").replace('/', "~1");
            let allowed = part.props.iter().map(|(name, _)| *name).collect::<Vec<_>>();
            let hint = if allowed.is_empty() {
                "Remove it.".into()
            } else {
                format!("Use {} or remove it.", allowed.join(", "))
            };
            issues.push(issue(
                "unknown_property",
                format!("{base}/{escaped}"),
                format!("'{}' does not accept '{key}'.", node.kind),
                hint,
            ));
        }
    }
    for &(name, arg) in part.props {
        let path = format!("{base}/{name}");
        let Some(value) = node.props.get(name) else {
            if matches!(arg, Argument::Across) {
                issues.push(issue(
                    "missing_property",
                    path,
                    format!("Missing required property '{name}'."),
                    arg.hint(),
                ));
            }
            continue;
        };
        if matches!(arg, Argument::Across)
            && let Some(items) = value.as_array().filter(|items| !items.is_empty())
        {
            let mut seen = BTreeSet::new();
            for (i, item) in items.iter().enumerate() {
                if !item.as_str().is_some_and(|s| valid_id(s) && seen.insert(s)) {
                    issues.push(issue(
                        "invalid_property",
                        format!("{path}/{i}"),
                        "Expected a distinct component ID.",
                        arg.hint(),
                    ));
                }
            }
        } else if !arg.accepts(value) {
            issues.push(issue(
                "invalid_property",
                path,
                format!("Invalid value for '{name}'."),
                arg.hint(),
            ));
        }
    }
}

impl Argument {
    fn accepts(self, value: &Value) -> bool {
        match self {
            Self::Number => value.is_number(),
            Self::Positive => value.as_f64().is_some_and(|n| n > 0.0),
            Self::NonNegative => value.as_f64().is_some_and(|n| n >= 0.0),
            Self::Count => value.as_f64().is_some_and(|n| n >= 1.0 && n.fract() == 0.0),
            Self::Fraction => value.as_f64().is_some_and(|n| (0.0..=1.0).contains(&n)),
            Self::Choice(choices) => value.as_str().is_some_and(|s| choices.contains(&s)),
            Self::Across => false, // Lists get per-item checks above.
        }
    }

    fn hint(self) -> String {
        match self {
            Self::Number => "Supply a number in the indicated unit.",
            Self::Positive => "Supply a number greater than zero.",
            Self::NonNegative => "Supply a number greater than or equal to zero.",
            Self::Count => "Supply a positive integer.",
            Self::Fraction => "Supply a fraction between 0 and 1 inclusive.",
            Self::Choice(choices) => return format!("Choose one of {}.", choices.join(", ")),
            Self::Across => "List distinct component IDs along the measured path from the positive probe to the negative probe, e.g. [\"R1\"].",
        }.into()
    }
}

const LABEL_FONT: f64 = 10.0;
const LABEL_GAP: f64 = 4.0;

fn label_width(text: &str) -> f64 {
    text.chars().count() as f64 * LABEL_FONT
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn misspelled_types_suggest_the_closest_part() {
        assert_eq!(closest_kind("resister"), Some("resistor"));
        assert_eq!(closest_kind("Battery"), Some("battery"));
        assert_eq!(closest_kind("bulb"), None);
        assert_eq!(edit_distance("", "led"), 3);
        assert_eq!(edit_distance("lamp", "lamp"), 0);
    }
}
