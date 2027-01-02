<#
.SYNOPSIS
Draws the styles of the lock-screen clock for their gallery in Settings.

.DESCRIPTION
The dock's own drawing code makes the pictures, so run this again after changing
how a style looks or adding one: it writes a PNG for each style, how it is laid
out (styles.json), the outlines of the glass numerals in every typeface and
eleven thicknesses (numerals.json), and the shapes of the styles in one plain ink
(faces.json), to apps/settings/src/assets/clock.
#>
$ErrorActionPreference = "Stop"
$root = Split-Path $PSScriptRoot
$assets = Join-Path $root "apps\settings\src\assets\clock"
$work = Join-Path ([IO.Path]::GetTempPath()) "muelle-clock-styles-$PID"
New-Item -ItemType Directory -Force $assets, $work | Out-Null
Add-Type -AssemblyName PresentationCore, WindowsBase

Push-Location $root
try {
    $env:MUELLE_LOCK_EXPORT = $work
    cargo test --quiet -p muelle --bin muelle -- --ignored export_lock_
    if ($LASTEXITCODE) { throw "The styles could not be drawn." }
    $styles = Get-Content -Raw -Encoding UTF8 (Join-Path $work "styles.json") | ConvertFrom-Json
    foreach ($style in $styles.PSObject.Properties) {
        # Settings draws the glass ones itself.
        if ($style.Name -in "glass", "frosted") { continue }
        $width, $height = $style.Value.pixels
        $pixels = [IO.File]::ReadAllBytes((Join-Path $work "$($style.Name).bgra"))
        $picture = [Windows.Media.Imaging.BitmapSource]::Create($width, $height, 96, 96,
            [Windows.Media.PixelFormats]::Pbgra32, $null, $pixels, $width * 4)
        $encoder = New-Object Windows.Media.Imaging.PngBitmapEncoder
        $encoder.Frames.Add([Windows.Media.Imaging.BitmapFrame]::Create($picture))
        $file = [IO.File]::Create((Join-Path $assets "$($style.Name).png"))
        try { $encoder.Save($file) } finally { $file.Close() }
    }
    foreach ($file in "styles", "numerals", "faces") {
        Copy-Item (Join-Path $work "$file.json") $assets
    }
    Get-ChildItem $assets | Select-Object Name, Length
}
finally {
    Remove-Item Env:MUELLE_LOCK_EXPORT -ErrorAction SilentlyContinue
    Remove-Item -Recurse -Force $work
    Pop-Location
}
