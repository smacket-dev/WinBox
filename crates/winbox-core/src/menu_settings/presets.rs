//! Named F1 profiles. The settings file stores their individual choices so they can be edited.

pub const KEY: &str = "WINBOX_MENU_PRESET";

pub const CHOICES: &[(&str, &str)] = &[
    ("", "CUSTOM"),
    ("series-x-stock", "SERIES X STOCK"),
    ("series-s-540", "SERIES S 540P"),
    ("series-s-no-fg", "SERIES S NO FRAME GEN"),
    ("series-s-quality", "SERIES S QUALITY"),
    ("series-s-performance", "SERIES S PERFORMANCE"),
    ("series-x-balanced", "SERIES X BALANCED"),
    ("series-x-quality", "SERIES X QUALITY"),
    ("series-s-rt", "SERIES S RAY TRACING"),
    ("series-x-rt", "SERIES X RAY TRACING"),
];

/// Old raw switches that would override the choices derived from the F1 settings.
pub const SUPERSEDED: &[&str] = &[
    "WINBOX_NATIVE_1440P", "WINBOX_RENDER_1080P", "WINBOX_DISPLAY_MODE",
    "WINBOX_DLSS", "WINBOX_DLSS_MODE", "WINBOX_FSR_PATH", "WINBOX_FRAME_INTERVAL_US",
    "WINBOX_FRAMEGEN", "WINBOX_FSR_FRAMEGEN", "WINBOX_FRAMEGEN_X",
];

pub fn settings(id: &str) -> Option<Vec<(&'static str, &'static str)>> {
    let (console, picture, scene, dlss, frames, cap) = match id {
        "series-x-stock" => ("series-x", "4k", "720", "off", "0", "1000"),
        "series-x-rt" => ("series-x", "4k", "720", "quality", "0", "30"),
        "series-s-540" | "series-s-rt" => ("series-s", "1440", "540", "performance", "0", "30"),
        "series-s-no-fg" => ("series-s", "1440", "720", "quality", "0", "1000"),
        "series-s-quality" => ("series-s", "1440", "720", "quality", "4", "1000"),
        "series-s-performance" => ("series-s", "1440", "540", "performance", "4", "1000"),
        "series-x-balanced" => ("series-x", "1080to1440", "720", "balanced", "4", "1000"),
        "series-x-quality" => ("series-x", "4k", "720", "quality", "0", "30"),
        _ => return None,
    };
    let rt = matches!(id, "series-x-rt" | "series-s-rt");
    let fast_refresh = matches!(id, "series-s-540" | "series-s-rt");
    let present_hook = frames == "0" && dlss != "off";
    Some(vec![
        ("WINBOX_MENU_CONSOLE", console),
        ("WINBOX_MENU_RES", picture),
        ("WINBOX_MENU_S_RES", scene),
        ("WINBOX_MENU_DLSS", dlss),
        ("WINBOX_MENU_FRAMEGEN", frames),
        ("WINBOX_MENU_FG_TYPE", "auto"),
        ("WINBOX_MENU_FPS", cap),
        ("WINBOX_HW_RT", if rt { "1" } else { "" }),
        ("WINBOX_BVH_BUILDER", ""),
        ("WINBOX_AMBIENT", if rt { "" } else if fast_refresh { "1" } else { "0.8" }),
        ("WINBOX_AMBIENT_SPECULAR", if rt { "" } else { "1" }),
        ("WINBOX_NEW_BATCH", if fast_refresh { "1" } else { "0" }),
        ("WINBOX_FUSED_REFRESH", if fast_refresh { "1" } else { "0" }),
        ("WINBOX_FAST_CORES", if fast_refresh { "2" } else { "1" }),
        ("WINBOX_RANGE_MEMO", if id == "series-x-rt" { "1" } else { "0" }),
        ("WINBOX_STREAMLINE_PRESENT", if present_hook { "1" } else { "" }),
        ("WINBOX_TEXTURE_ROOM_PERCENT", if frames == "0" { "" } else { "88" }),
        ("WINBOX_DLSS_PRESET", "k"),
        ("WINBOX_ASYNC_SUBMIT", "1"),
        ("WINBOX_CARD_WINDOWS_MB", "512"),
        ("WINBOX_PLACED_ORDER", "1"),
        ("WINBOX_PLACED_READS", "1"),
        ("WINBOX_GPU_RO_SKIP", "1"),
        ("WINBOX_SKIP_VIEW_ASK", "1"),
        ("WINBOX_WIDE_THREADS", "8"),
        ("WINBOX_THIN_THREADS", "8"),
        ("WINBOX_UNDER_THREADS", "4"),
        ("WINBOX_LAND_THREADS", "4"),
    ])
}

/// Foxhound v0.8.2 VRAM-tier guidance for profile selection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VramTierRecommendation {
    pub profile: &'static str,
    pub output: &'static str,
    pub dlss_mode: &'static str,
    pub summary: &'static str,
}

/// Recommends console profile, output resolution, and DLSS mode from dedicated
/// VRAM in bytes and whether a 4K display is attached (Foxhound v0.8.2 tiers).
pub fn vram_tier_recommendation(
    vram_bytes: u64,
    has_4k_display: bool,
) -> Option<VramTierRecommendation> {
    if vram_bytes == 0 {
        return None;
    }
    let vram_gib = vram_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
    if vram_gib < 10.0 {
        Some(VramTierRecommendation {
            profile: "series-s",
            output: "1080",
            dlss_mode: "performance",
            summary: "Under 10 GB VRAM: Series S profile (1080p internal) with DLSS Performance",
        })
    } else if vram_gib >= 19.5 {
        Some(if has_4k_display {
            VramTierRecommendation {
                profile: "series-x",
                output: "4k",
                dlss_mode: "balanced",
                summary: "20+ GB VRAM (4K display): Series X profile, 4K output with DLSS Balanced",
            }
        } else {
            VramTierRecommendation {
                profile: "series-x",
                output: "1440",
                dlss_mode: "quality",
                summary: "20+ GB VRAM: Series X profile, 1440p output with DLSS Quality",
            }
        })
    } else if has_4k_display && vram_gib >= 15.5 {
        Some(VramTierRecommendation {
            profile: "series-x",
            output: "4k",
            dlss_mode: "performance",
            summary: "16-19 GB VRAM (4K display): Series X profile, 4K output with DLSS Performance",
        })
    } else {
        Some(VramTierRecommendation {
            profile: "series-x",
            output: "1440",
            dlss_mode: "balanced",
            summary: "10-19 GB VRAM: Series X profile, 1440p output with DLSS Balanced",
        })
    }
}
