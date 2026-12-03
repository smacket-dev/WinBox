//! Tier 4: End-to-End Real-World Application Workloads (6 Scenarios) for WinBox.

#![cfg(windows)]

#[path = "e2e_common/cli.rs"]
mod cli;
#[path = "e2e_common/dxbc.rs"]
mod dxbc;
#[path = "e2e_common/probe.rs"]
mod probe;

use std::ffi::c_void;

use winbox_core::ensure_outside_repo;
use winbox_core::menu_settings::{self, presets};
use winbox_hle::modules::fidelityfx::{Interpose, LOADER_DLL};
use winbox_hle::modules::xmem::{
    BasicInformation, XMemAllocatePhysicalPages, XMemFreePhysicalPages, XMemMapPhysicalPages,
    XMemVirtualAlloc, XMemVirtualQuery,
};
use winbox_hle::streamline::plan::{Camera, FFX_DEPTH_INVERTED, FFX_HIGH_DYNAMIC_RANGE, Mode};
use winbox_hle::HleResolver;
use winbox_loader::{
    ImportResolver, Provenance, Resolution, UnimplementedPolicy, WithTitleDlls,
    disable_thread_calls, load, load_title_dlls, prepare, unimplemented_call_count,
};
use winbox_pe::ImportSymbol;

const MEM_RESERVE: u32 = 0x2000;
const MEM_RELEASE: u32 = 0x8000;
const PAGES_64K: u32 = 0x2040_0000;
const PAGE_NOACCESS: u32 = 0x01;
const GRAPHICS_FLAGS: u64 = 3;
const ADDRESS_32BIT_FLAG: u64 = 4;
const CURRENT_PROCESS_PSEUDO: *mut c_void = usize::MAX as *mut c_void;

fn sym(name: &str) -> ImportSymbol {
    ImportSymbol::Name {
        hint: 0,
        name: name.to_owned(),
    }
}

extern "system" fn probe_fake_xgame_init() -> i32 {
    0x1234
}
extern "system" fn probe_fake_tick() -> u32 {
    777
}
extern "system" fn probe_fake_delayed() -> u32 {
    4242
}

struct ProbeResolver {
    hle: HleResolver,
}

impl ImportResolver for ProbeResolver {
    fn resolve(&self, dll: &str, symbol: &ImportSymbol) -> Resolution {
        let low = dll.to_ascii_lowercase();
        if let ImportSymbol::Name { name, .. } = symbol {
            let override_addr = match (low.as_str(), name.as_str()) {
                ("xgameruntime.dll", "XGameRuntimeInitialize") => {
                    Some(probe_fake_xgame_init as *const () as usize)
                }
                ("kernel32.dll", "GetTickCount") => Some(probe_fake_tick as *const () as usize),
                ("winbox-probe-delayed.dll", "WinBoxProbeDelayed") => {
                    Some(probe_fake_delayed as *const () as usize)
                }
                _ => None,
            };
            if let Some(address) = override_addr {
                return Resolution::Found {
                    address,
                    provenance: Provenance::Hle,
                };
            }
        }
        self.hle.resolve(dll, symbol)
    }
}

