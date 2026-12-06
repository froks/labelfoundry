//! Media (label roll) definitions for 720-pin Brother QL printers (QL-600/700/710W/720NW).
//!
//! Values come from Brother's "Raster Command Reference QL-600/QL-710W/QL-720NW" v1.02,
//! section 2.3 (page size, raster line pins).

use serde::Serialize;

/// Total number of pins on the print head.
pub const HEAD_PINS: u16 = 720;
/// Bytes per uncompressed raster line (720 / 8).
pub const LINE_BYTES: usize = 90;
/// Print resolution in dots per inch (both directions in normal mode).
pub const DPI: u16 = 300;

/// Feed margin for continuous tape: minimum 3 mm = 35 dots.
pub const CONTINUOUS_FEED_DOTS: u16 = 35;
/// Minimum / maximum continuous length in dots (12.7 mm .. 1000 mm).
pub const CONTINUOUS_MIN_DOTS: u32 = 150;
pub const CONTINUOUS_MAX_DOTS: u32 = 11811;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaKind {
    Continuous,
    DieCut,
    Round,
}

impl MediaKind {
    /// Media type byte used in the print information command.
    pub fn print_info_byte(self) -> u8 {
        match self {
            MediaKind::Continuous => 0x0A,
            MediaKind::DieCut | MediaKind::Round => 0x0B,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Media {
    /// Stable identifier, matches the CUPS PPD page size names (e.g. "62x29", "62X1").
    pub id: &'static str,
    pub name: &'static str,
    pub kind: MediaKind,
    /// Width in mm as reported by the printer status / used in print info.
    pub width_mm: u8,
    /// Length in mm (0 for continuous tape).
    pub length_mm: u8,
    /// Length value the printer reports in its status (differs for 60x86 which reports 87).
    #[serde(skip)]
    pub status_length_mm: u8,
    /// Printable width across the tape, in dots.
    pub printable_width: u16,
    /// Printable length along the feed direction in dots (0 for continuous tape).
    pub printable_length: u16,
    /// Number of unused pins on the "right" side of the head (see raster line layout).
    pub right_margin_pins: u16,
    /// Value for the "specify margin amount" (ESC i d) command.
    pub feed_margin: u16,
}

const fn cont(id: &'static str, name: &'static str, w: u8, pw: u16, right: u16) -> Media {
    Media {
        id,
        name,
        kind: MediaKind::Continuous,
        width_mm: w,
        length_mm: 0,
        status_length_mm: 0,
        printable_width: pw,
        printable_length: 0,
        right_margin_pins: right,
        feed_margin: CONTINUOUS_FEED_DOTS,
    }
}

#[allow(clippy::too_many_arguments)]
const fn die(
    id: &'static str,
    name: &'static str,
    kind: MediaKind,
    w: u8,
    l: u8,
    status_l: u8,
    pw: u16,
    pl: u16,
    right: u16,
    feed: u16,
) -> Media {
    Media {
        id,
        name,
        kind,
        width_mm: w,
        length_mm: l,
        status_length_mm: status_l,
        printable_width: pw,
        printable_length: pl,
        right_margin_pins: right,
        feed_margin: feed,
    }
}

use MediaKind::{DieCut, Round};

pub const MEDIA: &[Media] = &[
    cont("12X1", "12 mm continuous", 12, 106, 29),
    cont("29X1", "29 mm continuous", 29, 306, 6),
    cont("38X1", "38 mm continuous", 38, 413, 12),
    cont("50X1", "50 mm continuous", 50, 554, 12),
    cont("54X1", "54 mm continuous", 54, 590, 0),
    cont("62X1", "62 mm continuous", 62, 696, 12),
    die("17x54", "17 × 54 mm", DieCut, 17, 54, 54, 165, 566, 0, 0),
    die("17x87", "17 × 87 mm", DieCut, 17, 87, 87, 165, 956, 0, 0),
    die("23x23", "23 × 23 mm", DieCut, 23, 23, 23, 236, 202, 42, 0),
    die("29x42", "29 × 42 mm", DieCut, 29, 42, 42, 306, 425, 6, 0),
    die("29x90", "29 × 90 mm", DieCut, 29, 90, 90, 306, 991, 6, 0),
    die("38x90", "38 × 90 mm", DieCut, 38, 90, 90, 413, 991, 12, 0),
    die("39x48", "39 × 48 mm", DieCut, 39, 48, 48, 425, 495, 6, 0),
    die("52x29", "52 × 29 mm", DieCut, 52, 29, 29, 578, 271, 0, 0),
    die("60x86", "60 × 86 mm", DieCut, 60, 86, 87, 672, 954, 24, 0),
    die("62x29", "62 × 29 mm", DieCut, 62, 29, 29, 696, 271, 12, 0),
    die("62x100", "62 × 100 mm", DieCut, 62, 100, 100, 696, 1109, 12, 0),
    // 12 mm round labels need a 35 dot margin on 720-pin models (see 2011 QL reference, ESC i d).
    die("12Dia", "12 mm round", Round, 12, 12, 12, 94, 94, 113, 35),
    die("24Dia", "24 mm round", Round, 24, 24, 24, 236, 236, 42, 0),
    die("58Dia", "58 mm round", Round, 58, 58, 58, 618, 618, 51, 0),
];

pub fn by_id(id: &str) -> Option<&'static Media> {
    MEDIA.iter().find(|m| m.id == id)
}

/// Find the media matching what the printer reported in its status.
/// `media_type` is the raw status byte (0x0A/0x4A continuous, 0x0B/0x4B die-cut).
pub fn from_status(width_mm: u8, length_mm: u8, media_type: u8) -> Option<&'static Media> {
    let continuous = match media_type & 0x0F {
        0x0A => true,
        0x0B => false,
        _ => return None,
    };
    MEDIA.iter().find(|m| {
        m.width_mm == width_mm
            && if continuous {
                m.kind == MediaKind::Continuous
            } else {
                m.kind != MediaKind::Continuous && m.status_length_mm == length_mm
            }
    })
}

pub fn mm_to_dots(mm: f64) -> u32 {
    (mm * DPI as f64 / 25.4).round() as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_media_fits_on_head() {
        for m in MEDIA {
            assert!(
                m.printable_width + m.right_margin_pins <= HEAD_PINS,
                "{} overflows head",
                m.id
            );
        }
    }

    #[test]
    fn status_lookup() {
        assert_eq!(from_status(62, 0, 0x4A).unwrap().id, "62X1");
        assert_eq!(from_status(62, 29, 0x4B).unwrap().id, "62x29");
        assert_eq!(from_status(60, 87, 0x4B).unwrap().id, "60x86");
        assert_eq!(from_status(29, 90, 0x0B).unwrap().id, "29x90");
        assert!(from_status(0, 0, 0x00).is_none());
    }
}
