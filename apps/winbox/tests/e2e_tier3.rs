//! Tier 3: Cross-Feature Pairwise Combinatorial Tests (F1-F9) for WinBox.

#![cfg(windows)]

#[path = "e2e_common/cli.rs"]
mod cli;
#[path = "e2e_common/dxbc.rs"]
mod dxbc;
#[path = "e2e_common/pe.rs"]
mod pe;
#[path = "e2e_common/probe.rs"]
mod probe;

use std::ffi::c_void;

use winbox_core::menu_settings::{self, presets};
use winbox_hle::modules::fidelityfx::{Interpose, LOADER_DLL};
use winbox_hle::modules::xmem::{
    XMemAllocatePhysicalPages, XMemFreePhysicalPages, XMemMapPhysicalPages, XMemVirtualAlloc,
};
use winbox_hle::streamline::plan::{Camera, FFX_DEPTH_INVERTED, FFX_HIGH_DYNAMIC_RANGE, Mode};
use winbox_hle::{HleResolver, HostPolicy};
use winbox_loader::{ImportResolver, Provenance, Resolution, UnimplementedPolicy, WithTitleDlls, load, prepare};
use winbox_pe::ImportSymbol;
use winbox_shader::bvh::{self, Ray};
use winbox_shader::emit;

const MEM_COMMIT: u32 = 0x1000;
const MEM_RESERVE: u32 = 0x2000;
const MEM_RELEASE: u32 = 0x8000;
const PAGES_64K: u32 = 0x2040_0000;
const PAGE_NOACCESS: u32 = 0x01;
const PAGE_READWRITE: u32 = 0x04;
const GRAPHICS_FLAGS: u64 = 3;
const ADDRESS_32BIT_FLAG: u64 = 4;

fn sym(name: &str) -> ImportSymbol {
    ImportSymbol::Name {
        hint: 0,
        name: name.to_owned(),
    }
}

fn hle_virtual_free(addr: *mut c_void) {
    let resolver = HleResolver::new(HostPolicy::none());
    let Resolution::Found { address, .. } = resolver.resolve("xmem.dll", &sym("VirtualFree")) else {
        panic!("missing VirtualFree");
    };
    let free_fn: unsafe extern "system" fn(*mut c_void, usize, u32) -> i32 =
        unsafe { std::mem::transmute(address) };
    assert_ne!(unsafe { free_fn(addr, 0, MEM_RELEASE) }, 0);
}

