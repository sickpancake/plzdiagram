//! Shared sizing and framing for domain SVG renderers.

use plzdiagram_core::Issue;

/// Optional text beneath a diagram and readability settings shared by SVG domains.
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
    /// Draw domain measurements when the renderer has them.
    pub show_measurements: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Canvas {
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub scale: f64,
    /// Extra space in layout units around the drawing.
    pub padding: f64,
    /// RGB, or None for a transparent canvas.
    pub background: Option<[u8; 3]>,
}

impl Default for Canvas {
    fn default() -> Self {
        Self {
            width: None,
            height: None,
            scale: 1.0,
            padding: 20.0,
            background: Some([255; 3]),
        }
    }
}

pub(crate) fn num(value: f64) -> String {
    let rounded = (value * 100.0).round() / 100.0;
    format!("{}", if rounded == 0.0 { 0.0 } else { rounded })
}

/// Reserve an em for broad glyphs, including non-ASCII symbols.
pub(crate) fn text_width(text: &str, font: f64) -> f64 {
    let units: usize = text
        .chars()
        .map(|c| {
            if !c.is_ascii() || "MWmw@%".contains(c) {
                3
            } else {
                2
            }
        })
        .sum();
    units as f64 * font / 3.0
}

pub(crate) fn check_xml(text: &str, path: String) -> Result<(), Issue> {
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

pub(crate) fn escape(text: &str) -> String {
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

impl Canvas {
    /// A dark background with light linework.
    pub fn dark() -> Self {
        Self {
            background: Some([17, 24, 39]),
            ..Self::default()
        }
    }

    /// Choose the higher contrast foreground using relative sRGB luminance.
    pub(crate) fn ink(&self) -> &'static str {
        let Some(rgb) = self.background else {
            return "black";
        };
        let [r, g, b] = rgb.map(|byte| {
            let c = f64::from(byte) / 255.;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        });
        let luminance = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        if (luminance + 0.05).powi(2) < 1.05 * 0.05 {
            "white"
        } else {
            "black"
        }
    }

    /// Explicit light theme, matching the default canvas.
    pub fn light() -> Self {
        Self::default()
    }

    pub(crate) fn frame(
        &self,
        [x0, y0, x1, y1]: [f64; 4],
        metadata: &str,
        body: String,
        margin: f64,
    ) -> Result<String, Issue> {
        let invalid = |field: &str, hint: &str| Issue {
            code: "invalid_option",
            path: format!("/options/{field}"),
            message: format!("Invalid {field} for the export canvas."),
            hint: hint.into(),
        };
        for (key, size) in [("width", self.width), ("height", self.height)] {
            if size == Some(0) {
                return Err(invalid(key, "Supply a positive pixel count."));
            }
        }
        if !self.scale.is_finite() || self.scale <= 0.0 {
            return Err(invalid(
                "scale",
                "Supply a finite number greater than zero.",
            ));
        }
        for (key, value) in [("padding", self.padding), ("margin", margin)] {
            if !(0.0..=10_000_000.0).contains(&value) {
                return Err(invalid(key, "Supply a number from 0 to 10000000."));
            }
        }

        // Reserve half the widest stroke even with zero requested padding.
        let pad = self.padding.max(1.5);
        let (w, h) = (x1 - x0 + 2.0 * pad, y1 - y0 + 2.0 * pad);
        let (px, py) = match (self.width, self.height) {
            (None, None) => (w * 3.0, h * 3.0),
            (Some(a), None) => (a as f64, a as f64 * h / w),
            (None, Some(b)) => (b as f64 * w / h, b as f64),
            (Some(a), Some(b)) => (a as f64, b as f64),
        };
        let [px, py] = [px, py].map(|v| (v * self.scale).round());
        let [width, height] = [px, py].map(|v| v + margin * 2.0);
        if px < 1.0
            || py < 1.0
            || !width.is_finite()
            || !height.is_finite()
            || width.max(height) > 10_000_000.0
        {
            return Err(invalid(
                "dimensions",
                "Choose width, height and scale yielding 1 to 10000000 pixels per side.",
            ));
        }
        // Expand the viewBox for letterboxing so a solid background fills the whole page.
        let units = (w / px).max(h / py);
        let (vw, vh) = (width * units, height * units);
        let [x, y, w, h] = [(x0 + x1 - vw) / 2.0, (y0 + y1 - vh) / 2.0, vw, vh].map(num);
        let [width, height] = [width, height].map(num);
        let background = match self.background {
            None => String::new(),
            Some(rgb) => {
                let fill = if rgb == [255; 3] {
                    "white".to_owned()
                } else {
                    let [r, g, b] = rgb;
                    format!("#{r:02x}{g:02x}{b:02x}")
                };
                format!(
                    "<rect x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" fill=\"{fill}\"/>\n"
                )
            }
        };
        // A transparent SVG inherits the surrounding document's text colour.
        let color = self
            .background
            .map(|_| format!(r#" color="{}""#, self.ink()))
            .unwrap_or_default();
        Ok(format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\"{color} role=\"img\" viewBox=\"{x} {y} {w} {h}\" width=\"{width}\" height=\"{height}\">\n{metadata}{background}{body}</svg>\n"
        ))
    }
}
