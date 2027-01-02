//! Where commands actually run.
//!
//! Standard mode is the phone's own toybox shell inside the workspace: instant,
//! a few megabytes of RSS, no setup. Isolated Linux mode runs the same commands
//! inside an Alpine root filesystem under proot, which is where `apk`, Python
//! and Node live; it costs one download and a little more memory.
//!
//! The rootfs is fetched on demand by the engine itself, so the APK stays small
//! and the user decides when to spend the bytes.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use anyhow::{Context, Result};
use serde_json::json;

/// Alpine's minirootfs for the architecture this binary was built for,
/// ~3.5 MB compressed. The archive must match the host, because proot runs the
/// rootfs natively rather than emulating it.
pub const DEFAULT_ROOTFS_URL: &str = if cfg!(target_arch = "aarch64") {
    "https://dl-cdn.alpinelinux.org/alpine/v3.20/releases/aarch64/alpine-minirootfs-3.20.3-aarch64.tar.gz"
} else {
    "https://dl-cdn.alpinelinux.org/alpine/v3.20/releases/x86_64/alpine-minirootfs-3.20.3-x86_64.tar.gz"
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Standard,
    Isolated,
}

impl Mode {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "standard" | "toybox" | "host" => Some(Self::Standard),
            "isolated" | "proot" | "linux" | "alpine" => Some(Self::Isolated),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Isolated => "isolated",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Progress {
    pub phase: &'static str,
    pub percent: u8,
    pub message: String,
}

#[derive(Clone, Debug)]
pub struct Status {
    pub mode: Mode,
    pub installed: bool,
    pub rootfs_bytes: u64,
    pub proot: Option<String>,
    pub busy: bool,
    pub progress: Option<Progress>,
    pub rootfs: String,
}

pub struct Runtime {
    dir: PathBuf,
    /// Path the engine was told to use (`AXO_PROOT`), if any.
    hint: Option<PathBuf>,
    rootfs_url: String,
    mode: Mutex<Mode>,
    progress: Mutex<Option<Progress>>,
    busy: AtomicBool,
    /// Whether the proot on this device understands `--link2symlink`, which
    /// Termux ships but the Debian package does not.
    link2symlink: OnceLock<bool>,
}

impl Runtime {
    pub fn new(home: &Path, mode: Mode, hint: Option<PathBuf>, rootfs_url: String) -> Arc<Self> {
        let runtime = Arc::new(Self {
            dir: home.join("runtime"),
            hint,
            rootfs_url,
            mode: Mutex::new(mode),
            progress: Mutex::new(None),
            busy: AtomicBool::new(false),
            link2symlink: OnceLock::new(),
        });
        // A saved choice outlives a restart, like the provider setting.
        if let Ok(raw) = std::fs::read_to_string(runtime.dir.join("mode")) {
            if let Some(saved) = Mode::parse(&raw) {
                if let Ok(mut slot) = runtime.mode.lock() {
                    *slot = saved;
                }
            }
        }
        runtime
    }

    pub fn mode(&self) -> Mode {
        self.mode.lock().map(|slot| *slot).unwrap_or(Mode::Standard)
    }

    pub fn set_mode(&self, mode: Mode) -> Result<()> {
        if let Ok(mut slot) = self.mode.lock() {
            *slot = mode;
        }
        std::fs::create_dir_all(&self.dir).ok();
        std::fs::write(self.dir.join("mode"), mode.as_str()).context("save runtime mode")?;
        Ok(())
    }

    pub fn rootfs(&self) -> PathBuf {
        self.dir.join("rootfs")
    }

    pub fn installed(&self) -> bool {
        self.rootfs().join("etc").join("alpine-release").is_file()
    }

    fn rootfs_bytes(&self) -> u64 {
        walk_size(&self.rootfs())
    }

    /// Where proot lives: an explicit path, the APK's bundled copy, or PATH.
    pub fn proot(&self) -> Option<PathBuf> {
        let local = self.dir.join("proot");
        if local.is_file() {
            return Some(local);
        }
        if let Some(hint) = &self.hint {
            if hint.is_file() {
                // Copy out of the read-only native library directory so the
                // executable bit is ours to set.
                if std::fs::create_dir_all(&self.dir).is_ok() && std::fs::copy(hint, &local).is_ok() {
                    make_executable(&local);
                    return Some(local);
                }
                return Some(hint.clone());
            }
        }
        // A sibling of the running binary (libproot.so next to libaxo.so).
        if let Ok(exe) = std::env::current_exe() {
            for name in ["libproot.so", "proot"] {
                if let Some(dir) = exe.parent() {
                    let candidate = dir.join(name);
                    if candidate.is_file() {
                        if std::fs::copy(&candidate, &local).is_ok() {
                            make_executable(&local);
                            return Some(local);
                        }
                        return Some(candidate);
                    }
                }
            }
        }
        which("proot")
    }