// P1: F1 (Config/Settings) + F4 (Presets/30 FPS/Play CLI)
#[test]
fn t3_p1_f1_f4_config_home_and_winbox_settings_drive_play_show_settings() {
    let tmp = cli::TempDir::new("t3-p1");
    let home = tmp.join("home");
    let settings_file = home.join("winbox-settings.txt");
    menu_settings::update(
        &settings_file,
        &[(presets::KEY, "series-x-balanced"), ("WINBOX_MENU_FPS", "30")],
    )
    .unwrap();

    let out = cli::isolated_cmd(tmp.path(), &home)
        .args(["play", "--show-settings", "--no-framegen"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("Launch profile  Series X,"), "{stdout}");
    assert!(stdout.contains("frame generation off"), "{stdout}");
    assert!(stdout.contains("F1 settings"), "{stdout}");
}

// P2: F1 (Policy/Cache) + F5 (Shader Translate/Cache CLI)
#[test]
fn t3_p2_f1_f5_config_cache_dir_and_translate_emit_dump_policy() {
    let tmp = cli::TempDir::new("t3-p2");
    let home = tmp.join("home");
    let shaders_in = tmp.join("shaders_in");
    let dump_out = tmp.join("emit_dump");
    std::fs::create_dir_all(&shaders_in).unwrap();
    let part = dxbc::build_dxil_part(0, (6, 5), b"XDAT\x01\x00\x00\x00", b"xbop\x01\x00\x00\x00");
    std::fs::write(shaders_in.join("s.dxbc"), dxbc::build_dxbc(&[(*b"DXIL", &part)])).unwrap();

    let trans = cli::isolated_cmd(tmp.path(), &home)
        .env("WINBOX_EMIT_DUMP", &dump_out)
        .env("WINBOX_WARP", "1")
        .args(["translate", "--list", "--pipelines"])
        .arg(&shaders_in)
        .output()
        .unwrap();
    assert!(trans.status.success(), "{trans:?}");

    let pre = cli::isolated_cmd(tmp.path(), &home)
        .args(["shaders", "--jobs", "1"])
        .arg(&shaders_in)
        .output()
        .unwrap();
    assert!(pre.status.success(), "{pre:?}");
    assert!(home.join("cache").join("shaders").is_dir());
}

// P3: F2 (xmem 32-bit reservation) + F9 (Loader prepare on hle-probe)
#[test]
fn t3_p3_f2_f9_xmem_virtual_alloc_and_loader_prepare_hle_probe() {
    let ptr = XMemVirtualAlloc(
        std::ptr::null_mut(),
        64 * 1024,
        MEM_RESERVE | MEM_COMMIT,
        GRAPHICS_FLAGS | ADDRESS_32BIT_FLAG,
        PAGE_READWRITE,
    );
    assert!(!ptr.is_null() && (ptr as usize) < (1usize << 32));

    let dll = probe::build_hle_probe();
    let bytes = std::fs::read(&dll).unwrap();
    let prepared = prepare(&bytes).unwrap();
    assert!(prepared.info.imports.iter().any(|m| m.dll.eq_ignore_ascii_case("xgameruntime.dll")));
    hle_virtual_free(ptr);
}

// P4: F3 (FidelityFX Interpose) + F4 (Streamline Plan Camera 1440p -> 4K)
#[test]
fn t3_p4_f3_f4_fidelityfx_interpose_and_streamline_plan_camera() {
    let inner = HleResolver::default();
    let interpose = Interpose { inner: &inner };
    assert_eq!(
        interpose.resolve(LOADER_DLL, &sym("ffxDispatch")),
        Resolution::Missing
    );
    assert!(matches!(
        interpose.resolve("xgameruntime.dll", &sym("XGameRuntimeInitialize")),
        Resolution::Found {
            provenance: Provenance::Hle,
            ..
        }
    ));

    let render = Mode::Quality.render_size([3840, 2160]);
    assert_eq!(render, [2560, 1440]);
    let cam = Camera {
        jitter: [0.25, 0.25],
        motion_scale: [render[0] as f32, render[1] as f32],
        render,
        output: [3840, 2160],
        near: 0.15,
        far: 10000.0,
        fov_y: 1.0,
        reset: false,
        flags: FFX_HIGH_DYNAMIC_RANGE | FFX_DEPTH_INVERTED,
    };
    let constants = cam.constants([1.0, 1.0], [1.0, 1.0]);
    assert_eq!(constants.mvec_scale, [1.0, 1.0]);
}

// P5: F3 (HleResolver + WithTitleDlls) + F9 (PE synthetic image load & bind)
#[test]
fn t3_p5_f3_f9_hle_resolver_with_title_dlls_and_pe_imports() {
    let tmp = cli::TempDir::new("t3-p5");
    let main_bytes = pe::pe64_with_exports_and_imports();
    let side_bytes = pe::minimal_pe64(true);
    let main_prep = prepare(&main_bytes).unwrap();
    let side_prep = prepare(&side_bytes).unwrap();

    let main_img = load(&main_prep, tmp.path()).unwrap();
    let side_img = load(&side_prep, tmp.path()).unwrap();
    let title_dlls = vec![("side.dll".to_owned(), side_img)];
    let resolver = HleResolver::default();
    let with_title = WithTitleDlls {
        inner: &resolver,
        dlls: &title_dlls,
    };
    let report = main_img
        .bind_imports(&with_title, UnimplementedPolicy::ReturnZero)
        .unwrap();
    assert_eq!(report.hle, 1);
    assert_eq!(report.host, 1);
    assert!(report.missing.is_empty());
    assert!(main_img.export("e2e_ping").is_some());
    drop(title_dlls);
    unsafe { main_img.unload() };
}

// P6: F4 (Play CLI profiles) + F6 (Ray Tracing settings interaction)
#[test]
fn t3_p6_f4_f6_play_show_settings_rt_and_dlss_mode_combination() {
    let tmp = cli::TempDir::new("t3-p6");
    let home = tmp.join("home");
    menu_settings::update(
        &home.join("winbox-settings.txt"),
        &[(presets::KEY, "series-s-rt")],
    )
    .unwrap();

    let rt_out = cli::isolated_cmd(tmp.path(), &home)
        .args(["play", "--show-settings"])
        .output()
        .unwrap();
    assert!(rt_out.status.success());
    let rt_txt = String::from_utf8_lossy(&rt_out.stdout);
    assert!(rt_txt.contains("Graphics preset SERIES S RAY TRACING"), "{rt_txt}");

    let stock_out = cli::isolated_cmd(tmp.path(), &home)
        .args(["play", "--show-settings", "--series-x-stock"])
        .output()
        .unwrap();
    assert!(stock_out.status.success());
    let stock_txt = String::from_utf8_lossy(&stock_out.stdout);
    assert!(stock_txt.contains("Ray tracing     off"), "{stock_txt}");
}

// P7: F5 (Shader host wave settings) + F6 (BVH ray intersection)
#[test]
fn t3_p7_f5_f6_bvh_resources_and_shader_wave_host_settings() {
    emit::set_host_max_wave(32);
    let _settings = emit::host_settings();

    let mut words = [0u32; 28];
    words[0] = 0x10;
    words[1] = bvh::NONE;
    words[2] = bvh::NONE;
    words[3] = bvh::NONE;
    for (k, v) in [-1.0f32, -1.0, 2.0, 1.0, 1.0, 4.0].iter().enumerate() {
        words[4 + k] = v.to_bits();
    }
    let ray = Ray::new([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], 10.0);
    let hit = bvh::intersect(&words, 5, &ray, true);
    assert_eq!(hit[0], 0x10);
}

// P8: F7 (Docs/Presets) + F8 (CLI Help/Contract consistency)
#[test]
fn t3_p8_f7_f8_policy_presets_and_cli_help_docs_consistency() {
    let tmp = cli::TempDir::new("t3-p8");
    let home = tmp.join("home");
    let help = cli::isolated_cmd(tmp.path(), &home)
        .arg("--help")
        .output()
        .unwrap();
    assert!(help.status.success());
    let help_txt = String::from_utf8_lossy(&help.stdout);
    assert!(help_txt.contains("play"));
    assert!(help_txt.contains("config"));

    let readme = std::fs::read_to_string(cli::workspace_root().join("README.md")).unwrap();
    assert!(readme.contains("Series X Stock"));
    assert!(readme.contains("Series X Ray Tracing"));
}

// P9: F8 (CLI census/lib-exports) + F9 (hle-probe strict vs default classification)
#[test]
fn t3_p9_f8_f9_cli_census_strict_vs_default_on_hle_probe() {
    let probe_dll = probe::build_hle_probe();
    let tmp = cli::TempDir::new("t3-p9");
    let home = tmp.join("home");

    let default_cen = cli::isolated_cmd(tmp.path(), &home)
        .arg("census")
        .arg(&probe_dll)
        .output()
        .unwrap();
    assert!(default_cen.status.success());
    let def_out = String::from_utf8_lossy(&default_cen.stdout);

    let strict_cen = cli::isolated_cmd(tmp.path(), &home)
        .args(["census", "--strict"])
        .arg(&probe_dll)
        .output()
        .unwrap();
    assert!(strict_cen.status.success());
    let str_out = String::from_utf8_lossy(&strict_cen.stdout);

    assert!(def_out.contains("kernel32.dll"));
    assert!(str_out.contains("kernel32.dll"));
    assert_ne!(def_out, str_out, "--strict must shift host imports to missing");

    let lib_path = tmp.join("probe.lib");
    std::fs::write(
        &lib_path,
        pe::coff_import_lib(&[("xgameruntime.dll", "XGameRuntimeInitialize", 0, 1)]),
    )
    .unwrap();
    let lib_out = cli::isolated_cmd(tmp.path(), &home)
        .arg("lib-exports")
        .arg(&lib_path)
        .output()
        .unwrap();
    assert!(lib_out.status.success());
}

// P10: F2 (Physical pages) + F3 (D3D12X HLE root signature)
#[test]
fn t3_p10_f2_f3_xmem_physical_pages_and_d3d12x_root_sig_hle_bind() {
    let mut pages = [0usize; 1];
    let mut count = 1usize;
    assert_eq!(XMemAllocatePhysicalPages(0, &mut count, pages.as_mut_ptr()), 1);
    let placeholder = XMemVirtualAlloc(
        std::ptr::null_mut(),
        64 * 1024,
        MEM_RESERVE | PAGES_64K,
        GRAPHICS_FLAGS,
        PAGE_NOACCESS,
    );
    assert!(!placeholder.is_null());
    assert_eq!(XMemMapPhysicalPages(placeholder, 1, pages.as_ptr()), placeholder);

    let resolver = HleResolver::new(HostPolicy::none());
    assert_eq!(
        resolver.classify("d3d12_xs.dll", &sym("D3D12SerializeRootSignature")),
        Some(Provenance::Hle)
    );

    assert_eq!(XMemMapPhysicalPages(placeholder, 1, std::ptr::null()), placeholder);
    hle_virtual_free(placeholder);
    assert_eq!(XMemFreePhysicalPages(1, pages.as_ptr()), 1);
}
