# Starts the actual Karu application; no SAPI or command grammar.
param([switch]$Replay)
$ErrorActionPreference='Stop'
Push-Location (Join-Path $PSScriptRoot '..')
try {
    & (Join-Path $PSScriptRoot 'preparar-modelos.ps1')
    cargo build --release --locked
    if ($LASTEXITCODE -ne 0) { throw 'No se pudo compilar Karu' }
    if ($Replay) {
        $app = Start-Process .\target\release\karu.exe -ArgumentList '--asr-replay-gui','tests/voice/replay.json','target/voz-replay.json','--with-frames' -PassThru
        if (!$app.WaitForExit(120000)) { $app.Kill(); throw 'Tiempo de prueba agotado' }
        if ($app.ExitCode -ne 0) { throw "Replay falló: $($app.ExitCode)" }
        Get-Content target/voz-replay.json
    } else {
        Write-Host 'Pulsa Voz o Ctrl+Mayus+Espacio. Di dos frases con pausas.'
        Write-Host 'Cada frase nueva reemplaza el borrador de voz anterior. Revisa la ultima y confirma con Enter. Esc apaga el micro.'
        Start-Process .\target\release\karu.exe
    }
} finally { Pop-Location }
