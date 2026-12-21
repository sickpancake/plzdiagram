use plzdiagram_core::DiagramSpec;
use plzdiagram_domains::{resolve_layout, validate};
use plzdiagram_export::{ExportError, ExportFormat, ExportOptions, Exporter};
use pyo3::{exceptions::PyValueError, prelude::*, types::PyBytes};

type Diagnostic = (&'static str, String, String, String);

fn parse(data: &[u8]) -> PyResult<DiagramSpec> {
    serde_json::from_slice(data).map_err(|error| {
        let hint = if error.is_data() {
            "Check the field names and value types against spec.schema.json."
        } else {
            "Correct the JSON syntax at the reported line and column."
        };
        PyValueError::new_err(format!("{error}. {hint}"))
    })
}

#[pyfunction]
fn validate_json(text: &str) -> PyResult<Vec<Diagnostic>> {
    let spec = parse(text.as_bytes())?;
    Ok(validate(&spec)
        .into_iter()
        .map(|issue| (issue.code, issue.path, issue.message, issue.hint))
        .collect())
}

/// Keep CLI input and output as bytes across the Python boundary.
#[pyfunction(signature = (data, render, format=None))]
fn process_json<'py>(
    py: Python<'py>,
    data: &[u8],
    render: bool,
    format: Option<&str>,
) -> PyResult<(bool, Bound<'py, PyBytes>)> {
    let spec = parse(data)?;
    let issues = if render {
        let format: ExportFormat = format
            .unwrap_or("svg")
            .parse()
            .map_err(PyValueError::new_err)?;
        match resolve_layout(&spec) {
            Ok(layout) => match ExportOptions::default().export(&layout, format) {
                Ok(bytes) => return Ok((true, PyBytes::new(py, &bytes))),
                Err(ExportError::Diagram(mut issue)) => {
                    if let Some(path) = issue.path.strip_prefix("/spec/") {
                        issue.path = format!("/{path}");
                    }
                    vec![issue]
                }
                Err(error) => return Err(PyValueError::new_err(error.to_string())),
            },
            Err(issues) => issues,
        }
    } else {
        validate(&spec)
    };
    let json = serde_json::to_vec(&issues).expect("issues serialize");
    Ok((issues.is_empty(), PyBytes::new(py, &json)))
}

#[pymodule]
fn _native(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(process_json, m)?)?;
    m.add_function(wrap_pyfunction!(validate_json, m)?)
}
