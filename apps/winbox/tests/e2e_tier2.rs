//! Tier 2: Boundary, Corner Cases & Error Handling (F1-F9) for WinBox.

#![cfg(windows)]

#[path = "e2e_common/cli.rs"]
mod cli;
#[path = "e2e_common/dxbc.rs"]
mod dxbc;
#[path = "e2e_common/pe.rs"]
mod pe;

use std::ffi::c_void;
use std::io::ErrorKind;

use winbox_core::menu_settings::{self, presets};
use winbox_core::{PolicyError, ensure_outside_repo, policy};
use winbox_formats::{bcpack, texture, xma};
use winbox_game::{KNOWN_BUILDS, identify, sgd5};
use winbox_hle::modules::xg::{XGCreateTextureComputer, XGSuggestSwizzleMode};
use winbox_hle::modules::xmem::{
    BasicInformation, XMemAllocDefault, XMemAllocatePhysicalPages, XMemFreeDefault,
    XMemFreePhysicalPages, XMemVirtualAlloc, XMemVirtualQuery,
};
use winbox_hle::streamline::plan::{IDENTITY, Mode, invert, pick_mode, preset, projection};
use winbox_hle::{HleResolver, HostPolicy};
use winbox_loader::{ImportResolver, prepare};
use winbox_pe::implib::ImportLibrary;
use winbox_pe::{ImageInfo, ImportSymbol, PeError};
use winbox_shader::bvh::{self, Ray};
use winbox_shader::{Container, DxilProgram, ShaderError, emit};

const MEM_COMMIT: u32 = 0x1000;
const MEM_RESERVE: u32 = 0x2000;
const MEM_RELEASE: u32 = 0x8000;
const PAGE_READWRITE: u32 = 0x04;
const GRAPHICS_FLAGS: u64 = 3;
const ADDRESS_32BIT_FLAG: u64 = 4;
const CURRENT_PROCESS_PSEUDO: *mut c_void = usize::MAX as *mut c_void;

fn sym(name: &str) -> ImportSymbol {
    ImportSymbol::Name {
        hint: 0,
        name: name.to_owned(),
    }
}

// ============================================================================
// F1: Config, Policy Guard & Reference Surface Error Handling (6 tests)
// ============================================================================

#[test]
fn t2_f1_missing_winbox_config_env_fails_cleanly() {
    let tmp = cli::TempDir::new("t2-f1-miss-cfg");
    let home = tmp.join("home");
    let missing = tmp.join("does_not_exist.toml");
    let out = cli::isolated_cmd(tmp.path(), &home)
        .env("WINBOX_CONFIG", &missing)
        .arg("config")
        .output()
        .unwrap();
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("does_not_exist.toml"), "{stderr}");
}

#[test]
fn t2_f1_unknown_toml_field_rejected_by_deny_unknown_fields() {
    let tmp = cli::TempDir::new("t2-f1-unk-toml");
    let home = tmp.join("home");
    std::fs::write(tmp.join("winbox.toml"), "[paths]\nunknown_key = \"x\"\n").unwrap();
    let out = cli::isolated_cmd(tmp.path(), &home)
        .arg("config")
        .output()
        .unwrap();
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("unknown field"), "{stderr}");
}

#[test]
fn t2_f1_data_dir_inside_or_equal_cache_dir_rejected() {
    let tmp = cli::TempDir::new("t2-f1-dir-overlap");
    let home = tmp.join("home");
    let cache = tmp.join("shared");

    let equal = cli::isolated_cmd(tmp.path(), &home)
        .env("WINBOX_CACHE_DIR", &cache)
        .env("WINBOX_DATA_DIR", &cache)
        .arg("config")
        .output()
        .unwrap();
    assert!(!equal.status.success());

    let nested = cli::isolated_cmd(tmp.path(), &home)
        .env("WINBOX_CACHE_DIR", &cache)
        .env("WINBOX_DATA_DIR", cache.join("a/../nested"))
        .arg("config")
        .output()
        .unwrap();
    assert!(!nested.status.success());
}

