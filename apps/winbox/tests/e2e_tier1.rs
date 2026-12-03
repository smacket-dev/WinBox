//! Tier 1: Opaque-Box Feature Coverage (F1-F9) for WinBox.
//! Covers primary happy paths across all 9 Feature Inventory items.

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
use std::path::Path;

use winbox_core::menu_settings::{self, presets};
use winbox_core::{Config, ensure_outside_repo, policy};
use winbox_formats::{bcpack, gfx, texture, xma};
use winbox_game::{KNOWN_BUILDS, identify, sgd5};
use winbox_hle::modules::xmem::{
    BasicInformation, XMemAllocDefault, XMemAllocatePhysicalPages, XMemFreeDefault,
    XMemFreePhysicalPages, XMemIsToolsMemAvailable, XMemMapPhysicalPages, XMemVirtualAlloc,
    XMemVirtualQuery,
};
use winbox_hle::streamline::plan::{
    Camera, FFX_AUTO_EXPOSURE, FFX_DEPTH_INVERTED, FFX_HIGH_DYNAMIC_RANGE, IDENTITY, Mode,
    host_state, input_state, invert, output_state, pick_mode, preset, projection,
};
use winbox_hle::{HleResolver, HostPolicy};
use winbox_loader::{ImportResolver, Provenance, Resolution, prepare};
use winbox_pe::implib::ImportLibrary;
use winbox_pe::{ImageInfo, ImportSymbol};
use winbox_shader::bvh::{self, Ray};
use winbox_shader::{Container, DxilProgram, FourCC, ShaderKind, XboxExtras, emit};

const MEM_COMMIT: u32 = 0x1000;
const MEM_RESERVE: u32 = 0x2000;
const MEM_RELEASE: u32 = 0x8000;
const PAGES_64K: u32 = 0x2040_0000;
const PAGE_NOACCESS: u32 = 0x01;
const PAGE_READWRITE: u32 = 0x04;
const GRAPHICS_FLAGS: u64 = 3;
const ADDRESS_32BIT_FLAG: u64 = 4;
const ALLOC_32BIT_ATTR: u64 = 1 << 33;
const CURRENT_PROCESS_PSEUDO: *mut c_void = usize::MAX as *mut c_void;

fn sym(name: &str) -> ImportSymbol {
    ImportSymbol::Name {
        hint: 0,
        name: name.to_owned(),
    }
}

fn hle_virtual_free(addr: *mut c_void) {
    let resolver = HleResolver::new(HostPolicy::none());
    let Resolution::Found { address, .. } = resolver.resolve("xmem.dll", &sym("VirtualFree")) else {
        panic!("xmem!VirtualFree must be registered");
    };
    let free_fn: unsafe extern "system" fn(*mut c_void, usize, u32) -> i32 =
        unsafe { std::mem::transmute(address) };
    let ok = unsafe { free_fn(addr, 0, MEM_RELEASE) };
    assert_ne!(ok, 0, "VirtualFree failed");
}

// ============================================================================
// F1: Git Baseline, Config, Policy Guard & GDKX Reference Surface (6 tests)
// ============================================================================

#[test]
fn t1_f1_config_cli_resolves_explicit_winbox_toml() {
    let tmp = cli::TempDir::new("t1-f1-toml");
    let home = tmp.join("home");
    let game = tmp.join("game");
    let cache = tmp.join("custom-cache");
    let data = tmp.join("custom-data");
    let title = tmp.join("other-title");
    std::fs::create_dir_all(&game).unwrap();
    std::fs::create_dir_all(&title).unwrap();
    let toml_path = tmp.join("custom.toml");
    let toml_body = format!(
        "[paths]\ngame_dir = {:?}\ncache_dir = {:?}\ndata_dir = {:?}\ntest_titles = [{:?}]\n",
        game, cache, data, title
    );
    std::fs::write(&toml_path, toml_body).unwrap();

    let out = cli::isolated_cmd(tmp.path(), &home)
        .env("WINBOX_CONFIG", &toml_path)
        .env_remove("WINBOX_CACHE_DIR")
        .env_remove("WINBOX_DATA_DIR")
        .arg("config")
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains(&toml_path.display().to_string()), "{stdout}");
    assert!(stdout.contains(&game.display().to_string()), "{stdout}");
    assert!(stdout.contains(&cache.display().to_string()), "{stdout}");
    assert!(stdout.contains(&data.display().to_string()), "{stdout}");
    assert!(!stdout.contains("POLICY VIOLATION"), "{stdout}");
}

#[test]
fn t1_f1_config_env_overrides_toml_values() {
    let tmp = cli::TempDir::new("t1-f1-env");
    let home = tmp.join("home");
    let toml_game = tmp.join("toml-game");
    let env_game = tmp.join("env-game");
    let env_title = tmp.join("env-title");
    std::fs::create_dir_all(&toml_game).unwrap();
    std::fs::create_dir_all(&env_game).unwrap();
    std::fs::create_dir_all(&env_title).unwrap();
    std::fs::write(
        tmp.join("winbox.toml"),
        format!("[paths]\ngame_dir = {:?}\n", toml_game),
    )
    .unwrap();

    let out = cli::isolated_cmd(tmp.path(), &home)
        .env("WINBOX_GAME_DIR", &env_game)
        .env("WINBOX_TEST_TITLES", &env_title)
        .arg("config")
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains(&env_game.display().to_string()), "{stdout}");
    assert!(!stdout.contains(&toml_game.display().to_string()), "{stdout}");
    assert!(stdout.contains(&env_title.display().to_string()), "{stdout}");
}

#[test]
fn t1_f1_policy_ensure_outside_repo_accepts_temp_and_rejects_workspace() {
    let tmp = cli::TempDir::new("t1-f1-policy");
    ensure_outside_repo(&tmp.join("derived/shaders")).unwrap();
    let inside = cli::workspace_root().join("cache").join("shaders");
    assert!(ensure_outside_repo(&inside).is_err());

    let cfg = Config {
        cache_dir: tmp.join("cache"),
        data_dir: tmp.join("data"),
        ..Config::default()
    };
    let sub = cfg.cache_subdir("textures").unwrap();
    assert!(sub.is_dir());
    let data_sub = cfg.data_subdir("saves").unwrap();
    assert!(data_sub.is_dir());
    assert!(!policy::is_within(&tmp.join("cache-old"), &tmp.join("cache")).unwrap());
}

#[test]
fn t1_f1_policy_root_marker_exists_and_protects_clones() {
    let root = cli::workspace_root();
    assert!(root.join(policy::ROOT_MARKER).is_file());
    let tmp = cli::TempDir::new("t1-f1-clone");
    std::fs::write(tmp.join(policy::ROOT_MARKER), "").unwrap();
    assert!(ensure_outside_repo(&tmp.join("derived")).is_err());
}

#[test]
fn t1_f1_menu_settings_roundtrip_and_presets_registry() {
    let tmp = cli::TempDir::new("t1-f1-menu");
    let file = tmp.join("winbox-settings.txt");
    std::fs::write(&file, "# F1 preferences\nWINBOX_CUSTOM_FLAG=keep\nWINBOX_MENU_FPS=60\n")
        .unwrap();
    menu_settings::update(
        &file,
        &[
            ("WINBOX_MENU_FPS", "30"),
            (presets::KEY, "series-x-balanced"),
        ],
    )
    .unwrap();
    let entries = menu_settings::read(&file);
    assert!(entries.contains(&("WINBOX_CUSTOM_FLAG".into(), "keep".into())));
    assert!(entries.contains(&("WINBOX_MENU_FPS".into(), "30".into())));
    assert!(entries.contains(&(presets::KEY.into(), "series-x-balanced".into())));
    assert!(presets::CHOICES.len() >= 10);
    assert!(presets::settings("series-x-balanced").is_some());
}

