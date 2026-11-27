//! Cross-platform hardened file I/O, symlink/FIFO defense, shared transcript reading,
//! atomic writes, and PID/timestamp self-healing directory locks.

use crate::platform::is_pid_alive;
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tempfile::NamedTempFile;

pub const STALE_LOCK_AGE_MS: i64 = 30_000;

/// Cross-platform file identity fingerprint used to detect rotation/truncation/replacement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct FileFingerprint {
    pub size: u64,
    pub mtime_ns: i128,
    pub ctime_ns: i128,
    pub dev: u64,
    pub ino: u64,
}

pub fn now_epoch_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn system_time_ns(st: io::Result<SystemTime>) -> i128 {
    st.ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos() as i128)
        .unwrap_or(0)
}

/// Opens a regular file safely without following symlinks or blocking on FIFOs/devices.
/// On Windows, opens with full share flags so appending processes (`agy`) are never blocked.
pub fn open_regular_readonly(path: &Path) -> io::Result<(File, FileFingerprint)> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
        use std::os::unix::io::AsRawFd;

        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
            .open(path)?;

        let meta = file.metadata()?;
        // Check POSIX file type via fstat to defend against FIFOs, devices, sockets, dirs.
        let mut stat: libc::stat = unsafe { std::mem::zeroed() };
        if unsafe { libc::fstat(file.as_raw_fd(), &mut stat) } != 0 {
            return Err(io::Error::last_os_error());
        }
        if (stat.st_mode & libc::S_IFMT) != libc::S_IFREG {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "target is not a regular file",
            ));
        }

        let fp = FileFingerprint {
            size: meta.len(),
            mtime_ns: system_time_ns(meta.modified()),
            ctime_ns: (stat.st_ctime as i128) * 1_000_000_000 + (stat.st_ctime_nsec as i128),
            dev: meta.dev(),
            ino: meta.ino(),
        };
        Ok((file, fp))
    }

    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{
            BY_HANDLE_FILE_INFORMATION, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
            FILE_TYPE_DISK, GetFileInformationByHandle, GetFileType,
        };

        let link_meta = fs::symlink_metadata(path)?;
        if link_meta.file_type().is_symlink() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "refusing to follow symlink",
            ));
        }
        if !link_meta.file_type().is_file() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "target is not a regular file",
            ));
        }

        let file = OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
            .open(path)?;

        let handle = file.as_raw_handle();
        let ftype = unsafe { GetFileType(handle) };
        if ftype != FILE_TYPE_DISK {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "target is not a disk file",
            ));
        }

        let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
        let ok = unsafe { GetFileInformationByHandle(handle, &mut info) };
        let (dev, ino, size, ctime_ns, mtime_ns) = if ok != 0 {
            let sz = ((info.nFileSizeHigh as u64) << 32) | (info.nFileSizeLow as u64);
            let idx = ((info.nFileIndexHigh as u64) << 32) | (info.nFileIndexLow as u64);
            let ft_to_ns = |ft: windows_sys::Win32::Foundation::FILETIME| -> i128 {
                let ticks = ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64);
                (ticks as i128) * 100
            };
            (
                info.dwVolumeSerialNumber as u64,
                idx,
                sz,
                ft_to_ns(info.ftCreationTime),
                ft_to_ns(info.ftLastWriteTime),
            )
        } else {
            let meta = file.metadata()?;
            (
                0,
                0,
                meta.len(),
                system_time_ns(meta.created()),
                system_time_ns(meta.modified()),
            )
        };

        Ok((
            file,
            FileFingerprint {
                size,
                mtime_ns,
                ctime_ns,
                dev,
                ino,
            },
        ))
    }
}

/// Reads an entire regular file safely up to `max_bytes`.
pub fn read_bounded_file(path: &Path, max_bytes: usize) -> io::Result<(Vec<u8>, FileFingerprint)> {
    let (file, fp) = open_regular_readonly(path)?;
    let mut limited = file.take((max_bytes + 1) as u64);
    let mut buf = Vec::with_capacity(fp.size.min(max_bytes as u64) as usize);
    limited.read_to_end(&mut buf)?;
    if buf.len() > max_bytes {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("file exceeds {max_bytes} byte limit"),
        ));
    }
    Ok((buf, fp))
}

/// Reads a bounded slice starting at `offset` from a regular file.
pub fn read_file_from_offset(
    path: &Path,
    offset: u64,
    max_bytes: usize,
) -> io::Result<(Vec<u8>, FileFingerprint)> {
    let (mut file, fp) = open_regular_readonly(path)?;
    file.seek(SeekFrom::Start(offset))?;
    let mut limited = file.take(max_bytes as u64);
    let mut buf = Vec::new();
    limited.read_to_end(&mut buf)?;
    Ok((buf, fp))
}

