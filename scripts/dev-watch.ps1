# Rebuild (profile "fast") and restart AnyVector whenever a source file changes.
# Usage: powershell -File scripts\dev-watch.ps1 ["path\to\drawing.cdr"]
param([string]$File = "")
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root
$exe = Join-Path $root "target\fast\anyvector.exe"
function Get-Stamp { (Get-ChildItem "$root\crates","$root\Cargo.toml" -Recurse -Include *.rs,*.toml -ErrorAction SilentlyContinue | Measure-Object LastWriteTimeUtc -Maximum).Maximum }
function Stop-App { Get-Process anyvector -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exe } | Stop-Process -Force; Start-Sleep -Milliseconds 300 }
$stamp = $null
while ($true) {
    $now = Get-Stamp
    if ($now -ne $stamp) {
        $stamp = $now
        Write-Host "[$(Get-Date -Format HH:mm:ss)] building..."
        Stop-App
        $t = Get-Date
        cargo build --profile fast -p anyvector 2>&1 | Select-String -Pattern "^(error|warning: unused)" -Context 0,6 | Where-Object { $_ -match "error" }
        if ($LASTEXITCODE -eq 0 -and (Test-Path $exe)) {
            Write-Host ("built in {0:N0} s, starting" -f ((Get-Date) - $t).TotalSeconds)
            if ($File) { Start-Process $exe -ArgumentList "`"$File`"" } else { Start-Process $exe }
        } else { Write-Host "build failed, waiting for the next change" }
    }
    Start-Sleep -Seconds 2
}