#[test]
fn t1_f1_gdkx_xbox_dxil_and_known_builds_surface() {
    let part = dxbc::build_dxil_part(5, (6, 5), b"XDAT\x01\x00\x00\x00", b"xbop\x02\x00\x00\x00");
    let parsed = DxilProgram::parse(&part).unwrap();
    assert_eq!(parsed.kind, ShaderKind::Compute);
    assert_eq!(parsed.shader_model, (6, 5));
    assert!(!parsed.is_standard_layout());
    assert_eq!(
        parsed.xbox_extras(),
        XboxExtras {
            xdat: true,
            xbop: true,
        }
    );
    assert!(!KNOWN_BUILDS.is_empty());
    assert!(identify(KNOWN_BUILDS[0].blake3).is_some());
}

// ============================================================================
// F2: Memory, Commit Headroom & Residency (xmem / upload / HLE) (6 tests)
// ============================================================================

#[test]
fn t1_f2_xmem_virtual_alloc_32bit_stays_below_4gib() {
    let ptr = XMemVirtualAlloc(
        std::ptr::null_mut(),
        64 * 1024,
        MEM_RESERVE | MEM_COMMIT,
        GRAPHICS_FLAGS | ADDRESS_32BIT_FLAG,
        PAGE_READWRITE,
    );
    assert!(!ptr.is_null());
    assert!((ptr as usize) < (1usize << 32), "expected <4 GiB, got {ptr:p}");
    unsafe {
        ptr.cast::<u32>().write(0xCAFE_BABE);
        assert_eq!(ptr.cast::<u32>().read(), 0xCAFE_BABE);
    }
    hle_virtual_free(ptr);
}

#[test]
fn t1_f2_xmem_virtual_alloc_default_uses_40bit_console_range() {
    let ptr = XMemVirtualAlloc(
        std::ptr::null_mut(),
        64 * 1024,
        MEM_RESERVE | MEM_COMMIT,
        GRAPHICS_FLAGS,
        PAGE_READWRITE,
    );
    assert!(!ptr.is_null());
    let addr = ptr as usize;
    assert!(((1usize << 32)..(1usize << 40)).contains(&addr), "addr={addr:#x}");

    let mut info: BasicInformation = unsafe { std::mem::zeroed() };
    let ok = XMemVirtualQuery(CURRENT_PROCESS_PSEUDO, ptr, &mut info);
    assert_eq!(ok, 1);
    let raw = unsafe {
        std::slice::from_raw_parts(
            (&raw const info).cast::<u8>(),
            std::mem::size_of::<BasicInformation>(),
        )
    };
    let flags = u64::from_le_bytes(raw[0x30..0x38].try_into().unwrap());
    assert_eq!(flags & GRAPHICS_FLAGS, GRAPHICS_FLAGS);
    hle_virtual_free(ptr);
}

#[test]
fn t1_f2_xmem_physical_pages_allocate_map_alias_and_free() {
    let mut pages = [0usize; 2];
    let mut count = 2usize;
    assert_eq!(XMemAllocatePhysicalPages(0, &mut count, pages.as_mut_ptr()), 1);
    assert_eq!(count, 2);
    for p in pages {
        assert_eq!((p >> 4 & 0x1f_ffff) << 4, p, "21-bit page packing");
    }

    let alias_a = XMemVirtualAlloc(
        std::ptr::null_mut(),
        2 * 64 * 1024,
        MEM_RESERVE | PAGES_64K,
        GRAPHICS_FLAGS,
        PAGE_NOACCESS,
    );
    let alias_b = XMemVirtualAlloc(
        std::ptr::null_mut(),
        2 * 64 * 1024,
        MEM_RESERVE | PAGES_64K,
        GRAPHICS_FLAGS,
        PAGE_NOACCESS,
    );
    assert!(!alias_a.is_null() && !alias_b.is_null());
    assert_eq!(XMemMapPhysicalPages(alias_a, 2, pages.as_ptr()), alias_a);
    assert_eq!(XMemMapPhysicalPages(alias_b, 2, pages.as_ptr()), alias_b);

    unsafe {
        alias_a.cast::<u64>().write(0x1122_3344_5566_7788);
        assert_eq!(alias_b.cast::<u64>().read(), 0x1122_3344_5566_7788);
    }

    assert_eq!(XMemMapPhysicalPages(alias_a, 2, std::ptr::null()), alias_a);
    assert_eq!(XMemMapPhysicalPages(alias_b, 2, std::ptr::null()), alias_b);
    hle_virtual_free(alias_a);
    hle_virtual_free(alias_b);
    assert_eq!(XMemFreePhysicalPages(2, pages.as_ptr()), 1);
}

#[test]
fn t1_f2_xmem_alloc_default_and_tools_mem_status() {
    assert_eq!(XMemIsToolsMemAvailable(), 0);
    let p_heap = XMemAllocDefault(128, 16 << 24);
    assert!(!p_heap.is_null());
    assert_eq!(p_heap as usize % 65536, 0);
    unsafe { p_heap.cast::<u8>().write_bytes(0x5A, 128) };
    XMemFreeDefault(p_heap, 16 << 24);

    let p_32 = XMemAllocDefault(4096, ALLOC_32BIT_ATTR);
    assert!(!p_32.is_null() && (p_32 as usize) < (1usize << 32));
    XMemFreeDefault(p_32, ALLOC_32BIT_ATTR);
}

#[test]
fn t1_f2_xmem_working_set_statistics_and_transfer_memory() {
    let resolver = HleResolver::new(HostPolicy::none());
    let Resolution::Found { address: stats_addr, .. } =
        resolver.resolve("xmem.dll", &sym("XMemGetWorkingSetStatistics"))
    else {
        panic!("missing XMemGetWorkingSetStatistics");
    };
    #[repr(C)]
    #[derive(Default)]
    struct WorkingSet {
        title_limit: usize,
        title_used: usize,
        tools_limit: usize,
        tools_used: usize,
        stack_used: u32,
        physical_pages: u32,
        gpu_optimal_limit: usize,
        gpu_optimal_used: usize,
        tools_gpu_optimal_limit: usize,
        tools_gpu_optimal_used: usize,
    }
    let stats_fn: unsafe extern "system" fn(u32, *mut WorkingSet) -> i32 =
        unsafe { std::mem::transmute(stats_addr) };
    let mut ws = WorkingSet::default();
    assert_eq!(unsafe { stats_fn(0x2000_0001, &mut ws) }, 1);
    assert!(ws.title_limit > 0);
    assert!(ws.title_used > 0);
}

#[test]
fn t1_f2_reserve_upload_space_and_cli_run_bind_only() {
    winbox_hle::reserve_upload_space();
    let tmp = cli::TempDir::new("t1-f2-run");
    let home = tmp.join("home");
    let exe = tmp.join("minimal_title.exe");
    std::fs::write(&exe, pe::minimal_pe64(false)).unwrap();

    let out = cli::isolated_cmd(tmp.path(), &home)
        .arg("run")
        .arg(&exe)
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("mapped at"), "{stdout}");
    assert!(stdout.contains("not executing"), "{stdout}");
}

