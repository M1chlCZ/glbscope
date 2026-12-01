//! Inspect GLB files from the command line and check them against a budget.

use anyhow::{Context, Result, bail};
use clap::{Parser, ValueEnum};
use glbscope::{
    Budget, FileFinding, FileResult, SCHEMA_VERSION, ScanDiff, ScanReport, check, diff_scans,
    inspect,
};
use serde_json::json;
use std::path::PathBuf;
use std::process::ExitCode;

mod html;

/// Output format written by the command line tool.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
enum Format {
    /// One line per file plus a summary.
    Text,
    /// One JSON scan document.
    Json,
    /// A Markdown report with a findings table.
    Markdown,
    /// A SARIF 2.1.0 document for code scanning.
    Sarif,
    /// A self-contained HTML report.
    Html,
    /// A JUnit XML report for CI test dashboards.
    Junit,
}

/// Inspect GLB files and check them against a budget.
#[derive(Parser)]
#[command(name = "glbscope", version, about)]
struct Args {
    /// Budget file in TOML format.
    #[arg(long)]
    budget: Option<PathBuf>,
    /// Baseline report from an earlier --json run.
    #[arg(long, value_name = "REPORT")]
    baseline: Option<PathBuf>,
    /// Output format. Defaults to text.
    #[arg(long, value_enum)]
    format: Option<Format>,
    /// Print one JSON document instead of a table (alias for --format json).
    #[arg(long)]
    json: bool,
    /// Only print findings and the summary in text format.
    #[arg(long)]
    quiet: bool,
    /// Files or directories to scan.
    #[arg(required = true)]
    paths: Vec<PathBuf>,
}

fn collect_files(paths: &[PathBuf]) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for path in paths {
        if path.is_dir() {
            for entry in walkdir::WalkDir::new(path)
                .follow_links(false)
                .into_iter()
                .filter_map(|entry| entry.ok())
            {
                let candidate = entry.path();
                if candidate.is_file()
                    && candidate
                        .extension()
                        .is_some_and(|extension| extension.eq_ignore_ascii_case("glb"))
                {
                    files.push(candidate.to_path_buf());
                }
            }
        } else {
            files.push(path.clone());
        }
    }
    files.sort();
    files
}

fn run() -> Result<ExitCode> {
    let args = Args::parse();
    let format = args.format.unwrap_or(if args.json {
        Format::Json
    } else {
        Format::Text
    });
    if args.baseline.is_some() && matches!(format, Format::Markdown | Format::Sarif | Format::Junit)
    {
        bail!("--baseline supports the text, json and html formats only");
    }
    let budget = match &args.budget {
        Some(path) => {
            let text = std::fs::read_to_string(path)
                .with_context(|| format!("cannot read budget file {}", path.display()))?;
            Some(Budget::from_toml(&text)?)
        }
        None => None,
    };
    let baseline = match &args.baseline {
        Some(path) => {
            let text = std::fs::read_to_string(path)
                .with_context(|| format!("cannot read baseline file {}", path.display()))?;
            let report: ScanReport = serde_json::from_str(&text)
                .with_context(|| format!("invalid baseline file {}", path.display()))?;
            if report.schema_version > SCHEMA_VERSION {
                bail!(
                    "baseline schema version {} is newer than supported version {}",
                    report.schema_version,
                    SCHEMA_VERSION
                );
            }
            Some(report)
        }
        None => None,
    };

    let files = collect_files(&args.paths);
    let mut results = Vec::new();
    let mut total_findings = 0u64;
    let mut errors = 0u64;
    let mut draco_files = 0u64;
    let mut meshopt_files = 0u64;
    for file in &files {
        let path = file.display().to_string();
        match std::fs::read(file)
            .map_err(|error| error.to_string())
            .and_then(|bytes| inspect(&bytes).map_err(|error| format!("{error:#}")))
        {
            Ok(report) => {
                if report.draco {
                    draco_files += 1;
                }
                if report.meshopt {
                    meshopt_files += 1;
                }
                let findings = match &budget {
                    Some(budget) => check(&report, budget),
                    None => Vec::new(),
                };
                total_findings += findings.len() as u64;
                if baseline.is_none() && format == Format::Text && !args.quiet {
                    println!(
                        "{path}  {} bytes  {} triangles  {} vertices  {} nodes  {} textures",
                        report.file_bytes,
                        report.triangles,
                        report.vertices,
                        report.nodes,
                        report.textures,
                    );
                }
                if baseline.is_none() && format == Format::Text {
                    print_findings(&findings);
                }
                results.push(FileResult {
                    path,
                    report: Some(report),
                    error: None,
                    findings,
                });
            }
            Err(message) => {
                errors += 1;
                eprintln!("{path}: {message}");
                results.push(FileResult {
                    path,
                    report: None,
                    error: Some(message),
                    findings: Vec::new(),
                });
            }
        }
    }

    let scan = ScanReport {
        schema_version: SCHEMA_VERSION,
        files: results,
        findings: total_findings,
        errors,
        draco_files,
        meshopt_files,
    };

    if let Some(baseline) = &baseline {
        let diff = diff_scans(baseline, &scan);
        match format {
            Format::Json => println!("{}", serde_json::to_string_pretty(&diff)?),
            Format::Html => println!("{}", html::render_html(&scan, Some(&diff))),
            _ => {
                if !args.quiet {
                    print_diff(&diff);
                }
            }
        }
        return Ok(if errors > 0 {
            ExitCode::from(2)
        } else if diff.regression {
            ExitCode::from(1)
        } else {
            ExitCode::SUCCESS
        });
    }

    match format {
        Format::Text => {
            if !args.quiet {
                println!(
                    "{} files, {} findings, {} errors, {} with draco, {} with meshopt",
                    scan.files.len(),
                    total_findings,
                    errors,
                    draco_files,
                    meshopt_files
                );
            }
        }
        Format::Json => println!("{}", serde_json::to_string_pretty(&scan)?),
        Format::Markdown => print_markdown(&scan),
        Format::Sarif => println!("{}", sarif_document(&scan)?),
        Format::Html => println!("{}", html::render_html(&scan, None)),
        Format::Junit => println!("{}", junit_document(&scan)),
    }

    Ok(if errors > 0 {
        ExitCode::from(2)
    } else if total_findings > 0 {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    })
}

