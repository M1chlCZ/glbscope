//! Inspect binary glTF (GLB) files and check them against asset budgets.
//!
//! The crate parses the GLB container by hand, reads the JSON chunk, and
//! reports geometry, texture, and structure statistics. [`check`] compares a
//! [`Report`] with a [`Budget`] and returns one [`Finding`] per violation.
//! [`diff_scans`] compares a current [`ScanReport`] with an earlier one to
//! detect asset regressions.

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

const GLB_MAGIC: u32 = 0x4654_6C67;
const CHUNK_JSON: u32 = 0x4E4F_534A;
const CHUNK_BIN: u32 = 0x004E_4942;
const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
const DRACO_EXTENSION: &str = "KHR_draco_mesh_compression";
const MESHOPT_EXTENSION: &str = "EXT_meshopt_compression";

/// Version of the JSON scan report schema that the CLI writes.
pub const SCHEMA_VERSION: u32 = 1;

/// Optional limits applied to one model. Every field is optional.
#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct Budget {
    /// Maximum file size in bytes.
    pub max_bytes: Option<u64>,
    /// Maximum number of triangles.
    pub max_triangles: Option<u64>,
    /// Maximum number of vertices.
    pub max_vertices: Option<u64>,
    /// Maximum number of nodes.
    pub max_nodes: Option<u64>,
    /// Maximum number of materials.
    pub max_materials: Option<u64>,
    /// Maximum number of textures.
    pub max_textures: Option<u64>,
    /// Maximum number of embedded image bytes.
    pub max_texture_bytes: Option<u64>,
    /// Maximum texture width in pixels.
    pub max_texture_width: Option<u64>,
    /// Maximum texture height in pixels.
    pub max_texture_height: Option<u64>,
    /// Reject textures whose dimensions are not powers of two.
    #[serde(default)]
    pub require_power_of_two: bool,
    /// When not empty, only these extensions may appear in the file.
    #[serde(default)]
    pub allowed_extensions: Vec<String>,
    /// Extensions that must appear in the file.
    #[serde(default)]
    pub required_extensions: Vec<String>,
}

impl Budget {
    /// Parse a budget document from TOML text.
    pub fn from_toml(text: &str) -> Result<Self> {
        toml::from_str(text).context("invalid budget file")
    }
}

/// One budget violation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finding {
    /// Budget rule or extension name that failed.
    pub rule: String,
    /// Measured value.
    pub actual: u64,
    /// Allowed value.
    pub limit: u64,
    /// Human readable context, for example the texture name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// Header information of one texture.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextureInfo {
    /// Texture index in the glTF document.
    pub index: u64,
    /// Texture name, with the source image name as a fallback.
    pub name: Option<String>,
    /// Source image index.
    pub source: Option<u64>,
    /// Source image MIME type.
    pub mime_type: Option<String>,
    /// Width in pixels when the embedded header is valid.
    pub width: Option<u32>,
    /// Height in pixels when the embedded header is valid.
    pub height: Option<u32>,
}

/// Axis aligned bounds collected from the POSITION accessors.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Bounds {
    /// Minimum corner.
    pub min: [f64; 3],
    /// Maximum corner.
    pub max: [f64; 3],
}

/// Statistics of one GLB file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Report {
    /// Total file size in bytes.
    pub file_bytes: u64,
    /// Size of the JSON chunk in bytes.
    pub json_bytes: u64,
    /// Size of the BIN chunk in bytes.
    pub bin_bytes: u64,
    /// Generator string from the asset block.
    pub generator: Option<String>,
    /// glTF asset version.
    pub asset_version: String,
    /// Extensions declared in `extensionsUsed`.
    pub extensions_used: Vec<String>,
    /// Extensions declared in `extensionsRequired`.
    pub extensions_required: Vec<String>,
    /// Scene count.
    pub scenes: u64,
    /// Node count.
    pub nodes: u64,
    /// Mesh count.
    pub meshes: u64,
    /// Primitive count over all meshes.
    pub primitives: u64,
    /// Accessor count.
    pub accessors: u64,
    /// Material count.
    pub materials: u64,
    /// Texture count.
    pub textures: u64,
    /// Image count.
    pub images: u64,
    /// Animation count.
    pub animations: u64,
    /// Vertex count over all primitives.
    pub vertices: u64,
    /// Triangle count over all primitives.
    pub triangles: u64,
    /// Embedded image bytes.
    pub image_bytes: u64,
    /// Deepest node hierarchy level, zero for an empty scene.
    pub max_depth: u64,
    /// Combined bounds, absent when no POSITION accessor has min and max.
    pub bounds: Option<Bounds>,
    /// Per-texture header information.
    #[serde(default)]
    pub texture_details: Vec<TextureInfo>,
    /// True when the file declares or uses Draco mesh compression.
    #[serde(default)]
    pub draco: bool,
    /// True when the file declares meshopt compression.
    #[serde(default)]
    pub meshopt: bool,
}