// ============================================================================
// F3: CPU Submission, Barriers, D3D12X & Replay Diagnostics (5 + 1 diag tests)
// ============================================================================

#[test]
fn t1_f3_d3d12x_export_registry_covers_console_d3d12_surface() {
    let resolver = HleResolver::new(HostPolicy::none());
    for export in [
        "D3D12ConfigureVirtualMemoryX",
        "D3D12XboxCreateDevice",
        "D3D12SerializeRootSignature",
        "D3D12SerializeVersionedRootSignature",
        "D3D12CreateRootSignatureDeserializer",
        "IID_ID3D12Device",
    ] {
        assert_eq!(
            resolver.classify("d3d12_xs.dll", &sym(export)),
            Some(Provenance::Hle),
            "expected HLE for {export}"
        );
    }
    let Resolution::Found { address, .. } = resolver.resolve("d3d12_xs.dll", &sym("IID_ID3D12Device"))
    else {
        panic!("missing IID_ID3D12Device");
    };
    let iid = unsafe { *(address as *const [u8; 16]) };
    assert_ne!(iid, [0u8; 16]);
}

#[test]
fn t1_f3_d3d12_root_signature_serialize_and_deserialize_roundtrip() {
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct RootSigDesc {
        parameter_count: u32,
        parameters: *const c_void,
        sampler_count: u32,
        samplers: *const c_void,
        flags: u32,
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct VersionedDesc {
        version: u32,
        desc: RootSigDesc,
    }

    let resolver = HleResolver::new(HostPolicy::none());
    let Resolution::Found { address: ser_addr, .. } =
        resolver.resolve("d3d12_xs.dll", &sym("D3D12SerializeVersionedRootSignature"))
    else {
        panic!("missing D3D12SerializeVersionedRootSignature");
    };
    let Resolution::Found { address: deser_addr, .. } =
        resolver.resolve("d3d12_xs.dll", &sym("D3D12CreateRootSignatureDeserializer"))
    else {
        panic!("missing D3D12CreateRootSignatureDeserializer");
    };

    let serialize: unsafe extern "system" fn(
        *const VersionedDesc,
        *mut *mut c_void,
        *mut *mut c_void,
    ) -> i32 = unsafe { std::mem::transmute(ser_addr) };
    let deserialize: unsafe extern "system" fn(
        *const u8,
        usize,
        *const [u8; 16],
        *mut *mut c_void,
    ) -> i32 = unsafe { std::mem::transmute(deser_addr) };

    let desc = VersionedDesc {
        version: 2, // D3D_ROOT_SIGNATURE_VERSION_1_1
        desc: RootSigDesc {
            parameter_count: 0,
            parameters: std::ptr::null(),
            sampler_count: 0,
            samplers: std::ptr::null(),
            flags: 0x0400_0000, // console flag bit stripped cleanly
        },
    };
    let mut blob: *mut c_void = std::ptr::null_mut();
    let mut err: *mut c_void = std::ptr::null_mut();
    let hr = unsafe { serialize(&desc, &mut blob, &mut err) };
    assert_eq!(hr, 0, "D3D12SerializeVersionedRootSignature failed: {hr:#x}");
    assert!(!blob.is_null());

    unsafe {
        let vtbl = *(blob as *const *const *const c_void);
        let get_ptr: unsafe extern "system" fn(*mut c_void) -> *const u8 =
            std::mem::transmute(*vtbl.add(3));
        let get_size: unsafe extern "system" fn(*mut c_void) -> usize =
            std::mem::transmute(*vtbl.add(4));
        let release: unsafe extern "system" fn(*mut c_void) -> u32 =
            std::mem::transmute(*vtbl.add(2));

        let ptr = get_ptr(blob);
        let len = get_size(blob);
        assert!(len >= 24);

        // IID_ID3D12RootSignatureDeserializer: {34AB647B-3CC8-46AC-841B-C0965645C046}
        let iid_deser: [u8; 16] = [
            0x7B, 0x64, 0xAB, 0x34, 0xC8, 0x3C, 0xAC, 0x46, 0x84, 0x1B, 0xC0, 0x96, 0x56, 0x45,
            0xC0, 0x46,
        ];
        let mut deser_obj: *mut c_void = std::ptr::null_mut();
        let dhr = deserialize(ptr, len, &iid_deser, &mut deser_obj);
        assert_eq!(dhr, 0, "D3D12CreateRootSignatureDeserializer failed: {dhr:#x}");
        assert!(!deser_obj.is_null());
        let d_vtbl = *(deser_obj as *const *const *const c_void);
        let d_release: unsafe extern "system" fn(*mut c_void) -> u32 =
            std::mem::transmute(*d_vtbl.add(2));
        d_release(deser_obj);
        release(blob);
    }
}

#[test]
fn t1_f3_hle_resolver_separates_hle_host_and_missing() {
    let resolver = HleResolver::default();
    assert_eq!(
        resolver.classify("XGameRuntime.dll", &sym("XGameRuntimeInitialize")),
        Some(Provenance::Hle)
    );
    assert_eq!(
        resolver.classify("rpcrt4.dll", &sym("UuidCreate")),
        Some(Provenance::Hle)
    );
    assert_eq!(
        resolver.classify("kernel32.dll", &sym("GetCurrentProcessId")),
        Some(Provenance::Host)
    );
    assert_eq!(
        resolver.classify("xmem.dll", &sym("NonExistentXboxCall")),
        None
    );
}

#[test]
fn t1_f3_xg_suggest_swizzle_and_texture_computer_vtable() {
    use winbox_hle::modules::xg::{
        LayoutOut, ResourceDesc, XGCreateTextureComputer, XGSuggestSwizzleMode,
    };

    let mut mode_1d = 0u32;
    let desc_1d = ResourceDesc {
        dimension: 2, // TEXTURE_1D
        alignment: 0,
        width: 256,
        height: 1,
        depth_or_array: 1,
        mips: 1,
        format: 28, // R8G8B8A8_UNORM
        samples: 1,
        quality: 0,
        layout: 0,
        flags: 0,
    };
    assert_eq!(XGSuggestSwizzleMode(&desc_1d, 0, &mut mode_1d), 0);
    assert_eq!(mode_1d, 0x100); // SWIZZLED | LINEAR (0)

    let mut mode_rt = 0u32;
    let desc_rt = ResourceDesc {
        dimension: 3, // TEXTURE_2D
        height: 256,
        flags: 1, // ALLOW_RENDER_TARGET
        ..desc_1d
    };
    assert_eq!(XGSuggestSwizzleMode(&desc_rt, 0, &mut mode_rt), 0);
    assert_eq!(mode_rt, 0x100 | 27); // SW_64KB_R_X

    let mut comp = std::ptr::null_mut();
    assert_eq!(
        XGCreateTextureComputer(
            &ResourceDesc {
                layout: mode_rt,
                ..desc_rt
            },
            &mut comp
        ),
        0
    );
    assert!(!comp.is_null());

    unsafe {
        let vtbl = *(comp as *const *const *const c_void);
        let get_layout: unsafe extern "system" fn(*mut c_void, *mut LayoutOut) -> i32 =
            std::mem::transmute(*vtbl.add(2)); // 0x10
        let release: unsafe extern "system" fn(*mut c_void) -> u32 =
            std::mem::transmute(*vtbl.add(1)); // 0x08
        let mut layout: LayoutOut = std::mem::zeroed();
        assert_eq!(get_layout(comp.cast(), &mut layout), 0);
        assert!(layout.size >= 256 * 256 * 4);
        assert_eq!(layout.mips, 1);
        release(comp.cast());
    }
}

#[test]
fn t1_f3_d3d12_xbox_create_device_vtable_frame_slots() {
    let resolver = HleResolver::new(HostPolicy::none());
    let Resolution::Found { address: create_addr, .. } =
        resolver.resolve("d3d12_xs.dll", &sym("D3D12XboxCreateDevice"))
    else {
        panic!("missing D3D12XboxCreateDevice");
    };
    let Resolution::Found { address: iid_addr, .. } =
        resolver.resolve("d3d12_xs.dll", &sym("IID_ID3D12Device"))
    else {
        panic!("missing IID_ID3D12Device");
    };
    let create_fn: unsafe extern "system" fn(
        *const c_void,
        *const u32,
        *const [u8; 16],
        *mut *const c_void,
    ) -> i32 = unsafe { std::mem::transmute(create_addr) };

    let version: u32 = 2;
    let mut device: *const c_void = std::ptr::null();
    let hr = unsafe { create_fn(std::ptr::null(), &version, iid_addr as *const [u8; 16], &mut device) };
    if hr == 0 {
        assert!(!device.is_null());
        unsafe {
            let vtbl = *(device as *const *const *const c_void);
            let node_count: unsafe extern "system" fn(*const c_void) -> u32 =
                std::mem::transmute(*vtbl.add(7)); // 0x38
            assert_eq!(node_count(device), 1);
            // SetFrameIntervalX (0x270 = slot 78) and WaitFrameEventX (0x280 = slot 80)
            assert!(!(*vtbl.add(78)).is_null());
            assert!(!(*vtbl.add(80)).is_null());
        }
    }
}

#[cfg(feature = "diagnostics")]
#[test]
fn t1_f3_replay_cli_help_and_options_under_diagnostics() {
    let tmp = cli::TempDir::new("t1-f3-replay-help");
    let home = tmp.join("home");
    let out = cli::isolated_cmd(tmp.path(), &home)
        .args(["replay", "--help"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let stdout = String::from_utf8_lossy(&out.stdout);
    for flag in [
        "--loops",
        "--merge-barriers",
        "--batch-clamps",
        "--wait-all",
        "--retranslate",
    ] {
        assert!(stdout.contains(flag), "missing {flag} in replay --help: {stdout}");
    }
}

// ============================================================================
// F4: Consistent 30 FPS & 1440p -> 4K Upscaling (6 active + 1 M2 ignored)
// ============================================================================

#[test]
fn t1_f4_play_show_settings_default_and_fps30_profile() {
    let tmp = cli::TempDir::new("t1-f4-fps30");
    let home = tmp.join("home");
    let out = cli::isolated_cmd(tmp.path(), &home)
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
        ])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("Launch profile  Series X,"), "{stdout}");
    assert!(stdout.contains("frame generation off"), "{stdout}");
}

