//! System clipboard access (X11 and Wayland) for pasting images and text into labels.
//!
//! The webview's own paste events don't reliably expose images on Linux, so the clipboard is
//! read here. On Wayland this uses the data-control protocol (KDE, wlroots compositors) and
//! falls back to X11 (XWayland) elsewhere.

use std::io::Cursor;
use std::sync::Mutex;

use arboard::Clipboard;
use base64::Engine;
use serde::Serialize;

#[derive(Serialize, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Content {
    /// A PNG data URL.
    #[serde(rename_all = "camelCase")]
    Image {
        data_url: String,
        width: u32,
        height: u32,
    },
    Text {
        text: String,
    },
    Empty,
}

/// One long-lived clipboard handle. On Linux the copied content is served by its owner, so
/// text we copy must outlive the command that copied it.
#[derive(Default)]
pub struct SystemClipboard(Mutex<Option<Clipboard>>);

impl SystemClipboard {
    fn with<T>(&self, f: impl FnOnce(&mut Clipboard) -> Result<T, String>) -> Result<T, String> {
        let mut slot = self.0.lock().map_err(|e| e.to_string())?;
        if slot.is_none() {
            *slot = Some(Clipboard::new().map_err(|e| format!("clipboard unavailable: {e}"))?);
        }
        f(slot.as_mut().expect("initialised above"))
    }

    /// Images take precedence over text: screenshot tools and browsers' "copy image" offer an
    /// image, sometimes alongside a URL or file name as text.
    pub fn read(&self) -> Result<Content, String> {
        self.with(|cb| {
            if let Ok(img) = cb.get_image() {
                let (width, height) = (img.width as u32, img.height as u32);
                let png = encode_png(width, height, &img.bytes)?;
                let b64 = base64::engine::general_purpose::STANDARD.encode(png);
                return Ok(Content::Image { data_url: format!("data:image/png;base64,{b64}"), width, height });
            }
            match cb.get_text() {
                Ok(text) if !text.trim().is_empty() => Ok(Content::Text { text }),
                _ => Ok(Content::Empty),
            }
        })
    }

    pub fn write_text(&self, text: String) -> Result<(), String> {
        self.with(|cb| cb.set_text(text).map_err(|e| format!("could not copy: {e}")))
    }
}

/// Encode 8-bit RGBA pixels as PNG.
fn encode_png(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    if width == 0 || height == 0 || rgba.len() != width as usize * height as usize * 4 {
        return Err(format!("clipboard image has unexpected size ({width} × {height}, {} bytes)", rgba.len()));
    }
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(Cursor::new(&mut out), width, height);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_compression(png::Compression::Fast);
    let mut w = enc.write_header().map_err(|e| e.to_string())?;
    w.write_image_data(rgba).map_err(|e| e.to_string())?;
    w.finish().map_err(|e| e.to_string())?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_roundtrip() {
        let rgba: Vec<u8> = (0..3 * 2).flat_map(|i| [i as u8 * 40, 0, 255, 255]).collect();
        let png = encode_png(3, 2, &rgba).unwrap();
        let mut dec = png::Decoder::new(Cursor::new(png)).read_info().unwrap();
        let mut buf = vec![0; dec.output_buffer_size().unwrap()];
        let info = dec.next_frame(&mut buf).unwrap();
        assert_eq!((info.width, info.height), (3, 2));
        assert_eq!(&buf[..info.buffer_size()], &rgba[..]);
    }

    #[test]
    fn png_rejects_wrong_size() {
        assert!(encode_png(2, 2, &[0; 12]).is_err());
        assert!(encode_png(0, 2, &[]).is_err());
    }

    /// Reads the real clipboard: `cargo test -p labelfoundry clipboard_live -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn clipboard_live() {
        match SystemClipboard::default().read().unwrap() {
            Content::Image { width, height, data_url } => {
                println!("image {width} × {height}, {} KiB as PNG data URL", data_url.len() / 1024)
            }
            Content::Text { text } => println!("text, {} chars", text.chars().count()),
            Content::Empty => println!("empty"),
        }
    }

    #[test]
    fn serialises_for_the_frontend() {
        let img = Content::Image { data_url: "data:x".into(), width: 1, height: 2 };
        assert_eq!(serde_json::to_string(&img).unwrap(), r#"{"kind":"image","dataUrl":"data:x","width":1,"height":2}"#);
        assert_eq!(serde_json::to_string(&Content::Empty).unwrap(), r#"{"kind":"empty"}"#);
    }
}
