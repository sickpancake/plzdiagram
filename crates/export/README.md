# Export a resolved diagram

Use the repository's pinned Rust toolchain. The renderer runs headlessly.
It requires no system fonts, browser or separate conversion program.

```sh
cargo run --bin render -- examples/electrical/series-loop.json out.svg --padding 24
cargo run --bin render -- examples/electrical/series-loop.json out.png --width 1920 --height 1080 --transparent
cargo run --bin render -- examples/electrical/series-loop.json out.layout.json --pretty
cargo run --bin render -- examples/electrical/series-loop.json out.pdf --margin 18
cargo run --bin render -- examples/electrical/series-loop.json out.bin --format png --scale 2 --background '#eef6ff'
```

The CLI reads an input spec and resolves an electrical series-parallel circuit or flowchart once.
The library accepts a borrowed `ResolvedLayout` directly.

```rust
use std::path::Path;
use plzdiagram_core::ResolvedLayout;
use plzdiagram_export::{ExportError, ExportFormat, ExportOptions, Exporter};

fn save(layout: &ResolvedLayout) -> Result<Vec<u8>, ExportError> {
    let mut options = ExportOptions::default();
    options.canvas.width = Some(1200);
    options.canvas.background = None;
    let png = options.export(layout, ExportFormat::Png)?;
    options.write_file(layout, Path::new("diagram.svg"), None, None)?;
    Ok(png)
}
```

For file input pass `Some(&source)` as the last argument, where `source` is
the open `same_file::Handle` used to read the spec. The CLI does this to
reject input aliases including hard links. The writer encodes in memory,
syncs a temporary file in the output directory and renames it into place.
Use a regular writable destination. Symlinks and read-only files are refused.
On Unix, new exports use normal file permissions (mode `0666` filtered by the
process umask, typically `0644`). Replacing a writable file preserves its
read, write and execute bits. The replacement is a new file, so ownership
and custom access control lists are not copied.

## Colour themes

Use `Canvas::light()` (the default) or `Canvas::dark()`. A custom RGB background
automatically selects black or white ink. Transparent SVGs use `currentColor`
and inherit the text colour when embedded inline.

```sh
cargo run --locked --bin render -- examples/electrical/meters.json meters-dark.svg --background '#111827'
```

## Visible titles and captions

In Rust, pass `DrawingOptions` to `ExportOptions::export_with_options` for
SVG, PNG or PDF. Set `show_title: true` to display the spec title beneath
the diagram and `caption: Some("…")` to add a separate line of text.
Both options default to hidden. Layout JSON excludes presentation settings.

## Readability

Set `DrawingOptions::large_text` for larger labels and meter letters.
Set `high_contrast` for heavier strokes and a solid black or white
background chosen from the canvas theme. These settings also work together.

```rust
let options = plzdiagram_export::DrawingOptions {
    high_contrast: true,
    large_text: true,
    ..Default::default()
};
```

## Options

| Option | Behavior |
| --- | --- |
| `--format` | Overrides case-insensitive extension inference. Accepts `svg`, `png`, `pdf`, `json` or `layout.json`. |
| `--padding` | 20 drawing units on each side by default. Nonnegative. At least 1.5 units are reserved for strokes. |
| `--width`, `--height` | Positive integer CSS pixels. Default is 3 px per drawing unit. One side sets the other proportionally. Two sides center the drawing with extra space as needed. |
| `--scale` | Positive multiplier applied to both dimensions after sizing, default 1. Round to the nearest whole pixel. |
| `--background`, `--transparent` | Choose one. Default white, or supply a quoted `#rrggbb` color. |
| `--margin` | PDF only. Add this many points around the scaled canvas on every side. Default 0. |
| `--pretty` | Indent layout JSON. Default compact. JSON accepts no drawing flags. |

Run `render --help` for syntax. Diagram issues use JSON on stdout and exit 1.
Usage, file and conversion errors use stderr and exit 2.

## Output and limits

- [SVG](../../examples/electrical/series-loop.svg) preserves text and uses the
  viewer's sans-serif font. The drawing uses component labels or IDs and
  estimates text bounds. Very long labels can overlap adjacent parts.
- [PNG](../../examples/electrical/series-loop.png) uses resvg with antialiasing.
  Limits are 16,384 pixels per side and 32 million pixels total, before allocation.
- [PDF](../../examples/electrical/series-loop.pdf) uses svg2pdf at 96 CSS pixels
  per inch, up to 14,400 points per side. Text is outlined and cannot be selected.
  PNG and PDF use Ubuntu Light from `epaint_default_fonts` for consistent
  rendering. Characters outside that font's coverage may be missing.
- [Layout JSON](../../examples/electrical/series-loop.layout.json) serializes
  the [resolved contract](../../schemas/README.md), including version,
  source spec with labels and properties, node bounds, ports and ordered
  routes. Canvas and label coordinates are computed during drawing and have
  no fields in the schema. Use the embedded `spec` to recover input.
  Both 2D and 3D layouts can be serialized from Rust. Drawing currently
  supports 2D electrical and flowchart scenes.
