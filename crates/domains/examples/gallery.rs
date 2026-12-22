//! Generate the offline gallery with `cargo run --locked -p plzdiagram-domains --example gallery`.
use plzdiagram_core::{DiagramSpec, ExportFormat, Exporter, ResolvedLayout};
use plzdiagram_domains::electrical::{layout::layout, svg::SvgExporter};
use std::{error::Error, fmt::Write, fs, path::Path};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn inputs(dir: &Path, files: &mut Vec<String>, root: &Path) -> Result<()> {
    for item in fs::read_dir(dir)? {
        let item = item?;
        let path = item.path();
        let kind = item.file_type()?;
        if kind.is_dir() && path != root.join("broken") {
            inputs(&path, files, root)?;
        } else if kind.is_file() && path.extension().is_some_and(|ext| ext == "json") {
            let relative = path
                .strip_prefix(root)?
                .to_str()
                .ok_or("non-UTF-8 path")?
                .replace('\\', "/");
            if relative.ends_with(".issues.json") {
                continue;
            }
            // A resolved scene is also a useful example if no spec accompanies it.
            if let Some(stem) = relative.strip_suffix(".layout.json")
                && root.join(format!("{stem}.json")).is_file()
            {
                continue;
            }
            files.push(relative);
        }
    }
    Ok(())
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn generate(root: &Path) -> Result<String> {
    let mut files = vec![];
    inputs(root, &mut files, root)?;
    files.sort();
    let mut cards = String::new();
    let mut other = String::new();
    let mut count = 0;
    for name in files {
        let data = fs::read(root.join(&name))?;
        let href = escape(&name);
        let source = escape(&serde_json::to_string(&serde_json::from_slice::<
            serde_json::Value,
        >(&data)?)?);
        let scene = if name.ends_with(".layout.json") {
            serde_json::from_slice::<ResolvedLayout>(&data)?
        } else {
            let spec: DiagramSpec = serde_json::from_slice(&data)?;
            if spec.domain != "electrical" {
                let title = escape(spec.title.as_deref().unwrap_or(&name));
                writeln!(
                    other,
                    r#"<a href="./{href}" data-source="{source}">{title} · JSON</a>"#
                )?;
                continue;
            }
            let issues = plzdiagram_domains::validate(&spec);
            if !issues.is_empty() {
                return Err(format!("{name} {issues:?}").into());
            }
            layout(&spec).map_err(|issues| format!("{name} {issues:?}"))?
        };
        let bytes = SvgExporter
            .export(&scene, ExportFormat::Svg)
            .map_err(|issue| format!("{name} {issue:?}"))?;
        let svg = String::from_utf8(bytes)?.replace('\n', " ");
        let title = escape(scene.spec.title.as_deref().unwrap_or(&name));
        let parts = scene.spec.nodes.len();
        let keywords = escape(
            &scene
                .spec
                .nodes
                .iter()
                .map(|n| n.kind.as_str())
                .collect::<Vec<_>>()
                .join(" "),
        );
        count += 1;
        writeln!(
            cards,
            r#"<article data-tags="{keywords}">
<button class="preview" aria-label="Enlarge {title}">{svg}</button>
<div><span>{count:02} &nbsp; / &nbsp; {parts} parts</span> <a href="./{href}" data-source="{source}">JSON ↓</a></div>
<h2>{title}</h2>
</article>"#
        )?;
    }
    let template = include_str!("gallery.html").replace("@COUNT@", &count.to_string());
    let (top, rest) = template.split_once("@CARDS@").unwrap();
    let (mid, bottom) = rest.split_once("@OTHER@").unwrap();
    Ok(format!("{top}{cards}{mid}{other}{bottom}"))
}

fn main() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let html = generate(&root)?;
    fs::write(root.join("gallery.html"), html)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_gallery_has_one_preview_per_electrical_input() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
        let page = generate(&root).unwrap();
        assert_eq!(
            page.matches("<svg ").count(),
            page.matches("<article ").count()
        );
        assert_eq!(
            page.matches("href=\"./electrical/series-loop.json\"")
                .count(),
            1
        );
        assert!(!page.contains("series-loop.layout.json"));
        assert!(!page.contains("./broken/"));
        assert!(!page.contains(".issues.json"));
        assert!(page.contains("href=\"./demo/led_resistor.json\""));
        assert!(page.contains("href=\"./electrical/school/lamps-series.json\""));
        assert!(page.contains("href=\"./hello.json\""));
        assert_eq!(
            page.matches("data-source=").count(),
            page.matches("href=\"./").count()
        );
        assert!(
            page == fs::read_to_string(root.join("gallery.html")).unwrap(),
            "Rebuild examples/gallery.html with cargo run --locked --example gallery"
        );
    }

    #[test]
    fn escape_attribute_and_text_delimiters() {
        assert_eq!(escape("\"<A&B>\""), "&quot;&lt;A&amp;B&gt;&quot;");
    }
}
