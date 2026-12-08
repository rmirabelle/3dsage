<#
.SYNOPSIS
  Stop the 3D Sage dev app: tree-kill 3dsage.exe (and the ComfyUI engine it
  started) and free the Vite port.
#>
$ErrorActionPreference = "Continue"

# Cargo names the exe "sage3d"; Tauri renames it to "3dsage" (mainBinaryName).
Get-Process -Name 3dsage, sage3d -ErrorAction SilentlyContinue | ForEach-Object {
  Write-Host "Stopping $($_.ProcessName).exe (PID $($_.Id))"
  & taskkill.exe /PID $_.Id /T /F | Out-Null
}

foreach ($port in 14710, 14711) {
  Get-NetTCPConnection -LocalPort $port -State Listen -ErrorAction SilentlyContinue |
    Select-Object -ExpandProperty OwningProcess -Unique |
    ForEach-Object {
      Write-Host "Stopping PID $_ (port $port)"
      & taskkill.exe /PID $_ /T /F | Out-Null
    }
}
