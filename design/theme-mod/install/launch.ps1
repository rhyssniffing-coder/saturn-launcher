# Start the game from an instance with the theme packs in it, the way the
# launcher does, and leave it running for the screenshots.
#
#   powershell -File launch.ps1 -Instance <path>            # title screen
#   powershell -File launch.ps1 -Instance <path> -World "New World" -Creative
#   powershell -File stop.ps1
#
# `saturn-mods/` and the cache are read from the *working directory*
# (saturn/crates/saturn-client/src/game/mods.rs `content_root`), so the game is
# started with the instance as its cwd — that is also what the launcher does with
# `--game-dir`.
param(
    [Parameter(Mandatory = $true)][string]$Instance,
    [string]$World = '',
    [switch]$Creative,
    [switch]$TestTerrain,
    [int]$Width = 1280,
    [int]$Height = 720
)
$ErrorActionPreference = 'Stop'

$root = Join-Path $PSScriptRoot '..\..\..'
$exe = Join-Path $root 'saturn\target\fast\saturn-client.exe'
$res = Join-Path $root 'saturn\.local\prepared-26.3'
if (-not (Test-Path $exe)) { throw "no game binary at $exe" }
if (-not (Test-Path (Join-Path $res 'assets\minecraft\textures'))) { throw "no prepared resources at $res" }

$sock = Join-Path $env:TEMP 'saturn-theme.sock'
$pid_file = Join-Path $env:TEMP 'saturn-theme.pid'
$log = Join-Path $env:TEMP 'saturn-theme-game.log'

# Start-Process builds a command line, so a path with a space in it has to arrive
# already quoted or the game sees `--resources C:\Users\Gaming` and a stray option.
$q = { param($s) '"' + $s + '"' }

$args = @(
    '--resources', (& $q $res),
    '--game-dir', (& $q $Instance),
    '--home', (& $q $Instance),
    '--width', "$Width", '--height', "$Height",
    '--control', '--control-socket', (& $q $sock),
    '--name', 'ThemeProof'
)
if ($World) { $args += @('--world', (& $q $World)) }
if ($Creative) { $args += '--creative' }
if ($TestTerrain) { $args += '--test-terrain' }

$env:SATURN_NO_AUDIO = '1'
$p = Start-Process -FilePath $exe -ArgumentList $args -WorkingDirectory $Instance `
    -RedirectStandardOutput $log -RedirectStandardError "$log.err" -PassThru
Set-Content -Path $pid_file -Value $p.Id
Write-Host "game pid $($p.Id), control socket $sock"
Write-Host "log $log"
