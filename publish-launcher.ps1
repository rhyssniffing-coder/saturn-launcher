# Builds the launcher, installs it, and makes the desktop icon match.
#
# One command from now on:
#   pwsh -File publish-launcher.ps1
#
# Why it exists: the desktop shortcut points at an *installed* copy under
# %LOCALAPPDATA%\Programs\Saturn, so a fresh `cargo build --release` leaves the
# icon running an old launcher, and overwriting `saturn.ico` in place often does
# not even change the picture - Windows keys its icon cache on the file path and
# happily keeps the cached bitmap. So the icon is copied to a build-identified
# filename each publish, which moves the cache key and forces a fresh render,
# and the shortcut is rewritten to point at that file. Existing icons and
# executable backups are preserved so rollback never loses its resources.
#
# -DryRun prints what would change. -NoBuild publishes whatever is already
# built. -InstallLogonHook registers a logon task that re-publishes whenever the
# build is newer than the installed copy, which catches builds made from an IDE.

[CmdletBinding()]
param(
    [switch]$NoBuild,
    [switch]$DryRun,
    [switch]$IncludeEngineTools,
    [switch]$InstallLogonHook,
    [switch]$RemoveLogonHook
)

$ErrorActionPreference = 'Stop'

$repo      = Split-Path -Parent $PSScriptRoot
$workspace = $PSScriptRoot
$master    = Join-Path $workspace 'SaturnLauncher\saturn.ico'
$install   = Join-Path $env:LOCALAPPDATA 'Programs\Saturn'
$desktop   = [Environment]::GetFolderPath('Desktop')
$shortcut  = Join-Path $desktop 'Saturn Launcher.lnk'

# Updating the launcher must not silently replace the separately built engine.
$binaries  = @('saturn-launcher.exe', 'saturn.exe', 'saturn-client.exe')
$optional  = @('saturn-port-pack.exe')

function Say($color, $text) { Write-Host $text -ForegroundColor $color }
function Step($text)         { Say Cyan "  $text" }

function Invoke-ShellRefresh([string]$path) {
    # SHCNE_UPDATEITEM tells Explorer one named item changed; SHCNE_ASSOCCHANGED
    # is the hammer that repaints icon views. Without this the desktop usually
    # keeps the old thumbnail until logoff.
    if (-not ('SaturnShell' -as [type])) {
        Add-Type -Namespace SaturnShellTools -Name SaturnShell -MemberDefinition @'
[System.Runtime.InteropServices.DllImport("shell32.dll")]
public static extern void SHChangeNotify(int wEventId, uint uFlags, System.IntPtr dwItem1, System.IntPtr dwItem2);
'@
    }
    $SHCNE_UPDATEITEM = 0x00002000
    $SHCNE_ASSOCCHANGED = 0x08000000
    $SHCNF_IDLIST = 0x0000
    $ptr = [System.Runtime.InteropServices.Marshal]::StringToHGlobalAnsi($path)
    try {
        [SaturnShellTools.SaturnShell]::SHChangeNotify($SHCNE_UPDATEITEM, $SHCNF_IDLIST, $ptr, [IntPtr]::Zero)
    } finally {
        [System.Runtime.InteropServices.Marshal]::FreeHGlobal($ptr)
    }
    [SaturnShellTools.SaturnShell]::SHChangeNotify($SHCNE_ASSOCCHANGED, 0x0000, [IntPtr]::Zero, [IntPtr]::Zero)
}

# ---------------------------------------------------------------------------
# 1. Build
# ---------------------------------------------------------------------------

if (-not $NoBuild) {
    Step 'cargo build --release -p saturn-launcher'
    if ($DryRun) {
        Say Yellow '  (dry run: skipped)'
    } else {
        Push-Location $workspace
        try {
            & cargo build --release -p saturn-launcher
            if ($LASTEXITCODE -ne 0) { throw "cargo build failed with exit $LASTEXITCODE" }
        } finally { Pop-Location }
    }
}

$release = Join-Path $workspace 'target\release'
$sourceExe = Join-Path $release 'saturn-launcher.exe'
if (-not (Test-Path $sourceExe)) { throw "no built launcher at $sourceExe - run without -NoBuild" }