#[test]
fn t1_f4_play_show_settings_series_x_stock_and_series_s_profiles() {
    let tmp = cli::TempDir::new("t1-f4-profiles");
    let home = tmp.join("home");

    let stock = cli::isolated_cmd(tmp.path(), &home)
        .args(["play", "--show-settings", "--series-x-stock"])
        .output()
        .unwrap();
    assert!(stock.status.success(), "{stock:?}");
    let stock_out = String::from_utf8_lossy(&stock.stdout);
    assert!(
        stock_out.contains("Series X, 2560x1440 scene to 3840x2160 output, DLSS off, frame generation off"),
        "{stock_out}"
    );

    let s = cli::isolated_cmd(tmp.path(), &home)
        .args(["play", "--show-settings", "--series-s"])
        .output()
        .unwrap();
    assert!(s.status.success(), "{s:?}");
    let s_out = String::from_utf8_lossy(&s.stdout);
    assert!(s_out.contains("Launch profile  Series S, 720p scene"), "{s_out}");
}

#[test]
fn t1_f4_play_show_settings_reads_saved_winbox_settings_file() {
    let tmp = cli::TempDir::new("t1-f4-saved");
    let home = tmp.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let settings_file = home.join("winbox-settings.txt");
    std::fs::write(
        &settings_file,
        "WINBOX_MENU_PRESET=series-x-balanced\r\nWINBOX_MENU_FPS=30\r\n",
    )
    .unwrap();

    let out = cli::isolated_cmd(tmp.path(), &home)
        .args(["play", "--show-settings"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("Graphics preset SERIES X BALANCED"), "{stdout}");
    assert!(stdout.contains("F1 settings"), "{stdout}");
}

#[test]
fn t1_f4_streamline_plan_modes_scales_and_pick_mode() {
    assert_eq!(Mode::Quality.render_size([3840, 2160]), [2560, 1440]);
    assert_eq!(Mode::Balanced.render_size([2560, 1440]), [1484, 835]);
    assert_eq!(Mode::Performance.render_size([3840, 2160]), [1920, 1080]);
    assert_eq!(Mode::from_name("quality"), Some(Mode::Quality));
    assert_eq!(preset("k"), Some(11));

    // 1440p native -> 4K output maps cleanly to DLSS_MAX_QUALITY (2)
    assert_eq!(Mode::of_size([2560, 1440], [3840, 2160]), Some(Mode::Quality));
    let optimal_4k = |mode: u32| {
        [Mode::Dlaa, Mode::Quality, Mode::Balanced, Mode::Performance, Mode::UltraPerformance]
            .into_iter()
            .find(|m| m.sl_mode() == mode)
            .map(|m| m.render_size([3840, 2160]))
    };
    let picked = pick_mode([2560, 1440], [3840, 2160], optimal_4k);
    assert_eq!(picked, Some(Mode::Quality.sl_mode()));
    assert_eq!(pick_mode([2560, 1440], [3840, 2160], |_| None), None);

    assert_eq!(host_state(0x2), Some(0x8));
    assert_eq!(input_state(0x10), 0xc0);
    assert_eq!(output_state(0x100), 0x8);
}

#[test]
fn t1_f4_streamline_plan_camera_constants_and_projection() {
    let cam = Camera {
        jitter: [0.5, -0.25],
        motion_scale: [2560.0, 1440.0],
        render: [2560, 1440],
        output: [3840, 2160],
        near: 10_000.0,
        far: 0.15,
        fov_y: 1.0,
        reset: false,
        flags: FFX_HIGH_DYNAMIC_RANGE | FFX_DEPTH_INVERTED | FFX_AUTO_EXPOSURE,
    };
    let ordered = cam.planes_in_order();
    assert!((ordered.near - 0.15).abs() < 1e-6);
    assert!((ordered.far - 10_000.0).abs() < 1e-6);

    let c = ordered.constants([1.0, -1.0], [1.0, 1.0]);
    assert_eq!(c.jitter_offset, [0.5, 0.25]);
    assert_eq!(c.mvec_scale, [1.0, 1.0]);
    assert_ne!(c.camera_view_to_clip, IDENTITY);

    let proj = projection(0.5, 100.0, 1.2, 16.0 / 9.0, false);
    let inv = invert(&proj).unwrap();
    let diag0 = proj[0][0] * inv[0][0] + proj[0][1] * inv[1][0] + proj[0][2] * inv[2][0] + proj[0][3] * inv[3][0];
    assert!((diag0 - 1.0).abs() < 1e-4);
}

#[test]
fn t1_f4_upscaler_check_cli_accepts_4k_output() {
    let tmp = cli::TempDir::new("t1-f4-upcheck");
    let home = tmp.join("home");
    let out = cli::isolated_cmd(tmp.path(), &home)
        .args(["upscaler-check", "--output", "3840x2160"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(!stdout.trim().is_empty(), "expected diagnostic lines");
}

#[test]
fn t1_f4_m2_series_x_1440p_to_4k_30fps_preset_and_native_wide() {
    let entries = presets::settings("series-x-quality").expect("series-x-quality preset");
    let get = |k: &str| entries.iter().find(|(n, _)| *n == k).map(|(_, v)| *v);
    assert_eq!(get("WINBOX_MENU_CONSOLE"), Some("series-x"));
    assert_eq!(get("WINBOX_MENU_RES"), Some("4k"));
    assert_eq!(get("WINBOX_MENU_DLSS"), Some("quality"));
    assert_eq!(get("WINBOX_MENU_FPS"), Some("30"));
    assert_eq!(get("WINBOX_MENU_FRAMEGEN"), Some("0"));

    let root = cli::workspace_root();
    let mut found_native_wide = false;
    let mut found_fg_rect = false;
    let mut found_fg_bars_clear = false;
    for dir in [root.join("crates"), root.join("apps")] {
        for entry in walkdir::WalkDir::new(dir).into_iter().filter_map(Result::ok) {
            if entry.path().extension().is_some_and(|e| e == "rs") {
                let text = std::fs::read_to_string(entry.path()).unwrap_or_default();
                found_native_wide |= text.contains("WINBOX_NATIVE_WIDE");
                found_fg_rect |= text.contains("WINBOX_FG_RECT");
                found_fg_bars_clear |= text.contains("WINBOX_FG_BARS_CLEAR");
            }
        }
    }
    assert!(found_native_wide, "WINBOX_NATIVE_WIDE not yet implemented in crates/");
    assert!(found_fg_rect, "WINBOX_FG_RECT not yet implemented in crates/");
    assert!(found_fg_bars_clear, "WINBOX_FG_BARS_CLEAR not yet implemented in crates/");
}

// ============================================================================
// F5: Shader Translation, Wave32 & Visual Fixes (6 active + 1 M3 ignored)
// ============================================================================

#[test]
fn t1_f5_dxbc_container_and_dxil_program_parse_standard_and_xbox() {
    let dxil = dxbc::build_dxil_part(0, (6, 6), &[], &[]);
    let container_bytes = dxbc::build_dxbc(&[(*b"DXIL", &dxil)]);
    let c = Container::parse(&container_bytes).unwrap();
    assert_eq!(c.version, (1, 0));
    let part = c.part(FourCC::DXIL).unwrap();
    let prog = DxilProgram::parse(part.data).unwrap();
    assert!(prog.is_standard_layout());
    assert_eq!(prog.kind, ShaderKind::Pixel);
    assert_eq!(prog.shader_model, (6, 6));
}

#[test]
fn t1_f5_shader_info_cli_scans_directory_and_raw_dxbc() {
    let tmp = cli::TempDir::new("t1-f5-sinfo");
    let home = tmp.join("home");
    let scan = tmp.join("scan");
    std::fs::create_dir_all(&scan).unwrap();
    let dxil = dxbc::build_dxil_part(5, (6, 5), &[], &[]);
    let bytes = dxbc::build_dxbc(&[(*b"DXIL", &dxil)]);
    std::fs::write(scan.join("sample_cs.dxbc"), bytes).unwrap();

    let out = cli::isolated_cmd(tmp.path(), &home)
        .args(["shader-info", "--verbose"])
        .arg(&scan)
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("containers found") && stdout.contains("1"), "{stdout}");
}

#[test]
fn t1_f5_translate_cli_list_and_pipelines_on_synthetic_dxbc() {
    let tmp = cli::TempDir::new("t1-f5-trans");
    let home = tmp.join("home");
    let scan = tmp.join("scan");
    std::fs::create_dir_all(&scan).unwrap();
    let dxil = dxbc::build_dxil_part(0, (6, 5), &[], &[]);
    let bytes = dxbc::build_dxbc(&[(*b"DXIL", &dxil)]);
    std::fs::write(scan.join("sample_ps.dxbc"), bytes).unwrap();

    let out = cli::isolated_cmd(tmp.path(), &home)
        .env("WINBOX_WARP", "1")
        .args(["translate", "--list", "--pipelines"])
        .arg(&scan)
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
}

#[test]
fn t1_f5_shaders_cli_precompile_populates_isolated_cache() {
    let tmp = cli::TempDir::new("t1-f5-shaders");
    let home = tmp.join("home");
    let scan = tmp.join("scan");
    std::fs::create_dir_all(&scan).unwrap();
    let dxil = dxbc::build_dxil_part(5, (6, 5), &[], &[]);
    std::fs::write(scan.join("s.dxbc"), dxbc::build_dxbc(&[(*b"DXIL", &dxil)])).unwrap();

    let out = cli::isolated_cmd(tmp.path(), &home)
        .args(["shaders", "--jobs", "1"])
        .arg(&scan)
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    assert!(home.join("cache").join("shaders").is_dir());
}

#[test]
fn t1_f5_shader_emit_host_settings_and_wave_controls() {
    emit::set_host_max_wave(32);
    emit::set_host_rdna(false);
    emit::set_view_heap_limit(1024);
    assert_eq!(emit::view_heap_limit(), 1024);
    let _settings = emit::host_settings();
    assert!(!emit::translation_fingerprint().is_empty());
}

#[test]
fn t1_f5_rect_list_gs_emits_valid_geometry_shader_dxbc() {
    let mut osg1 = Vec::new();
    osg1.extend_from_slice(&1u32.to_le_bytes()); // count = 1
    osg1.extend_from_slice(&8u32.to_le_bytes()); // base = 8
    // 32-byte signature element: stream=0, name_at=40, index=0, sys_val=1 (SV_Position), comp=3 (f32), reg=0, mask=0x0f, min_prec=0
    for w in [0u32, 40, 0, 1, 3, 0] {
        osg1.extend_from_slice(&w.to_le_bytes());
    }
    osg1.extend_from_slice(&[0x0F, 0, 0, 0]);
    osg1.extend_from_slice(&0u32.to_le_bytes());
    osg1.extend_from_slice(b"SV_Position\0");

    let vs_dxbc = dxbc::build_dxbc(&[(*b"OSG1", &osg1)]);
    let gs = emit::rect_list_gs(&vs_dxbc, None).unwrap();
    let c = Container::parse(&gs).unwrap();
    let part = c.part(FourCC::DXIL).unwrap();
    let prog = DxilProgram::parse(part.data).unwrap();
    assert_eq!(prog.kind, ShaderKind::Geometry);
}

#[test]
fn t1_f5_m3_gdkx_dxc_wave32_differential_check() {
    let explicit = std::env::var_os("WINBOX_CONSOLE_DXC").map(std::path::PathBuf::from);
    if let Some(path) = &explicit {
        assert!(path.is_file(), "WINBOX_CONSOLE_DXC is not a file: {}", path.display());
    }
    let candidates = [
        explicit,
        Some(cli::workspace_root().join(r"GDKX-261000\Microsoft GDK\261000\GXDK\bin\Scarlett\dxc.exe")),
        Some(Path::new(r"C:\Games\GDKX-261000\Microsoft GDK\261000\GXDK\bin\Scarlett\dxc.exe").to_path_buf()),
        Some(Path::new(r"C:\Games\2026.10-GDKX-10.0.26100.9661\bin\Scarlett\dxc.exe").to_path_buf()),
    ];
    let Some(console_dxc) = candidates.into_iter().flatten().find(|p| p.is_file()) else {
        eprintln!("GDKX test requires a locally installed Scarlett dxc.exe (WINBOX_CONSOLE_DXC)");
        return;
    };
    let tmp = cli::TempDir::new("t1-f5-m3-dxc");
    let hlsl = tmp.join("wave32_ps.hlsl");
    let bin = tmp.join("wave32_ps.bin");
    std::fs::write(
        &hlsl,
        "[RootSignature(\"\")] float4 main(float4 pos : SV_Position) : SV_Target { uint c = WaveActiveCountBits(pos.x > 0.5); return float4(c, 0, 0, 1); }",
    )
    .unwrap();
    let compiled = std::process::Command::new(&console_dxc)
        .args(["-T", "ps_6_5", "-E", "main", "-Fo"])
        .arg(&bin)
        .arg(&hlsl)
        .output()
        .unwrap();
    assert!(compiled.status.success(), "{}", String::from_utf8_lossy(&compiled.stderr));
    let bytes = std::fs::read(&bin).unwrap();
    emit::set_host_max_wave(32);
    let translated = emit::translate(&bytes).expect("translate wave32 PS");
    assert_eq!(translated.stage, winbox_shader::HwStage::Ps);
}

// ============================================================================
// F6: Hardware Ray Tracing (DXR 1.1 + WINBOX_HW_RT / BVH) (5 + 1 M4 ignored)
// ============================================================================

#[test]
fn t1_f6_bvh_ray_box32_intersection_and_nearest_first_sorting() {
    let mut words = [0u32; 28];
    words[0] = 0x10; // child 0 (farther: z in [5, 6])
    words[1] = 0x20; // child 1 (nearer: z in [1, 2])
    words[2] = bvh::NONE;
    words[3] = bvh::NONE;
    let put_box = |w: &mut [u32; 28], idx: usize, b: [f32; 6]| {
        for (k, v) in b.iter().enumerate() {
            w[4 + 6 * idx + k] = v.to_bits();
        }
    };
    put_box(&mut words, 0, [-1.0, -1.0, 5.0, 1.0, 1.0, 6.0]);
    put_box(&mut words, 1, [-1.0, -1.0, 1.0, 1.0, 1.0, 2.0]);
    put_box(&mut words, 2, [10.0, 10.0, 10.0, 11.0, 11.0, 11.0]);
    put_box(&mut words, 3, [10.0, 10.0, 10.0, 11.0, 11.0, 11.0]);

    let ray = Ray::new([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], 100.0);
    let hit = bvh::intersect(&words, 5, &ray, true);
    assert_eq!(hit, [0x20, 0x10, bvh::NONE, bvh::NONE]);
}

#[test]
fn t1_f6_bvh_ray_triangle_watertight_hit_and_miss() {
    let mut words = [0u32; 28];
    let verts: [[f32; 3]; 3] = [[-1.0, -1.0, 4.0], [0.0, 2.0, 4.0], [2.0, -1.0, 4.0]];
    for (vi, v) in verts.iter().enumerate() {
        for (ci, c) in v.iter().enumerate() {
            words[vi * 3 + ci] = c.to_bits();
        }
    }
    // Triangle 0: vertex 0 = first, vertex 1 = I (bits 1:0 = 1), vertex 2 = J (bits 3:2 = 2) -> 0x09
    words[15] = 0x09;

    let hit_ray = Ray::new([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], 10.0);
    let out = bvh::intersect(&words, 0, &hit_ray, false).map(f32::from_bits);
    assert!(out[0].is_finite() && out[1] > 0.0);
    let t = out[0] / out[1];
    assert!((t - 4.0).abs() < 1e-5, "expected t=4.0, got {t}");

    let miss_ray = Ray::new([5.0, 5.0, 0.0], [0.0, 0.0, 1.0], 10.0);
    let miss = bvh::intersect(&words, 0, &miss_ray, false).map(f32::from_bits);
    assert!(miss[0].is_infinite() && miss[0].is_sign_positive());
}

#[test]
fn t1_f6_bvh_node_address_decoding_40bit() {
    assert_eq!(bvh::kind(0x8004), 4);
    assert_eq!(bvh::kind(0x8005), 5);
    assert_eq!(bvh::node_address(0x0000_0100, 0x0000_0001, 8), 0x100_0000_0000 + 0x10000 + 64);
    assert_ne!(bvh::BOX_SORT & bvh::RETURN_BARYCENTRICS, 1);
}

#[test]
fn t1_f6_play_show_settings_series_s_rt_enables_bvh_builder() {
    let tmp = cli::TempDir::new("t1-f6-srt");
    let home = tmp.join("home");
    let out = cli::isolated_cmd(tmp.path(), &home)
        .args(["play", "--show-settings", "--series-s-rt"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("Ray tracing     requested (translated shaders)"), "{stdout}");
    assert!(stdout.contains("Buffer refresh"), "{stdout}");
}

#[test]
fn t1_f6_preset_series_x_rt_and_series_s_rt_settings() {
    for id in ["series-x-rt", "series-s-rt"] {
        let map = presets::settings(id).unwrap();
        assert!(
            map.contains(&("WINBOX_HW_RT", "1")),
            "{id} missing WINBOX_HW_RT=1"
        );
    }
}

#[test]
fn t1_f6_m4_hw_rt_env_and_f1_hardware_raytracing_mode() {
    let tmp = cli::TempDir::new("t1-f6-hwrt");
    let home = tmp.join("home");
    let out = cli::isolated_cmd(tmp.path(), &home)
        .args(["play", "--show-settings", "--set", "WINBOX_HW_RT=1"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.to_ascii_lowercase().contains("hardware"),
        "expected hardware ray tracing indication in show-settings: {stdout}"
    );
}

// ============================================================================
// F7: Dead Code Cleanup, Docs & README Rewrite (5 active + 2 M5 ignored)
// ============================================================================

#[test]
fn t1_f7_repo_root_markers_and_required_docs_exist() {
    let root = cli::workspace_root();
    for rel in [
        ".winbox-root",
        "LICENSE",
        "SOURCE.md",
        "README.md",
        "docs/architecture.md",
        "docs/asset-policy.md",
        "scripts/package-release.ps1",
    ] {
        assert!(root.join(rel).is_file(), "missing {rel}");
    }
}

#[test]
fn t1_f7_readme_documents_current_cli_commands_and_presets() {
    let readme = std::fs::read_to_string(cli::workspace_root().join("README.md")).unwrap();
    for needle in [
        "winbox.exe",
        "play --show-settings",
        "get-dlss",
        "cargo xtask policy",
        "F1 graphics presets",
    ] {
        assert!(readme.contains(needle), "README.md missing {needle}");
    }
}

#[test]
fn t1_f7_cargo_manifest_layout_matches_project_spec() {
    let root = cli::workspace_root();
    let app_toml = std::fs::read_to_string(root.join("apps/winbox/Cargo.toml")).unwrap();
    assert!(app_toml.contains("name = \"winbox\""));
    for crate_dir in [
        "winbox-core",
        "winbox-pe",
        "winbox-loader",
        "winbox-hle",
        "winbox-gpu",
        "winbox-shader",
        "winbox-formats",
        "winbox-pipeline",
        "winbox-game",
    ] {
        assert!(root.join("crates").join(crate_dir).is_dir(), "missing {crate_dir}");
    }
}

#[test]
fn t1_f7_docs_index_and_asset_policy_consistency() {
    let root = cli::workspace_root();
    for rel in ["docs/asset-policy.md", "docs/replay.md", "docs/windows-memory.md"] {
        let text = std::fs::read_to_string(root.join(rel)).unwrap();
        assert!(!text.trim().is_empty(), "{rel} is empty");
    }
}

#[test]
fn t1_f7_preset_choices_match_readme_table() {
    let readme = std::fs::read_to_string(cli::workspace_root().join("README.md")).unwrap();
    let lower = readme.to_ascii_lowercase();
    for &(id, label) in presets::CHOICES {
        if id.is_empty() {
            continue;
        }
        assert!(
            lower.contains(&label.to_ascii_lowercase()),
            "README.md missing preset {label}"
        );
    }
}

#[test]
fn t1_f7_m5_legacy_wrappers_and_stale_docs_removed() {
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
        assert!(!root.join(legacy).exists(), "legacy artifact {legacy} still exists");
    }
}

#[test]
fn t1_f7_m5_readme_rewritten_for_final_release_build() {
    let readme = std::fs::read_to_string(cli::workspace_root().join("README.md")).unwrap();
    assert!(!readme.contains("Play-Laptop.cmd"), "stale Play-Laptop.cmd note in README");
    assert!(!readme.contains("Preview 5 run"), "stale Preview 5 WIP note in README");
}

// ============================================================================
// F8: Release Build, CLI Error Contracts & Packaging (5 active + 1 M5 ignored)
// ============================================================================

#[test]
fn t1_f8_cli_version_and_help_contract() {
    let tmp = cli::TempDir::new("t1-f8-ver");
    let home = tmp.join("home");

    let ver = cli::isolated_cmd(tmp.path(), &home)
        .arg("--version")
        .output()
        .unwrap();
    assert!(ver.status.success());
    assert!(String::from_utf8_lossy(&ver.stdout).starts_with("winbox "));

    let help = cli::isolated_cmd(tmp.path(), &home)
        .arg("--help")
        .output()
        .unwrap();
    assert!(help.status.success());
    let stdout = String::from_utf8_lossy(&help.stdout);
    for cmd in [
        "inspect",
        "census",
        "lib-exports",
        "shader-info",
        "translate",
        "shaders",
        "play",
        "run",
        "config",
        "upscaler-check",
    ] {
        assert!(stdout.contains(cmd), "missing subcommand {cmd}");
    }
}

#[test]
fn t1_f8_package_release_script_syntax_and_inputs_exist() {
    let root = cli::workspace_root();
    let script = root.join("scripts/package-release.ps1");
    let cmd_str = format!(
        "$e=$null; [void][System.Management.Automation.Language.Parser]::ParseFile('{}',[ref]$null,[ref]$e); if($e.Count -gt 0){{ exit 1 }}",
        script.display()
    );
    let check = std::process::Command::new("powershell")
        .args(["-NoProfile", "-Command", &cmd_str])
        .output()
        .unwrap();
    assert!(check.status.success(), "{check:?}");
}

#[test]
fn t1_f8_cli_shader_model_subcommand_reports_cleanly() {
    let tmp = cli::TempDir::new("t1-f8-sm");
    let home = tmp.join("home");
    let out = cli::isolated_cmd(tmp.path(), &home)
        .arg("shader-model")
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains('.') || stdout.contains("none"), "{stdout}");
}

#[test]
fn t1_f8_cli_lib_exports_parses_synthetic_coff_archive() {
    let tmp = cli::TempDir::new("t1-f8-lib");
    let home = tmp.join("home");
    let lib_path = tmp.join("xbox_test.lib");
    let lib_bytes = pe::coff_import_lib(&[
        ("d3d12_xs.dll", "D3D12XboxCreateDevice", 0, 1),
        ("xmem.dll", "XMemVirtualAlloc", 0, 1),
    ]);
    std::fs::write(&lib_path, lib_bytes).unwrap();

    let out = cli::isolated_cmd(tmp.path(), &home)
        .args(["lib-exports", "--list"])
        .arg(&lib_path)
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("2 exports from 2 DLLs"), "{stdout}");
    assert!(stdout.contains("D3D12XboxCreateDevice"), "{stdout}");
    assert!(stdout.contains("XMemVirtualAlloc"), "{stdout}");
}

#[test]
fn t1_f8_cli_inspect_prints_pe_sections_imports_and_exports() {
    let tmp = cli::TempDir::new("t1-f8-inspect");
    let home = tmp.join("home");
    let dll_path = tmp.join("sample.dll");
    std::fs::write(&dll_path, pe::pe64_with_exports_and_imports()).unwrap();

    let out = cli::isolated_cmd(tmp.path(), &home)
        .args(["inspect", "--imports", "--exports"])
        .arg(&dll_path)
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("XGameRuntimeInitialize"), "{stdout}");
    assert!(stdout.contains("GetCurrentProcessId"), "{stdout}");
    assert!(stdout.contains("e2e_ping"), "{stdout}");
}

