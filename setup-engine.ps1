$ErrorActionPreference = 'Stop'
& (Join-Path $PSScriptRoot 'setup-tinyasr.ps1')
$engine = Join-Path $PSScriptRoot 'engine'
$temp = Join-Path ([System.IO.Path]::GetTempPath()) ([guid]::NewGuid().ToString())
New-Item -ItemType Directory -Path $temp | Out-Null
New-Item -ItemType Directory -Path $engine -Force | Out-Null
function Get-VerifiedComponent($url, $name, $sha) {
    $file = Join-Path $temp $name
    Invoke-WebRequest -UseBasicParsing -Uri $url -OutFile $file
    if ((Get-FileHash $file -Algorithm SHA256).Hash -ne $sha) {
        throw "Checksum mismatch for $name"
    }
}
Get-VerifiedComponent 'https://github.com/ggml-org/whisper.cpp/releases/download/b5907/whisper-bin-x64.zip' 'cpu.zip' 'ecca07b277d943e9b9f4712856a144b857271a6b333104e511e1988e80db582b'
Get-VerifiedComponent 'https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-tiny.en-q5_1.bin' 'model.bin' 'c77c5766f1cef09b6b7d47f21b546cbddd4157886b3b5d6d4f709e91e66c7c2b'
Get-VerifiedComponent 'https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.en-q5_1.bin' 'base.bin' '4baf70dd0d7c4247ba2b81fafd9c01005ac77c2f9ef064e00dcf195d0e2fdd2f'
Copy-Item (Join-Path $temp 'base.bin') -Destination $engine -Force
Get-VerifiedComponent 'https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small.en-q5_1.bin' 'small.bin' 'bfdff4894dcb76bbf647d56263ea2a96645423f1669176f4844a1bf8e478ad30'
Copy-Item (Join-Path $temp 'small.bin') -Destination $engine -Force
Expand-Archive (Join-Path $temp 'cpu.zip') (Join-Path $temp 'cpu')
foreach ($component in 'ggml*.dll','whisper.dll','whisper-cli.exe') {
    Copy-Item (Join-Path $temp "cpu/Release/$component") -Destination $engine -Force
}
Copy-Item (Join-Path $temp 'model.bin') -Destination $engine -Force
Write-Output "Engine ready. Download cache stored in $temp"