/// Atomically writes `bytes` to `path` via a temp file in the target directory + persist.
pub fn atomic_write_bytes(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "path has no parent"))?;
    fs::create_dir_all(parent)?;
    let mut tmp = NamedTempFile::new_in(parent)?;
    tmp.write_all(bytes)?;
    tmp.as_file().sync_all()?;
    tmp.persist(path).map_err(|e| e.error)?;
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct LockOwner {
    pid: u32,
    created_at_ms: i64,
    token: String,
}

/// Self-healing directory lock storing `{ pid, created_at_ms, token }`.
pub struct LockGuard {
    lock_dir: PathBuf,
    owner_file: PathBuf,
    token: String,
}

impl LockGuard {
    pub fn acquire(lock_dir: &Path, wait_timeout: Duration) -> io::Result<Self> {
        if let Some(parent) = lock_dir.parent() {
            fs::create_dir_all(parent)?;
        }

        let token = uuid::Uuid::new_v4().to_string();
        let owner_file = lock_dir.join("owner.json");
        let start = std::time::Instant::now();

        loop {
            match fs::create_dir(lock_dir) {
                Ok(()) => {
                    let owner = LockOwner {
                        pid: std::process::id(),
                        created_at_ms: now_epoch_ms(),
                        token: token.clone(),
                    };
                    if let Ok(json) = serde_json::to_vec(&owner) {
                        let _ = fs::write(&owner_file, json);
                    }
                    return Ok(Self {
                        lock_dir: lock_dir.to_path_buf(),
                        owner_file,
                        token,
                    });
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                    if Self::try_reclaim_stale(lock_dir, &owner_file) {
                        continue;
                    }
                    if start.elapsed() >= wait_timeout {
                        return Err(io::Error::new(
                            io::ErrorKind::TimedOut,
                            format!("timed out waiting for lock {}", lock_dir.display()),
                        ));
                    }
                    std::thread::sleep(Duration::from_millis(25));
                }
                Err(e) => return Err(e),
            }
        }
    }

    fn try_reclaim_stale(lock_dir: &Path, owner_file: &Path) -> bool {
        let now = now_epoch_ms();
        match fs::read(owner_file) {
            Ok(bytes) => {
                if let Ok(owner) = serde_json::from_slice::<LockOwner>(&bytes) {
                    let age = now.saturating_sub(owner.created_at_ms);
                    if age > STALE_LOCK_AGE_MS && !is_pid_alive(owner.pid) {
                        let _ = fs::remove_dir_all(lock_dir);
                        return true;
                    }
                    false
                } else {
                    // Corrupted owner file: reclaim if directory mtime is stale.
                    Self::is_dir_stale(lock_dir, now)
                }
            }
            Err(_) => Self::is_dir_stale(lock_dir, now),
        }
    }

    fn is_dir_stale(lock_dir: &Path, now_ms: i64) -> bool {
        let mtime_ms = fs::metadata(lock_dir)
            .ok()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as i64)
            .unwrap_or(now_ms);
        if now_ms.saturating_sub(mtime_ms) > STALE_LOCK_AGE_MS {
            let _ = fs::remove_dir_all(lock_dir);
            return true;
        }
        false
    }
}

impl Drop for LockGuard {
    fn drop(&mut self) {
        if let Ok(bytes) = fs::read(&self.owner_file)
            && let Ok(owner) = serde_json::from_slice::<LockOwner>(&bytes)
            && owner.token == self.token
        {
            let _ = fs::remove_dir_all(&self.lock_dir);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atomic_write_and_bounded_read_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("sample.json");
        atomic_write_bytes(&target, b"{\"ok\":true}").unwrap();
        let (bytes, fp) = read_bounded_file(&target, 1024).unwrap();
        assert_eq!(bytes, b"{\"ok\":true}");
        assert_eq!(fp.size, 11);
    }

    #[test]
    fn stale_zombie_lock_heals_automatically() {
        let dir = tempfile::tempdir().unwrap();
        let lock_dir = dir.path().join("settings.lock");
        fs::create_dir(&lock_dir).unwrap();
        let stale_owner = LockOwner {
            pid: 999_999,
            created_at_ms: now_epoch_ms() - 60_000,
            token: "dead-token".to_string(),
        };
        fs::write(
            lock_dir.join("owner.json"),
            serde_json::to_vec(&stale_owner).unwrap(),
        )
        .unwrap();

        let guard = LockGuard::acquire(&lock_dir, Duration::from_millis(500)).unwrap();
        drop(guard);
        assert!(!lock_dir.exists());
    }
}
