mod clipboard;
mod drivers;

use std::path::PathBuf;
use std::sync::Arc;

use base64::Engine;
use drivers::{MediaSpec, OptionSpec, OptionValues, PrintJob, PrinterInfo, PrinterStatus, Raster, Registry};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, State};

type CmdResult<T> = Result<T, String>;

#[derive(Clone, Default)]
struct AppState(Arc<Registry>);

/// Run blocking driver work (USB, IPP, subprocesses) off the async runtime.
async fn blocking<T: Send + 'static>(f: impl FnOnce() -> CmdResult<T> + Send + 'static) -> CmdResult<T> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn list_printers(state: State<'_, AppState>) -> CmdResult<Vec<PrinterInfo>> {
    let reg = state.0.clone();
    blocking(move || Ok(reg.discover())).await
}

#[derive(Serialize)]
struct PrinterDetails {
    media: Vec<MediaSpec>,
    options: Vec<OptionSpec>,
}

#[tauri::command]
async fn printer_details(state: State<'_, AppState>, printer_id: String) -> CmdResult<PrinterDetails> {
    let reg = state.0.clone();
    blocking(move || {
        let (driver, info) = reg.find(&printer_id)?;
        Ok(PrinterDetails { media: driver.media(&info)?, options: driver.options(&info)? })
    })
    .await
}

#[tauri::command]
async fn detect(state: State<'_, AppState>, printer_id: String) -> CmdResult<PrinterStatus> {
    let reg = state.0.clone();
    blocking(move || {
        let (driver, info) = reg.find(&printer_id)?;
        driver.status(&info)
    })
    .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PrintRequest {
    printer_id: String,
    media_id: String,
    width: u32,
    height: u32,
    /// Packed 1-bit rows, base64 encoded.
    data: String,
    copies: u32,
    options: OptionValues,
}

#[derive(Clone, Serialize)]
struct Progress {
    done: u32,
    total: u32,
}

#[tauri::command]
async fn print_label(app: AppHandle, state: State<'_, AppState>, req: PrintRequest) -> CmdResult<()> {
    let reg = state.0.clone();
    let data =
        base64::engine::general_purpose::STANDARD.decode(&req.data).map_err(|e| format!("bad bitmap data: {e}"))?;
    let raster = Raster { width: req.width, height: req.height, data };
    if raster.data.len() != raster.stride() * raster.height as usize {
        return Err("bitmap size does not match its dimensions".into());
    }
    blocking(move || {
        let (driver, info) = reg.find(&req.printer_id)?;
        let media = driver
            .media(&info)?
            .into_iter()
            .find(|m| m.id == req.media_id)
            .ok_or_else(|| format!("{} does not support media {}", info.name, req.media_id))?;
        let job = PrintJob { media: &media, raster: &raster, copies: req.copies.max(1), options: &req.options };
        driver.print(&info, &job, &mut |done, total| {
            let _ = app.emit("print-progress", Progress { done, total });
        })
    })
    .await
}

/// Font families installed on the system (via fontconfig).
#[tauri::command]
async fn list_fonts() -> Vec<String> {
    let Ok(out) = tokio::process::Command::new("fc-list").args([":", "family"]).output().await else {
        return Vec::new();
    };
    let mut fams: Vec<String> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| l.split(',').next())
        .map(|f| f.trim().replace('\\', ""))
        .filter(|f| !f.is_empty() && !f.starts_with('.'))
        .collect();
    fams.sort_by_key(|f| f.to_lowercase());
    fams.dedup();
    fams
}

#[tauri::command]
async fn read_text_file(path: PathBuf) -> CmdResult<String> {
    tokio::fs::read_to_string(&path).await.map_err(|e| format!("{}: {e}", path.display()))
}

#[tauri::command]
async fn write_text_file(path: PathBuf, contents: String) -> CmdResult<()> {
    tokio::fs::write(&path, contents).await.map_err(|e| format!("{}: {e}", path.display()))
}

#[derive(Default)]
struct ClipboardState(Arc<clipboard::SystemClipboard>);

/// The clipboard's image (as a PNG data URL) or text.
#[tauri::command]
async fn clipboard_read(state: State<'_, ClipboardState>) -> CmdResult<clipboard::Content> {
    let cb = state.0.clone();
    blocking(move || cb.read()).await
}

#[tauri::command]
async fn clipboard_write_text(state: State<'_, ClipboardState>, text: String) -> CmdResult<()> {
    let cb = state.0.clone();
    blocking(move || cb.write_text(text)).await
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState::default())
        .manage(ClipboardState::default())
        .invoke_handler(tauri::generate_handler![
            list_printers,
            printer_details,
            detect,
            print_label,
            list_fonts,
            read_text_file,
            write_text_file,
            clipboard_read,
            clipboard_write_text
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
