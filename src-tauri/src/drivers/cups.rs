//! Generic driver for any CUPS queue.
//!
//! Media sizes, margins and resolution come from IPP (`media-col-database`,
//! `printer-resolution-default`), driver options from `lpoptions -l`. Labels are sent as a
//! one-page PDF whose page is exactly the selected media size, with the image placed in the
//! printable area, so the queue's own driver does the rest (cutting, density, ...).

use std::collections::BTreeMap;
use std::io::Write;
use std::process::{Command, Stdio};
use std::time::Duration;

use ipp::prelude::*;

use super::pdf::{self, Page};
use super::*;

pub struct Cups;

const IPP_BASE: &str = "http://localhost:631/printers/";

/// Options that are set by Labelfoundry itself or make no sense for labels.
const HIDDEN_OPTIONS: &[&str] = &["PageSize", "PageRegion", "media", "Resolution", "ImageableArea", "PaperDimension"];

type Attrs = BTreeMap<String, IppValue>;

fn ipp_attrs(queue: &str, wanted: &[&str]) -> DResult<Attrs> {
    let uri: Uri = format!("{IPP_BASE}{queue}").parse().map_err(|e| format!("bad queue name {queue}: {e}"))?;
    let op = IppOperationBuilder::get_printer_attributes(uri.clone())
        .attributes(wanted)
        .build()
        .map_err(|e| e.to_string())?;
    let client = IppClient::builder(uri).request_timeout(Duration::from_secs(5)).build();
    let resp = client.send(op).map_err(|e| format!("CUPS: {e}"))?;
    if !resp.header().status_code().is_success() {
        return Err(format!("CUPS: {:?}", resp.header().status_code()));
    }
    let mut out = Attrs::new();
    for group in resp.attributes().groups_of(DelimiterTag::PrinterAttributes) {
        for a in group.attributes() {
            out.insert(a.name().to_string(), a.value().clone());
        }
    }
    Ok(out)
}

fn members(v: &IppValue) -> Vec<&IppValue> {
    match v {
        IppValue::Array(a) => a.iter().collect(),
        IppValue::NoValue => vec![],
        other => vec![other],
    }
}

fn field<'a>(v: &'a IppValue, key: &str) -> Option<&'a IppValue> {
    match v {
        IppValue::Collection(c) => c.iter().find(|(k, _)| k.as_str() == key).map(|(_, v)| v),
        _ => None,
    }
}

fn int(v: Option<&IppValue>) -> Option<i32> {
    match v? {
        IppValue::Integer(i) | IppValue::Enum(i) => Some(*i),
        _ => None,
    }
}

/// A media-col entry: size and margins in hundredths of a millimetre.
#[derive(Debug, Clone, Copy, PartialEq)]
struct MediaCol {
    x: i32,
    y: i32,
    left: i32,
    right: i32,
    top: i32,
    bottom: i32,
}

fn media_col(v: &IppValue) -> Option<MediaCol> {
    let size = field(v, "media-size")?;
    Some(MediaCol {
        x: int(field(size, "x-dimension"))?,
        y: int(field(size, "y-dimension"))?,
        left: int(field(v, "media-left-margin")).unwrap_or(0),
        right: int(field(v, "media-right-margin")).unwrap_or(0),
        top: int(field(v, "media-top-margin")).unwrap_or(0),
        bottom: int(field(v, "media-bottom-margin")).unwrap_or(0),
    })
}

/// Parse a PWG self-describing media name ("na_letter_8.5x11in", "custom_28.96x89.83mm_...")
/// into (name part, width, height) in hundredths of a millimetre.
fn parse_pwg(keyword: &str) -> Option<(String, i32, i32)> {
    let mut parts = keyword.split('_');
    let class = parts.next()?;
    let name = parts.next()?;
    let dims = parts.next()?;
    let (scale, dims) = if let Some(d) = dims.strip_suffix("mm") {
        (100.0, d)
    } else {
        (2540.0, dims.strip_suffix("in")?)
    };
    let (w, h) = dims.split_once('x')?;
    let w = (w.parse::<f64>().ok()? * scale).round() as i32;
    let h = (h.parse::<f64>().ok()? * scale).round() as i32;
    let label = if class == "custom" || name == dims || name.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        String::new()
    } else {
        name.replace('-', " ")
    };
    Some((label, w, h))
}

fn fmt_mm(hmm: i32) -> String {
    let mm = hmm as f64 / 100.0;
    if (mm - mm.round()).abs() < 0.3 { format!("{}", mm.round()) } else { format!("{mm:.1}") }
}

fn dpi_of(attrs: &Attrs) -> u32 {
    match attrs.get("printer-resolution-default") {
        Some(IppValue::Resolution { cross_feed, units, .. }) if *cross_feed > 0 => match units {
            4 => (*cross_feed as f64 * 2.54).round() as u32, // dots per cm
            _ => *cross_feed as u32,
        },
        _ => 300,
    }
}

