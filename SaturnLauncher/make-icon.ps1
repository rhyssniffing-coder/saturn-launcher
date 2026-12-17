# Keep the launcher on the same silver crescent as its native window icon.
# The previous generator drew an amber crystal and could silently undo branding.
[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
& (Join-Path $PSScriptRoot 'make-mark.ps1') -LauncherOnly
