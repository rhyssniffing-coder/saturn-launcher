# Stop the game launch.ps1 started.
$ErrorActionPreference = 'SilentlyContinue'
$pid_file = Join-Path $env:TEMP 'saturn-theme.pid'
if (Test-Path $pid_file) {
    $id = Get-Content $pid_file
    Stop-Process -Id $id -Force
    Write-Host "stopped game pid $id"
    Remove-Item $pid_file
}
Get-Process saturn-client -ErrorAction SilentlyContinue | ForEach-Object {
    Stop-Process -Id $_.Id -Force
    Write-Host "stopped stray saturn-client pid $($_.Id)"
}