/// Result for one file in a scan report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileResult {
    /// Path exactly as given on the command line or collected from a directory.
    pub path: String,
    /// Parsed statistics when the file is valid.
    pub report: Option<Report>,
    /// Read or parse error message when the file is invalid.
    pub error: Option<String>,
    /// Budget findings for this file.
    #[serde(default)]
    pub findings: Vec<Finding>,
}

/// JSON document that `--json` writes and `--baseline` accepts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScanReport {
    /// Schema version of this document, see [`SCHEMA_VERSION`].
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    /// Per-file results.
    #[serde(default)]
    pub files: Vec<FileResult>,
    /// Total number of findings.
    #[serde(default)]
    pub findings: u64,
    /// Total number of files that fail to read or parse.
    #[serde(default)]
    pub errors: u64,
    /// Number of files that use Draco mesh compression.
    #[serde(default)]
    pub draco_files: u64,
    /// Number of files that use meshopt compression.
    #[serde(default)]
    pub meshopt_files: u64,
}

fn default_schema_version() -> u32 {
    SCHEMA_VERSION
}

/// Change of one scalar metric between two scans.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Delta {
    /// Baseline value.
    pub from: u64,
    /// Current value.
    pub to: u64,
}

/// Change of one optional texture dimension between two scans.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DimensionDelta {
    /// Baseline value in pixels.
    pub from: Option<u32>,
    /// Current value in pixels.
    pub to: Option<u32>,
}

/// Dimension changes of one texture index between two scans.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextureDelta {
    /// Texture index.
    pub index: u64,
    /// Texture name from the current scan, with the baseline name as a fallback.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Width change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<DimensionDelta>,
    /// Height change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<DimensionDelta>,
}

/// Metric changes of one file present in both scans.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileDelta {
    /// File path.
    pub path: String,
    /// File size change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<Delta>,
    /// Triangle count change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub triangles: Option<Delta>,
    /// Node count change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nodes: Option<Delta>,
    /// Texture dimension changes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub textures: Vec<TextureDelta>,
}

/// One finding together with the path of the file it belongs to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileFinding {
    /// File path.
    pub path: String,
    /// The finding.
    pub finding: Finding,
}

/// Result of comparing a scan report with a baseline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScanDiff {
    /// Files present only in the current scan.
    #[serde(default)]
    pub added: Vec<String>,
    /// Files present only in the baseline.
    #[serde(default)]
    pub removed: Vec<String>,
    /// Metric changes of files present in both scans.
    #[serde(default)]
    pub changed: Vec<FileDelta>,
    /// Findings that are not in the baseline.
    #[serde(default)]
    pub new_findings: Vec<FileFinding>,
    /// Baseline findings that are gone.
    #[serde(default)]
    pub removed_findings: Vec<FileFinding>,
    /// True when bytes or triangles grow, or a new finding appears.
    pub regression: bool,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Gltf {
    #[serde(default)]
    asset: Asset,
    #[serde(default)]
    scenes: Vec<Scene>,
    #[serde(default)]
    nodes: Vec<Node>,
    #[serde(default)]
    meshes: Vec<Mesh>,
    #[serde(default)]
    accessors: Vec<Accessor>,
    #[serde(default)]
    materials: Vec<serde_json::Value>,
    #[serde(default)]
    textures: Vec<Texture>,
    #[serde(default)]
    images: Vec<Image>,
    #[serde(default)]
    buffer_views: Vec<BufferView>,
    #[serde(default)]
    animations: Vec<serde_json::Value>,
    #[serde(default)]
    extensions_used: Vec<String>,
    #[serde(default)]
    extensions_required: Vec<String>,
}

