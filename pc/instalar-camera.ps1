# Instala o componente da camera. Rode como Administrador.
# Use -Remover para desinstalar.
#Requires -RunAsAdministrator
param([switch]$Remover)

$ErrorActionPreference = "Stop"
$pasta = Join-Path $env:ProgramFiles "MinhaWebcam"
$destino = Join-Path $pasta "vcam_source.dll"
$origem = Join-Path $PSScriptRoot "target\release\vcam_source.dll"
$regsvr = Join-Path $env:SystemRoot "System32\regsvr32.exe"

function Invoke-Regsvr([string]$argumentos) {
    $p = Start-Process $regsvr -ArgumentList $argumentos -Wait -PassThru
    if ($p.ExitCode -ne 0) { throw "regsvr32 falhou (codigo $($p.ExitCode))" }
}

# O servico de cameras do Windows segura a DLL aberta. Ele volta sozinho quando precisar.
Stop-Service -Name FrameServerMonitor, FrameServer -Force -ErrorAction SilentlyContinue

if ($Remover) {
    if (Test-Path $destino) {
        Invoke-Regsvr "/s /u `"$destino`""
        Remove-Item $destino
        Write-Host "Componente removido."
    } else {
        Write-Host "Nada para remover."
    }
    return
}

if (-not (Test-Path $origem)) { throw "Compile antes: cargo build --release (dentro da pasta pc)" }
New-Item -ItemType Directory -Force $pasta | Out-Null
Copy-Item $origem $destino -Force
Invoke-Regsvr "/s `"$destino`""
Write-Host "Componente instalado em $pasta"
