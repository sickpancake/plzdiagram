//! Exit 1 with diagram issues on stdout, 2 for usage, input or export failures.

use std::{collections::BTreeSet, io, path::Path, process::ExitCode};

use plzdiagram_core::{DiagramSpec, Issue};
use plzdiagram_domains::resolve_layout;
use plzdiagram_export::{ExportError, ExportFormat, ExportOptions};
use same_file::Handle;

const USAGE: &str = "usage: render <spec.json> <out.svg|png|layout.json|pdf> [options]
  --format svg|png|json|pdf     override output extension
  --width PX --height PX        fit inside a canvas, preserving aspect ratio
  --scale FACTOR --padding UNITS
  --transparent | --background '#rrggbb'
  --pretty                      indent resolved JSON
  --margin POINTS               additional PDF page margin";

fn main() -> ExitCode {
    let args = std::env::args_os()
        .skip(1)
        .map(|arg| arg.into_string())
        .collect::<Result<Vec<_>, _>>();
    let Ok(args) = args else {
        return fail("paths and arguments must be UTF-8");
    };
    if matches!(args.as_slice(), [flag] if flag == "--help" || flag == "-h") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    match run(&args) {
        Ok(status) => status,
        Err(message) => fail(&message),
    }
}

fn run(args: &[String]) -> Result<ExitCode, String> {
    let mut options = ExportOptions::default();
    let mut format = None;
    let mut paths = Vec::new();
    let mut seen = BTreeSet::new();
    let mut args = args.iter().map(String::as_str);
    while let Some(arg) = args.next() {
        if arg == "--" {
            paths.extend(args);
            break;
        }
        if !arg.starts_with('-') {
            paths.push(arg);
            continue;
        }
        if !seen.insert(arg) {
            return Err(format!("duplicate option {arg}"));
        }
        let mut value = || args.next().ok_or_else(|| format!("{arg} requires a value"));
        let invalid = || format!("invalid number for {arg}. See render --help.");
        match arg {
            "--format" => format = Some(value()?.parse()?),
            "--width" => options.canvas.width = Some(value()?.parse().map_err(|_| invalid())?),
            "--height" => options.canvas.height = Some(value()?.parse().map_err(|_| invalid())?),
            "--scale" => options.canvas.scale = value()?.parse().map_err(|_| invalid())?,
            "--padding" => options.canvas.padding = value()?.parse().map_err(|_| invalid())?,
            "--margin" => options.pdf_margin = value()?.parse().map_err(|_| invalid())?,
            "--pretty" => options.pretty = true,
            "--transparent" => options.canvas.background = None,
            "--background" => {
                let color = value()?
                    .strip_prefix('#')
                    .filter(|s| s.len() == 6 && s.bytes().all(|c| c.is_ascii_hexdigit()))
                    .ok_or("use --background '#rrggbb', for example '#ffffff'")?;
                let [_, r, g, b] = u32::from_str_radix(color, 16)
                    .map_err(|e| e.to_string())?
                    .to_be_bytes();
                options.canvas.background = Some([r, g, b]);
            }
            _ => return Err(format!("unknown option {arg}\n{USAGE}")),
        }
    }
    let [input, output] = paths.as_slice() else {
        return Err(USAGE.into());
    };
    let format = format
        .or_else(|| ExportFormat::infer(Path::new(output)))
        .ok_or_else(|| ExportError::UnsupportedFormat.to_string())?;
    if seen.contains("--transparent") && seen.contains("--background") {
        return Err("choose either --transparent or --background".into());
    }
    if format != ExportFormat::Pdf && seen.contains("--margin") {
        return Err("--margin applies only to PDF".into());
    }
    if format == ExportFormat::LayoutJson
        && seen
            .iter()
            .any(|arg| !matches!(*arg, "--format" | "--pretty"))
    {
        return Err("layout JSON accepts only --format and --pretty".into());
    }
    Ok(render(input, output, format, options))
}

fn render(input: &str, output: &str, format: ExportFormat, options: ExportOptions) -> ExitCode {
    let source = match std::fs::File::open(input).and_then(Handle::from_file) {
        Ok(file) => file,
        Err(error) => return fail(&format!("cannot open {input}: {error}")),
    };
    let spec: DiagramSpec =
        match io::read_to_string(source.as_file()).map(|text| serde_json::from_str(&text)) {
            Ok(Ok(spec)) => spec,
            Ok(Err(error)) => return fail(&format!("{input} is not a valid spec: {error}")),
            Err(error) => return fail(&format!("cannot read {input}: {error}")),
        };
    let resolved = match resolve_layout(&spec) {
        Ok(layout) => layout,
        Err(found) => return issues(&found),
    };
    match options.write_file(&resolved, Path::new(output), Some(format), Some(&source)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(ExportError::Diagram(mut issue)) => {
            if let Some(path) = issue.path.strip_prefix("/spec/") {
                issue.path = format!("/{path}");
            }
            issues(&[issue])
        }
        Err(error) => fail(&format!("{output}: {error}")),
    }
}

fn issues(found: &[Issue]) -> ExitCode {
    println!(
        "{}",
        serde_json::to_string_pretty(found).expect("issues serialize")
    );
    ExitCode::from(1)
}

fn fail(message: &str) -> ExitCode {
    eprintln!("{message}");
    ExitCode::from(2)
}
