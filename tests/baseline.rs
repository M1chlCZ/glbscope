use glbscope::{
    Budget, Delta, DimensionDelta, FileResult, SCHEMA_VERSION, ScanDiff, ScanReport, check,
    diff_scans, inspect,
};
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn glb(json: &str, bin: &[u8]) -> Vec<u8> {
    let mut json_bytes = json.as_bytes().to_vec();
    while json_bytes.len() % 4 != 0 {
        json_bytes.push(b' ');
    }
    let mut bin_bytes = bin.to_vec();
    while bin_bytes.len() % 4 != 0 {
        bin_bytes.push(0);
    }
    let total = 12
        + 8
        + json_bytes.len()
        + if bin_bytes.is_empty() {
            0
        } else {
            8 + bin_bytes.len()
        };
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(&0x4654_6C67u32.to_le_bytes());
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(&0x4E4F_534Au32.to_le_bytes());
    out.extend_from_slice(&json_bytes);
    if !bin_bytes.is_empty() {
        out.extend_from_slice(&(bin_bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(&0x004E_4942u32.to_le_bytes());
        out.extend_from_slice(&bin_bytes);
    }
    out
}

fn model(triangles: u64) -> Vec<u8> {
    model_with_generator(triangles, "fixture")
}

fn model_with_generator(triangles: u64, generator: &str) -> Vec<u8> {
    let json = format!(
        r#"{{
  "asset": {{"version": "2.0", "generator": "{generator}"}},
  "meshes": [{{"primitives": [{{"attributes": {{"POSITION": 0}}, "indices": 1}}]}}],
  "accessors": [{{"count": {vertices}}}, {{"count": {vertices}}}]
}}"#,
        vertices = triangles * 3
    );
    glb(&json, &[])
}

fn png(width: u32, height: u32) -> Vec<u8> {
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    out.extend_from_slice(&13u32.to_be_bytes());
    out.extend_from_slice(b"IHDR");
    out.extend_from_slice(&width.to_be_bytes());
    out.extend_from_slice(&height.to_be_bytes());
    out.extend_from_slice(&[8, 6, 0, 0, 0]);
    out.extend_from_slice(&[0, 0, 0, 0]);
    out
}

fn textured(width: u32, height: u32) -> Vec<u8> {
    let image = png(width, height);
    let json = format!(
        r#"{{
  "asset": {{"version": "2.0"}},
  "textures": [{{"name": "bark", "source": 0}}],
  "images": [{{"mimeType": "image/png", "bufferView": 0}}],
  "bufferViews": [{{"byteOffset": 0, "byteLength": {length}}}],
  "buffers": [{{"byteLength": {length}}}]
}}"#,
        length = image.len()
    );
    glb(&json, &image)
}

fn scan_document(path: &str, bytes: &[u8], budget: &Budget) -> ScanReport {
    let report = inspect(bytes).expect("inspect");
    let findings = check(&report, budget);
    let count = findings.len() as u64;
    let draco_files = u64::from(report.draco);
    let meshopt_files = u64::from(report.meshopt);
    ScanReport {
        schema_version: SCHEMA_VERSION,
        files: vec![FileResult {
            path: path.to_string(),
            report: Some(report),
            error: None,
            findings,
        }],
        findings: count,
        errors: 0,
        draco_files,
        meshopt_files,
    }
}