#[derive(Debug, Default, Deserialize)]
struct Asset {
    #[serde(default)]
    version: String,
    #[serde(default)]
    generator: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct Scene {
    #[serde(default)]
    nodes: Vec<usize>,
}

#[derive(Debug, Default, Deserialize)]
struct Node {
    #[serde(default)]
    children: Vec<usize>,
}

#[derive(Debug, Default, Deserialize)]
struct Mesh {
    #[serde(default)]
    primitives: Vec<Primitive>,
}

#[derive(Debug, Default, Deserialize)]
struct Primitive {
    #[serde(default)]
    attributes: HashMap<String, usize>,
    #[serde(default)]
    indices: Option<usize>,
    #[serde(default)]
    extensions: PrimitiveExtensions,
}

#[derive(Debug, Default, Deserialize)]
struct PrimitiveExtensions {
    #[serde(default, rename = "KHR_draco_mesh_compression")]
    draco: Option<serde_json::Value>,
}

#[derive(Debug, Default, Deserialize)]
struct Accessor {
    #[serde(default)]
    count: u64,
    #[serde(default)]
    min: Option<Vec<f64>>,
    #[serde(default)]
    max: Option<Vec<f64>>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Texture {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    source: Option<usize>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Image {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    mime_type: Option<String>,
    #[serde(default)]
    buffer_view: Option<usize>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BufferView {
    #[serde(default)]
    byte_offset: u64,
    #[serde(default)]
    byte_length: u64,
}

fn u32_at(bytes: &[u8], offset: usize) -> Result<u32> {
    let slice = bytes.get(offset..offset + 4).context("truncated GLB")?;
    let array: [u8; 4] = slice.try_into().context("truncated GLB")?;
    Ok(u32::from_le_bytes(array))
}

/// Read pixel dimensions from encoded PNG or JPEG image bytes.
///
/// The parser reads only the PNG `IHDR` chunk and the JPEG `SOFn` frame header.
/// The function returns `None` for other formats, zero sized images, and
/// truncated data.
pub fn image_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    png_dimensions(bytes)
        .or_else(|| jpeg_dimensions(bytes))
        .or_else(|| webp_dimensions(bytes))
        .or_else(|| avif_dimensions(bytes))
}

fn webp_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 30 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WEBP" {
        return None;
    }
    match &bytes[12..16] {
        b"VP8X" => {
            let width = 1 + u32::from_le_bytes([bytes[24], bytes[25], bytes[26], 0]);
            let height = 1 + u32::from_le_bytes([bytes[27], bytes[28], bytes[29], 0]);
            (width > 0 && height > 0).then_some((width, height))
        }
        b"VP8L" => {
            if bytes[20] != 0x2F {
                return None;
            }
            let bits = u32::from_le_bytes([bytes[21], bytes[22], bytes[23], bytes[24]]);
            let width = (bits & 0x3FFF) + 1;
            let height = ((bits >> 14) & 0x3FFF) + 1;
            (width > 0 && height > 0).then_some((width, height))
        }
        b"VP8 " => {
            if bytes[23..26] != [0x9D, 0x01, 0x2A] {
                return None;
            }
            let width = u32::from(u16::from_le_bytes([bytes[26], bytes[27]]) & 0x3FFF);
            let height = u32::from(u16::from_le_bytes([bytes[28], bytes[29]]) & 0x3FFF);
            (width > 0 && height > 0).then_some((width, height))
        }
        _ => None,
    }
}

fn avif_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 16 || &bytes[4..8] != b"ftyp" {
        return None;
    }
    let box_size = usize::try_from(u32::from_be_bytes(bytes[0..4].try_into().ok()?)).ok()?;
    let brand_end = bytes.len().min(box_size.max(16));
    let brands = bytes.get(8..brand_end)?;
    if !brands
        .chunks(4)
        .any(|brand| brand == b"avif" || brand == b"avis")
    {
        return None;
    }
    let mut offset = 0usize;
    while let Some(position) = find_bytes(&bytes[offset..], b"ispe") {
        let start = offset + position;
        let size = usize::try_from(u32::from_be_bytes(
            bytes.get(start..start + 4)?.try_into().ok()?,
        ))
        .ok()?;
        if size >= 20 {
            let width = u32::from_be_bytes(bytes.get(start + 8..start + 12)?.try_into().ok()?);
            let height = u32::from_be_bytes(bytes.get(start + 12..start + 16)?.try_into().ok()?);
            if width > 0 && height > 0 {
                return Some((width, height));
            }
        }
        offset = start + 4;
    }
    None
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

fn png_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    let header = bytes.get(..24)?;
    if header[..8] != PNG_SIGNATURE {
        return None;
    }
    let length = u32::from_be_bytes(header[8..12].try_into().ok()?);
    if length != 13 || header[12..16] != b"IHDR"[..] {
        return None;
    }
    let width = u32::from_be_bytes(header[16..20].try_into().ok()?);
    let height = u32::from_be_bytes(header[20..24].try_into().ok()?);
    if width == 0 || height == 0 {
        return None;
    }
    Some((width, height))
}

