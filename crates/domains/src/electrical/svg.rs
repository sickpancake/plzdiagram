//! Draw a laid-out circuit as SVG with IEC textbook symbols. The text is built by
//! hand, and numbers are always formatted the same way, so output is byte-stable.

#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::unreachable)
)]

use std::{collections::BTreeMap, fmt::Write};

use plzdiagram_core::{ExportFormat, Exporter, Geometry, Issue, Placement, ResolvedLayout};

use super::{CATALOG, LABEL_FONT, LABEL_GAP as GAP, engineering_text, label_width};
use crate::svg::{Canvas, num};

type Point = [f64; 2];

/// Typography and line weights in layout units. Keep this in sync with
/// the label metrics used to space the components.
#[derive(Clone, Copy)]
struct Style {
    stroke: f64,
    label: f64,
    meter: f64,
    polarity: f64,
    junction: f64,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            stroke: 1.5,
            label: LABEL_FONT,
            meter: 12.0,
            polarity: 1.0,
            junction: 2.5,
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

    fn weight(self, shape: String, factor: f64) -> String {
        shape.replace(
            "/>",
            &format!(r#" stroke-width="{}"/>"#, num(self.stroke * factor)),
        )
    }
}

/// Exports electrical layouts. Use plzdiagram-export for other output formats.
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

/// Smallest box around everything drawn, as [min x, min y, max x, max y].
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

/// Count distinct wire directions at each route vertex. A crossing with no
/// vertex on either wire is not a connection.
fn junctions(routes: &[Vec<Point>]) -> Vec<Point> {
    struct Vertex {
        at: Point,
        reach: Point,
        directions: u8,
    }

    // Record how far the wire continues right and down from each vertex.
    let mut vertices = Vec::new();
    for route in routes {
        for pair in route.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            if a == b || (a[0] != b[0] && a[1] != b[1]) {
                continue;
            }
            let (start, end) = if a < b { (a, b) } else { (b, a) };
            vertices.push(Vertex {
                at: start,
                reach: end,
                directions: 0,
            });
            vertices.push(Vertex {
                at: end,
                reach: end,
                directions: 0,
            });
        }
    }
    // Geometry validation rejects non-finite coordinates. Treat signed
    // zeros as equal so they still count as the same junction.
    let compare = |a: f64, b: f64| (a + 0.).total_cmp(&(b + 0.));
    vertices
        .sort_unstable_by(|a, b| compare(a.at[0], b.at[0]).then_with(|| compare(a.at[1], b.at[1])));
    vertices.dedup_by(|later, first| {
        if later.at != first.at {
            return false;
        }
        for axis in 0..2 {
            first.reach[axis] = first.reach[axis].max(later.reach[axis]);
        }
        true
    });

    // Sweep columns then rows. The furthest endpoint includes any rail
    // passing through a vertex, even if several routes trace that rail.
    for axis in [1, 0] {
        if axis == 0 {
            vertices.sort_by(|a, b| compare(a.at[1], b.at[1]));
        }
        for line in vertices.chunk_by_mut(|a, b| a.at[1 - axis] == b.at[1 - axis]) {
            let mut end = f64::NEG_INFINITY;
            for vertex in line {
                let pos = vertex.at[axis];
                vertex.directions += u8::from(end >= pos);
                end = end.max(vertex.reach[axis]);
                vertex.directions += u8::from(end > pos);
            }
        }
    }
    vertices
        .into_iter()
        .filter(|v| v.directions >= 3)
        .map(|v| v.at)
        .collect()
}

fn check_xml(text: &str, path: String) -> Result<(), Issue> {
    if let Some(c) = text.chars().find(|&c| !matches!(c, '\t' | '\n' | '\r' | ' '..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'..='\u{10ffff}')) {
        return Err(Issue {
            code: "invalid_xml_character",
            path,
            message: format!("SVG cannot contain the character U+{:04X}.", c as u32),
            hint: "Remove this character or replace it with a space before exporting.".into(),
        });
    }
    Ok(())
}

fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&apos;"),
            _ => escaped.push(c),
        }
    }
    escaped
}

