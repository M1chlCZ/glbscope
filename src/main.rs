//! Inspect GLB files from the command line and check them against a budget.

use anyhow::{Context, Result, bail};
use clap::Parser;
use glbscope::{
    Budget, FileFinding, FileResult, SCHEMA_VERSION, ScanDiff, ScanReport, check, diff_scans,
    inspect,
};
use std::path::PathBuf;
use std::process::ExitCode;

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
    /// Print one JSON document instead of a table.
    #[arg(long)]
    json: bool,
    /// Only print findings and the summary.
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
    for file in &files {
        let path = file.display().to_string();
        match std::fs::read(file)
            .map_err(|error| error.to_string())
            .and_then(|bytes| inspect(&bytes).map_err(|error| format!("{error:#}")))
        {
            Ok(report) => {
                let findings = match &budget {
                    Some(budget) => check(&report, budget),
                    None => Vec::new(),
                };
                total_findings += findings.len() as u64;
                if baseline.is_none() && !args.json && !args.quiet {
                    println!(
                        "{path}  {} bytes  {} triangles  {} vertices  {} nodes  {} textures",
                        report.file_bytes,
                        report.triangles,
                        report.vertices,
                        report.nodes,
                        report.textures,
                    );
                }
                if baseline.is_none() && !args.json {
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
    };

    if let Some(baseline) = &baseline {
        let diff = diff_scans(baseline, &scan);
        if args.json {
            println!("{}", serde_json::to_string_pretty(&diff)?);
        } else if !args.quiet {
            print_diff(&diff);
        }
        return Ok(if errors > 0 {
            ExitCode::from(2)
        } else if diff.regression {
            ExitCode::from(1)
        } else {
            ExitCode::SUCCESS
        });
    }

    if args.json {
        println!("{}", serde_json::to_string_pretty(&scan)?);
    } else if !args.quiet {
        println!(
            "{} files, {} findings, {} errors",
            scan.files.len(),
            total_findings,
            errors
        );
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

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(error) => {
            eprintln!("glbscope: {error:#}");
            ExitCode::from(2)
        }
    }
}