#[test]
fn t2_f1_policy_rejects_dotdot_escape_into_repo() {
    let escaped = cli::workspace_root()
        .join("crates")
        .join("..")
        .join("not-created")
        .join("derived");
    assert!(matches!(
        ensure_outside_repo(&escaped),
        Err(PolicyError::InsideRepo { .. })
    ));
}

#[test]
fn t2_f1_policy_rejects_synthetic_winbox_root_clone() {
    let tmp = cli::TempDir::new("t2-f1-marker");
    std::fs::write(tmp.join(policy::ROOT_MARKER), "").unwrap();
    assert!(matches!(
        ensure_outside_repo(&tmp.join("cache/shaders")),
        Err(PolicyError::InsideRepo { .. })
    ));
}

#[test]
fn t2_f1_config_cli_reports_policy_violation_for_repo_cache() {
    let tmp = cli::TempDir::new("t2-f1-pol-cli");
    let home = tmp.join("home");
    let bad_cache = cli::workspace_root().join("target").join("e2e-bad-cache");
    let out = cli::isolated_cmd(tmp.path(), &home)
        .env("WINBOX_CACHE_DIR", &bad_cache)
        .arg("config")
        .output()
        .unwrap();
    assert!(!out.status.success(), "{out:?}");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stdout.contains("POLICY VIOLATION:"), "{stdout}");
    assert!(stderr.contains("policy violation"), "{stderr}");
}

// ============================================================================
// F2: xmem Memory Boundaries & Null/Overflow Safety (5 tests)
// ============================================================================

#[test]
fn t2_f2_xmem_virtual_alloc_zero_size_and_null_free_safe() {
    let p = XMemVirtualAlloc(
        std::ptr::null_mut(),
        0,
        MEM_RESERVE | MEM_COMMIT,
        GRAPHICS_FLAGS,
        PAGE_READWRITE,
    );
    assert!(p.is_null());
    XMemFreeDefault(std::ptr::null_mut(), 0);
}

#[test]
fn t2_f2_xmem_physical_pages_zero_and_null_pointers_fail_gracefully() {
    assert_eq!(
        XMemAllocatePhysicalPages(0, std::ptr::null_mut(), std::ptr::null_mut()),
        0
    );
    let mut zero_count = 0usize;
    let mut page = 0usize;
    assert_eq!(XMemAllocatePhysicalPages(0, &mut zero_count, &mut page), 0);
    assert_eq!(XMemFreePhysicalPages(0, std::ptr::null()), 0);
}

#[test]
fn t2_f2_xmem_virtual_query_null_output_or_unmapped_addr() {
    assert_eq!(
        XMemVirtualQuery(CURRENT_PROCESS_PSEUDO, std::ptr::null(), std::ptr::null_mut()),
        0
    );
    let mut info: BasicInformation = unsafe { std::mem::zeroed() };
    let ok = XMemVirtualQuery(CURRENT_PROCESS_PSEUDO, 0x1000usize as *const c_void, &mut info);
    if ok != 0 {
        let raw = unsafe {
            std::slice::from_raw_parts(
                (&raw const info).cast::<u8>(),
                std::mem::size_of::<BasicInformation>(),
            )
        };
        let flags = u64::from_le_bytes(raw[0x30..0x38].try_into().unwrap());
        assert_eq!(flags, 0, "uncommitted address must not report GRAPHICS");
    }
}

#[test]
fn t2_f2_xmem_alloc_default_excessive_size_returns_null() {
    let p = XMemAllocDefault(usize::MAX / 2, 0);
    assert!(p.is_null());
}

