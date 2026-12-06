//! Brother QL printers over USB (`usblp`), using the raster protocol directly.

use std::path::Path;
use std::sync::Mutex;

use brother_ql::media::{CONTINUOUS_MAX_DOTS, CONTINUOUS_MIN_DOTS, DPI, mm_to_dots};
use brother_ql::{Bitmap, Job, MEDIA, PrintOptions, Printer};

use super::*;

/// Serialises access to the USB device: one status request or job at a time.
#[derive(Default)]
pub struct BrotherQl {
    lock: Mutex<()>,
}

fn spec(m: &brother_ql::Media) -> MediaSpec {
    let (kind, group) = match m.kind {
        brother_ql::MediaKind::Continuous => (MediaKind::Continuous, "Continuous tape"),
        brother_ql::MediaKind::DieCut => (MediaKind::DieCut, "Die-cut labels"),
        brother_ql::MediaKind::Round => (MediaKind::Round, "Round labels"),
    };
    let continuous = kind == MediaKind::Continuous;
    MediaSpec {
        id: m.id.to_owned(),
        name: m.name.to_owned(),
        group: group.to_owned(),
        kind,
        dpi: DPI as u32,
        width_mm: m.width_mm as f64,
        length_mm: m.length_mm as f64,
        printable_width: m.printable_width as u32,
        printable_length: m.printable_length as u32,
        border_across: mm_to_dots(m.width_mm as f64).saturating_sub(m.printable_width as u32) / 2,
        border_feed: if continuous {
            m.feed_margin as u32
        } else {
            mm_to_dots(m.length_mm as f64).saturating_sub(m.printable_length as u32) / 2
        },
        min_length: if continuous { CONTINUOUS_MIN_DOTS } else { m.printable_length as u32 },
        max_length: if continuous { CONTINUOUS_MAX_DOTS } else { m.printable_length as u32 },
    }
}

impl BrotherQl {
    fn open(&self, printer: &PrinterInfo) -> DResult<Printer> {
        Printer::open(Path::new(&printer.detail)).map_err(|e| e.to_string())
    }
}

impl Driver for BrotherQl {
    fn id(&self) -> &'static str {
        "brother-ql"
    }

    fn discover(&self) -> Vec<PrinterInfo> {
        brother_ql::discover()
            .into_iter()
            .map(|p| PrinterInfo {
                id: format!("brother-ql:{}", p.path.display()),
                driver: "brother-ql",
                name: format!("{} (USB)", p.model),
                detail: p.path.display().to_string(),
                can_detect: true,
            })
            .collect()
    }

    fn media(&self, _printer: &PrinterInfo) -> DResult<Vec<MediaSpec>> {
        Ok(MEDIA.iter().map(spec).collect())
    }

    fn options(&self, _printer: &PrinterInfo) -> DResult<Vec<OptionSpec>> {
        Ok(vec![
            OptionSpec {
                key: "autoCut".into(),
                label: "Auto cut".into(),
                kind: OptionKind::Bool { default: true },
                requires: None,
            },
            OptionSpec {
                key: "cutEvery".into(),
                label: "Cut every".into(),
                kind: OptionKind::Int { min: 1, max: 255, default: 1 },
                requires: Some("autoCut".into()),
            },
            OptionSpec {
                key: "cutAtEnd".into(),
                label: "Cut at end".into(),
                kind: OptionKind::Bool { default: true },
                requires: None,
            },
            OptionSpec {
                key: "quality".into(),
                label: "Priority".into(),
                kind: OptionKind::Choice {
                    choices: vec![
                        Choice { value: "speed".into(), label: "Speed".into() },
                        Choice { value: "quality".into(), label: "Quality".into() },
                    ],
                    default: "speed".into(),
                },
                requires: None,
            },
        ])
    }

    fn status(&self, printer: &PrinterInfo) -> DResult<PrinterStatus> {
        let _guard = self.lock.lock().map_err(|e| e.to_string())?;
        let s = self.open(printer)?.status().map_err(|e| e.to_string())?;
        let media_name = s.media.map(|m| m.name.to_owned()).or_else(|| {
            (s.media_width_mm > 0).then(|| format!("unknown {} × {} mm media", s.media_width_mm, s.media_length_mm))
        });
        Ok(PrinterStatus {
            model: s.model_name().to_owned(),
            media_id: s.media.map(|m| m.id.to_owned()),
            media_name,
            errors: s.errors.iter().map(|e| e.to_string()).collect(),
        })
    }

    fn print(&self, printer: &PrinterInfo, job: &PrintJob, progress: &mut dyn FnMut(u32, u32)) -> DResult<()> {
        let media = brother_ql::media::by_id(&job.media.id).ok_or_else(|| format!("unknown media {}", job.media.id))?;
        let o = job.options;
        let opts = PrintOptions {
            copies: job.copies.clamp(1, u16::MAX as u32) as u16,
            auto_cut: opt_bool(o, "autoCut", true),
            cut_every: opt_int(o, "cutEvery", 1).clamp(1, 255) as u8,
            cut_at_end: opt_bool(o, "cutAtEnd", true),
            high_quality: opt_str(o, "quality") == Some("quality"),
        };
        let bitmap = Bitmap { width: job.raster.width, height: job.raster.height, data: job.raster.data.clone() };
        let q = Job::new(media, &bitmap, opts).map_err(|e| e.to_string())?;
        let _guard = self.lock.lock().map_err(|e| e.to_string())?;
        self.open(printer)?
            .print(&q, |done, total| progress(done as u32, total as u32))
            .map_err(|e| e.to_string())
    }
}
