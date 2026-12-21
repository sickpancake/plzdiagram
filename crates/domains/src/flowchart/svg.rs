//! Draw a laid-out flowchart as SVG. The text is built by hand and numeric
//! formatting is shared with the other domains, so output is byte-stable.

use std::fmt::Write;

use plzdiagram_core::{ExportFormat, Exporter, Geometry, Issue, ResolvedLayout};

use super::layout::{CHARACTER_WIDTH, EDGE_FONT, FONT, LINE_HEIGHT, TEXT_PADDING, node_label};
use crate::svg::{Canvas, DrawingOptions, check_xml, escape, num};

type Point = [f64; 2];

#[derive(Clone, Copy)]
struct Style {
    stroke: f64,
    label: f64,
    edge_label: f64,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            stroke: 1.6,
            label: FONT,
            edge_label: EDGE_FONT,
        }
    }
}

impl Style {
    fn lines(self) -> String {
        format!(
            r#"fill="none" stroke="currentColor" stroke-width="{}" stroke-linecap="round" stroke-linejoin="round""#,
            num(self.stroke)
        )
    }
}

/// Exports flowchart layouts. Use plzdiagram-export for other output formats.
pub struct SvgExporter;

impl Exporter for SvgExporter {
    type Error = Issue;

    fn export(&self, layout: &ResolvedLayout, format: ExportFormat) -> Result<Vec<u8>, Issue> {
        match format {
            ExportFormat::Svg => draw(layout, &Canvas::default(), 0.0).map(String::into_bytes),
            _ => Err(Issue {
                code: "unsupported_format",
                path: String::new(),
                message: "SvgExporter only produces SVG.".into(),
                hint: "Use plzdiagram_export::ExportOptions for PNG, PDF or layout JSON.".into(),
            }),
        }
    }
}

struct Bounds(Option<[f64; 4]>);

impl Bounds {
    fn add(&mut self, [x, y]: Point) {
        let [x0, y0, x1, y1] = self.0.unwrap_or([x, y, x, y]);
        self.0 = Some([x0.min(x), y0.min(y), x1.max(x), y1.max(y)]);
    }
}

fn points(points: &[Point]) -> String {
    let mut text = String::with_capacity(points.len() * 12);
    for (index, &[x, y]) in points.iter().enumerate() {
        if index != 0 {
            text.push(' ');
        }
        text.push_str(&num(x));
        text.push(',');
        text.push_str(&num(y));
    }
    text
}

fn label_anchor(route: &[Point]) -> Option<Point> {
    let segment = route.windows(2).nth(route.len().saturating_sub(1) / 2)?;
    Some([
        (segment[0][0] + segment[1][0]) / 2.0,
        (segment[0][1] + segment[1][1]) / 2.0,
    ])
}

fn backing(canvas: &Canvas) -> String {
    match canvas.background {
        None | Some([255, 255, 255]) => "white".into(),
        Some([r, g, b]) => format!("#{r:02x}{g:02x}{b:02x}"),
    }
}

fn node_font_size(label: &str, kind: &str, width: f64, height: f64, desired: f64) -> f64 {
    let lines: Vec<&str> = label.lines().collect();
    let characters = lines
        .iter()
        .map(|line| line.chars().count())
        .max()
        .unwrap_or(1) as f64;
    let horizontal_padding = TEXT_PADDING + if kind == "decision" { 36.0 } else { 0.0 };
    let available_width = (width - horizontal_padding).max(1.0);
    let character_width = desired * CHARACTER_WIDTH / FONT;
    let horizontal = (available_width / (characters * character_width)).min(1.0);

    let desired_line_height = LINE_HEIGHT * desired / FONT;
    let vertical_padding = if kind == "decision" { 44.0 } else { 24.0 };
    let available_height = (height - vertical_padding).max(desired_line_height);
    let desired_span = desired_line_height * lines.len().saturating_sub(1) as f64;
    let vertical = if desired_span == 0.0 {
        1.0
    } else {
        (available_height / desired_span).min(1.0)
    };
    desired * horizontal.min(vertical)
}

/// Draw the resolved scene, with optional additional page margins in CSS pixels.
pub fn draw(layout: &ResolvedLayout, canvas: &Canvas, margin: f64) -> Result<String, Issue> {
    draw_with_options(layout, canvas, margin, DrawingOptions::default())
}