#[test]
fn t2_f2_xmem_32bit_flag_honored_under_unaligned_size() {
    let ptr = XMemVirtualAlloc(
        std::ptr::null_mut(),
        1,
        MEM_RESERVE | MEM_COMMIT,
        GRAPHICS_FLAGS | ADDRESS_32BIT_FLAG,
        PAGE_READWRITE,
    );
    assert!(!ptr.is_null());
    assert!((ptr as usize) < (1usize << 32));
    let resolver = HleResolver::new(HostPolicy::none());
    let winbox_loader::Resolution::Found { address, .. } =
        resolver.resolve("xmem.dll", &sym("VirtualFree"))
    else {
        panic!("missing VirtualFree");
    };
    let free_fn: unsafe extern "system" fn(*mut c_void, usize, u32) -> i32 =
        unsafe { std::mem::transmute(address) };
    assert_ne!(unsafe { free_fn(ptr, 0, MEM_RELEASE) }, 0);
}

// ============================================================================
// F3: D3D12X / HLE / XG / Replay Boundary Errors (5 + 1 diag tests)
// ============================================================================

#[test]
fn t2_f3_hle_resolver_unknown_dll_and_ordinal_miss() {
    let resolver = HleResolver::new(HostPolicy::none());
    assert_eq!(resolver.classify("nonexistent_xbox.dll", &sym("Foo")), None);
    assert_eq!(resolver.classify("d3d12_xs.dll", &sym("UnknownD3D12X")), None);
    assert_eq!(
        resolver.classify("d3d12_xs.dll", &ImportSymbol::Ordinal(9999)),
        None
    );
}

#[test]
fn t2_f3_d3d12x_null_and_invalid_root_signature_errors() {
    let resolver = HleResolver::new(HostPolicy::none());
    let winbox_loader::Resolution::Found { address: ser_addr, .. } =
        resolver.resolve("d3d12_xs.dll", &sym("D3D12SerializeVersionedRootSignature"))
    else {
        panic!("missing D3D12SerializeVersionedRootSignature");
    };
    let winbox_loader::Resolution::Found { address: deser_addr, .. } =
        resolver.resolve("d3d12_xs.dll", &sym("D3D12CreateRootSignatureDeserializer"))
    else {
        panic!("missing D3D12CreateRootSignatureDeserializer");
    };

    let ser: unsafe extern "system" fn(*const c_void, *mut *mut c_void, *mut *mut c_void) -> i32 =
        unsafe { std::mem::transmute(ser_addr) };
    let deser: unsafe extern "system" fn(*const u8, usize, *const [u8; 16], *mut *mut c_void) -> i32 =
        unsafe { std::mem::transmute(deser_addr) };

    let mut blob = std::ptr::null_mut();
    let mut err = std::ptr::null_mut();
    assert!(unsafe { ser(std::ptr::null(), &mut blob, &mut err) } < 0);

    let iid = [0u8; 16];
    let mut obj = std::ptr::null_mut();
    assert!(unsafe { deser(std::ptr::null(), 0, &iid, &mut obj) } < 0);
    assert!(unsafe { deser(b"bad".as_ptr(), 3, &iid, &mut obj) } < 0);
}

#[test]
fn t2_f3_xg_suggest_swizzle_null_pointers_return_invalidarg() {
    let mut out = 0u32;
    let e_invalidarg = 0x8007_0057_u32 as i32;
    assert_eq!(
        XGSuggestSwizzleMode(std::ptr::null(), 0, &mut out),
        e_invalidarg
    );
    let mut comp = std::ptr::null_mut();
    assert_eq!(XGCreateTextureComputer(std::ptr::null(), &mut comp), e_invalidarg);
}

#[test]
fn t2_f3_hle_host_policy_blocks_console_only_and_planted_dlls() {
    let default_policy = HostPolicy::default();
    assert!(!default_policy.allows("d3d12_xs.dll"));
    assert!(!default_policy.allows("xmem.dll"));
    assert!(!default_policy.allows("xgameruntime.dll"));
    assert!(!default_policy.allows("rpcrt4.dll"));

    let strict_policy = HostPolicy::none();
    assert!(!strict_policy.allows("kernel32.dll"));
}

