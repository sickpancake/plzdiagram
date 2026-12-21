#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use plzdiagram_core::{DiagramSpec, ExportFormat, Issue, ResolvedLayout};
use plzdiagram_domains::electrical::{NominalStatus, nominal_operating_point};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use tauri_plugin_dialog::DialogExt;

#[derive(Debug, Serialize)]
struct CommandError {
    code: &'static str,
    message: String,
    issues: Vec<Issue>,
}

impl CommandError {
    fn parse(error: serde_json::Error) -> Self {
        Self {
            code: "invalid_json",
            message: format!("The diagram JSON is not a complete spec: {error}."),
            issues: Vec::new(),
        }
    }

    fn issues(action: &str, issues: Vec<Issue>) -> Self {
        let count = issues.len();
        Self {
            code: "diagram_issues",
            message: format!("Cannot {action}: the diagram has {count} issue(s)."),
            issues,
        }
    }
}

fn parse_spec(source: &str) -> Result<DiagramSpec, CommandError> {
    serde_json::from_str(source).map_err(CommandError::parse)
}

#[tauri::command]
fn validate_spec(source: &str) -> Result<Vec<Issue>, CommandError> {
    let spec = parse_spec(source)?;
    Ok(plzdiagram_domains::validate(&spec))
}

#[tauri::command]
fn render_svg(source: &str, options: Option<DrawingSettings>) -> Result<String, CommandError> {
    let spec = parse_spec(source)?;
    let bytes = plzdiagram_domains::render_svg_with_options(&spec, drawing_options(options))
        .map_err(|issues| CommandError::issues("render", issues))?;
    String::from_utf8(bytes).map_err(|error| CommandError {
        code: "invalid_svg",
        message: format!("The renderer produced invalid UTF-8: {error}."),
        issues: Vec::new(),
    })
}

