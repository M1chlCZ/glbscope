use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn glb(json: &str) -> Vec<u8> {
    let mut json_bytes = json.as_bytes().to_vec();
    while json_bytes.len() % 4 != 0 {
        json_bytes.push(b' ');
    }
    let total = 12 + 8 + json_bytes.len();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(&0x4654_6C67u32.to_le_bytes());
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(&0x4E4F_534Au32.to_le_bytes());
    out.extend_from_slice(&json_bytes);
    out
}

const TRIANGLE: &str = r#"{
  "asset": {"version": "2.0"},
  "scenes": [{"nodes": [0]}],
  "nodes": [{"mesh": 0}],
  "meshes": [{"primitives": [{"attributes": {"POSITION": 0}, "indices": 1}]}],
  "accessors": [{"count": 3}, {"count": 3}]
}"#;

const DRACO: &str = r#"{
  "asset": {"version": "2.0"},
  "extensionsUsed": ["KHR_draco_mesh_compression"],
  "extensionsRequired": ["KHR_draco_mesh_compression"],
  "meshes": [{"primitives": [{"attributes": {"POSITION": 0}, "extensions": {"KHR_draco_mesh_compression": {"bufferView": 0, "attributes": {"POSITION": 0}}}}]}],
  "accessors": [{"count": 3}]
}"#;

const MESHOPT: &str = r#"{
  "asset": {"version": "2.0"},
  "extensionsUsed": ["EXT_meshopt_compression"],
  "extensionsRequired": ["EXT_meshopt_compression"]
}"#;