#[test]
fn t2_f3_d3d12_xbox_create_device_rejects_unknown_iid() {
    let resolver = HleResolver::new(HostPolicy::none());
    let winbox_loader::Resolution::Found { address: create_addr, .. } =
        resolver.resolve("d3d12_xs.dll", &sym("D3D12XboxCreateDevice"))
    else {
        panic!("missing D3D12XboxCreateDevice");
    };
    let create_fn: unsafe extern "system" fn(
        *const c_void,
        *const u32,
        *const [u8; 16],
        *mut *const c_void,
    ) -> i32 = unsafe { std::mem::transmute(create_addr) };
    let version = 2u32;
    let bad_iid = [0u8; 16];
    let mut out = std::ptr::null();
    let hr = unsafe { create_fn(std::ptr::null(), &version, &bad_iid, &mut out) };
    assert!(hr < 0, "expected failure HRESULT for zero IID, got {hr:#x}");
}

#[cfg(feature = "diagnostics")]
#[test]
fn t2_f3_replay_cli_missing_folder_and_bad_ranges() {
    let tmp = cli::TempDir::new("t2-f3-replay");
    let home = tmp.join("home");

    let missing = cli::isolated_cmd(tmp.path(), &home)
        .args(["replay", "nonexistent_capture"])
        .output()
        .unwrap();
    assert!(!missing.status.success());

    let bad_range = cli::isolated_cmd(tmp.path(), &home)
        .args(["replay", ".", "--only", "not..numbers"])
        .output()
        .unwrap();
    assert!(!bad_range.status.success());
}

// ============================================================================
// F4: Play CLI Conflicts, Ranges, Upscaler Check & Plan Edge Cases (5 tests)
// ============================================================================

#[test]
fn t2_f4_play_cli_rejects_conflicting_profile_flags() {
    let tmp = cli::TempDir::new("t2-f4-conflict");
    let home = tmp.join("home");
    for args in [
        &["play", "--show-settings", "--series-x-stock", "--res", "4k"][..],
        &["play", "--show-settings", "--series-s-rt", "--dlss", "quality"][..],
        &["play", "--show-settings", "--no-framegen", "--framegen", "2"][..],
    ] {
        let out = cli::isolated_cmd(tmp.path(), &home).args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(2), "expected clap conflict on {args:?}");
    }
}

#[test]
fn t2_f4_play_cli_rejects_out_of_range_fps_and_framegen() {
    let tmp = cli::TempDir::new("t2-f4-range");
    let home = tmp.join("home");
    for args in [
        &["play", "--show-settings", "--fps", "0"][..],
        &["play", "--show-settings", "--fps", "1001"][..],
        &["play", "--show-settings", "--framegen", "1"][..],
        &["play", "--show-settings", "--framegen", "7"][..],
    ] {
        let out = cli::isolated_cmd(tmp.path(), &home).args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(2), "expected clap range error on {args:?}");
    }
}

#[test]
fn t2_f4_upscaler_check_rejects_invalid_output_dimensions() {
    let tmp = cli::TempDir::new("t2-f4-upbad");
    let home = tmp.join("home");
    for bad in ["bad", "1920", "1920x", "1920xabc"] {
        let out = cli::isolated_cmd(tmp.path(), &home)
            .args(["upscaler-check", "--output", bad])
            .output()
            .unwrap();
        assert!(!out.status.success(), "expected failure for --output {bad}");
    }
}

#[test]
fn t2_f4_streamline_plan_rejects_unknown_mode_and_degenerate_inputs() {
    assert_eq!(Mode::from_name("ultra"), None);
    assert_eq!(preset("z"), None);
    assert_eq!(pick_mode([0, 720], [1920, 1080], |_| None), None);
    assert_eq!(pick_mode([2561, 1440], [2560, 1440], |_| None), None);
    assert_eq!(projection(0.0, 100.0, 1.0, 1.0, false), IDENTITY);
    assert_eq!(projection(1.0, 100.0, f32::NAN, 1.0, false), IDENTITY);
    assert_eq!(invert(&[[0.0; 4]; 4]), None);
}

