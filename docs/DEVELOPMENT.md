# Developing Labelfoundry

See [BUILDING.md](BUILDING.md) for setting up the toolchain.

## Architecture

```
┌──────────────────────── frontend (SvelteKit, TypeScript) ────────────────────────┐
│  +page.svelte ── document state, undo, files, printer/media/options UI           │
│     │                                                                            │
│     ├── editor.ts   interactive Konva canvas (selection, drag, snap, transform)  │
│     ├── nodes.ts    item → Konva shape (shared by editor and renderer)           │
│     └── render.ts   document → 1-bit raster at printer resolution                │
└──────────────┬───────────────────────────────────────────────────────────────────┘
               │ Tauri commands: list_printers, printer_details, detect, print_label
┌──────────────▼──────────────── backend (Rust) ───────────────────────────────────┐
│  src-tauri/src/lib.rs ── commands, run driver work on blocking threads           │
│  src-tauri/src/drivers/                                                          │
│     mod.rs      Driver trait, MediaSpec, OptionSpec, Registry                    │
│     brother.rs  Brother QL over USB ──► crates/brother-ql (protocol)             │
│     cups.rs     any CUPS queue: IPP for media, lpoptions for options, lp to print│
│     pdf.rs      one-page PDF holding the raster                                  │
└──────────────────────────────────────────────────────────────────────────────────┘
```

The same code draws the editor and the printed label: `nodes.ts` builds the Konva shapes
for both, so what you see is what gets printed. The frontend renders the label and sends a
finished 1-bit image to the backend. Drivers never deal with fonts, shapes or layout.

## Code layout

| Path | Contents |
|---|---|
| `crates/brother-ql/` | Brother QL raster protocol, independent of Tauri: `media.rs` (media table), `status.rs` (32-byte status reply), `job.rs` (raster job builder), `device.rs` (Linux `usblp` I/O, discovery via sysfs). |
| `src-tauri/src/drivers/` | Driver trait and implementations. |
| `src-tauri/src/lib.rs` | Tauri commands. |
| `src-tauri/src/clipboard.rs` | System clipboard (X11/Wayland): reads images as PNG data URLs and text, writes copied objects. |
| `src-tauri/capabilities/` | Tauri permissions for the frontend. |
| `src/lib/types.ts` | Document model (`LabelDoc`, `Item`) and types shared with the backend. |
| `src/lib/geometry.ts` | Coordinate systems, label geometry, media matching. |
| `src/lib/doc.ts` | Document and item defaults, file parsing. |
| `src/lib/editor.ts` | Interactive canvas. |
| `src/lib/nodes.ts` | Item → Konva shape, QR/barcode rendering, the 1-bit image filter. |
| `src/lib/imaging.ts` | Image resampling, black-and-white conversion (dither, threshold, adaptive) and automatic mode/threshold choice. |
| `src/lib/render.ts` | Rendering to printer bitmap and preview. |
| `src/lib/api.ts` | Typed wrappers for the Tauri commands. |
| `src/lib/components/` | Properties panel, number field. |
| `src/routes/+page.svelte` | The application window. |
| `scripts/setup-system.sh` | Build dependencies and udev rule. |
| `scripts/release.sh` | Version bump, changelog and tag for a release ([RELEASING.md](RELEASING.md)). |
| `packaging/linux/` | udev rule and post-install script shipped in the `.deb` and `.rpm`. |
| `.github/workflows/` | CI (`ci.yml`) and release builds (`release.yml`). |

## Coordinates and orientation

- **Design dots:** documents use a fixed 300 dpi grid, whatever the printer
  (`DESIGN_DPI` in `geometry.ts`). Item positions and sizes are stored in design dots, and
  font sizes in points.
- **Printer dots:** each `MediaSpec` has its own `dpi`. `render.ts` scales the design by
  `media.dpi / 300` when rasterising, so a document prints at the same physical size on a
  203, 300 or 600 dpi printer.
- **Printer orientation:** the raster sent to drivers is `width` dots *across* the tape by
  `height` dots *along* it (the feed direction). The design can run along the tape
  (`doc.alongTape`, typical for continuous tape); the renderer then rotates it 90°
  clockwise.
- **Brother pin mapping:** the raster's leftmost column is on the right-margin side of
  the print head. `brother_ql::job` mirrors each line and shifts it by the media's
  right-margin pin count, as the Brother reference specifies.

## Document format (`.lfy`)

