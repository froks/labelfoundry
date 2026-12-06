//! Building raster print jobs.

use serde::Deserialize;

use crate::media::{CONTINUOUS_MAX_DOTS, CONTINUOUS_MIN_DOTS, LINE_BYTES, Media, MediaKind};

/// A 1-bit image, already laid out in printer orientation:
/// `width` dots across the tape, `height` raster lines along the feed direction.
/// Rows are packed MSB-first, `(width + 7) / 8` bytes per row; a set bit prints black.
#[derive(Debug, Clone)]
pub struct Bitmap {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

impl Bitmap {
    pub fn stride(&self) -> usize {
        (self.width as usize).div_ceil(8)
    }

    pub fn new_blank(width: u32, height: u32) -> Self {
        Bitmap {
            width,
            height,
            data: vec![0; (width as usize).div_ceil(8) * height as usize],
        }
    }

    pub fn get(&self, x: u32, y: u32) -> bool {
        let idx = y as usize * self.stride() + (x as usize / 8);
        self.data[idx] & (0x80 >> (x % 8)) != 0
    }

    pub fn set(&mut self, x: u32, y: u32, on: bool) {
        let stride = self.stride();
        let idx = y as usize * stride + (x as usize / 8);
        let mask = 0x80 >> (x % 8);
        if on {
            self.data[idx] |= mask;
        } else {
            self.data[idx] &= !mask;
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PrintOptions {
    pub copies: u16,
    pub auto_cut: bool,
    /// Cut after every N labels (1..=255), only used with auto cut.
    pub cut_every: u8,
    /// Cut after the last label even if it isn't a multiple of `cut_every`.
    pub cut_at_end: bool,
    /// Give priority to print quality over speed.
    pub high_quality: bool,
}

impl Default for PrintOptions {
    fn default() -> Self {
        PrintOptions {
            copies: 1,
            auto_cut: true,
            cut_every: 1,
            cut_at_end: true,
            high_quality: false,
        }
    }
}

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum JobError {
    #[error("image is {got} dots wide, {media} needs exactly {want}")]
    Width { media: &'static str, got: u32, want: u32 },
    #[error("image is {got} lines long, {media} needs exactly {want}")]
    Length { media: &'static str, got: u32, want: u32 },
    #[error("continuous label length must be {CONTINUOUS_MIN_DOTS}..={CONTINUOUS_MAX_DOTS} dots, got {0}")]
    ContinuousLength(u32),
    #[error("bitmap data is {got} bytes, expected {want}")]
    DataSize { got: usize, want: usize },
    #[error("copies must be at least 1")]
    NoCopies,
}

/// A validated print job: one image printed `copies` times.
pub struct Job<'a> {
    media: &'static Media,
    image: &'a Bitmap,
    opts: PrintOptions,
}

impl<'a> Job<'a> {
    pub fn new(media: &'static Media, image: &'a Bitmap, opts: PrintOptions) -> Result<Self, JobError> {
        if image.width != media.printable_width as u32 {
            return Err(JobError::Width {
                media: media.name,
                got: image.width,
                want: media.printable_width as u32,
            });
        }
        match media.kind {
            MediaKind::Continuous => {
                if !(CONTINUOUS_MIN_DOTS..=CONTINUOUS_MAX_DOTS).contains(&image.height) {
                    return Err(JobError::ContinuousLength(image.height));
                }
            }
            _ => {
                if image.height != media.printable_length as u32 {
                    return Err(JobError::Length {
                        media: media.name,
                        got: image.height,
                        want: media.printable_length as u32,
                    });
                }
            }
        }
        let want = image.stride() * image.height as usize;
        if image.data.len() != want {
            return Err(JobError::DataSize { got: image.data.len(), want });
        }
        if opts.copies == 0 {
            return Err(JobError::NoCopies);
        }
        Ok(Job { media, image, opts })
    }

    pub fn media(&self) -> &'static Media {
        self.media
    }

    pub fn pages(&self) -> u16 {
        self.opts.copies
    }

    /// Invalidate + initialize. Sent once at the start of a job.
    pub fn init_bytes() -> Vec<u8> {
        let mut v = vec![0u8; 200];
        v.extend_from_slice(&[0x1B, 0x40]);
        v
    }

    /// Status information request.
    pub fn status_request() -> [u8; 3] {
        [0x1B, 0x69, 0x53]
    }

    /// Resets the command mode to the printer default. Sent after the last page (QL-600).
    pub fn finish_bytes() -> [u8; 4] {
        [0x1B, 0x69, 0x61, 0xFF]
    }

    /// Control codes + raster data + print command for page `index` (0-based).
    pub fn page_bytes(&self, index: u16) -> Vec<u8> {
        let m = self.media;
        let o = &self.opts;
        let lines = self.image.height;
        let last = index + 1 == self.pages();
        let mut v = Vec::with_capacity(64 + lines as usize * (3 + LINE_BYTES));

        // Switch dynamic command mode -> raster
        v.extend_from_slice(&[0x1B, 0x69, 0x61, 0x01]);

        // Print information
        let mut flags = 0x80 | 0x02 | 0x04; // recover, media type, width
        if m.kind != MediaKind::Continuous {
            flags |= 0x08; // length
        }
        if o.high_quality {
            flags |= 0x40;
        }
        v.extend_from_slice(&[0x1B, 0x69, 0x7A, flags, m.kind.print_info_byte(), m.width_mm, m.length_mm]);
        v.extend_from_slice(&lines.to_le_bytes());
        v.push(if index == 0 { 0 } else { 1 });
        v.push(0);

        // Various mode: auto cut
        v.extend_from_slice(&[0x1B, 0x69, 0x4D, if o.auto_cut { 0x40 } else { 0x00 }]);
        if o.auto_cut {
            v.extend_from_slice(&[0x1B, 0x69, 0x41, o.cut_every.max(1)]);
        }
        // Expanded mode: cut at end
        v.extend_from_slice(&[0x1B, 0x69, 0x4B, if o.cut_at_end { 0x08 } else { 0x00 }]);
        // Margin (feed) amount
        v.extend_from_slice(&[0x1B, 0x69, 0x64]);
        v.extend_from_slice(&m.feed_margin.to_le_bytes());

        // Raster data
        for y in 0..lines {
            v.extend_from_slice(&[0x67, 0x00, LINE_BYTES as u8]);
            v.extend_from_slice(&self.raster_line(y));
        }

        v.push(if last { 0x1A } else { 0x0C });
        v
    }

    /// The complete job as one byte stream (e.g. for a raw CUPS queue).
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut v = Self::init_bytes();
        for i in 0..self.pages() {
            v.extend(self.page_bytes(i));
        }
        v.extend_from_slice(&Self::finish_bytes());
        v
    }

    /// One raster line. Image column `x` lands on head pin `right_margin + (width - 1 - x)`;
    /// the first byte of the line covers the right-margin side of the head.
    fn raster_line(&self, y: u32) -> [u8; LINE_BYTES] {
        let mut line = [0u8; LINE_BYTES];
        let w = self.image.width;
        let right = self.media.right_margin_pins as u32;
        for x in 0..w {
            if self.image.get(x, y) {
                let pin = right + (w - 1 - x);
                line[(pin / 8) as usize] |= 0x80 >> (pin % 8);
            }
        }
        line
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::by_id;

    #[test]
    fn rejects_wrong_size() {
        let m = by_id("62x29").unwrap();
        let img = Bitmap::new_blank(100, 271);
        assert!(matches!(Job::new(m, &img, PrintOptions::default()), Err(JobError::Width { .. })));
        let img = Bitmap::new_blank(696, 100);
        assert!(matches!(Job::new(m, &img, PrintOptions::default()), Err(JobError::Length { .. })));
    }

    #[test]
    fn die_cut_header_matches_reference_example() {
        // Reference example: 29x90 die-cut, speed priority -> flags without quality bit.
        let m = by_id("29x90").unwrap();
        let img = Bitmap::new_blank(306, 991);
        let job = Job::new(m, &img, PrintOptions::default()).unwrap();
        let p = job.page_bytes(0);
        assert_eq!(&p[0..4], &[0x1B, 0x69, 0x61, 0x01]);
        assert_eq!(
            &p[4..17],
            &[0x1B, 0x69, 0x7A, 0x8E, 0x0B, 29, 90, 0xDF, 0x03, 0x00, 0x00, 0x00, 0x00]
        );
        assert_eq!(*p.last().unwrap(), 0x1A);
    }

    #[test]
    fn continuous_has_no_length_flag_and_feed_margin() {
        let m = by_id("62X1").unwrap();
        let img = Bitmap::new_blank(696, 300);
        let job = Job::new(m, &img, PrintOptions::default()).unwrap();
        let p = job.page_bytes(0);
        assert_eq!(p[7], 0x86);
        let margin = p.windows(3).position(|w| w == [0x1B, 0x69, 0x64]).unwrap();
        assert_eq!(&p[margin + 3..margin + 5], &[35, 0]);
    }

    #[test]
    fn copies_use_form_feed_between_pages() {
        let m = by_id("62x29").unwrap();
        let img = Bitmap::new_blank(696, 271);
        let opts = PrintOptions { copies: 3, ..Default::default() };
        let job = Job::new(m, &img, opts).unwrap();
        assert_eq!(*job.page_bytes(0).last().unwrap(), 0x0C);
        assert_eq!(*job.page_bytes(1).last().unwrap(), 0x0C);
        assert_eq!(*job.page_bytes(2).last().unwrap(), 0x1A);
        assert_eq!(job.page_bytes(1)[15], 1, "starting-page flag");
        let all = job.to_bytes();
        assert_eq!(&all[all.len() - 4..], &Job::finish_bytes());
    }

    #[test]
    fn pixel_mapping_is_mirrored_with_right_margin() {
        let m = by_id("62x29").unwrap(); // right margin 12, width 696
        let mut img = Bitmap::new_blank(696, 271);
        img.set(0, 0, true); // leftmost image pixel -> pin 12 + 695 = 707
        img.set(695, 0, true); // rightmost image pixel -> pin 12
        let job = Job::new(m, &img, PrintOptions::default()).unwrap();
        let line = job.raster_line(0);
        assert_eq!(line[1], 0x80 >> 4); // pin 12
        assert_eq!(line[88], 0x80 >> 3); // pin 707
        assert_eq!(line.iter().map(|b| b.count_ones()).sum::<u32>(), 2);
    }
}