#[test]
fn t2_f4_menu_settings_ignores_malformed_lines_and_handles_missing_file() {
    let tmp = cli::TempDir::new("t2-f4-menu");
    assert!(menu_settings::read(&tmp.join("missing.txt")).is_empty());
    let parsed = menu_settings::parse(
        "# comment\nNOT_WINBOX=1\nwinbox_lower=2\nNO_EQUALS_HERE\n  WINBOX_GOOD_1 = ok \n",
    );
    assert_eq!(parsed, vec![("WINBOX_GOOD_1".into(), "ok".into())]);
}

// ============================================================================
// F5: Shader Container, DXIL & Translate Error Handling (5 tests)
// ============================================================================

#[test]
fn t2_f5_dxbc_rejects_non_dxbc_and_truncated_and_excess_parts() {
    assert_eq!(Container::parse(b"").unwrap_err(), ShaderError::NotDxbc);
    assert_eq!(Container::parse(b"NOPE_DATA").unwrap_err(), ShaderError::NotDxbc);

    let mut bad_count = dxbc::build_dxbc(&[]);
    bad_count[0x1C..0x20].copy_from_slice(&300u32.to_le_bytes());
    assert!(matches!(
        Container::parse(&bad_count),
        Err(ShaderError::Malformed(_))
    ));

    let mut bad_total = dxbc::build_dxbc(&[]);
    bad_total[0x18..0x1C].copy_from_slice(&0x1000u32.to_le_bytes());
    assert!(matches!(
        Container::parse(&bad_total),
        Err(ShaderError::Malformed(_))
    ));
}

#[test]
fn t2_f5_dxil_rejects_missing_llvm_magic_and_bad_sizes() {
    let mut bad_magic = dxbc::build_dxil_part(0, (6, 0), &[], &[]);
    bad_magic[8..12].copy_from_slice(b"NOPE");
    assert!(matches!(
        DxilProgram::parse(&bad_magic),
        Err(ShaderError::Malformed(_))
    ));

    let mut bad_bc = dxbc::build_dxil_part(0, (6, 0), &[], &[]);
    bad_bc[24..28].copy_from_slice(&[0u8; 4]);
    assert!(matches!(
        DxilProgram::parse(&bad_bc),
        Err(ShaderError::Malformed(_))
    ));
}

#[test]
fn t2_f5_shader_translate_rejects_empty_and_no_dxil_container() {
    assert_eq!(emit::translate(&[]).unwrap_err(), ShaderError::NotDxbc);
    let no_dxil = dxbc::build_dxbc(&[(*b"STAT", b"abcd")]);
    assert!(matches!(
        emit::translate(&no_dxil),
        Err(ShaderError::Malformed(_))
    ));
}

#[test]
fn t2_f5_translate_cli_rejects_repo_emit_dump_and_empty_warm_file() {
    let tmp = cli::TempDir::new("t2-f5-trans-err");
    let home = tmp.join("home");
    let empty_hashes = tmp.join("hashes.txt");
    std::fs::write(&empty_hashes, "not_a_16_hex_hash\n").unwrap();

    let warm_err = cli::isolated_cmd(tmp.path(), &home)
        .args(["translate", "--warm"])
        .arg(&empty_hashes)
        .arg(tmp.path())
        .output()
        .unwrap();
    assert!(!warm_err.status.success());
    assert!(String::from_utf8_lossy(&warm_err.stderr).contains("no 16-digit shader hash"));

    let dump_err = cli::isolated_cmd(tmp.path(), &home)
        .env("WINBOX_EMIT_DUMP", cli::workspace_root().join("dump"))
        .args(["translate", "--list"])
        .arg(tmp.path())
        .output()
        .unwrap();
    assert!(!dump_err.status.success());
}

