//! A log file that cannot grow without bound.
//!
//! Lines are appended to one file. When the next line would take it past
//! its size limit, the file becomes the single older generation (same name
//! with `.1` added), replacing the previous one, and a new file is started.
//! At most two files exist, so at most twice the limit is ever used.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct RotatingLog {
    path: PathBuf,
    max_bytes: u64,
}

impl RotatingLog {
    #[must_use]
    pub fn new(path: PathBuf, max_bytes: u64) -> Self {
        Self { path, max_bytes }
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Where the older generation is kept.
    #[must_use]
    pub fn older_path(&self) -> PathBuf {
        let mut name = self.path.clone().into_os_string();
        name.push(".1");
        PathBuf::from(name)
    }

    /// Adds one line, creating the folder and the file when needed.
    ///
    /// # Errors
    /// Fails when the folder or the file cannot be written.
    pub fn append(&self, line: &str) -> io::Result<()> {
        let added = u64::try_from(line.len())
            .unwrap_or(u64::MAX)
            .saturating_add(1);
        match fs::metadata(&self.path) {
            Ok(current) if current.len().saturating_add(added) > self.max_bytes => {
                let older = self.older_path();
                match fs::remove_file(&older) {
                    Err(err) if err.kind() != io::ErrorKind::NotFound => return Err(err),
                    _ => {}
                }
                fs::rename(&self.path, older)?;
            }
            Ok(_) => {}
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                if let Some(folder) = self.path.parent() {
                    fs::create_dir_all(folder)?;
                }
            }
            Err(err) => return Err(err),
        }
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        writeln!(file, "{line}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A log in a fresh folder of its own, removed when the value is dropped.
    struct Scratch {
        folder: PathBuf,
        log: RotatingLog,
    }

    impl Scratch {
        fn new(test: &str, max_bytes: u64) -> Self {
            let folder = std::env::temp_dir()
                .join(format!("omnivolume-logfile-{}-{test}", std::process::id()));
            let _ = fs::remove_dir_all(&folder);
            // One level deeper than what exists: the log must create it.
            let log = RotatingLog::new(folder.join("logs").join("test.log"), max_bytes);
            Self { folder, log }
        }

        fn read(&self, path: &Path) -> String {
            fs::read_to_string(path).unwrap_or_default()
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.folder);
        }
    }

    #[test]
    fn lines_are_appended_in_order_and_the_folder_is_created() {
        let scratch = Scratch::new("append", 1_000);
        scratch.log.append("first").expect("first line");
        scratch.log.append("second").expect("second line");
        assert_eq!(scratch.read(scratch.log.path()), "first\nsecond\n");
        assert!(!scratch.log.older_path().exists());
    }

    #[test]
    fn a_full_file_becomes_the_older_generation() {
        // Room for two 10-byte lines (9 characters and the line end).
        let scratch = Scratch::new("rotate", 20);
        for line in ["line 0001", "line 0002", "line 0003"] {
            scratch.log.append(line).expect("append");
        }
        assert_eq!(
            scratch.read(&scratch.log.older_path()),
            "line 0001\nline 0002\n"
        );
        assert_eq!(scratch.read(scratch.log.path()), "line 0003\n");
    }

    #[test]
    fn only_one_older_generation_is_kept_and_the_size_stays_bounded() {
        let scratch = Scratch::new("bounded", 20);
        for number in 1..=9 {
            scratch
                .log
                .append(&format!("line {number:04}"))
                .expect("append");
            let used = [scratch.log.path().to_path_buf(), scratch.log.older_path()]
                .iter()
                .filter_map(|path| fs::metadata(path).ok())
                .map(|data| data.len())
                .sum::<u64>();
            assert!(used <= 40, "{used} bytes after line {number}");
        }
        // Lines 1 to 6 are gone; the last three are still there.
        assert_eq!(
            scratch.read(&scratch.log.older_path()),
            "line 0007\nline 0008\n"
        );
        assert_eq!(scratch.read(scratch.log.path()), "line 0009\n");
    }

    #[test]
    fn a_line_longer_than_the_limit_is_still_written() {
        // Losing a message would be worse than exceeding the limit once.
        let scratch = Scratch::new("long", 5);
        scratch.log.append("short").expect("append");
        scratch.log.append("a much longer line").expect("append");
        assert_eq!(scratch.read(scratch.log.path()), "a much longer line\n");
        assert_eq!(scratch.read(&scratch.log.older_path()), "short\n");
    }
}