fn workspace(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("glbscope-cli-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("workspace");
    dir
}

fn binary() -> Command {
    Command::new(env!("CARGO_BIN_EXE_glbscope"))
}

#[test]
fn exits_clean_for_valid_input() {
    let dir = workspace("clean");
    let model = dir.join("model.glb");
    fs::write(&model, glb(TRIANGLE)).expect("write model");
    let output = binary().arg(&model).output().expect("run");
    assert_eq!(output.status.code(), Some(0));
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn exits_one_on_budget_findings() {
    let dir = workspace("budget");
    let model = dir.join("model.glb");
    let budget = dir.join("budget.toml");
    fs::write(&model, glb(TRIANGLE)).expect("write model");
    fs::write(&budget, "max_triangles = 0\n").expect("write budget");
    let output = binary()
        .args(["--budget", budget.to_str().unwrap()])
        .arg(&model)
        .output()
        .expect("run");
    assert_eq!(output.status.code(), Some(1));
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn exits_two_on_invalid_input() {
    let dir = workspace("invalid");
    let model = dir.join("broken.glb");
    fs::write(&model, b"broken").expect("write model");
    let output = binary().arg(&model).output().expect("run");
    assert_eq!(output.status.code(), Some(2));
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn json_output_is_deterministic() {
    let dir = workspace("json");
    let model = dir.join("model.glb");
    fs::write(&model, glb(TRIANGLE)).expect("write model");
    let first = binary().arg("--json").arg(&model).output().expect("run");
    let second = binary().arg("--json").arg(&model).output().expect("run");
    assert_eq!(first.stdout, second.stdout);
    assert!(String::from_utf8_lossy(&first.stdout).contains("\"triangles\": 1"));
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn json_flag_is_an_alias_for_format_json() {
    let dir = workspace("alias-json");
    let model = dir.join("model.glb");
    fs::write(&model, glb(TRIANGLE)).expect("write model");
    let flag = binary().arg("--json").arg(&model).output().expect("run");
    let format = binary()
        .args(["--format", "json"])
        .arg(&model)
        .output()
        .expect("run");
    assert_eq!(flag.status.code(), Some(0));
    assert_eq!(flag.stdout, format.stdout);
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn explicit_format_wins_over_json_flag() {
    let dir = workspace("alias-text");
    let model = dir.join("model.glb");
    fs::write(&model, glb(TRIANGLE)).expect("write model");
    let output = binary()
        .args(["--json", "--format", "text"])
        .arg(&model)
        .output()
        .expect("run");
    assert_eq!(output.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(!stdout.contains("schema_version"), "{stdout}");
    assert!(
        stdout.contains("1 files, 0 findings, 0 errors, 0 with draco, 0 with meshopt"),
        "{stdout}"
    );
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn rejects_unknown_format() {
    let output = binary()
        .args(["--format", "yaml", "model.glb"])
        .output()
        .expect("run");
    assert_eq!(output.status.code(), Some(2));
}

#[test]
fn rejects_markdown_and_sarif_with_baseline() {
    let dir = workspace("format-baseline");
    let model = dir.join("model.glb");
    fs::write(&model, glb(TRIANGLE)).expect("write model");
    for format in ["markdown", "sarif"] {
        let output = binary()
            .args(["--format", format, "--baseline", "baseline.json"])
            .arg(&model)
            .output()
            .expect("run");
        assert_eq!(output.status.code(), Some(2), "{format}");
    }
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn json_report_carries_compression_flags_and_totals() {
    let dir = workspace("compression-json");
    let draco = dir.join("draco.glb");
    let meshopt = dir.join("meshopt.glb");
    fs::write(&draco, glb(DRACO)).expect("write draco");
    fs::write(&meshopt, glb(MESHOPT)).expect("write meshopt");
    let output = binary().arg("--json").arg(&dir).output().expect("run");
    assert_eq!(output.status.code(), Some(0));
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).expect("json");
    assert_eq!(value["draco_files"], serde_json::json!(1));
    assert_eq!(value["meshopt_files"], serde_json::json!(1));
    let files = value["files"].as_array().expect("files");
    assert_eq!(files.len(), 2);
    assert_eq!(
        files[0]["path"],
        serde_json::json!(draco.display().to_string())
    );
    assert_eq!(files[0]["report"]["draco"], serde_json::json!(true));
    assert_eq!(files[0]["report"]["meshopt"], serde_json::json!(false));
    assert_eq!(files[1]["report"]["draco"], serde_json::json!(false));
    assert_eq!(files[1]["report"]["meshopt"], serde_json::json!(true));
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn text_summary_counts_compression_models() {
    let dir = workspace("compression-text");
    fs::write(dir.join("draco.glb"), glb(DRACO)).expect("write draco");
    fs::write(dir.join("meshopt.glb"), glb(MESHOPT)).expect("write meshopt");
    let output = binary().arg(&dir).output().expect("run");
    assert_eq!(output.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("2 files, 0 findings, 0 errors, 1 with draco, 1 with meshopt"),
        "{stdout}"
    );
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn markdown_report_lists_findings_and_fails() {
    let dir = workspace("markdown");
    let model = dir.join("model.glb");
    let budget = dir.join("budget.toml");
    fs::write(&model, glb(TRIANGLE)).expect("write model");
    fs::write(&budget, "max_triangles = 0\n").expect("write budget");
    let output = binary()
        .args(["--format", "markdown", "--budget", budget.to_str().unwrap()])
        .arg(&model)
        .output()
        .expect("run");
    assert_eq!(output.status.code(), Some(1));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.starts_with("# glbscope report\n"), "{stdout}");
    assert!(
        stdout.contains("1 files, 1 findings, 0 errors, 0 with draco, 0 with meshopt"),
        "{stdout}"
    );
    assert!(
        stdout.contains("| File | Metric | Found | Budget |"),
        "{stdout}"
    );
    assert!(
        stdout.contains(&format!("| {} | max_triangles | 1 | 0 |", model.display())),
        "{stdout}"
    );
    assert!(stdout.contains("Result: FAIL (1 finding)"), "{stdout}");

    let clean = binary()
        .args(["--format", "markdown"])
        .arg(&model)
        .output()
        .expect("run");
    assert_eq!(clean.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&clean.stdout);
    assert!(stdout.contains("Result: PASS"), "{stdout}");
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn sarif_report_has_valid_shape() {
    let dir = workspace("sarif");
    let model = dir.join("model.glb");
    let budget = dir.join("budget.toml");
    fs::write(&model, glb(TRIANGLE)).expect("write model");
    fs::write(&budget, "max_bytes = 1\nmax_triangles = 0\n").expect("write budget");
    let output = binary()
        .args(["--format", "sarif", "--budget", budget.to_str().unwrap()])
        .arg(&model)
        .output()
        .expect("run");
    assert_eq!(output.status.code(), Some(1));
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).expect("sarif json");
    assert_eq!(value["version"], serde_json::json!("2.1.0"));
    assert_eq!(
        value["$schema"],
        serde_json::json!("https://json.schemastore.org/sarif-2.1.0.json")
    );
    let run = &value["runs"][0];
    let driver = &run["tool"]["driver"];
    assert_eq!(driver["name"], serde_json::json!("glbscope"));
    assert_eq!(
        driver["version"],
        serde_json::json!(env!("CARGO_PKG_VERSION"))
    );
    assert_eq!(
        driver["informationUri"],
        serde_json::json!(env!("CARGO_PKG_REPOSITORY"))
    );
    let rules = driver["rules"].as_array().expect("rules");
    assert_eq!(rules.len(), 2);
    assert_eq!(rules[0]["id"], serde_json::json!("max_bytes"));
    let description = rules[0]["shortDescription"]["text"]
        .as_str()
        .expect("short description");
    assert!(!description.is_empty());
    let results = run["results"].as_array().expect("results");
    assert_eq!(results.len(), 2);
    assert_eq!(results[0]["ruleId"], serde_json::json!("max_bytes"));
    assert_eq!(results[0]["level"], serde_json::json!("error"));
    let message = results[0]["message"]["text"]
        .as_str()
        .expect("message text");
    assert!(message.contains("max_bytes"), "{message}");
    assert_eq!(
        results[0]["locations"][0]["physicalLocation"]["artifactLocation"]["uri"],
        serde_json::json!(model.display().to_string())
    );
    assert_eq!(run["properties"]["dracoFiles"], serde_json::json!(0));
    assert_eq!(run["properties"]["meshoptFiles"], serde_json::json!(0));
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn writes_an_html_report() {
    let dir = workspace("html");
    let model = dir.join("model.glb");
    fs::write(&model, glb(TRIANGLE)).expect("write model");
    let output = binary()
        .args(["--format", "html"])
        .arg(&model)
        .output()
        .expect("run");
    assert_eq!(output.status.code(), Some(0));
    let html = String::from_utf8(output.stdout).expect("html utf8");
    assert!(html.starts_with("<!DOCTYPE html>"));
    assert!(html.contains("<style>"));
    assert!(!html.contains("<script"));
    assert!(html.contains("model.glb"));
    assert!(!html.contains("Baseline diff"));
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn junit_report_lists_tests_and_failures() {
    let dir = workspace("junit");
    let model = dir.join("model.glb");
    let budget = dir.join("budget.toml");
    fs::write(&model, glb(TRIANGLE)).expect("write model");
    let passing = binary()
        .args(["--format", "junit"])
        .arg(&model)
        .output()
        .expect("run");
    assert_eq!(passing.status.code(), Some(0));
    let xml = String::from_utf8(passing.stdout).expect("junit utf8");
    assert!(xml.starts_with("<?xml version=\"1.0\""));
    assert!(xml.contains("<testsuite name=\"glbscope\" tests=\"1\" failures=\"0\" errors=\"0\""));
    assert!(xml.contains("<testcase classname=\"glbscope\""));
    assert!(!xml.contains("<failure"));

    fs::write(&budget, "max_triangles = 0\n").expect("write budget");
    let failing = binary()
        .args(["--format", "junit", "--budget"])
        .arg(&budget)
        .arg(&model)
        .output()
        .expect("run");
    assert_eq!(failing.status.code(), Some(1));
    let xml = String::from_utf8(failing.stdout).expect("junit utf8");
    assert!(xml.contains("failures=\"1\""));
    assert!(xml.contains("<failure message=\"max_triangles"));
    assert!(!xml.contains(" & "), "unexpected unescaped ampersand");
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn html_report_includes_the_baseline_diff() {
    let dir = workspace("html-diff");
    let model = dir.join("model.glb");
    fs::write(&model, glb(TRIANGLE)).expect("write model");
    let baseline = dir.join("baseline.json");
    let scan = binary()
        .arg("--json")
        .arg(&model)
        .output()
        .expect("baseline run");
    fs::write(&baseline, &scan.stdout).expect("write baseline");
    let output = binary()
        .args(["--format", "html", "--baseline"])
        .arg(&baseline)
        .arg(&model)
        .output()
        .expect("run");
    assert_eq!(output.status.code(), Some(0));
    let html = String::from_utf8(output.stdout).expect("html utf8");
    assert!(html.contains("Baseline diff"));
    assert!(!html.contains("<script"));
    fs::remove_dir_all(&dir).ok();
}
