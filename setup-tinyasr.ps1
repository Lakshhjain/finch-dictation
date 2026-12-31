# Fetch only the pinned Rust sources and English recognition assets.
$ErrorActionPreference = 'Stop'
$build = Join-Path $PSScriptRoot 'build'
$engine = Join-Path $PSScriptRoot 'engine'
$repo = Join-Path $build 'tinyasr'
$revision = 'c2e03f26442ab2e4b9e14c3919a85eede2f86d84'
New-Item -ItemType Directory -Force -Path $build,$engine | Out-Null
if (!(Test-Path "$repo/src/lib.rs")) {
    git init -q $repo
    if ($LASTEXITCODE) { throw 'Git is required for TinyASR setup' }
    git -C $repo remote add origin https://github.com/dkaraush/tinyasr.git
    git -C $repo sparse-checkout set src
    if ($LASTEXITCODE) { throw 'Use a recent Git with sparse checkout support' }
    git -C $repo fetch --depth=1 --filter=blob:none origin $revision
    if ($LASTEXITCODE) { throw 'TinyASR download failed' }
    git -C $repo checkout --detach $revision
    if ($LASTEXITCODE) { throw 'TinyASR checkout failed' }
}
if ((git -C $repo rev-parse HEAD) -ne $revision) { throw 'Unexpected build/tinyasr revision' }

function Install-RecognitionFile($name, $compressedHash, $hash) {
    $target = Join-Path $engine $name
    if ((Test-Path $target) -and (Get-FileHash $target).Hash -eq $hash) { return }
    $archive = Join-Path $build "$name.gz"
    if (!(Test-Path $archive) -or (Get-FileHash $archive).Hash -ne $compressedHash) {
        $base = 'https://huggingface.co/TelegramMessenger/TinyASR/resolve/0b8ad96c026b90e3d47e20fa2b3d7b0c87a68239/models'
        Invoke-WebRequest -UseBasicParsing -Uri "$base/$name.gz" -OutFile $archive
    }
    if ((Get-FileHash $archive).Hash -ne $compressedHash) { throw "Checksum mismatch for $name.gz" }
    $stage = Join-Path $build "$name.next"
    $inputFile = [IO.File]::OpenRead($archive)
    try {
        $gzip = [IO.Compression.GZipStream]::new($inputFile, [IO.Compression.CompressionMode]::Decompress)
        try {
            $outputFile = [IO.File]::Create($stage)
            try { $gzip.CopyTo($outputFile) } finally { $outputFile.Dispose() }
        } finally { $gzip.Dispose() }
    } finally { $inputFile.Dispose() }
    if ((Get-FileHash $stage).Hash -ne $hash) { throw "Checksum mismatch for $name" }
    Move-Item -LiteralPath $stage -Destination $target -Force
}
Install-RecognitionFile 'en-ru-uk.tzf' '5215d4e6c90b9c119f1267862d83833ba5b6ea9c28c5df4ebefe4265e26f2f53' '78ab8bfdf294829dcc804ec9403283bb9ce4e69483ea59812c49ea5934b7ee69'
Install-RecognitionFile 'silero_vad.onnx' '4f4fd094f7d05a852d037c5c190c91fd2c0b87047f4f788da63ad7322e7fbc13' 'f6f4407b41e05e277e7f5cfd9b9ae957b1dfe763c6076a934734c0b448e09b31'
Write-Output "Verified TinyASR English and Silero VAD."