#[test]
fn t2_f5_shader_info_handles_non_shader_file_and_corrupt_sgd5_gracefully() {
    let tmp = cli::TempDir::new("t2-f5-bad-sinfo");
    let home = tmp.join("home");
    let junk = tmp.join("corrupt.bin");
    let mut data = b"SGD5\x00\x00".to_vec();
    data.extend_from_slice(b"DXBC\x00\x00\x00\x00"); // truncated DXBC magic
    std::fs::write(&junk, data).unwrap();

    let out = cli::isolated_cmd(tmp.path(), &home)
        .arg("shader-info")
        .arg(&junk)
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("containers found") && stdout.contains("0"), "{stdout}");
}

// ============================================================================
// F6: BVH Ray Tracing Edge Cases & Preset Boundaries (5 tests)
// ============================================================================

#[test]
fn t2_f6_bvh_ray_zero_direction_and_nan_extent_safe() {
    let words = [0u32; 28];
    let zero_ray = Ray::new([0.0; 3], [0.0; 3], 0.0);
    let _ = bvh::intersect(&words, 5, &zero_ray, true);
    let nan_ray = Ray::new([0.0; 3], [0.0, 0.0, 1.0], f32::NAN);
    let _ = bvh::intersect(&words, 4, &nan_ray, false);
}

#[test]
fn t2_f6_bvh_miss_beyond_ray_extent() {
    let mut words = [0u32; 28];
    words[0] = 0x10;
    words[1] = bvh::NONE;
    words[2] = bvh::NONE;
    words[3] = bvh::NONE;
    for (k, v) in [-1.0f32, -1.0, 10.0, 1.0, 1.0, 12.0].iter().enumerate() {
        words[4 + k] = v.to_bits();
    }
    let ray = Ray::new([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], 5.0);
    assert_eq!(bvh::intersect(&words, 5, &ray, true), [bvh::NONE; 4]);
}

#[test]
fn t2_f6_bvh_invalid_node_kinds_6_and_7_return_miss() {
    // Per AMD GPURT / RDNA2 hardware, instance (6) and procedural (7) node
    // kinds return all-ones ([u32::MAX; 4]) so traversal handles them itself.
    let words = [0u32; 28];
    let ray = Ray::new([0.0; 3], [0.0, 0.0, 1.0], 100.0);
    for kind in [6u32, 7] {
        assert_eq!(bvh::intersect(&words, kind, &ray, false), [bvh::NONE; 4]);
    }
}

#[test]
fn t2_f6_bvh_degenerate_zero_area_triangle_misses() {
    let words = [0u32; 28]; // all vertices (0, 0, 0)
    let ray = Ray::new([0.0, 0.0, -1.0], [0.0, 0.0, 1.0], 10.0);
    let res = bvh::intersect(&words, 0, &ray, false).map(f32::from_bits);
    assert!(res[0].is_infinite());
}

#[test]
fn t2_f6_presets_unknown_id_returns_none() {
    assert!(presets::settings("").is_none());
    assert!(presets::settings("nonexistent-preset").is_none());
}

// ============================================================================
// F7: File Integrity, SGD5 & Build Identification Edge Cases (5 tests)
// ============================================================================

#[test]
fn t2_f7_menu_settings_update_preserves_unreadable_invalid_utf8_file() {
    let tmp = cli::TempDir::new("t2-f7-badutf8");
    let file = tmp.join("settings.txt");
    std::fs::write(&file, [0xFF, 0xFE]).unwrap();
    let err = menu_settings::update(&file, &[("WINBOX_TEST", "1")]).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidData);
    assert_eq!(std::fs::read(&file).unwrap(), [0xFF, 0xFE]);
}

#[test]
fn t2_f7_menu_settings_update_noop_does_not_touch_missing_file() {
    let tmp = cli::TempDir::new("t2-f7-noop");
    let missing = tmp.join("absent.txt");
    menu_settings::update_removing(&missing, &[], &[]).unwrap();
    assert!(!missing.exists());
}