// ============================================================================
// Scenario 1: Full hle-probe Title Lifecycle Pipeline (F2, F3, F9)
// ============================================================================
#[test]
fn t4_s1_full_hle_probe_title_lifecycle_pipeline() {
    let probe_dll = probe::build_hle_probe();
    let tmp = cli::TempDir::new("t4-s1");
    let home = tmp.join("home");
    let title_dir = tmp.join("title");
    let cache_dir = tmp.join("loader_cache");
    std::fs::create_dir_all(&title_dir).unwrap();
    std::fs::create_dir_all(&cache_dir).unwrap();

    let title_probe = title_dir.join("hle_probe.dll");
    std::fs::copy(&probe_dll, &title_probe).unwrap();
    std::fs::copy(
        r"C:\Windows\System32\version.dll",
        title_dir.join("winbox-probe-title.dll"),
    )
    .unwrap();

    // Step 1: CLI inspect, census, and bind-only run
    let insp = cli::isolated_cmd(tmp.path(), &home)
        .args(["inspect", "--imports", "--exports"])
        .arg(&title_probe)
        .output()
        .unwrap();
    assert!(insp.status.success(), "{insp:?}");

    let cen = cli::isolated_cmd(tmp.path(), &home)
        .args(["census", "--missing"])
        .arg(&title_dir)
        .output()
        .unwrap();
    assert!(cen.status.success(), "{cen:?}");
    let cen_out = String::from_utf8_lossy(&cen.stdout);
    assert!(cen_out.contains("WinBoxProbeNotImplemented"), "{cen_out}");

    let run_out = cli::isolated_cmd(tmp.path(), &home)
        .arg("run")
        .arg(&title_probe)
        .output()
        .unwrap();
    assert!(run_out.status.success(), "{run_out:?}");
    let run_txt = String::from_utf8_lossy(&run_out.stdout);
    assert!(run_txt.contains("bound          hle_probe.dll:"), "{run_txt}");
    assert!(run_txt.contains("not executing"), "{run_txt}");

    // Step 2: Full in-process prepare -> load -> title DLLs -> bind -> attach -> probe -> detach -> unload
    let original = std::fs::read(&title_probe).unwrap();
    let prepared = prepare(&original).unwrap();
    let image = load(&prepared, &cache_dir).unwrap();
    let dlls = load_title_dlls(image.info(), &title_dir, &cache_dir, &|_| true).unwrap();
    assert_eq!(dlls.len(), 1);

    let mut hle = HleResolver::default();
    // The probe's title DLL copy (`System32\version.dll`) imports msvcrt.dll.
    hle.host.allow.push("msvcrt.dll".to_owned());
    let probe_res = ProbeResolver { hle };
    let with_title = WithTitleDlls {
        inner: &probe_res,
        dlls: &dlls,
    };
    for (_, dll) in &dlls {
        dll.bind_imports(&with_title, UnimplementedPolicy::ReturnZero)
            .unwrap();
        unsafe { dll.attach() }.unwrap();
    }
    let report = image
        .bind_imports(&with_title, UnimplementedPolicy::ReturnZero)
        .unwrap();
    assert_eq!(report.title, 1);
    assert!(
        report.hle >= 3 && report.host > 0,
        "hle={} host={}",
        report.hle,
        report.host
    );
    assert_eq!(report.missing.len(), 1);

    let export = |name: &str| image.export(name).unwrap_or_else(|| panic!("missing {name}"));
    unsafe {
        let init: extern "system" fn() -> i32 = std::mem::transmute(export("probe_xgameruntime_init"));
        assert_eq!(init(), 0x1234);
        let tick: extern "system" fn() -> u32 = std::mem::transmute(export("probe_tick"));
        assert_eq!(tick(), 777);
        let pid: extern "system" fn() -> u32 = std::mem::transmute(export("probe_pid"));
        assert_eq!(pid(), std::process::id());
        let title: extern "system" fn() -> u32 = std::mem::transmute(export("probe_title"));
        assert_ne!(title(), 0);
        let delayed: extern "system" fn() -> u32 = std::mem::transmute(export("probe_delayed"));
        assert_eq!(delayed(), 4242);

        let before_missing = unimplemented_call_count();
        let missing: extern "system" fn() -> u64 = std::mem::transmute(export("probe_missing"));
        assert_eq!(missing(), 0);
        assert_eq!(unimplemented_call_count(), before_missing + 1);

        image.attach().unwrap();
        let thread_starts: extern "system" fn() -> u64 =
            std::mem::transmute(export("probe_thread_starts"));
        let before_threads = thread_starts();
        let worker = std::thread::Builder::new()
            .name("e2e-probe-worker".into())
            .spawn(|| std::thread::current().name().map(str::to_owned))
            .unwrap();
        assert_eq!(worker.join().unwrap().as_deref(), Some("e2e-probe-worker"));
        let after_threads = thread_starts();
        assert!(after_threads >> 32 > before_threads >> 32);
        assert!(after_threads as u32 > before_threads as u32);
        assert_eq!(disable_thread_calls(image.base()), Some(false));

        let detaches: extern "system" fn() -> u32 = std::mem::transmute(export("probe_detaches"));
        assert_eq!(detaches(), 0);
        image.detach();
        assert_eq!(detaches(), 1);
        image.unload();
    }
}