fn workspace(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("glbscope-baseline-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("workspace");
    dir
}

fn binary() -> Command {
    Command::new(env!("CARGO_BIN_EXE_glbscope"))
}

#[test]
fn library_diff_flags_growth_and_new_findings() {
    let relaxed = Budget::default();
    let baseline = scan_document("model.glb", &model(1), &relaxed);
    let current = scan_document("model.glb", &model(4), &relaxed);
    let diff = diff_scans(&baseline, &current);
    assert!(diff.regression);
    assert!(diff.added.is_empty());
    assert!(diff.removed.is_empty());
    assert_eq!(diff.changed.len(), 1);
    assert_eq!(diff.changed[0].triangles, Some(Delta { from: 1, to: 4 }));
    assert!(diff.new_findings.is_empty());

    let small = scan_document("model.glb", &model_with_generator(1, "a"), &relaxed);
    let large = scan_document(
        "model.glb",
        &model_with_generator(1, "a much longer generator"),
        &relaxed,
    );
    let diff = diff_scans(&small, &large);
    assert!(diff.regression);
    assert_eq!(diff.changed[0].triangles, None);
    assert!(
        diff.changed[0]
            .bytes
            .is_some_and(|bytes| bytes.to > bytes.from)
    );

    let strict = Budget {
        max_triangles: Some(0),
        ..Budget::default()
    };
    let with_finding = scan_document("model.glb", &model(1), &strict);
    let diff = diff_scans(&baseline, &with_finding);
    assert!(diff.regression);
    assert_eq!(diff.new_findings.len(), 1);
    assert_eq!(diff.new_findings[0].finding.rule, "max_triangles");

    let diff = diff_scans(&with_finding, &baseline);
    assert!(!diff.regression);
    assert_eq!(diff.removed_findings.len(), 1);
}

#[test]
fn library_diff_tracks_texture_dimensions() {
    let relaxed = Budget::default();
    let baseline = scan_document("model.glb", &textured(1024, 512), &relaxed);
    let current = scan_document("model.glb", &textured(2048, 512), &relaxed);
    let diff = diff_scans(&baseline, &current);
    assert!(!diff.regression);
    assert_eq!(diff.changed.len(), 1);
    assert_eq!(diff.changed[0].bytes, None);
    let texture = &diff.changed[0].textures[0];
    assert_eq!(texture.index, 0);
    assert_eq!(texture.name.as_deref(), Some("bark"));
    assert_eq!(
        texture.width,
        Some(DimensionDelta {
            from: Some(1024),
            to: Some(2048)
        })
    );
    assert_eq!(texture.height, None);
}

#[test]
fn baseline_round_trip_is_clean() {
    let dir = workspace("roundtrip");
    let model_path = dir.join("model.glb");
    let baseline = dir.join("baseline.json");
    fs::write(&model_path, model(1)).expect("write model");

    let report = binary()
        .arg("--json")
        .arg(&model_path)
        .output()
        .expect("run");
    assert_eq!(report.status.code(), Some(0));
    fs::write(&baseline, &report.stdout).expect("write baseline");

    let output = binary()
        .arg("--baseline")
        .arg(&baseline)
        .arg(&model_path)
        .output()
        .expect("run");
    assert_eq!(output.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("no changes against baseline"), "{stdout}");

    let output = binary()
        .arg("--json")
        .arg("--baseline")
        .arg(&baseline)
        .arg(&model_path)
        .output()
        .expect("run");
    assert_eq!(output.status.code(), Some(0));
    let diff: ScanDiff = serde_json::from_slice(&output.stdout).expect("diff json");
    assert!(!diff.regression);
    assert!(diff.added.is_empty() && diff.removed.is_empty() && diff.changed.is_empty());
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn baseline_detects_growth() {
    let dir = workspace("growth");
    let model_path = dir.join("model.glb");
    let baseline = dir.join("baseline.json");
    fs::write(&model_path, model(1)).expect("write model");

    let report = binary()
        .arg("--json")
        .arg(&model_path)
        .output()
        .expect("run");
    fs::write(&baseline, &report.stdout).expect("write baseline");

    fs::write(&model_path, model(4)).expect("grow model");
    let output = binary()
        .arg("--baseline")
        .arg(&baseline)
        .arg(&model_path)
        .output()
        .expect("run");
    assert_eq!(output.status.code(), Some(1));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("triangles 1 -> 4"), "{stdout}");
    assert!(stdout.contains("baseline regression detected"), "{stdout}");
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn baseline_detects_new_findings() {
    let dir = workspace("findings");
    let model_path = dir.join("model.glb");
    let baseline = dir.join("baseline.json");
    let budget = dir.join("budget.toml");
    fs::write(&model_path, model(1)).expect("write model");

    let report = binary()
        .arg("--json")
        .arg(&model_path)
        .output()
        .expect("run");
    fs::write(&baseline, &report.stdout).expect("write baseline");
    fs::write(&budget, "max_triangles = 0\n").expect("write budget");

    let output = binary()
        .arg("--json")
        .arg("--budget")
        .arg(&budget)
        .arg("--baseline")
        .arg(&baseline)
        .arg(&model_path)
        .output()
        .expect("run");
    assert_eq!(output.status.code(), Some(1));
    let diff: ScanDiff = serde_json::from_slice(&output.stdout).expect("diff json");
    assert!(diff.regression);
    assert_eq!(diff.new_findings.len(), 1);
    assert_eq!(diff.new_findings[0].finding.rule, "max_triangles");
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn baseline_reports_added_and_removed_files() {
    let dir = workspace("added-removed");
    let first = dir.join("first.glb");
    let second = dir.join("second.glb");
    let third = dir.join("third.glb");
    let baseline = dir.join("baseline.json");
    fs::write(&first, model(1)).expect("write first");
    fs::write(&second, model(2)).expect("write second");

    let report = binary().arg("--json").arg(&dir).output().expect("run");
    fs::write(&baseline, &report.stdout).expect("write baseline");

    fs::remove_file(&second).expect("remove second");
    let output = binary()
        .arg("--json")
        .arg("--baseline")
        .arg(&baseline)
        .arg(&dir)
        .output()
        .expect("run");
    assert_eq!(output.status.code(), Some(0));
    let diff: ScanDiff = serde_json::from_slice(&output.stdout).expect("diff json");
    assert!(!diff.regression);
    assert!(diff.added.is_empty());
    assert_eq!(diff.removed, vec![second.display().to_string()]);

    fs::write(&third, model(3)).expect("write third");
    let output = binary()
        .arg("--json")
        .arg("--baseline")
        .arg(&baseline)
        .arg(&dir)
        .output()
        .expect("run");
    assert_eq!(output.status.code(), Some(0));
    let diff: ScanDiff = serde_json::from_slice(&output.stdout).expect("diff json");
    assert!(!diff.regression);
    assert_eq!(diff.added, vec![third.display().to_string()]);
    assert_eq!(diff.removed, vec![second.display().to_string()]);
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn loads_baseline_without_compression_fields() {
    let text = r#"{
      "schema_version": 1,
      "files": [
        {
          "path": "model.glb",
          "report": {
            "file_bytes": 100,
            "json_bytes": 50,
            "bin_bytes": 0,
            "generator": null,
            "asset_version": "2.0",
            "extensions_used": [],
            "extensions_required": [],
            "scenes": 0,
            "nodes": 0,
            "meshes": 0,
            "primitives": 0,
            "accessors": 0,
            "materials": 0,
            "textures": 0,
            "images": 0,
            "animations": 0,
            "vertices": 0,
            "triangles": 0,
            "image_bytes": 0,
            "max_depth": 0,
            "bounds": null
          },
          "error": null,
          "findings": []
        }
      ],
      "findings": 0,
      "errors": 0
    }"#;
    let scan: ScanReport = serde_json::from_str(text).expect("scan report");
    let report = scan.files[0].report.as_ref().expect("report");
    assert!(!report.draco);
    assert!(!report.meshopt);
    assert_eq!(scan.draco_files, 0);
    assert_eq!(scan.meshopt_files, 0);
}

#[test]
fn json_report_carries_schema_and_texture_details() {
    let dir = workspace("schema");
    let model_path = dir.join("model.glb");
    let budget = dir.join("budget.toml");
    fs::write(&model_path, textured(1024, 512)).expect("write model");
    fs::write(&budget, "max_texture_width = 512\n").expect("write budget");

    let output = binary()
        .arg("--json")
        .arg("--budget")
        .arg(&budget)
        .arg(&model_path)
        .output()
        .expect("run");
    assert_eq!(output.status.code(), Some(1));
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).expect("json");
    assert_eq!(value["schema_version"], serde_json::json!(SCHEMA_VERSION));
    let texture = &value["files"][0]["report"]["texture_details"][0];
    assert_eq!(texture["index"], serde_json::json!(0));
    assert_eq!(texture["width"], serde_json::json!(1024));
    assert_eq!(texture["height"], serde_json::json!(512));
    let finding = &value["files"][0]["findings"][0];
    assert_eq!(finding["rule"], serde_json::json!("max_texture_width"));
    assert_eq!(finding["actual"], serde_json::json!(1024));
    assert_eq!(finding["limit"], serde_json::json!(512));
    assert_eq!(
        finding["detail"],
        serde_json::json!("texture 0 \"bark\": width 1024 px, allowed 512 px")
    );

    let loaded: ScanReport = serde_json::from_slice(&output.stdout).expect("scan report");
    assert_eq!(loaded.schema_version, SCHEMA_VERSION);
    fs::remove_dir_all(&dir).ok();
}
