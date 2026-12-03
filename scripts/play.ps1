# Starts the title with the settings this fork is played with (README.md, "How to run it").
#   scripts\play.ps1 -Exe <path of your own copy's executable>
# -Safe         without the newer, faster ways (the first thing to try when something is wrong)
# -RayTracing   the title's own ray-traced indirect light: lit interiors, about a third slower
# -Build        target\diag (the default, the build all measurements are of) or target\release
# -More         other settings: -More @{WINBOX_PANEL='1'}
# Run it from a normal window, not as administrator: the driver then keeps its shader cache elsewhere.
param(
    [Parameter(Mandatory)][string]$Exe,
    [switch]$Safe,
    [switch]$RayTracing,
    [ValidateSet('diag', 'release')][string]$Build = 'diag',
    [hashtable]$More = @{}
)
$settings = @{
    WINBOX_TEXTURE_NO_WAIT = '1'; WINBOX_RELAY = '2'; WINBOX_WIDE_BACK = '1'; WINBOX_CARD_REHASH_RUNS = '1'
    WINBOX_JOIN_COPIES = '1'; WINBOX_INDIRECT_WINDOW = '1'; WINBOX_RELAY_COPY = '1'; WINBOX_CARD_STEPS = '2'
    WINBOX_INDIRECT_BATCH = '2'; WINBOX_MAP_THREADS = '1'; WINBOX_TITLE_PRIORITIES = '0'; WINBOX_CARD_AWAKE = '1'
    WINBOX_SHOW_AFTER = '1'; WINBOX_AMBIENT = '0.8'; WINBOX_D3D12_DRED = 'light'; WINBOX_SKIP_PIPELINES = 'none'
}
if ($Safe) {
    $settings.WINBOX_UNDER_WIDE = '0'; $settings.WINBOX_LAND_ECHO = '0'
} else {
    $settings.WINBOX_THIN = '1'; $settings.WINBOX_JOIN_PARTS = '8'; $settings.WINBOX_UPLOAD_AHEAD = '1'
}
if ($RayTracing) { $settings.WINBOX_BVH_BUILDER = '1' }
foreach ($k in $More.Keys) { $settings[$k] = $More[$k] }

$winbox = Join-Path $PSScriptRoot "..\target\$Build\winbox.exe"
if (-not (Test-Path $winbox)) { Write-Host "No $winbox. Build it first (README.md)."; return }
if (-not (Test-Path $Exe)) { Write-Host "No $Exe."; return }
# (Other settings left over in this window go; where your files are stays.)
$paths = 'WINBOX_CONFIG', 'WINBOX_GAME_DIR', 'WINBOX_CACHE_DIR', 'WINBOX_DATA_DIR'
Get-ChildItem Env:WINBOX_* | Where-Object { $_.Name -notin $paths } | ForEach-Object { Remove-Item "Env:$($_.Name)" }
foreach ($k in $settings.Keys) { Set-Item "Env:$k" $settings[$k] }
$Exe = (Resolve-Path $Exe).Path
Push-Location (Join-Path $PSScriptRoot '..')   # winbox.toml is looked for here
try { & $winbox run $Exe --execute } finally { Pop-Location }
