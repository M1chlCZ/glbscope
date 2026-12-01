# glbscope

Inspect GLB files and fail a build when a model exceeds an asset budget.

## What it does

`glbscope` reads a GLB container, parses the JSON chunk, and reports:

- file size, JSON chunk size, BIN chunk size
- node, mesh, primitive, accessor, material, texture, image, animation and scene counts
- vertex and triangle counts
- embedded image bytes
- texture width and height, read from embedded PNG, JPEG, WebP and AVIF headers
- deepest node hierarchy level
- combined bounding box from the POSITION accessors
- Draco (`KHR_draco_mesh_compression`) and meshopt (`EXT_meshopt_compression`)
  usage, with per-scan totals

With `--budget` it compares the report with limits and exits with code 1 when a
limit breaks. With `--baseline` it compares the current scan with an earlier
`--json` report and exits with code 1 on a regression.

## Install

```
cargo install glbscope
```

Rust toolchain v1.85 or later is required.

## Usage

```
glbscope models/hero.glb
glbscope --budget budget.toml public/models
glbscope --json public/models > report.json
glbscope --format markdown --budget budget.toml public/models > report.md
glbscope --format sarif --budget budget.toml public/models > glbscope.sarif
glbscope --format html --budget budget.toml public/models > report.html
glbscope --baseline report.json public/models
glbscope --json --baseline report.json public/models > diff.json
```

Directories are walked recursively for `.glb` files. The output is one line per
file plus a summary. Exit codes:

| Code | Meaning |
| --- | --- |
| 0 | No findings and no baseline regression. |
| 1 | At least one budget finding, or a baseline regression. |
| 2 | A file could not be read or parsed, or the arguments are invalid. |

## Output formats

`--format` selects the output document and defaults to `text`. `--json` is an
alias for `--format json`; when both are given, the explicit `--format` wins.
An unknown format is a usage error with exit code 2.

| Format | Output |
| --- | --- |
| `text` | One line per file, one line per finding and a summary. |
| `json` | The JSON scan report, see below. |
| `markdown` | A report with a title, a totals line, a findings table and a pass or fail summary. |
| `sarif` | A SARIF 2.1.0 document for code scanning, one result per finding. |
| `html` | A self-contained HTML report with summary cards, a file table, findings and the baseline diff. |
| `junit` | A JUnit XML report with one test case per file and one failure per file with budget findings. |

The `markdown`, `sarif` and `junit` formats describe a scan, so they reject
`--baseline`; use `text`, `json` or `html` with a baseline.

The `html` document inlines its stylesheet and loads no external asset, so it
opens from a file and attaches to a CI run as one artifact.

```
glbscope --format html --budget budget.toml public/models > report.html
glbscope --format html --baseline report.json public/models > diff.html
glbscope --format junit --budget budget.toml public/models > glbscope-junit.xml
```

The `text` and `markdown` totals lines include the number of files that use
Draco and the number that use meshopt compression.

### Markdown report

```
# glbscope report

2 files, 1 findings, 0 errors, 1 with draco, 0 with meshopt

| File | Metric | Found | Budget |
| --- | --- | --- | --- |
| public/models/chair.glb | max_texture_width | 4096 | 2048 |

Result: FAIL (1 finding)
```

The findings table lists the findings in scan order, one row per finding. The
summary is `Result: PASS`, `Result: FAIL (n findings)` or, when a file could
not be read, `Result: ERROR (n errors)`.

### SARIF report

`--format sarif` writes a SARIF 2.1.0 document with `glbscope` as the tool
driver. Each finding becomes one result with level `error`, a human readable
message and a physical location whose artifact location is the scanned file
path, so an annotation lands on the model file. The driver carries one rule per
finding kind with a short description, and the run properties carry the file,
finding, error, Draco and meshopt totals.

## Budget file

```toml
max_bytes = 2_000_000
max_triangles = 120_000
max_vertices = 80_000
max_nodes = 400
max_materials = 12
max_textures = 8
max_texture_bytes = 4_000_000
max_texture_width = 2048
max_texture_height = 2048
require_power_of_two = false
allowed_extensions = ["KHR_materials_unlit", "KHR_texture_transform"]
required_extensions = ["KHR_materials_unlit"]
```