// ============================================================================
// Scenario 2: Config + Preset + Play + Upscaler Workflow (F1, F4, F8)
// ============================================================================
#[test]
fn t4_s2_end_to_end_cli_config_preset_upscaler_workflow() {
    let tmp = cli::TempDir::new("t4-s2");
    let home = tmp.join("home");
    let game = tmp.join("game");
    let cache = tmp.join("cache");
    let data = tmp.join("data");
    std::fs::create_dir_all(&game).unwrap();
    std::fs::create_dir_all(&home).unwrap();

    let toml_path = tmp.join("winbox.toml");
    std::fs::write(
        &toml_path,
        format!("[paths]\ngame_dir = {:?}\ncache_dir = {:?}\ndata_dir = {:?}\n", game, cache, data),
    )
    .unwrap();
    menu_settings::update(
        &home.join("winbox-settings.txt"),
        &[(presets::KEY, "series-x-balanced"), ("WINBOX_MENU_FPS", "30")],
    )
    .unwrap();

    let cfg_out = cli::isolated_cmd(tmp.path(), &home)
        .env_remove("WINBOX_CACHE_DIR")
        .env_remove("WINBOX_DATA_DIR")
        .arg("config")
        .output()
        .unwrap();
    assert!(cfg_out.status.success(), "{cfg_out:?}");
    let cfg_txt = String::from_utf8_lossy(&cfg_out.stdout);
    assert!(!cfg_txt.contains("POLICY VIOLATION"), "{cfg_txt}");
    assert!(cfg_txt.contains(&game.display().to_string()), "{cfg_txt}");

    let play_out = cli::isolated_cmd(tmp.path(), &home)
        .args(["play", "--show-settings", "--res", "4k", "--dlss", "quality", "--fps", "30"])
        .output()
        .unwrap();
    assert!(play_out.status.success(), "{play_out:?}");
    let play_txt = String::from_utf8_lossy(&play_out.stdout);
    assert!(play_txt.contains("Launch profile  Series X,"), "{play_txt}");
    assert!(play_txt.contains("Graphics preset SERIES X BALANCED"), "{play_txt}");
    assert!(play_txt.contains("F1 settings"), "{play_txt}");

    let no_fg_out = cli::isolated_cmd(tmp.path(), &home)
        .args(["play", "--show-settings", "--no-framegen"])
        .output()
        .unwrap();
    assert!(no_fg_out.status.success(), "{no_fg_out:?}");
    let no_fg_txt = String::from_utf8_lossy(&no_fg_out.stdout);
    assert!(no_fg_txt.contains("frame generation off"), "{no_fg_txt}");

    let up_out = cli::isolated_cmd(tmp.path(), &home)
        .args(["upscaler-check", "--output", "3840x2160"])
        .output()
        .unwrap();
    assert!(up_out.status.success(), "{up_out:?}");

    let sm_out = cli::isolated_cmd(tmp.path(), &home)
        .arg("shader-model")
        .output()
        .unwrap();
    assert!(sm_out.status.success(), "{sm_out:?}");
}

