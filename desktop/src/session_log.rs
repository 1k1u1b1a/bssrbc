use std::{
    cell::Cell,
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
};
use windows_sys::Win32::{Foundation::SYSTEMTIME, System::SystemInformation::GetLocalTime};

fn local_time() -> SYSTEMTIME {
    let mut time = SYSTEMTIME::default();
    unsafe { GetLocalTime(&mut time) };
    time
}

pub struct SessionLog {
    path: PathBuf,
    enabled: Cell<bool>,
    failed: Cell<bool>,
}

impl SessionLog {
    pub fn new(folder: PathBuf) -> Self {
        let t = local_time();
        let name = format!(
            "rbc-{:04}-{:02}-{:02}_{:02}-{:02}-{:02}-{}.log",
            t.wYear,
            t.wMonth,
            t.wDay,
            t.wHour,
            t.wMinute,
            t.wSecond,
            std::process::id()
        );
        Self {
            path: folder.join(name),
            enabled: Cell::new(false),
            failed: Cell::new(false),
        }
    }

    pub fn folder(&self) -> io::Result<&Path> {
        let dir = self.path.parent().unwrap();
        fs::create_dir_all(dir)?;
        Ok(dir)
    }

    pub fn set_enabled(&self, enabled: bool) -> io::Result<()> {
        if self.enabled.replace(enabled) == enabled || !enabled {
            return Ok(());
        }
        self.failed.set(false);
        self.record(
            "INFO",
            concat!(
                "RBC Macro v",
                env!("CARGO_PKG_VERSION"),
                " - logging enabled"
            ),
        )
    }

    pub fn record(&self, level: &str, message: &str) -> io::Result<()> {
        if !self.enabled.get() {
            return Ok(());
        }
        let t = local_time();
        let line = format!(
            "[{:02}:{:02}:{:02}] {level} {message}\r\n",
            t.wHour, t.wMinute, t.wSecond
        );
        let result = self.folder().and_then(|_| {
            OpenOptions::new()
                .create(true)
                .append(true)
                .open(&self.path)?
                .write_all(line.as_bytes())
        });
        if self.failed.replace(result.is_err()) && result.is_err() {
            return Ok(());
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_toggle_keeps_one_file_and_preserves_history_beyond_screen_limit() {
        let root = std::env::temp_dir().join(format!("rbc-log-test-{}", std::process::id()));
        let log = SessionLog::new(root.clone());
        log.record("INFO", "before").unwrap();
        assert!(!log.path.exists());
        log.set_enabled(true).unwrap();
        log.set_enabled(true).unwrap();
        for i in 0..1001 {
            log.record("INFO", &format!("line {i}")).unwrap();
        }
        log.set_enabled(false).unwrap();
        log.record("WARN", "disabled").unwrap();
        log.set_enabled(true).unwrap();
        log.record("ERROR", "final – Ł").unwrap();
        let text = fs::read_to_string(&log.path).unwrap();
        assert_eq!(text.lines().count(), 1004);
        assert_eq!(text.matches("logging enabled").count(), 2);
        assert!(text.contains("] INFO line 0\r\n"));
        assert!(text.contains("] INFO line 1000\r\n"));
        assert!(!text.contains("before") && !text.contains("disabled"));
        assert!(text.ends_with("] ERROR final – Ł\r\n"));
        fs::remove_file(log.path).unwrap();
        fs::remove_dir(root).unwrap();
    }

    #[test]
    fn folder_works_while_disabled_and_write_errors_recover_without_spam() {
        let root = std::env::temp_dir().join(format!("rbc-log-retry-{}", std::process::id()));
        let log = SessionLog::new(root.clone());
        assert_eq!(log.folder().unwrap(), root);
        assert!(!log.path.exists());
        fs::remove_dir(&root).unwrap();
        fs::write(&root, b"blocked").unwrap();
        assert!(log.set_enabled(true).is_err());
        log.record("INFO", "still blocked").unwrap();
        fs::remove_file(&root).unwrap();
        log.record("SUCCESS", "recovered").unwrap();
        assert!(fs::read_to_string(&log.path)
            .unwrap()
            .ends_with("] SUCCESS recovered\r\n"));
        fs::remove_file(log.path).unwrap();
        fs::remove_dir(root).unwrap();
    }
}