fn print_findings(findings: &[glbscope::Finding]) {
    for finding in findings {
        match &finding.detail {
            Some(detail) => println!(
                "  {} {} > {} ({detail})",
                finding.rule, finding.actual, finding.limit
            ),
            None => println!("  {} {} > {}", finding.rule, finding.actual, finding.limit),
        }
    }
}

fn print_diff(diff: &ScanDiff) {
    for path in &diff.added {
        println!("added {path}");
    }
    for path in &diff.removed {
        println!("removed {path}");
    }
    for delta in &diff.changed {
        if let Some(bytes) = &delta.bytes {
            println!("{} bytes {} -> {}", delta.path, bytes.from, bytes.to);
        }
        if let Some(triangles) = &delta.triangles {
            println!(
                "{} triangles {} -> {}",
                delta.path, triangles.from, triangles.to
            );
        }
        if let Some(nodes) = &delta.nodes {
            println!("{} nodes {} -> {}", delta.path, nodes.from, nodes.to);
        }
        for texture in &delta.textures {
            let name = match &texture.name {
                Some(name) => format!(" \"{name}\""),
                None => String::new(),
            };
            if let Some(width) = &texture.width {
                println!(
                    "{} texture {}{name} width {} -> {}",
                    delta.path,
                    texture.index,
                    dimension_label(width.from),
                    dimension_label(width.to),
                );
            }
            if let Some(height) = &texture.height {
                println!(
                    "{} texture {}{name} height {} -> {}",
                    delta.path,
                    texture.index,
                    dimension_label(height.from),
                    dimension_label(height.to),
                );
            }
        }
    }
    for change in &diff.new_findings {
        print_finding_change("new finding", change);
    }
    for change in &diff.removed_findings {
        print_finding_change("resolved finding", change);
    }
    let unchanged = diff.added.is_empty()
        && diff.removed.is_empty()
        && diff.changed.is_empty()
        && diff.new_findings.is_empty()
        && diff.removed_findings.is_empty();
    if unchanged {
        println!("no changes against baseline");
    } else if diff.regression {
        println!("baseline regression detected");
    } else {
        println!("changes against baseline, no regression");
    }
}

fn print_finding_change(kind: &str, change: &FileFinding) {
    match &change.finding.detail {
        Some(detail) => println!(
            "{} {kind} {} {} > {} ({detail})",
            change.path, change.finding.rule, change.finding.actual, change.finding.limit
        ),
        None => println!(
            "{} {kind} {} {} > {}",
            change.path, change.finding.rule, change.finding.actual, change.finding.limit
        ),
    }
}

fn dimension_label(value: Option<u32>) -> String {
    value.map_or_else(|| "none".to_string(), |value| value.to_string())
}

fn print_markdown(scan: &ScanReport) {
    println!("# glbscope report");
    println!();
    println!(
        "{} files, {} findings, {} errors, {} with draco, {} with meshopt",
        scan.files.len(),
        scan.findings,
        scan.errors,
        scan.draco_files,
        scan.meshopt_files
    );
    println!();
    println!("| File | Metric | Found | Budget |");
    println!("| --- | --- | --- | --- |");
    for file in &scan.files {
        for finding in &file.findings {
            println!(
                "| {} | {} | {} | {} |",
                file.path, finding.rule, finding.actual, finding.limit
            );
        }
    }
    println!();
    if scan.errors > 0 {
        println!("Result: ERROR ({})", count_label(scan.errors, "error"));
    } else if scan.findings > 0 {
        println!("Result: FAIL ({})", count_label(scan.findings, "finding"));
    } else {
        println!("Result: PASS");
    }
}

