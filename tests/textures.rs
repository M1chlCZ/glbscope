use glbscope::{Budget, check, image_dimensions, inspect};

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

fn jpeg(width: u16, height: u16) -> Vec<u8> {
    let mut out = vec![0xFF, 0xD8];
    out.extend_from_slice(&[0xFF, 0xE0]);
    out.extend_from_slice(&16u16.to_be_bytes());
    out.extend_from_slice(b"JFIF\0");
    out.extend_from_slice(&[1, 1, 0, 0, 1, 0, 1, 0, 0]);
    out.extend_from_slice(&[0xFF, 0xC0]);
    out.extend_from_slice(&17u16.to_be_bytes());
    out.push(8);
    out.extend_from_slice(&height.to_be_bytes());
    out.extend_from_slice(&width.to_be_bytes());
    out.push(3);
    out.extend_from_slice(&[1, 0x11, 0, 2, 0x11, 0, 3, 0x11, 0]);
    out.extend_from_slice(&[0xFF, 0xD9]);
    out
}

fn webp_lossless(width: u32, height: u32) -> Vec<u8> {
    let bits = (width - 1) | ((height - 1) << 14);
    let mut out = b"RIFF".to_vec();
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(b"WEBP");
    out.extend_from_slice(b"VP8L");
    out.extend_from_slice(&5u32.to_le_bytes());
    out.push(0x2F);
    out.extend_from_slice(&bits.to_le_bytes());
    out.resize(30, 0);
    out
}

fn webp_extended(width: u32, height: u32) -> Vec<u8> {
    let mut out = b"RIFF".to_vec();
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(b"WEBP");
    out.extend_from_slice(b"VP8X");
    out.extend_from_slice(&10u32.to_le_bytes());
    out.extend_from_slice(&[0, 0, 0, 0]);
    out.extend_from_slice(&(width - 1).to_le_bytes()[..3]);
    out.extend_from_slice(&(height - 1).to_le_bytes()[..3]);
    out
}

fn webp_lossy(width: u16, height: u16) -> Vec<u8> {
    let mut out = b"RIFF".to_vec();
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(b"WEBP");
    out.extend_from_slice(b"VP8 ");
    out.extend_from_slice(&10u32.to_le_bytes());
    out.extend_from_slice(&[0, 0, 0, 0x9D, 0x01, 0x2A]);
    out.extend_from_slice(&width.to_le_bytes());
    out.extend_from_slice(&height.to_le_bytes());
    out.resize(30, 0);
    out
}

fn avif(width: u32, height: u32) -> Vec<u8> {
    let mut out = 24u32.to_be_bytes().to_vec();
    out.extend_from_slice(b"ftyp");
    out.extend_from_slice(b"avif");
    out.extend_from_slice(&0u32.to_be_bytes());
    out.extend_from_slice(b"mif1");
    out.extend_from_slice(b"avif");
    out.extend_from_slice(&20u32.to_be_bytes());
    out.extend_from_slice(b"ispe");
    out.extend_from_slice(&0u32.to_be_bytes());
    out.extend_from_slice(&width.to_be_bytes());
    out.extend_from_slice(&height.to_be_bytes());
    out
}

fn textured_glb(mime: &str, image: &[u8]) -> Vec<u8> {
    let json = format!(
        r#"{{
  "asset": {{"version": "2.0"}},
  "textures": [{{"name": "bark", "source": 0}}],
  "images": [{{"mimeType": "{mime}", "bufferView": 0}}],
  "bufferViews": [{{"byteOffset": 0, "byteLength": {length}}}],
  "buffers": [{{"byteLength": {length}}}]
}}"#,
        length = image.len()
    );
    glb(&json, image)
}

#[test]
fn parses_png_header() {
    assert_eq!(image_dimensions(&png(1024, 512)), Some((1024, 512)));
}

#[test]
fn parses_jpeg_header() {
    assert_eq!(image_dimensions(&jpeg(640, 480)), Some((640, 480)));
}

#[test]
fn rejects_unknown_and_truncated_headers() {
    assert_eq!(image_dimensions(b"garbage"), None);
    assert_eq!(image_dimensions(&png(16, 16)[..12]), None);
    assert_eq!(image_dimensions(&png(0, 16)), None);
    assert_eq!(image_dimensions(&jpeg(16, 16)[..10]), None);

    let mut bad_length = png(16, 16);
    bad_length[8..12].copy_from_slice(&12u32.to_be_bytes());
    assert_eq!(image_dimensions(&bad_length), None);

    let mut bad_type = png(16, 16);
    bad_type[12..16].copy_from_slice(b"IDAT");
    assert_eq!(image_dimensions(&bad_type), None);

    let mut no_frame = jpeg(16, 16);
    no_frame[21] = 0xE1;
    assert_eq!(image_dimensions(&no_frame), None);
}

