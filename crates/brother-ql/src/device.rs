//! Talking to a Brother QL printer through the Linux `usblp` driver (`/dev/usb/lp*`).

use std::fs::{File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::job::Job;
use crate::status::{STATUS_LEN, Status, StatusType};

#[derive(Debug, thiserror::Error)]
pub enum DeviceError {
    #[error("no Brother QL printer found (is it connected, switched on and not in Editor Lite mode?)")]
    NotFound,
    #[error("permission denied opening {0} (see scripts/setup-system.sh for the udev rule)")]
    Permission(PathBuf),
    #[error("{path}: {source}")]
    Io { path: PathBuf, source: std::io::Error },
    #[error("printer did not answer within {0:?}")]
    Timeout(Duration),
    #[error("invalid status from printer: {0}")]
    BadStatus(#[from] crate::status::ParseError),
    #[error("printer reports: {}", .0.join(", "))]
    Printer(Vec<&'static str>),
    #[error("no label roll detected")]
    NoMedia,
    #[error("loaded media is {loaded}, but the label is designed for {wanted}")]
    WrongMedia { loaded: String, wanted: &'static str },
}

#[derive(Debug, Clone, Serialize)]
pub struct PrinterInfo {
    pub path: PathBuf,
    pub model: String,
}

/// Find connected Brother QL printers handled by the `usblp` kernel driver.
pub fn discover() -> Vec<PrinterInfo> {
    let mut found = Vec::new();
    let Ok(entries) = std::fs::read_dir("/sys/class/usbmisc") else {
        return found;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with("lp") {
            continue;
        }
        let Ok(id) = std::fs::read_to_string(entry.path().join("device/ieee1284_id")) else {
            continue;
        };
        let field = |key: &str| {
            id.split(';')
                .find_map(|kv| kv.trim().strip_prefix(key).map(str::to_owned))
        };
        let mfg = field("MFG:").unwrap_or_default();
        let mdl = field("MDL:").unwrap_or_default();
        if mfg.eq_ignore_ascii_case("Brother") && mdl.starts_with("QL-") {
            found.push(PrinterInfo { path: PathBuf::from("/dev/usb").join(&name), model: mdl });
        }
    }
    found.sort_by(|a, b| a.path.cmp(&b.path));
    found
}

pub struct Printer {
    path: PathBuf,
    file: File,
}

const POLL: Duration = Duration::from_millis(10);

impl Printer {
    pub fn open(path: &Path) -> Result<Self, DeviceError> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(path)
            .map_err(|e| match e.kind() {
                ErrorKind::PermissionDenied => DeviceError::Permission(path.to_owned()),
                _ => DeviceError::Io { path: path.to_owned(), source: e },
            })?;
        Ok(Printer { path: path.to_owned(), file })
    }

    /// Open the first discovered printer.
    pub fn open_first() -> Result<Self, DeviceError> {
        let info = discover().into_iter().next().ok_or(DeviceError::NotFound)?;
        Self::open(&info.path)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn io(&self, source: std::io::Error) -> DeviceError {
        DeviceError::Io { path: self.path.clone(), source }
    }

    fn write_all(&mut self, mut buf: &[u8], timeout: Duration) -> Result<(), DeviceError> {
        let start = Instant::now();
        while !buf.is_empty() {
            match self.file.write(buf) {
                Ok(0) => {}
                Ok(n) => {
                    buf = &buf[n..];
                    continue;
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock || e.kind() == ErrorKind::Interrupted => {}
                Err(e) => return Err(self.io(e)),
            }
            if start.elapsed() > timeout {
                return Err(DeviceError::Timeout(timeout));
            }
            std::thread::sleep(POLL);
        }
        Ok(())
    }

    /// Discard anything the printer sent earlier.
    fn drain(&mut self) {
        let mut buf = [0u8; 64];
        for _ in 0..16 {
            match self.file.read(&mut buf) {
                Ok(n) if n > 0 => continue,
                _ => break,
            }
        }
    }

    /// Read one 32-byte status message.
    pub fn read_status(&mut self, timeout: Duration) -> Result<Status, DeviceError> {
        let start = Instant::now();
        let mut buf = Vec::with_capacity(STATUS_LEN);
        let mut chunk = [0u8; STATUS_LEN];
        while buf.len() < STATUS_LEN {
            match self.file.read(&mut chunk[..STATUS_LEN - buf.len()]) {
                Ok(n) if n > 0 => {
                    buf.extend_from_slice(&chunk[..n]);
                    // Resynchronise if we picked up the middle of a message.
                    if buf[0] != 0x80 {
                        buf.clear();
                    }
                    continue;
                }
                Ok(_) => {}
                Err(e) if e.kind() == ErrorKind::WouldBlock || e.kind() == ErrorKind::Interrupted => {}
                Err(e) => return Err(self.io(e)),
            }
            if start.elapsed() > timeout {
                return Err(DeviceError::Timeout(timeout));
            }
            std::thread::sleep(POLL);
        }
        Ok(Status::parse(&buf)?)
    }

    /// Reset the printer and ask for its status (includes loaded media).
    pub fn status(&mut self) -> Result<Status, DeviceError> {
        self.drain();
        self.write_all(&Job::init_bytes(), Duration::from_secs(5))?;
        self.write_all(&Job::status_request(), Duration::from_secs(5))?;
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let s = self.read_status(left)?;
            if s.status_type == StatusType::Reply || s.status_type == StatusType::Error {
                return Ok(s);
            }
        }
    }

    /// Print a job, waiting for each page to complete. `progress(done, total)` is called after
    /// every page.
    pub fn print(&mut self, job: &Job, mut progress: impl FnMut(u16, u16)) -> Result<(), DeviceError> {
        let status = self.status()?;
        if status.has_error() {
            return Err(DeviceError::Printer(status.errors));
        }
        let loaded = status.media.ok_or(DeviceError::NoMedia)?;
        if loaded.id != job.media().id {
            return Err(DeviceError::WrongMedia { loaded: loaded.name.to_owned(), wanted: job.media().name });
        }

        let total = job.pages();
        for page in 0..total {
            self.write_all(&job.page_bytes(page), Duration::from_secs(30))?;
            self.wait_page_done()?;
            progress(page + 1, total);
        }
        self.write_all(&Job::finish_bytes(), Duration::from_secs(5))?;
        Ok(())
    }

    fn wait_page_done(&mut self) -> Result<(), DeviceError> {
        // Long labels (up to 1 m) plus cooling pauses can take a while.
        let deadline = Instant::now() + Duration::from_secs(120);
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(DeviceError::Timeout(Duration::from_secs(120)));
            }
            let s = self.read_status(left)?;
            if s.has_error() {
                // Cancel whatever is left in the printer.
                let _ = self.write_all(&Job::init_bytes(), Duration::from_secs(2));
                return Err(DeviceError::Printer(if s.errors.is_empty() {
                    vec!["Unknown error"]
                } else {
                    s.errors
                }));
            }
            if s.status_type == StatusType::PrintingCompleted {
                return Ok(());
            }
        }
    }
}