fn rect([x0, y0]: Point, [x1, y1]: Point) -> String {
    let [x, y, w, h] = [x0, y0, x1 - x0, y1 - y0].map(num);
    format!(r#"<rect x="{x}" y="{y}" width="{w}" height="{h}"/>"#)
}

/// Draw the resolved scene, with optional additional page margins in CSS pixels.
pub fn draw(layout: &ResolvedLayout, canvas: &Canvas, margin: f64) -> Result<String, Issue> {
    draw_with_options(layout, canvas, margin, DrawingOptions::default())
}

/// Optional text beneath the diagram. Leave both unset for a bare circuit.
#[derive(Default, Clone, Copy, Debug, PartialEq)]
pub struct DrawingOptions<'a> {
    /// Display the title from the input spec, if present.
    pub show_title: bool,
    /// A separate single-line explanation beneath the title.
    pub caption: Option<&'a str>,
    /// Use wider strokes and an opaque black/white palette.
    pub high_contrast: bool,
    /// Increase label and footer text by 40 percent.
    pub large_text: bool,
    /// Draw nominal DC measurements and conventional current direction arrows.
    pub show_measurements: bool,
}

/// Render an electrical SVG with optional presentation settings.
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
            message: "Electrical SVG export draws 2d layouts only; this layout is 3d.".into(),
            hint: "Lay the circuit out with electrical::layout::layout, which returns 2d.".into(),
        });
    };
    for (i, node) in layout.spec.nodes.iter().enumerate() {
        for (field, value) in [
            ("id", node.id.as_str()),
            ("type", &node.kind),
            ("label", node.label.as_deref().unwrap_or_default()),
        ] {
            check_xml(value, format!("/spec/nodes/{i}/{field}"))?;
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
        style.stroke = 2.25;
        style.polarity = 1.5;
        style.junction = 3.25;
    }
    if options.large_text {
        style.label *= 1.4;
        style.meter = 14.;
    }
    let canvas = &page;
    let stroke = style.lines();
    let measurements = options.show_measurements.then(|| {
        let point = super::physics::nominal_operating_point(&layout.spec);
        let parts = point
            .parts
            .into_iter()
            .map(|part| (part.index, part))
            .collect::<BTreeMap<_, _>>();
        (parts, point.wire_voltages)
    });
    let mut bounds = Bounds(None);
    let write_error = |_: std::fmt::Error| Issue {
        code: "svg_format_error",
        path: "/geometry/scene".into(),
        message: "Could not write the drawing as SVG.".into(),
        hint: "Check the scene coordinates and labels before exporting again.".into(),
    };
    let mut body = format!("<g class=\"wires\" {stroke}>\n");
    let highest_potential = measurements
        .as_ref()
        .map(|(_, voltages)| {
            voltages
                .iter()
                .flatten()
                .fold(0.0_f64, |highest, voltage| highest.max(*voltage))
        })
        .unwrap_or(0.0);
    for (index, route) in scene.routes.iter().enumerate() {
        route.iter().for_each(|&point| bounds.add(point));
        let color = measurements
            .as_ref()
            .and_then(|(_, voltages)| voltages.get(index).copied().flatten())
            .map(|voltage| {
                let color = potential_color(voltage, highest_potential);
                format!(r#" stroke="{color}""#)
            })
            .unwrap_or_default();
        writeln!(body, r#"<polyline points="{}"{color}/>"#, points(route)).map_err(write_error)?;
    }
    body.push_str("</g>\n");

    let radius = style.junction;
    for [x, y] in junctions(&scene.routes) {
        bounds.add([x - radius, y - radius]);
        bounds.add([x + radius, y + radius]);
        let [x, y] = [x, y].map(num);
        writeln!(
            body,
            r#"<circle cx="{x}" cy="{y}" r="{radius}" fill="currentColor"/>"#
        )
        .map_err(write_error)?;
    }

    let mut spec_nodes = BTreeMap::new();
    for (index, node) in layout.spec.nodes.iter().enumerate() {
        spec_nodes.entry(node.id.as_str()).or_insert((index, node));
    }
    for (id, placement) in &scene.nodes {
        let node = spec_nodes.get(id.as_str()).copied();
        if node.is_none() {
            check_xml(id, "/geometry/scene/nodes".into())?;
        }
        let kind = node.map_or("", |(_, node)| node.kind.as_str());
        let text = node
            .map(|(_, node)| super::layout::part_label(node))
            .unwrap_or_else(|| id.clone());
        check_xml(&text, format!("/geometry/scene/nodes/{id}"))?;
        let [id, kind_attr] = [id.as_str(), kind].map(escape);
        writeln!(
            body,
            r#"<g class="part" data-node="{id}" data-type="{kind_attr}" {stroke}>"#
        )
        .map_err(write_error)?;
        for shape in symbol(node.map(|(_, node)| node), placement, &mut bounds, style) {
            writeln!(body, "{shape}").map_err(write_error)?;
        }
        if let Some(marks) = polarity(kind, placement, &mut bounds, style) {
            writeln!(body, "{marks}").map_err(write_error)?;
        }
        bounds.add(placement.min);
        bounds.add(placement.max);
        body.push_str(&label(placement, &text, &mut bounds, style));
        if let (Some((measurements, _)), Some((index, node))) = (measurements.as_ref(), node)
            && let Some(values) = measurements.get(&index)
        {
            body.push_str(&measurement_annotation(
                node,
                placement,
                values.voltage_v,
                values.current_a,
                &mut bounds,
                style,
            ));
            if let Some(current) = values.current_a {
                body.push_str(&current_arrow(node, placement, current, &mut bounds));
            }
        }
        body.push_str("</g>\n");
    }

    let [left, _, right, mut baseline] = bounds.0.unwrap_or_default();
    let center = (left + right) / 2.;
    let title = layout.spec.title.as_deref().filter(|_| options.show_title);
    let legend_text = if highest_potential > 1e-9 {
        Some(format!(
            "Wire color: 0 V black · {} orange · {} red",
            engineering_text(highest_potential / 2.0, "V"),
            engineering_text(highest_potential, "V")
        ))
    } else {
        None
    };
    for (text, size, weight, path) in [
        (title, style.label * 1.3, "bold", "/spec/title"),
        (options.caption, style.label, "normal", "/options/caption"),
        (
            legend_text.as_deref(),
            style.label * 0.9,
            "normal",
            "/options/show_measurements",
        ),
    ] {
        let Some(text) = text.filter(|t| !t.trim().is_empty()) else {
            continue;
        };
        check_xml(text, path.into())?;
        let half = text.chars().count() as f64 * size / 2.;
        baseline += size + 2. * GAP;
        bounds.add([center - half, baseline - size]);
        bounds.add([center + half, baseline + size * 0.4]);
        writeln!(
            body,
            r#"<text x="{}" y="{}" text-anchor="middle" font-family="sans-serif" font-size="{}" font-weight="{weight}" fill="currentColor">{}</text>"#,
            num(center), num(baseline), num(size), escape(text)
        ).map_err(write_error)?;
    }
    // The input title is optional presentation text. By default the
    // accessible name is a concise summary of the actual components.
    let mut kinds = Vec::new();
    for node in &layout.spec.nodes {
        let kind = if node.kind == "led" {
            "LED"
        } else {
            node.kind.as_str()
        };
        if !kinds.contains(&kind) {
            kinds.push(kind);
        }
    }
    let summary = match kinds.split_last() {
        None => "Electrical diagram".to_owned(),
        Some((last, [])) => format!("Electrical diagram with {last}"),
        Some((last, others)) => format!("Electrical circuit with {} and {last}", others.join(", ")),
    };
    let title = title.filter(|s| !s.trim().is_empty()).unwrap_or(&summary);
    let description = super::layout::description(&layout.spec);
    check_xml(&description, "/spec".into())?;
    let metadata = format!(
        "<title>{}</title>\n<desc>{}</desc>\n",
        escape(title),
        escape(&description)
    );
    canvas.frame(bounds.0.unwrap_or_default(), &metadata, body, margin)
}

fn potential_color(voltage: f64, highest: f64) -> String {
    if voltage <= 1e-9 || highest <= 1e-9 {
        return "#202020".into();
    }
    let ratio = (voltage / highest).clamp(0.0, 1.0);
    let blend = |a: f64, b: f64, t: f64| (a + (b - a) * t).round() as u8;
    let (red, green, blue) = if ratio < 0.5 {
        let t = ratio * 2.0;
        (
            blend(32.0, 245.0, t),
            blend(32.0, 140.0, t),
            blend(32.0, 0.0, t),
        )
    } else {
        let t = ratio * 2.0 - 1.0;
        (
            blend(245.0, 214.0, t),
            blend(140.0, 39.0, t),
            blend(0.0, 40.0, t),
        )
    };
    format!("#{red:02x}{green:02x}{blue:02x}")
}

fn close_to_reading(actual: f64, reading: f64) -> bool {
    (actual - reading).abs() <= 1e-9 * actual.abs().max(1.0)
}

fn measurement_summary(
    node: &plzdiagram_core::Node,
    voltage_v: Option<f64>,
    current_a: Option<f64>,
) -> String {
    let kind = node.kind.as_str();
    if kind == "battery" {
        return [
            voltage_v.map(|v| engineering_text(v, "V")),
            current_a.map(|a| engineering_text(a.abs(), "A")),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ");
    }
    let meter_reading = match kind {
        "ammeter" => current_a,
        "voltmeter" => voltage_v,
        _ => None,
    };
    if let Some(nominal) = meter_reading {
        if super::physics::ac_mode(node) {
            return String::new();
        }
        let key = if kind == "ammeter" {
            "reading_a"
        } else {
            "reading_v"
        };
        if node
            .props
            .get(key)
            .and_then(|reading| reading.as_f64())
            .is_some_and(|reading| close_to_reading(nominal, reading))
        {
            return String::new();
        }
        let unit = if kind == "ammeter" { "A" } else { "V" };
        return format!("nominal {}", engineering_text(nominal, unit));
    }
    if matches!(kind, "ammeter" | "voltmeter") {
        return String::new();
    }
    [
        voltage_v.map(|v| engineering_text(v, "V")),
        current_a.map(|a| engineering_text(a, "A")),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ")
}

fn measurement_annotation(
    node: &plzdiagram_core::Node,
    placement: &Placement<Point>,
    voltage_v: Option<f64>,
    current_a: Option<f64>,
    bounds: &mut Bounds,
    style: Style,
) -> String {
    let text = measurement_summary(node, voltage_v, current_a);
    if text.is_empty() {
        return String::new();
    }
    let font = style.label * 0.8;
    let [[x0, y0], [x1, y1]] = [placement.min, placement.max];
    let horizontal = x1 - x0 >= y1 - y0;
    let (anchor, x, y) = if horizontal {
        (
            "middle",
            (x0 + x1) / 2.0,
            y0 - GAP - style.label / 2.0 - font - 6.0,
        )
    } else {
        ("start", x1 + GAP, (y0 + y1) / 2.0 + font + 6.0)
    };
    let width = label_width(&text) * font / LABEL_FONT;
    let left = if horizontal { x - width / 2.0 } else { x };
    bounds.add([left, y - font / 2.0]);
    bounds.add([left + width, y + font / 2.0]);
    format!(
        r#"<text class="measurement" x="{}" y="{}" text-anchor="{anchor}" dominant-baseline="middle" font-family="sans-serif" font-size="{}" fill="currentColor" opacity="0.72" stroke="none">{}</text>"#,
        num(x),
        num(y),
        num(font),
        escape(&text)
    )
}

fn current_arrow(
    node: &plzdiagram_core::Node,
    placement: &Placement<Point>,
    current_a: f64,
    bounds: &mut Bounds,
) -> String {
    if !current_a.is_finite() || current_a.abs() < 1e-12 {
        return String::new();
    }
    let Some(part) = CATALOG.iter().find(|part| part.kind == node.kind) else {
        return String::new();
    };
    if part.ports.len() != 2 {
        return String::new();
    }
    let Some(port) = placement.ports.get(&part.ports[0]).copied() else {
        return String::new();
    };
    let center = [
        (placement.min[0] + placement.max[0]) / 2.0,
        (placement.min[1] + placement.max[1]) / 2.0,
    ];
    let inward = [center[0] - port[0], center[1] - port[1]];
    let length = inward[0].hypot(inward[1]);
    if length == 0.0 {
        return String::new();
    }
    let outward = [-inward[0] / length, -inward[1] / length];
    let near = [port[0] + outward[0] * 4.0, port[1] + outward[1] * 4.0];
    let far = [port[0] + outward[0] * 14.0, port[1] + outward[1] * 14.0];
    let (start, end) = if current_a > 0.0 {
        (far, near)
    } else {
        (near, far)
    };
    for point in [start, end] {
        bounds.add(point);
    }
    let direction = [end[0] - start[0], end[1] - start[1]];
    let shaft = direction[0].hypot(direction[1]);
    if shaft == 0.0 {
        return String::new();
    }
    let unit = [direction[0] / shaft, direction[1] / shaft];
    let across = [-unit[1], unit[0]];
    let base = [end[0] - unit[0] * 4.0, end[1] - unit[1] * 4.0];
    let wing = 2.5;
    let a = [base[0] + across[0] * wing, base[1] + across[1] * wing];
    let b = [base[0] - across[0] * wing, base[1] - across[1] * wing];
    for point in [a, b] {
        bounds.add(point);
    }
    format!(
        r#"<line class="measurement-current" x1="{}" y1="{}" x2="{}" y2="{}"/><path class="measurement-current" d="M{} {}L{} {}L{} {}Z" fill="currentColor" stroke="none"/>"#,
        num(start[0]),
        num(start[1]),
        num(end[0]),
        num(end[1]),
        num(end[0]),
        num(end[1]),
        num(a[0]),
        num(a[1]),
        num(b[0]),
        num(b[1]),
    )
}

/// Text above horizontal parts and right of upright ones. Its estimated size grows the view.
fn label(placement: &Placement<Point>, text: &str, bounds: &mut Bounds, style: Style) -> String {
    let font = style.label;
    let [[x0, y0], [x1, y1]] = [placement.min, placement.max];
    // Estimate the text box independently of the requested margin.
    // Reserve an em for broad glyphs, including non-ASCII symbols.
    let wide = text
        .chars()
        .filter(|c| !c.is_ascii() || "MWmw@%".contains(*c))
        .count();
    let width = (2.0 * label_width(text) + wide as f64 * LABEL_FONT) / 3.0 * (font / LABEL_FONT);
    let half_height = font / 2.0;
    let (anchor, [x, y], left) = if x1 - x0 >= y1 - y0 {
        let at = [(x0 + x1) / 2.0, y0 - GAP - font / 2.0];
        ("middle", at, at[0] - width / 2.0)
    } else {
        ("start", [x1 + GAP, (y0 + y1) / 2.0], x1 + GAP)
    };
    bounds.add([left, y - half_height]);
    bounds.add([left + width, y + half_height]);
    // Long labels already use the available pitch. Constrain unusually
    // wide words when using larger text so adjacent rungs stay clear.
    let length = if font > LABEL_FONT && width > label_width(text) {
        format!(
            r#" textLength="{}" lengthAdjust="spacingAndGlyphs""#,
            num(label_width(text))
        )
    } else {
        String::new()
    };
    let [x, y] = [x, y].map(num);
    format!(
        "<text x=\"{x}\" y=\"{y}\" text-anchor=\"{anchor}\" dominant-baseline=\"middle\" \
         font-family=\"sans-serif\" font-size=\"{font}\"{length} fill=\"currentColor\" stroke=\"none\">{}</text>\n",
        escape(text)
    )
}

/// Ground symbols hang from a single pin, with the wire entering from above.
fn ground([x, y]: Point, variant: Option<&str>, bounds: &mut Bounds) -> Vec<String> {
    let mut line = |x1: f64, y1: f64, x2: f64, y2: f64| {
        let [a, b] = [[x + x1, y + y1], [x + x2, y + y2]];
        bounds.add(a);
        bounds.add(b);
        let [[x1, y1], [x2, y2]] = [a, b].map(|p| p.map(num));
        format!(r#"<line x1="{x1}" y1="{y1}" x2="{x2}" y2="{y2}"/>"#)
    };
    let mut shapes = vec![line(0.0, 0.0, 0.0, 16.0), line(-9.0, 16.0, 9.0, 16.0)];
    match variant {
        Some("signal") => shapes.extend([line(-9.0, 16.0, 0.0, 26.0), line(0.0, 26.0, 9.0, 16.0)]),
        Some("chassis") => shapes.extend([-5.0, 2.0, 9.0].map(|a| line(a, 16.0, a - 4.0, 23.0))),
        _ => shapes.extend([line(-6.0, 20.0, 6.0, 20.0), line(-3.0, 24.0, 3.0, 24.0)]),
    }
    shapes
}

/// Signs stay upright and follow the named pins, including reversed parts.
/// The sign pair sits alongside the leads, on the side opposite the label.
fn polarity(
    kind: &str,
    part: &Placement<Point>,
    bounds: &mut Bounds,
    style: Style,
) -> Option<String> {
    let weight = style.polarity;
    let pins = match kind {
        "battery" | "ammeter" | "voltmeter" => ["positive", "negative"],
        "diode" | "led" => ["anode", "cathode"],
        _ => return None,
    };
    let [a, b] = pins.map(|name| part.ports.get(name).copied());
    let (a, b) = (a?, b?);
    let upright = a[0] == b[0];
    let offset = if upright { [-7., 0.] } else { [0., 7.] };
    let mut path = String::new();
    for (pin, other, positive) in [(a, b, true), (b, a, false)] {
        let [x, y] = [0, 1].map(|i| pin[i] + (other[i] - pin[i]) * 0.125 + offset[i]);
        bounds.add([x - 2., y - 2.]);
        bounds.add([x + 2., y + 2.]);
        path.push_str(&format!("M{} {}h4", num(x - 2.), num(y)));
        if positive {
            path.push_str(&format!("M{} {}v4", num(x), num(y - 2.)));
        }
    }
    Some(format!(
        r#"<path class="polarity" d="{path}" stroke-width="{weight}"/>"#
    ))
}

/// Shapes for one part, drawn along the line from its first catalog pin to its second.
fn symbol(
    node: Option<&plzdiagram_core::Node>,
    placement: &Placement<Point>,
    bounds: &mut Bounds,
    style: Style,
) -> Vec<String> {
    let plain = || vec![rect(placement.min, placement.max)];
    let Some(node) = node else { return plain() };
    let kind = node.kind.as_str();
    if kind == "ground"
        && let Some(&pin) = placement.ports.get("gnd")
    {
        return ground(
            pin,
            node.props.get("symbol").and_then(|v| v.as_str()),
            bounds,
        );
    }
    let part = CATALOG.iter().find(|part| part.kind == kind);
    let pins = part.and_then(|part| {
        let pin = |i: usize| placement.ports.get(part.ports.get(i)?).copied();
        Some([pin(0)?, pin(1)?])
    });
    let Some([a, b]) = pins else {
        return plain();
    };
    let length = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
    if length == 0.0 {
        return plain();
    }
    let half = length / 2.0;
    let u = [(b[0] - a[0]) / length, (b[1] - a[1]) / length];
    // Across the part, away from the label: down for horizontal parts, left for upright.
    let n = if u[1] == 0.0 { [0.0, 1.0] } else { [-1.0, 0.0] };
    let center = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
    // A point `t` along the part from its center and `s` across it.
    let bounds = std::cell::RefCell::new(bounds);
    let at = |t: f64, s: f64| {
        let point = [0, 1].map(|i| center[i] + u[i] * t + n[i] * s);
        bounds.borrow_mut().add(point);
        point
    };
    let line = |t0: f64, s0: f64, t1: f64, s1: f64| {
        let [[x1, y1], [x2, y2]] = [at(t0, s0), at(t1, s1)].map(|p| p.map(num));
        format!(r#"<line x1="{x1}" y1="{y1}" x2="{x2}" y2="{y2}"/>"#)
    };
    let shape = |tag: &str, corners: &[(f64, f64)]| {
        let corners: Vec<_> = corners.iter().map(|&(t, s)| at(t, s)).collect();
        format!(r#"<{tag} points="{}"/>"#, points(&corners))
    };
    // Leads from each pin to the symbol body, which spans `from..to` along the part.
    let leads = |from: f64, to: f64| [line(-half, 0.0, from, 0.0), line(to, 0.0, half, 0.0)];
    let arrow = |t: f64| {
        let (tip_t, tip_s) = (t + 3.5, 10.0);
        let head = [(tip_t - 2.5, tip_s), (tip_t, tip_s), (tip_t, tip_s - 2.5)];
        let thin = |shape: String| style.weight(shape, 0.5);
        [line(t, 6.5, tip_t, tip_s), shape("polyline", &head)].map(thin)
    };
    let circle = |t, r: f64| {
        let [x, y] = at(t, 0.0).map(num);
        format!(r#"<circle cx="{x}" cy="{y}" r="{r}"/>"#)
    };
    match kind {
        "ammeter" | "voltmeter" => {
            let mut shapes = leads(-10.0, 10.0).to_vec();
            let [x, y] = center.map(num);
            let meter = style.meter;
            let letter = if kind == "ammeter" { "A" } else { "V" };
            shapes.push(circle(0.0, 10.0));
            // Keep the letter upright even when the leads run vertically.
            shapes.push(format!(
                "<text x=\"{x}\" y=\"{y}\" text-anchor=\"middle\" dominant-baseline=\"middle\" \
                 font-family=\"sans-serif\" font-size=\"{meter}\" fill=\"currentColor\" stroke=\"none\">{letter}</text>"
            ));
            shapes
        }
        "switch" => {
            let mut shapes = leads(-10.0, 10.0).to_vec();
            // Pivot on the first contact. An unspecified switch is normally open.
            let blade = if node.props.get("state").and_then(|v| v.as_str()) == Some("closed") {
                line(-6.0, 0.0, 6.0, 0.0)
            } else {
                line(-6.4, -1.2, 4.0, -9.0)
            };
            shapes.extend([circle(-8.0, 2.0), circle(8.0, 2.0), blade]);
            shapes
        }
        "lamp" => {
            let mut shapes = leads(-10.0, 10.0).to_vec();
            let d = 10.0 * std::f64::consts::FRAC_1_SQRT_2;
            shapes.extend([circle(0.0, 10.0), line(-d, -d, d, d), line(-d, d, d, -d)]);
            shapes
        }
        // Long plate at the positive pin, short thick plate at the negative pin.
        "battery" => [
            leads(-3.0, 3.0).to_vec(),
            vec![line(-3.0, -9.0, -3.0, 9.0)],
            vec![style.weight(line(3.0, -5.0, 3.0, 5.0), 2.0)],
        ]
        .concat(),
        // Equal plates distinguish a non-polarised capacitor from a battery.
        "capacitor" => [
            leads(-3.0, 3.0),
            [line(-3.0, -9.0, -3.0, 9.0), line(3.0, -9.0, 3.0, 9.0)],
        ]
        .concat(),
        "inductor" => {
            // Four semicircles. Keep the coil facing up or left if pins swap.
            let sweep = u8::from(u[0] > 0.0 || u[1] < 0.0);
            let [x, y] = at(-12.0, 0.0).map(num);
            let mut path = format!("M{x} {y}");
            for t in [-6.0, 0.0, 6.0, 12.0] {
                let [x, y] = at(t, 0.0).map(num);
                path.push_str(&format!(" A3 3 0 0 {sweep} {x} {y}"));
            }
            let mut shapes = leads(-12.0, 12.0).to_vec();
            shapes.push(format!(r#"<path d="{path}"/>"#));
            shapes
        }
        "resistor" => [
            leads(-12.0, 12.0).to_vec(),
            vec![shape(
                "polygon",
                &[(-12.0, -5.0), (12.0, -5.0), (12.0, 5.0), (-12.0, 5.0)],
            )],
        ]
        .concat(),
        // Both point from anode to cathode. Only the LED emits light.
        "diode" | "led" => {
            let mut shapes = leads(-6.0, 6.0).to_vec();
            shapes.extend([
                shape("polygon", &[(-6.0, -6.0), (6.0, 0.0), (-6.0, 6.0)]),
                line(6.0, -6.0, 6.0, 6.0),
            ]);
            if kind == "led" {
                shapes.extend(arrow(-5.0));
                shapes.extend(arrow(0.0));
            }
            shapes
        }
        _ => plain(),
    }
}

#[cfg(test)]
mod tests {
    use super::junctions;

    #[test]
    fn branches_on_an_overlapping_rail_get_one_dot_each() {
        let routes = [
            vec![[0., 0.], [10., 0.], [10., 5.]],
            vec![[20., 5.], [20., 0.], [0., 0.]],
            vec![[30., 0.], [0., 0.]],
            vec![[10., 0.], [10., 5.]],
        ];
        assert_eq!(junctions(&routes), [[10., 0.], [20., 0.]]);
    }

    #[test]
    fn signed_zero_coordinates_share_a_junction() {
        let routes = [
            vec![[-4., 0.], [-0., 0.]],
            vec![[0., -0.], [4., 0.]],
            vec![[0., 0.], [0., 4.]],
        ];
        assert_eq!(junctions(&routes), [[0., 0.]]);
    }

    #[test]
    fn four_way_connection_requires_a_vertex() {
        let horizontal = vec![[-5., 0.], [5., 0.]];
        let mut vertical = vec![[0., 5.], [0., -5.]];
        assert!(junctions(&[horizontal.clone(), vertical.clone()]).is_empty());
        vertical.insert(1, [0., 0.]);
        assert_eq!(junctions(&[horizontal, vertical]), [[0., 0.]]);
    }
}

#[cfg(test)]
mod style_tests {
    use super::Style;
    #[test]
    fn line_weights_track_the_style() {
        let style = Style {
            stroke: 2.,
            ..Default::default()
        };
        assert!(style.lines().contains(r#"stroke-width="2""#));
        for (factor, expected) in [(0.5, "1"), (2., "4")] {
            assert_eq!(
                style.weight("<line/>".into(), factor),
                format!(r#"<line stroke-width="{expected}"/>"#)
            );
        }
    }
}
