use plzdiagram_core::{DiagramSpec, Issue, validate_with_catalog};

pub mod electrical;
pub mod flowchart;
pub mod math;
pub mod svg;

pub struct Builtin {
    pub id: &'static str,
    pub engine: Option<&'static dyn plzdiagram_core::Domain>,
}

pub const BUILTINS: [Builtin; 3] = [flowchart::DOMAIN, electrical::DOMAIN, math::DOMAIN];

/// Render a spec using the built-in layout and report paths relative to the input.
pub fn render_svg(spec: &DiagramSpec) -> Result<Vec<u8>, Vec<Issue>> {
    render_svg_with_options(spec, electrical::svg::DrawingOptions::default())
}

/// Render a spec with presentation options and report paths relative to the input.
pub fn render_svg_with_options(
    spec: &DiagramSpec,
    options: electrical::svg::DrawingOptions<'_>,
) -> Result<Vec<u8>, Vec<Issue>> {
    use electrical::{DOMAIN, layout::layout};

    if spec.domain != DOMAIN.id {
        return Err(vec![Issue {
            code: "unsupported_domain",
            path: "/domain".into(),
            message: format!(
                "render draws '{}' diagrams only, not '{}'.",
                DOMAIN.id, spec.domain
            ),
            hint: format!(
                "Set /domain to '{}' or use a domain that has a renderer.",
                DOMAIN.id
            ),
        }]);
    }
    let resolved = layout(spec)?;
    electrical::svg::draw_with_options(&resolved, &crate::svg::Canvas::default(), 0.0, options)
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
    let catalog = (spec.domain == electrical::DOMAIN.id).then(|| electrical::CATALOG.as_slice());
    let mut issues = validate_with_catalog(spec, catalog);
    if catalog.is_some() {
        electrical::validate(spec, &mut issues);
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
