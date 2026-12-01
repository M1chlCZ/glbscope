# Changelog

All notable changes to this package are documented in this file. The format
follows Keep a Changelog, and the project uses semantic versioning.

## [0.5.0] - 2026-12-10

### Added

- `--format junit` writes a JUnit XML report with one test case per file and
  one failure per file that breaks a budget. Parse errors become error cases.
- Texture dimensions are read from embedded WebP (lossy, lossless and
  extended) and AVIF (`ispe`) headers, so the texture size budgets cover both
  formats.

## [0.4.0] - 2026-11-29

### Added

- `--format html` writes a self-contained HTML report with summary cards, a
  file table, findings and the baseline diff. The document inlines its
  stylesheet, loads no external asset and accepts `--baseline`.

## [0.3.0] - 2026-10-13

### Added

- Draco and meshopt reporting. `Report` gained `draco` and `meshopt` booleans
  and `ScanReport` gained `draco_files` and `meshopt_files` totals. Draco is
  detected from `KHR_draco_mesh_compression` in `extensionsUsed`,
  `extensionsRequired` or mesh primitive extensions; meshopt is detected from
  `EXT_meshopt_compression` in the extension lists. The text and Markdown
  totals lines print both counts, and the SARIF run properties carry them.
- `--format <text|json|markdown|sarif>`, defaulting to `text`. `--json` is an
  alias for `--format json`; an explicit `--format` wins when both are given.
  An unknown format is a usage error with exit code 2.
- Markdown output: a title, a totals line, a `File | Metric | Found | Budget`
  findings table in scan order and a pass, fail or error summary.
- SARIF 2.1.0 output: one rule per finding kind with a short description, one
  `error` result per finding with a human readable message and physical
  location, and the driver version and repository URL from the crate metadata.

### Changed

- The fields added to the JSON report are optional on input, so reports and
  baselines written by earlier versions still load. Exit codes are unchanged:
  0 clean, 1 findings, 2 errors.
- `--baseline` supports the `text` and `json` formats; `markdown` and `sarif`
  reject it with exit code 2.

## [0.2.0] - 2026-10-19

### Added

- Texture dimension budgets: `max_texture_width`, `max_texture_height` and
  `require_power_of_two`. Dimensions are read from the PNG `IHDR` chunk and
  the JPEG `SOFn` frame header of images embedded in the GLB. Violations name
  the texture index and texture name.
- `--baseline <report.json>` diff mode. It compares the current scan with an
  earlier `--json` report, lists added files, removed files and per-file
  metric changes, and exits with code 1 on a regression. `--json` emits the
  diff document.
- `schema_version` in the JSON scan report. A baseline produced by this or a
  newer binary is accepted; a newer schema version is rejected.
- `texture_details` in the report and the `glbscope::image_dimensions`,
  `glbscope::diff_scans`, `ScanReport`, `ScanDiff`, `FileDelta`,
  `TextureDelta`, `TextureInfo` and `FileFinding` library items.

### Changed

- `Finding` gained an optional `detail` field with context for texture
  findings. The existing `rule`, `actual` and `limit` fields are unchanged.
- `Report`, `Bounds`, `Finding`, `FileResult` and `ScanReport` now also
  implement `serde::Deserialize`.

## [0.1.0] - 2026-10-07

Initial release: GLB inspection, JSON reports, budget checks for bytes,
triangles, vertices, nodes, materials, textures, texture bytes and extension
lists.