// ============================================================================
// Scenario 3: Shader Container Scan + Translate + Cache Workflow (F1, F5, F8)
// ============================================================================
#[test]
fn t4_s3_shader_container_scan_translate_cache_workflow() {
    let tmp = cli::TempDir::new("t4-s3");
    let home = tmp.join("home");
    let scan = tmp.join("shaders_in");
    std::fs::create_dir_all(&scan).unwrap();

    let dxil_part = dxbc::build_dxil_part(5, (6, 5), b"XDAT\x01\x00\x00\x00", b"xbop\x02\x00\x00\x00");
    let dxbc_bytes = dxbc::build_dxbc(&[(*b"DXIL", &dxil_part)]);
    std::fs::write(scan.join("raw_compute.dxbc"), &dxbc_bytes).unwrap();

    // Also pack the DXBC inside an SGD5 archive with an uncompressed deflate block
    let mut deflate = vec![0x01u8];
    deflate.extend_from_slice(&(dxbc_bytes.len() as u16).to_le_bytes());
    deflate.extend_from_slice(&(!(dxbc_bytes.len() as u16)).to_le_bytes());
    deflate.extend_from_slice(&dxbc_bytes);
    let name = b"CS_E2E_Packed";
    let n = (deflate.len() + 12) as u32;
    let mut sgd5_file = b"SGD5".to_vec();
    sgd5_file.push((name.len() + 1) as u8);
    sgd5_file.extend_from_slice(name);
    sgd5_file.push(0);
    sgd5_file.push(0x3C);
    for v in [n, 0x000D_DCE7, n, dxbc_bytes.len() as u32] {
        sgd5_file.extend_from_slice(&v.to_le_bytes());
    }
    sgd5_file.extend_from_slice(&deflate);
    std::fs::write(scan.join("packed.sgd5"), &sgd5_file).unwrap();

    let info_out = cli::isolated_cmd(tmp.path(), &home)
        .args(["shader-info", "--verbose", "--disasm"])
        .arg(&scan)
        .output()
        .unwrap();
    assert!(info_out.status.success(), "{info_out:?}");
    let info_txt = String::from_utf8_lossy(&info_out.stdout);
    assert!(info_txt.contains("containers found") && info_txt.contains("2"), "{info_txt}");

    let trans_out = cli::isolated_cmd(tmp.path(), &home)
        .env("WINBOX_WARP", "1")
        .args(["translate", "--list", "--pipelines"])
        .arg(&scan)
        .output()
        .unwrap();
    assert!(trans_out.status.success(), "{trans_out:?}");

    let warm_out = cli::isolated_cmd(tmp.path(), &home)
        .args(["translate", "--warm", "all", "--jobs", "1"])
        .arg(&scan)
        .output()
        .unwrap();
    assert!(warm_out.status.success(), "{warm_out:?}");

    let cache_shaders = home.join("cache").join("shaders");
    assert!(cache_shaders.is_dir());
    ensure_outside_repo(&cache_shaders).unwrap();
}