#[test]
fn parses_webp_headers() {
    assert_eq!(
        image_dimensions(&webp_lossless(1024, 512)),
        Some((1024, 512))
    );
    assert_eq!(image_dimensions(&webp_extended(640, 480)), Some((640, 480)));
    assert_eq!(image_dimensions(&webp_lossy(320, 200)), Some((320, 200)));
    assert_eq!(image_dimensions(&webp_lossless(16, 16)[..20]), None);
}

#[test]
fn parses_avif_headers() {
    assert_eq!(image_dimensions(&avif(1200, 900)), Some((1200, 900)));
    let mut wrong_brand = avif(1200, 900);
    wrong_brand[8..12].copy_from_slice(b"mif1");
    wrong_brand[16..20].copy_from_slice(b"mif1");
    wrong_brand[20..24].copy_from_slice(b"mif1");
    assert_eq!(image_dimensions(&wrong_brand), None);
    assert_eq!(image_dimensions(&avif(1200, 900)[..20]), None);
}

#[test]
fn applies_texture_budgets_to_webp_and_avif() {
    let budget = Budget::from_toml("max_texture_width = 800\n").expect("budget");
    for image in [webp_lossless(1024, 512), avif(1024, 512)] {
        let mime = if image.starts_with(b"RIFF") {
            "image/webp"
        } else {
            "image/avif"
        };
        let report = inspect(&textured_glb(mime, &image)).expect("inspect");
        let findings = check(&report, &budget);
        assert_eq!(findings.len(), 1, "findings: {findings:?}");
        assert_eq!(findings[0].rule, "max_texture_width");
    }
}

#[test]
fn reports_texture_details_from_bin_chunk() {
    let report = inspect(&textured_glb("image/png", &png(1024, 512))).expect("inspect");
    assert_eq!(report.textures, 1);
    assert_eq!(report.texture_details.len(), 1);
    let texture = &report.texture_details[0];
    assert_eq!(texture.index, 0);
    assert_eq!(texture.name.as_deref(), Some("bark"));
    assert_eq!(texture.source, Some(0));
    assert_eq!(texture.mime_type.as_deref(), Some("image/png"));
    assert_eq!(texture.width, Some(1024));
    assert_eq!(texture.height, Some(512));
}

#[test]
fn reports_jpeg_texture_dimensions() {
    let report = inspect(&textured_glb("image/jpeg", &jpeg(640, 480))).expect("inspect");
    let texture = &report.texture_details[0];
    assert_eq!(texture.mime_type.as_deref(), Some("image/jpeg"));
    assert_eq!(texture.width, Some(640));
    assert_eq!(texture.height, Some(480));
}

#[test]
fn reports_missing_dimensions_for_unknown_image_data() {
    let json = r#"{
  "asset": {"version": "2.0"},
  "textures": [{"source": 0}],
  "images": [{"mimeType": "image/webp", "bufferView": 0}],
  "bufferViews": [{"byteOffset": 0, "byteLength": 4}],
  "buffers": [{"byteLength": 4}]
}"#;
    let report = inspect(&glb(json, b"RIFF")).expect("inspect");
    let texture = &report.texture_details[0];
    assert_eq!(texture.width, None);
    assert_eq!(texture.height, None);

    let budget = Budget {
        max_texture_width: Some(16),
        max_texture_height: Some(16),
        require_power_of_two: true,
        ..Budget::default()
    };
    assert!(check(&report, &budget).is_empty());
}

#[test]
fn flags_oversized_texture_width() {
    let report = inspect(&textured_glb("image/png", &png(1024, 512))).expect("inspect");
    let budget = Budget {
        max_texture_width: Some(512),
        ..Budget::default()
    };
    let findings = check(&report, &budget);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].rule, "max_texture_width");
    assert_eq!(findings[0].actual, 1024);
    assert_eq!(findings[0].limit, 512);
    let detail = findings[0].detail.as_deref().expect("detail");
    assert!(detail.contains("texture 0 \"bark\""));
    assert!(detail.contains("1024"));
    assert!(detail.contains("512"));
}

#[test]
fn flags_oversized_texture_height() {
    let report = inspect(&textured_glb("image/png", &png(512, 1024))).expect("inspect");
    let budget = Budget {
        max_texture_height: Some(512),
        ..Budget::default()
    };
    let findings = check(&report, &budget);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].rule, "max_texture_height");
    assert_eq!(findings[0].actual, 1024);
    assert_eq!(findings[0].limit, 512);
}

#[test]
fn require_power_of_two_rejects_and_accepts() {
    let budget = Budget {
        require_power_of_two: true,
        ..Budget::default()
    };

    let odd = inspect(&textured_glb("image/png", &png(100, 50))).expect("inspect");
    let findings = check(&odd, &budget);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].rule, "require_power_of_two");
    assert_eq!(findings[0].actual, 1);
    assert_eq!(findings[0].limit, 0);
    let detail = findings[0].detail.as_deref().expect("detail");
    assert!(detail.contains("100x50"));

    let even = inspect(&textured_glb("image/png", &png(128, 64))).expect("inspect");
    assert!(check(&even, &budget).is_empty());
}