fn jpeg_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 4 || bytes[0] != 0xFF || bytes[1] != 0xD8 {
        return None;
    }
    let mut offset = 2usize;
    while offset < bytes.len() {
        if bytes[offset] != 0xFF {
            return None;
        }
        while offset < bytes.len() && bytes[offset] == 0xFF {
            offset += 1;
        }
        let marker = *bytes.get(offset)?;
        offset += 1;
        match marker {
            0x00 => return None,
            0x01 | 0xD0..=0xD7 => continue,
            0xD9 => return None,
            _ => {}
        }
        let length_span = bytes.get(offset..offset + 2)?;
        let length = u16::from_be_bytes(length_span.try_into().ok()?) as usize;
        if length < 2 {
            return None;
        }
        let end = offset.checked_add(length)?;
        let payload = bytes.get(offset + 2..end)?;
        if is_sof_marker(marker) {
            if payload.len() < 5 {
                return None;
            }
            let height = u32::from(u16::from_be_bytes(payload[1..3].try_into().ok()?));
            let width = u32::from(u16::from_be_bytes(payload[3..5].try_into().ok()?));
            if width == 0 || height == 0 {
                return None;
            }
            return Some((width, height));
        }
        if marker == 0xDA {
            return None;
        }
        offset = end;
    }
    None
}

fn is_sof_marker(marker: u8) -> bool {
    matches!(marker, 0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF)
}

fn has_extension(gltf: &Gltf, name: &str) -> bool {
    gltf.extensions_used
        .iter()
        .any(|extension| extension == name)
        || gltf
            .extensions_required
            .iter()
            .any(|extension| extension == name)
}

fn uses_draco(gltf: &Gltf) -> bool {
    has_extension(gltf, DRACO_EXTENSION)
        || gltf.meshes.iter().any(|mesh| {
            mesh.primitives
                .iter()
                .any(|primitive| primitive.extensions.draco.is_some())
        })
}

fn uses_meshopt(gltf: &Gltf) -> bool {
    has_extension(gltf, MESHOPT_EXTENSION)
}

fn image_slice<'a>(bin: &'a [u8], view: &BufferView) -> Option<&'a [u8]> {
    let start = usize::try_from(view.byte_offset).ok()?;
    let length = usize::try_from(view.byte_length).ok()?;
    let end = start.checked_add(length)?;
    bin.get(start..end)
}