// ============================================================================
// Scenario 4: Memory + D3D12X + FidelityFX Integration Workflow (F2, F3, F4, F9)
// ============================================================================
#[test]
fn t4_s4_memory_and_d3d12x_subsystem_integration_workflow() {
    winbox_hle::reserve_upload_space();

    // 1. Allocate physical pages and map into 32-bit (<4 GiB) placeholder
    let mut pages = [0usize; 2];
    let mut count = 2usize;
    assert_eq!(XMemAllocatePhysicalPages(0, &mut count, pages.as_mut_ptr()), 1);
    let base = XMemVirtualAlloc(
        std::ptr::null_mut(),
        2 * 64 * 1024,
        MEM_RESERVE | PAGES_64K,
        GRAPHICS_FLAGS | ADDRESS_32BIT_FLAG,
        PAGE_NOACCESS,
    );
    assert!(!base.is_null() && (base as usize) < (1usize << 32));
    assert_eq!(XMemMapPhysicalPages(base, 2, pages.as_ptr()), base);
    unsafe { base.cast::<u32>().write(0xDEADBEEF) };

    let mut info: BasicInformation = unsafe { std::mem::zeroed() };
    assert_eq!(XMemVirtualQuery(CURRENT_PROCESS_PSEUDO, base, &mut info), 1);
    let raw = unsafe {
        std::slice::from_raw_parts(
            (&raw const info).cast::<u8>(),
            std::mem::size_of::<BasicInformation>(),
        )
    };
    assert_eq!(
        u64::from_le_bytes(raw[0x30..0x38].try_into().unwrap()) & GRAPHICS_FLAGS,
        GRAPHICS_FLAGS
    );

    // 2. D3D12X versioned root signature serialization + deserialization
    let resolver = HleResolver::default();
    let Resolution::Found { address: ser_addr, .. } =
        resolver.resolve("d3d12_xs.dll", &sym("D3D12SerializeVersionedRootSignature"))
    else {
        panic!("missing D3D12SerializeVersionedRootSignature");
    };
    #[repr(C)]
    struct RootSigDesc {
        parameter_count: u32,
        parameters: *const c_void,
        sampler_count: u32,
        samplers: *const c_void,
        flags: u32,
    }
    #[repr(C)]
    struct VersionedDesc {
        version: u32,
        desc: RootSigDesc,
    }
    let ser: unsafe extern "system" fn(*const VersionedDesc, *mut *mut c_void, *mut *mut c_void) -> i32 =
        unsafe { std::mem::transmute(ser_addr) };
    let desc = VersionedDesc {
        version: 2,
        desc: RootSigDesc {
            parameter_count: 0,
            parameters: std::ptr::null(),
            sampler_count: 0,
            samplers: std::ptr::null(),
            flags: 0,
        },
    };
    let mut blob = std::ptr::null_mut();
    let mut err = std::ptr::null_mut();
    assert_eq!(unsafe { ser(&desc, &mut blob, &mut err) }, 0);
    unsafe {
        let vtbl = *(blob as *const *const *const c_void);
        let release: unsafe extern "system" fn(*mut c_void) -> u32 =
            std::mem::transmute(*vtbl.add(2));
        release(blob);
    }

    // 3. FidelityFX interposer + 1440p -> 4K camera planning
    let interpose = Interpose { inner: &resolver };
    assert_eq!(interpose.resolve(LOADER_DLL, &sym("ffxDispatch")), Resolution::Missing);
    let cam = Camera {
        jitter: [0.0, 0.0],
        motion_scale: [2560.0, 1440.0],
        render: Mode::Quality.render_size([3840, 2160]),
        output: [3840, 2160],
        near: 0.1,
        far: 10000.0,
        fov_y: 1.0,
        reset: true,
        flags: FFX_HIGH_DYNAMIC_RANGE | FFX_DEPTH_INVERTED,
    };
    let c = cam.constants([1.0, 1.0], [1.0, 1.0]);
    assert_eq!(c.mvec_scale, [1.0, 1.0]);

    // Cleanup memory
    assert_eq!(XMemMapPhysicalPages(base, 2, std::ptr::null()), base);
    let Resolution::Found { address: free_addr, .. } = resolver.resolve("xmem.dll", &sym("VirtualFree"))
    else {
        panic!("missing VirtualFree");
    };
    let free_fn: unsafe extern "system" fn(*mut c_void, usize, u32) -> i32 =
        unsafe { std::mem::transmute(free_addr) };
    assert_ne!(unsafe { free_fn(base, 0, MEM_RELEASE) }, 0);
    assert_eq!(XMemFreePhysicalPages(2, pages.as_ptr()), 1);
}