#[test]
fn t2_f7_game_build_identify_unknown_and_case_insensitive() {
    assert!(identify("").is_none());
    assert!(identify("0000000000000000").is_none());
    let upper = KNOWN_BUILDS[0].blake3.to_ascii_uppercase();
    assert!(identify(&upper).is_some());
}

#[test]
fn t2_f7_sgd5_corrupt_record_returns_none_without_panic() {
    assert!(!sgd5::is_sgd5(b"NOT_VALID_CONTAINER"));
    let mut bad = sgd5::MAGIC.to_vec();
    // Mismatched size fields around marker 0x000DDCE7
    bad.extend_from_slice(&[9, 0, 0, 0, 0xE7, 0xDC, 0x0D, 0, 8, 0, 0, 0]);
    assert_eq!(sgd5::records(&bad).count(), 0);
}

#[test]
fn t2_f7_policy_check_missing_and_relative_dot_paths() {
    let tmp = cli::TempDir::new("t2-f7-rel");
    let nested = tmp.join("a/b/../c/nonexistent");
    ensure_outside_repo(&nested).unwrap();
    assert!(policy::is_within(&nested, tmp.path()).unwrap());
}

// ============================================================================
// F8: CLI Argument / Missing Input / Failure Contracts (5 tests)
// ============================================================================

#[test]
fn t2_f8_cli_unknown_subcommand_and_missing_args_exit_2() {
    let tmp = cli::TempDir::new("t2-f8-clap");
    let home = tmp.join("home");
    for args in [
        &["no-such-subcommand"][..],
        &["inspect"][..],
        &["run"][..],
        &["lib-exports"][..],
    ] {
        let out = cli::isolated_cmd(tmp.path(), &home).args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(2), "expected exit 2 on {args:?}");
    }
}

#[test]
fn t2_f8_cli_inspect_missing_and_non_pe_files_fail() {
    let tmp = cli::TempDir::new("t2-f8-insp");
    let home = tmp.join("home");
    let text = tmp.join("not_pe.txt");
    std::fs::write(&text, "plain text").unwrap();

    for target in [tmp.join("missing.exe"), text] {
        let out = cli::isolated_cmd(tmp.path(), &home)
            .arg("inspect")
            .arg(&target)
            .output()
            .unwrap();
        assert!(!out.status.success());
    }
}

#[test]
fn t2_f8_cli_lib_exports_missing_and_non_archive_files_fail() {
    let tmp = cli::TempDir::new("t2-f8-lib");
    let home = tmp.join("home");
    let text = tmp.join("not_lib.txt");
    std::fs::write(&text, "MZ not an archive").unwrap();

    for target in [tmp.join("missing.lib"), text] {
        let out = cli::isolated_cmd(tmp.path(), &home)
            .arg("lib-exports")
            .arg(&target)
            .output()
            .unwrap();
        assert!(!out.status.success());
    }
}

#[test]
fn t2_f8_cli_census_missing_path_and_no_default_paths_fail() {
    let tmp = cli::TempDir::new("t2-f8-census");
    let home = tmp.join("home");

    let no_cfg = cli::isolated_cmd(tmp.path(), &home)
        .arg("census")
        .output()
        .unwrap();
    assert!(!no_cfg.status.success());

    let missing = cli::isolated_cmd(tmp.path(), &home)
        .arg("census")
        .arg(tmp.join("missing_dir"))
        .output()
        .unwrap();
    assert!(!missing.status.success());
}

