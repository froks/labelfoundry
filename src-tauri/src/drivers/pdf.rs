//! Minimal single-page PDF containing one 1-bit image, used to hand labels to CUPS.

use std::io::Write;

use flate2::Compression;
use flate2::write::ZlibEncoder;

use super::Raster;

const PT_PER_MM: f64 = 72.0 / 25.4;

/// Placement of the raster on the page, in mm (origin top-left).
pub struct Page {
    pub width_mm: f64,
    pub height_mm: f64,
    pub left_mm: f64,
    pub top_mm: f64,
    pub dpi: u32,
}

pub fn single_image(page: &Page, raster: &Raster) -> Vec<u8> {
    let w_pt = page.width_mm * PT_PER_MM;
    let h_pt = page.height_mm * PT_PER_MM;
    let img_w = raster.width as f64 * 72.0 / page.dpi as f64;
    let img_h = raster.height as f64 * 72.0 / page.dpi as f64;
    let x = page.left_mm * PT_PER_MM;
    // PDF's origin is bottom-left.
    let y = h_pt - page.top_mm * PT_PER_MM - img_h;

    let mut z = ZlibEncoder::new(Vec::new(), Compression::default());
    z.write_all(&raster.data).expect("in-memory write");
    let image = z.finish().expect("in-memory write");
    let content = format!("q {img_w:.4} 0 0 {img_h:.4} {x:.4} {y:.4} cm /Im0 Do Q");

    let mut out: Vec<u8> = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets = Vec::new();
    let mut obj = |out: &mut Vec<u8>, body: &[u8]| {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", offsets.len()).as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    };
    obj(&mut out, b"<< /Type /Catalog /Pages 2 0 R >>");
    obj(&mut out, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>");
    obj(
        &mut out,
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w_pt:.4} {h_pt:.4}] \
             /Resources << /XObject << /Im0 5 0 R >> >> /Contents 4 0 R >>"
        )
        .as_bytes(),
    );
    obj(
        &mut out,
        &[format!("<< /Length {} >>\nstream\n", content.len()).as_bytes(), content.as_bytes(), b"\nendstream"].concat(),
    );
    obj(
        &mut out,
        &[
            format!(
                "<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceGray \
                 /BitsPerComponent 1 /Decode [1 0] /Interpolate false /Filter /FlateDecode /Length {} >>\nstream\n",
                raster.width,
                raster.height,
                image.len()
            )
            .as_bytes(),
            &image,
            b"\nendstream",
        ]
        .concat(),
    );

    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len() + 1).as_bytes());
    for o in &offsets {
        out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", offsets.len() + 1).as_bytes(),
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_valid_structure() {
        let raster = Raster { width: 16, height: 2, data: vec![0xFF, 0x00, 0x0F, 0xF0] };
        let page = Page { width_mm: 29.0, height_mm: 90.0, left_mm: 1.5, top_mm: 3.0, dpi: 300 };
        let pdf = single_image(&page, &raster);
        let find = |needle: &[u8]| pdf.windows(needle.len()).rposition(|w| w == needle);
        assert!(pdf.starts_with(b"%PDF-1.4"));
        assert!(find(b"/Width 16 /Height 2").is_some());
        assert!(find(b"/MediaBox [0 0 82.2047 255.1181]").is_some());
        // startxref and the xref table point at the right byte offsets
        let tail = String::from_utf8(pdf[find(b"startxref").unwrap()..].to_vec()).unwrap();
        let xref_pos: usize = tail.lines().nth(1).unwrap().parse().unwrap();
        assert!(pdf[xref_pos..].starts_with(b"xref"));
        let table = String::from_utf8(pdf[xref_pos..].to_vec()).unwrap();
        for (n, line) in table.lines().skip(3).take(5).enumerate() {
            let off: usize = line[..10].parse().unwrap();
            assert!(pdf[off..].starts_with(format!("{} 0 obj", n + 1).as_bytes()));
        }
    }
}

#[cfg(test)]
mod sample {
    use super::*;

    /// Writes a sample PDF to $LF_PDF_OUT for manual inspection.
    #[test]
    #[ignore]
    fn dump_sample() {
        let Ok(path) = std::env::var("LF_PDF_OUT") else { return };
        // 306 x 991 dots (29x90 printable): a border and a diagonal
        let (w, h) = (306u32, 991u32);
        let stride = w.div_ceil(8) as usize;
        let mut data = vec![0u8; stride * h as usize];
        for y in 0..h {
            for x in 0..w {
                let on = x < 4 || y < 4 || x >= w - 4 || y >= h - 4 || (x * h / w).abs_diff(y) < 3;
                if on {
                    data[y as usize * stride + (x / 8) as usize] |= 0x80 >> (x % 8);
                }
            }
        }
        let raster = Raster { width: w, height: h, data };
        let page = Page { width_mm: 28.96, height_mm: 89.83, left_mm: 1.52, top_mm: 2.96, dpi: 300 };
        std::fs::write(path, single_image(&page, &raster)).unwrap();
    }
}