#[test]
fn t1_f8_m5_release_binary_and_package_script_produces_zip_and_sha256() {
    let root = cli::workspace_root();
    let release_exe = root.join("target/release/winbox.exe");
    assert!(release_exe.is_file(), "release exe missing at {}", release_exe.display());
    let ver = std::process::Command::new(&release_exe).arg("--version").output().unwrap();
    assert!(ver.status.success());

    let tmp = cli::TempDir::new("t1-f8-pkg");
    let pkg = std::process::Command::new("powershell")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(root.join("scripts/package-release.ps1"))
        .args(["-Version", "v0.0.0-e2e", "-OutputDirectory"])
        .arg(tmp.path())
        .output()
        .unwrap();
    assert!(pkg.status.success(), "{}", String::from_utf8_lossy(&pkg.stderr));
    assert!(tmp.join("WinBox-v0.0.0-e2e-windows-x64.zip").is_file());
    assert!(tmp.join("SHA256SUMS.txt").is_file());
}

// ============================================================================
// F9: Opaque-Box Loader, Synthetic Title (hle-probe) & Formats (6 tests)
// ============================================================================

#[test]
fn t1_f9_loader_prepare_and_pe_parse_minimal_image() {
    let bytes = pe::minimal_pe64(false);
    let info = ImageInfo::parse(&bytes).unwrap();
    assert!(!info.is_dll());
    assert_eq!(info.entry_rva, 0x1000);

    let prepared = prepare(&bytes).unwrap();
    assert_eq!(prepared.original_hash, blake3::hash(&bytes));
    let patched = ImageInfo::parse(&prepared.bytes).unwrap();
    assert!(patched.is_dll());
    assert_eq!(patched.entry_rva, 0);
}

