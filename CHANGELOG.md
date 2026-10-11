# Changelog

All notable changes to this package are documented in this file. The format
follows Keep a Changelog, and the project uses semantic versioning.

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