fn hmm_to_dots(hmm: i32, dpi: u32) -> u32 {
    (hmm.max(0) as f64 / 100.0 / 25.4 * dpi as f64).floor() as u32
}

struct CupsMedia {
    spec: MediaSpec,
    col: MediaCol,
}

fn queue_media(queue: &str) -> DResult<(Vec<CupsMedia>, Attrs)> {
    let attrs = ipp_attrs(
        queue,
        &["media-col-database", "media-supported", "printer-resolution-default", "media-col-ready", "media-ready"],
    )?;
    let dpi = dpi_of(&attrs);

    // keyword for each size, from media-supported
    let mut keywords: Vec<(String, String, i32, i32)> = Vec::new();
    if let Some(v) = attrs.get("media-supported") {
        for m in members(v) {
            let kw = m.to_string();
            if let Some((label, w, h)) = parse_pwg(&kw) {
                keywords.push((kw, label, w, h));
            }
        }
    }

    let mut out: Vec<CupsMedia> = Vec::new();
    let cols = attrs.get("media-col-database").map(members).unwrap_or_default();
    for col in cols.into_iter().filter_map(media_col) {
        let Some((kw, label, ..)) = keywords
            .iter()
            .find(|(_, _, w, h)| (w - col.x).abs() <= 5 && (h - col.y).abs() <= 5)
        else {
            continue;
        };
        if out.iter().any(|m| m.spec.id == *kw) {
            continue; // e.g. a borderless variant of a size we already have
        }
        let printable_width = hmm_to_dots(col.x - col.left - col.right, dpi);
        let printable_length = hmm_to_dots(col.y - col.top - col.bottom, dpi);
        if printable_width == 0 || printable_length == 0 {
            continue;
        }
        let dims = format!("{} × {} mm", fmt_mm(col.x), fmt_mm(col.y));
        out.push(CupsMedia {
            spec: MediaSpec {
                id: kw.clone(),
                name: if label.is_empty() { dims } else { format!("{label} ({dims})") },
                group: "Media sizes".into(),
                kind: MediaKind::DieCut,
                dpi,
                width_mm: col.x as f64 / 100.0,
                length_mm: col.y as f64 / 100.0,
                printable_width,
                printable_length,
                border_across: hmm_to_dots(col.left, dpi),
                border_feed: hmm_to_dots(col.top, dpi),
                min_length: printable_length,
                max_length: printable_length,
            },
            col,
        });
    }
    if out.is_empty() {
        return Err(format!("CUPS queue {queue} does not report any media sizes"));
    }
    Ok((out, attrs))
}

fn queues() -> Vec<String> {
    let Ok(out) = Command::new("lpstat").arg("-e").output() else {
        return Vec::new();
    };
    String::from_utf8_lossy(&out.stdout).lines().map(|l| l.trim().to_owned()).filter(|l| !l.is_empty()).collect()
}

fn ready_media(attrs: &Attrs) -> Option<MediaCol> {
    attrs.get("media-col-ready").map(members).unwrap_or_default().into_iter().find_map(media_col)
}

