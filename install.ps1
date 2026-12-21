# Put the latest build where Windows keeps per-user apps, then start it from there.
#   powershell -ExecutionPolicy Bypass -File install.ps1
# Build first with: cargo build --release
# The board (%APPDATA%\TodoWidget\board.json) is not touched. If autostart is on, it follows
# the exe to this folder the first time the widget starts from here.

$ErrorActionPreference = 'Stop'
$src  = Join-Path $PSScriptRoot 'target\release\todo-widget.exe'
$dir  = Join-Path $env:LOCALAPPDATA 'Programs\TodoWidget'
$dest = Join-Path $dir 'todo-widget.exe'

if (-not (Test-Path $src)) { throw "Belum ada build: jalankan 'cargo build --release' dulu ($src)." }

# a running widget locks its exe: close it (it saves the board on its way out)
$running = Get-Process todo-widget -ErrorAction SilentlyContinue
if ($running) {
    $running | ForEach-Object { $_.CloseMainWindow() | Out-Null }
    Start-Sleep -Milliseconds 800
    Get-Process todo-widget -ErrorAction SilentlyContinue | Stop-Process -Force
}

New-Item -ItemType Directory -Force $dir | Out-Null
Copy-Item $src $dest -Force
Start-Process $dest
Write-Host "Terpasang: $dest"
