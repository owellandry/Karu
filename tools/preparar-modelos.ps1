# Downloads only pinned public model assets before cargo build. No input audio.
$ErrorActionPreference = 'Stop'
$root = Join-Path $PSScriptRoot '..'
$dest = Join-Path $root 'models'
New-Item -ItemType Directory -Force -Path $dest | Out-Null
$base = 'https://huggingface.co/TelegramMessenger/TinyASR/resolve/0b8ad96c026b90e3d47e20fa2b3d7b0c87a68239/models/'
$files = [ordered]@{
    'en-es-it-pt.tzf.gz' = '7f2dcfcf16abd076769291aff538afa48ae08697c1ec69b90c7b9896f28b2e20'
    'silero_vad.onnx.gz' = '4f4fd094f7d05a852d037c5c190c91fd2c0b87047f4f788da63ad7322e7fbc13'
}
foreach ($name in $files.Keys) {
    $target = Join-Path $dest $name
    $partial = "$target.part"
    $want = $files[$name]
    if ((Test-Path $target) -and ((Get-FileHash -Algorithm SHA256 $target).Hash -ieq $want)) {
        Write-Host "Validado: $name"; continue
    }
    Invoke-WebRequest -UseBasicParsing -Uri ($base + $name + '?download=true') -OutFile $partial
    if ((Get-FileHash -Algorithm SHA256 $partial).Hash -ine $want) {
        throw "SHA-256 incorrecto para $name. No se cambió el modelo existente."
    }
    Move-Item -Force $partial $target
    Write-Host "Validado: $name"
}