impl Driver for Cups {
    fn id(&self) -> &'static str {
        "cups"
    }

    fn discover(&self) -> Vec<PrinterInfo> {
        queues()
            .into_iter()
            .map(|q| {
                let attrs = ipp_attrs(&q, &["printer-make-and-model", "media-col-ready"]).unwrap_or_default();
                let model = attrs.get("printer-make-and-model").map(|v| v.to_string()).unwrap_or_default();
                PrinterInfo {
                    id: format!("cups:{q}"),
                    driver: "cups",
                    name: format!("{q} (CUPS)"),
                    detail: if model.is_empty() { q.clone() } else { model },
                    can_detect: ready_media(&attrs).is_some(),
                }
            })
            .collect()
    }

    fn media(&self, printer: &PrinterInfo) -> DResult<Vec<MediaSpec>> {
        Ok(queue_media(queue(printer))?.0.into_iter().map(|m| m.spec).collect())
    }

    fn options(&self, printer: &PrinterInfo) -> DResult<Vec<OptionSpec>> {
        let out = Command::new("lpoptions")
            .args(["-p", queue(printer), "-l"])
            .output()
            .map_err(|e| format!("could not run lpoptions: {e}"))?;
        Ok(parse_lpoptions(&String::from_utf8_lossy(&out.stdout)))
    }

    fn status(&self, printer: &PrinterInfo) -> DResult<PrinterStatus> {
        let (media, attrs) = queue_media(queue(printer))?;
        let ready = ready_media(&attrs);
        let found = ready.and_then(|r| media.iter().find(|m| (m.col.x - r.x).abs() <= 50 && (m.col.y - r.y).abs() <= 50));
        let state = ipp_attrs(queue(printer), &["printer-state", "printer-state-reasons", "printer-make-and-model"])?;
        let mut errors: Vec<String> = state
            .get("printer-state-reasons")
            .map(members)
            .unwrap_or_default()
            .into_iter()
            .map(|v| v.to_string())
            .filter(|r| r != "none" && (r.ends_with("-error") || r.ends_with("-warning")))
            .collect();
        if int(state.get("printer-state")) == Some(5) {
            errors.push("Printer queue is stopped".into());
        }
        Ok(PrinterStatus {
            model: state.get("printer-make-and-model").map(|v| v.to_string()).unwrap_or_default(),
            media_id: found.map(|m| m.spec.id.clone()),
            media_name: found
                .map(|m| m.spec.name.clone())
                .or_else(|| ready.map(|r| format!("{} × {} mm", fmt_mm(r.x), fmt_mm(r.y)))),
            errors,
        })
    }

    fn print(&self, printer: &PrinterInfo, job: &PrintJob, progress: &mut dyn FnMut(u32, u32)) -> DResult<()> {
        let q = queue(printer);
        let (media, _) = queue_media(q)?;
        let m = media
            .iter()
            .find(|m| m.spec.id == job.media.id)
            .ok_or_else(|| format!("{q} does not support media {}", job.media.id))?;
        let page = Page {
            width_mm: m.col.x as f64 / 100.0,
            height_mm: m.col.y as f64 / 100.0,
            left_mm: m.col.left as f64 / 100.0,
            top_mm: m.col.top as f64 / 100.0,
            dpi: m.spec.dpi,
        };
        let pdf = pdf::single_image(&page, job.raster);

        let mut cmd = Command::new("lp");
        cmd.args(["-d", q, "-t", "Labelfoundry label", "-n", &job.copies.max(1).to_string()])
            .args(["-o", &format!("media={}", m.spec.id)])
            .args(["-o", "print-scaling=none"]);
        for (k, v) in job.options {
            let v = match v {
                serde_json::Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            cmd.args(["-o", &format!("{k}={v}")]);
        }
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("could not run lp: {e}"))?;
        child
            .stdin
            .take()
            .expect("piped stdin")
            .write_all(&pdf)
            .map_err(|e| e.to_string())?;
        let out = child.wait_with_output().map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err(format!("lp failed: {}", String::from_utf8_lossy(&out.stderr).trim()));
        }
        progress(job.copies, job.copies);
        Ok(())
    }
}

fn queue(printer: &PrinterInfo) -> &str {
    printer.id.strip_prefix("cups:").unwrap_or(&printer.id)
}

/// Parse `lpoptions -l` output: `Key/Label: choice *default choice ...`
fn parse_lpoptions(text: &str) -> Vec<OptionSpec> {
    text.lines()
        .filter_map(|line| {
            let (head, choices) = line.split_once(": ")?;
            let (key, label) = head.split_once('/').unwrap_or((head, head));
            if HIDDEN_OPTIONS.contains(&key) {
                return None;
            }
            let mut default = None;
            let choices: Vec<Choice> = choices
                .split_whitespace()
                .map(|c| {
                    let value = match c.strip_prefix('*') {
                        Some(v) => {
                            default = Some(v.to_owned());
                            v
                        }
                        None => c,
                    };
                    Choice { value: value.to_owned(), label: value.to_owned() }
                })
                .collect();
            if choices.len() < 2 {
                return None;
            }
            let default = default.unwrap_or_else(|| choices[0].value.clone());
            Some(OptionSpec {
                key: key.to_owned(),
                label: label.to_owned(),
                kind: OptionKind::Choice { choices, default },
                requires: None,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pwg_names() {
        assert_eq!(parse_pwg("custom_28.96x89.83mm_28.96x89.83mm"), Some((String::new(), 2896, 8983)));
        assert_eq!(parse_pwg("na_letter_8.5x11in"), Some(("letter".into(), 21590, 27940)));
        assert_eq!(parse_pwg("iso_a4_210x297mm"), Some(("a4".into(), 21000, 29700)));
        assert_eq!(parse_pwg("om_small-photo_100x150mm"), Some(("small photo".into(), 10000, 15000)));
        assert_eq!(parse_pwg("garbage"), None);
    }

    #[test]
    fn lpoptions_parsing() {
        let opts = parse_lpoptions(
            "PageSize/Media Size: 17x54 *29x90\nBrCutLabel/Cut every: 0 *1 2\nBrMirror/Mirror Printing: *OFF ON\n",
        );
        assert_eq!(opts.len(), 2);
        assert_eq!(opts[0].key, "BrCutLabel");
        assert_eq!(opts[0].label, "Cut every");
        match &opts[1].kind {
            OptionKind::Choice { default, choices } => {
                assert_eq!(default, "OFF");
                assert_eq!(choices.len(), 2);
            }
            _ => panic!(),
        }
    }
}