A `.lfy` file is the JSON form of `LabelDoc` (`src/lib/types.ts`):

```jsonc
{
  "version": 1,
  "mediaId": "62X1",                // driver-specific media id
  "mediaHint": { "kind": "continuous", "widthMm": 62, "lengthMm": 0 },
  "lengthMm": 50,                   // continuous tape: total label length
  "alongTape": true,                // design x axis runs along the tape
  "autoLength": true,               // continuous tape: length follows content
  "items": [ { "id": "…", "type": "text", "x": 24, "y": 40, "rotation": 0, … } ]
}
```

`mediaHint` lets a document find its size on a printer that uses different media ids
(`matchMedia` in `geometry.ts`). Images are embedded as data URLs. Add new fields as
optional, so older files keep loading; bump `version` only for incompatible changes.

## Adding a printer driver

1. Create `src-tauri/src/drivers/<name>.rs` and implement `Driver`:

   ```rust
   pub trait Driver: Send + Sync {
       fn id(&self) -> &'static str;                          // printer ids are "<id>:<address>"
       fn discover(&self) -> Vec<PrinterInfo>;                // must be quick, runs on refresh
       fn media(&self, p: &PrinterInfo) -> DResult<Vec<MediaSpec>>;
       fn options(&self, p: &PrinterInfo) -> DResult<Vec<OptionSpec>>;
       fn status(&self, p: &PrinterInfo) -> DResult<PrinterStatus>;
       fn print(&self, p: &PrinterInfo, job: &PrintJob, progress: &mut dyn FnMut(u32, u32)) -> DResult<()>;
   }
   ```

2. Register it in `Registry::default()` in `drivers/mod.rs`.

Notes:

- **`MediaSpec`:** describes the printable area in printer dots. `printable_width` is the
  exact raster width the driver accepts. Continuous media set `printable_length = 0` and a
  `min_length`/`max_length` range.
- **Detection:** set `PrinterInfo::can_detect` only if `status` can report the loaded
  media. The *Detect* button is disabled otherwise.
- **Options:** declared as `Bool`, `Int` or `Choice`. The print bar is generated from them,
  and values are remembered per printer. `requires` names a boolean option that must be on
  (e.g. "cut every" requires "auto cut"); disabled options are not sent.
- **Threads:** driver methods run on blocking threads (`spawn_blocking`), so plain
  blocking I/O is fine. Use a mutex inside the driver if the device can't handle concurrent
  access (see `BrotherQl`).
- **Errors:** return them as human-readable strings. They're shown to the user as is.
- **Shared protocols:** if the protocol is useful outside the app, put it in its own crate
  under `crates/`, like `brother-ql`.

## Testing

```sh
cargo test --workspace     # unit tests: protocol bytes, status parsing, media table, PDF, CUPS parsing
npm run check              # type check
cargo fmt --all            # formatting; CI fails on unformatted code
```

CI (`.github/workflows/ci.yml`) runs the type check, rustfmt, clippy with `-D warnings` and
the tests on every push to `main` and every pull request. Add user-visible changes to the
*Unreleased* section of [CHANGELOG.md](../CHANGELOG.md) in the same pull request.

Tests that touch real hardware are marked `#[ignore]` and never print:

```sh
# list every printer, its media and options, and the detected media
cargo test -p labelfoundry live_discovery -- --ignored --nocapture

# print the Brother QL status (loaded media, errors)
cargo run -p brother-ql --example status

# write a sample PDF as the CUPS driver would send it, then inspect it
LF_PDF_OUT=/tmp/sample.pdf cargo test -p labelfoundry dump_sample -- --ignored
pdftoppm -r 300 -png /tmp/sample.pdf /tmp/sample
```

When changing the raster job builder, keep `die_cut_header_matches_reference_example` and
`pixel_mapping_is_mirrored_with_right_margin` passing. They pin the byte layout to the
Brother reference.

## References

- Brother, *Raster Command Reference QL-600/QL-710W/QL-720NW*, v1.02:
  <https://download.brother.com/welcome/docp000698/cv_ql600710720_eng_raster_102.pdf>
- Brother, *QL Series Command Reference* (QL-500…1060N), v6.0:
  <https://download.brother.com/welcome/docp000678/cv_qlseries_eng_raster_600.pdf>
- PWG 5101.1, media size self-describing names (CUPS media keywords)
- RFC 8011 / IPP Everywhere (`media-col-database`, `media-col-ready`)