#[test]
fn t1_f9_formats_texture_layout_tile_and_detile_roundtrip() {
    for swizzle in [texture::Swizzle::SW_4KB_S, texture::Swizzle::SW_64KB_S] {
        let desc = texture::Desc {
            dimension: texture::Dimension::Tex2d,
            width: 64,
            height: 64,
            depth: 1,
            mips: 1,
            element_bytes: 4,
            block: 1,
            samples: 1,
            swizzle,
        };
        let layout = texture::Layout::new(&desc).unwrap();
        let linear: Vec<u8> = (0..(64 * 64 * 4)).map(|i| (i % 251) as u8).collect();
        let mut tiled = vec![0u8; layout.size as usize];
        let mut back = vec![0u8; linear.len()];
        layout.tile(&mut tiled, 0, 0, &linear, 64 * 4, 0).unwrap();
        layout.detile(&tiled, 0, 0, &mut back, 64 * 4, 0).unwrap();
        assert_eq!(back, linear);
    }
}

#[test]
fn t1_f9_formats_gfx_movie_parse_sprites_and_replace_shapes() {
    let shape_a = gfx::shape(
        1,
        [0, 0, 0, 255],
        &[gfx::Contour {
            start: gfx::Point { x: 0, y: 0 },
            edges: vec![
                gfx::Edge::Line(gfx::Point { x: 200, y: 0 }),
                gfx::Edge::Line(gfx::Point { x: 200, y: 200 }),
                gfx::Edge::Line(gfx::Point { x: 0, y: 0 }),
            ],
        }],
    )
    .unwrap();
    let tag = |code: u16, body: &[u8]| -> Vec<u8> {
        let mut out = ((code << 6) | 0x3F).to_le_bytes().to_vec();
        out.extend_from_slice(&(body.len() as u32).to_le_bytes());
        out.extend_from_slice(body);
        out
    };
    let mut movie = b"GFX\x0b\0\0\0\0".to_vec();
    movie.extend([11 << 3, 0, 0, 0, 0, 0, 0, 0, 30, 1, 0]);
    movie.extend(tag(32, &[1, 0, 0, 0])); // DefineShape3 id=1 placeholder
    movie.extend(tag(76, &[1, 0, 1, 0, b'B', b'o', b'x', 0])); // SymbolClass: count=1, id=1, "Box"
    movie.extend(0u16.to_le_bytes()); // End
    let total = (movie.len() as u32).to_le_bytes();
    movie[4..8].copy_from_slice(&total);

    let parsed = gfx::Movie::parse(&movie).unwrap();
    assert_eq!(parsed.shape_counts().get(&1), Some(&1));
    assert_eq!(parsed.classes().unwrap(), vec![(1u16, b"Box".as_slice())]);
    let replaced = parsed.replace_shapes(&[shape_a]).unwrap();
    assert!(gfx::Movie::parse(&replaced).is_some());
}

