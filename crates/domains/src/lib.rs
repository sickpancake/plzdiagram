use std::sync::LazyLock;

use plzdiagram_core::{
    Component, DiagramSpec, Domain, Issue, ResolvedLayout, validate_with_catalog,
};

pub mod electrical;
pub mod flowchart;
mod input;
pub mod math;
pub mod svg;

pub struct Builtin {
    pub id: &'static str,
    pub engine: Option<&'static dyn Domain>,
}

pub const BUILTINS: [Builtin; 3] = [flowchart::DOMAIN, electrical::DOMAIN, math::DOMAIN];

struct Engine {
    id: &'static str,
    catalog: &'static LazyLock<Vec<Component>>,
    checks: fn(&DiagramSpec, &mut Vec<Issue>),
    layout: fn(&DiagramSpec) -> Result<ResolvedLayout, Vec<Issue>>,
}

impl Engine {
    const fn builtin(&'static self) -> Builtin {
        Builtin {
            id: self.id,
            engine: Some(self),
        }
    }

    fn check_domain(&self, spec: &DiagramSpec) -> Result<(), Vec<Issue>> {
        if spec.domain == self.id {
            return Ok(());
        }
        Err(vec![input::issue(
            "domain_mismatch",
            "/domain".into(),
            format!(
                "The '{}' engine received a '{}' diagram.",
                self.id, spec.domain
            ),
            format!(
                "Use a '{}' spec or select a matching engine from BUILTINS.",
                self.id
            ),
        )])
    }
}

impl Domain for Engine {
    fn catalog(&self) -> &[Component] {
        self.catalog.as_slice()
    }

    fn validate(&self, spec: &DiagramSpec) -> Vec<Issue> {
        if let Err(issues) = self.check_domain(spec) {
            return issues;
        }
        let mut issues = validate_with_catalog(spec, Some(self.catalog()));
        (self.checks)(spec, &mut issues);
        issues
    }

    fn layout(&self, spec: &DiagramSpec) -> Result<ResolvedLayout, Vec<Issue>> {
        self.check_domain(spec)?;
        (self.layout)(spec)
    }
}

fn engine(id: &str) -> Option<&'static dyn Domain> {
    BUILTINS.iter().find(|domain| domain.id == id)?.engine
}

fn unsupported_domain(domain: &str) -> Issue {
    Issue {
        code: "unsupported_domain",
        path: "/domain".into(),
        message: format!("No renderer for '{domain}'."),
        hint: format!(
            "Use a domain that has a renderer: {}, {}.",
            electrical::DOMAIN.id,
            flowchart::DOMAIN.id
        ),
    }
}

/// Resolve a spec with the layout for its built-in domain.
pub fn resolve_layout(spec: &DiagramSpec) -> Result<ResolvedLayout, Vec<Issue>> {
    engine(&spec.domain)
        .ok_or_else(|| vec![unsupported_domain(&spec.domain)])?
        .layout(spec)
}

/// Render a spec using the built-in layout and report paths relative to the input.
pub fn render_svg(spec: &DiagramSpec) -> Result<Vec<u8>, Vec<Issue>> {
    render_svg_with_options(spec, crate::svg::DrawingOptions::default())
}

/// Render a spec with presentation options and report paths relative to the input.
pub fn render_svg_with_options(
    spec: &DiagramSpec,
    options: crate::svg::DrawingOptions<'_>,
) -> Result<Vec<u8>, Vec<Issue>> {
    let resolved = resolve_layout(spec)?;
    match spec.domain.as_str() {
        domain if domain == electrical::DOMAIN.id => electrical::svg::draw_with_options(
            &resolved,
            &crate::svg::Canvas::default(),
            0.0,
            options,
        ),
        domain if domain == flowchart::DOMAIN.id => flowchart::svg::draw_with_options(
            &resolved,
            &crate::svg::Canvas::default(),
            0.0,
            options,
        ),
        domain => return Err(vec![unsupported_domain(domain)]),
    }
    .map(String::into_bytes)
    .map_err(|mut issue| {
        if let Some(path) = issue.path.strip_prefix("/spec/") {
            issue.path = format!("/{path}");
        }
        vec![issue]
    })
}

/// Check a specification against its built-in port definitions, if available.
pub fn validate(spec: &DiagramSpec) -> Vec<Issue> {
    match engine(&spec.domain) {
        Some(engine) => engine.validate(spec),
        None => plzdiagram_core::validate(spec),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registered_engines_match_the_shared_entry_points() {
        assert_eq!(
            BUILTINS.map(|domain| domain.id),
            ["flowchart", "electrical", "math"]
        );
        assert!(math::DOMAIN.engine.is_none());
        for (builtin, example, kind) in [
            (
                flowchart::DOMAIN,
                include_str!("../../../examples/flowchart/review-loop.json"),
                "decision",
            ),
            (
                electrical::DOMAIN,
                include_str!("../../../examples/electrical/series-loop.json"),
                "battery",
            ),
        ] {
            let engine = builtin.engine.unwrap();
            assert!(
                engine
                    .catalog()
                    .iter()
                    .any(|component| component.kind == kind)
            );
            let mut spec: DiagramSpec = serde_json::from_str(example).unwrap();
            assert!(engine.validate(&spec).is_empty());
            assert_eq!(
                serde_json::to_value(engine.layout(&spec).unwrap()).unwrap(),
                serde_json::to_value(resolve_layout(&spec).unwrap()).unwrap()
            );
            spec.edges[0].to = "missing".into();
            assert_eq!(engine.validate(&spec)[0].code, "unknown_node");
            assert_eq!(engine.layout(&spec).unwrap_err()[0].path, "/edges/0/to");
            spec.domain = "math".into();
            for issue in [engine.validate(&spec), engine.layout(&spec).unwrap_err()] {
                assert_eq!(issue[0].path, "/domain");
                assert!(issue[0].hint.contains(builtin.id));
            }
        }
    }

    #[test]
    fn nominal_diagnostics_do_not_block_the_registered_layout() {
        let mut spec: DiagramSpec =
            serde_json::from_str(include_str!("../../../examples/electrical/meters.json")).unwrap();
        spec.nodes[1].props.insert("reading_a".into(), 0.into());
        let engine = electrical::DOMAIN.engine.unwrap();
        assert_eq!(engine.validate(&spec)[0].code, "incorrect_reading");
        assert!(engine.layout(&spec).is_ok());
    }

    #[test]
    fn unregistered_domains_keep_structural_validation() {
        let mut spec: DiagramSpec =
            serde_json::from_str(include_str!("../../../examples/hello.json")).unwrap();
        for name in ["example", "math"] {
            spec.domain = name.into();
            assert!(validate(&spec).is_empty());
            assert_eq!(
                resolve_layout(&spec).unwrap_err()[0].code,
                "unsupported_domain"
            );
        }
        spec.edges[0].from = "missing".into();
        assert_eq!(validate(&spec)[0].path, "/edges/0/from");
    }
}
