# Install the Saturn theme packs into a game instance, and switch them off again.
#
#   powershell -File install.ps1 -Instance <path>          # turn the theme on
#   powershell -File install.ps1 -Instance <path> -Off     # turn it off, keep files
#   powershell -File install.ps1 -Instance <path> -Remove  # take the packs out
#
# The packs are folders, which is what `saturn_mods::find` accepts beside a .hmod
# (saturn/crates/saturn-mods/src/manifest.rs `find`), and the switch the game
# reads is `<instance>/saturn-mods.txt`, one `mod.<id>:true` line per pack
# (saturn/crates/saturn-client-render/src/mod_list.rs). Any line the player
# already had — another mod, a comfort — is kept.
param(
    [Parameter(Mandatory = $true)][string]$Instance,
    [switch]$Off,
    [switch]$Remove
)
$ErrorActionPreference = 'Stop'

$ids = @('saturn_theme', 'saturn_theme_title', 'saturn_theme_hud',
    'saturn_theme_chat', 'saturn_theme_inventory', 'saturn_theme_credits')
$packs = Join-Path $PSScriptRoot '..\packs'
$modsDir = Join-Path $Instance 'saturn-mods'
$list = Join-Path $Instance 'saturn-mods.txt'

if (-not (Test-Path $Instance)) { throw "no instance at $Instance" }

if ($Remove) {
    foreach ($id in $ids) {
        $p = Join-Path $modsDir $id
        if (Test-Path $p) { Remove-Item -Recurse -Force $p }
    }
    Write-Host "removed the theme packs from $modsDir"
} elseif (Test-Path $packs) {
    New-Item -ItemType Directory -Force $modsDir | Out-Null
    foreach ($id in $ids) {
        $from = Join-Path $packs $id
        $to = Join-Path $modsDir $id
        if (Test-Path $to) { Remove-Item -Recurse -Force $to }
        Copy-Item -Recurse $from $to
        $n = (Get-ChildItem -Recurse -File (Join-Path $to 'assets') | Measure-Object).Count
        Write-Host ("installed {0}: {1} sprites" -f $id, $n)
    }
}

# The enable list, keeping every other mod's line.
$lines = @()
if (Test-Path $list) { $lines = @(Get-Content $list | Where-Object { $_ -ne '' }) }
$lines = @($lines | Where-Object { $keep = $true; foreach ($id in $ids) { if ($_ -like "mod.${id}:*") { $keep = $false } }; $keep })
$value = if ($Off) { 'false' } else { 'true' }
foreach ($id in $ids) { $lines += "mod.${id}:${value}" }
Set-Content -Path $list -Value ($lines -join "`n") -NoNewline -Encoding ascii
Write-Host "wrote $list"
Get-Content $list | ForEach-Object { Write-Host "  $_" }
