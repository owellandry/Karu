# Windows PowerShell 5.1, sin privilegios de administrador.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Speech
$info = [System.Speech.Recognition.SpeechRecognitionEngine]::InstalledRecognizers() |
    Where-Object { $_.Culture.TwoLetterISOLanguageName -eq 'es' } |
    Select-Object -First 1
if (!$info) { throw 'No hay reconocedor SAPI en espanol.' }
$engine = [System.Speech.Recognition.SpeechRecognitionEngine]::new($info)
try {
    $choices = [System.Speech.Recognition.Choices]::new([string[]]@('abre chrome','abre crom','abre crome','abre google chrome','cancelar'))
    $builder = [System.Speech.Recognition.GrammarBuilder]::new()
    $builder.Culture = $info.Culture
    $builder.Append($choices)
    $engine.LoadGrammar([System.Speech.Recognition.Grammar]::new($builder))
    $engine.SetInputToDefaultAudioDevice()
    Write-Host "Motor $($info.Name) - di ahora: abre Chrome"
    $result = $engine.Recognize([TimeSpan]::FromSeconds(7))
    if ($result) { $result | Select-Object Text, Confidence }
    else { Write-Warning 'Windows no reconocio la orden con la entrada predeterminada.' }
} finally { $engine.Dispose() }