    pub fn status(&self) -> Status {
        let progress = self.progress.lock().ok().and_then(|slot| slot.clone());
        Status {
            mode: self.mode(),
            installed: self.installed(),
            rootfs_bytes: if self.installed() { self.rootfs_bytes() } else { 0 },
            proot: self.proot().map(|path| path.display().to_string()),
            busy: self.busy.load(Ordering::Relaxed),
            progress,
            rootfs: self.rootfs().display().to_string(),
        }
    }

    pub fn status_json(&self) -> serde_json::Value {
        let status = self.status();
        json!({
            "mode": status.mode.as_str(),
            "installed": status.installed,
            "rootfs_bytes": status.rootfs_bytes,
            "proot": status.proot,
            "busy": status.busy,
            "progress": status.progress.map(|p| json!({
                "phase": p.phase,
                "percent": p.percent,
                "message": p.message,
            })),
            "rootfs": status.rootfs,
            "url": self.rootfs_url,
        })
    }

    fn set_progress(&self, phase: &'static str, percent: u8, message: impl Into<String>) {
        if let Ok(mut slot) = self.progress.lock() {
            *slot = Some(Progress { phase, percent, message: message.into() });
        }
    }

    fn clear_progress(&self) {
        if let Ok(mut slot) = self.progress.lock() {
            *slot = None;
        }
    }

    /// Download and unpack Alpine. Async: the caller spawns it and polls
    /// `status()` for the percentage.
    pub async fn install(self: &Arc<Self>) -> Result<()> {
        if self.busy.swap(true, Ordering::SeqCst) {
            anyhow::bail!("instalasi sedang berjalan");
        }
        let result = self.install_inner().await;
        self.busy.store(false, Ordering::SeqCst);
        if result.is_err() {
            self.clear_progress();
        }
        result
    }

    async fn install_inner(&self) -> Result<()> {
        if self.installed() {
            self.clear_progress();
            return Ok(());
        }
        std::fs::create_dir_all(&self.dir).context("create runtime directory")?;
        let archive = self.dir.join("rootfs.tar.gz");

        self.set_progress("download", 0, "menghubungi server Alpine");
        download(&self.rootfs_url, &archive, |percent| {
            self.set_progress("download", percent, format!("mengunduh rootfs {percent}%"));
        })
        .await
        .context("download rootfs")?;

        self.set_progress("extract", 92, "mengekstrak rootfs");
        let target = self.rootfs();
        let staging = self.dir.join("rootfs.new");
        if staging.exists() {
            std::fs::remove_dir_all(&staging).ok();
        }
        std::fs::create_dir_all(&staging).context("create rootfs")?;
        extract_tar_gz(&archive, &staging).context("extract rootfs")?;
        if target.exists() {
            std::fs::remove_dir_all(&target).ok();
        }
        std::fs::rename(&staging, &target).context("activate rootfs")?;
        std::fs::remove_file(&archive).ok();

        if !self.installed() {
            anyhow::bail!("rootfs extracted without /etc/alpine-release");
        }
        std::fs::create_dir_all(target.join("tmp")).ok();
        self.set_progress("ready", 100, "lingkungan siap");
        self.clear_progress();
        Ok(())
    }

    pub fn reset(&self) -> Result<()> {
        let target = self.rootfs();
        if target.exists() {
            std::fs::remove_dir_all(&target).context("remove rootfs")?;
        }
        std::fs::remove_file(self.dir.join("rootfs.tar.gz")).ok();
        Ok(())
    }

    /// Termux's proot adds `--link2symlink`; the Debian build rejects it.
    fn supports_link2symlink(&self, proot: &Path) -> bool {
        *self.link2symlink.get_or_init(|| {
            std::process::Command::new(proot)
                .arg("--help")
                .output()
                .map(|out| {
                    let text = format!(
                        "{}{}",
                        String::from_utf8_lossy(&out.stdout),
                        String::from_utf8_lossy(&out.stderr)
                    );
                    text.contains("--link2symlink")
                })
                .unwrap_or(false)
        })
    }

    /// Wrap a shell command so it runs inside the rootfs.
    pub fn proot_command(&self, command: &str, workdir: &Path) -> Result<Vec<String>> {
        let proot = self
            .proot()
            .ok_or_else(|| anyhow::anyhow!("proot belum tersedia di perangkat ini"))?;
        if !self.installed() {
            anyhow::bail!("lingkungan Isolated Linux belum dipasang");
        }
        let rootfs = self.rootfs();
        let workspace = workdir.display().to_string();
        let mut args = vec![proot.display().to_string(), "-0".into()];
        if self.supports_link2symlink(&proot) {
            args.push("--link2symlink".into());
        }
        args.extend([
            "-r".into(),
            rootfs.display().to_string(),
            "-b".into(),
            "/dev".into(),
            "-b".into(),
            "/proc".into(),
            "-b".into(),
            "/sys".into(),
            "-b".into(),
            format!("{workspace}:/workspace"),
            "-w".into(),
            "/workspace".into(),
            "/bin/sh".into(),
            "-lc".into(),
            command.to_string(),
        ]);
        Ok(args)
    }
}

fn make_executable(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(metadata) = std::fs::metadata(path) {
            let mut permissions = metadata.permissions();
            permissions.set_mode(0o755);
            let _ = std::fs::set_permissions(path, permissions);
        }
    }
    #[cfg(not(unix))]
    let _ = path;
}