# The stamp is a hash of the binary, so it changes exactly when the build does
# and a re-publish of an unchanged build is a no-op rather than a new filename.
function Get-BuildStamp([string]$path) {
    (Get-FileHash -Algorithm SHA1 -LiteralPath $path).Hash.Substring(0, 12).ToLowerInvariant()
}
function Copy-IfChanged([string]$from, [string]$to) {
    if (-not (Test-Path $from)) { return $null }
    if ((Test-Path $to) -and ((Get-FileHash -LiteralPath $from).Hash -eq (Get-FileHash -LiteralPath $to).Hash)) {
        return $null
    }
    if (-not $DryRun) {
        if (Test-Path -LiteralPath $to) {
            $backupRoot = Join-Path $install 'backups'
            if (-not (Test-Path -LiteralPath $install -PathType Container)) { throw "install directory is missing: $install" }
            if (-not (Test-Path -LiteralPath $backupRoot)) { New-Item -ItemType Directory -Path $backupRoot | Out-Null }
            $oldHash = (Get-FileHash -Algorithm SHA256 -LiteralPath $to).Hash
            $backupName = "{0}-{1}.bak" -f (Split-Path -Leaf $to), $oldHash.Substring(0, 16).ToLowerInvariant()
            $backup = Join-Path $backupRoot $backupName
            if (-not (Test-Path -LiteralPath $backup)) { Copy-Item -LiteralPath $to -Destination $backup }
            if ((Get-FileHash -Algorithm SHA256 -LiteralPath $backup).Hash -ne $oldHash) { throw "backup verification failed: $backup" }
            Step "backup $backup"
        }
        Copy-Item -LiteralPath $from -Destination $to -Force
        if ((Get-FileHash -Algorithm SHA256 -LiteralPath $from).Hash -ne (Get-FileHash -Algorithm SHA256 -LiteralPath $to).Hash) {
            throw "installed file verification failed: $to"
        }
    }
    return (Split-Path -Leaf $from)
}

Say Green "`nSATURN PUBLISH"
Step "build   $sourceExe"
Step "install $install"

if (-not (Test-Path $install)) {
    if (-not $DryRun) { New-Item -ItemType Directory -Force -Path $install | Out-Null }
    Step 'created the install folder'
}

# ---------------------------------------------------------------------------
# 2. Deploy the binaries
# ---------------------------------------------------------------------------

# A running launcher locks its own exe, which would fail the copy halfway and
# leave a mixed-version install. Check first and say so plainly.
$running = Get-Process -Name 'saturn-launcher' -ErrorAction SilentlyContinue
if ($running -and -not $DryRun) {
    throw "saturn-launcher.exe is running (PID $($running.Id -join ', ')). Close it, then publish."
}

# Sync saturn saturn-client.exe if present
$saturnClient = Join-Path $workspace 'saturn\target\release\saturn-client.exe'
$rootClient = Join-Path $release 'saturn-client.exe'
if (Test-Path $saturnClient) {
    Copy-Item -LiteralPath $saturnClient -Destination $rootClient -Force
}

$deployed = @()
foreach ($name in $binaries + $optional) {
    $from = Join-Path $release $name
    $to   = Join-Path $install $name
    $what = Copy-IfChanged $from $to
    if ($what) { $deployed += $what; Step "installed $what" }
}
if ($deployed.Count -eq 0) { Step 'binaries already current' }

# ---------------------------------------------------------------------------
# 3. The icon, under a name this build owns
# ---------------------------------------------------------------------------

if (-not (Test-Path $master)) { throw "no master icon at $master" }

$stamp   = Get-BuildStamp $sourceExe
$version = '0.0.0'
try {
    $version = (Get-Item $sourceExe).VersionInfo.ProductVersion
} catch { }
$iconName = "saturn-$stamp.ico"
$iconPath = Join-Path $install $iconName

Step "icon    $iconName  (build $stamp, version $version)"
if (-not $DryRun) { Copy-Item -LiteralPath $master -Destination $iconPath -Force }

# setup.exe's Start Menu shortcut points at the plain name; keep it current so
# that shortcut never falls back to Windows' generic blank icon.
$legacyIcon = Join-Path $install 'saturn.ico'
if (-not $DryRun) { Copy-Item -LiteralPath $master -Destination $legacyIcon -Force }

# Keep previous icons: shortcuts and executable backups may still reference them.