#[test]
fn t1_f9_formats_xma_packet_and_sgd5_record_parse() {
    let mut pkt = vec![0u8; xma::PACKET_BYTES];
    let hdr: u32 = (2 << 26) | (12 << 11) | 3;
    pkt[0..4].copy_from_slice(&hdr.to_be_bytes());
    let parsed = xma::packet(&pkt, 0).unwrap();
    assert_eq!(parsed.frames, 2);
    assert_eq!(parsed.first_frame_bit, 12);
    assert_eq!(parsed.skip, 3);

    // Build SGD5 with an uncompressed stored deflate block (BFINAL=1, BTYPE=00)
    let payload = b"DXBC_TEST_PAYLOAD";
    let mut deflate = vec![0x01u8];
    deflate.extend_from_slice(&(payload.len() as u16).to_le_bytes());
    deflate.extend_from_slice(&(!(payload.len() as u16)).to_le_bytes());
    deflate.extend_from_slice(payload);

    let name = b"CS_Test_01234567";
    let n = (deflate.len() + 12) as u32;
    let mut sgd5_blob = sgd5::MAGIC.to_vec();
    sgd5_blob.push((name.len() + 1) as u8);
    sgd5_blob.extend_from_slice(name);
    sgd5_blob.push(0);
    sgd5_blob.push(0x3c); // compute kind
    for v in [n, 0x000D_DCE7, n, payload.len() as u32] {
        sgd5_blob.extend_from_slice(&v.to_le_bytes());
    }
    sgd5_blob.extend_from_slice(&deflate);

    assert!(sgd5::is_sgd5(&sgd5_blob));
    let recs: Vec<_> = sgd5::records(&sgd5_blob).collect();
    assert_eq!(recs.len(), 1);
    assert_eq!(recs[0].name, Some("CS_Test_01234567"));
    assert_eq!(recs[0].unpack().as_deref(), Some(payload.as_slice()));
}

