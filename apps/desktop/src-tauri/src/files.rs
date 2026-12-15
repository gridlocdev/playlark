//! Reading and writing files on disk (PRD §3.4), by the same rules as `packages/node-files`, which the server and the
//! CLI use: one data folder or music folder may be open in all three at once. Change a rule in both.

use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Why a call on the music folder was refused (`FolderErrorCode` in `packages/node-files`), or `Failed`.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Code {
    Changed,
    Deleted,
    Exists,
    NotFound,
    Outside,
    Busy,
    Failed,
}

#[derive(Debug)]
pub struct Error {
    pub code: Code,
    pub message: String,
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub fn new(code: Code, message: impl Into<String>) -> Self {
        Self { code, message: message.into() }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Self::new(Code::Failed, e.to_string())
    }
}

/// A missing file or folder as None; any other error stays one.
pub fn found<T>(read: io::Result<T>) -> io::Result<Option<T>> {
    match read {
        Ok(value) => Ok(Some(value)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The SHA-256 of some bytes, in hex: a file's version (PRD §3.5).
pub fn version_of(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

pub fn read_text(file: &Path) -> io::Result<Option<String>> {
    // As Node reads UTF-8: bytes that aren't become �.
    Ok(found(fs::read(file))?.map(|bytes| String::from_utf8_lossy(&bytes).into_owned()))
}

/// Reads a JSON file; None when it is missing or damaged, so the app starts with its defaults.
pub fn read_json(file: &Path) -> Option<serde_json::Value> {
    serde_json::from_slice(&fs::read(file).ok()?).ok()
}

pub fn write_json(file: &Path, value: &impl serde::Serialize) -> io::Result<()> {
    let mut text = serde_json::to_string(value)?;
    text.push('\n');
    write_atomic(file, text.as_bytes())
}

pub fn base_name(path: &Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}

/// A new temporary file's path beside `file`: `.<name>.<12 hex>.tmp`, which no listing shows.
pub fn temp_beside(file: &Path) -> PathBuf {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
    let seed = format!("{}-{}-{now}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed));
    file.with_file_name(format!(".{}.{}.tmp", base_name(file), &version_of(seed.as_bytes())[..12]))
}

/// Writes a file that isn't there yet, and flushes it to the disk.
pub fn write_new(file: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut handle = OpenOptions::new().write(true).create_new(true).open(file)?;
    handle.write_all(bytes)?;
    handle.sync_all()
}

/// Renames a file. Windows refuses while another program (a virus scanner, a sync client) has it open: try again.
pub fn rename(from: &Path, to: &Path) -> io::Result<()> {
    let mut wait = Duration::from_millis(20);
    loop {
        match fs::rename(from, to) {
            Err(e)
                if cfg!(windows)
                    && matches!(e.kind(), ErrorKind::PermissionDenied | ErrorKind::ResourceBusy)
                    && wait < Duration::from_millis(2000) =>
            {
                std::thread::sleep(wait);
                wait *= 2;
            }
            result => return result,
        }
    }
}

/// Moves a file, to another disk if need be, making the folder it goes to.
pub fn move_file(from: &Path, to: &Path) -> io::Result<()> {
    if let Some(folder) = to.parent() {
        fs::create_dir_all(folder)?;
    }
    match rename(from, to) {
        Err(e) if e.kind() == ErrorKind::CrossesDevices => {
            fs::copy(from, to)?;
            fs::remove_file(from)
        }
        result => result,
    }
}

/// Writes `bytes` to `file` so that a crash never leaves half of them: to a temporary file beside it, flushed, then
/// renamed over it. Makes the folder if needed. A symlinked file keeps its link.
pub fn write_atomic(file: &Path, bytes: &[u8]) -> io::Result<()> {
    let target = found(fs::canonicalize(file))?.unwrap_or_else(|| file.to_path_buf());
    let folder = target.parent().ok_or(ErrorKind::InvalidInput)?;
    fs::create_dir_all(folder)?;
    let temp = temp_beside(&target);
    let written = write_new(&temp, bytes).and_then(|()| rename(&temp, &target));
    if written.is_err() {
        let _ = fs::remove_file(&temp);
        return written;
    }
    sync_folder(folder)
}

/// Flushes a folder, so a rename in it survives a crash. Windows and some file systems (network shares, FAT) can't,
/// and the rename has happened either way.
pub fn sync_folder(folder: &Path) -> io::Result<()> {
    if cfg!(windows) {
        return Ok(());
    }
    match File::open(folder).and_then(|handle| handle.sync_all()) {
        Err(e)
            if matches!(
                e.kind(),
                ErrorKind::InvalidInput
                    | ErrorKind::Unsupported
                    | ErrorKind::IsADirectory
                    | ErrorKind::PermissionDenied
            ) || e.raw_os_error() == Some(9) =>
        {
            Ok(())
        }
        result => result,
    }
}

/// A lock older than this was left by a process that died, and is taken over.
const LOCK_STALE: Duration = Duration::from_secs(10);
/// How long a save waits for another's lock.
const LOCK_WAIT: Duration = Duration::from_secs(12);

/// `.<name>.lock` beside `file`.
pub fn lock_path(file: &Path) -> PathBuf {
    file.with_file_name(format!(".{}.lock", base_name(file)))
}

/// Runs `work` holding the lock file for `file`, so the app, the server and the CLI never check and write one file at
/// once. The folder must exist.
pub fn with_lock<T>(file: &Path, work: impl FnOnce() -> Result<T>) -> Result<T> {
    let lock = lock_path(file);
    let started = Instant::now();
    let mut wait = Duration::from_millis(5);
    loop {
        match OpenOptions::new().write(true).create_new(true).open(&lock) {
            Ok(mut handle) => {
                let noted = writeln!(handle, "{}", std::process::id());
                drop(handle);
                let result = noted.map_err(Error::from).and_then(|()| work());
                found(fs::remove_file(&lock))?;
                return result;
            }
            Err(e) if e.kind() != ErrorKind::AlreadyExists => return Err(e.into()),
            Err(_) => {}
        }
        let held = fs::metadata(&lock).and_then(|held| held.modified()).ok();
        if held.and_then(|at| at.elapsed().ok()).is_some_and(|age| age > LOCK_STALE) {
            found(fs::remove_file(&lock))?;
            continue;
        }
        if started.elapsed() > LOCK_WAIT {
            let name = base_name(file);
            return Err(Error::new(Code::Busy, format!("“{name}” is being saved by another program.")));
        }
        std::thread::sleep(wait);
        wait = (wait * 2).min(Duration::from_millis(100));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::temp_dir;

    #[test]
    fn a_write_replaces_the_file_and_leaves_nothing_beside_it() {
        let temp = temp_dir();
        let file = temp.path().join("new/file.txt");
        write_atomic(&file, b"one").unwrap();
        write_atomic(&file, b"two").unwrap();
        assert_eq!(read_text(&file).unwrap().as_deref(), Some("two"));
        assert_eq!(temp.names("new"), ["file.txt"]);
        assert_eq!(read_text(&temp.path().join("gone")).unwrap(), None);
    }

    #[test]
    fn a_version_is_the_hash_the_server_and_the_cli_use() {
        let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert_eq!(version_of(b"abc"), abc);
    }

    #[test]
    fn a_lock_is_waited_for_and_goes_when_the_work_is_done_or_fails() {
        let temp = temp_dir();
        let file = temp.file("a.txt", "");
        fs::write(lock_path(&file), "1\n").unwrap();
        let lock = lock_path(&file);
        let other = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            fs::remove_file(lock).unwrap();
        });
        let started = Instant::now();
        with_lock(&file, || Ok(())).unwrap();
        assert!(started.elapsed() >= Duration::from_millis(90));
        other.join().unwrap();
        assert!(with_lock(&file, || Err::<(), _>(Error::new(Code::Changed, "x"))).is_err());
        assert_eq!(temp.names(""), ["a.txt"]);
    }

    #[test]
    fn a_lock_left_by_a_process_that_died_is_taken_over() {
        let temp = temp_dir();
        let file = temp.file("a.txt", "");
        let lock = File::create(lock_path(&file)).unwrap();
        lock.set_modified(SystemTime::now() - Duration::from_secs(11)).unwrap();
        let started = Instant::now();
        with_lock(&file, || Ok(())).unwrap();
        assert!(started.elapsed() < Duration::from_secs(5));
        assert_eq!(temp.names(""), ["a.txt"]);
    }
}
