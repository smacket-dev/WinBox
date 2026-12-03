param(
    [Parameter(Mandatory = $true)]
    [ValidatePattern('^v[0-9][0-9A-Za-z.+-]*$')]
    [string]$Version,
    [string]$OutputDirectory
)

$ErrorActionPreference = 'Stop'
$repo = Split-Path $PSScriptRoot -Parent
if (-not $OutputDirectory) { $OutputDirectory = Join-Path $repo 'target\dist' }
$output = New-Item -ItemType Directory -Path $OutputDirectory -Force
$archiveName = "WinBox-$Version-windows-x64.zip"
$archivePath = Join-Path $output.FullName $archiveName
$checksumPath = Join-Path $output.FullName 'SHA256SUMS.txt'
if ((Test-Path -LiteralPath $archivePath) -or (Test-Path -LiteralPath $checksumPath)) {
    throw "Release output already exists in $($output.FullName). Use a fresh output directory."
}

# Package an explicit list from the checkout. Local config, SDK files,
# saves, symbols and caches are kept out of the archive.
$files = [ordered]@{
    'winbox.exe' = 'target/release/winbox.exe'
    'README.md' = 'README.md'
    'site/winbox.png' = 'site/winbox.png'
    'LICENSE' = 'LICENSE'
    'SOURCE.md' = 'SOURCE.md'
}
foreach ($file in Get-ChildItem -LiteralPath (Join-Path $repo 'docs') -Filter '*.md' -File) {
    $relative = "docs/$($file.Name)"
    $files[$relative] = $relative
}
foreach ($relative in $files.Values) {
    if (-not (Test-Path -LiteralPath (Join-Path $repo $relative) -PathType Leaf)) {
        throw "Missing release input $relative. Build the locked release before packaging."
    }
}

Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
$archive = [IO.Compression.ZipFile]::Open($archivePath, [IO.Compression.ZipArchiveMode]::Create)
try {
    foreach ($entry in $files.GetEnumerator()) {
        [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile(
            $archive, (Join-Path $repo $entry.Value), $entry.Key, [IO.Compression.CompressionLevel]::Optimal
        )
    }
} finally {
    $archive.Dispose()
}

$sha256 = [Security.Cryptography.SHA256]::Create()
try {
    $stream = [IO.File]::OpenRead($archivePath)
    try {
        $hash = [BitConverter]::ToString($sha256.ComputeHash($stream)).Replace('-', '').ToLowerInvariant()
    } finally {
        $stream.Dispose()
    }
} finally {
    $sha256.Dispose()
}
[IO.File]::WriteAllText($checksumPath, "$hash  $archiveName`n", [Text.Encoding]::ASCII)
Write-Output $archivePath, $checksumPath