# ---------------------------------------------------------------------------
# 4. The shortcut
# ---------------------------------------------------------------------------

$exe = Join-Path $install 'saturn-launcher.exe'

$shell = New-Object -ComObject WScript.Shell
# Read first: a shortcut the user edited (arguments, a different name) should
# keep those choices rather than be flattened back to defaults.
$existing = $null
if (Test-Path $shortcut) { $existing = $shell.CreateShortcut($shortcut) }

$sc = $shell.CreateShortcut($shortcut)
if ($existing) {
    $sc.Arguments       = $existing.Arguments
    $sc.WindowStyle     = $existing.WindowStyle
    if ($existing.Description) { $sc.Description = $existing.Description }
}
$sc.TargetPath       = $exe
$sc.WorkingDirectory = $install
$sc.IconLocation     = "$iconPath,0"
if (-not $sc.Description) { $sc.Description = 'Saturn Launcher' }
if (-not $DryRun) { $sc.Save() }

$display = Split-Path -Leaf $shortcut
Step "desktop $display -> $exe"
Step "        icon $iconName"

# The Start Menu shortcut setup.exe wrote points at the plain saturn.ico; move it
# onto the build-stamped name too so a cached stale bitmap cannot survive there.
$startMenu = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\Saturn\Saturn Launcher.lnk'
if (Test-Path -LiteralPath $startMenu) {
    $sm = $shell.CreateShortcut($startMenu)
    $sm.TargetPath   = $exe
    $sm.IconLocation = "$iconPath,0"
    if (-not $DryRun) { $sm.Save(); Invoke-ShellRefresh $startMenu }
    Step "start menu icon $iconName"
}

# ---------------------------------------------------------------------------
# 5. Force the shell to notice
# ---------------------------------------------------------------------------

# Preserve the legacy icon as well; updating the launcher is not a cleanup.
if (-not $DryRun) {
    Invoke-ShellRefresh $shortcut
    Invoke-ShellRefresh $iconPath
    (Get-Item -LiteralPath $shortcut).LastWriteTime = Get-Date
}

# ---------------------------------------------------------------------------
# 6. Optional logon hook
# ---------------------------------------------------------------------------

$taskName = 'Saturn Launcher - update desktop icon'
$self = Join-Path $PSScriptRoot 'publish-launcher.ps1'

if ($RemoveLogonHook) {
    if (Get-ScheduledTask -TaskName $taskName -ErrorAction SilentlyContinue) {
        Unregister-ScheduledTask -TaskName $taskName -Confirm:$false
        Step 'logon hook removed'
    } else { Step 'no logon hook installed' }
}

if ($InstallLogonHook) {
    if ($DryRun) {
        Step 'would register a logon task running this script with -NoBuild'
    } else {
        $action = New-ScheduledTaskAction -Execute 'powershell.exe' `
            -Argument "-NoProfile -WindowStyle Hidden -ExecutionPolicy Bypass -File `"$self`" -NoBuild" `
            -WorkingDirectory $workspace
        $trigger = New-ScheduledTaskTrigger -AtLogOn -User $env:USERNAME
        $settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries `
            -StartWhenAvailable -ExecutionTimeLimit (New-TimeSpan -Minutes 10)
        Register-ScheduledTask -TaskName $taskName -Action $action -Trigger $trigger `
            -Settings $settings -Description 'Installs the newest Saturn build and refreshes the desktop icon.' `
            -Force | Out-Null
        Say Green "  logon hook installed ($taskName)"
    }
}

# ---------------------------------------------------------------------------
# 7. Verify by reading the shortcut back
# ---------------------------------------------------------------------------

if (-not $DryRun) {
    $check = $shell.CreateShortcut($shortcut)
    Say Green "`nDESKTOP NOW"
    Step "target  $($check.TargetPath)"
    Step "icon    $($check.IconLocation)"
    $installedExe = Get-Item $check.TargetPath
    $builtExe     = Get-Item $sourceExe
    if ((Get-FileHash -LiteralPath $installedExe.FullName).Hash -eq (Get-FileHash -LiteralPath $builtExe.FullName).Hash) {
        Say Green '  matches the build just produced.'
    } else {
        Say Yellow '  does NOT match target\release yet - re-run without -NoBuild.'
    }
}

Say Green "`ndone."