Every key is optional. `allowed_extensions` rejects any extension that is not
listed. `required_extensions` rejects a file that misses a listed extension.

## Texture budgets

`max_texture_width` and `max_texture_height` limit the pixel size of each
texture. `require_power_of_two = true` rejects a texture when either side is
not a power of two. Dimensions come from the first bytes of the image data:
the PNG `IHDR` chunk or the JPEG `SOFn` frame header.

```toml
max_texture_width = 2048
max_texture_height = 2048
require_power_of_two = true
```

Texture images embedded through a buffer view are measured. A texture whose
source image is missing, external or in another format is not measured and
appears with `null` width and height in the JSON report; dimension rules skip
it. Each violation names the texture index and the texture name:

```
  max_texture_width 4096 > 2048 (texture 0 "bark": width 4096 px, allowed 2048 px)
```

## Baseline diff

A baseline is a scan report written by `--json`:

```
glbscope --json public/models > baseline.json
glbscope --baseline baseline.json public/models
```

The command above prints a human readable summary. With `--json` it prints the
diff document instead. The summary lists added files, removed files, changed
bytes, triangles, nodes and texture dimensions, plus new and resolved
findings. Example:

```
added public/models/table.glb
removed public/models/chair-old.glb
public/models/chair.glb triangles 1200 -> 1500
public/models/chair.glb texture 0 "walnut" width 1024 -> 2048
public/models/table.glb new finding max_texture_width 4096 > 2048 (texture 0 "oak": width 4096 px, allowed 2048 px)
baseline regression detected
```

The exit code is 1 when a regression is detected. A regression is:

- the file size of a file grew,
- the triangle count of a file grew, or
- a finding appears that the baseline does not contain.

Added files are reported and are a regression only when they carry new
findings. Removed files and lower counts pass. Files that fail to parse are
ignored by the comparison and still produce exit code 2. Update the baseline
only for intended growth and keep it in the repository.

## JSON report

`--json` writes one document:

```json
{
  "schema_version": 1,
  "files": [
    {
      "path": "public/models/chair.glb",
      "report": {
        "file_bytes": 123456,
        "triangles": 1500,
        "texture_details": [
          {
            "index": 0,
            "name": "walnut",
            "source": 0,
            "mime_type": "image/png",
            "width": 2048,
            "height": 2048
          }
        ],
        "draco": true,
        "meshopt": false
      },
      "error": null,
      "findings": [
        {
          "rule": "max_texture_width",
          "actual": 4096,
          "limit": 2048,
          "detail": "texture 0 \"oak\": width 4096 px, allowed 2048 px"
        }
      ]
    }
  ],
  "findings": 1,
  "errors": 0,
  "draco_files": 1,
  "meshopt_files": 0
}
```

The same document is accepted by `--baseline`. `schema_version` describes the
document shape and is currently `1`; a baseline with a newer version is
rejected. The `report` field contains `null` and `error` contains a message
when a file could not be parsed. The `draco`, `meshopt`, `draco_files` and
`meshopt_files` fields are optional on input, so reports and baselines written
by earlier versions still load.

## Library

```rust
let report = glbscope::inspect(&bytes)?;
let findings = glbscope::check(&report, &budget);
let size = glbscope::image_dimensions(&png_bytes);
let diff = glbscope::diff_scans(&baseline, &current);
```

`Report`, `Budget`, `Finding`, `ScanReport` and `ScanDiff` implement
`serde::Serialize` and `serde::Deserialize`. `Report` carries the `draco` and
`meshopt` booleans; `ScanReport` carries the `draco_files` and `meshopt_files`
totals.

## Continuous integration

```yaml
- run: cargo install glbscope --locked
- run: glbscope --budget assets/budget.toml public/models
- run: glbscope --baseline baseline.json public/models
```

## Development

```
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

## License

MIT. See `LICENSE`.
