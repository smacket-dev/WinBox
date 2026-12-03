use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static COUNTER: AtomicU64 = AtomicU64::new(0);

pub struct TempDir {
    path: PathBuf,
}

impl TempDir {
    pub fn new(tag: &str) -> Self {
        let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos() as u64);
        let path = std::env::temp_dir().join(format!(
            "winbox-e2e-{tag}-{}-{seq}-{stamp}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).expect("create isolated e2e temp dir");
        Self { path }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn join(&self, rel: &str) -> PathBuf {
        self.path.join(rel)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

pub fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

/// Builds a `winbox.exe` `Command` completely isolated from the host
/// repository's `winbox.toml` and any developer `WINBOX_*` environment vars.
pub fn isolated_cmd(cwd: &Path, home: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_winbox"));
    cmd.current_dir(cwd);
    for (k, _) in std::env::vars_os() {
        if k.to_string_lossy().starts_with("WINBOX_") {
            cmd.env_remove(k);
        }
    }
    cmd.env("WINBOX_HOME", home);
    cmd.env("LOCALAPPDATA", home);
    cmd.env("WINBOX_CACHE_DIR", home.join("cache"));
    cmd.env("WINBOX_DATA_DIR", home.join("data"));
    cmd
}