/// Parse one GLB document and return its statistics.
pub fn inspect(bytes: &[u8]) -> Result<Report> {
    if bytes.len() < 12 {
        bail!("file is shorter than the GLB header");
    }
    if u32_at(bytes, 0)? != GLB_MAGIC {
        bail!("file does not start with the GLB magic");
    }
    if u32_at(bytes, 4)? != 2 {
        bail!("unsupported GLB version");
    }
    let declared = u32_at(bytes, 8)? as usize;
    if declared != bytes.len() {
        bail!("declared length does not match the file size");
    }

    let mut offset = 12usize;
    let mut json: Option<&[u8]> = None;
    let mut bin_seen = false;
    let mut bin_data: &[u8] = &[];
    while offset < bytes.len() {
        if bytes.len() - offset < 8 {
            bail!("truncated chunk header");
        }
        let length = u32_at(bytes, offset)? as usize;
        let kind = u32_at(bytes, offset + 4)?;
        let start = offset + 8;
        let end = start.checked_add(length).context("chunk length overflow")?;
        if end > bytes.len() {
            bail!("chunk extends past the end of the file");
        }
        match kind {
            CHUNK_JSON => {
                if json.is_some() {
                    bail!("duplicate JSON chunk");
                }
                json = Some(&bytes[start..end]);
            }
            CHUNK_BIN => {
                if bin_seen {
                    bail!("duplicate BIN chunk");
                }
                bin_seen = true;
                bin_data = &bytes[start..end];
            }
            other => bail!("unknown chunk type {other:#010x}"),
        }
        offset = end;
    }

    let json = json.context("missing JSON chunk")?;
    let gltf: Gltf = serde_json::from_slice(json).context("invalid glTF JSON")?;

    let mut primitives = 0u64;
    let mut vertices = 0u64;
    let mut triangles = 0u64;
    for mesh in &gltf.meshes {
        for primitive in &mesh.primitives {
            primitives += 1;
            if let Some(index) = primitive.attributes.get("POSITION") {
                if let Some(accessor) = gltf.accessors.get(*index) {
                    vertices += accessor.count;
                    if primitive.indices.is_none() {
                        triangles += accessor.count / 3;
                    }
                }
            }
            if let Some(index) = primitive.indices {
                if let Some(accessor) = gltf.accessors.get(index) {
                    triangles += accessor.count / 3;
                }
            }
        }
    }

    let mut image_bytes = 0u64;
    for image in &gltf.images {
        if let Some(view) = image.buffer_view {
            if let Some(buffer_view) = gltf.buffer_views.get(view) {
                image_bytes += buffer_view.byte_length;
            }
        }
    }

    let mut texture_details = Vec::with_capacity(gltf.textures.len());
    for (index, texture) in gltf.textures.iter().enumerate() {
        let image = texture.source.and_then(|source| gltf.images.get(source));
        let (width, height) = image
            .and_then(|image| image.buffer_view)
            .and_then(|view| gltf.buffer_views.get(view))
            .and_then(|view| image_slice(bin_data, view))
            .and_then(image_dimensions)
            .map_or((None, None), |(width, height)| (Some(width), Some(height)));
        texture_details.push(TextureInfo {
            index: index as u64,
            name: texture
                .name
                .clone()
                .or_else(|| image.and_then(|image| image.name.clone())),
            source: texture.source.map(|source| source as u64),
            mime_type: image.and_then(|image| image.mime_type.clone()),
            width,
            height,
        });
    }

    let mut memo = vec![None; gltf.nodes.len()];
    let mut visiting = vec![false; gltf.nodes.len()];
    let roots: Vec<usize> = if gltf.scenes.is_empty() {
        (0..gltf.nodes.len()).collect()
    } else {
        gltf.scenes
            .iter()
            .flat_map(|scene| scene.nodes.iter().copied())
            .collect()
    };
    let mut max_depth = 0u64;
    for root in roots {
        max_depth = max_depth.max(depth_from(root, &gltf.nodes, &mut visiting, &mut memo));
    }

    let mut bounds: Option<Bounds> = None;
    for mesh in &gltf.meshes {
        for primitive in &mesh.primitives {
            let Some(index) = primitive.attributes.get("POSITION") else {
                continue;
            };
            let Some(accessor) = gltf.accessors.get(*index) else {
                continue;
            };
            let (Some(min), Some(max)) = (accessor.min.as_ref(), accessor.max.as_ref()) else {
                continue;
            };
            if min.len() < 3 || max.len() < 3 {
                continue;
            }
            let min = [min[0], min[1], min[2]];
            let max = [max[0], max[1], max[2]];
            bounds = Some(match bounds {
                None => Bounds { min, max },
                Some(current) => Bounds {
                    min: [
                        current.min[0].min(min[0]),
                        current.min[1].min(min[1]),
                        current.min[2].min(min[2]),
                    ],
                    max: [
                        current.max[0].max(max[0]),
                        current.max[1].max(max[1]),
                        current.max[2].max(max[2]),
                    ],
                },
            });
        }
    }

    Ok(Report {
        file_bytes: bytes.len() as u64,
        json_bytes: json.len() as u64,
        bin_bytes: bin_data.len() as u64,
        generator: gltf.asset.generator.clone(),
        asset_version: gltf.asset.version.clone(),
        extensions_used: gltf.extensions_used.clone(),
        extensions_required: gltf.extensions_required.clone(),
        scenes: gltf.scenes.len() as u64,
        nodes: gltf.nodes.len() as u64,
        meshes: gltf.meshes.len() as u64,
        primitives,
        accessors: gltf.accessors.len() as u64,
        materials: gltf.materials.len() as u64,
        textures: gltf.textures.len() as u64,
        images: gltf.images.len() as u64,
        animations: gltf.animations.len() as u64,
        vertices,
        triangles,
        image_bytes,
        max_depth,
        bounds,
        texture_details,
        draco: uses_draco(&gltf),
        meshopt: uses_meshopt(&gltf),
    })
}