fn which(name: &str) -> Option<PathBuf> {
    let paths = std::env::var_os("PATH")?;
    std::env::split_paths(&paths).map(|dir| dir.join(name)).find(|candidate| candidate.is_file())
}

fn walk_size(root: &Path) -> u64 {
    let mut total = 0;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let Ok(metadata) = entry.metadata() else { continue };
            if metadata.is_dir() {
                stack.push(entry.path());
            } else {
                total += metadata.len();
            }
        }
    }
    total
}

/// Stream to disk so a 3.5 MB archive never sits in memory twice.
async fn download(url: &str, target: &Path, mut report: impl FnMut(u8)) -> Result<()> {
    let client = reqwest::Client::builder().timeout(Duration::from_secs(300)).build()?;
    let mut response = client.get(url).header("user-agent", "axo-agent").send().await?;
    if !response.status().is_success() {
        anyhow::bail!("HTTP {} from {url}", response.status().as_u16());
    }
    let total = response.content_length().unwrap_or(0);
    let mut file = std::fs::File::create(target).context("create archive")?;
    let mut written: u64 = 0;
    let mut last = 255u8;
    while let Some(chunk) = response.chunk().await? {
        std::io::Write::write_all(&mut file, &chunk)?;
        written += chunk.len() as u64;
        if total > 0 {
            let percent = ((written * 90) / total).min(90) as u8;
            if percent != last {
                last = percent;
                report(percent);
            }
        }
    }
    Ok(())
}

fn extract_tar_gz(archive: &Path, target: &Path) -> Result<()> {
    let file = std::fs::File::open(archive).context("open archive")?;
    let decoder = flate2::read::GzDecoder::new(std::io::BufReader::new(file));
    let mut tar = tar::Archive::new(decoder);
    tar.set_preserve_permissions(true);
    tar.set_overwrite(true);
    for entry in tar.entries().context("read archive")? {
        let mut entry = entry?;
        // Device nodes and fifos need root; skipping them keeps the rest of the
        // rootfs usable and proot fakes /dev anyway.
        let kind = entry.header().entry_type();
        if matches!(kind, tar::EntryType::Char | tar::EntryType::Block | tar::EntryType::Fifo) {
            continue;
        }
        entry.unpack_in(target).ok();
    }
    Ok(())
}

static GLOBAL: OnceLock<Arc<Runtime>> = OnceLock::new();

/// One runtime per process: the install progress has to be visible to every
/// request, and AXO_HOME does not change while the engine runs.
pub fn global(home: &Path, mode: Mode, hint: Option<PathBuf>, rootfs_url: String) -> Arc<Runtime> {
    GLOBAL.get_or_init(|| Runtime::new(home, mode, hint, rootfs_url)).clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modes_parse_from_the_strings_the_ui_sends() {
        assert_eq!(Mode::parse("standard"), Some(Mode::Standard));
        assert_eq!(Mode::parse(" Isolated "), Some(Mode::Isolated));
        assert_eq!(Mode::parse("alpine"), Some(Mode::Isolated));
        assert_eq!(Mode::parse("bogus"), None);
    }

    #[test]
    fn an_empty_home_reports_not_installed() {
        let dir = std::env::temp_dir().join(format!("axo-runtime-{}", std::process::id()));
        let runtime = Runtime::new(&dir, Mode::Standard, None, DEFAULT_ROOTFS_URL.to_string());
        assert!(!runtime.installed());
        assert_eq!(runtime.status().rootfs_bytes, 0);
        assert_eq!(runtime.mode(), Mode::Standard);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_mode_choice_survives_a_restart() {
        let dir = std::env::temp_dir().join(format!("axo-runtime-mode-{}", std::process::id()));
        let first = Runtime::new(&dir, Mode::Standard, None, DEFAULT_ROOTFS_URL.to_string());
        first.set_mode(Mode::Isolated).unwrap();
        let second = Runtime::new(&dir, Mode::Standard, None, DEFAULT_ROOTFS_URL.to_string());
        assert_eq!(second.mode(), Mode::Isolated);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn isolated_mode_refuses_without_a_rootfs() {
        let dir = std::env::temp_dir().join(format!("axo-runtime-empty-{}", std::process::id()));
        let runtime = Runtime::new(&dir, Mode::Isolated, None, DEFAULT_ROOTFS_URL.to_string());
        let error = runtime.proot_command("ls", &dir).unwrap_err().to_string();
        assert!(error.contains("proot") || error.contains("Isolated"), "{error}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