#[test]
fn t1_f9_formats_bcpack_and_implib_roundtrip() {
    let mut tables_raw = vec![0u8; bcpack::TABLES_SIZE];
    // Populate 128 models so each used bucket tiles 65536 cleanly.
    for m in 0..128usize {
        let used = m / 16 + 2;
        let last = used - 1;
        let last_weight = 1u32 << (last - 1);
        let prefix: u32 = (0..last).map(|b| 1u32 << b.saturating_sub(1)).sum();
        let rem = 65536 - prefix;
        for b in 0..last {
            let at = (m * 9 + b) * 2;
            tables_raw[at..at + 2].copy_from_slice(&1u16.to_le_bytes());
        }
        let f_last = (rem / last_weight) as u16;
        let at_last = (m * 9 + last) * 2;
        tables_raw[at_last..at_last + 2].copy_from_slice(&f_last.to_le_bytes());
        if !rem.is_multiple_of(last_weight) {
            let at0 = (m * 9) * 2;
            tables_raw[at0..at0 + 2].copy_from_slice(&(1 + (rem % last_weight) as u16).to_le_bytes());
        }
    }
    assert!(bcpack::Tables::parse(&tables_raw).is_ok());

    let lib = pe::coff_import_lib(&[("xgameruntime.dll", "XGameRuntimeInitialize", 0, 1)]);
    let parsed = ImportLibrary::parse(&lib).unwrap();
    assert_eq!(parsed.imports.len(), 1);
}

#[test]
fn t1_f9_hle_probe_cli_inspect_and_census() {
    let probe_dll = probe::build_hle_probe();
    let tmp = cli::TempDir::new("t1-f9-probe");
    let home = tmp.join("home");

    let insp = cli::isolated_cmd(tmp.path(), &home)
        .args(["inspect", "--imports", "--exports"])
        .arg(&probe_dll)
        .output()
        .unwrap();
    assert!(insp.status.success(), "{insp:?}");
    let insp_out = String::from_utf8_lossy(&insp.stdout);
    assert!(insp_out.contains("xgameruntime"), "{insp_out}");
    assert!(insp_out.contains("winbox-probe-delayed"), "{insp_out}");
    assert!(insp_out.contains("probe_xgameruntime_init"), "{insp_out}");

    let cen = cli::isolated_cmd(tmp.path(), &home)
        .args(["census", "--missing"])
        .arg(&probe_dll)
        .output()
        .unwrap();
    assert!(cen.status.success(), "{cen:?}");
    let cen_out = String::from_utf8_lossy(&cen.stdout);
    assert!(cen_out.contains("1 images scanned, 0 unreadable"), "{cen_out}");
    assert!(cen_out.contains("WinBoxProbeNotImplemented"), "{cen_out}");
}