fn depth_from(
    index: usize,
    nodes: &[Node],
    visiting: &mut [bool],
    memo: &mut [Option<u64>],
) -> u64 {
    if index >= nodes.len() || visiting[index] {
        return 0;
    }
    if let Some(depth) = memo[index] {
        return depth;
    }
    visiting[index] = true;
    let mut depth = 1u64;
    for child in &nodes[index].children {
        depth = depth.max(1 + depth_from(*child, nodes, visiting, memo));
    }
    visiting[index] = false;
    memo[index] = Some(depth);
    depth
}

/// Compare a report with a budget and return one finding per violation.
pub fn check(report: &Report, budget: &Budget) -> Vec<Finding> {
    let mut findings = Vec::new();
    push_limit(
        &mut findings,
        "max_bytes",
        report.file_bytes,
        budget.max_bytes,
    );
    push_limit(
        &mut findings,
        "max_triangles",
        report.triangles,
        budget.max_triangles,
    );
    push_limit(
        &mut findings,
        "max_vertices",
        report.vertices,
        budget.max_vertices,
    );
    push_limit(&mut findings, "max_nodes", report.nodes, budget.max_nodes);
    push_limit(
        &mut findings,
        "max_materials",
        report.materials,
        budget.max_materials,
    );
    push_limit(
        &mut findings,
        "max_textures",
        report.textures,
        budget.max_textures,
    );
    push_limit(
        &mut findings,
        "max_texture_bytes",
        report.image_bytes,
        budget.max_texture_bytes,
    );
    for texture in &report.texture_details {
        let label = texture_label(texture);
        if let (Some(width), Some(limit)) = (texture.width, budget.max_texture_width) {
            if u64::from(width) > limit {
                findings.push(Finding {
                    rule: "max_texture_width".to_string(),
                    actual: u64::from(width),
                    limit,
                    detail: Some(format!("{label}: width {width} px, allowed {limit} px")),
                });
            }
        }
        if let (Some(height), Some(limit)) = (texture.height, budget.max_texture_height) {
            if u64::from(height) > limit {
                findings.push(Finding {
                    rule: "max_texture_height".to_string(),
                    actual: u64::from(height),
                    limit,
                    detail: Some(format!("{label}: height {height} px, allowed {limit} px")),
                });
            }
        }
        if budget.require_power_of_two {
            if let (Some(width), Some(height)) = (texture.width, texture.height) {
                if !width.is_power_of_two() || !height.is_power_of_two() {
                    findings.push(Finding {
                        rule: "require_power_of_two".to_string(),
                        actual: 1,
                        limit: 0,
                        detail: Some(format!(
                            "{label}: {width}x{height} px is not a power of two"
                        )),
                    });
                }
            }
        }
    }
    if !budget.allowed_extensions.is_empty() {
        for extension in &report.extensions_used {
            if !budget.allowed_extensions.contains(extension) {
                findings.push(Finding {
                    rule: format!("allowed_extensions:{extension}"),
                    actual: 1,
                    limit: 0,
                    detail: None,
                });
            }
        }
    }
    for extension in &budget.required_extensions {
        if !report.extensions_used.contains(extension) {
            findings.push(Finding {
                rule: format!("required_extensions:{extension}"),
                actual: 0,
                limit: 1,
                detail: None,
            });
        }
    }
    findings
}

fn texture_label(texture: &TextureInfo) -> String {
    match &texture.name {
        Some(name) => format!("texture {} \"{name}\"", texture.index),
        None => format!("texture {}", texture.index),
    }
}

fn push_limit(findings: &mut Vec<Finding>, rule: &str, actual: u64, limit: Option<u64>) {
    if let Some(limit) = limit {
        if actual > limit {
            findings.push(Finding {
                rule: rule.to_string(),
                actual,
                limit,
                detail: None,
            });
        }
    }
}

