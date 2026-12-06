//! Printer drivers. Each driver discovers printers it can talk to, describes their media and
//! options, optionally reports the loaded media, and prints 1-bit raster images.

use std::collections::BTreeMap;

use serde::Serialize;

pub mod brother;
pub mod cups;
mod pdf;

pub type DResult<T> = Result<T, String>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaKind {
    /// Endless tape; the label length is chosen by the user.
    Continuous,
    /// Fixed-size labels.
    DieCut,
    Round,
}

/// A label size a printer supports. All dot values are at `dpi`.
#[derive(Debug, Clone, Serialize)]
pub struct MediaSpec {
    pub id: String,
    pub name: String,
    /// Grouping for the media picker, e.g. "Continuous tape".
    pub group: String,
    pub kind: MediaKind,
    pub dpi: u32,
    pub width_mm: f64,
    /// 0 for continuous tape.
    pub length_mm: f64,
    /// Printable dots across the tape (= raster image width).
    pub printable_width: u32,
    /// Printable dots along the tape; 0 for continuous tape.
    pub printable_length: u32,
    /// Unprintable border on each side across / along the tape, in dots (for display).
    pub border_across: u32,
    pub border_feed: u32,
    /// Allowed printable length range for continuous tape, in dots.
    pub min_length: u32,
    pub max_length: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum OptionKind {
    Bool { default: bool },
    Int { min: i64, max: i64, default: i64 },
    Choice { choices: Vec<Choice>, default: String },
}

#[derive(Debug, Clone, Serialize)]
pub struct Choice {
    pub value: String,
    pub label: String,
}

/// A print option the printer supports (shown in the print bar).
#[derive(Debug, Clone, Serialize)]
pub struct OptionSpec {
    pub key: String,
    pub label: String,
    #[serde(flatten)]
    pub kind: OptionKind,
    /// Key of a boolean option that must be on for this one to apply.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub requires: Option<String>,
}

pub type OptionValues = BTreeMap<String, serde_json::Value>;

pub fn opt_bool(v: &OptionValues, key: &str, default: bool) -> bool {
    v.get(key).and_then(|x| x.as_bool()).unwrap_or(default)
}

pub fn opt_int(v: &OptionValues, key: &str, default: i64) -> i64 {
    v.get(key).and_then(|x| x.as_i64()).unwrap_or(default)
}

pub fn opt_str<'a>(v: &'a OptionValues, key: &str) -> Option<&'a str> {
    v.get(key).and_then(|x| x.as_str())
}

#[derive(Debug, Clone, Serialize)]
pub struct PrinterInfo {
    /// Globally unique: "<driver>:<address>".
    pub id: String,
    pub driver: &'static str,
    /// Human readable, e.g. "QL-600 (USB)".
    pub name: String,
    /// Device path, queue name, ...
    pub detail: String,
    /// Whether `status` can report the loaded media.
    pub can_detect: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct PrinterStatus {
    pub model: String,
    /// Id of the loaded media (one of `media()`), if known.
    pub media_id: Option<String>,
    /// Description of the loaded media even if it isn't in the media list.
    pub media_name: Option<String>,
    pub errors: Vec<String>,
}

/// 1-bit image in printer orientation: `width` dots across the tape, `height` dots along it.
/// Rows are packed MSB first, `(width + 7) / 8` bytes per row, 1 = black.
pub struct Raster {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

impl Raster {
    pub fn stride(&self) -> usize {
        (self.width as usize).div_ceil(8)
    }
}

pub struct PrintJob<'a> {
    pub media: &'a MediaSpec,
    pub raster: &'a Raster,
    pub copies: u32,
    pub options: &'a OptionValues,
}

pub trait Driver: Send + Sync {
    /// Short identifier, used as the prefix of printer ids.
    fn id(&self) -> &'static str;
    fn discover(&self) -> Vec<PrinterInfo>;
    fn media(&self, printer: &PrinterInfo) -> DResult<Vec<MediaSpec>>;
    fn options(&self, printer: &PrinterInfo) -> DResult<Vec<OptionSpec>>;
    fn status(&self, printer: &PrinterInfo) -> DResult<PrinterStatus>;
    fn print(&self, printer: &PrinterInfo, job: &PrintJob, progress: &mut dyn FnMut(u32, u32)) -> DResult<()>;
}

/// All available drivers, in the order their printers are listed.
pub struct Registry {
    drivers: Vec<Box<dyn Driver>>,
}

impl Default for Registry {
    fn default() -> Self {
        Registry { drivers: vec![Box::new(brother::BrotherQl::default()), Box::new(cups::Cups)] }
    }
}

impl Registry {
    pub fn discover(&self) -> Vec<PrinterInfo> {
        self.drivers.iter().flat_map(|d| d.discover()).collect()
    }

    /// Resolve a printer id to its driver and (freshly discovered) info.
    pub fn find(&self, printer_id: &str) -> DResult<(&dyn Driver, PrinterInfo)> {
        let (driver_id, _) = printer_id.split_once(':').ok_or_else(|| format!("bad printer id {printer_id}"))?;
        let driver =
            self.drivers.iter().find(|d| d.id() == driver_id).ok_or_else(|| format!("unknown driver {driver_id}"))?;
        let info = driver
            .discover()
            .into_iter()
            .find(|p| p.id == printer_id)
            .ok_or_else(|| format!("printer {printer_id} is not available (disconnected?)"))?;
        Ok((driver.as_ref(), info))
    }
}

#[cfg(test)]
mod live {
    use super::*;

    /// Talks to the real system (no printing). Run with `cargo test -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn live_discovery() {
        let reg = Registry::default();
        for p in reg.discover() {
            println!("== {} [{}] {} detect={}", p.id, p.name, p.detail, p.can_detect);
            let (d, info) = reg.find(&p.id).unwrap();
            match d.media(&info) {
                Ok(m) => {
                    println!("   {} media, e.g.:", m.len());
                    for x in m.iter().take(4) {
                        println!(
                            "     {} '{}' {}dpi {}x{} dots border {}/{}",
                            x.id, x.name, x.dpi, x.printable_width, x.printable_length, x.border_across, x.border_feed
                        );
                    }
                }
                Err(e) => println!("   media error: {e}"),
            }
            match d.options(&info) {
                Ok(o) => println!("   options: {}", o.iter().map(|o| o.key.as_str()).collect::<Vec<_>>().join(", ")),
                Err(e) => println!("   options error: {e}"),
            }
            if p.can_detect {
                println!("   status: {:?}", d.status(&info));
            }
        }
    }
}
