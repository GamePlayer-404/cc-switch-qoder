<#
.SYNOPSIS
    Download the official Windows Python 3.13 Embeddable runtime from python.org
    into src-tauri/resources/qoder-hub/python/ and configure python313._pth so
    qoder_proxy.py runs out-of-the-box without a system Python installation.

.EXAMPLE
    .\scripts\prepare-portable-python.ps1
    .\scripts\prepare-portable-python.ps1 -Version "3.13.14"
#>
param(
    [string]$Version = "3.13.14",
    [string]$Arch = "amd64"
)

$ErrorActionPreference = "Stop"
$RepoRoot = Split-Path -Parent $PSScriptRoot
$HubDir = Join-Path $RepoRoot "src-tauri\resources\qoder-hub"
$PyDir = Join-Path $HubDir "python"
$TmpZip = Join-Path ([System.IO.Path]::GetTempPath()) "python-$Version-embed-$Arch.zip"
$Url = "https://www.python.org/ftp/python/$Version/python-$Version-embed-$Arch.zip"

Write-Host "[1/3] Downloading $Url ..."
Invoke-WebRequest -Uri $Url -OutFile $TmpZip -UseBasicParsing

Write-Host "[2/3] Extracting into $PyDir ..."
if (Test-Path $PyDir) {
    Remove-Item -Recurse -Force $PyDir
}
New-Item -ItemType Directory -Force -Path $PyDir | Out-Null
Expand-Archive -Path $TmpZip -DestinationPath $PyDir -Force
Remove-Item -Force $TmpZip -ErrorAction SilentlyContinue

Write-Host "[3/3] Patching ._pth to include parent qoder-hub directory..."
$Pth = Get-ChildItem $PyDir -Filter "*._pth" | Select-Object -First 1
if (-not $Pth) {
    throw "Could not find *._pth file in $PyDir"
}
$Lines = Get-Content $Pth.FullName
if ($Lines -notcontains "..") {
    $NewLines = @($Lines | Where-Object { $_ -ne "#import site" }) + ".."
    Set-Content -Path $Pth.FullName -Value $NewLines -Encoding Ascii
}

Write-Host "Verifying bundled runtime..."
& (Join-Path $PyDir "python.exe") -B (Join-Path $HubDir "qoder_proxy.py") --help | Select-Object -First 3
Write-Host "Done! Portable Python $Version ($Arch) is ready."