// ============================================================================
// Scenario 5: M5 Release Artifact Integrity & Docs Audit (F1, F7, F8)
// ============================================================================
#[test]
fn t4_s5_m5_release_artifact_integrity_and_docs_audit() {
    let root = cli::workspace_root();
    for legacy in [
        "Play-Laptop.cmd",
        "Play-WinBox.cmd",
        "PLAY_FRAMEGEN.cmd",
        "Get-AMD-FSR.cmd",
        "Get-NVIDIA-DLSS.cmd",
        "docs/README-foxhound.md",
        "docs/README-fxceless.md",
    ] {
        assert!(!root.join(legacy).exists(), "legacy artifact {legacy} still present");
    }
    let readme = std::fs::read_to_string(root.join("README.md")).unwrap();
    assert!(!readme.contains("Play-Laptop.cmd"));
    assert!(!readme.contains("Preview 5 run"));

    let release_exe = root.join("target/release/winbox.exe");
    assert!(release_exe.is_file(), "missing {}", release_exe.display());
    let ver = std::process::Command::new(&release_exe).arg("--version").output().unwrap();
    assert!(ver.status.success());

    let dist = cli::TempDir::new("t4-s5-dist");
    let pkg = std::process::Command::new("powershell")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(root.join("scripts/package-release.ps1"))
        .args(["-Version", "v0.0.0-audit", "-OutputDirectory"])
        .arg(dist.path())
        .output()
        .unwrap();
    assert!(pkg.status.success(), "{}", String::from_utf8_lossy(&pkg.stderr));
    let zip_path = dist.join("WinBox-v0.0.0-audit-windows-x64.zip");
    let sha_path = dist.join("SHA256SUMS.txt");
    assert!(zip_path.is_file() && sha_path.is_file());
    let sha_txt = std::fs::read_to_string(&sha_path).unwrap();
    assert!(sha_txt.contains("WinBox-v0.0.0-audit-windows-x64.zip"));
}

// ============================================================================
// Scenario 6: M2+M4 Series X 1440p->4K @ 30 FPS + HW RT Profile Pipeline (F1, F4, F6)
// ============================================================================
#[test]
fn t4_s6_m2_m4_series_x_1440p_4k_30fps_hw_rt_profile_pipeline() {
    let quality = presets::settings("series-x-quality").expect("series-x-quality");
    fn find_val<'a>(list: &'a [(&str, &str)], k: &str) -> Option<&'a str> {
        list.iter().find(|(n, _)| *n == k).map(|(_, v)| *v)
    }
    assert_eq!(find_val(&quality, "WINBOX_MENU_RES"), Some("4k"));
    assert_eq!(find_val(&quality, "WINBOX_MENU_DLSS"), Some("quality"));
    assert_eq!(find_val(&quality, "WINBOX_MENU_FPS"), Some("30"));
    assert_eq!(find_val(&quality, "WINBOX_MENU_FRAMEGEN"), Some("0"));

    let rt = presets::settings("series-x-rt").expect("series-x-rt");
    assert_eq!(find_val(&rt, "WINBOX_HW_RT"), Some("1"));

    assert_eq!(Mode::Quality.render_size([3840, 2160]), [2560, 1440]);

    let tmp = cli::TempDir::new("t4-s6");
    let home = tmp.join("home");
    let play = cli::isolated_cmd(tmp.path(), &home)
        .args([
            "play",
            "--show-settings",
            "--res",
            "4k",
            "--dlss",
            "quality",
            "--fps",
            "30",
            "--no-framegen",
            "--set",
            "WINBOX_HW_RT=1",
            "--set",
            "WINBOX_NATIVE_WIDE=1",
        ])
        .output()
        .unwrap();
    assert!(play.status.success(), "{play:?}");
    let txt = String::from_utf8_lossy(&play.stdout);
    assert!(txt.to_ascii_lowercase().contains("hardware"), "{txt}");

    let up = cli::isolated_cmd(tmp.path(), &home)
        .args(["upscaler-check", "--output", "3840x2160"])
        .output()
        .unwrap();
    assert!(up.status.success(), "{up:?}");
}
