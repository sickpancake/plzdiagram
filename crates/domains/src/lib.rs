use plzdiagram_core::{DiagramSpec, Issue, validate_with_catalog};

pub mod electrical;
pub mod flowchart;
mod input;
pub mod math;
pub mod svg;

pub struct Builtin {
    pub id: &'static str,
    pub engine: Option<&'static dyn plzdiagram_core::Domain>,
}

pub const BUILTINS: [Builtin; 3] = [flowchart::DOMAIN, electrical::DOMAIN, math::DOMAIN];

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
pub fn resolve_layout(spec: &DiagramSpec) -> Result<plzdiagram_core::ResolvedLayout, Vec<Issue>> {
    match spec.domain.as_str() {
        domain if domain == electrical::DOMAIN.id => electrical::layout::layout(spec),
        domain if domain == flowchart::DOMAIN.id => flowchart::layout::layout(spec),
        domain => Err(vec![unsupported_domain(domain)]),
    }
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
    let catalog = match spec.domain.as_str() {
        domain if domain == electrical::DOMAIN.id => Some(electrical::CATALOG.as_slice()),
        domain if domain == flowchart::DOMAIN.id => Some(flowchart::CATALOG.as_slice()),
        _ => None,
    };
    let mut issues = validate_with_catalog(spec, catalog);
    if spec.domain == electrical::DOMAIN.id {
        electrical::validate(spec, &mut issues);
    } else if spec.domain == flowchart::DOMAIN.id {
        flowchart::validate(spec, &mut issues);
    }
    issues
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn planned_domains_are_distinct_and_have_no_engine_yet() {
        assert_eq!(
            BUILTINS.map(|domain| domain.id),
            ["flowchart", "electrical", "math"]
        );
        assert!(BUILTINS.iter().all(|domain| domain.engine.is_none()));
    }
}