/// Render a flowchart SVG with optional presentation settings.
pub fn draw_with_options(
    layout: &ResolvedLayout,
    canvas: &Canvas,
    margin: f64,
    options: DrawingOptions<'_>,
) -> Result<String, Issue> {
    layout.check_geometry()?;
    let Geometry::Plane(scene) = &layout.geometry else {
        return Err(Issue {
            code: "unsupported_geometry",
            path: "/geometry/dimension".into(),
            message: "Flowchart SVG export draws 2d layouts only; this layout is 3d.".into(),
            hint: "Lay the flowchart out with flowchart::layout::layout, which returns 2d.".into(),
        });
    };
    for (index, node) in layout.spec.nodes.iter().enumerate() {
        for (field, value) in [
            ("id", node.id.as_str()),
            ("type", node.kind.as_str()),
            ("label", node.label.as_deref().unwrap_or_default()),
        ] {
            check_xml(value, format!("/spec/nodes/{index}/{field}"))?;
        }
    }
    for (index, edge) in layout.spec.edges.iter().enumerate() {
        if let Some(label) = &edge.label {
            check_xml(label, format!("/spec/edges/{index}/label"))?;
        }
    }
    if scene
        .nodes
        .values()
        .flat_map(|p| [&p.min, &p.max].into_iter().chain(p.ports.values()))
        .chain(scene.routes.iter().flatten())
        .flatten()
        .any(|v| v.abs() > 10_000_000.0)
    {
        return Err(Issue {
            code: "invalid_geometry",
            path: "/geometry/scene".into(),
            message: "Drawing coordinates exceed 10000000 units.".into(),
            hint: "Reduce the coordinate range or export resolved JSON.".into(),
        });
    }

    let mut style = Style::default();
    let mut page = *canvas;
    if options.high_contrast {
        page.background = Some(if canvas.ink() == "white" {
            [0; 3]
        } else {
            [255; 3]
        });
        style.stroke = 2.4;
    }
    if options.large_text {
        style.label *= 1.4;
        style.edge_label *= 1.4;
    }
    let canvas = &page;
    let stroke = style.lines();
    let mut bounds = Bounds(None);
    let write_error = |_: std::fmt::Error| Issue {
        code: "svg_format_error",
        path: "/geometry/scene".into(),
        message: "Could not write the drawing as SVG.".into(),
        hint: "Check the scene coordinates and labels before exporting.".into(),
    };

    let mut body = String::from(
        r#"<defs><marker id="flowchart-arrow" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto"><path d="M0 0L10 5L0 10z" fill="currentColor"/></marker></defs>
"#,
    );
    writeln!(
        body,
        r#"<g class="edges" {stroke} marker-end="url(#flowchart-arrow)">"#
    )
    .map_err(write_error)?;
    for route in &scene.routes {
        route.iter().for_each(|&point| bounds.add(point));
        writeln!(body, r#"<polyline points="{}"/>"#, points(route)).map_err(write_error)?;
    }
    body.push_str("</g>\n");

    let backing = backing(canvas);
    for (index, (edge, route)) in layout.spec.edges.iter().zip(&scene.routes).enumerate() {
        let Some(label) = edge
            .label
            .as_deref()
            .filter(|label| !label.trim().is_empty())
        else {
            continue;
        };
        let Some([x, y]) = label_anchor(route) else {
            continue;
        };
        let width = crate::svg::text_width(label, style.edge_label);
        let y = if let [start, end] = route.as_slice()
            && start[0] == end[0]
            && end[1] - start[1] >= 60.0
            && let Some(source) = scene.nodes.get(&edge.from)
        {
            source.max[1] + 18.0
        } else {
            y - style.edge_label * 0.8
        };
        bounds.add([x - width / 2.0, y - style.edge_label]);
        bounds.add([x + width / 2.0, y + style.edge_label * 0.5]);
        writeln!(
            body,
            r#"<text class="edge-label" data-edge="{index}" x="{}" y="{}" text-anchor="middle" dominant-baseline="middle" font-family="sans-serif" font-size="{}" fill="currentColor" stroke="{backing}" stroke-width="3" paint-order="stroke">{}</text>"#,
            num(x),
            num(y),
            num(style.edge_label),
            escape(label)
        )
        .map_err(write_error)?;
    }

    let spec_nodes: std::collections::BTreeMap<_, _> = layout
        .spec
        .nodes
        .iter()
        .map(|node| (node.id.as_str(), node))
        .collect();
    for (id, placement) in &scene.nodes {
        let node = spec_nodes.get(id.as_str()).copied();
        let kind = node.map_or("", |node| node.kind.as_str());
        let label = node.map(node_label).unwrap_or_else(|| id.clone());
        check_xml(&label, format!("/geometry/scene/nodes/{id}"))?;
        let [x0, y0] = placement.min;
        let [x1, y1] = placement.max;
        let [cx, cy] = [(x0 + x1) / 2.0, (y0 + y1) / 2.0];
        bounds.add(placement.min);
        bounds.add(placement.max);
        let [id_attr, kind_attr] = [id.as_str(), kind].map(escape);
        writeln!(
            body,
            r#"<g class="part node" data-node="{id_attr}" data-type="{kind_attr}" {stroke}>"#
        )
        .map_err(write_error)?;
        match kind {
            "decision" => {
                let diamond = [[cx, y0], [x1, cy], [cx, y1], [x0, cy]];
                writeln!(body, r#"<polygon points="{}"/>"#, points(&diamond))
                    .map_err(write_error)?;
            }
            "start" | "end" => {
                let [x, y, width, height, radius] =
                    [x0, y0, x1 - x0, y1 - y0, (y1 - y0) / 2.0].map(num);
                writeln!(
                    body,
                    r#"<rect x="{x}" y="{y}" width="{width}" height="{height}" rx="{radius}"/>"#
                )
                .map_err(write_error)?;
            }
            _ => {
                let [x, y, width, height] = [x0, y0, x1 - x0, y1 - y0].map(num);
                writeln!(
                    body,
                    r#"<rect x="{x}" y="{y}" width="{width}" height="{height}" rx="3"/>"#
                )
                .map_err(write_error)?;
            }
        }
        let lines: Vec<&str> = label.lines().collect();
        let font_size = node_font_size(&label, kind, x1 - x0, y1 - y0, style.label);
        let line_height = LINE_HEIGHT * font_size / FONT;
        let middle = (lines.len().saturating_sub(1)) as f64 / 2.0;
        writeln!(
            body,
            r#"<text text-anchor="middle" font-family="sans-serif" font-size="{}" fill="currentColor" stroke="none">"#,
            num(font_size)
        )
        .map_err(write_error)?;
        for (line_index, line) in lines.iter().enumerate() {
            let y = cy + (line_index as f64 - middle) * line_height;
            writeln!(
                body,
                r#"<tspan x="{}" y="{}" dominant-baseline="central">{}</tspan>"#,
                num(cx),
                num(y),
                escape(line)
            )
            .map_err(write_error)?;
        }
        body.push_str("</text>\n</g>\n");
    }

    let [left, _, right, mut baseline] = bounds.0.unwrap_or_default();
    let center = (left + right) / 2.0;
    let title = layout.spec.title.as_deref().filter(|_| options.show_title);
    for (text, size, weight, path) in [
        (title, style.label * 1.25, "bold", "/spec/title"),
        (options.caption, style.label, "normal", "/options/caption"),
    ] {
        let Some(text) = text.filter(|text| !text.trim().is_empty()) else {
            continue;
        };
        check_xml(text, path.into())?;
        let half = text.chars().count() as f64 * size / 2.0;
        baseline += size + 8.0;
        bounds.add([center - half, baseline - size]);
        bounds.add([center + half, baseline + size * 0.4]);
        writeln!(
            body,
            r#"<text x="{}" y="{}" text-anchor="middle" font-family="sans-serif" font-size="{}" font-weight="{weight}" fill="currentColor" stroke="none">{}</text>"#,
            num(center),
            num(baseline),
            num(size),
            escape(text)
        )
        .map_err(write_error)?;
    }

    let nodes = layout.spec.nodes.len();
    let edges = layout.spec.edges.len();
    let summary = format!(
        "Flowchart with {nodes} node{} and {edges} transition{}",
        if nodes == 1 { "" } else { "s" },
        if edges == 1 { "" } else { "s" }
    );
    let title = title
        .filter(|text| !text.trim().is_empty())
        .unwrap_or(&summary);
    let description = format!(
        "{summary}. Node types: {}.",
        layout
            .spec
            .nodes
            .iter()
            .map(|node| node.kind.as_str())
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>()
            .join(", ")
    );
    check_xml(&description, "/spec".into())?;
    let metadata = format!(
        "<title>{}</title>\n<desc>{}</desc>\n",
        escape(title),
        escape(&description)
    );
    canvas.frame(bounds.0.unwrap_or_default(), &metadata, body, margin)
}
