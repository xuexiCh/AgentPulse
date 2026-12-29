# Build the x64 GUI with the static MSVC runtime. Never package the dev capture build.
[CmdletBinding()]
param([switch]$Offline, [switch]$BuildOnly)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
Push-Location -LiteralPath (Split-Path -Parent $PSScriptRoot)
$prior = $env:CARGO_ENCODED_RUSTFLAGS
try {
    $target = 'x86_64-pc-windows-msvc'
    $root = (Get-Location).Path
    $sysroot = (rustc --print sysroot).Trim()
    $cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
    $env:CARGO_ENCODED_RUSTFLAGS = @(
        '-Ctarget-feature=+crt-static',
        '-Clink-arg=/PDBALTPATH:%_PDB%',
        "--remap-path-prefix=$env:USERPROFILE=/user",
        "--remap-path-prefix=$sysroot=/rust",
        "--remap-path-prefix=$cargoHome=/cargo",
        "--remap-path-prefix=$root=/agentpulse"
    ) -join [char]31
    $flags = @('--locked')
    if ($Offline) { $flags += '--offline' }
    cargo build --release --target $target --target-dir target @flags
    if ($LASTEXITCODE -ne 0) { throw 'Cargo build failed' }
    $exe = Get-Item -LiteralPath "target/$target/release/agentpulse.exe"
    $bytes = [IO.File]::ReadAllBytes($exe.FullName)
    $ascii = [Text.Encoding]::ASCII.GetString($bytes)
    $wide = [Text.Encoding]::Unicode.GetString($bytes)
    if ($ascii -match '(MSVCP1[0-9]+|VCRUNTIME[0-9_]+)\.dll') { throw 'Dynamic MSVC runtime detected' }
    foreach ($local in @($root, $env:USERPROFILE, $cargoHome, $sysroot)) {
        if ($ascii.Contains($local) -or $wide.Contains($local)) { throw 'Unexpected local path in executable' }
    }
    Write-Output "Portable executable size $($exe.Length) bytes"
    if ($BuildOnly) { return }
    $meta = cargo metadata @flags --format-version 1 --filter-platform $target | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0) { throw 'Missing Cargo metadata' }
    $version = ($meta.packages | Where-Object { $_.name -eq 'agentpulse' }).version
    $file = "AgentPulse-v$version-windows-x64.zip"
    $dist = New-Item -ItemType Directory -Path dist -Force
    $path = Join-Path $dist.FullName $file
    $readme = @('README.md','README.zh-CN.md','LICENSE')
    $docs = @('docs/agentpulse.png','docs/agentpulse-zh.png')
    $assets = $readme + $docs + @('themes/lime.json','themes/day.json','themes/ocean.json')
    $licenses = [Text.StringBuilder]::new()
    [void]$licenses.AppendLine('AgentPulse third-party notices')
    [void]$licenses.AppendLine('Rust standard library notices are in COPYRIGHT-library.html.')
    $tree = cargo tree @flags --target $target -e normal --prefix none --format '{p}' --no-dedupe
    if ($LASTEXITCODE -ne 0) { throw 'Cannot read dependency tree' }
    foreach ($p in ($meta.packages | Sort-Object name,version)) {
        if ($tree -notcontains "$($p.name) v$($p.version)") { continue }
        $dir = Split-Path -Parent $p.manifest_path
        $licenseFiles = @(Get-ChildItem -LiteralPath $dir -File | Where-Object { $_.Name -in @('LICENSE-MIT','LICENSE-UNICODE') })
        if ($licenseFiles.Count -eq 0) { throw "Missing license for $($p.name)" }
        [void]$licenses.AppendLine()
        [void]$licenses.AppendLine("===== $($p.name) $($p.version) =====")
        foreach ($f in $licenseFiles) { [void]$licenses.AppendLine([IO.File]::ReadAllText($f.FullName)) }
    }
    $notices = Join-Path $root 'target/THIRD-PARTY-NOTICES.txt'
    [IO.File]::WriteAllText($notices, $licenses.ToString(), [Text.UTF8Encoding]::new($false))
    $files = [ordered]@{
        'AgentPulse.exe' = $exe.FullName
        'THIRD-PARTY-NOTICES.txt' = $notices
        'COPYRIGHT-library.html' = (Join-Path $sysroot 'share/doc/rust/COPYRIGHT-library.html')
    }
    foreach ($asset in $assets) { $files[$asset] = (Get-Item -LiteralPath $asset).FullName }
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $temp = Join-Path $root ("target/" + [guid]::NewGuid().ToString('N') + '.zip')
    $archive = [IO.Compression.ZipFile]::Open($temp, [IO.Compression.ZipArchiveMode]::Create)
    try {
        foreach ($entry in $files.GetEnumerator()) {
            [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($archive,$entry.Value,$entry.Key,[IO.Compression.CompressionLevel]::Optimal)
        }
    } finally { $archive.Dispose() }
    Copy-Item -LiteralPath $temp -Destination $path -Force
    $hash = (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLowerInvariant()
    [IO.File]::WriteAllText("$path.sha256","$hash  $file"+[Environment]::NewLine,[Text.Encoding]::ASCII)
    Write-Output "$hash  $file"
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $prior
    Pop-Location
}