fn count_label(count: u64, singular: &str) -> String {
    if count == 1 {
        format!("{count} {singular}")
    } else {
        format!("{count} {singular}s")
    }
}

fn sarif_document(scan: &ScanReport) -> Result<String> {
    let mut rule_ids: Vec<String> = Vec::new();
    let mut rules = Vec::new();
    let mut results = Vec::new();
    for file in &scan.files {
        for finding in &file.findings {
            let rule = finding.rule.as_str();
            if !rule_ids.contains(&finding.rule) {
                rule_ids.push(finding.rule.clone());
                rules.push(json!({
                    "id": rule,
                    "shortDescription": {"text": rule_description(rule)},
                }));
            }
            let mut message = format!("{} {} > {}", rule, finding.actual, finding.limit);
            if let Some(detail) = &finding.detail {
                message.push_str(&format!(" ({detail})"));
            }
            results.push(json!({
                "ruleId": rule,
                "level": "error",
                "message": {"text": message},
                "locations": [{
                    "physicalLocation": {
                        "artifactLocation": {"uri": file.path},
                    },
                }],
            }));
        }
    }
    let document = json!({
        "$schema": "https://json.schemastore.org/sarif-2.1.0.json",
        "version": "2.1.0",
        "runs": [{
            "tool": {
                "driver": {
                    "name": "glbscope",
                    "version": env!("CARGO_PKG_VERSION"),
                    "informationUri": env!("CARGO_PKG_REPOSITORY"),
                    "rules": rules,
                },
            },
            "results": results,
            "properties": {
                "files": scan.files.len(),
                "findings": scan.findings,
                "errors": scan.errors,
                "dracoFiles": scan.draco_files,
                "meshoptFiles": scan.meshopt_files,
            },
        }],
    });
    Ok(serde_json::to_string_pretty(&document)?)
}

fn junit_document(scan: &ScanReport) -> String {
    let failures = scan
        .files
        .iter()
        .filter(|file| !file.findings.is_empty())
        .count();
    let errors = scan
        .files
        .iter()
        .filter(|file| file.error.is_some())
        .count();
    let mut document = String::new();
    document.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    document.push_str(&format!(
        "<testsuite name=\"glbscope\" tests=\"{}\" failures=\"{failures}\" errors=\"{errors}\" skipped=\"0\">\n",
        scan.files.len()
    ));
    for file in &scan.files {
        let path = xml_escape(&file.path);
        if let Some(error) = &file.error {
            document.push_str(&format!(
                "  <testcase classname=\"glbscope\" name=\"{path}\">\n    <error message=\"{}\"/>\n  </testcase>\n",
                xml_escape(error)
            ));
            continue;
        }
        if file.findings.is_empty() {
            document.push_str(&format!(
                "  <testcase classname=\"glbscope\" name=\"{path}\"/>\n"
            ));
            continue;
        }
        let mut messages = Vec::with_capacity(file.findings.len());
        for finding in &file.findings {
            let mut message = format!("{} {} > {}", finding.rule, finding.actual, finding.limit);
            if let Some(detail) = &finding.detail {
                message.push_str(&format!(" ({detail})"));
            }
            messages.push(message);
        }
        let summary = xml_escape(&messages.join("\n"));
        document.push_str(&format!(
            "  <testcase classname=\"glbscope\" name=\"{path}\">\n    <failure message=\"{summary}\"/>\n  </testcase>\n"
        ));
    }
    document.push_str("</testsuite>\n");
    document
}

fn xml_escape(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&apos;"),
            other => escaped.push(other),
        }
    }
    escaped
}

fn rule_description(rule: &str) -> String {
    match rule {
        "max_bytes" => "File size exceeds max_bytes.".to_string(),
        "max_triangles" => "Triangle count exceeds max_triangles.".to_string(),
        "max_vertices" => "Vertex count exceeds max_vertices.".to_string(),
        "max_nodes" => "Node count exceeds max_nodes.".to_string(),
        "max_materials" => "Material count exceeds max_materials.".to_string(),
        "max_textures" => "Texture count exceeds max_textures.".to_string(),
        "max_texture_bytes" => "Embedded image bytes exceed max_texture_bytes.".to_string(),
        "max_texture_width" => "Texture width exceeds max_texture_width.".to_string(),
        "max_texture_height" => "Texture height exceeds max_texture_height.".to_string(),
        "require_power_of_two" => "Texture dimensions are not powers of two.".to_string(),
        other => {
            if let Some(extension) = other.strip_prefix("allowed_extensions:") {
                format!("Extension {extension} is not listed in allowed_extensions.")
            } else if let Some(extension) = other.strip_prefix("required_extensions:") {
                format!("Required extension {extension} is missing.")
            } else {
                format!("Budget rule {other} is violated.")
            }
        }
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(error) => {
            eprintln!("glbscope: {error:#}");
            ExitCode::from(2)
        }
    }
}
