# Runs the real cleanup of %LOCALAPPDATA%\Muelle on made-up folders. It only
# writes inside its temporary directory: never an uninstaller, never the user's
# own folder.
[CmdletBinding()]
param([string]$MakeNsis)
$ErrorActionPreference = 'Stop'
$hooksPath = (Resolve-Path (Join-Path $PSScriptRoot '../apps/settings/src-tauri/installer/hooks.nsh')).Path
$hooks = Get-Content -LiteralPath $hooksPath -Raw
$cleanup = $hooks.Substring($hooks.IndexOf('!macro NSIS_HOOK_POSTUNINSTALL'))
if ($cleanup -match 'RmDir[^\r\n]*\$LOCALAPPDATA' -or
    -not $cleanup.Contains('!insertmacro MUELLE_REMOVE_LOCAL_DATA "$LOCALAPPDATA\Muelle"')) {
    throw 'Uninstalling must clean %LOCALAPPDATA%\Muelle only through MUELLE_REMOVE_LOCAL_DATA.'
}
if (-not $MakeNsis) {
    $MakeNsis = Join-Path $env:LOCALAPPDATA 'tauri/NSIS/makensis.exe'
    if (-not (Test-Path -LiteralPath $MakeNsis)) {
        $command = Get-Command makensis -ErrorAction SilentlyContinue
        if ($command) { $MakeNsis = $command.Source }
    }
}
if (-not (Test-Path -LiteralPath $MakeNsis -PathType Leaf)) {
    Write-Host 'SKIP: NSIS unavailable; source contract passed'
    exit 0
}
$chosen = 'custom-icons\app.png', 'spotify.bin', 'lyrics.json', 'lyrics-tucked', 'moments.json',
    'Wallpapers\desktop.jpg', 'something-new.json'
$remade = 'icons\cached.bin', 'muelle.log', 'muelle.old.log'
$root = Join-Path ([IO.Path]::GetTempPath()) ('muelle-uninstall-test-' + [guid]::NewGuid())
function Add-Files([string]$Case, [string[]]$Files) {
    foreach ($file in $Files) {
        $path = Join-Path (Join-Path $root $Case) $file
        New-Item -ItemType Directory -Path (Split-Path $path) -Force | Out-Null
        [IO.File]::WriteAllText($path, 'x')
    }
}
function Get-Left([string]$Case, [string[]]$Files) {
    @($Files | Where-Object { Test-Path -LiteralPath (Join-Path (Join-Path $root $Case) $_) })
}
try {
    Add-Files 'unticked' ($chosen + $remade)
    Add-Files 'silent' ($chosen + $remade)
    Add-Files 'ticked' ($chosen + $remade)
    Add-Files 'nothing-chosen' $remade
    $fixture = @'
Unicode true
RequestExecutionLevel user
SilentInstall silent
!include LogicLib.nsh
!include "__HOOKS__"
Name "Muelle uninstall cleanup test"
OutFile "__ROOT__\cleanup-test.exe"
Var DeleteAppDataCheckboxState
Section
  ; A silent or passive uninstall never sets the box: it is still empty.
  !insertmacro MUELLE_REMOVE_LOCAL_DATA "__ROOT__\silent"
  StrCpy $DeleteAppDataCheckboxState 0
  !insertmacro MUELLE_REMOVE_LOCAL_DATA "__ROOT__\unticked"
  !insertmacro MUELLE_REMOVE_LOCAL_DATA "__ROOT__\nothing-chosen"
  StrCpy $DeleteAppDataCheckboxState 1
  !insertmacro MUELLE_REMOVE_LOCAL_DATA "__ROOT__\ticked"
SectionEnd
'@
    $source = Join-Path $root 'fixture.nsi'
    [IO.File]::WriteAllText($source, $fixture.Replace('__HOOKS__', $hooksPath).Replace('__ROOT__', $root))
    & $MakeNsis /V2 $source
    if ($LASTEXITCODE) { throw 'Uninstall cleanup fixture compilation failed.' }
    $process = Start-Process -FilePath (Join-Path $root 'cleanup-test.exe') -WindowStyle Hidden -PassThru
    if (-not $process.WaitForExit(20000)) {
        $process.Kill()
        $process.WaitForExit(3000) | Out-Null
        throw 'Uninstall cleanup fixture exceeded its execution deadline.'
    }
    foreach ($case in 'unticked', 'silent') {
        $lost = @($chosen | Where-Object { (Get-Left $case $chosen) -notcontains $_ })
        if ($lost) { throw "Uninstalling ($case) deleted the user's files: $($lost -join ', ')" }
        $left = Get-Left $case $remade
        if ($left) { throw "Uninstalling ($case) left files Muelle makes again: $($left -join ', ')" }
    }
    foreach ($case in 'ticked', 'nothing-chosen') {
        if (Test-Path -LiteralPath (Join-Path $root $case)) { throw "Uninstalling ($case) left the folder behind." }
    }
    Write-Host "PASS: uninstalling keeps the user's files unless they ask to delete app data"
} finally {
    $resolved = [IO.Path]::GetFullPath($root)
    $temp = [IO.Path]::GetFullPath([IO.Path]::GetTempPath())
    if (-not $resolved.StartsWith($temp, [StringComparison]::OrdinalIgnoreCase) -or
        [IO.Path]::GetFileName($resolved) -notlike 'muelle-uninstall-test-*') { throw 'Refusing to remove an unexpected test directory.' }
    if (Test-Path -LiteralPath $resolved) { Remove-Item -LiteralPath $resolved -Recurse -Force }
}