#[test]
fn t2_f8_cli_run_missing_exe_empty_dir_and_multi_exe_dir_fail() {
    let tmp = cli::TempDir::new("t2-f8-run");
    let home = tmp.join("home");
    let empty_dir = tmp.join("empty");
    let multi_dir = tmp.join("multi");
    std::fs::create_dir_all(&empty_dir).unwrap();
    std::fs::create_dir_all(&multi_dir).unwrap();
    std::fs::write(multi_dir.join("a.exe"), pe::minimal_pe64(false)).unwrap();
    std::fs::write(multi_dir.join("b.exe"), pe::minimal_pe64(false)).unwrap();

    for target in [tmp.join("missing.exe"), empty_dir, multi_dir] {
        let out = cli::isolated_cmd(tmp.path(), &home)
            .arg("run")
            .arg(&target)
            .output()
            .unwrap();
        assert!(!out.status.success(), "expected run failure for {}", target.display());
    }
}

// ============================================================================
// F9: PE / Implib / Loader / Formats Malformed Input Handling (5 tests)
// ============================================================================

#[test]
fn t2_f9_pe_parser_rejects_truncated_non_amd64_and_oob_section() {
    assert!(matches!(ImageInfo::parse(b""), Err(PeError::Malformed(_))));
    assert!(matches!(ImageInfo::parse(b"NOPE"), Err(PeError::Malformed(_))));

    let mut arm64 = pe::pe64_with_exports_and_imports();
    arm64[0x44..0x46].copy_from_slice(&0xAA64u16.to_le_bytes());
    assert!(matches!(ImageInfo::parse(&arm64), Err(PeError::Unsupported(_))));

    let mut oob = pe::minimal_pe64(true);
    let sec = 0x58 + 240;
    oob[sec + 16..sec + 20].copy_from_slice(&0x10_0000u32.to_le_bytes()); // raw size beyond EOF
    assert!(ImageInfo::parse(&oob).is_err());
}

#[test]
fn t2_f9_implib_rejects_bad_archive_and_truncated_member() {
    assert!(matches!(ImportLibrary::parse(b""), Err(PeError::Malformed(_))));
    assert!(matches!(
        ImportLibrary::parse(b"!<arch>"),
        Err(PeError::Malformed(_))
    ));
    let mut lib = pe::coff_import_lib(&[("a.dll", "Fn", 0, 1)]);
    lib.truncate(lib.len() - 5);
    assert!(matches!(ImportLibrary::parse(&lib), Err(PeError::Malformed(_))));
}

#[test]
fn t2_f9_loader_prepare_rejects_malformed_pe() {
    assert!(prepare(b"NOT_A_PE").is_err());
    let mut bad = pe::minimal_pe64(false);
    bad.truncate(0x100);
    assert!(prepare(&bad).is_err());
}

#[test]
fn t2_f9_formats_texture_rejects_invalid_swizzle_zero_dims_and_small_bufs() {
    let base = texture::Desc {
        dimension: texture::Dimension::Tex2d,
        width: 64,
        height: 64,
        depth: 1,
        mips: 1,
        element_bytes: 4,
        block: 1,
        samples: 1,
        swizzle: texture::Swizzle::SW_4KB_S,
    };
    assert_eq!(
        texture::Layout::new(&texture::Desc { width: 0, ..base }),
        Err(texture::Error::Invalid)
    );
    assert_eq!(
        texture::Layout::new(&texture::Desc {
            swizzle: texture::Swizzle(99),
            ..base
        }),
        Err(texture::Error::Invalid)
    );
    let layout = texture::Layout::new(&base).unwrap();
    let mut small = [0u8; 16];
    assert_eq!(
        layout.detile(&[0u8; 64], 0, 0, &mut small, 256, 0),
        Err(texture::Error::TooSmall)
    );
}

#[test]
fn t2_f9_formats_bcpack_and_xma_reject_bad_inputs() {
    assert!(bcpack::Tables::parse(&[0u8; 16]).is_err());
    assert!(xma::packet(&[0u8; 3], 0).is_none());
    assert!(xma::packet(&[0u8; 100], 1).is_none());
    let zero_pkt = vec![0u8; xma::PACKET_BYTES];
    assert!(xma::read_frame(&zero_pkt, 32).is_none());
}