/// Compare a baseline scan with a current scan.
///
/// A regression is a file that grows in bytes or triangles, or a finding that
/// is absent from the baseline. Added files are reported and are a regression
/// only when they carry new findings. Files that fail to parse in either scan
/// are ignored.
pub fn diff_scans(baseline: &ScanReport, current: &ScanReport) -> ScanDiff {
    let baseline_files: HashMap<&str, &FileResult> = baseline
        .files
        .iter()
        .filter(|file| file.report.is_some())
        .map(|file| (file.path.as_str(), file))
        .collect();
    let current_files: HashMap<&str, &FileResult> = current
        .files
        .iter()
        .filter(|file| file.report.is_some())
        .map(|file| (file.path.as_str(), file))
        .collect();

    let added = current
        .files
        .iter()
        .filter(|file| file.report.is_some() && !baseline_files.contains_key(file.path.as_str()))
        .map(|file| file.path.clone())
        .collect();
    let removed = baseline
        .files
        .iter()
        .filter(|file| file.report.is_some() && !current_files.contains_key(file.path.as_str()))
        .map(|file| file.path.clone())
        .collect();

    let mut changed = Vec::new();
    for file in &current.files {
        let Some(report) = &file.report else {
            continue;
        };
        let Some(baseline_report) = baseline_files
            .get(file.path.as_str())
            .and_then(|file| file.report.as_ref())
        else {
            continue;
        };
        let delta = FileDelta {
            path: file.path.clone(),
            bytes: scalar_delta(baseline_report.file_bytes, report.file_bytes),
            triangles: scalar_delta(baseline_report.triangles, report.triangles),
            nodes: scalar_delta(baseline_report.nodes, report.nodes),
            textures: texture_deltas(&baseline_report.texture_details, &report.texture_details),
        };
        if delta.bytes.is_none()
            && delta.triangles.is_none()
            && delta.nodes.is_none()
            && delta.textures.is_empty()
        {
            continue;
        }
        changed.push(delta);
    }

    let mut new_findings = Vec::new();
    let mut removed_findings = Vec::new();
    for file in &current.files {
        if file.report.is_none() {
            continue;
        }
        let baseline_findings: &[Finding] = match baseline_files.get(file.path.as_str()) {
            Some(baseline_file) => &baseline_file.findings,
            None => &[],
        };
        for finding in &file.findings {
            if !baseline_findings.contains(finding) {
                new_findings.push(FileFinding {
                    path: file.path.clone(),
                    finding: finding.clone(),
                });
            }
        }
    }
    for file in &baseline.files {
        if file.report.is_none() {
            continue;
        }
        let current_findings: &[Finding] = match current_files.get(file.path.as_str()) {
            Some(current_file) => &current_file.findings,
            None => &[],
        };
        for finding in &file.findings {
            if !current_findings.contains(finding) {
                removed_findings.push(FileFinding {
                    path: file.path.clone(),
                    finding: finding.clone(),
                });
            }
        }
    }

    let regression = !new_findings.is_empty()
        || changed.iter().any(|delta| {
            delta
                .bytes
                .as_ref()
                .is_some_and(|bytes| bytes.to > bytes.from)
                || delta
                    .triangles
                    .as_ref()
                    .is_some_and(|triangles| triangles.to > triangles.from)
        });

    ScanDiff {
        added,
        removed,
        changed,
        new_findings,
        removed_findings,
        regression,
    }
}

fn scalar_delta(from: u64, to: u64) -> Option<Delta> {
    (from != to).then_some(Delta { from, to })
}

fn dimension_delta(from: Option<u32>, to: Option<u32>) -> Option<DimensionDelta> {
    (from != to).then_some(DimensionDelta { from, to })
}

fn texture_deltas(baseline: &[TextureInfo], current: &[TextureInfo]) -> Vec<TextureDelta> {
    let count = baseline.len().max(current.len());
    let mut deltas = Vec::new();
    for index in 0..count {
        let baseline_texture = baseline.get(index);
        let current_texture = current.get(index);
        let width = dimension_delta(
            baseline_texture.and_then(|texture| texture.width),
            current_texture.and_then(|texture| texture.width),
        );
        let height = dimension_delta(
            baseline_texture.and_then(|texture| texture.height),
            current_texture.and_then(|texture| texture.height),
        );
        if width.is_none() && height.is_none() {
            continue;
        }
        deltas.push(TextureDelta {
            index: index as u64,
            name: current_texture
                .and_then(|texture| texture.name.clone())
                .or_else(|| baseline_texture.and_then(|texture| texture.name.clone())),
            width,
            height,
        });
    }
    deltas
}
