# Genera libmpv\mpv.lib (biblioteca de importación para MSVC) a partir de libmpv-2.dll.
# Ejecutar desde "Developer PowerShell for VS" en la raíz del proyecto.
$ErrorActionPreference = "Stop"
Set-Location "$PSScriptRoot\..\libmpv"
"EXPORTS" | Out-File mpv.def -Encoding ascii
dumpbin /exports libmpv-2.dll |
    Select-String '^\s+\d+\s+[0-9A-F]+\s+[0-9A-F]{8}\s+(\S+)' |
    ForEach-Object { $_.Matches[0].Groups[1].Value } |
    Out-File mpv.def -Append -Encoding ascii
lib /def:mpv.def /name:libmpv-2.dll /out:mpv.lib /machine:x64
Write-Host "Listo: libmpv\mpv.lib"