#[tauri::command]
fn resolve_layout(source: &str) -> Result<ResolvedLayout, CommandError> {
    let spec = parse_spec(source)?;
    plzdiagram_domains::resolve_layout(&spec)
        .map_err(|issues| CommandError::issues("resolve the layout", issues))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SpecFile {
    path: String,
    source: String,
}

fn command_error(code: &'static str, message: impl Into<String>) -> CommandError {
    CommandError {
        code,
        message: message.into(),
        issues: Vec::new(),
    }
}

fn export_file_name(spec: &DiagramSpec, extension: &str) -> String {
    let mut slug = String::new();
    for character in spec.title.as_deref().unwrap_or_default().trim().chars() {
        if character.is_ascii_alphanumeric() {
            slug.push(character.to_ascii_lowercase());
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug = slug.trim_matches('-');
    let fallback = if spec.domain == "electrical" {
        "circuit"
    } else {
        "diagram"
    };
    format!(
        "{}.{}",
        if slug.is_empty() { fallback } else { slug },
        extension
    )
}

fn ensure_export_extension(mut path: PathBuf, extension: &str) -> PathBuf {
    let suffix = format!(".{extension}");
    let final_extension = extension.rsplit('.').next().unwrap_or(extension);
    let has_extension = path
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| {
            name.to_ascii_lowercase()
                .ends_with(&format!(".{final_extension}"))
        });
    if has_extension {
        return path;
    }
    let mut name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    name.push_str(&suffix);
    path.set_file_name(name);
    path
}

fn write_export(
    app: &tauri::AppHandle,
    spec: &DiagramSpec,
    extension: &str,
    bytes: &[u8],
) -> Result<Option<String>, CommandError> {
    let Some(file) = app
        .dialog()
        .file()
        .add_filter(
            "Export",
            &[extension.rsplit('.').next().unwrap_or(extension)],
        )
        .set_file_name(export_file_name(spec, extension))
        .blocking_save_file()
    else {
        return Ok(None);
    };
    let path = file.into_path().map_err(|error| {
        command_error(
            "export_failed",
            format!("Cannot use the selected file: {error}."),
        )
    })?;
    let path = ensure_export_extension(path, extension);
    std::fs::write(&path, bytes).map_err(|error| {
        command_error(
            "export_failed",
            format!("Cannot write {}: {error}.", path.display()),
        )
    })?;
    Ok(Some(path.display().to_string()))
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct DrawingSettings {
    measurements: bool,
    show_title: bool,
    high_contrast: bool,
    large_text: bool,
}

fn drawing_options(options: Option<DrawingSettings>) -> plzdiagram_export::DrawingOptions<'static> {
    let options = options.unwrap_or_default();
    plzdiagram_export::DrawingOptions {
        show_measurements: options.measurements,
        show_title: options.show_title,
        high_contrast: options.high_contrast,
        large_text: options.large_text,
        ..Default::default()
    }
}

#[tauri::command]
async fn export_svg(
    app: tauri::AppHandle,
    source: String,
    options: Option<DrawingSettings>,
) -> Result<Option<String>, CommandError> {
    let spec = parse_spec(&source)?;
    let layout = resolve_layout(&source)?;
    let svg = plzdiagram_export::ExportOptions::default()
        .export_with_options(&layout, ExportFormat::Svg, drawing_options(options))
        .map_err(|error| command_error("export_failed", error.to_string()))?;
    write_export(&app, &spec, "svg", &svg)
}

#[tauri::command]
async fn open_spec_file(app: tauri::AppHandle) -> Result<Option<SpecFile>, CommandError> {
    let Some(file) = app
        .dialog()
        .file()
        .add_filter("plzdiagram spec", &["json"])
        .blocking_pick_file()
    else {
        return Ok(None);
    };
    let path = file.into_path().map_err(|error| {
        command_error(
            "open_failed",
            format!("Cannot use the selected file: {error}."),
        )
    })?;
    read_spec_path(path).map(Some)
}

fn read_spec_path(path: PathBuf) -> Result<SpecFile, CommandError> {
    let source = std::fs::read_to_string(&path).map_err(|error| {
        command_error(
            "open_failed",
            format!("Cannot read {}: {error}.", path.display()),
        )
    })?;
    Ok(SpecFile {
        path: path.display().to_string(),
        source,
    })
}

#[tauri::command]
fn open_spec_path(path: String) -> Result<SpecFile, CommandError> {
    read_spec_path(PathBuf::from(path))
}

#[tauri::command]
async fn save_spec_file(
    app: tauri::AppHandle,
    source: String,
    path: Option<String>,
) -> Result<Option<String>, CommandError> {
    let path = if let Some(path) = path {
        PathBuf::from(path)
    } else {
        let Some(file) = app
            .dialog()
            .file()
            .add_filter("plzdiagram spec", &["json"])
            .set_file_name("diagram.spec.json")
            .blocking_save_file()
        else {
            return Ok(None);
        };
        file.into_path().map_err(|error| {
            command_error(
                "save_failed",
                format!("Cannot use the selected file: {error}."),
            )
        })?
    };
    std::fs::write(&path, source).map_err(|error| {
        command_error(
            "save_failed",
            format!("Cannot write {}: {error}.", path.display()),
        )
    })?;
    Ok(Some(path.display().to_string()))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct OperatingPartValues {
    id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    voltage_v: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    current_a: Option<f64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct OperatingPointValues {
    status: &'static str,
    parts: Vec<OperatingPartValues>,
    wire_voltages: Vec<Option<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    load_resistance_ohm: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    supplied_power_w: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    absorbed_power_w: Option<f64>,
}

#[tauri::command]
fn operating_point(source: &str) -> Result<OperatingPointValues, CommandError> {
    let spec = parse_spec(source)?;
    let point = nominal_operating_point(&spec);
    let status = match point.status {
        NominalStatus::Incomplete => "incomplete",
        NominalStatus::Short => "short",
        NominalStatus::Complete => "complete",
    };
    let parts = point
        .parts
        .iter()
        .filter_map(|part| {
            spec.nodes.get(part.index).map(|node| OperatingPartValues {
                id: node.id.clone(),
                voltage_v: part.voltage_v,
                current_a: part.current_a,
            })
        })
        .collect();
    let mut supplied_power_w = 0.0;
    let mut absorbed_power_w = 0.0;
    if point.status == NominalStatus::Complete {
        for part in &point.parts {
            if let (Some(voltage), Some(current)) = (part.voltage_v, part.current_a) {
                let power = voltage * current;
                if power < 0.0 {
                    let battery = spec
                        .nodes
                        .get(part.index)
                        .filter(|node| node.kind == "battery");
                    if let Some(node) = battery
                        && let Some(source_voltage) =
                            node.props.get("voltage_v").and_then(|value| value.as_f64())
                    {
                        let current = current.abs();
                        let internal = node
                            .props
                            .get("internal_resistance_ohm")
                            .and_then(|value| value.as_f64())
                            .unwrap_or(0.0);
                        supplied_power_w += source_voltage * current;
                        absorbed_power_w += current * current * internal;
                        continue;
                    }
                    supplied_power_w -= power;
                } else {
                    absorbed_power_w += power;
                }
            }
        }
    }
    let power =
        (point.status == NominalStatus::Complete).then_some((supplied_power_w, absorbed_power_w));
    Ok(OperatingPointValues {
        status,
        parts,
        wire_voltages: point.wire_voltages,
        load_resistance_ohm: point.load_resistance_ohm,
        supplied_power_w: power.map(|(supplied, _)| supplied),
        absorbed_power_w: power.map(|(_, absorbed)| absorbed),
    })
}

#[tauri::command]
async fn export_pdf(
    app: tauri::AppHandle,
    source: String,
    options: Option<DrawingSettings>,
) -> Result<Option<String>, CommandError> {
    let spec = parse_spec(&source)?;
    let layout = resolve_layout(&source)?;
    let bytes = plzdiagram_export::ExportOptions::default()
        .export_with_options(&layout, ExportFormat::Pdf, drawing_options(options))
        .map_err(|error| command_error("export_failed", error.to_string()))?;
    write_export(&app, &spec, "pdf", &bytes)
}

#[tauri::command]
async fn export_png(
    app: tauri::AppHandle,
    source: String,
    options: Option<DrawingSettings>,
) -> Result<Option<String>, CommandError> {
    let spec = parse_spec(&source)?;
    let layout = resolve_layout(&source)?;
    let bytes = plzdiagram_export::ExportOptions::default()
        .export_with_options(&layout, ExportFormat::Png, drawing_options(options))
        .map_err(|error| command_error("export_failed", error.to_string()))?;
    write_export(&app, &spec, "png", &bytes)
}

#[tauri::command]
async fn export_layout(
    app: tauri::AppHandle,
    source: String,
) -> Result<Option<String>, CommandError> {
    let spec = parse_spec(&source)?;
    let layout = resolve_layout(&source)?;
    let bytes = serde_json::to_vec_pretty(&layout).map_err(|error| {
        command_error(
            "export_failed",
            format!("Cannot encode the resolved layout as JSON: {error}."),
        )
    })?;
    write_export(&app, &spec, "layout.json", &bytes)
}

#[derive(Serialize)]
struct CatalogProperty {
    name: &'static str,
    argument: &'static str,
    choices: Vec<&'static str>,
}

#[derive(Serialize)]
struct CatalogPart {
    domain: &'static str,
    kind: &'static str,
    ports: Vec<&'static str>,
    properties: Vec<CatalogProperty>,
}

#[tauri::command]
fn list_catalog() -> Vec<CatalogPart> {
    use plzdiagram_domains::electrical::catalog::{Argument, PARTS};

    let electrical = PARTS.iter().map(|part| CatalogPart {
        domain: plzdiagram_domains::electrical::DOMAIN.id,
        kind: part.kind,
        ports: part.ports.to_vec(),
        properties: part
            .props
            .iter()
            .map(|(name, argument)| {
                let (argument, choices) = match *argument {
                    Argument::Number => ("number", Vec::new()),
                    Argument::Positive => ("positive", Vec::new()),
                    Argument::NonNegative => ("nonnegative", Vec::new()),
                    Argument::Count => ("count", Vec::new()),
                    Argument::Fraction => ("fraction", Vec::new()),
                    Argument::Choice(options) => ("choice", options.to_vec()),
                    Argument::Across => ("across", Vec::new()),
                };
                CatalogProperty {
                    name,
                    argument,
                    choices,
                }
            })
            .collect(),
    });
    let flowchart = plzdiagram_domains::flowchart::KINDS
        .iter()
        .map(|kind| CatalogPart {
            domain: plzdiagram_domains::flowchart::DOMAIN.id,
            kind,
            ports: Vec::new(),
            properties: Vec::new(),
        });
    electrical.chain(flowchart).collect()
}

#[derive(Serialize)]
struct Example {
    id: &'static str,
    title: &'static str,
    source: &'static str,
}

#[tauri::command]
fn list_examples() -> Vec<Example> {
    vec![
        Example {
            id: "series-loop",
            title: "Series LED",
            source: include_str!("../../../../examples/electrical/series-loop.json"),
        },
        Example {
            id: "parallel",
            title: "Parallel LEDs",
            source: include_str!("../../../../examples/electrical/parallel.json"),
        },
        Example {
            id: "parallel-resistors",
            title: "Parallel resistors",
            source: include_str!("../../../../examples/electrical/parallel-resistors.json"),
        },
        Example {
            id: "loaded-battery",
            title: "Loaded battery",
            source: include_str!("../../../../examples/electrical/loaded-battery.json"),
        },
        Example {
            id: "voltage-divider",
            title: "Voltage divider",
            source: include_str!("../../../../examples/electrical/voltage-divider.json"),
        },
        Example {
            id: "rc",
            title: "RC charging",
            source: include_str!("../../../../examples/electrical/rc.json"),
        },
        Example {
            id: "meters",
            title: "Ammeter and voltmeter",
            source: include_str!("../../../../examples/electrical/meters.json"),
        },
        Example {
            id: "flowchart-review-loop",
            title: "Flowchart review loop",
            source: include_str!("../../../../examples/flowchart/review-loop.json"),
        },
    ]
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            export_layout,
            export_pdf,
            export_png,
            export_svg,
            list_catalog,
            list_examples,
            open_spec_file,
            open_spec_path,
            operating_point,
            render_svg,
            resolve_layout,
            save_spec_file,
            validate_spec
        ])
        .run(tauri::generate_context!())
        .expect("could not start plzdiagram");
}

#[cfg(test)]
mod tests {
    use super::*;
    use plzdiagram_core::Exporter;

    #[test]
    fn open_spec_path_reads_a_json_file() {
        let path = std::env::temp_dir().join(format!(
            "plzdiagram-open-test-{}-{}.json",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::write(&path, "{\"domain\":\"electrical\"}").unwrap();
        let opened = open_spec_path(path.display().to_string()).unwrap();
        assert_eq!(opened.source, "{\"domain\":\"electrical\"}");
        assert_eq!(opened.path, path.display().to_string());
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn bundled_examples_validate_and_render() {
        for example in list_examples() {
            assert!(validate_spec(example.source).unwrap().is_empty());
            assert!(
                render_svg(example.source, None)
                    .unwrap()
                    .starts_with("<svg")
            );
            assert!(resolve_layout(example.source).is_ok());
        }
    }

    #[test]
    fn bundled_examples_export_png() {
        for example in list_examples() {
            let layout = resolve_layout(example.source).unwrap();
            let bytes = plzdiagram_export::ExportOptions::default()
                .export(&layout, ExportFormat::Png)
                .unwrap();
            assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
        }
    }

    #[test]
    fn bundled_examples_export_pdf() {
        for example in list_examples() {
            let layout = resolve_layout(example.source).unwrap();
            let bytes = plzdiagram_export::ExportOptions::default()
                .export(&layout, ExportFormat::Pdf)
                .unwrap();
            assert_eq!(&bytes[..4], b"%PDF");
        }
    }

    #[test]
    fn catalog_exposes_ports_properties_and_choices() {
        let catalog = list_catalog();
        let resistor = catalog.iter().find(|part| part.kind == "resistor").unwrap();
        assert_eq!(resistor.ports, ["a", "b"]);
        assert!(resistor.properties.iter().any(|property| {
            property.name == "resistance_ohm" && property.argument == "nonnegative"
        }));
        let led = catalog.iter().find(|part| part.kind == "led").unwrap();
        let color = led
            .properties
            .iter()
            .find(|property| property.name == "color")
            .unwrap();
        assert!(color.choices.contains(&"red"));
        let decision = catalog.iter().find(|part| part.kind == "decision").unwrap();
        assert_eq!(decision.domain, "flowchart");
        assert!(decision.ports.is_empty());
        assert!(decision.properties.is_empty());
    }

    #[test]
    fn operating_point_exposes_nominal_values_by_component_id() {
        let example = list_examples()
            .into_iter()
            .find(|example| example.id == "voltage-divider")
            .unwrap();
        let point = operating_point(example.source).unwrap();
        assert_eq!(point.status, "complete");
        let resistor = point.parts.iter().find(|part| part.id == "R1").unwrap();
        assert!((resistor.voltage_v.unwrap() - 3.0).abs() < 1e-9);
        assert!((resistor.current_a.unwrap() - 0.003).abs() < 1e-9);
        assert!((point.supplied_power_w.unwrap() - 0.018).abs() < 1e-9);
        assert!((point.absorbed_power_w.unwrap() - 0.018).abs() < 1e-9);
        assert_eq!(point.wire_voltages.len(), 5);
        assert!((point.wire_voltages[0].unwrap() - 6.0).abs() < 1e-9);
        assert_eq!(point.load_resistance_ohm, Some(2000.0));
    }

    #[test]
    fn loaded_battery_reports_terminal_voltage_and_external_load() {
        let example = list_examples()
            .into_iter()
            .find(|example| example.id == "loaded-battery")
            .unwrap();
        let point = operating_point(example.source).unwrap();
        assert_eq!(point.status, "complete");
        assert_eq!(point.load_resistance_ohm, Some(450.0));
        let battery = point.parts.iter().find(|part| part.id == "B1").unwrap();
        assert!((battery.voltage_v.unwrap() - 8.1).abs() < 1e-9);
        assert!((battery.current_a.unwrap() + 0.018).abs() < 1e-9);
    }

    #[test]
    fn loaded_battery_power_balance_includes_internal_loss() {
        let example = list_examples()
            .into_iter()
            .find(|example| example.id == "loaded-battery")
            .unwrap();
        let point = operating_point(example.source).unwrap();
        assert!((point.supplied_power_w.unwrap() - 0.162).abs() < 1e-9);
        assert!((point.absorbed_power_w.unwrap() - 0.162).abs() < 1e-9);
    }

    #[test]
    fn drawing_settings_reach_the_renderer() {
        let example = list_examples()
            .into_iter()
            .find(|example| example.id == "voltage-divider")
            .unwrap();
        let svg = render_svg(
            example.source,
            Some(DrawingSettings {
                show_title: true,
                high_contrast: true,
                large_text: true,
                ..Default::default()
            }),
        )
        .unwrap();
        assert!(svg.contains("Equal resistors divide 6 V into two 3 V drops"));
        assert!(svg.contains(r#"stroke-width="2.25""#));
        assert!(svg.contains(r#"font-size="14""#));
    }

    #[test]
    fn export_file_names_use_the_spec_title() {
        let mut spec: DiagramSpec = serde_json::from_str(
            r#"{"domain":"electrical","title":"Voltage Divider!","nodes":[],"edges":[]}"#,
        )
        .unwrap();
        assert_eq!(export_file_name(&spec, "svg"), "voltage-divider.svg");
        spec.title = None;
        assert_eq!(
            export_file_name(&spec, "layout.json"),
            "circuit.layout.json"
        );
    }

    #[test]
    fn export_paths_gain_the_format_extension() {
        assert_eq!(
            ensure_export_extension(PathBuf::from("/tmp/circuit"), "svg"),
            PathBuf::from("/tmp/circuit.svg")
        );
        assert_eq!(
            ensure_export_extension(PathBuf::from("/tmp/circuit.svg"), "svg"),
            PathBuf::from("/tmp/circuit.svg")
        );
        assert_eq!(
            ensure_export_extension(PathBuf::from("/tmp/circuit"), "layout.json"),
            PathBuf::from("/tmp/circuit.layout.json")
        );
        assert_eq!(
            ensure_export_extension(PathBuf::from("/tmp/circuit.json"), "layout.json"),
            PathBuf::from("/tmp/circuit.json")
        );
    }

    #[test]
    fn malformed_json_is_a_readable_command_error() {
        let error = validate_spec("{").unwrap_err();
        assert_eq!(error.code, "invalid_json");
        assert!(error.message.contains("line"));
    }
}
