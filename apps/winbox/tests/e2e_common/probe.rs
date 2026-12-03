use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

static BUILD_LOCK: Mutex<()> = Mutex::new(());

/// Builds the standalone `tests/fixtures/hle-probe` fixture into
/// `CARGO_TARGET_TMPDIR/hle-probe` and returns the path to `hle_probe.dll`.
pub fn build_hle_probe() -> PathBuf {
    let _guard = BUILD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    let manifest = root.join("tests/fixtures/hle-probe/Cargo.toml");
    let target = Path::new(env!("CARGO_TARGET_TMPDIR")).join("hle-probe");
    let status = Command::new(env!("CARGO"))
        .args(["build", "--quiet", "--manifest-path"])
        .arg(&manifest)
        .arg("--target-dir")
        .arg(&target)
        .status()
        .expect("running cargo to build hle-probe");
    assert!(status.success(), "building hle-probe failed");
    target.join("debug").join("hle_probe.dll")
}
